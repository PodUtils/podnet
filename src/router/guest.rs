//! The guest wires of the router (T-248). A guest (a VM, a container, a host
//! behind one wire) uses the router as its gateway. The wire carries IPv4
//! packets. A stack of `pod-netstack` ends the TCP and the UDP of the guest,
//! and the router sends each flow to a network or a group, with the rules and
//! the groups of a door.
//!
//! ```yaml
//! guests:
//!   - wire: unix:/run/g.sock    # unix:/PATH (SOCK_SEQPACKET), tun:NAME or veth:NAME
//!     net: 10.66.0.0/24         # the guest net; the router is its first host
//!     via: egress               # a network or a group of the file
//!     user_rules: /home/u/net.rules  # optional: the rules of the user, before `rules`
//!     rules: /etc/r.rules       # optional: rules that go before `via`
//!     tailscale: warp           # optional: a network or a group for Tailscale in the guest
//!     allow_shadowed_rules: false
//!     mtu: 1500                 # optional (576 to 9000)
//! ```
//!
//! * TCP: the pump of the wire holds each new SYN, dials the target, and gives
//!   the SYN to the stack when the dial succeeds. A failed dial answers the
//!   SYN with a RST ([`tcp`]).
//! * UDP: a datagram goes over `Dial::datagrams` of the way that the rules
//!   choose. Each flow has a bounded queue and counters ([`udp`]).

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Result};
use serde::Deserialize;

use super::rules_layers::{self, Layers};
use super::user_rules::Keep;
use crate::network::{Class, Dial, Failure, Stage, Target, Way};
use crate::vnet::stack::window_buffer;

pub(super) mod absent;
pub mod alive;
pub mod guard;
pub mod halves;
mod host;
pub mod hot;
pub mod icmp;
pub mod life;
pub mod names;
pub mod policy;
pub mod publish;
mod publish_check;
mod publish_tcp;
pub mod pump;
pub mod room;
mod share;
pub mod tcp;
pub mod udp;
pub mod veth;
pub mod wire;

#[cfg(test)]
mod abort_tests;
#[cfg(test)]
mod alive_tests;
#[cfg(test)]
mod fake_udp_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod half_tests;
#[cfg(test)]
mod hot_tests;
#[cfg(test)]
mod icmp_tests;
#[cfg(test)]
pub(in crate::router) mod kit;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod proxy_tests;
#[cfg(test)]
mod publish_tcp_tests;
#[cfg(test)]
mod publish_udp_tests;
#[cfg(test)]
mod small_writes_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod udp_tests;
#[cfg(test)]
mod unix_eth_tests;
#[cfg(test)]
mod veth_tests;

pub use share::{FlowLimits, Groups, Shares};
pub use wire::{Opened, WireSpec};

/// The flows of a guest at one time by default: the held SYNs and the open
/// TCP flows ([`FlowLimits`]).
pub const MAX_FLOWS: usize = 2048;
/// The time that a dial for a held SYN may take when the file gives none. A
/// Linux guest gives up its connect after about 127 s.
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(30);
/// The MTU of a guest wire when the file gives none.
pub const DEFAULT_MTU: usize = 1500;
/// The TCP buffers of the stack of a guest when the file gives none: 16
/// segments of the MTU, from 64 KiB to 1 MiB (T-858), at a size of
/// [`window_buffer`]: 65535 at MTU 1500, 1048560 at MTU 65520. A buffer of a few segments stops a flow at each delayed ACK of the guest: at MTU
/// 65520, 64 KiB is one segment.
pub fn default_tcp_buffer(mtu: usize) -> usize {
    window_buffer((16 * mtu).clamp(64 * 1024, 1024 * 1024))
}

/// The fewest segments of the MTU that a TCP buffer of the stack holds. A
/// buffer of one segment stops a flow at each delayed ACK of the guest.
pub const TCP_BUFFER_SEGMENTS: usize = 4;

/// The TCP buffer that the stack of a guest uses: `requested`, raised to
/// [`TCP_BUFFER_SEGMENTS`] segments of the MTU and at a size of
/// [`window_buffer`], else [`default_tcp_buffer`].
pub fn effective_tcp_buffer(mtu: usize, requested: Option<usize>) -> usize {
    match requested {
        Some(bytes) => window_buffer(bytes.max(TCP_BUFFER_SEGMENTS * mtu)),
        None => default_tcp_buffer(mtu),
    }
}

