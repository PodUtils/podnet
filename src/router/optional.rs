//! A network of the file that can fail (the key `optional`).
//!
//! ```yaml
//! optional:            # NETWORK: FALLBACK, a network, a group or `reject`
//!   warp: out
//! ```
//!
//! The start of the router does not wait for such a network. A task of its
//! own ([`task`]) brings it up in the background and tries again after a
//! failure. While the network is not up, each new flow that names it takes
//! the fallback, with the rules of the fallback: the guard and the resolver
//! of a network stay on the dial of that network. A flow never moves.
//!
//! The way of an optional network has three parts:
//!
//! * the `Swap` of the control socket (a rotate and a reconnect), with the
//!   dialer of the link in a [`Cut`];
//! * around it, the resolver or the guard of the network;
//! * around both, the `Swap` [`Optional::out`]: it holds that dialer while
//!   the network is up, else the dialer of the fallback.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::{json, Value};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::Config;
use crate::network::{
    parse_group, Addressing, Alive, BoxFuture, Class, Connected, Cut, Datagrams, Dial, Failure,
    Life, Stage, Swap, Target, Way,
};

mod start;
mod task;

pub(super) use start::{first, settled, start, Try};
pub use task::{CHECK_EVERY, LOST_AFTER, MISSES, STABLE, TRY_LIMIT};

/// The fallback that refuses each flow.
pub const REJECT: &str = "reject";

/// The end of the reason of a network that is up again after a loss.
const UNSTABLE: &str = "; it is up again, not stable yet";

/// The state of an optional network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The first try has not ended.
    Starting,
    /// New flows take the network.
    Up,
    /// The last try failed, or the network was lost. Also a network that is
    /// up again and that has not been up for [`STABLE`].
    Down,
}

impl State {
    /// The word of the state in the status document.
    pub fn word(self) -> &'static str {
        match self {
            State::Starting => "starting",
            State::Up => "up",
            State::Down => "down",
        }
    }
}

/// What the task of a network that is not up does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// It waits for the next try.
    Waiting,
    Trying,
    /// The network is up again and must be stable first.
    Holding,
}

struct Record {
    state: State,
    phase: Phase,
    reason: Option<String>,
    /// The time of the last change of the state, in seconds since the epoch.
    since: i64,
    /// The tries since the start, or since the last loss.
    tries: u32,
    /// The flows of the link in place.
    life: Arc<Life>,
    alive: Option<Alive>,
}

/// One optional network of a router.
pub struct Optional {
    pub name: String,
    /// The name of the fallback, or [`REJECT`].
    pub fallback: String,
    out: Arc<Swap>,
    own: OnceLock<Arc<dyn Dial>>,
    other: OnceLock<Arc<dyn Dial>>,
    record: Mutex<Record>,
    /// Woken by `--reconnect`: the next try starts now.
    hurry: Notify,
    /// Woken by a dial that puts the network in doubt.
    doubt: Arc<Notify>,
    stable_ms: AtomicU64,
}

/// The optional networks of a router, by name.
pub(super) type Optionals = BTreeMap<String, Arc<Optional>>;

fn now() -> i64 {
    crate::trust::unix_secs(std::time::SystemTime::now())
}

impl Optional {
    fn new(name: &str, fallback: &str) -> Optional {
        let doubt = Arc::new(Notify::new());
        let refuse: Arc<dyn Dial> = Arc::new(Reject(name.to_string()));
        Optional {
            name: name.to_string(),
            fallback: fallback.to_string(),
            out: Arc::new(Swap::new(refuse).labelled(format!("{name} (else {fallback})"))),
            own: OnceLock::new(),
            other: OnceLock::new(),
            record: Mutex::new(Record {
                state: State::Starting,
                phase: Phase::Trying,
                reason: None,
                since: now(),
                tries: 0,
                life: Life::new(name, doubt.clone()),
                alive: None,
            }),
            hurry: Notify::new(),
            doubt,
            stable_ms: AtomicU64::new(STABLE.as_millis() as u64),
        }
    }

    fn record(&self) -> MutexGuard<'_, Record> {
        self.record.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn state(&self) -> State {
        self.record().state
    }

    /// The time that the network must be up with no break before new flows
    /// go back to it.
    pub fn stable(&self) -> Duration {
        Duration::from_millis(self.stable_ms.load(Ordering::Relaxed))
    }

    /// Replace [`STABLE`] for this network.
    pub fn set_stable(&self, time: Duration) {
        let ms = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        self.stable_ms.store(ms, Ordering::Relaxed);
    }

