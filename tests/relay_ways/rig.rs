//! Local ways to one target. Each way has one switch for both ends.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pod_core::{Class, Failure, Stage};
use pod_derp::dial::{BoxIo, Dial};
use pod_derp::standin::StandIn;
use pod_identity::Identity;
use podnet::derp::{self, Keys, Road};
use podnet::relay_reverse::{connect_sealed, load, run_node_sealed, Places, Resume, Seal, Target};
use podnet::ws_relay::Relay;
use tokio::io::{duplex, split, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::{fake, test_host, CONNECT_TOKEN, NAME, NODE_TOKEN};

/// The limit of a wait whose length proves nothing: it ends a hang only.
pub const HANG: Duration = Duration::from_secs(120);

/// The heavy tests run one after another: beside each other they would measure the
/// machine.
pub async fn alone() -> tokio::sync::MutexGuard<'static, ()> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    ONE.lock().await
}

/// `road` with a count of its dials.
pub fn counted(road: &Road) -> (Road, Arc<AtomicUsize>) {
    let (count, dial) = (Arc::<AtomicUsize>::default(), road.dial.clone());
    let dials = count.clone();
    let dial: Dial = Arc::new(move |server| {
        dials.fetch_add(1, SeqCst);
        dial(server)
    });
    let road = Road {
        dial,
        ..road.clone()
    };
    (road, count)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Up,
    Refused,
    Silent,
}

#[derive(Clone)]
pub struct Cut {
    state: watch::Sender<(State, usize)>,
    dials: Arc<AtomicUsize>,
    bytes: Arc<AtomicUsize>,
    /// The milliseconds that each byte takes, one way.
    flight: Arc<AtomicUsize>,
}

impl Cut {
    pub fn new() -> Self {
        Self {
            state: watch::channel((State::Up, 0)).0,
            dials: Arc::default(),
            bytes: Arc::default(),
            flight: Arc::default(),
        }
    }

    /// Give each new link the time `flight` for each direction.
    pub fn slow(&self, flight: Duration) {
        self.flight.store(flight.as_millis() as usize, SeqCst);
    }

    pub fn set(&self, state: State) {
        // Keep a refusal even if Up comes before the task runs again.
        self.state.send_modify(|(mode, generation)| {
            *mode = state;
            *generation += usize::from(state == State::Refused);
        });
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.dials.load(SeqCst), self.bytes.load(SeqCst))
    }

    fn attempt(&self) -> Link {
        let changes = self.state.subscribe();
        let (mode, generation) = *changes.borrow();
        self.dials.fetch_add(1, SeqCst);
        Link {
            changes,
            generation: (mode != State::Refused).then_some(generation),
            bytes: self.bytes.clone(),
            flight: Duration::from_millis(self.flight.load(SeqCst) as u64),
        }
    }

    /// Count TCP accepts. Refuse the relay handshake by closing the socket.
    pub async fn proxy(&self, backend: SocketAddr) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cut = self.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let mut link = cut.attempt();
                tokio::spawn(async move {
                    socket.set_nodelay(true)?;
                    if let Some(server) = link.run(TcpStream::connect(backend)).await {
                        let server = server?;
                        server.set_nodelay(true)?;
                        link.forward(socket, server).await;
                    }
                    io::Result::Ok(())
                });
            }
        });
        addr
    }

    pub fn wrap(&self, dial: Dial) -> Dial {
        let cut = self.clone();
        Arc::new(move |server| {
            let mut link = cut.attempt();
            let (dial, server) = (dial.clone(), server.clone());
            Box::pin(async move {
                let server = link
                    .run(async { dial(&server).await })
                    .await
                    .ok_or_else(|| {
                        Failure::new(Stage::Connect, Class::Unavailable, "connection refused")
                    })??;
                let (client, socket) = duplex(64 << 10);
                tokio::spawn(link.forward(socket, server));
                Ok(Box::new(client) as BoxIo)
            })
        })
    }
}

