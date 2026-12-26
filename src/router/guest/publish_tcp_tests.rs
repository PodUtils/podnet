//! The end of the connections of a published TCP port: a client that leaves
//! before its flow is open, a half-closed one that stays, and a slow guest
//! that gets each byte of a client that is gone. The limits are short; the
//! clock of the stack is the real one.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::NetStack;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use super::alive::Limits;
use super::alive_tests::*;
use super::kit::*;
use super::{publish_tcp, wire};

/// A bench whose guest has the published port 22 of `ip`, and its port on the
/// host.
fn published(ip: &str, limits: Option<Limits>) -> (Bench, u16) {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let keys = format!("    publish:\n      - 127.0.0.1:{port}={ip}:22\n");
    (Bench::new(&keys, limits), port)
}

/// A client of the port. The listener opens with the pump.
async fn client(port: u16) -> TcpStream {
    loop {
        if let Ok(client) = TcpStream::connect(("127.0.0.1", port)).await {
            return client;
        }
        ms(5).await;
    }
}

/// The connections that wait for the guest, and the open ones.
fn counts(bench: &Bench) -> (u64, u64) {
    let stats = &bench.guest().stats;
    (
        stats.publish_waiting.load(Ordering::Relaxed),
        stats.publish_open.load(Ordering::Relaxed),
    )
}

async fn until(bench: &Bench, want: (u64, u64)) {
    within(20, &format!("{want:?} published flows"), async {
        while counts(bench) != want {
            ms(5).await;
        }
    })
    .await;
}

/// The clock of the flows goes on, the one of the stack does not.
async fn pass(time: Duration) {
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

#[allow(deprecated)]
fn reset(client: TcpStream) {
    client.set_linger(Some(Duration::ZERO)).unwrap();
}

/// A client of a guest that does not answer. A check of the port (connect and
/// close) frees its place after 10 s, a client that waits after 2 min, and a
/// client that reset its connection at once.
#[tokio::test]
async fn a_published_port_frees_the_place_of_a_client() {
    crate::test_host::need_loopback!();
    let (bench, port) = published("10.66.0.9", None);
    let stack = kernel();
    let _wire = bench.attach(&stack);
    let waits = client(port).await;
    let check = client(port).await;
    let left = client(port).await;
    until(&bench, (3, 0)).await;
    reset(left);
    until(&bench, (2, 0)).await;
    drop(check);
    ms(300).await;
    assert_eq!(counts(&bench).0, 2, "a client that can still read");
    pass(publish_tcp::LEFT_LIMIT).await;
    until(&bench, (1, 0)).await;
    pass(publish_tcp::CONNECT_LIMIT).await;
    until(&bench, (0, 0)).await;
    drop(waits);
}

/// A half-closed client stays while it is there: its answer comes late.
#[tokio::test]
async fn a_half_closed_client_of_a_published_port_stays() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, Some(SHORT));
    let stack = kernel();
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let _wire = bench.attach(&stack);
    let mut client = client(port).await;
    client.write_all(b"ask").await.unwrap();
    client.shutdown().await.unwrap();
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let mut got = String::new();
    within(5, "the request", served.read_to_string(&mut got))
        .await
        .unwrap();
    assert_eq!(got, "ask");
    assert_eq!(counts(&bench), (0, 1));
    ms(7000).await;
    served.write_all(b"late").await.unwrap();
    drop(served);
    let mut answer = String::new();
    within(5, "the answer", client.read_to_string(&mut answer))
        .await
        .unwrap();
    assert_eq!(answer, "late");
    until(&bench, (0, 0)).await;
}

/// A client that sent its bytes and left before the guest answered: the guest
/// gets them.
#[tokio::test]
async fn a_late_guest_gets_the_bytes_of_a_client_that_left() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, None);
    let stack = kernel();
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    // The packets of the router wait in the wire.
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    let mut client = client(port).await;
    client.write_all(b"all of it").await.unwrap();
    client.shutdown().await.unwrap();
    until(&bench, (1, 0)).await;
    // The kernel of the client forgets the connection.
    reset(client);
    ms(2500).await;
    let _wire = Wire(join(&stack, fd));
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let mut got = String::new();
    within(5, "the bytes", served.read_to_string(&mut got))
        .await
        .unwrap();
    assert_eq!(got, "all of it");
}

/// What the guest does before it reads.
#[derive(Clone, Copy, Debug)]
enum First {
    Nothing,
    /// It closes its side.
    Ends,
    /// It answers the client that is gone.
    Answers,
}

