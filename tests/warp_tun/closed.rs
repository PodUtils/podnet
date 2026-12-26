//! What reaches a real interface of `warp tun`: each kind of a new inbound
//! flow, over IPv4 and IPv6, as a raw packet of the edge.
//!
//! A refused packet must not reach the interface: the kernel counts only the
//! permitted packet behind it, and no answer comes. Each kind has a row that
//! passes, so that a row with no answer proves the firewall. Fragments, the
//! extension headers of IPv6 and TCP with no SYN are in the unit tests of the
//! firewall only.

use std::net::Ipv6Addr;

use super::*;

/// The rules of the command for [`each_flow_meets_its_rule`].
pub const RULES: [&str; 6] = [
    "tcp:7022",
    "tcp:7024@100.96.0.0/12",
    "udp:7024@100.96.0.0/12",
    "udp:7024@fd00:66::/64",
    "icmp@100.96.0.0/12",
    "icmp@fd00:66::/64",
];
/// The IPv6 address of the device in each record of the stand-in API.
const DEVICE6: Ipv6Addr = Ipv6Addr::new(0x2606, 0x4700, 0x110, 0x8000, 0, 0, 0, 2);

const TCP: u8 = 6;
const UDP: u8 = 17;
const ICMP: u8 = 1;
const ICMP6: u8 = 58;

/// The checksum of the internet over `parts`.
fn checksum(parts: &[&[u8]]) -> [u8; 2] {
    let bytes = parts.concat();
    let mut sum: u32 = 0;
    for pair in bytes.chunks(2) {
        sum += u32::from(u16::from_be_bytes([pair[0], *pair.get(1).unwrap_or(&0)]));
    }
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    (!(sum as u16)).to_be_bytes()
}

/// A SYN, a datagram or an echo request from `source` to `port` of the device,
/// with valid checksums.
fn packet(source: IpAddr, proto: u8, port: u16) -> Vec<u8> {
    let ports = [40_000u16.to_be_bytes(), port.to_be_bytes()].concat();
    let (mut data, at) = match proto {
        TCP => {
            let rest = [0, 0, 0, 7, 0, 0, 0, 0, 5 << 4, 2, 0xff, 0xff, 0, 0, 0, 0];
            ([&ports[..], &rest].concat(), 16)
        }
        UDP => ([&ports[..], &[0, 12, 0, 0], b"ping"].concat(), 6),
        ICMP => (vec![8, 0, 0, 0, 0, 7, 0, 1], 2),
        _ => (vec![128, 0, 0, 0, 0, 7, 0, 1], 2),
    };
    let len = data.len() as u16;
    let (source, own) = match source {
        IpAddr::V4(ip) => (ip.octets().to_vec(), DEVICE.octets().to_vec()),
        IpAddr::V6(ip) => (ip.octets().to_vec(), DEVICE6.octets().to_vec()),
    };
    let pseudo = [&source[..], &own, &[0, proto], &len.to_be_bytes()].concat();
    let sum = match proto {
        ICMP => checksum(&[&data]),
        _ => checksum(&[&pseudo, &data]),
    };
    data[at..at + 2].copy_from_slice(&sum);
    if source.len() == 16 {
        let len = len.to_be_bytes();
        let head = [0x60, 0, 0, 0, len[0], len[1], proto, 64];
        return [&head[..], &source, &own, &data].concat();
    }
    let len = (len + 20).to_be_bytes();
    let mut head = vec![0x45, 0, len[0], len[1], 0, 1, 0x40, 0, 64, proto, 0, 0];
    head.extend([source, own].concat());
    let sum = checksum(&[&head]);
    head[10..12].copy_from_slice(&sum);
    head.extend(data);
    head
}

/// Whether `answer` is the one of a server to [`packet`]: a SYN+ACK, a
/// datagram from the port, or an echo reply.
fn is_answer(answer: &[u8], proto: u8, port: u16) -> bool {
    let (of, data) = match answer[0] >> 4 {
        4 => (answer[9], &answer[20..]),
        _ => (answer[6], &answer[40..]),
    };
    let from_port = data[..2] == port.to_be_bytes();
    of == proto
        && match proto {
            TCP => from_port && data[13] & 0x12 == 0x12,
            UDP => from_port,
            ICMP => data[0] == 0,
            _ => data[0] == 129,
        }
}

/// Whether `answer` is an ICMP error.
fn is_error(answer: &[u8]) -> bool {
    match answer[0] >> 4 {
        4 => answer[9] == ICMP && answer[20] == 3,
        _ => answer[6] == ICMP6 && answer[40] < 128,
    }
}

