//! A bounded table of UDP flows, each with a fixed life: the hold of a
//! refused flow, or the quote of a new flow while its socket opens.
//! Entries expire in the order of their insert, so the expiry pops the
//! front of a queue and never scans the table.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::Tuple;

#[derive(Debug)]
pub struct Table<V> {
    map: HashMap<Tuple, (Instant, V)>,
    /// The end of each insert, in the order of the inserts. An entry that
    /// went before its end stays here until then, or until a compaction.
    order: VecDeque<(Instant, Tuple)>,
    max: usize,
    life: Duration,
}

impl<V> Table<V> {
    pub fn new(max: usize, life: Duration) -> Table<V> {
        Table {
            map: HashMap::new(),
            order: VecDeque::new(),
            max,
            life,
        }
    }

    fn expire(&mut self, now: Instant) {
        while let Some(&(until, tuple)) = self.order.front() {
            if now < until {
                break;
            }
            self.order.pop_front();
            if self.map.get(&tuple).is_some_and(|(end, _)| *end == until) {
                self.map.remove(&tuple);
            }
        }
        // Entries that went early: keep the queue near the table.
        if self.order.len() > 4 * self.max.max(1) {
            let map = &self.map;
            self.order
                .retain(|(until, tuple)| map.get(tuple).is_some_and(|(end, _)| end == until));
        }
    }

    /// The value of `tuple` while it lives.
    pub fn get(&self, tuple: &Tuple, now: Instant) -> Option<&V> {
        match self.map.get(tuple) {
            Some((until, value)) if now < *until => Some(value),
            _ => None,
        }
    }

    /// Insert `tuple` for the life of the table. False, and no insert, when
    /// the tuple lives already or the table is full of live entries.
    pub fn insert(&mut self, tuple: Tuple, value: V, now: Instant) -> bool {
        self.expire(now);
        if self.get(&tuple, now).is_some() || self.map.len() >= self.max {
            return false;
        }
        let until = now + self.life;
        self.map.insert(tuple, (until, value));
        self.order.push_back((until, tuple));
        true
    }

    pub fn remove(&mut self, tuple: &Tuple) -> Option<V> {
        self.map.remove(tuple).map(|(_, value)| value)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}
