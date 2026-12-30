//! The stop of a pair by its owner: at the relay, and the wait for the nodes of this
//! host.

use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Result};
use pod_relay::pair::PairError;

use super::{pair_context, Pair};
use crate::ws_relay::Relay;

/// Stop the node of `pair` and its sessions at the relay
/// (`POST /v1/stop/NAME` with the stop token). False: the relay answered in its own
/// words that it takes no token of the pair, so the pair was over before.
pub async fn stop(pair: &Pair) -> Result<bool> {
    if pair.stop_token().is_empty() {
        bail!("the pair {} has no stop token", pair.name);
    }
    let relay = Relay::single(&pair.relay, None)?;
    match pod_relay::pair::stop(&pair_context(&relay), &pair.inner).await {
        Ok(_) => Ok(true),
        Err(PairError::Forbidden { detail, .. })
            if [": reverse: forbidden", ": reverse: pair stopped"].contains(&detail.trim_end()) =>
        {
            Ok(false)
        }
        Err(e) => Err(anyhow::anyhow!("the relay did not stop {}: {e}", pair.name)),
    }
}

/// Wait until no node of this host holds the lock of the pair file `file`, for the
/// time that a node needs to see its mark. False: one still runs.
pub async fn nodes_ended(file: &Path) -> bool {
    for _ in 0..20 {
        if super::life::lock(file).is_some() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    false
}

/// The detached instances that serve the node of the pair `name` (issue
/// 119: `relay stop` stops them too).
pub fn instances_of_pair(records: &[crate::instances::Record], name: &str) -> Vec<String> {
    records
        .iter()
        .filter(|r| r.command.starts_with("relay node"))
        .filter(|r| {
            r.ready
                .as_ref()
                .and_then(|d| d.get("pair"))
                .and_then(|v| v.as_str())
                .map(|p| p == name)
                .unwrap_or_else(|| r.args.iter().any(|a| a == name))
        })
        .map(|r| r.name.clone())
        .collect()
}
