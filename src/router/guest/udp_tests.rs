//! The tests of the UDP path of a guest wire (T-248).

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::kit::*;
use super::udp::{FAIL_HOLD, GIVES_WAY, QUEUE, SEND_LIMIT};

const DST: &str = "93.184.216.34";

async fn rig() -> (tempfile::TempDir, Rig) {
    let (dir, text) = rules_file();
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    (dir, rig)
}

async fn count(what: &str, counter: &std::sync::atomic::AtomicU64, want: u64) {
    for _ in 0..100 {
        if counter.load(Ordering::Relaxed) >= want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}: {} of {want}", counter.load(Ordering::Relaxed));
}

/// Each UDP flow goes over the way that the rules choose for its
/// destination, and the answer comes back from that destination.
#[tokio::test]
async fn guest_wire_udp_routes_by_the_rules() {
    let (_dir, rig) = rig().await;
    let mut socket = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let mut buf = vec![0u8; 2048];
    for (dst, via) in [(at(DST, 5353), &rig.a), (at("1.1.1.1", 5353), &rig.b)] {
        socket.send_to(b"query", dst).await.unwrap();
        let (n, from) = within(5, "answer", socket.recv_from(&mut buf))
            .await
            .unwrap();
        assert_eq!((&buf[..n], from), (&b"query"[..], dst));
        assert_eq!(via.udp.sent(), [(dst, b"query".to_vec())]);
    }
    // A rule that rejects: no answer, and the datagram is counted. The
    // router refuses the flow at its first datagram (E16 C3): no flow.
    socket
        .send_to(b"query", at("198.51.100.7", 5353))
        .await
        .unwrap();
    count("refused", &rig.stats().udp_refused, 1).await;
    let none = tokio::time::timeout(Duration::from_millis(300), socket.recv_from(&mut buf)).await;
    assert!(none.is_err(), "a rejected target got an answer");
    let stats = rig.stats();
    assert_eq!(stats.udp_flows.load(Ordering::Relaxed), 2);
    assert_eq!(stats.udp_up.load(Ordering::Relaxed), 2);
    assert_eq!(stats.udp_down.load(Ordering::Relaxed), 2);
    // The flow of the guest and a target keeps its way and its socket.
    socket.send_to(b"again", at(DST, 5353)).await.unwrap();
    within(5, "answer", socket.recv_from(&mut buf))
        .await
        .unwrap();
    assert_eq!(stats.udp_flows.load(Ordering::Relaxed), 2);
}

