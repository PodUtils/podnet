//! The writer of the data path samples (T-869). One thread of the process
//! ("rank-writer"), started at the first session that needs it, does all the
//! file work of the samples. The hooks of the sessions (`ws_relay::sample`)
//! do no file work and never wait: they set the flags of their session and
//! send a message ([`Msg`]). The writer runs the messages in the order that
//! they came, which is the order of the events, and reads the flags of the
//! session again when it runs one: it confirms no session that is condemned
//! or not healthy at that time.
//!
//! Bounds (a writer that stalls holds no more): a session reserves its
//! place at its admission, at most [`MOST`] at once, for its credit, its
//! withdrawal and its end; a session that gets no place gives no sample.
//! At most [`MOST`] confirms wait; a new one is then dropped (the sample
//! stays held: no reader counts it). At most one flush waits; the callers
//! of a flush share it. The writer keeps each withdrawal that failed, in its
//! own list (no lock), and tries it again before its next message (at most
//! once each [`RETRY_EVERY`]) and at each flush. It drops one only when it
//! is [`PATH_HOLDS`] old: then no reader counts the sample. With
//! [`FAILED_MOST`] or more in the list, the writer credits and confirms
//! nothing until the list is shorter. A receipt stays in the state of the
//! writer until its file work succeeded. The retry before a message and
//! each message run each in `catch_unwind`: a panic of one step does not
//! stop the writer.
//!
//! The guarantee is weaker in two races: a confirm that runs when the
//! session is condemned may commit, and the withdrawal comes after it in
//! the queue; a withdrawal that comes at the same time as the stop may miss
//! the last flush. In both, the sample of a failed session can count until
//! a later process takes it out or it expires (24 h). A failed open still
//! puts its host back at once.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use pod_relay::rank_path::{Credited, PathNote, PATH_HOLDS};

/// The most sessions with a sample at once, and the most confirms that
/// wait for the writer.
pub(crate) const MOST: usize = 1024;

/// The number of failed withdrawals from which the writer credits and
/// confirms nothing.
pub(crate) const FAILED_MOST: usize = 256;

/// The least time between two tries of the failed withdrawals before a
/// message (a flush always tries them).
const RETRY_EVERY: Duration = Duration::from_secs(1);

/// The state of one session: the hooks set it, and the writer reads it.
#[derive(Debug)]
pub(crate) struct Flags {
    pub(crate) id: u64,
    /// The last check passed (true from the admission).
    pub(crate) healthy: AtomicBool,
    /// A confirmed failure: never confirmed from now on.
    pub(crate) condemned: AtomicBool,
    /// The sample counts.
    pub(crate) counted: AtomicBool,
}

impl Flags {
    pub(crate) fn new() -> Flags {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Flags {
            id: NEXT.fetch_add(1, Ordering::SeqCst),
            healthy: AtomicBool::new(true),
            condemned: AtomicBool::new(false),
            counted: AtomicBool::new(false),
        }
    }

    fn may_confirm(&self) -> bool {
        self.healthy.load(Ordering::SeqCst) && !self.condemned.load(Ordering::SeqCst)
    }
}

/// A message to the writer.
#[derive(Debug)]
pub(crate) enum Msg {
    /// The pool admitted the session (it has its place): write its sample,
    /// held.
    Credit {
        flags: Arc<Flags>,
        note: Box<PathNote>,
        took: Duration,
        at_ms: i64,
    },
    /// The session proved healthy (a check at `PROVEN`, the stop): its
    /// sample counts, if it is healthy and not condemned when this runs.
    Confirm(u64),
    /// A confirmed failure: take the sample back.
    Withdraw(u64),
    /// The session ended: a healthy one confirms; its place is free.
    End(u64),
    /// Serve the callers of [`Lane::flush`].
    Flush,
    /// A test fault: a panic in this step, in the next retry, or in the next
    /// file work.
    #[cfg(test)]
    Panic(Fault),
}

/// Where a test fault panics.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    Now,
    NextRetry,
    NextIo,
}

/// A caller of [`Lane::flush`]: served once the writer ran `target`
/// messages.
#[derive(Debug)]
struct Waiter {
    target: u64,
    deadline: Instant,
    ack: Sender<usize>,
}

/// What the lane and its writer share.
#[derive(Debug, Default)]
struct Shared {
    /// Sessions with a place.
    sessions: AtomicUsize,
    /// Confirms that wait.
    confirms: AtomicUsize,
    /// Messages that wait or run.
    queued: AtomicUsize,
    /// Failed withdrawals that the writer keeps.
    failed: AtomicUsize,
    /// Messages sent, and messages run, from the start.
    sent: AtomicU64,
    applied: AtomicU64,
    /// A flush message waits.
    flush_queued: AtomicBool,
    waiters: Mutex<Vec<Waiter>>,
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The way to a writer.
#[derive(Debug)]
pub(crate) struct Lane {
    tx: Sender<Msg>,
    shared: Arc<Shared>,
    most: usize,
}

impl Lane {
    /// A lane with at most `most` sessions and `most` confirms that wait,
    /// and the end that its writer reads ([`Lane::spawn`]).
    pub(crate) fn new(most: usize) -> (Arc<Lane>, Receiver<Msg>) {
        let (tx, rx) = channel();
        let shared = Arc::default();
        (Arc::new(Lane { tx, shared, most }), rx)
    }

