//! Origin connections: TCP, TLS, unix sockets, and TLS over unix.

use std::sync::Once;

#[cfg(test)]
mod bind_tests;
pub mod loopback;

use anyhow::{Context, Result};
use tokio::io::{AsyncRead, AsyncWrite};

pub trait AsyncReadWrite: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncReadWrite for T {}

pub type BoxedIo = Box<dyn AsyncReadWrite>;

/// Make `path` free for a new unix listener (issues 202 and 115, and the
/// rule of podssh): a socket that answers belongs to another process and
/// is refused (exit 69), unless `replace`; a stale socket file is removed;
/// another kind of file is never removed (exit 64).
#[cfg(unix)]
pub fn claim_socket_path(path: &std::path::Path, replace: bool) -> Result<()> {
    use crate::exit::{fault, Fault};
    use std::os::unix::fs::FileTypeExt as _;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            if !replace && socket_answers(path) {
                return Err(fault(
                    Fault::Unavailable,
                    anyhow::anyhow!(
                        "unix:{} is served by another process (podnet ps; podnet stop NAME, or --detach --replace where the command has it)",
                        path.display()
                    ),
                ));
            }
            // T-616: a stale socket of another user (a shared /tmp) cannot
            // be removed: exit 69 with the step.
            std::fs::remove_file(path).map_err(|e| {
                let what = format!("removing the old socket unix:{}: {e}", path.display());
                match e.kind() {
                    std::io::ErrorKind::PermissionDenied => fault(
                        Fault::Unavailable,
                        anyhow::anyhow!(
                            "{what}; another user's socket is there: give another path"
                        ),
                    ),
                    _ => fault(Fault::OsError, anyhow::anyhow!(what)),
                }
            })?;
            Ok(())
        }
        Ok(_) => Err(fault(
            Fault::Usage,
            anyhow::anyhow!("unix:{} exists and is not a socket", path.display()),
        )),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).with_context(|| format!("unix:{}", path.display())),
    }
}

/// Whether a process serves the unix socket at `path` (issue 115, T-534):
/// the probe of pod-core (3 connects, 50 ms apart; COORD-117,
/// PodUtils/podcrates@T-1209).
#[cfg(unix)]
pub use pod_core::files::socket_answers;

/// The kind of the address of a listener: the next step of a refused bind
/// depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    /// A TCP or UDP address (HOST:PORT).
    Ip,
    /// A unix socket (unix:PATH) in a directory that this process cannot
    /// write, or whose directory podnet did not test.
    Unix,
    /// A unix socket in a directory that this process can write and search
    /// (`access(2)`): a refused bind is a refusal of the host (T-536).
    UnixWritableDir,
    /// A device or another kind (a TUN or veth wire): the class, no step.
    Other,
    /// A UDP port above 1023 (GitHub #748): a refusal is a host that gives
    /// no UDP, not a port that needs privilege.
    Udp,
    /// A UDP port below 1024.
    UdpPrivileged,
    /// A TCP port above 1023 (#774): a refusal is a host that refuses the
    /// TCP listener, not a port that needs privilege.
    IpUnprivileged,
    /// A TCP port from 1 to 1023.
    IpPrivileged,
}

/// The port of the first `IP:PORT` in `text` (a word, with the marks of a
/// line around it taken off), if there is one. A word can have a scheme and
/// a path (`tcp://127.0.0.1:18501`, `http://[::1]:8080/`, GitHub #840), or
/// the name `localhost`.
fn port_in(text: &str) -> Option<u16> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| matches!(c, ':' | ',' | ';' | '"' | '\'' | '(' | ')')))
        .map(|w| w.split_once("://").map_or(w, |(_, rest)| rest))
        .map(|w| w.split_once('/').map_or(w, |(addr, _)| addr))
        .find_map(|w| match w.parse::<std::net::SocketAddr>() {
            Ok(addr) => Some(addr.port()),
            Err(_) => w.strip_prefix("localhost:")?.parse().ok(),
        })
}

