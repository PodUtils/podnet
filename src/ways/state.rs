//! Whether the node of a host stands at each of its ways now (`relay status`).
//! No way opens a session: the relay says it at its status address, and a DERP
//! server carries one link until the greeting of the node.

use std::time::Duration;

use serde_json::{json, Value};

use super::node::public_road;
use super::{roads, Off};
use crate::derp::{self, Road, Ticket};
use crate::relay_reverse::reason::Reason;
use crate::relay_reverse::ways_file::{HostWays, Way};
use crate::relay_reverse::{presence, Presence, Unasked, RELAY_SESSIONS};
use crate::ws_relay::Relay;

/// The most time of the question to one way. All ways are asked at one time.
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(6);

/// What a way says of the node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// The node stands there.
    Stands,
    /// It stands there, and takes no session more.
    Full,
    /// The server answers, and the node is not there or does not answer.
    Absent,
    /// The pair ended or was stopped, or the relay refuses its token.
    Over,
    /// The server does not answer.
    Unreachable,
}

impl Stands {
    /// Each state.
    pub const ALL: [Stands; 5] = [
        Stands::Stands,
        Stands::Full,
        Stands::Absent,
        Stands::Over,
        Stands::Unreachable,
    ];

    /// The word for a program.
    pub fn word(self) -> &'static str {
        match self {
            Stands::Stands => "stands",
            Stands::Full => "full",
            Stands::Absent => "absent",
            Stands::Over => "over",
            Stands::Unreachable => "unreachable",
        }
    }

    /// The exit code of `relay status`.
    pub fn code(self) -> i32 {
        match self {
            Stands::Stands => crate::exit::SUCCESS,
            Stands::Full => crate::exit::NO_PLACE,
            Stands::Absent => crate::exit::TEMPFAIL,
            Stands::Over => crate::exit::CONFIG,
            Stands::Unreachable => crate::exit::UNAVAILABLE,
        }
    }

    /// The state of a host from the ones of its ways: the best one for an
    /// operator. A way that says that the node is absent says more than one
    /// whose pair is over, and that one more than one that is away.
    pub fn of_ways(ways: &[WayState]) -> Stands {
        let has = |state: &&Stands| ways.iter().any(|way| way.state == **state);
        let found = Stands::ALL.iter().find(has);
        found.copied().unwrap_or(Stands::Unreachable)
    }
}

/// One way of a host now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WayState {
    /// `relay` or `derp`.
    pub way: &'static str,
    /// The URL of the relay, or the name of the DERP server.
    pub server: String,
    pub state: Stands,
    /// Why the node does not stand there.
    pub reason: Option<Reason>,
    pub why: Option<String>,
    /// The sessions that the server carries for the node, and the most of them.
    pub sessions: Option<u64>,
    pub limit: Option<u64>,
    /// The end of the pair in milliseconds since the epoch.
    pub expires: Option<u64>,
}

impl WayState {
    fn of(way: &'static str, server: String, state: Stands) -> WayState {
        WayState {
            way,
            server,
            state,
            reason: None,
            why: None,
            sessions: None,
            limit: None,
            expires: None,
        }
    }

    fn failed(mut self, reason: Reason, why: String) -> WayState {
        self.state = match reason {
            Reason::NodeAbsent => Stands::Absent,
            Reason::PairOver | Reason::PairRefused => Stands::Over,
            _ => Stands::Unreachable,
        };
        (self.reason, self.why) = (Some(reason), Some(why));
        self
    }

    pub fn json(&self) -> Value {
        json!({
            "way": self.way,
            "server": self.server,
            "state": self.state.word(),
            "reason": self.reason.map(Reason::word),
            "message": self.why,
            "sessions": self.sessions,
            "limit": self.limit,
        })
    }
}

/// Ask each way of `host` that is on, all at one time.
pub async fn ask(host: &HostWays, off: Off) -> Vec<WayState> {
    ask_over(host, off, &public_road()).await
}

