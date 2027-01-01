//! What a rule opens of the default blocks of a guest (the key `rule_opens`).
//!
//! The default blocks ([`super::guest::policy`]) refuse the private nets, also
//! when a rule names one of them. With `rule_opens`, a rule of `rules` (or of
//! `user_rules` too) opens the net that it names, and nothing else:
//!
//! * The rule is `cidr:NET=WAY` or `tcp:IP:PORT=WAY`, IPv4, and NET is one of
//!   [`OPENABLE`] or inside one. A wider rule (`cidr:0.0.0.0/0=WAY`, the rules of
//!   `tailscale`), `reject`, a name and `cidr:@FILE` open nothing: the content of
//!   FILE is not of the one who wrote the rule.
//! * The rule that decides for a flow opens, with its own way. A rule that an
//!   earlier rule hides opens nothing.
//! * A rule of the user opens no address that a `reject` of `rules` matches, at
//!   the port and with the protocol of that `reject`.
//! * Each other block stays, whatever a rule says: the loopback, the
//!   link-local nets, each metadata address (one of them is in 100.64.0.0/10),
//!   the router, the nets of the guests, each address of the host of the router
//!   (also with `block_host: false`), and each IPv6 address.
//! * An opened flow takes no fallback of an optional network: the fallback can
//!   be the host itself, where the same address is another machine.
//!
//! [`effects`] gives a line for each rule that opens a net or that a block hides.
//! [`flows`] counts the open flows that a rule opened, also after the rule went.

pub mod effects;
pub mod flows;

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use podnet_core::report::say;
use podnet_netns::rules::{Net, RuleMatch, TcpHost};

use super::guest::policy::block_rule;
use super::guest::{GuestConfig, GuestNet};
use super::rules_layers::{Layers, Standing, RULES, USER_RULES};
use effects::{Effect, Effects};
use flows::Flows;

/// The nets that a rule can open. Not each default block is here: an address
/// of 0.0.0.0/8 reaches the loopback of the host.
pub const OPENABLE: [(Ipv4Addr, u8); 4] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
];

/// The most lines that one change of a file gives for the rules of one kind.
const MOST_LINES: usize = 64;

/// The value of the key `rule_opens`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuleOpens {
    /// The rules of `rules` and of `user_rules` open.
    All,
    /// The rules of the operator open.
    Rules,
    /// No rule opens.
    #[default]
    None,
}

impl RuleOpens {
    /// The value of the key of `config`. `what` names the guest in an error.
    pub fn of(what: &str, config: &GuestConfig) -> Result<RuleOpens> {
        match config.rule_opens.as_deref() {
            None => Ok(RuleOpens::default()),
            Some(word) => RuleOpens::parse(word).ok_or_else(|| {
                anyhow::anyhow!("{what}.rule_opens: {word:?}: give all, rules or none")
            }),
        }
    }

    pub fn parse(word: &str) -> Option<RuleOpens> {
        match word {
            "all" => Some(RuleOpens::All),
            "rules" => Some(RuleOpens::Rules),
            "none" => Some(RuleOpens::None),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            RuleOpens::All => "all",
            RuleOpens::Rules => "rules",
            RuleOpens::None => "none",
        }
    }

    /// True when a rule of `layer` opens its net.
    pub fn has(self, layer: &str) -> bool {
        match self {
            RuleOpens::All => layer == USER_RULES || layer == RULES,
            RuleOpens::Rules => layer == RULES,
            RuleOpens::None => false,
        }
    }
}

/// The first address of the net of `ip` and `prefix`.
fn first_of(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    let mask = u32::MAX
        .checked_shl(32 - u32::from(prefix.min(32)))
        .unwrap_or(0);
    Ipv4Addr::from(u32::from(ip) & mask)
}

/// True when the net of `ip` and `prefix` is inside `outer`.
fn inside((ip, prefix): (Ipv4Addr, u8), outer: (Ipv4Addr, u8)) -> bool {
    prefix >= outer.1 && first_of(ip, outer.1) == first_of(outer.0, outer.1)
}

/// True when a rule can open the address `ip`: a default block holds it, and
/// it is not one of the blocks that always stay.
pub fn can_open(ip: Ipv4Addr) -> bool {
    matches!(
        block_rule(IpAddr::V4(ip)).as_deref(),
        Some("fixed:private" | "fixed:cgnat")
    )
}

/// The net, or the address and the TCP port, that a rule names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    net: Ipv4Addr,
    prefix: u8,
    port: Option<u16>,
}

impl Opening {
    /// What the match `spec` of a rule can open, if anything.
    pub fn of(spec: &str) -> Option<Opening> {
        // The file is not read here, and it opens nothing.
        if spec.starts_with("cidr:@") {
            return None;
        }
        let (addr, prefix, port) = match RuleMatch::parse(spec).ok()? {
            RuleMatch::Cidr(nets) => match nets[..] {
                [net] => (net.addr, net.prefix, None),
                _ => return None,
            },
            RuleMatch::Tcp(TcpHost::Ip(ip), port) => (ip, 32, Some(port)),
            _ => return None,
        };
        let IpAddr::V4(addr) = addr else { return None };
        let opening = Opening {
            net: first_of(addr, prefix),
            prefix,
            port,
        };
        let named = OPENABLE.iter().any(|outer| inside((addr, prefix), *outer));
        (named && (prefix < 32 || can_open(addr))).then_some(opening)
    }
}

