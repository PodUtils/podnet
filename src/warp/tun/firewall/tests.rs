use super::packet::{ICMP, ICMP6, UDP};
use super::*;

mod table;

const HOST4: [u8; 4] = [100, 96, 0, 2];
const PEER4: [u8; 4] = [100, 96, 0, 7];
const HOST6: [u8; 16] = [0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];
const PEER6: [u8; 16] = [0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7];

const SYN_ACK: u8 = 0x12;
const FIN: u8 = 0x11;
const RST: u8 = 0x04;

fn tcp(sport: u16, dport: u16, flags: u8) -> Vec<u8> {
    let mut p = [sport.to_be_bytes(), dport.to_be_bytes()].concat();
    p.extend([
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        1,
        5 << 4,
        flags,
        0xff,
        0xff,
        0,
        0,
        0,
        0,
    ]);
    p
}

fn udp(sport: u16, dport: u16) -> Vec<u8> {
    let mut p = [sport.to_be_bytes(), dport.to_be_bytes()].concat();
    p.extend([0, 12, 0, 0, 1, 2, 3, 4]);
    p
}

/// An ICMP message of the type `kind` with 4 bytes after its checksum.
fn icmp(kind: u8, word: u16, rest: &[u8]) -> Vec<u8> {
    let mut p = vec![kind, 0, 0, 0];
    p.extend(word.to_be_bytes());
    p.extend([0, 1]);
    p.extend(rest);
    p
}

/// An IPv4 packet. `fragment`: its field of the flags and the offset.
fn v4f(src: [u8; 4], dst: [u8; 4], proto: u8, fragment: u16, data: &[u8]) -> Vec<u8> {
    let mut p = vec![0x45, 0];
    p.extend((20 + data.len() as u16).to_be_bytes());
    p.extend([0x12, 0x34]);
    p.extend(fragment.to_be_bytes());
    p.extend([64, proto, 0, 0]);
    p.extend(src);
    p.extend(dst);
    p.extend(data);
    p
}

fn v4(src: [u8; 4], dst: [u8; 4], proto: u8, data: &[u8]) -> Vec<u8> {
    v4f(src, dst, proto, 0x4000, data)
}

fn v6(src: [u8; 16], dst: [u8; 16], next: u8, data: &[u8]) -> Vec<u8> {
    let mut p = vec![0x60, 0, 0, 0];
    p.extend((data.len() as u16).to_be_bytes());
    p.extend([next, 64]);
    p.extend(src);
    p.extend(dst);
    p.extend(data);
    p
}

/// An extension header of 8 bytes before `data`.
fn extension(next: u8, data: &[u8]) -> Vec<u8> {
    [&[next, 0, 1, 4, 0, 0, 0, 0][..], data].concat()
}

/// The fragment header of IPv6 before `data`.
fn fragment6(next: u8, offset: u16, more: bool, data: &[u8]) -> Vec<u8> {
    let field = (offset << 3 | u16::from(more)).to_be_bytes();
    [&[next, 0, field[0], field[1], 0, 0, 0, 9][..], data].concat()
}

/// The addresses of the tunnel.
fn own() -> Vec<IpAddr> {
    vec![HOST4.into(), HOST6.into()]
}

fn firewall(rules: &[&str]) -> Firewall {
    Firewall::new(rules.iter().map(|r| r.parse().unwrap()).collect(), own())
}

enum Step {
    /// A packet of the host.
    Out(Vec<u8>),
    /// A packet of the session, which passes.
    In(Vec<u8>),
    /// A packet of the session, which the firewall drops.
    Drop(Vec<u8>),
    /// Seconds that pass.
    Wait(u32),
}
use Step::{Drop, In, Out, Wait};

fn play(name: &str, rules: &[&str], steps: Vec<Step>) {
    let fw = firewall(rules);
    let (mut now, mut dropped) = (0, 0);
    for (n, step) in steps.into_iter().enumerate() {
        match step {
            Out(p) => assert!(fw.outbound_at(&p, now), "{name}, step {n}: out"),
            In(p) => assert!(fw.inbound_at(&p, now), "{name}, step {n}: it must pass"),
            Drop(p) => {
                dropped += 1;
                assert!(
                    !fw.inbound_at(&p, now),
                    "{name}, step {n}: it must not pass"
                );
            }
            Wait(s) => now += s,
        }
    }
    assert_eq!(fw.refused().inbound(), dropped, "{name}: the count");
}