struct Link {
    changes: watch::Receiver<(State, usize)>,
    generation: Option<usize>,
    bytes: Arc<AtomicUsize>,
    flight: Duration,
}

impl Link {
    /// Keep the same future and its buffers while the way is silent.
    async fn run<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        tokio::pin!(work);
        loop {
            let (mode, generation) = *self.changes.borrow_and_update();
            if self.generation != Some(generation) || mode == State::Refused {
                return None;
            }
            tokio::select! {
                biased;
                changed = self.changes.changed() => changed.ok()?,
                result = &mut work, if mode == State::Up => return Some(result),
            }
        }
    }

    async fn forward(
        mut self,
        a: impl AsyncRead + AsyncWrite + Unpin,
        b: impl AsyncRead + AsyncWrite + Unpin,
    ) {
        let (ar, aw) = split(a);
        let (br, bw) = split(b);
        let (bytes, flight) = (self.bytes.clone(), self.flight);
        if !flight.is_zero() {
            self.run(async { tokio::join!(fly(ar, bw, flight), fly(br, aw, flight)) })
                .await;
            return;
        }
        self.run(async { tokio::try_join!(copy(ar, bw, &bytes), copy(br, aw, &bytes)) })
            .await;
    }
}

/// Each read comes out after `flight`, in its order.
async fn fly(
    mut read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
    flight: Duration,
) {
    let (sends, mut comes) = tokio::sync::mpsc::unbounded_channel();
    let leaves = async move {
        let mut buf = vec![0; 32 << 10];
        while let Ok(n @ 1..) = read.read(&mut buf).await {
            let _ = sends.send((tokio::time::Instant::now() + flight, buf[..n].to_vec()));
        }
    };
    let lands = async {
        while let Some((at, bytes)) = comes.recv().await {
            tokio::time::sleep_until(at).await;
            if write.write_all(&bytes).await.is_err() {
                break;
            }
        }
        let _ = write.shutdown().await;
    };
    tokio::join!(leaves, lands);
}

async fn copy(
    mut read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
    bytes: &AtomicUsize,
) -> io::Result<()> {
    let mut buf = vec![0; 32 << 10];
    loop {
        let n = read.read(&mut buf).await?;
        if n == 0 {
            return write.shutdown().await;
        }
        let mut at = 0;
        while at < n {
            let count = write.write(&buf[at..n]).await?;
            if count == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            bytes.fetch_add(count, SeqCst);
            at += count;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    First,
    Second,
    Derp,
}

pub const WAYS: [Way; 3] = [Way::First, Way::Second, Way::Derp];

#[derive(Clone, Copy)]
pub enum Mode {
    Echo,
    Lines(usize),
}

/// Counts one connection of the target while it lives.
struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// A target that counts its connections: all of them, and the ones of now.
pub async fn target(mode: Mode, count: Arc<AtomicUsize>, now: Arc<AtomicUsize>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            count.fetch_add(1, SeqCst);
            now.fetch_add(1, SeqCst);
            let open = Open(now.clone());
            tokio::spawn(async move {
                let _open = open;
                match mode {
                    Mode::Echo => {
                        let (mut read, mut write) = socket.split();
                        tokio::io::copy(&mut read, &mut write).await?;
                    }
                    Mode::Lines(n) => {
                        for i in 1..=n {
                            sleep(Duration::from_millis(100)).await;
                            socket.write_all(format!("{i}\n").as_bytes()).await?;
                        }
                    }
                }
                socket.shutdown().await
            });
        }
    });
    addr
}

struct LocalRelay {
    url: String,
    state: Arc<Mutex<fake::State>>,
}

impl LocalRelay {
    async fn new(cut: &Cut) -> Self {
        let (url, state) = fake::fake_relay(None).await;
        let backend = url.strip_prefix("http://").unwrap().parse().unwrap();
        let url = format!("http://{}", cut.proxy(backend).await);
        Self { url, state }
    }
}

