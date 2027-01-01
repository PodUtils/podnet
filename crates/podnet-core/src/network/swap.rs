//! `Swap`: a dialer whose inner dialer can change while flows run (T-180).
//! A flow that started keeps the inner dialer that it took; a new flow takes
//! the new one. The router puts each network behind a `Swap`, so that a
//! reconnect or a rotate reaches each group, each rule and each door.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use tokio::time::Instant;

use super::{BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target};

/// A dialer that forwards to a dialer that can be replaced.
pub struct Swap {
    generation: Arc<AtomicU64>,
    inner: RwLock<Arc<dyn Dial>>,
    /// The label at each time; `None`: the label of the dialer now.
    label: RwLock<Option<String>>,
}

impl Swap {
    pub fn new(inner: Arc<dyn Dial>) -> Swap {
        Swap {
            generation: Arc::default(),
            inner: RwLock::new(inner),
            label: RwLock::default(),
        }
    }

    /// The same swap with one label for each dialer that it holds: a door
    /// keeps the label that its way had when the door was made.
    pub fn labelled(self, label: impl Into<String>) -> Swap {
        self.relabel(label);
        self
    }

    /// Give the swap another label.
    pub fn relabel(&self, label: impl Into<String>) {
        *self.label.write().unwrap_or_else(|e| e.into_inner()) = Some(label.into());
    }

    /// The dialer now.
    pub fn current(&self) -> Arc<dyn Dial> {
        self.inner.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn generation(&self) -> Arc<AtomicU64> {
        self.generation.clone()
    }

    /// Give new flows `inner`. The old dialer is returned: flows that use it
    /// go on.
    pub fn replace(&self, inner: Arc<dyn Dial>) -> Arc<dyn Dial> {
        let mut now = self.inner.write().unwrap_or_else(|e| e.into_inner());
        self.generation.fetch_add(1, Ordering::AcqRel);
        std::mem::replace(&mut *now, inner)
    }
}

impl Dial for Swap {
    fn label(&self) -> String {
        let label = self.label.read().unwrap_or_else(|e| e.into_inner()).clone();
        label.unwrap_or_else(|| self.current().label())
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        self.current().proxy_label(target)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        let inner = self.current();
        Box::pin(async move { inner.dial(target, deadline).await })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        let inner = self.current();
        Box::pin(async move { inner.dial_http(target, deadline).await })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        let inner = self.current();
        Box::pin(async move { inner.dial_addrs(host, addrs, deadline).await })
    }

    fn names_inside(&self) -> bool {
        self.current().names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.current().carries_udp()
    }

    /// The datagrams of the dialer now. Its capability and its open come
    /// from the same dialer: one that carries no UDP fails with
    /// `Unsupported` (no fallback), and no socket opens.
    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        let inner = self.current();
        Box::pin(async move {
            if !inner.carries_udp() {
                let text = format!("{} carries no UDP", inner.label());
                return Err(Failure::new(Stage::Connect, Class::Unsupported, text));
            }
            inner.datagrams().await
        })
    }

    /// The flow to `target` through the dialer now, with the same check.
    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        let inner = self.current();
        Box::pin(async move {
            if !inner.carries_udp() {
                let text = format!("{} carries no UDP", inner.label());
                return Err(Failure::new(Stage::Connect, Class::Unsupported, text));
            }
            inner.datagrams_to(target).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::fakes::{carrier, log, soon, Fake};
    use super::*;

    #[tokio::test]
    async fn swap_sends_new_flows_to_the_new_dialer() {
        let log = log();
        let swap = Swap::new(Arc::new(Fake::up("old", &log)));
        let target: Target = "example.com:443".parse().unwrap();
        let first = swap.dial(&target, soon()).await.unwrap();
        assert_eq!(carrier(first).await, "old");
        let old = swap.replace(Arc::new(Fake::up("new", &log)));
        assert_eq!(old.label(), "old");
        assert_eq!(swap.label(), "new");
        let second = swap.dial(&target, soon()).await.unwrap();
        assert_eq!(carrier(second).await, "new");
        assert_eq!(swap.labelled("one of them").label(), "one of them");
    }

    /// A way that tells its dial forms apart.
    struct Forms;

    impl Forms {
        fn failed<'a>(text: String) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async move { Err(Failure::new(Stage::Connect, Class::Usage, text)) })
        }
    }

    impl Dial for Forms {
        fn label(&self) -> String {
            "forms".into()
        }

        fn proxy_label(&self, target: &Target) -> Option<String> {
            Some(format!("proxy of {target}"))
        }

        fn dial<'a>(
            &'a self,
            target: &'a Target,
            _deadline: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Forms::failed(format!("dial {target}"))
        }

        fn dial_http<'a>(
            &'a self,
            target: &'a Target,
            _deadline: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Forms::failed(format!("http {target}"))
        }

        fn dial_addrs<'a>(
            &'a self,
            host: &'a str,
            addrs: &'a [SocketAddr],
            _deadline: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Forms::failed(format!("addrs {host} {}", addrs.len()))
        }
    }

    /// Each form of a dial reaches the same form of the dialer: a default
    /// of the trait loses the scheme, the name and the proxy.
    #[tokio::test]
    async fn swap_gives_each_form_of_a_dial_to_the_dialer() {
        let swap = Swap::new(Arc::new(Forms));
        let target: Target = "example.com:80".parse().unwrap();
        let addrs = [SocketAddr::from(([192, 0, 2, 1], 80))];
        let text = |r: Result<Connected, Failure>| r.unwrap_err().text().to_string();
        assert_eq!(
            text(swap.dial(&target, soon()).await),
            "dial example.com:80"
        );
        assert_eq!(
            text(swap.dial_http(&target, soon()).await),
            "http example.com:80"
        );
        assert_eq!(
            text(swap.dial_addrs("example.com", &addrs, soon()).await),
            "addrs example.com 1"
        );
        assert_eq!(
            swap.proxy_label(&target).as_deref(),
            Some("proxy of example.com:80")
        );
    }
}
