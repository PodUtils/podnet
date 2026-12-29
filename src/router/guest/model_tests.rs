//! The model of a flow ([`model`]) over the wire of a guest: a published port, and a
//! flow that the guest opens to a target itself or through a proxy. The guest is a
//! stack of `pod-netstack`; the other program has a socket of the kernel. A fault names
//! its seed: `FLOW_MODEL=SEED:1` runs it again.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::os::fd::AsRawFd as _;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use pod_netstack::{NetStack, TcpStream as GuestStream};
use podnet_netns::door::tail::ANSWER_MOST;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::Instant;

use super::alive::Limits;
use super::alive_tests::{connect, Bench, Wire};
use super::kit::*;
use super::publish_tcp_tests::published;
use super::wire;
use crate::network::{BoxFuture, Connected, Dial, Failure, Target};

// A door uses the parts that a guest does not.
#[allow(dead_code)]
#[path = "../../../crates/podnet-netns/src/flows/model.rs"]
mod model;

use model::{
    check, moves, run, seeds, Carrier, Fails, Fault, Owner, Part, Plan, Rng, Road, Seen, Side,
};

/// The flows of the test, and the guests that run at one time.
const FLOWS: u64 = 200;
const AT_ONCE: usize = 24;
/// The time in which a flow ends, and in which its place comes free.
const LIMIT: Duration = Duration::from_secs(40);

/// The bytes that the router acknowledged to each port of the guest, with the FIN.
type Acked = Arc<Mutex<HashMap<u16, (u32, u32)>>>;

/// The socket of a program of the guest.
struct Inside {
    stream: GuestStream,
    acked: Acked,
    sent: usize,
    ended: bool,
}

/// The socket of a program outside, with the word of a TLS session for its end.
struct Outside(TcpStream, Option<Arc<AtomicBool>>);

impl AsyncRead for Inside {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Inside {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let polled = Pin::new(&mut self.stream).poll_write(cx, data);
        if let Poll::Ready(Ok(n)) = &polled {
            self.sent += n;
        }
        polled
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.ended = true;
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

impl Side for Inside {
    fn waits(&self) -> usize {
        let acked = self.acked.lock().unwrap();
        let taken = acked
            .get(&self.stream.local_addr().port())
            .map_or(0, |(start, ack)| ack.wrapping_sub(*start) as usize);
        (self.sent + usize::from(self.ended)).saturating_sub(taken)
    }

    fn resets(&self) -> bool {
        self.stream.abort();
        true
    }

    fn closes_well(&self) -> bool {
        true
    }
}

impl AsyncRead for Outside {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl AsyncWrite for Outside {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, data)
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Some(word) = &self.1 {
            word.store(true, Ordering::SeqCst);
        }
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

impl Side for Outside {
    fn waits(&self) -> usize {
        let mut bytes: libc::c_int = 0;
        // SAFETY: `bytes` is an int that lives through the call.
        unsafe { libc::ioctl(self.0.as_raw_fd(), libc::TIOCOUTQ, &raw mut bytes) };
        bytes as usize
    }

    #[allow(deprecated)]
    fn resets(&self) -> bool {
        self.0.set_linger(Some(Duration::ZERO)).is_ok()
    }
}

/// Put `stack` on the wire of `bench`, and note what the router acknowledges. The
/// socket of the wire is open as long as its value and the tasks live.
fn attach(bench: &Bench, stack: &NetStack) -> (Wire, Acked, Arc<wire::PacketFd>) {
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    let io = Arc::new(wire::PacketFd::new(fd).unwrap());
    let acked = Acked::default();
    let (out, into) = (stack.link_out(), stack.link_in());
    let (send, read, notes) = (io.clone(), io.clone(), acked.clone());
    let number = |p: &[u8], at: usize| u32::from_be_bytes(p[at..at + 4].try_into().unwrap());
    let port = |p: &[u8], at: usize| u16::from_be_bytes([p[at], p[at + 1]]);
    let tasks = vec![
        tokio::spawn({
            let acked = acked.clone();
            async move {
                loop {
                    let packet = out.recv().await;
                    if packet[9] == 6 && packet[33] & 2 != 0 {
                        // The first byte has the number after the SYN.
                        let first = number(&packet, 24).wrapping_add(1);
                        let key = port(&packet, 20);
                        acked.lock().unwrap().insert(key, (first, first));
                    }
                    if send.send(&packet).await.is_err() {
                        return;
                    }
                }
            }
        }),
        tokio::spawn(async move {
            let mut buf = vec![0u8; wire::PACKET_MAX];
            while let Ok(n @ 1..) = read.recv(&mut buf).await {
                let packet = &buf[..n];
                if packet[9] == 6 && packet[33] & 0x14 == 0x10 {
                    if let Some(note) = notes.lock().unwrap().get_mut(&port(packet, 22)) {
                        note.1 = number(packet, 28);
                    }
                }
                into.push(packet.to_vec());
            }
        }),
    ];
    (Wire(tasks), acked, io)
}

/// A way to a target: with no carrier, its socket takes the reset of a flow.
struct To(SocketAddr, Option<Proxy>);

/// What [`Carrier`] takes: the word of the far end, the failure, and what it was.
#[derive(Clone, Default)]
struct Proxy {
    word: Option<Arc<AtomicBool>>,
    fails: Option<Fails>,
    fault: Arc<Mutex<Fault>>,
}

impl Dial for To {
    fn label(&self) -> String {
        "to".into()
    }

