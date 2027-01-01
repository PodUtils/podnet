//! The check of the addresses of a name after a way looked it up ([`FlowScreen`]).
//! A flow of the router has rules and blocks for addresses. Most ways get the
//! address of a name from the router, which checked it. But a way can also look a name
//! up itself: a `socks5h://` proxy that takes no names (reply 8) gets an address of
//! this host, the relay that cannot connect to a name gets one, and WARP asks the
//! resolver in its tunnel. Each such lookup asks the check of the flow that runs.
//!
//! The check is of the target of the flow only: the same dialers connect to the
//! servers of the networks, which can have a private address (T-747).

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use pod_core::{Class, Failure, Stage};

tokio::task_local! {
    static SCREEN: FlowScreen;
}

/// Why an address must not get the flow; `None`: it can.
pub type Check = Arc<dyn Fn(SocketAddr) -> Option<String> + Send + Sync>;

/// The check of the flow to one name.
#[derive(Clone)]
pub struct FlowScreen {
    host: String,
    port: u16,
    check: Check,
}

impl FlowScreen {
    pub fn new(host: &str, port: u16, check: Check) -> FlowScreen {
        FlowScreen {
            host: host.to_string(),
            port,
            check,
        }
    }

    /// Run `work`, the dial of the flow.
    pub async fn scope<F: Future>(self, work: F) -> F::Output {
        SCREEN.scope(self, work).await
    }

    /// The check of the flow that runs, when `host` and `port` are its target.
    pub fn of(host: &str, port: u16) -> Option<FlowScreen> {
        let same = |s: &FlowScreen| s.port == port && s.host.eq_ignore_ascii_case(host);
        let found = SCREEN.try_with(|s| same(s).then(|| s.clone()));
        found.ok().flatten()
    }
}

impl pod_proxy::Screen for FlowScreen {
    fn check(&self, ip: IpAddr) -> Option<String> {
        (self.check)(SocketAddr::new(ip, self.port))
    }
}

/// The addresses of `found`, which a way looked up for `host`, that can get the flow.
/// An error when it refuses each of them.
pub fn screened(host: &str, port: u16, found: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, Failure> {
    let Some(screen) = FlowScreen::of(host, port) else {
        return Ok(found);
    };
    let mut refused = Vec::new();
    let mut keep = Vec::new();
    for addr in found {
        match (screen.check)(addr) {
            Some(why) => refused.push(why),
            None => keep.push(addr),
        }
    }
    match keep.is_empty() && !refused.is_empty() {
        true => Err(Failure::new(
            Stage::Connect,
            Class::Policy,
            refused.join("; "),
        )),
        false => Ok(keep),
    }
}
