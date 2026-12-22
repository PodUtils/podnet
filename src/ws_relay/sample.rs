//! The sample of the data path of one WARP session (T-869): a [`Cell`]
//! that the relay stream of the session and the session hold
//! (`observe::hold`). The pool tells it each event of the session at the
//! time of the event: its admission, each check that passed or failed, a
//! confirmed failure. Each event sets the flags of the session at once
//! (healthy, condemned) and sends a message to the writer of the process
//! (`ws_relay::writer`), which does the file work in the order of the
//! events. No hook does file work or waits, also the drop of the cell.
//!
//! The sample is written held at the admission. It counts once the session
//! proved healthy: a check passed [`PROVEN`] or more after the first answer
//! (monotonic time), the process stops in order while the session is
//! healthy ([`confirm_at_stop_within`]), or the session ends healthy (the
//! drop of the cell). A crash or a kill leaves it held. A confirmed failure
//! (condemned) takes it back, held or confirmed, and nothing confirms a
//! condemned session after the writer saw the flag. The bounds of the
//! writer and the two races where the guarantee is weaker:
//! `ws_relay::writer`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError, Weak};
use std::time::{Duration, Instant};

use pod_relay::rank_path::PathNote;

use super::writer::{self, Flags, Lane, Msg};

/// The time after the first answer of a session from which a passed check
/// of its data path confirms its sample.
pub(crate) const PROVEN: Duration = Duration::from_secs(60);

/// The first answer of the session: its time, when it came (wall clock, for
/// the file), and when it came (monotonic, for [`PROVEN`]).
#[derive(Debug, Clone, Copy)]
struct First {
    took: Duration,
    at_ms: i64,
    at: Instant,
}

/// What one session gives the order of the relay hosts.
#[derive(Debug)]
pub(crate) struct Cell {
    flags: Arc<Flags>,
    first: OnceLock<First>,
    /// The note until the admission sends it to the writer.
    note: Mutex<Option<PathNote>>,
    /// The writer has the sample (the credit went).
    sent: AtomicBool,
    lane: Option<Arc<Lane>>,
}

impl Cell {
    /// The cell of a session, on the writer of the process.
    pub(crate) fn new(note: PathNote) -> Cell {
        Cell::on(note, writer::lane().cloned())
    }

    /// The cell of a session, on the writer of `lane`.
    pub(crate) fn on(note: PathNote, lane: Option<Arc<Lane>>) -> Cell {
        Cell {
            flags: Arc::new(Flags::new()),
            first: OnceLock::new(),
            note: Mutex::new(Some(note)),
            sent: AtomicBool::new(false),
            lane,
        }
    }

    fn send(&self, msg: Msg) -> bool {
        self.lane.as_ref().is_some_and(|lane| lane.send(msg))
    }

    /// The first answer of the session took `took`, and came at `at_ms`
    /// (now).
    pub(crate) fn observe(&self, took: Duration, at_ms: i64) {
        self.observe_at(took, at_ms, Instant::now());
    }

    pub(crate) fn observe_at(&self, took: Duration, at_ms: i64, at: Instant) {
        let _ = self.first.set(First { took, at_ms, at });
    }

    /// The pool admitted the session: its sample goes to the file, held.
    /// Once; none with no time of the first answer, after a confirmed
    /// failure, or with no place at the writer (`Lane::reserve`).
    pub(crate) fn admitted(&self) {
        let Some(first) = self.first.get().copied() else {
            return;
        };
        if self.flags.condemned.load(Ordering::SeqCst) {
            return;
        }
        let note = match self.note.try_lock() {
            Ok(mut note) => note.take(),
            Err(TryLockError::Poisoned(note)) => note.into_inner().take(),
            Err(TryLockError::WouldBlock) => None,
        };
        let (Some(note), Some(lane)) = (note, self.lane.as_ref()) else {
            return;
        };
        if !lane.reserve() {
            return;
        }
        let credit = Msg::Credit {
            flags: self.flags.clone(),
            note: Box::new(note),
            took: first.took,
            at_ms: first.at_ms,
        };
        if lane.send(credit) {
            self.sent.store(true, Ordering::SeqCst);
        } else {
            lane.release();
        }
    }

    /// A check of the data path of the session passed now.
    pub(crate) fn passed(&self) {
        self.passed_at(Instant::now());
    }

