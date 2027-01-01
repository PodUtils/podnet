//! The networks of the tests of a network that can fail: the connector gives
//! networks of the test ([`Lab`]), and each start of `warp` follows a script.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::*;
use crate::network::{
    BoxFuture, Caps, Class, Connected, Ctx, Datagrams, EgressCheck, Failure, Link, Network,
    ProbeResult, Session, Target,
};
use crate::router::control::Connector;
use crate::router::guest::kit::Fake;
use crate::router::{parse, Router};

pub const TARGET: &str = "example.com:443";

/// What one start of `warp` does.
#[derive(Clone)]
pub enum Act {
    Up,
    After(Duration),
    Fail(Stage, Class, &'static str),
    Hang,
    /// Up after a word of the test.
    Gate(Arc<Notify>),
}

/// A way that can also say that it carries no UDP, or never end a dial.
struct Carrier {
    inner: Arc<Fake>,
    udp: bool,
    hangs: Arc<AtomicBool>,
    fails: Arc<AtomicBool>,
    /// The label of each socket that a way of the lab opened.
    sockets: Sockets,
    /// The target of each dial.
    targets: Targets,
}

type Targets = Arc<Mutex<Vec<String>>>;
type Sockets = Arc<Mutex<Vec<&'static str>>>;

impl Dial for Carrier {
    fn label(&self) -> String {
        self.inner.label.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            self.targets.lock().unwrap().push(target.to_string());
            if self.hangs.load(Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
            if self.fails.load(Ordering::SeqCst) {
                let text = "the host is out";
                return Err(Failure::new(Stage::Connect, Class::Unavailable, text));
            }
            self.inner.dial(target, deadline).await
        })
    }

    fn carries_udp(&self) -> bool {
        self.udp
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.sockets.lock().unwrap().push(self.inner.label);
        self.inner.datagrams()
    }
}

/// The networks of a test: `warp` (the spec `warp`) follows `script`, then
/// it comes up at once; each other spec is up at once.
#[derive(Default)]
pub struct Lab {
    pub script: Mutex<VecDeque<Act>>,
    /// The state directory of each start of `warp`.
    pub starts: Mutex<Vec<Option<PathBuf>>>,
    /// The starts of `warp` that were dropped before their end.
    pub dropped: Arc<AtomicUsize>,
    pub closed: Arc<AtomicUsize>,
    pub dead: Arc<AtomicBool>,
    /// With `dead`: a new session failed too.
    pub failed: Arc<AtomicBool>,
    pub fails_checks: Arc<AtomicBool>,
    /// A check takes 3 s.
    pub slow_checks: Arc<AtomicBool>,
    pub hangs: Arc<AtomicBool>,
    /// Each dial of the other networks fails.
    pub host_out: Arc<AtomicBool>,
    /// Each dial of the other networks hangs.
    pub others_hang: Arc<AtomicBool>,
    /// The status with which the proxy refuses the target of the auto probe,
    /// and each other target; 0: it takes the dial.
    pub refuses: [AtomicU16; 2],
    /// The same for the target of the auto probe after the first dial to it.
    pub refuses_later: AtomicU16,
    /// The time, in ms, that the proxy needs for a refusal.
    pub slow_refusal: AtomicU64,
    /// The dials to the target of the auto probe through the proxy.
    pub probed: AtomicUsize,
    /// The other networks carry UDP.
    pub others_udp: AtomicBool,
    pub sockets: Sockets,
    /// The target of each dial over the other networks (`out`).
    pub out_targets: Targets,
    /// The checks of `warp` that began.
    pub checks: Arc<AtomicUsize>,
    /// The start of the proxy waits while it is set.
    pub holds_proxy: AtomicBool,
    /// Each start of the other networks fails.
    pub others_fail: AtomicBool,
    /// `warp` makes an identity that no file holds.
    pub unsaved: AtomicBool,
}

pub struct Warp(pub Arc<Lab>);

struct Counted(Arc<AtomicUsize>, bool);