/// The largest MTU of a `unix-eth:` wire (the default MTU of passt and of
/// UML guests); 9000 for the other wires.
pub const MAX_MTU_ETH: usize = 65520;

/// One `guests` entry of the file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestConfig {
    /// `unix:/PATH`, `tun:NAME` or `veth:NAME`.
    pub wire: String,
    /// The name of the guest (letters, digits, `-` and `_`): the id of a
    /// box for `remove-guest` (T-633). Optional.
    #[serde(default)]
    pub name: Option<String>,
    /// The guest net, `A.B.C.D/N` (8 to 30). The router has the first host
    /// address; a source address outside the net is dropped.
    pub net: String,
    /// A network or a group of the file.
    pub via: String,
    /// A rules file: its rules go first; `via` is the default.
    #[serde(default)]
    pub rules: Option<PathBuf>,
    /// A rules file of the user of the guest: its rules go before `rules`.
    /// No content of it ends the start ([`super::user_rules`]).
    #[serde(default)]
    pub user_rules: Option<PathBuf>,
    /// A network or a group of the file for a stock Tailscale in the guest
    /// ([`super::rules_layers`]): needs `dns: fake`.
    #[serde(default)]
    pub tailscale: Option<String>,
    /// Load a rules file in which an earlier rule shadows a later `reject`.
    #[serde(default)]
    pub allow_shadowed_rules: bool,
    /// The MTU of the wire (576 to 9000; default 1500).
    #[serde(default)]
    pub mtu: Option<usize>,
    /// The bytes of the send and of the receive buffer of each TCP flow of
    /// the stack (default [`default_tcp_buffer`] of the MTU). A large MTU
    /// wants more: the buffer holds few segments, and the guest delays the
    /// ACK of a lone segment.
    #[serde(default)]
    pub tcp_buffer: Option<usize>,
    /// The TCP flows of the guest at one time (default 2048).
    #[serde(default)]
    pub flows: Option<usize>,
    /// The UDP flows of the guest at one time (default 512).
    #[serde(default)]
    pub udp_flows: Option<usize>,
    /// The TCP flows of one source address (default: `flows`).
    #[serde(default)]
    pub source_flows: Option<usize>,
    /// The UDP flows of one source address (default: `udp_flows`).
    #[serde(default)]
    pub source_udp_flows: Option<usize>,
    /// `open` or `restricted` (T-634). Default: `restricted` with an allow
    /// list, else `open`.
    #[serde(default)]
    pub egress: Option<String>,
    /// `fake` (the fake-IP DNS on each UDP datagram to port 53) or `off`.
    /// Default: `fake` with `allow_domains` or `host_gateway`, else `off`.
    #[serde(default)]
    pub dns: Option<String>,
    /// The names that a restricted guest reaches: `NAME:PORT`,
    /// `*.NAME:PORT` or `.NAME:PORT`; `*` for each port.
    #[serde(default)]
    pub allow_domains: Vec<String>,
    /// The IPv4 nets that a restricted guest reaches: `A.B.C.D/N[:PORT]`.
    #[serde(default)]
    pub allow_cidrs: Vec<String>,
    /// The default blocks (default true). False lifts each block except the
    /// loopback and the link-local nets.
    #[serde(default)]
    pub default_blocks: Option<bool>,
    /// Block the addresses of the router host. The default is true.
    #[serde(default)]
    pub block_host: Option<bool>,
    /// The pinholes to unix sockets of the host: `NAME:PORT=unix:/PATH`.
    #[serde(default)]
    pub host_gateway: Vec<String>,
    /// The TCP or UDP ports of the guest that the host reaches:
    /// `[tcp:|udp:]HOST:PORT=A.B.C.D:PORT` ([`publish`]).
    #[serde(default)]
    pub publish: Vec<String>,
    /// The time that a dial can take (default [`DIAL_TIMEOUT`]).
    #[serde(default)]
    pub dial_timeout: Option<super::dial_limit::DialTimeout>,
}

