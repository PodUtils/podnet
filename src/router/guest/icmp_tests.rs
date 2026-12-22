//! E16 C1, C3 and C8: what the router answers on the wire of its guest. The
//! guest is a test that writes and reads raw IPv4 packets.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pod_hold::packet::ipv4_checksum;
use podnet_netns::dns;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::icmp::{Budget, State, ECHO_BURST, ERROR_BURST};
use super::kit::{at, names, within, Fake, Rig};
use super::pump::{screen, Verdict};
use super::udp::FAIL_HOLD;
use super::wire::{seqpacket_pair, Opened, PacketFd, PACKET_MAX};
use crate::network::{BoxFuture, Connected, Datagrams, Dial, Failure, Target, Way};
use crate::router::{parse, Router};

pub(super) const ME: [u8; 4] = [10, 66, 0, 4];
pub(super) const GW: [u8; 4] = [10, 66, 0, 1];
pub(super) const FAR: [u8; 4] = [93, 184, 216, 34];
/// The rules of guest 0: 203.0.113.0/24 goes to `p`, a way with no UDP;
/// 198.51.100.0/24 is rejected.
pub(super) const RULES: &str = "cidr:203.0.113.0/24=p\ncidr:198.51.100.0/24=reject\n";
pub(super) const NO_UDP: [u8; 4] = [203, 0, 113, 5];
pub(super) const REJECTED: [u8; 4] = [198, 51, 100, 7];

/// A way that carries TCP alone (a proxy), and counts the datagram sockets
/// that a caller asks of it.
pub(super) struct NoUdp {
    pub(super) inner: Arc<Fake>,
    pub(super) opens: AtomicUsize,
}

impl Dial for NoUdp {
    fn label(&self) -> String {
        "proxy".into()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.inner.dial(target, deadline)
    }

    fn carries_udp(&self) -> bool {
        false
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.opens.fetch_add(1, Ordering::Relaxed);
        self.inner.datagrams()
    }
}

/// A router of two guests over the ways `a` (a [`Fake`]) and `p` (a
/// [`NoUdp`]), and the far end of the wire of each guest.
pub(super) struct Raw {
    pub(super) router: Router,
    pub(super) a: Arc<Fake>,
    pub(super) p: Arc<NoUdp>,
    pub(super) wires: Vec<PacketFd>,
    tasks: Vec<tokio::task::JoinHandle<anyhow::Result<()>>>,
    _dir: tempfile::TempDir,
}