/// The kind of the unix listener at `path`: [`Listener::UnixWritableDir`]
/// when this process can write and search the directory of `path`, else
/// [`Listener::Unix`].
#[cfg(unix)]
pub fn unix_listener(path: &std::path::Path) -> Listener {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => std::path::Path::new("."),
    };
    let Ok(text) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return Listener::Unix;
    };
    // SAFETY: access(2) reads the path of a CString that lives to the end
    // of the call.
    if unsafe { libc::access(text.as_ptr(), libc::W_OK | libc::X_OK) } == 0 {
        Listener::UnixWritableDir
    } else {
        Listener::Unix
    }
}

/// The next step for a refused bind of a `listener` with the error `kind`.
/// `None` for an error that is not a refused bind.
pub fn bind_step(listener: Listener, kind: std::io::ErrorKind) -> Option<&'static str> {
    use std::io::ErrorKind::{AddrInUse, AddrNotAvailable, NotFound, PermissionDenied};
    Some(match (listener, kind) {
        (Listener::Ip, AddrInUse) => {
            "another process has this address; give another port (port 0 gives a free one), or a unix socket (unix:PATH) where the command takes one"
        }
        (Listener::Ip, PermissionDenied) => {
            "this host refuses the bind (a port below 1024 needs privilege, and some hosts refuse each TCP listener); give a port above 1023, or a unix socket (unix:PATH) where the command takes one (podnet net doctor)"
        }
        (Listener::IpUnprivileged | Listener::IpPrivileged, AddrInUse | AddrNotAvailable) => {
            return bind_step(Listener::Ip, kind)
        }
        (Listener::IpUnprivileged, PermissionDenied) => {
            "this host refuses the TCP listener (a seccomp or LSM rule, or a policy of the host); give a unix socket (unix:PATH) where the command takes one (podnet net doctor)"
        }
        (Listener::IpPrivileged, PermissionDenied) => {
            "a port below 1024 needs privilege; give a port above 1023 (podnet net doctor)"
        }
        (Listener::Udp | Listener::UdpPrivileged, AddrInUse) => {
            "another process has this UDP port; give another port (port 0 gives a free one)"
        }
        (Listener::Udp, PermissionDenied) => {
            "this host refuses UDP sockets (a seccomp rule or a policy of the host): this command needs UDP and cannot run here (podnet net doctor)"
        }
        (Listener::UdpPrivileged, PermissionDenied) => {
            "a port below 1024 needs privilege; give a port above 1023 (podnet net doctor)"
        }
        (Listener::Ip | Listener::Udp | Listener::UdpPrivileged, AddrNotAvailable) => {
            "no interface of this host has this address; give 127.0.0.1, 0.0.0.0 or an address of this host"
        }
        (Listener::Unix, AddrInUse) => {
            "another socket is at this path; stop its process, or give another path"
        }
        (Listener::Unix, PermissionDenied) => {
            "the directory of the socket is not writable; give a path in a directory that you can write"
        }
        (Listener::Unix, AddrNotAvailable) => "give a path on a local file system",
        (Listener::Unix, NotFound) => {
            "the directory of the socket does not exist; create it, or give a path in a directory that exists"
        }
        (Listener::UnixWritableDir, PermissionDenied) => {
            "the directory of the socket is writable: this host refuses the unix listener (a seccomp or LSM rule); give a TCP address where the command takes one (podnet net doctor)"
        }
        (Listener::UnixWritableDir, kind) => return bind_step(Listener::Unix, kind),
        _ => return None,
    })
}

/// Give a refused bind of a TCP or UDP address (`AddrInUse`,
/// `PermissionDenied`, `AddrNotAvailable` in the chain of `err`) the class
/// `Fault::Unavailable` (exit 69), and the next step (T-515, T-523). Another
/// error stays as it is.
pub fn bind_fault(err: anyhow::Error) -> anyhow::Error {
    bind_fault_of(Listener::Ip, err)
}

