//! The layers of the rules of a door or a guest, and the choice of a way.
//! The first layer that has a rule for a target decides, in this order:
//!
//! 1. `user_rules`: the rules file of the user ([`super::user_rules`]);
//! 2. `rules`: the rules file of the operator;
//! 3. `tailscale`: the rules for a stock Tailscale in the guest;
//! 4. `via`: the way of each other target.
//!
//! A rule can also open its net of the default blocks of a guest
//! ([`super::opens`]).
//!
//! The lint of shadowed rules reads one file. A rule of a user that is before
//! a rule of a later layer is intended.
//!
//! The rules of `tailscale: NETWORK`, with `dns: fake`:
//!
//! ```text
//! domain:tailscale.com=NETWORK
//! domain:.tailscale.com=NETWORK
//! cidr:198.18.0.0/15=VIA
//! cidr:0.0.0.0/0=NETWORK
//! ```
//!
//! tailscaled calls the DERP servers and its peers by address. The fake-IP
//! DNS gives each name an address of 198.18.0.0/15, so a name keeps its way,
//! and only a real address goes over NETWORK.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use podnet_vnet::dialer::PodRule;
use podnet_vnet::routes::{OnChange, RulesFile};
use serde_json::{json, Value};
use tokio::time::Instant;

use super::guest::policy::embedded_v4;
use super::opens::effects::Effects;
use super::opens::flows::{Held, Went};
use super::opens::Opens;
use super::user_rules::{InForce, Keep, UserRules};
use super::Router;
use crate::network::{
    Balance, BoxFuture, Choice, Class, Connected, Datagrams, Dial, Failure, Rule, Rules, Selection,
    Stage, Target, Way,
};

/// The names of the layers.
pub const USER_RULES: &str = "user_rules";
pub const RULES: &str = "rules";
pub const TAILSCALE: &str = "tailscale";
pub const VIA: &str = "via";
/// The policy of a guest, before all layers (`--check --to`).
pub const POLICY: &str = "policy";

/// The keys of a door or a guest that make its layers.
pub struct Keys<'a> {
    pub user_rules: Option<&'a Path>,
    pub rules: Option<&'a Path>,
    pub allow_shadowed: bool,
    pub tailscale: Option<&'a str>,
    pub via: &'a str,
    /// For a guest: what its rules open of the default blocks.
    pub opens: Option<Arc<Opens>>,
    /// The layers of before a change: a rules file that did not change keeps its
    /// state.
    pub old: Option<&'a Layers>,
}

/// The rules of `tailscale: NETWORK`.
struct Tailscale {
    network: String,
    rules: Rules,
}

impl Tailscale {
    fn new(network: &str, way: &Way, via: &Way) -> Result<Tailscale> {
        let rules = [
            ("domain:tailscale.com", way),
            ("domain:.tailscale.com", way),
            ("cidr:198.18.0.0/15", via),
            ("cidr:0.0.0.0/0", way),
        ]
        .into_iter()
        .map(|(spec, way)| {
            Ok(Rule {
                matcher: Arc::new(PodRule::parse(spec)?),
                way: Some(way.clone()),
            })
        })
        .collect::<Result<Vec<_>>>()?;
        Ok(Tailscale {
            network: network.to_string(),
            rules: Rules::new(rules, None)?,
        })
    }
}

/// The layers of one door or guest.
pub struct Layers {
    user: Option<Arc<UserRules>>,
    /// The rules file of the operator.
    rules: Option<Arc<RulesFile>>,
    allow_shadowed: bool,
    tailscale: Option<Tailscale>,
    via: String,
    default: Way,
    /// `None`: a door, which has no blocks.
    opens: Option<Arc<Opens>>,
}

/// The rules in force of the two files at one time.
#[derive(Clone, Default)]
pub struct Standing {
    pub user: Option<Arc<Rules>>,
    pub rules: Option<Arc<Rules>>,
}

impl Standing {
    /// True when both have the same rules.
    pub fn same(&self, other: &Standing) -> bool {
        let same = |a: &Option<Arc<Rules>>, b: &Option<Arc<Rules>>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same(&self.user, &other.user) && same(&self.rules, &other.rules)
    }

    /// True when a rule of the user decided for a target that a `reject` of the
    /// operator matches: it opens nothing.
    fn barred(&self, pick: &Pick, target: &Target, datagram: bool) -> bool {
        let rules = self.rules.as_ref();
        pick.layer == USER_RULES && rules.is_some_and(|rules| rules.rejects(target, datagram))
    }
}

