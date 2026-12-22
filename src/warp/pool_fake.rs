//! The stand-in lanes of the tests of the WARP pool: each open, dial, check
//! and UDP socket does what the test sets, and the stand-ins count them.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::task::AtomicWaker;
use futures::FutureExt as _;
use pod_core::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, RecvMeta, Stage, Target};
use pod_warp::live::{Closable, Connect, LiveSettings};
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};
use tokio::time::Instant;

use super::{LaneStack, Pool, PoolSettings};

/// What a stand-in does for an open, a dial, a check or a UDP socket.
#[derive(Clone, Copy, Debug)]
pub(super) enum Act {
    Ok,
    Fail(Stage, Class),
    Hang,
    /// The session closes, and the operation fails at the stage `Warp`.
    Die,
}

/// The controls and the logs of the stand-in lanes of one test.
#[derive(Default)]
pub(super) struct Ctl {
    pub open: Mutex<HashMap<usize, Act>>,
    pub dial: Mutex<HashMap<usize, Act>>,
    pub check: Mutex<HashMap<usize, Act>>,
    pub udp: Mutex<HashMap<usize, Act>>,
    /// The check is off (`PODNET_WARP_NO_CHECK`).
    pub no_check: AtomicBool,
    pub checks: AtomicUsize,
    pub opening: AtomicUsize,
    pub most_opening: AtomicUsize,
    pub opens: Mutex<Vec<(usize, Instant)>>,
    pub dials: Mutex<Vec<(usize, Vec<SocketAddr>)>>,
    /// The lanes whose checks confirmed a stall of the data path.
    pub stalled: Mutex<Vec<usize>>,
    /// The lanes that the pool admitted, one entry for each session.
    pub admitted: Mutex<Vec<usize>>,
    /// The lanes whose own data path check passed or failed (counted), in
    /// order: `(lane, passed)`.
    pub checked: Mutex<Vec<(usize, bool)>>,
    /// The TCP probe of each session fails.
    pub probe_dead: AtomicBool,
    /// The names that a UDP flow asked of each lane, in order.
    pub names: Mutex<Vec<(usize, String)>>,
}

/// The one name that the resolver of a stand-in session knows, and its
/// address.
pub(super) const NAME: (&str, Ipv4Addr) = ("echo.test", Ipv4Addr::new(198, 51, 100, 7));

impl Ctl {
    pub fn act(map: &Mutex<HashMap<usize, Act>>, slot: usize) -> Act {
        *map.lock().unwrap().get(&slot).unwrap_or(&Act::Ok)
    }

    pub fn set(map: &Mutex<HashMap<usize, Act>>, slot: usize, act: Act) {
        map.lock().unwrap().insert(slot, act);
    }

    pub fn dialed(&self) -> Vec<(usize, Vec<SocketAddr>)> {
        self.dials.lock().unwrap().clone()
    }

    pub fn opens_of(&self, slot: usize) -> Vec<Instant> {
        let opens = self.opens.lock().unwrap();
        opens.iter().filter(|o| o.0 == slot).map(|o| o.1).collect()
    }
}

/// The datagrams that came to one stand-in session.
#[derive(Debug, Default)]
pub(super) struct Inbox {
    queue: Mutex<VecDeque<Vec<u8>>>,
    waker: AtomicWaker,
}

/// A stand-in session of one lane.
pub(super) struct Fake {
    pub slot: usize,
    ctl: Arc<Ctl>,
    closed: AtomicBool,
    flows: Arc<AtomicUsize>,
    pub inbox: Arc<Inbox>,
}

impl Fake {
    pub fn new(ctl: &Arc<Ctl>, slot: usize) -> Fake {
        Fake {
            slot,
            ctl: ctl.clone(),
            closed: AtomicBool::new(false),
            flows: Arc::new(AtomicUsize::new(0)),
            inbox: Arc::default(),
        }
    }

    /// A datagram comes to this session.
    pub fn reply(&self, data: &[u8]) {
        self.inbox.queue.lock().unwrap().push_back(data.to_vec());
        self.inbox.waker.wake();
    }

    fn fail_closed(&self) -> Failure {
        Failure::new(Stage::Warp, Class::Unavailable, "closed")
    }

