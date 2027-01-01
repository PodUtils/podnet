//! The identity of the router and its ready file (P1).
//!
//! `route --ready-file PATH` writes one JSON document when the router is
//! ready: each network that is not optional is up, each listener is bound,
//! each pump runs and the kernel mode is set. A guest peer can come later.
//! The router writes the file again when a peer comes or goes, after each
//! change of the control socket and when the state of a network changes.
//!
//! At the path there is no file, or a regular file of this user with one
//! name; each other thing stays and fails the start (78). Each write goes
//! to a new private file in the same directory (`O_EXCL`, `O_NOFOLLOW`)
//! and replaces the path with one rename. After the first write, only the
//! file that the router wrote last is replaced: when another file came to
//! the path, it stays and the router writes no more. The clean stop removes
//! the file only while it is the file that the router wrote last. One
//! writer at a time takes the state of the router inside its turn. The
//! document holds only the keys of [`document`]: no spec of a network and
//! no secret. [`super::targets`] keeps the path out of the config file and
//! the run and state directories.
//!
//! The identity lets a reader tell this process from a later one with the
//! same pid: the boot of the host (`boot_id`) and the start time of the
//! process in clock ticks since the boot (`start_ticks`, field 22 of
//! `/proc/PID/stat`). [`matches()`] checks both, and that the process has
//! not ended (a zombie does not match). A ready file needs each part of the
//! identity: a host with no `/proc` cannot give one.

use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use super::fail::{reason, Stage, StartFailure};

/// The version of the document of the ready file.
pub const SCHEMA: u64 = 1;

/// The identity of this process.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub pid: u32,
    pub boot_id: Option<String>,
    pub start_ticks: Option<u64>,
    /// The SHA-256 of the program that runs (read once, at the start:
    /// a new file at the path of the program does not change it).
    pub exe_sha256: Option<String>,
    /// The time when `podnet route` started, in seconds since the epoch.
    pub started: i64,
}

impl Identity {
    /// The identity of this process, which started at `started`. It reads
    /// the whole program: call it on a thread that may block.
    pub fn of_self(started: i64) -> Identity {
        let pid = std::process::id();
        Identity {
            pid,
            boot_id: boot_id(),
            start_ticks: start_ticks(pid),
            exe_sha256: sha256_of(Path::new("/proc/self/exe")),
            started,
        }
    }

    /// The identity with the digest left out: an empty text stands for it when the
    /// program can be read. It costs no time, so a start checks it first.
    pub fn quick(started: i64) -> Identity {
        use std::io::Read as _;
        let pid = std::process::id();
        let program = std::fs::File::open("/proc/self/exe");
        let read = program.and_then(|mut file| file.read_exact(&mut [0]));
        Identity {
            pid,
            boot_id: boot_id(),
            start_ticks: start_ticks(pid),
            exe_sha256: read.ok().map(|()| String::new()),
            started,
        }
    }

    /// Each part is there.
    pub fn complete(&self) -> bool {
        self.pid != 0
            && self.boot_id.is_some()
            && self.start_ticks.is_some()
            && self.exe_sha256.is_some()
    }

    pub fn json(&self) -> Value {
        json!({
            "pid": self.pid,
            "boot_id": self.boot_id,
            "start_ticks": self.start_ticks,
            "exe_sha256": self.exe_sha256,
            "started": self.started,
        })
    }
}

