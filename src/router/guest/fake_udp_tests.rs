//! T-887: with `dns: fake`, a UDP flow of a guest to a fake address goes
//! out as its name. The member that the rules choose for the name resolves
//! it: a stand-in WARP network with its resolver in the tunnel, or `direct`
//! with the resolver of the router. The answers come back from the fake
//! address. The policy checks the name and each address, as for TCP. The
//! guest is a test that writes and reads raw IPv4 packets.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use podnet_netns::dns;

use super::icmp_tests::{from_router, icmp_count, udp, NoUdp, ME};
use super::kit::{names, within, Fake, Loop};
use super::wire::{connect_seqpacket, seqpacket_pair, Opened, PacketFd, PACKET_MAX};
use crate::network::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target, Way};
use crate::router::{parse, Router};

/// The names that the resolver in the tunnel of the stand-in WARP knows.
const TUNNEL: &[(&str, [u8; 4])] = &[
    ("quic.test", [93, 184, 216, 9]),
    ("inside-loop.test", [127, 0, 0, 1]),
    ("open.test", [100, 64, 0, 9]),
];

/// The rules of the guest: a name for `direct`, for a way with no UDP, for
/// the way of the process behind a proxy, and a name that a rule rejects.
/// Each other name goes to the default way, the stand-in WARP.
const RULES: &str = "domain:public.test=a\ndomain:meta.test=a\ndomain:tcp.test=p\ndomain:proxied.test=x\ndomain:blocked.test=reject\n";

/// The names that the guest can use (`allow_domains`), each at any port,
/// and `port.test` at port 443 only.
const ALLOWED: &[&str] = &[
    "quic.test:*",
    "inside-loop.test:*",
    "nowhere.test:*",
    "public.test:*",
    "meta.test:*",
    "tcp.test:*",
    "proxied.test:*",
    "blocked.test:*",
    "port.test:443",
];

/// A stand-in WARP network: its far end resolves names, its resolver in
/// the tunnel knows [`TUNNEL`], and its datagrams are an echo [`Loop`]. It
/// notes each name that a UDP flow asks.
struct Warp {
    tcp: Arc<Fake>,
    udp: Arc<Loop>,
    asked: Mutex<Vec<String>>,
}

impl Dial for Warp {
    fn label(&self) -> String {
        "WARP".into()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.tcp.dial(target, deadline)
    }

    fn names_inside(&self) -> bool {
        true
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Ok(self.udp.clone() as Arc<dyn Datagrams>) })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let addrs = match target {
                Target::Addr(addr) => vec![*addr],
                Target::Name { host, port } => {
                    self.asked.lock().unwrap().push(host.clone());
                    (TUNNEL.iter())
                        .filter(|(name, _)| name == host)
                        .map(|(_, ip)| SocketAddr::from((*ip, *port)))
                        .collect()
                }
            };
            if addrs.is_empty() {
                let text = format!("{target}: no such name in the tunnel");
                return Err(Failure::new(Stage::Dns, Class::NotFound, text));
            }
            Ok((self.udp.clone() as Arc<dyn Datagrams>, addrs))
        })
    }
}

/// A router with one guest (`dns: fake`) over the stand-in WARP `w`, the
/// fake way `a` (`direct`), the way `p` with no UDP and the way of the
/// process `x` behind a proxy, and the far end of the wire of the guest.
struct Wire {
    router: Router,
    w: Arc<Warp>,
    a: Arc<Fake>,
    p: Arc<NoUdp>,
    wire: PacketFd,
    served: tokio::task::JoinHandle<anyhow::Result<()>>,
    _dir: tempfile::TempDir,
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.served.abort();
    }
}

