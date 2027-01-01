//! The pool of WARP lanes: parallel MASQUE sessions of one WARP device.
//!
//! Each lane is a slot. A slot has a [`Live`], the one owner of the
//! reconnect of that slot, and a record of `(generation, state)`. Each new
//! session of a slot is a new generation. A result of an older generation
//! has no effect.
//!
//! - Each new session, the first included, must pass the check of its exit
//!   (WARP `on` or `plus`) before the pool admits it.
//! - A new TCP connection selects one `Ready` lane by the key `(pending
//!   dials + open flows, probe RTT bucket of 10 ms, rotation)`. The
//!   selection reserves one pending dial on the lane. A guard releases it
//!   at the end of the dial, also on cancellation. A lane with no RTT
//!   sample is neutral.
//! - A failure of the session (stage `Warp`) makes the lane `Suspect` and
//!   starts a check of that lane. A time-out only starts a check. A refusal
//!   of an origin has no effect on the lane.
//! - The check of a lane runs on the stack of that lane, not through the
//!   pool. A failed check counts only when a sibling passes its check, or
//!   when the lane is `Suspect`. Two failed checks make the lane `Draining`:
//!   no new flows, and its open flows have [`DRAIN_MAX`] to end. Then the
//!   session closes, and the `Live` of the slot opens a new generation.
//! - The pools of one device open at most one extra session at a time
//!   (warm-up and repair of the lanes 1..N). Each try has 10 s, and a
//!   backoff of 1 s to 30 s with jitter follows a failure. A failure of an
//!   extra lane has no effect on lane 0.
//! - A dial tries one other verified lane once, for a failure before the
//!   payload, in the original deadline.
//! - A UDP association stays on its `(lane, generation)`. The loss of that
//!   lane makes the association fail.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use pod_core::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target};
use pod_warp::live::{Closable, Connect, Live, LiveSettings, ProbeFuture, WAIT_FOR_NEW};
use pod_warp::proxy::Tunnel;
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::ip::WarpStack;

#[path = "pool_life.rs"]
mod life;
#[path = "pool_setup.rs"]
mod setup;

use life::{supervise, warm, wrap, Assoc, Opening};
pub use setup::{
    exit_check, exit_check_on, exit_check_value, lanes_for, parse_lanes, resolve_lanes,
    trace_check, OneLane, PoolSettings, Verify, DEFAULT_LANES, EXIT_CHECK_VARIABLE, EXIT_LIMIT,
    LANES_VARIABLE, MAX_LANES,
};

/// The time limit of one open of an extra lane, and of one lane check.
pub const ATTEMPT: Duration = Duration::from_secs(10);
/// The most time that a `Draining` lane keeps its open flows.
pub const DRAIN_MAX: Duration = Duration::from_secs(30);
/// The tries of the first session of lane 0 at the start of a pool.
pub const START_TRIES: u32 = 3;
const BACKOFF_MIN: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// How often the supervisor looks at the sessions of the lanes.
const SWEEP: Duration = Duration::from_millis(500);
/// How often a `Ready` lane gets a check (also the only lane of a pool).
const CHECK_EVERY: Duration = Duration::from_secs(30);
/// The least time between the starts of two checks of one lane.
const CHECK_GAP: Duration = Duration::from_secs(5);
/// Bucket width for RTT comparison in microseconds (10 ms).
const RTT_BUCKET_US: u64 = 10_000;
/// The most time that the first try keeps free for the retry.
const RESERVE_MAX: Duration = Duration::from_secs(5);
/// The longest wait between two looks for a lane while no lane is ready.
const WAIT_STEP: Duration = Duration::from_millis(100);
/// Failed checks that make a lane `Draining`.
const CONDEMN_AFTER: u32 = 2;
const CLOSED: &str = "the WARP pool is closed";

/// The state of the current generation of a lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneState {
    /// No session is verified yet.
    Starting,
    /// The session is verified and takes new flows.
    Ready,
    /// The session failed or its check failed: no new flows.
    Suspect,
    /// The session is condemned: no new flows; it closes when its flows
    /// end, or after [`DRAIN_MAX`].
    Draining,
    /// The session is closed. The `Live` of the slot opens the next one.
    Closed,
}

/// The session of one lane, as the pool uses it.
pub trait LaneStack: Closable + Dial {
    /// Check the data path of this session only. `Ok(None)`: no check ran;
    /// this is no evidence.
    fn check(&self) -> BoxFuture<'_, Result<Option<Duration>, Failure>>;