/// One family of the addresses: the packets of the host and of a peer.
type Way = fn(u8, &[u8]) -> Vec<u8>;
const OUT4: Way = |proto, data| v4(HOST4, PEER4, proto, data);
const IN4: Way = |proto, data| v4(PEER4, HOST4, proto, data);
const OUT6: Way = |proto, data| v6(HOST6, PEER6, proto, data);
const IN6: Way = |proto, data| v6(PEER6, HOST6, proto, data);

#[test]
fn a_new_inbound_flow_is_closed_and_an_answer_passes() {
    // The ICMP protocol, its echo, its reply, and its errors.
    let four = (
        OUT4,
        IN4,
        ICMP,
        8,
        0,
        &[3u8, 11, 12][..],
        &[4u8, 5, 9, 13][..],
    );
    let six = (
        OUT6,
        IN6,
        ICMP6,
        128,
        129,
        &[1, 2, 3, 4][..],
        &[133, 134, 135, 137][..],
    );
    for (name, (out, inp, ping, echo, reply, errors, others)) in [("IPv4", four), ("IPv6", six)] {
        let t = |s, d, f| tcp(s, d, f);
        play(
            name,
            &[],
            vec![
                Drop(inp(TCP, &t(40000, 22, SYN))),
                Drop(inp(TCP, &t(40000, 22, ACK))),
                Drop(inp(UDP, &udp(40000, 53))),
                Drop(inp(ping, &icmp(echo, 7, &[]))),
                Drop(inp(ping, &icmp(reply, 7, &[]))),
                Drop(inp(47, &[0; 8])),
                // The flows of the host, each with its answer only.
                Out(out(TCP, &t(50000, 443, SYN))),
                In(inp(TCP, &t(443, 50000, SYN_ACK))),
                Drop(inp(TCP, &t(443, 50001, SYN_ACK))),
                Drop(inp(TCP, &t(444, 50000, SYN_ACK))),
                Drop(inp(TCP, &t(443, 50000, SYN))),
                Drop(inp(UDP, &udp(443, 50000))),
                Out(out(UDP, &udp(50000, 53))),
                In(inp(UDP, &udp(53, 50000))),
                Out(out(ping, &icmp(echo, 7, &[]))),
                In(inp(ping, &icmp(reply, 7, &[]))),
                Drop(inp(ping, &icmp(reply, 8, &[]))),
                Out(out(47, &[0; 8])),
                In(inp(47, &[0; 8])),
            ],
        );
        // An error passes when it quotes a flow of the host. The path MTU
        // needs it. The quote holds 8 bytes after the IP header.
        let quote =
            |data: Vec<u8>| out(TCP, &data)[..if name == "IPv4" { 28 } else { 48 }].to_vec();
        for kind in errors {
            play(
                name,
                &[],
                vec![
                    Drop(inp(ping, &icmp(*kind, 0, &quote(t(50000, 443, ACK))))),
                    Out(out(TCP, &t(50000, 443, SYN))),
                    In(inp(ping, &icmp(*kind, 0, &quote(t(50000, 443, ACK))))),
                    Drop(inp(ping, &icmp(*kind, 0, &quote(t(50001, 443, ACK))))),
                    // The quote of a packet of the peer.
                    Drop(inp(ping, &icmp(*kind, 0, &inp(TCP, &t(443, 50000, ACK))))),
                    Drop(inp(ping, &icmp(*kind, 0, &[]))),
                ],
            );
            // A flow to an open port has no entry: its errors pass too.
            play(
                name,
                &["tcp:22"],
                vec![
                    In(inp(ping, &icmp(*kind, 0, &quote(t(22, 40000, ACK))))),
                    Drop(inp(ping, &icmp(*kind, 0, &quote(t(23, 40000, ACK))))),
                    // A packet that this host did not send.
                    Drop(inp(ping, &icmp(*kind, 0, &inp(TCP, &t(22, 40000, ACK))))),
                ],
            );
        }
        // A redirect and a router message are no errors of a flow.
        for kind in others {
            play(
                name,
                &["icmp", "tcp:1-65535"],
                vec![Drop(inp(ping, &icmp(*kind, 0, &quote(t(50000, 443, ACK)))))],
            );
        }
    }
}

