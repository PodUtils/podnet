//! The key `dial_timeout`: the time that a dial can take.
//!
//! ```yaml
//! dial_timeout:           # optional: NETWORK: TIME
//!   proxy: 8s
//! guests:
//!   - wire: unix:/run/g.sock
//!     dial_timeout: 20s   # optional: also a key of a door
//! ```
//!
//! The key of a guest or a door is for the whole dial of a flow. The key of a
//! network is for the part of the dial that goes over this network. So the
//! smaller one ends a dial, and the fallback of an optional network has the
//! rest of the time of the guest.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use pod_core::number::{check, Kind, Rule, SPAN};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tokio::time::Instant;

use crate::network::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target};

/// The most seconds of the key: the default limit of a dial.
const MOST: u64 = 30;

/// The value of the key: `8s`, or a count of seconds. 1 s to 30 s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialTimeout(pub Duration);

impl Serialize for DialTimeout {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(self.0.as_secs())
    }
}

impl<'de> Deserialize<'de> for DialTimeout {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        // The error has the path of the key before it (`super::keys`).
        const RULE: Rule = Rule::new("it", SPAN, Kind::Span, 1, MOST);
        let text = match serde_json::Value::deserialize(from)? {
            serde_json::Value::String(text) => text,
            serde_json::Value::Number(secs) => format!("{secs}s"),
            other => other.to_string(),
        };
        let secs = check(&RULE, &text).map_err(serde::de::Error::custom)?;
        Ok(DialTimeout(Duration::from_secs(secs)))
    }
}

/// `inner` with the limit of the key. `what` names its owner in an error.
pub fn wrap(what: &str, inner: Arc<dyn Dial>, limit: Option<&DialTimeout>) -> Arc<dyn Dial> {
    match limit {
        Some(DialTimeout(limit)) => Arc::new(Limited {
            what: what.to_string(),
            inner,
            limit: *limit,
        }),
        None => inner,
    }
}

/// A way whose dials end after `limit`.
struct Limited {
    what: String,
    inner: Arc<dyn Dial>,
    limit: Duration,
}

impl Limited {
    /// `work` until its limit. When `deadline` comes first, its owner ends the
    /// work and says why.
    async fn within<'a, R>(
        &self,
        deadline: Option<Instant>,
        work: impl FnOnce(Instant) -> BoxFuture<'a, Result<R, Failure>>,
    ) -> Result<R, Failure> {
        let end = Instant::now() + self.limit;
        if let Some(deadline) = deadline.filter(|deadline| *deadline < end) {
            return work(deadline).await;
        }
        tokio::time::timeout_at(end, work(end))
            .await
            .unwrap_or_else(|_| {
                let text = format!(
                    "{}: no connection in the time of the dial (dial_timeout {:?})",
                    self.what, self.limit
                );
                Err(Failure::new(Stage::Connect, Class::Timeout, text))
            })
    }
}

impl Dial for Limited {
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
        Box::pin(self.within(Some(deadline), |end| self.inner.dial(target, end)))
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.within(Some(deadline), |end| self.inner.dial_http(target, end)))
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.within(Some(deadline), move |end| {
            self.inner.dial_addrs(host, addrs, end)
        }))
    }

    fn names_inside(&self) -> bool {
        self.inner.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.inner.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(self.within(None, |_| self.inner.datagrams()))
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(self.within(None, |_| self.inner.datagrams_to(target)))
    }
}

#[cfg(test)]
#[path = "dial_limit_tests.rs"]
mod tests;
