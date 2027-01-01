//! The effect of each rule of a guest that names a net of the blocks: what it
//! opens, or why it opens nothing. The words never say less than what is open: a
//! rule has no effect only when an earlier rule or a block has each address of it.

use std::collections::{BTreeMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::OnceLock;

use pod_core::deny::FIXED_NETS;
use serde_json::{json, Value};

use super::{first_of, inside, Opening, Opens, OPENABLE};
use crate::network::{Rule, Scope};
use crate::router::guest::policy::{block_name, ALWAYS};
use crate::router::rules_layers::{Standing, RULES, USER_RULES};

/// The most rules with no opening that one file shows. The status counts the
/// others.
const MOST: usize = 64;

/// What a rule does with the blocks of the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// It opens its net, or a part of it.
    Opens,
    /// It counts for other addresses, and it opens no private net that it holds.
    OpensNothing,
    /// It can never count for the guest.
    NoEffect,
}

impl Does {
    pub fn word(self) -> &'static str {
        match self {
            Does::Opens => "opens",
            Does::OpensNothing => "opens_nothing",
            Does::NoEffect => "no_effect",
        }
    }
}

/// One rule that names a net of the blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub layer: &'static str,
    /// The line of the file, when the rules are of the file itself.
    pub line: Option<usize>,
    /// The rule as `MATCH=WAY`.
    pub rule: String,
    pub way: String,
    pub does: Does,
    /// The net that it opens, and the TCP port when it opens only one.
    pub net: Option<String>,
    pub port: Option<u16>,
    /// The block that hides it.
    pub block: Option<String>,
    /// Why it opens nothing.
    pub reason: Option<String>,
}

impl Effect {
    /// The row of the status. Each key is always there.
    pub fn json(&self) -> Value {
        json!({
            "line": self.line,
            "rule": self.rule,
            "way": self.way,
            "effect": self.does.word(),
            "net": self.net,
            "port": self.port,
            "block": self.block,
            "reason": self.reason,
        })
    }

    /// The line for the log and for `--check`.
    pub fn text(&self) -> String {
        sentence(self.layer, &self.json())
    }

    /// `NET over WAY`.
    pub fn opening(&self) -> String {
        opening(&self.json())
    }

    /// The effect, at any line.
    pub(super) fn key(&self) -> (&str, &str, &str, Option<&str>) {
        let does = self.does.word();
        (self.layer, &self.rule, does, self.reason.as_deref())
    }

    /// The net that it opens and its way, if it opens one.
    pub(super) fn open_key(&self) -> Option<(&str, &str, Option<u16>, &str)> {
        let net = self.net.as_deref()?;
        Some((self.layer, net, self.port, &self.way))
    }
}

/// The text of a file has no control character in a line.
fn word(value: &Value) -> String {
    let text = value.as_str().unwrap_or("?");
    let clean = |c: char| if c.is_control() { '?' } else { c };
    text.chars().map(clean).collect()
}

fn opening(row: &Value) -> String {
    let (net, way) = (word(&row["net"]), word(&row["way"]));
    match row["port"].as_u64() {
        Some(port) => {
            let ip = net.trim_end_matches("/32");
            format!("{ip}:{port} (TCP) over {way}")
        }
        None => format!("{net} over {way}"),
    }
}

/// The sentence of one row of `effects` of the layer `layer`.
fn sentence(layer: &str, row: &Value) -> String {
    let line = row["line"]
        .as_u64()
        .map_or(String::new(), |n| format!(" line {n}"));
    let what = match row["effect"].as_str() {
        Some("opens") => return format!("{layer}{line} opens {}", opening(row)),
        Some("opens_nothing") => "opens no private net",
        _ => "has no effect for a guest",
    };
    let (rule, why) = (word(&row["rule"]), word(&row["reason"]));
    format!("{layer}{line}: {rule} {what}: {why}")
}

fn left_out_line(layer: &str, count: u64) -> String {
    format!("{layer}: {count} more rules open nothing for a guest")
}

/// The lines of the text status for the `effects` of the layers of a guest.
pub fn lines(layers: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for layer in layers.as_array().into_iter().flatten() {
        let name = word(&layer["layer"]);
        let rows = layer["effects"].as_array().into_iter().flatten();
        lines.extend(rows.map(|row| sentence(&name, row)));
        if let Some(count) = layer["effects_left_out"].as_u64().filter(|n| *n > 0) {
            lines.push(left_out_line(&name, count));
        }
    }
    lines
}

/// The effects of the rules of a guest.
#[derive(Debug, Default)]
pub struct Effects {
    pub list: Vec<Effect>,
    /// The rules over the limit of a file that open nothing.
    pub left_out: BTreeMap<&'static str, u64>,
}

