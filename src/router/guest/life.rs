//! The life of a guest wire (P2, P7): its peer, and the published
//! listeners that the router binds before it is ready.
//!
//! * The start binds each listener of `publish` of each guest at once and
//!   hands the open descriptors to the pump: a bind that fails fails the
//!   start (exit 69) before any ready signal. The listeners stay open while
//!   peers come and go.
//! * With no peer, a TCP connection waits in the listen queue of the
//!   kernel; when a peer comes, the router takes each waiting connection
//!   at once. A datagram with no peer is dropped and counted.
//! * The status of a guest gives its peer (`none` or `connected`), the
//!   count of the changes and the time of the last one (milliseconds since
//!   the epoch), and each listener with the address that it has.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{json, Value};

use super::publish::{Proto, Publish};
use super::{publish_live, GuestStats};

/// The desk of a pump and the counters of its guest.
type Desk = (Arc<publish_live::Desk>, Arc<GuestStats>);

/// A published listener, bound: TCP or UDP.
pub enum Socket {
    Tcp(std::net::TcpListener),
    Udp(std::net::UdpSocket),
}

/// One entry of `publish` and its open listener.
pub struct Bound {
    pub entry: Publish,
    pub socket: Socket,
}

impl Bound {
    /// The address that the listener has.
    pub fn local(&self) -> SocketAddr {
        match &self.socket {
            Socket::Tcp(l) => l.local_addr(),
            Socket::Udp(s) => s.local_addr(),
        }
        .unwrap_or(self.entry.listen)
    }
}

/// Bind each entry, with the options of the router (TCP: `SO_REUSEADDR`;
/// UDP: none), all or none: at the first error the listeners bound before
/// it close, and the entry and the error come back.
pub fn bind_all<'a>(
    entries: impl IntoIterator<Item = &'a Publish>,
) -> Result<Vec<Bound>, (Publish, std::io::Error)> {
    let mut out = Vec::new();
    for entry in entries {
        let socket = match entry.proto {
            Proto::Tcp => std::net::TcpListener::bind(entry.listen).map(Socket::Tcp),
            // egress-exempt: the published listener of the guest, on the host.
            Proto::Udp => std::net::UdpSocket::bind(entry.listen).map(Socket::Udp),
        };
        match socket {
            Ok(socket) => out.push(Bound {
                entry: *entry,
                socket,
            }),
            Err(e) => return Err((*entry, e)),
        }
    }
    for listener in &out {
        if listener.entry.proto == Proto::Tcp {
            crate::net::loopback::check(listener.local().ip(), "publish")
                .map_err(|e| (listener.entry, std::io::Error::other(e)))?;
        }
    }
    Ok(out)
}

/// The text of an entry: `HOST:PORT` (TCP) or `udp:HOST:PORT`.
pub fn shown(entry: &Publish) -> String {
    match entry.proto {
        Proto::Tcp => format!("tcp:{}", entry.listen),
        Proto::Udp => format!("udp:{}", entry.listen),
    }
}

#[derive(Clone, Default)]
struct Peer {
    connected: bool,
    changes: u64,
    last_ms: Option<u64>,
}

#[derive(Clone)]
struct Listening {
    entry: Publish,
    check: crate::router::alive::Questions,
    proto: Proto,
    listen: SocketAddr,
    bound: bool,
}

impl Listening {
    fn of(bound: &Bound) -> Listening {
        Listening {
            entry: bound.entry,
            check: Default::default(),
            proto: bound.entry.proto,
            listen: bound.local(),
            bound: true,
        }
    }
}

/// The peer and the listeners of one guest.
pub struct GuestLife {
    pub(in crate::router) pump: crate::router::alive::Questions,
    pub(in crate::router) dns: crate::router::alive::Questions,
    peer: Mutex<Peer>,
    listeners: Mutex<Vec<Listening>>,
    prebound: Mutex<Option<Vec<Bound>>>,
    /// The listeners of the pump that runs.
    desk: Mutex<Option<Desk>>,
    attached: tokio::sync::watch::Sender<bool>,
    /// The router writes its ready file again on each change.
    changed: OnceLock<Arc<tokio::sync::Notify>>,
    /// The events of the router, and the names of the guest in them.
    events: OnceLock<(Arc<crate::router::events::Events>, Value)>,
    /// Each published listener that is open has a copy ([`Held`]): they are
    /// closed when only this one is left.
    tasks: Arc<()>,
}

