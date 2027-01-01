//! The check of each address that the router resolves for a guest flow
//! (T-654). With `dns: fake`, a TCP flow of a guest goes out as its name. A
//! network that resolves the name on this host (`direct`, `turn`,
//! `socks5://`, and `process` when the target goes direct or through a
//! `socks5://` proxy) would dial the address that it gets, which the policy
//! of the guest did not see. The network `relay` takes a name of a door
//! (T-965), and is checked here as those: a name of a guest that goes out as
//! a name would skip the check. So, inside the dial of a guest flow, the router
//! resolves the name itself with the resolver chain of podnet (the pins of
//! `--resolve` apply), checks each address with the policy of the guest (the
//! nets of the guests and the default blocks), and dials the checked
//! addresses only. The TLS of the guest is end to end: only the TCP target
//! changes. A network whose far end resolves the name (`http://`,
//! `socks5h://`, `https://`, the roads) gets the name. WARP and a network with a DNS
//! server of its own ask it here, and its answer gets the same check.
//!
//! The guard of a flow is task-local: a door of the router has no guest
//! policy, and its flows pass, unless its rules refuse addresses
//! ([`crate::router::door_found`]). A way can also look a name up after that, in its
//! own dial: such a lookup asks the guard of the flow through
//! [`crate::egress::screen`], for the target of the flow only. The dialer of the
//! process also dials the server of a network (a relay, a TURN server) in the task of
//! a flow, and a server can have a private address (T-747).

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use tokio::time::Instant;

use super::choice::Turn;
use super::policy::Policy;
use super::RouterGuest;
use crate::egress::screen::FlowScreen;
use crate::egress::ProxyKind;
use crate::network::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target, Way};
use crate::router::opens::flows::{Mark, Went};
use crate::router::rules_layers::Layers;
use pod_core::Resolve;
use podnet_netns::flows;

tokio::task_local! {
    static GUARD: Guard;
}

/// The one choice of a way for a flow of a guest.
#[derive(Clone)]
pub struct Flow {
    pub way: Way,
    /// A rule opened the address of the flow ([`crate::router::opens`]).
    pub opened: bool,
    /// A rule names the name of the flow: its address can be one that another
    /// rule opens with the same way.
    pub named: bool,
    pub datagram: bool,
    pub layers: Arc<Layers>,
    /// [`Turn::changes`].
    pub changes: u64,
    /// The place of the flow in the list of the flows that a rule opened.
    pub mark: Mark,
    /// The target of the flow, when it is a name.
    pub name: Option<Target>,
}

impl Flow {
    /// True when an address that the name of this flow gave is open: the user
    /// named the name, the rule that decides for the address opens it, and both
    /// have one way. So a name server that answers with a private address
    /// (DNS rebinding) opens nothing for a name that no rule has.
    fn opens(&self, ip: Ipv4Addr, port: u16) -> bool {
        self.named
            && self
                .layers
                .opening(ip, port, self.datagram)
                .is_some_and(|way| Arc::ptr_eq(&way.dial, &self.way.dial))
    }

    /// The dial to `target` begins: a flow to an address that a rule opened is in
    /// the list from now.
    pub fn begins(&self, target: &Target) {
        if let (true, Target::Addr(SocketAddr::V4(at))) = (self.opened, target) {
            self.hold(None, vec![*at.ip()], at.port());
        }
    }

    /// A rule opened the addresses `ips` for this flow.
    fn hold(&self, name: Option<Target>, ips: Vec<Ipv4Addr>, port: u16) {
        if self.mark.get().is_some() {
            return;
        }
        let went = Went {
            name,
            ips,
            port,
            datagram: self.datagram,
            way: self.way.clone(),
        };
        if let Some(held) = self.layers.hold(went) {
            let _ = self.mark.set(held);
        }
    }
}

/// The policy of the guest of a flow, the resolver of the router and the
/// choice of its way.
#[derive(Clone)]
pub struct Guard {
    pub policy: Arc<Policy>,
    pub resolve: Arc<dyn Resolve>,
    pub flow: Flow,
}

impl Turn {
    /// The way for a flow to `target`, chosen one time: the dial and the guard
    /// of its addresses use this choice.
    pub fn flow(&self, target: &Target, datagram: bool) -> Result<Flow, Failure> {
        let (way, named) = self.layers.choose(target, datagram)?;
        Ok(Flow {
            way,
            opened: false,
            named,
            datagram,
            layers: self.layers.clone(),
            changes: self.changes,
            mark: Mark::default(),
            name: Some(target.clone()).filter(|t| matches!(t, Target::Name { .. })),
        })
    }