    async fn connect(&self, addrs: &[SocketAddr], deadline: Instant) -> Result<Connected, Failure> {
        self.ctl
            .dials
            .lock()
            .unwrap()
            .push((self.slot, addrs.to_vec()));
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.fail_closed());
        }
        match Ctl::act(&self.ctl.dial, self.slot) {
            Act::Ok => {
                self.flows.fetch_add(1, Ordering::SeqCst);
                let (io, peer) = tokio::io::duplex(64);
                let count = self.flows.clone();
                Ok(Connected::new(Box::new(Flow {
                    io,
                    _peer: peer,
                    count,
                })))
            }
            Act::Fail(stage, class) => Err(Failure::new(stage, class, "the stand-in failed")),
            Act::Hang => {
                tokio::time::sleep_until(deadline).await;
                Err(Failure::new(Stage::Connect, Class::Timeout, "no answer"))
            }
            Act::Die => {
                self.close("the stand-in dies");
                Err(self.fail_closed())
            }
        }
    }
}

impl Closable for Fake {
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    fn close(&self, _why: &str) {
        self.closed.store(true, Ordering::SeqCst);
    }
    fn open_flows(&self) -> usize {
        self.flows.load(Ordering::SeqCst)
    }
    fn probe_tcp(&self, _: SocketAddr, _: Duration) -> pod_warp::live::ProbeFuture<'_> {
        let alive = !self.ctl.probe_dead.load(Ordering::SeqCst);
        Box::pin(async move { alive })
    }
}

impl Dial for Fake {
    fn label(&self) -> String {
        format!("lane {}", self.slot)
    }

    fn dial<'a>(
        &'a self,
        _: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.connect(&[], deadline))
    }

    fn dial_addrs<'a>(
        &'a self,
        _host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.connect(addrs, deadline))
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            match Ctl::act(&self.ctl.udp, self.slot) {
                Act::Hang => futures::future::pending().await,
                Act::Fail(stage, class) => Err(Failure::new(stage, class, "no UDP socket")),
                _ => Ok(Arc::new(FakeUdp(self.inbox.clone())) as Arc<dyn Datagrams>),
            }
        })
    }

    /// The resolver of the session knows [`NAME`] alone.
    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let addr = match target {
                Target::Addr(addr) => *addr,
                Target::Name { host, port } => {
                    let names = &self.ctl.names;
                    names.lock().unwrap().push((self.slot, host.clone()));
                    if host != NAME.0 {
                        let text = format!("{host}: no such name");
                        return Err(Failure::new(Stage::Dns, Class::NotFound, text));
                    }
                    SocketAddr::from((NAME.1, *port))
                }
            };
            Ok((self.datagrams().await?, vec![addr]))
        })
    }
}

impl LaneStack for Fake {
    fn check(&self) -> BoxFuture<'_, Result<Option<Duration>, Failure>> {
        Box::pin(async move {
            if self.ctl.no_check.load(Ordering::SeqCst) {
                return Ok(None);
            }
            self.ctl.checks.fetch_add(1, Ordering::SeqCst);
            match Ctl::act(&self.ctl.check, self.slot) {
                Act::Ok => {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                    Ok(Some(Duration::from_millis(2)))
                }
                Act::Fail(stage, class) => Err(Failure::new(stage, class, "no answer")),
                Act::Hang => futures::future::pending().await,
                Act::Die => Err(self.fail_closed()),
            }
        })
    }

    fn can_check(&self) -> bool {
        !self.ctl.no_check.load(Ordering::SeqCst)
    }

    fn admitted(&self) {
        self.ctl.admitted.lock().unwrap().push(self.slot);
    }

    fn check_passed(&self) {
        self.ctl.checked.lock().unwrap().push((self.slot, true));
    }

    fn check_missed(&self) {
        self.ctl.checked.lock().unwrap().push((self.slot, false));
    }

    fn data_path_failed(&self) {
        self.ctl.stalled.lock().unwrap().push(self.slot);
    }
}

/// A stream of a stand-in dial; the drop ends the flow.
pub(super) struct Flow {
    io: DuplexStream,
    /// The far end: it keeps the stream open.
    _peer: DuplexStream,
    count: Arc<AtomicUsize>,
}