impl Drop for Counted {
    fn drop(&mut self) {
        if self.1 {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Network for Warp {
    fn scheme(&self) -> &'static str {
        "warp"
    }

    fn caps(&self) -> Caps {
        Caps::EGRESS_TCP.with(Caps::EGRESS_UDP)
    }

    fn up<'a>(&'a self, ctx: &'a Ctx) -> BoxFuture<'a, Result<Link>> {
        let lab = self.0.clone();
        lab.starts.lock().unwrap().push(ctx.state_dir.clone());
        let act = lab.script.lock().unwrap().pop_front().unwrap_or(Act::Up);
        Box::pin(async move {
            let mut whole = Counted(lab.dropped.clone(), true);
            match act {
                Act::Up => {}
                Act::After(time) => tokio::time::sleep(time).await,
                Act::Fail(stage, class, text) => {
                    whole.1 = false;
                    return Err(Failure::new(stage, class, text).into());
                }
                Act::Hang => std::future::pending().await,
                Act::Gate(gate) => gate.notified().await,
            }
            whole.1 = false;
            tracing::info!("the lower layer of warp has a line");
            let way = Way::destination(Arc::new(Carrier {
                inner: Fake::new("warp"),
                udp: true,
                hangs: lab.hangs.clone(),
                fails: Arc::default(),
                sockets: lab.sockets.clone(),
                targets: Arc::default(),
            }));
            let (dead, closed) = (lab.dead.clone(), lab.closed.clone());
            let failed = lab.failed.clone();
            Ok(Link::new(Some(way))
                .with_alive(Arc::new(move || {
                    match (dead.load(Ordering::SeqCst), failed.load(Ordering::SeqCst)) {
                        (false, _) => Session::Open,
                        (true, false) => Session::Reopening,
                        (true, true) => Session::Failed,
                    }
                }))
                .on_close(Box::new(move || {
                    Box::pin(async move {
                        closed.fetch_add(1, Ordering::SeqCst);
                    })
                })))
        })
    }

    fn unsaved(&self, _: &Ctx) -> bool {
        self.0.unsaved.load(Ordering::SeqCst)
    }

    fn egress_check(&self) -> Option<EgressCheck> {
        let fails = self.0.fails_checks.clone();
        let slow = self.0.slow_checks.clone();
        let checks = self.0.checks.clone();
        Some(Arc::new(move |_, _| {
            let fails = fails.load(Ordering::SeqCst);
            let slow = slow.load(Ordering::SeqCst);
            checks.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                if slow {
                    sleep(3).await;
                }
                match fails {
                    true => ProbeResult::ConnectFailed { clean: false },
                    false => ProbeResult::Ok(Duration::from_millis(20)),
                }
            })
        }))
    }
}

/// A network that is up at once, over a way with the label `out`.
pub struct Plain(pub Arc<Lab>);

impl Network for Plain {
    fn scheme(&self) -> &'static str {
        "direct"
    }

    fn caps(&self) -> Caps {
        Caps::EGRESS_TCP
    }

    fn up<'a>(&'a self, _: &'a Ctx) -> BoxFuture<'a, Result<Link>> {
        Box::pin(async move {
            if self.0.others_fail.load(Ordering::SeqCst) {
                bail!("scripted");
            }
            Ok(Link::new(Some(Way::destination(Arc::new(Carrier {
                inner: Fake::new("out"),
                udp: self.0.others_udp.load(Ordering::SeqCst),
                hangs: self.0.others_hang.clone(),
                fails: self.0.host_out.clone(),
                sockets: self.0.sockets.clone(),
                targets: self.0.out_targets.clone(),
            })))))
        })
    }
}

/// A spec of a network that is no proxy; the lab gives it a [`Proxy`] too.
pub const RELAY: &str = "relay:https://relay.example";

/// A network that is always up, knows nothing of its own state and has no
/// check, as a proxy. Its dials hang while `hangs` of the lab is set.
struct Proxy(Arc<Lab>);

/// The way of [`Proxy`]: it refuses as `refuses` of the lab says.
struct Refuses(Carrier, Arc<Lab>);

impl Dial for Refuses {
    fn label(&self) -> String {
        self.0.label()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        let other = target.to_string() != crate::router::auto::AUTO_TARGET;
        let first = !other && self.1.probed.fetch_add(1, Ordering::SeqCst) == 0;
        let status = match self.1.refuses_later.load(Ordering::SeqCst) {
            later if !first && !other && later != 0 => later,
            _ => self.1.refuses[usize::from(other)].load(Ordering::SeqCst),
        };
        match status {
            0 => self.0.dial(target, deadline),
            status => {
                let refused = pod_proxy::DialError::ProxyRefused {
                    proxy: self.label(),
                    target: target.to_string(),
                    status,
                    reason: "scripted".into(),
                };
                let slow = Duration::from_millis(self.1.slow_refusal.load(Ordering::SeqCst));
                Box::pin(async move {
                    if !slow.is_zero() {
                        tokio::time::sleep(slow).await;
                    }
                    Err(refused.into())
                })
            }
        }
    }
}

