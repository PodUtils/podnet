//! A host with several ways (T-1047): one node that stands at the relay of its
//! pair and at a DERP server, and one operator file or text that names both.
//!
//! `pod-ways` of PodUtils/podcrates does the work: the doors of the node on one
//! keeper of sessions, and the race of the ways of an operator. This module is
//! the glue:
//!
//! * [`make`] gives a pair its ways: the operator part, and the part of the node
//!   beside the pair file (`pair-NAME.ways.json`).
//! * [`run_node`] runs the node of a stored pair: with its ways when the pair
//!   has them, else as before (`relay_reverse::run_node_by_sign`).
//! * [`connect`] carries a stream to a host over the first way that answers. The
//!   session goes to another way when its own is away.
//!
//! Each session has the end-to-end channel above the resumable layer, on each
//! way: a session that moves cannot change its form.
//!
//! Exit codes: 75 when a way says that the node is offline, or the node has no
//! place, 69 when no way answers, 77 for a key that an end refuses, 78 for a pair that ended.

mod away;
mod ending;
mod node;
mod operator;
mod pair;
mod roads;
pub mod state;

pub use node::{run_derp_node, run_node, NodeSetup};
pub use operator::{check, connect, connect_noting, connect_over};
pub use pair::{home, make, new_name, HOME_WITHIN};

use anyhow::{anyhow, Result};

use crate::exit::{fault, Fault};

/// The ways that a user turned off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Off {
    pub relay: bool,
    pub derp: bool,
}

impl Off {
    /// The switches `--no-relay` and `--no-derp`. Both together leave no way.
    pub fn of(no_relay: bool, no_derp: bool) -> Result<Off> {
        if no_relay && no_derp {
            return Err(no_way("--no-relay and --no-derp"));
        }
        Ok(Off {
            relay: no_relay,
            derp: no_derp,
        })
    }
}

/// The error of switches that leave no way.
pub fn no_way(switches: &str) -> anyhow::Error {
    fault(
        Fault::Usage,
        anyhow!("{switches}: no way to the host is left"),
    )
}
