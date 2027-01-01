//! The relay as a way out: TCP to a name or to an IPv4 address through the
//! WebSocket relay ([`Relay::connect`], [`Relay::connect_name`]).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use pod_core::Resolve;
use tokio::time::Instant;

use crate::network::{BoxFuture, Class, Connected, Dial, Failure, Stage, Target};
use crate::ws_relay::Relay;

/// The addresses that the user pinned for a name.
type Pins = dyn Fn(&str) -> Vec<IpAddr> + Send + Sync;

/// TCP through the relay. The relay takes a name or an IPv4 address, and a
/// port. UDP gives the default error.
///
/// A name goes to the relay as a name (T-965): an address of this host can be
/// one that only this host knows (a fake address of 198.18.0.0/15). Two cases
/// use an address of this host:
///
/// * the user pinned the name (`--resolve`): the pin goes, and no name;
/// * the relay answers that it does not connect to the name (a name of the
///   hosts file, a relay that takes addresses only, a name with a character
///   that the road does not take): the dialer resolves the name here and tries
///   its IPv4 addresses in their order, before the same deadline. A relay that
///   is not reached, or that refuses the token, gets no address.
///
/// [`Dial::names_inside`] stays false. A caller that must check each address
/// (the guard of a guest flow, the key `resolvers`) resolves the name itself
/// and gives addresses.
pub struct RelayDialer {
    relay: Arc<Relay>,
    resolve: Arc<dyn Resolve>,
    pins: Arc<Pins>,
}

impl RelayDialer {
    /// A dialer through `relay`, which resolves names with `resolve` when it
    /// must, and has no pins.
    pub fn new(relay: Arc<Relay>, resolve: Arc<dyn Resolve>) -> RelayDialer {
        RelayDialer {
            relay,
            resolve,
            pins: Arc::new(|_| Vec::new()),
        }
    }

    /// This dialer with the pins of the user: `pins` gives the addresses of a
    /// name, none for a name with no pin.
    pub fn with_pins(
        mut self,
        pins: impl Fn(&str) -> Vec<IpAddr> + Send + Sync + 'static,
    ) -> RelayDialer {
        self.pins = Arc::new(pins);
        self
    }

    /// A dialer through `relay` with the resolver chain and the pins of the
    /// process ([`crate::egress::resolver`], `--resolve`).
    pub fn of_process(relay: Arc<Relay>) -> RelayDialer {
        RelayDialer::new(relay, crate::egress::resolver()).with_pins(crate::resolve::pins_in_force)
    }

    /// Connect to the IPv4 addresses of `addrs`, in their order.
    async fn to_addrs(
        &self,
        host: &str,
        addrs: Vec<SocketAddr>,
        deadline: Instant,
    ) -> Result<Connected, Failure> {
        let v4: Vec<SocketAddr> = addrs.into_iter().filter(SocketAddr::is_ipv4).collect();
        if v4.is_empty() {
            return Err(Failure::new(
                Stage::Dns,
                Class::NotFound,
                format!("{host} has no IPv4 address, and the relay has no IPv6 egress"),
            ));
        }
        self.dial_addrs(host, &v4, deadline).await
    }
}

impl Dial for RelayDialer {
    fn label(&self) -> String {
        format!("relay {}", self.relay.url())
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let limit = deadline.saturating_duration_since(Instant::now());
            let (host, port) = match target {
                Target::Addr(addr) => {
                    let io = self
                        .relay
                        .connect(*addr, limit)
                        .await
                        .map_err(|e| super::failure(e, Stage::Relay))?;
                    return Ok(Connected {
                        io: Box::new(io),
                        peer: Some(*addr),
                        local: None,
                        reset: None,
                    });
                }
                Target::Name { host, port } => (host, *port),
            };
            let pins = (self.pins)(host);
            if !pins.is_empty() {
                let addrs = pins.iter().map(|ip| SocketAddr::new(*ip, port)).collect();
                let addrs = crate::egress::screen::screened(host, port, addrs)?;
                return self.to_addrs(host, addrs, deadline).await;
            }
            let (refused, of_target) = match self.relay.connect_name(host, port, limit).await {
                Ok(io) => return Ok(Connected::new(Box::new(io))),
                Err(e) => (super::failure(e.error, Stage::Relay), e.of_target),
            };
            if !of_target || Instant::now() >= deadline {
                return Err(refused);
            }
            tracing::debug!("{host}: the relay did not connect to the name; an address goes next");
            let here = async {
                let addrs = self.resolve.resolve(host, port, deadline).await?;
                let addrs = crate::egress::screen::screened(host, port, addrs)?;
                self.to_addrs(host, addrs, deadline).await
            };
            // The refusal of the name is the cause of the dial; the reason of
            // the second way follows it.
            let also = match tokio::time::timeout_at(deadline, here).await {
                Ok(Ok(connected)) => return Ok(connected),
                Ok(Err(e)) => e.text().to_string(),
                Err(_) => "no answer in time".to_string(),
            };
            let text = format!("{}; with an address of this host: {also}", refused.text());
            Err(Failure::new(refused.stage, refused.class, text))
        })
    }
}
