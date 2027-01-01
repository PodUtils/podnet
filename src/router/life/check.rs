//! `route --check-bind` (P9): whether each endpoint of the file is free
//! now, with no start. Each doubt is busy.
//!
//! * The ready file follows the rules of the start ([`super::targets`],
//!   [`super::ready`]).
//! * Each published listener, each TCP door and each DNS door is bound
//!   as the router binds it, all at the same time (two entries of the file
//!   at one address fail here), and released at the end. A DNS door binds
//!   UDP first, then TCP on the port of the UDP socket.
//! * Each unix path (wire, control socket, door) needs a directory that
//!   this user can write. No file at the path is free; a file of another
//!   kind is busy. A socket file is busy when `/proc/net/unix` lists a
//!   bound socket (any type) with the same file name in the same
//!   directory (the device and inode of the directories), or bound in a
//!   staging directory `.pnb-*` of that directory (podnet binds there and
//!   then moves the socket to its path, so the kernel keeps the staging
//!   name); else it is stale and free (the start takes it). A relative
//!   name (also `@...`) with the same file name, a directory that cannot
//!   be read and a line of the list that does not parse are doubts
//!   (busy). The check never connects. When
//!   `/proc/net/unix` cannot be read, a socket file is busy (unknown). A
//!   table of another network namespace of this user counts too.
//!
//! The check starts no network, resolves no name, writes no file and sends
//! no ready signal. A free endpoint is free at the time of the check.

use std::path::{Path, PathBuf};

use podnet_netns::listen::ProxyListen;

use super::fail::Stage;
use crate::net::unix_table;
use crate::router::guest;
use crate::router::Config;

/// One endpoint and what the check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub stage: Stage,
    pub endpoint: String,
    /// `None` when it is free; else why it is not.
    pub busy: Option<String>,
}

/// Check each endpoint of `config`; `ready_file` is the path of
/// `--ready-file`, if any, and `config_file` the path of the file.
pub fn check_bind(
    config: &Config,
    ready_file: Option<&Path>,
    config_file: Option<&Path>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut held = Vec::new();
    for (i, g) in config.guests.iter().enumerate() {
        let what = format!("guests[{i}]");
        let Ok((_, net)) = g.check(&what) else {
            continue;
        };
        if let Ok(entries) = guest::publish::parse(&what, &g.publish, net) {
            for entry in &entries {
                let endpoint = guest::life::shown(entry);
                match guest::life::bind_all([entry]) {
                    Ok(bound) => {
                        held.extend(bound);
                        rows.push(free(Stage::Publish, endpoint));
                    }
                    Err((_, e)) => rows.push(busy(Stage::Publish, endpoint, e.to_string())),
                }
            }
        }
    }
    let mut ip = Vec::new();
    let mut dns = Vec::new();
    for (i, d) in config.doors.iter().enumerate() {
        if let Ok(ProxyListen::Tcp(addr)) = ProxyListen::parse(&d.listen) {
            let endpoint = format!("tcp:{addr}");
            match std::net::TcpListener::bind(addr) {
                Ok(l) => {
                    ip.push(l);
                    // The start refuses a loopback that no client reaches.
                    let door = format!("door {addr}");
                    rows.push(match crate::net::loopback::check(addr.ip(), &door) {
                        Ok(()) => free(Stage::Door, endpoint),
                        Err(e) => busy(Stage::Door, endpoint, e.to_string()),
                    });
                }
                Err(e) => rows.push(busy(Stage::Door, endpoint, e.to_string())),
            }
        }
        if let Ok(Some((addr, _))) = d.dns(i) {
            let endpoint = format!("dns:{addr}");
            // egress-exempt: a trial bind of the DNS door of the file, as
            // `forwards::bind_dns`: TCP takes the port of the UDP socket.
            let both = std::net::UdpSocket::bind(addr).and_then(|u| {
                let bound = u.local_addr()?;
                std::net::TcpListener::bind(bound).map(|t| (u, t))
            });
            match both {
                Ok(pair) => {
                    dns.push(pair);
                    rows.push(free(Stage::Door, endpoint));
                }
                Err(e) => rows.push(busy(Stage::Door, endpoint, e.to_string())),
            }
        }
    }
    let bound = std::cell::OnceCell::new();
    for (stage, path) in super::targets::sockets(config) {
        rows.push(unix_row(stage, &path, &bound));
    }
    if let Some(path) = ready_file {
        rows.push(ready_row(config, config_file, path, || {
            super::ready::Identity::of_self(0)
        }));
    }
    // Each trial listener closes here, after the last bind.
    drop((held, ip, dns));
    rows
}

