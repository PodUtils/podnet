//! `Balance`: a group of ways with weights and a kill switch (T-096). Each
//! flow takes one member by the policy of the group (T-178; the default is
//! a weighted pick) among the members that take flows. When
//! no member is healthy, the flow is refused: the group never falls back to
//! direct. The health of each member comes from the checks of T-097.

use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::time::Instant;

use super::health::{ProbeResult, Step, Thresholds, Tracker};
use super::meter::{Meter, Metered, MeteredDatagrams, OpenGuard};
use super::policy::{choose, next_head, Head, Policy, Snapshot};
use super::race::admit;
use super::split::{Split, SplitDatagrams};
use super::{
    Addressing, BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target, Way,
};

/// The health of a member. `Cooldown` and `Probation` (T-097) still take
/// flows; `Down` does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Up,
    Cooldown,
    Probation,
    Down,
}

impl Health {
    fn of(value: u8) -> Health {
        match value {
            0 => Health::Up,
            1 => Health::Cooldown,
            2 => Health::Probation,
            _ => Health::Down,
        }
    }

    fn value(self) -> u8 {
        match self {
            Health::Up => 0,
            Health::Cooldown => 1,
            Health::Probation => 2,
            Health::Down => 3,
        }
    }

    /// True when the member takes new flows.
    pub fn takes_flows(self) -> bool {
        self != Health::Down
    }

    /// `up`, `cooldown`, `probation` or `down`.
    pub fn name(self) -> &'static str {
        match self {
            Health::Up => "up",
            Health::Cooldown => "cooldown",
            Health::Probation => "probation",
            Health::Down => "down",
        }
    }
}

/// One member of a group: a way and its weight (1 or more).
pub struct Member {
    pub name: String,
    pub way: Way,
    pub weight: u32,
    health: AtomicU8,
    tracker: Mutex<Tracker>,
    flows: AtomicU64,
    meter: Arc<Meter>,
    /// False: the way refuses each flow now, whatever its health.
    open: Option<super::Gate>,
}

impl Member {
    pub fn new(name: &str, way: Way, weight: u32) -> Member {
        Member {
            name: name.to_string(),
            way,
            weight,
            health: AtomicU8::new(Health::Up.value()),
            tracker: Mutex::new(Tracker::default()),
            flows: AtomicU64::new(0),
            meter: Arc::new(Meter::default()),
            open: None,
        }
    }

    /// The member is `Down` while `open` is false; its probe then waits.
    pub fn open_while(mut self, open: Option<super::Gate>) -> Member {
        self.open = open;
        self
    }

    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_none_or(|open| open())
    }

    /// Add `bytes` of traffic at `now` to the load of the member
    /// (`leastload`).
    pub fn add_bytes(&self, bytes: u64, now: Instant) {
        self.meter.add(bytes, now);
    }

    /// Count one open dial of the member until the guard drops.
    pub fn open(&self) -> OpenGuard {
        self.meter.opens.fetch_add(1, Ordering::Relaxed);
        OpenGuard(self.meter.clone())
    }

    /// The dials of the member that have not ended.
    pub fn opens(&self) -> u64 {
        self.meter.opens.load(Ordering::Relaxed)
    }

    /// The bytes that the flows of the member carried, in both directions,
    /// since the start.
    pub fn bytes(&self) -> u64 {
        self.meter.total.load(Ordering::Relaxed)
    }

    /// `socket` with its bytes counted for this member.
    pub fn metered(&self, socket: Arc<dyn Datagrams>) -> Arc<dyn Datagrams> {
        Arc::new(MeteredDatagrams::new(socket, self.meter.clone()))
    }

    /// The socket of a UDP flow through this member, counted for it, and
    /// the addresses of `target` that the member resolved (none with no
    /// target).
    async fn open_udp(&self, target: Option<&Target>) -> Result<Opened, Failure> {
        let (socket, addrs) = match target {
            Some(target) => self.way.dial.datagrams_to(target).await?,
            None => (self.way.dial.datagrams().await?, Vec::new()),
        };
        Ok((self.metered(socket), addrs))
    }

    /// `io` with its bytes counted for this member: a connection that the
    /// member carries outside of a pick (a half of a split session, T-611).
    pub fn metered_io(&self, io: super::BoxedIo) -> super::BoxedIo {
        Box::new(Metered::new(io, self.meter.clone(), None))
    }

    /// The least of the window of passing probe times.
    pub fn rtt_floor(&self) -> Option<std::time::Duration> {
        self.tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rtt_floor()
    }

    fn snapshot(&self, now: Instant) -> Snapshot {
        Snapshot {
            weight: self.weight,
            health: self.health(),
            rtt_floor: self.rtt_floor(),
            opens: self.opens(),
            load: self.meter.load_at(now),
        }
    }

    /// The flows that the pick gave this member.
    pub fn flows(&self) -> u64 {
        self.flows.load(Ordering::Relaxed)
    }

    pub fn health(&self) -> Health {
        if !self.is_open() {
            return Health::Down;
        }
        Health::of(self.health.load(Ordering::Relaxed))
    }
}

