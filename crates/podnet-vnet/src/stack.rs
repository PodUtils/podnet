//! The userspace IP stack: `pod-netstack` (PodUtils/podcrates) at its old
//! path.
//!
//! A [`NetStack`] owns a private IPv4/IPv6 address space and implements the
//! TCP and UDP state machines for it. Its link layer is an in-process packet
//! queue ([`crate::device::LinkDevice`]), so the stack never issues a
//! kernel `AF_INET` call. The policy of this crate is its hooks: the
//! [`Acl`](crate::policy::Acl) is the `admit` of [`StackConfig`] and the
//! [`Resolver`](crate::dns::Resolver) its `gateway_service` (at
//! `10.66.0.1:53`). The §9.1 proof of `net doctor` stays here.

use std::io;
use std::net::IpAddr;

use pod_netstack::smoltcp::iface::{Config as IfaceConfig, Interface, SocketSet};
use pod_netstack::smoltcp::socket::tcp;
use pod_netstack::smoltcp::time::Instant as SmolInstant;
use pod_netstack::smoltcp::wire::{
    HardwareAddress, IpAddress, IpCidr, IpEndpoint, IpListenEndpoint,
};

use crate::addr::VirtAddr;
use crate::device::LinkDevice;

/// The datagrams of one virtual UDP socket, at its old name.
pub use pod_netstack::stack::UdpDatagrams as VnetDatagrams;
pub use pod_netstack::stack::*;

/// `stack` with no reader of its events, for its whole life. A [`NetStack`]
/// keeps no event before the first `take_events`, and each event after it until
/// somebody reads it (two for a connection, one for a datagram). With its
/// receiver taken and gone, no later call can start a queue that nobody reads.
pub fn without_events(mut stack: NetStack) -> NetStack {
    drop(stack.take_events());
    stack
}

/// The size of a TCP buffer that the stack uses for `bytes`: 65535 shifted by
/// the scale of the window, the next one to `bytes`, or `bytes` up to 65535.
/// The first window of a connection has no scale. With such a size, it is the
/// buffer and not more, so no peer can send data past the end of the buffer.
/// Each [`StackConfig::tcp_buffer`] of podnet goes through this function.
pub const fn window_buffer(bytes: usize) -> usize {
    let mut scale = 0;
    while (65536 << scale) < bytes && scale < 14 {
        scale += 1;
    }
    if scale == 0 && bytes < 65535 {
        bytes
    } else {
        65535 << scale
    }
}

fn from_smoltcp(ip: IpAddress) -> IpAddr {
    IpAddr::from(ip)
}

mod proof;
pub use proof::{loopback_proof, loopback_round_trip, ProofReport};

/// Small helper namespace so the integration helper does not need a public
/// alias for `Vec<u8>`.
pub mod net {
    use std::net::IpAddr;

    /// The default local address this crate uses for loopback tests.
    pub const LOCAL_IP: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(10, 66, 0, 2));
}

#[cfg(test)]
mod tests;
