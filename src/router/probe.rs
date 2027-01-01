//! The probe of the router (T-097): each interval, one probe of each member
//! of each group, the egress check, and the renewal of a member that asks
//! for it.

use std::time::Duration;

use futures::StreamExt as _;
use tokio::time::Instant;

use super::{optional, Router};
use crate::network::{probe, probe_egress, ProbeResult};

/// The most probes of the router at the same time.
pub const PROBES_AT_ONCE: usize = 8;

/// The longest limit of the auto probe of a WARP member or a chain. Its probe is
/// a connect and an exit trace inside a session: some round trips, each of
/// 100 ms to 500 ms over a relay.
const AUTO_LONG: Duration = Duration::from_secs(5);

/// The limit of one auto probe of a member of the kind `kind`, whose fastest
/// probe of late took `floor`. A member that hangs holds up the round, so the
/// limit follows that time once it is known.
pub(super) fn auto_limit(kind: &str, floor: Option<Duration>, common: Duration) -> Duration {
    match kind {
        "warp" | "chain" => floor.map_or(AUTO_LONG, |t| (t * 4).clamp(common, AUTO_LONG)),
        _ => common,
    }
}

impl Router {
    /// Probe each member of each group, each interval, until the end.
    pub async fn probe_forever(&self) {
        if self.health.is_none() {
            return std::future::pending().await;
        }
        loop {
            self.probe_round().await;
            self.control.pause().await;
        }
    }

    /// One round: probe each member of each group that the probe covers
    /// (each group with a `health` section; the groups of the auto probe
    /// with none). The checks of all groups share at most
    /// `PROBES_AT_ONCE` at the same time, and one check (the connect and
    /// the egress check) has one limit, `timeout`; the auto probe takes it by
    /// the kind of the member (`auto_limit`). The control of a group
    /// passes when one member or more reached the target: a failure of each
    /// member is an outage of the host. A member with an egress check
    /// (`health.egress`) also asks the echo endpoint for its address. The
    /// renewals come after each group took its results.
    pub async fn probe_round(&self) {
        let Some((target, thresholds)) = self.health.clone() else {
            return;
        };
        let covered = |name: &String| self.probed.as_ref().is_none_or(|set| set.contains(name));
        let jobs: Vec<(usize, usize)> = (self.groups.iter().enumerate())
            .filter(|(_, (name, _))| covered(name))
            .flat_map(|(g, (_, group))| (0..group.members().len()).map(move |m| (g, m)))
            // A member that refuses each flow (an optional network that is
            // not up, with the fallback `reject`) keeps its last health.
            .filter(|(g, m)| self.groups[*g].1.members()[*m].is_open())
            // A probe opens no network that waits for a flow.
            .filter(|(g, m)| {
                let optional = self.control.optional(&self.groups[*g].1.members()[*m].name);
                optional.is_none_or(|optional| optional.state() != optional::State::Idle)
            })
            .collect();
        let specs = self.control.specs();
        let kind = |name: &str| {
            let spec = specs.iter().find(|(n, _)| n == name);
            spec.map_or("", |(_, spec)| crate::networks::kind_word(spec))
        };
        let checks = jobs.into_iter().map(|(g, m)| {
            let member = &self.groups[g].1.members()[m];
            let limit = match self.probed {
                Some(_) => auto_limit(kind(&member.name), member.rtt_floor(), thresholds.timeout),
                None => thresholds.timeout,
            };
            let target = target.clone();
            let egress = self.egress.get(&member.name).cloned();
            let check = self
                .control
                .network_of(&member.name)
                .and_then(|n| n.egress_check());
            async move {
                let start = Instant::now();
                let mut result = probe(&member.way, &target, limit).await;
                if matches!(result, ProbeResult::Ok(_)) && (egress.is_some() || check.is_some()) {
                    // The check of the operator goes first; else the check
                    // of the network itself (a WARP member: its exit trace),
                    // in the time that the connect left.
                    let left = limit.saturating_sub(start.elapsed());
                    result = if left.is_zero() {
                        ProbeResult::ConnectFailed { clean: false }
                    } else if let Some((echo, expect)) = egress {
                        probe_egress(&member.way, &echo, expect, left).await
                    } else if let Some(check) = check {
                        check(member.way.clone(), left).await
                    } else {
                        result
                    };
                }
                ((g, m), result)
            }
        });
        let results: Vec<((usize, usize), ProbeResult)> = futures::stream::iter(checks)
            .buffer_unordered(PROBES_AT_ONCE)
            .collect()
            .await;
        let now = Instant::now();
        let mut renew = Vec::new();
        for (g, (_, group)) in self.groups.iter().enumerate() {
            let mut mine: Vec<(usize, ProbeResult)> = results
                .iter()
                .filter(|((rg, _), _)| *rg == g)
                .map(|((_, m), r)| (*m, *r))
                .collect();
            if mine.is_empty() {
                continue;
            }
            mine.sort_by_key(|(m, _)| *m);
            let control = mine.iter().any(|(_, r)| matches!(r, ProbeResult::Ok(_)));
            for (m, result) in mine {
                if group
                    .observe(m, result, control, now, &thresholds)
                    .is_some_and(|step| step.renew)
                {
                    renew.push(group.members()[m].name.clone());
                }
            }
            group.end_round();
        }
        self.board.turn();
        for name in renew {
            self.renew_member(&name).await;
        }
    }

    /// A member whose probe asked for a renew (`Down` after K clean misses
    /// with a passed control, `WrongEgress`, or `AuthExpired`) gets a new
    /// link when its network renews (a WARP member, T-097 items 3 and 10):
    /// the same identity file, make before break, and a gap between two
    /// renewals. A control that failed gives no `Down`, so an outage of the
    /// host renews nothing (item 7).
    async fn renew_member(&self, name: &str) {
        if !self
            .control
            .network_of(name)
            .is_some_and(|network| network.renews())
        {
            return;
        }
        if let Err(answer) = self.control.renew_for_health(name).await {
            eprintln!("podnet: route  renew {name} failed: {}", answer.text);
        }
    }
}