/// The layer that decided, its rule, and the way (`None`: refused).
pub struct Pick {
    pub layer: &'static str,
    pub rule: Option<String>,
    pub way: Option<Way>,
}

impl Layers {
    /// The layers of `keys` over the `ways`. `what` names the door or the
    /// guest in an error.
    pub(super) fn build(
        what: &str,
        keys: &Keys,
        ways: &HashMap<String, Way>,
        keep: &Keep,
    ) -> Result<Layers> {
        let way = |key: &str, name: &str| {
            ways.get(name).cloned().with_context(|| {
                format!("{what}.{key}: {name:?} is not a network or a group of the router")
            })
        };
        let default = way(VIA, keys.via)?;
        let tailscale = match keys.tailscale {
            Some(name) => Some(
                Tailscale::new(name, &way(TAILSCALE, name)?, &default)
                    .with_context(|| format!("{what}.tailscale"))?,
            ),
            None => None,
        };
        let old = keys
            .old
            .filter(|old| old.allow_shadowed == keys.allow_shadowed);
        let old_rules = old.and_then(|old| old.rules.clone());
        let old_user = old.and_then(|old| old.user.clone());
        let rules = match keys.rules {
            Some(path) if old_rules.as_ref().is_some_and(|r| r.path() == path) => old_rules,
            Some(path) => Some(Arc::new(
                RulesFile::open_with(
                    path,
                    ways.clone(),
                    Some(default.clone()),
                    keys.allow_shadowed,
                )
                .with_context(|| format!("{what}.rules"))?,
            )),
            None => None,
        };
        let user = keys.user_rules.map(|path| match old_user {
            Some(old) if old.path() == path => old,
            _ => Arc::new(UserRules::open(
                path,
                ways.clone(),
                keys.allow_shadowed,
                keep,
            )),
        });
        Ok(Layers {
            user,
            rules,
            allow_shadowed: keys.allow_shadowed,
            tailscale,
            via: keys.via.to_string(),
            default,
            opens: keys.opens.clone(),
        })
    }

    /// Only the way `default`, with the name `via`.
    pub fn via(via: &str, default: Way) -> Layers {
        Layers {
            user: None,
            rules: None,
            allow_shadowed: false,
            tailscale: None,
            via: via.to_string(),
            default,
            opens: None,
        }
    }

    /// What the rules of the guest open, and its opened flows.
    pub(super) fn opens(&self) -> Option<&Arc<Opens>> {
        self.opens.as_ref()
    }

    /// Say what the rules open now, and at each change of a file.
    pub(super) fn watch(self: &Arc<Self>) {
        let Some(opens) = &self.opens else { return };
        let tell = || -> OnChange {
            let layers = Arc::downgrade(self);
            Box::new(move || {
                if let Some(layers) = layers.upgrade() {
                    if let Some(opens) = &layers.opens {
                        opens.tell(&layers);
                    }
                }
            })
        };
        if let Some(user) = &self.user {
            user.on_change(tell());
        }
        if let Some(rules) = &self.rules {
            rules.on_change(tell());
        }
        opens.tell(self);
    }

    /// The rules in force, with no look at the files.
    pub(super) fn standing(&self) -> Standing {
        Standing {
            user: self.user.as_ref().map(|file| file.standing()),
            rules: self.rules.as_ref().map(|file| file.standing()),
        }
    }

    /// The rules for a new flow.
    fn current(&self) -> Standing {
        Standing {
            user: self.user.as_ref().map(|file| file.rules()),
            rules: self.rules.as_ref().map(|file| file.rules()),
        }
    }

    /// The way of the rule that opens `ip`:`port` for a flow, when the rule
    /// that decides for this address is an opening one ([`super::opens`]).
    pub fn opening(&self, ip: Ipv4Addr, port: u16, datagram: bool) -> Option<Way> {
        let can = self.opens.as_ref().is_some_and(|opens| opens.can_open(ip));
        can.then(|| self.opening_in(&self.current(), ip, port, datagram))?
    }

    fn opening_in(&self, now: &Standing, ip: Ipv4Addr, port: u16, datagram: bool) -> Option<Way> {
        let opens = self.opens.as_ref()?;
        let target = Target::Addr((ip, port).into());
        let pick = self.pick_in(now, &target, datagram);
        let opening = opens.can_open(ip)
            && opens.opens(pick.layer, pick.rule.as_deref()?)
            && !now.barred(&pick, &target, datagram);
        pick.way.filter(|_| opening)
    }

