//! The published UDP ports of a guest (T-863, GitHub #1021) over a
//! `unix-eth:` wire: the datagrams of a client go into the guest, and the
//! answers of the guest go back from the listener that the client used.

use std::net::{Ipv4Addr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use super::kit::Fake;
use super::unix_eth_tests::{recv, send};
use super::wire;
use crate::router::{parse, Router};

const GATEWAY: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 1);
const GUEST: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 2);
const GUEST_MAC: [u8; 6] = [0x5a, 0x94, 0xef, 0xe4, 0x0c, 0xee];
const SERVICE: u16 = 41641;

/// Two free UDP ports of the loopback (both bound at once: they differ).
fn free_udp_ports() -> (u16, u16) {
    let one = UdpSocket::bind("127.0.0.1:0").unwrap();
    let two = UdpSocket::bind("127.0.0.1:0").unwrap();
    (
        one.local_addr().unwrap().port(),
        two.local_addr().unwrap().port(),
    )
}

/// An Ethernet frame of the guest to `router_mac`: IPv4 and UDP from the
/// guest at `sport` to the gateway at `dport`.
fn udp_frame(router_mac: &[u8], sport: u16, dport: u16, payload: &[u8]) -> Vec<u8> {
    let mut frame = router_mac.to_vec();
    frame.extend_from_slice(&GUEST_MAC);
    frame.extend_from_slice(&[0x08, 0x00]);
    let total = (20 + 8 + payload.len()) as u16;
    let mut ip = vec![0x45, 0, 0, 0, 0, 1, 0x40, 0, 64, 17, 0, 0];
    ip[2..4].copy_from_slice(&total.to_be_bytes());
    ip.extend_from_slice(&GUEST.octets());
    ip.extend_from_slice(&GATEWAY.octets());
    let sum = ip
        .chunks(2)
        .fold(0u32, |s, w| s + u32::from(u16::from_be_bytes([w[0], w[1]])));
    let sum = !(((sum & 0xffff) + (sum >> 16)) as u16);
    ip[10..12].copy_from_slice(&sum.to_be_bytes());
    frame.extend_from_slice(&ip);
    frame.extend_from_slice(&sport.to_be_bytes());
    frame.extend_from_slice(&dport.to_be_bytes());
    frame.extend_from_slice(&((8 + payload.len()) as u16).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(payload);
    frame
}

/// The next UDP datagram to the guest at SERVICE: its source port (the port
/// of the gateway) and its payload.
fn next_datagram(guest: &std::os::fd::OwnedFd) -> (u16, Vec<u8>) {
    loop {
        let frame = recv(guest, Duration::from_secs(5)).expect("a datagram into the guest");
        if frame.len() < 14 + 28 || frame[12..14] != [0x08, 0x00] || frame[14 + 9] != 17 {
            continue;
        }
        let ip = &frame[14..];
        let ihl = usize::from(ip[0] & 0x0f) * 4;
        assert_eq!(&ip[12..16], &GATEWAY.octets());
        assert_eq!(&ip[16..20], &GUEST.octets());
        let udp = &ip[ihl..];
        assert_eq!(u16::from_be_bytes([udp[2], udp[3]]), SERVICE);
        let len = usize::from(u16::from_be_bytes([udp[4], udp[5]]));
        return (u16::from_be_bytes([udp[0], udp[1]]), udp[8..len].to_vec());
    }
}

/// T-863: one guest service on two published UDP ports. A client's
/// datagram reaches the guest; the answer of the guest comes back from the
/// published port that the client used, also for the second listener with
/// the same client and guest address; a datagram of another guest port to
/// the port of a mapping goes nowhere.
#[test]
fn published_udp_answers_come_back_from_the_listener_of_the_client() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("net.sock");
    let (one, two) = free_udp_ports();
    let extra = format!(
        "    publish:\n      - udp:127.0.0.1:{one}=192.168.127.2:{SERVICE}\n      - udp:127.0.0.1:{two}=192.168.127.2:{SERVICE}\n      - 127.0.0.1:{one}=192.168.127.2:22\n"
    );
    let config = parse(&format!(
        "networks:\n  a: direct\nguests:\n  - wire: unix-eth:{}\n    net: 192.168.127.0/24\n    via: a\n{extra}",
        sock.display()
    ))
    .unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut ways = std::collections::HashMap::new();
    ways.insert("a".to_string(), Fake::new("a").way());
    let router = {
        let _enter = rt.enter();
        Router::build(&config, ways).unwrap()
    };
    let served = router.guests[0].clone();
    let task = rt.spawn(Arc::clone(&served).serve(served.open(false).unwrap()));
    let guest = (0..100)
        .find_map(|_| {
            let fd = wire::connect_seqpacket(&sock).ok();
            if fd.is_none() {
                std::thread::sleep(Duration::from_millis(20));
            }
            fd
        })
        .expect("the guest connects");
    // ARP: the guest asks for the gateway, and learns the MAC of the router.
    let mut arp = vec![0xff; 6];
    arp.extend_from_slice(&GUEST_MAC);
    arp.extend_from_slice(&[0x08, 0x06, 0, 1, 8, 0, 6, 4, 0, 1]);
    arp.extend_from_slice(&GUEST_MAC);
    arp.extend_from_slice(&GUEST.octets());
    arp.extend_from_slice(&[0; 6]);
    arp.extend_from_slice(&GATEWAY.octets());
    arp.resize(60, 0);
    send(&guest, &arp);
    let reply = recv(&guest, Duration::from_secs(5)).expect("the ARP reply");
    let router_mac = reply[6..12].to_vec();

    let client = UdpSocket::bind("127.0.0.1:0").unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = [0u8; 64];
    let mut ports = Vec::new();
    for (listener, word) in [(one, "one"), (two, "two")] {
        client
            .send_to(format!("ping {word}").as_bytes(), ("127.0.0.1", listener))
            .unwrap();
        let (gateway_port, payload) = next_datagram(&guest);
        assert_eq!(payload, format!("ping {word}").as_bytes());
        send(
            &guest,
            &udp_frame(
                &router_mac,
                SERVICE,
                gateway_port,
                format!("pong {word}").as_bytes(),
            ),
        );
        let (n, from) = client.recv_from(&mut buf).expect("the answer of the guest");
        assert_eq!(&buf[..n], format!("pong {word}").as_bytes());
        assert_eq!(
            from.port(),
            listener,
            "the answer comes from the listener of the client"
        );
        ports.push(gateway_port);
    }
    assert_ne!(ports[0], ports[1], "one mapping for each listener");
    // Another port of the guest to the port of a mapping goes nowhere.
    send(
        &guest,
        &udp_frame(&router_mac, SERVICE + 1, ports[0], b"not the service"),
    );
    client
        .set_read_timeout(Some(Duration::from_millis(400)))
        .unwrap();
    assert!(
        client.recv_from(&mut buf).is_err(),
        "no datagram from another guest port"
    );
    task.abort();
}