/// What the rules of one guest open, and the lines about it.
pub struct Opens {
    value: RuleOpens,
    /// False with `default_blocks: false`: there is nothing to open.
    blocks: bool,
    net: GuestNet,
    /// The nets and the ports of `allow_cidrs` of a restricted guest.
    allowed: Option<Vec<Allowed>>,
    /// The start of a line: `guest NAME`.
    what: String,
    /// The effects of the rules that the log has.
    told: Mutex<Arc<Effects>>,
    /// The effects of the rules in force at the last look.
    seen: Mutex<Option<(Standing, Arc<Effects>)>>,
    pub flows: Arc<Flows>,
}

/// An address, its prefix, and a port (`None`: each port).
type Allowed = (Ipv4Addr, u8, Option<u16>);

/// The nets of `allow_cidrs` when the guest is restricted.
fn allowed(config: &GuestConfig) -> Option<Vec<Allowed>> {
    let one = |text: &String| {
        let (net, port) = match text.split_once(':') {
            Some((net, port)) => (net, port.parse().ok()),
            None => (text.as_str(), None),
        };
        let net = Net::parse(net).ok()?;
        match net.addr {
            IpAddr::V4(ip) => Some((ip, net.prefix, port)),
            IpAddr::V6(_) => None,
        }
    };
    let lists = !config.allow_domains.is_empty() || !config.allow_cidrs.is_empty();
    let restricted = lists || config.egress.as_deref() == Some("restricted");
    restricted.then(|| config.allow_cidrs.iter().filter_map(one).collect())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Opens {
    /// The keys of `config`, which [`GuestConfig::check`] passed. `what` names
    /// the guest in an error.
    pub fn of(what: &str, config: &GuestConfig) -> Result<Arc<Opens>> {
        Ok(Arc::new(Opens {
            value: RuleOpens::of(what, config)?,
            blocks: config.default_blocks.unwrap_or(true),
            net: config
                .net
                .parse()
                .map_err(|e| anyhow::anyhow!("{what}.net: {e}"))?,
            allowed: allowed(config),
            what: format!("guest {}", config.name.as_ref().unwrap_or(&config.wire)),
            told: Mutex::default(),
            seen: Mutex::default(),
            flows: Arc::default(),
        }))
    }

    /// True when a rule of `layer` opens its net.
    pub fn has(&self, layer: &str) -> bool {
        self.blocks && self.value.has(layer)
    }

    /// True when the rules can open the address `ip`.
    pub fn can_open(&self, ip: Ipv4Addr) -> bool {
        self.blocks && self.value != RuleOpens::None && can_open(ip)
    }

    /// True when the rule `rule` of `layer`, which decides for an address,
    /// opens it.
    pub fn opens(&self, layer: &str, rule: &str) -> bool {
        self.has(layer) && Opening::of(rule).is_some()
    }

    /// The effects of the rules `now`.
    pub fn effects(&self, now: &Standing) -> Arc<Effects> {
        let mut seen = lock(&self.seen);
        if let Some((_, effects)) = seen.as_ref().filter(|(of, _)| of.same(now)) {
            return effects.clone();
        }
        let effects = Arc::new(self.look(now));
        *seen = Some((now.clone(), effects.clone()));
        effects
    }

    /// Say the news of the rules.
    pub fn tell(&self, layers: &Layers) {
        for line in self.news(layers) {
            say(&format!("route  {}: {line}", self.what));
        }
    }

    /// The lines about the rules that are in force now, when they do other things
    /// than before, and about the open flows that a rule does not open any more.
    fn news(&self, layers: &Layers) -> Vec<String> {
        let now = layers.standing();
        let effects = self.effects(&now);
        let old = std::mem::replace(&mut *lock(&self.told), effects.clone());
        let mut news = Vec::new();
        let mut few = |mut lines: Vec<String>| {
            let more = lines.len().saturating_sub(MOST_LINES);
            lines.truncate(MOST_LINES);
            news.append(&mut lines);
            if more > 0 {
                news.push(format!("{more} more lines of this change: see --status"));
            }
        };
        let had: HashSet<_> = old.list.iter().map(Effect::key).collect();
        let new = effects.list.iter().filter(|e| !had.contains(&e.key()));
        few(new.map(Effect::text).collect());
        if effects.left_out != old.left_out {
            few(effects.left_out_lines());
        }
        let open: HashSet<_> = effects.list.iter().filter_map(Effect::open_key).collect();
        let was = old.list.iter().filter(|e| e.open_key().is_some());
        let gone = was.filter(|e| e.open_key().is_none_or(|key| !open.contains(&key)));
        let line = |e: &Effect| format!("{} does not open {} now", e.layer, e.opening());
        few(gone.map(line).collect());
        let outlived = self.flows.new_outlived(|went| layers.goes_on(&now, went));
        if outlived > 0 {
            news.push(format!(
                "{outlived} open flows go on to an address that no rule opens for them now; each one ends by itself"
            ));
        }
        news
    }
}

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod tests;
