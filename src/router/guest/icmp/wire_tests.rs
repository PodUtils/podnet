//! E19: the boundaries of the answers of the router on the wire of its
//! guest: the address of the gateway, a full table of holds, packets that
//! get no error, the budget of the echo, a new peer, and UDP of a group and
//! of the way of the process.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pod_hold::packet::ipv4_checksum;
use podnet_netns::dns;

use super::super::icmp_tests::{
    icmp_count, ip, ping, raw, tcp, udp, NoUdp, FAR, GW, ME, NO_UDP, RULES,
};
use super::super::kit::{names, within, Fake};
use super::super::policy::{GuestNets, Keys, Pass, Policy};
use super::super::wire::{connect_seqpacket, seqpacket_pair, Opened, PacketFd, PACKET_MAX};
use super::{Budget, State, ECHO_BURST, FAIL_HOLD, HELD_MAX};
use crate::network::{Health, Way};
use crate::router::{parse, Router};

/// The packet with its header checksum made again.
fn fixed(mut p: Vec<u8>) -> Vec<u8> {
    let ihl = usize::from(p[0] & 0x0f) * 4;
    p[10..12].copy_from_slice(&[0, 0]);
    let c = ipv4_checksum(&p[..ihl]);
    p[10..12].copy_from_slice(&c.to_be_bytes());
    p
}

/// E19 #1: the address of the router comes before the fake-IP DNS. A file
/// whose net holds fake addresses is refused with `dns: fake`. A policy
/// whose net is in the pool (a file before this check) keeps the gateway
/// for the pinhole and refuses its other ports, also when the DNS gave the
/// address of the gateway to a name.
#[test]
fn gateway_owns_its_address_before_the_fake_dns() {
    let file = |net: &str, dns: &str| {
        format!(
            "networks:\n  a: direct\nguests:\n  - wire: unix:/x\n    net: {net}\n    via: a\n    dns: {dns}\n    host_gateway:\n      - gw.pod.internal:4000=unix:/run/gw.sock\n"
        )
    };
    for net in ["198.18.0.0/24", "198.19.7.0/24", "198.0.0.0/8"] {
        let err = format!("{:#}", parse(&file(net, "fake")).expect_err(net));
        assert!(err.contains("holds addresses of the fake-IP DNS"), "{err}");
    }
    parse(&file("198.18.0.0/24", "off")).unwrap();
    let config = parse(&file("10.66.0.0/24", "fake"))
        .unwrap()
        .guests
        .remove(0);
    let keys = Keys::parse("guests[0]", &config).unwrap();
    let gateway = Ipv4Addr::new(198, 18, 0, 1);
    for mapped in [false, true] {
        let net = "198.18.0.0/24".parse().unwrap();
        let policy = Policy::new(keys.clone(), net, Arc::new(GuestNets::default()));
        if mapped {
            let given = (0..8).any(|i| {
                let query = dns::build_query(7, &format!("n{i}.example"), dns::TYPE_A).unwrap();
                let answer = policy.answer(&query).unwrap();
                dns::parse_answers(&answer).unwrap_or_default().first()
                    == Some(&IpAddr::V4(gateway))
            });
            assert!(given, "the DNS gave the gateway to a name");
        }
        let hole = policy.tcp(gateway, 4000);
        assert!(
            matches!(&hole, Ok(Pass::Pinhole(p)) if p == std::path::Path::new("/run/gw.sock")),
            "mapped {mapped}: {hole:?}"
        );
        for refused in [
            policy.tcp(gateway, 8080).err(),
            policy.udp(gateway, 443).err(),
        ] {
            let text = refused.expect("refused").text().to_string();
            assert!(text.contains("guest:gateway"), "mapped {mapped}: {text}");
        }
    }
}