/// The choice of the group for one flow.
#[derive(Debug)]
pub enum Selection<'a> {
    /// The flow goes through this member.
    One(&'a Member),
    /// No member takes flows: the flow is refused (the kill switch).
    None,
}

impl std::fmt::Debug for Member {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Member")
            .field("name", &self.name)
            .field("weight", &self.weight)
            .field("health", &self.health())
            .finish()
    }
}

/// A group of ways with weights and a kill switch.
pub struct Balance {
    name: String,
    members: Vec<Member>,
    rng: Mutex<u64>,
    policy: Policy,
    turn: AtomicU64,
    head: Mutex<Head>,
    refused: AtomicU64,
    /// The split of the directions of the datagrams (T-179); off by default.
    split: Option<Split>,
    split_sockets: AtomicU64,
    split_fallbacks: AtomicU64,
    /// The index of the pinned member (T-180); `NO_PIN` for none.
    pinned: AtomicUsize,
    /// The addressing mode of each member, and so of the group.
    addressing: Addressing,
}

const NO_PIN: usize = usize::MAX;

impl Balance {
    /// The group `name` of `members`. Each member dials a destination and
    /// has a weight of 1 or more; a group needs one member or more.
    pub fn new(name: &str, members: Vec<Member>) -> Result<Balance, Failure> {
        let ways: Vec<Way> = members.iter().map(|m| m.way.clone()).collect();
        admit(&ways, &format!("the group {name}"))?;
        Balance::build(name, members, Addressing::Destination)
    }

    /// A group of peer ways (the links of `peer:FINGERPRINT/SERVICE`). Each
    /// member must be a peer way: a group does not mix the two modes. The
    /// group is a peer way ([`Balance::way`]), and a consumer that dials a
    /// destination refuses it.
    pub fn peers(name: &str, members: Vec<Member>) -> Result<Balance, Failure> {
        if members.is_empty() {
            return Err(usage(format!("the group {name} needs one member or more")));
        }
        if let Some(m) = members
            .iter()
            .find(|m| m.way.addressing != Addressing::Peer)
        {
            return Err(usage(format!(
                "the group {name} meets peers, but the member {} dials a destination: a group does not mix the two",
                m.name
            )));
        }
        Balance::build(name, members, Addressing::Peer)
    }

    /// The way of a group: it has the addressing mode of its members.
    pub fn way(self: &Arc<Balance>) -> Way {
        Way {
            dial: self.clone(),
            addressing: self.addressing,
        }
    }

    fn build(name: &str, members: Vec<Member>, addressing: Addressing) -> Result<Balance, Failure> {
        if let Some(m) = members.iter().find(|m| m.weight == 0) {
            return Err(usage(format!(
                "the member {} of the group {name} has the weight 0",
                m.name
            )));
        }
        let mut seed = [0u8; 8];
        let _ = getrandom::fill(&mut seed);
        Ok(Balance {
            name: name.to_string(),
            members,
            rng: Mutex::new(u64::from_le_bytes(seed) | 1),
            policy: Policy::default(),
            turn: AtomicU64::new(0),
            head: Mutex::new(Head::default()),
            refused: AtomicU64::new(0),
            split: None,
            split_sockets: AtomicU64::new(0),
            split_fallbacks: AtomicU64::new(0),
            pinned: AtomicUsize::new(NO_PIN),
            addressing,
        })
    }

    /// The same group with a fixed seed of its pick (the tests).
    pub fn with_seed(self, seed: u64) -> Balance {
        *self.rng.lock().unwrap_or_else(|e| e.into_inner()) = seed | 1;
        self
    }

