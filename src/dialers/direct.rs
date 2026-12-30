//! The direct way out: TCP from this host with no proxy, and the UDP socket
//! of the system.

use std::net::SocketAddr;
use std::os::fd::AsRawFd as _;
use std::sync::Arc;

use tokio::time::Instant;

use crate::network::{
    BoxFuture, Connected, Datagrams, Dial, Failure, Stage, SystemDatagrams, Target,
};

/// TCP with no proxy ([`crate::egress::dial_direct`]: the resolver chain of
/// podnet, and the race of the addresses), and UDP on an IPv4 socket of
/// the system. The TCP socket has a keepalive: a far side that vanished ends
/// its flow after 15 min of silence (T-990).
#[derive(Clone, Copy, Debug, Default)]
pub struct Direct;

impl Dial for Direct {
    fn label(&self) -> String {
        "direct".to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let limit = deadline.saturating_duration_since(Instant::now());
            let stream = crate::egress::dial_direct(&target.host(), target.port(), limit)
                .await
                .map_err(|e| super::failure(e, Stage::Connect))?;
            podnet_netns::flows::keepalive(stream.as_raw_fd());
            let peer = stream.peer_addr().ok();
            let local = stream.local_addr().ok();
            Ok(Connected {
                io: Box::new(podnet_netns::flows::hold(stream)),
                peer,
                local,
                reset: None,
            })
        })
    }

    /// A UDP socket of the system on an IPv4 address and any port. The
    /// [`SystemDatagrams`] of `pod-core` sends to the address as it is, so
    /// a socket of one family sends to that family only.
    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            let any = SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, 0));
            let socket = SystemDatagrams::bind(any)
                .await
                .map_err(|e| Failure::io(Stage::Connect, format!("a UDP socket on {any}"), e))?;
            Ok(
                Arc::new(crate::egress::CheckedDatagrams::new(Arc::new(socket)))
                    as Arc<dyn Datagrams>,
            )
        })
    }
}
