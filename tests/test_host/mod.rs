//! Test support (issue 217): the host of a test can refuse
//! `bind(AF_INET)`, have no loopback interface, or have no resolution of
//! `localhost`. A test that needs one of these skips on such a host, with a
//! line `skipping, REASON` on standard error. It does not fail, and it does
//! not wait for a time limit.
//!
//! Each probe runs one time for each test binary.
//!
//! The unit tests of `podnet` (`src/lib.rs`) and the integration tests in
//! `tests/` include this one file as the module `test_host`. Use it at the start of a test:
//! `test_host::need_loopback!();` (`crate::test_host::` in `src/`). A test
//! that needs a route to an address uses `pod_testkit::need_route!`.

#![allow(dead_code, unused_imports, unused_macros)]

use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::OnceLock;
use std::time::Duration;

/// The time limit of each step of a probe.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// A temporary directory with the mode 0700, for a state directory or a run
/// directory. `tempfile::tempdir` uses the umask: with 0002 the directory gets
/// 0775, and podnet refuses it (T-944).
pub(crate) fn private_dir() -> std::io::Result<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt as _;
    tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
}

/// Write a file that podnet reads and checks (an allow list, a secret) with the
/// mode 0600. With the umask 0002, `std::fs::write` makes 0664, and podnet
/// refuses a file that others can change.
pub(crate) fn write_private(
    path: impl AsRef<std::path::Path>,
    text: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(text.as_ref())
}

/// The ports of [`own_port`]: a bind to port 0 and a connect take theirs from
/// 32768 on.
const OWN_PORTS: std::ops::Range<u16> = 10_000..20_000;

/// A port of 127.0.0.1 for TCP and UDP that no other test gets while this
/// process runs. A port of a bind to port 0 is free again after the bind: a test
/// beside this one can get it before its owner binds it. The claim of a port is
/// an abstract unix socket, so it is good for each test program of this user, and
/// the port itself stays free.
pub(crate) fn own_port() -> u16 {
    use std::os::linux::net::SocketAddrExt as _;
    use std::os::unix::net::{SocketAddr as UnixAddr, UnixDatagram};
    static CLAIMS: std::sync::Mutex<Vec<UnixDatagram>> = std::sync::Mutex::new(Vec::new());
    let mut claims = CLAIMS.lock().unwrap_or_else(|e| e.into_inner());
    let first = std::process::id() as usize * 61 + claims.len();
    for n in 0..OWN_PORTS.len() {
        let port = OWN_PORTS.start + ((first + n) % OWN_PORTS.len()) as u16;
        let name = UnixAddr::from_abstract_name(format!("podnet-test-port-{port}")).unwrap();
        let Ok(claim) = UnixDatagram::bind_addr(&name) else {
            continue;
        };
        let at = ("127.0.0.1", port);
        if TcpListener::bind(at).is_ok() && UdpSocket::bind(at).is_ok() {
            claims.push(claim);
            return port;
        }
    }
    panic!("each port of {OWN_PORTS:?} is in use");
}

/// `Err(reason)` when TCP or UDP on 127.0.0.1 does not work: a bind is
/// refused, or a connect or a datagram does not arrive (no loopback).
pub(crate) fn loopback() -> Result<(), String> {
    static PROBE: OnceLock<Result<(), String>> = OnceLock::new();
    PROBE.get_or_init(probe_loopback).clone()
}

/// `Err(reason)` when the system resolver gives no address for
/// `localhost`.
pub(crate) fn localhost() -> Result<(), String> {
    static PROBE: OnceLock<Result<(), String>> = OnceLock::new();
    PROBE.get_or_init(probe_localhost).clone()
}

fn probe_loopback() -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("this host denies bind(AF_INET) on 127.0.0.1 (TCP): {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("this host gives no address of a TCP socket: {e}"))?;
    TcpStream::connect_timeout(&addr, PROBE_TIMEOUT)
        .map_err(|e| format!("this host has no loopback: TCP connect to {addr}: {e}"))?;

    let bind_udp = || {
        UdpSocket::bind("127.0.0.1:0")
            .map_err(|e| format!("this host denies bind(AF_INET) on 127.0.0.1 (UDP): {e}"))
    };
    let (sender, receiver) = (bind_udp()?, bind_udp()?);
    let to: SocketAddr = receiver
        .local_addr()
        .map_err(|e| format!("this host gives no address of a UDP socket: {e}"))?;
    let no_loopback = |e: std::io::Error| format!("this host has no loopback: UDP to {to}: {e}");
    receiver
        .set_read_timeout(Some(PROBE_TIMEOUT))
        .map_err(no_loopback)?;
    sender.send_to(b"probe", to).map_err(no_loopback)?;
    let mut buf = [0u8; 8];
    receiver.recv_from(&mut buf).map_err(no_loopback)?;
    Ok(())
}

fn probe_localhost() -> Result<(), String> {
    match ("localhost", 0).to_socket_addrs() {
        Ok(addrs) if addrs.len() > 0 => Ok(()),
        Ok(_) => Err("this host resolves localhost to no address".into()),
        Err(e) => Err(format!("this host does not resolve localhost: {e}")),
    }
}

/// Write `skipping, REASON` to the standard error of the process. The
/// test harness does not capture this write (it captures `eprintln!`), so
/// the line shows for a test that passes too.
pub(crate) fn skip_line(why: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "skipping, {why}");
}

/// Skip the test (return from it) when [`loopback`] fails. Give a value
/// for a test that returns one: `need_loopback!(Ok(()))`.
macro_rules! need_loopback {
    () => {
        $crate::test_host::need_loopback!(())
    };
    ($ret:expr) => {
        if let Err(why) = $crate::test_host::loopback() {
            $crate::test_host::skip_line(&why);
            return $ret;
        }
    };
}

/// Skip the test (return from it) when [`localhost`] fails.
macro_rules! need_localhost {
    () => {
        if let Err(why) = $crate::test_host::localhost() {
            $crate::test_host::skip_line(&why);
            return;
        }
    };
}

pub(crate) use {need_localhost, need_loopback};

/// A TCP address on the loopback that does not answer: a listener with a
/// backlog of 0 and a full accept queue. The kernel drops each next SYN,
/// so a connect times out. `None` where the host gives no such listener.
pub(crate) fn silent_upstream() -> Option<(std::os::fd::OwnedFd, Vec<TcpStream>, u16)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let raw = std::os::fd::AsRawFd::as_raw_fd(&fd);
    let mut addr: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    addr.sin_family = libc::AF_INET as libc::sa_family_t;
    addr.sin_addr.s_addr = u32::from(std::net::Ipv4Addr::LOCALHOST).to_be();
    let len = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    let ptr = &mut addr as *mut libc::sockaddr_in as *mut libc::sockaddr;
    if unsafe { libc::bind(raw, ptr, len) } != 0 || unsafe { libc::listen(raw, 0) } != 0 {
        return None;
    }
    let mut got = len;
    if unsafe { libc::getsockname(raw, ptr, &mut got) } != 0 {
        return None;
    }
    let port = u16::from_be(addr.sin_port);
    let at = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
    let limit = Duration::from_millis(300);
    let mut fillers = Vec::new();
    for _ in 0..4 {
        match std::net::TcpStream::connect_timeout(&at, limit) {
            Ok(s) => fillers.push(s),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => return Some((fd, fillers, port)),
            Err(_) => return None,
        }
    }
    None
}
