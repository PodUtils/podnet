//! The egress policy of the process in front of a network (T-992).
//!
//! A network opens a connection to its own far end (a relay, a proxy, a
//! server), and the dial of that connection asks the policy for the far end.
//! The policy must also decide for the target behind it: a rule that refuses a
//! host holds on each way.

use std::net::SocketAddr;
use std::sync::Arc;

use tokio::time::Instant;

use crate::egress::CheckedDatagrams;
use crate::network::{
    Addressing, BoxFuture, Class, Connected, Datagrams, Dial, Failure, Link, Stage, Target, Way,
};
use crate::policy::{permit, permit_failure};

/// `link`, whose dialer asks the policy of the process for each target. With
/// no policy, and for a way that meets a peer (it has no target), the link
/// stays as it is.
pub(super) fn link(mut link: Link) -> Link {
    if crate::policy::installed().is_some() {
        link.way = link.way.map(|way| match way.addressing {
            Addressing::Destination => Way::destination(Arc::new(Asked(way.dial))),
            Addressing::Peer => way,
        });
    }
    link
}

struct Asked(Arc<dyn Dial>);

impl Asked {
    fn ask(target: &Target) -> Result<(), Failure> {
        permit_failure(&target.host(), target.port())
    }
}

impl Dial for Asked {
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
        Box::pin(async move {
            Asked::ask(target)?;
            self.0.dial(target, deadline).await
        })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            Asked::ask(target)?;
            self.0.dial_http(target, deadline).await
        })
    }

    /// The caller resolved `host`: the policy decides for the name, as in
    /// [`crate::egress::dial_direct`].
    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            if let Some(addr) = addrs.first() {
                permit_failure(host, addr.port())?;
            }
            self.0.dial_addrs(host, addrs, deadline).await
        })
    }

    fn names_inside(&self) -> bool {
        self.0.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.0.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            let inner = self.0.datagrams().await?;
            Ok(Arc::new(CheckedDatagrams::new(inner)) as Arc<dyn Datagrams>)
        })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            permit(&target.host(), target.port())
                .map_err(|e| Failure::new(Stage::Connect, Class::Policy, e.reason))?;
            self.0.datagrams_to(target).await
        })
    }
}
