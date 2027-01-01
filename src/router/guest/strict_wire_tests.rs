//! `fallback: reject` on the wire: the packets of a guest whose network is away, with
//! each protocol. The fallback `b` is a fake way that notes each flow.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_core::Resolve;
use podnet_netns::dns::{build_query, parse_answers, TYPE_A};

use super::icmp_tests::{ping, tcp, udp};
use super::kit::*;
use super::wire::{seqpacket_pair, Opened, PacketFd, PACKET_MAX};
use crate::network::{BoxFuture, Failure};
use crate::router::{parse, Router};

const ME: [u8; 4] = [10, 66, 0, 4];
const GW: [u8; 4] = [10, 66, 0, 1];
const FAR: [u8; 4] = [93, 184, 216, 34];

/// The resolver of the host: it notes each name that it is asked.
struct Asked(Arc<Names>, Mutex<Vec<String>>);

impl Resolve for Asked {
    fn label(&self) -> String {
        self.0.label()
    }

    fn resolve_from<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        deadline: tokio::time::Instant,
        after: Option<pod_core::Source>,
    ) -> BoxFuture<'a, Result<pod_core::Found, Failure>> {
        self.1.lock().unwrap().push(host.to_string());
        self.0.resolve_from(host, port, deadline, after)
    }
}

struct Bed {
    _router: Router,
    out: Arc<Fake>,
    asked: Arc<Asked>,
    wire: PacketFd,
    served: tokio::task::JoinHandle<anyhow::Result<()>>,
}

/// A guest over `warp`, which never comes up, with the fallback `out`.
fn bed(keys: &str) -> Bed {
    let text = format!("networks:\n  warp: direct\n  out: direct\noptional:\n  warp: out\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: warp\n{keys}");
    let out = Fake::new("out");
    let ways = HashMap::from([
        ("warp".to_string(), Fake::new("warp").way()),
        ("out".to_string(), out.way()),
    ]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let asked = Arc::new(Asked(names(), Mutex::default()));
    router.guests[0].set_resolver(asked.clone());
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = router.guests[0].clone();
    let served = tokio::spawn(served.serve_with(Opened::Packets(near), policy));
    Bed {
        _router: router,
        out,
        asked,
        wire: PacketFd::new(far).unwrap(),
        served,
    }
}

impl Bed {
    /// The first packet that comes back for `packet`, in 1 s. A late copy of an
    /// answer to an earlier packet does not count.
    async fn ask(&self, packet: &[u8]) -> Option<Vec<u8>> {
        self.wire.send(packet).await.unwrap();
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        let mut buf = vec![0u8; PACKET_MAX];
        loop {
            let got = tokio::time::timeout_at(end, self.wire.recv(&mut buf)).await;
            let got = &buf[..got.ok()?.unwrap()];
            // ICMP, or a packet to the port that asked.
            if got[9] == 1 || got[22..24] == packet[20..22] {
                return Some(got.to_vec());
            }
        }
    }

    /// What `packet` gets: `rst`, `prohibited`, `open` (a SYN-ACK) or `nothing`.
    async fn word(&self, packet: &[u8]) -> &'static str {
        match self.ask(packet).await.as_deref() {
            Some(p) if p[9] == 6 && p[33] & 0x04 != 0 => "rst",
            Some(p) if p[9] == 6 && p[33] & 0x12 == 0x12 => "open",
            Some(p) if p[9] == 1 && p[20..22] == [3, 13] => "prohibited",
            Some(p) if p[9] == 1 && p[20] == 0 => "pong",
            Some(p) if p[9] == 17 => "answer",
            None => "nothing",
            Some(p) => panic!("{p:?}"),
        }
    }

    /// The fake address of `name`.
    async fn fake(&self, name: &str) -> [u8; 4] {
        let query = build_query(7, name, TYPE_A).unwrap();
        let answer = self.ask(&udp(ME, 5353, GW, 53, &query)).await.unwrap();
        match parse_answers(&answer[28..]).unwrap()[0] {
            std::net::IpAddr::V4(ip) => ip.octets(),
            ip => panic!("{ip}"),
        }
    }
}

impl Drop for Bed {
    fn drop(&mut self) {
        self.served.abort();
    }
}

/// Each packet of the guest that would leave gets its refusal at once, and nothing
/// reaches the fallback or the resolver of the host. The same packets of a guest with
/// the default go out over the fallback: the test sees them there.
#[tokio::test]
async fn nothing_leaves_while_the_network_is_away() {
    for (strict, dns) in [
        (true, "fake"),
        (true, "off"),
        (false, "fake"),
        (false, "off"),
    ] {
        let key = if strict { "    fallback: reject\n" } else { "" };
        let bed = bed(&format!("    dns: {dns}\n{key}"));
        let what = format!("strict {strict}, dns {dns}");
        let (tcp_word, udp_word) = match strict {
            true => ("rst", "prohibited"),
            false => ("open", "answer"),
        };
        let mut rows = vec![
            ("TCP", tcp(ME, 40001, FAR, 443, 2, 9), tcp_word),
            (
                "DNS over TCP",
                tcp(ME, 40002, [8, 8, 8, 8], 53, 2, 9),
                tcp_word,
            ),
            ("UDP", udp(ME, 40003, FAR, 443, b"quic"), udp_word),
            ("another ping", ping(ME, FAR, 1, 1, b"x"), "nothing"),
            ("the ping of the gateway", ping(ME, GW, 1, 1, b"x"), "pong"),
        ];
        if dns == "fake" {
            let name = bed.fake("public.test").await;
            rows.push(("TCP to a name", tcp(ME, 40004, name, 443, 2, 9), tcp_word));
            rows.push((
                "UDP to a name",
                udp(ME, 40005, name, 443, b"quic"),
                udp_word,
            ));
        } else {
            let query = build_query(7, "public.test", TYPE_A).unwrap();
            let packet = udp(ME, 40006, [8, 8, 8, 8], 53, &query);
            rows.push(("DNS over UDP", packet, udp_word));
        }
        for (packet_name, packet, want) in &rows {
            assert_eq!(bed.word(packet).await, *want, "{what}: {packet_name}");
        }
        let (dialed, sent) = (bed.out.dialed(), bed.out.udp.sent());
        let asked = bed.asked.1.lock().unwrap().clone();
        if strict {
            assert!(dialed.is_empty(), "{what}: {dialed:?}");
            assert!(sent.is_empty(), "{what}: {sent:?}");
            assert!(asked.is_empty(), "{what}: {asked:?}");
        } else {
            assert!(dialed.len() >= 2 && !sent.is_empty(), "{what}");
            assert_eq!(asked.is_empty(), dns == "off", "{what}: {asked:?}");
        }
    }
}