    /// False when [`LaneStack::check`] can give no evidence (the check is
    /// off). The pool then marks no lane `Suspect` from a failure.
    fn can_check(&self) -> bool {
        true
    }

    /// The pool admitted this session as a lane (the check of its exit
    /// passed, the lane is `Ready`): it keeps the sample of its data path
    /// (T-869), which only the pool can take back.
    fn admitted(&self) {}

    /// A check of the data path of this session passed (T-869).
    fn check_passed(&self) {}

    /// A check of the data path of this session failed, and the pool counts
    /// it (T-869).
    fn check_missed(&self) {}

    /// The checks of this session confirmed a stall of its data path: it
    /// takes back the sample of its data path (T-869).
    fn data_path_failed(&self) {}
}

/// The function that gives the opener of the sessions of each lane.
pub type Factory<T> = Arc<dyn Fn(usize) -> Connect<T> + Send + Sync>;

/// The session of a lane in its [`Live`]: the pool keeps a handle on it.
struct Shared<T>(Arc<T>);

impl<T: LaneStack> Closable for Shared<T> {
    fn is_closed(&self) -> bool {
        self.0.is_closed()
    }
    fn reason(&self) -> Option<String> {
        self.0.reason()
    }
    fn close(&self, why: &str) {
        self.0.close(why)
    }
    fn renew_due(&self) -> bool {
        self.0.renew_due()
    }
    fn open_flows(&self) -> usize {
        self.0.open_flows()
    }
    fn cut_flows(&self) -> usize {
        self.0.cut_flows()
    }
    fn probe_tcp(&self, target: SocketAddr, limit: Duration) -> ProbeFuture<'_> {
        self.0.probe_tcp(target, limit)
    }
    fn data_path_dead(&self) {
        self.0.data_path_failed()
    }
}

/// The last failure to open a session of a slot.
#[derive(Clone)]
struct LastError {
    class: Class,
    text: String,
    /// The slot had a session before: a repair, not a warm-up.
    repair: bool,
}

struct Record<T> {
    gen: u64,
    state: LaneState,
    stack: Option<Arc<T>>,
    /// Older generations that still carry their flows (a renewal).
    old: Vec<(u64, Arc<T>)>,
    rtt_us: Option<u64>,
    /// The start of the last check, with any result.
    checked: Option<Instant>,
    checking: bool,
    misses: u32,
    drain_until: Option<Instant>,
    failures: u32,
    not_before: Option<Instant>,
    error: Option<LastError>,
}

impl<T> Default for Record<T> {
    fn default() -> Self {
        Record {
            gen: 0,
            state: LaneState::Starting,
            stack: None,
            old: Vec::new(),
            rtt_us: None,
            checked: None,
            checking: false,
            misses: 0,
            drain_until: None,
            failures: 0,
            not_before: None,
            error: None,
        }
    }
}

/// The handle of one lane for one operation.
struct LaneRef<T> {
    slot: usize,
    gen: u64,
    stack: Arc<T>,
}

impl<T> Clone for LaneRef<T> {
    fn clone(&self) -> Self {
        LaneRef {
            slot: self.slot,
            gen: self.gen,
            stack: self.stack.clone(),
        }
    }
}

struct Slot<T: LaneStack> {
    live: Mutex<Option<Arc<Live<Shared<T>>>>>,
    record: Mutex<Record<T>>,
    pending: AtomicUsize,
    gens: AtomicU64,
    assocs: Mutex<Vec<(u64, Weak<Assoc>)>>,
}

impl<T: LaneStack> Slot<T> {
    fn record(&self) -> MutexGuard<'_, Record<T>> {
        lock(&self.record)
    }

    /// Make the UDP associations of generation `gen` (each with `None`) fail.
    fn invalidate(&self, gen: Option<u64>) {
        lock(&self.assocs).retain(|(g, weak)| {
            if gen.is_none_or(|x| x == *g) {
                if let Some(assoc) = weak.upgrade() {
                    assoc.lose();
                }
                return false;
            }
            weak.strong_count() > 0
        });
    }
}