/// [`bind_fault`] for a UDP socket on `port` (GitHub #748).
pub fn bind_fault_udp(port: u16) -> impl FnOnce(anyhow::Error) -> anyhow::Error {
    let listener = if (1..1024).contains(&port) {
        Listener::UdpPrivileged
    } else {
        Listener::Udp
    };
    move |err| bind_fault_of(listener, err)
}

/// [`bind_fault`] for a unix socket at `path`. `NotFound` (a directory that
/// does not exist) is a refused bind too. `PermissionDenied` names the
/// directory only when this process cannot write it ([`unix_listener`]).
#[cfg(unix)]
pub fn bind_fault_unix(path: &std::path::Path) -> impl FnOnce(anyhow::Error) -> anyhow::Error {
    let listener = unix_listener(path);
    move |err| bind_fault_of(listener, err)
}

/// The check of a unix socket that an origin flag names (`tunnel --unix`,
/// `share --mode proxy --unix`), with one code for each fault (GitHub
/// #878, T-738): a path that does not exist is 66 (no-input), a path that
/// is not a socket is 64 (usage), and another error of the path (for
/// example no permission on a directory) is 69 (unavailable). The line is
/// `FLAG PATH: CAUSE`.
#[cfg(unix)]
pub fn unix_origin(flag: &str, path: &std::path::Path) -> Result<()> {
    use crate::exit::{fault, Fault};
    use std::os::unix::fs::FileTypeExt as _;
    let (class, why) = match std::fs::metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => return Ok(()),
        Ok(_) => (Fault::Usage, "not a unix socket".to_string()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (
            Fault::NoInput,
            "no such socket (start the origin first)".to_string(),
        ),
        Err(err) => (Fault::Unavailable, err.to_string()),
    };
    Err(fault(
        class,
        anyhow::anyhow!("{flag} {}: {why}", path.display()),
    ))
}

/// [`bind_fault`] for the address kind `listener`. The text is one line: the
/// chain of `err` (each cause one time), `; ` and the next step.
pub fn bind_fault_of(listener: Listener, err: anyhow::Error) -> anyhow::Error {
    use crate::exit::{fault, Fault};
    use std::io::ErrorKind::{AddrInUse, AddrNotAvailable, NotFound, PermissionDenied};
    let refused = |k: &std::io::ErrorKind| match k {
        AddrInUse | PermissionDenied | AddrNotAvailable => true,
        // A unix socket in a directory that does not exist.
        NotFound => matches!(listener, Listener::Unix | Listener::UnixWritableDir),
        _ => false,
    };
    let Some(kind) = err.chain().find_map(|e| {
        e.downcast_ref::<std::io::Error>()
            .map(|io| io.kind())
            .filter(refused)
    }) else {
        return err;
    };
    let mut text = String::new();
    for cause in err.chain() {
        let cause = cause.to_string();
        if text.is_empty() {
            text = cause;
        } else if !text.contains(&cause) {
            text.push_str(": ");
            text.push_str(&cause);
        }
    }
    // #774: a TCP address with a port names the cause that fits it.
    let listener = match (listener, port_in(&text)) {
        (Listener::Ip, Some(port)) if port >= 1024 => Listener::IpUnprivileged,
        (Listener::Ip, Some(port)) if port > 0 => Listener::IpPrivileged,
        (other, _) => other,
    };
    let Some(step) = bind_step(listener, kind) else {
        return fault(Fault::Unavailable, err);
    };
    if text.contains(step) {
        return fault(Fault::Unavailable, err);
    }
    fault(Fault::Unavailable, anyhow::anyhow!("{text}; {step}"))
}

/// The step of a TCP carrier of `link listen` whose host refuses each TCP
/// listener: the unix carrier.
pub const CARRIER_STEP: &str = "this host refuses the TCP listener (a seccomp or LSM rule, or a policy of the host); give the unix carrier (the default: podnet link listen /PATH) (podnet net doctor)";

