//! The planned renewal of a session of `warp tun`, when its end is known:
//! `--session-max-age`, or the limits of the relay that carries it.
//!
//! WARP resets the open TCP connections at a new session. So a renewal waits
//! for a moment with no open TCP connection. At the limit it does not wait.
//! The bytes of a relay session have no such limit here: the count of podnet
//! is lower than the one of the relay, and a renewal would cut a large copy
//! that the relay lets go on.

use std::time::Duration;

use pod_warp::net::Renew;
use tokio::time::Instant;

use super::firewall::Firewall;
use super::MasqueSession;

/// The time between two looks at the connections.
const LOOK: Duration = Duration::from_secs(1);
/// The new session opens this long before the known end of the old one.
const LEAD: Duration = Duration::from_secs(10);
/// A renewal of a relay session looks for a quiet moment in this time before
/// the end, or in the last fifth of a shorter session.
const RELAY_QUIET: Duration = Duration::from_secs(30 * 60);

/// When a session needs a new one.
pub(super) struct Plan {
    opened: Instant,
    max_age: Option<Duration>,
    /// Whether the budget of the relay is spent, and the time after which the
    /// relay ends the session.
    relay: Option<(Renew, Duration)>,
}

impl Plan {
    pub(super) fn of(session: &MasqueSession, max_age: Option<Duration>) -> Plan {
        Plan::with(session.relay_budget(), max_age)
    }

    fn with(budget: Option<Renew>, max_age: Option<Duration>) -> Plan {
        Plan {
            opened: Instant::now(),
            max_age,
            relay: budget.map(|spent| (spent, crate::ws_relay::session_cap())),
        }
    }

    /// Why a new session is due now, with `open` TCP connections.
    fn due(&self, open: impl Fn() -> usize) -> Option<&'static str> {
        let age = self.opened.elapsed();
        let is_over = |limit: Duration| age + LEAD.min(limit / 10) >= limit;
        let mut quiet = None;
        if let Some((spent, cap)) = &self.relay {
            if is_over(*cap) {
                return Some("relay-limit");
            }
            if spent() || age + RELAY_QUIET.min(*cap / 5) >= *cap {
                quiet = Some("relay budget, no open TCP connection");
            }
        }
        if let Some(limit) = self.max_age {
            if is_over(limit) {
                return Some("max-age");
            }
            if age >= limit / 5 * 4 {
                quiet = Some("max-age, no open TCP connection");
            }
        }
        quiet.filter(|_| open() == 0)
    }

    /// Wait until a new session is due.
    pub(super) async fn wait(&self, firewall: &Firewall) -> &'static str {
        if self.max_age.is_none() && self.relay.is_none() {
            return std::future::pending().await;
        }
        let relay = self.relay.as_ref().map(|(_, cap)| *cap);
        let shortest = self.max_age.into_iter().chain(relay).min();
        let look = shortest.map_or(LOOK, |age| LOOK.min(age / 20));
        loop {
            tokio::time::sleep(look).await;
            if let Some(why) = self.due(|| firewall.open_tcp()) {
                return why;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// The end of a relay session is the one that its relay publishes, and
    /// never later than 12 h.
    #[tokio::test]
    async fn the_relay_gives_the_end_of_its_session() {
        let ctx = crate::ws_relay::context();
        let before = ctx.in_use();
        let cap_with = |max_session_ms| {
            ctx.set_in_use(pod_relay::pool::Limits {
                max_session_ms,
                ..before
            });
            let spent: Renew = Arc::new(|| false);
            Plan::with(Some(spent), None).relay.unwrap().1.as_secs()
        };
        let day_half = 12 * 3600;
        for (published, want) in [
            (None, day_half),
            (Some(0), day_half),
            (Some(600_000), 600),
            (Some(100 * 3_600_000), day_half),
        ] {
            assert_eq!(cap_with(published), want, "{published:?}");
        }
        ctx.set_in_use(before);
        assert!(Plan::with(None, None).relay.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_renewal_waits_for_a_quiet_moment_until_the_limit() {
        let spent = Arc::new(AtomicBool::new(false));
        let flag = spent.clone();
        let relay: Renew = Arc::new(move || flag.load(Ordering::SeqCst));
        let hour = Duration::from_secs(3600);
        let plan = |max_age, relay| Plan {
            opened: Instant::now(),
            max_age,
            relay,
        };
        let aged = plan(Some(hour), None);
        let relayed = plan(None, Some((relay.clone(), 12 * hour)));
        // A relay that ends a session after 10 min.
        let short = plan(None, Some((relay, hour / 6)));
        let neither = plan(None, None);
        let start = Instant::now();
        let quiet_age = Some("max-age, no open TCP connection");
        let quiet_relay = Some("relay budget, no open TCP connection");
        // (the second, the budget is spent, the open connections, max-age,
        // the relay, the short relay)
        let limit = Some("relay-limit");
        for (at, is_spent, open, by_age, by_relay, by_short) in [
            (479, false, 0, None, None, None),
            (480, false, 1, None, None, None),
            (481, false, 0, None, None, quiet_relay),
            (590, false, 1, None, None, limit),
            (2879, false, 0, None, None, limit),
            (2880, false, 1, None, None, limit),
            (2881, false, 0, quiet_age, None, limit),
            // A large copy goes on, at each count of bytes.
            (2882, true, 1, None, None, limit),
            (2883, true, 0, quiet_age, quiet_relay, limit),
            (3589, true, 1, None, None, limit),
            (3590, true, 1, Some("max-age"), None, limit),
            (
                12 * 3600 - 1800,
                false,
                0,
                Some("max-age"),
                quiet_relay,
                limit,
            ),
            (12 * 3600 - 11, true, 1, Some("max-age"), None, limit),
            (12 * 3600 - 10, true, 1, Some("max-age"), limit, limit),
        ] {
            tokio::time::advance(start + Duration::from_secs(at) - Instant::now()).await;
            spent.store(is_spent, Ordering::SeqCst);
            assert_eq!(aged.due(|| open), by_age, "max-age at {at} s, {open} open");
            assert_eq!(
                relayed.due(|| open),
                by_relay,
                "relay at {at} s, {open} open"
            );
            assert_eq!(short.due(|| open), by_short, "10 min relay at {at} s");
            assert_eq!(neither.due(|| open), None);
        }
    }
}
