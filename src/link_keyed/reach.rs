//! The quick end of a dial of a carrier of datagrams, `quic` or `udp`
//! (T-718). A QUIC endpoint and the KCP of `pod-link` send from a socket
//! that is not connected, so an ICMP "port unreachable" does not come back
//! as an error, and a dial to a port with no listener waits for the time
//! limit of the handshake. [`no_answer`] runs beside the dial: a UDP socket
//! that is connected to the address of the listener sends one empty
//! datagram. The kernel gives ECONNREFUSED to the next receive of that
//! socket when the far host has no socket at the port, and ENETUNREACH or
//! EHOSTUNREACH when no route reaches the address. An empty datagram is no
//! packet of QUIC or of KCP: a listener drops it.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use pod_core::{Resolve, Target};
use pod_link::{CarrierError, CarrierErrorKind};
use tokio::net::UdpSocket;
use tokio::time::{timeout, Instant};

/// The waits for an answer after each empty datagram: three datagrams in
/// about 1.4 s, then the probe stops and the dial goes on alone.
const WAITS: [Duration; 3] = [
    Duration::from_millis(200),
    Duration::from_millis(400),
    Duration::from_millis(800),
];

/// The time limit of the resolution of a name for the probe.
const RESOLVE_LIMIT: Duration = Duration::from_secs(10);

/// The words of podnet for an error of a UDP socket toward `at`, when the
/// error says that no listener can answer.
pub fn words(e: &io::Error, at: SocketAddr) -> Option<String> {
    let what = match e.kind() {
        io::ErrorKind::ConnectionRefused => {
            return Some(format!(
                "no listener answers at {at}: check the address and the port, and that podnet link listen runs there"
            ))
        }
        io::ErrorKind::NetworkUnreachable => "the network",
        io::ErrorKind::HostUnreachable => "the host",
        _ => return None,
    };
    Some(format!(
        "no route reaches {at}: {what} is unreachable from this host; check the address and the routes of this host"
    ))
}

/// Wait for the sign that no listener can answer at `target` through the
/// carrier `carrier`: then the error of the carrier (exit 69). With no such
/// sign (a listener, a host that sends no ICMP, a name that does not
/// resolve), the future never ends: the dial beside it decides.
pub async fn no_answer(
    carrier: &'static str,
    target: &Target,
    resolver: &dyn Resolve,
) -> CarrierError {
    if let Some((at, e)) = refusal(target, resolver).await {
        if let Some(words) = words(&e, at) {
            tracing::debug!(error = %e, "{carrier}: the probe of {at}");
            return CarrierError::new(carrier, CarrierErrorKind::NotFound, words);
        }
    }
    std::future::pending().await
}

/// The first error of a UDP socket toward the address of `target` that
/// [`words`] knows, with that address.
async fn refusal(target: &Target, resolver: &dyn Resolve) -> Option<(SocketAddr, io::Error)> {
    let at = match target {
        Target::Addr(addr) => *addr,
        Target::Name { host, port } => {
            let deadline = Instant::now() + RESOLVE_LIMIT;
            *resolver
                .resolve(host, *port, deadline)
                .await
                .ok()?
                .first()?
        }
    };
    // A destination that the policy refuses gets no probe: the dial
    // decides alone.
    crate::policy::permit(&at.ip().to_string(), at.port()).ok()?;
    let any: SocketAddr = match at {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(any).await.ok()?;
    let known = |e: io::Error| words(&e, at).is_some().then_some((at, e));
    if let Err(e) = socket.connect(at).await {
        return known(e);
    }
    let mut buf = [0u8; 64];
    for wait in WAITS {
        if let Err(e) = socket.send(&[]).await {
            return known(e);
        }
        match timeout(wait, socket.recv(&mut buf)).await {
            Ok(Err(e)) => return known(e),
            // A datagram came back: something answers there.
            Ok(Ok(_)) => return None,
            Err(_) => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_name_the_cause_without_the_os_text() {
        let at: SocketAddr = "127.0.0.1:9".parse().unwrap();
        let cases = [
            (
                io::ErrorKind::ConnectionRefused,
                Some("no listener answers at 127.0.0.1:9"),
            ),
            (
                io::ErrorKind::NetworkUnreachable,
                Some("the network is unreachable"),
            ),
            (
                io::ErrorKind::HostUnreachable,
                Some("the host is unreachable"),
            ),
            (io::ErrorKind::TimedOut, None),
        ];
        for (kind, want) in cases {
            let got = words(&io::Error::from(kind), at);
            match want {
                Some(want) => {
                    let got = got.unwrap();
                    assert!(got.contains(want), "{kind:?}: {got}");
                    assert!(!got.contains("os error"), "{got}");
                }
                None => assert!(got.is_none(), "{kind:?}"),
            }
        }
    }
}