/// The boot of this host (`/proc/sys/kernel/random/boot_id`).
pub fn boot_id() -> Option<String> {
    let text = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// The state (field 3) and the start (field 22, clock ticks since the
/// boot) of the process `pid`.
fn stat_of(pid: u32) -> Option<(char, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the command (field 2) can hold spaces and parentheses:
    // the fields after it start after the last ')'.
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    Some((state, fields.nth(18)?.parse().ok()?))
}

/// The start of the process `pid` in clock ticks since the boot.
pub fn start_ticks(pid: u32) -> Option<u64> {
    stat_of(pid).map(|(_, ticks)| ticks)
}

/// The SHA-256 of a file, as hex.
pub fn sha256_of(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether the process that `doc` names runs now: the same boot, a live
/// pid that has not ended (no zombie), and the same start. A document of a
/// process that ended, also when another process has its pid now, does not
/// match.
pub fn matches(doc: &Value) -> bool {
    let (Some(pid), Some(ticks), Some(boot)) = (
        doc["pid"].as_u64(),
        doc["start_ticks"].as_u64(),
        doc["boot_id"].as_str(),
    ) else {
        return false;
    };
    let Ok(pid) = u32::try_from(pid) else {
        return false;
    };
    let Some((state, now)) = stat_of(pid) else {
        return false;
    };
    boot_id().as_deref() == Some(boot) && now == ticks && !matches!(state, 'Z' | 'X' | 'x')
}

/// The paths and names of the router for the document.
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub config: Option<PathBuf>,
    pub control: Option<String>,
    /// Each state directory that the router changes.
    pub state_dirs: Vec<PathBuf>,
}

/// The document of the ready file: the identity and the keys of the
/// status document that a reader needs, and no other key.
pub fn document(status: &Value, id: &Identity, ctx: &Context, seq: u64) -> Value {
    let pick = |v: &Value, keys: &[&str]| -> Value {
        let mut out = serde_json::Map::new();
        for k in keys {
            out.insert((*k).to_string(), v[*k].clone());
        }
        Value::Object(out)
    };
    let list = |key: &str, keys: &[&str]| -> Value {
        status[key]
            .as_array()
            .map(|a| a.iter().map(|v| pick(v, keys)).collect::<Vec<_>>())
            .unwrap_or_default()
            .into()
    };
    // Only an optional network has the keys of its state.
    let mut networks = list("networks", &["name", "kind", "up", "health", "way"]);
    let rows = networks.as_array_mut().into_iter().flatten();
    for (row, of) in rows.zip(status["networks"].as_array().into_iter().flatten()) {
        for key in crate::router::optional::KEYS {
            if let Some(value) = of.get(key) {
                row[key] = value.clone();
            }
        }
    }
    let mut doc = serde_json::Map::new();
    if let Value::Object(identity) = id.json() {
        doc.extend(identity);
    }
    let extra = json!({
        "schema": SCHEMA,
        "podnet": podnet_core::build::version(),
        "state": "ready",
        "seq": seq,
        "config": ctx.config.as_ref().map(|p| p.display().to_string()),
        "control": ctx.control,
        "state_dir": ctx.state_dirs.first().map(|p| p.display().to_string()),
        "state_dirs": ctx.state_dirs.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "guests": list("guests", &[
            "name", "wire", "peer", "peer_changes", "last_peer_change", "publish", "publish_listeners", "way",
            "tailscale_way",
        ]),
        "doors": list("doors", &["listen"]),
        "networks": networks,
    });
    if let Value::Object(extra) = extra {
        doc.extend(extra);
    }
    Value::Object(doc)
}

/// The identity of a file: its device, its inode, its time of change of
/// the data (seconds, nanoseconds) and its size. A file that takes a free
/// inode again gets a new time and size.
pub type Id = (u64, u64, i64, i64, u64);

fn id_of(meta: &std::fs::Metadata) -> Id {
    use std::os::unix::fs::MetadataExt as _;
    (
        meta.dev(),
        meta.ino(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.size(),
    )
}

/// What the router knows of the file at the path.
#[derive(Default)]
struct Last {
    /// The file that the router wrote last.
    id: Option<Id>,
    seq: u64,
    /// Another file came to the path after a write: the router no longer
    /// writes there.
    lost: bool,
}

/// What is at a path, with no link followed.
enum At {
    None,
    /// A regular file of this user with one name.
    Own(Id),
    /// Each other thing: a link, a directory, a socket, a file of another
    /// user, a file with two names.
    Other(&'static str),
}

fn at(path: &Path) -> std::io::Result<At> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(At::None),
        Err(e) => return Err(e),
    };
    // SAFETY: geteuid() has no arguments and cannot fail.
    let uid = unsafe { libc::geteuid() };
    Ok(if meta.file_type().is_symlink() {
        At::Other("a symbolic link")
    } else if !meta.file_type().is_file() {
        At::Other("not a regular file")
    } else if meta.uid() != uid {
        At::Other("a file of another user")
    } else if meta.nlink() != 1 {
        At::Other("a file with more than one name")
    } else {
        At::Own(id_of(&meta))
    })
}

/// The ready file of `route --ready-file`.
pub struct ReadyFile {
    pub path: PathBuf,
    seq: AtomicU64,
    turn: Mutex<Last>,
}

impl ReadyFile {
    pub fn new(path: &Path) -> ReadyFile {
        ReadyFile {
            path: path.to_path_buf(),
            seq: AtomicU64::new(0),
            turn: Mutex::new(Last::default()),
        }
    }

    fn fail(&self, why: &'static str, code: i32, text: &str) -> StartFailure {
        StartFailure::new(
            Stage::Ready,
            format!("file:{}", self.path.display()),
            why,
            code,
            text,
            &[],
        )
    }

    /// A write of the file that failed: 69, stage ready.
    pub fn unwritable(&self, text: &str) -> StartFailure {
        self.fail(reason::UNWRITABLE, crate::exit::UNAVAILABLE, text)
    }

    pub(super) fn check_identity(&self, id: &Identity) -> Result<(), StartFailure> {
        if !id.complete() {
            return Err(self.unwritable("the identity of the process is not whole (pid, boot_id, start_ticks, exe_sha256). Check /proc and read access to the program"));
        }
        Ok(())
    }

    fn turn(&self) -> std::sync::MutexGuard<'_, Last> {
        self.turn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn parent(&self) -> &Path {
        match self.path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        }
    }

    /// The check of the path: no file, or a regular file of this user with
    /// one name. Each other thing is a fault of the command (78) and stays.
    fn check_target(&self) -> Result<(), StartFailure> {
        match at(&self.path) {
            Ok(At::None | At::Own(_)) => Ok(()),
            Ok(At::Other(what)) => Err(self.fail(
                reason::INVALID,
                crate::exit::CONFIG,
                &format!("the path is {what}; podnet does not replace it"),
            )),
            // A permission or an I/O fault of the host: 69, with its kind.
            Err(e) => Err(self.unwritable(&format!("{e} ({:?})", e.kind()))),
        }
    }

    /// The checks before the start: a directory at the parent, and no
    /// thing at the path but a regular file of this user with one name.
    pub fn check(&self) -> Result<(), StartFailure> {
        self.name()?;
        let dir = self.parent();
        let not_dir = || {
            self.fail(
                reason::INVALID,
                crate::exit::CONFIG,
                &format!("{} is not a directory", dir.display()),
            )
        };
        match std::fs::metadata(dir) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(not_dir()),
            // No directory there: a fault of the command (78).
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                return Err(not_dir())
            }
            // A permission or an I/O fault of the host: 69, with its kind.
            Err(e) => {
                return Err(self.unwritable(&format!("{}: {e} ({:?})", dir.display(), e.kind())))
            }
        }
        self.check_target()
    }

    fn name(&self) -> Result<OsString, StartFailure> {
        self.path
            .file_name()
            .map(OsStr::to_os_string)
            .ok_or_else(|| {
                self.fail(
                    reason::INVALID,
                    crate::exit::CONFIG,
                    "the path has no file name",
                )
            })
    }

    /// Another file came to the path: the router no longer writes there.
    pub fn lost(&self) -> bool {
        self.turn().lost
    }

    /// A new private file with a name that no file has, in the directory
    /// of the path (`O_EXCL`, `O_NOFOLLOW`).
    fn create_temp(&self, name: &OsStr) -> std::io::Result<(PathBuf, std::fs::File)> {
        let mut last = None;
        for _ in 0..8 {
            // A random name (T-545: no temp path is named by the pid).
            let tmp = podnet_core::state::temp::beside(&self.parent().join(name));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(&tmp)
            {
                Ok(file) => return Ok((tmp, file)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("no free temporary name")))
    }

    /// Write the document that `make` gives for the next number, in one
    /// turn. `commit` decides at the last moment, after the new file is on
    /// disk and before its rename: false leaves the path as it was.
    ///
    /// The rename replaces no file, or a regular file of this user with one
    /// name (78 for each other thing). After the first write, it replaces
    /// only the file that the router wrote last: a file that another
    /// process put there stays, and the router writes no more.
    pub fn write(
        &self,
        make: impl FnOnce(u64) -> Value,
        commit: impl FnOnce() -> bool,
    ) -> Result<(), StartFailure> {
        let name = self.name()?;
        let mut last = self.turn();
        if last.lost {
            return Err(self.fail(
                reason::INVALID,
                crate::exit::CONFIG,
                "another file is at the path; podnet writes no more",
            ));
        }
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let doc = make(seq);
        let unwritable = |e: std::io::Error| {
            self.fail(reason::UNWRITABLE, crate::exit::UNAVAILABLE, &e.to_string())
        };
        let (tmp, mut file) = self.create_temp(&name).map_err(unwritable)?;
        // From here the temporary file is the router's own.
        let written = (|| -> std::io::Result<Id> {
            file.write_all(format!("{doc:#}\n").as_bytes())?;
            file.sync_all()?;
            Ok(id_of(&file.metadata()?))
        })();
        drop(file);
        let drop_tmp = || {
            let _ = std::fs::remove_file(&tmp);
        };
        let id = match written {
            Ok(id) => id,
            Err(e) => {
                drop_tmp();
                return Err(unwritable(e));
            }
        };
        let now = match at(&self.path) {
            Ok(now) => now,
            Err(e) => {
                drop_tmp();
                return Err(unwritable(e));
            }
        };
        let refused = match (&now, last.id) {
            (At::Other(what), _) => Some(format!("the path is {what}; podnet does not replace it")),
            (At::Own(now), Some(ours)) if *now != ours => {
                Some("another file came to the path; podnet does not replace it".into())
            }
            _ => None,
        };
        if let Some(text) = refused {
            drop_tmp();
            if last.id.is_some() {
                last.lost = true;
            }
            return Err(self.fail(reason::INVALID, crate::exit::CONFIG, &text));
        }
        if !commit() {
            drop_tmp();
            return Err(self.fail(
                reason::DEADLINE,
                crate::exit::TEMPFAIL,
                "the start ended before the rename",
            ));
        }
        if let Err(e) = std::fs::rename(&tmp, &self.path) {
            drop_tmp();
            return Err(unwritable(e));
        }
        last.id = Some(id);
        last.seq = seq;
        Ok(())
    }

    /// At a clean stop: remove the file, but only while it is the file
    /// that the router wrote last (the same device and inode, and the same
    /// time and size). Each other file stays. True when the file went.
    pub fn remove_if_ours(&self) -> bool {
        let last = self.turn();
        let Some(ours) = last.id else {
            return false;
        };
        match at(&self.path) {
            Ok(At::Own(id)) if id == ours => std::fs::remove_file(&self.path).is_ok(),
            _ => false,
        }
    }
}

#[cfg(test)]
#[path = "ready_tests.rs"]
mod tests;
