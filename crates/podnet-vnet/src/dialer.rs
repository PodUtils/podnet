//! The dialers of the virtual network, of the pod upstream chains and of
//! the tailnet front door (T-056). Each one is a [`Dial`] of
//! `podnet_core::network` over a function that exists, with no change of
//! its behaviour:
//!
//! * [`VnetDialer`]: [`NetStack::connect`] and [`NetStack::bind_udp`];
//! * [`UpstreamChain`]: `upstream::connect_upstream_async` (the `-x`
//!   chain of `podnet pod`: SOCKS5, HTTP CONNECT, a Unix socket, direct, or
//!   one tailnet hop);
//! * [`Tailnet`]: `tailscale::Dialer::dial` (`ts-dial` over the LocalAPI
//!   of `tailscaled`).
//!
//! [`PodRule`] gives a rule of `podnet pod -r` (`RuleMatch`) to the
//! combinator `Rules` of `podnet_core::network` (T-058).

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use podnet_core::network::{
    BoxFuture, Class, Connected, Datagrams, Dial, Failure, Matcher, Place, Scope, Stage, Target,
};
use podnet_netns::rules::TcpHost;
use podnet_netns::tailscale;
use podnet_netns::upstream::{self, Proxy, ProxyKind};
use podnet_netns::RuleMatch;
use tokio::time::Instant;

use crate::addr::VirtAddr;
use crate::dns::Resolver;
use crate::stack::NetStack;

/// Run `dial` until `deadline`. After the deadline, the failure has the
/// class `Timeout`.
async fn before<T>(
    deadline: Instant,
    what: &str,
    dial: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Failure> {
    match tokio::time::timeout_at(deadline, dial).await {
        Ok(done) => done,
        Err(_) => Err(Failure::new(
            Stage::Connect,
            Class::Timeout,
            format!("{what}: no connection before the time limit"),
        )),
    }
}

/// A way out through a userspace [`NetStack`]: TCP and UDP to the
/// addresses of the virtual network.
pub struct VnetDialer {
    stack: Arc<NetStack>,
    local: IpAddr,
    names: Option<Arc<Resolver>>,
}

impl VnetDialer {
    /// A dialer through `stack`. `local` is the address of the stack (the
    /// `local_v4` or the `local_v6` of its [`crate::StackConfig`]); a UDP
    /// socket binds to it.
    pub fn new(stack: Arc<NetStack>, local: IpAddr) -> VnetDialer {
        VnetDialer {
            stack,
            local,
            names: None,
        }
    }

    /// Resolve the name of a target with the table `names` (the names of
    /// the virtual network). With no table, a name is an error.
    pub fn with_names(mut self, names: Arc<Resolver>) -> VnetDialer {
        self.names = Some(names);
        self
    }

    /// The virtual address of `target`.
    fn addr_of(&self, target: &Target) -> Result<VirtAddr, Failure> {
        let (host, port) = match target {
            Target::Addr(a) => return Ok(VirtAddr::new(a.ip(), a.port())),
            Target::Name { host, port } => (host, *port),
        };
        let ips = self.names.as_ref().and_then(|n| n.get(host)).unwrap_or(&[]);
        let same = ips.iter().find(|ip| ip.is_ipv4() == self.local.is_ipv4());
        match same.or(ips.first()) {
            Some(ip) => Ok(VirtAddr::new(*ip, port)),
            None => Err(Failure::new(
                Stage::Dns,
                Class::NotFound,
                format!("{host} is not a name of the virtual network"),
            )),
        }
    }
}

impl Dial for VnetDialer {
    fn label(&self) -> String {
        format!("vnet:{}", self.local)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let to = self.addr_of(target)?;
            let what = format!("vnet TCP to {to}");
            let stream = before(deadline, &what, async {
                let mut stream = self.stack.connect(to).await.map_err(connect_failure)?;
                stream.established().await.map_err(connect_failure)?;
                Ok(stream)
            })
            .await?;
            let local = stream.local_addr();
            Ok(Connected {
                io: Box::new(stream),
                peer: Some(SocketAddr::new(to.ip, to.port)),
                local: Some(local),
                reset: None,
            })
        })
    }

    /// True with a table of names: the dialer resolves the name, so the
    /// caller sends it.
    fn names_inside(&self) -> bool {
        self.names.is_some()
    }

    /// A UDP socket on the address of the stack, on a free port of the
    /// dynamic range: `pod-netstack` takes port 0 (podcrates v0.45.0, their
    /// entry 589).
    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            let socket = self
                .stack
                .bind_udp(VirtAddr::new(self.local, 0))
                .await
                .map_err(|e| {
                    Failure::io(Stage::Connect, "a UDP socket of the virtual network", e)
                })?;
            Ok(Arc::new(socket.into_datagrams()) as Arc<dyn Datagrams>)
        })
    }
}

