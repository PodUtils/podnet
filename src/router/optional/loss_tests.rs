//! The tests of the loss of a network that can fail and of its way back, over
//! the networks of [`super::lab`]. The time is paused.

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::lab::*;
use super::*;
use crate::router::guest::kit::within;

/// T-995: the dial that waits when the network is lost takes the fallback at
/// once. With `reject`, it fails at once with the word of the loss.
#[tokio::test(start_paused = true)]
async fn the_dial_that_meets_the_loss_takes_the_fallback() {
    for fallback in ["out", REJECT] {
        let lab = Lab::new([]);
        let router = lab.router(&file(fallback)).await;
        until(&router, "up").await;
        sleep(2).await;
        lab.hangs.store(true, Ordering::SeqCst);
        let start = Instant::now();
        let close = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            lab.dead.store(true, Ordering::SeqCst);
            lab.failed.store(true, Ordering::SeqCst);
        };
        let (dial, ()) = tokio::join!(open(&router), close);
        match (fallback, dial) {
            ("out", Ok((mut io, label))) => {
                assert_eq!(label, "out");
                echoes(&mut io).await;
            }
            (REJECT, Err(e)) => assert!(e.text().contains("warp"), "{e}"),
            (_, other) => panic!("{fallback}: {:?}", other.map(|(_, label)| label)),
        }
        let took = start.elapsed();
        assert!(took < Duration::from_secs(2), "{fallback}: {took:?}");
    }
}

/// The session is closed and a new one failed: that is a loss at once, and
/// a dial that waits ends then. A new session that comes in time is none.
#[tokio::test(start_paused = true)]
async fn a_closed_session_that_does_not_open_again_is_a_loss_at_once() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(2).await;
    // The host is out at that time: no loss, and none just after it.
    lab.host_out.store(true, Ordering::SeqCst);
    lab.failed.store(true, Ordering::SeqCst);
    lab.dead.store(true, Ordering::SeqCst);
    sleep(30).await;
    lab.host_out.store(false, Ordering::SeqCst);
    sleep(8).await;
    assert_eq!(row(&router, "warp")["state"], "up");
    assert_eq!(carrier(&router).await, "out", "new flows do not wait");
    lab.dead.store(false, Ordering::SeqCst);
    lab.failed.store(false, Ordering::SeqCst);
    sleep(20).await;
    assert_eq!(carrier(&router).await, "warp", "no wait for 30 s");
    lab.hangs.store(true, Ordering::SeqCst);
    let start = Instant::now();
    let waits = open(&router);
    let close = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        lab.dead.store(true, Ordering::SeqCst);
        lab.failed.store(true, Ordering::SeqCst);
        until(&router, "down").await;
    };
    let (dial, ()) = tokio::join!(waits, close);
    assert_eq!(dial.unwrap().1, "out");
    let took = start.elapsed();
    assert!(took < Duration::from_secs(2), "{took:?}");
}

/// A link that gives no answer: after some seconds the dial that waits and the
/// new flows take the fallback, while the open flows stay. A check that
/// passes takes the network back at once. The loss comes later.
#[tokio::test(start_paused = true)]
async fn a_silent_network_does_not_hold_new_flows() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(8).await;
    let (mut flow, _) = open(&router).await.unwrap();
    for loss in [false, true] {
        sleep(20).await;
        lab.slow_checks.store(true, Ordering::SeqCst);
        lab.fails_checks.store(true, Ordering::SeqCst);
        lab.hangs.store(true, Ordering::SeqCst);
        let start = Instant::now();
        assert_eq!(carrier(&router).await, "out");
        let took = start.elapsed();
        assert!(took < Duration::from_millis(5_500), "{took:?}");
        lab.hangs.store(false, Ordering::SeqCst);
        assert_eq!(carrier(&router).await, "out");
        let now = row(&router, "warp");
        assert_eq!((&now["state"], &now["up"]), (&json!("up"), &json!(true)));
        assert_eq!(now["fallback_in_use"], true, "{now}");
        assert_eq!(now["reason"], "it gives no answer");
        if loss {
            until(&router, "down").await;
            assert!(flow.read_u8().await.is_err());
        } else {
            lab.fails_checks.store(false, Ordering::SeqCst);
            sleep(8).await;
            let now = row(&router, "warp");
            assert_eq!(now["fallback_in_use"], false, "{now}");
            assert_eq!(now["reason"], Value::Null);
            assert_eq!(carrier(&router).await, "warp");
            echoes(&mut flow).await;
        }
    }
}