/// E19 #4: a full table of holds means no error: a flow that the table
/// cannot hold gets none, also after the budget refills; the table frees in
/// the order of its holds, and another guest keeps its own table.
#[test]
fn a_full_hold_table_sends_no_error() {
    let t0 = Instant::now();
    let flow = |n: u32| {
        let dst = Ipv4Addr::from(u32::from(Ipv4Addr::from(NO_UDP)) + n / 60000);
        (Ipv4Addr::from(ME), (n % 60000) as u16 + 1, dst, 443)
    };
    let mut one = State::new(Budget::new(2, 1), Budget::new(2, 1));
    let sent = (0..HELD_MAX as u32)
        .filter(|n| one.refused(flow(*n), t0))
        .count();
    assert_eq!((sent, one.holds.len()), (2, HELD_MAX));
    let over = flow(HELD_MAX as u32);
    for s in 0..4 {
        let now = t0 + Duration::from_secs(s);
        assert!(!one.refused(over, now), "no error at {s} s");
    }
    assert!(one.errors.ready(t0 + Duration::from_secs(4)), "tokens wait");
    let later = t0 + FAIL_HOLD;
    assert!(one.refused(over, later), "the holds ended");
    assert_eq!(one.holds.len(), 1);
    let mut two = State::new(Budget::new(2, 1), Budget::new(2, 1));
    assert!(two.refused(flow(0), t0), "another guest");
}

/// E19 #5, #6: packets that get no error, with a control that gets one: a
/// header checksum that is wrong, a UDP length past the packet, the first
/// fragment, the network and broadcast addresses of the net of another
/// guest. A refusal with no error holds nothing: the same flow, well
/// formed, gets its error. The longest header gets an exact quote with no
/// padding. A SYN to a closed port of the router from the network address,
/// the broadcast address or the address of the gateway gets no RST.
#[tokio::test]
async fn malformed_and_broadcast_packets_get_no_error() {
    let rig = raw("").await;
    let good = |sport: u16| udp(ME, sport, NO_UDP, 443, b"quic initial");
    let mut bad_sum = good(44001);
    bad_sum[10] ^= 1;
    let mut long = good(44002);
    long[24..26].copy_from_slice(&200u16.to_be_bytes());
    let mut first = good(44003);
    first[6] = 0x20;
    let silent = [
        ("a header checksum that is wrong", bad_sum, Some(44001)),
        ("a UDP length past the packet", long, Some(44002)),
        ("the first fragment", fixed(first), Some(44003)),
        (
            "the broadcast of the net of another guest",
            udp(ME, 44004, [10, 68, 0, 255], 443, b"x"),
            None,
        ),
        (
            "the network of the net of another guest",
            udp(ME, 44005, [10, 68, 0, 0], 443, b"x"),
            None,
        ),
    ];
    for (what, packet, again) in &silent {
        rig.send(0, packet).await;
        assert_eq!(icmp_count(&rig.got(0, 300).await), 0, "{what}");
        if let Some(sport) = again {
            rig.send(0, &good(*sport)).await;
            let (error, _) = rig.first(0).await;
            assert_eq!((error[20], error[21]), (3, 3), "{what}: no hold");
        }
    }
    // A host of the net of another guest: the policy refuses it (code 13).
    rig.send(0, &udp(ME, 44006, [10, 68, 0, 9], 443, b"x"))
        .await;
    let (error, _) = rig.first(0).await;
    assert_eq!((error[20], error[21]), (3, 13));
    // The longest header (60 bytes), with padding after the packet.
    let mut padded = ip(
        17,
        ME,
        NO_UDP,
        &[1; 40],
        &udp(ME, 44007, NO_UDP, 443, b"x")[20..],
    );
    padded.extend_from_slice(&[0xee; 8]);
    rig.send(0, &padded).await;
    let (error, _) = rig.first(0).await;
    assert_eq!(error.len(), 20 + 8 + 68);
    assert_eq!(&error[28..], &padded[..68], "the exact quote");
    for src in [[10, 66, 0, 0], [10, 66, 0, 255], GW] {
        rig.send(0, &tcp(src, 40000, GW, 8080, 0x02, 41)).await;
    }
    assert!(
        rig.got(0, 300).await.is_empty(),
        "a RST to a source that is no host"
    );
    rig.send(0, &tcp(ME, 40000, GW, 8080, 0x02, 41)).await;
    let (rst, _) = rig.first(0).await;
    assert_eq!(rst[33], 0x14, "the control gets its RST");
}