impl GuestConfig {
    /// Check the keys of the guest that need no way: the wire, the net, the
    /// name and the MTU. `what` names the guest in an error.
    pub fn check(&self, what: &str) -> Result<(WireSpec, GuestNet)> {
        let wire: WireSpec = self
            .wire
            .parse()
            .map_err(|e| anyhow::anyhow!("{what}.wire: {e}"))?;
        let net: GuestNet = self
            .net
            .parse()
            .map_err(|e| anyhow::anyhow!("{what}.net: {e}"))?;
        if let Some(name) = &self.name {
            let good = !name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if !good {
                bail!("{what}.name: {name:?}: 1 to 64 letters, digits, - and _");
            }
        }
        let max = match wire {
            WireSpec::UnixEth(_) => MAX_MTU_ETH,
            _ => 9000,
        };
        if !(576..=max).contains(&self.mtu.unwrap_or(DEFAULT_MTU)) {
            bail!("{what}.mtu: give 576 to {max}");
        }
        publish::parse(what, &self.publish, net)?;
        if let Some(n) = self.tcp_buffer {
            if !(16 * 1024..=16 * 1024 * 1024).contains(&n) {
                bail!("{what}.tcp_buffer: give 16384 to 16777216");
            }
        }
        let keys = policy::Keys::parse(what, self)?;
        if self.tailscale.is_some() && !keys.fake_dns() {
            bail!("{what}.tailscale: it needs dns: fake (else each name of the guest is an address, and all goes over that network)");
        }
        Ok((wire, net))
    }
}

/// Check the `guests` of a file: the keys of each guest, a `via` of the
/// file, and no wire or name of an earlier guest.
pub fn check_file(guests: &[GuestConfig], is_way: impl Fn(&str) -> bool) -> Result<()> {
    let mut wires = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for (i, guest) in guests.iter().enumerate() {
        let what = format!("guests[{i}]");
        if !is_way(&guest.via) {
            bail!(
                "{what}.via: {:?} is not a network or a group of the file",
                guest.via
            );
        }
        if let Some(name) = guest.tailscale.as_ref().filter(|name| !is_way(name)) {
            bail!("{what}.tailscale: {name:?} is not a network or a group of the file");
        }
        let (wire, _) = guest.check(&what)?;
        if !wires.insert(wire.to_string()) {
            bail!(
                "{what}.wire: {:?} is the wire of an earlier guest",
                guest.wire
            );
        }
        if let Some(name) = &guest.name {
            if !names.insert(name.clone()) {
                bail!("{what}.name: {name:?} is the name of an earlier guest");
            }
        }
    }
    Ok(())
}

/// The net of a guest: its network address and its prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestNet {
    pub network: Ipv4Addr,
    pub prefix: u8,
}

impl GuestNet {
    fn mask(&self) -> u32 {
        u32::MAX
            .checked_shl(32 - u32::from(self.prefix))
            .unwrap_or(0)
    }

    /// The address of the router: the first host of the net.
    pub fn gateway(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.network) | 1)
    }

    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & self.mask() == u32::from(self.network)
    }
}

