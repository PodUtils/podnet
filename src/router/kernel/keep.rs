//! Keep the plan of the kernel mode in the kernel (GitHub #1005, finding 3).
//!
//! Another program can delete the rules and the routes of the plan while the
//! router runs. `systemd-networkd` does it at each start (a boot, a restart,
//! an upgrade of systemd): it deletes each "foreign" rule and route unless
//! `ManageForeignRoutingPolicyRules=no` and `ManageForeignRoutes=no`. With
//! no rule, the packets go on to `lookup main` and leave by the default
//! route of the host, past the WANs and the kill switch, and nothing tells
//! it.
//!
//! The keeper listens to the rule and route groups of rtnetlink. When a rule
//! of the plan (its priorities) or a route of its tables goes away, it waits
//! [`SETTLE`] for the rest of the burst, reads the kernel, and writes again
//! what is missing: the rules, the default route of each table (the
//! aggregate with the WANs that the probe routes now), and the kill switch
//! (first).
//! A line names what it wrote. A check each [`VERIFY`] does the same when no
//! message came (a full socket buffer loses messages: `ENOBUFS` is a change
//! too). The writes of the plan are the same requests as [`super::apply`]:
//! `EEXIST` of a rule and `NLM_F_REPLACE` of a route make a second write a
//! no-op.

use std::collections::BTreeSet;
use std::os::fd::AsRawFd;
use std::time::Duration;

use anyhow::{bail, Result};

use super::watch::Watch;
use super::{
    check, describe, guard, messages, new_route_request, new_rule_request, read_rules, u32_of,
    NextHop, Plan, Socket, AF_INET, FRA_PRIORITY, FRA_TABLE, RTA_TABLE, RTM_DELROUTE, RTM_DELRULE,
};

/// The wait after the first message of a burst.
pub const SETTLE: Duration = Duration::from_millis(150);
/// The check of the kernel when no message comes.
pub const VERIFY: Duration = Duration::from_secs(10);

const RTMGRP_LINK: u32 = 0x1;
const RTMGRP_IPV4_ROUTE: u32 = 0x40;
const RTM_NEWLINK: u16 = 16;
pub(super) const RTM_DELLINK: u16 = 17;
const IFLA_IFNAME: u16 = 3;
const RTMGRP_IPV4_RULE: u32 = 0x80;

/// A change of the kernel that touches the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A rule of the plan's priorities went away.
    Rule(u32),
    /// A route of a table of the plan went away.
    Route(u32),
    /// A WAN device came or went (its name).
    Link(String),
    /// Messages were lost (`ENOBUFS`): read the kernel again.
    Lost,
}

/// A netlink socket on the groups of the IPv4 rules and routes.
pub struct Monitor {
    sock: Socket,
}

impl Monitor {
    pub fn open() -> Result<Monitor> {
        Monitor::open_groups(
            libc::RTMGRP_IPV4_IFADDR as u32 | RTMGRP_LINK | RTMGRP_IPV4_ROUTE | RTMGRP_IPV4_RULE,
        )
    }