impl Drop for Flow {
    fn drop(&mut self) {
        self.count.fetch_sub(1, Ordering::SeqCst);
    }
}

impl AsyncRead for Flow {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Flow {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// A UDP socket of a stand-in session. It never fails by itself: the loss
/// of its session is silent.
#[derive(Debug)]
pub(super) struct FakeUdp(Arc<Inbox>);

impl Datagrams for FakeUdp {
    fn poll_writable(&self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn try_send(&self, _: &pod_core::Transmit<'_>) -> io::Result<()> {
        Ok(())
    }
    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        _: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        self.0.waker.register(cx.waker());
        match self.0.queue.lock().unwrap().pop_front() {
            Some(data) => {
                let n = data.len().min(bufs[0].len());
                bufs[0][..n].copy_from_slice(&data[..n]);
                Poll::Ready(Ok(1))
            }
            None => Poll::Pending,
        }
    }
    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok("10.0.0.1:1000".parse().unwrap())
    }
}

/// Receive one datagram of `d`, or the failure of the association.
pub(super) async fn recv(d: &dyn Datagrams) -> io::Result<usize> {
    let mut buf = [0u8; 16];
    let mut bufs = [io::IoSliceMut::new(&mut buf)];
    let mut meta = [RecvMeta {
        addr: "0.0.0.0:0".parse().unwrap(),
        len: 0,
        stride: 0,
        dst_ip: None,
    }];
    futures::future::poll_fn(|cx| d.poll_recv(cx, &mut bufs, &mut meta)).await
}

/// One step of a receive: `None` while nothing came.
pub(super) fn recv_now(d: &dyn Datagrams) -> Option<io::Result<usize>> {
    recv(d).now_or_never()
}

/// The opener of the stand-in sessions of `slot`.
pub(super) fn opener(ctl: &Arc<Ctl>, slot: usize) -> Connect<Fake> {
    let ctl = ctl.clone();
    Box::new(move || {
        let ctl = ctl.clone();
        Box::pin(async move {
            ctl.opens.lock().unwrap().push((slot, Instant::now()));
            let now = ctl.opening.fetch_add(1, Ordering::SeqCst) + 1;
            ctl.most_opening.fetch_max(now, Ordering::SeqCst);
            let _done = OpenGuard(ctl.clone());
            match Ctl::act(&ctl.open, slot) {
                Act::Ok => Ok(Fake::new(&ctl, slot)),
                Act::Fail(stage, class) => Err(Failure::new(stage, class, "the open failed")),
                Act::Hang => futures::future::pending().await,
                Act::Die => Err(Failure::new(
                    Stage::Warp,
                    Class::Unavailable,
                    "the open died",
                )),
            }
        })
    })
}

/// The end of one open, also on a cancel.
struct OpenGuard(Arc<Ctl>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.opening.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn settings(lanes: usize) -> PoolSettings<Fake> {
    let live = LiveSettings {
        base: Duration::from_millis(50),
        probe: None,
        ..LiveSettings::default()
    };
    PoolSettings::new(lanes, live)
}

pub(super) fn pool_with(ctl: &Arc<Ctl>, settings: PoolSettings<Fake>) -> Pool<Fake> {
    let factory = ctl.clone();
    Pool::start(Fake::new(ctl, 0), settings, move |slot| {
        opener(&factory, slot)
    })
}

/// Wait in paused time until `done` holds.
pub(super) async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..2_000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no {what} in 100 s");
}

pub(super) fn gen_of(pool: &Pool<Fake>, slot: usize) -> u64 {
    pool.inner.slots[slot].record().gen
}

pub(super) fn stack_of(pool: &Pool<Fake>, slot: usize) -> Arc<Fake> {
    pool.inner.slots[slot].record().stack.clone().unwrap()
}

pub(super) fn pending(pool: &Pool<Fake>) -> Vec<usize> {
    let slots = pool.inner.slots.iter();
    slots.map(|s| s.pending.load(Ordering::SeqCst)).collect()
}

pub(super) fn target() -> Target {
    Target::Addr("192.0.2.7:80".parse().unwrap())
}

pub(super) fn soon(secs: u64) -> Instant {
    Instant::now() + Duration::from_secs(secs)
}