    fn dial<'a>(
        &'a self,
        _: &'a Target,
        late: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let Some(proxy) = self.1.clone() else {
                return crate::dialers::Direct
                    .dial(&Target::Addr(self.0), late)
                    .await;
            };
            let tcp = TcpStream::connect(self.0).await.unwrap();
            let carrier = Carrier::new(tcp, proxy.word, proxy.fails, proxy.fault);
            Ok(Connected::new(Box::new(carrier)))
        })
    }
}

fn socket(small: bool) -> TcpSocket {
    let socket = TcpSocket::new_v4().unwrap();
    if small {
        socket.set_recv_buffer_size(16 * 1024).unwrap();
        socket.set_send_buffer_size(16 * 1024).unwrap();
    }
    socket
}

/// What happens to the guest.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Nothing,
    /// Its wire closes: a new session.
    Closes,
    /// Its packets stop, and the wire stays.
    Vanishes,
}

/// The flow of `seed`. `Err`: its fault, and the whole of it.
async fn flow(seed: u64) -> Result<(), String> {
    let mut rng = Rng::new(seed);
    let road = rng.pick(&[
        "published",
        "published",
        "published",
        "direct",
        "direct",
        "proxy",
        "tls",
    ]);
    let polite = rng.chance(70);
    let said = Arc::new(AtomicBool::new(false));
    let proxy = Proxy {
        word: (road == "tls").then(|| said.clone()),
        fails: rng.chance(35).then(|| {
            use io::ErrorKind::{BrokenPipe, ConnectionReset, TimedOut};
            let part = rng.pick(&[Part::Read, Part::Write, Part::Flush, Part::Shutdown]);
            (
                part,
                rng.below(4),
                rng.pick(&[BrokenPipe, ConnectionReset, TimedOut]),
            )
        }),
        fault: Arc::default(),
    };
    let small = rng.chance(60);
    let at = Duration::from_millis(rng.pick(&[1, 20, 100, 400, 800]));
    let event = match rng.below(100) {
        0..8 => Event::Closes,
        8..14 => Event::Vanishes,
        _ => Event::Nothing,
    };
    let plans = [Plan::new(&mut rng), Plan::new(&mut rng)];
    let limits = Limits {
        every: Duration::from_millis(200),
        // A loaded host can hold a guest that is there for a second.
        gone: Duration::from_secs(if event == Event::Nothing { 15 } else { 3 }),
        linger: Duration::from_secs(3),
    };

    let stack = NetStack::over_link(guest_config());
    let (bench, wire, inside, outside);
    if road == "published" {
        let (b, port) = published(GUEST, Some(limits));
        let mut service = stack.listen(at_guest()).await.unwrap();
        let (tasks, acked, io) = attach(&b, &stack);
        let client = loop {
            match socket(small).connect(([127, 0, 0, 1], port).into()).await {
                Ok(client) => break client,
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        };
        let stream = within(10, "the service", service.accept()).await.unwrap();
        (bench, wire, outside) = (b, (tasks, io), Outside(client, None));
        inside = Inside {
            stream,
            acked,
            sent: 0,
            ended: false,
        };
    } else {
        let target = socket(small);
        target.bind(([127, 0, 0, 1], 0).into()).unwrap();
        let target: TcpListener = target.listen(8).unwrap();
        let way = (road != "direct").then(|| proxy.clone());
        let way = To(target.local_addr().unwrap(), way);
        let b = Bench::over("", Some(limits), Arc::new(way));
        let (tasks, acked, io) = attach(&b, &stack);
        let stream = connect(&stack, 443).await;
        let word = (road == "tls" && polite).then_some(said);
        let far = Outside(target.accept().await.unwrap().0, word);
        (bench, wire, outside) = (b, (tasks, io), far);
        inside = Inside {
            stream,
            acked,
            sent: 0,
            ended: false,
        };
    }

    // The programs and the guest.
    let seen: [Arc<Mutex<Seen>>; 2] = Default::default();
    let (tasks, io) = wire;
    // The packets of a guest that vanished stop, and its wire stays.
    let _io = (event != Event::Closes).then_some(io);
    let left = async {
        if event == Event::Nothing {
            return std::future::pending().await;
        }
        tokio::time::sleep(at).await;
        for task in &tasks.0 {
            task.abort();
        }
    };
    let guest = async {
        tokio::select! {
            () = run(inside, &plans[0], &seen[0]) => false,
            () = left => true,
        }
    };
    let programs = async { tokio::join!(guest, run(outside, &plans[1], &seen[1])) };
    let left = moves(LIMIT, &seen, programs)
        .await
        .is_some_and(|(left, ())| left);
    let mut seen = seen.map(|s| s.lock().unwrap().clone());
    if left {
        // The guest sees nothing more, and nothing says what the router has.
        seen[0].left.get_or_insert(model::Leaves::Resets);
        seen[0].waits = seen[0].sent + 1;
    }
    let owner = if left { Owner::Cut } else { Owner::Nothing };
    let fault = *proxy.fault.lock().unwrap();
    let up = Road {
        resets: matches!(road, "published" | "direct"),
        loses: false,
        talks: Road::talks_to(&seen[1], &seen[0], ANSWER_MOST),
        // The guest gets a reset for each failure of the road, and can lose bytes.
        fault: match fault {
            Fault::Nothing => Fault::Nothing,
            _ => Fault::Silent,
        },
        owner,
    };
    let down = Road {
        resets: true,
        loses: true,
        talks: Road::talks_to(&seen[0], &seen[1], ANSWER_MOST),
        ..up
    };
    let mut result = check(&seen[0], &seen[1], up)
        .map_err(|e| format!("from the guest: {e}"))
        .and(check(&seen[1], &seen[0], down).map_err(|e| format!("to the guest: {e}")));

    // The places.
    let stats = &bench.guest().stats;
    let open = || {
        [&stats.tcp_open, &stats.publish_waiting, &stats.publish_open]
            .map(|n| n.load(Ordering::Relaxed))
    };
    let start = Instant::now();
    while open() != [0; 3] && start.elapsed() < LIMIT {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if open() != [0; 3] {
        result = result.and(Err(format!(
            "places (open, waiting, published) stay: {:?}",
            open()
        )));
    }
    result.map_err(|e| {
        format!(
            "seed {seed}: {e}\n  {road} (polite {polite}), fails {:?} ({fault:?}), small {small}, {event:?} at {at:?} ({left})\n  guest {:?}\n    {:?}\n  other {:?}\n    {:?}",
            proxy.fails, plans[0], seen[0], plans[1], seen[1]
        )
    })
}

fn at_guest() -> SocketAddr {
    at(GUEST, 22)
}

/// See the module, and the rule in [`model`].
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_order_of_events_of_a_guest_keeps_the_rule() {
    crate::test_host::need_loopback!();
    let (mut flows, mut faults) = (tokio::task::JoinSet::new(), Vec::new());
    let (mut seeds, mut count) = (seeds(FLOWS, &[204, 215, 900_251]), 0);
    loop {
        while flows.len() < AT_ONCE {
            let Some(seed) = seeds.next() else {
                break;
            };
            count += 1;
            flows.spawn(flow(seed));
        }
        match flows.join_next().await {
            Some(done) => faults.extend(done.unwrap().err()),
            None => break,
        }
    }
    println!("{count} flows, {} faults", faults.len());
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
