//! The counters of a guest wire, for the status document and the metrics.

use std::sync::atomic::{AtomicU64, Ordering};

/// The counters of a guest. A counter only grows, except the gauges
/// `tcp_open`, `publish_waiting`, `publish_open`, `udp_open` and
/// `fake_names`.
#[derive(Debug, Default)]
pub struct GuestStats {
    /// Dials started for a held SYN.
    pub tcp_dialed: AtomicU64,
    /// SYNs answered with a RST: the dial failed or a rule refused it.
    pub tcp_refused: AtomicU64,
    /// SYNs dropped at the limit of TCP flows (the guest sends them again).
    pub tcp_syn_dropped: AtomicU64,
    /// TCP flows open now.
    pub tcp_open: AtomicU64,
    /// Silent TCP flows that ended for a new one at the limit of flows.
    pub tcp_ended_for_new: AtomicU64,
    /// TCP flows that the guest cut and whose way carries no reset: the target
    /// got a clean end after a part (T-1041).
    pub tcp_reset_unavailable: AtomicU64,
    /// Connections to the published TCP ports: the ones that wait for the
    /// guest to answer, the open ones, and the ones refused at the limit.
    pub publish_waiting: AtomicU64,
    pub publish_open: AtomicU64,
    pub publish_refused: AtomicU64,
    /// UDP flows made.
    pub udp_flows: AtomicU64,
    /// UDP flows that have a place now.
    pub udp_open: AtomicU64,
    /// Datagrams sent out, and datagrams sent to the guest.
    pub udp_up: AtomicU64,
    pub udp_down: AtomicU64,
    /// Datagrams lost at a full queue (a flow is slow), up and down.
    pub udp_queue_dropped: AtomicU64,
    /// Datagrams over the size that the wire carries (down).
    pub udp_oversize: AtomicU64,
    /// Datagrams refused: a rule, a way with no UDP, or the limit of flows.
    pub udp_refused: AtomicU64,
    /// New TCP and UDP flows refused at the share of their source (T-345).
    pub share_refused: AtomicU64,
    /// New TCP and UDP flows that the policy of the guest refused (T-634).
    pub policy_refused: AtomicU64,
    /// Packets dropped by the screen of the wire: a source outside the net,
    /// a destination that the router does not route, a protocol other than
    /// TCP and UDP, or IPv6.
    pub dropped: AtomicU64,
    /// The counters of the stack (`NetStats`), copied at each pass of the
    /// housekeeping: the datagrams it lost at the full backlog of a port,
    /// the datagrams to the guest it lost, and the datagrams over its size.
    pub stack_udp_rx_dropped: AtomicU64,
    pub stack_udp_tx_dropped: AtomicU64,
    pub stack_udp_oversize: AtomicU64,
    /// Datagrams to a published UDP port while no peer was on the wire.
    pub publish_udp_no_peer: AtomicU64,
    /// The names that have a fake address (`dns: fake`).
    pub fake_names: AtomicU64,
}

