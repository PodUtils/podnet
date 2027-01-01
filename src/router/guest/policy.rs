//! The policy of a guest wire (T-634, GitHub #805). The pump asks it about
//! each new flow of the guest before a dial:
//!
//! 1. A fake address (198.18.0.0/15, the fake-IP DNS of the pods,
//!    `podnet_netns::fakedns`) goes to its name, for TCP and for UDP. An
//!    address of the pool that this guest did not get from its DNS is
//!    refused: a guest cannot use the fake addresses of another guest.
//! 2. A name of `host_gateway` goes to its unix socket at its port only,
//!    for TCP only.
//! 3. The default blocks (the fixed denies of `pod_core::deny::DenyList`,
//!    with its nets of IPv6 that carry an IPv4 address: each IPv4-mapped
//!    address and the NAT64 nets) and the nets of the guests of the router
//!    come before the rules of the guest.
//!    With `rule_opens`, a rule of the guest can open a private net
//!    ([`crate::router::opens`]).
//! 4. With `egress: restricted`, a name goes on when `allow_domains` has it,
//!    and an address when `allow_cidrs` has it. Each other flow is refused.
//!
//! A refused TCP flow gets a RST at once; a refused UDP flow gets an ICMP
//! error ([`super::icmp`]). The DNS of the guest (each UDP datagram to port 53, with
//! `dns: fake`) gets a fake address for a name that the policy lets go,
//! and NXDOMAIN for another name.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{bail, Result};
use pod_core::deny::{DenyList, NameRule, Net};
use podnet_netns::dns;
use podnet_netns::fakedns::{self, FakeDns};
use podnet_netns::host;

use super::{names, GuestConfig, GuestNet};
use crate::network::{Class, Failure, Stage, Target, Way};
use crate::router::opens::{can_open, RuleOpens};
use crate::router::rules_layers::Layers;

/// The blocks that apply also with `default_blocks: false`: the loopback
/// and the link-local nets (with the metadata services) of the host of the
/// router. A connect to an unspecified address (0.0.0.0, ::) reaches the loopback
/// too. The screen of a wire dropped them before T-634.
pub const ALWAYS: [&str; 4] = [
    "fixed:loopback",
    "fixed:link-local",
    "fixed:metadata",
    "fixed:unspecified",
];

/// The fixed denies of `pod_core::deny`, then its nets of IPv6 that carry
/// an IPv4 address (`fixed:mapped`, `fixed:nat64`; COORD-148, T-747). A
/// guest wire carries IPv4 only.
fn denies() -> &'static DenyList {
    static LIST: OnceLock<DenyList> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut list = DenyList::fixed();
        list.extend(&DenyList::embedded_v4());
        list
    })
}

/// The rule of the default blocks that holds `ip`: `fixed:NAME`. The list
/// checks the IPv4 address inside an IPv6 address too, so an address of a
/// fixed net keeps the rule of that net.
pub fn block_rule(ip: IpAddr) -> Option<String> {
    denies().check_ip(ip).map(str::to_string)
}

/// The fixed deny that holds the name `name`.
pub fn block_name(name: &str) -> Option<String> {
    denies().check_name(name).map(str::to_string)
}

/// The IPv4 addresses that the IPv6 address `ip` can carry:
/// IPv4-mapped (`::ffff:0:0/96`), IPv4-compatible, NAT64 `64:ff9b::/96`
/// and 6to4 (`2002::/16`), each with its one layout. A translator of the
/// local-use net `64:ff9b:1::/48` (RFC 8215) can use each prefix length of
/// RFC 6052 in it (48, 56, 64 or 96 bits), so an address of that net gives
/// the IPv4 address of each of these layouts. None for an IPv4 address and
/// for each other IPv6 address.
pub fn embedded_v4(ip: IpAddr) -> Vec<Ipv4Addr> {
    let IpAddr::V6(v6) = ip else {
        return Vec::new();
    };
    if let Some(v4) = v6.to_ipv4_mapped() {
        return vec![v4];
    }
    let bits = u128::from(v6);
    // The `len` bits of the address from the bit `at` (0: the first bit).
    let take = |at: u32, len: u32| ((bits >> (128 - at - len)) & ((1u128 << len) - 1)) as u32;
    let compatible = bits >> 32 == 0 && bits > 1;
    if compatible || bits >> 32 == 0x0064_ff9b_0000_0000_0000_0000 {
        return vec![Ipv4Addr::from(take(96, 32))];
    }
    if bits >> 80 == 0x0064_ff9b_0001 {
        // RFC 6052, section 2.2: the bits 64 to 71 (`u`) carry no address.
        return [
            (take(48, 16) << 16) | take(72, 16),
            (take(56, 8) << 24) | take(72, 24),
            take(72, 32),
            take(96, 32),
        ]
        .map(Ipv4Addr::from)
        .to_vec();
    }
    if bits >> 112 == 0x2002 {
        return vec![Ipv4Addr::from(take(16, 32))];
    }
    Vec::new()
}