fn wire() -> Wire {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, RULES).unwrap();
    let allowed: String = ALLOWED.iter().map(|n| format!("      - {n}\n")).collect();
    let text = format!(
        "networks:\n  w: warp\n  a: direct\n  p: direct\n  x: process\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: w\n    dns: fake\n    rules: {}\n    allow_domains:\n{allowed}",
        rules.display()
    );
    let w = Arc::new(Warp {
        tcp: Fake::new("W"),
        udp: Loop::new(true),
        asked: Mutex::new(Vec::new()),
    });
    let a = Fake::new("A");
    let p = Arc::new(NoUdp {
        inner: Fake::new("P"),
        opens: AtomicUsize::new(0),
    });
    let vars = HashMap::from([("HTTPS_PROXY".to_string(), "http://127.0.0.1:9".to_string())]);
    let get = move |name: &str| vars.get(name).map(std::ffi::OsString::from);
    let tls = crate::trust::context().clone();
    let process = crate::egress::process_with(&get, tls, crate::trust::ws_trust());
    let ways = HashMap::from([
        ("w".to_string(), Way::destination(w.clone())),
        ("a".to_string(), a.way()),
        ("p".to_string(), Way::destination(p.clone())),
        ("x".to_string(), Way::destination(process)),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    router.guests[0].set_resolver(names());
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(
        router.guests[0]
            .clone()
            .serve_with(Opened::Packets(near), policy),
    );
    Wire {
        router,
        w,
        a,
        p,
        wire: PacketFd::new(far).unwrap(),
        served,
        _dir: dir,
    }
}

impl Wire {
    /// The fake address that the DNS of the guest gives `name`.
    fn fake(&self, name: &str) -> [u8; 4] {
        let policy = self.router.live.guests.policy(0);
        let query = dns::build_query(5, name, dns::TYPE_A).unwrap();
        let answer = policy.answer(&query).unwrap();
        match dns::parse_answers(&answer).unwrap().first() {
            Some(std::net::IpAddr::V4(ip)) => ip.octets(),
            other => panic!("{name}: no fake address: {other:?}"),
        }
    }

    /// The packets that the guest gets in `ms` milliseconds.
    async fn got(&self, ms: u64) -> Vec<Vec<u8>> {
        let end = tokio::time::Instant::now() + Duration::from_millis(ms);
        let mut buf = vec![0u8; PACKET_MAX];
        let mut got = Vec::new();
        while let Ok(n) = tokio::time::timeout_at(end, self.wire.recv(&mut buf)).await {
            got.push(buf[..n.unwrap()].to_vec());
        }
        got
    }

    async fn first(&self, what: &str) -> Vec<u8> {
        let mut buf = vec![0u8; PACKET_MAX];
        let n = within(5, what, self.wire.recv(&mut buf)).await.unwrap();
        buf[..n].to_vec()
    }

    fn stat(&self, key: &str) -> u64 {
        self.router.guests[0].stats.json()[key].as_u64().unwrap()
    }
}

/// T-887: a datagram to the fake address of a name opens a flow on the
/// member that the rules choose for the name, with the name. The stand-in
/// WARP resolves it in its tunnel; `direct` resolves it with the resolver
/// of the router. The flow sends to the address, keeps it for its next
/// datagram (one lookup), and each answer comes back from the fake address
/// to the port of the guest, with no ICMP error.
#[tokio::test]
async fn a_fake_address_goes_out_as_its_name() {
    let rig = wire();
    // The name, its way, and the address that the way sends to.
    let rows: [(&str, &Loop, SocketAddr); 2] = [
        (
            "quic.test",
            &*rig.w.udp,
            "93.184.216.9:443".parse().unwrap(),
        ),
        (
            "public.test",
            &*rig.a.udp,
            "93.184.216.34:443".parse().unwrap(),
        ),
    ];
    for (i, (name, way, far)) in rows.iter().enumerate() {
        let fake = rig.fake(name);
        let sport = 41000 + i as u16;
        for n in 0..2u8 {
            let before = way.sent().len();
            let payload = [b'q', n];
            rig.wire
                .send(&udp(ME, sport, fake, 443, &payload))
                .await
                .unwrap();
            let reply = rig.first(name).await;
            assert_eq!(reply[9], 17, "{name}: a UDP answer, no error");
            assert_eq!(
                (&reply[12..16], &reply[16..20]),
                (&fake[..], &ME[..]),
                "{name}"
            );
            let ports = [&reply[20..22], &reply[22..24]];
            assert_eq!(ports, [&443u16.to_be_bytes()[..], &sport.to_be_bytes()[..]]);
            assert_eq!(&reply[28..], &payload[..], "{name}: the echo");
            assert_eq!(way.sent()[before..], [(*far, payload.to_vec())], "{name}");
        }
    }
    assert_eq!(
        *rig.w.asked.lock().unwrap(),
        ["quic.test"],
        "one lookup, in the tunnel"
    );
    assert!(rig.w.tcp.dialed().is_empty() && rig.a.dialed().is_empty());
    assert_eq!(icmp_count(&rig.got(300).await), 0);
    assert_eq!((rig.stat("udp_flows"), rig.stat("udp_refused")), (2, 0));
}

/// T-887: a flow to the fake address of a name that the router refuses.
/// The policy (a rule that rejects the name, `allow_domains` at another
/// port, the fake address of no name) refuses it at once with code 13; an
/// address of the name in a block, from the resolver of the router or from
/// the tunnel, gets code 13 after the lookup. A name whose way carries no
/// UDP (a proxy for TCP, the way of the process behind a proxy) gets code
/// 3 at once. A name that the tunnel does not know is a failure for now:
/// no error. Each error quotes the datagram, and no datagram goes out.
#[tokio::test]
async fn a_refused_name_gets_its_icmp_code() {
    let rig = wire();
    // The name (`None`: a fake address that the DNS did not give), the
    // port, and the code of the error (`None`: no error).
    let rows: &[(Option<&str>, u16, Option<u8>)] = &[
        (Some("blocked.test"), 443, Some(13)),
        (Some("port.test"), 3478, Some(13)),
        (None, 443, Some(13)),
        (Some("meta.test"), 443, Some(13)),
        (Some("inside-loop.test"), 443, Some(13)),
        (Some("tcp.test"), 443, Some(3)),
        (Some("proxied.test"), 443, Some(3)),
        (Some("nowhere.test"), 443, None),
    ];
    for (i, (name, port, code)) in rows.iter().enumerate() {
        let fake = name.map_or([198, 18, 200, 1], |n| rig.fake(n));
        let what = name.unwrap_or("198.18.200.1");
        let datagram = udp(ME, 42000 + i as u16, fake, *port, b"quic initial");
        rig.wire.send(&datagram).await.unwrap();
        let Some(code) = code else {
            assert_eq!(icmp_count(&rig.got(500).await), 0, "{what}: an error");
            continue;
        };
        let error = rig.first(what).await;
        let icmp = from_router(&error, 1);
        assert_eq!((icmp[0], icmp[1]), (3, *code), "{what}");
        assert_eq!(&icmp[8..], &datagram[..28], "{what}: the quote");
    }
    assert!(rig.w.udp.sent().is_empty() && rig.a.udp.sent().is_empty());
    assert_eq!(
        rig.p.opens.load(Ordering::Relaxed),
        0,
        "a socket of the proxy"
    );
    let asked = rig.w.asked.lock().unwrap().clone();
    assert_eq!(asked, ["inside-loop.test", "nowhere.test"], "the tunnel");
    assert_eq!(rig.stat("udp_flows"), 0);
}

/// T-977: a guest that connects again asks the fake-IP DNS from the source
/// port of the guest before it. It gets its answer at once, for each new
/// peer, not after the 5 s in which the old replies are dropped.
#[tokio::test]
async fn a_new_peer_gets_a_dns_answer_on_the_port_of_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("g.sock");
    let text = format!(
        "networks:\n  a: direct\nguests:\n  - wire: unix:{}\n    net: 10.66.0.0/24\n    via: a\n    dns: fake\n",
        path.display()
    );
    let ways = HashMap::from([("a".to_string(), Fake::new("A").way())]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let opened = router.guests[0].open(false).unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(router.guests[0].clone().serve_with(opened, policy));
    let mut buf = vec![0u8; PACKET_MAX];
    for id in 1..=3u16 {
        let peer = PacketFd::new(connect_seqpacket(&path).unwrap()).unwrap();
        let query = dns::build_query(id, "a.test", dns::TYPE_A).unwrap();
        peer.send(&udp(ME, 5353, [10, 66, 0, 1], 53, &query))
            .await
            .unwrap();
        let what = format!("the answer of the peer {id}");
        let n = within(3, &what, peer.recv(&mut buf)).await.unwrap();
        assert_eq!(buf[9], 17, "peer {id}: no UDP packet");
        assert_eq!(buf[22..24], 5353u16.to_be_bytes(), "peer {id}");
        assert_eq!(buf[28..30], id.to_be_bytes(), "peer {id}: another answer");
        assert_eq!(dns::parse_answers(&buf[28..n]).unwrap().len(), 1);
    }
    served.abort();
}

/// T-1022: `road` is not up, and its fallback resolves names in its tunnel. A
/// name that the tunnel gives an address of the open net of `road` gets nothing
/// over the fallback, as the address itself. Another name goes over it.
#[tokio::test]
async fn a_name_does_not_reach_an_open_net_over_a_far_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    let lines = "domain:quic.test=road\ndomain:open.test=road\ncidr:100.64.0.0/10=road\n";
    std::fs::write(&rules, lines).unwrap();
    let text = format!(
        "networks:\n  road: direct\n  f: warp\noptional:\n  road: f\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: f\n    dns: fake\n    rule_opens: rules\n    rules: {}\n",
        rules.display()
    );
    let w = Arc::new(Warp {
        tcp: Fake::new("W"),
        udp: Loop::new(true),
        asked: Mutex::new(Vec::new()),
    });
    let road = Fake::new("ROAD");
    let ways = HashMap::from([
        ("road".to_string(), road.way()),
        ("f".to_string(), Way::destination(w.clone())),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    router.guests[0].set_resolver(names());
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let guest = router.guests[0].clone();
    let served = tokio::spawn(guest.serve_with(Opened::Packets(near), policy));
    let inner = Fake::new("P");
    let opens = AtomicUsize::new(0);
    let rig = Wire {
        router,
        w,
        a: road,
        p: Arc::new(NoUdp { inner, opens }),
        wire: PacketFd::new(far).unwrap(),
        served,
        _dir: dir,
    };
    let open = rig.fake("open.test");
    let quic = rig.fake("quic.test");
    for (port, to) in [(45000, [100, 64, 0, 9]), (45001, open), (45002, quic)] {
        let sent = rig.wire.send(&udp(ME, port, to, 443, b"q")).await;
        sent.unwrap();
        rig.got(500).await;
    }
    let sent = [(SocketAddr::from(([93, 184, 216, 9], 443)), b"q".to_vec())];
    assert_eq!(rig.w.udp.sent(), sent);
    assert!(rig.a.udp.sent().is_empty());
    assert_eq!(*rig.w.asked.lock().unwrap(), ["open.test", "quic.test"]);
}
