//! A program of the guest that aborts its connection (T-1011, T-1017): the other
//! side gets each byte that the guest had sent, however late it reads, and then a
//! reset. A clean end would say that the part is the whole.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::{NetStack, TcpStream as GuestStream};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use super::alive_tests::*;
use super::kit::*;
use super::publish_tcp_tests::{asks, published, until};
use crate::network::{BoxFuture, Connected, Dial, Failure, Target};

fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

/// Write until nothing moves, and give the bytes that went: what all buffers hold for a
/// reader that stands still. A busy host can need a second for one piece.
pub(super) async fn fills(stream: &mut GuestStream, tap: &Tap) -> usize {
    /// Each kernel holds more for a TCP socket.
    const LEAST: usize = 500_000;
    let block = vec![0u8; 16 * 1024];
    within(120, "full buffers", async {
        loop {
            match tokio::time::timeout(Duration::from_secs(1), stream.write(&block)).await {
                Ok(n) => assert!(n.unwrap() > 0),
                Err(_) if tap.sent() > LEAST => return tap.sent(),
                Err(_) => {}
            }
        }
    })
    .await
}

/// Write `sent` and wait until the router has it. `reader` stands still, but the kernel
/// of a busy host can hold some 100 KB less than it did for the flow before: when
/// nothing moves, `reader` takes a piece, and the bytes of the guest must go on. The
/// result is what it took.
pub(super) async fn sends(
    stream: &mut GuestStream,
    tap: &Tap,
    sent: &[u8],
    reader: &mut TcpStream,
) -> Vec<u8> {
    let (mut got, mut last) = (Vec::new(), 0);
    let writes = async {
        stream.write_all(sent).await.unwrap();
        while tap.sent() < sent.len() {
            ms(5).await;
        }
    };
    let pieces = async {
        loop {
            ms(1000).await;
            let now = tap.sent();
            if now == last {
                let mut piece = vec![0u8; 64 * 1024];
                let n = reader.read(&mut piece).await.unwrap();
                got.extend(&piece[..n]);
            }
            last = now;
        }
    };
    within(120, "the bytes of the guest", async {
        tokio::select! {
            () = writes => {}
            () = pieces => {}
        }
    })
    .await;
    got
}

/// [`sends`], and then abort.
async fn sends_and_aborts(
    stream: &mut GuestStream,
    tap: &Tap,
    sent: &[u8],
    reader: &mut TcpStream,
) -> Vec<u8> {
    let got = sends(stream, tap, sent, reader).await;
    ms(200).await;
    stream.abort();
    ms(200).await;
    got
}

/// Read to the end of `stream`: the bytes after `got`, and how it ended.
async fn drain_to(
    mut got: Vec<u8>,
    stream: &mut TcpStream,
) -> (Vec<u8>, Result<(), io::ErrorKind>) {
    let end = within(20, "the end", stream.read_to_end(&mut got)).await;
    (got, end.map(|_| ()).map_err(|e| e.kind()))
}

async fn drain(stream: &mut TcpStream) -> (Vec<u8>, Result<(), io::ErrorKind>) {
    drain_to(Vec::new(), stream).await
}

const RESET: Result<(), io::ErrorKind> = Err(io::ErrorKind::ConnectionReset);

