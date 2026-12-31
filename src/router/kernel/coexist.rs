//! The kernel mode beside Tailscale on one host (GitHub #1005, ask 2).
//!
//! tailscaled writes four rules in each family: `5210 fwmark 0x80000/0xff0000
//! lookup main`, `5230 ... lookup default`, `5250 ... unreachable` and `5270
//! lookup 52`. Its own packets (DERP, STUN, WireGuard) carry the mark, and
//! table 52 holds the routes to the peers of the tailnet. When the rules of
//! the kernel mode come first (the old default priority 1000), the rule
//! `lookup AGGREGATE` takes these packets: tailscaled's own traffic and each
//! reply to a peer of the tailnet leave by a WAN. Measured: `tailscale
//! netcheck` showed the address of the WAN, and a TCP service on the tailnet
//! address did not answer a peer.
//!
//! So with no `kernel.priority`, the first rule goes after Tailscale's rules
//! when Tailscale is on the host: after the last of its rules, at the next
//! thousand (5270 gives 6000). Tailscale is on the host when the kernel has
//! one of its rules (the mark and mask above, or `lookup 52`), or when the
//! socket or the program of tailscaled exists (tailscaled can start after
//! the router, and its rules come then). Else the default stays 1000.
//! `route --check` writes a warning when a given priority puts the rules of
//! the kernel mode before Tailscale's.

use std::collections::{BTreeMap, BTreeSet};
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;

use super::{
    attrs, check, del_rule_request, describe, read_found, u32_of, Found, KernelConfig, Plan, Rule,
    Socket, FRA_FWMARK, FRA_FWMASK, FRA_PRIORITY, FRA_TABLE, RTM_GETRULE,
};

/// The fwmark of the packets of tailscaled, and its mask.
pub const TAILSCALE_MARK: u32 = 0x80000;
pub const TAILSCALE_MASK: u32 = 0xff0000;
/// The table of the routes of Tailscale to its peers.
pub const TAILSCALE_TABLE: u32 = 52;
/// The first priority after Tailscale's rules when the kernel has none yet.
pub const AFTER_TAILSCALE: u32 = 6000;
/// The default first priority with no Tailscale on the host.
pub const DEFAULT_PRIORITY: u32 = 1000;
/// The paths that tell that tailscaled is on the host.
const TAILSCALED_PATHS: &[&str] = &[
    "/run/tailscale/tailscaled.sock",
    "/var/run/tailscale/tailscaled.sock",
    "/usr/sbin/tailscaled",
    "/usr/bin/tailscaled",
    "/usr/local/bin/tailscaled",
];

/// One rule of the kernel, of either family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelRule {
    pub family: u8,
    pub priority: u32,
    pub mark: Option<u32>,
    pub mask: Option<u32>,
    pub table: u32,
}

impl KernelRule {
    /// A rule of tailscaled: its mark and mask, or its table 52.
    pub fn is_tailscale(&self) -> bool {
        (self.mark == Some(TAILSCALE_MARK) && self.mask == Some(TAILSCALE_MASK))
            || self.table == TAILSCALE_TABLE
    }
}

/// What the host has of Tailscale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tailscale {
    /// The priorities of the rules of tailscaled, in both families.
    pub priorities: Vec<u32>,
    /// The socket or the program of tailscaled exists.
    pub installed: bool,
}

impl Tailscale {
    /// Tailscale of the rules `rules` and the flag `installed`.
    pub fn of(rules: &[KernelRule], installed: bool) -> Tailscale {
        let mut priorities: Vec<u32> = rules
            .iter()
            .filter(|r| r.is_tailscale())
            .map(|r| r.priority)
            .collect();
        priorities.sort_unstable();
        priorities.dedup();
        Tailscale {
            priorities,
            installed,
        }
    }

    pub fn present(&self) -> bool {
        self.installed || !self.priorities.is_empty()
    }

    /// The range of the priorities of its rules, as `5210-5270`.
    pub fn range(&self) -> Option<String> {
        match (self.priorities.first(), self.priorities.last()) {
            (Some(a), Some(b)) if a == b => Some(a.to_string()),
            (Some(a), Some(b)) => Some(format!("{a}-{b}")),
            _ => None,
        }
    }
}

