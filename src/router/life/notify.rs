//! The readiness protocol of systemd (P8): `READY=1` when the router is
//! ready, after its ready file; `STOPPING=1` once when a clean stop starts.
//! The binary reads `NOTIFY_SOCKET` and gives the address here. Only a
//! local unix datagram socket is used: a path, or an abstract name (`@`
//! first). The send does not wait: a message that does not go at once (a
//! full queue, no receiver) changes nothing, and the address never reaches
//! the log.

use std::sync::atomic::{AtomicBool, Ordering};

/// The address of the notify socket of the service manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notify {
    /// A socket file.
    Path(std::path::PathBuf),
    /// A name of the abstract namespace of Linux (with no `@`).
    Abstract(Vec<u8>),
}

impl Notify {
    /// The address of the value of `NOTIFY_SOCKET`: an absolute path, or
    /// `@NAME`. Each other value (empty, `vsock:`, a relative path) gives
    /// no address.
    pub fn parse(value: &str) -> Option<Notify> {
        if let Some(name) = value.strip_prefix('@') {
            return (!name.is_empty()).then(|| Notify::Abstract(name.as_bytes().to_vec()));
        }
        value
            .starts_with('/')
            .then(|| Notify::Path(std::path::PathBuf::from(value)))
    }

    /// Send `message`. True when it went.
    pub fn send(&self, message: &str) -> bool {
        let Ok(socket) = std::os::unix::net::UnixDatagram::unbound() else {
            return false;
        };
        // A full queue of the receiver never holds the start or the stop:
        // the send does not wait (E21 finding 13).
        if socket.set_nonblocking(true).is_err() {
            return false;
        }
        // egress-exempt: a local unix datagram to the NOTIFY_SOCKET of the
        // service manager of this host; no network peer gets it.
        let sent = match self {
            Notify::Path(path) => socket.send_to(message.as_bytes(), path),
            Notify::Abstract(name) => {
                use std::os::linux::net::SocketAddrExt as _;
                match std::os::unix::net::SocketAddr::from_abstract_name(name) {
                    Ok(addr) => socket.send_to_addr(message.as_bytes(), &addr),
                    Err(e) => Err(e),
                }
            }
        };
        if let Err(e) = &sent {
            tracing::debug!("the notify socket of the service manager: {}", e.kind());
        }
        sent.is_ok()
    }
}

/// The notices of one router: `READY=1` once, `STOPPING=1` once.
#[derive(Debug, Default)]
pub struct Notices {
    to: Option<Notify>,
    ready: AtomicBool,
    stopping: AtomicBool,
}

impl Notices {
    pub fn new(to: Option<Notify>) -> Notices {
        Notices {
            to,
            ..Notices::default()
        }
    }

    /// The router is ready.
    pub fn ready(&self, status: &str) {
        if let Some(to) = &self.to {
            if !self.ready.swap(true, Ordering::SeqCst) {
                let status: String = status.chars().filter(|c| !c.is_control()).collect();
                to.send(&format!(
                    "READY=1\nMAINPID={}\nSTATUS={status}\n",
                    std::process::id()
                ));
            }
        }
    }

