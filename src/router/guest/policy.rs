//! The policy of a guest wire (T-634, GitHub #805). The pump asks it about
//! each new flow of the guest before a dial:
//!
//! 1. A fake address (198.18.0.0/15, the fake-IP DNS of the pods,
//!    `podnet_netns::fakedns`) goes to its name. An address of the pool
//!    that this guest did not get from its DNS is refused: a guest cannot
//!    use the fake addresses of another guest.
//! 2. A name of `host_gateway` goes to its unix socket at its port only.
//! 3. The default blocks (the fixed denies of `pod_broker::DenyList`, each
//!    IPv4-mapped address and the NAT64 nets) and the nets of the guests of
//!    the router come before the rules of the guest.
//! 4. With `egress: restricted`, a name goes on when `allow_domains` has it,
//!    and an address when `allow_cidrs` has it. Each other flow is refused.
//!
//! A refused TCP flow gets a RST at once; a refused UDP flow drops its
//! datagrams. The DNS of the guest (each UDP datagram to port 53, with
//! `dns: fake`) gets a fake address for a name that the policy lets go,
//! and NXDOMAIN for another name.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{bail, Result};
use pod_broker::deny::{DenyList, NameRule, Net};
use podnet_netns::dns;
use podnet_netns::fakedns::{self, FakeDns};

use super::{GuestConfig, GuestNet};
use crate::network::{Class, Failure, Stage, Target};

/// The blocks of IPv6 that the fixed denies of `pod-broker` do not give:
/// each IPv4-mapped address and each NAT64 address, whatever IPv4 address
/// it holds. A guest wire carries IPv4 only.
const BLOCKS_V6: [(&str, &str); 3] = [
    ("::ffff:0:0/96", "guest:ipv4-mapped"),
    ("64:ff9b::/96", "guest:nat64"),
    ("64:ff9b:1::/48", "guest:nat64"),
];

/// The blocks that apply also with `default_blocks: false`: the loopback
/// and the link-local nets (with the metadata services) of the host of the
/// router. The screen of a wire dropped them before T-634.
const ALWAYS: [&str; 3] = ["fixed:loopback", "fixed:link-local", "fixed:metadata"];

/// The fixed denies of `pod-broker`, then [`BLOCKS_V6`].
fn denies() -> &'static DenyList {
    static LIST: OnceLock<DenyList> = OnceLock::new();
    LIST.get_or_init(DenyList::fixed)
}

/// The rule of the default blocks that holds `ip`: `fixed:NAME` (the
/// fixed denies of `pod-broker`, which check the IPv4 address inside an
/// IPv6 address too), `guest:ipv4-mapped` or `guest:nat64`.
pub fn block_rule(ip: IpAddr) -> Option<String> {
    if let Some(rule) = denies().check_ip(ip) {
        return Some(rule.to_string());
    }
    BLOCKS_V6
        .iter()
        .find(|(net, _)| Net::parse(net).is_ok_and(|n| n.contains(ip)))
        .map(|(_, rule)| rule.to_string())
}

/// The nets of the guests of a router (T-633): a flow of a guest to the
/// net of a guest is refused, also to a net of another wire.
#[derive(Default)]
pub struct GuestNets(Mutex<Vec<(u64, GuestNet)>>);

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

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(u64, GuestNet)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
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
        let text = serde_json::json!({
            "egress": if restricted { "restricted" } else { "open" },
            "dns": if dns { "fake" } else { "off" },
            "default_blocks": config.default_blocks.unwrap_or(true),
            "allow_domains": config.allow_domains,
            "allow_cidrs": config.allow_cidrs,
            "host_gateway": config.host_gateway,
        });
        Ok(Keys {
            restricted,
            dns,
            blocks: config.default_blocks.unwrap_or(true),
            domains,
            cidrs,
            pinholes,
            text,
        })
    }
}

/// Where a TCP flow of the guest goes.
#[derive(Debug, PartialEq, Eq)]
pub enum Pass {
    /// Out through the rules and the way of the guest.
    Out(Target),
    /// To the unix socket of a pinhole.
    Pinhole(PathBuf),
}