/// The loss that the network itself knows: its flows end with a reset at
/// once, new flows take the fallback, and they go back only after the
/// network was up with no break for 30 s. The flows of the fallback go on.
#[tokio::test(start_paused = true)]
async fn a_lost_network_resets_its_flows_and_comes_back_when_it_is_stable() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    let (mut flow, label) = open(&router).await.unwrap();
    assert_eq!(label, "warp");
    // A session that is replaced in some seconds is no loss.
    lab.dead.store(true, Ordering::SeqCst);
    sleep(10).await;
    lab.dead.store(false, Ordering::SeqCst);
    sleep(3).await;
    echoes(&mut flow).await;
    lab.dead.store(true, Ordering::SeqCst);
    let took = until(&router, "down").await;
    assert!(took <= LOST_AFTER + Duration::from_secs(2), "{took:?}");
    let now = Instant::now();
    let err = flow.read_u8().await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionReset);
    let err = flow.write_all(b"x").await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionReset);
    assert_eq!(now.elapsed(), Duration::ZERO, "the flow hangs");
    let (mut kept, label) = open(&router).await.unwrap();
    assert_eq!(label, "out");
    assert_eq!(
        row(&router, "warp")["reason"],
        "it has no open session; it is up again, not stable yet"
    );
    assert_eq!(lab.closed.load(Ordering::SeqCst), 1, "the lost link closes");
    lab.dead.store(false, Ordering::SeqCst);
    sleep(20).await;
    // A break of 1 s starts the 30 s again.
    lab.dead.store(true, Ordering::SeqCst);
    sleep(2).await;
    lab.dead.store(false, Ordering::SeqCst);
    let again = Instant::now();
    while again.elapsed() < Duration::from_secs(28) {
        assert_eq!(carrier(&router).await, "out", "{:?}", again.elapsed());
        sleep(1).await;
    }
    until(&router, "up").await;
    let back = again.elapsed();
    assert!(back <= Duration::from_secs(33), "{back:?}");
    assert_eq!(carrier(&router).await, "warp");
    echoes(&mut kept).await;
}

/// A network that sends nothing back and does not know it: three failed
/// checks are a loss. A dial in progress on it takes the fallback. A network that
/// comes up and fails its checks does not get the flows.
#[tokio::test(start_paused = true)]
async fn failed_checks_are_a_loss() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(1).await;
    router
        .control
        .optional("warp")
        .unwrap()
        .set_stable(Duration::from_secs(12));
    lab.fails_checks.store(true, Ordering::SeqCst);
    lab.hangs.store(true, Ordering::SeqCst);
    let start = Instant::now();
    assert_eq!(carrier(&router).await, "out");
    let took = start.elapsed();
    assert!(took < Duration::from_secs(6), "the dial hangs: {took:?}");
    let took = until(&router, "down").await;
    assert!(took < Duration::from_secs(5), "{took:?}");
    let reason = row(&router, "warp")["reason"].to_string();
    assert!(reason.starts_with("\"its checks failed"), "{reason}");
    lab.hangs.store(false, Ordering::SeqCst);
    for _ in 0..60 {
        assert_eq!(carrier(&router).await, "out");
        sleep(1).await;
    }
    assert!(lab.starts() > 2, "a link that is not stable is replaced");
    lab.fails_checks.store(false, Ordering::SeqCst);
    let took = until(&router, "up").await;
    // A failed check up to 1 s before began the 12 s.
    assert!(took >= Duration::from_secs(10), "{took:?}");
    assert_eq!(carrier(&router).await, "warp");
}

/// A failed check is no loss while a flow gets bytes: the uplink is loaded,
/// not dead. With no byte it is a loss.
#[tokio::test(start_paused = true)]
async fn a_network_that_carries_bytes_is_not_lost() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    let (mut flow, _) = open(&router).await.unwrap();
    // The fake check fails at once: a byte must come while it runs.
    lab.slow_checks.store(true, Ordering::SeqCst);
    lab.fails_checks.store(true, Ordering::SeqCst);
    // Longer than the time to the next check with traffic.
    for _ in 0..400 {
        echoes(&mut flow).await;
        sleep(1).await;
    }
    assert_eq!(row(&router, "warp")["state"], "up");
    assert!(lab.checks.load(Ordering::SeqCst) >= 2);
    // The stream stops: that asks for a check.
    let took = until(&router, "down").await;
    assert!(took < Duration::from_secs(30), "{took:?}");
}

