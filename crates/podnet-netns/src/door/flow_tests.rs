//! The end of the flows of a door: a client that closed for good, a real
//! half-close that stays, the places at the cap, and a slow far side that gets
//! each byte of a client that is gone. The time is paused; the sockets are
//! real.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_core::{BoxFuture, Connected, Dial, Failure, Target};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use tokio::time::Instant;

use super::{tail, Door, Duplex};
use crate::flows::LOOK_HALF;

/// A way whose far ends stay silent; the test holds them.
#[derive(Default)]
struct Silent(Mutex<Vec<tokio::io::DuplexStream>>);

impl Dial for Silent {
    fn label(&self) -> String {
        "silent".into()
    }

    fn dial<'a>(&'a self, _: &'a Target, _: Instant) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let (near, far) = tokio::io::duplex(4096);
            self.0.lock().unwrap().push(far);
            Ok(Connected::new(Box::new(near)))
        })
    }
}

fn door(
    cap: usize,
) -> (
    Arc<Door>,
    Arc<Silent>,
    std::path::PathBuf,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.sock");
    let far = Arc::new(Silent::default());
    let door = Arc::new(Door::new(far.clone()).with_client_limit(cap).named("d"));
    let listener = UnixListener::bind(&path).unwrap();
    tokio::spawn(door.clone().serve_unix(listener));
    (door, far, path, dir)
}

/// A client with an open flow.
async fn client(path: &std::path::Path) -> UnixStream {
    open(UnixStream::connect(path).await.unwrap()).await
}

/// `stream` with an open flow.
pub(super) async fn open<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S) -> S {
    stream
        .write_all(b"CONNECT a.example:80 HTTP/1.1\r\n\r\n")
        .await
        .unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    stream
}

/// The end of `client`. Another test of this process can start a child at this
/// moment: the child has a copy of each socket until its `exec`, and the paused
/// clock does not wait for that. The shutdown of both sides counts for each copy,
/// and the door sees the same as after a close.
fn close(client: UnixStream) {
    let client = client.into_std().unwrap();
    client.shutdown(std::net::Shutdown::Both).unwrap();
}

async fn secs(n: u64) {
    tokio::time::sleep(Duration::from_secs(n)).await;
}

/// The far side stays silent. The client that closed frees its place; the one
/// that closed only its write side keeps it for 20 min and more, and gets its
/// answer.
#[tokio::test(start_paused = true)]
async fn a_closed_client_frees_its_place_and_a_half_closed_one_stays() {
    let (door, far, path, _dir) = door(8);
    let mut half = client(&path).await;
    half.shutdown().await.unwrap();
    let closed = client(&path).await;
    close(closed);
    let _whole = client(&path).await;
    assert_eq!(door.flows.len(), 3);
    secs(21).await;
    assert_eq!(door.flows.len(), 2, "the closed client");
    secs(20 * 60).await;
    assert_eq!(door.flows.len(), 2);
    let mut end = far.0.lock().unwrap().remove(0);
    end.write_all(b"late").await.unwrap();
    drop(end);
    let mut answer = String::new();
    half.read_to_string(&mut answer).await.unwrap();
    assert_eq!(answer, "late");
}

/// At the cap, the silent half-closed flow goes and the new client is served.
/// With no silent flow, the new client is turned away.
#[tokio::test(start_paused = true)]
async fn a_silent_flow_goes_for_a_new_client_at_the_cap() {
    let (door, _far, path, _dir) = door(2);
    let mut half = client(&path).await;
    half.shutdown().await.unwrap();
    let _whole = client(&path).await;
    let mut early = UnixStream::connect(&path).await.unwrap();
    assert_eq!(early.read(&mut [0u8; 1]).await.unwrap_or(0), 0);
    assert_eq!((door.ended_for_new(), door.turned_away()), (0, 1));
    secs(61).await;
    let _new = client(&path).await;
    assert_eq!((door.ended_for_new(), door.turned_away()), (1, 1));
    assert_eq!(half.read(&mut [0u8; 1]).await.unwrap(), 0, "it ended");
    assert_eq!(door.flows.len(), 2);
}