#[test]
fn the_rules_of_allow_in_open_what_they_name() {
    let syn = |port| tcp(40000, port, SYN);
    // (the rules, the packet, whether it passes)
    for (rules, packet, passes) in [
        (&["tcp:22"][..], IN4(TCP, &syn(22)), true),
        (&["tcp:22"], IN6(TCP, &syn(22)), true),
        (&["tcp:22"], IN4(TCP, &syn(23)), false),
        (&["tcp:22"], IN4(UDP, &udp(1, 22)), false),
        (&["udp:5000-5002"], IN4(UDP, &udp(1, 4999)), false),
        (&["udp:5000-5002"], IN4(UDP, &udp(1, 5000)), true),
        (&["udp:5000-5002"], IN6(UDP, &udp(1, 5002)), true),
        (&["udp:5000-5002"], IN4(UDP, &udp(1, 5003)), false),
        (
            &["tcp:80", "tcp:22@100.96.0.0/12"],
            IN4(TCP, &syn(22)),
            true,
        ),
        (
            &["tcp:22@100.96.0.0/12"],
            v4([100, 112, 0, 1], HOST4, TCP, &syn(22)),
            false,
        ),
        (&["tcp:22@100.96.0.0/12"], IN6(TCP, &syn(22)), false),
        (&["tcp:22@100.96.0.7"], IN4(TCP, &syn(22)), true),
        (&["tcp:22@100.96.0.8"], IN4(TCP, &syn(22)), false),
        (&["tcp:22@fd00::/8"], IN6(TCP, &syn(22)), true),
        (&["tcp:22@fd00::/8"], IN4(TCP, &syn(22)), false),
        (&["tcp:22@0.0.0.0/0"], IN4(TCP, &syn(22)), true),
        (&["tcp:22@0.0.0.0/0"], IN6(TCP, &syn(22)), false),
        (&["icmp"], IN4(ICMP, &icmp(8, 1, &[])), true),
        (&["icmp"], IN6(ICMP6, &icmp(128, 1, &[])), true),
        (&["icmp"], IN4(TCP, &syn(22)), false),
        (&["tcp:22"], IN4(ICMP, &icmp(8, 1, &[])), false),
        (&["all@100.96.0.0/12"], IN4(47, &[0; 8]), true),
        (&["all@100.96.0.0/12"], IN6(TCP, &syn(22)), false),
        (&["all"], IN6(TCP, &syn(22)), true),
        // Open: also what the firewall can not read.
        (&["all"], vec![0x45, 0, 0], true),
    ] {
        let fw = firewall(rules);
        assert_eq!(fw.inbound(&packet), passes, "{rules:?} {packet:02x?}");
        assert_eq!(fw.refused().inbound(), u64::from(!passes), "{rules:?}");
    }
    for bad in [
        "",
        "tcp",
        "tcp:",
        "tcp:0",
        "tcp:65536",
        "tcp:9-8",
        "tcp:ssh",
        "sctp:1",
        "icmp:1",
        "all:1",
        "tcp:22@",
        "tcp:22@100.96.0.0/33",
        "tcp:22@100.96.0.0/",
        "tcp:22@name",
        "22",
    ] {
        assert!(bad.parse::<AllowIn>().is_err(), "{bad:?}");
    }
    let shown = "udp:53@100.96.0.9/12".parse::<AllowIn>().unwrap();
    assert_eq!(shown.to_string(), "udp:53@100.96.0.0/12");
}