/// The host has no network: the control over the fallback fails too, and the
/// network keeps its flows. The loss comes when only the network is out.
#[tokio::test(start_paused = true)]
async fn an_outage_of_the_host_is_no_loss() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(1).await;
    let (mut flow, _) = open(&router).await.unwrap();
    for session in [true, false] {
        lab.host_out.store(true, Ordering::SeqCst);
        lab.fails_checks.store(true, Ordering::SeqCst);
        // Row 1: the session stays. Row 2: it closes too.
        lab.dead.store(!session, Ordering::SeqCst);
        let before = lab.checks.load(Ordering::SeqCst);
        let stalled = stall(&lab, &router);
        sleep(90).await;
        // A closed session gets the control alone.
        let checks = lab.checks.load(Ordering::SeqCst) - before;
        assert!(checks > 3 || !session, "{checks} checks");
        drop(stalled);
        lab.host_out.store(false, Ordering::SeqCst);
        // A new session takes some seconds after the outage.
        sleep(1).await;
        lab.fails_checks.store(false, Ordering::SeqCst);
        lab.dead.store(false, Ordering::SeqCst);
        sleep(20).await;
        assert_eq!(row(&router, "warp")["state"], "up", "session {session}");
        assert_eq!(row(&router, "warp")["fallback_in_use"], false);
        echoes(&mut flow).await;
    }
    lab.dead.store(true, Ordering::SeqCst);
    until(&router, "down").await;
}

/// The time of a frozen process is not a time of a stable network. The last
/// word before new flows go back is a check that passed after the wait.
#[tokio::test(start_paused = true)]
async fn the_wait_for_a_stable_network_needs_a_check_after_it() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    let lose = async || {
        until(&router, "up").await;
        sleep(1).await;
        lab.dead.store(true, Ordering::SeqCst);
        until(&router, "down").await;
        lab.dead.store(false, Ordering::SeqCst);
        sleep(3).await;
    };
    lose().await;
    tokio::time::advance(Duration::from_secs(300)).await;
    let took = until(&router, "up").await;
    assert!(took >= Duration::from_secs(25), "after a freeze: {took:?}");
    lose().await;
    sleep(22).await;
    lab.fails_checks.store(true, Ordering::SeqCst);
    for _ in 0..60 {
        assert_eq!(row(&router, "warp")["state"], "down");
        sleep(1).await;
    }
}

/// A network with no check of its own gets a TCP connect. With no target of
/// the operator, a connect that never passed is no evidence, except for a proxy:
/// it is not up before it answered (`proxy_tests`).
#[tokio::test(start_paused = true)]
async fn a_connect_is_the_check_of_each_other_network() {
    let health = "health:\n  target: 192.0.2.1:443\n";
    let rows = [
        // The network, the keys of the file, passed first, lost.
        (RELAY, "", true, true),
        (RELAY, "", false, false),
        (RELAY, health, false, true),
        (RELAY, "probe: off\n", true, false),
        (PROXY, "", true, true),
        (PROXY, health, true, true),
        (PROXY, "probe: off\n", true, false),
        (PROXY, "probe: off\n", false, false),
    ];
    for (spec, keys, passes, lost) in rows {
        let lab = Lab::new([]);
        lab.hangs.store(!passes, Ordering::SeqCst);
        let text = file("out").replace("warp: warp", &format!("warp: {spec}"));
        let router = lab.router(&format!("{text}{keys}")).await;
        until(&router, "up").await;
        sleep(1).await;
        let stalled = stall(&lab, &router);
        sleep(30).await;
        // A loss lasts: the network is up at once again, and its checks fail.
        for _ in 0..60 {
            let state = row(&router, "warp")["state"].clone();
            let want = if lost { "down" } else { "up" };
            assert_eq!(state, want, "{spec} {keys:?} passes {passes}");
            sleep(1).await;
        }
        drop(stalled);
        until(&router, "up").await;
        assert_eq!(carrier(&router).await, "proxy");
    }
}