/// The kinds of a client and of a far side.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Tcp,
    Unix,
}

/// What the far side does before it reads.
#[derive(Clone, Copy, Debug, PartialEq)]
enum First {
    Nothing,
    /// It closes its side.
    Ends,
    /// It answers before and after the end of the client, which reads nothing.
    Answers,
}

/// A way to one real socket.
struct To(std::path::PathBuf, Option<std::net::SocketAddr>);

impl Dial for To {
    fn label(&self) -> String {
        "to".into()
    }

    fn dial<'a>(&'a self, _: &'a Target, _: Instant) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            Ok(match self.1 {
                Some(addr) => Connected::new(Box::new(TcpStream::connect(addr).await.unwrap())),
                None => Connected::new(Box::new(UnixStream::connect(&self.0).await.unwrap())),
            })
        })
    }
}

/// The client of `door` and the far side of its flow.
async fn pair(
    door: impl Fn(Arc<dyn Dial>) -> Door,
    client: Kind,
    far: Kind,
) -> (Box<dyn Duplex>, Box<dyn Duplex>) {
    let dir = tempfile::tempdir().unwrap();
    let (near, away) = (dir.path().join("d.sock"), dir.path().join("f.sock"));
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unix = UnixListener::bind(&away).unwrap();
    let addr = (far == Kind::Tcp).then(|| tcp.local_addr().unwrap());
    let door = Arc::new(door(Arc::new(To(away, addr))));
    let client: Box<dyn Duplex> = match client {
        Kind::Tcp => {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(door.serve_tcp(listener));
            Box::new(open(TcpStream::connect(addr).await.unwrap()).await)
        }
        Kind::Unix => {
            let listener = UnixListener::bind(&near).unwrap();
            tokio::spawn(door.serve_unix(listener));
            Box::new(open(UnixStream::connect(&near).await.unwrap()).await)
        }
    };
    let far: Box<dyn Duplex> = match far {
        Kind::Tcp => Box::new(tcp.accept().await.unwrap().0),
        Kind::Unix => Box::new(unix.accept().await.unwrap().0),
    };
    (client, far)
}

/// The byte `n` of a stream.
fn byte(n: usize) -> u8 {
    (n % 251) as u8
}

/// A client fills each buffer on the way and closes. The far side starts to
/// read long after [`LOOK_HALF`] and reads slowly. It gets each byte, then a
/// clean end.
#[tokio::test(start_paused = true)]
async fn a_slow_far_side_gets_each_byte_of_a_client_that_is_gone() {
    pod_testkit::need_loopback!();
    for (kind, far_kind, first) in [
        (Kind::Tcp, Kind::Tcp, First::Nothing),
        (Kind::Tcp, Kind::Tcp, First::Ends),
        (Kind::Tcp, Kind::Unix, First::Ends),
        (Kind::Unix, Kind::Tcp, First::Ends),
        (Kind::Unix, Kind::Unix, First::Nothing),
        (Kind::Unix, Kind::Unix, First::Ends),
        (Kind::Unix, Kind::Tcp, First::Answers),
        (Kind::Unix, Kind::Unix, First::Answers),
    ] {
        let case = format!("{kind:?} to {far_kind:?}, {first:?}");
        let (mut client, mut far) = pair(Door::new, kind, far_kind).await;
        match first {
            First::Nothing => {}
            First::Ends => far.shutdown().await.unwrap(),
            First::Answers => far.write_all(b"an answer").await.unwrap(),
        }
        secs(1).await;
        let mut sent = 0;
        loop {
            let data: Vec<u8> = (sent..sent + 16_384).map(byte).collect();
            let write = tokio::time::timeout(Duration::from_secs(2), client.write(&data));
            match write.await {
                Ok(n) => sent += n.unwrap(),
                Err(_) => break,
            }
        }
        assert!(sent > 300_000, "{case}: {sent}");
        drop(client);
        if first == First::Answers {
            secs(1).await;
            far.write_all(b"one more").await.unwrap();
        }
        tokio::time::sleep(LOOK_HALF * 3).await;
        let mut got = 0;
        let mut buf = vec![0u8; sent / 40];
        loop {
            let n = match far.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => panic!("{case}: {got} of {sent} bytes, then {e}"),
            };
            assert!((got..got + n).map(byte).eq(buf[..n].iter().copied()));
            got += n;
            tokio::time::sleep(LOOK_HALF).await;
        }
        assert_eq!(got, sent, "{case}");
    }
}

