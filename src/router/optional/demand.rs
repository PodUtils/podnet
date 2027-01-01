//! A network that opens at its first flow (`start: on-demand`).
//!
//! ```yaml
//! optional:
//!   warp: out
//! start:               # NETWORK: now or on-demand
//!   warp: on-demand
//! idle:                # optional: NETWORK: TIME, 30s to 24h; default 5m
//!   warp: 10m
//! ```
//!
//! * The network is `idle` until a flow of a guest or a door asks for it: no session and no
//!   registration. A check, a probe and a control ask for nothing.
//! * The flow that asks, and each one that comes in the first [`WAIT`] after it, waits
//!   until the network is up, at most to the end of that time. Then it takes the
//!   fallback, or it is refused.
//! * The network is idle again when it had no open flow and no new one for the time of the
//!   key `idle`. A network that does not come up starts no new try after the same time; a
//!   try that runs can go on to its end.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use pod_core::number::{check, Kind, Rule, SPAN};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::fallback::Fallback;
use super::{Optional, Record, State};
use crate::network::{BoxFuture, Connected, Datagrams, Dial, Failure, Target};
use crate::router::carry;

/// The time that a flow waits for a network that opens.
pub const WAIT: Duration = Duration::from_secs(1);
/// The time with no flow after which the network is idle, by default.
pub const IDLE: Duration = Duration::from_secs(300);

/// The key `start` of a network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Start {
    #[default]
    Now,
    OnDemand,
}

/// The key `idle`: `10m`, or a count of seconds. 30 s to 24 h.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idle(pub Duration);

impl Serialize for Idle {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(self.0.as_secs())
    }
}

impl<'de> Deserialize<'de> for Idle {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        const RULE: Rule = Rule::new("it", SPAN, Kind::Span, 30, 86_400);
        let text = match serde_json::Value::deserialize(from)? {
            serde_json::Value::String(text) => text,
            serde_json::Value::Number(secs) => format!("{secs}s"),
            other => other.to_string(),
        };
        let secs = check(&RULE, &text).map_err(serde::de::Error::custom)?;
        Ok(Idle(Duration::from_secs(secs)))
    }
}

struct Times {
    /// The last flow.
    used: Instant,
    /// The flow that opened the network, while the first try runs.
    began: Option<Instant>,
}

/// What the flows ask of a network that opens on demand.
pub(in crate::router) struct Demand {
    idle: Duration,
    times: Mutex<Times>,
    asked: Notify,
    udp: bool,
}

impl Demand {
    /// `udp`: the network carries UDP when it is up.
    pub fn new(idle: Option<Idle>, udp: bool) -> Demand {
        Demand {
            idle: idle.map_or(IDLE, |Idle(time)| time),
            times: Mutex::new(Times {
                used: Instant::now(),
                began: None,
            }),
            asked: Notify::new(),
            udp,
        }
    }

    fn times(&self) -> MutexGuard<'_, Times> {
        self.times.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A flow uses the network now, or would.
    pub fn touch(&self) {
        self.times().used = Instant::now();
    }

    /// No flow used it for the time of the key.
    pub fn over(&self) -> bool {
        self.times().used.elapsed() >= self.idle
    }

    /// The end of the wait of the flows; `None` while the network is idle.
    fn until(&self) -> Option<Instant> {
        self.times().began.map(|began| began + WAIT)
    }

    /// True while a flow waits for the network.
    pub fn waits(&self) -> bool {
        self.until().is_some_and(|until| Instant::now() < until)
    }
}

impl Optional {
    /// The network opens now, or waits for a flow: a flow asks here first.
    pub(super) fn opens(&self, record: &Record) -> bool {
        let Some(demand) = &self.demand else {
            return false;
        };
        record.state == State::Idle || (record.state == State::Starting && demand.waits())
    }

    /// The network is idle until [`Optional::demanded`].
    pub(super) fn sleep(&self) {
        let Some(demand) = &self.demand else { return };
        demand.times().began = None;
        let mut record = self.record();
        record.state = State::Idle;
        record.reason = None;
        record.suspect = false;
        record.tries = 0;
        record.since = super::now();
        self.judged.notify_waiters();
        record.life.end();
    }

    /// Wait for a flow that asks for the idle network.
    pub(super) async fn demanded(&self) {
        let Some(demand) = &self.demand else { return };
        loop {
            tokio::select! {
                () = self.answer_question() => {}
                () = demand.asked.notified() => break,
            }
        }
        let mut record = self.record();
        demand.times().began = Some(Instant::now());
        record.state = State::Starting;
        record.since = super::now();
    }

    /// Ask an idle network to open. False when it is not idle.
    pub(in crate::router) fn ask(&self) -> bool {
        let idle = self.record().state == State::Idle;
        if let Some(demand) = self.demand.as_ref().filter(|_| idle) {
            demand.asked.notify_one();
        }
        idle
    }
}

/// The way of a network that opens on demand, while it is idle or its first try runs.
pub(super) struct OnDemand(pub Weak<Optional>);

impl OnDemand {
    /// The way of a flow: the network when it is up in time, else its fallback.
    async fn way(&self) -> Arc<dyn Dial> {
        let Some(optional) = self.0.upgrade() else {
            return Arc::new(super::Reject("network".into()));
        };
        // Only a flow of a guest or a door asks.
        if let Some(demand) = optional.demand.as_ref().filter(|_| carry::is_flow()) {
            demand.touch();
            loop {
                let change = optional.judged.notified();
                tokio::pin!(change);
                // The waiter is in the list before the look at the state.
                change.as_mut().enable();
                optional.ask();
                let until = {
                    let record = optional.record();
                    if !optional.opens(&record) {
                        break;
                    }
                    demand.until().unwrap_or_else(|| Instant::now() + WAIT)
                };
                if tokio::time::timeout_at(until, change).await.is_err() {
                    break;
                }
            }
        }
        match optional.taken.get().filter(|_| optional.takes()) {
            Some(taken) => taken.clone(),
            None => Arc::new(optional.fallback_now()),
        }
    }
}

impl Dial for OnDemand {
    fn label(&self) -> String {
        "on demand".to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.way().await.dial(target, deadline).await })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.way().await.dial_http(target, deadline).await })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.way().await.dial_addrs(host, addrs, deadline).await })
    }

    /// True: the way that takes the flow resolves its name.
    fn names_inside(&self) -> bool {
        true
    }

    fn carries_udp(&self) -> bool {
        let Some(optional) = self.0.upgrade() else {
            return false;
        };
        let opens = optional.opens(&optional.record());
        let own = match (optional.takes(), &optional.demand) {
            (true, _) => optional.taken.get().is_some_and(|dial| dial.carries_udp()),
            (false, demand) => opens && demand.as_ref().is_some_and(|demand| demand.udp),
        };
        own || (!optional.takes() && optional.fallback_now().carries_udp())
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { self.way().await.datagrams().await })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move { self.way().await.datagrams_to(target).await })
    }
}

impl Optional {
    /// The way of the fallback for a flow of now.
    pub(super) fn fallback_now(&self) -> Fallback {
        Fallback {
            of: self.name.clone(),
            inner: self.other_dial(),
            life: self.record().waiting.clone(),
        }
    }
}

#[cfg(test)]
#[path = "demand_tests.rs"]
mod tests;
