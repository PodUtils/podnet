//! The model of a flow ([`crate::flows::model`]) over a real door, with real sockets
//! where a kernel has a say. Each seed takes a client (TCP, a unix socket, memory), a
//! road (the target itself, a proxy, a proxy over TLS), the plans of the two programs,
//! and what the owner does. A fault names its seed: `FLOW_MODEL=SEED:1` runs it again.

use std::io;
use std::net::SocketAddr;
use std::os::fd::AsRawFd as _;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use pod_core::{BoxFuture, Connected, Dial, Failure, Target};
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};
use tokio::net::{TcpListener, TcpSocket, TcpStream, UnixListener, UnixStream};
use tokio::time::Instant;

use super::flow_tests::open;
use super::{tail, Door, CLIENT_LIMIT};
use crate::flows::model::{
    check, moves, run, seeds, Carrier, Fails, Fault, Owner, Part, Plan, Rng, Road, Seen, Side,
};

/// The flows of the test, and those that run at one time.
const FLOWS: u64 = 400;
const AT_ONCE: usize = 64;
/// The time in which a flow ends, and in which its places come free.
const LIMIT: Duration = Duration::from_secs(25);

/// The socket of a program.
enum Socket {
    /// With the word of a TLS session that the far end of a carrier gives at its end.
    Tcp(TcpStream, Option<Arc<AtomicBool>>),
    Unix(UnixStream),
    Memory(DuplexStream),
}

macro_rules! each {
    ($self:ident, $s:ident => $e:expr) => {
        match $self.get_mut() {
            Socket::Tcp($s, _) => $e,
            Socket::Unix($s) => $e,
            Socket::Memory($s) => $e,
        }
    };
}

impl AsyncRead for Socket {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        each!(self, s => Pin::new(s).poll_read(cx, buf))
    }
}

impl AsyncWrite for Socket {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        each!(self, s => Pin::new(s).poll_write(cx, data))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        each!(self, s => Pin::new(s).poll_flush(cx))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Socket::Tcp(_, Some(word)) = &*self {
            word.store(true, Ordering::SeqCst);
        }
        each!(self, s => Pin::new(s).poll_shutdown(cx))
    }
}

impl Side for Socket {
    fn waits(&self) -> usize {
        let (fd, what) = match self {
            Socket::Tcp(tcp, _) => (tcp.as_raw_fd(), libc::TIOCOUTQ),
            // A close with bytes that nobody read is a reset, also after its end.
            Socket::Unix(unix) => (unix.as_raw_fd(), libc::FIONREAD),
            Socket::Memory(_) => return 0,
        };
        let mut bytes: libc::c_int = 0;
        // SAFETY: `bytes` is an int that lives through the call.
        unsafe { libc::ioctl(fd, what, &raw mut bytes) };
        match self {
            Socket::Unix(_) => usize::from(bytes > 0),
            _ => bytes as usize,
        }
    }

    #[allow(deprecated)]
    fn resets(&self) -> bool {
        match self {
            Socket::Tcp(tcp, _) => tcp.set_linger(Some(Duration::ZERO)).is_ok(),
            _ => false,
        }
    }

    fn closes_well(&self) -> bool {
        matches!(self, Socket::Memory(_))
    }
}

/// The road from the door to the target.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// The target itself.
    Direct,
    Proxy,
    /// A proxy over TLS. Its far end gives its word at the end, or does not.
    Tls(bool),
}

struct To {
    at: SocketAddr,
    small: bool,
    way: Way,
    word: Option<Arc<AtomicBool>>,
    fails: Option<Fails>,
    fault: Arc<Mutex<Fault>>,
}

fn socket(small: bool) -> TcpSocket {
    let socket = TcpSocket::new_v4().unwrap();
    if small {
        socket.set_recv_buffer_size(16 * 1024).unwrap();
        socket.set_send_buffer_size(16 * 1024).unwrap();
    }
    socket
}

impl Dial for To {
    fn label(&self) -> String {
        "to".into()
    }

    fn dial<'a>(&'a self, _: &'a Target, _: Instant) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let tcp = socket(self.small).connect(self.at).await.unwrap();
            if self.way == Way::Direct {
                let held = crate::flows::to_target(async { crate::flows::hold(tcp) }).await;
                return Ok(Connected::new(Box::new(held)));
            }
            let (word, fault) = (self.word.clone(), self.fault.clone());
            let carrier = Carrier::new(tcp, word, self.fails, fault);
            Ok(Connected::new(Box::new(carrier)))
        })
    }
}

