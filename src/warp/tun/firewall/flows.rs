//! The table of flows. Only a packet of the host makes an entry, so no
//! packet from outside can fill the table or push a flow out of it.

use std::collections::HashMap;

use super::packet::{Addr, ACK, FIN, RST, SYN, TCP};

/// One flow, from the side of the host. A flow with no ports has 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub v6: bool,
    pub proto: u8,
    pub local: Addr,
    pub remote: Addr,
    pub lport: u16,
    pub rport: u16,
}

/// The time in seconds that a flow stays after its last packet.
const TCP_OPENING: u32 = 130;
const TCP_OPEN: u32 = 24 * 3600;
const TCP_CLOSING: u32 = 60;
const TCP_RESET: u32 = 10;
const NEW: u32 = 60;
const ANSWERED: u32 = 300;
/// The time that a flow has in a full table: with no answer, with one, and
/// after the end of its connection.
const FULL_NEW: u32 = 10;
const FULL_ANSWERED: u32 = 30;
const FULL_CLOSED: u32 = 5;
/// A connection that one end closed counts as open until it is idle for this
/// time: its other end can be dead.
const HALF_CLOSED: u32 = 300;

const HAS_ANSWER: u8 = 1;
const FIN_IN: u8 = 2;
const FIN_OUT: u8 = 4;
const WAS_RESET: u8 = 8;

#[derive(Debug, Clone, Copy)]
struct Flow {
    /// The second of the last packet.
    seen: u32,
    state: u8,
}

impl Flow {
    fn life(self, proto: u8) -> u32 {
        let has = |bits| self.state & bits == bits;
        match proto == TCP {
            true if has(WAS_RESET) => TCP_RESET,
            true if has(FIN_IN | FIN_OUT) => TCP_CLOSING,
            true if has(HAS_ANSWER) => TCP_OPEN,
            true => TCP_OPENING,
            false if has(HAS_ANSWER) => ANSWERED,
            false => NEW,
        }
    }

    fn idle(self, now: u32) -> u32 {
        now.saturating_sub(self.seen)
    }

    /// The time in a full table of a flow that is no open connection.
    fn short_life(self, proto: u8) -> u32 {
        match (self.state & HAS_ANSWER != 0, proto == TCP) {
            (false, _) => FULL_NEW,
            (true, false) => FULL_ANSWERED,
            (true, true) => FULL_CLOSED,
        }
    }

    /// Whether the flow is an open TCP connection.
    fn is_open(self, proto: u8, now: u32) -> bool {
        proto == TCP
            && self.is_live(TCP, now)
            && self.life(TCP) == TCP_OPEN
            && (self.state & (FIN_IN | FIN_OUT) == 0 || self.idle(now) <= HALF_CLOSED)
    }

    fn is_live(self, proto: u8, now: u32) -> bool {
        self.idle(now) <= self.life(proto)
    }
}

/// At most `max` flows. The memory is taken at the start.
#[derive(Debug)]
pub struct Flows {
    map: HashMap<Key, Flow>,
    max: usize,
    /// The second of the last sweep that freed no place.
    barren: Option<u32>,
}

impl Flows {
    pub fn new(max: usize) -> Flows {
        Flows {
            map: HashMap::with_capacity(max),
            max,
            barren: None,
        }
    }

    fn is_full(&self) -> bool {
        self.map.len() >= self.max
    }

    /// Note a packet of the host. `false`: the flow is new, and the table
    /// has no place for it.
    pub fn outbound(&mut self, key: Key, flags: u8, now: u32) -> bool {
        let tcp = key.proto == TCP;
        if let Some(flow) = self.map.get_mut(&key) {
            if (tcp && flags & SYN != 0) || !flow.is_live(key.proto, now) {
                flow.state = 0;
            }
            if tcp && flags & RST != 0 {
                flow.state |= WAS_RESET;
            } else {
                // The host goes on, so it did not take the reset.
                flow.state &= !WAS_RESET;
            }
            if tcp && flags & FIN != 0 {
                flow.state |= FIN_OUT;
            }
            flow.seen = now;
            return true;
        }
        // The reset of a flow that the table does not have opens nothing.
        if tcp && flags & RST != 0 {
            return true;
        }
        if self.is_full() && !self.sweep(now) {
            return false;
        }
        let state = if tcp && flags & FIN != 0 { FIN_OUT } else { 0 };
        self.map.insert(key, Flow { seen: now, state });
        true
    }

    /// Note a packet of the session. Whether it belongs to a flow.
    pub fn inbound(&mut self, key: Key, flags: u8, now: u32) -> bool {
        let Some(flow) = self.map.get_mut(&key) else {
            return false;
        };
        if !flow.is_live(key.proto, now) {
            return false;
        }
        if key.proto == TCP {
            // A SYN with no ACK opens a connection to this host. It belongs
            // to a flow only while both ends open it at one time.
            if flags & (SYN | ACK) == SYN && flow.state & HAS_ANSWER != 0 {
                return false;
            }
            if flags & RST != 0 {
                flow.state |= WAS_RESET;
            }
            if flags & FIN != 0 {
                flow.state |= FIN_IN;
            }
        }
        flow.state |= HAS_ANSWER;
        // The far end does not hold a flow that is at its end.
        if flow.state & WAS_RESET == 0 {
            flow.seen = now;
        }
        true
    }

    /// Whether the table has the flow. It changes nothing.
    pub fn has(&self, key: &Key, now: u32) -> bool {
        self.map.get(key).is_some_and(|f| f.is_live(key.proto, now))
    }

    /// The TCP connections that are open.
    pub fn open_tcp(&self, now: u32) -> usize {
        let open = |(key, flow): &(&Key, &Flow)| flow.is_open(key.proto, now);
        self.map.iter().filter(open).count()
    }

    /// The local ports of the flows.
    #[cfg(test)]
    pub fn ports(&self) -> impl Iterator<Item = u16> + '_ {
        self.map.keys().map(|key| key.lport)
    }

    /// Make place in a full table: first the flows at the end of their short
    /// time, then the flows with the longest idle time. An open TCP connection
    /// stays. It frees a part of the table at one time, so that the work is
    /// small for each new flow. `false`: each flow is an open connection.
    fn sweep(&mut self, now: u32) -> bool {
        if self.barren == Some(now) {
            return false;
        }
        self.map.retain(|key, flow| {
            let idle = flow.idle(now);
            flow.is_live(key.proto, now)
                && (flow.is_open(key.proto, now) || idle <= flow.short_life(key.proto))
        });
        let wanted = self.max - (self.max / 16).max(1);
        let mut left = self.map.len().saturating_sub(wanted);
        if left > 0 {
            // The count of the flows for each idle time; the last one holds
            // each longer time.
            let mut ages = [0usize; 64];
            let slot = |flow: &Flow| (flow.idle(now) as usize).min(63);
            for (key, flow) in &self.map {
                if !flow.is_open(key.proto, now) {
                    ages[slot(flow)] += 1;
                }
            }
            let (mut least, mut older) = (63, 0);
            while least > 0 && older + ages[least] < left {
                older += ages[least];
                least -= 1;
            }
            // The flows of the idle time `least` go until the count is met.
            left = left.saturating_sub(older);
            self.map.retain(|key, flow| {
                if flow.is_open(key.proto, now) || slot(flow) < least {
                    return true;
                }
                if slot(flow) > least {
                    return false;
                }
                let goes = left > 0;
                left = left.saturating_sub(1);
                !goes
            });
        }
        if self.is_full() {
            self.barren = Some(now);
        }
        !self.is_full()
    }
}
