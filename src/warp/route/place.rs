//! Whose resolver a TUN of `warp tun --default-route` can change.
//!
//! A network namespace shares two things with its host: the socket of D-Bus,
//! through which `resolvectl` speaks to systemd-resolved, and, with no mount
//! namespace of its own, `/etc`. systemd-resolved takes the number of an
//! interface: in a namespace, the number of the TUN is the number of another
//! link of the host. So podnet changes a resolver only when it can prove that
//! the resolver is the one of its own network namespace:
//!
//! * systemd-resolved, when the kernel lists the socket on which it listens in
//!   this namespace (`/proc/self/net/unix` has the sockets of one network
//!   namespace), or when its process has this namespace;
//! * the resolver file, when PID 1 has this namespace too, or when PID 1 has
//!   another file at this path. A sandbox can have a PID 1 of its own over the
//!   `/etc` of its host. There, only a file of systemd-resolved tells that it
//!   is the one of the host.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

/// The PID namespace of the kernel itself (`PROC_PID_INIT_INO`).
const FIRST_PIDS: &str = "pid:[4026531836]";
/// The flags of a socket that listens (`__SO_ACCEPTCON`).
const LISTENS: &str = "00010000";

/// The files that the decision reads. A test gives its own.
#[derive(Debug, Clone)]
pub struct Sources {
    pub proc: PathBuf,
    /// The run directory of systemd-resolved.
    pub resolved: PathBuf,
    pub resolv: PathBuf,
}

impl Sources {
    pub fn system() -> Sources {
        Sources {
            proc: "/proc".into(),
            resolved: "/run/systemd/resolve".into(),
            resolv: pod_warp::route::resolv::RESOLV.into(),
        }
    }
}

/// The resolver file that this namespace can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    /// The name of its record in the state directory, from what stays after a
    /// change of the file: its directory, or the file of a bind mount. The file of a namespace
    /// has its own: a `warp down` elsewhere does not take the record.
    pub record: String,
}

/// What a TUN can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// systemd-resolved serves this network namespace.
    pub resolved: bool,
    /// The resolver file, or why it stays as it is.
    pub file: Result<File, &'static str>,
}

/// Why the file stays.
pub const OF_THE_HOST: &str =
    "this is another network namespace, and its resolver file is the one of the host";
pub const NO_PROOF: &str =
    "podnet cannot read the namespaces of PID 1, so the resolver can be the one of the host";

impl Place {
    pub fn find(sources: &Sources) -> Place {
        let own = network(&sources.proc.join("self"));
        let resolved = sources.resolved.is_dir() && own.is_some() && is_here(sources, &own);
        Place {
            resolved,
            file: file(sources, own, resolved),
        }
    }
}

/// The network namespace of the process at `dir`, for example `net:[4026]`.
fn network(dir: &Path) -> Option<PathBuf> {
    std::fs::read_link(dir.join("ns/net")).ok()
}

/// Whether systemd-resolved runs in this network namespace.
fn is_here(sources: &Sources, own: &Option<PathBuf>) -> bool {
    let listed = std::fs::read_to_string(sources.proc.join("self/net/unix"));
    // The connection of a client has the path too.
    let is_socket = |line: &str| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let path = fields.get(7).map(Path::new);
        fields.get(3) == Some(&LISTENS) && path.is_some_and(|p| p.starts_with(&sources.resolved))
    };
    if listed.is_ok_and(|text| text.lines().any(is_socket)) {
        return true;
    }
    // A version with no socket of its own. The kernel cuts the name.
    let processes = std::fs::read_dir(&sources.proc).into_iter().flatten();
    processes.flatten().any(|entry| {
        let dir = entry.path();
        std::fs::read_to_string(dir.join("comm")).is_ok_and(|c| c.trim_end() == "systemd-resolve")
            && network(&dir) == *own
    })
}