/// The flow of `seed`. `Err`: its fault, and the whole of it.
async fn flow(seed: u64) -> Result<(), String> {
    let mut rng = Rng::new(seed);
    let client_kind = rng.pick(&["tcp", "tcp", "tcp", "unix", "memory"]);
    let polite = rng.chance(70);
    let way = rng.pick(&[Way::Direct, Way::Direct, Way::Proxy, Way::Tls(polite)]);
    let small = rng.chance(60);
    let fails = (way != Way::Direct && rng.chance(35)).then(|| {
        use io::ErrorKind::{BrokenPipe, ConnectionReset, TimedOut};
        let part = rng.pick(&[Part::Read, Part::Write, Part::Flush, Part::Shutdown]);
        let kind = match part {
            Part::Read => TimedOut,
            _ => rng.pick(&[BrokenPipe, ConnectionReset, TimedOut]),
        };
        (part, rng.below(4), kind)
    });
    let at = Duration::from_millis(rng.pick(&[1, 20, 100, 400, 800]));
    let owner = match rng.below(100) {
        0..12 => Owner::Cut,
        12..20 => Owner::Limit,
        _ => Owner::Nothing,
    };
    let drain = rng.chance(15);
    let mut plans = [Plan::new(&mut rng), Plan::new(&mut rng)];
    if client_kind == "memory" {
        // Its reads are small: a pause after each one takes minutes.
        plans[0].pause = 0;
    }

    // The sockets.
    let target = socket(small);
    target.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let target = target.listen(8).unwrap();
    let said = Arc::new(AtomicBool::new(false));
    let fault = Arc::new(Mutex::new(Fault::Nothing));
    let mut door = Door::new(Arc::new(To {
        at: target.local_addr().unwrap(),
        small,
        way,
        word: matches!(way, Way::Tls(_)).then(|| said.clone()),
        fails,
        fault: fault.clone(),
    }));
    if owner == Owner::Limit {
        door = door.with_flow_limit(at);
    }
    if drain {
        door = door.with_client_eof_limit(Duration::from_secs(5));
    }
    let door = Arc::new(door);
    let mut serves = None;
    let client = match client_kind {
        "tcp" => {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = listener.local_addr().unwrap();
            serves = Some(tokio::spawn(door.clone().serve_tcp(listener)));
            Socket::Tcp(open(socket(small).connect(at).await.unwrap()).await, None)
        }
        "unix" => {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("d.sock");
            let listener = UnixListener::bind(&path).unwrap();
            serves = Some(tokio::spawn(door.clone().serve_unix(listener)));
            Socket::Unix(open(UnixStream::connect(&path).await.unwrap()).await)
        }
        _ => {
            let (near, server) = tokio::io::duplex(4096);
            door.clone().spawn(server);
            Socket::Memory(open(near).await)
        }
    };
    let word = (way == Way::Tls(true)).then_some(said);
    let far = Socket::Tcp(target.accept().await.unwrap().0, word);

    // The programs and the owner.
    let seen: [Arc<Mutex<Seen>>; 2] = Default::default();
    let cuts = async {
        if owner == Owner::Cut {
            tokio::time::sleep(at).await;
            let keys = door.flows.keys();
            return keys
                .iter()
                .any(|k| door.flows.get(k).is_some_and(|e| e.end()));
        }
        false
    };
    let programs = async {
        tokio::join!(
            run(client, &plans[0], &seen[0]),
            run(far, &plans[1], &seen[1])
        )
    };
    let (_, cut) = tokio::join!(moves(LIMIT, &seen, programs), cuts);
    let owner = match owner {
        Owner::Cut if !cut => Owner::Nothing,
        owner => owner,
    };
    let seen = seen.map(|s| s.lock().unwrap().clone());
    let fault = *fault.lock().unwrap();
    let told = match fault {
        Fault::Silent => Fault::Deaf,
        fault => fault,
    };
    let down = Road {
        resets: client_kind == "tcp",
        loses: matches!(fails, Some((Part::Read, ..))) && fault != Fault::Nothing,
        fault: told,
        owner,
    };
    let up = Road {
        resets: way == Way::Direct,
        // A door drops a target that sends without an end to a client that is gone.
        loses: seen[0].left.is_some() && seen[1].sent > tail::ANSWER_MOST,
        fault: match fault {
            Fault::Nothing => Fault::Nothing,
            _ => Fault::Silent,
        },
        owner,
    };
    let mut result = check(&seen[1], &seen[0], down)
        .map_err(|e| format!("to the client: {e}"))
        .and(check(&seen[0], &seen[1], up).map_err(|e| format!("to the target: {e}")));

    // The places.
    let free = || {
        let clients = CLIENT_LIMIT - door.clients.available_permits();
        (
            door.flows.len(),
            clients,
            tail::MOST - door.tails.available_permits(),
        )
    };
    let start = Instant::now();
    while free() != (0, 0, 0) && start.elapsed() < LIMIT {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if free() != (0, 0, 0) {
        result = result.and(Err(format!(
            "places (flows, clients, tails) stay: {:?}",
            free()
        )));
    }
    if let Some(serves) = serves {
        serves.abort();
    }
    result.map_err(|e| {
        format!(
            "seed {seed}: {e}\n  {client_kind} client, {way:?}, small {small}, fails {fails:?} ({fault:?}), owner {owner:?} at {at:?}, drain {drain}\n  client {:?}\n    {:?}\n  target {:?}\n    {:?}",
            plans[0], seen[0], plans[1], seen[1]
        )
    })
}

/// See the module, and the rule in [`crate::flows::model`].
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_order_of_events_of_a_door_keeps_the_rule() {
    pod_testkit::need_loopback!();
    let metrics = tokio::runtime::Handle::current().metrics();
    let tasks = metrics.num_alive_tasks();
    let (mut flows, mut faults) = (tokio::task::JoinSet::new(), Vec::new());
    let (mut seeds, mut count) = (seeds(FLOWS), 0);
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
    let start = Instant::now();
    while metrics.num_alive_tasks() > tasks && start.elapsed() < LIMIT {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(metrics.num_alive_tasks(), tasks, "tasks that stay");
}
