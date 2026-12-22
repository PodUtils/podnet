//! The defaults of a group of two members or more (T-866): the policy
//! `protect` and a probe of each member, with no `health` section.

use std::collections::HashSet;
use std::sync::Arc;

use super::{Balance, Config, Member, Policy, Target, Thresholds};

/// The target of the probe with no `health` section: a name, as a proxy of
/// the host can refuse a CONNECT to an IP literal.
pub(super) const AUTO_TARGET: &str = "cloudflare.com:443";

/// The probe with no `health` section (T-866): [`Thresholds::auto`] to
/// [`AUTO_TARGET`] for each group of two destination members or more, and
/// for those groups only; none with `probe: off` or with no such group.
pub(super) fn health(
    config: &Config,
    groups: &[(String, Arc<Balance>)],
) -> (Option<(Target, Thresholds)>, Option<HashSet<String>>) {
    if config.probe.as_deref() == Some("off") {
        return (None, None);
    }
    let covered: HashSet<String> = groups
        .iter()
        .filter(|(_, g)| destinations(g.members()))
        .map(|(name, _)| name.clone())
        .collect();
    match AUTO_TARGET.parse() {
        Ok(target) if !covered.is_empty() => (Some((target, Thresholds::auto())), Some(covered)),
        _ => (None, None),
    }
}

/// Two members or more, each a destination (not a link), each once.
fn destinations(members: &[Member]) -> bool {
    let names: HashSet<&str> = members.iter().map(|m| m.name.as_str()).collect();
    members.len() >= 2
        && names.len() == members.len()
        && members
            .iter()
            .all(|m| m.way.addressing != crate::network::Addressing::Peer)
}

/// The policy of the group `name` of `members`: the one of the file, else
/// `protect` for two destination members or more (a member that misses a
/// probe gets no new flow while another member is `Up`), else the default.
pub(super) fn policy(config: &Config, name: &str, members: &[Member]) -> Policy {
    if let Some(policy) = config.policies.get(name).and_then(|p| Policy::parse(p)) {
        return policy;
    }
    if destinations(members) {
        Policy::Protect
    } else {
        Policy::default()
    }
}
