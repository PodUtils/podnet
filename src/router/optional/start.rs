//! One start of a network of the file, on a task of its own.
//!
//! A start goes on while nobody polls it, and a panic is a failure. When the
//! caller gives it up (a failure of another network, a stop, the limit of a
//! try), the start ends at once, unless the network can hold an identity
//! that no file has yet ([`Network::unsaved`]): then it goes on until the
//! identity is saved, [`SETTLE`] at most, and its link closes.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures::FutureExt as _;
use tokio::sync::oneshot;
use tracing::instrument::WithSubscriber as _;

use super::file_fault;
use crate::network::{BoxFuture, Class, Ctx, Failure, Link, Network, Stage};

/// The longest time that a start that was given up goes on.
pub const SETTLE: Duration = Duration::from_secs(3);
/// How often such a start looks for its saved identity.
const LOOK: Duration = Duration::from_millis(20);

/// The starts of this process that were given up and go on.
static SETTLING: AtomicUsize = AtomicUsize::new(0);

/// A start that runs: its link, or why there is none.
pub(in crate::router) type Try = BoxFuture<'static, Result<Link>>;

struct Settling;

impl Settling {
    fn new() -> Settling {
        SETTLING.fetch_add(1, Ordering::SeqCst);
        Settling
    }
}

impl Drop for Settling {
    fn drop(&mut self) {
        SETTLING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Wait until no start that was given up goes on, [`SETTLE`] and a little
/// more at most.
pub(in crate::router) async fn settled() {
    let end = tokio::time::Instant::now() + SETTLE + LOOK * 5;
    while SETTLING.load(Ordering::SeqCst) > 0 && tokio::time::Instant::now() < end {
        tokio::time::sleep(LOOK).await;
    }
}

/// The caller of a start. Its drop gives the start up; the count of
/// [`settled`] has the start from that moment.
struct Caller {
    task: tokio::task::JoinHandle<Result<Link>>,
    give_up: Option<oneshot::Sender<Settling>>,
}

impl Drop for Caller {
    fn drop(&mut self) {
        if let Some(give_up) = self.give_up.take() {
            // A start that ended took its result with it.
            let _ = give_up.send(Settling::new());
        }
    }
}

/// Start `network`. With `checked`, the start is good only when the link has
/// a way out and its daemon runs.
pub(in crate::router) fn start(network: Arc<dyn Network>, ctx: Ctx, checked: bool) -> Try {
    let (give_up, given_up) = oneshot::channel::<Settling>();
    let task = tokio::spawn(run(network, ctx, checked, given_up));
    caller(task, give_up)
}

/// One more try of an optional network ([`quiet`]).
pub(in crate::router) fn again(network: Arc<dyn Network>, ctx: Ctx) -> Try {
    quiet(network, ctx, true)
}

/// [`start`] for one more try. An outage has many of them, and each writes
/// some lines of its lower layers: below the level debug they go nowhere, and
/// the caller writes its own lines.
pub(in crate::router) fn quiet(network: Arc<dyn Network>, ctx: Ctx, checked: bool) -> Try {
    if tracing::enabled!(tracing::Level::DEBUG) {
        return start(network, ctx, checked);
    }
    let (give_up, given_up) = oneshot::channel::<Settling>();
    let work = run(network, ctx, checked, given_up);
    let quiet = tracing::subscriber::NoSubscriber::default();
    caller(tokio::spawn(work.with_subscriber(quiet)), give_up)
}

fn caller(task: tokio::task::JoinHandle<Result<Link>>, give_up: oneshot::Sender<Settling>) -> Try {
    let mut caller = Caller {
        task,
        give_up: Some(give_up),
    };
    Box::pin(async move {
        let done = (&mut caller.task).await;
        caller.give_up.take();
        done.unwrap_or_else(|_| Err(anyhow::anyhow!("the start of the network panicked")))
    })
}

/// Start an optional network. A fault of the file that shows at once is the
/// error: it is a fault also for an optional network.
pub(in crate::router) fn first(network: Arc<dyn Network>, ctx: Ctx) -> Result<Try> {
    let (give_up, given_up) = oneshot::channel::<Settling>();
    let mut work = Box::pin(run(network, ctx, true, given_up));
    match (&mut work).now_or_never() {
        Some(Err(e)) if file_fault(&e) => Err(e),
        Some(done) => Ok(Box::pin(std::future::ready(done))),
        None => Ok(caller(tokio::spawn(work), give_up)),
    }
}

async fn run(
    network: Arc<dyn Network>,
    ctx: Ctx,
    checked: bool,
    given_up: oneshot::Receiver<Settling>,
) -> Result<Link> {
    let up = network.up(&ctx);
    tokio::pin!(up);
    let settling = tokio::select! {
        biased;
        done = &mut up => return match checked {
            true => check(done?).await,
            false => done,
        },
        // No signal at all: the caller has the result in another way.
        settling = given_up => settling,
    };
    let end = tokio::time::Instant::now() + SETTLE;
    while network.unsaved(&ctx) && tokio::time::Instant::now() < end {
        if let Ok(done) = tokio::time::timeout(LOOK, &mut up).await {
            if let Ok(link) = done {
                let _ = tokio::time::timeout_at(end, link.close()).await;
            }
            break;
        }
    }
    drop(settling);
    anyhow::bail!("the start was given up")
}

async fn check(link: Link) -> Result<Link> {
    let why = match link.status["state"].as_str() {
        _ if link.way.is_none() => "the network gives no way out".to_string(),
        Some(state) if state != "Running" => format!("its daemon is in the state {state}"),
        _ => return Ok(link),
    };
    link.close().await;
    Err(Failure::new(Stage::Connect, Class::Unavailable, why).into())
}