/// The packets that the kernel got from the TUN.
fn received() -> u64 {
    let text = std::fs::read_to_string("/proc/self/net/dev").unwrap();
    let line = text.lines().find_map(|l| l.trim().strip_prefix("podnet0:"));
    let packets = line.unwrap().split_whitespace().nth(1);
    packets.unwrap().parse().unwrap()
}

/// The command runs with [`RULES`].
pub async fn each_flow_meets_its_rule(network: &Network) {
    // A server of each kind on each port and each address, as Docker publishes
    // a port. The answers go back into the TUN in each mode of the routes.
    for net in ["100.96.0.0/12", "198.51.100.0/24"] {
        sh(&format!("ip route replace {net} dev podnet0")).unwrap();
    }
    for net in ["fd00:66::/64", "2001:db8:5::/64"] {
        sh(&format!("ip -6 route replace {net} dev podnet0")).unwrap();
    }
    let mut tasks = tokio::task::JoinSet::new();
    for port in [7022, 7023, 7024] {
        let tcp = tokio::net::TcpListener::bind(("::", port)).await.unwrap();
        let udp = tokio::net::UdpSocket::bind(("::", port)).await.unwrap();
        tasks.spawn(async move {
            let mut kept = Vec::new();
            while let Ok(stream) = tcp.accept().await {
                kept.push(stream);
            }
        });
        tasks.spawn(async move {
            let mut buf = [0; 64];
            while let Ok((n, from)) = udp.recv_from(&mut buf).await {
                let _ = udp.send_to(&buf[..n], from).await;
            }
        });
    }
    let near: [IpAddr; 2] = [warp_edge::NEAR.into(), warp_edge::NEAR6.into()];
    let far: [IpAddr; 2] = [warp_edge::FAR.into(), warp_edge::FAR6.into()];
    let mut faults = Vec::new();
    for (name, source, proto, port, passes) in [
        ("TCP, the open port", near[0], TCP, 7022, true),
        ("TCP, the open port", near[1], TCP, 7022, true),
        ("TCP, the open port", far[0], TCP, 7022, true),
        ("TCP, the open port", far[1], TCP, 7022, true),
        ("TCP, a closed port", near[0], TCP, 7023, false),
        ("TCP, a closed port", near[1], TCP, 7023, false),
        ("TCP, the net of the rule", near[0], TCP, 7024, true),
        ("TCP, another source", far[0], TCP, 7024, false),
        ("TCP, the other family", near[1], TCP, 7024, false),
        ("UDP, a closed port", near[0], UDP, 7023, false),
        ("UDP, a closed port", near[1], UDP, 7023, false),
        ("UDP, the port of a TCP rule", near[0], UDP, 7022, false),
        ("UDP, the net of the rule", near[0], UDP, 7024, true),
        ("UDP, the net of the rule", near[1], UDP, 7024, true),
        ("UDP, another source", far[0], UDP, 7024, false),
        ("UDP, another source", far[1], UDP, 7024, false),
        ("an echo request, its net", near[0], ICMP, 0, true),
        ("an echo request, its net", near[1], ICMP6, 0, true),
        ("an echo request, another source", far[0], ICMP, 0, false),
        ("an echo request, another source", far[1], ICMP6, 0, false),
    ] {
        network.take();
        let before = received();
        network.send(packet(source, proto, port)).await;
        // Behind a packet that must not pass goes one that does. The packets
        // keep their order: with its answer, the row is decided.
        let last = match passes {
            true => (proto, port),
            false => {
                network.send(packet(near[0], UDP, 7024)).await;
                (UDP, 7024)
            }
        };
        // The answer to the permitted packet goes to its own source.
        let is_last = |a: &Vec<u8>| {
            is_answer(a, last.0, last.1)
                && (passes || a[0] >> 4 == 4 && a[16..20] == warp_edge::NEAR.octets())
        };
        let start = Instant::now();
        let mut answers = Vec::new();
        while start.elapsed() < LIMIT && !answers.iter().any(is_last) {
            tokio::time::sleep(Duration::from_millis(5)).await;
            answers.extend(network.take());
        }
        if !passes {
            assert!(answers.iter().any(is_last), "{name}: no permitted packet");
            answers.retain(|a| !is_last(a));
        }
        // The SYN+ACK of a row before can come again: it is no answer here.
        answers.retain(|a| is_answer(a, proto, port) || is_error(a));
        let answered = answers.iter().any(|a| is_answer(a, proto, port));
        let reached = received() - before;
        let right = match passes {
            true => answered && reached == 1,
            // The one packet is the permitted one.
            false => answers.is_empty() && reached == 1,
        };
        if !right {
            faults.push(format!(
                "{name} from {source}: it must {}, {reached} packets reached the interface, {} answers",
                if passes { "pass" } else { "not pass" },
                answers.len()
            ));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    tasks.shutdown().await;
}