impl Effects {
    pub fn left_out_lines(&self) -> Vec<String> {
        let rows = self.left_out.iter();
        rows.map(|(layer, count)| left_out_line(layer, *count))
            .collect()
    }

    /// Put the effects of the layer of `row` in it.
    pub fn merge(&self, row: &mut Value) {
        let layer = row["layer"].as_str().unwrap_or_default().to_string();
        if layer != USER_RULES && layer != RULES {
            return;
        }
        let of = self.list.iter().filter(|effect| effect.layer == layer);
        row["effects"] = of.map(Effect::json).collect();
        let left_out = self.left_out.get(layer.as_str()).copied();
        row["effects_left_out"] = left_out.unwrap_or(0).into();
    }
}

/// The IPv4 nets of the fixed denies with their rules, in their order: a
/// metadata address comes before the net that holds it.
fn fixed() -> &'static [((Ipv4Addr, u8), String)] {
    static NETS: OnceLock<Vec<((Ipv4Addr, u8), String)>> = OnceLock::new();
    NETS.get_or_init(|| {
        let net = |(net, why): &(&str, &str)| {
            let (ip, prefix) = net.split_once('/')?;
            let net = (ip.parse().ok()?, prefix.parse().ok()?);
            Some((net, format!("fixed:{why}")))
        };
        FIXED_NETS.iter().filter_map(net).collect()
    })
}

/// The block that holds each address of each net of `nets`. With `always`, only
/// a block that no key lifts.
fn block_of(nets: &[(Ipv4Addr, u8)], always: bool) -> Option<&'static str> {
    let one = |net: &(Ipv4Addr, u8)| {
        fixed()
            .iter()
            .filter(|(outer, _)| inside(*net, *outer))
            .map(|(_, rule)| rule.as_str())
            .find(|rule| !always || ALWAYS.contains(rule))
    };
    let all: Option<Vec<_>> = nets.iter().map(one).collect();
    all?.first().copied()
}

/// The first and the last address of a net.
fn ends((ip, prefix): (Ipv4Addr, u8)) -> (u32, u32) {
    let first = u32::from(first_of(ip, prefix));
    let host = u32::MAX.checked_shr(prefix.into()).unwrap_or(0);
    (first, first | host)
}

fn v4(nets: &[(IpAddr, u8)]) -> Vec<(Ipv4Addr, u8)> {
    let one = |(ip, prefix): &(IpAddr, u8)| match ip {
        IpAddr::V4(ip) => Some((*ip, *prefix)),
        IpAddr::V6(_) => None,
    };
    nets.iter().filter_map(one).collect()
}

/// The words of 64 bits that have a bit for each port.
const PORT_WORDS: usize = 1024;

/// The targets that the rules before a rule have.
#[derive(Clone, Default)]
struct Cover {
    /// Addresses with each port, TCP and UDP: the first one gives the last one.
    /// No two ranges touch.
    ranges: BTreeMap<u32, u32>,
    /// TCP ports of each address, one bit for each port.
    ports: Vec<u64>,
    /// TCP ports of one address.
    pairs: HashSet<(u32, u16)>,
}

impl Cover {
    fn add_net(&mut self, net: (Ipv4Addr, u8)) {
        let (mut first, mut last) = ends(net);
        // Each range that touches the net becomes one range with it.
        while let Some((start, end)) = self
            .ranges
            .range(..=last.saturating_add(1))
            .next_back()
            .map(|(start, end)| (*start, *end))
            .filter(|(_, end)| end.saturating_add(1) >= first)
        {
            self.ranges.remove(&start);
            first = first.min(start);
            last = last.max(end);
        }
        self.ranges.insert(first, last);
    }

    fn add(&mut self, scope: &Scope) {
        match scope {
            Scope::Nets(nets) => v4(nets).into_iter().for_each(|net| self.add_net(net)),
            Scope::Address(IpAddr::V4(ip), port) => {
                self.pairs.insert((u32::from(*ip), *port));
            }
            Scope::Ports(first, last) => {
                self.ports.resize(PORT_WORDS, 0);
                for (n, bits) in self.ports.iter_mut().enumerate() {
                    let start = n as u32 * 64;
                    let from = u32::from(*first).saturating_sub(start);
                    let to = (u32::from(*last) + 1).saturating_sub(start).min(64);
                    if from < to {
                        *bits |= (u64::MAX >> (64 - (to - from))) << from;
                    }
                }
            }
            Scope::Address(IpAddr::V6(_), _) | Scope::Name(..) => {}
        }
    }

    /// True when no flow is left for `opening`.
    fn has(&self, opening: &Opening) -> bool {
        let (first, last) = ends((opening.net, opening.prefix));
        let range = self.ranges.range(..=first).next_back();
        range.is_some_and(|(_, end)| *end >= last)
            || opening
                .port
                .is_some_and(|port| self.has_port(port) || self.pairs.contains(&(first, port)))
    }

