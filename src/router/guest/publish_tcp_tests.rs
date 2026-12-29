//! The end of the connections of a published TCP port: a client that leaves
//! before its flow is open, a half-closed one that stays, and a slow guest
//! that gets each byte of a client that is gone. The limits are short; the
//! clock of the stack is the real one.

use std::sync::atomic::Ordering;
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
pub(super) fn published(ip: &str, limits: Option<Limits>) -> (Bench, u16) {
    let port = crate::test_host::own_port();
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

pub(super) async fn until(bench: &Bench, want: (u64, u64)) {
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
    // The client closes with bytes that it did not read, resets, or ends its side
    // before: then the copy has its end, and only the bytes of the guest count.
    for (ends, resets) in [(false, false), (false, true), (true, true)] {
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
        if ends {
            client.shutdown().await.unwrap();
            ms(300).await;
        }
        match resets {
            true => reset(client),
            false => drop(client),
        }
        // The look at the socket of the client can be some seconds away.
        within(15, "the reset of the guest", sends).await.unwrap();
        until(&bench, (0, 0)).await;
    }
}

/// The bytes of `client` and its end that the router did not read: the kernel
/// drops them at a reset of the client.
fn unread(client: &TcpStream) -> u64 {
    let hex = |addr: std::net::SocketAddr| match addr.ip() {
        std::net::IpAddr::V4(ip) => {
            let ip = u32::from_ne_bytes(ip.octets());
            format!("{ip:08X}:{:04X}", addr.port())
        }
        std::net::IpAddr::V6(_) => unreachable!("an IPv4 client"),
    };
    let own = [client.peer_addr(), client.local_addr()].map(|a| hex(a.unwrap()));
    let table = std::fs::read_to_string("/proc/net/tcp").unwrap();
    let row = table
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .find(|row| row.get(1..3).is_some_and(|ends| ends == own))
        .expect("the socket of the router");
    u64::from_str_radix(row[4].split(':').nth(1).unwrap(), 16).unwrap()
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
    within(20, "the router to read the upload", async {
        while unread(&client) != 0 {
            ms(5).await;
        }
    })
    .await;
    reset(client);
    ms(1500).await;
    assert_eq!(counts(&bench), (0, 1), "the guest is there");
    for task in &wire.0 {
        task.abort();
    }
    until(&bench, (0, 0)).await;
}

/// A client with a small buffer: it asks once, and with `half` it closes its
/// write side. The listener opens with the pump.
pub(super) async fn asks(port: u16, half: bool) -> TcpStream {
    let mut client = loop {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.set_recv_buffer_size(16 * 1024).unwrap();
        match socket.connect(([127, 0, 0, 1], port).into()).await {
            Ok(client) => break client,
            Err(_) => ms(5).await,
        }
    };
    client.write_all(b"ask").await.unwrap();
    if half {
        client.shutdown().await.unwrap();
    }
    client
}

/// The guest sent its answer, closed and forgot the flow. The client did not
/// read: the router still holds bytes when a reset of the guest comes. The
/// client gets each byte, then a clean end, also when it closed its side first,
/// and when it sends or closes after the reset: the stack fails a write to a guest
/// that reset the flow, and the copy then drops the rest (T-1015).
#[tokio::test]
async fn a_reset_after_the_end_of_the_guest_loses_no_byte() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, None);
    let stack = NetStack::over_link(guest_config());
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let tap = Tap::new(&bench, &stack);
    // What all buffers hold for a client that does not read.
    let first = asks(port, true).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let block = vec![0u8; 16 * 1024];
    while let Ok(n) = tokio::time::timeout(Duration::from_secs(1), served.write(&block)).await {
        n.unwrap();
    }
    let holds = tap.sent();
    assert!(holds > 500_000, "{holds}");
    served.abort();
    reset(first);
    until(&bench, (0, 0)).await;
    // All of it is in the router and in the kernel of the host. The last part is in
    // the socket of the stack, or that socket is empty: a stack that gets the reset
    // then forgets the connection, and only the copy has bytes.
    for (half, then, less) in [
        (true, After::Waits, 20_000),
        (false, After::Waits, 20_000),
        (false, After::Sends, 20_000),
        (false, After::Sends, 120_000),
        (false, After::Ends, 120_000),
    ] {
        let sent: Vec<u8> = (0..holds - less).map(|n| (n % 251) as u8).collect();
        let mut client = asks(port, half).await;
        let mut served = within(5, "the service", service.accept()).await.unwrap();
        within(10, "the answer", served.write_all(&sent))
            .await
            .unwrap();
        drop(served);
        let reset = tap.forgets().await;
        ms(500).await;
        assert_eq!(counts(&bench), (0, 1), "the router holds no byte any more");
        for _ in 0..2 {
            tap.io.send(&reset).await.unwrap();
            ms(200).await;
        }
        match then {
            After::Waits => {}
            After::Sends => client.write_all(b"one more").await.unwrap(),
            After::Ends => client.shutdown().await.unwrap(),
        }
        ms(200).await;
        let mut got = Vec::new();
        let read = within(20, "the bytes", client.read_to_end(&mut got)).await;
        assert!(
            read.is_ok() && got == sent,
            "half {half}, {then:?}, {less} less: {} of {} bytes, {read:?}",
            got.len(),
            sent.len()
        );
        drop(client);
        until(&bench, (0, 0)).await;
    }
}