#[test]
fn a_flow_ends_with_its_connection_and_with_its_time() {
    let out = |f| Out(OUT4(TCP, &tcp(50000, 443, f)));
    let packet = |f| IN4(TCP, &tcp(443, 50000, f));
    let (o, i) = (OUT4(UDP, &udp(5000, 53)), IN4(UDP, &udp(53, 5000)));
    for (name, steps) in [
        (
            "no answer",
            vec![out(SYN), Wait(131), Drop(packet(SYN_ACK))],
        ),
        (
            "a slow answer",
            vec![
                out(SYN),
                Wait(130),
                In(packet(SYN_ACK)),
                Wait(80_000),
                In(packet(ACK)),
            ],
        ),
        (
            "both ends close",
            vec![
                out(SYN),
                In(packet(SYN_ACK)),
                out(FIN),
                In(packet(FIN)),
                out(ACK),
                Wait(60),
                In(packet(ACK)),
                Wait(61),
                Drop(packet(ACK)),
            ],
        ),
        (
            "one end closes",
            vec![
                out(SYN),
                In(packet(SYN_ACK)),
                out(FIN),
                Wait(3600),
                In(packet(ACK)),
            ],
        ),
        (
            "a reset",
            vec![
                out(SYN),
                In(packet(RST)),
                Wait(10),
                In(packet(RST)),
                Wait(1),
                Drop(packet(ACK)),
            ],
        ),
        // A reset that the host does not take, for example a false one.
        (
            "a false reset",
            vec![
                out(SYN),
                In(packet(SYN_ACK)),
                In(packet(RST)),
                out(ACK),
                Wait(3600),
                In(packet(ACK)),
            ],
        ),
        (
            "the port again",
            vec![
                out(SYN),
                In(packet(SYN_ACK)),
                out(FIN),
                In(packet(FIN)),
                out(SYN),
                Wait(100),
                In(packet(SYN_ACK)),
            ],
        ),
        // A connection from before the start of podnet.
        (
            "no SYN seen",
            vec![Drop(packet(ACK)), out(ACK), In(packet(ACK))],
        ),
        ("a reset opens nothing", vec![out(RST), Drop(packet(ACK))]),
        (
            "UDP with no answer",
            vec![Out(o.clone()), Wait(61), Drop(i.clone())],
        ),
        (
            "UDP with answers",
            vec![
                Out(o),
                In(i.clone()),
                Wait(300),
                In(i.clone()),
                Wait(301),
                Drop(i),
            ],
        ),
    ] {
        play(name, &[], steps);
    }
}

#[test]
fn fragments_follow_their_first_one() {
    const MORE: u16 = 0x2000;
    let first4 = |port| v4f(PEER4, HOST4, UDP, MORE, &udp(1, port));
    let later4 = |offset| v4f(PEER4, HOST4, UDP, offset, &[0; 8]);
    let first6 = |port| IN6(44, &fragment6(UDP, 0, true, &udp(1, port)));
    let later6 = |offset| IN6(44, &fragment6(UDP, offset, false, &[0; 8]));
    for (name, first, closed, later, tiny) in [
        ("IPv4", first4(53), first4(54), later4(2), later4(1)),
        ("IPv6", first6(53), first6(54), later6(2), later6(1)),
    ] {
        play(
            name,
            &["udp:53"],
            vec![
                Drop(later.clone()),
                Drop(closed),
                Drop(later.clone()),
                In(first),
                In(later.clone()),
                // It would write over the flags of a TCP header.
                Drop(tiny),
                Wait(31),
                Drop(later),
            ],
        );
    }
    // A first fragment that does not hold the TCP header, and an IPv6
    // fragment header with no fragment.
    let short = v4f(PEER4, HOST4, TCP, MORE, &tcp(1, 53, SYN)[..16]);
    play("short", &["tcp:53"], vec![Drop(short)]);
    let whole = IN6(44, &fragment6(UDP, 0, false, &udp(1, 53)));
    play("atomic", &["udp:53"], vec![In(whole), Drop(later6(2))]);
}

#[test]
fn the_headers_of_ipv6_are_read_and_a_short_packet_is_dropped() {
    let syn = tcp(40000, 22, SYN);
    let nested = |n: usize| {
        let mut data = syn.clone();
        for at in 0..n {
            data = extension(if at == 0 { TCP } else { 60 }, &data);
        }
        IN6(if n == 0 { TCP } else { 60 }, &data)
    };
    for (n, passes) in [(0, true), (1, true), (8, true), (9, false)] {
        assert_eq!(
            firewall(&["tcp:22"]).inbound(&nested(n)),
            passes,
            "{n} headers"
        );
        assert!(
            !firewall(&["tcp:23"]).inbound(&nested(n)),
            "{n} headers, closed"
        );
    }
    let mut routed = extension(TCP, &syn);
    routed[1] = 200;
    assert!(
        !firewall(&["tcp:22"]).inbound(&IN6(43, &routed)),
        "past the end"
    );
    // Each cut of a good packet is dropped, and none panics. So is a length
    // of its header that is larger than the packet.
    for good in [
        IN4(TCP, &syn),
        nested(0),
        nested(2),
        IN6(44, &fragment6(TCP, 0, true, &syn)),
    ] {
        let fw = firewall(&["tcp:22", "icmp"]);
        for len in 0..good.len() {
            assert!(!fw.inbound(&good[..len]), "{len} bytes of {good:02x?}");
            fw.outbound(&good[..len]);
        }
        assert_eq!(fw.refused().malformed, good.len() as u64);
        assert!(fw.inbound(&good));
    }
    // Each value of each byte of the headers: no panic.
    for good in [
        IN4(TCP, &syn),
        nested(2),
        IN4(ICMP, &icmp(3, 0, &OUT4(TCP, &syn))),
    ] {
        let fw = firewall(&["tcp:22"]);
        for at in 0..good.len() {
            for value in 0..=255 {
                let mut p = good.clone();
                p[at] = value;
                fw.inbound(&p);
                fw.outbound(&p);
            }
        }
    }
}