/// The client of a published port stands still, and reads after the abort. The
/// bytes wait in the copy, in the stack and in the kernel of the host. A client
/// that sends in the meantime loses none either.
#[tokio::test]
async fn a_client_gets_each_byte_of_a_guest_that_aborts_and_then_a_reset() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, None);
    let stack = NetStack::over_link(guest_config());
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let tap = Tap::new(&bench, &stack);
    let first = asks(port, false).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let holds = fills(&mut served, &tap).await;
    served.abort();
    drop(first);
    until(&bench, (0, 0)).await;
    for size in [10, holds - 200_000, holds - 40_000, holds - 10_000] {
        // A client that has its reset cannot send.
        for sends in [false, true].into_iter().filter(|s| !s || size > 10) {
            let sent = bytes(size);
            let mut client = asks(port, false).await;
            let mut served = within(5, "the service", service.accept()).await.unwrap();
            let got = sends_and_aborts(&mut served, &tap, &sent, &mut client).await;
            for _ in 0..if sends { 3 } else { 0 } {
                client.write_all(b"more").await.unwrap();
                ms(50).await;
            }
            let (got, end) = drain_to(got, &mut client).await;
            assert!(got == sent, "{size} {sends}: {} bytes, {end:?}", got.len());
            assert_eq!(end, RESET, "{size} {sends}");
            until(&bench, (0, 0)).await;
        }
    }
}

/// A way to `to`: a socket of this host.
struct To(SocketAddr);

impl Dial for To {
    fn label(&self) -> String {
        "to".into()
    }

    fn dial<'a>(
        &'a self,
        _: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let to = Target::Addr(self.0);
            crate::dialers::Direct.dial(&to, deadline).await
        })
    }
}

/// The same for an upload of the guest through the network `direct`. The target
/// reads late.
#[tokio::test]
async fn a_target_gets_each_byte_of_a_guest_that_aborts_and_then_a_reset() {
    crate::test_host::need_loopback!();
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let target = socket.listen(8).unwrap();
    let to = Arc::new(To(target.local_addr().unwrap()));
    let bench = Bench::over("", None, to);
    let stack = NetStack::over_link(guest_config());
    let tap = Tap::new(&bench, &stack);
    let mut first = connect(&stack, 443).await;
    let (far, _) = target.accept().await.unwrap();
    let holds = fills(&mut first, &tap).await;
    first.abort();
    drop(far);
    bench.until_open(0).await;
    for size in [10, holds - 200_000, holds - 40_000, holds - 10_000] {
        let sent = bytes(size);
        let mut upload = connect(&stack, 443).await;
        let (mut far, _) = target.accept().await.unwrap();
        let got = sends_and_aborts(&mut upload, &tap, &sent, &mut far).await;
        let (got, end) = drain_to(got, &mut far).await;
        assert!(got == sent, "{size}: {} bytes, {end:?}", got.len());
        assert_eq!(end, RESET, "{size}");
        bench.until_open(0).await;
    }
}

/// A guest that closes in the normal way gives both sides a clean end.
#[tokio::test]
async fn a_guest_that_closes_gives_a_clean_end() {
    crate::test_host::need_loopback!();
    let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let to = Arc::new(To(target.local_addr().unwrap()));
    let bench = Bench::over("", None, to);
    let stack = NetStack::over_link(guest_config());
    let _wire = bench.attach(&stack);
    let sent = bytes(200_000);
    let mut upload = connect(&stack, 443).await;
    let (mut far, _) = target.accept().await.unwrap();
    upload.write_all(&sent).await.unwrap();
    drop(upload);
    let (got, end) = drain(&mut far).await;
    assert!(got == sent && end.is_ok(), "{} bytes, {end:?}", got.len());
}

/// A guest that is gone with a flow that did not end: its target gets a reset.
#[tokio::test]
async fn the_target_of_a_lost_guest_gets_a_reset() {
    crate::test_host::need_loopback!();
    let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let to = Arc::new(To(target.local_addr().unwrap()));
    let bench = Bench::over("", Some(SHORT), to);
    let stack = NetStack::over_link(guest_config());
    let wire = bench.attach(&stack);
    let mut upload = connect(&stack, 443).await;
    let (mut far, _) = target.accept().await.unwrap();
    upload.write_all(b"a part").await.unwrap();
    ms(200).await;
    for task in &wire.0 {
        task.abort();
    }
    let (got, end) = drain(&mut far).await;
    assert_eq!((got.as_slice(), end), (&b"a part"[..], RESET));
}

