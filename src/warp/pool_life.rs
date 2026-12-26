//! The life of the lanes of a [`super::Pool`]: the open of each session
//! (the backoff, the one handshake permit and the time limit of the extra
//! lanes, the check of the exit), the warm-up, the supervisor, the checks
//! of each lane, and the UDP associations on one `(lane, generation)`.

use std::io::{self, IoSliceMut};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::task::AtomicWaker;
use pod_core::{Class, Datagrams, Failure, RecvMeta, Stage, Transmit};
use pod_warp::live::{Connect, Live};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::network::Session;

use super::{
    backoff, closed_failure, lock, permanent, Factory, Inner, LaneRef, LaneStack, LaneState,
    LastError, Record, Shared, ATTEMPT, CHECK_EVERY, CHECK_GAP, CLOSED, CONDEMN_AFTER, DRAIN_MAX,
    SWEEP,
};

/// The opens of sessions in progress of one pool.
#[derive(Default)]
pub(super) struct Opening {
    count: AtomicUsize,
    idle: Notify,
}

impl Opening {
    /// The opens in progress.
    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    /// Wait until no open is in progress.
    pub(super) async fn idle(&self) {
        loop {
            let idle = self.idle.notified();
            if self.count.load(Ordering::SeqCst) == 0 {
                return;
            }
            idle.await;
        }
    }
}

/// One open in progress; the drop ends it.
struct InProgress(Arc<Opening>);

impl InProgress {
    fn new(opening: &Arc<Opening>) -> Self {
        opening.count.fetch_add(1, Ordering::SeqCst);
        InProgress(opening.clone())
    }
}

impl Drop for InProgress {
    fn drop(&mut self) {
        if self.0.count.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.idle.notify_waiters();
        }
    }
}

async fn within<R>(
    deadline: Option<Instant>,
    what: &str,
    fut: impl std::future::Future<Output = Result<R, Failure>>,
) -> Result<R, Failure> {
    let Some(deadline) = deadline else {
        return fut.await;
    };
    match tokio::time::timeout_at(deadline, fut).await {
        Ok(result) => result,
        Err(_) => Err(Failure::new(
            Stage::Warp,
            Class::Timeout,
            format!("{what}: no answer in {} s", ATTEMPT.as_secs()),
        )),
    }
}

async fn check_of<T: LaneStack>(stack: &T) -> Result<Option<Duration>, Failure> {
    within(
        Some(Instant::now() + ATTEMPT),
        "the lane check",
        stack.check(),
    )
    .await
}

/// Close the stack at the drop unless the open of the lane takes it.
struct Armed<T: LaneStack>(Option<Arc<T>>);

impl<T: LaneStack> Drop for Armed<T> {
    fn drop(&mut self) {
        if let Some(stack) = self.0.take() {
            stack.close("the open of the WARP lane stopped");
        }
    }
}

/// Open one session for `slot`: the backoff and the one handshake permit
/// of the extra lanes, the time limit, the check of the exit. The result
/// goes into the record of the slot.
async fn open<T: LaneStack>(
    weak: &Weak<Inner<T>>,
    slot: usize,
    connect: &Connect<T>,
) -> Result<Arc<T>, Failure> {
    let (cancel, handshake, verify, not_before, _progress) = {
        let inner = weak.upgrade().ok_or_else(closed_failure)?;
        if inner.is_closed() {
            return Err(closed_failure());
        }
        let not_before = inner.slots[slot].record().not_before;
        (
            inner.cancel.clone(),
            inner.handshake.clone(),
            inner.verify.clone(),
            not_before,
            InProgress::new(&inner.opening),
        )
    };
    let attempt = async {
        let _permit = if slot > 0 {
            if let Some(at) = not_before {
                tokio::time::sleep_until(at).await;
            }
            let permit = handshake.acquire_owned().await;
            Some(permit.map_err(|_| closed_failure())?)
        } else {
            None
        };
        let deadline = (slot > 0).then(|| Instant::now() + ATTEMPT);
        let what = format!("WARP lane {slot}");
        let stack = Arc::new(within(deadline, &what, connect()).await?);
        let mut armed = Armed(Some(stack.clone()));
        if let Some(verify) = &verify {
            let limit = deadline.unwrap_or_else(|| Instant::now() + ATTEMPT);
            within(Some(limit), &what, verify(stack.clone())).await?;
        }
        armed.0 = None;
        Ok(stack)
    };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(closed_failure()),
        result = attempt => result,
    };
    let Some(inner) = weak.upgrade() else {
        if let Ok(stack) = &result {
            stack.close(CLOSED);
        }
        return Err(closed_failure());
    };
    if !inner.opened(slot, &result) {
        if let Ok(stack) = &result {
            stack.close(CLOSED);
        }
        return Err(closed_failure());
    }
    match &result {
        Ok(_) => tracing::info!(lane = slot, "WARP pool lane is ready"),
        Err(f) => tracing::debug!(lane = slot, error = %f.chain(), "WARP pool lane open failed"),
    }
    result
}

