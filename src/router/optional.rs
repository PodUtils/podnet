//! A network of the file that can fail (the key `optional`).
//!
//! ```yaml
//! optional:            # NETWORK: FALLBACK, a network, a group or `reject`
//!   warp: out
//! ```
//!
//! The start of the router does not wait for such a network. A task of its
//! own (`task`) brings it up in the background and tries again after a
//! failure. While the network is not up, each new flow that names it takes
//! the fallback, with the rules of the fallback: the guard and the resolver
//! of a network stay on the dial of that network. A flow never moves. The dial
//! that meets the loss of the network goes to the fallback, one time.
//!
//! With `start: on-demand` it opens at its first flow (`demand`).
//!
//! The way of an optional network has three parts:
//!
//! * the `Swap` of the control socket (a rotate and a reconnect), with the
//!   dialer of the link in a [`Cut`];
//! * around it, the resolver or the guard of the network;
//! * around both, the `Swap` of `Optional::out`: it holds that dialer while
//!   the network is up, else the dialer of the fallback.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::{json, Value};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::dial_limit::{self, DialTimeout};
use super::Config;
use crate::network::{
    parse_group, Addressing, Alive, Caps, Cut, Dial, Gate, Life, Network as _, Session, Stage,
    Swap, Target, Way,
};

mod demand;
mod fallback;
mod pace;
mod proxy;
mod start;
mod task;
mod tries;
mod words;

use demand::OnDemand;
use fallback::{Fallback, Own, Reject};

pub(super) use demand::Demand;
pub use demand::{Idle, Start};

pub(super) use fallback::moves;
pub(super) use start::{again, first, quiet, settled, start, Try};
pub use task::{CHECK_EVERY, LOST_AFTER, MISSES, STABLE, TRY_LIMIT};
pub(super) use tries::wait;

/// The fallback that refuses each flow.
pub const REJECT: &str = "reject";

/// The end of the reason of a network that is up again after a loss.
const UNSTABLE: &str = "; it is up again, not stable yet";

/// The state of an optional network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The first try has not ended.
    Starting,
    /// New flows take the network, except while it gives no answer.
    Up,
    /// The last try failed, or the network was lost. Also a network that is
    /// up again and that has not been up for [`STABLE`].
    Down,
    /// It opens at the next flow (`demand`).
    Idle,
}

impl State {
    /// The word of the state in the status document.
    pub fn word(self) -> &'static str {
        match self {
            State::Starting => "starting",
            State::Up => "up",
            State::Down => "down",
            State::Idle => "idle",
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
    /// The network is up and gives no answer now: new flows take the
    /// fallback until a check passes, and the open flows stay.
    suspect: bool,
    /// The flows of the link in place.
    life: Arc<Life>,
    /// The UDP flows on the fallback that move when the network is up.
    waiting: Arc<Life>,
    alive: Option<Alive>,
    /// The begin of the last check that ended.
    checked: Option<Instant>,
    /// The task has a check for the network.
    has_check: bool,
}

/// One optional network of a router.
pub struct Optional {
    pub(super) questions: super::alive::Questions,
    pub name: String,
    /// Its fallback now.
    other: Mutex<Other>,
    pub(super) out: Arc<Swap>,
    /// The way of the network, for its checks.
    own: OnceLock<Arc<dyn Dial>>,
    /// The same for the flows ([`Own`]).
    taken: OnceLock<Arc<dyn Dial>>,
    /// Set for `start: on-demand`.
    demand: Option<Demand>,
    /// This network, for its way.
    me: Weak<Optional>,
    /// The DNS server at the far end of the network (`resolvers`).
    upstream: OnceLock<Target>,
    record: Mutex<Record>,
    /// Woken by `--reconnect`: the next try starts now.
    hurry: Notify,
    /// Woken by a dial that puts the network in doubt.
    doubt: Arc<Notify>,
    /// Woken by the end of a check, and when new flows leave the network.
    judged: Notify,
    stable_ms: AtomicU64,
}

/// The fallback of an optional network.
struct Other {
    /// Its name, or [`REJECT`].
    name: String,
    /// Its way; the refusal for [`REJECT`].
    dial: Arc<dyn Dial>,
    /// The fallback is an optional network too.
    next: Option<Arc<Optional>>,
}

/// The optional networks of a router, by name.
pub(super) type Optionals = BTreeMap<String, Arc<Optional>>;

pub(super) fn now() -> i64 {
    crate::trust::unix_secs(std::time::SystemTime::now())
}

impl Optional {
    /// The network `name`. With `demand`, it opens at its first flow.
    pub(super) fn new(name: &str, fallback: &str, demand: Option<Demand>) -> Arc<Optional> {
        Arc::new_cyclic(|me| Optional::of(me.clone(), name, fallback, demand))
    }