struct Inner<T: LaneStack> {
    slots: Vec<Slot<T>>,
    select: Mutex<()>,
    rr: AtomicUsize,
    closed: AtomicBool,
    cancel: CancellationToken,
    handshake: Arc<Semaphore>,
    opening: Arc<Opening>,
    changed: Notify,
    tasks: Mutex<JoinSet<()>>,
    live: LiveSettings,
    verify: Option<Verify<T>>,
}

impl<T: LaneStack> Drop for Inner<T> {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        self.cancel.cancel();
    }
}

/// Pool of parallel sessions of one device identity.
///
/// Lane 0 is open before [`Pool::open`] returns; lanes `1..N` open in the
/// background, one at a time, and join the pool when verified.
pub struct Pool<T: LaneStack> {
    inner: Arc<Inner<T>>,
}

impl<T: LaneStack> Clone for Pool<T> {
    fn clone(&self) -> Self {
        Pool {
            inner: self.inner.clone(),
        }
    }
}

/// A handle on a [`Pool`] that does not keep it open.
pub struct WeakPool<T: LaneStack>(Weak<Inner<T>>);

impl<T: LaneStack> Clone for WeakPool<T> {
    fn clone(&self) -> Self {
        WeakPool(self.0.clone())
    }
}

impl<T: LaneStack> WeakPool<T> {
    /// The pool, while one handle keeps it.
    pub fn upgrade(&self) -> Option<Pool<T>> {
        self.0.upgrade().map(|inner| Pool { inner })
    }
}

/// The session of a [`WeakPool`], while the pool is there.
impl<T: LaneStack> Tunnel for WeakPool<T> {
    fn session(&self) -> BoxFuture<'_, Result<Arc<dyn Dial>, Failure>> {
        Box::pin(async move {
            match self.upgrade() {
                Some(pool) => pool.session().await,
                None => Err(closed_failure()),
            }
        })
    }
}

/// The pool of WARP MASQUE sessions.
pub type WarpPool = Pool<WarpStack>;

struct Pick<'a, T> {
    lane: LaneRef<T>,
    others: usize,
    _held: Held<'a>,
}

/// One reserved pending dial on a lane; the drop releases it.
struct Held<'a>(&'a AtomicUsize);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// One step of a wait for a lane.
enum Step<R> {
    Done(R),
    Fail(Failure),
    Wait,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn closed_failure() -> Failure {
    Failure::new(Stage::Warp, Class::Unavailable, CLOSED)
}

fn backoff(failures: u32) -> Duration {
    pod_core::backoff::backoff(failures).clamp(BACKOFF_MIN, BACKOFF_MAX)
}

/// A failure that a new try of the same open does not repair.
fn permanent(f: &Failure) -> bool {
    matches!(
        f.class,
        Class::Refused
            | Class::Revoked
            | Class::Config
            | Class::Usage
            | Class::Unsupported
            | Class::Policy
            | Class::Permission
    )
}

/// A failure that the caller gets before a transient one.
fn definite(f: &Failure) -> bool {
    matches!(f.class, Class::Refused | Class::Revoked | Class::Policy)
}

impl<T: LaneStack> Pool<T> {
    /// Open a pool with `first` as lane 0. With a check of the exit, `first`
    /// must pass it; else it is closed, and a new session of lane 0 tries
    /// again after a backoff, [`START_TRIES`] tries in all. The last failure
    /// is the error.
    pub async fn open<F>(
        first: T,
        settings: PoolSettings<T>,
        make_connect: F,
    ) -> Result<Self, Failure>
    where
        F: Fn(usize) -> Connect<T> + Send + Sync + 'static,
    {
        let Some(verify) = settings.verify.clone() else {
            return Ok(Self::start(first, settings, make_connect));
        };
        let mut candidate = Ok(first);
        for tried in 1..=START_TRIES {
            let failure = match candidate {
                Ok(stack) => {
                    let stack = Arc::new(stack);
                    match verify(stack.clone()).await {
                        Ok(()) => return Ok(Self::begin(stack, settings, make_connect)),
                        Err(f) => {
                            stack.close("the first WARP session failed its exit check");
                            f
                        }
                    }
                }
                Err(f) => f,
            };
            if tried == START_TRIES || permanent(&failure) {
                return Err(failure);
            }
            tracing::warn!(tried, error = %failure.chain(), "the first WARP session is not admitted; a new one follows");
            tokio::time::sleep(backoff(tried)).await;
            candidate = make_connect(0)().await;
        }
        unreachable!("the loop returns on its last try")
    }