fn free(stage: Stage, endpoint: String) -> Row {
    Row {
        stage,
        endpoint,
        busy: None,
    }
}

fn busy(stage: Stage, endpoint: String, why: String) -> Row {
    Row {
        stage,
        endpoint,
        busy: Some(why),
    }
}

fn writable(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt as _;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes())?;
    // SAFETY: access() with a valid path.
    match unsafe { libc::access(c.as_ptr(), libc::W_OK | libc::X_OK) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

fn parent(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The row of the ready file.
fn ready_row(
    config: &Config,
    config_file: Option<&Path>,
    path: &Path,
    identity: impl FnOnce() -> super::ready::Identity,
) -> Row {
    let file = super::ready::ReadyFile::new(path);
    let endpoint = format!("file:{}", path.display());
    let checked = super::targets::check_ready_path(config, config_file, path)
        .and_then(|()| file.check())
        .and_then(|()| file.check_identity(&identity()));
    if let Err(e) = checked {
        return busy(Stage::Ready, endpoint, e.detail);
    }
    match writable(&parent(path)) {
        Ok(()) => free(Stage::Ready, endpoint),
        Err(e) => busy(Stage::Ready, endpoint, format!("the directory: {e}")),
    }
}

/// Include each network namespace of this user once. Ignore a process
/// that went away between the directory read and the lookup. The namespaces
/// of a process with more capabilities (`systemd --user`) cannot be read: its
/// table says whether it is in a network that was read. In another mount
/// namespace (a container), a path can name another file: only the file name of
/// its sockets counts.
pub(super) fn bound_unix_paths() -> std::io::Result<Vec<Vec<u8>>> {
    use std::os::unix::fs::MetadataExt as _;
    let mut entries = unix_table::read()?;
    let mut seen = std::collections::HashSet::from([dir_id(Path::new("/proc/self/ns/net"))?]);
    let mounts = dir_id(Path::new("/proc/self/ns/mnt"))?;
    let uid = std::fs::metadata("/proc/self")?.uid();
    for item in std::fs::read_dir("/proc")? {
        let item = item?;
        if item.file_name().to_string_lossy().parse::<u32>().is_err() {
            continue;
        }
        let dir = item.path();
        let read = || -> std::io::Result<_> {
            if item.metadata()?.uid() != uid {
                return Ok(None);
            }
            let id = match dir_id(&dir.join("ns/net")) {
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => None,
                id => Some(id?),
            };
            if id.is_some_and(|id| seen.contains(&id)) {
                return Ok(None);
            }
            let mut table = unix_table::read_at(&dir.join("net/unix"))?;
            if id.is_none() && same_network(&table, &entries) {
                return Ok(None);
            }
            if !dir_id(&dir.join("ns/mnt")).is_ok_and(|id| id == mounts) {
                for name in table.iter_mut().filter_map(|entry| entry.name.as_mut()) {
                    *name = file_part(name).to_vec();
                }
            }
            Ok(Some((id, table)))
        };
        match read() {
            Ok(Some((id, table))) => {
                seen.extend(id);
                entries.extend(table);
            }
            Ok(None) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(std::io::Error::other(format!(
                    "cannot check the network namespace at {}: {e}",
                    dir.display()
                )))
            }
        }
    }
    Ok(entries.into_iter().filter_map(|entry| entry.name).collect())
}

/// The file name in `name`, with the staging directory of podnet before it
/// (`.pnb-1/s`): the relative form, which [`served`] takes as a doubt.
fn file_part(name: &[u8]) -> &[u8] {
    let mut parts = name.rsplitn(3, |&b| b == b'/');
    let file = parts.next().unwrap_or(name);
    match parts.next() {
        Some(dir) if dir.starts_with(b".pnb-") => &name[name.len() - file.len() - dir.len() - 1..],
        _ => file,
    }
}

/// True when `table` has no socket, or has one that `known` also has: the two
/// tables are of one network namespace.
fn same_network(table: &[unix_table::Entry], known: &[unix_table::Entry]) -> bool {
    let known: std::collections::HashSet<u64> = known.iter().map(|entry| entry.inode).collect();
    table.is_empty() || table.iter().any(|entry| known.contains(&entry.inode))
}

/// The (device, inode) of the directory `dir`.
fn dir_id(dir: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(dir).map(|m| (m.dev(), m.ino()))
}

/// True when a socket of `bound` can be the one at `path`; each doubt is
/// true. A name with the same file name in the same directory (the same
/// device and inode of the two directories) serves it; so does a staging
/// socket of podnet in that directory (`DIR/.pnb-*/s`: podnet binds there
/// and moves the socket, and the kernel keeps the staging name); a
/// relative staging name (`.pnb-1/s`) is a doubt. A
/// relative name (also one that starts with `@`, which the kernel also
/// uses for an abstract name) with the same file name is a doubt; so is a
/// directory that cannot be read.
fn served(path: &Path, bound: &[Vec<u8>]) -> bool {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let Some(file) = path.file_name().map(OsStr::as_bytes) else {
        return true;
    };
    let Ok(own) = dir_id(&parent(path)) else {
        return true;
    };
    let same_dir = |dir: Option<&Path>| match dir.map(dir_id) {
        Some(Ok(id)) => id == own,
        _ => true,
    };
    bound.iter().any(|name| {
        let listed = Path::new(OsStr::from_bytes(name));
        let listed_file = listed.file_name().map(OsStr::as_bytes);
        let absolute = name.starts_with(b"/");
        // A staging socket of podnet (`X/.pnb-*/s`) first: it was moved to
        // its path. A relative one (`.pnb-1/s`) is a doubt.
        let staging = listed_file == Some(b"s".as_slice())
            && listed
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|d| d.as_bytes().starts_with(b".pnb-"));
        // A staging name of another directory falls through: the path can
        // also be a socket of its own.
        if staging && (!absolute || same_dir(listed.parent().and_then(Path::parent))) {
            return true;
        }
        if !absolute {
            return listed_file == Some(file);
        }
        listed_file == Some(file) && same_dir(listed.parent())
    })
}

