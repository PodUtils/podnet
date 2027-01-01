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
use std::os::fd::AsRawFd as _;

use anyhow::{anyhow, bail, Context as _, Result};
use serde::{Deserialize, Serialize};

use super::{read_default, Hop, NextHop, Plan, Wan, MAIN};

/// How the aggregate route uses the WANs.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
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
/// WANs take flows (the probe), `present` which WANs have a route ([`present`]).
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
/// [`aggregate_wans`] that are [`present`]. An error when podnet cannot read
/// the state of a WAN: the aggregate route then stays as it is.
pub fn aggregate_hops(plan: &Plan, routed: &[bool]) -> Result<Vec<NextHop>> {
    aggregate_from(plan, routed, &super::read::defaults()?)
}

pub(super) fn aggregate_from(
    plan: &Plan,
    routed: &[bool],
    defaults: &super::read::Defaults,
) -> Result<Vec<NextHop>> {
    let hops = aggregate_pool(plan, defaults)?;
    let there: Vec<bool> = hops.iter().map(Option::is_some).collect();
    Ok(aggregate_wans(plan.mode, routed, &there)
        .into_iter()
        .filter_map(|i| hops[i])
        .collect())
}

/// Prefer a WAN with a carrier in failover mode. Keep the normal order
/// when none has a carrier. Each WAN keeps its own route for the probe.
pub(super) fn aggregate_pool(
    plan: &Plan,
    defaults: &super::read::Defaults,
) -> Result<Vec<Option<NextHop>>> {
    let hops = present_from(plan, defaults)?;
    if plan.mode == Mode::Failover {
        let mut running = hops.clone();
        for (hop, wan) in running.iter_mut().zip(&plan.wans) {
            if hop.is_some() && !link_flag(&wan.dev, libc::IFF_RUNNING)? {
                *hop = None;
            }
        }
        if running.iter().any(Option::is_some) {
            return Ok(running);
        }
    }
    Ok(hops)
}

/// The route by its device that the own table of each WAN holds now, else
/// `None`. The keeper writes that table first, so a WAN with no route is one
/// that the kernel refuses: its device is absent or down, or it lost its
/// address (T-919). In the aggregate route it would block the write. The
/// gateway is the one of the table: a new gateway of `auto` that is not
/// written yet, or that the kernel refuses, takes no WAN out.
pub fn present(plan: &Plan) -> Result<Vec<Option<NextHop>>> {
    present_from(plan, &super::read::defaults()?)
}

fn present_from(plan: &Plan, defaults: &super::read::Defaults) -> Result<Vec<Option<NextHop>>> {
    plan.wans
        .iter()
        .map(|w| {
            let Ok((index, _, weight)) = wan_from(w, defaults)? else {
                return Ok(None);
            };
            let held = defaults.get(&w.table).into_iter().flatten();
            let hop = held.copied().find(|hop| hop.0 == index);
            Ok(hop.map(|(_, gateway, _)| (index, gateway, weight)))
        })
        .collect()
}

/// A next hop, or why the WAN has none now.
pub type Look = std::result::Result<NextHop, anyhow::Error>;

/// The next hop of a WAN now: its ifindex, its gateway (`gateway: auto`:
/// the gateway of the main table's default route by its device) and its
/// weight. The inner error: the device does not exist or is admin down
/// (T-919: the kernel refuses a route by it), or `auto` finds no such route.
/// The outer error: podnet cannot read that state (for example no free
/// descriptor); it says nothing about the WAN.
pub fn wan_hop(w: &Wan) -> Result<Look> {
    if w.auto_gateway {
        wan_from(w, &super::read::defaults()?)
    } else {
        wan_from(w, &super::read::Defaults::new())
    }
}

pub(super) fn wan_from(w: &Wan, defaults: &super::read::Defaults) -> Result<Look> {
    look(
        &Hop {
            dev: w.dev.clone(),
            gateway: w.gateway,
            weight: w.weight,
            auto_gateway: w.auto_gateway,
        },
        |i| {
            Ok(gateway(
                defaults.get(&MAIN).map(Vec::as_slice).unwrap_or_default(),
                i,
            ))
        },
    )
}

fn look(h: &Hop, main_gateway: impl FnOnce(u32) -> Result<Option<Ipv4Addr>>) -> Result<Look> {
    let Some(index) = device(&h.dev)? else {
        return Ok(Err(anyhow!(
            "kernel: the interface {:?} does not exist",
            h.dev
        )));
    };
    if !link_flag(&h.dev, libc::IFF_UP)? {
        return Ok(Err(anyhow!("kernel: the device {} is down", h.dev)));
    }
    let gateway = match h.auto_gateway {
        false => h.gateway,
        true => match main_gateway(index)? {
            Some(gateway) => Some(gateway),
            None => {
                return Ok(Err(anyhow!(
                "kernel: gateway auto: the main table has no default route by {} with a gateway",
                h.dev
            )))
            }
        },
    };
    Ok(Ok((index, gateway, h.weight)))
}

/// One hop of [`Plan::routes`] for the start: each fault is an error.
pub fn resolve(h: &Hop) -> Result<NextHop> {
    look(h, main_gateway)?
}

/// The errno of "no such device".
fn no_device(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::ENODEV | libc::ENXIO))
}

/// The ifindex of `dev`; `None` when it does not exist.
pub(super) fn device(dev: &str) -> Result<Option<u32>> {
    let name = std::ffi::CString::new(dev).with_context(|| dev.to_string())?;
    // SAFETY: `name` is a C string that lives for the call.
    match unsafe { libc::if_nametoindex(name.as_ptr()) } {
        0 => match std::io::Error::last_os_error() {
            e if no_device(&e) => Ok(None),
            e => bail!("kernel: the index of {dev}: {e}"),
        },
        n => Ok(Some(n)),
    }
}

/// Check one flag of the device.
fn link_flag(dev: &str, flag: i32) -> Result<bool> {
    // egress-exempt: a local socket for an ioctl; it sends nothing
    let socket = std::net::UdpSocket::bind("0.0.0.0:0")
        .with_context(|| format!("kernel: the flags of {dev}: socket"))?;
    let mut request = pod_hold::netns::ifreq_for(dev);
    // SAFETY: SIOCGIFFLAGS with a valid ifreq, which has the flags after it.
    unsafe {
        let request: *mut libc::ifreq = &mut request;
        if libc::ioctl(socket.as_raw_fd(), libc::SIOCGIFFLAGS as _, request) < 0 {
            return match std::io::Error::last_os_error() {
                // The device went since the look at its index.
                e if no_device(&e) => Ok(false),
                e => bail!("kernel: the flags of {dev}: {e}"),
            };
        }
        Ok((*request).ifr_ifru.ifru_flags & flag as libc::c_short != 0)
    }
}

/// The gateway of the default route of the main table by the device
/// `index`.
fn main_gateway(index: u32) -> Result<Option<Ipv4Addr>> {
    let hops = read_default(MAIN)?.unwrap_or_default();
    Ok(gateway(&hops, index))
}

fn gateway(hops: &[NextHop], index: u32) -> Option<Ipv4Addr> {
    hops.iter()
        .find_map(|(i, gateway, _)| gateway.filter(|_| *i == index))
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