/// A rule opens the addresses of the tunnel, and no other one that this host
/// forwards to or listens on.
#[test]
fn a_rule_opens_the_addresses_of_the_tunnel_only() {
    let packets = |dst: [u8; 4]| {
        [
            v4(PEER4, dst, TCP, &tcp(40000, 22, SYN)),
            v4(PEER4, dst, UDP, &udp(40000, 5353)),
            v4(PEER4, dst, ICMP, &icmp(8, 1, &[])),
            v4(PEER4, dst, 47, &[0; 8]),
        ]
    };
    let six = |dst| v6(PEER6, dst, TCP, &tcp(40000, 22, SYN));
    let mut other6 = HOST6;
    other6[15] = 9;
    let named = ["tcp:22", "udp:5353", "icmp"];
    let net = ["all@100.96.0.0/12", "all@fd00::/8"];
    for (rules, passes) in [(&named[..], 3), (&net, 4)] {
        let fw = firewall(rules);
        let count = |dst| packets(dst).iter().filter(|p| fw.inbound(p)).count();
        assert_eq!(count(HOST4), passes, "{rules:?}");
        assert!(fw.inbound(&six(HOST6)), "{rules:?}");
        assert!(!fw.inbound(&six(other6)), "{rules:?}");
        let refused = fw.refused().last();
        // A container, a net behind this host, the loopback, a group.
        for dst in [
            [172, 17, 0, 2],
            [10, 0, 0, 5],
            [127, 0, 0, 1],
            [224, 0, 0, 251],
        ] {
            assert_eq!(count(dst), 0, "{rules:?} to {dst:?}");
        }
        assert_eq!(
            fw.refused().last(),
            refused,
            "no rule opens another address"
        );
        // An ICMP error for a packet of an open port of another address.
        let quote = v4([172, 17, 0, 2], PEER4, TCP, &tcp(22, 40000, ACK));
        let error = v4(PEER4, [172, 17, 0, 2], ICMP, &icmp(3, 0, &quote));
        assert!(!fw.inbound(&error), "{rules:?}");
        // The host opens no port there with an answer of its own.
        assert!(fw.outbound(&v4([172, 17, 0, 2], PEER4, TCP, &tcp(22, 40000, SYN_ACK))));
        assert_eq!(count([172, 17, 0, 2]), 0, "{rules:?}");
    }
    // `all` alone stays as before the firewall.
    let fw = firewall(&["all"]);
    assert!(packets([172, 17, 0, 2]).iter().all(|p| fw.inbound(p)));
}

/// The answer to a SYN that came another way makes no flow; a packet of a
/// connection that is older than the firewall does.
#[test]
fn an_answer_to_a_connection_opens_nothing() {
    for rules in [&[][..], &["tcp:23"]] {
        play(
            "a SYN+ACK",
            rules,
            vec![
                Out(OUT4(TCP, &tcp(22, 40000, SYN_ACK))),
                Drop(IN4(TCP, &tcp(40000, 22, ACK))),
                Out(OUT4(TCP, &tcp(22, 40000, ACK))),
                In(IN4(TCP, &tcp(40000, 22, ACK))),
            ],
        );
    }
    // Both ends open the connection at one time.
    play(
        "at one time",
        &[],
        vec![
            Out(OUT4(TCP, &tcp(500, 600, SYN))),
            In(IN4(TCP, &tcp(600, 500, SYN))),
            Out(OUT4(TCP, &tcp(500, 600, SYN_ACK))),
            In(IN4(TCP, &tcp(600, 500, ACK))),
        ],
    );
}