impl Network for Proxy {
    fn scheme(&self) -> &'static str {
        "proxy"
    }

    fn caps(&self) -> Caps {
        Caps::EGRESS_TCP
    }

    fn up<'a>(&'a self, _: &'a Ctx) -> BoxFuture<'a, Result<Link>> {
        let inner = Carrier {
            inner: Fake::new("proxy"),
            udp: false,
            hangs: self.0.hangs.clone(),
            fails: Arc::default(),
            sockets: Arc::default(),
            targets: Arc::default(),
        };
        let way = Way::destination(Arc::new(Refuses(inner, self.0.clone())));
        Box::pin(async move {
            while self.0.holds_proxy.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok(Link::new(Some(way)))
        })
    }
}

impl Lab {
    pub fn new(script: impl IntoIterator<Item = Act>) -> Arc<Lab> {
        Arc::new(Lab {
            script: Mutex::new(script.into_iter().collect()),
            ..Lab::default()
        })
    }

    pub fn connector(self: &Arc<Self>) -> Connector {
        let lab = self.clone();
        Arc::new(move |spec| {
            Ok(match spec {
                "warp" => Arc::new(Warp(lab.clone())) as Arc<dyn Network>,
                "socks5h://127.0.0.1:9" | RELAY => Arc::new(Proxy(lab.clone())),
                _ => Arc::new(Plain(lab.clone())),
            })
        })
    }

    pub async fn router(self: &Arc<Self>, text: &str) -> Router {
        let config = parse(text).unwrap();
        Router::up_with(&config, self.connector()).await.unwrap()
    }

    /// Ends when `count` starts were dropped.
    pub async fn gives_up(&self, count: usize) {
        while self.dropped.load(Ordering::SeqCst) < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    pub fn starts(&self) -> usize {
        self.starts.lock().unwrap().len()
    }
}

/// A file with `warp` and `out`, the entry `optional: {warp: FALLBACK}` and a
/// door over `warp`.
pub fn file(fallback: &str) -> String {
    format!(
        "networks:\n  out: direct\n  warp: warp\noptional:\n  warp: {fallback}\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: warp\n"
    )
}

/// A new flow of the first door: its stream and the way that carries it.
pub async fn open(router: &Router) -> Result<(crate::network::BoxedIo, String), Failure> {
    let target: Target = TARGET.parse().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut io = router.doors[0].dial.dial(&target, deadline).await?.io;
    let mut label = String::new();
    loop {
        match io.read_u8().await.unwrap() {
            b'|' => return Ok((io, label)),
            byte => label.push(char::from(byte)),
        }
    }
}

pub async fn carrier(router: &Router) -> String {
    open(router).await.unwrap().1
}

/// The flow still carries bytes in both directions.
pub async fn echoes(io: &mut crate::network::BoxedIo) {
    io.write_all(b"ping").await.unwrap();
    let mut back = [0u8; 4];
    io.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"ping");
}

pub fn row(router: &Router, name: &str) -> Value {
    let status = router.status();
    let rows = status["networks"].as_array().unwrap();
    rows.iter().find(|r| r["name"] == name).unwrap().clone()
}

/// Wait until `warp` has the state `want`; the time that it took.
pub async fn until(router: &Router, want: &str) -> Duration {
    let start = Instant::now();
    while row(router, "warp")["state"] != want {
        assert!(
            start.elapsed() < Duration::from_secs(600),
            "never {want}: {}",
            row(router, "warp")
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    start.elapsed()
}

pub async fn sleep(secs: u64) {
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

/// A dial of `warp` that gets no answer: a flow that speaks and hears
/// nothing. It ends with the value.
pub struct Stalled(Arc<AtomicBool>, tokio::task::JoinHandle<()>);

pub fn stall(lab: &Lab, router: &Router) -> Stalled {
    lab.hangs.store(true, Ordering::SeqCst);
    let dial = router.ways["warp"].dial.clone();
    let task = tokio::spawn(async move {
        let target: Target = TARGET.parse().unwrap();
        loop {
            let _ = dial.dial(&target, Instant::now()).await;
            sleep(1).await;
        }
    });
    Stalled(lab.hangs.clone(), task)
}

impl Drop for Stalled {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
        self.1.abort();
    }
}