/// The nets of the guests of a router (T-633): a flow of a guest to the
/// net of a guest is refused, also to a net of another wire.
#[derive(Default)]
pub struct GuestNets {
    guests: Mutex<Vec<(u64, GuestNet)>>,
    pub(super) host: super::host::Host,
}

impl GuestNets {
    pub fn add(&self, id: u64, net: GuestNet) {
        self.lock().push((id, net));
    }

    pub fn remove(&self, id: u64) {
        self.lock().retain(|(i, _)| *i != id);
    }

    fn holds(&self, ip: Ipv4Addr) -> bool {
        self.lock().iter().any(|(_, net)| net.contains(ip))
    }

    /// True when `ip` is the network address or the broadcast address of
    /// the net of a guest: a directed broadcast gets no ICMP error.
    pub fn edge(&self, ip: Ipv4Addr) -> bool {
        self.lock().iter().any(|(_, net)| {
            let host = u32::from(ip) & !net.mask();
            net.contains(ip) && (host == 0 || host == !net.mask())
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(u64, GuestNet)>> {
        self.guests.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One pinhole of `host_gateway`: a name and a port to a unix socket of
/// the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinhole {
    pub name: String,
    pub port: u16,
    pub path: PathBuf,
}

/// The policy keys of a guest, read and checked.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    restricted: bool,
    dns: bool,
    blocks: bool,
    block_host: bool,
    /// A rule can open a private net.
    opens: bool,
    domains: Vec<(NameRule, Option<u16>)>,
    cidrs: Vec<(Net, Option<u16>)>,
    pinholes: Vec<Pinhole>,
    /// The text of each key, for the status document.
    text: serde_json::Value,
}

/// `HOST:PORT` or `HOST:*` (each port).
fn host_port(text: &str) -> Result<(&str, Option<u16>)> {
    let (host, port) = text
        .rsplit_once(':')
        .ok_or_else(|| anyhow::anyhow!("{text:?}: give HOST:PORT or HOST:*"))?;
    let port = match port {
        "*" => None,
        p => Some(
            p.parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| anyhow::anyhow!("{text:?}: the port is 1 to 65535 or *"))?,
        ),
    };
    Ok((host, port))
}

impl Keys {
    /// True when the DNS of the guest is the fake-IP DNS.
    pub fn fake_dns(&self) -> bool {
        self.dns
    }

    /// True when a check needs the addresses of the host.
    fn needs_host(&self) -> bool {
        self.block_host || self.opens
    }

    /// The policy keys of `config`. `what` names the guest in an error.
    pub fn parse(what: &str, config: &GuestConfig) -> Result<Keys> {
        let lists = !config.allow_domains.is_empty() || !config.allow_cidrs.is_empty();
        let restricted = match config.egress.as_deref() {
            None => lists,
            Some("restricted") => true,
            Some("open") if lists => {
                bail!("{what}.egress: open takes no allow_domains and no allow_cidrs")
            }
            Some("open") => false,
            Some(other) => bail!("{what}.egress: {other:?}: give open or restricted"),
        };
        let dns = match config.dns.as_deref() {
            None => !config.allow_domains.is_empty() || !config.host_gateway.is_empty(),
            Some("fake") => true,
            Some("off") if !config.allow_domains.is_empty() => {
                bail!("{what}.dns: allow_domains needs dns: fake")
            }
            Some("off") => false,
            Some(other) => bail!("{what}.dns: {other:?}: give fake or off"),
        };
        // The fake addresses must not hold an address of the net (the
        // gateway first): the router owns that address.
        if let Ok(net) = config.net.parse::<GuestNet>() {
            let pool = Ipv4Addr::new(198, 18, 0, 0);
            if dns && (net.contains(pool) || fakedns::in_pool(net.network)) {
                bail!("{what}.net: {} holds addresses of the fake-IP DNS (198.18.0.0/15): give another net, or dns: off", config.net);
            }
        }
        let mut domains = Vec::new();
        for (i, text) in config.allow_domains.iter().enumerate() {
            let bad = |e: String| anyhow::anyhow!("{what}.allow_domains[{i}]: {e}");
            let (host, port) = host_port(text).map_err(|e| bad(e.to_string()))?;
            let host = match host.strip_prefix('.') {
                Some(rest) => format!("*.{rest}"),
                None => host.to_string(),
            };
            domains.push((NameRule::parse(&host).map_err(bad)?, port));
        }
        let mut cidrs = Vec::new();
        for (i, text) in config.allow_cidrs.iter().enumerate() {
            let bad = |e: String| anyhow::anyhow!("{what}.allow_cidrs[{i}]: {e}");
            let (net, port) = match text.split_once(':') {
                Some(_) => host_port(text).map_err(|e| bad(e.to_string()))?,
                None => (text.as_str(), None),
            };
            let parsed = Net::parse(net).map_err(bad)?;
            if net.parse::<IpAddr>().is_ok_and(|ip| ip.is_ipv6()) || net.contains("::") {
                return Err(bad(format!("{text:?}: a guest wire carries IPv4 only")));
            }
            cidrs.push((parsed, port));
        }
        let mut pinholes = Vec::new();
        for (i, text) in config.host_gateway.iter().enumerate() {
            let bad =
                || anyhow::anyhow!("{what}.host_gateway[{i}]: {text:?}: give NAME:PORT=unix:/PATH");
            let (left, socket) = text.split_once('=').ok_or_else(bad)?;
            let path = socket
                .strip_prefix("unix:")
                .filter(|p| p.starts_with('/') && !p.contains('\0'))
                .ok_or_else(bad)?;
            let (name, port) = host_port(left).map_err(|_| bad())?;
            let name = match (NameRule::parse(name), port) {
                (Ok(NameRule::Exact(name)), Some(_)) => name,
                _ => return Err(bad()),
            };
            pinholes.push(Pinhole {
                name,
                port: port.unwrap_or_default(),
                path: PathBuf::from(path),
            });
        }
        let opens = RuleOpens::of(what, config)?;
        let text = serde_json::json!({
            "egress": if restricted { "restricted" } else { "open" },
            "dns": if dns { "fake" } else { "off" },
            "block_host": config.block_host.unwrap_or(true),
            "default_blocks": config.default_blocks.unwrap_or(true),
            "rule_opens": opens.word(),
            "allow_domains": config.allow_domains,
            "allow_cidrs": config.allow_cidrs,
            "host_gateway": config.host_gateway,
        });
        Ok(Keys {
            restricted,
            dns,
            blocks: config.default_blocks.unwrap_or(true),
            block_host: config.block_host.unwrap_or(true),
            opens: opens != RuleOpens::None,
            domains,
            cidrs,
            pinholes,
            text,
        })
    }
}

/// The way of the rule that opened an address.
#[derive(Clone)]
pub struct Through(pub Way);

impl PartialEq for Through {
    fn eq(&self, other: &Through) -> bool {
        Arc::ptr_eq(&self.0.dial, &other.0.dial)
    }
}

impl Eq for Through {}

impl std::fmt::Debug for Through {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Through({})", self.0.label())
    }
}

/// Where a TCP flow of the guest goes.
#[derive(Debug, PartialEq, Eq)]
pub enum Pass {
    /// Out through the rules and the way of the guest.
    Out(Target),
    /// Out through the way of the rule that opened the address
    /// ([`crate::router::opens`]): the choice that let it go.
    Opened(Target, Through),
    /// To the unix socket of a pinhole.
    Pinhole(PathBuf),
}

/// The policy of one guest wire.
pub struct Policy {
    pub(super) absent: super::absent::Absent,
    keys: Keys,
    /// The address of the router in the net of the guest.
    gateway: Ipv4Addr,
    /// The fake-IP DNS of the guest (`dns: fake`): a table of its own.
    fake: Option<Mutex<FakeDns>>,
    /// The end of the table when a file keeps it ([`names`]).
    kept: Option<names::Closer>,
    nets: Arc<GuestNets>,
    /// The flows are of a door, which has rules and no policy.
    door: bool,
}

fn refuse(target: &str, rule: &str) -> Failure {
    Failure::new(
        Stage::Connect,
        Class::Policy,
        format!("{target} is refused by the policy of the guest ({rule})"),
    )
}

impl Policy {
    pub fn new(keys: Keys, net: GuestNet, nets: Arc<GuestNets>) -> Policy {
        Policy::with(keys, net, nets, || (FakeDns::new(), None))
    }

