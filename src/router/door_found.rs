//! The `reject` rules of a door after the lookup of a name. A way that resolves a
//! name on this host (or with an entry of `resolvers`) gives the router the addresses
//! before the dial. Each address meets the rules of addresses as a connect to it: a
//! refused one is left out, and the dial goes to the checked ones only
//! ([`super::guest::guard`], the path of a guest flow). The way stays the one that the
//! rules chose for the name. A door with no such `reject` dials as before.

use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use tokio::time::Instant;

use super::guest::guard::{Flow, Guard};
use super::guest::policy::Policy;
use super::opens::flows::Mark;
use super::rules_layers::Layers;
use crate::network::{BoxFuture, Connected, Datagrams, Dial, Failure, Target};

/// The resolver of a door: the chain of the process, unless a test sets another.
pub type Resolver = Arc<OnceLock<Arc<dyn pod_core::Resolve>>>;

pub struct Found {
    inner: Arc<dyn Dial>,
    layers: Arc<Layers>,
    policy: Arc<Policy>,
    resolve: Resolver,
}

/// The dial of a door over its `layers`.
pub fn wrap(layers: &Arc<Layers>, resolve: &Resolver) -> Arc<dyn Dial> {
    let inner = layers.dial();
    if layers.rules().is_none() && layers.user().is_none() {
        return inner;
    }
    Arc::new(Found {
        inner,
        layers: layers.clone(),
        policy: Arc::new(Policy::door()),
        resolve: resolve.clone(),
    })
}

impl Found {
    /// The guard of a flow to a name, when a rule refuses addresses.
    fn guard(&self, target: &Target, datagram: bool) -> Option<Guard> {
        let named = matches!(target, Target::Name { .. });
        (named && self.layers.refuses_addresses()).then(|| Guard {
            policy: self.policy.clone(),
            resolve: (self.resolve)
                .get_or_init(|| crate::egress::resolver() as Arc<dyn pod_core::Resolve>)
                .clone(),
            flow: Flow {
                way: self.layers.via_way().clone(),
                opened: false,
                named: false,
                datagram,
                layers: self.layers.clone(),
                changes: 0,
                mark: Mark::default(),
                name: Some(target.clone()),
            },
        })
    }
}

impl Dial for Found {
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
        let work = self.inner.dial(target, deadline);
        match self.guard(target, false) {
            Some(guard) => Box::pin(guard.scope(work)),
            None => work,
        }
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        let work = self.inner.dial_http(target, deadline);
        match self.guard(target, false) {
            Some(guard) => Box::pin(guard.scope(work)),
            None => work,
        }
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

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        let work = self.inner.datagrams_to(target);
        match self.guard(target, true) {
            Some(guard) => Box::pin(guard.scope(work)),
            None => work,
        }
    }
}

#[cfg(test)]
#[path = "door_found_tests.rs"]
mod tests;
