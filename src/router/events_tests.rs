//! The events of a router over the networks of [`crate::router::optional::lab`].

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::router::optional::{lab::*, State};

const FILE: &str = "networks:\n  out: direct\n  warp: warp\ngroups:\n  g: out*1\noptional:\n  warp: out\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: warp\nguests:\n  - wire: unix:/unused\n    name: vm\n    net: 10.66.0.0/24\n    via: warp\n";

/// The event, its kind or name, `now` and the reason of each line that waits.
fn read(rx: &mut broadcast::Receiver<Line>) -> Vec<[String; 4]> {
    let mut all = Vec::new();
    while let Ok(line) = rx.try_recv() {
        let doc: Value = serde_json::from_str(&line).unwrap();
        let word = |key: &str| doc[key].as_str().unwrap_or("-").to_string();
        let whose = match word("kind").as_str() {
            "-" => word("name"),
            kind => kind.to_string(),
        };
        all.push([word("event"), whose, word("now"), word("reason")]);
    }
    all
}

/// Wait until `warp` has the state `want`, and new flows take it or not. It does not read
/// the status: the status looks for changes too, and the event must come with no reader
/// of it.
async fn reaches(router: &Router, want: State, takes: bool) {
    let warp = router.control.optional("warp").unwrap();
    for _ in 0..6000 {
        if warp.state() == want && warp.away().is_none() == takes {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("never {want:?}");
}

/// Each change of the way gives its event at once, for the network and for the guest:
/// the first link, silence, the answer after it, and the loss.
#[tokio::test(start_paused = true)]
async fn each_change_of_a_way_is_an_event() {
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    let router = lab.router(FILE).await;
    let (first, mut rx) = router.events().unwrap();
    let first: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(first["event"], "state");
    assert_eq!(first["guests"][0]["way"]["now"], "out");
    assert_eq!(first["guests"][0]["online"], false);
    assert_eq!(first["networks"][1]["state"], "starting");
    let all = |event: &str, now: &str, why: &str| {
        ["network", "guest"].map(|kind| [event, kind, now, why].map(String::from))
    };
    let network = |event: &str, why: &str| [event, "warp", "-", why].map(String::from);

    reaches(&router, State::Up, true).await;
    let mut want = vec![network("network_up", "-")];
    want.extend(all("fallback_end", "warp", "-"));
    assert_eq!(read(&mut rx), want);

    lab.slow_checks.store(true, Ordering::SeqCst);
    let stalled = stall(&lab, &router);
    reaches(&router, State::Up, false).await;
    assert_eq!(
        read(&mut rx),
        all("fallback_begin", "out", "it gives no answer")
    );
    drop(stalled);
    lab.slow_checks.store(false, Ordering::SeqCst);
    reaches(&router, State::Up, true).await;
    assert_eq!(read(&mut rx), all("fallback_end", "warp", "-"));

    lab.dead.store(true, Ordering::SeqCst);
    lab.failed.store(true, Ordering::SeqCst);
    reaches(&router, State::Down, false).await;
    let lost = read(&mut rx);
    let begin = all("fallback_begin", "out", "it has no open session");
    assert!(begin.iter().all(|event| lost.contains(event)), "{lost:?}");
    let down = network("network_down", "it has no open session");
    assert!(lost.contains(&down), "{lost:?}");
    assert_eq!(lost.len(), 3, "{lost:?}");
}

/// The peer of a guest: it comes, another one takes its place, and it goes.
#[tokio::test(start_paused = true)]
async fn the_peer_of_a_guest_gives_events() {
    let lab = Lab::new([]);
    let router = lab.router(FILE).await;
    reaches(&router, State::Up, true).await;
    let (_, mut rx) = router.events().unwrap();
    let life = &router.guests[0].life;
    life.attach();
    life.replace("unix:/unused");
    life.detach("unix:/unused", "it closed the connection");
    let seen: Vec<_> = read(&mut rx)
        .into_iter()
        .map(|e| [e[0].clone(), e[3].clone()])
        .collect();
    let want = [
        ["guest_online", "-"],
        ["guest_takeover", "-"],
        ["guest_offline", "it closed the connection"],
    ];
    assert_eq!(seen, want);
}

/// A reader that does not read holds nothing: the router sends on, the other reader
/// has each line, and the slow one learns how many it lost.
#[tokio::test]
async fn a_slow_reader_holds_nothing() {
    let lab = Lab::new([]);
    let router = Arc::new(lab.router(FILE).await);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ctl");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    tokio::spawn(router.clone().serve_control(listener));
    let mut slow = UnixStream::connect(&path).await.unwrap();
    // A reader that ended its own side can still read.
    slow.write_all(b"GET /route/events HTTP/1.0\r\n\r\n")
        .await
        .unwrap();
    slow.shutdown().await.unwrap();
    let events = router.live.guests.events.clone();
    while events.tx.receiver_count() == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let (_, mut quick) = router.events().unwrap();
    let start = std::time::Instant::now();
    const COUNT: u64 = 20_000;
    let pad = "x".repeat(200);
    for n in 0..COUNT {
        events.send("test", || json!({ "n": n, "pad": pad }));
        let line: Value = serde_json::from_str(&quick.try_recv().unwrap()).unwrap();
        assert_eq!(line["n"], n);
        if n % 100 == 0 {
            tokio::task::yield_now().await;
        }
    }
    assert!(start.elapsed() < Duration::from_secs(20));
    events.send("last", || json!({}));
    let mut lines = tokio::io::BufReader::new(slow).lines();
    let (mut lost, mut read) = (0, 0);
    let mut seq = None;
    loop {
        let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await;
        let line = line.unwrap().unwrap().unwrap();
        let Ok(doc) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        // The numbers have no gap: `lost` has the one of the event before the next line.
        let gap = doc["count"].as_u64().unwrap_or(1);
        let number = doc["seq"].as_u64().unwrap();
        assert!(seq.is_none_or(|seq| seq + gap == number), "{seq:?} {doc}");
        seq = Some(number);
        match doc["event"].as_str().unwrap() {
            "lost" => lost += doc["count"].as_u64().unwrap(),
            "test" => read += 1,
            "last" => break,
            _ => {}
        }
    }
    assert!(lost > 0);
    assert_eq!(lost + read, COUNT);
    // The place of a reader that went is free again.
    drop(lines);
    drop(quick);
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while events.tx.receiver_count() > 0 {
        assert!(std::time::Instant::now() < end, "a reader that went stays");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Events of many threads come to a reader in the order of their numbers.
#[test]
fn the_numbers_are_in_order() {
    for _ in 0..50 {
        let events = Events::default();
        let (_, mut rx) = events.reader(json!({}));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| (0..30).for_each(|_| events.send("test", || json!({}))));
            }
        });
        for want in 1..=240 {
            let line: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
            assert_eq!(line["seq"], want);
        }
    }
}

/// The places of the readers have a limit, and an event with no reader makes no
/// line.
#[tokio::test(start_paused = true)]
async fn the_readers_have_a_limit() {
    let lab = Lab::new([]);
    let router = lab.router(FILE).await;
    let events = &router.live.guests.events;
    events.send("test", || unreachable!("nobody reads"));
    let readers: Vec<_> = (0..READERS).map(|_| router.events().unwrap()).collect();
    assert_eq!(router.events().unwrap_err().code, 503);
    drop(readers);
    assert!(router.events().is_ok());
    // Also when they come at the same moment.
    for _ in 0..50 {
        let start = std::sync::Barrier::new(READERS + 8);
        let readers: Vec<_> = std::thread::scope(|scope| {
            let one = || {
                start.wait();
                router.events().ok()
            };
            let all: Vec<_> = (0..READERS + 8).map(|_| scope.spawn(one)).collect();
            all.into_iter().filter_map(|t| t.join().unwrap()).collect()
        });
        assert!(readers.len() <= READERS, "{}", readers.len());
    }
}