    /// [`Policy::new`] with the table of the fake addresses that `open`
    /// gives ([`names::open`]). A guest with no fake-IP DNS opens none.
    pub fn with(
        keys: Keys,
        net: GuestNet,
        nets: Arc<GuestNets>,
        open: impl FnOnce() -> (FakeDns, Option<names::Closer>),
    ) -> Policy {
        if keys.needs_host() {
            nets.host.load();
        }
        let (fake, kept) = keys.dns.then(open).unzip();
        Policy {
            absent: Default::default(),
            keys,
            gateway: net.gateway(),
            fake: fake.map(Mutex::new),
            kept: kept.flatten(),
            nets,
            door: false,
        }
    }

    /// Write the rest of the table of the fake addresses, with no wait. True
    /// when the disk has all.
    pub fn close(&self) -> bool {
        self.kept.as_ref().is_none_or(|kept| {
            kept.close();
            kept.done()
        })
    }

    /// The policy of a guest with no policy keys and no default blocks (a
    /// wire of `podnet wg serve`): each flow goes, except to the loopback
    /// and the link-local nets.
    pub fn none() -> Policy {
        Policy {
            absent: Default::default(),
            keys: Keys::default(),
            gateway: Ipv4Addr::UNSPECIFIED,
            fake: None,
            kept: None,
            nets: Arc::default(),
            door: false,
        }
    }

