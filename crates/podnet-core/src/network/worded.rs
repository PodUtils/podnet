//! A way whose failures give the words of their dial as their text (T-820).
//!
//! A `DialError` of `pod-proxy` becomes a [`Failure`] with the text
//! "opening the connection", and the words of the dial in its cause.
//! [`Failure::chain`] gives both. A failure that a line nests in the cause
//! of another dial failure (the reason of a DoH resolver in the failure of
//! a resolve) then says "opening the connection" two times. The way of the
//! DoH queries is [`Worded`]: the reason of each resolver gives the words
//! of its dial alone, and the outer dial failure says the lead once.

use std::net::SocketAddr;
use std::sync::Arc;

use tokio::time::Instant;

use super::{BoxFuture, Connected, Datagrams, Dial, Failure, Target};

/// The text of a dial failure that `pod-proxy` made from a `DialError`.
const OPENING: &str = "opening the connection";

/// `failure` with the words of its dial as its text, and the `DialError` as
/// its cause: [`Failure::chain`] gives these words once, and a reader of
/// the cause (`Cut::of_failure`) still finds it. Each other failure stays
/// as it is.
pub fn dial_words(failure: Failure) -> Failure {
    if failure.text() != OPENING {
        return failure;
    }
    let Some(dial) = std::error::Error::source(&failure)
        .and_then(|e| e.downcast_ref::<pod_proxy::DialError>())
        .cloned()
    else {
        return failure;
    };
    Failure::caused(failure.stage, failure.class, dial.to_string(), dial)
}

/// A way whose failures go through [`dial_words`].
pub struct Worded(pub Arc<dyn Dial>);

impl Dial for Worded {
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
        Box::pin(async move { self.0.dial(target, deadline).await.map_err(dial_words) })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.0.dial_http(target, deadline).await.map_err(dial_words) })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            self.0
                .dial_addrs(host, addrs, deadline)
                .await
                .map_err(dial_words)
        })
    }

    fn names_inside(&self) -> bool {
        self.0.names_inside()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.0.datagrams()
    }
}
