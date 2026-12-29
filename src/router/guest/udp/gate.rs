//! The gate of the writer of a guest wire. When a new peer takes the wire,
//! the stack can still hold UDP replies that the old peer's ports queued
//! before their drop (a dropped socket of the stack sends what it queued).
//! For [`STALE_LIFE`], the writer drops each UDP packet to a guest address
//! and port from a remote address and port of a flow, or of a fake-IP DNS
//! answer, of the old peer. The first flow or DNS query of the new peer with
//! the same addresses takes them back at once. Each other packet passes.
//! Each peer has a number: a task of an old peer that still runs takes
//! nothing back.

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
    /// The number of the peer that holds the wire.
    peer: u64,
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
    /// are stale for [`STALE_LIFE`]. Gives the number of the new peer.
    pub(super) fn stale(&self, keys: Vec<Key>) -> u64 {
        let mut inner = lock(&self.inner);
        inner.peer += 1;
        let answered = std::mem::take(&mut inner.answered);
        inner.stale = keys.iter().filter_map(pair).chain(answered).collect();
        inner.until = Some(Instant::now() + STALE_LIFE);
        self.any.store(!inner.stale.is_empty(), Ordering::Relaxed);
        inner.peer
    }

    /// The fake-IP DNS answers the datagram `key` of the peer `peer`: the
    /// answer passes, also when an old peer used the same addresses.
    pub(super) fn answered(&self, key: Key, peer: u64) {
        let Some(pair) = pair(&key) else {
            return;
        };
        let mut inner = lock(&self.inner);
        if inner.peer != peer {
            return;
        }
        inner.stale.remove(&pair);
        if inner.answered.len() < ANSWERED_MAX {
            inner.answered.insert(pair);
        }
    }

    /// A flow of the peer `peer` has the addresses `key`: its replies pass.
    pub(super) fn renewed(&self, key: &Key, peer: u64) {
        if !self.any.load(Ordering::Relaxed) {
            return;
        }
        if let Some(pair) = pair(key) {
            let mut inner = lock(&self.inner);
            if inner.peer == peer {
                inner.stale.remove(&pair);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    const GUEST: &str = "10.66.0.4:5353";
    const ROUTER: &str = "10.66.0.1:53";

    fn key(guest: &str, remote: &str) -> Key {
        (guest.parse().unwrap(), remote.parse().unwrap())
    }

    /// The IPv4 and UDP headers of a reply of `remote` to `guest`.
    fn reply(guest: &str, remote: &str) -> Vec<u8> {
        let (guest, remote): (SocketAddrV4, SocketAddrV4) =
            (guest.parse().unwrap(), remote.parse().unwrap());
        let mut p = vec![0u8; 28];
        p[0] = 0x45;
        p[9] = 17;
        p[12..16].copy_from_slice(&remote.ip().octets());
        p[16..20].copy_from_slice(&guest.ip().octets());
        p[20..22].copy_from_slice(&remote.port().to_be_bytes());
        p[22..24].copy_from_slice(&guest.port().to_be_bytes());
        p
    }

    /// T-977: after a change of the peer, a reply on a pair of the old peer
    /// is dropped until the new peer uses that pair. Each row: the pair was
    /// a DNS answer or a flow, what comes after the change, and whether a
    /// reply on the pair passes then.
    #[test]
    fn only_the_new_peer_takes_a_pair_of_the_old_one_back() {
        #[derive(Debug, Clone, Copy)]
        enum Then {
            Nothing,
            Query { old_peer: bool, port: u16 },
            Flow { old_peer: bool },
        }
        let query = |old_peer, port| Then::Query { old_peer, port };
        // (the pair was a DNS answer, what comes then, the reply passes)
        let rows = [
            (true, Then::Nothing, false),
            (true, query(false, 5353), true),
            (true, query(false, 5354), false),
            (true, query(true, 5353), false),
            (true, Then::Flow { old_peer: false }, true),
            (false, Then::Nothing, false),
            (false, query(false, 5353), true),
            (false, Then::Flow { old_peer: false }, true),
            (false, Then::Flow { old_peer: true }, false),
        ];
        for (dns, then, passes) in rows {
            let gate = Gate::default();
            let pair = key(GUEST, ROUTER);
            let flows = match dns {
                true => {
                    gate.answered(pair, 0);
                    vec![]
                }
                false => vec![pair],
            };
            assert!(gate.passes(&reply(GUEST, ROUTER)), "before the change");
            let new = gate.stale(flows);
            let number = |old| if old { new - 1 } else { new };
            match then {
                Then::Nothing => {}
                Then::Query { old_peer, port } => {
                    gate.answered(key(&format!("10.66.0.4:{port}"), ROUTER), number(old_peer))
                }
                Then::Flow { old_peer } => gate.renewed(&pair, number(old_peer)),
            }
            assert_eq!(
                gate.passes(&reply(GUEST, ROUTER)),
                passes,
                "dns {dns}, then {then:?}"
            );
        }
    }
}