    /// The guest has other ways: a name that did not exist can exist there.
    pub(in crate::router) fn forget_absent(&self) {
        self.absent.clear();
    }

    /// The policy of the flows of a door: no block and no list.
    pub fn door() -> Policy {
        Policy {
            door: true,
            ..Policy::none()
        }
    }

    /// True when the guest can give each name, and not the names of a list only.
    pub(in crate::router) fn takes_each_name(&self) -> bool {
        self.keys.dns && !self.keys.restricted
    }

    pub(super) fn is_door(&self) -> bool {
        self.door
    }

    pub(super) fn watch_host(&self) {
        if self.keys.needs_host() {
            self.nets.host.watch();
        }
    }

    /// Give the host of the router the addresses `ips`.
    #[cfg(test)]
    pub(in crate::router) fn set_host(&self, ips: &[&str]) {
        let ips = ips.iter().map(|ip| ip.parse().unwrap()).collect();
        self.nets.host.replace(Ok(ips));
    }

    /// The policy keys, for the status document of the guest.
    pub fn json(&self) -> serde_json::Value {
        self.keys.text.clone()
    }

    /// The address of the router in the net of the guest; the unspecified
    /// address with no policy keys ([`Policy::none`]).
    pub fn gateway(&self) -> Ipv4Addr {
        self.gateway
    }

    /// True when `ip` is the network address or the broadcast address of
    /// the net of a guest of the router ([`GuestNets::edge`]).
    pub fn net_edge(&self, ip: Ipv4Addr) -> bool {
        self.nets.edge(ip)
    }

    /// True when the DNS of the guest is the fake-IP DNS.
    pub fn fake_dns(&self) -> bool {
        self.fake.is_some()
    }

    /// True when a packet to the address of the router at `port` goes to
    /// the stack: the DNS (UDP, `proto` 17, port 53) or a pinhole (TCP).
    pub fn at_gateway(&self, proto: u8, port: u16) -> bool {
        match proto {
            6 => self.keys.pinholes.iter().any(|p| p.port == port),
            17 => port == 53 && self.fake.is_some(),
            _ => false,
        }
    }