/// The error `err` of a TCP carrier of `link listen` (tcp, ws, h2) whose
/// bind of `address` the host refused (GitHub #858): `pod-link` names the
/// address of the command (`the tcp carrier: bind ADDRESS: CAUSE`,
/// PodUtils/podcrates@T-1973); this adds the step of [`bind_step`], exit 69.
/// Above port 1023 the step is the unix carrier ([`CARRIER_STEP`]). Another
/// error stays as it is.
pub fn carrier_bind_fault(address: &str, err: anyhow::Error) -> anyhow::Error {
    use std::io::ErrorKind::PermissionDenied;
    let denied = err
        .chain()
        .filter_map(|e| e.downcast_ref::<std::io::Error>())
        .any(|io| io.kind() == PermissionDenied);
    let high = port_in(address).is_none_or(|port| port == 0 || port >= 1024);
    if denied && high {
        let text = crate::exit::text(&err);
        return crate::exit::fault(
            crate::exit::Fault::Unavailable,
            anyhow::anyhow!("{text}; {CARRIER_STEP}"),
        );
    }
    bind_fault(err)
}

/// The step of a UDP carrier of `link listen` (quic, udp, dns) whose host
/// refuses each UDP listener (GitHub #948).
pub const UDP_CARRIER_STEP: &str = "this host refuses the UDP listener (a seccomp or LSM rule, or a policy of the host); give a TCP carrier (tcp, ws, h2) or the unix carrier (podnet net doctor)";

/// [`carrier_bind_fault`] for each carrier of `link listen` (GitHub #948):
/// a carrier over TCP (`stream`: tcp, ws, h2 and the poll carriers) takes
/// the steps of a TCP listener; a carrier over UDP (quic, udp, dns) takes
/// the steps of a UDP listener, and [`UDP_CARRIER_STEP`] above port 1023.
/// The text is one line, exit 69. Another error stays as it is.
pub fn carrier_bind_fault_of(stream: bool, address: &str, err: anyhow::Error) -> anyhow::Error {
    use std::io::ErrorKind::PermissionDenied;
    if crate::exit::code_of(&err) != crate::exit::UNAVAILABLE {
        return err;
    }
    if stream {
        return carrier_bind_fault(address, err);
    }
    let denied = err
        .chain()
        .filter_map(|e| e.downcast_ref::<std::io::Error>())
        .any(|io| io.kind() == PermissionDenied);
    let port = port_in(address).unwrap_or(0);
    if denied && (port == 0 || port >= 1024) {
        let text = crate::exit::text(&err);
        return crate::exit::fault(
            crate::exit::Fault::Unavailable,
            anyhow::anyhow!("{text}; {UDP_CARRIER_STEP}"),
        );
    }
    bind_fault_udp(port)(err)
}

/// The address of a bound listener (GitHub #750): `getsockname` (`got`),
/// else the address that the command asked for (`asked`) when its port is
/// fixed. With port 0 the port that the kernel gave is not known: exit 69,
/// one line with `label`, the cause and the next step.
pub fn bound_addr(
    got: std::io::Result<std::net::SocketAddr>,
    asked: Option<std::net::SocketAddr>,
    label: &str,
) -> Result<std::net::SocketAddr> {
    let e = match got {
        Ok(addr) => return Ok(addr),
        Err(e) => e,
    };
    if let Some(asked) = asked.filter(|a| a.port() != 0) {
        tracing::debug!(error = %e, "getsockname refused: the address of the command line is used");
        return Ok(asked);
    }
    Err(crate::exit::fault(
        crate::exit::Fault::Unavailable,
        anyhow::anyhow!(
            "{label}: this host refuses getsockname ({e}), so the port that the kernel gave for port 0 is not known; give a fixed port, or a unix socket (unix:PATH) where the command takes one"
        ),
    ))
}

/// Bind a TCP listener. A refused bind exits 69, and so does a loopback
/// address that no connect reaches ([`loopback::check`], GitHub #736).
pub async fn bind_tcp(addr: std::net::SocketAddr) -> Result<tokio::net::TcpListener> {
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding tcp://{addr}"))
        .map_err(bind_fault)?;
    loopback::check(addr.ip(), &format!("tcp://{addr}"))?;
    Ok(listener)
}