    /// The way for a flow to `target`, and whether a rule of a layer that opens
    /// has the name: then its address can be one that a rule opens.
    pub(super) fn choose(&self, target: &Target, datagram: bool) -> Result<(Way, bool), Failure> {
        let now = self.current();
        let pick = self.pick_in(&now, target, datagram);
        let named = self.names(&now, &pick, target, datagram);
        Ok((self.way_of(pick, target)?, named))
    }

    fn names(&self, now: &Standing, pick: &Pick, target: &Target, datagram: bool) -> bool {
        let opens = self.opens.as_ref();
        let of_name = |rule: &str| rule.starts_with("domain:") || rule.starts_with("tcp:");
        matches!(target, Target::Name { .. })
            && opens.is_some_and(|opens| opens.has(pick.layer))
            && pick.rule.as_deref().is_some_and(of_name)
            && !now.barred(pick, target, datagram)
    }

    /// True when the rules `now` still open the addresses of the flow `went`,
    /// over its way.
    pub(super) fn goes_on(&self, now: &Standing, went: &Went) -> bool {
        let same = |way: Option<Way>| way.is_some_and(|w| Arc::ptr_eq(&w.dial, &went.way.dial));
        let named = |name: &Target| {
            let pick = self.pick_in(now, name, went.datagram);
            self.names(now, &pick, name, went.datagram) && same(pick.way)
        };
        went.name.as_ref().is_none_or(named)
            && (went.ips.iter()).all(|ip| same(self.opening_in(now, *ip, went.port, went.datagram)))
    }

    /// Put the flow of `went` in the list of the flows that a rule opened, until
    /// the drop of its place.
    pub(super) fn hold(&self, went: Went) -> Option<Held> {
        self.opens.as_ref().map(|opens| opens.flows.hold(went))
    }

    /// The open flows that a rule opened, and how many of them no rule opens
    /// now. `None` for a door.
    pub fn opened_flows(&self) -> Option<(usize, usize)> {
        let now = self.standing();
        let flows = &self.opens.as_ref()?.flows;
        Some(flows.count(&now, |went| self.goes_on(&now, went)))
    }

    /// The rules in force that name a net of the blocks of the guest.
    pub fn effects(&self) -> Option<Arc<Effects>> {
        let opens = self.opens.as_ref()?;
        Some(opens.effects(&self.standing()))
    }

    /// Take the ways that the router has now ([`UserRules::set_ways`]).
    pub(super) fn set_ways(&self, ways: &HashMap<String, Way>) {
        if let Some(user) = &self.user {
            user.set_ways(ways);
        }
    }

    /// [`RulesFile::set_ways`]. A reload calls it when nothing of it can fail any more.
    pub(super) fn set_rule_ways(&self, ways: &HashMap<String, Way>) {
        if let Some(rules) = &self.rules {
            rules.set_ways(ways);
        }
    }

    /// The way of the key `via`.
    pub fn via_name(&self) -> &str {
        &self.via
    }

    /// The way of the key `tailscale`.
    pub fn tailscale(&self) -> Option<&str> {
        self.tailscale.as_ref().map(|t| t.network.as_str())
    }

    /// The rules file of the operator.
    pub fn rules(&self) -> Option<&Arc<RulesFile>> {
        self.rules.as_ref()
    }

    /// The dial over the layers. With no rules, it is the way of `via`.
    pub fn dial(self: &Arc<Self>) -> Arc<dyn Dial> {
        match self.layered() || self.rules.is_some() {
            true => self.clone(),
            false => self.default.dial.clone(),
        }
    }

    fn layered(&self) -> bool {
        self.user.is_some() || self.tailscale.is_some()
    }

    /// The layer that decides for `target`: a TCP flow, or the datagrams of
    /// a flow (no rule of a port matches them).
    pub fn pick(&self, target: &Target, datagram: bool) -> Pick {
        self.pick_in(&self.current(), target, datagram)
    }

    /// The rule that refuses the address `at` of the name `name`, after its lookup.
    /// The first rule that matches decides, with the name and its address known: a
    /// rule that matches the name before a `reject` of the address lets it go. The way
    /// of the flow is the one of its name.
    pub(super) fn refuses_found(
        &self,
        name: &Target,
        at: std::net::SocketAddr,
        datagram: bool,
    ) -> Option<String> {
        let now = self.current();
        let inner = embedded_v4(at.ip()).into_iter().map(std::net::IpAddr::V4);
        inner.chain([at.ip()]).find_map(|ip| {
            let target = Target::Addr((ip, at.port()).into());
            let layers = [now.user.as_deref(), now.rules.as_deref()];
            let mut first = layers.into_iter().flatten();
            let rule = first.find_map(|rules| rules.of_found(name, &target, datagram))?;
            rule.way.is_none().then(|| rule.matcher.label())
        })
    }