/// The first priority of the plan when the file gives none: after the last
/// rule of Tailscale, at the next thousand; [`AFTER_TAILSCALE`] when
/// tailscaled is installed but has no rule yet; else [`DEFAULT_PRIORITY`].
/// `selectors` ([`selectors`]) bounds it below the rule `lookup main` (32766).
pub fn default_priority(ts: &Tailscale, selectors: usize) -> u32 {
    let top = 32766u32.saturating_sub(selectors as u32 + 3);
    let after = match ts.priorities.last() {
        Some(&last) => (last / 1000 + 1) * 1000,
        None if ts.installed => AFTER_TAILSCALE,
        None => return DEFAULT_PRIORITY,
    };
    if after <= top {
        after
    } else {
        DEFAULT_PRIORITY
    }
}

/// The rules of the plan between its first and its last: one for each WAN,
/// and the rule of `kernel.carrier_mark`.
pub fn selectors(section: &KernelConfig) -> usize {
    section.wans.len() + usize::from(section.carrier_mark.is_some())
}

/// The warning of `route --check` when the rules of the plan, from
/// `priority` on, come before a rule of Tailscale.
pub fn order_warning(priority: u32, ts: &Tailscale) -> Option<String> {
    let last = *ts.priorities.last()?;
    if priority > last {
        return None;
    }
    Some(format!(
        "the kernel rules start at {priority}, before Tailscale's rules ({}): tailscaled's own \
         packets and the replies to the peers of the tailnet leave by the aggregate route; \
         remove kernel.priority or give {} or more",
        ts.range().unwrap_or_default(),
        default_priority(ts, 1)
    ))
}

/// Each rule of the kernel, both families.
pub fn read_all_rules() -> Result<Vec<KernelRule>> {
    let sock = Socket::open()?;
    // AF_UNSPEC: the rules of each family.
    let bodies = sock.dump(RTM_GETRULE, vec![0u8; 12])?;
    Ok(bodies.iter().filter_map(|b| parse_rule(b)).collect())
}

/// One `fib_rule_hdr` and its attributes.
pub(super) fn parse_rule(body: &[u8]) -> Option<KernelRule> {
    if body.len() < 12 {
        return None;
    }
    let mut rule = KernelRule {
        family: body[0],
        priority: 0,
        mark: None,
        mask: None,
        table: u32::from(body[4]),
    };
    for (kind, data) in attrs(&body[12..]) {
        match kind {
            FRA_PRIORITY => rule.priority = u32_of(data).unwrap_or(0),
            FRA_FWMARK => rule.mark = u32_of(data),
            FRA_FWMASK => rule.mask = u32_of(data),
            FRA_TABLE => rule.table = u32_of(data).unwrap_or(rule.table),
            _ => {}
        }
    }
    Some(rule)
}

/// The sockets of [`hold`], by [`lock_name`].
static HELD: Mutex<BTreeMap<String, UnixDatagram>> = Mutex::new(BTreeMap::new());

/// The lock of the rules from the priority `first` on, with the aggregate
/// table `table`: the name of an abstract unix socket. Such a name belongs
/// to the network namespace, as the rules do, and the kernel frees it when
/// the router ends, also by SIGKILL.
pub(super) fn lock_name(first: u32, table: u32) -> String {
    format!("podnet-route-kernel-{first}-{table}")
}

pub(super) fn lock(name: &str) -> std::io::Result<UnixDatagram> {
    UnixDatagram::bind_addr(&SocketAddr::from_abstract_name(name)?)
}

/// Hold the namespace until the stop removes the kernel plan.
pub(crate) fn namespace_lock() -> Result<UnixDatagram> {
    use anyhow::Context as _;
    lock("podnet-route-kernel").context("kernel: cannot take the network namespace lock. Stop the other kernel router or use a separate network namespace")
}

