//! The commit point of the start of `podnet route` (E39 item 1, E42).
//!
//! One state of the router ([`Commit`]) goes from PENDING to COMMITTED or
//! to ABANDONED, by one compare-and-swap under the lock of the failures of
//! the router: each swap takes that lock. The committer (the writer of the
//! ready file, or the start with no ready file) checks under the lock that
//! no task failed, that no stop was asked and that the deadline did not
//! pass, then makes the swap to COMMITTED. The writer renames its file only
//! when it made that swap; else it removes its temporary file. Nothing
//! else renames it. A stop request, the deadline (a timer), a failure of a
//! task and a drop of the start make the swap to ABANDONED. After the race,
//! the start reads only the state: COMMITTED waits for the rename and the
//! router is ready; ABANDONED is a start failure.
//!
//! A drop of the start after the swap to COMMITTED (before the router
//! runs) waits for the rename on a thread of its own, then removes the
//! ready file while it is the router's own. A failure of a task after the
//! swap is a failure of the router that runs: its stop removes the ready
//! file, and the command exits with the code of that failure.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::oneshot;

use super::fail::{Stage, StartFailure};
use super::ready::ReadyFile;
use super::start::RouterHook;
use crate::router::live::{Cause, Commit, Live};
use crate::router::Router;

/// The document of the ready file for a number.
pub(super) type MakeDoc = Box<dyn FnOnce(u64) -> Value + Send>;

/// The inputs of the commit point.
pub(super) struct Point {
    pub router: Arc<Router>,
    pub cancel: Option<tokio::sync::watch::Receiver<bool>>,
    pub deadline: Option<tokio::time::Instant>,
    pub timeout: Option<Duration>,
    pub hidden: Vec<String>,
    /// Tests: a step just before the swap, and one just after it (before
    /// the rename).
    pub before: RouterHook,
    pub after: RouterHook,
    /// Tests: the thread of the writer does not start.
    pub no_writer: bool,
}

/// The end of the start, at a drop too: before the commit point it
/// abandons the start; after it (and before the router runs) it waits for
/// the rename and removes the ready file. `done` is set when the start
/// gives the router to its caller.
struct Guard {
    live: Arc<Live>,
    file: Option<Arc<ReadyFile>>,
    writer: Option<std::thread::JoinHandle<()>>,
    timer: Option<tokio::task::JoinHandle<()>>,
    done: bool,
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
        if self.done || self.live.abandon(Cause::Fault) {
            return;
        }
        if self.live.commit_state() != Commit::COMMITTED {
            return;
        }
        let Some(file) = self.file.take() else {
            return;
        };
        let writer = self.writer.take();
        let cleanup = move || {
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            file.remove_if_ours();
        };
        // The rename can still run: wait for it on a thread of its own.
        if std::thread::Builder::new()
            .name("route-ready-undo".into())
            .spawn(cleanup)
            .is_err()
        {
            tracing::debug!("route: no thread to remove the ready file");
        }
    }
}

/// What the writer of the ready file did.
struct Outcome {
    result: Result<(), StartFailure>,
    /// The writer asked for the swap and did not get it.
    lost: bool,
}

/// The checks of the committer: no stop request, the deadline not passed.
#[derive(Clone)]
struct Go {
    cancel: Option<tokio::sync::watch::Receiver<bool>>,
    deadline: Option<tokio::time::Instant>,
}

impl Go {
    /// `None` when the committer can go on; else the cause that stops it.
    fn refused(&self) -> Option<Cause> {
        if self.cancel.as_ref().is_some_and(|c| *c.borrow()) {
            return Some(Cause::Stop);
        }
        self.deadline
            .is_some_and(|end| tokio::time::Instant::now() >= end)
            .then_some(Cause::Deadline)
    }
}

impl Point {
    fn go(&self) -> Go {
        Go {
            cancel: self.cancel.clone(),
            deadline: self.deadline,
        }
    }

    /// The failure of an abandoned start: the first cause wins (the one
    /// that made the swap to ABANDONED). A fault of the start gives the
    /// own fault of the writer, if any.
    fn why(&self, writer: Option<StartFailure>, file: Option<&ReadyFile>) -> StartFailure {
        let live = &self.router.live;
        match live.abandon_cause() {
            Some(Cause::Stop) => super::start::stopped(Stage::Ready),
            Some(Cause::Deadline) => {
                super::start::late_after(self.timeout, Stage::Ready, &self.hidden)
            }
            Some(Cause::Task) => super::start::task_failure(
                &live.failure().unwrap_or_else(|| "a task failed".into()),
                &self.hidden,
            ),
            Some(Cause::Fault) | None => match (writer, file) {
                (Some(e), _) => e,
                (None, Some(file)) => file.unwritable("the writer of the ready file ended"),
                (None, None) => super::start::late_after(self.timeout, Stage::Ready, &self.hidden),
            },
        }
    }