/// E19 #7, #10: a ping that gets no reply takes no token of the budget; a
/// reply fits the MTU of the wire (1500): the largest ping gets its reply,
/// a larger one gets none.
#[tokio::test]
async fn echo_takes_no_token_for_a_packet_that_gets_no_reply() {
    let rig = raw("").await;
    let full = ping(ME, GW, 3, 1, &vec![7u8; 1500 - 28]);
    rig.send(0, &full).await;
    let (reply, _) = rig.first(0).await;
    assert_eq!(reply.len(), 1500);
    assert_eq!(&reply[4..8], &[0, 0, 0x40, 0], "ID 0, DF");
    rig.send(0, &ping(ME, GW, 3, 2, &vec![7u8; 1501 - 28]))
        .await;
    assert!(rig.got(0, 300).await.is_empty(), "a reply over the MTU");
    for seq in 0..2 * ECHO_BURST as u16 {
        let mut bad = ping(ME, GW, 4, seq, b"bad");
        bad[24] ^= 0xff;
        rig.send(0, &bad).await;
    }
    for seq in 0..ECHO_BURST as u16 - 1 {
        rig.send(0, &ping(ME, GW, 5, seq, b"good")).await;
    }
    let replies = icmp_count(&rig.got(0, 500).await);
    assert_eq!(
        replies,
        ECHO_BURST as usize - 1,
        "the bad pings took tokens"
    );
}

