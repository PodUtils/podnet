//! The socket families of the host for `podnet link carriers` (GitHub
//! #946). `Carrier::available` of `pod-link` makes no socket for the TCP
//! and UDP carriers (PodUtils/podcrates@T-1973: a probe holds no port). This
//! probe asks the host once for each report: a TCP bind of `127.0.0.1:0`, a
//! TCP connect to `127.0.0.1:1` (a refusal of the port is an allowed
//! socket) and a UDP bind of `127.0.0.1:0`. Each socket closes at once. Only
//! EACCES and EPERM count: another error says nothing of the host.

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

/// The socket family of a carrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Tcp,
    Udp,
}

/// The family of the carrier `name`, when it makes IP sockets.
pub fn family_of(name: &str) -> Option<Family> {
    match name {
        "tcp" | "ws" | "h2" | "poll" | "sse" | "chunked" | "httppoll" => Some(Family::Tcp),
        "quic" | "udp" | "dns" => Some(Family::Udp),
        _ => None,
    }
}

/// The answers of the host: the refusal of each socket, or `None`.
#[derive(Debug, Default, Clone)]
pub struct Probe {
    pub tcp_bind: Option<String>,
    pub tcp_connect: Option<String>,
    pub udp_bind: Option<String>,
}

/// The text of `result` when the host refused the socket.
fn refused(what: &str, result: io::Result<()>) -> Option<String> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Some(format!("{what}: {e}")),
        _ => None,
    }
}

/// Ask the host.
pub fn probe() -> Probe {
    let one: SocketAddr = ([127, 0, 0, 1], 1).into();
    Probe {
        tcp_bind: refused(
            "bind 127.0.0.1:0",
            TcpListener::bind("127.0.0.1:0").map(drop),
        ),
        // The probe dials only when the egress policy of the process allows it.
        tcp_connect: match crate::policy::permit("127.0.0.1", 1) {
            Ok(_) => refused(
                "connect 127.0.0.1:1",
                TcpStream::connect_timeout(&one, Duration::from_millis(500)).map(drop),
            ),
            Err(_) => None,
        },
        // egress-exempt: a local bind of port 0 for the probe, closed at once.
        udp_bind: refused("bind 127.0.0.1:0", UdpSocket::bind("127.0.0.1:0").map(drop)),
    }
}

const RULE: &str = "a seccomp or LSM rule, or a policy of the host";

/// The verdict for a carrier of `family` that `pod-link` gives as
/// available: `Err` with the reason when the host refuses each socket of
/// the family; else `Ok` with the limit of the host, if it has one.
pub fn verdict(family: Family, host: &Probe) -> Result<Option<String>, String> {
    match (family, &host.tcp_bind, &host.tcp_connect, &host.udp_bind) {
        (Family::Tcp, Some(bind), Some(connect), _) => Err(format!(
            "this host refuses TCP sockets ({bind}; {connect}): {RULE}; give the unix carrier (podnet net doctor)"
        )),
        (Family::Tcp, Some(bind), None, _) => Ok(Some(format!(
            "dial only: this host refuses the TCP listener ({bind})"
        ))),
        (Family::Tcp, None, Some(connect), _) => Ok(Some(format!(
            "listen only: this host refuses a TCP connect ({connect})"
        ))),
        (Family::Udp, _, _, Some(bind)) => Err(format!(
            "this host refuses UDP sockets ({bind}): {RULE}; give a TCP carrier or the unix carrier (podnet net doctor)"
        )),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of the limit, or of the reason.
    type Want = Result<Option<&'static str>, &'static str>;

    /// GitHub #946: each set of answers of the host, for each family.
    #[test]
    fn each_answer_of_the_host_gives_its_verdict() {
        let no = || Some("bind 127.0.0.1:0: Permission denied (os error 13)".to_string());
        let host = |tcp_bind, tcp_connect, udp_bind| Probe {
            tcp_bind,
            tcp_connect,
            udp_bind,
        };
        let cases: [(Family, Probe, Want); 8] = [
            (Family::Tcp, host(None, None, None), Ok(None)),
            (Family::Udp, host(None, None, None), Ok(None)),
            (
                Family::Tcp,
                host(no(), no(), None),
                Err("this host refuses TCP sockets"),
            ),
            (Family::Tcp, host(no(), None, None), Ok(Some("dial only"))),
            (Family::Tcp, host(None, no(), None), Ok(Some("listen only"))),
            (Family::Tcp, host(None, None, no()), Ok(None)),
            (
                Family::Udp,
                host(None, None, no()),
                Err("this host refuses UDP sockets"),
            ),
            (Family::Udp, host(no(), no(), None), Ok(None)),
        ];
        for (family, probe, want) in cases {
            let got = verdict(family, &probe);
            match (&got, want) {
                (Ok(None), Ok(None)) => {}
                (Ok(Some(limit)), Ok(Some(want))) => assert!(limit.starts_with(want), "{limit}"),
                (Err(why), Err(want)) => {
                    assert!(
                        why.starts_with(want) && why.contains("podnet net doctor"),
                        "{why}"
                    )
                }
                _ => panic!("{family:?} {probe:?}: {got:?}"),
            }
        }
        assert_eq!(family_of("sse"), Some(Family::Tcp));
        assert_eq!(family_of("dns"), Some(Family::Udp));
        assert_eq!(family_of("unix"), None);
    }

    /// This host answers with no refusal of a socket that it allows.
    #[test]
    fn the_probe_of_this_host_runs() {
        let _ = probe();
    }
}
