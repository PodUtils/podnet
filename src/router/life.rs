//! The life of `podnet route` (P1 to P4, P7 to P9): the start in a fixed
//! order, the ready signals and the clean stop.
//!
//! The start ([`start::start`]), after the file is read and checked:
//!
//! 1. Bind each published listener of each guest ([`crate::router::guest::life`]).
//! 2. Bring up each network.
//! 3. Bind the doors (and their DNS doors), the guest wires and the control
//!    socket; start the pumps and wait until each one serves. A socket path
//!    follows the rule of v0.4.0-beta.27: a socket that answers is refused,
//!    a stale one goes.
//! 4. Set the kernel mode.
//! 5. The commit: the ready file, the ready document (`--detach`, `--name`)
//!    and `READY=1` ([`notify`]).
//!
//! A failure at a step undoes each step before it and gives one line
//! ([`fail`]). With `--start-timeout`, one deadline covers the steps.

use std::path::Path;

pub mod check;
mod commit;
pub mod fail;
pub mod notify;
pub mod ready;
pub mod start;
mod status;
pub mod stop;
pub mod targets;
pub mod watchdog;

#[cfg(test)]
mod e21_tests;
#[cfg(test)]
mod e37_tests;
#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod peer_tests;
#[cfg(test)]
mod sim_guest;
#[cfg(test)]
mod start_tests;

/// A guest or a door that the control socket removed: a socket file at
/// its path goes (the rule of v0.4.0-beta.27).
pub fn remove_socket_file(path: &Path) {
    use std::os::unix::fs::FileTypeExt as _;
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
        let _ = std::fs::remove_file(path);
    }
}

/// The same bind and loopback check at the start and at --check-bind.
fn bind_publish<'a>(
    entries: impl IntoIterator<Item = &'a super::guest::publish::Publish>,
) -> Result<Vec<super::guest::life::Bound>, (super::guest::publish::Publish, std::io::Error)> {
    use super::guest::{life, publish::Proto};
    let bound = life::bind_all(entries)?;
    for b in &bound {
        if b.entry.proto == Proto::Tcp {
            crate::net::loopback::check(b.local().ip(), "publish")
                .map_err(|e| (b.entry, std::io::Error::other(e)))?;
        }
    }
    Ok(bound)
}
