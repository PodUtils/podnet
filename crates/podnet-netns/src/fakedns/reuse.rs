//! The addresses of a long-lived table that can go to another name (T-973).
//!
//! An address goes to another name only after [`IDLE`] with no query of its
//! name and no flow to it, and only when no other address is left. A guest
//! that holds an address longer than that, and uses it for nothing in that
//! time, can reach the newer name.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use super::address_at;

/// The time that an address must be idle before it can go to another name. The
/// answers of the DNS have a TTL of seconds, so a program that holds an address
/// for a day with no flow is rare. A guest that stands still for a night (a
/// laptop that sleeps) keeps its addresses.
pub const IDLE: Duration = Duration::from_secs(24 * 60 * 60);

/// The most addresses that one search takes. Each search reads the whole pool.
pub(super) const BATCH: usize = 4096;

pub(super) struct Reuse {
    start: Instant,
    /// Seconds that a test adds to the clock.
    skew: u64,
    /// The last use of an address, in seconds since `start`. An address that
    /// is not here was in use at the start, as far as the table knows.
    used: HashMap<Ipv4Addr, u32>,
    /// Idle addresses with no name, the one with the longest time last.
    free: Vec<Ipv4Addr>,
    /// No address is idle before this time.
    none_until: u32,
}

impl Reuse {
    pub(super) fn new() -> Reuse {
        Reuse {
            start: Instant::now(),
            skew: 0,
            used: HashMap::new(),
            free: Vec::new(),
            none_until: IDLE.as_secs() as u32,
        }
    }

    fn now(&self) -> u32 {
        (self.start.elapsed().as_secs() + self.skew) as u32
    }

    pub(super) fn pass(&mut self, time: Duration) {
        self.skew += time.as_secs();
    }

    pub(super) fn touch(&mut self, ip: Ipv4Addr) {
        let now = self.now();
        self.used.insert(ip, now);
    }

    fn last(&self, ip: Ipv4Addr) -> u32 {
        self.used.get(&ip).copied().unwrap_or(0)
    }

    fn idle(&self, ip: Ipv4Addr) -> bool {
        self.now().saturating_sub(self.last(ip)) >= IDLE.as_secs() as u32
    }

    /// Search the first `end` places of the pool, when no idle address is left
    /// and one can be there. The addresses that it found lose their names: the
    /// caller takes the names away.
    pub(super) fn search(&mut self, end: u32) -> &[Ipv4Addr] {
        if !self.free.is_empty() || self.now() < self.none_until {
            return &[];
        }
        let mut all: Vec<_> = (0..end)
            .filter_map(address_at)
            .map(|ip| (self.last(ip), ip))
            .collect();
        all.sort_unstable();
        let limit = IDLE.as_secs() as u32;
        self.none_until = all.first().map_or(0, |(last, _)| last + limit);
        all.truncate(BATCH);
        self.free = all.into_iter().map(|(_, ip)| ip).rev().collect();
        let now = self.now();
        let used = &self.used;
        self.free
            .retain(|ip| now.saturating_sub(used.get(ip).copied().unwrap_or(0)) >= limit);
        &self.free
    }

    /// The next address that is still idle.
    pub(super) fn take(&mut self) -> Option<Ipv4Addr> {
        while let Some(ip) = self.free.pop() {
            // A flow to it came after the search: the guest holds it.
            if self.idle(ip) {
                return Some(ip);
            }
        }
        None
    }

    /// Put the names that were used last first.
    pub(super) fn newest_first(&self, names: &mut [(Ipv4Addr, String)]) {
        names.sort_by_key(|(ip, _)| std::cmp::Reverse(self.last(*ip)));
    }
}
