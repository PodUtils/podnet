//! Work on the disk that no caller waits for: a write, or a look at a file. A disk can stand still for
//! minutes, and the pump of a guest must not: the caller puts its work in a
//! value, and a thread of its own takes the whole value and writes it. The
//! thread ends when there is no work. It is not a thread of the runtime, so a
//! write that hangs does not stop the end of the process.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The time between two tries of a write that failed, and between two looks
/// at a file that nothing asks for.
pub const AGAIN: Duration = Duration::from_secs(3);

struct State<T> {
    waiting: Option<T>,
    /// A thread runs, or it starts.
    busy: bool,
    /// The thread waits for the next try of a write that failed.
    rests: bool,
    /// The owner is gone: one more try, and the thread ends.
    ends: bool,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    wake: Condvar,
}

impl<T> Shared<T> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The work that waits, and the function that does it. The function gives
/// true when all is written. After false it keeps what is left, and it is
/// called again after [`AGAIN`], or with the next work.
pub struct Saver<T> {
    shared: Arc<Shared<T>>,
    work: Arc<dyn Fn(T) -> bool + Send + Sync>,
}

impl<T: Default + Send + 'static> Saver<T> {
    pub fn new(work: impl Fn(T) -> bool + Send + Sync + 'static) -> Saver<T> {
        Saver {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    waiting: None,
                    busy: false,
                    rests: false,
                    ends: false,
                }),
                wake: Condvar::new(),
            }),
            work: Arc::new(work),
        }
    }

    /// Add work with `add`: it gets the work that still waits, so the size
    /// of the queue is the size of one `T`.
    pub fn push(&self, add: impl FnOnce(&mut T)) {
        let mut state = self.shared.lock();
        add(state.waiting.get_or_insert_with(T::default));
        if state.busy {
            state.rests = false;
            self.shared.wake.notify_all();
            return;
        }
        state.busy = true;
        let (shared, work) = (self.shared.clone(), self.work.clone());
        let spawned = std::thread::Builder::new()
            .name("podnet-saver".into())
            .spawn(move || run(&shared, &*work));
        // With no thread, the work waits for the next push.
        if spawned.is_err() {
            state.busy = false;
        }
    }

    /// Wait at most `limit` until no work waits or runs ([`Saver::idle`]).
    /// True when it is so.
    pub fn wait(&self, limit: Duration) -> bool {
        let state = self.shared.lock();
        let runs = |s: &mut State<T>| !s.rests && s.busy;
        let state = self
            .shared
            .wake
            .wait_timeout_while(state, limit, runs)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        state.rests || (!state.busy && state.waiting.is_none())
    }

    /// True when no work waits or runs. A write that failed does not count.
    pub fn idle(&self) -> bool {
        let state = self.shared.lock();
        state.rests || (!state.busy && state.waiting.is_none())
    }
}

impl<T> Drop for Saver<T> {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.ends = true;
        state.rests = false;
        self.shared.wake.notify_all();
    }
}

fn run<T: Default>(shared: &Shared<T>, work: &dyn Fn(T) -> bool) {
    let mut done = true;
    loop {
        let mut state = shared.lock();
        if state.waiting.is_none() {
            if done {
                state.busy = false;
                shared.wake.notify_all();
                return;
            }
            if !state.ends {
                state.rests = true;
                shared.wake.notify_all();
                let rests = |s: &mut State<T>| s.rests && s.waiting.is_none();
                state = shared
                    .wake
                    .wait_timeout_while(state, AGAIN, rests)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
                state.rests = false;
            }
        }
        let last = state.ends && state.waiting.is_none();
        let next = state.waiting.take().unwrap_or_default();
        drop(state);
        done = work(next);
        // The owner is gone, and the last try is over.
        done |= last;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    /// Work that hangs (a disk that stands still) stops no push, and the
    /// work of these pushes goes as one value, in its order.
    #[test]
    fn a_write_that_hangs_holds_no_caller() {
        let (seen, got) = mpsc::channel::<Vec<u32>>();
        let (go, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let saver = Saver::new(move |work: Vec<u32>| {
            gate.lock().unwrap().recv().unwrap();
            seen.send(work).unwrap();
            true
        });
        saver.push(|w| w.push(0));
        let start = Instant::now();
        while saver.shared.lock().waiting.is_some() {
            std::thread::yield_now();
        }
        for n in 1..1000 {
            saver.push(|w| w.push(n));
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(!saver.idle());
        go.send(()).unwrap();
        go.send(()).unwrap();
        assert_eq!(got.recv().unwrap(), [0]);
        assert_eq!(got.recv().unwrap(), (1..1000).collect::<Vec<_>>());
        while !saver.idle() {
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::yield_now();
        }
    }

    /// A write that failed is tried again with no new work, and at the end of
    /// the owner.
    #[test]
    fn a_write_that_failed_is_tried_again() {
        let (seen, got) = mpsc::channel();
        let good = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let tries = good.clone();
        let saver = Saver::new(move |_: Vec<u32>| {
            seen.send(()).unwrap();
            tries.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1
        });
        saver.push(|w| w.push(1));
        for _ in 0..2 {
            got.recv_timeout(AGAIN * 10).unwrap();
        }
        assert!(
            got.recv_timeout(AGAIN + AGAIN / 2).is_err(),
            "it is written"
        );

        let (seen, got) = mpsc::channel();
        let saver = Saver::new(move |_: Vec<u32>| {
            seen.send(()).unwrap();
            false
        });
        saver.push(|w| w.push(1));
        got.recv_timeout(AGAIN * 10).unwrap();
        while !saver.idle() {
            std::thread::yield_now();
        }
        drop(saver);
        got.recv_timeout(AGAIN * 10).unwrap();
        let end = got.recv_timeout(AGAIN * 10).unwrap_err();
        assert_eq!(end, mpsc::RecvTimeoutError::Disconnected, "the thread ends");
    }
}