    /// The flow to an address that a rule opened with `way`.
    pub fn opened(&self, way: Way, datagram: bool) -> Flow {
        Flow {
            way,
            opened: true,
            named: false,
            datagram,
            layers: self.layers.clone(),
            changes: self.changes,
            mark: Mark::default(),
            name: None,
        }
    }
}

impl RouterGuest {
    /// [`Turn::flow`] with the rules of now.
    pub fn flow(&self, target: &Target, datagram: bool) -> Result<Flow, Failure> {
        self.turn().flow(target, datagram)
    }

    /// [`Turn::opened`] with the rules of now.
    pub fn opened(&self, way: Way, datagram: bool) -> Flow {
        self.turn().opened(way, datagram)
    }
}

/// Run `work`, the dial of a flow to `target` on the fallback of an optional
/// network. An address that a rule opened takes no fallback, and a name does not
/// reach such an address there: the rule names another way, and on the fallback
/// the same address can be a machine beside the host.
pub async fn on_fallback<T>(
    target: Option<&Target>,
    work: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Failure> {
    let guard = Guard::current().filter(|guard| guard.flow.opened || guard.flow.named);
    let Some(mut guard) = guard else {
        return work.await;
    };
    if guard.flow.opened {
        return Err(Failure::new(
            Stage::Connect,
            Class::Policy,
            "the network is not up, and an address that a rule opened takes no fallback",
        ));
    }
    guard.flow.named = false;
    if let Some(Target::Addr(addr)) = target {
        guard.checked(&addr.ip().to_string(), vec![*addr])?;
    }
    guard.scope(work).await
}

/// [`on_fallback`] for the datagrams to a name: the addresses that the far end
/// of the fallback gave get the same check as those of this host.
pub async fn udp_on_fallback<S>(
    target: &Target,
    work: impl Future<Output = Result<(S, Vec<SocketAddr>), Failure>>,
) -> Result<(S, Vec<SocketAddr>), Failure> {
    let checked = async {
        let (socket, addrs) = work.await?;
        let addrs = match (target, Guard::current()) {
            (Target::Name { host, .. }, Some(guard)) => guard.checked(host, addrs)?,
            _ => addrs,
        };
        Ok((socket, addrs))
    };
    on_fallback(Some(target), checked).await
}

impl Guard {
    /// Run `work` (the dial of one guest flow) with this guard. A way that looks the
    /// name up itself asks the guard too ([`FlowScreen`]).
    pub async fn scope<F: Future>(self, work: F) -> F::Output {
        let Some(Target::Name { host, port }) = self.flow.name.clone() else {
            return GUARD.scope(self, work).await;
        };
        let (guard, name) = (self.clone(), host.clone());
        let check = move |addr| {
            let done = guard.checked(&name, vec![addr]);
            done.err().map(|e| e.text().to_string())
        };
        let screen = FlowScreen::new(&host, port, Arc::new(check));
        screen.scope(GUARD.scope(self, work)).await
    }

    /// The guard of the flow that runs now, if any.
    pub fn current() -> Option<Guard> {
        GUARD.try_with(Guard::clone).ok()
    }

    /// The addresses of `addrs` that the policy lets go, IPv4 first. With
    /// none, the refusal names each address and its rule.
    pub fn checked(&self, host: &str, addrs: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, Failure> {
        let mut passed = Vec::new();
        let mut refused = Vec::new();
        let mut open = Vec::new();
        let port = addrs.first().map_or(0, SocketAddr::port);
        let name = Target::Name {
            host: host.to_string(),
            port,
        };
        for addr in addrs {
            let opens = |ip, port| self.flow.opens(ip, port);
            let found = self.policy.resolved_over(host, addr, &opens);
            let found = found.and_then(|by_rule| {
                match (self.flow.layers).refuses_found(&name, addr, self.flow.datagram) {
                    None => Ok(by_rule),
                    Some(rule) => {
                        let text =
                            format!("{host}:{port} at {}: the rule {rule} refuses it", addr.ip());
                        Err(Failure::new(Stage::Connect, Class::Policy, text))
                    }
                }
            });
            match found {
                Ok(by_rule) => {
                    open.extend(by_rule);
                    passed.push(addr);
                }
                Err(e) => refused.push(e.text().to_string()),
            }
        }
        if !open.is_empty() {
            self.flow.hold(Some(name), open, port);
        }
        if !self.policy.is_door() {
            passed.sort_by_key(|a| a.is_ipv6());
        }
        if passed.is_empty() && !refused.is_empty() {
            let text = refused.join("; ");
            // A door has its own line for a dial that fails.
            if !self.policy.is_door() {
                tracing::warn!(kind = "route.guest", "{text}");
            }
            return Err(Failure::new(Stage::Connect, Class::Policy, text));
        }
        if !refused.is_empty() {
            tracing::debug!("{host}: {}", refused.join("; "));
        }
        Ok(passed)
    }

    async fn dial(
        &self,
        inner: &dyn Dial,
        host: &str,
        port: u16,
        deadline: Instant,
    ) -> Result<Connected, Failure> {
        let addrs = self.lookup(host, port, deadline).await?;
        inner.dial_addrs(host, &addrs, deadline).await
    }

    /// The addresses of `host` that the resolver of the router gives and
    /// the policy lets go, IPv4 first ([`Guard::checked`]).
    pub async fn lookup(
        &self,
        host: &str,
        port: u16,
        deadline: Instant,
    ) -> Result<Vec<SocketAddr>, Failure> {
        let addrs = self
            .resolve
            .resolve(host, port, deadline)
            .await
            .map_err(|e| {
                let absent = pod_dns::Unresolved::of_error(&e).is_some_and(|u| {
                    u.causes.iter().any(|c| {
                        c.source == pod_dns::Source::Doh
                            && c.kind == pod_dns::Kind::NoAddress
                            && (c.words.ends_with(pod_dns::NXDOMAIN)
                                || c.words.ends_with(&format!(" that {host} does not exist")))
                    })
                });
                if absent && e.class != Class::Timeout {
                    Failure::caused(
                        Stage::Dns,
                        Class::NotFound,
                        format!("{host}: {}", pod_dns::NXDOMAIN),
                        e,
                    )
                } else {
                    e
                }
            })?;
        self.checked(host, addrs)
    }
}

/// Where a network resolves the name of a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolves {
    /// On this host.
    Here,
    /// At its far end: the name goes as it is.
    Far,
    /// The way of the process: on this host when the target goes direct or
    /// through a `socks5://` proxy.
    Process,
}

/// Where the network of `spec` resolves a name. A chain resolves where its
/// top layer does.
pub fn resolves(spec: &str) -> Resolves {
    let top = spec.split(" over ").next().unwrap_or(spec).trim();
    let Ok(network) = crate::networks::parse(top) else {
        return Resolves::Far;
    };
    match crate::network::Network::scheme(&network) {
        "direct" | "relay" | "turn" => Resolves::Here,
        "process" => Resolves::Process,
        "proxy" if network.is_process_proxy() => match crate::egress::Proxy::parse_trusted(top) {
            Ok(proxy) if local_names(proxy.kind()) => Resolves::Here,
            _ => Resolves::Far,
        },
        _ => Resolves::Far,
    }
}

/// True for a proxy that takes an address: `socks5://` resolves on this host.
fn local_names(kind: ProxyKind) -> bool {
    kind == (ProxyKind::Socks5 { remote_dns: false })
}

/// `dial` of the network of `spec`, with the guard of a guest flow when the
/// network resolves on this host.
pub fn wrap(spec: &str, dial: Arc<dyn Dial>) -> Arc<dyn Dial> {
    match resolves(spec) {
        Resolves::Far => dial,
        resolves => Arc::new(Guarded {
            inner: to_target(spec, dial),
            resolves,
            relay: is_relay(spec),
        }),
    }
}

/// `dial` of a way that gives the name of a flow to a far host itself, in place of the
/// networks of `specs` that carry it (the session of a TCP split). When each of them
/// resolves on this host, the router resolves the name before, and the far host gets
/// a checked address. `None`: one of them resolves at its far end.
pub fn wrap_carried(specs: &[String], dial: Arc<dyn Dial>) -> Option<Arc<dyn Dial>> {
    let wheres: Vec<_> = specs.iter().map(|spec| resolves(spec)).collect();
    if wheres.contains(&Resolves::Far) {
        return None;
    }
    let process = wheres.contains(&Resolves::Process);
    Some(Arc::new(Guarded {
        inner: dial,
        resolves: if process {
            Resolves::Process
        } else {
            Resolves::Here
        },
        relay: specs.iter().any(|spec| is_relay(spec)),
    }))
}

fn is_relay(spec: &str) -> bool {
    spec.trim_start().starts_with("relay")
}

/// `dial` of the network of `spec`. The sockets of `direct` and `process` go to the
/// target itself (or to a proxy of the process, which takes no reset): they take
/// the reset of a flow ([`podnet_netns::flows::Cutoff`]).
pub fn to_target(spec: &str, dial: Arc<dyn Dial>) -> Arc<dyn Dial> {
    match spec.trim() {
        "direct" | "process" => Arc::new(ToTarget(dial)),
        _ => dial,
    }
}

struct ToTarget(Arc<dyn Dial>);

impl Dial for ToTarget {
    fn label(&self) -> String {
        self.0.label()
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        self.0.proxy_label(target)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(flows::to_target(self.0.dial(target, deadline)))
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(flows::to_target(self.0.dial_http(target, deadline)))
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(flows::to_target(self.0.dial_addrs(host, addrs, deadline)))
    }

    fn names_inside(&self) -> bool {
        self.0.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.0.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.0.datagrams()
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        self.0.datagrams_to(target)
    }
}

/// A way whose names resolve on this host, under the guard of the flow.
struct Guarded {
    inner: Arc<dyn Dial>,
    resolves: Resolves,
    /// The relay takes the name of a flow of a door.
    relay: bool,
}

impl Guarded {
    fn here(&self, guard: &Guard, host: &str, port: u16) -> bool {
        if self.relay && guard.policy.is_door() {
            return false;
        }
        match self.resolves {
            Resolves::Here => true,
            Resolves::Far => false,
            Resolves::Process => match crate::egress::proxy_for(host, port) {
                None => true,
                Some(proxy) => local_names(proxy.kind()),
            },
        }
    }
}

impl Dial for Guarded {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        self.inner.proxy_label(target)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            match (target, Guard::current()) {
                (Target::Name { host, port }, Some(guard)) if self.here(&guard, host, *port) => {
                    guard.dial(&*self.inner, host, *port, deadline).await
                }
                _ => self.inner.dial(target, deadline).await,
            }
        })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            match (target, Guard::current()) {
                (Target::Name { host, port }, Some(guard)) if self.here(&guard, host, *port) => {
                    guard.dial(&*self.inner, host, *port, deadline).await
                }
                _ => self.inner.dial_http(target, deadline).await,
            }
        })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.inner.dial_addrs(host, addrs, deadline)
    }

    fn names_inside(&self) -> bool {
        self.inner.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.inner.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.inner.datagrams()
    }

    /// A UDP flow to a name that resolves on this host: the router
    /// resolves it and checks each address, as for a TCP flow. The socket
    /// opens first ([`socket_first`]).
    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            match (target, Guard::current()) {
                (Target::Name { host, port }, Some(guard)) if self.here(&guard, host, *port) => {
                    let socket = socket_first(&*self.inner).await?;
                    let deadline = Instant::now() + super::DIAL_TIMEOUT;
                    let addrs = guard.lookup(host, *port, deadline).await?;
                    Ok((socket, addrs))
                }
                _ => self.inner.datagrams_to(target).await,
            }
        })
    }
}

/// The socket of a UDP flow to a name, before the lookup of the name: a
/// way that carries no UDP (it says so, or it learns it at the open) fails
/// with [`Class::Unsupported`] (ICMP code 3), and no resolver gets the
/// name.
pub async fn socket_first(inner: &dyn Dial) -> Result<Arc<dyn Datagrams>, Failure> {
    if !inner.carries_udp() {
        let text = format!("{} carries no UDP", inner.label());
        return Err(Failure::new(Stage::Connect, Class::Unsupported, text));
    }
    inner.datagrams().await
}

/// The check of the addresses that `Resolving` got for `host` at the far
/// end of a network (the key `resolvers`), under the guard of the flow.
pub fn check_far(host: &str, port: u16, ips: Vec<IpAddr>) -> Result<Vec<IpAddr>, Failure> {
    let Some(guard) = Guard::current() else {
        return Ok(ips);
    };
    let addrs = ips
        .into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect();
    Ok(guard
        .checked(host, addrs)?
        .into_iter()
        .map(|a| a.ip())
        .collect())
}
