//! The `unix-eth:` wire (a `SOCK_SEQPACKET` socket of Ethernet frames: the
//! `bess` transport of User-Mode Linux) and the published ports of a guest.

use std::io::Write as _;
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::kit::Fake;
use super::veth::Frames;
use super::wire::{self, WireSpec};
use super::Opened;
use crate::router::{parse, Router};

const GATEWAY: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 1);
const GUEST: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 2);
const GUEST_MAC: [u8; 6] = [0x5a, 0x94, 0xef, 0xe4, 0x0c, 0xee];

#[test]
fn unix_eth_wire_parses_and_shows() {
    let wire: WireSpec = "unix-eth:/run/g.sock".parse().unwrap();
    assert_eq!(wire, WireSpec::UnixEth("/run/g.sock".into()));
    assert_eq!(wire.to_string(), "unix-eth:/run/g.sock");
    assert!("unix-eth:".parse::<WireSpec>().is_err());
    // `unix:` stays a wire of IP packets.
    assert_eq!(
        "unix:/run/g.sock".parse::<WireSpec>().unwrap(),
        WireSpec::Unix("/run/g.sock".into())
    );
}

fn file(wire: &str, extra: &str) -> String {
    format!(
        "networks:\n  a: direct\nguests:\n  - wire: {wire}\n    net: 192.168.127.0/24\n    via: a\n{extra}"
    )
}

#[test]
fn unix_eth_takes_the_mtu_of_passt_and_the_others_do_not() {
    assert!(parse(&file("unix-eth:/tmp/x.sock", "    mtu: 65520\n")).is_ok());
    assert!(parse(&file("unix-eth:/tmp/x.sock", "    mtu: 65521\n")).is_err());
    assert!(parse(&file("unix:/tmp/x.sock", "    mtu: 65520\n")).is_err());
}

#[test]
fn publish_entries_are_checked() {
    let ok = "    publish:\n      - 127.0.0.1:2022=192.168.127.2:22\n";
    assert!(parse(&file("unix-eth:/tmp/x.sock", ok)).is_ok());
    for bad in [
        "127.0.0.1:2022=10.0.0.2:22",      // outside the net
        "127.0.0.1:2022=192.168.127.1:22", // the gateway
        "127.0.0.1:2022=192.168.127.2:0",
        "127.0.0.1:2022",
        "2022=192.168.127.2:22",
    ] {
        let text = file(
            "unix-eth:/tmp/x.sock",
            &format!("    publish:\n      - {bad}\n"),
        );
        assert!(parse(&text).is_err(), "{bad}");
    }
    let twice = "    publish:\n      - 127.0.0.1:2022=192.168.127.2:22\n      - 127.0.0.1:2022=192.168.127.2:23\n";
    assert!(parse(&file("unix-eth:/tmp/x.sock", twice)).is_err());
}

/// A packet to a guest address with no MAC address becomes an ARP request on
/// a wire with one peer, and goes nowhere on a shared wire. The ARP reply of
/// the guest teaches its MAC address.
#[test]
fn point_to_point_frames_ask_for_an_unknown_guest() {
    let net = "192.168.127.0/24".parse().unwrap();
    let mut packet = vec![0u8; 40];
    packet[0] = 0x45;
    packet[2..4].copy_from_slice(&40u16.to_be_bytes());
    packet[9] = 6;
    packet[12..16].copy_from_slice(&GATEWAY.octets());
    packet[16..20].copy_from_slice(&GUEST.octets());
    assert!(Frames::new(net).frame(&packet).is_none());
    let frames = Frames::point_to_point(net);
    let ask = frames.frame(&packet).unwrap();
    assert_eq!(&ask[0..6], &[0xff; 6]);
    assert_eq!(&ask[12..14], &[0x08, 0x06]);
    assert_eq!(&ask[20..22], &[0, 1], "an ARP request");
    assert_eq!(&ask[38..42], &GUEST.octets());
    // The reply of the guest: 192.168.127.2 is at GUEST_MAC.
    let mut reply = ask[6..12].to_vec();
    reply.extend_from_slice(&GUEST_MAC);
    reply.extend_from_slice(&[0x08, 0x06, 0, 1, 8, 0, 6, 4, 0, 2]);
    reply.extend_from_slice(&GUEST_MAC);
    reply.extend_from_slice(&GUEST.octets());
    reply.extend_from_slice(&ask[22..28]);
    reply.extend_from_slice(&GATEWAY.octets());
    let mut out = vec![0u8; 100];
    assert_eq!(frames.take(&reply, &mut out), super::veth::Take::Drop);
    assert_eq!(frames.mac_of(GUEST), Some(GUEST_MAC));
    assert_eq!(&frames.frame(&packet).unwrap()[0..6], &GUEST_MAC);
    // An address outside the net is never flooded.
    packet[16..20].copy_from_slice(&[10, 0, 0, 2]);
    assert!(frames.frame(&packet).is_none());
}