/// Say that the rules of `plan` belong to a live router (T-920). `false`:
/// another process has the lock, thus another router has these rules.
pub(super) fn hold(plan: &Plan) -> bool {
    // Another start can hold the name while it removes left rules.
    for _ in 0..2 {
        if hold_now(plan) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    hold_now(plan)
}

/// [`hold`] with one try and no wait. The keeper calls it: a lock that
/// another router has now can be free later.
pub(super) fn hold_now(plan: &Plan) -> bool {
    let name = lock_name(plan.priority, plan.aggregate);
    let Ok(mut held) = HELD.lock() else {
        return true;
    };
    if held.contains_key(&name) {
        return true;
    }
    match lock(&name) {
        Ok(socket) => {
            held.insert(name, socket);
            true
        }
        Err(e) => e.kind() != std::io::ErrorKind::AddrInUse,
    }
}

/// The end of [`hold`].
pub(super) fn release(plan: &Plan) {
    if let Ok(mut held) = HELD.lock() {
        held.remove(&lock_name(plan.priority, plan.aggregate));
    }
}

/// The blocks of rules in `have` that a router with the tables and the marks
/// of `plan` wrote at another first priority (T-920). A block counts only
/// when each rule of the plan is there in its exact shape, in the order of
/// the plan, with no gap. A rule of another program at one of these
/// priorities, with the same table, ends the search of the block: a delete
/// request could take that rule.
pub(super) fn blocks(plan: &Plan, have: &[Found]) -> Vec<Vec<Rule>> {
    let wanted = plan.rules();
    let own: BTreeSet<Rule> = have.iter().filter_map(|found| found.own).collect();
    let firsts: BTreeSet<u32> = own.iter().map(|rule| rule.priority).collect();
    firsts
        .into_iter()
        .filter(|&first| first != plan.priority)
        .filter_map(|first| {
            let block: Vec<Rule> = wanted
                .iter()
                .map(|rule| Rule {
                    priority: rule.priority - plan.priority + first,
                    ..*rule
                })
                .collect();
            let whole = block.iter().all(|rule| {
                let alike = |f: &Found| f.priority == rule.priority && f.table == rule.table;
                own.contains(rule) && !have.iter().any(|f| f.own.is_none() && alike(f))
            });
            whole.then_some(block)
        })
        .collect()
}

/// What [`remove_left_rules`] did.
#[derive(Debug, Default)]
pub struct Left {
    /// The priorities of the rules that went away.
    pub removed: Vec<u32>,
    /// The first priority of the rules of each live router: they stay. The
    /// one of the plan itself: two routers now have the same rules.
    pub live: Vec<u32>,
    /// The first delete that failed.
    pub failed: Option<anyhow::Error>,
}

/// Delete the blocks that a killed router left, after [`super::apply`]
/// wrote the plan. The lock of a block tells that its router lives; a lock
/// that podnet cannot take counts as held. The aggregate rule goes first:
/// a rest of a block then takes no packet but the marked ones.
pub fn remove_left_rules(plan: &Plan) -> Result<Left> {
    let mut left = Left::default();
    if !hold(plan) {
        left.live.push(plan.priority);
    }
    let wanted = plan.rules();
    let blocks = blocks(plan, &read_found(1, 32765)?);
    let sock = Socket::open()?;
    for block in blocks {
        let first = block[0].priority;
        // Held until the deletes end: no router starts at this block now.
        let Ok(_lock) = lock(&lock_name(first, plan.aggregate)) else {
            left.live.push(first);
            continue;
        };
        for rule in block.iter().rev().filter(|rule| !wanted.contains(rule)) {
            let code = sock.ack(&del_rule_request(rule));
            match check(&describe(rule), code, &[libc::ENOENT]) {
                Ok(()) => left.removed.push(rule.priority),
                Err(e) => left.failed = left.failed.or(Some(e)),
            }
        }
    }
    left.removed.sort_unstable();
    Ok(left)
}

/// Tailscale on this host: the rules of the kernel and the paths of
/// tailscaled. An error to read the rules counts as no rule.
pub fn detect() -> Tailscale {
    let rules = read_all_rules().unwrap_or_default();
    let installed = TAILSCALED_PATHS
        .iter()
        .any(|p| std::path::Path::new(p).exists());
    Tailscale::of(&rules, installed)
}

/// The kernel section with its first priority: the priority of the file,
/// else [`default_priority`] for `ts`. The text is the line of the start
/// when Tailscale moved the default.
pub fn with_priority(section: &KernelConfig, ts: &Tailscale) -> (KernelConfig, Option<String>) {
    let mut section = section.clone();
    if section.priority.is_some() {
        return (section, None);
    }
    let first = default_priority(ts, selectors(&section));
    section.priority = Some(first);
    let rules = ts
        .range()
        .map(|r| format!(" (rules {r})"))
        .unwrap_or_default();
    let line = match ts.priorities.last() {
        _ if !ts.present() => None,
        Some(&last) if first <= last => Some(format!(
            "Tailscale is on this host{rules}: no room for the kernel rules after Tailscale's; they start at {first}"
        )),
        _ => Some(format!(
            "Tailscale is on this host{rules}: the kernel rules start at {first}, after Tailscale's"
        )),
    };
    (section, line)
}

#[cfg(test)]
#[path = "coexist_tests.rs"]
mod tests;