    /// True when a rule refuses addresses ([`Layers::refuses_found`]).
    pub(super) fn refuses_addresses(&self) -> bool {
        let now = self.current();
        let layers = [now.user.as_deref(), now.rules.as_deref()];
        let mut layers = layers.into_iter().flatten();
        layers.any(|rules| rules.refuses_addresses())
    }

    /// The name of each way that the layers can choose.
    pub(super) fn ways_named(&self) -> Vec<String> {
        let now = self.current();
        let files = [now.user.as_deref(), now.rules.as_deref()];
        let rules = files.into_iter().flatten().flat_map(|file| file.rules());
        let ways = rules.filter(|rule| rule.way.is_some());
        let ways = ways.filter_map(|rule| Some(rule.matcher.place()?.way));
        let tailscale = self.tailscale.as_ref().map(|t| t.network.clone());
        ways.chain(tailscale).chain([self.via.clone()]).collect()
    }

    /// The way of `via`.
    pub(super) fn via_way(&self) -> &Way {
        &self.default
    }

    /// True when no rule refuses a datagram to `target`.
    pub(super) fn lets(&self, target: &Target) -> bool {
        self.pick(target, true).way.is_some()
    }

    fn pick_in(&self, now: &Standing, target: &Target, datagram: bool) -> Pick {
        // An IPv6 address that carries an IPv4 address gets its refusal too.
        if let Target::Addr(std::net::SocketAddr::V6(at)) = target {
            for ip in embedded_v4((*at.ip()).into()) {
                let inner = Target::Addr((ip, at.port()).into());
                let pick = self.pick_as_is(now, &inner, datagram);
                if pick.way.is_none() {
                    return pick;
                }
            }
        }
        self.pick_as_is(now, target, datagram)
    }

    fn pick_as_is(&self, now: &Standing, target: &Target, datagram: bool) -> Pick {
        let layers = [
            (USER_RULES, now.user.as_deref()),
            (RULES, now.rules.as_deref()),
            (TAILSCALE, self.tailscale.as_ref().map(|t| &t.rules)),
        ];
        for (layer, rules) in layers {
            let choice = match (rules, datagram) {
                (None, _) => continue,
                (Some(rules), false) => rules.choose(target),
                (Some(rules), true) => rules.choose_datagram(target),
            };
            // No rule: the default of the layer. The next layer decides.
            match choice {
                Choice::Way { way, rule } if rule.is_some() => {
                    return Pick {
                        layer,
                        rule,
                        way: Some(way.clone()),
                    }
                }
                Choice::Refuse { rule } if rule.is_some() => {
                    return Pick {
                        layer,
                        rule,
                        way: None,
                    }
                }
                _ => {}
            }
        }
        Pick {
            layer: VIA,
            rule: None,
            way: Some(self.default.clone()),
        }
    }

    pub(super) fn same_name_way(&self, target: &Target, dial: &Arc<dyn Dial>) -> bool {
        let user = self.user.as_ref().map(|user| user.rules());
        let rules = self.rules.as_ref().map(|r| r.rules());
        let decision = [
            user.as_deref(),
            rules.as_deref(),
            self.tailscale.as_ref().map(|t| &t.rules),
        ]
        .into_iter()
        .flatten()
        .find_map(|r| r.same_name_way(target, dial));
        decision.unwrap_or_else(|| Arc::ptr_eq(&self.default.dial, dial))
    }

    pub(super) fn way_for(&self, target: &Target, datagram: bool) -> Result<Way, Failure> {
        self.way_of(self.pick(target, datagram), target)
    }

    fn way_of(&self, pick: Pick, target: &Target) -> Result<Way, Failure> {
        let rule = pick.rule.unwrap_or_default();
        match pick.way {
            Some(way) => {
                tracing::debug!(%target, layer = pick.layer, rule, way = %way.label(), "a layer chose a way");
                Ok(way)
            }
            None => Err(Failure::new(
                Stage::Connect,
                Class::Policy,
                format!("the rule {rule} of {} refuses {target}", pick.layer),
            )),
        }
    }