    /// The same group with the policy `policy` (T-178).
    pub fn with_policy(mut self, policy: Policy) -> Balance {
        self.policy = policy;
        self
    }

    pub fn policy(&self) -> Policy {
        self.policy
    }

    /// The same group with the split of the datagrams (T-179): the socket
    /// sends on the member `up` and receives on the member `down`. TCP
    /// flows keep one member. Both must be members of the group, and not
    /// the same one.
    pub fn with_split(mut self, up: &str, down: &str) -> Result<Balance, Failure> {
        let at = |n: &str| self.members.iter().position(|m| m.name == n);
        let (Some(u), Some(d)) = (at(up), at(down)) else {
            return Err(usage(format!(
                "the split of the group {}: {up} and {down} must be members",
                self.name
            )));
        };
        if u == d {
            return Err(usage(format!(
                "the split of the group {}: up and down are the member {up}; a split needs two",
                self.name
            )));
        }
        self.split = Some(Split { up: u, down: d });
        Ok(self)
    }

    pub fn split(&self) -> Option<Split> {
        self.split
    }

    /// Pin the group to the member `name` (T-180): each flow takes it, and
    /// is refused when it does not take flows (no other member, no direct
    /// way). `None` gives the policy back. A name that is not a member is
    /// an error and the pin stays.
    pub fn pin(&self, name: Option<&str>) -> Result<(), Failure> {
        let at = match name {
            None => NO_PIN,
            Some(n) => self
                .members
                .iter()
                .position(|m| m.name == n)
                .ok_or_else(|| usage(format!("the group {} has no member {n}", self.name)))?,
        };
        self.pinned.store(at, Ordering::Relaxed);
        Ok(())
    }

    /// The name of the pinned member.
    pub fn pinned(&self) -> Option<String> {
        self.members
            .get(self.pinned.load(Ordering::Relaxed))
            .map(|m| m.name.clone())
    }

    /// End a probe round of the group: `minrtt` may move its head.
    pub fn end_round(&self) {
        let now = Instant::now();
        let snaps: Vec<Snapshot> = self.members.iter().map(|m| m.snapshot(now)).collect();
        let mut head = self.head.lock().unwrap_or_else(|e| e.into_inner());
        *head = next_head(*head, &snaps);
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Set the health of the member `index`.
    pub fn set_health(&self, index: usize, health: Health) {
        if let Some(m) = self.members.get(index) {
            m.health.store(health.value(), Ordering::Relaxed);
        }
    }

    /// Drop the member `index` at once (T-288): it takes no flow until a
    /// probe passes, and then it goes through probation.
    pub fn drop_member(&self, index: usize) {
        if let Some(member) = self.members.get(index) {
            let step = member
                .tracker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drop_now();
            member.health.store(step.health.value(), Ordering::Relaxed);
        }
    }

    /// Take the probe `result` of the member `index` (T-097): its tracker
    /// steps, and the pick follows the new health. `control` is the result
    /// of the control probe of this interval.
    pub fn observe(
        &self,
        index: usize,
        result: ProbeResult,
        control: bool,
        now: Instant,
        t: &Thresholds,
    ) -> Option<Step> {
        let member = self.members.get(index)?;
        let step = member
            .tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .observe(result, control, now, t);
        member.health.store(step.health.value(), Ordering::Relaxed);
        Some(step)
    }

    /// The status of the group (`podnet route status --json`, T-097): each
    /// member with its health, its weight, the time of its last probe that
    /// passed and its flows, and the refusals of the kill switch.
    pub fn status(&self) -> serde_json::Value {
        let members: Vec<serde_json::Value> = self
            .members
            .iter()
            .map(|m| {
                let (rtt, floor, reason) = {
                    let t = m.tracker.lock().unwrap_or_else(|e| e.into_inner());
                    (t.rtt(), t.rtt_floor(), t.reason())
                };
                let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
                serde_json::json!({
                    "name": m.name,
                    "way": m.way.label(),
                    "weight": m.weight,
                    "health": m.health().name(),
                    "reason": reason,
                    "rtt_ms": rtt.map(ms),
                    "rtt_floor_ms": floor.map(ms),
                    "bytes": m.bytes(),
                    "opens": m.opens(),
                    "flows": m.flows(),
                })
            })
            .collect();
        let head = self.head.lock().unwrap_or_else(|e| e.into_inner()).index;
        serde_json::json!({
            "group": self.name,
            "policy": self.policy.name(),
            "pinned": self.pinned(),
            "split": self.split_status(),
            "head": head.and_then(|i| self.members.get(i)).map(|m| m.name.as_str()),
            "members": members,
            "refused": self.refused(),
        })
    }

    /// The `split` key of the status: the mode (`off` or `udp`), the
    /// members, the split sockets and the sockets that fell back to one
    /// member.
    fn split_status(&self) -> serde_json::Value {
        let name = |i: usize| self.members.get(i).map(|m| m.name.as_str());
        serde_json::json!({
            "mode": if self.split.is_some() { "udp" } else { "off" },
            "up": self.split.and_then(|s| name(s.up)),
            "down": self.split.and_then(|s| name(s.down)),
            "sockets": self.split_sockets.load(Ordering::Relaxed),
            "fallbacks": self.split_fallbacks.load(Ordering::Relaxed),
        })
    }

    /// The count of the flows that the kill switch refused.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }

    /// The pick of the policy among the members that take flows.
    pub fn pick(&self) -> Selection<'_> {
        self.pick_at(Instant::now())
    }

