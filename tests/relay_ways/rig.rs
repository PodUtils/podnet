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
}

impl Cut {
    pub fn new() -> Self {
        Self {
            state: watch::channel((State::Up, 0)).0,
            dials: Arc::default(),
            bytes: Arc::default(),
        }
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
        let bytes = self.bytes.clone();
        self.run(async { tokio::try_join!(copy(ar, bw, &bytes), copy(br, aw, &bytes)) })
            .await;
    }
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

pub async fn target(mode: Mode, count: Arc<AtomicUsize>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            count.fetch_add(1, SeqCst);
            tokio::spawn(async move {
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
    pub road: Road,
    pub target: Target,
    connections: Arc<AtomicUsize>,
}

impl Rig {
    pub async fn new(mode: Mode) -> Self {
        let connections = Arc::<AtomicUsize>::default();
        let cuts = std::array::from_fn(|_| Cut::new());
        let relays = [
            LocalRelay::new(&cuts[0]).await,
            LocalRelay::new(&cuts[1]).await,
        ];
        let road = Road {
            dial: cuts[2].wrap(StandIn::new(0).dial()),
            servers: vec![StandIn::server()],
            events: derp::log_events(),
            probed: false,
        };
        Self {
            cuts,
            relays,
            road,
            target: Target::parse(&target(mode, connections.clone()).await.to_string()).unwrap(),
            connections,
        }
    }

    pub fn cut(&self, way: Way) -> &Cut {
        &self.cuts[way as usize]
    }

    pub fn connections(&self) -> usize {
        self.connections.load(SeqCst)
    }

    pub fn url(&self, way: Way) -> &str {
        &self.relays[way as usize].url
    }

    /// Wait until the relay of `way` has no node and no leg.
    pub async fn forgets(&self, way: Way) {
        wait_for(Duration::from_secs(5), || {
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
            let expires =
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + Duration::from_secs(3600);
            let doc = serde_json::json!({
                "relay": url, "name": NAME, "node_token": NODE_TOKEN,
                "connect_token": CONNECT_TOKEN, "stop_token": "", "expires": expires.as_millis() as u64,
            });
            test_host::write_private(
                dir.path().join(format!("pair-{NAME}.json")),
                doc.to_string(),
            )
            .unwrap();
            let pair = load(dir.path(), Some(NAME)).unwrap();
            let peer = node.public();
            let seal = Seal::new(&node, move |key| *key == admit);
            tokio::spawn(async move {
                run_node_sealed(None, pair, &target, &seal, Places::default())
                    .await
                    .unwrap();
            });
            wait_for(Duration::from_secs(5), || {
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