/// E19, peer replacement: a new peer of a `unix:` wire gets no packet that
/// the router made for the old peer, and the hold of the old peer does not
/// keep its error from the new one.
#[tokio::test]
async fn a_new_peer_gets_no_old_packet_and_no_old_hold() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, RULES).unwrap();
    let path = dir.path().join("g.sock");
    let text = format!(
        "networks:\n  a: direct\n  p: direct\nguests:\n  - wire: unix:{}\n    net: 10.66.0.0/24\n    via: a\n    rules: {}\n",
        path.display(),
        rules.display()
    );
    let p = Arc::new(NoUdp {
        inner: Fake::new("P"),
        opens: AtomicUsize::new(0),
    });
    let ways = HashMap::from([
        ("a".to_string(), Fake::new("A").way()),
        ("p".to_string(), Way::destination(p.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let opened = router.guests[0].open(false).unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(router.guests[0].clone().serve_with(opened, policy));
    let refused = udp(ME, 45000, NO_UDP, 443, b"x");
    let old = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
    old.send(&refused).await.unwrap();
    let mut buf = vec![0u8; PACKET_MAX];
    within(5, "the error of the old peer", old.recv(&mut buf))
        .await
        .unwrap();
    assert_eq!((buf[9], buf[20]), (1, 3));
    // The old peer reads no more: its echo replies wait.
    for seq in 0..40 {
        old.send(&ping(ME, GW, 6, seq, &[9u8; 1000])).await.unwrap();
    }
    let new = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
    new.send(&refused).await.unwrap();
    let mut got = Vec::new();
    let end = tokio::time::Instant::now() + Duration::from_millis(800);
    while let Ok(n) = tokio::time::timeout_at(end, new.recv(&mut buf)).await {
        got.push(buf[..n.unwrap()].to_vec());
    }
    assert_eq!(got.len(), 1, "one packet: the error of the new peer");
    assert_eq!((got[0][20], got[0][21]), (3, 3));
    assert_eq!(&got[0][28 + 20..28 + 22], &45000u16.to_be_bytes());
    served.abort();
}

/// E19 #2, #9 on the wire: the real rules of a guest send a /24 to a
/// `protect` group of WARP and a proxy, with a healthy default way. With
/// WARP down, a flow gets neither the default nor the proxy; WARP back, a
/// new flow works. A pin on the proxy refuses UDP at once (code 3); a pin
/// on WARP in probation takes the flow.
#[tokio::test]
async fn udp_group_stays_in_policy_on_the_wire() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, "cidr:203.0.113.0/24=g\n").unwrap();
    let text = format!(
        "networks:\n  a: direct\n  w: direct\n  p: direct\ngroups:\n  g: w*1,p*1\npolicies:\n  g: protect\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    rules: {}\n",
        rules.display()
    );
    let (a, w) = (Fake::new("A"), Fake::new("W"));
    let p = Arc::new(NoUdp {
        inner: Fake::new("P"),
        opens: AtomicUsize::new(0),
    });
    let ways = HashMap::from([
        ("a".to_string(), a.way()),
        ("w".to_string(), w.way()),
        ("p".to_string(), Way::destination(p.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    router.guests[0].set_resolver(names());
    let group = router
        .groups
        .iter()
        .find(|(n, _)| n == "g")
        .unwrap()
        .1
        .clone();
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(
        router.guests[0]
            .clone()
            .serve_with(Opened::Packets(near), policy),
    );
    let wire = PacketFd::new(far).unwrap();
    let mut buf = vec![0u8; PACKET_MAX];
    let mut answer = async |sport: u16| {
        wire.send(&udp(ME, sport, NO_UDP, 443, b"x")).await.unwrap();
        match tokio::time::timeout(Duration::from_millis(500), wire.recv(&mut buf)).await {
            Ok(n) => Some(buf[..n.unwrap()].to_vec()),
            Err(_) => None,
        }
    };
    let echo = answer(46000).await.expect("WARP carries UDP");
    assert_eq!(echo[9], 17);
    group.set_health(0, Health::Down);
    assert_eq!(
        answer(46001).await,
        None,
        "silent: the kill switch is for now"
    );
    group.set_health(0, Health::Up);
    assert_eq!(answer(46002).await.map(|p| p[9]), Some(17), "WARP is back");
    group.pin(Some("p")).unwrap();
    let error = answer(46003).await.expect("a pin with no UDP");
    assert_eq!((error[9], error[20], error[21]), (1, 3, 3));
    group.set_health(0, Health::Probation);
    group.pin(Some("w")).unwrap();
    assert_eq!(
        answer(46004).await.map(|p| p[9]),
        Some(17),
        "a pin in probation"
    );
    assert_eq!(w.udp.sent().len(), 3);
    assert!(a.udp.sent().is_empty(), "the default way took no datagram");
    assert_eq!(
        p.opens.load(Ordering::Relaxed),
        0,
        "the proxy opened no socket"
    );
    served.abort();
}

/// E19 #3 on the wire: the real way of the process behind a proxy, in a
/// `protect` group that prefers it 9 to 1: 200 UDP flows of the guest all
/// take WARP.
#[tokio::test]
async fn real_process_with_a_proxy_gives_udp_to_warp() {
    let vars = HashMap::from([("HTTPS_PROXY".to_string(), "http://127.0.0.1:9".to_string())]);
    let get = move |name: &str| vars.get(name).map(std::ffi::OsString::from);
    let tls = crate::trust::context().clone();
    let process = crate::egress::process_with(&get, tls, crate::trust::ws_trust());
    let w = Fake::new("W");
    let ways = HashMap::from([
        ("p".to_string(), Way::destination(process)),
        ("w".to_string(), w.way()),
    ]);
    let text = "networks:\n  p: process\n  w: direct\ngroups:\n  g: p*9,w*1\npolicies:\n  g: protect\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: g\n";
    let router = Router::build(&parse(text).unwrap(), ways).unwrap();
    router.guests[0].set_resolver(names());
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(
        router.guests[0]
            .clone()
            .serve_with(Opened::Packets(near), policy),
    );
    let wire = PacketFd::new(far).unwrap();
    // In rounds of 50: the backlog of one port of the stack holds fewer
    // than 200 datagrams of a burst. Each flow goes out on WARP (its echo
    // can meet the full reply queue of the port, so the test counts what
    // WARP took).
    for round in 0..4u16 {
        for sport in 47000 + 50 * round..47050 + 50 * round {
            wire.send(&udp(ME, sport, FAR, 443, b"q")).await.unwrap();
        }
        let want = 50 * (usize::from(round) + 1);
        for _ in 0..100 {
            if w.udp.sent().len() >= want {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(w.udp.sent().len(), want, "round {round}");
    }
    let mut buf = vec![0u8; PACKET_MAX];
    let end = tokio::time::Instant::now() + Duration::from_millis(500);
    while let Ok(n) = tokio::time::timeout_at(end, wire.recv(&mut buf)).await {
        assert!(n.unwrap() > 20 && buf[9] == 17, "a UDP reply, no error");
    }
    assert_eq!(w.udp.sent().len(), 200);
    served.abort();
}

/// E19 #6: a frame of a `veth:` or `unix-eth:` wire that carries IPv4 to a
/// broadcast or multicast MAC address is dropped before the Ethernet header
/// goes; the same packet to the MAC address of the gateway goes on.
#[test]
fn a_frame_to_a_group_mac_is_dropped() {
    use super::super::veth::{Frames, Take};
    use pod_hold::netns::GATEWAY_MAC;
    let frames = Frames::new("10.66.0.0/24".parse().unwrap());
    let packet = udp(ME, 44100, NO_UDP, 443, b"x");
    let frame = |dst: [u8; 6]| {
        let mut f = dst.to_vec();
        f.extend_from_slice(&[2, 0, 0, 0, 0, 4, 0x08, 0x00]);
        f.extend_from_slice(&packet);
        f
    };
    let mut out = vec![0u8; PACKET_MAX];
    for dst in [
        [0xff; 6],
        [0x01, 0, 0x5e, 0, 0, 1],
        [0x33, 0x33, 0, 0, 0, 1],
    ] {
        assert!(
            matches!(frames.take(&frame(dst), &mut out), Take::Drop),
            "{dst:x?}"
        );
    }
    let taken = frames.take(&frame(GATEWAY_MAC), &mut out);
    assert!(matches!(taken, Take::Packet(n) if n == packet.len()));
}

/// A way whose UDP opens wait for a gate and then refuse by a policy (a
/// rule of the way changed after the pump admitted the flow).
struct LateRefusal {
    gate: tokio::sync::Notify,
    opens: AtomicUsize,
}

impl crate::network::Dial for LateRefusal {
    fn label(&self) -> String {
        "late".into()
    }

    fn dial<'a>(
        &'a self,
        _target: &'a crate::network::Target,
        _deadline: tokio::time::Instant,
    ) -> crate::network::BoxFuture<'a, Result<crate::network::Connected, crate::network::Failure>>
    {
        Box::pin(async move { Err(self.refusal()) })
    }

    fn datagrams<'a>(
        &'a self,
    ) -> crate::network::BoxFuture<
        'a,
        Result<Arc<dyn crate::network::Datagrams>, crate::network::Failure>,
    > {
        Box::pin(async move {
            let n = self.opens.fetch_add(1, Ordering::Relaxed) + 1;
            self.gate.notified().await;
            // The first open refuses by a policy, each later one finds no
            // UDP: the error says which open ended.
            match n {
                1 => Err(self.refusal()),
                _ => Err(crate::network::Failure::new(
                    crate::network::Stage::Connect,
                    crate::network::Class::Unsupported,
                    "the way carries no UDP now",
                )),
            }
        })
    }
}

impl LateRefusal {
    fn refusal(&self) -> crate::network::Failure {
        crate::network::Failure::new(
            crate::network::Stage::Connect,
            crate::network::Class::Policy,
            "a rule of the way refuses the flow",
        )
    }
}

/// E25 #4, E26 #4: the late result of an open belongs to the peer whose
/// datagram started it. The old peer starts an open that waits; a new peer
/// takes the wire (the old open is cancelled) and sends the same flow, whose
/// open waits too. The gate opens. The new peer gets one error: code 3, the
/// result of its own open (the old open would give code 13), with the quote
/// of its own datagram (its IP ID). The old peer gets nothing.
#[tokio::test]
async fn a_late_result_goes_only_to_its_own_peer() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, "cidr:203.0.113.0/24=late\n").unwrap();
    let path = dir.path().join("g.sock");
    let text = format!(
        "networks:\n  a: direct\n  late: direct\nguests:\n  - wire: unix:{}\n    net: 10.66.0.0/24\n    via: a\n    rules: {}\n",
        path.display(),
        rules.display()
    );
    let late = Arc::new(LateRefusal {
        gate: tokio::sync::Notify::new(),
        opens: AtomicUsize::new(0),
    });
    let ways = HashMap::from([
        ("a".to_string(), Fake::new("A").way()),
        ("late".to_string(), Way::destination(late.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let opened = router.guests[0].open(false).unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(router.guests[0].clone().serve_with(opened, policy));
    let datagram = |id: u16| {
        let mut p = udp(ME, 48000, NO_UDP, 443, b"x");
        p[4..6].copy_from_slice(&id.to_be_bytes());
        fixed(p)
    };
    let opens = |n: usize| {
        let late = late.clone();
        async move {
            for _ in 0..200 {
                if late.opens.load(Ordering::Relaxed) >= n {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("{n} opens did not start");
        }
    };
    let old = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
    old.send(&datagram(0x1111)).await.unwrap();
    opens(1).await;
    let new = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
    // The router takes the new peer when it connects.
    new.send(&datagram(0x2222)).await.unwrap();
    opens(2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    late.gate.notify_waiters();
    let mut buf = vec![0u8; PACKET_MAX];
    let mut got = Vec::new();
    let end = tokio::time::Instant::now() + Duration::from_millis(800);
    while let Ok(n) = tokio::time::timeout_at(end, new.recv(&mut buf)).await {
        got.push(buf[..n.unwrap()].to_vec());
    }
    assert_eq!(got.len(), 1, "one error for the new peer");
    assert_eq!(
        (got[0][20], got[0][21]),
        (3, 3),
        "the result of its own open"
    );
    assert_eq!(
        &got[0][28 + 4..28 + 6],
        &[0x22, 0x22],
        "the quote of its own datagram"
    );
    let none = tokio::time::timeout(Duration::from_millis(300), old.recv(&mut buf)).await;
    assert!(
        none.is_err() || matches!(none, Ok(Ok(0)) | Ok(Err(_))),
        "the old peer got a packet"
    );
    assert_eq!(
        router.guests[0].stats.json()["udp_flows"],
        0,
        "a refused flow is no flow"
    );
    served.abort();
}

/// A way for the handoff test. Open 0 waits for a gate that never opens,
/// and counts its end in `dropped`; each later open opens at once. Each
/// open has a socket of its own ([`super::super::kit::Loop`]), kept in
/// `loops` in the order of the opens.
struct LateOpen {
    gate: tokio::sync::Notify,
    opens: AtomicUsize,
    dropped: AtomicUsize,
    loops: std::sync::Mutex<Vec<Arc<super::super::kit::Loop>>>,
}

/// Counts the end of the future that holds it.
struct Mark<'a>(&'a AtomicUsize);

impl Drop for Mark<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl crate::network::Dial for LateOpen {
    fn label(&self) -> String {
        "late-open".into()
    }

    fn dial<'a>(
        &'a self,
        _target: &'a crate::network::Target,
        _deadline: tokio::time::Instant,
    ) -> crate::network::BoxFuture<'a, Result<crate::network::Connected, crate::network::Failure>>
    {
        Box::pin(async move {
            Err(crate::network::Failure::new(
                crate::network::Stage::Connect,
                crate::network::Class::Unavailable,
                "no TCP",
            ))
        })
    }

    fn datagrams<'a>(
        &'a self,
    ) -> crate::network::BoxFuture<
        'a,
        Result<Arc<dyn crate::network::Datagrams>, crate::network::Failure>,
    > {
        Box::pin(async move {
            let n = self.opens.fetch_add(1, Ordering::Relaxed);
            let socket = super::super::kit::Loop::new(false);
            self.loops.lock().unwrap().push(socket.clone());
            if n == 0 {
                let _mark = Mark(&self.dropped);
                self.gate.notified().await;
            }
            Ok(socket as Arc<dyn crate::network::Datagrams>)
        })
    }
}

/// E29 #4: a new peer gets a new UDP state, and the old one drops at once.
/// The guest has two flows (`udp_flows: 2`). The old peer holds both: an
/// open that waits forever, and a flow whose send waits on a blocked
/// socket. The new peer sends two flows at once, with no retry: both open,
/// from the full pool of the new state. The old open and the old send are
/// cancelled (the open ends; no task holds the old socket), and no old
/// byte goes out, also when the old socket and the old gate open late.
#[tokio::test]
async fn a_handoff_ends_the_old_peer_before_the_new_one_starts() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, "cidr:203.0.113.0/24=late\n").unwrap();
    let path = dir.path().join("g.sock");
    let text = format!(
        "networks:\n  a: direct\n  late: direct\nguests:\n  - wire: unix:{}\n    net: 10.66.0.0/24\n    via: a\n    rules: {}\n    udp_flows: 2\n",
        path.display(),
        rules.display()
    );
    let late = Arc::new(LateOpen {
        gate: tokio::sync::Notify::new(),
        opens: AtomicUsize::new(0),
        dropped: AtomicUsize::new(0),
        loops: std::sync::Mutex::new(Vec::new()),
    });
    let ways = HashMap::from([
        ("a".to_string(), Fake::new("A").way()),
        ("late".to_string(), Way::destination(late.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let opened = router.guests[0].open(false).unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(router.guests[0].clone().serve_with(opened, policy));
    let loops = || late.loops.lock().unwrap().clone();
    let sent = |i: usize| -> Vec<Vec<u8>> {
        loops()
            .get(i)
            .map(|l| l.sent().into_iter().map(|(_, d)| d).collect())
            .unwrap_or_default()
    };
    async fn until(what: &str, done: impl Fn() -> bool) {
        for _ in 0..300 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{what}");
    }
    let old = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
    old.send(&udp(ME, 49000, NO_UDP, 443, b"old0"))
        .await
        .unwrap();
    until("the old open waits", || {
        late.opens.load(Ordering::Relaxed) == 1
    })
    .await;
    old.send(&udp(ME, 49001, NO_UDP, 443, b"old1"))
        .await
        .unwrap();
    until("the old flow sends", || sent(1) == [b"old1".to_vec()]).await;
    // The old flow's next send waits on its blocked socket.
    loops()[1].block(true);
    old.send(&udp(ME, 49001, NO_UDP, 443, b"old1-late"))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let new = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
    new.send(&udp(ME, 49002, NO_UDP, 443, b"new-a"))
        .await
        .unwrap();
    new.send(&udp(ME, 49003, NO_UDP, 443, b"new-b"))
        .await
        .unwrap();
    until("both flows of the new peer open", || {
        late.opens.load(Ordering::Relaxed) == 4
    })
    .await;
    until("the old open is cancelled", || {
        late.dropped.load(Ordering::Relaxed) == 1
    })
    .await;
    until("no task of the old peer holds its socket", || {
        Arc::strong_count(&loops()[1]) == 2
    })
    .await;
    // The old socket and the old gate open late: nothing old goes out.
    loops()[1].block(false);
    late.gate.notify_waiters();
    until("the new peer sends", || sent(2).len() + sent(3).len() == 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(sent(1), [b"old1".to_vec()], "an old byte went out");
    let mut news = [sent(2), sent(3)].concat();
    news.sort();
    assert_eq!(news, [b"new-a".to_vec(), b"new-b".to_vec()]);
    let stats = router.guests[0].stats.json();
    assert_eq!(stats["share_refused"], 0, "{stats}");
    served.abort();
}

/// E30 #1: a late error goes only with the datagram that the router
/// admitted, by its id. A flow whose first datagram reached its port with
/// no admission (here: its first datagram came in two fragments, which
/// get no quote) gets no error when its open refuses late. A flow whose
/// admitted datagram went to its port gets its error, with the quote of
/// that datagram (its IP ID).
#[tokio::test]
async fn a_late_error_goes_only_with_its_admitted_datagram() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, "cidr:203.0.113.0/24=late\n").unwrap();
    let text = format!(
        "networks:\n  a: direct\n  late: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    rules: {}\n",
        rules.display()
    );
    let late = Arc::new(LateRefusal {
        gate: tokio::sync::Notify::new(),
        opens: AtomicUsize::new(0),
    });
    let ways = HashMap::from([
        ("a".to_string(), Fake::new("A").way()),
        ("late".to_string(), Way::destination(late.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(
        router.guests[0]
            .clone()
            .serve_with(Opened::Packets(near), policy),
    );
    let wire = PacketFd::new(far).unwrap();
    // A datagram of 24 payload bytes in two fragments: UDP header and 8
    // bytes, then 16 bytes at offset 16 (two units of 8).
    let whole = udp(ME, 48100, NO_UDP, 443, &[5u8; 24]);
    let body = &whole[20..];
    let mut first = ip(17, ME, NO_UDP, &[], &body[..16]);
    first[4..6].copy_from_slice(&0x3333u16.to_be_bytes());
    first[6..8].copy_from_slice(&0x2000u16.to_be_bytes());
    let mut second = ip(17, ME, NO_UDP, &[], &body[16..]);
    second[4..6].copy_from_slice(&0x3333u16.to_be_bytes());
    second[6..8].copy_from_slice(&2u16.to_be_bytes());
    wire.send(&fixed(first)).await.unwrap();
    wire.send(&fixed(second)).await.unwrap();
    // The admitted datagram of another flow.
    let mut admitted = udp(ME, 48101, NO_UDP, 443, b"x");
    admitted[4..6].copy_from_slice(&0x4444u16.to_be_bytes());
    wire.send(&fixed(admitted)).await.unwrap();
    for _ in 0..200 {
        if late.opens.load(Ordering::Relaxed) == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(late.opens.load(Ordering::Relaxed), 2, "both flows open");
    tokio::time::sleep(Duration::from_millis(50)).await;
    late.gate.notify_waiters();
    let mut buf = vec![0u8; PACKET_MAX];
    let mut errors = Vec::new();
    let end = tokio::time::Instant::now() + Duration::from_millis(800);
    while let Ok(n) = tokio::time::timeout_at(end, wire.recv(&mut buf)).await {
        let packet = buf[..n.unwrap()].to_vec();
        if packet[9] == 1 {
            errors.push(packet);
        }
    }
    assert_eq!(errors.len(), 1, "one error: the admitted flow alone");
    assert_eq!(
        &errors[0][28 + 4..28 + 6],
        &[0x44, 0x44],
        "the quote of its datagram"
    );
    assert_eq!(&errors[0][28 + 20..28 + 22], &48101u16.to_be_bytes());
    served.abort();
}