    /// The user rules in force, if the door or the guest has the key.
    pub fn user(&self) -> Option<(&Path, InForce)> {
        self.user.as_ref().map(|u| (u.path(), u.in_force()))
    }

    /// True when a layer sends flows to the way `name`. A rules file that
    /// is not in force yet counts too.
    pub fn uses(&self, name: &str) -> bool {
        let in_file = |path: &Path| {
            std::fs::read_to_string(path).is_ok_and(|text| {
                text.lines()
                    .map(|l| l.split('#').next().unwrap_or(""))
                    .filter_map(|l| l.rsplit_once('='))
                    .any(|(_, way)| way.trim() == name)
            })
        };
        self.via == name
            || self.tailscale.as_ref().is_some_and(|t| t.network == name)
            || self.rules.as_ref().is_some_and(|r| in_file(r.path()))
            || self
                .user
                .as_ref()
                .is_some_and(|u| u.in_force().ways.iter().any(|way| way == name))
    }

    /// The layers for the status document, in their order.
    pub fn json(&self) -> Value {
        let mut list = Vec::new();
        if let Some((path, user)) = self.user() {
            list.push(json!({
                "layer": USER_RULES,
                "path": path.display().to_string(),
                "state": user.source.word(),
                "rules": user.count,
                "error": user.fault.as_ref().map(|f| f.reason.clone()),
                "line": user.fault.as_ref().and_then(|f| f.line),
            }));
        }
        if let Some(rules) = &self.rules {
            list.push(json!({
                "layer": RULES,
                "path": rules.path().display().to_string(),
                "error": rules.fault(),
            }));
        }
        if let Some(tailscale) = &self.tailscale {
            list.push(json!({"layer": TAILSCALE, "network": tailscale.network}));
        }
        list.push(json!({"layer": VIA, "network": self.via}));
        if let Some(effects) = self.effects() {
            list.iter_mut().for_each(|layer| effects.merge(layer));
        }
        list.into()
    }

    /// True when no copy of the user rules waits for the disk.
    pub(super) fn saved(&self) -> bool {
        self.user.as_ref().is_none_or(|user| user.saved())
    }
}

/// The lines of the text status for the layers of a door or a guest of the
/// status document: none when the rules file and `via` are the only layers.
pub fn status_lines(layers: &Value) -> Vec<String> {
    let layers = layers.as_array().map(Vec::as_slice).unwrap_or_default();
    let new = |layer: &Value| layer["layer"] == USER_RULES || layer["layer"] == TAILSCALE;
    if !layers.iter().any(new) {
        return Vec::new();
    }
    let word = |value: &Value| value.as_str().unwrap_or("?").to_string();
    layers
        .iter()
        .map(|layer| {
            let mut line = word(&layer["layer"]);
            for key in ["path", "network"] {
                if layer[key].is_string() {
                    line += &format!("  {}", word(&layer[key]));
                }
            }
            if layer["state"].is_string() {
                line += &format!("  {}  rules {}", word(&layer["state"]), layer["rules"]);
            }
            if layer["error"].is_string() {
                line += &format!("  error: {}", word(&layer["error"]).replace('\n', " "));
            }
            line
        })
        .collect()
}

impl Dial for Layers {
    fn label(&self) -> String {
        if let Some(rules) = self.rules.as_ref().filter(|_| !self.layered()) {
            return rules.label();
        }
        let mut parts = Vec::new();
        if let Some(user) = &self.user {
            parts.push(format!("user rules of {}", user.path().display()));
        }
        if let Some(rules) = &self.rules {
            parts.push(rules.label());
        }
        if let Some(tailscale) = &self.tailscale {
            parts.push(format!("tailscale over {}", tailscale.network));
        }
        parts.push(self.default.label());
        parts.join(", ")
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let way = self.way_for(target, false)?;
            way.dial.dial(target, deadline).await
        })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let way = self.way_for(target, false)?;
            way.dial.dial_http(target, deadline).await
        })
    }

    /// True: a rule of a name matches only a name.
    fn names_inside(&self) -> bool {
        true
    }

    /// The answer of `via`: a socket with no target takes it.
    fn carries_udp(&self) -> bool {
        self.default.dial.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.default.dial.datagrams()
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure>> {
        Box::pin(async move {
            let way = self.way_for(target, true)?;
            way.dial.datagrams_to(target).await
        })
    }
}