    /// Start the writer of the lane on a thread of its own. False when no
    /// thread started.
    pub(crate) fn spawn(&self, rx: Receiver<Msg>, failed_most: usize) -> bool {
        let shared = self.shared.clone();
        let writer = Writer {
            sessions: HashMap::new(),
            failed: Vec::new(),
            failed_most,
            retried: None,
            #[cfg(test)]
            fault: None,
        };
        std::thread::Builder::new()
            .name("rank-writer".into())
            .spawn(move || writer.run(rx, &shared))
            .is_ok()
    }

    /// Take a place for a session (its credit, withdrawal and end); false
    /// when [`MOST`] sessions have one.
    pub(crate) fn reserve(&self) -> bool {
        let sessions = &self.shared.sessions;
        if sessions.fetch_add(1, Ordering::SeqCst) < self.most {
            return true;
        }
        sessions.fetch_sub(1, Ordering::SeqCst);
        false
    }

    /// Give back the place of a session whose credit did not go.
    pub(crate) fn release(&self) {
        self.shared.sessions.fetch_sub(1, Ordering::SeqCst);
    }

    /// Send `msg`; it never waits. False when it was dropped (a full queue
    /// of confirms, no writer).
    pub(crate) fn send(&self, msg: Msg) -> bool {
        let shared = &self.shared;
        let confirm = matches!(msg, Msg::Confirm(_));
        if confirm && shared.confirms.fetch_add(1, Ordering::SeqCst) >= self.most {
            shared.confirms.fetch_sub(1, Ordering::SeqCst);
            return false;
        }
        shared.queued.fetch_add(1, Ordering::SeqCst);
        shared.sent.fetch_add(1, Ordering::SeqCst);
        if self.tx.send(msg).is_ok() {
            return true;
        }
        if confirm {
            shared.confirms.fetch_sub(1, Ordering::SeqCst);
        }
        shared.queued.fetch_sub(1, Ordering::SeqCst);
        shared.sent.fetch_sub(1, Ordering::SeqCst);
        false
    }

    /// No message waits or runs, and no withdrawal failed.
    pub(crate) fn idle(&self) -> bool {
        self.shared.queued.load(Ordering::SeqCst) == 0
            && self.shared.failed.load(Ordering::SeqCst) == 0
    }

    /// Wait until the writer ran each message sent before and tried the
    /// failed withdrawals again: the number that still failed (0: all is
    /// done). None at `deadline`. Callers share one flush message.
    pub(crate) fn flush(&self, deadline: Instant) -> Option<usize> {
        let shared = &self.shared;
        let (ack, done) = channel();
        let target = shared.sent.load(Ordering::SeqCst);
        {
            let mut waiters = super::sample::lock_until(&shared.waiters, deadline)?;
            let now = Instant::now();
            waiters.retain(|w| w.deadline > now);
            waiters.push(Waiter {
                target,
                deadline,
                ack,
            });
        }
        if !shared.flush_queued.swap(true, Ordering::SeqCst) && !self.send(Msg::Flush) {
            shared.flush_queued.store(false, Ordering::SeqCst);
        }
        done.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    }

    /// The messages that wait or run (a test).
    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        self.shared.queued.load(Ordering::SeqCst)
    }
}

static LANE: OnceLock<Option<Arc<Lane>>> = OnceLock::new();

/// The lane of the process; its writer starts at the first call. None
/// when no thread started (no sample is written then).
pub(crate) fn lane() -> Option<&'static Arc<Lane>> {
    LANE.get_or_init(|| {
        let (lane, rx) = Lane::new(MOST);
        lane.spawn(rx, FAILED_MOST).then_some(lane)
    })
    .as_ref()
}

/// The lane of the process, where its writer started.
pub(crate) fn started() -> Option<&'static Arc<Lane>> {
    LANE.get().and_then(Option::as_ref)
}

/// The sample of a session in the file.
#[derive(Debug)]
enum Disk {
    Held(Credited),
    Counted(Credited),
    /// Taken back, or its receipt is in the list of the failed ones.
    Gone,
}

#[derive(Debug)]
struct Entry {
    flags: Arc<Flags>,
    disk: Disk,
}

/// The state of the writer: only its thread uses it.
struct Writer {
    sessions: HashMap<u64, Entry>,
    failed: Vec<(Credited, Instant)>,
    failed_most: usize,
    retried: Option<Instant>,
    #[cfg(test)]
    fault: Option<Fault>,
}