pub struct Rig {
    cuts: [Cut; 3],
    relays: [LocalRelay; 2],
    derp: Arc<StandIn>,
    pub road: Road,
    pub target: Target,
    connections: Arc<AtomicUsize>,
    open: Arc<AtomicUsize>,
}

impl Rig {
    pub async fn new(mode: Mode) -> Self {
        let [connections, open] = [(); 2].map(|()| Arc::<AtomicUsize>::default());
        let addr = target(mode, connections.clone(), open.clone()).await;
        let cuts = std::array::from_fn(|_| Cut::new());
        let relays = [
            LocalRelay::new(&cuts[0]).await,
            LocalRelay::new(&cuts[1]).await,
        ];
        let derp = StandIn::new(0);
        let road = Road {
            dial: cuts[2].wrap(derp.dial()),
            servers: vec![StandIn::server()],
            events: derp::log_events(),
            probed: false,
        };
        Self {
            cuts,
            relays,
            derp,
            road,
            target: Target::parse(&addr.to_string()).unwrap(),
            connections,
            open,
        }
    }

    pub fn cut(&self, way: Way) -> &Cut {
        &self.cuts[way as usize]
    }

    pub fn connections(&self) -> usize {
        self.connections.load(SeqCst)
    }

    /// The connections of the target now: one for each session that the node has.
    pub fn open(&self) -> usize {
        self.open.load(SeqCst)
    }

    pub fn url(&self, way: Way) -> &str {
        &self.relays[way as usize].url
    }

    /// Whether the node has its socket at the relay of `way`.
    pub fn has_node(&self, way: Way) -> bool {
        self.relays[way as usize]
            .state
            .lock()
            .unwrap()
            .node
            .is_some()
    }

    /// The pair ends at the relay of `way`.
    pub fn end_pair(&self, way: Way) {
        let mut state = self.relays[way as usize].state.lock().unwrap();
        state.ends.insert(NAME.into(), 0);
    }

    /// Whether the DERP server says that a node is not there, as derper does.
    pub fn not_here(&self, says: bool) {
        self.derp.not_here.store(says, SeqCst);
    }

    /// Whether the way carries bytes now.
    pub fn is_up(&self, way: Way) -> bool {
        self.cuts[way as usize].state.borrow().0 == State::Up
    }

    /// The stand-in of the relay of `way`.
    pub fn relay(&self, way: Way) -> std::sync::MutexGuard<'_, fake::State> {
        self.relays[way as usize].state.lock().unwrap()
    }

    /// The owner stops the pair at the relay of `way`.
    pub fn stop_pair(&self, way: Way) {
        let mut state = self.relays[way as usize].state.lock().unwrap();
        state.stopped.insert(NAME.into());
    }

    /// The connections at the DERP server.
    pub fn at_derp(&self) -> usize {
        self.derp.connected()
    }

    /// Write a pair of the relay of `way` to `dir`, with one hour left.
    pub fn write_pair(&self, way: Way, dir: &std::path::Path) {
        write_pair_of(self.url(way), dir, NAME, 1);
    }

    /// Wait until the relay of `way` has no node and no leg.
    pub async fn forgets(&self, way: Way) {
        wait_for(HANG, || {
            let state = self.relays[way as usize].state.lock().unwrap();
            state.node.is_none() && state.operators.is_empty()
        })
        .await;
    }

    /// Start only the selected node. Each node uses the same target and keys.
    pub async fn session(&self, way: Way) -> (DuplexStream, JoinHandle<anyhow::Result<()>>) {
        let node = Identity::from_seed(&[7; 32]);
        let client = Identity::from_seed(&[9; 32]);
        let admit = client.public();
        let target = self.target.clone();
        let (user, app) = duplex(64 << 10);
        let task = if way == Way::Derp {
            let road = self.road.clone();
            let online = derp::online(&node, &road).await.unwrap();
            let ticket = online.ticket.clone();
            let keys = Keys::new(&node, move |key| *key == admit);
            tokio::spawn(derp::serve(online, road.clone(), target, keys, |_| {}));
            tokio::spawn(async move { derp::connect(&ticket, &road, app, &client).await })
        } else {
            let url = self.url(way);
            let dir = test_host::private_dir().unwrap();
            self.write_pair(way, dir.path());
            let pair = load(dir.path(), Some(NAME)).unwrap();
            let peer = node.public();
            let seal = Seal::new(&node, move |key| *key == admit);
            tokio::spawn(async move {
                run_node_sealed(None, pair, &target, &seal, Places::default())
                    .await
                    .unwrap();
            });
            wait_for(HANG, || {
                self.relays[way as usize]
                    .state
                    .lock()
                    .unwrap()
                    .node
                    .is_some()
            })
            .await;
            let relay = Relay::new(url, None).unwrap();
            let seal = Seal::new(&client, move |key| *key == peer);
            tokio::spawn(async move {
                let (read, write) = split(app);
                connect_sealed(
                    &relay,
                    NAME,
                    CONNECT_TOKEN,
                    read,
                    write,
                    Resume::default(),
                    &seal,
                )
                .await
            })
        };
        (user, task)
    }
}

