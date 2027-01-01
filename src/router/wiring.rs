//! The layers around the dial of one network of a router, from the link out:
//!
//! 1. the `Swap` of the control socket (a reconnect and a rotate, T-180);
//! 2. the resolver at the far end of the network (T-098), else the guard of a
//!    guest flow (T-654);
//! 3. the carrier: which network took a flow ([`super::carry`]);
//! 4. the `dial_timeout` of the network and, for an optional one, its fallback
//!    ([`super::optional`]).

use std::sync::Arc;

use super::carry;
use super::dial_limit::DialTimeout;
use super::guest::guard;
use super::optional::{self, Optionals};
use super::resolving::Resolving;
use crate::network::{Swap, Target, Way};

/// The keys of the file for one network.
pub(super) struct Keys<'a> {
    pub name: &'a str,
    /// Its spec; `None` in a test that gives the way alone.
    pub spec: Option<&'a str>,
    pub upstream: Option<Target>,
    pub limit: Option<&'a DialTimeout>,
}

/// Put the layers around `way`; the swap of its link.
pub(super) fn wire(keys: Keys, way: &mut Way, optionals: &Optionals) -> Arc<Swap> {
    let Keys {
        name,
        spec,
        upstream,
        limit,
    } = keys;
    let swap = Arc::new(Swap::new(way.dial.clone()));
    way.dial = swap.clone();
    if let Some(upstream) = upstream {
        optional::resolves(optionals, name, &upstream);
        let dial = guard::to_target(spec.unwrap_or_default(), swap.clone());
        way.dial = Arc::new(Resolving::new(dial, upstream));
    } else if let Some(spec) = spec {
        way.dial = guard::wrap(spec, way.dial.clone());
    }
    way.dial = carry::carrier(name, way.dial.clone());
    optional::wrap(optionals, name, way, limit);
    swap
}
