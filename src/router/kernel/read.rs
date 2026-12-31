//! What the kernel has: the policy rules and the default routes.

use std::net::Ipv4Addr;

use anyhow::Result;

use super::{
    attrs, u32_of, NextHop, Rule, Select, Socket, AF_INET, FRA_FWMARK, FRA_FWMASK, FRA_PRIORITY,
    FRA_SUPPRESS_PREFIXLEN, FRA_TABLE, FR_ACT_TO_TBL, RTA_GATEWAY, RTA_MULTIPATH, RTA_OIF,
    RTA_TABLE, RTM_GETROUTE, RTM_GETRULE, RTN_UNICAST,
};

const FRA_PAD: u16 = 18;
const FRA_PROTOCOL: u16 = 21;

/// One IPv4 rule of the kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub priority: u32,
    pub table: u32,
    /// The rule, when it has the exact shape of a rule of a plan: no
    /// inversion, no selector but a whole fwmark, the action "table", and no
    /// protocol. `None` for a rule of another program.
    pub own: Option<Rule>,
}

/// One `fib_rule_hdr` and its attributes.
pub(super) fn found(body: &[u8]) -> Option<Found> {
    if body.len() < 12 || body[0] != AF_INET {
        return None;
    }
    let (mut priority, mut table) = (0, u32::from(body[4]));
    let (mut mark, mut mask, mut suppress) = (None, None, None);
    // dst_len, src_len and tos; the action; the flags (inversion, a device
    // that is gone)
    let mut exact = body[1..4] == [0; 3] && body[7] == FR_ACT_TO_TBL && body[8..12] == [0; 4];
    for (kind, data) in attrs(&body[12..]) {
        match kind {
            FRA_PRIORITY => priority = u32_of(data).unwrap_or(0),
            FRA_TABLE => table = u32_of(data).unwrap_or(table),
            FRA_FWMARK => mark = u32_of(data),
            FRA_FWMASK => mask = u32_of(data),
            // The kernel gives -1 for "none".
            FRA_SUPPRESS_PREFIXLEN => suppress = u32_of(data).filter(|&n| n != u32::MAX),
            // podnet writes no protocol; `ip rule` writes `boot`.
            FRA_PROTOCOL => exact &= data.first() == Some(&0),
            FRA_PAD => {}
            // A device, an address, a port, a user, a goto.
            _ => exact = false,
        }
    }
    let select = match (suppress, mark, mask) {
        (Some(0), None, None) => Some(Select::SuppressDefault),
        (None, Some(mark), Some(u32::MAX)) => Some(Select::Mark(mark)),
        (None, None, None) => Some(Select::Any),
        _ => None,
    };
    let own = select.filter(|_| exact).map(|select| Rule {
        priority,
        select,
        table,
    });
    Some(Found {
        priority,
        table,
        own,
    })
}

/// The IPv4 rules of the kernel with a priority in `from..=to`.
pub fn read_found(from: u32, to: u32) -> Result<Vec<Found>> {
    let sock = Socket::open()?;
    let dump = sock.dump(RTM_GETRULE, vec![AF_INET, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
    let mut out: Vec<Found> = dump
        .iter()
        .filter_map(|body| found(body))
        .filter(|rule| (from..=to).contains(&rule.priority))
        .collect();
    out.sort();
    Ok(out)
}

/// The rules of [`read_found`] with the shape of a rule of a plan.
pub fn read_rules(from: u32, to: u32) -> Result<Vec<Rule>> {
    let found = read_found(from, to)?;
    Ok(found.into_iter().filter_map(|rule| rule.own).collect())
}

/// The next hops (ifindex, gateway, weight) of the default route of `table`;
/// `None` when the table has none.
pub fn read_default(table: u32) -> Result<Option<Vec<NextHop>>> {
    Ok(defaults()?.remove(&table))
}

pub(super) type Defaults = std::collections::BTreeMap<u32, Vec<NextHop>>;

/// The first IPv4 unicast default in each table of one dump.
pub(super) fn defaults() -> Result<Defaults> {
    let mut defaults = Defaults::new();
    let sock = Socket::open()?;
    let gateway = |d: &[u8]| <[u8; 4]>::try_from(d).ok().map(Ipv4Addr::from);
    for body in sock.dump(RTM_GETROUTE, vec![AF_INET, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])? {
        // Only unicast routes: the kill switch is an unreachable route.
        if body.len() < 12 || body[0] != AF_INET || body[1] != 0 || body[7] != RTN_UNICAST {
            continue;
        }
        let (mut t, mut oif, mut gw, mut hops) = (u32::from(body[4]), 0, None, Vec::new());
        for (kind, data) in attrs(&body[12..]) {
            match kind {
                RTA_TABLE => t = u32_of(data).unwrap_or(t),
                RTA_OIF => oif = u32_of(data).unwrap_or(0),
                RTA_GATEWAY => gw = gateway(data),
                RTA_MULTIPATH => {
                    let mut rest = data;
                    while rest.len() >= 8 {
                        let len = usize::from(u16::from_ne_bytes([rest[0], rest[1]]));
                        if len < 8 || len > rest.len() {
                            break;
                        }
                        let w = u32::from(rest[3]) + 1;
                        let i = u32_of(&rest[4..]).unwrap_or(0);
                        let g = attrs(&rest[8..len])
                            .into_iter()
                            .find(|(k, _)| *k == RTA_GATEWAY)
                            .and_then(|(_, d)| gateway(d));
                        hops.push((i, g, w));
                        rest = &rest[len.next_multiple_of(4).min(rest.len())..];
                    }
                }
                _ => {}
            }
        }
        defaults.entry(t).or_insert_with(|| {
            if hops.is_empty() {
                vec![(oif, gw, 1)]
            } else {
                hops
            }
        });
    }
    Ok(defaults)
}
