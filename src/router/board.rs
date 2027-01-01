//! The way that carries the flows of each guest and each network now
//! ([`Board`]).
//!
//! * `asked` is the way that the file names. `now` is the way that a new flow
//!   takes: the network itself, its fallback, the fallback of that one, or the
//!   member of a group when one member takes the flows. A group with more of them
//!   keeps its own name. No name: a new flow is refused.
//! * Each change goes through [`Board::turn`]: it compares the ways with the ones
//!   of before, so `since` is the time of the last change of `now`. Each change gives
//!   an event ([`super::events`]) and a line in the log.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use podnet_core::report::say;
use serde_json::{json, Value};
use tokio::sync::broadcast;

use super::carry::{self, Path, Sum, Used};
use super::control::ControlState;
use super::events::Line;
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
    /// The state of a network, for the events: `up`, `down`, ...
    state: &'static str,
}

/// A way that changed.
struct Change<'a> {
    who: &'a Who,
    names: &'a Value,
    old: Way,
    new: Way,
}

impl Change<'_> {
    /// The name of the event.
    fn event(&self) -> &'static str {
        let (old, new) = (&self.old, &self.new);
        match () {
            () if old.asked != new.asked => "way_change",
            () if new.now.is_none() => "refuse_begin",
            () if new.fallback && !old.fallback => "fallback_begin",
            () if !new.fallback && old.fallback => "fallback_end",
            () if old.now.is_none() => "refuse_end",
            () => "way_change",
        }
    }

    fn fields(&self) -> Value {
        let (kind, layer) = match self.who {
            Who::Network(_) => ("network", None),
            Who::Via(_) => ("guest", Some("via")),
            Who::Tailscale(_) => ("guest", Some("tailscale")),
        };
        let mut fields = self.names.clone();
        fields["kind"] = kind.into();
        fields["layer"] = layer.into();
        fields["asked"] = self.new.asked.clone().into();
        fields["from"] = self.old.now.clone().into();
        fields["now"] = self.new.now.clone().into();
        fields["fallback_in_use"] = self.new.fallback.into();
        fields["reason"] = self.new.reason.clone().into();
        fields
    }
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
    /// The keys `name` and `wire` of the guest.
    pub names: Value,
    pub online: bool,
    /// `fallback: reject`.
    pub strict: bool,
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

    /// The way of `name`; `strict`: for a guest that takes no fallback.
    fn look(&self, name: &str, strict: bool) -> Way {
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
            let other = match strict || optional.fallback() == REJECT {
                true => own(None),
                false => self.look(&optional.fallback(), strict),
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
            .filter(|m| {
                let optional = self.control.optional(&m.name).filter(|_| strict);
                optional.is_none_or(|optional| optional.away().is_none())
            })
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
                ..self.look(member, strict)
            },
            _ => own(Some(name)),
        }
    }

    /// The state of the network `name`: the one of an optional network, else `down`
    /// for a member that a group took down.
    fn state(&self, name: &str) -> &'static str {
        if let Some(optional) = self.control.optional(name) {
            return optional.state().word();
        }
        let members = self.groups.iter().flat_map(|(_, group)| group.members());
        let mut mine = members.filter(|member| member.name == name);
        match mine.any(|member| !member.health().takes_flows()) {
            true => "down",
            false => "up",
        }
    }

    /// Read each way again. A way whose `now` changed gets a new `since`, a line in
    /// the log and an event.
    pub(super) fn turn(&self) {
        let Some(live) = self.live() else { return };
        // One turn at a time: the events come in the order of the changes.
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let (_, lines) = self.turned(&live, &mut kept);
        drop(kept);
        lines.iter().for_each(|line| say(line));
    }

    /// The guests, and the lines for the log.
    fn turned(&self, live: &Live, kept: &mut BTreeMap<Who, Kept>) -> (Vec<Asks>, Vec<String>) {
        let mut ways = Vec::new();
        for (name, _) in self.control.specs() {
            let (way, state) = (self.look(&name, false), self.state(&name));
            let names = json!({ "name": name });
            ways.push((Who::Network(name), names, way, state));
        }
        let guests = live.guests.asks();
        for guest in &guests {
            let way = self.look(&guest.via, guest.strict);
            ways.push((Who::Via(guest.id), guest.names.clone(), way, ""));
            if let Some(name) = &guest.tailscale {
                let way = self.look(name, guest.strict);
                ways.push((Who::Tailscale(guest.id), guest.names.clone(), way, ""));
            }
        }
        let there: BTreeSet<&Who> = ways.iter().map(|(who, ..)| who).collect();
        kept.retain(|who, _| there.contains(who));
        let events = &live.guests.events;
        let mut changes = Vec::new();
        for (who, names, new, state) in &ways {
            let old = kept.get(who);
            if let Some(old) = old.filter(|old| old.state != *state) {
                events.send(&format!("network_{state}"), || {
                    let mut fields = names.clone();
                    fields["from"] = old.state.into();
                    fields["reason"] = new.reason.clone().into();
                    fields
                });
            }
            let same = |old: &&Kept| (&old.way.now, &old.way.asked) == (&new.now, &new.asked);
            let since = match old.filter(same) {
                Some(old) => old.since,
                None => super::optional::now(),
            };
            if let Some(old) = old.filter(|old| !same(old)) {
                changes.push(Change {
                    who,
                    names,
                    old: old.way.clone(),
                    new: new.clone(),
                });
            }
            let kept_way = Kept {
                way: new.clone(),
                since,
                state,
            };
            kept.insert(who.clone(), kept_way);
        }
        for change in &changes {
            events.send(change.event(), || change.fields());
        }
        let lines = log_lines(&changes);
        drop(changes);
        (guests, lines)
    }

    /// A new reader of the events. Its first line has the ways of now, and no
    /// change comes between them and the next line.
    pub(super) fn reader(&self) -> Option<(Line, broadcast::Receiver<Line>)> {
        let live = self.live()?;
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let (guests, lines) = self.turned(&live, &mut kept);
        let way = |who: Who| kept.get(&who).map_or(Value::Null, |kept| self.shown(kept));
        let rows = guests.into_iter().map(|guest| {
            let mut row = guest.names;
            row["online"] = guest.online.into();
            row["fallback"] = carry::word(guest.strict).into();
            row["way"] = way(Who::Via(guest.id));
            row["tailscale_way"] = way(Who::Tailscale(guest.id));
            row
        });
        let guests: Vec<Value> = rows.collect();
        let networks = kept.iter().filter_map(|(who, kept)| match who {
            Who::Network(name) => {
                Some(json!({ "name": name, "state": kept.state, "way": self.shown(kept) }))
            }
            _ => None,
        });
        let state = json!({ "guests": guests, "networks": networks.collect::<Vec<_>>() });
        let reader = live.guests.events.reader(state);
        drop(kept);
        lines.iter().for_each(|line| say(line));
        Some(reader)
    }

    /// The object `way` of the status; null for one that is not there.
    pub(super) fn json(&self, who: &Who) -> Value {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.get(who).map_or(Value::Null, |kept| self.shown(kept))
    }

    fn shown(&self, Kept { way, since, .. }: &Kept) -> Value {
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

/// One line for each change, with the guests that it reaches.
fn log_lines(changes: &[Change]) -> Vec<String> {
    let mut lines: Vec<(String, Vec<String>)> = Vec::new();
    for change in changes {
        let new = &change.new;
        let now = match (&new.now, new.fallback) {
            (None, _) => "none, new flows are refused".to_string(),
            (Some(now), true) => format!("{now}, a fallback"),
            (Some(now), false) => now.clone(),
        };
        let reason = new.reason.as_ref().map(|why| format!(" ({why})"));
        let text = format!(
            "route  way {}  now {now}{}",
            new.asked,
            reason.unwrap_or_default()
        );
        let at = lines.iter().position(|(line, _)| *line == text);
        let at = at.unwrap_or_else(|| {
            lines.push((text, Vec::new()));
            lines.len() - 1
        });
        if !matches!(change.who, Who::Network(_)) {
            let name = change.names["name"]
                .as_str()
                .or(change.names["wire"].as_str());
            lines[at].1.push(name.unwrap_or("?").to_string());
        }
    }
    let shown = |(text, guests): (String, Vec<String>)| match guests.is_empty() {
        true => text,
        false => format!("{text}  guests {}", guests.join(" ")),
    };
    lines.into_iter().map(shown).collect()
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