impl Writer {
    fn run(mut self, rx: Receiver<Msg>, shared: &Shared) {
        for msg in rx {
            let (confirm, end) = (matches!(msg, Msg::Confirm(_)), matches!(msg, Msg::End(_)));
            if matches!(msg, Msg::Flush) {
                shared.flush_queued.store(false, Ordering::SeqCst);
            } else {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.before()));
            }
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.apply(msg)));
            if confirm {
                shared.confirms.fetch_sub(1, Ordering::SeqCst);
            }
            if end {
                shared.sessions.fetch_sub(1, Ordering::SeqCst);
            }
            shared.failed.store(self.failed.len(), Ordering::SeqCst);
            let applied = shared.applied.fetch_add(1, Ordering::SeqCst) + 1;
            shared.queued.fetch_sub(1, Ordering::SeqCst);
            self.serve(shared, applied);
        }
    }

    /// The test fault at `at`, once.
    #[cfg(test)]
    fn fault(&mut self, at: Fault) {
        if self.fault == Some(at) {
            self.fault = None;
            panic!("a test fault: {at:?}");
        }
    }

    /// Before a message: try the failed withdrawals again, at most once
    /// each [`RETRY_EVERY`].
    fn before(&mut self) {
        #[cfg(test)]
        self.fault(Fault::NextRetry);
        if self.retried.is_none_or(|at| at.elapsed() >= RETRY_EVERY) {
            self.retry(None);
        }
    }

    fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Credit {
                flags,
                note,
                took,
                at_ms,
            } => {
                if flags.condemned.load(Ordering::SeqCst) || self.full() {
                    return;
                }
                match (*note).credit(took, at_ms) {
                    Ok(receipt) => {
                        let disk = Disk::Held(receipt);
                        self.sessions.insert(flags.id, Entry { flags, disk });
                    }
                    Err(why) => tracing::debug!(%why, "no data path sample of the session"),
                }
            }
            Msg::Confirm(id) => self.confirm(id),
            Msg::Withdraw(id) => self.withdraw(id),
            Msg::End(id) => self.end(id),
            Msg::Flush => {}
            #[cfg(test)]
            Msg::Panic(Fault::Now) => panic!("a test fault: now"),
            #[cfg(test)]
            Msg::Panic(at) => self.fault = Some(at),
        }
    }

    /// Too many failed withdrawals: no new credit and no confirm.
    fn full(&self) -> bool {
        self.failed.len() >= self.failed_most
    }

    fn confirm(&mut self, id: u64) {
        if self.full() {
            return;
        }
        let Some(entry) = self.sessions.get_mut(&id) else {
            return;
        };
        let Disk::Held(receipt) = &entry.disk else {
            return;
        };
        if !entry.flags.may_confirm() || !receipt.confirm() {
            return;
        }
        entry.flags.counted.store(true, Ordering::SeqCst);
        if let Disk::Held(receipt) = std::mem::replace(&mut entry.disk, Disk::Gone) {
            entry.disk = Disk::Counted(receipt);
        }
    }

    /// Take the sample of the session `id` back. The receipt stays in the
    /// entry during the file work; on a failure it goes to the list.
    fn withdraw(&mut self, id: u64) {
        #[cfg(test)]
        self.fault(Fault::NextIo);
        let Some(entry) = self.sessions.get_mut(&id) else {
            return;
        };
        let (Disk::Held(receipt) | Disk::Counted(receipt)) = &entry.disk else {
            return;
        };
        let done = receipt.withdraw();
        if let Disk::Held(receipt) | Disk::Counted(receipt) =
            std::mem::replace(&mut entry.disk, Disk::Gone)
        {
            if !done {
                self.failed.push((receipt, Instant::now()));
            }
        }
    }

    /// The session `id` ended: the writer forgets it first (no file work).
    /// A condemned one with a receipt puts it in the list (tried again
    /// there); a healthy one confirms.
    fn end(&mut self, id: u64) {
        let Some(entry) = self.sessions.remove(&id) else {
            return;
        };
        let condemned = entry.flags.condemned.load(Ordering::SeqCst);
        match entry.disk {
            Disk::Held(receipt) | Disk::Counted(receipt) if condemned => {
                self.failed.push((receipt, Instant::now()));
            }
            Disk::Held(receipt) if entry.flags.may_confirm() && !self.full() => {
                let _ = receipt.confirm();
            }
            _ => {}
        }
    }

    /// Try the failed withdrawals again, until `deadline`; drop the ones
    /// that are [`PATH_HOLDS`] old. A panic keeps the receipt (`retain`).
    fn retry(&mut self, deadline: Option<Instant>) {
        if self.failed.is_empty() {
            return;
        }
        self.retried = Some(Instant::now());
        self.failed.retain(|(receipt, at)| {
            let late = deadline.is_some_and(|d| Instant::now() >= d);
            at.elapsed() < PATH_HOLDS && (late || !receipt.withdraw())
        });
    }

    /// Serve each caller of a flush whose messages ran: try the failed
    /// withdrawals again, then send the number that still failed.
    fn serve(&mut self, shared: &Shared, applied: u64) {
        let deadline = guard(&shared.waiters)
            .iter()
            .filter(|w| w.target <= applied)
            .map(|w| w.deadline)
            .max();
        let Some(deadline) = deadline else {
            return;
        };
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.retry(Some(deadline))));
        let failed = self.failed.len();
        shared.failed.store(failed, Ordering::SeqCst);
        guard(&shared.waiters).retain(|w| {
            let served = w.target <= applied;
            if served {
                let _ = w.ack.send(failed);
            }
            !served
        });
    }
}
