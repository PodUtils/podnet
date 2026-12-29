//! The start and the stop of `podnet route` in this process (P2 to P4, P8).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::fail::{reason, Stage};
use super::start::{check_ready_path, start, Options};
use crate::network::{BoxFuture, Caps, Ctx, Link, Network};
use crate::router::control::{registry, Connector};
use crate::router::parse;

pub(super) fn free_port() -> u16 {
    crate::test_host::own_port()
}

/// Each port of the tests has one owner, also with other threads, and a bind to
/// port 0 gives none of them.
#[test]
fn a_port_of_a_test_has_one_owner() {
    crate::test_host::need_loopback!();
    let took = |_| std::thread::spawn(|| (0..50).map(|_| free_port()).collect::<Vec<_>>());
    let threads: Vec<_> = (0..4).map(took).collect();
    let mut ports: Vec<u16> = threads
        .into_iter()
        .flat_map(|t| t.join().unwrap())
        .collect();
    ports.sort_unstable();
    ports.dedup();
    assert_eq!(ports.len(), 200);
    let others: Vec<_> = (0..200)
        .map(|_| std::net::TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    for other in &others {
        let port = other.local_addr().unwrap().port();
        assert!(ports.binary_search(&port).is_err(), "{port}");
    }
}

/// A file with a `unix-eth:` wire, a control socket, a state directory and
/// the published TCP ports `ports`, all in `dir`.
pub(super) fn text(dir: &Path, ports: &[u16]) -> String {
    let mut text = format!(
        "networks:\n  a: direct\ncontrol: unix:{d}/r.ctl\nstate_dir: {d}/state\nguests:\n  - wire: unix-eth:{d}/net.sock\n    name: vm\n    net: 192.168.127.0/24\n    via: a\n",
        d = dir.display()
    );
    if !ports.is_empty() {
        text.push_str("    publish:\n");
        for p in ports {
            text.push_str(&format!("      - 127.0.0.1:{p}=192.168.127.2:22\n"));
        }
    }
    text
}

pub(super) fn with_ready(dir: &Path) -> Options {
    Options {
        ready_file: Some(dir.join("ready.json")),
        ..Options::default()
    }
}

/// The registry, with the count of the networks that it made.
fn counting() -> (Connector, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let (c, inner) = (count.clone(), registry());
    let connect: Connector = Arc::new(move |spec| {
        c.fetch_add(1, Ordering::SeqCst);
        inner(spec)
    });
    (connect, count)
}

/// A network whose start never ends.
pub(super) struct Stall;

impl Network for Stall {
    fn scheme(&self) -> &'static str {
        "stall"
    }

    fn caps(&self) -> Caps {
        Caps::EGRESS_TCP
    }

    fn up<'a>(&'a self, _: &'a Ctx) -> BoxFuture<'a, anyhow::Result<Link>> {
        Box::pin(std::future::pending())
    }
}

/// A second router on a published port of a router that runs fails at
/// once, with exit 69, before any network and any wire: the guest of the
/// first router keeps its peer. A second router on the control socket of a
/// router that runs fails with exit 69 at the stage `control` (the probe
/// of v0.4.0-beta.27: the socket answers).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_router_fails_on_a_live_endpoint() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let first = start(
        &parse(&text(dir.path(), &[port])).unwrap(),
        with_ready(dir.path()),
        registry(),
    )
    .await
    .unwrap();
    let _peer =
        crate::router::guest::wire::connect_seqpacket(&dir.path().join("net.sock")).unwrap();
    let peer_of = || first.router.status()["guests"][0]["peer"].clone();
    for _ in 0..100 {
        if peer_of() == "connected" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let changes = first.router.status()["guests"][0]["peer_changes"].clone();
    assert_eq!(changes, 1);
    let other = tempfile::tempdir().unwrap();
    let (d, o) = (dir.path().display(), other.path().display());
    let (connect, made) = counting();
    let at = Instant::now();
    let Err(err) = start(
        &parse(&text(dir.path(), &[port])).unwrap(),
        Options::default(),
        connect,
    )
    .await
    else {
        panic!("a second router started");
    };
    assert!(
        at.elapsed() < Duration::from_millis(500),
        "{:?}",
        at.elapsed()
    );
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Publish, 69, reason::IN_USE),
        "{err}"
    );
    assert_eq!(made.load(Ordering::SeqCst), 0, "no network");
    let control = text(other.path(), &[free_port()]).replace(
        &format!("control: unix:{o}/r.ctl"),
        &format!("control: unix:{d}/r.ctl"),
    );
    let Err(err) = start(&parse(&control).unwrap(), Options::default(), registry()).await else {
        panic!("a second router started");
    };
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Control, 69, reason::IN_USE),
        "{err}"
    );
    assert!(dir.path().join("r.ctl").exists(), "the live socket stays");
    // T-918: the wire is a socket of packets, not a stream.
    let wire = text(other.path(), &[free_port()]).replace(
        &format!("unix-eth:{o}/net.sock"),
        &format!("unix-eth:{d}/net.sock"),
    );
    let Err(err) = start(&parse(&wire).unwrap(), Options::default(), registry()).await else {
        panic!("a second router took the wire");
    };
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Wire, 69, reason::IN_USE),
        "{err}"
    );
    assert_eq!(peer_of(), "connected");
    assert_eq!(first.router.status()["guests"][0]["peer_changes"], changes);
    first.stop().await;
}

