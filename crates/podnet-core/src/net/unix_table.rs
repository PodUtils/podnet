//! `/proc/net/unix`: the unix sockets of this network namespace.

use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

/// `__SO_ACCEPTCON`: the socket listens.
const LISTENS: u32 = 0x10000;

/// One socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub flags: u32,
    /// The type, for example `SOCK_STREAM`.
    pub kind: u32,
    /// 1: not connected.
    pub state: u32,
    /// The same number in the table of each process of one network namespace.
    pub inode: u64,
    /// The name, each byte as it is; `None` for a socket with no name.
    pub name: Option<Vec<u8>>,
}

impl Entry {
    /// A stream socket that does not listen and has no peer.
    pub fn is_bound_stream(&self) -> bool {
        self.kind == libc::SOCK_STREAM as u32 && self.state == 1 && self.flags & LISTENS == 0
    }

    pub fn path(&self) -> Option<&Path> {
        self.name
            .as_deref()
            .map(|name| Path::new(std::ffi::OsStr::from_bytes(name)))
    }
}

/// Each socket. A line that does not parse (a name with a line feed cuts its
/// line in two) is an error.
pub fn read() -> std::io::Result<Vec<Entry>> {
    read_at(Path::new("/proc/net/unix"))
}

/// Read the table of a process in another network namespace.
pub fn read_at(path: &Path) -> std::io::Result<Vec<Entry>> {
    let text = std::fs::read(path)?;
    text.split(|&b| b == b'\n')
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| {
            parse_line(line).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("a line of {} does not parse", path.display()),
                )
            })
        })
        .collect()
}

/// One line: `Num RefCount Protocol Flags Type St Inode [Path]`. `None` when
/// the 7 fields do not parse. The name is each byte after the 7th field and
/// its one separator.
pub fn parse_line(line: &[u8]) -> Option<Entry> {
    let mut i = 0;
    let mut fields = [0u64; 7];
    for (at, field) in fields.iter_mut().enumerate() {
        while i < line.len() && line[i] == b' ' {
            i += 1;
        }
        let start = i;
        while i < line.len() && !line[i].is_ascii_whitespace() {
            i += 1;
        }
        let word = std::str::from_utf8(&line[start..i]).ok()?;
        *field = match at {
            0 => u64::from_str_radix(word.strip_suffix(':')?, 16).ok()?,
            6 => word.parse().ok()?,
            _ => u64::from_str_radix(word, 16).ok()?,
        };
    }
    let name = match line.get(i..) {
        None | Some([]) => None,
        Some([b' ', name @ ..]) if !name.is_empty() => Some(name.to_vec()),
        _ => return None,
    };
    let [_, _, _, flags, kind, state, inode] = fields;
    Some(Entry {
        flags: flags as u32,
        kind: kind as u32,
        state: state as u32,
        inode,
        name,
    })
}
