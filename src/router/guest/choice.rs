//! What a guest that runs can change ([`Choice`]): its ways, its rules and its
//! published ports. A change is one new value, so each flow sees the choice of before
//! or the new one, never a part of both.

use std::sync::{Arc, PoisonError};

use anyhow::Result;

use super::life::Bound;
use super::publish::{self, Publish};
use super::{GuestConfig, RouterGuest};
use crate::network::{Dial, Way};
use crate::router::carry::Fallback;
use crate::router::opens::Opens;
use crate::router::rules_layers::{Keys, Layers};
use crate::router::user_rules::Keep;

/// The keys of a guest that can change while it runs.
pub const LIVE: [&str; 7] = [
    "via",
    "tailscale",
    "fallback",
    "user_rules",
    "rules",
    "allow_shadowed_rules",
    "publish",
];

/// The ways, the rules and the published ports of a guest now.
pub struct Choice {
    /// The keys of the guest; `None` for a wire that no router file has.
    pub config: Option<GuestConfig>,
    /// The rules, by their layers, and the way of `via` after them.
    pub layers: Arc<Layers>,
    /// The dial of TCP over the layers.
    pub dial: Arc<dyn Dial>,
    /// The ports of the guest that the host reaches ([`publish`]).
    pub publish: Vec<Publish>,
}

/// What one flow starts with. The pump takes it one time: the policy, the way and the
/// check of each address use the same rules, also when the guest changes meanwhile.
#[derive(Clone)]
pub struct Turn {
    /// The changes of the ways of the guest before this flow.
    pub(super) changes: u64,
    pub layers: Arc<Layers>,
}

/// A change of a guest that can only succeed.
pub struct Plan {
    pub guest: Arc<RouterGuest>,
    choice: Choice,
    fallback: Fallback,
    bound: Vec<Bound>,
}

/// The layers of `config`; an unchanged rules file of `old` stays as it is. No key that
/// [`Opens`] reads can change, so its flows and its lines go on too.
pub(super) fn layers(
    what: &str,
    config: &GuestConfig,
    ways: &std::collections::HashMap<String, Way>,
    keep: &Keep,
    old: Option<&Layers>,
) -> Result<Layers> {
    let keys = Keys {
        user_rules: config.user_rules.as_deref(),
        rules: config.rules.as_deref(),
        allow_shadowed: config.allow_shadowed_rules,
        tailscale: config.tailscale.as_deref(),
        via: &config.via,
        opens: match old.and_then(Layers::opens) {
            Some(opens) => Some(opens.clone()),
            None => Some(Opens::of(what, config)?),
        },
        old,
    };
    Layers::build(what, &keys, ways, keep)
}

impl RouterGuest {
    /// The choice of now.
    pub fn choice(&self) -> Arc<Choice> {
        let now = self.choice.read().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }

    pub fn layers(&self) -> Arc<Layers> {
        self.choice().layers.clone()
    }

    pub fn dial(&self) -> Arc<dyn Dial> {
        self.choice().dial.clone()
    }

    /// The rules and the ways for a new flow.
    pub fn turn(&self) -> Turn {
        // The count of the changes first: a flow with the ways of before a change
        // has the count of before it.
        let changes = self.ledger.changes();
        let layers = self.layers();
        Turn { changes, layers }
    }

    /// Check the keys `config` for this guest, and do each step that can fail: the
    /// rules files, the ways, the listeners. Nothing of the guest changes. An error
    /// names the key.
    pub(in crate::router) fn plan(
        self: &Arc<Self>,
        what: &str,
        config: GuestConfig,
        ways: &std::collections::HashMap<String, Way>,
        keep: &Keep,
    ) -> Result<Plan> {
        let now = self.choice();
        let Some(old) = &now.config else {
            anyhow::bail!("{what}: this guest has no keys");
        };
        let (old, new) = (serde_json::to_value(old)?, serde_json::to_value(&config)?);
        let keys = new.as_object().into_iter().flat_map(|keys| keys.keys());
        for key in keys.filter(|key| old[key.as_str()] != new[key.as_str()]) {
            anyhow::ensure!(
                LIVE.contains(&key.as_str()),
                "{what}.{key}: it cannot change while the guest runs"
            );
        }
        let (_, net) = config.check(what)?;
        let published = publish::parse(what, &config.publish, net)?;
        let layers = layers(what, &config, ways, keep, Some(&now.layers))?;
        let layers = Arc::new(layers);
        let known = |entry: &&Publish| !now.publish.iter().any(|old| old.same_port(entry));
        let bound = super::life::bind_all(published.iter().filter(known));
        let bound = bound.map_err(|(entry, e)| {
            anyhow::anyhow!("{what}.publish: {}: {e}", super::life::shown(&entry))
        })?;
        Ok(Plan {
            guest: self.clone(),
            choice: Choice {
                dial: self.ledger.owned(layers.dial()),
                layers,
                publish: published,
                config: Some(config.clone()),
            },
            fallback: config.fallback,
            bound,
        })
    }
}

impl Plan {
    /// Put the change in force for each new flow.
    pub(in crate::router) fn commit(self) -> Arc<RouterGuest> {
        let Plan {
            guest,
            choice,
            fallback,
            bound,
        } = self;
        // No fallback from here on, also for a flow with the ways of before.
        if fallback == Fallback::Reject {
            guest.ledger.change(fallback);
        }
        guest.life.publish(&choice.publish, bound);
        let layers = choice.layers.clone();
        *guest.choice.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(choice);
        guest.ledger.change(fallback);
        layers.watch();
        guest
    }
}
