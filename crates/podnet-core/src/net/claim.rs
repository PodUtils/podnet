//! The claim of a unix socket path (T-918): is the socket file at a path
//! stale, and its removal.
//!
//! Only one answer to a connect means "stale": `ECONNREFUSED`. The kernel
//! reads the permission of the file before it looks for the socket, so
//! `EACCES` says nothing about the process behind it. `EPROTOTYPE` says that
//! a process holds a socket of another type (the guest wire of a router is a
//! `SOCK_SEQPACKET` socket). Each answer but `ECONNREFUSED` counts as in use.
//! The probe never connects with the type of a wire: a wire takes one peer,
//! and the connect would take the place of the guest.

use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::unix_table;

/// The probes and the time between two of them: a child between its fork and
/// its exec holds a closed socket for some milliseconds.
const PROBES: usize = 3;
const PROBE_GAP: Duration = Duration::from_millis(50);

/// What the socket file at a path is.
#[derive(Debug, PartialEq, Eq)]
enum State {
    /// No process has a socket there.
    Stale,
    /// The file went.
    Gone,
    /// A process has it, or podnet cannot know: the text for the error line.
    InUse(String),
}

fn state(path: &Path) -> State {
    let mut why = String::new();
    for probe in 0..PROBES {
        if probe > 0 {
            std::thread::sleep(PROBE_GAP);
        }
        let shown = path.display();
        why = match std::os::unix::net::UnixStream::connect(path) {
            Ok(_) => served(path),
            Err(e) => match e.raw_os_error() {
                Some(libc::ECONNREFUSED) if bound_with_no_listen(path) => format!(
                    "unix:{shown} is bound by another process that does not listen yet"
                ),
                Some(libc::ECONNREFUSED) => return State::Stale,
                Some(libc::ENOENT) => return State::Gone,
                Some(libc::EPROTOTYPE) => served(path),
                _ => format!(
                    "unix:{shown} can be in use by another process (connect: {e}); give another path, or remove the file when no process uses it"
                ),
            },
        };
    }
    State::InUse(why)
}

fn served(path: &Path) -> String {
    format!(
        "unix:{} is served by another process (podnet ps; podnet stop NAME, or --detach --replace where the command has it)",
        path.display()
    )
}

/// A process has a stream socket bound at `path` and does not listen: a
/// connect gives `ECONNREFUSED`, as for a stale file. A listening or a
/// connected socket with this name is one of a file that is not there any
/// more. With no table, the connect alone decides.
fn bound_with_no_listen(path: &Path) -> bool {
    let id = |dir: Option<&Path>| {
        let dir = match dir {
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        };
        std::fs::metadata(dir).ok().map(|m| (m.dev(), m.ino()))
    };
    let own = id(path.parent());
    own.is_some()
        && unix_table::read().is_ok_and(|table| {
            table.iter().any(|entry| {
                entry.is_bound_stream()
                    && entry.path().is_some_and(|listed| {
                        listed.is_absolute()
                            && listed.file_name() == path.file_name()
                            && id(listed.parent()) == own
                    })
            })
        })
}

/// Remove the socket file `path` that [`std::fs::symlink_metadata`] gave as
/// `meta`, unless a process has it (`AddrInUse`).
pub(super) fn take(path: &Path, meta: &std::fs::Metadata) -> io::Result<()> {
    match state(path) {
        State::Gone => Ok(()),
        State::InUse(why) => Err(io::Error::new(io::ErrorKind::AddrInUse, why)),
        State::Stale => remove_probed(path, meta),
    }
}

/// Remove `path` when it is still the file of `meta`. Two starts can find
/// one stale file: the first one binds its socket there, and a removal by
/// name would take the live socket away. Thus the file moves to a random
/// name of its directory first. A file that is not the probed one goes back.
fn remove_probed(path: &Path, meta: &std::fs::Metadata) -> io::Result<()> {
    let id = |m: &std::fs::Metadata| (m.dev(), m.ino(), m.mtime(), m.mtime_nsec());
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let aside = crate::state::temp::random_path(&parent, ".pnc-", ".sock");
    match std::fs::rename(path, &aside) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    }
    if std::fs::symlink_metadata(&aside).is_ok_and(|now| id(&now) == id(meta)) {
        return std::fs::remove_file(&aside);
    }
    // hard_link never replaces a file that came to the path since.
    if std::fs::hard_link(&aside, path).is_ok() {
        let _ = std::fs::remove_file(&aside);
    }
    Err(io::Error::new(io::ErrorKind::AddrInUse, served(path)))
}