    /// [`Balance::pick`] with the time `now` (the tests give it).
    pub fn pick_at(&self, now: Instant) -> Selection<'_> {
        let snaps: Vec<Snapshot> = self.members.iter().map(|m| m.snapshot(now)).collect();
        self.pick_of(snaps, self.pin_now())
    }

    /// The index of the pinned member, read once for one decision;
    /// `NO_PIN` for none.
    fn pin_now(&self) -> usize {
        self.pinned.load(Ordering::Relaxed)
    }

    /// The pick of a UDP flow: the rule of [`Balance::pick_at`], with the
    /// members that carry no UDP ([`Dial::carries_udp`]) taken out of the
    /// members that the rule would choose. A pin keeps its own rule: the
    /// pinned member takes the flow when it takes flows and carries UDP, else
    /// the flow is refused; no other member takes its place. With no pin,
    /// `protect` keeps out each member that is not `Up` while a member is
    /// `Up`, from one read of the health of each member. The flow never
    /// leaves the group.
    pub fn pick_datagrams_at(&self, now: Instant) -> Selection<'_> {
        self.pick_datagrams_with(now, self.pin_now())
    }

    /// [`Balance::pick_datagrams_at`] with the pin `pinned` that the caller
    /// read once: the masks and the choice use the same pin.
    fn pick_datagrams_with(&self, now: Instant, pinned: usize) -> Selection<'_> {
        let mut snaps: Vec<Snapshot> = self.members.iter().map(|m| m.snapshot(now)).collect();
        let any_up = snaps.iter().any(|s| s.health == Health::Up);
        let protect = self.policy == Policy::Protect && any_up && pinned >= snaps.len();
        for (snap, m) in snaps.iter_mut().zip(&self.members) {
            if !m.way.dial.carries_udp() || (protect && snap.health != Health::Up) {
                snap.health = Health::Down;
            }
        }
        self.pick_of(snaps, pinned)
    }

    /// The pick of the policy over `snaps`, the pin `pinned` first.
    fn pick_of(&self, snaps: Vec<Snapshot>, pinned: usize) -> Selection<'_> {
        let head = *self.head.lock().unwrap_or_else(|e| e.into_inner());
        let turn = self.turn.fetch_add(1, Ordering::Relaxed);
        let chosen = if let Some(s) = snaps.get(pinned) {
            s.health.takes_flows().then_some(pinned)
        } else if snaps.iter().any(|s| s.health.takes_flows()) {
            choose(self.policy, &snaps, self.next(), turn, &head)
        } else {
            None
        };
        match chosen.and_then(|i| self.members.get(i)) {
            Some(member) => {
                member.flows.fetch_add(1, Ordering::Relaxed);
                Selection::One(member)
            }
            None => {
                self.refused.fetch_add(1, Ordering::Relaxed);
                Selection::None
            }
        }
    }

    /// A pick that also counts an open dial of the member until the guard
    /// drops (`leastload`).
    pub fn pick_open(&self, now: Instant) -> (Selection<'_>, Option<OpenGuard>) {
        match self.pick_at(now) {
            Selection::One(m) => (Selection::One(m), Some(m.open())),
            Selection::None => (Selection::None, None),
        }
    }

    /// The next number of the pick (splitmix64).
    fn next(&self) -> u64 {
        let mut state = self.rng.lock().unwrap_or_else(|e| e.into_inner());
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// The split socket, or `None` when the group falls back to one member
    /// (a member of the split does not take flows) or `pinned` (the pin that
    /// the caller read) names a member. The fallback keeps the pick of the
    /// group, so it never leaves the members that take flows. The member
    /// `up` resolves `target`, when the caller gives one.
    async fn split_datagrams(
        &self,
        pinned: usize,
        target: Option<&Target>,
    ) -> Result<Option<Opened>, Failure> {
        let Some(split) = self.split.filter(|_| pinned >= self.members.len()) else {
            return Ok(None);
        };
        let (up, down) = (&self.members[split.up], &self.members[split.down]);
        // A leg that carries no UDP: the split fails closed (it is no
        // fallback).
        if let Some(m) = [up, down].into_iter().find(|m| !m.way.dial.carries_udp()) {
            let text = format!(
                "the split of the group {} needs UDP on both members: {} carries no UDP",
                self.name, m.name
            );
            return Err(Failure::new(Stage::Connect, Class::Unsupported, text));
        }
        if !(self.eligible(up) && self.eligible(down)) {
            self.split_fallbacks.fetch_add(1, Ordering::Relaxed);
            return Ok(None);
        }
        let (sender, addrs) = up.open_udp(target).await?;
        up.flows.fetch_add(1, Ordering::Relaxed);
        let receiver = match down.way.dial.datagrams().await {
            Ok(receiver) => receiver,
            // The member `down` has no datagrams for now: the socket keeps
            // `up` (the documented fallback of the split).
            Err(e) if temporary(e.class) => {
                self.split_fallbacks.fetch_add(1, Ordering::Relaxed);
                return Ok(Some((sender, addrs)));
            }
            // Each other failure ends the socket, and the sender closes: a
            // way that carries no UDP (`Unsupported`, also one that learns
            // it at the open: a replaced network, a group pinned to such a
            // member), a refusal of a policy, or a fault of the settings.
            Err(e) => return Err(e),
        };
        let receiver = down.metered(receiver);
        down.flows.fetch_add(1, Ordering::Relaxed);
        self.split_sockets.fetch_add(1, Ordering::Relaxed);
        Ok(Some((
            Arc::new(SplitDatagrams::new(sender, receiver)),
            addrs,
        )))
    }

    /// The socket of one UDP flow (to `target`, when the caller gives one):
    /// one read of the pin for the whole open (the split, the masks, the
    /// choice and the refusal).
    async fn open_udp(&self, target: Option<&Target>) -> Result<Opened, Failure> {
        let pinned = self.pin_now();
        if let Some(opened) = self.split_datagrams(pinned, target).await? {
            return Ok(opened);
        }
        match self.pick_datagrams_with(Instant::now(), pinned) {
            Selection::One(member) => member.open_udp(target).await,
            Selection::None => Err(self.udp_refusal(pinned)),
        }
    }

    /// Whether `member` takes a new flow: under `protect`, a member that is
    /// not `Up` takes none while another member is `Up`.
    fn eligible(&self, member: &Member) -> bool {
        let health = member.health();
        if self.policy == Policy::Protect && self.members.iter().any(|m| m.health() == Health::Up) {
            return health == Health::Up;
        }
        health.takes_flows()
    }

    fn refusal(&self, what: &str) -> Failure {
        Failure::new(
            Stage::Connect,
            Class::Policy,
            format!(
                "the group {} has no healthy member: {what} is refused (the kill switch; no direct way)",
                self.name
            ),
        )
    }

    /// The refusal of a UDP flow: no member carries UDP (a lack of the
    /// service), or no member that carries it takes the flow now (the kill
    /// switch: the health of the members, for now, so `TempFail` and not a
    /// refusal of a policy).
    fn udp_refusal(&self, pinned: usize) -> Failure {
        if !self.carries_udp_with(pinned) {
            let text = match self.members.get(pinned).map(|m| &m.name) {
                Some(m) => format!(
                    "the group {} is pinned to {m}, which carries no UDP",
                    self.name
                ),
                None => format!("the group {} has no member that carries UDP", self.name),
            };
            return Failure::new(Stage::Connect, Class::Unsupported, text);
        }
        Failure::new(
            Stage::Connect,
            Class::TempFail,
            format!(
                "the group {} has no healthy member that carries UDP: a datagram socket is refused (the kill switch; no direct way)",
                self.name
            ),
        )
    }
}