/// A published listener of a task. The task can end on another thread, so the
/// token goes after the listener is closed: the fields drop in their order.
pub(super) struct Held<S> {
    socket: S,
    _token: Arc<()>,
}

impl<S> std::ops::Deref for Held<S> {
    type Target = S;

    fn deref(&self) -> &S {
        &self.socket
    }
}

impl Default for GuestLife {
    fn default() -> Self {
        GuestLife {
            pump: Default::default(),
            dns: Default::default(),
            peer: Mutex::default(),
            listeners: Mutex::default(),
            prebound: Mutex::default(),
            desk: Mutex::default(),
            attached: tokio::sync::watch::Sender::new(false),
            changed: OnceLock::new(),
            events: OnceLock::new(),
            tasks: Arc::new(()),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl GuestLife {
    /// `socket` with the token that [`GuestLife::quiet`] waits for.
    pub(super) fn held<S>(&self, socket: S) -> Held<S> {
        Held {
            socket,
            _token: self.tasks.clone(),
        }
    }

    /// Wait until no task holds a published listener, at most until
    /// `until`. True when none holds one.
    pub async fn quiet(&self, until: tokio::time::Instant) -> bool {
        while Arc::strong_count(&self.tasks) > 1 {
            if tokio::time::Instant::now() >= until {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        true
    }

    /// Wake `changed` at each change of the peer.
    pub fn set_changed(&self, changed: Arc<tokio::sync::Notify>) {
        let _ = self.changed.set(changed);
    }

    /// Send each change of the peer to `events`, with the keys `names`.
    pub(in crate::router) fn set_events(
        &self,
        events: Arc<crate::router::events::Events>,
        names: Value,
    ) {
        let _ = self.events.set((events, names));
    }

    fn event(&self, event: &str, reason: Option<&str>) {
        if let Some((events, names)) = self.events.get() {
            events.send(event, || {
                let mut fields = names.clone();
                fields["reason"] = reason.into();
                fields
            });
        }
    }

    fn change(&self, connected: bool) {
        {
            let mut peer = lock(&self.peer);
            peer.connected = connected;
            peer.changes += 1;
            peer.last_ms = Some(now_ms());
        }
        self.attached.send_replace(connected);
        if let Some(changed) = self.changed.get() {
            changed.notify_one();
        }
    }

    /// A peer connected to the wire.
    pub fn attach(&self) {
        self.change(true);
        self.event("guest_online", None);
    }

    /// The peer left (`why`): one info line.
    pub fn detach(&self, wire: &str, why: &str) {
        tracing::info!(kind = "guest.peer", wire, "the guest left the wire: {why}");
        self.change(false);
        self.event("guest_offline", Some(why));
    }

    /// A new peer took the wire: one info line for the old peer.
    pub fn replace(&self, wire: &str) {
        tracing::info!(
            kind = "guest.peer",
            wire,
            "the guest left the wire: a new peer took it; the old peer is cut"
        );
        self.change(true);
        self.event("guest_takeover", None);
    }

    /// The peer state: `true` while a peer is connected.
    pub fn attached(&self) -> tokio::sync::watch::Receiver<bool> {
        self.attached.subscribe()
    }

    /// Keep the listeners that the start bound, for the pump.
    pub fn hand(&self, bound: Vec<Bound>) {
        self.listening(&bound);
        *lock(&self.prebound) = Some(bound);
    }

    /// The listeners that the start bound, once.
    pub fn take(&self) -> Option<Vec<Bound>> {
        lock(&self.prebound).take()
    }

    /// The listeners of the guest are now `bound`.
    pub fn listening(&self, bound: &[Bound]) {
        *lock(&self.listeners) = bound.iter().map(Listening::of).collect();
    }

    /// The pump starts with the listeners `bound`.
    pub(super) fn serve(
        &self,
        desk: &Arc<publish_live::Desk>,
        stats: &Arc<GuestStats>,
        bound: Vec<Bound>,
    ) -> anyhow::Result<()> {
        if lock(&self.listeners).is_empty() {
            self.listening(&bound);
        }
        for (one, (_, questions)) in bound.into_iter().zip(self.published_checks()) {
            desk.open(self, stats, one, questions)?;
        }
        *lock(&self.desk) = Some((desk.clone(), stats.clone()));
        Ok(())
    }

    /// The published ports are now `wanted`; `bound` has the new ones.
    pub(super) fn publish(&self, wanted: &[Publish], bound: Vec<Bound>) {
        let Some((desk, stats)) = lock(&self.desk).clone() else {
            return;
        };
        let closed = desk.keep(wanted);
        lock(&self.listeners).retain(|l| !closed.iter().any(|entry| entry.same_port(&l.entry)));
        for one in bound {
            let (shown, listening) = (shown(&one.entry), Listening::of(&one));
            match desk.open(self, &stats, one, listening.check.clone()) {
                Ok(()) => lock(&self.listeners).push(listening),
                Err(e) => tracing::warn!(kind = "route.guest", "publish {shown}: {e}"),
            }
        }
    }

    /// The pump ended: each listener is closed.
    pub fn closed(&self) {
        lock(&self.desk).take();
        for l in lock(&self.listeners).iter_mut() {
            l.bound = false;
        }
        lock(&self.prebound).take();
    }

    pub(in crate::router) fn published_checks(
        &self,
    ) -> Vec<(String, crate::router::alive::Questions)> {
        lock(&self.listeners)
            .iter()
            .map(|l| {
                let proto = if l.proto == Proto::Tcp { "tcp" } else { "udp" };
                (format!("{proto}:{}", l.listen), l.check.clone())
            })
            .collect()
    }

    /// The count of the listeners that are bound.
    pub fn bound(&self) -> usize {
        lock(&self.listeners).iter().filter(|l| l.bound).count()
    }

    /// The keys of the status of the guest: `peer`, `peer_changes`,
    /// `last_peer_change` and `publish_listeners`.
    pub fn json(&self) -> [(&'static str, Value); 4] {
        let peer = lock(&self.peer).clone();
        let listeners: Vec<Value> = lock(&self.listeners)
            .iter()
            .map(|l| {
                json!({
                    "proto": match l.proto { Proto::Tcp => "tcp", Proto::Udp => "udp" },
                    "listen": l.listen.to_string(),
                    "bound": l.bound,
                })
            })
            .collect();
        [
            (
                "peer",
                if peer.connected { "connected" } else { "none" }.into(),
            ),
            ("peer_changes", peer.changes.into()),
            ("last_peer_change", peer.last_ms.into()),
            ("publish_listeners", listeners.into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listener that notes at its close how many tokens there are.
    struct Listener(Arc<()>, std::sync::mpsc::Sender<usize>);

    impl Drop for Listener {
        fn drop(&mut self) {
            // This one, the one of the guest and the one of the listener.
            let _ = self.1.send(Arc::strong_count(&self.0));
        }
    }

    /// A task that is aborted closes its listener before its token goes, before
    /// its first step too: [`GuestLife::quiet`] never says that an open listener is
    /// closed.
    #[tokio::test]
    async fn a_listener_closes_before_its_token_goes() {
        for steps in [0, 1] {
            let life = GuestLife::default();
            let (says, said) = std::sync::mpsc::channel();
            let listener = life.held(Listener(life.tasks.clone(), says));
            let task = tokio::spawn(async move {
                std::future::pending::<()>().await;
                drop(listener);
            });
            for _ in 0..steps {
                tokio::task::yield_now().await;
            }
            task.abort();
            let _ = task.await;
            assert_eq!(said.recv().unwrap(), 3, "{steps} steps");
            assert_eq!(Arc::strong_count(&life.tasks), 1);
        }
    }
}