impl FromStr for GuestNet {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let bad = || anyhow::anyhow!("{text:?}: give A.B.C.D/N with N from 8 to 30");
        let (ip, prefix) = text.split_once('/').ok_or_else(bad)?;
        let ip: Ipv4Addr = ip.parse().map_err(|_| bad())?;
        let prefix: u8 = prefix.parse().map_err(|_| bad())?;
        if !(8..=30).contains(&prefix) {
            return Err(bad());
        }
        let mut net = GuestNet {
            network: ip,
            prefix,
        };
        net.network = Ipv4Addr::from(u32::from(ip) & net.mask());
        Ok(net)
    }
}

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
pub const COUNTERS: [(&str, &str, &str, &str); 23] = [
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

/// One guest wire of a router.
pub struct RouterGuest {
    pub wire: WireSpec,
    pub net: GuestNet,
    pub mtu: usize,
    /// The TCP buffers of the stack when the file gives them, raised to
    /// [`TCP_BUFFER_SEGMENTS`] segments ([`effective_tcp_buffer`]); `None`
    /// gives [`default_tcp_buffer`].
    pub tcp_buffer: Option<usize>,
    /// The network or the group of `via`.
    pub via: String,
    /// The rules, by their layers, and the way of `via` after them.
    pub layers: Arc<Layers>,
    /// The dial of TCP over the layers.
    pub dial: Arc<dyn Dial>,
    pub stats: Arc<GuestStats>,
    /// The flows with one side that ended.
    pub halves: halves::Halves,
    /// The limits of the flows, and the flows of each group of sources.
    pub shares: Arc<Shares>,
    /// The resolver of a name whose network resolves on this host (T-654):
    /// the chain of the process, unless a test sets another.
    pub resolve: std::sync::OnceLock<Arc<dyn pod_core::Resolve>>,
    /// The ports of the guest that the host reaches ([`publish`]).
    pub publish: Vec<publish::Publish>,
    /// The peer of the wire and the published listeners ([`life`]).
    pub life: life::GuestLife,
    /// The key `dial_timeout` ([`RouterGuest::open_limit`]); unset:
    /// [`DIAL_TIMEOUT`].
    pub open_limit: std::sync::OnceLock<Duration>,
    /// When the router asks whether the guest is still there
    /// ([`RouterGuest::alive`]); unset: the default of [`alive::Limits`].
    pub alive: std::sync::OnceLock<alive::Limits>,
    /// The part of the address space that the buffers can take.
    pub room: room::Room,
}

impl RouterGuest {
    /// The guest of `config`, over the `ways` of the router. `what` names
    /// the guest in an error (`guests[0]`, or `guest` for `add-guest`).
    pub(super) fn build(
        what: &str,
        config: &GuestConfig,
        ways: &std::collections::HashMap<String, Way>,
        keep: &Keep,
    ) -> Result<RouterGuest> {
        let (wire, net) = config.check(what)?;
        let mtu = config.mtu.unwrap_or(DEFAULT_MTU);
        let published = publish::parse(what, &config.publish, net)?;
        let keys = rules_layers::Keys {
            user_rules: config.user_rules.as_deref(),
            rules: config.rules.as_deref(),
            allow_shadowed: config.allow_shadowed_rules,
            tailscale: config.tailscale.as_deref(),
            via: &config.via,
        };
        let layers = Arc::new(Layers::build(what, &keys, ways, keep)?);
        let dial = layers.dial();
        let tcp_buffer = effective_tcp_buffer(mtu, config.tcp_buffer);
        if let Some(requested) = config.tcp_buffer.filter(|n| *n < TCP_BUFFER_SEGMENTS * mtu) {
            tracing::warn!(
                kind = "route.guest",
                "{what}.tcp_buffer: {requested} bytes is less than {TCP_BUFFER_SEGMENTS} segments of the MTU {mtu}; the guest uses {tcp_buffer} bytes"
            );
        }
        let want = room::Plan {
            tcp_buffer,
            flows: config.flows.unwrap_or(MAX_FLOWS),
        };
        let (plan, room) = room::plan(want, mtu, config.tcp_buffer.is_some());
        if plan != want {
            podnet_core::report::say(&format!(
                "route  {what}: this process has a limit of its memory (ulimit -v or RLIMIT_DATA): tcp_buffer {} (not {}), flows {} (not {})",
                plan.tcp_buffer, want.tcp_buffer, plan.flows, want.flows
            ));
        }
        let limits = FlowLimits::with(
            Some(plan.flows),
            config.udp_flows,
            config.source_flows.map(|n| match plan == want {
                true => n,
                false => n.min(plan.flows),
            }),
            config.source_udp_flows,
            1,
        )
        .map_err(|e| anyhow::anyhow!("{what}: {e}"))?;
        Ok(RouterGuest {
            wire,
            net,
            mtu,
            tcp_buffer: (config.tcp_buffer.is_some() || plan != want).then_some(plan.tcp_buffer),
            room,
            via: config.via.clone(),
            layers,
            dial,
            stats: Arc::new(GuestStats::default()),
            halves: halves::Halves::default(),
            shares: Shares::new(Arc::new(share::BySource), limits),
            resolve: std::sync::OnceLock::new(),
            publish: published,
            life: Default::default(),
            open_limit: config
                .dial_timeout
                .map_or_else(Default::default, |t| t.0.into()),
            alive: Default::default(),
        })
    }

    /// The resolver of the guard of a flow ([`guard`]).
    pub fn resolver(&self) -> Arc<dyn pod_core::Resolve> {
        self.resolve
            .get_or_init(|| crate::egress::resolver() as Arc<dyn pod_core::Resolve>)
            .clone()
    }

    /// Use `resolve` in place of the chain of the process (a test). It has no
    /// effect after the first flow.
    pub fn set_resolver(&self, resolve: Arc<dyn pod_core::Resolve>) {
        let _ = self.resolve.set(resolve);
    }

    /// When the router asks whether the guest is still there.
    pub fn alive(&self) -> alive::Limits {
        self.alive.get().copied().unwrap_or_default()
    }

    /// The time that a TCP dial, and the open of the socket of a UDP flow with
    /// the lookup of a name, can take: `dial_timeout`, else [`DIAL_TIMEOUT`].
    pub fn open_limit(&self) -> Duration {
        self.open_limit.get().copied().unwrap_or(DIAL_TIMEOUT)
    }

    /// The way for the datagrams of `target`: the rule that matches, else
    /// `via`. A rule that rejects the target is an error.
    pub fn way_for(&self, target: &Target) -> Result<Way, Failure> {
        let pick = self.layers.pick(target, true);
        pick.way.ok_or_else(|| {
            Failure::new(
                Stage::Connect,
                Class::Policy,
                format!(
                    "{target} is refused by {}",
                    pick.rule.as_deref().unwrap_or("the rules")
                ),
            )
        })
    }

    /// The label of the way, for a log line.
    pub fn label(&self) -> String {
        self.dial.label()
    }

    /// The status document of the guest.
    pub fn status(&self) -> serde_json::Value {
        let limits = self.shares.limits();
        let (half_closed, half_closed_oldest) = self.halves.get();
        let mut status = serde_json::json!({
            "wire": self.wire.to_string(),
            "net": format!("{}/{}", self.net.network, self.net.prefix),
            "via": self.label(),
            "layers": self.layers.json(),
            "publish": self
                .publish
                .iter()
                .map(|p| match p.proto {
                    publish::Proto::Tcp => format!("{}={}", p.listen, p.to),
                    publish::Proto::Udp => format!("udp:{}={}", p.listen, p.to),
                })
                .collect::<Vec<_>>(),
            "tcp_buffer": effective_tcp_buffer(self.mtu, self.tcp_buffer),
            "dial_timeout": self.open_limit().as_secs(),
            "flows": {
                "tcp": limits.tcp,
                "udp": limits.udp,
                "tcp_share": limits.tcp_share,
                "udp_share": limits.udp_share,
                "half_closed": half_closed,
                "half_closed_oldest": half_closed_oldest,
            },
            "counters": self.stats.json(),
        });
        for (key, value) in self.life.json() {
            status[key] = value;
        }
        status
    }

    /// Open the wire.
    pub fn open(&self, replace: bool) -> Result<Opened> {
        self.wire.open(replace)
    }

    /// Serve the guest on the open wire until the wire fails, with no
    /// policy keys ([`policy::Policy::none`]).
    pub async fn serve(self: Arc<Self>, opened: Opened) -> Result<()> {
        self.serve_with(opened, Arc::new(policy::Policy::none()))
            .await
    }

    /// Serve the guest on the open wire with `policy` (T-634).
    pub async fn serve_with(
        self: Arc<Self>,
        opened: Opened,
        policy: Arc<policy::Policy>,
    ) -> Result<()> {
        pump::Pump::new(self, policy)?.run(opened).await
    }

    /// [`RouterGuest::serve_with`]; `ack` gets `()` when the pump serves:
    /// its published listeners and its wire are in the reactor. An error
    /// before that drops `ack`.
    pub async fn serve_acked(
        self: Arc<Self>,
        opened: Opened,
        policy: Arc<policy::Policy>,
        ack: Option<tokio::sync::oneshot::Sender<()>>,
    ) -> Result<()> {
        pump::Pump::new(self, policy)?.run_acked(opened, ack).await
    }
}