/// The counters that the status document and the metrics give: the key of
/// the status, the name of the metric, the type and the help.
pub const COUNTERS: [(&str, &str, &str, &str); 24] = [
    (
        "tcp_dialed",
        "podnet_route_guest_tcp_dialed_total",
        "counter",
        "Dials for the SYNs of the guest.",
    ),
    (
        "tcp_refused",
        "podnet_route_guest_tcp_refused_total",
        "counter",
        "SYNs of the guest answered with a RST.",
    ),
    (
        "tcp_syn_dropped",
        "podnet_route_guest_tcp_syn_dropped_total",
        "counter",
        "SYNs of the guest dropped at the limit of flows.",
    ),
    (
        "tcp_open",
        "podnet_route_guest_tcp_open",
        "gauge",
        "TCP flows of the guest that are open.",
    ),
    (
        "tcp_ended_for_new",
        "podnet_route_guest_tcp_ended_for_new_total",
        "counter",
        "Silent TCP flows that ended for a new one at the limit of flows.",
    ),
    (
        "tcp_reset_unavailable",
        "podnet_route_guest_tcp_reset_unavailable_total",
        "counter",
        "TCP flows that the guest cut and whose target got a clean end: the way carries no reset.",
    ),
    (
        "publish_waiting",
        "podnet_route_guest_publish_waiting",
        "gauge",
        "Connections to the published TCP ports that wait for the guest to answer.",
    ),
    (
        "publish_open",
        "podnet_route_guest_publish_open",
        "gauge",
        "Connections to the published TCP ports of the guest that are open.",
    ),
    (
        "publish_refused",
        "podnet_route_guest_publish_refused_total",
        "counter",
        "Connections to the published TCP ports refused at the limit of flows.",
    ),
    (
        "udp_flows",
        "podnet_route_guest_udp_flows_total",
        "counter",
        "UDP flows of the guest since the start.",
    ),
    (
        "udp_open",
        "podnet_route_guest_udp_open",
        "gauge",
        "UDP flows of the guest that are open.",
    ),
    (
        "udp_up",
        "podnet_route_guest_udp_up_total",
        "counter",
        "Datagrams sent out for the guest.",
    ),
    (
        "udp_down",
        "podnet_route_guest_udp_down_total",
        "counter",
        "Datagrams sent to the guest.",
    ),
    (
        "udp_queue_dropped",
        "podnet_route_guest_udp_queue_dropped_total",
        "counter",
        "Datagrams lost at the full queue of a flow.",
    ),
    (
        "udp_oversize",
        "podnet_route_guest_udp_oversize_total",
        "counter",
        "Datagrams to the guest over the size of the wire.",
    ),
    (
        "udp_refused",
        "podnet_route_guest_udp_refused_total",
        "counter",
        "Datagrams refused by a rule, a way with no UDP or the limit of flows.",
    ),
    (
        "share_refused",
        "podnet_route_guest_share_refused_total",
        "counter",
        "New flows refused at the share of their source.",
    ),
    (
        "policy_refused",
        "podnet_route_guest_policy_refused_total",
        "counter",
        "New flows refused by the policy of the guest: a block, an allow list or a fake address.",
    ),
    (
        "dropped",
        "podnet_route_guest_dropped_total",
        "counter",
        "Packets of the guest dropped by the screen of the wire.",
    ),
    (
        "stack_udp_rx_dropped",
        "podnet_route_guest_stack_udp_rx_dropped_total",
        "counter",
        "Datagrams of the guest that the stack lost at the full backlog of a port.",
    ),
    (
        "stack_udp_tx_dropped",
        "podnet_route_guest_stack_udp_tx_dropped_total",
        "counter",
        "Datagrams to the guest that the stack lost.",
    ),
    (
        "stack_udp_oversize",
        "podnet_route_guest_stack_udp_oversize_total",
        "counter",
        "Datagrams over what the stack carries (a refused send, or fragments it cannot join).",
    ),
    (
        "publish_udp_no_peer",
        "podnet_route_guest_publish_udp_no_peer_total",
        "counter",
        "Datagrams to a published UDP port that no peer of the wire could take.",
    ),
    (
        "fake_names",
        "podnet_route_guest_fake_names",
        "gauge",
        "Names of the guest that have a fake address.",
    ),
];

impl GuestStats {
    fn counter(&self, key: &str) -> &AtomicU64 {
        match key {
            "tcp_dialed" => &self.tcp_dialed,
            "tcp_refused" => &self.tcp_refused,
            "tcp_syn_dropped" => &self.tcp_syn_dropped,
            "tcp_open" => &self.tcp_open,
            "tcp_ended_for_new" => &self.tcp_ended_for_new,
            "tcp_reset_unavailable" => &self.tcp_reset_unavailable,
            "publish_waiting" => &self.publish_waiting,
            "publish_open" => &self.publish_open,
            "publish_refused" => &self.publish_refused,
            "udp_flows" => &self.udp_flows,
            "udp_open" => &self.udp_open,
            "udp_up" => &self.udp_up,
            "udp_down" => &self.udp_down,
            "udp_queue_dropped" => &self.udp_queue_dropped,
            "udp_oversize" => &self.udp_oversize,
            "udp_refused" => &self.udp_refused,
            "share_refused" => &self.share_refused,
            "policy_refused" => &self.policy_refused,
            "stack_udp_rx_dropped" => &self.stack_udp_rx_dropped,
            "stack_udp_tx_dropped" => &self.stack_udp_tx_dropped,
            "stack_udp_oversize" => &self.stack_udp_oversize,
            "publish_udp_no_peer" => &self.publish_udp_no_peer,
            "fake_names" => &self.fake_names,
            _ => &self.dropped,
        }
    }

    /// The counters as a JSON object.
    pub fn json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for (key, ..) in COUNTERS {
            map.insert(key.into(), self.counter(key).load(Ordering::Relaxed).into());
        }
        map.into()
    }

    pub(crate) fn add(&self, counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}
