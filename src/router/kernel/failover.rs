//! `mode: failover` and `gateway: auto` of the kernel mode (GitHub #1005,
//! ask 4).
//!
//! The weighted mode puts each healthy WAN in the aggregate route, so the
//! kernel splits the new flows by weight. For one box with WARP and its own
//! `eth0` as a second WAN, that is a leak: half of the flows left with the
//! address of the host (measured: 8 of 16). `mode: failover` puts one WAN in
//! the aggregate route: the first WAN of the file that takes flows (the
//! probe of the `health` section says which), else the first WAN whose
//! device exists. The order of the file is the order of preference. A flow
//! keeps the WAN it started on (the chains `sticky_*` of the guard): a
//! failover moves the new flows only.
//!
//! `gateway: auto` takes the next hop of a WAN from the default route of
//! the main table by the device of the WAN (a DHCP lease writes it there),
//! each time podnet writes the route: a new lease with a new gateway is
//! followed at the next write.

use std::net::Ipv4Addr;

use anyhow::{bail, Result};
use serde::Deserialize;

use super::{ifindex, read_default, Hop, NextHop, Plan, Wan, MAIN};

/// How the aggregate route uses the WANs.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Each WAN that takes flows, by weight (the default).
    #[default]
    Weighted,
    /// The first WAN that takes flows, alone.
    Failover,
}

impl Plan {
    /// The plan writes a table of nf_tables: the masquerade, the MSS clamp,
    /// or the chains of the flows of the failover mode.
    pub fn nft(&self) -> bool {
        self.guard.nft() || self.mode == Mode::Failover
    }
}

/// The positions of the WANs of the aggregate route: `routed` says which
/// WANs take flows (the probe), `present` which devices exist now.
pub fn aggregate_wans(mode: Mode, routed: &[bool], present: &[bool]) -> Vec<usize> {
    let exists: Vec<usize> = (0..present.len()).filter(|&i| present[i]).collect();
    let taking: Vec<usize> = exists
        .iter()
        .copied()
        .filter(|&i| routed.get(i).copied().unwrap_or(true))
        .collect();
    let pool = if taking.is_empty() { exists } else { taking };
    match mode {
        Mode::Weighted => pool,
        Mode::Failover => pool.into_iter().take(1).collect(),
    }
}

/// The hops of the aggregate route of `plan` now: the WANs of
/// [`aggregate_wans`], each resolved ([`wan_hop`]).
pub fn aggregate_hops(plan: &Plan, routed: &[bool]) -> Vec<NextHop> {
    let hops: Vec<Option<NextHop>> = plan.wans.iter().map(|w| wan_hop(w).ok()).collect();
    let present: Vec<bool> = hops.iter().map(Option::is_some).collect();
    aggregate_wans(plan.mode, routed, &present)
        .into_iter()
        .filter_map(|i| hops[i])
        .collect()
}

/// The next hop of a WAN now: its ifindex, its gateway (`gateway: auto`:
/// the gateway of the main table's default route by its device) and its
/// weight. An error when the device does not exist, or when `auto` finds
/// no such route.
pub fn wan_hop(w: &Wan) -> Result<NextHop> {
    resolve(&Hop {
        dev: w.dev.clone(),
        gateway: w.gateway,
        weight: w.weight,
        auto_gateway: w.auto_gateway,
    })
}

/// [`wan_hop`] of one hop of [`Plan::routes`].
pub fn resolve(h: &Hop) -> Result<NextHop> {
    let index = ifindex(&h.dev)?;
    let gateway = if h.auto_gateway {
        Some(main_gateway(&h.dev, index)?)
    } else {
        h.gateway
    };
    Ok((index, gateway, h.weight))
}

/// The gateway of the default route of the main table by the device
/// `index`.
fn main_gateway(dev: &str, index: u32) -> Result<Ipv4Addr> {
    let hops = read_default(MAIN)?.unwrap_or_default();
    match hops.iter().find(|(i, g, _)| *i == index && g.is_some()) {
        Some((_, Some(g), _)) => Ok(*g),
        _ => bail!(
            "kernel: gateway auto: the main table has no default route by {dev} with a gateway"
        ),
    }
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