    pub(crate) fn passed_at(&self, now: Instant) {
        let flags = &self.flags;
        if flags.condemned.load(Ordering::SeqCst) {
            return;
        }
        flags.healthy.store(true, Ordering::SeqCst);
        let proven = self
            .first
            .get()
            .is_some_and(|f| now.saturating_duration_since(f.at) >= PROVEN);
        if proven && self.sent.load(Ordering::SeqCst) && !flags.counted.load(Ordering::SeqCst) {
            self.send(Msg::Confirm(flags.id));
        }
    }

    /// A check of the data path of the session failed, and the pool counts
    /// it: not healthy until a check passes.
    pub(crate) fn missed(&self) {
        self.flags.healthy.store(false, Ordering::SeqCst);
    }

    /// A confirmed failure of the session: never confirmed from now on, and
    /// its sample is taken back (once).
    pub(crate) fn condemn(&self) {
        self.flags.healthy.store(false, Ordering::SeqCst);
        if !self.flags.condemned.swap(true, Ordering::SeqCst) && self.sent.load(Ordering::SeqCst) {
            self.send(Msg::Withdraw(self.flags.id));
        }
    }

    /// The process stops in order: a healthy session confirms its sample.
    fn stop(&self) {
        let flags = &self.flags;
        let healthy =
            flags.healthy.load(Ordering::SeqCst) && !flags.condemned.load(Ordering::SeqCst);
        if healthy && self.sent.load(Ordering::SeqCst) && !flags.counted.load(Ordering::SeqCst) {
            self.send(Msg::Confirm(flags.id));
        }
    }

    /// Whether the writer confirmed the sample.
    #[cfg(test)]
    pub(crate) fn counted(&self) -> bool {
        self.flags.counted.load(Ordering::SeqCst)
    }

    /// Whether the cell writes on `lane`.
    #[cfg(test)]
    pub(crate) fn is_on(&self, lane: &Arc<Lane>) -> bool {
        self.lane
            .as_ref()
            .is_some_and(|mine| Arc::ptr_eq(mine, lane))
    }
}

/// The end of the session: the writer confirms the sample of a healthy
/// session and forgets the session. No file work here.
impl Drop for Cell {
    fn drop(&mut self) {
        if *self.sent.get_mut() {
            self.send(Msg::End(self.flags.id));
        }
    }
}

/// The cells of the sessions that the process holds, for the stop.
static LIVE: Mutex<Vec<Weak<Cell>>> = Mutex::new(Vec::new());

/// Keep `cell` among the cells of the process.
pub(crate) fn register(cell: &Arc<Cell>) {
    let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
    live.retain(|cell| cell.strong_count() > 0);
    live.push(Arc::downgrade(cell));
}

/// The lock of `m`, or None at `deadline`.
pub(crate) fn lock_until<T>(m: &Mutex<T>, deadline: Instant) -> Option<MutexGuard<'_, T>> {
    loop {
        match m.try_lock() {
            Ok(held) => return Some(held),
            Err(TryLockError::Poisoned(held)) => return Some(held.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() >= deadline => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// The process stops in order (a stop signal, the end of `--run-for`, the
/// end of its command): each session that is healthy now confirms its
/// sample, and the writer tries the failed withdrawals again. It waits for
/// the writer, and all of it ends at `deadline`; a write that started may
/// go on after it. With no writer, or no session and no work, no wait.
/// Whether the writer was done before the deadline with no failed
/// withdrawal.
pub fn confirm_at_stop_within(deadline: Instant) -> bool {
    match writer::started() {
        None => true,
        Some(lane) => stop_on(lane, deadline, |_| true),
    }
}

/// [`confirm_at_stop_within`] on `lane`, for the cells that `pick` takes.
pub(crate) fn stop_on(lane: &Lane, deadline: Instant, pick: impl Fn(&Cell) -> bool) -> bool {
    let Some(live) = lock_until(&LIVE, deadline) else {
        return false;
    };
    let mut cells = Vec::with_capacity(live.len());
    for cell in live.iter() {
        if Instant::now() >= deadline {
            return false;
        }
        cells.push(cell.clone());
    }
    drop(live);
    for cell in cells {
        if Instant::now() >= deadline {
            return false;
        }
        if let Some(cell) = cell.upgrade().filter(|c| pick(c)) {
            cell.stop();
        }
    }
    lane.idle() || lane.flush(deadline) == Some(0)
}

/// Hold the list of the live cells, as a busy registry holds it.
#[cfg(test)]
pub(crate) fn hold_registry() -> MutexGuard<'static, Vec<Weak<Cell>>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}