/// The opener of `slot` for its [`Live`]: each session goes through [`open`].
pub(super) fn wrap<T: LaneStack>(
    weak: Weak<Inner<T>>,
    slot: usize,
    connect: Connect<T>,
) -> Connect<Shared<T>> {
    let connect = Arc::new(connect);
    Box::new(move || {
        let (weak, connect) = (weak.clone(), connect.clone());
        Box::pin(async move { open(&weak, slot, &connect).await.map(Shared) })
    })
}

/// Open the lanes `1..N`, one after the other.
pub(super) async fn warm<T: LaneStack>(weak: Weak<Inner<T>>, factory: Factory<T>) {
    let Some(count) = weak.upgrade().map(|inner| inner.slots.len()) else {
        return;
    };
    for slot in 1..count {
        let connect = factory(slot);
        let stack = loop {
            match open(&weak, slot, &connect).await {
                Ok(stack) => break stack,
                Err(f) if permanent(&f) => {
                    tracing::warn!(lane = slot, error = %f.chain(), "WARP pool stops the warm-up of its extra lanes");
                    return;
                }
                Err(_) if weak.upgrade().is_none_or(|inner| inner.is_closed()) => return,
                Err(_) => {}
            }
        };
        let Some(inner) = weak.upgrade() else {
            stack.close(CLOSED);
            return;
        };
        let live = Live::start(
            Shared(stack.clone()),
            wrap(weak.clone(), slot, connect),
            &inner.live,
        );
        let mut held = lock(&inner.slots[slot].live);
        if inner.is_closed() {
            stack.close(CLOSED);
            return;
        }
        *held = Some(live);
    }
}

/// Look at the sessions of the lanes until the pool closes.
pub(super) async fn supervise<T: LaneStack>(weak: Weak<Inner<T>>) {
    loop {
        tokio::time::sleep(SWEEP).await;
        let Some(inner) = weak.upgrade() else { return };
        if inner.is_closed() {
            return;
        }
        inner.sweep();
    }
}

impl<T: LaneStack> super::Pool<T> {
    /// The sessions as one state: open while a lane has an open session that
    /// no check condemned (`Ready`, and `Suspect`, which a check looks at
    /// now); failed when no lane has one and a new session failed.
    pub fn session_state(&self) -> Session {
        let mut state = Session::Reopening;
        for slot in &self.inner.slots {
            let rec = slot.record();
            let takes = matches!(rec.state, LaneState::Ready | LaneState::Suspect);
            if takes && rec.stack.as_ref().is_some_and(|s| !s.is_closed()) {
                return Session::Open;
            }
            // A new session resets the count.
            if rec.failures > 0 {
                state = Session::Failed;
            }
        }
        match self.is_closed() {
            true => Session::Failed,
            false => state,
        }
    }
}