fn recv(fd: &std::os::fd::OwnedFd, within: Duration) -> Option<Vec<u8>> {
    let end = Instant::now() + within;
    let mut buf = vec![0u8; 70000];
    while Instant::now() < end {
        // SAFETY: `buf` is a valid buffer of its length.
        let n = unsafe {
            libc::recv(
                fd.as_raw_fd(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                libc::MSG_DONTWAIT,
            )
        };
        if n > 0 {
            return Some(buf[..n as usize].to_vec());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn send(fd: &std::os::fd::OwnedFd, frame: &[u8]) {
    // SAFETY: `frame` is a valid buffer of its length.
    let n = unsafe { libc::send(fd.as_raw_fd(), frame.as_ptr().cast(), frame.len(), 0) };
    assert_eq!(n, frame.len() as isize);
}

/// The guest end of a `unix-eth:` wire as User-Mode Linux has it: it connects
/// to the socket of the router, asks ARP for the gateway and gets the answer;
/// a connection to a published port of the host comes to it as a TCP SYN to
/// its address and port, from the gateway.
#[test]
fn unix_eth_answers_arp_and_opens_a_published_port() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("net.sock");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let extra = format!("    publish:\n      - 127.0.0.1:{port}=192.168.127.2:22\n");
    let config = parse(&file(&format!("unix-eth:{}", sock.display()), &extra)).unwrap();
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
    let opened = served.open(false).unwrap();
    assert!(matches!(opened, Opened::FrameListener(_)));
    let task = rt.spawn(Arc::clone(&served).serve(opened));
    let mut guest = None;
    for _ in 0..100 {
        if let Ok(fd) = wire::connect_seqpacket(&sock) {
            guest = Some(fd);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let guest = guest.expect("the guest connects");

    // ARP: who has 192.168.127.1? tell 192.168.127.2
    let mut arp = vec![0xff; 6];
    arp.extend_from_slice(&GUEST_MAC);
    arp.extend_from_slice(&[0x08, 0x06, 0, 1, 8, 0, 6, 4, 0, 1]);
    arp.extend_from_slice(&GUEST_MAC);
    arp.extend_from_slice(&GUEST.octets());
    arp.extend_from_slice(&[0; 6]);
    arp.extend_from_slice(&GATEWAY.octets());
    arp.resize(60, 0); // the padding of a short frame
    send(&guest, &arp);
    let reply = recv(&guest, Duration::from_secs(5)).expect("the ARP reply");
    assert_eq!(&reply[0..6], &GUEST_MAC);
    assert_eq!(&reply[12..14], &[0x08, 0x06]);
    assert_eq!(&reply[20..22], &[0, 2], "an ARP reply");
    assert_eq!(&reply[28..32], &GATEWAY.octets());

    // A connection to the published port of the host.
    let mut host = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = host.write(b"");
    let syn = loop {
        let frame = recv(&guest, Duration::from_secs(5)).expect("the SYN of the published flow");
        if frame.len() >= 14 + 40 && frame[12..14] == [0x08, 0x00] && frame[14 + 9] == 6 {
            break frame;
        }
    };
    assert_eq!(&syn[0..6], &GUEST_MAC, "the guest is known from its ARP");
    let ip = &syn[14..];
    assert_eq!(&ip[12..16], &GATEWAY.octets());
    assert_eq!(&ip[16..20], &GUEST.octets());
    let ihl = usize::from(ip[0] & 0x0f) * 4;
    assert_eq!(u16::from_be_bytes([ip[ihl + 2], ip[ihl + 3]]), 22);
    assert_eq!(ip[ihl + 13] & 0x12, 0x02, "a SYN");

    // The guest goes (a reboot of User-Mode Linux closes its socket) and
    // comes back: the wire serves the new connection, with no busy loop on
    // the closed one.
    drop(guest);
    std::thread::sleep(Duration::from_millis(200));
    let again = wire::connect_seqpacket(&sock).expect("the guest connects again");
    send(&again, &arp);
    let reply = recv(&again, Duration::from_secs(5)).expect("the ARP reply after a reconnect");
    assert_eq!(&reply[20..22], &[0, 2]);
    assert!(!task.is_finished());
    task.abort();
}

#[test]
fn the_default_tcp_buffer_grows_with_the_mtu() {
    use super::default_tcp_buffer;
    assert_eq!(default_tcp_buffer(1500), 64 * 1024);
    assert_eq!(default_tcp_buffer(9000), 144_000);
    assert_eq!(default_tcp_buffer(65520), 1024 * 1024);
}