    pub(super) fn open_groups(groups: u32) -> Result<Monitor> {
        let sock = Socket::open()?;
        // SAFETY: a zeroed sockaddr_nl is valid; the kernel picks the port.
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        addr.nl_groups = groups;
        // SAFETY: `addr` lives for the call.
        let rc = unsafe {
            libc::bind(
                sock.0.as_raw_fd(),
                std::ptr::from_ref(&addr).cast(),
                std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if rc != 0 {
            bail!("netlink groups: {}", std::io::Error::last_os_error());
        }
        Ok(Monitor { sock })
    }

    /// Wait for the next messages, and give the changes that touch `plan`.
    pub fn next(&self, plan: &Plan) -> Vec<Change> {
        match self.sock.recv() {
            Ok(data) => changes(plan, &data),
            Err(e) if e.raw_os_error() == Some(libc::ENOBUFS) => vec![Change::Lost],
            Err(_) => {
                // A fault of the socket: the timer check still runs.
                std::thread::sleep(Duration::from_secs(1));
                Vec::new()
            }
        }
    }
}

/// The changes of a netlink batch that touch `plan`.
pub fn changes(plan: &Plan, data: &[u8]) -> Vec<Change> {
    let first = plan.priority;
    let last = plan.last_priority();
    let tables = plan.tables();
    let mut out = Vec::new();
    for (kind, body) in messages(data) {
        if matches!(kind, libc::RTM_NEWADDR | libc::RTM_DELADDR) {
            if body.len() >= 8 && body[0] == AF_INET {
                let index = u32_of(&body[4..]);
                for wan in &plan.wans {
                    if super::failover::device(&wan.dev).is_ok_and(|i| i.is_some() && i == index) {
                        out.push(Change::Link(wan.dev.clone()));
                    }
                }
            }
            continue;
        }
        if (kind == RTM_NEWLINK || kind == RTM_DELLINK) && body.len() >= 16 {
            // struct ifinfomsg (16 bytes), then IFLA_IFNAME
            let name = super::attrs(&body[16..])
                .into_iter()
                .find(|(k, _)| *k == IFLA_IFNAME)
                .map(|(_, d)| {
                    let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
                    String::from_utf8_lossy(&d[..end]).into_owned()
                });
            if let Some(name) = name.filter(|n| plan.wans.iter().any(|w| &w.dev == n)) {
                out.push(Change::Link(name));
            }
            continue;
        }
        if body.len() < 12 || body[0] != AF_INET {
            continue;
        }
        let mut table = u32::from(body[4]);
        let mut priority = None;
        for (k, d) in super::attrs(&body[12..]) {
            match (kind, k) {
                (RTM_DELRULE, FRA_PRIORITY) => priority = u32_of(d),
                (RTM_DELRULE, FRA_TABLE) | (RTM_DELROUTE, RTA_TABLE) => {
                    table = u32_of(d).unwrap_or(table)
                }
                _ => {}
            }
        }
        match kind {
            RTM_DELRULE => {
                if let Some(p) = priority.filter(|p| (first..=last).contains(p)) {
                    out.push(Change::Rule(p));
                }
            }
            RTM_DELROUTE if tables.contains(&table) => out.push(Change::Route(table)),
            _ => {}
        }
    }
    out
}

/// Write a default route; `ENETDOWN` (a device that is not up yet) is no
/// fault: the link message of its up comes next. True when written.
fn write_route(sock: &Socket, table: u32, hops: &[NextHop]) -> Result<bool> {
    match sock.ack(&new_route_request(table, hops)) {
        Ok(0) => Ok(true),
        Ok(code) if code == libc::ENETDOWN => Ok(false),
        code => check(&format!("route default table {table}"), code, &[]).map(|()| false),
    }
}

/// Read the kernel, and write again each rule and route of `plan` that is
/// not there. `routed`: the WANs of the aggregate route now (the probe's).
/// The names of what was written; empty when the kernel had each.
#[cfg(test)]
pub fn restore(plan: &Plan, routed: &[bool]) -> Result<Vec<String>> {
    let mut done = Vec::new();
    restore_into(plan, routed, &mut done)?;
    Ok(done)
}

/// [`restore`], with the names in `done`. The kill switch comes first: it
/// needs no device, and with no route in the aggregate table the packets go
/// on to the main table. A read or a write that fails stops no other write
/// (T-919): the first error comes at the end.
fn restore_into(plan: &Plan, routed: &[bool], done: &mut Vec<String>) -> Result<()> {
    let sock = Socket::open()?;
    let mut first = Ok(());
    let mut note = |e: anyhow::Error| {
        if first.is_ok() {
            first = Err(e);
        }
    };
    if plan.guard.kill_switch {
        let there = guard::read_unreachable(plan.aggregate);
        if !matches!(there, Ok(true)) {
            // With a failed read too: a second write changes nothing.
            match (guard::apply_kill_switch(&sock, plan), there) {
                (Ok(()), Ok(_)) => done.push("kill switch".to_string()),
                (Err(e), _) | (_, Err(e)) => note(e),
            }
        }
    }
    let have = read_rules(plan.priority, plan.last_priority()).unwrap_or_else(|e| {
        note(e);
        Vec::new()
    });
    for rule in plan.rules().iter().filter(|rule| !have.contains(rule)) {
        match sock.ack(&new_rule_request(rule)) {
            Ok(0) => done.push(format!("rule {}", rule.priority)),
            code => {
                if let Err(e) = check(&describe(rule), code, &[libc::EEXIST]) {
                    note(e);
                }
            }
        }
    }
    let mut write = |table: u32, hops: &[NextHop]| match write_route(&sock, table, hops) {
        Ok(true) => done.push(format!("table {table}")),
        Ok(false) => {}
        Err(e) => note(e),
    };
    let mut unread = None;
    let defaults = super::read::defaults()?;
    for w in &plan.wans {
        let (index, gateway, weight) = match super::failover::wan_from(w, &defaults) {
            Ok(Ok(hop)) => hop,
            // A device that is absent or down now: its table waits for its
            // link message.
            Ok(Err(_)) => continue,
            Err(e) => {
                unread = unread.or(Some(e));
                continue;
            }
        };
        if defaults.get(&w.table).map(Vec::as_slice) != Some(&[(index, gateway, 1)][..]) {
            write(w.table, &[(index, gateway, weight)]);
        }
    }
    let norm = |mut hops: Vec<NextHop>| {
        if hops.len() == 1 {
            // A route of one hop reads back with the weight 1.
            hops[0].2 = 1;
        }
        hops.sort();
        hops
    };
    // After the tables of the WANs: a WAN whose table has no route now is
    // not in the aggregate route.
    let mut current = super::read::defaults()?;
    let want = super::failover::aggregate_from(plan, routed, &current);
    match want {
        Ok(want) => {
            let have = current.remove(&plan.aggregate);
            if !want.is_empty() && norm(want.clone()) != norm(have.unwrap_or_default()) {
                write(plan.aggregate, &want);
            }
        }
        Err(e) => unread = unread.or(Some(e)),
    }
    if let Some(e) = unread {
        note(e);
    }
    first
}

/// The words of the changes of a burst, for the log line.
fn reason(changes: &[Change]) -> String {
    let mut rules = BTreeSet::new();
    let mut tables = BTreeSet::new();
    let mut links = BTreeSet::new();
    let mut lost = false;
    for c in changes {
        match c {
            Change::Rule(p) => {
                rules.insert(*p);
            }
            Change::Route(t) => {
                tables.insert(*t);
            }
            Change::Link(name) => {
                links.insert(name.clone());
            }
            Change::Lost => lost = true,
        }
    }
    let list = |s: &BTreeSet<u32>| s.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
    let mut parts = Vec::new();
    if !rules.is_empty() {
        parts.push(format!("rules {} deleted", list(&rules)));
    }
    if !tables.is_empty() {
        parts.push(format!("routes of tables {} deleted", list(&tables)));
    }
    if !links.is_empty() {
        let names: Vec<&str> = links.iter().map(String::as_str).collect();
        parts.push(format!("the WAN device {} changed", names.join(" ")));
    }
    if lost {
        parts.push("netlink messages lost".to_string());
    }
    parts.join(", ")
}

/// Write again what is missing, and print one line when something was. An
/// error gets a line when it is not `said` already: a WAN that lost its
/// address gives the same one at each check.
fn repair(plan: &Plan, routed: &[bool], why: &str, said: &mut String) {
    super::coexist::hold_now(plan);
    let mut done = Vec::new();
    let result = restore_into(plan, routed, &mut done);
    if !done.is_empty() {
        println!(
            "podnet: route  kernel  {why}: wrote again {}",
            done.join(", ")
        );
    }
    let line = format!("podnet: route  kernel  {why}: cannot write the whole plan again");
    say(&line, result, said);
}

/// Print `line` and the error of `result`, unless it is the one of `said`.
fn say(line: &str, result: Result<()>, said: &mut String) {
    let now = result.err().map(|e| format!("{e:#}")).unwrap_or_default();
    if !now.is_empty() && now != *said {
        eprintln!("{line}: {now}");
    }
    *said = now;
}

/// Keep `plan` in the kernel, and run the probe `watch` of the WANs when
/// the file has a `health` section. [`super::apply`] wrote the plan before.
/// It ends only when the messages of the kernel cannot start: a write that
/// fails gets one line, and the next round or check writes it again (T-919).
/// An end would take the rules and the kill switch away.
pub async fn run(plan: Plan, mut watch: Option<Watch>) -> Result<()> {
    let monitor = Monitor::open()?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<Change>>();
    let seen = plan.clone();
    std::thread::Builder::new()
        .name("podnet-kernel-keep".into())
        .spawn(move || loop {
            let changes = monitor.next(&seen);
            if !changes.is_empty() && tx.send(changes).is_err() {
                return;
            }
        })?;
    let mut verify = tokio::time::interval(VERIFY);
    verify.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut probe = watch.as_ref().map(|w| {
        let mut i = tokio::time::interval(w.interval());
        i.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        i
    });
    let (mut said, mut said_probe) = (String::new(), String::new());
    loop {
        let routed = watch
            .as_ref()
            .map(|w| w.routed_flags().to_vec())
            .unwrap_or_default();
        let round = async {
            let (Some(timer), Some(w)) = (probe.as_mut(), watch.as_mut()) else {
                return std::future::pending().await;
            };
            timer.tick().await;
            w.round_and_print(tokio::time::Instant::now()).await
        };
        tokio::pin!(round);
        loop {
            tokio::select! {
                result = &mut round => {
                    say("podnet: route  kernel  probe: the aggregate route stays as it is", result, &mut said_probe);
                    break;
                }
                Some(mut changes) = rx.recv() => {
                    tokio::time::sleep(SETTLE).await;
                    while let Ok(more) = rx.try_recv() {
                        changes.extend(more);
                    }
                    repair(&plan, &routed, &reason(&changes), &mut said);
                }
                _ = verify.tick() => repair(&plan, &routed, "check", &mut said),
            }
        }
    }
}

#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;
