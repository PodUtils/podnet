//! Persistence of the last winning MASQUE front door (`warp-door.json`) and
//! transport leg (`warp-leg.json`), including the `#1023` middlebox skip TTL.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// The door file of an identity file: `warp.json` gives `warp-door.json`.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn door_file_of(identity: &Path) -> PathBuf {
    let stem = identity
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "warp".into());
    identity.with_file_name(format!("{stem}-door.json"))
}

/// The leg file of an identity file: `warp.json` gives `warp-leg.json`.
pub(super) fn leg_file_of(identity: &Path) -> PathBuf {
    let stem = identity
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "warp".into());
    identity.with_file_name(format!("{stem}-leg.json"))
}

pub(super) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Load the previously winning MASQUE front door for `identity`, if still valid.
pub(super) fn load_door(identity: &Path, warp: &pod_warp::Warp) -> Option<SocketAddr> {
    let text = std::fs::read_to_string(door_file_of(identity)).ok()?;
    let doors = warp.device().masque_endpoints();
    pod_warp::door::door_from(&text, unix_now(), &doors)
}

/// Load the persisted leg state (`relay_first` and `#1023` `direct_stopped`
/// remaining TTL) for `relay` from `leg_file`.
pub(super) fn load_leg_state(
    leg_file: Option<&Path>,
    relay: Option<&pod_warp::Relay>,
) -> pod_warp::leg::LegState {
    let (Some(relay), Some(path)) = (relay, leg_file) else {
        return pod_warp::leg::LegState::default();
    };
    let state = std::fs::read_to_string(path)
        .map(|text| pod_warp::leg::leg_state_from(&text, unix_now(), &relay.name))
        .unwrap_or_default();
    if state.direct_stopped {
        tracing::debug!("the last run hit a TLS middlebox; skipping direct and dialing the relay");
    } else if state.relay_first {
        tracing::debug!("the last run used the relay; it goes first");
    }
    state
}

/// Keep the door that carried data (issue 133) and the leg that changed
/// (issue 126, #1023). A failure to write is not an error.
pub(super) fn keep_files(warp: &pod_warp::Warp, leg_file: Option<&Path>, foreign: bool) {
    let Some(leg_path) = leg_file.filter(|_| !foreign) else {
        return;
    };
    let now = unix_now();
    if let Some(door) = warp.won_door() {
        let path = leg_path.with_file_name(
            leg_path
                .file_name()
                .map(|n| n.to_string_lossy().replace("-leg.json", "-door.json"))
                .unwrap_or_else(|| "warp-door.json".into()),
        );
        let old = std::fs::read_to_string(&path).ok();
        if old
            .and_then(|t| pod_warp::door::door_from(&t, now, &[door]))
            .is_none()
        {
            let text = pod_warp::door::door_text(door, now);
            if let Err(err) = super::write_private(&path, text.as_bytes()) {
                tracing::debug!(error = %err, path = %path.display(), "the door file is not written");
            }
        }
    }
    if let (Some(leg), Some(relay)) = (warp.take_leg_change(), warp.settings().relay.as_ref()) {
        let text = pod_warp::leg::leg_text_with(leg, now, &relay.name, warp.direct_stopped());
        if let Err(err) = super::write_private(leg_path, text.as_bytes()) {
            tracing::debug!(error = %err, path = %leg_path.display(), "the leg file is not written");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middlebox_leg_state_persists_direct_stopped_ttl() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("warp-leg.json");
        let relay_name = "https://tcp.ssh.relay.ajam.dev";
        let text =
            pod_warp::leg::leg_text_with(pod_warp::leg::Leg::Relay, unix_now(), relay_name, true);
        std::fs::write(&path, text).unwrap();
        let relay = pod_warp::Relay::new(std::sync::Arc::new(crate::dialers::Direct), relay_name);
        let state = load_leg_state(Some(&path), Some(&relay));
        assert!(state.relay_first);
        assert!(state.direct_stopped);
        assert!(state.direct_stopped_remaining.is_some());
    }
}