    /// The way of a TCP flow of the guest to `ip`:`port`, or the refusal.
    /// The address of the router comes first: it is never a fake address.
    pub fn tcp(&self, ip: Ipv4Addr, port: u16) -> Result<Pass, Failure> {
        self.tcp_over(ip, port, None)
    }

    /// [`Policy::tcp`] with the rules of the guest, which can open an address.
    pub fn tcp_over(
        &self,
        ip: Ipv4Addr,
        port: u16,
        layers: Option<&Layers>,
    ) -> Result<Pass, Failure> {
        if ip == self.gateway {
            return match self.keys.pinholes.iter().find(|p| p.port == port) {
                Some(p) => Ok(Pass::Pinhole(p.path.clone())),
                None => Err(refuse(&format!("{ip}:{port}"), "guest:gateway")),
            };
        }
        if let Some(name) = self.fake_name(ip, port)? {
            return self.name(name, port);
        }
        let layers = layers.map(|layers| (layers, false));
        let (target, opened) = self.address(ip, port, layers)?;
        Ok(match opened {
            Some(way) => Pass::Opened(target, Through(way)),
            None => Pass::Out(target),
        })
    }

    /// The target of a UDP flow of the guest to `ip`:`port`, or the
    /// refusal. A fake address goes out as its name, with the checks of a
    /// TCP flow (T-887); a pinhole is a stream, and takes no datagram.
    pub fn udp(&self, ip: Ipv4Addr, port: u16) -> Result<Target, Failure> {
        self.udp_over(ip, port, None).map(|(target, _)| target)
    }

    /// [`Policy::udp`] with the rules of the guest: the target, and the way of
    /// the rule that opened its address.
    pub fn udp_over(
        &self,
        ip: Ipv4Addr,
        port: u16,
        layers: Option<&Layers>,
    ) -> Result<(Target, Option<Way>), Failure> {
        let target = format!("udp {ip}:{port}");
        if ip == self.gateway {
            return Err(refuse(&target, "guest:gateway"));
        }
        if let Some(name) = self.fake_name(ip, port)? {
            return match self.name(name, port)? {
                Pass::Out(target) | Pass::Opened(target, _) => Ok((target, None)),
                Pass::Pinhole(_) => Err(refuse(&target, "guest:gateway")),
            };
        }
        self.address(ip, port, layers.map(|layers| (layers, true)))
    }

    /// What the policy says of a flow to `target`, for a dry run: nothing, the
    /// socket of a pinhole, or the rule that refuses it. A fake address is not
    /// judged: a dry run has no table of them. An IPv6 address has a rule of its
    /// own: the wire of a guest carries IPv4 only.
    pub fn verdict(
        &self,
        target: &Target,
        layers: &Layers,
        datagram: bool,
    ) -> Result<Option<PathBuf>, String> {
        let pass = match target {
            Target::Name { host, port } => self.name(dns::normalize(host), *port),
            Target::Addr(SocketAddr::V4(v4)) => {
                let (ip, port) = (*v4.ip(), v4.port());
                if self.fake.is_some() && fakedns::in_pool(ip) {
                    return Ok(None);
                }
                match datagram {
                    false => self.tcp_over(ip, port, Some(layers)),
                    true => self
                        .udp_over(ip, port, Some(layers))
                        .map(|(target, _)| Pass::Out(target)),
                }
            }
            Target::Addr(SocketAddr::V6(_)) => return Err("guest:ipv4-only".into()),
        };
        match pass {
            Ok(Pass::Pinhole(_)) if datagram => Err("guest:gateway".into()),
            Ok(Pass::Pinhole(path)) => Ok(Some(path)),
            Ok(Pass::Out(_) | Pass::Opened(..)) => Ok(None),
            // `refuse` puts the rule in brackets at the end.
            Err(e) => {
                let text = e.text().trim_end_matches(')');
                Err(text.rsplit('(').next().unwrap_or_default().to_string())
            }
        }
    }

