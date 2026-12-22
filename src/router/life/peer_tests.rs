//! The published listeners before a peer, and the peers of a wire (P2,
//! P7): a guest with sshd on a `unix-eth:` wire ([`super::sim_guest`]).

use std::io::{Read as _, Write as _};
use std::time::Duration;

use super::sim_guest::SimGuest;
use super::start::{start, Options};
use crate::router::control::registry;
use crate::router::parse;

const BANNER: &[u8] = b"SSH-2.0-OpenSSH_9.6\r\n";

fn read_banner(stream: &mut std::net::TcpStream) -> Vec<u8> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = vec![0u8; BANNER.len()];
    stream.read_exact(&mut buf).expect("the banner within 5 s");
    buf
}

/// A connection to the published port that comes before the guest gets
/// the banner of the guest that comes later, on the same connection. A
/// TCP handshake alone does not pass: the test reads the banner. A guest
/// that leaves cuts its flows: no byte of them reaches the next guest, and
/// a new connection gets the banner of the next guest. The loopback port
/// is not on the other addresses of the host.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_before_the_guest_gets_its_banner() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = super::start_tests::free_port();
    let config = parse(&super::start_tests::text(dir.path(), &[port])).unwrap();
    let running = start(&config, Options::default(), registry())
        .await
        .unwrap();
    // The connect is done (the kernel took it) before the guest comes.
    let mut early = tokio::task::spawn_blocking(move || {
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap()
    })
    .await
    .unwrap();
    assert_eq!(running.router.status()["guests"][0]["peer"], "none");
    let wire = dir.path().join("net.sock");
    let first = SimGuest::attach(&wire, BANNER).await;
    // The banner comes within 5 s of the attach.
    early
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let got = tokio::task::spawn_blocking(move || (read_banner(&mut early), early))
        .await
        .unwrap();
    assert_eq!(got.0, BANNER);
    let mut early = got.1;
    assert_eq!(first.accepted.load(std::sync::atomic::Ordering::SeqCst), 1);
    // The guest goes, another comes.
    first.leave();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let second = SimGuest::attach(&wire, BANNER).await;
    let fresh = tokio::task::spawn_blocking(move || {
        let _ = early.write_all(b"OLD-FLOW");
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let banner = read_banner(&mut s);
        // The old flow ends: no byte of the new guest comes on it.
        early
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut buf = [0u8; 64];
        // An end (0) or a reset: no data and no wait to the time limit.
        let old = match early.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => 0,
            Err(e) => panic!("the old flow did not end: {e}"),
        };
        (banner, old)
    })
    .await
    .unwrap();
    assert_eq!(fresh.0, BANNER);
    assert_eq!(fresh.1, 0, "the old flow ends with no data");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(second.accepted.load(std::sync::atomic::Ordering::SeqCst), 1);
    let bytes = second.got.lock().unwrap().clone();
    assert!(!bytes.windows(8).any(|w| w == b"OLD-FLOW"), "{bytes:?}");
    // The loopback listener is not on another address of the host.
    if let Some(ip) = outer_address() {
        assert!(std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::new(ip, port),
            Duration::from_secs(1)
        )
        .is_err());
    }
    drop(second);
    running.stop().await;
}

/// An address of this host that is not the loopback, if it has one.
fn outer_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// The peer of a wire in the status: none at first; a peer, a peer that
/// takes its place, and its end give connected/1, connected/2 and none/3,
/// each with a new time. The pid and the published listener stay. The
/// ready file follows each change.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_peer_of_a_wire_is_in_the_status() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = super::start_tests::free_port();
    let config = parse(&super::start_tests::text(dir.path(), &[port])).unwrap();
    let running = start(
        &config,
        super::start_tests::with_ready(dir.path()),
        registry(),
    )
    .await
    .unwrap();
    let guest = || running.router.status()["guests"][0].clone();
    let g = guest();
    assert_eq!(
        (g["peer"].as_str(), g["peer_changes"].as_u64()),
        (Some("none"), Some(0))
    );
    assert!(g["last_peer_change"].is_null());
    assert!(g["publish"][0].is_string(), "the old shape stays");
    let wire = dir.path().join("net.sock");
    let wait_for = |n: u64| {
        let guest = &guest;
        async move {
            for _ in 0..200 {
                if guest()["peer_changes"] == n {
                    return guest();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("no change {n}: {}", guest());
        }
    };
    let mut last = 0;
    let a = crate::router::guest::wire::connect_seqpacket(&wire).unwrap();
    for (n, state) in [(1, "connected"), (2, "connected"), (3, "none")] {
        if n == 2 {
            let _b = crate::router::guest::wire::connect_seqpacket(&wire).unwrap();
            let g = wait_for(n).await;
            assert_eq!(g["peer"], state);
            let at = g["last_peer_change"].as_u64().unwrap();
            assert!(at >= last);
            last = at;
            drop(_b);
            continue;
        }
        let g = wait_for(n).await;
        assert_eq!(g["peer"], state, "{g}");
        let at = g["last_peer_change"].as_u64().unwrap();
        assert!(at >= last);
        last = at;
        assert_eq!(g["publish_listeners"][0]["bound"], true);
        assert_eq!(running.router.status()["pid"], std::process::id());
    }
    drop(a);
    // The ready file follows: its last write has the last state.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("ready.json")).unwrap())
            .unwrap();
    assert_eq!(doc["guests"][0]["peer_changes"], 3, "{doc}");
    assert!(doc["seq"].as_u64().unwrap() > 1);
    running.stop().await;
}