fn connect_failure(e: io::Error) -> Failure {
    Failure::io(Stage::Connect, "TCP in the virtual network", e)
}

/// The chain of `-x` hops of `podnet pod` as a way out: TCP only.
pub struct UpstreamChain {
    chain: Vec<Proxy>,
}

impl UpstreamChain {
    /// A chain of the hops `chain`, in their order. An empty chain is an
    /// error.
    pub fn new(chain: Vec<Proxy>) -> Result<UpstreamChain, Failure> {
        if chain.is_empty() {
            return Err(Failure::new(
                Stage::Proxy,
                Class::Usage,
                "an upstream chain needs one hop or more",
            ));
        }
        Ok(UpstreamChain { chain })
    }

    /// A chain of the specs of `-x` (`socks5://HOST:PORT`, `unix:/PATH`,
    /// `http://...`, `tailscale:/PATH`, `direct`).
    pub fn parse(specs: &[&str]) -> anyhow::Result<UpstreamChain> {
        let chain = specs
            .iter()
            .map(|s| Proxy::parse(s))
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(UpstreamChain::new(chain)?)
    }
}

/// The word of one hop in a label, with no credentials.
fn hop_label(p: &Proxy) -> String {
    match p.kind {
        ProxyKind::Direct => "direct".into(),
        ProxyKind::Tailscale => format!("tailscale:{}", p.unix_path.as_deref().unwrap_or("")),
        ProxyKind::Socks5 => format!("socks5://{}", p.endpoint()),
        ProxyKind::Http => format!("http://{}", p.endpoint()),
        ProxyKind::Https => p.shown(),
    }
}

impl Dial for UpstreamChain {
    fn label(&self) -> String {
        self.chain
            .iter()
            .map(hop_label)
            .collect::<Vec<_>>()
            .join(" -> ")
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let to = target.to_string();
            let what = format!("{to} through {}", self.label());
            let io = before(deadline, &what, async {
                upstream::connect_upstream_async(&self.chain, &to)
                    .await
                    .map_err(|e| {
                        Failure::caused(Stage::Proxy, Class::Unavailable, format!("{e:#}"), e)
                    })
            })
            .await?;
            Ok(Connected::new(Box::new(io)))
        })
    }

    /// True when the first hop is a proxy or the tailnet: the name of the
    /// target goes to it.
    fn names_inside(&self) -> bool {
        self.chain[0].kind != ProxyKind::Direct
    }
}

/// A way out through a running `tailscaled`: TCP to the tailnet. The
/// daemon resolves MagicDNS names.
pub struct Tailnet {
    dialer: tailscale::Dialer,
}

impl Tailnet {
    /// A dialer that uses the LocalAPI socket at `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Tailnet {
        Tailnet {
            dialer: tailscale::Dialer::new(socket),
        }
    }
}

impl Dial for Tailnet {
    fn label(&self) -> String {
        format!("tailscale:{}", self.dialer.socket().display())
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let what = format!("tailnet TCP to {target}");
            let conn = before(deadline, &what, async {
                self.dialer
                    .dial(&target.host(), target.port())
                    .await
                    .map_err(|e| Failure::io(Stage::Connect, what.clone(), e))
            })
            .await?;
            Ok(Connected::new(Box::new(conn)))
        })
    }

    fn names_inside(&self) -> bool {
        true
    }
}

/// A rule of `podnet pod -r` (`domain:NAME`, `domain:.NAME`, `cidr:NET`,
/// `cidr:@FILE`) as a [`Matcher`] of `Rules` (T-058). A `domain:` rule
/// matches a name only; a `cidr:` rule matches an address only.
pub struct PodRule {
    spec: String,
    rule: RuleMatch,
    /// The address of a `domain:` rule that names one: a target with an address is
    /// never a name.
    address: Option<IpAddr>,
    place: Option<Place>,
}