/// The choice of a door for one target (T-177): the layer, the rule, the way
/// and the member of a group. The router dials with the same choice.
#[derive(Debug, PartialEq, Eq)]
pub struct Decision {
    /// The layer that decided ([`Pick`]).
    pub layer: &'static str,
    /// The label of the rule that matched; `None` for the default (`via`).
    pub rule: Option<String>,
    /// The network or the group; `None` when the rules refuse the target.
    pub way: Option<String>,
    /// The member that the pick of the group gives, and its health; `None`
    /// for a network, or when no member of the group takes flows.
    pub member: Option<(String, String)>,
}

impl Decision {
    /// True when a flow to the target can go: a network, or a member that
    /// takes flows.
    pub fn passes(&self, groups: &[(String, Arc<Balance>)]) -> bool {
        match &self.way {
            None => false,
            Some(way) => !groups.iter().any(|(g, _)| g == way) || self.member.is_some(),
        }
    }
}

impl Router {
    /// The choice of door `index` for `target`, with the rules of now and the
    /// pick of the group (T-177). A pick counts as a flow of the member.
    pub fn decide(&self, index: usize, target: &Target) -> Decision {
        self.decide_with(&self.doors[index].layers, target)
    }

    /// The choice of guest wire `index` for `target` (T-248): its policy
    /// first, then the same function as a door.
    pub fn decide_guest(&self, index: usize, target: &Target) -> Decision {
        self.decide_guest_flow(index, target, false)
    }

    fn decide_guest_flow(&self, index: usize, target: &Target, datagram: bool) -> Decision {
        match self.guest_choice(index, target, datagram) {
            Ok(pick) => self.decision(&self.guests[index].layers(), pick),
            Err(decision) => decision,
        }
    }

    /// The layer that decides for a flow of guest wire `index`, or, as the
    /// error, the decision of its policy. No group picks a member.
    fn guest_choice(
        &self,
        index: usize,
        target: &Target,
        datagram: bool,
    ) -> Result<Pick, Decision> {
        let by_policy = |rule: String, way: Option<String>| Decision {
            layer: POLICY,
            rule: Some(rule),
            way,
            member: None,
        };
        // A guest that went has no policy: its layers alone say the way.
        let policy = self.live.guests.policy_of(&self.guests[index]);
        let layers = self.guests[index].layers();
        match policy.map_or(Ok(None), |p| p.verdict(target, &layers, datagram)) {
            Ok(None) => Ok(layers.pick(target, datagram)),
            Ok(Some(hole)) => Err(by_policy(
                "host_gateway".into(),
                Some(format!("unix:{}", hole.display())),
            )),
            Err(rule) => Err(by_policy(rule, None)),
        }
    }

    /// The choice of guest wire `index` for the datagrams to `target`, when
    /// it is not the choice for TCP: a rule of a port matches TCP only.
    pub fn udp_differs(&self, index: usize, target: &Target) -> Option<Decision> {
        // A pick of a group counts as a flow: only a row that shows takes one.
        let [tcp, udp] = [false, true].map(|d| self.guest_choice(index, target, d));
        let same = match (&tcp, &udp) {
            (Ok(tcp), Ok(udp)) => (tcp.layer, &tcp.rule) == (udp.layer, &udp.rule),
            (Err(tcp), Err(udp)) => tcp == udp,
            _ => false,
        };
        let shown = |pick| self.decision(&self.guests[index].layers(), pick);
        (!same).then(|| udp.map_or_else(|decision| decision, shown))
    }

    fn decide_with(&self, layers: &Layers, target: &Target) -> Decision {
        self.decision(layers, layers.pick(target, false))
    }

    fn decision(&self, layers: &Layers, pick: Pick) -> Decision {
        let way = pick.way.as_ref().map(|way| match pick.layer {
            VIA => layers.via.clone(),
            _ => self.name_of(way),
        });
        let member = way.as_ref().and_then(|way| {
            let (_, group) = self.groups.iter().find(|(g, _)| g == way)?;
            match group.pick() {
                Selection::One(m) => Some((m.name.clone(), m.health().name().to_string())),
                Selection::None => None,
            }
        });
        Decision {
            layer: pick.layer,
            rule: pick.rule,
            way,
            member,
        }
    }

    /// The name of `way` in the file: the way with the same dial.
    pub(super) fn name_of(&self, way: &Way) -> String {
        let at = Arc::as_ptr(&way.dial) as *const ();
        self.ways_now()
            .into_iter()
            .find(|(_, w)| Arc::as_ptr(&w.dial) as *const () == at)
            .map_or_else(|| way.label(), |(name, _)| name)
    }
}

#[cfg(test)]
#[path = "rules_layers_tests.rs"]
mod tests;