/// What a reader of the wrong bytes would let in, or keep out.
#[test]
fn the_lengths_and_the_offsets_of_a_packet_count() {
    let fw = || firewall(&["tcp:22"]);
    let syn = |port| tcp(40000, port, SYN);
    // IPv4 options in the form of a TCP header to port 22.
    let options = |port| {
        let mut p = IN4(TCP, &[&syn(22)[..], &syn(port)].concat());
        p[0] = 0x4a;
        p
    };
    assert!(!fw().inbound(&options(23)), "the port of the options");
    assert!(fw().inbound(&options(22)));
    // The TCP header is behind the end that the IP header gives.
    let mut four = IN4(TCP, &syn(22));
    four[2..4].copy_from_slice(&(20u16 + 8).to_be_bytes());
    let mut six = IN6(TCP, &syn(22));
    six[4..6].copy_from_slice(&8u16.to_be_bytes());
    // A TCP header that says that it is shorter than 20 bytes.
    let mut offset = syn(22);
    offset[12] = 4 << 4;
    for bad in [four, six, IN4(TCP, &offset), IN6(TCP, &offset)] {
        let fw = fw();
        assert!(!fw.inbound(&bad), "{bad:02x?}");
        assert_eq!(fw.refused().malformed, 1, "{bad:02x?}");
    }
    // Bytes behind the end change nothing.
    for good in [IN4(TCP, &syn(22)), IN6(TCP, &syn(22))] {
        assert!(fw().inbound(&[&good[..], &[0; 9]].concat()));
    }
    // An authentication header of 24 bytes: its length counts units of 4
    // bytes, less 2. The header of another kind would have 40.
    let auth = |port| {
        let mut data = vec![TCP, 4];
        data.resize(24, 0);
        data.extend(syn(port));
        IN6(51, &data)
    };
    assert!(fw().inbound(&auth(22)));
    assert!(!fw().inbound(&auth(23)));
    // An ICMP error of IPv4 with a quote of IPv6, from an address with the
    // same first bytes, for a flow of the host.
    let mut like4 = [0; 16];
    like4[..4].copy_from_slice(&HOST4);
    let sent = v6(like4, PEER6, TCP, &tcp(50000, 443, SYN));
    let fw = fw();
    assert!(fw.outbound(&sent));
    assert!(!fw.inbound(&IN4(ICMP, &icmp(3, 0, &sent))));
    assert!(fw.inbound(&v6(PEER6, like4, ICMP6, &icmp(1, 0, &sent))));
}

/// A flood of first fragments to an open port takes no place of an answer.
#[test]
fn the_fragments_of_open_ports_do_not_push_out_answers() {
    const MORE: u16 = 0x2000;
    let fw = firewall(&["udp:53"]);
    assert!(fw.outbound(&OUT4(UDP, &udp(5000, 443))));
    assert!(fw.inbound(&v4f(PEER4, HOST4, UDP, MORE, &udp(443, 5000))));
    for n in 0..200 {
        let first = v4f([100, 96, 1, n], HOST4, UDP, MORE, &udp(9, 53));
        assert!(fw.inbound(&first));
    }
    assert!(fw.inbound(&v4f(PEER4, HOST4, UDP, 2, &[0; 8])));
}

#[test]
fn the_last_refused_packet_names_its_rule() {
    let fw = firewall(&[]);
    assert_eq!(fw.refused().last(), None);
    for (packet, text) in [
        (IN4(TCP, &tcp(9, 22, SYN)), "tcp:22"),
        (IN4(UDP, &udp(9, 53)), "udp:53"),
        (IN4(ICMP, &icmp(8, 1, &[])), "icmp"),
        // Packets that open no flow keep the last one that does.
        (IN4(47, &[0; 8]), "icmp"),
        (IN4(TCP, &tcp(443, 50000, ACK)), "icmp"),
        (IN4(ICMP, &icmp(3, 0, &OUT4(TCP, &tcp(1, 2, SYN)))), "icmp"),
    ] {
        fw.inbound(&packet);
        assert_eq!(fw.refused().last(), Some((text.into(), PEER4.into())));
    }
}