/// Write the pair `name` of the relay `url` to `dir`, with `hours` left.
pub fn write_pair_of(url: &str, dir: &std::path::Path, name: &str, hours: u64) {
    write_pair_for(url, dir, name, Duration::from_secs(3600 * hours));
}

/// [`write_pair_of`] with `left` in place of hours.
pub fn write_pair_for(url: &str, dir: &std::path::Path, name: &str, left: Duration) {
    let expires = SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + left;
    let doc = serde_json::json!({
        "relay": url, "name": name, "node_token": NODE_TOKEN,
        "connect_token": CONNECT_TOKEN, "stop_token": "", "layered": true,
        "expires": expires.as_millis() as u64,
    });
    test_host::write_private(dir.join(format!("pair-{name}.json")), doc.to_string()).unwrap();
}

pub async fn wait_for(limit: Duration, ready: impl Fn() -> bool) {
    timeout(limit, async {
        while !ready() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the state did not change in time");
}

/// Send half the bytes and wait for their echo before the cut.
pub async fn stream(io: DuplexStream, n: usize, cut: Option<(&Cut, State)>) {
    use ring::digest::{Context, SHA256};
    let (mut read, mut write) = split(io);
    let mut sent = Context::new(&SHA256);
    let mut got = Context::new(&SHA256);
    let mut buf = vec![0; 64 << 10];
    let mut block = vec![0; 64 << 10];
    for (range, outage) in [(0..n / 2, None), (n / 2..n, cut)] {
        let paused = outage.map(|(way, state)| {
            way.set(state);
            (way, state, way.counts())
        });
        let writing = async {
            for offset in range.clone().step_by(block.len()) {
                let len = block.len().min(range.end - offset);
                for (i, word) in block[..len].chunks_mut(8).enumerate() {
                    let pos = (offset + 8 * i) as u64;
                    word.copy_from_slice(&pos.to_le_bytes()[..word.len()]);
                }
                write.write_all(&block[..len]).await.unwrap();
                sent.update(&block[..len]);
            }
        };
        let reading = async {
            if let Some((way, _, (_, bytes))) = paused {
                assert!(timeout(Duration::from_secs(3), read.read_u8())
                    .await
                    .is_err());
                assert_eq!(way.counts().1, bytes);
                way.set(State::Up);
            }
            let mut left = range.len();
            while left > 0 {
                let take = left.min(buf.len());
                let len = read.read(&mut buf[..take]).await.unwrap();
                assert_ne!(len, 0, "the echo ended early");
                got.update(&buf[..len]);
                left -= len;
            }
        };
        tokio::join!(writing, reading);
        if let Some((way, State::Refused, (dials, _))) = paused {
            assert!(way.counts().0 > dials, "no new dial");
        }
    }
    write.shutdown().await.unwrap();
    assert_eq!(read.read(&mut [0]).await.unwrap(), 0);
    assert_eq!(sent.finish().as_ref(), got.finish().as_ref());
}