    fn has_port(&self, port: u16) -> bool {
        let bits = self.ports.get(usize::from(port / 64));
        bits.is_some_and(|bits| bits >> (port % 64) & 1 == 1)
    }
}

/// True when the rule of `scope` alone has each flow of `opening`.
fn hides(scope: &Scope, opening: &Opening) -> bool {
    let near = |net: &(Ipv4Addr, u8)| inside((opening.net, opening.prefix), *net);
    match scope {
        Scope::Nets(nets) => v4(nets).iter().any(near),
        Scope::Address(ip, port) => *ip == IpAddr::V4(opening.net) && Some(*port) == opening.port,
        Scope::Ports(first, last) => opening.port.is_some_and(|p| (*first..=*last).contains(&p)),
        Scope::Name(..) => false,
    }
}

/// A rule that was read: its layer, its text, whether it refuses, and its match.
struct Read<'a> {
    layer: &'static str,
    rule: &'a Rule,
    scope: Scope,
}

impl Read<'_> {
    fn list<'a>(layer: &'static str, rules: Option<&'a crate::network::Rules>) -> Vec<Read<'a>> {
        let rules = rules.map(|rules| rules.rules()).unwrap_or_default();
        let read = |rule: &'a Rule| {
            let scope = rule.matcher.scope()?;
            Some(Read { layer, rule, scope })
        };
        rules.iter().filter_map(read).collect()
    }
}

/// An effect with no place: what it does, the block and the reason.
struct Judged {
    does: Does,
    opening: Option<Opening>,
    block: Option<String>,
    reason: Option<String>,
}

fn nothing(does: Does, block: Option<&str>, reason: impl Into<String>) -> Option<Judged> {
    Some(Judged {
        does,
        opening: None,
        block: block.map(str::to_string),
        reason: Some(reason.into()),
    })
}

/// The block of each name that a rule of the name `name` (or `.NAME`) matches.
fn name_block(name: &str) -> Option<String> {
    let name = name.trim_end_matches('.');
    match name.strip_prefix('.') {
        Some(under) => block_name(under).filter(|_| block_name(&format!("a.{under}")).is_some()),
        None => block_name(name),
    }
}

impl Opens {
    /// Look at each rule of `now`.
    pub(super) fn look(&self, now: &Standing) -> Effects {
        let user = Read::list(USER_RULES, now.user.as_deref());
        let rules = Read::list(RULES, now.rules.as_deref());
        // What no rule opens, and what the rules before a rule have.
        let mut closed = Cover::default();
        closed.add_net((self.net.network, self.net.prefix));
        for (net, rule) in fixed() {
            if ALWAYS.contains(&rule.as_str()) {
                closed.add_net(*net);
            }
        }
        let mut found = Effects::default();
        let mut shown = 0;
        let mut before = closed.clone();
        // A rule of the user opens nothing that a `reject` of `rules` has.
        let mut barred = closed;
        let rejects: Vec<&Read> = rules.iter().filter(|r| r.rule.way.is_none()).collect();
        rejects.iter().for_each(|read| barred.add(&read.scope));
        for (n, read) in user.iter().enumerate() {
            self.take((&mut found, &mut shown), read, &barred, |opening| {
                let first = user[..n].iter().find(|r| hides(&r.scope, opening));
                first.map(|r| before_it(r)).or_else(|| {
                    let reject = rejects.iter().find(|r| hides(&r.scope, opening))?;
                    let rule = reject.rule.matcher.label();
                    Some(format!("the rule {rule}=reject of {RULES} refuses it"))
                })
            });
            before.add(&read.scope);
            barred.add(&read.scope);
        }
        shown = 0;
        for (n, read) in rules.iter().enumerate() {
            self.take((&mut found, &mut shown), read, &before, |opening| {
                let earlier = user.iter().chain(&rules[..n]);
                let mut earlier = earlier.filter(|r| hides(&r.scope, opening));
                earlier.next().map(before_it)
            });
            before.add(&read.scope);
        }
        found
    }