impl<T: LaneStack> Inner<T> {
    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub(super) fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        let mut tasks = lock(&self.tasks);
        while tasks.try_join_next().is_some() {}
        if !self.is_closed() {
            tasks.spawn(task);
        }
    }

    /// Keep the result of an open of `slot`. False: the pool is closed.
    pub(super) fn opened(&self, slot: usize, result: &Result<Arc<T>, Failure>) -> bool {
        let s = &self.slots[slot];
        let repair = lock(&s.live).is_some();
        let mut lost = None;
        {
            let mut rec = s.record();
            if self.is_closed() {
                return false;
            }
            match result {
                Ok(stack) => {
                    let gen = s.gens.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut old = std::mem::take(&mut rec.old);
                    match rec.stack.take() {
                        Some(prev) if !prev.is_closed() => old.push((rec.gen, prev)),
                        Some(_) => lost = Some(rec.gen),
                        None => {}
                    }
                    *rec = Record {
                        gen,
                        state: LaneState::Ready,
                        stack: Some(stack.clone()),
                        old,
                        ..Record::default()
                    };
                }
                Err(f) => {
                    rec.failures = rec.failures.saturating_add(1);
                    rec.not_before = Some(Instant::now() + backoff(rec.failures));
                    rec.error = Some(LastError {
                        class: f.class,
                        text: f.chain(),
                        repair,
                    });
                }
            }
        }
        if lost.is_some() {
            s.invalidate(lost);
        }
        // A lane that the pool admitted keeps the sample of its data path
        // (T-869): the pool takes it back when the lane is condemned, and
        // the `Live` of the lane when its probe finds the path dead.
        if let Ok(stack) = result {
            stack.admitted();
        }
        self.changed.notify_waiters();
        true
    }

    /// Mark closed sessions, make their UDP associations fail, and start
    /// the checks that are due.
    pub(super) fn sweep(self: &Arc<Self>) {
        let mut changed = false;
        for (idx, slot) in self.slots.iter().enumerate() {
            let mut lost = Vec::new();
            let mut due = None;
            let mut drained = None;
            {
                let mut rec = slot.record();
                if rec.state == LaneState::Draining {
                    let flows = rec.stack.as_ref().map_or(0, |s| s.open_flows());
                    let late = rec.drain_until.is_some_and(|t| Instant::now() >= t);
                    if flows == 0 || late {
                        drained = rec.stack.clone();
                    }
                }
                if let Some(stack) = &drained {
                    stack.close("the WARP lane is drained");
                }
                if rec.stack.as_ref().is_some_and(|s| s.is_closed()) {
                    rec.stack = None;
                    rec.state = LaneState::Closed;
                    lost.push(rec.gen);
                }
                rec.old.retain(|(g, s)| {
                    let closed = s.is_closed();
                    if closed {
                        lost.push(*g);
                    }
                    !closed
                });
                let stale = rec.checked.is_none_or(|t| t.elapsed() >= CHECK_EVERY);
                let can = rec.stack.as_ref().is_some_and(|s| s.can_check());
                let ready = rec.state == LaneState::Ready && !rec.checking;
                // Each lane gets the periodic check, also a single lane: the
                // traffic stops the idle close of the front door, and a check
                // with no sibling cannot condemn the lane.
                if ready && stale && can {
                    due = Some(rec.gen);
                }
            }
            for gen in lost {
                slot.invalidate(Some(gen));
                changed = true;
            }
            if let Some(gen) = due {
                self.start_check(idx, gen, Duration::ZERO);
            }
        }
        if changed {
            self.changed.notify_waiters();
        }
    }

    /// Check the lane `(slot, gen)` on its own stack after `delay`, and at
    /// least [`CHECK_GAP`] after the start of its last check.
    pub(super) fn start_check(self: &Arc<Self>, slot: usize, gen: u64, delay: Duration) {
        let (stack, delay) = {
            let mut rec = self.slots[slot].record();
            let usable = matches!(rec.state, LaneState::Ready | LaneState::Suspect);
            if rec.gen != gen || rec.checking || !usable {
                return;
            }
            let Some(stack) = rec.stack.clone().filter(|s| s.can_check()) else {
                return;
            };
            let gap = rec.checked.map_or(Duration::ZERO, |t| {
                (t + CHECK_GAP).saturating_duration_since(Instant::now())
            });
            rec.checking = true;
            (stack, delay.max(gap))
        };
        let weak = Arc::downgrade(self);
        self.spawn(async move {
            tokio::time::sleep(delay).await;
            if let Some(inner) = weak.upgrade() {
                inner.slots[slot].record().checked = Some(Instant::now());
            }
            let result = check_of(&*stack).await;
            let mut corroborated = false;
            if result.is_err() {
                let sibling = weak.upgrade().and_then(|inner| {
                    let other = inner.sibling(slot)?;
                    inner.slots[other.slot].record().checked = Some(Instant::now());
                    Some(other)
                });
                if let Some(other) = sibling {
                    let theirs = check_of(&*other.stack).await;
                    corroborated = matches!(theirs, Ok(Some(_)));
                    if let Some(inner) = weak.upgrade() {
                        inner.checked(other.slot, other.gen, theirs, false, false);
                    }
                }
            }
            if let Some(inner) = weak.upgrade() {
                inner.checked(slot, gen, result, corroborated, true);
            }
        });
    }

    /// Another `Ready` lane than `slot`, for a second check.
    pub(super) fn sibling(&self, slot: usize) -> Option<LaneRef<T>> {
        self.slots.iter().enumerate().find_map(|(idx, s)| {
            let rec = s.record();
            let stack = rec.stack.clone()?;
            let ready = rec.state == LaneState::Ready && !stack.is_closed() && stack.can_check();
            (idx != slot && ready).then_some(LaneRef {
                slot: idx,
                gen: rec.gen,
                stack,
            })
        })
    }

    /// Keep the result of a check of `(slot, gen)`. A result of an older
    /// generation, or of a lane that is draining or closed, has no effect.
    pub(super) fn checked(
        self: &Arc<Self>,
        slot: usize,
        gen: u64,
        result: Result<Option<Duration>, Failure>,
        corroborated: bool,
        own: bool,
    ) {
        let mut recheck = None;
        {
            let mut rec = self.slots[slot].record();
            if rec.gen != gen {
                return;
            }
            if own {
                rec.checking = false;
            }
            if !matches!(rec.state, LaneState::Ready | LaneState::Suspect) {
                return;
            }
            match result {
                Ok(Some(rtt)) => {
                    rec.state = LaneState::Ready;
                    rec.misses = 0;
                    let sample = rtt.as_micros().clamp(1, u128::from(u64::MAX)) as u64;
                    rec.rtt_us = Some(rec.rtt_us.map_or(sample, |p| (p * 3 + sample) / 4));
                    if let Some(stack) = &rec.stack {
                        stack.check_passed();
                    }
                }
                Ok(None) => {
                    tracing::debug!(lane = slot, "WARP pool lane check is off: no evidence");
                }
                Err(f) if own && (corroborated || rec.state == LaneState::Suspect) => {
                    rec.misses += 1;
                    tracing::warn!(lane = slot, misses = rec.misses, error = %f.chain(), "WARP pool lane check failed");
                    if let Some(stack) = &rec.stack {
                        stack.check_missed();
                    }
                    if rec.misses >= CONDEMN_AFTER {
                        rec.state = LaneState::Draining;
                        rec.drain_until = Some(Instant::now() + DRAIN_MAX);
                        if let Some(stack) = &rec.stack {
                            stack.data_path_failed();
                        }
                    } else {
                        rec.state = LaneState::Suspect;
                        recheck = Some(backoff(rec.misses));
                    }
                }
                Err(f) => {
                    tracing::debug!(lane = slot, error = %f.chain(), "WARP pool lane check failed with no passing sibling check");
                }
            }
        }
        if let Some(delay) = recheck {
            self.start_check(slot, gen, delay);
        }
        self.changed.notify_waiters();
    }

    /// The effect of the failure `f` of an operation on `lane`. True: the
    /// failure is before the payload and from the transport; a retry on
    /// another lane can help.
    pub(super) fn after_failure(self: &Arc<Self>, lane: &LaneRef<T>, f: &Failure) -> bool {
        let session = f.stage == Stage::Warp
            && matches!(
                f.class,
                Class::Unavailable | Class::Timeout | Class::TempFail | Class::Protocol
            );
        if !session && f.class != Class::Timeout {
            return false;
        }
        if !lane.stack.can_check() {
            return true;
        }
        if session {
            let mut rec = self.slots[lane.slot].record();
            if rec.gen == lane.gen && rec.state == LaneState::Ready {
                rec.state = LaneState::Suspect;
            }
        }
        self.start_check(lane.slot, lane.gen, Duration::ZERO);
        true
    }

    /// The failure when no lane is ready: a refused or a revoked credential
    /// of a repair of lane 0, else `Unavailable` with the last failure of an
    /// open. A refusal of an extra lane can be a limit of sessions, not of
    /// the credential: it is not given as such.
    pub(super) fn no_lane(&self) -> Failure {
        let mut last: Option<LastError> = None;
        let mut states = Vec::new();
        for (idx, slot) in self.slots.iter().enumerate() {
            let rec = slot.record();
            states.push(format!("{:?}", rec.state).to_lowercase());
            if let Some(e) = &rec.error {
                let auth =
                    idx == 0 && e.repair && matches!(e.class, Class::Refused | Class::Revoked);
                if auth {
                    return Failure::new(Stage::Warp, e.class, e.text.clone());
                }
                if last.is_none() {
                    last = Some(e.clone());
                }
            }
        }
        let cause = last.map_or(String::new(), |e| format!("; last failure: {}", e.text));
        let text = format!(
            "no WARP lane is ready (lanes: {}){cause}",
            states.join(", ")
        );
        Failure::new(Stage::Warp, Class::Unavailable, text)
    }

    pub(super) fn has_auth_failure(&self) -> bool {
        matches!(self.no_lane().class, Class::Refused | Class::Revoked)
    }

    /// Bind the association `datagrams` to `lane` for its life.
    pub(super) fn bind(
        &self,
        lane: &LaneRef<T>,
        datagrams: Arc<dyn Datagrams>,
    ) -> Arc<dyn Datagrams> {
        let assoc = Arc::new(Assoc::default());
        let slot = &self.slots[lane.slot];
        let rec = slot.record();
        let alive = rec.gen == lane.gen || rec.old.iter().any(|(g, _)| *g == lane.gen);
        if alive && !lane.stack.is_closed() && !self.is_closed() {
            let mut assocs = lock(&slot.assocs);
            assocs.retain(|(_, w)| w.strong_count() > 0);
            assocs.push((lane.gen, Arc::downgrade(&assoc)));
        } else {
            assoc.lose();
        }
        Arc::new(LaneDatagrams {
            inner: datagrams,
            assoc,
        })
    }
}

