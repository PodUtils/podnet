//! A router that runs, and its clean stop (P8).
//!
//! The stop has one owner, in this order: `STOPPING=1`; the verbs of the
//! control socket close (a verb that runs ends first); the writer of the
//! ready file ends; the control socket closes; each door, DNS door, pump
//! and task that holds a published listener ends (joined, with a time
//! limit); the kernel mode goes; the ready file goes while it is the file
//! that the router wrote last. The socket files stay, as in
//! v0.4.0-beta.27: the next start removes a stale one. One line gives the
//! count of the listeners that closed. A router that is dropped with no
//! whole stop (a panic, a drop of its task) aborts its tasks, removes its
//! kernel mode and its ready file, with no wait for the tasks.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use tokio::task::JoinSet;

use super::notify::Notices;
use super::ready::ReadyFile;
use crate::router::live::Phase;
use crate::router::{kernel, Router};

pub(super) type Watch = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

/// The longest wait for the tasks of the router at its stop.
const JOIN_LIMIT: Duration = Duration::from_secs(5);

/// A router that runs: [`Running::wait`], then [`Running::stop`].
pub struct Running {
    pub router: Arc<Router>,
    /// The ready file of `--ready-file`.
    pub(super) ready: Option<Arc<ReadyFile>>,
    /// The ready document of `--detach` and `--name`, with the identity.
    pub ready_doc: serde_json::Value,
    pub(super) servers: JoinSet<Result<()>>,
    pub(super) kernel: Option<(kernel::Plan, std::os::unix::net::UnixDatagram)>,
    pub(super) watch: Option<Watch>,
    pub(super) updater: Option<tokio::task::JoinHandle<()>>,
    pub(super) notices: Arc<Notices>,
    /// The router serves a control socket.
    pub(super) control: bool,
    pub(super) stopped: bool,
}

impl Running {
    /// Serve until `end` (a stop signal, `--run-for`), a door or a guest
    /// of the file stops, a server stops, or the kernel probe fails.
    pub async fn wait(&mut self, end: impl Future<Output = ()>) -> Result<()> {
        let router = self.router.clone();
        let mut watch = self
            .watch
            .take()
            .unwrap_or_else(|| Box::pin(std::future::pending()));
        tokio::select! {
            _ = end => Ok(()),
            _ = router.probe_forever() => Ok(()),
            failed = &mut watch => {
                use anyhow::Context as _;
                failed.context("kernel probe")
            }
            Some(ended) = self.servers.join_next() => {
                use anyhow::Context as _;
                ended.context("a server stopped")?
            }
            failed = router.door_failure() => Err(failed),
        }
    }

    /// The clean stop (see the module). The count of the listeners that
    /// closed.
    pub async fn stop(mut self) -> usize {
        let until = tokio::time::Instant::now() + JOIN_LIMIT;
        self.notices.stopping();
        let live = &self.router.live;
        live.set_phase(Phase::Closing);
        if let Some(updater) = self.updater.take() {
            updater.abort();
            let _ = tokio::time::timeout_at(until, updater).await;
        }
        let control = usize::from(self.control);
        self.servers.abort_all();
        while tokio::time::timeout_at(until, self.servers.join_next())
            .await
            .ok()
            .flatten()
            .is_some()
        {}
        // A verb of the control socket that runs ends before the stop goes on.
        let verbs = live.drained(until).await;
        let listeners = live.door_listeners() + live.guests.listeners() + control;
        let guests = live.guests.all();
        let mut closed = live.halt().join(until).await;
        for guest in &guests {
            closed &= guest.life.quiet(until).await;
        }
        live.guests.save(until).await;
        // The try of an optional network that registers a device saves it.
        crate::router::optional::settled().await;
        if let Some((plan, _lock)) = self.kernel.take() {
            if let Err(e) = kernel::remove(&plan) {
                eprintln!("podnet: route  kernel: {e:#}");
            }
        }
        if let Some(file) = &self.ready {
            file.remove_if_ours();
        }
        self.stopped = true;
        if closed && verbs {
            tracing::info!(
                kind = "route.stop",
                "route: stopped, released {listeners} listeners"
            );
        } else {
            tracing::warn!(
                kind = "route.stop",
                "route: stopped; of {listeners} listeners, some tasks did not end in {} s",
                JOIN_LIMIT.as_secs()
            );
        }
        listeners
    }
}

impl Drop for Running {
    /// A router that ends with no whole [`Running::stop`] (a panic, a drop
    /// of its task, a stop that did not end) still aborts its tasks and
    /// removes its kernel mode and its ready file, with no wait.
    fn drop(&mut self) {
        if self.stopped {
            return;
        }
        self.router.live.set_phase(Phase::Closing);
        if let Some(updater) = self.updater.take() {
            updater.abort();
        }
        self.servers.abort_all();
        self.router.live.halt();
        if let Some((plan, _lock)) = self.kernel.take() {
            let _ = kernel::remove(&plan);
        }
        if let Some(file) = &self.ready {
            file.remove_if_ours();
        }
    }
}