/// A published address that another process holds fails the start before
/// any network and any wire: the first address is free again, and no wire
/// and no ready file are there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_published_port_fails_before_the_wire() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let one = free_port();
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let two = held.local_addr().unwrap().port();
    let (connect, made) = counting();
    let config = parse(&text(dir.path(), &[one, two])).unwrap();
    let Err(err) = start(&config, with_ready(dir.path()), connect).await else {
        panic!("the start passed");
    };
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Publish, 69, reason::IN_USE)
    );
    assert_eq!(err.resource, format!("tcp:127.0.0.1:{two}"));
    assert_eq!(made.load(Ordering::SeqCst), 0);
    std::net::TcpListener::bind(("127.0.0.1", one)).expect("the first address is free");
    assert!(!dir.path().join("net.sock").exists());
    assert!(!dir.path().join("ready.json").exists());
}

/// T-976: a door and its DNS door (UDP and TCP) at an address of another
/// process have the reason of a published port, `in-use`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_door_at_a_busy_address_is_in_use() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp_port = tcp.local_addr().unwrap().port();
    // egress-exempt: a socket of the test that holds the port.
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let udp_port = udp.local_addr().unwrap().port();
    let _unix = std::os::unix::net::UnixListener::bind(dir.path().join("d.sock")).unwrap();
    let door = |listen: &str, dns: &str| {
        format!("networks:\n  a: direct\ndoors:\n  - listen: {listen}\n    via: a\n{dns}")
    };
    let dns = |port: u16| format!("    dns: 127.0.0.1:{port}\n    dns_upstream: 192.0.2.1:53\n");
    let free = format!("unix:{}", dir.path().join("free.sock").display());
    let busy = format!("unix:{}", dir.path().join("d.sock").display());
    for (what, text) in [
        ("tcp", door(&format!("127.0.0.1:{tcp_port}"), "")),
        ("dns over udp", door(&free, &dns(udp_port))),
        ("dns over tcp", door(&free, &dns(tcp_port))),
        ("unix", door(&busy, "")),
    ] {
        let config = parse(&text).unwrap();
        let Err(err) = start(&config, Options::default(), registry()).await else {
            panic!("{what}: the start passed");
        };
        assert_eq!(
            (err.stage, err.code, err.reason),
            (Stage::Door, 69, reason::IN_USE),
            "{what}: {err}"
        );
    }
}

/// The clean stop removes the ready file and leaves the socket files (as
/// v0.4.0-beta.27); a new router starts at once and removes the stale
/// sockets. A ready file that another file replaced before the stop
/// stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_stop_removes_only_its_ready_file() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let config = parse(&text(dir.path(), &[port])).unwrap();
    let running = start(&config, with_ready(dir.path()), registry())
        .await
        .unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("ready.json")).unwrap())
            .unwrap();
    assert_eq!(doc["pid"], std::process::id());
    assert_eq!(doc["state"], "ready");
    assert_eq!(doc["guests"][0]["peer"], "none");
    assert_eq!(doc["guests"][0]["publish_listeners"][0]["bound"], true);
    assert_eq!(
        doc["guests"][0]["publish"][0],
        format!("127.0.0.1:{port}=192.168.127.2:22")
    );
    assert_eq!(running.ready_doc["identity"]["pid"], std::process::id());
    running.stop().await;
    assert!(!dir.path().join("ready.json").exists());
    for kept in ["net.sock", "r.ctl"] {
        assert!(dir.path().join(kept).exists(), "{kept}");
    }
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.contains("lock")), "{names:?}");
    let again = start(&config, with_ready(dir.path()), registry())
        .await
        .unwrap();
    let ready = dir.path().join("ready.json");
    std::fs::remove_file(&ready).unwrap();
    std::fs::write(&ready, "another file").unwrap();
    again.stop().await;
    assert_eq!(std::fs::read_to_string(&ready).unwrap(), "another file");
}