const PROXY: &str = "socks5h://127.0.0.1:9";

/// A proxy that answers 503 for a target that is down serves each other target.
/// Its failed dials ask for a check 10 s after the last one, not at once.
#[tokio::test(start_paused = true)]
async fn the_dials_that_a_proxy_fails_at_once_ask_for_a_check_each_10_s() {
    let lab = Lab::new([]);
    let text = file("out").replace("warp: warp", &format!("warp: {PROXY}"));
    let router = lab.router(&text).await;
    until(&router, "up").await;
    // The short pace of the first checks is over.
    sleep(400).await;
    lab.refuses[1].store(503, Ordering::SeqCst);
    let before = lab.probed.load(Ordering::SeqCst);
    for _ in 0..60 {
        assert!(open(&router).await.is_err());
        sleep(1).await;
    }
    let checks = lab.probed.load(Ordering::SeqCst) - before;
    assert!((5..=7).contains(&checks), "{checks} checks in 60 s");
    assert_eq!(row(&router, "warp")["fallback_in_use"], false);
    // One dial of a proxy that is down for each target asks too.
    sleep(20).await;
    lab.refuses[0].store(503, Ordering::SeqCst);
    assert!(open(&router).await.is_err());
    sleep(3).await;
    assert_eq!(row(&router, "warp")["fallback_in_use"], true);
}

/// T-1004: the first connect to a proxy counts as a check that passed, for a
/// connection and for a refusal of the target. After it, only 502 is a loss. A
/// first answer of 502 proves nothing.
#[tokio::test(start_paused = true)]
async fn the_first_answer_of_a_proxy_is_a_check() {
    for (first, state) in [(0, "down"), (403, "down"), (502, "up")] {
        let lab = Lab::new([]);
        lab.refuses[0].store(first, Ordering::SeqCst);
        lab.refuses_later.store(502, Ordering::SeqCst);
        let text = file("out").replace("warp: warp", &format!("warp: {PROXY}"));
        let router = lab.router(&text).await;
        until(&router, "up").await;
        sleep(20).await;
        let now = row(&router, "warp");
        assert_eq!(now["state"], state, "first {first}: {now}");
    }
}

