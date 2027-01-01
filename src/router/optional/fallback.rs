//! The ways of an optional network that is not up: its fallback, and the
//! refusal of `reject`.
//!
//! A TCP flow that opened on the fallback stays there. A UDP flow of a guest
//! has no end of its own (a keepalive holds it for days): when the network
//! comes up, its socket on the fallback ends, and the next datagram of the
//! guest opens a socket on the network. The guest keeps its addresses. A UDP
//! association of a door keeps its socket: its end is the end of the
//! connection of the client.
//!
//! The dial that meets the loss of the network takes the fallback too
//! ([`Own`]).

use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::{Arc, MutexGuard, Weak};

use tokio::time::Instant;

use super::{Optional, Optionals, Other, State, REJECT};
use crate::network::{
    BoxFuture, Class, Connected, Datagrams, Dial, Failure, Life, Stage, Target, Way,
};
use crate::router::carry::{fell, strict};
use crate::router::guest::guard::{on_fallback, udp_on_fallback, Guard};

tokio::task_local! {
    static MOVES: ();
}

/// Open the socket of a flow that opens again when its socket ends.
pub(in crate::router) async fn moves<F: Future>(open: F) -> F::Output {
    MOVES.scope((), open).await
}

/// The way of the fallback for one time in which the network is not up.
pub(super) struct Fallback {
    /// The network that gives its flows to the fallback.
    pub of: String,
    pub inner: Arc<dyn Dial>,
    /// The sockets that end when the network comes up.
    pub life: Arc<Life>,
}

impl Fallback {
    /// The refusal of a flow whose guest or door has `fallback: reject`. Each dial
    /// asks here first, so no other code has to know the key.
    fn refuse(&self, what: &str) -> Result<(), Failure> {
        match strict() {
            true => Err(Reject(self.of.clone()).refusal(what)),
            false => Ok(()),
        }
    }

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
        Box::pin(async move {
            self.refuse(&target.to_string())?;
            let work = on_fallback(Some(target), self.inner.dial(target, deadline));
            fell(&self.of, work).await
        })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            self.refuse(&target.to_string())?;
            let work = on_fallback(Some(target), self.inner.dial_http(target, deadline));
            fell(&self.of, work).await
        })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            self.refuse(host)?;
            let work = on_fallback(None, async move {
                // The check of the addresses was for the way of the network.
                let checked = match Guard::current() {
                    Some(guard) => Some(guard.checked(host, addrs.to_vec())?),
                    None => None,
                };
                let addrs = checked.as_deref().unwrap_or(addrs);
                self.inner.dial_addrs(host, addrs, deadline).await
            });
            fell(&self.of, work).await
        })
    }

    /// True for a flow that is refused, as in [`Reject`].
    fn names_inside(&self) -> bool {
        strict() || self.inner.names_inside()
    }

    fn carries_udp(&self) -> bool {
        strict() || self.inner.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            self.refuse("a UDP flow")?;
            let work = on_fallback(None, self.inner.datagrams());
            Ok(self.socket(fell(&self.of, work).await?))
        })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            self.refuse(&target.to_string())?;
            let work = udp_on_fallback(target, self.inner.datagrams_to(target));
            let (socket, addrs) = fell(&self.of, work).await?;
            Ok((self.socket(socket), addrs))
        })
    }
}

impl Optional {
    fn other(&self) -> MutexGuard<'_, Other> {
        self.other.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The name of the fallback, or [`REJECT`].
    pub fn fallback(&self) -> String {
        self.other().name.clone()
    }

    /// The way of the fallback, or the refusal.
    pub(super) fn other_dial(&self) -> Arc<dyn Dial> {
        self.other().dial.clone()
    }

    /// Give the network the fallback `name` of the `ways`. New flows take it at once
    /// while the network is away.
    pub(in crate::router) fn set_fallback(
        &self,
        name: &str,
        ways: &HashMap<String, Way>,
        all: &Optionals,
    ) {
        let dial: Arc<dyn Dial> = match ways.get(name).filter(|_| name != REJECT) {
            Some(way) => way.dial.clone(),
            None => Arc::new(Reject(self.name.clone())),
        };
        *self.other() = Other {
            name: name.to_string(),
            dial: dial.clone(),
            next: all.get(name).cloned(),
        };
        self.out.relabel(super::label(&self.name, name));
        let mut record = self.record();
        if record.state != State::Up || record.suspect {
            self.fall_back(&mut record, &dial);
        }
    }

    /// Whether the way takes a flow now, by itself or by its fallback.
    pub(super) fn open(&self, strict: bool) -> bool {
        if self.takes() || self.opens(&self.record()) {
            return true;
        }
        let (refuses, next) = {
            let other = self.other();
            (strict || other.name == REJECT, other.next.clone())
        };
        !refuses && next.is_none_or(|next| next.open(false))
    }
}

/// The way of the network while it is up. The dial of a new flow that fails
/// because the network was lost meanwhile goes to the fallback, one time: the
/// flow sent no byte yet (T-995). The dial of the fallback has its own guard
/// and resolver.
///
/// A dial that ran into the `dial_timeout` of the network does not say who is
/// silent, the network or the target. It waits for the word of a check. Only a
/// network with no answer gives its flow to the fallback: a silent target of a
/// network that is up never gets a dial over another way.
pub(super) struct Own {
    pub inner: Arc<dyn Dial>,
    pub optional: Weak<Optional>,
    /// The network has a `dial_timeout`.
    pub limited: bool,
}

impl Own {
    /// `done`, or a second dial over the fallback.
    async fn or_else<R, F: Future<Output = Result<R, Failure>>>(
        &self,
        (began, deadline): (Instant, Instant),
        done: Result<R, Failure>,
        again: impl FnOnce(Arc<dyn Dial>) -> F,
    ) -> Result<R, Failure> {
        let e = match done {
            // The refusal of an address is no loss.
            Err(e) if e.class != Class::Policy => e,
            done => return done,
        };
        let optional = self.optional.upgrade();
        if let Some(optional) = optional
            .as_ref()
            .filter(|_| self.limited && e.class == Class::Timeout && !strict())
            .filter(|o| o.fallback() != REJECT)
        {
            optional.judge(began, deadline).await;
        }
        match optional.and_then(|o| o.second()) {
            Some(fallback) => {
                tracing::debug!(
                    "the network of a dial was lost ({e}): the dial takes its fallback"
                );
                again(fallback).await
            }
            None => Err(e),
        }
    }
}

impl Dial for Own {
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
            let time = (Instant::now(), deadline);
            let done = self.inner.dial(target, deadline).await;
            let again = |to: Arc<dyn Dial>| async move { to.dial(target, deadline).await };
            self.or_else(time, done, again).await
        })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let time = (Instant::now(), deadline);
            let done = self.inner.dial_http(target, deadline).await;
            let again = |to: Arc<dyn Dial>| async move { to.dial_http(target, deadline).await };
            self.or_else(time, done, again).await
        })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let time = (Instant::now(), deadline);
            let done = self.inner.dial_addrs(host, addrs, deadline).await;
            let again =
                |to: Arc<dyn Dial>| async move { to.dial_addrs(host, addrs, deadline).await };
            self.or_else(time, done, again).await
        })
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
        self.inner.datagrams_to(target)
    }
}

/// A way that refuses each flow, as a rule with `reject` does.
pub(super) struct Reject(pub String);

impl Reject {
    fn refusal(&self, what: &str) -> Failure {
        let text = format!(
            "the network {} is not up, and no fallback is allowed: {what} is refused",
            self.0
        );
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
