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

use anyhow::Result;

use super::{
    attrs, check, del_rule_request, describe, read_rules, u32_of, KernelConfig, Plan, Rule, Socket,
    FRA_FWMARK, FRA_FWMASK, FRA_PRIORITY, FRA_TABLE, RTM_GETRULE,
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

/// The rules of `have` that an earlier router with the tables and the marks
/// of `plan` left at another first priority (T-920): it ended with no stop
/// (SIGKILL), and Tailscale or the file then moved the first priority. A
/// block counts only when each rule of the plan is there in the order of the
/// plan, with no gap: a rule of another program is not podnet's.
pub(super) fn left_rules(plan: &Plan, have: &[Rule]) -> Vec<Rule> {
    let wanted = plan.rules();
    let mut out = Vec::new();
    for first in have {
        if first.priority == plan.priority {
            continue;
        }
        let block: Vec<Rule> = wanted
            .iter()
            .map(|rule| Rule {
                priority: rule.priority - plan.priority + first.priority,
                ..*rule
            })
            .collect();
        if block.iter().all(|rule| have.contains(rule)) {
            out.extend(block.into_iter().filter(|rule| !wanted.contains(rule)));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Delete [`left_rules`] from the kernel, after [`super::apply`] wrote the
/// plan. The priorities of what went away.
pub fn remove_left_rules(plan: &Plan) -> Result<Vec<u32>> {
    let left = left_rules(plan, &read_rules(1, 32765)?);
    let sock = Socket::open()?;
    for rule in &left {
        let code = sock.ack(&del_rule_request(rule));
        check(&describe(rule), code, &[libc::ENOENT])?;
    }
    Ok(left.iter().map(|rule| rule.priority).collect())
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