    /// The answer of the fake-IP DNS to the query `message`; `None` with no
    /// fake-IP DNS, or for a message that is not a query.
    pub fn answer(&self, message: &[u8]) -> Option<Vec<u8>> {
        let fake = self.fake.as_ref()?;
        let query = dns::ParsedQuery::parse(message).ok()?;
        let name = dns::normalize(&query.name);
        if !self.name_goes(&name) || self.absent.has(&name) {
            return Some(dns::build_response(&query, &[], dns::RCODE_NXDOMAIN));
        }
        let mut fake = fake.lock().unwrap_or_else(|e| e.into_inner());
        Some(fake.answer(&query))
    }

    /// The name of the fake address `ip`; `None` for an address outside the
    /// pool, or with no fake-IP DNS.
    fn fake_name(&self, ip: Ipv4Addr, port: u16) -> Result<Option<String>, Failure> {
        let Some(fake) = &self.fake else {
            return Ok(None);
        };
        if !fakedns::in_pool(ip) {
            return Ok(None);
        }
        let mut fake = fake.lock().unwrap_or_else(|e| e.into_inner());
        // Also with no name: the guest holds the address (T-973).
        fake.touch(ip);
        match fake.name_for(ip) {
            Some(name) => Ok(Some(name.to_string())),
            None => Err(refuse(&format!("{ip}:{port}"), "guest:fake-ip")),
        }
    }

    /// Say that the flows to `ips` are open: a fake address of an open flow
    /// goes to no other name (T-973).
    pub fn in_use(&self, ips: impl IntoIterator<Item = Ipv4Addr>) {
        if let Some(fake) = &self.fake {
            let mut fake = fake.lock().unwrap_or_else(|e| e.into_inner());
            ips.into_iter().for_each(|ip| fake.touch(ip));
        }
    }

    /// The number of the names that have a fake address.
    pub fn fake_names(&self) -> usize {
        let fake = self.fake.as_ref();
        fake.map_or(0, |fake| {
            fake.lock().unwrap_or_else(|e| e.into_inner()).names()
        })
    }

    /// True when a name can get a fake address: a pinhole, or a name that
    /// no block holds, that is no address in any spelling ([`host`]) and (when
    /// restricted) that `allow_domains` has.
    fn name_goes(&self, name: &str) -> bool {
        if self.keys.pinholes.iter().any(|p| p.name == name) {
            return true;
        }
        if denies().check_name(name).is_some() || !host::is_name(name) {
            return false;
        }
        !self.keys.restricted || self.keys.domains.iter().any(|(r, _)| r.holds(name))
    }

    fn name(&self, name: String, port: u16) -> Result<Pass, Failure> {
        let shown = format!("{name}:{port}");
        let mut holes = self.keys.pinholes.iter().filter(|p| p.name == name);
        if let Some(first) = holes.next() {
            if first.port == port {
                return Ok(Pass::Pinhole(first.path.clone()));
            }
            return match holes.find(|p| p.port == port) {
                Some(p) => Ok(Pass::Pinhole(p.path.clone())),
                None => Err(refuse(&shown, "guest:gateway")),
            };
        }
        if let Some(rule) = denies().check_name(&name) {
            return Err(refuse(&shown, rule));
        }
        if !host::is_name(&name) {
            return Err(refuse(&shown, "guest:bad-name"));
        }
        let allowed = self.allows_name(&name, port);
        if self.keys.restricted && !allowed {
            return Err(refuse(&shown, "guest:allow_domains"));
        }
        Ok(Pass::Out(Target::Name { host: name, port }))
    }

    fn allows_name(&self, name: &str, port: u16) -> bool {
        self.keys
            .domains
            .iter()
            .any(|(rule, p)| rule.holds(name) && p.is_none_or(|p| p == port))
    }

    /// True when the file names this host itself. A rule for each name under a
    /// domain does not count: who controls the DNS of the domain picks the address.
    fn names_exactly(&self, name: &str, port: u16) -> bool {
        self.keys.domains.iter().any(|(rule, p)| {
            matches!(rule, NameRule::Exact(_)) && rule.holds(name) && p.is_none_or(|p| p == port)
        })
    }