impl Drop for Raw {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// The router of the tests with the ways `a` and `p`; `extra` goes into the
/// keys of guest 0.
pub(super) fn router(extra: &str) -> (Router, Arc<Fake>, Arc<NoUdp>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, RULES).unwrap();
    let text = format!(
        "networks:\n  a: direct\n  p: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    rules: {}\n    dns: fake\n{extra}  - wire: unix:/unused2\n    net: 10.66.0.0/24\n    via: a\n  - wire: unix:/unused3\n    net: 10.68.0.0/24\n    via: a\n",
        rules.display()
    );
    let a = Fake::new("A");
    let p = Arc::new(NoUdp {
        inner: Fake::new("P"),
        opens: AtomicUsize::new(0),
    });
    let ways = HashMap::from([
        ("a".to_string(), a.way()),
        ("p".to_string(), Way::destination(p.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    for guest in &router.guests {
        guest.set_resolver(names());
    }
    (router, a, p, dir)
}

/// [`router`], with each guest served on a socket pair.
pub(super) async fn raw(extra: &str) -> Raw {
    let (router, a, p, dir) = router(extra);
    let (mut wires, mut tasks) = (Vec::new(), Vec::new());
    for (i, guest) in router.guests.iter().enumerate() {
        let (near, far) = seqpacket_pair().unwrap();
        let policy = router.live.guests.policy(i);
        let served = guest.clone().serve_with(Opened::Packets(near), policy);
        tasks.push(tokio::spawn(served));
        wires.push(PacketFd::new(far).unwrap());
    }
    Raw {
        router,
        a,
        p,
        wires,
        tasks,
        _dir: dir,
    }
}

impl Raw {
    pub(super) async fn send(&self, guest: usize, packet: &[u8]) {
        self.wires[guest].send(packet).await.unwrap();
    }

    /// The packets that guest `guest` gets in `ms` milliseconds.
    pub(super) async fn got(&self, guest: usize, ms: u64) -> Vec<Vec<u8>> {
        let end = tokio::time::Instant::now() + Duration::from_millis(ms);
        let mut buf = vec![0u8; PACKET_MAX];
        let mut got = Vec::new();
        while let Ok(n) = tokio::time::timeout_at(end, self.wires[guest].recv(&mut buf)).await {
            got.push(buf[..n.unwrap()].to_vec());
        }
        got
    }

    /// The first packet that guest `guest` gets, and the time it took.
    pub(super) async fn first(&self, guest: usize) -> (Vec<u8>, Duration) {
        let start = Instant::now();
        let mut buf = vec![0u8; PACKET_MAX];
        let n = within(5, "a packet", self.wires[guest].recv(&mut buf))
            .await
            .unwrap();
        (buf[..n].to_vec(), start.elapsed())
    }

    pub(super) fn stat(&self, guest: usize, key: &str) -> u64 {
        self.router.guests[guest].stats.json()[key]
            .as_u64()
            .unwrap()
    }
}

/// An IPv4 packet of `proto` from `src` to `dst`, with `options` after the
/// header, and the header checksum.
pub(super) fn ip(proto: u8, src: [u8; 4], dst: [u8; 4], options: &[u8], body: &[u8]) -> Vec<u8> {
    let ihl = 20 + options.len();
    let mut p = vec![0x40 | (ihl / 4) as u8, 0];
    p.extend_from_slice(&((ihl + body.len()) as u16).to_be_bytes());
    p.extend_from_slice(&[0, 1, 0x40, 0, 64, proto, 0, 0]);
    p.extend_from_slice(&src);
    p.extend_from_slice(&dst);
    p.extend_from_slice(options);
    let c = ipv4_checksum(&p[..ihl]);
    p[10..12].copy_from_slice(&c.to_be_bytes());
    p.extend_from_slice(body);
    p
}

/// A UDP datagram from `src`:`sport` to `dst`:`dport` (checksum 0: none).
pub(super) fn udp(src: [u8; 4], sport: u16, dst: [u8; 4], dport: u16, payload: &[u8]) -> Vec<u8> {
    let mut d = Vec::new();
    for word in [sport, dport, (8 + payload.len()) as u16, 0] {
        d.extend_from_slice(&word.to_be_bytes());
    }
    d.extend_from_slice(payload);
    ip(17, src, dst, &[], &d)
}

/// A TCP segment with `flags` and the sequence number `seq`, and its
/// checksum.
pub(super) fn tcp(
    src: [u8; 4],
    sport: u16,
    dst: [u8; 4],
    dport: u16,
    flags: u8,
    seq: u32,
) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend_from_slice(&sport.to_be_bytes());
    t.extend_from_slice(&dport.to_be_bytes());
    t.extend_from_slice(&seq.to_be_bytes());
    t.extend_from_slice(&[0, 0, 0, 0, 0x50, flags, 0xff, 0xff, 0, 0, 0, 0]);
    let mut pseudo = [&src[..], &dst[..], &[0, 6, 0, 20]].concat();
    pseudo.extend_from_slice(&t);
    let c = ipv4_checksum(&pseudo);
    t[16..18].copy_from_slice(&c.to_be_bytes());
    ip(6, src, dst, &[], &t)
}

/// An ICMP echo request with its checksum.
pub(super) fn ping(src: [u8; 4], dst: [u8; 4], id: u16, seq: u16, data: &[u8]) -> Vec<u8> {
    let mut m = vec![8, 0, 0, 0];
    m.extend_from_slice(&id.to_be_bytes());
    m.extend_from_slice(&seq.to_be_bytes());
    m.extend_from_slice(data);
    let c = ipv4_checksum(&m);
    m[2..4].copy_from_slice(&c.to_be_bytes());
    ip(1, src, dst, &[], &m)
}

/// Check the IPv4 header of `packet` from the router: protocol, addresses
/// and checksum. The bytes after the header.
pub(super) fn from_router(packet: &[u8], proto: u8) -> &[u8] {
    assert_eq!((packet[0], packet[9]), (0x45, proto), "{packet:?}");
    assert_eq!(
        usize::from(u16::from_be_bytes([packet[2], packet[3]])),
        packet.len()
    );
    assert_eq!((&packet[12..16], &packet[16..20]), (&GW[..], &ME[..]));
    assert_eq!(ipv4_checksum(&packet[..20]), 0, "the header checksum");
    &packet[20..]
}

pub(super) fn icmp_count(packets: &[Vec<u8>]) -> usize {
    packets.iter().filter(|p| p[9] == 1).count()
}

/// E16 C1: a SYN to a port of the router with no pinhole gets one RST|ACK
/// from that port at once, with the ACK of its sequence, through the
/// refusal of the policy. Nothing is dialed.
#[tokio::test]
async fn closed_gateway_syn_resets_locally() {
    let rig = raw("").await;
    rig.send(0, &tcp(ME, 40000, GW, 8080, 0x02, 41)).await;
    let (rst, _) = rig.first(0).await;
    let seg = from_router(&rst, 6);
    let mut pseudo = [&GW[..], &ME[..], &[0, 6, 0, 20]].concat();
    pseudo.extend_from_slice(seg);
    assert_eq!(ipv4_checksum(&pseudo), 0, "the TCP checksum");
    assert_eq!(u16::from_be_bytes([seg[0], seg[1]]), 8080);
    assert_eq!(u16::from_be_bytes([seg[2], seg[3]]), 40000);
    assert_eq!(u32::from_be_bytes([seg[8], seg[9], seg[10], seg[11]]), 42);
    assert_eq!(seg[13], 0x14, "RST|ACK");
    assert!(rig.got(0, 300).await.is_empty(), "one answer");
    assert_eq!(
        (rig.stat(0, "tcp_refused"), rig.stat(0, "policy_refused")),
        (1, 1)
    );
    assert!(rig.a.dialed().is_empty() && rig.p.inner.dialed().is_empty());
}

/// E16 C1: only a SYN to the router gets the RST. A pinhole of the router
/// completes its handshake and carries data. A stray ACK to the closed
/// port, a SYN from a source outside the net and a SYN to another address
/// of the net get no answer and no dial.
#[tokio::test]
async fn gateway_exception_is_narrow() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gw.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = s.write_all(b"GW|").await;
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    let text = format!(
        "networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    host_gateway:\n      - gw.pod.internal:4000=unix:{}\n",
        path.display()
    );
    let pinhole = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    let mut c = pinhole.guest.connect(at("10.66.0.1", 4000)).await.unwrap();
    within(5, "the handshake of the pinhole", c.established())
        .await
        .unwrap();
    let data = vec![7u8; 100_000];
    c.write_all(&data).await.unwrap();
    let mut got = vec![0u8; 3 + data.len()];
    within(10, "the echo of the pinhole", c.read_exact(&mut got))
        .await
        .unwrap();
    assert!(got[..3] == *b"GW|" && got[3..] == data[..]);
    assert!(pinhole.a.dialed().is_empty(), "the pinhole went out");
    let rig = raw("").await;
    let policy = rig.router.live.guests.policy(0);
    // The packets that get nothing.
    let guest = &rig.router.guests[0];
    let cases = [
        ("a stray ACK", tcp(ME, 40001, GW, 8080, 0x10, 41)),
        (
            "a source outside the net",
            tcp([10, 67, 0, 4], 40002, GW, 8080, 0x02, 41),
        ),
        (
            "another address of the net",
            tcp(ME, 40003, [10, 66, 0, 9], 80, 0x02, 41),
        ),
    ];
    for (what, packet) in &cases {
        assert_eq!(screen(guest, &policy, packet), Verdict::Drop, "{what}");
        rig.send(0, packet).await;
    }
    assert!(
        rig.got(0, 500).await.is_empty(),
        "an answer to a dropped packet"
    );
    assert!(rig.a.dialed().is_empty(), "a dial");
}

/// E16 C3: the first datagram of a flow whose way carries no UDP gets port
/// unreachable at once, and a flow that a rule or the policy refuses gets
/// administratively prohibited, with no carrier asked. Each error comes
/// from the router and quotes the header of the datagram (with its
/// options) and its first 8 bytes. A datagram in the hold of its flow, an
/// answer of the fake-IP DNS and a flow that works get no error.
#[tokio::test]
async fn udp_refusal_reaches_guest() {
    let rig = raw("").await;
    let alert = [0x94, 0x04, 0, 0];
    for (dst, code, what) in [
        (NO_UDP, 3, "a way with no UDP"),
        (REJECTED, 13, "a rule that rejects"),
        ([10, 1, 2, 3], 13, "the policy (fixed:private)"),
    ] {
        let mut body = udp(ME, 40000, dst, 443, b"quic initial")[20..].to_vec();
        body.truncate(8 + 12);
        let datagram = ip(17, ME, dst, &alert, &body);
        rig.send(0, &datagram).await;
        let (error, took) = rig.first(0).await;
        // At once: no hold of the flow and no carrier. The bound of 200 ms
        // is that of the Linux guest (`udp_refusal_reaches_a_linux_guest`);
        // this rig shares its threads with the tests that run beside it.
        assert!(took < Duration::from_secs(1), "{what}: {took:?}");
        let icmp = from_router(&error, 1);
        assert_eq!(ipv4_checksum(icmp), 0, "{what}: the ICMP checksum");
        assert_eq!((icmp[0], icmp[1]), (3, code), "{what}");
        assert_eq!(&icmp[8..], &datagram[..24 + 8], "{what}: the quote");
        // The next datagram of the flow is in its hold: no second error.
        rig.send(0, &datagram).await;
        assert_eq!(
            icmp_count(&rig.got(0, 300).await),
            0,
            "{what}: a second error"
        );
    }
    assert_eq!(rig.stat(0, "udp_refused"), 6);
    assert_eq!(rig.stat(0, "policy_refused"), 1);
    assert_eq!(rig.stat(0, "udp_flows"), 0);
    assert_eq!(
        rig.p.opens.load(Ordering::Relaxed),
        0,
        "a socket of the proxy"
    );
    assert!(rig.a.udp.sent().is_empty(), "a refused datagram went out");
    // The fake-IP DNS answers, from any address, with no error.
    let query = dns::build_query(3, "example.com", dns::TYPE_A).unwrap();
    rig.send(0, &udp(ME, 40053, [9, 9, 9, 9], 53, &query)).await;
    let (answer, _) = rig.first(0).await;
    assert_eq!((answer[9], &answer[12..16]), (17, &[9, 9, 9, 9][..]));
    // A flow that works, then stays idle: its answer, and no error.
    rig.send(0, &udp(ME, 40001, FAR, 443, b"hello")).await;
    let (echo, _) = rig.first(0).await;
    assert_eq!((echo[9], &echo[12..16]), (17, &FAR[..]));
    assert_eq!(
        icmp_count(&rig.got(0, 800).await),
        0,
        "an error for a flow that works"
    );
    assert_eq!(rig.a.udp.sent().len(), 1);
}

/// E16 C3: the hold and the budget of the errors. With a burst of 2 and 1
/// token in each second, ten refused flows get two errors, and one more
/// after a second. A flow in its hold gets none. Each guest has its own
/// budget. The router does not answer a source that is not a host of the
/// net, a multicast or broadcast destination, a later fragment or ICMP.
#[tokio::test]
async fn icmp_budget_is_per_guest() {
    let t0 = Instant::now();
    let flow = |n: u16| (Ipv4Addr::from(ME), 40000 + n, Ipv4Addr::from(NO_UDP), 443);
    let mut one = State::new(Budget::new(2, 1), Budget::new(2, 1));
    let mut sent = 0;
    for n in 0..10 {
        assert!(one.holds.get(&flow(n), t0).is_none());
        sent += usize::from(one.refused(flow(n), t0));
    }
    assert_eq!(sent, 2);
    assert!(
        !one.refused(flow(3), t0),
        "a flow in its hold gets no second error"
    );
    assert!(
        one.holds.get(&flow(3), t0 + FAIL_HOLD / 2).is_some(),
        "in its hold"
    );
    assert!(
        one.holds.get(&flow(3), t0 + FAIL_HOLD).is_none(),
        "after its hold"
    );
    let later = t0 + Duration::from_secs(1);
    assert!(one.refused(flow(10), later));
    assert!(!one.refused(flow(11), later));
    let mut two = State::new(Budget::new(2, 1), Budget::new(2, 1));
    assert!(
        two.refused(flow(0), later) && two.refused(flow(1), later),
        "another guest keeps its budget"
    );
    // The bucket holds no more than its burst.
    let mut idle = Budget::new(2, 1);
    let taken = (0..3)
        .filter(|_| idle.take(t0 + Duration::from_secs(60)))
        .count();
    assert_eq!(taken, 2);

    // The packets that never get an error, then the budget of guest 0.
    let rig = raw("").await;
    let later_fragment = {
        let mut p = udp(ME, 41000, NO_UDP, 443, b"x");
        p[6..8].copy_from_slice(&185u16.to_be_bytes());
        let c = ipv4_checksum(&{
            let mut h = p[..20].to_vec();
            h[10..12].copy_from_slice(&[0, 0]);
            h
        });
        p[10..12].copy_from_slice(&c.to_be_bytes());
        p
    };
    let error_of_icmp = ip(1, ME, NO_UDP, &[], &[3, 3, 0xfc, 0xfc, 0, 0, 0, 0]);
    let silent = [
        (
            "a source outside the net",
            udp([10, 67, 0, 4], 41001, NO_UDP, 443, b"x"),
        ),
        (
            "the network address",
            udp([10, 66, 0, 0], 41002, NO_UDP, 443, b"x"),
        ),
        (
            "the broadcast source",
            udp([10, 66, 0, 255], 41003, NO_UDP, 443, b"x"),
        ),
        (
            "a multicast destination",
            udp(ME, 41004, [224, 0, 0, 251], 5353, b"x"),
        ),
        (
            "the broadcast destination",
            udp(ME, 41005, [255; 4], 67, b"x"),
        ),
        (
            "the broadcast of the net",
            udp(ME, 41006, [10, 66, 0, 255], 443, b"x"),
        ),
        ("a later fragment", later_fragment),
        ("an ICMP error", error_of_icmp),
    ];
    for (_, packet) in &silent {
        rig.send(0, packet).await;
    }
    assert_eq!(
        icmp_count(&rig.got(0, 500).await),
        0,
        "an error for a silent packet"
    );
    // A flood of new refused flows: the burst, then the refill of the time
    // that the pump took (a slow host spreads the flood), and far fewer
    // errors than flows.
    let flood = 4 * ERROR_BURST as u16;
    let start = Instant::now();
    for n in 0..flood {
        rig.send(0, &udp(ME, 42000 + n, NO_UDP, 443, b"x")).await;
    }
    let mut buf = vec![0u8; PACKET_MAX];
    let mut errors = 0;
    let quiet = Duration::from_millis(1000);
    while let Ok(n) = tokio::time::timeout(quiet, rig.wires[0].recv(&mut buf)).await {
        n.unwrap();
        errors += usize::from(buf[9] == 1);
    }
    let took = start.elapsed().as_secs_f64() - quiet.as_secs_f64();
    let refill = (took.max(0.0) * f64::from(super::icmp::ERROR_RATE)).ceil() as usize;
    let most = ERROR_BURST as usize + refill + 1;
    assert!(
        (ERROR_BURST as usize..=most).contains(&errors) && errors < usize::from(flood),
        "{errors} errors, at most {most}"
    );
    // Guest 1 has its own budget.
    rig.send(1, &udp(ME, 43000, [10, 1, 2, 3], 443, b"x")).await;
    let (error, _) = rig.first(1).await;
    assert_eq!((error[9], error[20], error[21]), (1, 3, 13));
}

/// E16 C8: an echo request to the router gets its reply from the router,
/// with its identifier, its sequence, its data and a correct checksum, and
/// nothing goes out. An echo to another address, a bad checksum, a
/// broadcast and a source outside the net get no reply. A burst uses the
/// budget of the guest, and another guest can still ping.
#[tokio::test]
async fn gateway_echo_is_local() {
    let rig = raw("").await;
    let data: Vec<u8> = (0..56u8).collect();
    rig.send(0, &ping(ME, GW, 0x1004, 1, &data)).await;
    let (reply, _) = rig.first(0).await;
    let icmp = from_router(&reply, 1);
    assert_eq!(ipv4_checksum(icmp), 0, "the ICMP checksum");
    assert_eq!(&icmp[..2], &[0, 0], "an echo reply");
    assert_eq!(&icmp[4..8], &[0x10, 0x04, 0, 1]);
    assert_eq!(&icmp[8..], &data[..]);
    let mut bad = ping(ME, GW, 7, 1, b"x");
    bad[24] ^= 0xff;
    let none = [
        ("an echo to another address", ping(ME, FAR, 7, 1, b"x")),
        ("a bad checksum", bad),
        (
            "the broadcast of the net",
            ping(ME, [10, 66, 0, 255], 7, 1, b"x"),
        ),
        ("the broadcast", ping(ME, [255; 4], 7, 1, b"x")),
        (
            "a source outside the net",
            ping([10, 67, 0, 4], GW, 7, 1, b"x"),
        ),
        ("the network address", ping([10, 66, 0, 0], GW, 7, 1, b"x")),
    ];
    for (_, packet) in &none {
        rig.send(0, packet).await;
    }
    assert!(
        rig.got(0, 500).await.is_empty(),
        "a reply to a packet that gets none"
    );
    // A burst: the budget less the first reply, then the refill of the time
    // that the pump took, and far fewer replies than pings.
    let burst = 4 * ECHO_BURST as u16;
    let start = Instant::now();
    for seq in 0..burst {
        rig.send(0, &ping(ME, GW, 9, seq, b"burst")).await;
    }
    let mut buf = vec![0u8; PACKET_MAX];
    let mut replies = 0;
    let quiet = Duration::from_millis(1000);
    while let Ok(n) = tokio::time::timeout(quiet, rig.wires[0].recv(&mut buf)).await {
        n.unwrap();
        replies += usize::from(buf[9] == 1);
    }
    let took = start.elapsed().as_secs_f64() - quiet.as_secs_f64();
    let refill = (took.max(0.0) * f64::from(super::icmp::ECHO_RATE)).ceil() as usize;
    let most = ECHO_BURST as usize + refill + 1;
    assert!(
        (ECHO_BURST as usize - 1..=most).contains(&replies) && replies < usize::from(burst),
        "{replies} replies, at most {most}"
    );
    rig.send(1, &ping(ME, GW, 10, 1, b"other")).await;
    let (other, _) = rig.first(1).await;
    assert_eq!(&from_router(&other, 1)[..2], &[0, 0]);
    assert!(
        rig.a.dialed().is_empty() && rig.a.udp.sent().is_empty(),
        "nothing went out"
    );
}

/// The ICMP echo of the kernel of this namespace to `to` (a raw socket):
/// true when the reply with its identifier comes back in 2 s.
fn kernel_ping(to: Ipv4Addr) -> bool {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    // SAFETY: a new socket; its descriptor goes into an `OwnedFd` at once.
    let raw = unsafe { libc::socket(libc::AF_INET, libc::SOCK_RAW, libc::IPPROTO_ICMP) };
    assert!(
        raw >= 0,
        "a raw ICMP socket: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: `raw` is a socket that this function opened and owns.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let wait = libc::timeval {
        tv_sec: 2,
        tv_usec: 0,
    };
    let message = &ping([0; 4], [0; 4], 0x1004, 1, b"kernel")[20..];
    let addr = libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: 0,
        sin_addr: libc::in_addr {
            s_addr: u32::from(to).to_be(),
        },
        sin_zero: [0; 8],
    };
    // SAFETY: the option, the message and the address are valid for the
    // calls, with their sizes.
    let sent = unsafe {
        libc::setsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            (&raw const wait).cast(),
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
        libc::sendto(
            fd.as_raw_fd(),
            message.as_ptr().cast(),
            message.len(),
            0,
            (&raw const addr).cast(),
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    assert_eq!(
        sent,
        message.len() as isize,
        "{}",
        std::io::Error::last_os_error()
    );
    let mut buf = [0u8; 1500];
    loop {
        // SAFETY: `buf` is valid for its length.
        let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n <= 0 {
            return false;
        }
        let ihl = usize::from(buf[0] & 0x0f) * 4;
        if buf[ihl] == 0 && buf[ihl + 4..ihl + 6] == [0x10, 0x04] {
            return true;
        }
    }
}

/// E16 C1, C3 and C8 with a Linux guest: the kernel of a namespace on a TUN
/// wire. A connected UDP socket fails with `ECONNREFUSED` in 200 ms when its
/// way carries no UDP, and with `EHOSTUNREACH` when a rule rejects it; a
/// connect to a closed port of the router is refused; a ping of the router
/// gets its reply.
fn linux_guest_body() {
    use crate::router::kernel::netkit::{self, addr, up};
    let fd = match super::wire::open_tun("t1004t") {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("skip: the namespace has no TUN device: {e}");
            return;
        }
    };
    let (me, gw) = (Ipv4Addr::from(ME), Ipv4Addr::from(GW));
    addr("t1004t", me, 24);
    up("t1004t");
    netkit::default_via(gw, "t1004t");
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (router, a, _p, _dir) = {
        let _enter = rt.enter();
        router("")
    };
    let policy = router.live.guests.policy(0);
    let served = router.guests[0]
        .clone()
        .serve_with(Opened::Packets(fd), policy);
    let task = rt.spawn(served);
    for (dst, want, what) in [
        (NO_UDP, libc::ECONNREFUSED, "a way with no UDP"),
        (REJECTED, libc::EHOSTUNREACH, "a rule that rejects"),
    ] {
        let socket = std::net::UdpSocket::bind((me, 0)).unwrap();
        socket.connect((Ipv4Addr::from(dst), 443)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let start = Instant::now();
        socket.send(b"quic initial").unwrap();
        let err = socket.recv(&mut [0u8; 64]).expect_err(what);
        assert_eq!(err.raw_os_error(), Some(want), "{what}: {err}");
        assert!(
            start.elapsed() < Duration::from_millis(200),
            "{what}: {:?}",
            start.elapsed()
        );
    }
    let to = std::net::SocketAddr::from((gw, 8080));
    let err = std::net::TcpStream::connect_timeout(&to, Duration::from_secs(2))
        .expect_err("a closed port");
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused, "{err}");
    assert!(kernel_ping(gw), "the router answers a ping");
    assert!(a.dialed().is_empty() && a.udp.sent().is_empty());
    task.abort();
    eprintln!("ran: a Linux guest gets the answers of the router");
}

#[test]
fn udp_refusal_reaches_a_linux_guest() {
    use crate::router::kernel::tests::{can_make_links, rerun_in_namespace, INNER};
    if std::env::var_os(INNER).is_some() {
        if !can_make_links() {
            eprintln!("skip: the namespace has no CAP_NET_ADMIN or no bridge link");
            return;
        }
        linux_guest_body();
        return;
    }
    rerun_in_namespace(module_path!(), "udp_refusal_reaches_a_linux_guest");
}