/// The TLS provider of podnet: ring, with the hybrid group X25519MLKEM768
/// of `pod-tls` first (`pod_tls::crypto::hybrid_first`, feature `hybrid`;
/// PodUtils/podcrates@T-2101). The first hello also holds an X25519 share:
/// a peer that does not know the hybrid group takes X25519 with no retry.
pub fn tls_provider() -> tokio_rustls::rustls::crypto::CryptoProvider {
    pod_tls::crypto::hybrid_first(ring_provider())
}

/// The classical ring provider of rustls, with no hybrid group. rustls
/// 0.23.48 marks it deprecated because it has no post-quantum group:
/// `tls_provider` adds that group, and the other callers (a classical probe
/// of `doctor`, the stand-ins of the tests) need the classical provider.
/// The groups of the key exchange keep one order: X25519, then P-256, then
/// P-384. rustls 0.23.48 puts P-384 first; that order would make P-384 the
/// second share of each hello and the group of a peer with no hybrid group.
#[allow(deprecated)]
pub fn ring_provider() -> tokio_rustls::rustls::crypto::CryptoProvider {
    use tokio_rustls::rustls::NamedGroup;
    let mut provider = tokio_rustls::rustls::crypto::ring::default_provider();
    let rank = |group: NamedGroup| match group {
        NamedGroup::X25519 => 0,
        NamedGroup::secp256r1 => 1,
        NamedGroup::secp384r1 => 2,
        _ => 3,
    };
    provider.kx_groups.sort_by_key(|group| rank(group.name()));
    provider
}

/// Install [`tls_provider`] as the provider of the process, once.
pub fn init_crypto() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = tls_provider().install_default();
    });
}

#[cfg(test)]
mod tests {

    /// The order of the groups does not follow the rustls release: the
    /// hybrid group, then X25519, P-256 and P-384 (rustls 0.23.48 put P-384
    /// first).
    #[test]
    fn the_groups_of_the_key_exchange_keep_their_order() {
        use tokio_rustls::rustls::NamedGroup;
        let names = |p: tokio_rustls::rustls::crypto::CryptoProvider| {
            p.kx_groups.iter().map(|g| g.name()).collect::<Vec<_>>()
        };
        let classical = [
            NamedGroup::X25519,
            NamedGroup::secp256r1,
            NamedGroup::secp384r1,
        ];
        assert_eq!(names(super::ring_provider()), classical);
        let hybrid = names(super::tls_provider());
        assert_eq!(hybrid[0], NamedGroup::X25519MLKEM768);
        assert_eq!(hybrid[1..], classical);
    }

    /// GitHub #750: a refused getsockname takes the asked address when its
    /// port is fixed; with port 0 it exits 69 with the label and a step.
    #[test]
    fn a_refused_getsockname_has_a_second_path() {
        use std::net::SocketAddr;
        let refused = || Err(std::io::Error::from_raw_os_error(libc::EOPNOTSUPP));
        let fixed: SocketAddr = "127.0.0.1:18220".parse().unwrap();
        let zero: SocketAddr = "127.0.0.1:0".parse().unwrap();
        assert_eq!(
            super::bound_addr(refused(), Some(fixed), "--local").unwrap(),
            fixed
        );
        assert_eq!(
            super::bound_addr(Ok(fixed), Some(zero), "--local").unwrap(),
            fixed
        );
        for asked in [Some(zero), None] {
            let err = super::bound_addr(refused(), asked, "--local 127.0.0.1:0").unwrap_err();
            let line = format!("{err:#}");
            assert_eq!(
                crate::exit::code_of(&err),
                crate::exit::UNAVAILABLE,
                "{line}"
            );
            assert!(
                line.contains("--local 127.0.0.1:0") && line.contains("give a fixed port"),
                "{line}"
            );
        }
    }

    use super::*;

