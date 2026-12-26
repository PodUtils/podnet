//! Two small writes in a row to a published port: the second one goes to the
//! guest with no wait for the ACK of the first. A guest delays that ACK by
//! about 40 ms, so a wait costs it for each request in two parts.

use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::io::AsyncWriteExt as _;

use super::kit::Fake;
use super::wire::{seqpacket_pair, Opened, PacketFd, PACKET_MAX};
use crate::router::{parse, Router};

const GUEST: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 2);
const GATEWAY: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 1);
/// The first sequence number of the guest.
const ISN: u32 = 1000;

/// The next TCP segment to port 22 of the guest: its source port, its
/// sequence number, its flags and its data.
async fn segment(guest: &PacketFd, limit: Duration) -> Option<(u16, u32, u8, Vec<u8>)> {
    let mut packet = vec![0; PACKET_MAX];
    let end = tokio::time::Instant::now() + limit;
    loop {
        let n = tokio::time::timeout_at(end, guest.recv(&mut packet))
            .await
            .ok()?
            .unwrap();
        let tcp = &packet[..n][usize::from(packet[0] & 0x0f) * 4..];
        if packet[9] == 6 && tcp[2..4] == 22u16.to_be_bytes() {
            let port = u16::from_be_bytes([tcp[0], tcp[1]]);
            let seq = u32::from_be_bytes([tcp[4], tcp[5], tcp[6], tcp[7]]);
            let data = tcp[usize::from(tcp[12] >> 4) * 4..].to_vec();
            return Some((port, seq, tcp[13], data));
        }
    }
}

/// The SYN and ACK of the guest for the SYN `seq` from `port`. The router
/// does not check the checksums of a guest.
fn syn_ack(port: u16, seq: u32) -> Vec<u8> {
    let mut packet = vec![0u8; 40];
    (packet[0], packet[3], packet[8], packet[9]) = (0x45, 40, 64, 6);
    packet[12..16].copy_from_slice(&GUEST.octets());
    packet[16..20].copy_from_slice(&GATEWAY.octets());
    packet[20..22].copy_from_slice(&22u16.to_be_bytes());
    packet[22..24].copy_from_slice(&port.to_be_bytes());
    packet[24..28].copy_from_slice(&ISN.to_be_bytes());
    packet[28..32].copy_from_slice(&(seq + 1).to_be_bytes());
    (packet[32], packet[33]) = (5 << 4, 0x12);
    packet[34..36].copy_from_slice(&u16::MAX.to_be_bytes());
    packet
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_small_write_does_not_wait_for_the_ack_of_the_first() {
    crate::test_host::need_loopback!();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let config = parse(&format!(
        "networks:\n  a: direct\nguests:\n  - wire: unix:/held\n    net: 192.168.127.0/24\n    via: a\n    publish:\n      - 127.0.0.1:{port}=192.168.127.2:22\n"
    ))
    .unwrap();
    let ways = [("a".to_string(), Fake::new("a").way())].into();
    let router = Router::build(&config, ways).unwrap();
    let (ours, theirs) = seqpacket_pair().unwrap();
    let served = tokio::spawn(router.guests[0].clone().serve(Opened::Packets(ours)));
    let guest = PacketFd::new(theirs).unwrap();
    let limit = Duration::from_secs(5);
    let mut host = tokio::time::timeout(limit, async {
        loop {
            match tokio::net::TcpStream::connect(("127.0.0.1", port)).await {
                Ok(stream) => return stream,
                Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .expect("the published port");
    host.set_nodelay(true).unwrap();
    let (from, isn, flags, _) = segment(&guest, limit).await.expect("a SYN");
    assert_eq!(flags & 0x12, 0x02, "a SYN");
    guest.send(&syn_ack(from, isn)).await.unwrap();
    // The guest sends no ACK from here on.
    let mut next = isn + 1;
    for write in [&b"head"[..], b"body", b"more"] {
        host.write_all(write).await.unwrap();
        loop {
            // Less than the first retransmission of the stack (1 s).
            let got = segment(&guest, Duration::from_millis(600)).await;
            let (_, seq, _, data) = got.expect("the write waits for the ACK of the one before it");
            if !data.is_empty() {
                assert_eq!((seq, &data[..]), (next, write));
                next += data.len() as u32;
                break;
            }
        }
    }
    served.abort();
}