fn address_of(rule: &RuleMatch) -> Option<IpAddr> {
    match rule {
        RuleMatch::Domain(name) => match podnet_netns::host::read(name.trim_start_matches('.')) {
            Ok(podnet_netns::host::Host::Ip(ip)) => Some(ip.to_canonical()),
            _ => None,
        },
        _ => None,
    }
}

impl PodRule {
    /// [`PodRule::parse`] for a rule that a user wrote: an address in a spelling that
    /// no flow has is an error ([`podnet_netns::host::check_rule`]).
    pub fn read(spec: &str) -> anyhow::Result<PodRule> {
        podnet_netns::host::check_rule(spec).map_err(anyhow::Error::msg)?;
        PodRule::parse(spec)
    }

    /// Parse `spec` as `podnet pod -r` does.
    pub fn parse(spec: &str) -> anyhow::Result<PodRule> {
        Ok(PodRule::of(spec, RuleMatch::parse(spec)?))
    }

    /// The rule `rule` with the text `spec`: a `cidr:@FILE` whose prefixes
    /// the caller has.
    pub fn of(spec: &str, rule: RuleMatch) -> PodRule {
        PodRule {
            spec: spec.to_string(),
            address: address_of(&rule),
            rule,
            place: None,
        }
    }

    /// The rule at its place in a file.
    pub fn at(self, line: Option<usize>, way: &str) -> PodRule {
        let way = way.to_string();
        PodRule {
            place: Some(Place { line, way }),
            ..self
        }
    }

    /// The text of the rule.
    pub fn spec(&self) -> &str {
        &self.spec
    }
}

impl PodRule {
    fn is_address(&self, addr: &std::net::SocketAddr) -> bool {
        self.address
            .is_some_and(|ip| ip == addr.ip().to_canonical())
    }

    /// The matcher, for the lint of shadowed rules.
    pub fn matcher(&self) -> &RuleMatch {
        &self.rule
    }
}

impl Matcher for PodRule {
    fn label(&self) -> String {
        self.spec.clone()
    }

    fn matches(&self, target: &Target) -> bool {
        match target {
            Target::Name { host, port } => self.rule.matches(host, None, Some(*port)),
            Target::Addr(addr) => {
                self.is_address(addr)
                    || self
                        .rule
                        .matches(&addr.ip().to_string(), Some(addr.ip()), Some(addr.port()))
            }
        }
    }

    fn matches_some_port(&self, target: &Target) -> bool {
        let Target::Name { host, .. } = target else {
            return self.matches(target);
        };
        match &self.rule {
            RuleMatch::Port(_, _) => true,
            RuleMatch::Tcp(_, port) => self.rule.matches(host, None, Some(*port)),
            _ => self.matches(target),
        }
    }

    fn of_addresses(&self) -> bool {
        self.address.is_some() || self.rule.takes_addresses()
    }

    fn scope(&self) -> Option<Scope> {
        Some(match &self.rule {
            RuleMatch::Domain(name) => match self.address {
                Some(ip) => Scope::Nets(vec![(ip, if ip.is_ipv4() { 32 } else { 128 })]),
                None => Scope::Name(name.clone(), None),
            },
            RuleMatch::Cidr(nets) => {
                Scope::Nets(nets.iter().map(|net| (net.addr, net.prefix)).collect())
            }
            RuleMatch::Port(first, last) => Scope::Ports(*first, *last),
            RuleMatch::Tcp(TcpHost::Name(name), port) => Scope::Name(name.clone(), Some(*port)),
            // The rule of an IPv4-mapped address matches the IPv4 address.
            RuleMatch::Tcp(TcpHost::Ip(ip), port) => Scope::Address(ip.to_canonical(), *port),
        })
    }

    fn place(&self) -> Option<Place> {
        self.place.clone()
    }

    /// A datagram flow has no port for the rules (T-328).
    fn matches_datagram(&self, target: &Target) -> bool {
        match target {
            Target::Name { host, .. } => self.rule.matches(host, None, None),
            Target::Addr(addr) => {
                let ip = addr.ip();
                self.is_address(addr) || self.rule.matches(&ip.to_string(), Some(ip), None)
            }
        }
    }
}

#[cfg(test)]
mod tests;