impl Balance {
    /// [`Dial::carries_udp`] with the pin `pinned`: the pinned member
    /// carries UDP; with no pin, each member of the split carries it, else
    /// one member or more carries it.
    fn carries_udp_with(&self, pinned: usize) -> bool {
        let carries = |i: usize| self.members[i].way.dial.carries_udp();
        if pinned < self.members.len() {
            return carries(pinned);
        }
        match self.split {
            Some(split) => carries(split.up) && carries(split.down),
            None => (0..self.members.len()).any(carries),
        }
    }
}

/// True for the class of a UDP open that can work later: the way is down,
/// busy or slow for now ([`Dial::datagrams`]).
fn temporary(class: Class) -> bool {
    matches!(class, Class::Unavailable | Class::TempFail | Class::Timeout)
}

fn usage(text: String) -> Failure {
    Failure::new(Stage::Connect, Class::Usage, text)
}

impl Dial for Balance {
    fn label(&self) -> String {
        let members: Vec<String> = self
            .members
            .iter()
            .map(|m| format!("{}*{}", m.name, m.weight))
            .collect();
        let policy = match self.policy {
            Policy::Weighted => String::new(),
            p => format!(" {}", p.name()),
        };
        format!("group {}{policy}({})", self.name, members.join(", "))
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let (selection, open) = self.pick_open(Instant::now());
            match selection {
                Selection::One(member) => {
                    let mut conn = member.way.dial.dial(target, deadline).await?;
                    // The meter counts each byte of the flow for the member;
                    // the open dial ends at the first byte.
                    conn.io = Box::new(Metered::new(conn.io, member.meter.clone(), open));
                    Ok(conn)
                }
                Selection::None => Err(self.refusal(&format!("the flow to {target}"))),
            }
        })
    }

    /// True when one member or more sends the name.
    fn names_inside(&self) -> bool {
        self.members.iter().any(|m| m.way.dial.names_inside())
    }

    /// True when the group can carry UDP: its pinned member carries it;
    /// with no pin, each member of its split carries it, else one member or
    /// more carries it.
    fn carries_udp(&self) -> bool {
        self.carries_udp_with(self.pin_now())
    }

    /// The datagrams of one member of the pick of a UDP flow
    /// ([`Balance::pick_datagrams_at`]): each datagram of the socket keeps
    /// that member.
    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Ok(self.open_udp(None).await?.0) })
    }

    /// The flow to `target` takes one member of the pick, as
    /// [`Balance::datagrams`]; that member resolves a name.
    fn datagrams_to<'a>(&'a self, target: &'a Target) -> BoxFuture<'a, Result<Opened, Failure>> {
        Box::pin(self.open_udp(Some(target)))
    }
}

