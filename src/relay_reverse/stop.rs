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

#[cfg(test)]
mod tests {
    use super::*;

    fn record(
        name: &str,
        command: &str,
        args: &[&str],
        pair: Option<&str>,
    ) -> crate::instances::Record {
        crate::instances::Record {
            name: name.into(),
            pid: 1,
            supervisor: None,
            started: 0,
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            hash: String::new(),
            cwd: "/".into(),
            state: "ready".into(),
            ready: pair.map(|p| serde_json::json!({ "pair": p })),
            log: String::new(),
            restarts: 0,
            retry_after_s: None,
        }
    }

    // Issue 119: relay stop finds the node instances of its pair.
    #[test]
    fn the_instances_of_a_pair() {
        let records = [
            record("relay-node-a1", "relay node", &[], Some("ssh-box")),
            record(
                "relay-node-b2",
                "relay node",
                &["relay", "node", "ssh-box"],
                None,
            ),
            record("relay-node-c3", "relay node", &[], Some("other")),
            record("ssh-box", "tunnel", &["ssh-box"], None),
        ];
        assert_eq!(
            instances_of_pair(&records, "ssh-box"),
            ["relay-node-a1", "relay-node-b2"]
        );
    }
}