    /// Start a pool with `first` as lane 0, with no check of `first`.
    /// `make_connect(lane)` gives the opener of the sessions of each lane.
    pub fn start<F>(first: T, settings: PoolSettings<T>, make_connect: F) -> Self
    where
        F: Fn(usize) -> Connect<T> + Send + Sync + 'static,
    {
        Self::begin(Arc::new(first), settings, make_connect)
    }

    fn begin<F>(first: Arc<T>, settings: PoolSettings<T>, make_connect: F) -> Self
    where
        F: Fn(usize) -> Connect<T> + Send + Sync + 'static,
    {
        let count = settings.lanes.clamp(1, MAX_LANES);
        let slots = (0..count)
            .map(|_| Slot {
                live: Mutex::new(None),
                record: Mutex::new(Record::default()),
                pending: AtomicUsize::new(0),
                gens: AtomicU64::new(0),
                assocs: Mutex::new(Vec::new()),
            })
            .collect();
        let inner = Arc::new(Inner {
            slots,
            select: Mutex::new(()),
            rr: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            cancel: CancellationToken::new(),
            handshake: setup::handshake_for(settings.device.as_deref()),
            opening: Arc::default(),
            changed: Notify::new(),
            tasks: Mutex::new(JoinSet::new()),
            live: settings.live,
            verify: settings.verify,
        });
        let factory: Factory<T> = Arc::new(make_connect);
        inner.opened(0, &Ok(first.clone()));
        let weak = Arc::downgrade(&inner);
        let live = Live::start(
            Shared(first),
            wrap(weak.clone(), 0, factory(0)),
            &inner.live,
        );
        if settings.publish_instance {
            super::live::instance::publish_own(&live);
        }
        *lock(&inner.slots[0].live) = Some(live);
        inner.spawn(supervise(weak.clone()));
        if count > 1 {
            inner.spawn(warm(weak, factory));
        }
        Pool { inner }
    }

    /// A handle that does not keep the pool open.
    pub fn downgrade(&self) -> WeakPool<T> {
        WeakPool(Arc::downgrade(&self.inner))
    }

    /// Configured lane count.
    pub fn target_lanes(&self) -> usize {
        self.inner.slots.len()
    }

    /// The state of the current generation of each lane.
    pub fn states(&self) -> Vec<LaneState> {
        let lanes = self.inner.slots.iter();
        lanes.map(|s| s.record().state).collect()
    }

    /// Number of lanes that are `Ready` with an open session.
    pub fn ready_lanes(&self) -> usize {
        let slots = self.inner.slots.iter();
        slots.filter(|s| usable(&s.record())).count()
    }

    /// Total session reconnects across all lanes.
    pub fn reconnects(&self) -> u64 {
        let slots = self.inner.slots.iter();
        let lives = slots.filter_map(|s| lock(&s.live).clone());
        lives.map(|live| u64::from(live.reconnects())).sum()
    }

    /// True after [`Pool::close`].
    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }

    /// Close all lanes, stop the warm-up, the checks and the reconnects,
    /// and wait for their tasks and for each open in progress. Each later
    /// dial fails.
    pub async fn close(&self, why: &str) {
        let inner = &self.inner;
        inner.closed.store(true, Ordering::SeqCst);
        inner.cancel.cancel();
        for slot in &inner.slots {
            let live = lock(&slot.live).take();
            let stacks: Vec<Arc<T>> = {
                let mut rec = slot.record();
                rec.state = LaneState::Closed;
                let old = std::mem::take(&mut rec.old).into_iter().map(|(_, s)| s);
                rec.stack.take().into_iter().chain(old).collect()
            };
            for stack in stacks {
                stack.close(why);
            }
            slot.invalidate(None);
            drop(live);
        }
        let mut tasks = std::mem::take(&mut *lock(&inner.tasks));
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
        inner.opening.idle().await;
        inner.changed.notify_waiters();
    }