/// The client left and did not read the answer, and the guest forgot the flow
/// before it acknowledged the end of the client: nothing is left to wait for.
#[tokio::test]
async fn a_reset_after_both_ends_frees_the_place() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, None);
    let stack = NetStack::over_link(guest_config());
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let tap = Tap::new(&bench, &stack);
    let client = asks(port, false).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    within(10, "the answer", served.write_all(&[7; 200_000]))
        .await
        .unwrap();
    drop(served);
    let gone = tap.forgets().await;
    // The kernel of the guest says nothing but its reset.
    let io = tap.io.clone();
    drop(tap);
    reset(client);
    ms(300).await;
    io.send(&gone).await.unwrap();
    within(10, "the place", until(&bench, (0, 0))).await;
}

/// The rules of a reset of the guest after its FIN: it counts only with the number
/// after a FIN that the stack acknowledged (T-1006), the stack does not get it
/// (T-1010), and the flow ends only after the client was given each byte (T-971).
#[tokio::test(start_paused = true)]
async fn a_reset_needs_its_number_and_waits_for_the_last_byte() {
    let packet = |guest_sends: bool, seq: u32, ack: u32, flags: u8| {
        let mut p = vec![0u8; 40];
        (p[0], p[3], p[9], p[32], p[33]) = (0x45, 40, 6, 5 << 4, flags);
        let (guest, gateway) = ([10, 66, 0, 4, 0, 22], [10, 66, 0, 1, 0x9c, 0x40]);
        let (from, to) = match guest_sends {
            true => (guest, gateway),
            false => (gateway, guest),
        };
        p[12..16].copy_from_slice(&from[..4]);
        p[16..20].copy_from_slice(&to[..4]);
        p[20..22].copy_from_slice(&from[4..]);
        p[22..24].copy_from_slice(&to[4..]);
        p[24..28].copy_from_slice(&seq.to_be_bytes());
        p[28..32].copy_from_slice(&ack.to_be_bytes());
        p
    };
    for (number, counts) in [(9, true), (8, false), (10, false), (0, false)] {
        let state = super::publish::State::new("g");
        let flow = state.flows.open((6, GUEST.parse().unwrap(), 22, 0x9c40), 0);
        let ended = || async {
            tokio::time::timeout(Duration::ZERO, flow.cut())
                .await
                .is_ok()
        };
        let (near, _far) = tokio::io::duplex(8);
        let mut client = flow.watch(near, podnet_netns::flows::OnError::SendOn);
        // The FIN of the guest has the number 8, and the stack acknowledges it. The
        // FIN of a neighbour before and after that has no effect (T-1012).
        assert!(state.hears(&packet(true, 70, 50, 0x11)));
        publish_tcp::sends(&packet(false, 50, 5, 0x10), &state.flows);
        assert!(state.hears(&packet(true, 8, 50, 0x11)));
        publish_tcp::sends(&packet(false, 50, 9, 0x10), &state.flows);
        assert!(state.hears(&packet(true, 80, 50, 0x11)));
        let to_stack = state.hears(&packet(true, number, 0, 0x04));
        assert_eq!(
            to_stack, !counts,
            "{number}: the stack would drop the bytes"
        );
        assert!(!ended().await, "{number}: the client waits for bytes");
        client.shutdown().await.unwrap();
        assert_eq!(ended().await, counts, "{number}");
    }
}
