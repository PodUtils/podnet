//! The node of a pair: one run of the node of `pod-relay`, and the next stored
//! pair after it.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use futures::future::BoxFuture;
use pod_relay::pair::given::UNKNOWN_EXPIRY;
use pod_relay::reverse::{self as road, Exit, Handler, HALF_CLOSE_IDLE};
use tokio::sync::Notify;

use super::board::{self, Counts};
use super::reason::Reason;
use super::{left_of, life, limits, pairfile, ready_document, Pair, TIMEOUT};
use crate::exit::{fault, Fault};
use crate::ws_relay::Relay;

/// The start of the line of `pod-relay` for a node whose name another node
/// took (`reverse::older::STANDS_BACK`).
const REPLACED: &str = "another node of this pair took the name";

/// How the node of a pair ended.
pub(crate) struct NodeEnd {
    result: Result<()>,
    pair: Pair,
    /// A new pair helps: the pair is over, or the relay holds its name.
    next: Option<&'static str>,
    /// The owner stopped the pair.
    stopped: bool,
}

/// The words of `pod-relay` for a node whose token the relay refused.
const TOKEN_REFUSED: &str = "the relay refused the node's token (";

/// Whether `why` says that the relay refused the node's token.
pub(super) fn token_refused(why: &str) -> bool {
    why.starts_with(TOKEN_REFUSED)
}

/// Whether the relay refused the node's token because the owner stopped the pair:
/// its 403 says so in these words alone. Each other 403 can have another cause.
/// `Cause::Stopped` of pod-ways replaces this comparison (podcrates T-4656).
pub(super) fn says_stopped(why: &str) -> bool {
    why.strip_prefix(TOKEN_REFUSED)
        .is_some_and(|said| said.starts_with("403: reverse: pair stopped)"))
}

impl NodeEnd {
    /// The end of a node whose pair the owner stopped. No next pair helps.
    pub(crate) fn stopped(pair: Pair) -> NodeEnd {
        let words = super::ways_file::stopped_error(&pair.name);
        NodeEnd {
            stopped: true,
            ..NodeEnd::failed(pair, words)
        }
    }

    /// Mark a pair with several ways that the owner stopped: no new start of a node
    /// stands at another way for it.
    pub(crate) fn marked(self) -> NodeEnd {
        let part = self
            .pair
            .ways_file()
            .filter(|part| self.stopped && part.exists());
        if let Some(Err(e)) = part.map(|part| super::ways_file::mark_stopped(&part)) {
            tracing::warn!(
                "the pair {} is stopped, and has no mark: {e:#}",
                self.pair.name
            );
        }
        self
    }

    /// The end of a node that a new pair does not help.
    pub(crate) fn failed(pair: Pair, error: anyhow::Error) -> NodeEnd {
        NodeEnd {
            result: Err(error),
            pair,
            next: None,
            stopped: false,
        }
    }

    /// The end of a node that goes on with the next pair, for the reason `next`.
    pub(crate) fn next(pair: Pair, next: &'static str) -> NodeEnd {
        let over = anyhow::anyhow!(
            "the pair {}: {next}; make a new pair (podnet relay pair)",
            pair.name
        );
        NodeEnd {
            result: Err(Reason::PairOver.fault(Fault::Config, over)),
            pair,
            next: Some(next),
            stopped: false,
        }
    }
}

/// Run `serve` for `pair` until the pair ends, and then for the next stored
/// pair of `follow`. `serve` gives its pair back.
pub(crate) async fn run_pairs<'a>(
    follow: Option<&Path>,
    pair: Pair,
    mut serve: impl FnMut(Pair) -> BoxFuture<'a, NodeEnd>,
) -> Result<()> {
    let mut pair = pair;
    loop {
        let end = serve(pair).await;
        let next = match (follow, end.next) {
            (Some(dir), Some(why)) => pairfile::next(dir, &end.pair.inner).map(|next| (next, why)),
            _ => None,
        };
        let Some((next, reason)) = next else {
            return end.result;
        };
        crate::report::hide(next.node_token());
        tracing::warn!(
            old = %end.pair.name,
            new = %next.name,
            expires = %pod_core::clock::utc_minutes(next.expires / 1000),
            reason,
            "the node takes the next stored pair"
        );
        pair = next;
    }
}

/// The node of `pair` for a service of the process that is not a node
/// command (the transit of a transfer, T-104): no expiry warnings, no next
/// pair, and no ready document, so the signals of the process keep their
/// default action. It ends as `run_node_with` ends.
pub async fn serve_pair<H: Handler>(pair: Pair, handler: Arc<H>, shown: &str) -> Result<()> {
    node(pair, handler, shown, None, None).await.result
}

