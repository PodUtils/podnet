//! The ways of an optional network that is not up: its fallback, and the
//! refusal of `reject`.
//!
//! A TCP flow that opened on the fallback stays there. A UDP flow of a guest
//! has no end of its own (a keepalive holds it for days): when the network
//! comes up, its socket on the fallback ends, and the next datagram of the
//! guest opens a socket on the network. The guest keeps its addresses. A UDP
//! association of a door keeps its socket: its end is the end of the
//! connection of the client.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::time::Instant;

use super::REJECT;
use crate::network::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Life, Stage, Target};

tokio::task_local! {
    static MOVES: ();
}

/// Open the socket of a flow that opens again when its socket ends.
pub(in crate::router) async fn moves<F: Future>(open: F) -> F::Output {
    MOVES.scope((), open).await
}

/// The way of the fallback for one time in which the network is not up.
pub(super) struct Fallback {
    pub inner: Arc<dyn Dial>,
    /// The sockets that end when the network comes up.
    pub life: Arc<Life>,
}

impl Fallback {
    fn socket(&self, socket: Arc<dyn Datagrams>) -> Arc<dyn Datagrams> {
        match MOVES.try_with(|()| ()) {
            Ok(()) => self.life.socket(socket),
            Err(_) => socket,
        }
    }
}

impl Dial for Fallback {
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
        self.inner.dial(target, deadline)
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
        Box::pin(async move { Ok(self.socket(self.inner.datagrams().await?)) })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let (socket, addrs) = self.inner.datagrams_to(target).await?;
            Ok((self.socket(socket), addrs))
        })
    }
}

/// A way that refuses each flow, as a rule with `reject` does.
pub(super) struct Reject(pub String);

impl Reject {
    fn refusal(&self, what: &str) -> Failure {
        let text = format!("the network {} is not up: {what} is refused", self.0);
        Failure::new(Stage::Connect, Class::Policy, text)
    }
}

impl Dial for Reject {
    fn label(&self) -> String {
        REJECT.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { Err(self.refusal(&target.to_string())) })
    }

    /// True: the refusal needs no address of the name.
    fn names_inside(&self) -> bool {
        true
    }

    /// True: a UDP flow gets the refusal of a policy, not the error of a way
    /// with no UDP.
    fn carries_udp(&self) -> bool {
        true
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Err(self.refusal("a UDP flow")) })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move { Err(self.refusal(&target.to_string())) })
    }
}
