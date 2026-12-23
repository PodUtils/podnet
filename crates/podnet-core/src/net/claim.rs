//! A live unix socket that is not a stream (T-918).
//!
//! `pod_core::files::socket_answers` connects as a stream. The guest wire of
//! a router is a `SOCK_SEQPACKET` socket: a stream connect to it fails with
//! `EPROTOTYPE`, and the probe says that nothing answers. The kernel gives
//! `EPROTOTYPE` only when a process holds a socket of another type at the
//! path; for a socket file with no process it gives `ECONNREFUSED`. A
//! connect of the right type is no probe here: a wire takes one peer, and
//! the connect would take the place of the guest.

use std::path::Path;
use std::time::Duration;

/// The probes and the time between two of them: a child between its fork and
/// its exec holds a closed socket for some milliseconds.
const PROBES: usize = 3;
const PROBE_GAP: Duration = Duration::from_millis(50);

/// Whether a process holds a socket at `path` that is not a stream.
pub(super) fn of_another_type(path: &Path) -> bool {
    for probe in 0..PROBES {
        if probe > 0 {
            std::thread::sleep(PROBE_GAP);
        }
        match std::os::unix::net::UnixStream::connect(path) {
            Err(e) if e.raw_os_error() == Some(libc::EPROTOTYPE) => {}
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::claim_socket_path;
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::os::unix::ffi::OsStrExt as _;

    /// A socket of `kind` that is bound at `path`.
    fn bound(kind: libc::c_int, path: &std::path::Path) -> OwnedFd {
        // SAFETY: a socket with constant arguments, and an address that lives
        // for the call.
        unsafe {
            let fd = libc::socket(libc::AF_UNIX, kind | libc::SOCK_CLOEXEC, 0);
            assert!(fd >= 0);
            let owned = OwnedFd::from_raw_fd(fd);
            let mut addr: libc::sockaddr_un = std::mem::zeroed();
            addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
            let bytes = path.as_os_str().as_bytes();
            assert!(bytes.len() < addr.sun_path.len());
            for (slot, byte) in addr.sun_path.iter_mut().zip(bytes) {
                *slot = *byte as libc::c_char;
            }
            let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
            let rc = libc::bind(owned.as_raw_fd(), std::ptr::from_ref(&addr).cast(), len);
            assert_eq!(rc, 0, "{}", std::io::Error::last_os_error());
            if kind == libc::SOCK_SEQPACKET {
                assert_eq!(libc::listen(owned.as_raw_fd(), 4), 0);
            }
            owned
        }
    }

    #[test]
    fn a_live_socket_that_is_not_a_stream_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        for (name, kind) in [
            ("packets", libc::SOCK_SEQPACKET),
            ("datagrams", libc::SOCK_DGRAM),
        ] {
            let path = dir.path().join(name);
            let held = bound(kind, &path);
            let err = claim_socket_path(&path, false).expect_err(name);
            assert_eq!(crate::exit::code_of(&err), crate::exit::UNAVAILABLE);
            assert!(format!("{err:#}").contains("is served by another process"));
            assert!(path.exists(), "{name}: the live socket stays");
            // The process ended: the file is stale.
            drop(held);
            claim_socket_path(&path, false).expect(name);
            assert!(!path.exists(), "{name}: the stale socket goes");
            // --replace takes a live socket.
            let _held = bound(kind, &path);
            claim_socket_path(&path, true).expect(name);
        }
    }
}