/// The node of `pair` until the relay ends the pair, or a fault that a new
/// socket would repeat. Gives `pair` back. `command`: the node of a node
/// command, which sends its ready document when it is online and warns before
/// the end of a pair that is not renewed; in it, the directory of the next
/// pairs. `counts` gives the sessions of the node, for its state.
pub(crate) async fn node<H: Handler>(
    pair: Pair,
    handler: Arc<H>,
    shown: &str,
    command: Option<Option<&Path>>,
    counts: Option<Counts>,
) -> NodeEnd {
    let relay = match Relay::single(&pair.relay, None) {
        Ok(relay) => relay,
        Err(err) => {
            return NodeEnd {
                result: Err(fault(Fault::Config, err)),
                pair,
                next: None,
                stopped: false,
            }
        }
    };
    let life = life::Life::new(&pair);
    // The older socket of the pair is this node's own only when no other
    // program runs the pair.
    let held = pair.file.as_deref().and_then(life::lock);
    let Pair {
        name,
        expires: _,
        relay: url,
        file,
        inner,
    } = pair;
    limits::learn(&relay, limits::NODE_READS).await;
    let replaced = AtomicBool::new(false);
    let tries = life::Tries::new(false);
    let online = Notify::new();
    let say = |line: String| {
        life.heard(&line);
        if line.starts_with(REPLACED) {
            replaced.store(true, Ordering::SeqCst);
        }
        if line.starts_with("online") {
            tries.says(&line, Instant::now());
            replaced.store(false, Ordering::SeqCst);
            tracing::info!(name = %name, target = %shown, "the node is connected to the relay");
            online.notify_one();
        } else if tries.says(&line, Instant::now()) {
            tracing::warn!(name = %name, relay = %url, "{line}");
        } else {
            tracing::debug!(name = %name, relay = %url, "{line}");
        }
    };
    let trust = crate::trust::ws_trust();
    let ending = inner.with_expiry(inner.expires_ms);
    // An end that passed says nothing: another program can have renewed the
    // pair. `pod-relay` renews no pair whose end passed, and it renews one
    // whose end is not known.
    let passed = left_of(life.ends()).is_zero();
    let mut config = road::NodeConfig {
        pair: match passed {
            true => inner.with_expiry(UNKNOWN_EXPIRY),
            false => inner,
        },
        label: None,
        trust: &trust,
        ctx: relay.ctx(),
        timeout: TIMEOUT,
        settings: road::Settings {
            half_close: Some(HALF_CLOSE_IDLE),
            pair_file: file.clone(),
            replace: held.is_some(),
            ..road::Settings::default()
        },
        repair: None,
        wire: relay.wire(),
        say: Some(&say),
    };
    let warnings = async {
        match command {
            Some(follow) => life.warn(follow.is_some()).await,
            None => std::future::pending().await,
        }
    };
    let board = async {
        online.notified().await;
        if command.is_none() {
            return std::future::pending().await;
        }
        let ready = || ready_document(&name, &url, life.ends(), shown);
        board::keep(file.as_deref(), ready, || life.is_offline(), counts).await
    };
    let exit = tokio::select! {
        exit = road::run(&mut config, handler, life.over(command.flatten(), &ending)) => exit,
        () = warnings => unreachable!("the warnings do not end"),
        () = board => unreachable!("the board does not end"),
    };
    let unknown = config.pair.expires_ms == UNKNOWN_EXPIRY;
    let inner = match unknown {
        true => ending,
        false => config.pair,
    };
    let pair = Pair::of(inner, url.clone(), file);
    let name = &name;
    let mut next = None;
    let stopped = match &exit {
        Exit::PairStopped => true,
        Exit::Forbidden(why) => says_stopped(why),
        _ => false,
    };
    let exit = match exit {
        // `pod-relay` cannot take a refusal for the end of the pair when it
        // does not know that end.
        Exit::Forbidden(_) if unknown => Exit::PairExpired,
        exit => exit,
    };
    let reason = match &exit {
        Exit::Stopped | Exit::PairExpired | Exit::PairStopped => Reason::PairOver,
        Exit::Forbidden(why) if says_stopped(why) => Reason::PairOver,
        Exit::Forbidden(_) => Reason::PairRefused,
        Exit::NameInUse => Reason::NameTaken,
        Exit::Unusable(_) | Exit::NoReverseRoad(_) => Reason::Config,
    };
    let (class, why) = match exit {
        // The only stop is an end that passed at a relay that is away.
        Exit::Stopped | Exit::PairExpired => {
            next = Some("the pair expired");
            (
                Fault::Config,
                format!("the pair {name} expired; make a new pair (podnet relay pair)"),
            )
        }
        Exit::PairStopped => (
            Fault::Config,
            format!("the relay ended the node {name}: the operator stopped the pair; make a new pair (podnet relay pair)"),
        ),
        // The words give the refusal, and how the socket before it ended.
        Exit::Forbidden(why) => (
            Fault::Config,
            format!("the node {name}: {why}: the pair is stopped or the token is wrong; make a new pair (podnet relay pair)"),
        ),
        // T-1043: a new start of this node would take the name back, and the
        // two nodes would throw each other out. This class has no new start.
        Exit::NameInUse if replaced.load(Ordering::SeqCst) => {
            next = Some("another node took the name");
            (
                Fault::Config,
                format!("another node took the name {name} at the relay: two nodes use one pair; make a pair for each node (podnet relay pair)"),
            )
        }
        // T-406: 409 for the name, by another node or by the lost socket
        // of this node that the relay still holds (pod-relay ends the node
        // after `lost_hold`).
        Exit::NameInUse => {
            next = Some("the relay holds the name (409)");
            (
                Fault::Unavailable,
                format!("the relay holds the name {name} (409): another node, or the lost socket of this node; make a new pair (podnet relay pair) or use another relay"),
            )
        }
        Exit::Unusable(why) => (
            Fault::Config,
            format!("the node {name} cannot connect to the relay: {why}"),
        ),
        Exit::NoReverseRoad(why) => (Fault::Config, format!("the node {name}: {why}")),
    };
    NodeEnd {
        result: Err(reason.fault(class, anyhow::anyhow!(why))),
        pair,
        next,
        stopped,
    }
}