/// A router that was killed leaves its sockets and its ready file: the
/// next router removes the stale sockets and replaces the ready file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_router_starts_after_a_crash() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    let first = start(&config, with_ready(dir.path()), registry())
        .await
        .unwrap();
    // The end of a killed router: its tasks end, its files stay.
    let halted = first.router.live.halt();
    halted
        .join(tokio::time::Instant::now() + Duration::from_secs(2))
        .await;
    for g in first.router.live.guests.all() {
        g.life
            .quiet(tokio::time::Instant::now() + Duration::from_secs(2))
            .await;
    }
    let mut first = first;
    if let Some(updater) = first.updater.take() {
        updater.abort();
        let _ = updater.await;
    }
    first.servers.abort_all();
    while first.servers.join_next().await.is_some() {}
    first.stopped = true;
    drop(first);
    assert!(dir.path().join("net.sock").exists());
    assert!(dir.path().join("ready.json").exists());
    let running = start(&config, with_ready(dir.path()), registry())
        .await
        .unwrap();
    let doc = std::fs::read_to_string(dir.path().join("ready.json")).unwrap();
    assert!(
        doc.contains(&format!("\"pid\": {}", std::process::id())),
        "{doc}"
    );
    running.stop().await;
}

/// `--start-timeout`: a network that does not come up ends the start with
/// exit 75 at the stage `network`; the published port is free again, no
/// wire and no ready file stay, and a new start works at once. A router
/// that is ready runs past its deadline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_start_deadline_ends_a_stalled_start() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let config = parse(&text(dir.path(), &[port])).unwrap();
    let stall: Connector = Arc::new(|_| Ok(Arc::new(Stall) as Arc<dyn Network>));
    let opts = || Options {
        start_timeout: Some(Duration::from_secs(1)),
        ..with_ready(dir.path())
    };
    let at = Instant::now();
    let Err(err) = start(&config, opts(), stall).await else {
        panic!("the start passed");
    };
    assert!(at.elapsed() < Duration::from_secs(3));
    assert_eq!(
        (err.stage, err.code, err.reason),
        (Stage::Network, 75, reason::DEADLINE)
    );
    std::net::TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
    assert!(!dir.path().join("net.sock").exists());
    assert!(!dir.path().join("ready.json").exists());
    // A deadline that the start meets has no effect after the ready
    // signals. The digest of a large test program takes its time on a slow
    // host: the deadline is twice that time, and 2 s more.
    let hash = Instant::now();
    let _ = super::ready::Identity::of_self(0);
    let limit = hash.elapsed() * 2 + Duration::from_secs(2);
    let long = Options {
        start_timeout: Some(limit),
        ..with_ready(dir.path())
    };
    let at = Instant::now();
    let running = start(&config, long, registry()).await.unwrap();
    tokio::time::sleep(limit.saturating_sub(at.elapsed()) + Duration::from_millis(500)).await;
    assert!(dir.path().join("ready.json").exists());
    assert_eq!(
        running.router.status()["guests"][0]["publish_listeners"][0]["bound"],
        true
    );
    running.stop().await;
}

/// A ready file at the path of the wire, at the config file or in the
/// state directory is a fault of the command (78); next to the config file
/// is good.
#[test]
fn a_ready_file_in_a_kept_place_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("state")).unwrap();
    let etc = dir.path().join("etc");
    std::fs::create_dir(&etc).unwrap();
    let file = etc.join("route.yml");
    std::fs::write(&file, "x").unwrap();
    let config = parse(&text(dir.path(), &[])).unwrap();
    for ready in [
        dir.path().join("net.sock"),
        file.clone(),
        dir.path().join("state/ready.json"),
    ] {
        let err = check_ready_path(&config, Some(&file), &ready).unwrap_err();
        assert_eq!((err.stage, err.code), (Stage::Ready, 78), "{ready:?}");
    }
    check_ready_path(&config, Some(&file), &dir.path().join("ready.json")).unwrap();
    check_ready_path(&config, Some(&file), &etc.join("ready.json")).unwrap();
}

// GitHub #641: the ready document of route gives listen and listens.
#[test]
fn the_ready_document_names_the_doors() {
    let doc = super::start::with_listens(serde_json::json!({
        "doors": [{"listen": "tcp://127.0.0.1:1090"}, {"listen": "unix:/tmp/d.sock"}],
    }));
    assert_eq!(doc["listen"], "tcp://127.0.0.1:1090");
    assert_eq!(
        doc["listens"],
        serde_json::json!(["tcp://127.0.0.1:1090", "unix:/tmp/d.sock"])
    );
    let none = super::start::with_listens(serde_json::json!({"doors": []}));
    assert!(none["listen"].is_null());
    assert_eq!(none["listens"], serde_json::json!([]));
}
