//! The way that carries the flows of each guest and each network now
//! ([`Board`]).
//!
//! * `asked` is the way that the file names. `now` is the way that a new flow
//!   takes: the network itself, its fallback, the fallback of that one, or the
//!   member of a group when one member takes the flows. A group with more of them
//!   keeps its own name. No name: a new flow is refused.
//! * Each change goes through [`Board::turn`]: it compares the ways with the ones
//!   of before, so `since` is the time of the last change of `now`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use serde_json::{json, Value};

use super::carry::{self, Path, Sum, Used};
use super::control::ControlState;
use super::live::Live;
use super::optional::REJECT;
use crate::network::{Balance, Health, Policy};
use crate::warp::opened::{self, Opened};

/// Whose way it is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Who {
    Network(String),
    /// The key `via` of the guest with this id.
    Via(u64),
    /// The key `tailscale` of the guest.
    Tailscale(u64),
}

/// The way of one guest or one network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Way {
    pub asked: String,
    /// `None`: a new flow is refused.
    pub now: Option<String>,
    /// A fallback has the place of a network.
    pub fallback: bool,
    /// Why `now` is not the way that was asked for.
    pub reason: Option<String>,
}

struct Kept {
    way: Way,
    since: i64,
}

/// The ways of a router.
pub struct Board {
    control: Arc<ControlState>,
    groups: Vec<(String, Arc<Balance>)>,
    live: OnceLock<Weak<Live>>,
    kept: Mutex<BTreeMap<Who, Kept>>,
}

/// A guest for the board: its id and the names of its ways.
pub(super) struct Asks {
    pub id: u64,
    pub via: String,
    pub tailscale: Option<String>,
}

impl Board {
    pub(super) fn new(control: Arc<ControlState>, groups: Vec<(String, Arc<Balance>)>) -> Board {
        Board {
            control,
            groups,
            live: OnceLock::new(),
            kept: Mutex::default(),
        }
    }

    /// The registry of the guests and the doors.
    pub(super) fn watch(&self, live: &Arc<Live>) {
        let _ = self.live.set(Arc::downgrade(live));
        self.turn();
    }

    fn live(&self) -> Option<Arc<Live>> {
        self.live.get()?.upgrade()
    }

    fn look(&self, name: &str) -> Way {
        let own = |now: Option<&str>| Way {
            asked: name.to_string(),
            now: now.map(str::to_string),
            fallback: false,
            reason: None,
        };
        if let Some(optional) = self.control.optional(name) {
            let Some(reason) = optional.away() else {
                return own(Some(name));
            };
            let other = match optional.fallback == REJECT {
                true => own(None),
                false => self.look(&optional.fallback),
            };
            return Way {
                asked: name.to_string(),
                fallback: other.now.is_some(),
                now: other.now,
                reason: Some(reason),
            };
        }
        let Some((_, group)) = self.groups.iter().find(|(n, _)| n == name) else {
            return own(Some(name));
        };
        let pinned = group.pinned();
        let mut takes: Vec<(&str, Health)> = group
            .members()
            .iter()
            .filter(|m| pinned.as_ref().is_none_or(|pin| *pin == m.name))
            .map(|m| (m.name.as_str(), m.health()))
            .filter(|(_, health)| health.takes_flows())
            .collect();
        let up = |(_, health): &(&str, Health)| *health == Health::Up;
        if group.policy() == Policy::Protect && takes.iter().any(up) {
            takes.retain(up);
        }
        match takes[..] {
            [] => Way {
                reason: Some("no member of the group takes flows".into()),
                ..own(None)
            },
            [(member, _)] => Way {
                asked: name.to_string(),
                ..self.look(member)
            },
            _ => own(Some(name)),
        }
    }