    /// T-515, T-523: a refused bind of each kind of listener is exit 69 and
    /// one line that names the address one time and gives a next step;
    /// another error keeps its text and has no class.
    /// #774: a refused bind of a TCP port names the step of its port: a
    /// unix socket above 1023, a higher port below 1024, both with no port.
    #[test]
    fn a_refused_tcp_bind_names_the_step_of_its_port() {
        let cases = [
            (
                "-L 127.0.0.1:18000",
                "refuses the TCP listener",
                "above 1023",
            ),
            (
                "--local [::1]:8443",
                "refuses the TCP listener",
                "above 1023",
            ),
            ("-L 127.0.0.1:80", "give a port above 1023", "unix:PATH"),
            (
                "the listener",
                "give a port above 1023, or a unix socket",
                "refuses the TCP listener",
            ),
        ];
        for (context, want, not) in cases {
            let io = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
            let err = bind_fault(anyhow::Error::new(io).context(context.to_string()));
            let text = format!("{err:#}");
            assert!(text.contains(want), "{context}: {text}");
            assert!(!text.contains(not), "{context}: {text}");
        }
    }

    /// GitHub #840 (T-704): each command names its listener in its own
    /// form (`tcp://IP:PORT` of connect, net proxy and warp proxy, `IP:PORT`
    /// of forward and serve, a URL). A refused bind gives one step for each
    /// range of ports: privilege below 1024, a unix socket above 1023.
    #[test]
    fn a_refused_bind_gives_one_text_in_each_command() {
        let high = bind_step(
            Listener::IpUnprivileged,
            std::io::ErrorKind::PermissionDenied,
        );
        let low = bind_step(Listener::IpPrivileged, std::io::ErrorKind::PermissionDenied);
        let cases = [
            ("binding tcp://127.0.0.1:18501", high),
            ("binding tcp://[::1]:18701", high),
            ("binding tcp://localhost:18702", high),
            ("-L 127.0.0.1:18601", high),
            ("--local 127.0.0.1:18703", high),
            ("the door http://127.0.0.1:18704/", high),
            ("binding tcp://127.0.0.1:80", low),
            ("binding tcp://[::1]:443", low),
            ("-L 127.0.0.1:1023", low),
            ("--local 127.0.0.1:1024", high),
        ];
        // GitHub #858 (T-723): the TCP carriers of link listen (tcp, ws,
        // h2) give the address of the command, not a probe of the loopback.
        let link = [
            ("127.0.0.1:19051", Some(CARRIER_STEP)),
            ("0.0.0.0:19051", Some(CARRIER_STEP)),
            ("[::1]:19051", Some(CARRIER_STEP)),
            ("127.0.0.1:443", low),
        ];
        for (address, step) in link {
            // The error of `pod-link`: `CarrierError::bind` with the error
            // of the system as its source.
            let io = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
            let lead = format!("the tcp carrier: bind {address}");
            let crate_error = crate::exit::fault(
                crate::exit::Fault::Unavailable,
                anyhow::Error::new(io).context(lead.clone()),
            );
            let err = carrier_bind_fault(address, crate_error);
            let text = crate::exit::text(&err);
            assert_eq!(
                crate::exit::code_of(&err),
                crate::exit::UNAVAILABLE,
                "{text}"
            );
            assert!(text.starts_with(&format!("{lead}: ")), "{text}");
            assert_eq!(text.matches(address).count(), 1, "{text}");
            assert!(text.ends_with(&format!("; {}", step.unwrap())), "{text}");
            assert!(
                !text.contains("loopback") && !text.contains("::1: "),
                "{text}"
            );
        }
        for (context, step) in cases {
            let step = step.unwrap();
            let io = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
            let err = bind_fault(anyhow::Error::new(io).context(context.to_string()));
            let text = format!("{err:#}");
            assert_eq!(
                crate::exit::code_of(&err),
                crate::exit::UNAVAILABLE,
                "{text}"
            );
            assert!(text.ends_with(&format!("; {step}")), "{context}: {text}");
            assert_eq!(text.matches(context).count(), 1, "{text}");
        }
        assert!(high.unwrap().contains("unix:PATH") && !high.unwrap().contains("1023"));
        assert!(low.unwrap().contains("above 1023") && !low.unwrap().contains("unix"));
    }