/// The Prove of T-248: a flow whose way is slow has a queue of `QUEUE`
/// datagrams. The router reads the socket of the stack at once, drops the
/// datagrams past the queue, counts them, and keeps the order of the rest.
#[tokio::test]
async fn guest_wire_udp_has_a_bounded_queue() {
    let (_dir, rig) = rig().await;
    rig.a.udp.block(true);
    let sender = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    const SENT: u32 = 500;
    for i in 0..SENT {
        sender
            .send_to(&i.to_be_bytes(), at(DST, 5353))
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let stats = rig.stats();
    assert!(rig.a.udp.sent().is_empty(), "a blocked way took a datagram");
    rig.a.udp.block(false);
    tokio::time::sleep(Duration::from_millis(800)).await;
    let got: Vec<u32> = rig
        .a
        .udp
        .sent()
        .iter()
        .map(|(_, d)| u32::from_be_bytes(d[..4].try_into().unwrap()))
        .collect();
    let dropped = stats.udp_queue_dropped.load(Ordering::Relaxed);
    // The queue, and the datagram in the hand of the flow.
    assert!(
        got.len() <= QUEUE + 1,
        "the queue did not bound: {}",
        got.len()
    );
    assert!(
        got.len() >= QUEUE,
        "the queue lost datagrams it could keep: {}",
        got.len()
    );
    assert!(dropped > 0, "no datagram counted");
    assert!(got.windows(2).all(|w| w[0] < w[1]), "the order changed");
    // Each datagram is in the way, in a counter of the router, or in a counter
    // of the stack (`stack_udp_rx_dropped`, PodUtils/podnet#464, ask 3).
    let in_stack = stats.stack_udp_rx_dropped.load(Ordering::Relaxed);
    assert_eq!(
        u64::from(SENT),
        got.len() as u64 + dropped + in_stack,
        "way {} + router {dropped} + stack {in_stack}",
        got.len()
    );
}

/// E38 #4, E39 #2: a way that does not end a send in `SEND_LIMIT`, or the
/// open of the socket of a flow to an address in the open limit of the
/// guest, frees the flow: its socket and its place in the share of its
/// source go back (after `FAIL_HOLD` for a failed open, as for each failure
/// for now), and a new flow of that source opens on another way. While the
/// stalled flow holds the only place, a second flow is refused. The stalled
/// datagram never goes out, and it is counted.
#[tokio::test]
async fn guest_wire_udp_a_stalled_way_frees_its_flow() {
    let open_limit = Duration::from_secs(1);
    // The stall, the time until the place is free, the counter of the
    // stalled datagram, and the flows that opened.
    let rows = [
        ("send", SEND_LIMIT, "dropped", 2),
        ("open", open_limit + FAIL_HOLD, "udp_refused", 1),
    ];
    for (stall, free_after, counter, flows) in rows {
        let (_dir, text) = rules_file();
        let text = format!("{text}    source_udp_flows: 1\n");
        let a = match stall {
            "send" => Fake::new("A"),
            _ => Fake::hanging_udp("A"),
        };
        let rig = Rig::new(&text, a, Fake::new("B")).await;
        rig.a.udp.block(stall == "send");
        rig.router.guests[0].set_open_limit(open_limit);
        let mut socket = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
        socket.send_to(b"stalled", at(DST, 5353)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let stats = rig.stats();
        socket.send_to(b"refused", at(DST, 5354)).await.unwrap();
        count("share_refused", &stats.share_refused, 1).await;
        tokio::time::sleep(free_after + Duration::from_secs(1)).await;
        let json = stats.json();
        let stalled = (json["dropped"].as_u64(), json["udp_refused"].as_u64());
        let want = match counter {
            "dropped" => (Some(1), Some(0)),
            _ => (Some(0), Some(1)),
        };
        assert_eq!(stalled, want, "{stall}: dropped, udp_refused");
        // The place is free: a flow to a destination of the way `b`.
        let fresh = at("1.1.1.1", 5355);
        socket.send_to(b"fresh", fresh).await.unwrap();
        let mut buf = vec![0u8; 64];
        let (n, from) = within(5, stall, socket.recv_from(&mut buf)).await.unwrap();
        assert_eq!((&buf[..n], from), (&b"fresh"[..], fresh), "{stall}");
        assert!(
            rig.a.udp.sent().is_empty(),
            "{stall}: the stalled datagram went out"
        );
        assert_eq!(rig.b.udp.sent(), [(fresh, b"fresh".to_vec())], "{stall}");
        let json = stats.json();
        assert_eq!(json["share_refused"].as_u64(), Some(1), "{stall}");
        assert_eq!(json["udp_flows"].as_u64(), Some(flows), "{stall}");
    }
}

/// IPv4 fragmentation (the features of `smoltcp` in `Cargo.toml`) carries a
/// datagram over the MTU, up and down, to 65507 bytes. A datagram to the
/// guest over that size is dropped and counted.
#[tokio::test]
async fn guest_wire_udp_carries_a_datagram_over_the_mtu() {
    let (_dir, rig) = rig().await;
    let mut socket = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let dst = at(DST, 5353);
    let mut buf = vec![0u8; 70000];
    // 1472 is the largest payload without fragmentation at the MTU 1500.
    for size in [1472usize, 1473, 4000, 65507] {
        let payload: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        socket.send_to(&payload, dst).await.unwrap();
        let (n, from) = within(10, &format!("echo of {size}"), socket.recv_from(&mut buf))
            .await
            .unwrap();
        assert_eq!(from, dst);
        assert!(
            buf[..n] == payload[..],
            "{size} bytes changed ({n} came back)"
        );
    }
    assert_eq!(rig.stats().udp_oversize.load(Ordering::Relaxed), 0);
    rig.a.udp.arrive(dst, vec![7u8; 65507 + 13]);
    count("oversize", &rig.stats().udp_oversize, 1).await;
    let none = tokio::time::timeout(Duration::from_millis(500), socket.recv_from(&mut buf)).await;
    assert!(none.is_err(), "an oversized datagram reached the guest");
}

/// A source of the guest has at most its share of the UDP flows: a new
/// flow over the share is refused and counted (T-345).
#[tokio::test]
async fn guest_wire_udp_a_source_has_at_most_its_share_of_flows() {
    let (_dir, text) = rules_file();
    let text = format!("{text}    udp_flows: 8\n    source_udp_flows: 2\n");
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    let status = rig.router.guests[0].status();
    assert_eq!(status["flows"]["udp"], 8, "{status}");
    assert_eq!(status["flows"]["udp_share"], 2, "{status}");
    assert_eq!(status["flows"]["tcp_share"], 2048, "{status}");
    let mut socket = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let mut buf = vec![0u8; 2048];
    for dst in [at(DST, 1), at(DST, 2)] {
        socket.send_to(b"query", dst).await.unwrap();
        within(5, "answer", socket.recv_from(&mut buf))
            .await
            .unwrap();
    }
    socket.send_to(b"query", at(DST, 3)).await.unwrap();
    count("share", &rig.stats().share_refused, 1).await;
    let none = tokio::time::timeout(Duration::from_millis(300), socket.recv_from(&mut buf)).await;
    assert!(none.is_err(), "a flow over the share got an answer");
    assert_eq!(rig.stats().udp_flows.load(Ordering::Relaxed), 2);
}

/// The log gets one line for each group in each interval, not one line for
/// each refused flow (T-345).
#[test]
fn guest_wire_share_logs_one_line_for_each_group_in_each_interval() {
    use super::share::{BySource, FlowLimits, Kind, Shares, LOG_EVERY};
    let shares = Shares::new(std::sync::Arc::new(BySource), FlowLimits::default());
    let start = std::time::Instant::now();
    let lines = (0..1000)
        .filter(|_| shares.refused(7, Kind::Tcp, start))
        .count();
    assert_eq!(lines, 1);
    assert!(shares.refused(8, Kind::Udp, start), "another group");
    assert!(!shares.refused(7, Kind::Tcp, start + LOG_EVERY / 2));
    assert!(shares.refused(7, Kind::Tcp, start + LOG_EVERY));
    // The defaults and the checks of the limits.
    let two = FlowLimits::with(None, None, None, None, 2).unwrap();
    assert_eq!(
        (two.tcp, two.udp, two.tcp_share, two.udp_share),
        (2048, 512, 1024, 256)
    );
    let many = FlowLimits::with(None, None, None, None, 1000).unwrap();
    assert_eq!((many.tcp_share, many.udp_share), (64, 16));
    let small = FlowLimits::with(Some(10), Some(4), None, None, 3).unwrap();
    assert_eq!((small.tcp_share, small.udp_share), (10, 4));
    assert!(FlowLimits::with(Some(0), None, None, None, 1).is_err());
    assert!(FlowLimits::with(Some(100_000), None, None, None, 1).is_err());
    assert!(FlowLimits::with(Some(10), None, Some(11), None, 1).is_err());
}

/// A full table takes a new flow: the one that is silent for the longest time
/// gives way. A flow with datagrams keeps its place. `udp_open` counts the
/// places, and `udp_flows` only grows.
#[tokio::test]
async fn a_full_table_takes_the_place_of_a_silent_flow() {
    let (_dir, text) = rules_file();
    let text = format!("{text}    udp_flows: 4\n");
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    let stat = |key: &str| rig.stats().json()[key].as_u64().unwrap();
    let mut buf = vec![0u8; 2048];
    let mut flows = Vec::new();
    for port in 0..4 {
        flows.push(rig.guest.bind_udp(at(GUEST, 40000 + port)).await.unwrap());
    }
    for flow in &mut flows {
        flow.send_to(b"one", at(DST, 5353)).await.unwrap();
        let answer = within(5, "answer", flow.recv_from(&mut buf)).await;
        answer.unwrap();
    }
    // Each place has a flow with a datagram of now: a new one is refused.
    let new = rig.guest.bind_udp(at(GUEST, 41000)).await.unwrap();
    new.send_to(b"new", at(DST, 5353)).await.unwrap();
    count("refused", &rig.stats().udp_refused, 1).await;
    assert_eq!((stat("udp_open"), stat("udp_flows")), (4, 4));

    tokio::time::sleep(GIVES_WAY + Duration::from_millis(100)).await;
    flows[0].send_to(b"two", at(DST, 5353)).await.unwrap();
    let answer = within(5, "answer", flows[0].recv_from(&mut buf)).await;
    answer.unwrap();
    for port in 0..3 {
        let mut new = rig.guest.bind_udp(at(GUEST, 42000 + port)).await.unwrap();
        new.send_to(b"new", at(DST, 5353)).await.unwrap();
        let answer = within(5, "an answer for a new flow", new.recv_from(&mut buf)).await;
        answer.unwrap();
        assert_eq!(stat("udp_open"), 4);
    }
    // The flow with the datagram kept its place, and its socket.
    flows[0].send_to(b"three", at(DST, 5353)).await.unwrap();
    let answer = within(5, "answer", flows[0].recv_from(&mut buf)).await;
    answer.unwrap();
    assert_eq!((stat("udp_open"), stat("udp_flows")), (4, 7));
    assert_eq!(rig.stats().udp_refused.load(Ordering::Relaxed), 1);
}
