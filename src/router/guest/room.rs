//! The buffers of a guest under a limit of the address space (T-997).
//!
//! The stack reserves two buffers for each TCP connection. With `ulimit -v` or
//! `RLIMIT_DATA`, the reservation that fails ends the router, and each guest
//! loses its network. So a guest plans before its start: at most half of the
//! room that is left, with smaller buffers first and fewer flows then.
//!
//! A cgroup is no such limit: it counts the pages in use, not the reserved
//! ones.

use std::sync::{Mutex, PoisonError};

use super::TCP_BUFFER_SEGMENTS;

/// The connections that the stack of a guest with `flows` TCP flows can have.
pub(super) fn connections(flows: usize) -> usize {
    2 * flows + 64
}

/// The bytes that the plans of the running guests hold.
static PLANNED: Mutex<u64> = Mutex::new(0);

/// The part of the address space that a guest planned. Its drop gives it back.
#[derive(Debug, Default)]
pub struct Room(u64);

impl Drop for Room {
    fn drop(&mut self) {
        *PLANNED.lock().unwrap_or_else(PoisonError::into_inner) -= self.0;
    }
}

/// What a guest can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) tcp_buffer: usize,
    pub(super) flows: usize,
}

impl Plan {
    fn bytes(self) -> u64 {
        2 * self.tcp_buffer as u64 * connections(self.flows) as u64
    }

    /// This plan in `room` bytes. A guest keeps 16 flows. `fixed`: the file
    /// gives the size of the buffer.
    pub(super) fn within(mut self, room: u64, mtu: usize, fixed: bool) -> Plan {
        let least = (TCP_BUFFER_SEGMENTS * mtu).max(16 * 1024);
        while self.bytes() > room && !fixed && self.tcp_buffer / 2 >= least {
            self.tcp_buffer /= 2;
        }
        if self.bytes() > room {
            let most = (room / (2 * self.tcp_buffer as u64)) as usize;
            let flows = most.saturating_sub(connections(0)) / 2;
            self.flows = flows.max(16).min(self.flows);
        }
        self
    }
}

/// The bytes that this process can still reserve. `None`: it has no limit.
fn left() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let used = |key: &str| {
        let line = status.lines().find_map(|line| line.strip_prefix(key));
        let kib = line.and_then(|line| line.split_whitespace().next()?.parse::<u64>().ok());
        kib.unwrap_or(0) * 1024
    };
    let of = |soft: Option<u64>, key| soft.map(|soft| soft.saturating_sub(used(key)));
    let (space, data) = podnet_core::rlimit::memory();
    [of(space, "VmSize:"), of(data, "VmData:")]
        .into_iter()
        .flatten()
        .min()
}

/// The plan of a guest that wants `want`, and the room that it holds.
pub(super) fn plan(want: Plan, mtu: usize, fixed: bool) -> (Plan, Room) {
    match left() {
        Some(left) => plan_in(left, want, mtu, fixed),
        None => (want, Room::default()),
    }
}

fn plan_in(left: u64, want: Plan, mtu: usize, fixed: bool) -> (Plan, Room) {
    let mut planned = PLANNED.lock().unwrap_or_else(PoisonError::into_inner);
    let plan = want.within(left.saturating_sub(*planned) / 2, mtu, fixed);
    *planned += plan.bytes();
    (plan, Room(plan.bytes()))
}

#[cfg(test)]
mod tests {
    use super::super::default_tcp_buffer;
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn a_plan_takes_smaller_buffers_and_then_fewer_flows() {
        for (room, mtu, fixed, want) in [
            // (the room, the MTU, a size of the file, buffer and flows).
            (64 * GIB, 65520, false, (1_048_560, 2048)),
            (4 * GIB, 65520, false, (262_140, 2048)),
            (GIB / 2, 65520, false, (262_140, 480)),
            (GIB / 2, 65520, true, (1_048_560, 96)),
            (GIB, 1500, false, (65_535, 2048)),
            (GIB / 8, 1500, false, (32_767, 992)),
            (1024, 65520, false, (262_140, 16)),
        ] {
            let plan = Plan {
                tcp_buffer: default_tcp_buffer(mtu),
                flows: 2048,
            };
            let got = plan.within(room, mtu, fixed);
            assert_eq!((got.tcp_buffer, got.flows), want, "{room} {mtu} {fixed}");
            assert!(got.bytes() <= room || got.flows == 16);
        }
    }

    #[test]
    fn the_guests_of_a_router_share_the_room() {
        let want = Plan {
            tcp_buffer: default_tcp_buffer(65520),
            flows: 2048,
        };
        let plans: Vec<_> = (0..4)
            .map(|_| plan_in(8 * GIB, want, 65520, false))
            .collect();
        let sum: u64 = plans.iter().map(|(plan, _)| plan.bytes()).sum();
        assert!(sum <= 8 * GIB, "{plans:?}");
        assert!(plans.iter().all(|(plan, _)| plan.flows >= 256), "{plans:?}");
        // A guest that ends gives its room back.
        let first = plans[0].0;
        drop(plans);
        assert_eq!(plan_in(8 * GIB, want, 65520, false).0, first);
    }
}