    /// A clean stop starts.
    pub fn stopping(&self) {
        if let Some(to) = &self.to {
            if !self.stopping.swap(true, Ordering::SeqCst) {
                to.send("STOPPING=1\n");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_parses() {
        assert_eq!(
            Notify::parse("/run/systemd/notify"),
            Some(Notify::Path("/run/systemd/notify".into()))
        );
        assert_eq!(
            Notify::parse("@sd-1"),
            Some(Notify::Abstract(b"sd-1".to_vec()))
        );
        for bad in ["", "@", "rel/path", "vsock:2:3"] {
            assert_eq!(Notify::parse(bad), None, "{bad:?}");
        }
    }

    /// A socket file and an abstract name each get READY=1 and then
    /// STOPPING=1, each once; no socket changes nothing.
    #[test]
    fn both_kinds_get_the_messages_in_order() {
        use std::os::linux::net::SocketAddrExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notify");
        let file = std::os::unix::net::UnixDatagram::bind(&path).unwrap();
        let name = format!("podnet-test-{}", std::process::id());
        let addr = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
        let abs = std::os::unix::net::UnixDatagram::bind_addr(&addr).unwrap();
        for (socket, to) in [
            (file, Notify::Path(path.clone())),
            (abs, Notify::Abstract(name.into_bytes())),
        ] {
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            let notices = Notices::new(Some(to));
            notices.ready("1 guest");
            notices.ready("again");
            notices.stopping();
            notices.stopping();
            let mut buf = [0u8; 256];
            let n = socket.recv(&mut buf).unwrap();
            let first = String::from_utf8_lossy(&buf[..n]).into_owned();
            assert!(first.starts_with("READY=1\n"), "{first}");
            assert!(first.contains(&format!("MAINPID={}", std::process::id())));
            let n = socket.recv(&mut buf).unwrap();
            assert_eq!(&buf[..n], b"STOPPING=1\n");
            socket.set_nonblocking(true).unwrap();
            assert!(socket.recv(&mut buf).is_err(), "each message once");
        }
        Notices::new(Some(Notify::Path(dir.path().join("none")))).ready("x");
        Notices::new(None).ready("x");
    }

    /// E21 finding 13: a receiver with a full queue never holds the
    /// sender; the messages come from this process (its credentials).
    #[test]
    fn a_full_queue_never_waits_and_the_sender_is_this_process() {
        use std::os::fd::AsRawFd as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notify");
        let receiver = std::os::unix::net::UnixDatagram::bind(&path).unwrap();
        let on: libc::c_int = 1;
        // SAFETY: setsockopt with a valid int.
        let set = unsafe {
            libc::setsockopt(
                receiver.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PASSCRED,
                (&on as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        assert_eq!(set, 0, "SO_PASSCRED: {}", std::io::Error::last_os_error());
        let notices = Notices::new(Some(Notify::Path(path.clone())));
        notices.ready("x");
        // The credentials of the sender.
        let mut buf = [0u8; 256];
        // Aligned storage for the control messages.
        let mut control = [0u64; 16];
        let mut iov = libc::iovec {
            iov_base: buf.as_mut_ptr().cast(),
            iov_len: buf.len(),
        };
        // SAFETY: a zeroed msghdr with valid buffers.
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = std::mem::size_of_val(&control) as _;
        // SAFETY: recvmsg with a valid msghdr.
        let n = unsafe { libc::recvmsg(receiver.as_raw_fd(), &mut msg, 0) };
        assert!(n > 0);
        assert!(String::from_utf8_lossy(&buf[..n as usize]).starts_with("READY=1"));
        assert_eq!(
            msg.msg_flags & libc::MSG_CTRUNC,
            0,
            "the control data is whole"
        );
        // SAFETY: the control buffer of the message.
        let cmsg = unsafe { libc::CMSG_FIRSTHDR(&msg) };
        assert!(!cmsg.is_null(), "the credentials");
        // SAFETY: CMSG_FIRSTHDR gave a header inside the buffer.
        let head = unsafe { &*cmsg };
        assert_eq!(
            (head.cmsg_level, head.cmsg_type),
            (libc::SOL_SOCKET, libc::SCM_CREDENTIALS)
        );
        // SAFETY: CMSG_LEN of a constant size.
        let want = unsafe { libc::CMSG_LEN(std::mem::size_of::<libc::ucred>() as u32) };
        assert!(head.cmsg_len as usize >= want as usize, "a whole ucred");
        // SAFETY: a control message of type SCM_CREDENTIALS with a whole ucred.
        let cred = unsafe { std::ptr::read_unaligned(libc::CMSG_DATA(cmsg) as *const libc::ucred) };
        assert_eq!(cred.pid as u32, std::process::id());
        // Fill the queue of the receiver, then send: no wait.
        let filler = std::os::unix::net::UnixDatagram::unbound().unwrap();
        filler.set_nonblocking(true).unwrap();
        while filler.send_to(&[0u8; 4096], &path).is_ok() {}
        let at = std::time::Instant::now();
        let full = Notices::new(Some(Notify::Path(path.clone())));
        full.ready("x");
        full.stopping();
        assert!(at.elapsed() < std::time::Duration::from_millis(100));
        let name = format!("podnet-full-{}", std::process::id());
        {
            use std::os::linux::net::SocketAddrExt as _;
            let addr = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
            let abs = std::os::unix::net::UnixDatagram::bind_addr(&addr).unwrap();
            while filler.send_to_addr(&[0u8; 4096], &addr).is_ok() {}
            let at = std::time::Instant::now();
            Notices::new(Some(Notify::Abstract(name.into_bytes()))).ready("x");
            assert!(at.elapsed() < std::time::Duration::from_millis(100));
            drop(abs);
        }
    }
}