    #[test]
    fn a_refused_bind_is_69_with_one_line_and_a_next_step() {
        use crate::exit::{code_of, FAILURE, UNAVAILABLE};
        use std::io::ErrorKind::{AddrInUse, AddrNotAvailable, NotFound, PermissionDenied};
        let cases = [
            (
                Listener::Ip,
                AddrInUse,
                UNAVAILABLE,
                Some("give another port"),
            ),
            (
                Listener::Ip,
                PermissionDenied,
                UNAVAILABLE,
                Some("unix:PATH"),
            ),
            (
                Listener::Ip,
                AddrNotAvailable,
                UNAVAILABLE,
                Some("give 127.0.0.1"),
            ),
            (
                Listener::Unix,
                AddrInUse,
                UNAVAILABLE,
                Some("give another path"),
            ),
            (
                Listener::Unix,
                PermissionDenied,
                UNAVAILABLE,
                Some("not writable"),
            ),
            (Listener::Other, PermissionDenied, UNAVAILABLE, None),
            (
                Listener::Unix,
                NotFound,
                UNAVAILABLE,
                Some("does not exist"),
            ),
            // T-536: a refused bind in a writable directory is a refusal
            // of the host, not a directory that is not writable.
            (
                Listener::UnixWritableDir,
                PermissionDenied,
                UNAVAILABLE,
                Some("this host refuses the unix listener"),
            ),
            (
                Listener::UnixWritableDir,
                AddrInUse,
                UNAVAILABLE,
                Some("give another path"),
            ),
            (
                Listener::UnixWritableDir,
                NotFound,
                UNAVAILABLE,
                Some("does not exist"),
            ),
            (Listener::Ip, NotFound, FAILURE, None),
            (Listener::Other, NotFound, FAILURE, None),
            // GitHub #748: a refused UDP socket on a high port is a host
            // with no UDP; a low port needs privilege.
            (
                Listener::Udp,
                PermissionDenied,
                UNAVAILABLE,
                Some("this host refuses UDP sockets"),
            ),
            (
                Listener::UdpPrivileged,
                PermissionDenied,
                UNAVAILABLE,
                Some("below 1024 needs privilege"),
            ),
            (Listener::Udp, AddrInUse, UNAVAILABLE, Some("this UDP port")),
        ];
        for (listener, kind, code, step) in cases {
            let err = anyhow::Error::new(std::io::Error::from(kind)).context("binding ADDR");
            let err = bind_fault_of(listener, err);
            let line = format!("{err:#}");
            assert_eq!(code_of(&err), code, "{listener:?} {kind:?}: {line}");
            assert_eq!(
                line.matches("ADDR").count(),
                1,
                "{listener:?} {kind:?}: {line}"
            );
            assert!(!line.contains('\n'), "{listener:?} {kind:?}: {line}");
            match step {
                Some(step) => assert!(line.contains(step), "{listener:?} {kind:?}: {line}"),
                None => assert!(!line.contains("; "), "{listener:?} {kind:?}: {line}"),
            }
            if listener == Listener::Udp {
                assert!(
                    !line.contains("1023") && !line.contains("unix:"),
                    "{kind:?}: {line}"
                );
            }
            if listener == Listener::UnixWritableDir {
                assert!(!line.contains("not writable"), "{kind:?}: {line}");
            }
        }
    }