    /// Read each way again. A way whose `now` changed gets a new `since`.
    pub(super) fn turn(&self) {
        let mut ways = Vec::new();
        for (name, _) in self.control.specs() {
            ways.push((Who::Network(name.clone()), self.look(&name)));
        }
        for guest in self.live().iter().flat_map(|live| live.guests.asks()) {
            ways.push((Who::Via(guest.id), self.look(&guest.via)));
            if let Some(name) = guest.tailscale {
                ways.push((Who::Tailscale(guest.id), self.look(&name)));
            }
        }
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let there: BTreeSet<Who> = ways.iter().map(|(who, _)| who.clone()).collect();
        kept.retain(|who, _| there.contains(who));
        for (who, way) in ways {
            let since = match kept.get(&who) {
                Some(old) if (&old.way.now, &old.way.asked) == (&way.now, &way.asked) => old.since,
                _ => super::optional::now(),
            };
            kept.insert(who, Kept { way, since });
        }
    }

    /// The object `way` of the status; null for one that is not there.
    pub(super) fn json(&self, who: &Who) -> Value {
        let (way, since) = {
            let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
            let Some(kept) = kept.get(who) else {
                return Value::Null;
            };
            (kept.way.clone(), kept.since)
        };
        let tls = way.now.as_ref().and_then(|name| self.tls(name));
        let (opened, by) = tls.map_or((None, None), |(opened, by)| (Some(opened), by));
        json!({
            "asked": way.asked,
            "now": way.now,
            "fallback_in_use": way.fallback,
            "refused": way.now.is_none(),
            "since": since,
            "reason": way.reason,
            "tls_opened": opened,
            "tls_opened_by": by,
        })
    }

    /// Whether a proxy on the path of the network `name` opens the TLS of its
    /// flows, when podnet knows it.
    fn tls(&self, name: &str) -> Option<(bool, Option<String>)> {
        let specs = self.control.specs();
        let (_, spec) = specs.iter().find(|(n, _)| n == name)?;
        let proxied = crate::egress::proxy_for(DOOR.0, DOOR.1).is_some();
        tls_of(crate::networks::kind_word(spec), proxied, opened::now())
    }

    /// The flows that asked for each network, by the way that carried them. A
    /// flow counts for the network that carried it and for each network that gave
    /// it to its fallback.
    pub(super) fn used(&self) -> BTreeMap<Arc<str>, Used> {
        let mut networks: BTreeMap<Arc<str>, Used> = BTreeMap::new();
        let sums = self.live().map(|live| live.flow_sums()).unwrap_or_default();
        for (Path { fell, way }, sum) in sums {
            for name in fell.iter().chain([&way]) {
                let used = networks.entry(name.clone()).or_default();
                *used.entry(way.clone()).or_default() += sum;
            }
        }
        networks
    }
}

/// The name of a front door of WARP, for the choice of the proxy.
const DOOR: (&str, u16) = ("162.159.198.1", 443);

/// What is known of the TLS of a network of the kind `kind`. A session of WARP
/// checks the pinned key of its front door, so no proxy on the path has the TLS in
/// it. The other word comes from the leg of WARP that goes over the way of the
/// process: `proxied` says that this way has a proxy, so that `direct` is another
/// way.
fn tls_of(kind: &str, proxied: bool, seen: Option<Opened>) -> Option<(bool, Option<String>)> {
    match (kind, seen) {
        ("warp", _) => Some((false, None)),
        ("process", Some(opened)) => Some((true, opened.by)),
        ("direct", Some(opened)) if !proxied => Some((true, opened.by)),
        _ => None,
    }
}

/// The sums of all `ledgers`.
pub(super) fn add_up(
    ledgers: impl IntoIterator<Item = Arc<carry::Ledger>>,
    mut sums: BTreeMap<Path, Sum>,
) -> BTreeMap<Path, Sum> {
    for (path, sum) in ledgers.into_iter().flat_map(|ledger| ledger.sums()) {
        *sums.entry(path).or_default() += sum;
    }
    sums
}

#[cfg(test)]
#[path = "board_tests.rs"]
mod tests;