#[cfg(test)]
mod tests {
    use super::super::claim_socket_path;
    use super::*;
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::{UnixListener, UnixStream};

    /// A socket of `kind` that is bound at `path`.
    fn bound(kind: libc::c_int, path: &Path) -> OwnedFd {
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

    /// Each socket that a process has is in use (69) and stays; the same
    /// file with no process is stale; `--replace` takes both.
    #[test]
    fn a_socket_that_a_process_has_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: geteuid() has no precondition.
        let root = unsafe { libc::geteuid() } == 0;
        if root {
            eprintln!("skip: root gets no EACCES from the connect of the row no-permission");
        }
        let refused = if root {
            "is served by"
        } else {
            "connect: Permission denied"
        };
        for (name, kind, mode, says) in [
            ("packets", libc::SOCK_SEQPACKET, 0o600, "is served by"),
            ("datagrams", libc::SOCK_DGRAM, 0o600, "is served by"),
            ("no-listen", libc::SOCK_STREAM, 0o600, "does not listen yet"),
            ("no-permission", libc::SOCK_SEQPACKET, 0o000, refused),
        ] {
            if name == "no-listen" && unix_table::read().is_err() {
                eprintln!("skip {name}: no /proc/net/unix");
                continue;
            }
            let path = dir.path().join(name);
            let held = bound(kind, &path);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let err = claim_socket_path(&path, false).expect_err(name);
            assert_eq!(crate::exit::code_of(&err), crate::exit::UNAVAILABLE);
            let line = format!("{err:#}");
            assert!(line.contains(says), "{name}: {line}");
            assert!(
                err.chain().any(|e| e
                    .downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::AddrInUse)),
                "{name}: the reason in-use: {line}"
            );
            assert!(path.exists(), "{name}: the live socket stays");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            drop(held);
            // A child of another test can hold a copy of the socket until its
            // exec, on a busy host for longer than the probes last.
            let end = std::time::Instant::now() + Duration::from_secs(60);
            while let Err(e) = claim_socket_path(&path, false) {
                assert!(std::time::Instant::now() < end, "{name}: {e:#}");
            }
            assert!(!path.exists(), "{name}: the stale socket goes");
            let _held = bound(kind, &path);
            claim_socket_path(&path, true).expect(name);
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// T-534: a forked child keeps a copy of the listener of its parent
    /// until its exec. A socket that its server closed is stale, also while
    /// such a child holds it for a short time: the claim takes it. A socket
    /// that its server keeps answers each probe: exit 69.
    ///
    /// The child says when it holds the copy, so the first probe finds it. On a
    /// busy host its exec can come after the last probe: then the next child shows
    /// it.
    #[test]
    fn a_socket_that_a_forked_child_holds_until_its_exec_is_stale() {
        use std::io::{Read as _, Write as _};
        use std::os::unix::process::CommandExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("held.sock");
        let mut claim = Ok(());
        for _ in 0..20 {
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path).unwrap();
            let (mut holds, says) = std::io::pipe().unwrap();
            // spawn() returns after the exec of the child: spawn on a thread.
            let child = std::thread::spawn(move || {
                let mut command = std::process::Command::new("true");
                // SAFETY: the closure only writes to a pipe and sleeps
                // (nanosleep) between the fork and the exec; it takes no lock and
                // allocates nothing.
                unsafe {
                    command.pre_exec(move || {
                        (&says).write_all(&[1])?;
                        std::thread::sleep(Duration::from_millis(40));
                        Ok(())
                    });
                }
                command.status()
            });
            holds.read_exact(&mut [0]).unwrap();
            drop(listener);
            claim = claim_socket_path(&path, false);
            assert!(child.join().unwrap().unwrap().success());
            if claim.is_ok() {
                break;
            }
        }
        assert!(claim.is_ok(), "{:#}", claim.unwrap_err());
        assert!(!path.exists());
        let _live = UnixListener::bind(&path).unwrap();
        assert!(super::super::socket_answers(&path));
    }

    /// Two starts on one stale file: the second one does not remove the
    /// socket that the first one bound after both probes.
    #[test]
    fn a_socket_that_came_after_the_probe_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s");
        drop(UnixListener::bind(&path).unwrap());
        let stale = std::fs::symlink_metadata(&path).unwrap();
        // The time of a file has the step of the clock tick.
        std::thread::sleep(Duration::from_millis(30));
        std::fs::remove_file(&path).unwrap();
        let _first = UnixListener::bind(&path).unwrap();
        let err = remove_probed(&path, &stale).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse, "{err}");
        UnixStream::connect(&path).expect("the first socket answers");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