    /// T-536: `bind_fault_unix` tests the directory of the path. A refused
    /// bind in a directory that this process can write names the host; in
    /// a directory that does not exist or that it cannot write, the
    /// directory.
    #[test]
    fn a_refused_unix_bind_names_the_directory_only_when_it_is_not_writable() {
        use crate::exit::{code_of, UNAVAILABLE};
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500))
            .unwrap();
        // SAFETY: geteuid has no precondition.
        let root = unsafe { libc::geteuid() } == 0;
        // (the path, its kind, the line has); root writes each directory.
        let cases = [
            (
                dir.path().join("a.sock"),
                Listener::UnixWritableDir,
                "this host refuses the unix listener",
            ),
            (
                dir.path().join("missing/a.sock"),
                Listener::Unix,
                "the directory of the socket is not writable",
            ),
            (
                locked.join("a.sock"),
                if root {
                    Listener::UnixWritableDir
                } else {
                    Listener::Unix
                },
                if root {
                    "this host refuses the unix listener"
                } else {
                    "the directory of the socket is not writable"
                },
            ),
        ];
        for (path, kind, has) in cases {
            assert_eq!(unix_listener(&path), kind, "{}", path.display());
            let err =
                anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                    .context(format!("binding unix:{}", path.display()));
            let err = bind_fault_unix(&path)(err);
            let line = format!("{err:#}");
            assert_eq!(code_of(&err), UNAVAILABLE, "{line}");
            assert!(line.contains(has), "{line}");
        }
    }

    /// T-534: a forked child keeps a copy of the listener of its parent
    /// until its exec. A socket that its server closed is stale, also while
    /// such a child holds it for a short time: the claim takes it. A socket
    /// that its server keeps answers each probe: exit 69.
    #[test]
    fn a_socket_that_a_forked_child_holds_until_its_exec_is_stale() {
        use std::os::unix::process::CommandExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("held.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        // spawn() returns after the exec of the child: spawn on a thread.
        let child = std::thread::spawn(|| {
            let mut command = std::process::Command::new("true");
            // SAFETY: the closure only sleeps (nanosleep) between the fork
            // and the exec; it takes no lock and allocates nothing.
            unsafe {
                command.pre_exec(|| {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                    Ok(())
                });
            }
            command.status()
        });
        std::thread::sleep(std::time::Duration::from_millis(15));
        drop(listener);
        let claim = claim_socket_path(&path, false);
        assert!(child.join().unwrap().unwrap().success());
        assert!(claim.is_ok(), "{:#}", claim.unwrap_err());
        assert!(!path.exists());
        let _live = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert!(socket_answers(&path));
    }

    #[tokio::test]
    async fn a_second_bind_on_one_port_exits_69() {
        pod_testkit::need_loopback!();
        let first = bind_tcp(([127, 0, 0, 1], 0).into()).await.unwrap();
        let err = bind_tcp(first.local_addr().unwrap()).await.unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::UNAVAILABLE);
    }

    // GitHub #986 (T-828): a live socket gives 69 and names --detach
    // --replace; a file gives 64 and stays; a stale socket goes.
    #[test]
    fn a_claim_gives_69_for_a_live_socket_64_for_a_file_and_removes_a_stale_one() {
        use crate::exit::{code_of, UNAVAILABLE, USAGE};
        let dir = tempfile::tempdir().unwrap();
        let [live, file, stale] = ["live.sock", "plain", "stale.sock"].map(|n| dir.path().join(n));
        let _listener = std::os::unix::net::UnixListener::bind(&live).unwrap();
        std::fs::write(&file, b"x").unwrap();
        drop(std::os::unix::net::UnixListener::bind(&stale).unwrap());
        let said = "or --detach --replace where the command has it)";
        let file_said = "exists and is not a socket";
        for (path, replace, code, words, stays) in [
            (&live, false, Some(UNAVAILABLE), said, true),
            (&file, false, Some(USAGE), file_said, true),
            (&file, true, Some(USAGE), file_said, true),
            (&stale, false, None, "", false),
            (&live, true, None, "", false),
        ] {
            let claim = claim_socket_path(path, replace);
            match code {
                Some(code) => {
                    let err = claim.unwrap_err();
                    assert_eq!(code_of(&err), code, "{err:#}");
                    assert!(format!("{err:#}").contains(words), "{err:#}");
                }
                None => claim.unwrap(),
            }
            assert_eq!(path.exists(), stays, "{}", path.display());
        }
    }
}