    /// `--reconnect` of a network that is not up: end the wait for the next
    /// try, if there is one. What the task does then, for the answer.
    pub(super) fn try_now(&self) -> &'static str {
        // Under the lock: a wait that begins later is not cut.
        let record = self.record();
        match record.phase {
            Phase::Waiting => {
                self.hurry.notify_waiters();
                "the next try starts now"
            }
            Phase::Trying => "a try runs now",
            Phase::Holding => "it is up again; new flows go back to it when it is stable",
        }
    }

    /// Wait for `time`, or until [`Optional::try_now`].
    async fn pause(&self, time: Duration) {
        let hurry = self.hurry.notified();
        tokio::pin!(hurry);
        {
            let mut record = self.record();
            hurry.as_mut().enable();
            record.phase = Phase::Waiting;
        }
        tokio::select! {
            () = tokio::time::sleep(time) => {}
            () = hurry => {}
        }
        self.record().phase = Phase::Trying;
    }

    /// The reads that gave bytes on the link in place.
    fn heard(&self) -> u64 {
        self.record().life.heard()
    }

    /// The life of the flows of the network while it is up.
    pub(super) fn life(&self) -> Option<Arc<Life>> {
        let record = self.record();
        (record.state == State::Up).then(|| record.life.clone())
    }

    /// Give a renewed link of the same `life` to new flows: `replace` runs
    /// only while that life goes on. False: the network went down first.
    pub(super) fn renewed(
        &self,
        life: &Arc<Life>,
        alive: Option<Alive>,
        replace: impl FnOnce(),
    ) -> bool {
        let mut record = self.record();
        if life.ended() || !Arc::ptr_eq(&record.life, life) {
            return false;
        }
        record.alive = alive;
        replace();
        true
    }

    /// Put the dialer of a new link behind `swap`, with a life of its own.
    /// No flow takes it before [`Optional::up`].
    fn place(&self, swap: &Swap, dial: Arc<dyn Dial>, alive: Option<Alive>) {
        let life = Life::new(&self.name, self.doubt.clone());
        swap.replace(Arc::new(Cut::new(dial, life.clone())));
        let mut record = self.record();
        record.life = life;
        record.alive = alive;
    }

    /// False when the network knows that it can carry no flow.
    fn alive(&self) -> bool {
        let alive = self.record().alive.clone();
        alive.is_none_or(|alive| alive())
    }

    fn reason(&self) -> Option<String> {
        self.record().reason.clone()
    }

    /// A new link is in place after a loss, and it must prove itself first.
    /// The reason keeps the cause of the loss.
    fn unstable(&self) {
        let mut record = self.record();
        record.phase = Phase::Holding;
        let cause = record.reason.take().unwrap_or_default();
        let cause = cause.strip_suffix(UNSTABLE).unwrap_or(&cause);
        record.reason = Some(format!("{cause}{UNSTABLE}"));
    }

    fn trying(&self) {
        let mut record = self.record();
        record.phase = Phase::Trying;
        record.tries = record.tries.saturating_add(1);
    }

    /// New flows take the network. The count of the tries.
    fn up(&self) -> u32 {
        let mut record = self.record();
        if let Some(own) = self.own.get() {
            self.out.replace(own.clone());
        }
        record.state = State::Up;
        record.reason = None;
        record.since = now();
        record.tries
    }

    /// The network is not up, because of `reason`: new flows take the
    /// fallback, and each flow of the network ends. The count of the flows
    /// that ended.
    fn down(&self, reason: &str) -> usize {
        let mut record = self.record();
        if let Some(other) = self.other.get() {
            self.out.replace(other.clone());
        }
        match record.state {
            State::Up => {
                record.tries = 0;
                record.since = now();
            }
            State::Starting => record.since = now(),
            State::Down => {}
        }
        record.state = State::Down;
        record.reason = Some(reason.to_string());
        record.life.end()
    }

    /// Add the state to the row of the network in the status document.
    pub(super) fn merge(&self, row: &mut Value) {
        let record = self.record();
        let up = record.state == State::Up;
        if !up {
            row["health"] = "down".into();
            row["up"] = false.into();
        } else if row["up"].is_null() {
            row["health"] = "up".into();
            row["up"] = true.into();
        }
        row["state"] = record.state.word().into();
        row["reason"] = json!(record.reason);
        row["since"] = record.since.into();
        row["tries"] = record.tries.into();
        row["fallback"] = self.fallback.clone().into();
        row["fallback_in_use"] = (!up).into();
    }
}

/// The keys of [`Optional::merge`] that a network with no `optional` entry
/// does not have.
pub const KEYS: [&str; 6] = [
    "state",
    "reason",
    "since",
    "tries",
    "fallback",
    "fallback_in_use",
];

/// Check the key `optional` of the file.
pub(super) fn check(config: &Config) -> Result<()> {
    for (name, fallback) in &config.optional {
        let Some(spec) = config.networks.get(name) else {
            bail!("optional.{name}: not a network of the file");
        };
        if fallback == name {
            bail!("optional.{name}: the network is its own fallback");
        }
        if fallback == REJECT {
            continue;
        }
        let other = match (config.networks.get(fallback), config.groups.get(fallback)) {
            (Some(spec), _) => addressing(spec),
            (None, Some(list)) => match members(fallback, list)
                .iter()
                .filter_map(|m| config.networks.get(m))
                .any(|spec| addressing(spec) == Addressing::Peer)
            {
                true => Addressing::Peer,
                false => Addressing::Destination,
            },
            (None, None) => bail!(
                "optional.{name}: {fallback:?} is not a network or a group of the file, or {REJECT}"
            ),
        };
        let own = addressing(spec);
        if own != other {
            bail!(
                "optional.{name}: {name} dials a {own} and its fallback {fallback} dials a {other}"
            );
        }
    }
    for name in config.optional.keys() {
        let mut path = vec![name.clone()];
        if leads_back(config, name, &mut path) {
            bail!(
                "optional.{name}: the fallback leads back to the network ({})",
                path.join(" -> ")
            );
        }
    }
    Ok(())
}

