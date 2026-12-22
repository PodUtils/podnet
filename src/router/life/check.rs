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
//!   socket of another network namespace is not in that list: the check
//!   cannot see it, and the start then fails with 69 (in use).
//!
//! The check starts no network, resolves no name, writes no file and sends
//! no ready signal. A free endpoint is free at the time of the check.

use std::path::{Path, PathBuf};

use podnet_netns::listen::ProxyListen;

use super::fail::Stage;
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
                    rows.push(free(Stage::Door, endpoint));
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
    let bound = bound_unix_paths();
    for (stage, path) in super::targets::sockets(config) {
        rows.push(unix_row(stage, &path, &bound));
    }
    if let Some(path) = ready_file {
        rows.push(ready_row(config, config_file, path));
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
fn ready_row(config: &Config, config_file: Option<&Path>, path: &Path) -> Row {
    let endpoint = format!("file:{}", path.display());
    let checked = super::targets::check_ready_path(config, config_file, path)
        .and_then(|()| super::ready::ReadyFile::new(path).check());
    if let Err(e) = checked {
        return busy(Stage::Ready, endpoint, e.detail);
    }
    match writable(&parent(path)) {
        Ok(()) => free(Stage::Ready, endpoint),
        Err(e) => busy(Stage::Ready, endpoint, format!("the directory: {e}")),
    }
}

/// The name of each bound unix socket of this network namespace (any
/// type), from `/proc/net/unix`, as bytes. A line that does not parse (a
/// name with a line feed cuts its line in two) is an error: each socket
/// path is then a doubt.
pub(super) fn bound_unix_paths() -> std::io::Result<Vec<Vec<u8>>> {
    let text = std::fs::read("/proc/net/unix")?;
    let mut names = Vec::new();
    for line in text.split(|&b| b == b'\n').skip(1) {
        if line.is_empty() {
            continue;
        }
        match parse_line(line) {
            Some(Some(name)) => names.push(name),
            Some(None) => {}
            None => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "a line of /proc/net/unix does not parse",
                ))
            }
        }
    }
    Ok(names)
}

/// One line of `/proc/net/unix`: `Num RefCount Protocol Flags Type St
/// Inode [Path]`. `None` when the 7 fields do not parse; else the name
/// (each byte after the 7th field and its one separator, as it is), if
/// the socket has one.
fn parse_line(line: &[u8]) -> Option<Option<Vec<u8>>> {
    let mut i = 0;
    for field in 0..7 {
        while i < line.len() && line[i] == b' ' {
            i += 1;
        }
        let start = i;
        while i < line.len() && !line[i].is_ascii_whitespace() {
            i += 1;
        }
        let word = std::str::from_utf8(&line[start..i]).ok()?;
        let ok = match field {
            0 => word
                .strip_suffix(':')
                .is_some_and(|w| u64::from_str_radix(w, 16).is_ok()),
            6 => word.parse::<u64>().is_ok(),
            _ => u64::from_str_radix(word, 16).is_ok(),
        };
        if !ok {
            return None;
        }
    }
    match line.get(i..) {
        None | Some([]) => Some(None),
        Some([b' ', name @ ..]) if !name.is_empty() => Some(Some(name.to_vec())),
        _ => None,
    }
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

/// The row of a unix socket path, with no connect.
fn unix_row(stage: Stage, path: &Path, bound: &std::io::Result<Vec<Vec<u8>>>) -> Row {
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
            match bound {
                Err(e) => busy(stage, endpoint, format!("unknown: /proc/net/unix: {e}")),
                Ok(bound) if served(path, bound) => {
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