    /// Select a lane and reserve one pending dial on it. `exclude`: the
    /// lane of the failed first try. `udp`: the key of an association.
    fn pick(&self, exclude: Option<(usize, u64)>, udp: bool) -> Option<Pick<'_, T>> {
        let _select = lock(&self.inner.select);
        let n = self.inner.slots.len();
        let start = self.inner.rr.fetch_add(1, Ordering::Relaxed) % n;
        let mut found = Vec::with_capacity(n);
        for step in 0..n {
            let idx = if udp { step } else { (start + step) % n };
            let slot = &self.inner.slots[idx];
            let rec = slot.record();
            if !usable(&rec) || exclude == Some((idx, rec.gen)) {
                continue;
            }
            let Some(stack) = rec.stack.clone() else {
                continue;
            };
            let load = match udp {
                true => 0,
                false => slot.pending.load(Ordering::Acquire) + stack.open_flows(),
            };
            let bucket = rec.rtt_us.map(|rtt| rtt / RTT_BUCKET_US);
            let gen = rec.gen;
            found.push((
                load,
                bucket,
                step,
                LaneRef {
                    slot: idx,
                    gen,
                    stack,
                },
            ));
        }
        let neutral = found.iter().filter_map(|f| f.1).min().unwrap_or(0);
        let best = found
            .iter()
            .min_by_key(|(load, bucket, step, _)| (*load, bucket.unwrap_or(neutral), *step))?;
        let lane = best.3.clone();
        let pending = &self.inner.slots[lane.slot].pending;
        pending.fetch_add(1, Ordering::AcqRel);
        Some(Pick {
            lane,
            others: found.len() - 1,
            _held: Held(pending),
        })
    }

    /// Repeat `step` until it ends, on each change of a lane and at least
    /// each [`WAIT_STEP`]. At `deadline`, `step` gets `true` and must end.
    async fn wait<R>(
        &self,
        deadline: Instant,
        mut step: impl FnMut(bool) -> Step<R>,
    ) -> Result<R, Failure> {
        loop {
            if self.inner.is_closed() {
                return Err(closed_failure());
            }
            let notified = self.inner.changed.notified();
            let now = Instant::now();
            match step(now >= deadline) {
                Step::Done(done) => return Ok(done),
                Step::Fail(failure) => return Err(failure),
                Step::Wait if now >= deadline => return Err(self.inner.no_lane()),
                Step::Wait => {}
            }
            tokio::select! {
                _ = notified => {}
                _ = tokio::time::sleep_until(deadline.min(now + WAIT_STEP)) => {}
                _ = self.inner.cancel.cancelled() => {}
            }
        }
    }

    /// [`Pool::pick`], and while no lane is ready, wait for one until
    /// `deadline`. A refused or revoked repair of lane 0 ends the wait.
    async fn acquire(&self, udp: bool, deadline: Instant) -> Result<Pick<'_, T>, Failure> {
        self.wait(deadline, |last| match self.pick(None, udp) {
            Some(pick) => Step::Done(pick),
            None if last || self.inner.has_auth_failure() => Step::Fail(self.inner.no_lane()),
            None => Step::Wait,
        })
        .await
    }

    /// A lane for the retry after the failure `first` on `failed`: another
    /// lane, or a new generation of the same slot. It waits only while a
    /// new generation can come (the failed session is closed or condemned).
    /// `Err(None)`: no lane; the caller keeps `first`.
    async fn acquire_retry(
        &self,
        failed: &LaneRef<T>,
        udp: bool,
        deadline: Instant,
    ) -> Result<Pick<'_, T>, Option<Failure>> {
        let exclude = Some((failed.slot, failed.gen));
        let mut auth = None;
        let found = self
            .wait(deadline, |last| {
                if let Some(pick) = self.pick(exclude, udp) {
                    return Step::Done(pick);
                }
                if self.inner.has_auth_failure() {
                    auth = Some(self.inner.no_lane());
                    return Step::Fail(closed_failure());
                }
                let rec = self.inner.slots[failed.slot].record();
                let lost = matches!(rec.state, LaneState::Draining | LaneState::Closed);
                let coming = rec.gen != failed.gen || failed.stack.is_closed() || lost;
                if last || !coming {
                    return Step::Fail(closed_failure());
                }
                Step::Wait
            })
            .await;
        found.map_err(|_| auth)
    }

    /// Run `op` on a selected lane. A failure of the transport before the
    /// payload tries one other lane, in the original `deadline`.
    async fn run<'a, R>(
        &'a self,
        udp: bool,
        deadline: Instant,
        op: impl Fn(LaneRef<T>, Instant) -> BoxFuture<'a, Result<R, Failure>>,
    ) -> Result<R, Failure> {
        let first = self.acquire(udp, deadline).await?;
        let lane = first.lane.clone();
        let left = deadline.saturating_duration_since(Instant::now());
        let reserve = match first.others {
            0 => Duration::ZERO,
            _ => (left / 3).min(RESERVE_MAX),
        };
        let err = match op(lane.clone(), deadline - reserve).await {
            Ok(done) => return Ok(done),
            Err(err) => err,
        };
        drop(first);
        let retry = self.inner.after_failure(&lane, &err);
        if !retry || self.inner.is_closed() || Instant::now() >= deadline {
            return Err(err);
        }
        let second = match self.acquire_retry(&lane, udp, deadline).await {
            Ok(second) => second,
            Err(Some(auth)) => return Err(auth),
            Err(None) => return Err(err),
        };
        let alt = second.lane.clone();
        match op(alt.clone(), deadline).await {
            Ok(done) => Ok(done),
            Err(again) => {
                drop(second);
                self.inner.after_failure(&alt, &again);
                Err(if definite(&again) { again } else { err })
            }
        }
    }
}

