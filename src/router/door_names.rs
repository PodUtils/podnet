//! The name of a datagram of a door (SOCKS5 UDP ASSOCIATE): the way that the
//! rules give for this name resolves it, as for a CONNECT. The question leaves over no
//! other way.
//!
//! A way with no resolver of its own for UDP ([`Class::Unsupported`]: `direct`, `turn://`,
//! a `wg:` file with no `DNS`) leaves the name to the resolver of this host. That one is
//! asked only when the way can refuse no flow: with `fallback: reject`, and with a
//! way that can end in `reject`, the datagram is dropped.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use podnet_vnet::door::Door;
use tokio::time::Instant;

use super::carry::{Fallback, Ledger};
use super::optional::REJECT;
use super::rules_layers::Layers;
use crate::network::{
    Balance, BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target, Way,
};

/// Where the flows of each way can end.
pub(crate) struct Ends<'a> {
    /// The fallback of an optional network.
    pub fallback: &'a dyn Fn(&str) -> Option<String>,
    pub groups: &'a [(String, Arc<Balance>)],
}

impl Ends<'_> {
    /// Whether a flow of the network or the group `name` can end in `reject`. The check
    /// of the file refused each cycle.
    fn can_reject(&self, name: &str) -> bool {
        if let Some(fallback) = (self.fallback)(name) {
            return fallback == REJECT || self.can_reject(&fallback);
        }
        let group = self.groups.iter().find(|(group, _)| group == name);
        group.is_some_and(|(_, group)| group.members().iter().any(|m| self.can_reject(&m.name)))
    }
}

/// The ways that can end in `reject`, for each door of a router. A reload changes them.
#[derive(Default)]
pub(crate) struct Closed(RwLock<Vec<Arc<dyn Dial>>>);

impl Closed {
    /// The ways of `ways` that can end in `reject`.
    pub fn of(ways: &HashMap<String, Way>, ends: &Ends) -> Vec<Arc<dyn Dial>> {
        let closed = ways.iter().filter(|(name, _)| ends.can_reject(name));
        closed.map(|(_, way)| way.dial.clone()).collect()
    }

    pub fn set(&self, ways: Vec<Arc<dyn Dial>>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = ways;
    }

    fn has(&self, way: &Way) -> bool {
        let at = |dial: &Arc<dyn Dial>| Arc::as_ptr(dial) as *const ();
        let closed = self.0.read().unwrap_or_else(PoisonError::into_inner);
        closed.iter().any(|dial| at(dial) == at(&way.dial))
    }
}

/// The dial that resolves the names of the datagrams of one door.
pub(super) struct Names {
    layers: Arc<Layers>,
    /// `fallback: reject`.
    strict: bool,
    closed: Arc<Closed>,
}

/// `door` with the names of the datagrams of a door with `layers`. The
/// lookups count as no flow of the door.
pub(super) fn wrap(
    door: Door,
    layers: &Arc<Layers>,
    fallback: Fallback,
    closed: &Arc<Closed>,
) -> Door {
    let names = Names {
        layers: layers.clone(),
        strict: fallback == Fallback::Reject,
        closed: closed.clone(),
    };
    let ledger = Arc::new(Ledger::default());
    ledger.change(fallback);
    door.with_names(ledger.owned(Arc::new(names)))
}

impl Names {
    fn refuses(&self, way: &Way) -> bool {
        self.strict || self.closed.has(way)
    }
}

impl Dial for Names {
    fn label(&self) -> String {
        "the names of a door".to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let text = format!("{target}: this way only resolves names");
            Err(Failure::new(Stage::Connect, Class::Usage, text))
        })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure>> {
        Box::pin(async move {
            let way = self.layers.way_for(target, true)?;
            let carries = way.dial.carries_udp();
            match way.dial.datagrams_to(target).await {
                // The way has no resolver, and this host must not hear the name.
                Err(e) if e.class == Class::Unsupported && (!carries || self.refuses(&way)) => {
                    Err(Failure::new(e.stage, Class::Policy, e.text()))
                }
                done => done,
            }
        })
    }
}