    /// A timer that abandons the start at the deadline: a committer that
    /// comes back after it always loses.
    fn timer(&self, live: &Arc<Live>) -> Option<tokio::task::JoinHandle<()>> {
        let end = self.deadline?;
        let live = live.clone();
        Some(tokio::spawn(async move {
            tokio::time::sleep_until(end).await;
            live.abandon(Cause::Deadline);
        }))
    }

    /// Pass the commit point. With a ready file, `make` gives its document
    /// for a number. Ok: the start passed it (and the file has its name).
    pub(super) async fn pass(
        &self,
        ready: Option<(Arc<ReadyFile>, MakeDoc)>,
    ) -> Result<(), StartFailure> {
        let live = self.router.live.clone();
        let mut guard = Guard {
            live: live.clone(),
            file: None,
            writer: None,
            timer: self.timer(&live),
            done: false,
        };
        let Some((file, make)) = ready else {
            if let Some(hook) = &self.before {
                hook(&self.router);
            }
            let go = self.go();
            live.try_commit(|| go.refused());
            return match live.commit_state() {
                Commit::COMMITTED => {
                    guard.done = true;
                    Ok(())
                }
                _ => Err(self.why(None, None)),
            };
        };
        guard.file = Some(file.clone());
        let (mut rx, writer) = self.write(file.clone(), make);
        let Some(writer) = writer else {
            // A fault of the start: the first cause still wins (a deadline
            // that came first gives 75).
            if let Some(hook) = &self.before {
                hook(&self.router);
            }
            live.abandon(Cause::Fault);
            let own = file.unwritable("no thread for the writer of the ready file");
            return Err(self.why(Some(own), Some(file.as_ref())));
        };
        guard.writer = Some(writer);
        let deadline = async {
            match self.deadline {
                Some(end) => tokio::time::sleep_until(end).await,
                None => std::future::pending().await,
            }
        };
        let (first, cause) = tokio::select! {
            biased;
            outcome = &mut rx => (Some(outcome.ok()), None),
            () = super::start::stop_request(self.cancel.clone()) => (None, Some(Cause::Stop)),
            _ = self.router.door_failure() => (None, Some(Cause::Task)),
            () = deadline => (None, Some(Cause::Deadline)),
        };
        if let Some(cause) = cause {
            live.abandon(cause);
        }
        if live.commit_state() == Commit::COMMITTED {
            // A failure after the swap is a failure of the router that runs.
            live.rewake();
            // Wait for the rename (the watchdog of the command bounds it).
            let outcome = match first {
                Some(outcome) => outcome,
                None => (&mut rx).await.ok(),
            };
            let result = match outcome {
                Some(Outcome { result, .. }) => result,
                None => Err(file.unwritable("the writer of the ready file ended")),
            };
            // Ok: the caller owns the file now. A fault: the drop removes a
            // file that the writer made after all.
            guard.done = result.is_ok();
            return result;
        }
        // A fault of the writer before the swap: the start ends here too.
        live.abandon(Cause::Fault);
        let own = match first {
            Some(Some(Outcome {
                result: Err(e),
                lost: false,
            })) => Some(e),
            _ => None,
        };
        Err(self.why(own, Some(file.as_ref())))
    }

    /// The writer of the ready file, on a thread of its own: the end of
    /// the runtime never waits for it. `None` when no thread starts.
    fn write(
        &self,
        file: Arc<ReadyFile>,
        make: MakeDoc,
    ) -> (
        oneshot::Receiver<Outcome>,
        Option<std::thread::JoinHandle<()>>,
    ) {
        let (tx, rx) = oneshot::channel();
        let router = self.router.clone();
        let go = self.go();
        let (before, after) = (self.before.clone(), self.after.clone());
        let job = move || {
            let live = router.live.clone();
            let (mut asked, mut won) = (false, false);
            let result = file.write(make, || {
                if let Some(hook) = &before {
                    hook(&router);
                }
                asked = true;
                won = live.try_commit(|| go.refused());
                if won {
                    if let Some(hook) = &after {
                        hook(&router);
                    }
                }
                won
            });
            let _ = tx.send(Outcome {
                result,
                lost: asked && !won,
            });
        };
        if self.no_writer {
            return (rx, None);
        }
        let writer = std::thread::Builder::new()
            .name("route-ready".into())
            .spawn(job)
            .ok();
        (rx, writer)
    }
}
