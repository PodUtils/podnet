//! What a relay publishes about the sessions of a pair: the most bytes of
//! one session and the bytes that it holds for a slow receiver
//! (`limits.max_reverse_session_bytes` and `limits.reverse_queue_bytes` of
//! `/relays.json`). `pod-relay` keeps the document for a day in the state
//! directory. The moves and the window of a session follow it.

use std::time::Duration;

use pod_relay::forward_layer::{kept, offer};
use pod_relay::relay::{reverse_cap, reverse_queue};
use pod_relay::reverse::Wire;

use crate::ws_relay::Relay;

/// The most time that a node waits for the document before it goes online.
pub(super) const NODE_READS: Duration = Duration::from_secs(2);
/// The most time that a session that is open waits for the document: a
/// window that is too small costs more on a long copy, and the document is
/// read one time a day.
pub(crate) const SESSION_WAITS: Duration = Duration::from_millis(500);

/// The limits of the sessions of a pair at one relay. `None`: the relay
/// published nothing, or its document was not read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Published {
    /// The most bytes of one session, both ways.
    pub cap: Option<u64>,
    /// The bytes that can wait at the relay for one receiver.
    pub queue: Option<u64>,
}

/// What the state directory has of the first host of `relay`.
pub(super) fn published(relay: &Relay) -> Published {
    Published {
        cap: reverse_cap(relay.ctx(), relay.primary()),
        queue: reverse_queue(relay.ctx(), relay.primary()),
    }
}

/// Read the document of the first host of `relay` within `limit`, when there
/// is no document of the last day, and keep it. A failure is no failure of
/// the session: the limits stay unknown.
pub(crate) async fn learn(relay: &Relay, limit: Duration) {
    let (ctx, host) = (relay.ctx(), relay.primary());
    if relay.wire() != Wire::Tls || kept::kept_now(&ctx.cache, host).is_some() {
        return;
    }
    let trust = crate::trust::ws_trust();
    let asked = tokio::time::timeout(limit, offer::ask(ctx, host, &trust, limit)).await;
    match asked {
        Ok(Ok(offered)) => kept::keep_now(&ctx.cache, host, &offered),
        Ok(Err(why)) => tracing::debug!("the limits of the relay are not known: {why}"),
        Err(_) => tracing::debug!("the limits of the relay did not come in time"),
    }
}

/// The relay ended a session at a byte limit that its document did not give:
/// read the document again for the next session.
pub(super) fn forget(relay: &Relay) {
    kept::forget(&relay.ctx().cache, relay.primary());
}