/// Read the table again before "busy". Between the first read and the look at
/// the directories, a socket of another program can go with its directory: a
/// directory that is gone is a doubt, and the next table does not list it.
fn still_served(path: &Path) -> bool {
    (0..3).all(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        bound_unix_paths().map_or(true, |bound| served(path, &bound))
    })
}

/// The row of a unix socket path, with no connect.
fn unix_row(
    stage: Stage,
    path: &Path,
    bound: &std::cell::OnceCell<std::io::Result<Vec<Vec<u8>>>>,
) -> Row {
    let endpoint = format!("unix:{}", path.display());
    let dir = parent(path);
    if !std::fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return busy(stage, endpoint, "the directory is not a directory".into());
    }
    if let Err(e) = writable(&dir) {
        return busy(stage, endpoint, format!("the directory: {e}"));
    }
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => free(stage, endpoint),
        Err(e) => busy(stage, endpoint, e.to_string()),
        Ok(meta) => {
            use std::os::unix::fs::FileTypeExt as _;
            if !meta.file_type().is_socket() {
                return busy(
                    stage,
                    endpoint,
                    "a file of another kind is at the path".into(),
                );
            }
            match bound.get_or_init(bound_unix_paths) {
                Err(e) => busy(stage, endpoint, format!("unknown: /proc/net/unix: {e}")),
                Ok(bound) if served(path, bound) && still_served(path) => {
                    busy(stage, endpoint, "a process serves the socket".into())
                }
                // A stale socket: the start takes it.
                Ok(_) => free(stage, endpoint),
            }
        }
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
