//! What a relay says of a pair with no session to it: `GET /v1/status/NAME`,
//! with the connect token.

use std::time::Duration;

use pod_relay::pair::given::UNKNOWN_EXPIRY;
use pod_relay::pair::{renew, OperatorPart, PairError};
use pod_relay::reverse::Wire;

use super::pair_context;
use super::reason::Reason;
use crate::ws_relay::Relay;

/// The most sessions of one node that a relay carries at one time.
pub const RELAY_SESSIONS: u64 = 64;

/// The answer of a relay for one pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    /// The relay has the socket of the node.
    pub online: bool,
    /// The sessions that the relay carries now.
    pub sessions: u64,
    /// The end of the pair in milliseconds since the epoch, when the relay
    /// says it.
    pub expires: Option<u64>,
}

/// Why a relay gave no answer for a pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unasked {
    pub reason: Reason,
    /// One line with no token.
    pub why: String,
    /// The seconds that the relay asks to wait.
    pub retry_after_s: Option<u64>,
}

/// Ask `relay` for the pair `name` within `limit`. It opens no session.
pub async fn presence(
    relay: &Relay,
    name: &str,
    token: &str,
    limit: Duration,
) -> Result<Presence, Unasked> {
    let no = |reason: Reason, why: String| Unasked {
        reason,
        why,
        retry_after_s: None,
    };
    if relay.wire() != Wire::Tls {
        let why = "a relay with no TLS gives no state of a pair".to_string();
        return Err(no(Reason::Failed, why));
    }
    let part = OperatorPart::checked(
        &relay.primary().name(),
        name.to_string(),
        token.to_string().into(),
        UNKNOWN_EXPIRY,
        0,
    )
    .map_err(|e| no(Reason::Config, e.to_string()))?;
    let context = pair_context(relay);
    let asked = tokio::time::timeout(limit, renew::status(&context, &part)).await;
    let Ok(answer) = asked else {
        let why = format!("the relay did not answer in {} s", limit.as_secs());
        return Err(no(Reason::RelayUnreachable, why));
    };
    match answer {
        Ok(status) if status.halted => {
            let words = status.halt_reason.unwrap_or_default();
            let why = format!("the owner halted the pair: {words}");
            Err(no(
                Reason::NodeAbsent,
                why.trim_end_matches(": ").to_string(),
            ))
        }
        Ok(status) => Ok(Presence {
            online: status.online,
            sessions: status.sessions,
            expires: status.expires.and_then(|at| u64::try_from(at).ok()),
        }),
        Err(e) => {
            let (reason, retry_after_s) = why_unasked(&e);
            Err(Unasked {
                reason,
                why: pod_core::text::one_line(&e.to_string()),
                retry_after_s,
            })
        }
    }
}

/// Why a request to the relay about a pair failed, and the seconds that the relay
/// asks to wait.
pub(super) fn why_unasked(e: &PairError) -> (Reason, Option<u64>) {
    let reason = match e {
        PairError::Connect(e) => Reason::of_connect(e),
        PairError::RateLimited { .. } => Reason::Busy,
        PairError::Forbidden { detail, .. } => refused(detail),
        PairError::Failed { status: 429, .. } => Reason::Busy,
        PairError::Failed { status: 401, .. } => Reason::PairRefused,
        PairError::Failed { status: 407, .. } => Reason::ProxyRefused,
        PairError::BadLabel(_) => Reason::Config,
        _ => Reason::RelayUnreachable,
    };
    let retry_after_s = match e {
        PairError::RateLimited { retry_after, .. } => {
            retry_after.as_deref().and_then(|s| s.trim().parse().ok())
        }
        _ => None,
    };
    (reason, retry_after_s)
}

/// What a 403 with `detail` says: the relay in its own words, or a page of a
/// hop on the way.
fn refused(detail: &str) -> Reason {
    let words = detail.trim_start_matches([':', ' ']);
    if words.starts_with("reverse: pair stopped") || words.starts_with("reverse: pair expired") {
        Reason::PairOver
    } else if words.is_empty() || words.starts_with("reverse:") {
        Reason::PairRefused
    } else {
        Reason::ProxyRefused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_a_hop_on_the_way_is_no_refusal_of_the_relay() {
        for (detail, want) in [
            (": reverse: forbidden", Reason::PairRefused),
            (": reverse: forbidden\n", Reason::PairRefused),
            ("", Reason::PairRefused),
            (": reverse: pair stopped", Reason::PairOver),
            (": <html>Blocked</html>", Reason::ProxyRefused),
        ] {
            assert_eq!(refused(detail), want, "{detail:?}");
        }
    }
}
