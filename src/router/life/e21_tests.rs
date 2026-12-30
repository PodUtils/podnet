//! The tests of the review E21 (findings 4 to 8, 10, 12) in this process.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::fail::{reason, Stage};
use super::ready::Identity;
use super::sim_guest::SimGuest;
use super::start::{start, Options};
use super::start_tests::{free_port, text, with_ready};
use crate::router::control::registry;
use crate::router::parse;

fn free_udp() -> u16 {
    crate::test_host::own_port()
}

/// A file with a TCP door and its DNS door at `dns`, and a guest wire
/// `wire` with a published TCP port and a published UDP port.
fn full(dir: &Path, wire: &str, door: u16, dns: u16, tcp: u16, udp: u16) -> String {
    format!(
        "networks:\n  a: direct\ncontrol: unix:{d}/r.ctl\ndoors:\n  - listen: tcp://127.0.0.1:{door}\n    via: a\n    dns: 127.0.0.1:{dns}\n    dns_upstream: 10.0.0.53:53\nguests:\n  - wire: unix-eth:{d}/{wire}\n    net: 192.168.127.0/24\n    via: a\n    publish:\n      - 127.0.0.1:{tcp}=192.168.127.2:22\n      - udp:127.0.0.1:{udp}=192.168.127.2:41641\n",
        d = dir.display()
    )
}

/// Finding 4: a DNS door whose UDP or TCP port is busy, a pump that fails
/// or panics before it serves, each fail the start (69) with no ready file;
/// the paths and the ports are free at once. A slow pump delays the ready
/// file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ready_waits_for_each_bind_and_each_pump() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let (door, dns, tcp, udp) = (free_port(), free_udp(), free_port(), free_udp());
    let held_udp = std::net::UdpSocket::bind(("127.0.0.1", dns)).unwrap();
    let rows: Vec<(String, Stage)> = vec![
        (
            full(dir.path(), "net.sock", door, dns, tcp, udp),
            Stage::Door,
        ),
        (
            full(dir.path(), "fail.sock", door, free_udp(), tcp, udp),
            Stage::Wire,
        ),
        (
            full(dir.path(), "panic.sock", door, free_udp(), tcp, udp),
            Stage::Wire,
        ),
    ];
    for (file, stage) in rows {
        let Err(err) = start(&parse(&file).unwrap(), with_ready(dir.path()), registry()).await
        else {
            panic!("{stage:?}: the start passed");
        };
        assert_eq!((err.stage, err.code), (stage, 69), "{err}");
        assert!(!dir.path().join("ready.json").exists());
        std::net::TcpListener::bind(("127.0.0.1", tcp)).expect("the published port is free");
    }
    drop(held_udp);
    // The TCP port of the DNS door is busy.
    let dns2 = free_udp();
    let held_tcp = std::net::TcpListener::bind(("127.0.0.1", dns2)).unwrap();
    let file = full(dir.path(), "net.sock", door, dns2, tcp, udp);
    let err = start(&parse(&file).unwrap(), with_ready(dir.path()), registry())
        .await
        .err()
        .unwrap();
    assert_eq!((err.stage, err.code), (Stage::Door, 69), "{err}");
    drop(held_tcp);
    // A slow pump: the ready file comes after it serves.
    let at = Instant::now();
    let file = full(dir.path(), "slow.sock", door, free_udp(), tcp, udp);
    let running = start(&parse(&file).unwrap(), with_ready(dir.path()), registry())
        .await
        .unwrap();
    assert!(at.elapsed() >= Duration::from_millis(700));
    assert!(dir.path().join("ready.json").exists());
    running.stop().await;
}