    /// Add the effect of `read`, if it has one. `cover` has what is not left for
    /// it, and `who` gives the one rule that has all of it. `shown` counts the
    /// rows of the file that open nothing.
    fn take(
        &self,
        (found, shown): (&mut Effects, &mut usize),
        read: &Read,
        cover: &Cover,
        who: impl Fn(&Opening) -> Option<String>,
    ) {
        // A rule that refuses needs no word.
        if read.rule.way.is_none() {
            return;
        }
        let spec = read.rule.matcher.label();
        let Some(mut judged) = self.judge(read.layer, &spec, &read.scope, cover) else {
            return;
        };
        if judged.does != Does::Opens {
            if *shown == MOST {
                *found.left_out.entry(read.layer).or_default() += 1;
                return;
            }
            *shown += 1;
        }
        if judged.does == Does::NoEffect && judged.reason.is_none() {
            let who = judged.opening.take().and_then(|opening| who(&opening));
            let many = || "earlier rules and blocks have each address of it, so it opens nothing";
            judged.reason = Some(who.unwrap_or_else(|| many().into()));
        }
        let place = read.rule.matcher.place();
        let way = match &place {
            Some(place) => place.way.clone(),
            None => read
                .rule
                .way
                .as_ref()
                .map_or_else(String::new, |w| w.label()),
        };
        let opening = judged.opening;
        found.list.push(Effect {
            layer: read.layer,
            line: place.and_then(|place| place.line),
            rule: format!("{spec}={way}"),
            way,
            does: judged.does,
            net: opening.map(|o| format!("{}/{}", o.net, o.prefix)),
            port: opening.and_then(|o| o.port),
            block: judged.block,
            reason: judged.reason,
        });
    }

    /// What the rule `spec` of `layer` does. `None`: no block is before it, or
    /// not for each address of it.
    fn judge(&self, layer: &str, spec: &str, scope: &Scope, cover: &Cover) -> Option<Judged> {
        let v6_only = || {
            let reason = "the wire of a guest carries IPv4 only";
            nothing(Does::NoEffect, Some("guest:ipv4-only"), reason)
        };
        let nets = match scope {
            Scope::Ports(..) => return None,
            Scope::Name(name, _) => {
                let block = name_block(name)?;
                let reason = format!("the block {block} always refuses it");
                return nothing(Does::NoEffect, Some(&block), reason);
            }
            Scope::Address(IpAddr::V6(_), _) => return v6_only(),
            Scope::Address(IpAddr::V4(ip), _) => vec![(*ip, 32)],
            Scope::Nets(nets) => v4(nets),
        };
        if nets.is_empty() {
            return v6_only();
        }
        if let Some(block) = block_of(&nets, true) {
            let reason = format!("the block {block} always refuses it");
            return nothing(Does::NoEffect, Some(block), reason);
        }
        if !self.blocks {
            return None;
        }
        let file = spec.starts_with("cidr:@");
        let Some(block) = block_of(&nets, false) else {
            // The rule counts for the public addresses that it holds.
            let private = |net: &(Ipv4Addr, u8)| {
                let near = |outer: &(Ipv4Addr, u8)| inside(*net, *outer) || inside(*outer, *net);
                OPENABLE.iter().any(near)
            };
            if !self.has(layer) || !nets.iter().any(private) {
                return None;
            }
            let reason = match file {
                true => "rule_opens opens no net of a FILE",
                false => "it is wider than each net that a rule can open",
            };
            return nothing(Does::OpensNothing, None, reason);
        };
        let Some(opening) = Opening::of(spec) else {
            let help = match file {
                true => ", and rule_opens opens no net of a FILE",
                false => "",
            };
            let reason = format!("the default block {block} refuses it{help}");
            return nothing(Does::NoEffect, Some(block), reason);
        };
        if opening.prefix >= self.net.prefix && self.net.contains(opening.net) {
            let reason = "the net of the guest stays closed";
            return nothing(Does::NoEffect, Some("guest:guest-net"), reason);
        }
        if !self.has(layer) {
            let key = if layer == RULES { "rules" } else { "all" };
            let reason =
                format!("the default block {block} refuses it; rule_opens: {key} opens it");
            return nothing(Does::NoEffect, Some(block), reason);
        }
        if !self.allows(&opening) {
            let reason = "the guest is restricted, and allow_cidrs has no address of it";
            return nothing(Does::NoEffect, Some("guest:allow_cidrs"), reason);
        }
        let hidden = cover.has(&opening);
        Some(Judged {
            does: if hidden { Does::NoEffect } else { Does::Opens },
            opening: Some(opening),
            block: hidden.then(|| block.to_string()),
            reason: None,
        })
    }

    /// True when `allow_cidrs` lets a flow of `opening` go.
    fn allows(&self, opening: &Opening) -> bool {
        let net = (opening.net, opening.prefix);
        let near = |(ip, prefix, port): &(Ipv4Addr, u8, Option<u16>)| {
            let ports = port.zip(opening.port).is_none_or(|(a, b)| a == b);
            ports && (inside(net, (*ip, *prefix)) || inside((*ip, *prefix), net))
        };
        self.allowed
            .as_ref()
            .is_none_or(|list| list.iter().any(near))
    }
}

fn before_it(read: &Read) -> String {
    let rule = read.rule.matcher.label();
    format!(
        "the rule {rule} of {} is before it, so it opens nothing",
        read.layer
    )
}