/// T-1004: a proxy that needs 4.5 s to refuse the target lives, and new flows
/// take it also while a check waits for that answer. After an answer in time, a
/// proxy that is silent is in doubt after 4 s.
#[tokio::test(start_paused = true)]
async fn a_slow_refusal_costs_a_proxy_no_flow() {
    let lab = Lab::new([]);
    lab.refuses[0].store(403, Ordering::SeqCst);
    lab.slow_refusal.store(4500, Ordering::SeqCst);
    let text = file("out").replace("warp: warp", &format!("warp: {PROXY}"));
    let router = lab.router(&text).await;
    until(&router, "up").await;
    for _ in 0..600 {
        let now = row(&router, "warp");
        assert_eq!(now["fallback_in_use"], false, "{now}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    lab.slow_refusal.store(0, Ordering::SeqCst);
    sleep(400).await;
    let before = lab.probed.load(Ordering::SeqCst);
    lab.slow_refusal.store(20_000, Ordering::SeqCst);
    while lab.probed.load(Ordering::SeqCst) == before {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let start = Instant::now();
    while row(&router, "warp")["fallback_in_use"] == false {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let took = start.elapsed();
    assert!(took < Duration::from_millis(4500), "{took:?}");
}

/// A round of the checks that ended with a stop of the process leaves no word
/// about the proxy for the next one.
#[tokio::test(start_paused = true)]
async fn a_dropped_round_says_nothing_about_a_proxy() {
    let lab = Lab::new([]);
    lab.refuses[0].store(502, Ordering::SeqCst);
    let text = file("out").replace("warp: warp", &format!("warp: {PROXY}"));
    let router = lab.router(&text).await;
    until(&router, "up").await;
    // After the stop, the end of the round and the look of the task are due at
    // the same time, and either one can come first: so there are some stops.
    for stop in 0..12 {
        // The check says 503, and its round waits for the control.
        lab.others_hang.store(true, Ordering::SeqCst);
        lab.refuses[0].store(503, Ordering::SeqCst);
        let before = lab.probed.load(Ordering::SeqCst);
        while lab.probed.load(Ordering::SeqCst) == before {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        lab.refuses[0].store(502, Ordering::SeqCst);
        lab.others_hang.store(false, Ordering::SeqCst);
        tokio::time::advance(Duration::from_secs(6)).await;
        for _ in 0..80 {
            let now = row(&router, "warp");
            assert_eq!(now["fallback_in_use"], false, "stop {stop}: {now}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// A stop of the process is no answer: a proxy in doubt gets no flow after it
/// before a check says something.
#[tokio::test(start_paused = true)]
async fn a_stop_of_the_process_gives_a_proxy_in_doubt_no_flow() {
    let lab = Lab::new([]);
    lab.refuses[0].store(502, Ordering::SeqCst);
    let text = file("out").replace("warp: warp", &format!("warp: {PROXY}"));
    let router = lab.router(&text).await;
    until(&router, "up").await;
    sleep(1).await;
    lab.refuses[0].store(503, Ordering::SeqCst);
    while row(&router, "warp")["fallback_in_use"] == false {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The checks after the stop get no answer.
    lab.hangs.store(true, Ordering::SeqCst);
    lab.refuses[0].store(0, Ordering::SeqCst);
    tokio::time::advance(Duration::from_secs(6)).await;
    for _ in 0..40 {
        let now = row(&router, "warp");
        assert_eq!(now["fallback_in_use"], true, "{now}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A proxy that no check passed before, and that is down now: new flows stay on
/// the fallback from the first check that fails to the loss. An answer that can
/// come from the target gives them back.
#[tokio::test(start_paused = true)]
async fn a_proxy_in_doubt_gets_no_flow_before_it_answers() {
    for (then, state) in [(503, "down"), (502, "up")] {
        let lab = Lab::new([]);
        lab.refuses[0].store(502, Ordering::SeqCst);
        let text = file("out").replace("warp: warp", &format!("warp: {PROXY}"));
        let router = lab.router(&text).await;
        until(&router, "up").await;
        sleep(1).await;
        lab.refuses[0].store(503, Ordering::SeqCst);
        while row(&router, "warp")["fallback_in_use"] == false {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        for _ in 0..15 {
            let now = row(&router, "warp");
            assert_eq!(now["fallback_in_use"], true, "{now}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        lab.refuses[0].store(then, Ordering::SeqCst);
        sleep(4).await;
        let now = row(&router, "warp");
        assert_eq!(now["state"], state, "{now}");
        assert_eq!(now["fallback_in_use"], state == "down", "{now}");
    }
}

/// A dial that ran into the `dial_timeout` of the network: a network that
/// gives no answer to its check gives the flow to the fallback, in the time of
/// the flow. A network that answers does not: its target is silent, and no
/// dial goes over another way. `reject` ends the dial at the key.
#[tokio::test(start_paused = true)]
async fn a_dial_at_its_dial_timeout_takes_the_fallback_of_a_silent_network() {
    // The fallback, the check fails, and the seconds that the dial takes at
    // most: the key, the time to the next check and the check.
    let rows = [("out", true, 10), ("out", false, 10), (REJECT, true, 1)];
    for (fallback, dead, most) in rows {
        let lab = Lab::new([]);
        let text = format!("{}dial_timeout:\n  warp: 1s\n", file(fallback));
        let router = lab.router(&text).await;
        until(&router, "up").await;
        sleep(8).await;
        assert_eq!(carrier(&router).await, "warp");
        lab.fails_checks.store(dead, Ordering::SeqCst);
        lab.hangs.store(true, Ordering::SeqCst);
        let start = Instant::now();
        let done = within(60, fallback, open(&router)).await;
        let done = done.map(|(_, label)| label);
        let took = start.elapsed();
        let what = format!("{fallback}, dead {dead}: {took:?}");
        match done {
            Ok(label) => assert_eq!((label.as_str(), fallback, dead), ("out", "out", true)),
            Err(e) => {
                assert!(fallback == REJECT || !dead, "{what}: {e}");
                assert!(e.text().contains("dial_timeout 1s"), "{what}: {e}");
            }
        }
        assert!(took >= Duration::from_secs(1), "{what}");
        assert!(took <= Duration::from_secs(most), "{what}");
    }
}
