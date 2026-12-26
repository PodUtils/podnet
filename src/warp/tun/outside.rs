//! The carrier of a session stays outside a TUN that takes the default routes.

use std::collections::HashSet;
use std::mem::ManuallyDrop;
use std::net::{IpAddr, TcpStream};
use std::os::fd::FromRawFd as _;

use crate::warp::masque::MasqueEndpoint;
use crate::warp::{MasqueSession, WarpClient};
use crate::ws_relay::Relay;

/// The addresses that a carrier of `client` can use. The first list is for the
/// session that is open now: each one needs a way outside the TUN. The second
/// one is for a later session: each other door of the device record, and each
/// host of the relay. `door`: the door of `--masque-endpoint`.
pub async fn addresses(
    client: &WarpClient,
    door: Option<&MasqueEndpoint>,
    relay: bool,
) -> (Vec<IpAddr>, Vec<IpAddr>) {
    // Issue 105: what goes through a proxy needs a way to the proxy only.
    let through = |host: String, port| match crate::egress::proxy_for(&host, port) {
        Some(proxy) => proxy.host,
        None => host,
    };
    let in_use = client.endpoint_in_use();
    let in_use = in_use.map(|addr| (addr.ip().to_string(), addr.port()));
    let mut later = Vec::new();
    match door {
        // A name can have addresses of a family that this host lacks.
        Some(door) => later.push((door.host().to_string(), door.port())),
        None => {
            let doors = client.device().masque_endpoints();
            later.extend(doors.iter().map(|d| (d.ip().to_string(), d.port())));
        }
    }
    if relay {
        let relay = match crate::ws_relay::active() {
            Some(relay) => Some(relay.clone()),
            None => Relay::from_env(None).ok(),
        };
        later.extend(relay.iter().flat_map(Relay::host_ports));
    }
    let resolved = |hosts: Vec<(String, u16)>| async move {
        let mut out: Vec<IpAddr> = Vec::new();
        for (host, port) in hosts {
            let found = crate::resolve::resolve(&through(host, port)).await;
            out.extend(found.unwrap_or_default());
        }
        out
    };
    let required = resolved(in_use.into_iter().collect()).await;
    let mut optional = resolved(later).await;
    let mut seen: HashSet<IpAddr> = required.iter().copied().collect();
    optional.retain(|ip| seen.insert(*ip));
    (required, optional)
}

/// The connected sockets of this process whose own address is one of `tunnel`,
/// by their inodes: the kernel sends their packets into the TUN. `None`: the
/// host has no `/proc`.
pub(super) fn inside(tunnel: &[IpAddr]) -> Option<HashSet<u64>> {
    let mut found = HashSet::new();
    for entry in std::fs::read_dir("/proc/self/fd").ok()?.flatten() {
        let inode = std::fs::read_link(entry.path()).ok().and_then(|link| {
            let inode = link.to_str()?.strip_prefix("socket:[")?;
            inode.strip_suffix(']')?.parse::<u64>().ok()
        });
        let fd = entry.file_name().to_str().and_then(|n| n.parse().ok());
        let (Some(inode), Some(fd)) = (inode, fd) else {
            continue;
        };
        // SAFETY: the value reads the two addresses of the descriptor, and
        // ManuallyDrop never closes it.
        let socket = ManuallyDrop::new(unsafe { TcpStream::from_raw_fd(fd) });
        let own = socket.local_addr().map(|a| a.ip().to_canonical());
        if socket.peer_addr().is_ok() && own.is_ok_and(|ip| tunnel.contains(&ip)) {
            found.insert(inode);
        }
    }
    Some(found)
}

/// Whether `session` goes outside the TUN: this process has no new connection
/// inside it since `before`. A carrier on UDP has no address of its own that
/// tells it, so the answer is no.
pub(super) fn is_outside(
    session: &MasqueSession,
    tunnel: &[IpAddr],
    before: Option<HashSet<u64>>,
) -> bool {
    let (Some(before), Some(now)) = (before, inside(tunnel)) else {
        return false;
    };
    !session.is_h3() && !session.is_wg() && now.is_subset(&before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_from_an_address_of_the_tunnel_is_found() {
        crate::test_host::need_loopback!();
        // 127.0.0.2 stands for the address of the tunnel.
        let tunnel: [IpAddr; 1] = ["127.0.0.2".parse().unwrap()];
        let count = || inside(&tunnel).unwrap().len();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let _outside = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let _bound = std::net::TcpListener::bind("127.0.0.2:0").unwrap();
        assert_eq!(count(), 0, "another address, and a socket with no peer");
        let socket = std::net::UdpSocket::bind("127.0.0.2:0").unwrap();
        socket.connect(listener.local_addr().unwrap()).unwrap();
        assert_eq!(count(), 1);
        drop(socket);
        assert_eq!(count(), 0);
    }
}