/// The wire of a guest closes while a client downloads: the client did not get
/// all, so its end is a reset.
#[tokio::test]
async fn a_client_of_a_guest_that_left_gets_a_reset() {
    crate::test_host::need_loopback!();
    let (bench, port) = published(GUEST, None);
    let stack = NetStack::over_link(guest_config());
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let wire = bench.attach(&stack);
    let mut client = asks(port, false).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    // The guest has more to send than all buffers hold.
    let sends = tokio::spawn(async move { served.write_all(&bytes(30_000_000)).await });
    ms(1000).await;
    drop(wire);
    sends.abort();
    ms(300).await;
    let (got, end) = drain(&mut client).await;
    assert!(got == bytes(got.len()) && !got.is_empty());
    assert_eq!(end, RESET, "{} bytes", got.len());
    until(&bench, (0, 0)).await;
}

/// Each form of a dial of `direct` gives its socket to the flow, also with a
/// resolver of its own. A socket to the DNS server does not count.
#[tokio::test]
async fn each_dial_of_direct_takes_the_reset() {
    crate::test_host::need_loopback!();
    use super::guard::{to_target, wrap};
    let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = target.local_addr().unwrap();
    let to = Target::Addr(addr);
    let late = tokio::time::Instant::now() + Duration::from_secs(5);
    let direct = || Arc::new(crate::dialers::Direct) as Arc<dyn Dial>;
    let resolving =
        crate::router::resolving::Resolving::new(to_target("direct", direct()), to.clone());
    let ways: [(&str, Arc<dyn Dial>, bool); 3] = [
        ("direct", wrap("direct", direct()), true),
        ("resolving", Arc::new(resolving), true),
        ("a server of the relay", wrap("relay", direct()), false),
    ];
    for (name, way, want) in ways {
        for form in ["dial", "dial_http", "dial_addrs"] {
            let word = podnet_netns::flows::Cutoff::default();
            let addrs = [addr];
            let dial = match form {
                "dial" => way.dial(&to, late),
                "dial_http" => way.dial_http(&to, late),
                _ => way.dial_addrs("a.example", &addrs, late),
            };
            let conn = word.scope(dial).await.unwrap();
            assert_eq!(word.holds(), want, "{name}, {form}");
            drop(conn);
            assert!(!word.holds());
        }
    }
}

/// The target answers and closes, and the guest still sends and reads late: it gets the
/// whole answer and a clean end.
#[tokio::test]
async fn a_guest_gets_the_whole_answer_of_a_target_that_closes() {
    crate::test_host::need_loopback!();
    const BYTES: usize = 2_000_000;
    let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let to = Arc::new(To(target.local_addr().unwrap()));
    let bench = Bench::over("", None, to);
    let stack = NetStack::over_link(guest_config());
    let _wire = bench.attach(&stack);
    for round in 0..10 {
        let mut stream = connect(&stack, 443).await;
        let (mut far, _) = target.accept().await.unwrap();
        let answers = async {
            far.write_all(&bytes(BYTES)).await.unwrap();
            far.shutdown().await.unwrap();
            // It leaves when the router has all: a close with unread input is a reset.
            let fd = std::os::fd::AsRawFd::as_raw_fd(&far);
            podnet_netns::flows::after_the_last_byte(fd, Duration::from_secs(10)).await;
            drop(far);
        };
        let asks = async {
            // Less than the router takes of a guest whose target is gone.
            for _ in 0..8 {
                stream.write_all(&bytes(60_000)).await.unwrap();
                ms(10).await;
            }
            stream.shutdown();
            let mut got = Vec::new();
            let end = within(20, "the end", stream.read_to_end(&mut got)).await;
            (got == bytes(BYTES), got.len(), end.map_err(|e| e.kind()))
        };
        let (got, ()) = tokio::join!(asks, answers);
        assert_eq!(got, (true, BYTES, Ok(BYTES)), "round {round}");
        bench.until_open(0).await;
    }
}
