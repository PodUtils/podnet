//! The small values of the control socket: the clock, the token path and
//! the constant-time compare.

use std::path::{Path, PathBuf};

use anyhow::anyhow;

use crate::exit::{self, Fault};
use crate::identity::AllowList;

/// The seconds of the clock.
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The path of the token file of a socket.
pub fn token_path(socket: &Path) -> PathBuf {
    let mut name = socket.as_os_str().to_os_string();
    name.push(".token");
    PathBuf::from(name)
}

/// True when two byte strings are equal, in constant time.
pub(super) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The allow list of one fingerprint (the peer of `peer:FP/SERVICE`). A
/// text that is no one fingerprint exits 64.
pub fn peer_list(fingerprint: &str) -> anyhow::Result<AllowList> {
    let bad = |why: String| exit::fault(Fault::Usage, anyhow!("peer {fingerprint:?}: {why}"));
    if fingerprint.is_empty() || fingerprint.contains(char::is_whitespace) {
        return Err(bad("give one fingerprint".into()));
    }
    // One fingerprint is no file: the line of the parser has no `line 1: `.
    let list = AllowList::parse(fingerprint).map_err(|e| {
        let why = format!("{e:#}");
        bad(why.strip_prefix("line 1: ").unwrap_or(&why).to_string())
    })?;
    if list.len() != 1 {
        return Err(bad("give one fingerprint".into()));
    }
    Ok(list)
}