/// True for a `Ready` lane with an open session.
fn usable<T: LaneStack>(rec: &Record<T>) -> bool {
    let open = rec.stack.as_ref().is_some_and(|s| !s.is_closed());
    rec.state == LaneState::Ready && open
}

impl<T: LaneStack> Dial for Pool<T> {
    fn label(&self) -> String {
        "WARP".into()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.run(false, deadline, move |lane, until| {
            Box::pin(async move { named::dial(&*lane.stack, target, until).await })
        }))
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.run(false, deadline, move |lane, until| {
            Box::pin(async move { lane.stack.dial_addrs(host, addrs, until).await })
        }))
    }

    fn names_inside(&self) -> bool {
        true
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Ok(self.open_udp(None).await?.0) })
    }

    /// A flow to a name: the lane resolves it in its tunnel, with its cache.
    fn datagrams_to<'a>(&'a self, target: &'a Target) -> BoxFuture<'a, Result<Opened, Failure>> {
        Box::pin(self.open_udp(Some(target)))
    }
}

/// A UDP socket, and the addresses of its target (none with no target).
type Opened = (Arc<dyn Datagrams>, Vec<SocketAddr>);

impl<T: LaneStack> Pool<T> {
    /// The UDP socket of a lane, and the addresses of `target` that the
    /// lane resolved.
    async fn open_udp(&self, target: Option<&Target>) -> Result<Opened, Failure> {
        let deadline = Instant::now() + WAIT_FOR_NEW;
        let (lane, (datagrams, addrs)) = self
            .run(true, deadline, move |lane, until| {
                Box::pin(async move {
                    let open = async {
                        match target {
                            Some(target) => lane.stack.datagrams_to(target).await,
                            None => Ok((lane.stack.datagrams().await?, Vec::new())),
                        }
                    };
                    let opened = tokio::time::timeout_at(until, open).await.map_err(|_| {
                        let text = "the WARP session gave no UDP socket in the time";
                        Failure::new(Stage::Warp, Class::Timeout, text)
                    })??;
                    Ok((lane, opened))
                })
            })
            .await?;
        Ok((self.inner.bind(&lane, datagrams), addrs))
    }
}

impl<T: LaneStack> Tunnel for Pool<T> {
    /// The pool, when a lane is ready in [`WAIT_FOR_NEW`]. The wait selects
    /// no lane: each dial of the pool selects its own.
    fn session(&self) -> BoxFuture<'_, Result<Arc<dyn Dial>, Failure>> {
        Box::pin(async move {
            let inner = &self.inner;
            let deadline = Instant::now() + WAIT_FOR_NEW;
            self.wait(deadline, |last| {
                if inner.slots.iter().any(|s| usable(&s.record())) {
                    Step::Done(())
                } else if last || inner.has_auth_failure() {
                    Step::Fail(inner.no_lane())
                } else {
                    Step::Wait
                }
            })
            .await?;
            Ok(Arc::new(self.clone()) as Arc<dyn Dial>)
        })
    }
}

#[path = "pool_named.rs"]
mod named;
#[cfg(test)]
#[path = "pool_admit_tests.rs"]
mod pool_admit_tests;
#[cfg(test)]
#[path = "pool_fake.rs"]
mod pool_fake;
#[cfg(test)]
#[path = "pool_tests.rs"]
mod pool_tests;