/// The place of a client that is gone comes free, but its far side stays open
/// for its last bytes until [`tail::LIMIT`]. A far side that sends with no end
/// goes earlier.
#[tokio::test(start_paused = true)]
async fn a_far_side_with_no_client_ends_at_its_limit() {
    let (door, far, path, _dir) = door(8);
    for _ in 0..2 {
        let mut client = client(&path).await;
        client.write_all(b"the last bytes").await.unwrap();
        close(client);
    }
    // The clock of the test can go to the next look before a socket says
    // something: the place comes free at one of the first looks.
    secs(1).await;
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        tokio::time::sleep(LOOK_HALF).await;
        if door.flows.is_empty() {
            break;
        }
    }
    assert_eq!(door.flows.len(), 0);
    let mut ends = std::mem::take(&mut *far.0.lock().unwrap());
    let mut busy = ends.pop().unwrap();
    let mut quiet = ends.pop().unwrap();
    quiet.write_all(b"an answer").await.unwrap();
    let mut sent = 0;
    while busy.write_all(&[0; 4096]).await.is_ok() {
        sent += 4096;
        assert!(sent <= 2 * 1024 * 1024, "a stream with no end");
    }
    tokio::time::sleep(tail::LIMIT - Duration::from_secs(60)).await;
    let mut got = [0u8; 14];
    quiet.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"the last bytes");
    quiet.write_all(b"more").await.unwrap();
    secs(60).await;
    quiet.write_all(b"more").await.unwrap_err();
}

/// The upstream is a stream of `pod-netstack`, which resets a dropped stream
/// after its linger with no progress. Both ways of the copy. The clock of the
/// stack is the real one.
#[tokio::test]
async fn a_slow_far_side_of_a_stack_gets_each_byte() {
    use pod_netstack::{NetStack, StackConfig};
    struct Through(Arc<NetStack>, std::net::SocketAddr);
    impl Dial for Through {
        fn label(&self) -> String {
            "stack".into()
        }
        fn dial<'a>(
            &'a self,
            _: &'a Target,
            _: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async move {
                let mut stream = self.0.connect(self.1).await.unwrap();
                stream.established().await.unwrap();
                Ok(Connected::new(Box::new(stream)))
            })
        }
    }
    for drain in [None, Some(Duration::from_secs(1))] {
        let linger = Duration::from_millis(500);
        let stack = Arc::new(NetStack::loopback_with(StackConfig {
            linger,
            ..StackConfig::default()
        }));
        let at = std::net::SocketAddr::from(([10, 66, 0, 2], 80));
        let mut listener = stack.listen(at).await.unwrap();
        let mut door = Door::new(Arc::new(Through(stack.clone(), at)));
        if let Some(drain) = drain {
            door = door.with_client_eof_limit(drain);
        }
        let (near, server) = tokio::io::duplex(4096);
        Arc::new(door).spawn(server);
        let mut client = open(near).await;
        let mut far = listener.accept().await.unwrap();
        // More than the far side holds, less than the buffers of the way.
        let sent: Vec<u8> = (0..500_000).map(byte).collect();
        client.write_all(&sent).await.unwrap();
        // The client does not read: the answer fails, and the client is gone.
        drop(client);
        far.write_all(b"an answer").await.unwrap();
        tokio::time::sleep(linger * 6).await;
        let mut got = Vec::new();
        let read = tokio::time::timeout(Duration::from_secs(20), far.read_to_end(&mut got));
        let read = read.await.unwrap();
        assert!(
            read.is_ok() && got == sent,
            "{drain:?}: {} bytes, {read:?}",
            got.len()
        );
    }
}

