//! The lines of the two files of a table ([`super`]).

use std::fs::File;
use std::net::Ipv4Addr;
use std::os::unix::fs::FileExt as _;

use super::KEPT;
use crate::router::user_rules::short_hash;

pub(super) const NAMES_HEAD: &str = "podnet-fake-names 1";
const MARK_HEAD: &str = "podnet-fake-mark 1 ";

pub(super) fn check_of(guest: &str, ip: Ipv4Addr, name: &str) -> String {
    short_hash(&[guest.as_bytes(), &ip.octets(), name.as_bytes()], 4)
}

pub(super) fn line_of(guest: &str, ip: Ipv4Addr, name: &str) -> String {
    format!("{ip} {name} {}\n", check_of(guest, ip, name))
}

pub(super) fn read_mark(file: &File) -> Option<u32> {
    let mut bytes = [0u8; 64];
    let n = file.read_at(&mut bytes, 0).ok()?;
    let rest = std::str::from_utf8(&bytes[..n])
        .ok()?
        .strip_prefix(MARK_HEAD)?;
    let (mark, check) = rest.strip_suffix('\n')?.split_once(' ')?;
    (check == short_hash(&[mark.as_bytes()], 4))
        .then(|| mark.parse().ok())
        .flatten()
        .filter(|mark| *mark <= KEPT)
}

/// A name of a query can hold each byte. One that does not fit in a line has
/// no address after a restart.
pub(super) fn fits(name: &str) -> bool {
    name.bytes().all(|b| b.is_ascii_graphic())
}

pub(super) fn mark_line(mark: u32) -> String {
    let mark = format!("{mark:08}");
    format!("{MARK_HEAD}{mark} {}\n", short_hash(&[mark.as_bytes()], 4))
}

/// What a file of names holds.
pub(super) struct Read {
    pub(super) names: Vec<(Ipv4Addr, String)>,
    /// The lines that are damaged, or of another guest.
    pub(super) bad: usize,
    /// The first line is not the one of this version.
    pub(super) other: bool,
    /// The file ends with a part of a line.
    pub(super) torn: bool,
    pub(super) bytes: u64,
    /// The bytes up to the last whole line.
    pub(super) whole: u64,
}

impl Read {
    pub(super) fn of(bytes: &[u8], guest: &str) -> Read {
        let whole = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        let mut lines = bytes[..whole].split(|b| *b == b'\n');
        let other = lines.next() != Some(NAMES_HEAD.as_bytes());
        let mut read = Read {
            names: Vec::new(),
            bad: 0,
            other,
            torn: whole < bytes.len(),
            bytes: bytes.len() as u64,
            whole: whole as u64,
        };
        if other {
            return read;
        }
        for line in lines.filter(|line| !line.is_empty()) {
            let name = std::str::from_utf8(line).ok().and_then(|line| {
                let mut words = line.split(' ');
                let (ip, name, check) = (words.next()?, words.next()?, words.next()?);
                let ip: Ipv4Addr = ip.parse().ok()?;
                (words.next().is_none() && check == check_of(guest, ip, name))
                    .then(|| (ip, name.to_string()))
            });
            match name {
                Some(name) => read.names.push(name),
                None => read.bad += 1,
            }
        }
        read
    }
}
