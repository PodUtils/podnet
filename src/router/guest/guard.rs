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
//! `socks5h://`, `https://`, `warp`, `wg:FILE`, the roads) gets the name.
//!
//! The guard of a flow is task-local: a door of the router has no guest
//! policy, and its flows pass. The screen of `pod_proxy::Dialer`
//! (`with_screen`) does not replace it (T-747): the screen is one for each
//! dialer, the policy is one for each guest, and the dialer of the process
//! also dials the server of a network (a relay, a TURN server) in the task
//! of a guest flow.

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use tokio::time::Instant;

use super::policy::Policy;
use crate::egress::ProxyKind;
use crate::network::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target};
use pod_core::Resolve;
use podnet_netns::flows;

tokio::task_local! {
    static GUARD: Guard;
}

/// The policy of the guest of a flow, and the resolver of the router.
#[derive(Clone)]
pub struct Guard {
    pub policy: Arc<Policy>,
    pub resolve: Arc<dyn Resolve>,
}

impl Guard {
    /// Run `work` (the dial of one guest flow) with this guard.
    pub async fn scope<F: Future>(self, work: F) -> F::Output {
        GUARD.scope(self, work).await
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
        for addr in addrs {
            match self.policy.resolved(host, addr) {
                Ok(()) => passed.push(addr),
                Err(e) => refused.push(e.text().to_string()),
            }
        }
        passed.sort_by_key(|a| a.is_ipv6());
        if passed.is_empty() && !refused.is_empty() {
            let text = refused.join("; ");
            tracing::warn!(kind = "route.guest", "{text}");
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
        }),
    }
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
}

impl Guarded {
    fn here(&self, host: &str, port: u16) -> bool {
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
                (Target::Name { host, port }, Some(guard)) if self.here(host, *port) => {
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
        self.inner.dial_http(target, deadline)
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
                (Target::Name { host, port }, Some(guard)) if self.here(host, *port) => {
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