fn members(group: &str, list: &str) -> Vec<String> {
    match parse_group(&format!("{group}={list}")) {
        Ok((_, members)) => members.into_iter().map(|(name, _)| name).collect(),
        // The build of the group gives the error of a bad list.
        Err(_) => Vec::new(),
    }
}

/// Follow the ways that a flow of the last name of `path` can take. True,
/// with the whole path, when one of them is `start` again.
fn leads_back(config: &Config, start: &str, path: &mut Vec<String>) -> bool {
    let at = path.last().cloned().unwrap_or_default();
    let next = match (config.optional.get(&at), config.groups.get(&at)) {
        (Some(fallback), _) => vec![fallback.clone()],
        (None, Some(list)) => members(&at, list),
        (None, None) => Vec::new(),
    };
    for name in next {
        let seen = path.contains(&name);
        path.push(name.clone());
        // A cycle with no `start` in it shows at one of its own names.
        if name == start || (!seen && leads_back(config, start, path)) {
            return true;
        }
        path.pop();
    }
    false
}

/// The addressing mode of the network of `spec`, before it is up.
fn addressing(spec: &str) -> Addressing {
    match crate::networks::parse(spec) {
        Ok(network) if network.peer().is_some() => Addressing::Peer,
        _ => Addressing::Destination,
    }
}

/// The way of the optional network `name` while no link is in place.
pub(super) fn not_up(name: &str, spec: &str) -> Way {
    Way {
        dial: Arc::new(Reject(name.to_string())),
        addressing: addressing(spec),
    }
}

/// Each optional network of `config`, before its ways are known.
pub(super) fn of(config: &Config) -> Optionals {
    let one = |(name, fallback): (&String, &String)| {
        (name.clone(), Arc::new(Optional::new(name, fallback)))
    };
    config.optional.iter().map(one).collect()
}

/// `way` is the whole way of the network `name`, with its guard: flows get
/// it only while the network is up.
pub(super) fn wrap(all: &Optionals, name: &str, way: &mut Way) {
    if let Some(optional) = all.get(name) {
        let _ = optional.own.set(way.dial.clone());
        way.dial = optional.out.clone();
    }
}

/// Give each optional network the way of its fallback.
pub(super) fn arm(all: &Optionals, ways: &HashMap<String, Way>) {
    for optional in all.values() {
        if let Some(way) = ways.get(&optional.fallback) {
            let _ = optional.other.set(way.dial.clone());
            optional.out.replace(way.dial.clone());
        } else {
            let _ = optional.other.set(optional.out.current());
        }
    }
}

/// True for a fault of the spec or of a file that the spec names. A fault of
/// the stored WARP device is a failure of that network.
fn file_fault(err: &anyhow::Error) -> bool {
    let warp = failure_in(err).is_some_and(|f| f.stage == Stage::Warp);
    crate::exit::code_of(err) == crate::exit::CONFIG && !warp
}

fn failure_in(err: &anyhow::Error) -> Option<&Failure> {
    err.chain().find_map(|e| e.downcast_ref::<Failure>())
}

/// The reason of the status document for `err`: words of a fixed list. The
/// text of an error can name a secret or the address of a relay.
fn reason_of(err: &anyhow::Error) -> String {
    use crate::exit::{CONFIG, NO_HOST, NO_PERM, TEMPFAIL, UNAVAILABLE, USAGE};
    if let Some(f) = failure_in(err) {
        return format!("the start failed: {} {}", f.stage.name(), f.class.name());
    }
    let class = match crate::exit::code_of(err) {
        USAGE => "usage",
        NO_HOST => "no host",
        UNAVAILABLE => "unavailable",
        TEMPFAIL => "tempfail",
        NO_PERM => "refused",
        CONFIG => "config",
        _ => return "the start failed".to_string(),
    };
    format!("the start failed: {class}")
}

/// A way that refuses each flow, as a rule with `reject` does.
struct Reject(String);

impl Reject {
    fn refusal(&self, what: &str) -> Failure {
        let text = format!("the network {} is not up: {what} is refused", self.0);
        Failure::new(Stage::Connect, Class::Policy, text)
    }
}

impl Dial for Reject {
    fn label(&self) -> String {
        REJECT.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { Err(self.refusal(&target.to_string())) })
    }

    /// True: the refusal needs no address of the name.
    fn names_inside(&self) -> bool {
        true
    }

    /// True: a UDP flow gets the refusal of a policy, not the error of a way
    /// with no UDP.
    fn carries_udp(&self) -> bool {
        true
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Err(self.refusal("a UDP flow")) })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move { Err(self.refusal(&target.to_string())) })
    }
}

#[cfg(test)]
mod lab;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_tests;