/// Finding 5: the stop joins each task and counts each listener (door,
/// DNS UDP and TCP, wire, published TCP and UDP, control); a successor
/// binds the same ports at once in this runtime. A verb after the stop
/// begins gets 503. A stop that is cut, and a router that is dropped,
/// still free each resource.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_stop_frees_each_resource_at_once() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let (door, dns, tcp, udp) = (free_port(), free_udp(), free_port(), free_udp());
    let file = parse(&full(dir.path(), "net.sock", door, dns, tcp, udp)).unwrap();
    let running = start(&file, with_ready(dir.path()), registry())
        .await
        .unwrap();
    running
        .router
        .live
        .set_phase(crate::router::live::Phase::Closing);
    let refused = running
        .router
        .handle(
            "POST",
            "/route/add-network",
            br#"{"name":"x","spec":"direct"}"#,
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, 503);
    assert_eq!(running.stop().await, 7);
    for (how, round) in ["stop", "cut", "drop"].iter().enumerate() {
        let running = start(&file, with_ready(dir.path()), registry())
            .await
            .unwrap_or_else(|e| panic!("{round}: {e}"));
        match how {
            0 => {
                running.stop().await;
            }
            1 => {
                let _ = tokio::time::timeout(Duration::from_millis(1), running.stop()).await;
            }
            _ => drop(running),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let last = start(&file, with_ready(dir.path()), registry())
        .await
        .unwrap();
    last.stop().await;
}

/// Finding 6: a deadline that ends at the commit, a stop signal at the
/// commit, and a deadline that ended before the start leave no ready file;
/// the codes are 75, 0 (no line) and 75.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_commit_obeys_the_deadline_and_the_stop() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    let hash = Instant::now();
    let _ = Identity::of_self(0);
    let limit = hash.elapsed() * 2 + Duration::from_secs(2);
    let slow = Options {
        start_timeout: Some(limit),
        before_commit: Some(Arc::new(move |_| std::thread::sleep(limit))),
        ..with_ready(dir.path())
    };
    let err = start(&config, slow, registry()).await.err().unwrap();
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Ready, 75, reason::DEADLINE)
    );
    assert!(!dir.path().join("ready.json").exists());
    let (tx, rx) = tokio::sync::watch::channel(false);
    let tx = Arc::new(tx);
    let signal = tx.clone();
    let stop = Options {
        cancel: Some(rx),
        before_commit: Some(Arc::new(move |_| {
            signal.send_replace(true);
        })),
        ..with_ready(dir.path())
    };
    let err = start(&config, stop, registry()).await.err().unwrap();
    assert_eq!((err.code, err.reason), (0, reason::STOPPED));
    assert!(!dir.path().join("ready.json").exists());
    let past = Options {
        start_timeout: Some(Duration::from_secs(1)),
        deadline: Some(tokio::time::Instant::now() - Duration::from_millis(1)),
        ..with_ready(dir.path())
    };
    let err = start(&config, past, registry()).await.err().unwrap();
    assert_eq!((err.stage, err.code), (Stage::Config, 75));
    let ok = start(&config, with_ready(dir.path()), registry())
        .await
        .unwrap();
    ok.stop().await;
}

/// Finding 10: a ready file needs a whole identity.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_ready_file_needs_a_whole_identity() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let config = parse(&text(dir.path(), &[held.local_addr().unwrap().port()])).unwrap();
    let opts = Options {
        identity: Some(Arc::new(|| Identity {
            pid: std::process::id(),
            ..Identity::default()
        })),
        ..with_ready(dir.path())
    };
    let err = start(&config, opts, registry()).await.err().unwrap();
    assert_eq!((err.stage, err.code), (Stage::Ready, 69), "{err}");
    assert!(!dir.path().join("ready.json").exists());
}

/// Finding 4: a door or a pump that reports a failure after its
/// acknowledgement, while the router makes the ready document, fails the
/// start (69) with no ready file. The commit and the report are one
/// decision.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failure_at_the_commit_fails_the_start() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    let opts = Options {
        before_commit: Some(Arc::new(|router: &crate::router::Router| {
            router
                .live
                .fail("the guest unix-eth:/x: a test failure".into());
        })),
        ..with_ready(dir.path())
    };
    let err = start(&config, opts, registry()).await.err().unwrap();
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Wire, 69, reason::REFUSED),
        "{err}"
    );
    assert!(err.detail.contains("a test failure"), "{err}");
    assert!(!dir.path().join("ready.json").exists());
    // The writer thread removes its temporary file after it lost the
    // commit: on a loaded host that can come after `start` returns.
    let temps = || -> Vec<_> {
        std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .map(|e| e.file_name())
            .collect()
    };
    let gone = Instant::now() + Duration::from_secs(5);
    while !temps().is_empty() && Instant::now() < gone {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(temps().is_empty(), "{:?}", temps());
    // A start with no failure works at once.
    let opts = Options {
        before_commit: None,
        ..Options::default()
    };
    let ok = start(&config, opts, registry()).await.unwrap();
    ok.stop().await;
}