/// T-996: the count of the refused packets says what they were.
#[test]
fn a_refused_packet_has_a_kind() {
    let quote = v4(HOST4, PEER4, UDP, &udp(5, 6));
    let echo = |kind| v4(PEER4, HOST4, ICMP, &icmp(kind, 7, &[]));
    for (kind, packet) in [
        ("tcp", v4(PEER4, HOST4, TCP, &tcp(1, 22, SYN))),
        ("late", v4(PEER4, HOST4, TCP, &tcp(443, 5000, FIN))),
        ("late", echo(0)),
        ("udp", v4(PEER4, HOST4, UDP, &udp(1, 53))),
        ("ping", echo(8)),
        ("icmp", v4(PEER4, HOST4, ICMP, &icmp(3, 0, &quote))),
        ("icmp", v4(PEER4, HOST4, ICMP, &icmp(5, 0, &quote))),
        ("other", v4(PEER4, HOST4, 47, &[0; 8])),
        ("malformed", v4(PEER4, HOST4, TCP, &[0; 3])),
        ("fragment", v4f(PEER4, HOST4, UDP, 9, &[0; 8])),
    ] {
        let firewall = firewall(&[]);
        assert!(!firewall.inbound(&packet), "{kind}");
        let by = serde_json::Value::from(firewall.refused().by_kind());
        assert_eq!(by, serde_json::json!({ kind: 1 }), "{packet:?}");
        assert_eq!(firewall.refused().inbound(), 1);
    }
}
/// The log tells what is new, one time.
#[test]
fn the_news_are_told_one_time() {
    let fw = Firewall::with_limit(vec![], own(), 1);
    let none = fw.refused();
    let out = |port, now| fw.outbound_at(&OUT4(TCP, &tcp(port, 443, SYN)), now);
    assert!(out(1, 0) && fw.inbound_at(&IN4(TCP, &tcp(443, 1, SYN_ACK)), 0));
    assert!(!out(2, 0) && !out(3, 0));
    let first = fw.refused();
    assert_eq!(first.news(&none), (Some(2), None));
    assert_eq!(first.news(&first), (None, None));
    // A refused SYN is news; the full table before it is not.
    fw.inbound_at(&IN4(TCP, &tcp(9, 22, SYN)), 0);
    let second = fw.refused();
    let port = Some(("tcp:22".to_string(), IpAddr::from(PEER4)));
    assert_eq!(second.news(&first), (None, port.clone()));
    assert_eq!(second.news(&none), (Some(2), port));
    // The same port again, and a late answer, are no news.
    fw.inbound_at(&IN4(TCP, &tcp(9, 22, SYN)), 0);
    fw.inbound_at(&IN4(TCP, &tcp(9, 23, ACK)), 0);
    assert_eq!(fw.refused().news(&second), (None, None));
}

/// The cost of the two calls. Run it in a release build:
/// `cargo test --release --lib firewall::tests::cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn cost_of_a_packet() {
    let fw = firewall(&["tcp:22", "tcp:80", "udp:5000-5100@100.96.0.0/12"]);
    for port in 1..40_000 {
        fw.outbound(&OUT4(TCP, &tcp(port, 443, SYN)));
    }
    let big = |mut p: Vec<u8>| {
        p.resize(1280, 0);
        let len = (1280u16).to_be_bytes();
        p[2..4].copy_from_slice(&len);
        p
    };
    for (name, packet, out) in [
        (
            "out, a known flow",
            big(OUT4(TCP, &tcp(500, 443, ACK))),
            true,
        ),
        (
            "in, a known flow",
            big(IN4(TCP, &tcp(443, 500, ACK))),
            false,
        ),
        ("in, an open port", big(IN4(TCP, &tcp(9, 22, ACK))), false),
        ("in, refused", big(IN4(TCP, &tcp(9, 23, SYN))), false),
        (
            "in, a known flow (IPv6)",
            IN6(TCP, &tcp(443, 500, ACK)),
            false,
        ),
    ] {
        const N: u32 = 5_000_000;
        fw.outbound(&OUT6(TCP, &tcp(500, 443, ACK)));
        let start = Instant::now();
        for _ in 0..N {
            let packet = std::hint::black_box(&packet[..]);
            std::hint::black_box(if out {
                fw.outbound(packet)
            } else {
                fw.inbound(packet)
            });
        }
        println!("{name}: {} ns", start.elapsed().as_nanos() / u128::from(N));
    }
}