/// [`ask`] with `road` as the way to DERP.
pub async fn ask_over(host: &HostWays, off: Off, road: &Road) -> Vec<WayState> {
    let on = host.ways().iter().filter(|way| match way {
        Way::Relay { .. } => !off.relay,
        Way::Derp { .. } => !off.derp,
    });
    let asked = on.map(|way| async move {
        match way {
            Way::Relay {
                url,
                name,
                connect_token,
            } => match Relay::single(url, None) {
                Ok(relay) => ask_relay(&relay, name, connect_token).await,
                Err(e) => WayState::of("relay", url.clone(), Stands::Unreachable)
                    .failed(Reason::Config, format!("{e:#}")),
            },
            Way::Derp { ticket } => match derp::ticket_of(ticket) {
                Ok(ticket) => ask_derp(&ticket, road).await,
                Err(e) => WayState::of("derp", String::new(), Stands::Unreachable)
                    .failed(Reason::Config, format!("{e:#}")),
            },
        }
    });
    futures::future::join_all(asked).await
}

/// Ask `relay` for the node of the pair `name`.
pub async fn ask_relay(relay: &Relay, name: &str, token: &str) -> WayState {
    let way = WayState::of("relay", relay.url(), Stands::Absent);
    of_presence(way, presence(relay, name, token, ANSWERS_WITHIN).await)
}

fn of_presence(way: WayState, said: Result<Presence, Unasked>) -> WayState {
    let said = match said {
        Ok(said) => said,
        Err(unasked) => return way.failed(unasked.reason, unasked.why),
    };
    let mut way = WayState {
        sessions: Some(said.sessions),
        limit: Some(RELAY_SESSIONS),
        expires: said.expires,
        ..way
    };
    if !said.online {
        let why = "the relay has no socket of the node".to_string();
        return way.failed(Reason::NodeAbsent, why);
    }
    way.state = Stands::Stands;
    if said.sessions >= RELAY_SESSIONS {
        way.state = Stands::Full;
        way.reason = Some(Reason::NodeFull);
        way.why = Some(format!(
            "the relay carries {} sessions of the node, its most",
            said.sessions
        ));
    }
    way
}

/// Open a link to the node of `ticket`, wait for its greeting, and drop the link.
async fn ask_derp(ticket: &Ticket, road: &Road) -> WayState {
    let way = WayState::of("derp", ticket.server.to_string(), Stands::Stands);
    match roads::derp_greets(ticket, road, ANSWERS_WITHIN).await {
        Ok(()) => way,
        Err((reason, why)) => way.failed(reason, why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The state of a host is the best one of its ways, and each state has its
    /// own word and its own exit code.
    #[test]
    fn a_host_has_the_best_state_of_its_ways() {
        let way = |state| WayState::of("relay", "r".into(), state);
        for (at, best) in Stands::ALL.into_iter().enumerate() {
            for other in &Stands::ALL[at..] {
                for ways in [[best, *other], [*other, best]] {
                    let ways = ways.map(way);
                    assert_eq!(Stands::of_ways(&ways), best, "{ways:?}");
                }
            }
            for other in &Stands::ALL[at + 1..] {
                assert_ne!((best.word(), best.code()), (other.word(), other.code()));
                assert_ne!(best.code(), other.code());
            }
        }
        assert_eq!(Stands::of_ways(&[]), Stands::Unreachable);
    }

    #[test]
    fn what_a_relay_says_gives_the_state_of_its_way() {
        let said = |online, sessions| {
            Ok(Presence {
                online,
                sessions,
                expires: Some(5),
            })
        };
        let no = |reason| {
            Err(Unasked {
                reason,
                why: "x".into(),
                retry_after_s: None,
            })
        };
        for (answer, state, reason) in [
            (said(true, 0), Stands::Stands, None),
            (said(true, 63), Stands::Stands, None),
            (said(true, 64), Stands::Full, Some(Reason::NodeFull)),
            (said(false, 0), Stands::Absent, Some(Reason::NodeAbsent)),
            (
                no(Reason::PairRefused),
                Stands::Over,
                Some(Reason::PairRefused),
            ),
            (no(Reason::PairOver), Stands::Over, Some(Reason::PairOver)),
            (no(Reason::Busy), Stands::Unreachable, Some(Reason::Busy)),
            (
                no(Reason::ProxyRefused),
                Stands::Unreachable,
                Some(Reason::ProxyRefused),
            ),
        ] {
            let way = WayState::of("relay", "r".into(), Stands::Absent);
            let way = of_presence(way, answer.clone());
            assert_eq!((way.state, way.reason), (state, reason), "{answer:?}");
        }
    }
}
