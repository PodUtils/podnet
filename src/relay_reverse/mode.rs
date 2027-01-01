//! The mode of the sessions of a pair: the resumable layer or the plain
//! bytes. A pair states it ([`Pair::layer`]), its two ends follow the
//! statement, and a flag at one end wins over it.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use anyhow::Result;
use futures::future::BoxFuture;
use pod_relay::reverse::{Layered, LocalHandler};

use super::board::Counts;
use super::{local_handler, node, roomy, run_pairs, NodeEnd, Pair, Places, Roomy, Target};

/// The mode of a node: the flag of the command line, else what the pair
/// states. A pair that states nothing has a plain node.
fn node_layer(force: Option<bool>, states: Option<bool>) -> bool {
    force.or(states).unwrap_or(false)
}

/// The mode of an operator: the flag of the command line, else what the pair
/// or the token states. `None`: nothing states it. The session is then
/// plain, and one line names `--resume`.
pub fn operator_layer(name: &str, force: Option<bool>, states: Option<bool>) -> bool {
    match force.or(states) {
        Some(layer) => layer,
        None => {
            tracing::info!(
                "the pair {name} does not state the resumable layer: the session runs in the plain mode, and it ends at the limits of the relay; when the node runs relay node --resume, use --resume here too"
            );
            false
        }
    }
}

/// Warn that the flag of the node is not what `pair` states: its operators
/// follow the pair.
pub(crate) fn warn_forced(pair: &Pair, force: Option<bool>) {
    let name = &pair.name;
    let several = matches!(pair.ways(), Ok(Some(_)));
    match (force, pair.layer()) {
        (Some(false), _) if several => tracing::warn!(
            "the pair {name} has several ways, and this node runs the plain mode: no operator gets a session with the file or the text of this pair; run the node with no --plain, or make a new pair with --plain"
        ),
        (Some(true), Some(false)) => tracing::warn!(
            "the pair {name} states the plain mode, and this node runs the resumable layer: each operator needs --resume, or make a new pair with no --plain"
        ),
        (Some(false), Some(true)) => tracing::warn!(
            "the pair {name} states the resumable layer, and this node runs the plain mode: each operator needs --plain, or make a new pair with --plain"
        ),
        _ => {}
    }
}

/// Run the node of `pair` until the pair ends, as [`super::run_node`], each
/// session in the mode of `force`, else in the mode that the pair states.
/// The next stored pair of `follow` has the mode that it states itself. `places`
/// are the ones of the resumable layer; a plain session ends with its leg, and
/// the limit of the relay alone holds for it.
pub async fn run_node_by_sign(
    follow: Option<&Path>,
    pair: Pair,
    target: &Target,
    force: Option<bool>,
    places: Places,
) -> Result<()> {
    let by_sign = BySign::new(follow, target, force, places);
    run_pairs(follow, pair, |pair| by_sign.run(pair)).await
}

/// The nodes of the pairs of one command, each in its mode.
pub(crate) struct BySign<'a> {
    follow: Option<&'a Path>,
    target: &'a Target,
    force: Option<bool>,
    places: Places,
    shown: String,
    plain: Arc<LocalHandler>,
    /// One replay budget for all the pairs of the node.
    layer: OnceLock<(Arc<Layered<Roomy<LocalHandler>>>, Counts)>,
}

impl<'a> BySign<'a> {
    pub(crate) fn new(
        follow: Option<&'a Path>,
        target: &'a Target,
        force: Option<bool>,
        places: Places,
    ) -> BySign<'a> {
        BySign {
            follow,
            target,
            force,
            places,
            shown: target.to_string(),
            plain: Arc::new(local_handler(target)),
            layer: OnceLock::new(),
        }
    }

    /// The target, for a line.
    pub(crate) fn shown(&self) -> &str {
        &self.shown
    }

    /// The node of `pair` until the pair ends.
    pub(crate) fn run(&self, pair: Pair) -> BoxFuture<'_, NodeEnd> {
        warn_forced(&pair, self.force);
        let command = Some(self.follow);
        if node_layer(self.force, pair.layer()) {
            let layered = || {
                let (handler, counts) = roomy(local_handler(self.target), self.places);
                (Arc::new(handler), counts)
            };
            let (handler, counts) = self.layer.get_or_init(layered).clone();
            Box::pin(node(pair, handler, &self.shown, command, Some(counts)))
        } else {
            Box::pin(node(pair, self.plain.clone(), &self.shown, command, None))
        }
    }
}
