//! The mode of the sessions of a pair: the resumable layer or the plain
//! bytes. A pair states it ([`Pair::layer`]), its two ends follow the
//! statement, and a flag at one end wins over it.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use anyhow::Result;

use super::{layered_with, local_handler, node, run_pairs, Pair, Places, Target};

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
pub(super) fn warn_forced(pair: &Pair, force: Option<bool>) {
    let name = &pair.name;
    match (force, pair.layer()) {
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
    let shown = target.to_string();
    let plain = Arc::new(local_handler(target));
    // One replay budget for all the pairs of the node.
    let layer = OnceLock::new();
    run_pairs(follow, pair, |pair| {
        warn_forced(&pair, force);
        if node_layer(force, pair.layer()) {
            let handler =
                layer.get_or_init(|| Arc::new(layered_with(local_handler(target), places)));
            Box::pin(node(pair, handler.clone(), &shown, Some(follow)))
        } else {
            Box::pin(node(pair, plain.clone(), &shown, Some(follow)))
        }
    })
    .await
}