    /// The check of an address that the router resolved for the name `host`
    /// of a guest flow (T-654): the nets of the guests and the default
    /// blocks, as for an IP literal of the guest. `allow_cidrs` does not
    /// apply: the name passed `allow_domains`. An IPv6 address that can
    /// carry an IPv4 address ([`embedded_v4`]) gets each check of each such
    /// IPv4 address: the nets of the guests first, then the blocks. One
    /// IPv4 address that fails refuses the address.
    pub fn resolved(&self, host: &str, addr: SocketAddr) -> Result<(), Failure> {
        self.resolved_over(host, addr, &|_, _| false).map(|_| ())
    }

    /// [`Policy::resolved`]; `opens` says whether a rule opens an IPv4
    /// address and port for this flow. It is not asked about an IPv6 address,
    /// or about a block that always stays. The answer has the address when a
    /// rule opened it.
    pub fn resolved_over(
        &self,
        host: &str,
        addr: SocketAddr,
        opens: &dyn Fn(Ipv4Addr, u16) -> bool,
    ) -> Result<Option<Ipv4Addr>, Failure> {
        if self.door {
            return Ok(None);
        }
        let shown = format!("{host}:{} at {}", addr.port(), addr.ip());
        let inner = embedded_v4(addr.ip());
        let plain = match addr.ip() {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => None,
        };
        if inner
            .iter()
            .copied()
            .chain(plain)
            .any(|v4| self.nets.holds(v4))
        {
            return Err(refuse(&shown, "guest:guest-net"));
        }
        let by_rule = plain.filter(|v4| can_open(*v4) && opens(*v4, addr.port()));
        if let Some(v4) = by_rule {
            // `allow_domains` names the name, and not the net behind it. Also a
            // full name of it opens no address of the host here.
            return self.opened(v4, addr.port(), &shown).map(|()| Some(v4));
        }
        for ip in inner.iter().copied().map(IpAddr::V4).chain([addr.ip()]) {
            match block_rule(ip) {
                Some(rule) if self.keys.blocks || ALWAYS.contains(&rule.as_str()) => {
                    return Err(refuse(&shown, &rule));
                }
                _ => {}
            }
        }
        if self.keys.block_host
            && !self.names_exactly(host, addr.port())
            && self
                .nets
                .host
                .contains(inner.into_iter().map(IpAddr::V4).chain([addr.ip()]))
        {
            return Err(refuse(&shown, "host:address"));
        }
        Ok(None)
    }

    /// The checks that an address keeps when a rule opened it: an address of the
    /// host of the router stays closed, also with `block_host: false`, and a
    /// restricted guest needs it in `allow_cidrs`.
    fn opened(&self, ip: Ipv4Addr, port: u16, shown: &str) -> Result<(), Failure> {
        if self.nets.host.contains([ip.into()]) {
            return Err(refuse(shown, "host:address"));
        }
        self.listed(ip, port, shown)
    }

    fn listed(&self, ip: Ipv4Addr, port: u16, shown: &str) -> Result<(), Failure> {
        let has = |(net, p): &(Net, Option<u16>)| {
            net.contains(IpAddr::V4(ip)) && p.is_none_or(|p| p == port)
        };
        match self.keys.restricted && !self.keys.cidrs.iter().any(has) {
            true => Err(refuse(shown, "guest:allow_cidrs")),
            false => Ok(()),
        }
    }

    /// The check of an address that the guest called. `layers` (and whether
    /// the flow is of datagrams) can open it: then the way comes with it.
    fn address(
        &self,
        ip: Ipv4Addr,
        port: u16,
        layers: Option<(&Layers, bool)>,
    ) -> Result<(Target, Option<Way>), Failure> {
        let shown = format!("{ip}:{port}");
        if self.nets.holds(ip) {
            return Err(refuse(&shown, "guest:guest-net"));
        }
        if let Some(rule) = block_rule(IpAddr::V4(ip)) {
            if self.keys.blocks || ALWAYS.contains(&rule.as_str()) {
                let way = layers.and_then(|(layers, datagram)| layers.opening(ip, port, datagram));
                let way = way.ok_or_else(|| refuse(&shown, &rule))?;
                self.opened(ip, port, &shown)?;
                return Ok((Target::Addr((ip, port).into()), Some(way)));
            }
        }
        if self.keys.block_host && self.nets.host.contains([ip.into()]) {
            return Err(refuse(&shown, "host:address"));
        }
        self.listed(ip, port, &shown)?;
        Ok((Target::Addr((ip, port).into()), None))
    }
}
