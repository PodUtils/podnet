//! The gate of the writer of a guest wire. When a new peer takes the wire,
//! the stack can still hold UDP replies that the old peer's ports queued
//! before their drop (a dropped socket of the stack sends what it queued).
//! For [`STALE_LIFE`], the writer drops each UDP packet to a guest address
//! and port from a remote address and port of a flow, or of a fake-IP DNS
//! answer, of the old peer. A flow of the new peer with the same addresses
//! takes them back at once. Each other packet passes.

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{lock, Key};

/// How long the replies of an old peer are dropped after the handoff.
pub const STALE_LIFE: Duration = Duration::from_secs(5);
/// The fake-IP DNS answers of one peer that the gate keeps.
pub const ANSWERED_MAX: usize = 1024;

/// A guest address and port, and a remote address and port.
type Pair = (SocketAddrV4, SocketAddrV4);

fn pair(key: &Key) -> Option<Pair> {
    match key {
        (SocketAddr::V4(guest), SocketAddr::V4(remote)) => Some((*guest, *remote)),
        _ => None,
    }
}

#[derive(Default)]
struct Inner {
    stale: HashSet<Pair>,
    until: Option<Instant>,
    answered: HashSet<Pair>,
}

/// The pairs of an old peer whose replies the writer drops.
#[derive(Default)]
pub struct Gate {
    any: AtomicBool,
    inner: Mutex<Inner>,
}

impl Gate {
    /// The handoff: the flows `keys` and the DNS answers of the old peer
    /// are stale for [`STALE_LIFE`].
    pub(super) fn stale(&self, keys: Vec<Key>) {
        let mut inner = lock(&self.inner);
        let answered = std::mem::take(&mut inner.answered);
        inner.stale = keys.iter().filter_map(pair).chain(answered).collect();
        inner.until = Some(Instant::now() + STALE_LIFE);
        self.any.store(!inner.stale.is_empty(), Ordering::Relaxed);
    }

    /// The fake-IP DNS answered the datagram `key` of this peer.
    pub(super) fn answered(&self, key: Key) {
        let Some(pair) = pair(&key) else {
            return;
        };
        let mut inner = lock(&self.inner);
        if inner.answered.len() < ANSWERED_MAX {
            inner.answered.insert(pair);
        }
    }

    /// A flow of this peer has the addresses `key`: its replies pass.
    pub(super) fn renewed(&self, key: &Key) {
        if !self.any.load(Ordering::Relaxed) {
            return;
        }
        if let Some(pair) = pair(key) {
            lock(&self.inner).stale.remove(&pair);
        }
    }

    /// True when the writer sends `packet`: it is no UDP reply of an old
    /// peer. A later fragment carries no ports, and passes.
    pub fn passes(&self, packet: &[u8]) -> bool {
        if !self.any.load(Ordering::Relaxed) {
            return true;
        }
        if packet.len() < 20 || packet[0] >> 4 != 4 || packet[9] != 17 {
            return true;
        }
        let ihl = usize::from(packet[0] & 0x0f) * 4;
        let offset = u16::from_be_bytes([packet[6], packet[7]]) & 0x1fff;
        if offset != 0 || packet.len() < ihl + 4 {
            return true;
        }
        let at = |i: usize| Ipv4Addr::new(packet[i], packet[i + 1], packet[i + 2], packet[i + 3]);
        let port = |i: usize| u16::from_be_bytes([packet[i], packet[i + 1]]);
        let remote = SocketAddrV4::new(at(12), port(ihl));
        let guest = SocketAddrV4::new(at(16), port(ihl + 2));
        let mut inner = lock(&self.inner);
        if inner.until.is_none_or(|until| Instant::now() >= until) {
            inner.stale.clear();
            inner.until = None;
            self.any.store(false, Ordering::Relaxed);
            return true;
        }
        !inner.stale.contains(&(guest, remote))
    }
}