/// The policy of one guest wire.
pub struct Policy {
    keys: Keys,
    /// The address of the router in the net of the guest.
    gateway: Ipv4Addr,
    /// The fake-IP DNS of the guest (`dns: fake`): a table of its own.
    fake: Option<Mutex<FakeDns>>,
    nets: Arc<GuestNets>,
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
        let fake = keys.dns.then(|| Mutex::new(FakeDns::new()));
        Policy {
            keys,
            gateway: net.gateway(),
            fake,
            nets,
        }
    }

    /// The policy of a guest with no policy keys and no default blocks (a
    /// wire of `podnet wg serve`): each flow goes, except to the loopback
    /// and the link-local nets.
    pub fn none() -> Policy {
        Policy {
            keys: Keys::default(),
            gateway: Ipv4Addr::UNSPECIFIED,
            fake: None,
            nets: Arc::default(),
        }
    }

    /// The policy keys, for the status document of the guest.
    pub fn json(&self) -> serde_json::Value {
        self.keys.text.clone()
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
    pub fn tcp(&self, ip: Ipv4Addr, port: u16) -> Result<Pass, Failure> {
        if let Some(name) = self.fake_name(ip, port)? {
            return self.name(name, port);
        }
        if ip == self.gateway {
            return match self.keys.pinholes.iter().find(|p| p.port == port) {
                Some(p) => Ok(Pass::Pinhole(p.path.clone())),
                None => Err(refuse(&format!("{ip}:{port}"), "guest:gateway")),
            };
        }
        self.address(ip, port).map(Pass::Out)
    }

    /// The target of a UDP flow of the guest to `ip`:`port`, or the
    /// refusal. A datagram carries an address, so a fake address is refused.
    pub fn udp(&self, ip: Ipv4Addr, port: u16) -> Result<Target, Failure> {
        let target = format!("udp {ip}:{port}");
        if self.fake.is_some() && fakedns::in_pool(ip) {
            return Err(refuse(&target, "guest:fake-ip-udp"));
        }
        if ip == self.gateway {
            return Err(refuse(&target, "guest:gateway"));
        }
        self.address(ip, port)
    }

    /// The answer of the fake-IP DNS to the query `message`; `None` with no
    /// fake-IP DNS, or for a message that is not a query.
    pub fn answer(&self, message: &[u8]) -> Option<Vec<u8>> {
        let fake = self.fake.as_ref()?;
        let query = dns::ParsedQuery::parse(message).ok()?;
        let name = dns::normalize(&query.name);
        if !self.name_goes(&name) {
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
        let fake = fake.lock().unwrap_or_else(|e| e.into_inner());
        match fake.name_for(ip) {
            Some(name) => Ok(Some(name.to_string())),
            None => Err(refuse(&format!("{ip}:{port}"), "guest:fake-ip")),
        }
    }

    /// True when a name can get a fake address: a pinhole, or a name that
    /// no block holds and (when restricted) that `allow_domains` has.
    fn name_goes(&self, name: &str) -> bool {
        if self.keys.pinholes.iter().any(|p| p.name == name) {
            return true;
        }
        if denies().check_name(name).is_some() {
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
        let allowed = self
            .keys
            .domains
            .iter()
            .any(|(rule, p)| rule.holds(&name) && p.is_none_or(|p| p == port));
        if self.keys.restricted && !allowed {
            return Err(refuse(&shown, "guest:allow_domains"));
        }
        Ok(Pass::Out(Target::Name { host: name, port }))
    }

    /// The check of an address that the router resolved for the name `host`
    /// of a guest flow (T-654): the nets of the guests and the default
    /// blocks, as for an IP literal of the guest. `allow_cidrs` does not
    /// apply: the name passed `allow_domains`.
    pub fn resolved(&self, host: &str, addr: SocketAddr) -> Result<(), Failure> {
        let shown = format!("{host}:{} at {}", addr.port(), addr.ip());
        if let IpAddr::V4(v4) = addr.ip() {
            if self.nets.holds(v4) {
                return Err(refuse(&shown, "guest:guest-net"));
            }
        }
        match block_rule(addr.ip()) {
            Some(rule) if self.keys.blocks || ALWAYS.contains(&rule.as_str()) => {
                Err(refuse(&shown, &rule))
            }
            _ => Ok(()),
        }
    }

    fn address(&self, ip: Ipv4Addr, port: u16) -> Result<Target, Failure> {
        let shown = format!("{ip}:{port}");
        if self.nets.holds(ip) {
            return Err(refuse(&shown, "guest:guest-net"));
        }
        if let Some(rule) = block_rule(IpAddr::V4(ip)) {
            if self.keys.blocks || ALWAYS.contains(&rule.as_str()) {
                return Err(refuse(&shown, &rule));
            }
        }
        let allowed = self
            .keys
            .cidrs
            .iter()
            .any(|(net, p)| net.contains(IpAddr::V4(ip)) && p.is_none_or(|p| p == port));
        if self.keys.restricted && !allowed {
            return Err(refuse(&shown, "guest:allow_cidrs"));
        }
        Ok(Target::Addr(SocketAddr::from((ip, port))))
    }
}