/// A client sends some MB and closes. The guest starts to read long after
/// [`podnet_netns::flows::LOOK_HALF`] and after the linger of the stack, and
/// gets each byte, then a clean end. The flow then frees its place, also when
/// the guest does not close its side.
#[tokio::test]
async fn a_slow_guest_gets_each_byte_of_a_client_that_is_gone() {
    crate::test_host::need_loopback!();
    const BYTES: usize = 3_000_000;
    let limits = Limits {
        gone: Duration::from_secs(60),
        ..SHORT
    };
    for first in [First::Nothing, First::Ends, First::Answers] {
        let (bench, port) = published(GUEST, Some(limits));
        let stack = kernel();
        let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
        let _wire = bench.attach(&stack);
        let mut client = client(port).await;
        let mut served = within(5, "the service", service.accept()).await.unwrap();
        if matches!(first, First::Ends) {
            served.shutdown();
        }
        let sent: Vec<u8> = (0..BYTES).map(|n| (n % 251) as u8).collect();
        within(10, "the upload", client.write_all(&sent))
            .await
            .unwrap();
        // It is gone, not only its write side. A reset drops the bytes that the
        // router did not read: a busy host needs some time for them.
        client.shutdown().await.unwrap();
        ms(1500).await;
        reset(client);
        for _ in 0..3 {
            ms(700).await;
            if matches!(first, First::Answers) {
                served.write_all(b"an answer").await.unwrap();
            }
            pass(podnet_netns::flows::LOOK_HALF).await;
        }
        ms(700).await;
        let waits = counts(&bench);
        let mut got = Vec::new();
        let read = within(20, "the bytes", served.read_to_end(&mut got)).await;
        assert!(
            read.is_ok() && got == sent,
            "{first:?}: {} of {BYTES} bytes, {read:?}",
            got.len()
        );
        assert_eq!(waits, (0, 1), "{first:?}: the place while the bytes wait");
        until(&bench, (0, 0)).await;
        drop(served);
    }
}

/// The guest answers, closes and forgets the flow, and the client reads later:
/// it gets each byte, then a clean end, also when it sends something before.
#[tokio::test]
async fn a_slow_client_gets_each_byte_of_a_guest_that_closed() {
    crate::test_host::need_loopback!();
    const BYTES: usize = 300_000;
    let (bench, port) = published(GUEST, Some(SHORT));
    let stack = kernel();
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let _wire = bench.attach(&stack);
    let mut client = client(port).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let sent: Vec<u8> = (0..BYTES).map(|n| (n % 251) as u8).collect();
    within(10, "the answer", served.write_all(&sent))
        .await
        .unwrap();
    drop(served);
    until(&bench, (0, 0)).await;
    client.write_all(b"one").await.unwrap();
    ms(300).await;
    let mut got = Vec::new();
    let read = within(10, "the bytes", client.read_to_end(&mut got)).await;
    assert!(
        read.is_ok() && got == sent,
        "{} of {BYTES} bytes, {read:?}",
        got.len()
    );
}

/// A client leaves a download. The guest that goes on to send gets a reset
/// soon: the router does not take its bytes for the linger of the stack.
#[tokio::test]
async fn a_download_that_the_client_left_ends_at_once() {
    crate::test_host::need_loopback!();
    let limits = Limits {
        gone: Duration::from_secs(60),
        linger: Duration::from_secs(60),
        ..SHORT
    };
    for resets in [false, true] {
        let (bench, port) = published(GUEST, Some(limits));
        let stack = kernel();
        let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
        let _wire = bench.attach(&stack);
        let mut client = client(port).await;
        let mut served = within(5, "the service", service.accept()).await.unwrap();
        let sends = tokio::spawn(async move {
            let data = vec![7u8; 64 * 1024];
            while served.write_all(&data).await.is_ok() {}
        });
        let mut some = vec![0u8; 100_000];
        within(5, "some bytes", client.read_exact(&mut some))
            .await
            .unwrap();
        match resets {
            true => reset(client),
            false => drop(client),
        }
        // The look at the socket of the client can be some seconds away.
        within(15, "the reset of the guest", sends).await.unwrap();
        until(&bench, (0, 0)).await;
    }
}