/// The state of one UDP association.
#[derive(Default)]
pub(super) struct Assoc {
    lost: AtomicBool,
    recv: AtomicWaker,
    send: AtomicWaker,
}

impl Assoc {
    pub(super) fn lose(&self) {
        self.lost.store(true, Ordering::SeqCst);
        self.recv.wake();
        self.send.wake();
    }

    fn check(&self) -> io::Result<()> {
        if self.lost.load(Ordering::SeqCst) {
            let text = "the WARP lane of this UDP association is lost; open a new association";
            return Err(io::Error::new(io::ErrorKind::ConnectionReset, text));
        }
        Ok(())
    }
}

/// A UDP association on one `(lane, generation)`.
struct LaneDatagrams {
    inner: Arc<dyn Datagrams>,
    assoc: Arc<Assoc>,
}

impl std::fmt::Debug for LaneDatagrams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lost = self.assoc.lost.load(Ordering::Relaxed);
        f.debug_struct("LaneDatagrams")
            .field("lost", &lost)
            .finish()
    }
}

impl Datagrams for LaneDatagrams {
    fn poll_writable(&self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.assoc.send.register(cx.waker());
        self.assoc.check()?;
        self.inner.poll_writable(cx)
    }

    fn try_send(&self, transmit: &Transmit<'_>) -> io::Result<()> {
        self.assoc.check()?;
        self.inner.try_send(transmit)
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        self.assoc.recv.register(cx.waker());
        self.assoc.check()?;
        self.inner.poll_recv(cx, bufs, meta)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        self.inner.max_transmit_segments()
    }

    fn max_receive_segments(&self) -> usize {
        self.inner.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}