    fn of(me: Weak<Optional>, name: &str, fallback: &str, demand: Option<Demand>) -> Optional {
        let state = match demand {
            Some(_) => State::Idle,
            None => State::Starting,
        };
        let doubt = Arc::new(Notify::new());
        let refuse: Arc<dyn Dial> = Arc::new(Reject(name.to_string()));
        Optional {
            questions: Default::default(),
            name: name.to_string(),
            other: Mutex::new(Other {
                name: fallback.to_string(),
                dial: refuse.clone(),
                next: None,
            }),
            out: Arc::new(Swap::new(refuse).labelled(label(name, fallback))),
            own: OnceLock::new(),
            taken: OnceLock::new(),
            demand,
            me,
            upstream: OnceLock::new(),
            record: Mutex::new(Record {
                state,
                phase: Phase::Trying,
                reason: None,
                since: now(),
                tries: 0,
                suspect: false,
                life: Life::new(name, doubt.clone()),
                waiting: Life::new(fallback, Arc::default()),
                alive: None,
                checked: None,
                has_check: false,
            }),
            hurry: Notify::new(),
            doubt,
            judged: Notify::new(),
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

    async fn answer_question(&self) {
        let reply = self.questions.next().await;
        let record = self.record();
        let mut why = record.state.word().to_string();
        if record.state != State::Up || record.suspect {
            why.push_str(&format!(" (fallback {})", self.fallback()));
        }
        let _ = reply.send(Ok(why));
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
        let until = Instant::now() + time;
        loop {
            tokio::select! {
                () = self.answer_question() => {}
                () = tokio::time::sleep_until(until) => break,
                () = &mut hurry => break,
            }
        }
        self.record().phase = Phase::Trying;
    }

    /// The flows of the link in place.
    fn flows(&self) -> Arc<Life> {
        self.record().life.clone()
    }

    /// Give new flows the fallback `other`.
    fn fall_back(&self, record: &mut Record, other: &Arc<dyn Dial>) {
        record.waiting = Life::new(&self.fallback(), Arc::default());
        self.give(Arc::new(Fallback {
            of: self.name.clone(),
            inner: other.clone(),
            life: record.waiting.clone(),
        }));
    }

    /// Give new flows `dial`. A network that opens on demand keeps its own way, which
    /// chooses for each flow.
    fn give(&self, dial: Arc<dyn Dial>) {
        self.out.replace(match self.demand {
            Some(_) => Arc::new(OnDemand(self.me.clone())),
            None => dial,
        });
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

    /// What the network knows of its session; open when it knows nothing.
    fn session(&self) -> Session {
        let alive = self.record().alive.clone();
        alive.map_or(Session::Open, |alive| alive())
    }

    /// True while new flows take the network.
    fn takes(&self) -> bool {
        let record = self.record();
        record.state == State::Up && !record.suspect
    }

    /// Why new flows do not take the network now; `None`: they take it.
    pub(super) fn away(&self) -> Option<String> {
        let record = self.record();
        if (record.state == State::Up && !record.suspect) || self.opens(&record) {
            return None;
        }
        let first = || "its first try has not ended".to_string();
        Some(record.reason.clone().unwrap_or_else(first))
    }

    /// The way for a dial that the network failed: the fallback, when new flows
    /// do not take the network now. `None` for `reject`.
    fn second(&self) -> Option<Arc<dyn Dial>> {
        if self.opens(&self.record()) {
            return Some(Arc::new(OnDemand(self.me.clone())));
        }
        if self.fallback() == REJECT || super::carry::strict() || self.takes() {
            return None;
        }
        Some(Arc::new(self.fallback_now()))
    }

    /// A check that began at `began` ended, with any result.
    fn checked(&self, began: Instant) {
        self.record().checked = Some(began);
        self.judged.notify_waiters();
    }

    /// Ask for a check for a dial that began at `since` and got no answer in
    /// the `dial_timeout` of the network. Wait until the check says whether new
    /// flows take the network, `until` at most.
    async fn judge(&self, since: Instant, until: Instant) {
        if !self.takes() {
            return;
        }
        self.doubt.notify_one();
        let judged = async {
            loop {
                let wait = self.judged.notified();
                tokio::pin!(wait);
                // The waiter is in the list before the look at the record.
                wait.as_mut().enable();
                {
                    let record = self.record();
                    let known = record.checked.is_some_and(|began| began >= since);
                    let takes = record.state == State::Up && !record.suspect;
                    if known || !takes || !record.has_check {
                        return;
                    }
                }
                wait.await;
            }
        };
        let _ = tokio::time::timeout_at(until, judged).await;
    }

    /// The network that is up gives no answer: new flows take the fallback,
    /// and the dials with no answer end. True when that is new.
    fn suspect(&self, reason: &str) -> bool {
        let mut record = self.record();
        if record.state != State::Up || record.suspect {
            return false;
        }
        self.fall_back(&mut record, &self.other_dial());
        record.suspect = true;
        record.reason = Some(reason.to_string());
        record.life.divert();
        self.judged.notify_waiters();
        true
    }

    /// A check passed: new flows take the network again. True when that is
    /// new.
    fn trust(&self) -> bool {
        let mut record = self.record();
        if !std::mem::take(&mut record.suspect) {
            return false;
        }
        if let Some(taken) = self.taken.get() {
            self.give(taken.clone());
        }
        record.reason = None;
        record.waiting.end();
        true
    }

    fn tries(&self) -> u32 {
        self.record().tries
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
        if let Some(taken) = self.taken.get() {
            self.give(taken.clone());
        }
        record.waiting.end();
        record.state = State::Up;
        record.reason = None;
        record.since = now();
        self.judged.notify_waiters();
        record.tries
    }

    /// The network is not up, because of `reason`: new flows take the
    /// fallback, and each flow of the network ends. The count of the flows
    /// that ended.
    fn down(&self, reason: &str) -> usize {
        let mut record = self.record();
        match record.state {
            State::Up => {
                if !record.suspect {
                    self.fall_back(&mut record, &self.other_dial());
                }
                record.suspect = false;
                record.tries = 0;
                record.since = now();
            }
            State::Starting | State::Idle => record.since = now(),
            State::Down => {}
        }
        record.state = State::Down;
        record.reason = Some(reason.to_string());
        self.judged.notify_waiters();
        record.life.end()
    }

    /// Add the state to the row of the network in the status document.
    pub(super) fn merge(&self, row: &mut Value) {
        let record = self.record();
        let up = record.state == State::Up;
        let opens = self.opens(&record);
        if record.state == State::Idle {
            row["health"] = "unknown".into();
            row["up"] = Value::Null;
        } else if !up {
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
        row["fallback"] = self.fallback().into();
        row["fallback_in_use"] = (!opens && (!up || record.suspect)).into();
    }
}

/// The keys of the state that a network with no `optional` entry
/// does not have.
pub const KEYS: [&str; 6] = [
    "state",
    "reason",
    "since",
    "tries",
    "fallback",
    "fallback_in_use",
];

/// Check the keys `optional`, `start` and `idle` of the file.
pub(super) fn check(config: &Config) -> Result<()> {
    for name in config.start.keys() {
        if !config.optional.contains_key(name) {
            bail!("start.{name}: only a network with an entry in `optional` can start on demand");
        }
    }
    for name in config.idle.keys() {
        if config.start.get(name) != Some(&Start::OnDemand) {
            bail!("idle.{name}: it needs start.{name}: on-demand");
        }
    }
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
        let demand = demand_of(config, name);
        (name.clone(), Optional::new(name, fallback, demand))
    };
    config.optional.iter().map(one).collect()
}

/// What the keys `start` and `idle` say of the network `name`.
pub(super) fn demand_of(config: &Config, name: &str) -> Option<Demand> {
    if config.start.get(name) != Some(&Start::OnDemand) {
        return None;
    }
    let network = crate::networks::parse(config.networks.get(name)?).ok()?;
    let udp = network.caps().contains(Caps::EGRESS_UDP);
    Some(Demand::new(config.idle.get(name).copied(), udp))
}

/// `way` is the whole way of the network `name`, with its guard: flows get
/// it only while the network is up. `limit` is the `dial_timeout` of the
/// network: its flows have it, and its checks keep their own limit.
pub(super) fn wrap(all: &Optionals, name: &str, way: &mut Way, limit: Option<&DialTimeout>) {
    let own = way.dial.clone();
    way.dial = dial_limit::wrap(&format!("the network {name}"), own.clone(), limit);
    if let Some(optional) = all.get(name) {
        let _ = optional.own.set(own);
        let _ = optional.taken.set(Arc::new(Own {
            inner: way.dial.clone(),
            optional: Arc::downgrade(optional),
            limited: limit.is_some(),
        }));
        way.dial = optional.out.clone();
    }
}

/// The network `name` resolves its names with the DNS server `upstream`: the
/// first connect to a proxy does it too, before the link is in place.
pub(super) fn resolves(all: &Optionals, name: &str, upstream: &Target) {
    if let Some(optional) = all.get(name) {
        let _ = optional.upstream.set(upstream.clone());
    }
}

/// Give each optional network the way of its fallback.
pub(super) fn arm(all: &Optionals, ways: &HashMap<String, Way>) {
    for optional in all.values() {
        optional.set_fallback(&optional.fallback(), ways, all);
    }
}

fn label(name: &str, fallback: &str) -> String {
    format!("{name} (else {fallback})")
}

/// Whether the way of the network `name` takes a flow now: false while it is
/// not up and its fallback refuses, or the flow takes no fallback. `None`: it is not
/// optional.
pub(super) fn open_gate(all: &Optionals, name: &str) -> Option<Gate> {
    let optional = all.get(name)?.clone();
    Some(Arc::new(move || optional.open(super::carry::strict())) as Gate)
}

/// True for a fault of the spec or of a file that the spec names. A fault of
/// the stored WARP device is a failure of that network.
fn file_fault(err: &anyhow::Error) -> bool {
    let warp = words::failure_in(err).is_some_and(|f| f.stage == Stage::Warp);
    crate::exit::code_of(err) == crate::exit::CONFIG && !warp
}

#[cfg(test)]
pub(in crate::router) mod lab;
#[cfg(test)]
mod loss_tests;
#[cfg(test)]
mod proxy_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_tests;