/// Finding 8: a peer that takes the place of another gets no byte of the
/// old flows and no datagram of the old mappings; the datagrams that came
/// with no peer are dropped and counted, exactly.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_work_never_crosses_a_peer() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let (door, dns, tcp, udp) = (free_port(), free_udp(), free_port(), free_udp());
    let file = parse(&full(dir.path(), "net.sock", door, dns, tcp, udp)).unwrap();
    let running = start(&file, Options::default(), registry()).await.unwrap();
    let client = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    for _ in 0..5 {
        client.send_to(b"early", ("127.0.0.1", udp)).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let wire = dir.path().join("net.sock");
    let a = SimGuest::attach(&wire, b"SSH-A\r\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let counters = || running.router.status()["guests"][0]["counters"].clone();
    assert_eq!(counters()["publish_udp_no_peer"], 5, "{}", counters());
    assert_eq!(a.udp.load(Ordering::SeqCst), 0);
    for _ in 0..3 {
        client.send_to(b"to-a", ("127.0.0.1", udp)).unwrap();
    }
    let mut conn = tokio::task::spawn_blocking(move || {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", tcp)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut b = [0u8; 7];
        s.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"SSH-A\r\n");
        s
    })
    .await
    .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while a.udp.load(Ordering::SeqCst) < 3 && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(a.udp.load(Ordering::SeqCst), 3);
    // B takes the place of A (A does not close).
    let b = SimGuest::attach(&wire, b"SSH-B\r\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    for _ in 0..2 {
        client.send_to(b"to-b", ("127.0.0.1", udp)).unwrap();
    }
    let old = tokio::task::spawn_blocking(move || {
        let _ = conn.write_all(b"OLD-FLOW");
        let mut buf = [0u8; 64];
        match conn.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => 0,
            Err(e) => panic!("the old flow: {e}"),
        }
    })
    .await
    .unwrap();
    assert_eq!(old, 0, "the old flow ends with no data");
    let end = Instant::now() + Duration::from_secs(5);
    while b.udp.load(Ordering::SeqCst) < 2 && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(b.udp.load(Ordering::SeqCst), 2);
    assert_eq!(
        a.udp.load(Ordering::SeqCst),
        3,
        "no datagram of B went to A"
    );
    let got = b.got.lock().unwrap().clone();
    assert!(!got.windows(8).any(|w| w == b"OLD-FLOW"), "{got:?}");
    assert_eq!(b.accepted.load(Ordering::SeqCst), 0);
    drop((a, b));
    running.stop().await;
}

/// Finding 12: a change of the health of a network that only the probe
/// makes reaches the ready file; a file that went from the path comes
/// back; a foreign file at the path stays, the writer writes no more, and
/// the stop leaves it. The metrics keep their rows, and another user may
/// not read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_ready_file_follows_the_probe_and_recovers() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let text = text(dir.path(), &[]).replace(
        "networks:\n  a: direct\n",
        "networks:\n  a: direct\n  b: direct\ngroups:\n  g: a*1, b*1\nprobe: off\n",
    );
    let running = start(&parse(&text).unwrap(), with_ready(dir.path()), registry())
        .await
        .unwrap();
    let path = dir.path().join("ready.json");
    let read = || {
        serde_json::from_str::<serde_json::Value>(
            &std::fs::read_to_string(&path).unwrap_or_default(),
        )
        .unwrap_or_default()
    };
    let net = |doc: &serde_json::Value, name: &str| {
        doc["networks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["name"] == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(net(&read(), "a")["health"], "up");
    let (_, group) = &running.router.groups[0];
    group.set_health(0, crate::network::Health::Down);
    let end = Instant::now() + Duration::from_secs(8);
    while net(&read(), "a")["health"] != "down" && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(net(&read(), "a")["up"], false);
    std::fs::remove_file(&path).unwrap();
    running.router.live.changed().notify_one();
    let end = Instant::now() + Duration::from_secs(8);
    while !path.exists() && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(read()["state"], "ready", "the file comes back");
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, "foreign").unwrap();
    running.router.live.changed().notify_one();
    tokio::time::sleep(Duration::from_millis(400)).await;
    group.set_health(0, crate::network::Health::Up);
    running.router.live.changed().notify_one();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "foreign");
    let metrics = running.router.metrics();
    assert!(metrics.contains("podnet_route_member_up"), "{metrics}");
    assert!(!crate::router::control::peer_allowed(1001, 1000));
    running.stop().await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "foreign");
}