/// A way to one TCP target of this host, as the network `direct` gives it. With
/// `true`, the dial gives the reset itself, as WARP does (T-1041).
struct Direct(std::net::SocketAddr, bool);

impl Dial for Direct {
    fn label(&self) -> String {
        "direct".into()
    }

    fn dial<'a>(&'a self, _: &'a Target, _: Instant) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(crate::flows::to_target(async {
            let tcp = TcpStream::connect(self.0).await.unwrap();
            if self.1 {
                let word = crate::flows::Cutoff::default();
                let mut conn = Connected::new(Box::new(word.hold(tcp)));
                conn.reset = Some(Arc::new(move || word.reset()));
                return Ok(conn);
            }
            Ok(Connected::new(Box::new(crate::flows::hold(tcp))))
        }))
    }
}

/// A side sends all, and resets when its kernel has no byte to send. The other
/// side stands still, reads later, and gets each byte and then a reset (T-1021). A
/// side that closes gives a clean end.
#[tokio::test]
async fn a_reset_of_one_side_of_a_door_reaches_the_other_after_the_last_byte() {
    pod_testkit::need_loopback!();
    const BYTES: usize = 1_500_000;
    for (up, drain, own) in [
        (true, None, false),
        (true, None, true),
        (false, None, false),
        (false, Some(LOOK_HALF), false),
    ] {
        for resets in [true, false] {
            let case = format!("up {up}, drain {drain:?}, own {own}, resets {resets}");
            let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let way = Arc::new(Direct(target.local_addr().unwrap(), own));
            let mut door = Door::new(way);
            if let Some(drain) = drain {
                door = door.with_client_eof_limit(drain);
            }
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = listener.local_addr().unwrap();
            let door = Arc::new(door);
            tokio::spawn(door.clone().serve_tcp(listener));
            let client = open(TcpStream::connect(at).await.unwrap()).await;
            let far = target.accept().await.unwrap().0;
            let (mut from, mut to) = match up {
                true => (client, far),
                false => (far, client),
            };
            let sent: Vec<u8> = (0..BYTES).map(byte).collect();
            from.write_all(&sent).await.unwrap();
            if resets {
                // The end of this call is a reset after the last byte.
                let fd = std::os::fd::AsRawFd::as_raw_fd(&from);
                crate::flows::reset_after_the_last_byte(fd, LOOK_HALF).await;
            }
            drop(from);
            tokio::time::sleep(Duration::from_millis(500)).await;
            let mut got = Vec::new();
            let end = to.read_to_end(&mut got).await.map_err(|e| e.kind());
            assert!(got == sent, "{case}: {} bytes, {end:?}", got.len());
            let want = match resets {
                true => Err(std::io::ErrorKind::ConnectionReset),
                false => Ok(BYTES),
            };
            assert_eq!(end, want, "{case}");
            drop(to);
            let freed = async {
                while !door.flows.is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            let freed = tokio::time::timeout(LOOK_HALF * 2, freed).await;
            assert!(freed.is_ok(), "{case}: the place");
        }
    }
}

fn small() -> tokio::net::TcpSocket {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    socket.set_send_buffer_size(16 * 1024).unwrap();
    socket
}

/// A door to a target, its client and the target. Their buffers are small.
async fn through(door: impl Fn(Door) -> Door) -> (Arc<Door>, TcpStream, TcpStream) {
    let socket = small();
    socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let target = socket.listen(8).unwrap();
    let way = Arc::new(Direct(target.local_addr().unwrap(), false));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let door = Arc::new(door(Door::new(way)));
    tokio::spawn(door.clone().serve_tcp(listener));
    let client = open(small().connect(at).await.unwrap()).await;
    (door, client, target.accept().await.unwrap().0)
}

/// Reset `side` when its peer has each byte.
async fn abort(side: TcpStream) {
    let fd = std::os::fd::AsRawFd::as_raw_fd(&side);
    crate::flows::reset_after_the_last_byte(fd, LOOK_HALF).await;
    drop(side);
    tokio::time::sleep(Duration::from_millis(200)).await;
}

async fn drain<S: AsyncRead + Unpin>(side: &mut S) -> (usize, Option<std::io::ErrorKind>) {
    let mut got = Vec::new();
    let read = tokio::time::timeout(LOOK_HALF, side.read_to_end(&mut got)).await;
    (got.len(), read.expect("an end").err().map(|e| e.kind()))
}

const RESET: Option<std::io::ErrorKind> = Some(std::io::ErrorKind::ConnectionReset);

/// A write of the door can take the reset, because a kernel gives it one time. The
/// slow reader sends something in the meantime. It gets each byte, and the reset.
#[tokio::test]
async fn a_reset_that_a_write_took_is_not_a_clean_end() {
    pod_testkit::need_loopback!();
    for up in [false, true] {
        for sends in [false, true] {
            let (_door, client, far) = through(|door| door).await;
            let (mut from, mut to) = match up {
                true => (client, far),
                false => (far, client),
            };
            // Each buffer on the way is full, so the copy waits for the reader.
            let mut sent = 0;
            let pause = Duration::from_millis(500);
            while let Ok(n) = tokio::time::timeout(pause, from.write(&[0; 16384])).await {
                sent += n.unwrap();
            }
            // The reader takes a little, until the kernel of the sender has no byte.
            let fd = std::os::fd::AsRawFd::as_raw_fd(&from);
            let empty = crate::flows::reset_after_the_last_byte(fd, LOOK_HALF);
            tokio::pin!(empty);
            let mut some = [0; 64 * 1024];
            loop {
                let take = async {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    to.read(&mut some).await.unwrap()
                };
                tokio::select! {
                    biased;
                    () = &mut empty => break,
                    n = take => sent -= n,
                }
            }
            drop(from);
            tokio::time::sleep(Duration::from_millis(200)).await;
            for _ in 0..if sends { 3 } else { 0 } {
                to.write_all(b"more").await.unwrap();
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let end = drain(&mut to).await;
            assert_eq!(end, (sent, RESET), "up {up}, sends {sends}");
        }
    }
}

/// The target ended its side before the client reset its upload, or the limit of
/// a flow ends the broken flow: the target gets the reset all the same.
#[tokio::test]
async fn a_broken_flow_gives_its_target_no_clean_end() {
    pod_testkit::need_loopback!();
    for (ends, limit) in [(true, None), (false, Some(Duration::from_secs(1)))] {
        let with = |door: Door| match limit {
            Some(limit) => door.with_flow_limit(limit),
            None => door,
        };
        let (_door, mut client, mut far) = through(with).await;
        if ends {
            far.shutdown().await.unwrap();
        }
        // More than the target takes with no read, when the limit has to end it.
        let sent = if ends { 50_000 } else { 1_000_000 };
        client.write_all(&vec![1; sent]).await.unwrap();
        abort(client).await;
        tokio::time::sleep(limit.unwrap_or_default() * 2).await;
        let (got, end) = drain(&mut far).await;
        assert_eq!(end, RESET, "ends {ends}: {got} of {sent} bytes");
        assert!(!ends || got == sent, "{got} of {sent} bytes");
    }
}

/// The target answers and closes, and the client, which reads late, sends more: it
/// gets the whole answer, and a clean end.
#[tokio::test]
async fn an_answer_is_whole_when_the_client_sends_more() {
    pod_testkit::need_loopback!();
    let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let way = Arc::new(Direct(target.local_addr().unwrap(), false));
    let (near, server) = tokio::io::duplex(4096);
    Arc::new(Door::new(way)).spawn(server);
    let mut client = open(near).await;
    let mut far = target.accept().await.unwrap().0;
    far.write_all(&[1; 40_000]).await.unwrap();
    drop(far);
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        client.write_all(b"more").await.unwrap();
    }
    assert_eq!(drain(&mut client).await, (40_000, None));
}

/// A peer that is gone takes no byte any more: it frees its place at once.
#[tokio::test]
async fn the_reset_of_a_lost_peer_keeps_no_place() {
    pod_testkit::need_loopback!();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let far = small().connect(listener.local_addr().unwrap()).await;
    let cutoff = crate::flows::Cutoff::default();
    let mut near = cutoff.hold(listener.accept().await.unwrap().0);
    let second = Duration::from_millis(300);
    while let Ok(n) = tokio::time::timeout(second, near.write(&[0; 65536])).await {
        n.unwrap();
    }
    drop(far);
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The copy took the error of the socket.
    near.read(&mut [0; 10]).await.unwrap_err();
    let places = Arc::new(tokio::sync::Semaphore::new(1));
    cutoff.reset();
    tail::reset(&places, near);
    let free = tokio::time::timeout(Duration::from_secs(5), places.acquire()).await;
    assert!(free.is_ok(), "the place");
}

/// The same for a client on TCP that has not read anything: the bytes wait in the
/// kernel of the door.
#[tokio::test]
async fn an_answer_in_the_kernel_is_whole_when_the_client_sends_more() {
    pod_testkit::need_loopback!();
    const BYTES: usize = 1_000_000;
    let (door, mut client, mut far) = through(|door| door).await;
    far.write_all(&vec![1; BYTES]).await.unwrap();
    drop(far);
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        client.write_all(b"more").await.unwrap();
    }
    assert_eq!(drain(&mut client).await, (BYTES, None));
    let ends = tokio::time::timeout(LOOK_HALF, async {
        while !door.flows.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    assert!(ends.await.is_ok(), "the place");
}

/// A half-closed flow goes for a new client, and its slow target has not read the
/// upload: it gets each byte and a clean end, also when it sends something.
#[tokio::test]
async fn a_cut_flow_keeps_its_last_bytes() {
    pod_testkit::need_loopback!();
    const BYTES: usize = 1_000_000;
    let (door, mut client, mut far) = through(|door| door).await;
    client.write_all(&vec![1; BYTES]).await.unwrap();
    client.shutdown().await.unwrap();
    let pause = Duration::from_millis(300);
    tokio::time::sleep(pause).await;
    let key = door.flows.keys()[0];
    assert!(door.flows.get(&key).unwrap().end());
    tokio::time::sleep(pause).await;
    far.write_all(b"progress").await.unwrap();
    tokio::time::sleep(pause).await;
    assert_eq!(drain(&mut far).await, (BYTES, None));
}

/// The wait for the last byte does not end when both sides ended: the kernel still
/// holds bytes for the slow reader.
#[tokio::test]
async fn the_last_byte_is_not_the_end_of_both_sides() {
    pod_testkit::need_loopback!();
    const BYTES: usize = 300_000;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut far = small()
        .connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    let mut near = listener.accept().await.unwrap().0;
    near.write_all(&vec![1; BYTES]).await.unwrap();
    near.shutdown().await.unwrap();
    far.shutdown().await.unwrap();
    assert_eq!(near.read(&mut [0; 8]).await.unwrap(), 0);
    let fd = std::os::fd::AsRawFd::as_raw_fd(&near);
    // The reset at the end of this call takes each byte that waits.
    let resets = async {
        crate::flows::reset_after_the_last_byte(fd, LOOK_HALF).await;
        drop(near);
    };
    let reads = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        drain(&mut far).await.0
    };
    assert_eq!(tokio::join!(resets, reads).1, BYTES);
}