/// A guest that is gone with bytes of a client that is gone on their way: the
/// flow ends at the limit.
#[tokio::test]
async fn a_lost_guest_frees_the_flow_of_a_client_that_is_gone() {
    crate::test_host::need_loopback!();
    let limits = Limits {
        gone: Duration::from_secs(6),
        ..SHORT
    };
    let (bench, port) = published(GUEST, Some(limits));
    let stack = kernel();
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let wire = bench.attach(&stack);
    let mut client = client(port).await;
    let _served = within(5, "the service", service.accept()).await.unwrap();
    within(10, "the upload", client.write_all(&vec![7; 1_000_000]))
        .await
        .unwrap();
    client.shutdown().await.unwrap();
    ms(200).await;
    reset(client);
    ms(1500).await;
    assert_eq!(counts(&bench), (0, 1), "the guest is there");
    for task in &wire.0 {
        task.abort();
    }
    until(&bench, (0, 0)).await;
}

/// A client with a small buffer that closed its write side: it asks once. The
/// listener opens with the pump.
async fn asks(port: u16) -> TcpStream {
    let mut client = loop {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.set_recv_buffer_size(16 * 1024).unwrap();
        match socket.connect(([127, 0, 0, 1], port).into()).await {
            Ok(client) => break client,
            Err(_) => ms(5).await,
        }
    };
    client.write_all(b"ask").await.unwrap();
    client.shutdown().await.unwrap();
    client
}

/// The guest sent its answer, closed and forgot the flow. The client closed its
/// side first and did not read: the router still holds bytes when a reset of
/// the guest comes. The client gets each byte, then a clean end.
#[tokio::test]
async fn a_reset_after_the_end_of_the_guest_loses_no_byte() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, None);
    let stack = NetStack::over_link(guest_config());
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    let io = Arc::new(wire::PacketFd::new(fd).unwrap());
    // From the wire: the last FIN of the guest, the number of its last SYN, and
    // the bytes that it sent after that.
    let end = Arc::new(std::sync::Mutex::new(None::<Vec<u8>>));
    let count = Arc::new(std::sync::Mutex::new((0u32, 0u32)));
    let (out, into) = (stack.link_out(), stack.link_in());
    let (send, seen, read) = (io.clone(), end.clone(), io.clone());
    let counted = count.clone();
    let _wire = Wire(vec![
        tokio::spawn(async move {
            loop {
                let packet = out.recv().await;
                if packet[9] == 6 {
                    let seq = u32::from_be_bytes(packet[24..28].try_into().unwrap());
                    let head = 20 + usize::from(packet[32] >> 4) * 4;
                    let mut count = counted.lock().unwrap();
                    match packet[33] & 2 != 0 {
                        true => *count = (seq.wrapping_add(1), 0),
                        false => {
                            let sent = seq.wrapping_sub(count.0) as usize + packet.len() - head;
                            count.1 = count.1.max(sent as u32);
                        }
                    }
                }
                if packet[9] == 6 && packet[33] & 1 != 0 {
                    *seen.lock().unwrap() = Some(packet.clone());
                }
                if send.send(&packet).await.is_err() {
                    return;
                }
            }
        }),
        tokio::spawn(async move {
            let mut buf = vec![0u8; wire::PACKET_MAX];
            while let Ok(n @ 1..) = read.recv(&mut buf).await {
                into.push(buf[..n].to_vec());
            }
        }),
    ]);
    // What all buffers hold for a client that does not read.
    let first = asks(port).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let block = vec![0u8; 16 * 1024];
    while let Ok(n) = tokio::time::timeout(Duration::from_secs(1), served.write(&block)).await {
        n.unwrap();
    }
    let holds = count.lock().unwrap().1 as usize;
    assert!(holds > 500_000, "{holds}");
    served.abort();
    reset(first);
    until(&bench, (0, 0)).await;
    *end.lock().unwrap() = None;
    // All of it is in the router and in the kernel of the host.
    let sent: Vec<u8> = (0..holds - 100_000).map(|n| (n % 251) as u8).collect();
    let mut client = asks(port).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    within(10, "the answer", served.write_all(&sent))
        .await
        .unwrap();
    drop(served);
    let mut reset = within(10, "the end of the guest", async {
        loop {
            let packet = end.lock().unwrap().take();
            match packet {
                Some(packet) => return packet,
                None => ms(5).await,
            }
        }
    })
    .await;
    ms(500).await;
    assert_eq!(counts(&bench), (0, 1), "the router holds no byte any more");
    reset[33] = 0x14;
    io.send(&reset).await.unwrap();
    ms(300).await;
    let mut got = Vec::new();
    let read = within(20, "the bytes", client.read_to_end(&mut got)).await;
    assert!(
        read.is_ok() && got == sent,
        "{} of {} bytes, {read:?}",
        got.len(),
        sent.len()
    );
    until(&bench, (0, 0)).await;
}