/// A UDP socket, and the addresses of its target (none with no target).
type Opened = (Arc<dyn Datagrams>, Vec<std::net::SocketAddr>);

/// One group of `--group NAME=a*2,b*1`: the name, and each member with its
/// weight (1 when the member has no `*N`).
pub fn parse_group(spec: &str) -> Result<(String, Vec<(String, u32)>), Failure> {
    let (name, list) = spec
        .split_once('=')
        .ok_or_else(|| usage(format!("--group {spec:?}: give NAME=MEMBER*WEIGHT,...")))?;
    let name = name.trim();
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(usage(format!(
            "--group {spec:?}: the name is letters, digits, - and _"
        )));
    }
    let mut members = Vec::new();
    for item in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let (member, weight) = match item.split_once('*') {
            Some((m, w)) => {
                let weight = w
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|w| (1..=1000).contains(w))
                    .ok_or_else(|| {
                        usage(format!("--group {name}: the weight of {m} is 1 to 1000"))
                    })?;
                (m.trim(), weight)
            }
            None => (item, 1),
        };
        if member.is_empty() {
            return Err(usage(format!("--group {name}: a member has no name")));
        }
        if members.iter().any(|(m, _): &(String, u32)| m == member) {
            return Err(usage(format!(
                "--group {name}: the member {member} is there twice"
            )));
        }
        members.push((member.to_string(), weight));
    }
    if members.is_empty() {
        return Err(usage(format!("--group {name}: give one member or more")));
    }
    Ok((name.to_string(), members))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod udp_tests;