fn id(path: &Path) -> Option<(u64, u64)> {
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// The file at `path` of PID 1, whose root is `root`. The kernel follows an
/// absolute link from the root of this process, so each link is read here.
fn of_init(root: &Path, path: &Path) -> Option<PathBuf> {
    let inside = |p: &Path| root.join(p.strip_prefix("/").unwrap_or(p));
    let mut path = path.to_path_buf();
    for _ in 0..8 {
        match std::fs::read_link(inside(&path)) {
            Ok(link) => path = path.parent()?.join(link),
            Err(_) => return Some(inside(&path)),
        }
    }
    None
}

/// Whether PID 1 has the network namespace `own`. To read the link of the
/// namespace needs the rights of a debugger, which root in a container does not
/// have over a PID 1 of another user. The files of `/proc/PID/net` need none:
/// each network namespace has its own.
fn is_with_init(sources: &Sources, own: &Path) -> Option<bool> {
    if let Some(init) = network(&sources.proc.join("1")) {
        return Some(init == own);
    }
    let of = |process: &str| id(&sources.proc.join(process).join("net/dev"));
    Some(of("1")? == of("self")?)
}

/// Whether this process is in a PID namespace of its own, with a resolver file
/// that a systemd-resolved elsewhere writes.
fn is_of_resolved(sources: &Sources) -> bool {
    let pids = std::fs::read_link(sources.proc.join("self/ns/pid"));
    let is_first = pids.is_ok_and(|pids| pids == Path::new(FIRST_PIDS));
    let file = std::fs::canonicalize(&sources.resolv);
    let dir = std::fs::canonicalize(&sources.resolved);
    !is_first && matches!((file, dir), (Ok(file), Ok(dir)) if file.starts_with(&dir))
}

fn file(sources: &Sources, own: Option<PathBuf>, resolved: bool) -> Result<File, &'static str> {
    let resolv = &sources.resolv;
    if is_with_init(sources, &own.ok_or(NO_PROOF)?).ok_or(NO_PROOF)? {
        if !resolved && is_of_resolved(sources) {
            return Err(OF_THE_HOST);
        }
        return Ok(File {
            path: resolv.clone(),
            record: "resolv".into(),
        });
    }
    // Another network namespace than the one of PID 1.
    let root = sources.proc.join("1/root");
    let theirs = |path: &Path| of_init(&root, path).and_then(|p| id(&p));
    let mine = |path: PathBuf, (dev, ino): (u64, u64)| File {
        path,
        record: format!("resolv-{dev}-{ino}"),
    };
    let parent = |path: &Path| path.parent().unwrap_or(Path::new("/")).to_path_buf();
    let dir = parent(resolv);
    let their_dir = theirs(&dir).ok_or(NO_PROOF)?;
    // A file of the host that is bound into an own directory stays the one of
    // the host: no rename goes over a mount, so a change would write into it.
    // A link is replaced, and not the file behind it.
    let is_link = std::fs::symlink_metadata(resolv).is_ok_and(|m| m.is_symlink());
    if !is_link && id(resolv).is_some_and(|mine| theirs(resolv) == Some(mine)) {
        return Err(OF_THE_HOST);
    }
    // A new file goes over the old one by its directory, so an own directory
    // is sufficient.
    if let Some(id) = id(&dir).filter(|id| *id != their_dir) {
        return Ok(mine(resolv.clone(), id));
    }
    // `ip netns exec` puts a file over the one of the host, at the end of its
    // links. A link in the directory of the host stays.
    let target = std::fs::canonicalize(resolv).map_err(|_| OF_THE_HOST)?;
    let of_target = id(&target).ok_or(OF_THE_HOST)?;
    if theirs(resolv).is_none_or(|theirs| theirs == of_target) {
        return Err(OF_THE_HOST);
    }
    // In a directory of its own (another /run), the file gets a new inode with
    // each change.
    let dir = parent(&target);
    let own_dir = id(&dir).filter(|id| theirs(&dir) != Some(*id));
    Ok(mine(target, own_dir.unwrap_or(of_target)))
}

#[cfg(test)]
mod tests;
