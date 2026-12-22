//! Where the ready file can be (P1). The start and `--check-bind` use the
//! same rules; the check changes nothing on disk.
//!
//! The ready file is never:
//!
//! * the config file;
//! * a file in the run directory of the instances (`podnet ps`);
//! * a file in a state directory of the router;
//! * the path of a unix wire, of the control socket or of a unix door.
//!
//! Each of these is a fault of the command (78). The state directory is
//! `state_dir` of the file, else the state directory of podnet when a
//! network keeps a state there (WARP, also as a layer of a chain) or a door
//! keeps its usage there (a quota).

use std::path::{Path, PathBuf};

use podnet_netns::listen::ProxyListen;

use super::fail::{reason, Stage, StartFailure};
use crate::router::guest::WireSpec;
use crate::router::Config;

/// The state directories that the router can change. A state directory
/// that podnet cannot find is not in the list: the network that needs it
/// fails at its own start.
pub fn state_dirs(config: &Config) -> Vec<PathBuf> {
    if let Some(dir) = &config.state_dir {
        return vec![dir.clone()];
    }
    let state = config
        .networks
        .values()
        .any(|s| crate::networks::stateful(s));
    let usage = config
        .doors
        .iter()
        .any(|d| d.limits("door").is_ok_and(|l| !l.is_none()));
    if !(state || usage) {
        return Vec::new();
    }
    podnet_core::state::state_dir()
        .ok()
        .flatten()
        .into_iter()
        .collect()
}

/// The unix socket paths of the file: each wire, the control socket and
/// each door, with the stage of each.
pub fn sockets(config: &Config) -> Vec<(Stage, PathBuf)> {
    let mut out = Vec::new();
    for g in &config.guests {
        if let Ok(WireSpec::Unix(p) | WireSpec::UnixEth(p)) = g.wire.parse::<WireSpec>() {
            out.push((Stage::Wire, p));
        }
    }
    if let Some(Ok(ProxyListen::Unix(p))) = config.control.as_deref().map(ProxyListen::parse) {
        out.push((Stage::Control, p));
    }
    for d in &config.doors {
        if let Ok(ProxyListen::Unix(p)) = ProxyListen::parse(&d.listen) {
            out.push((Stage::Door, p));
        }
    }
    out
}

/// The path with its parent made canonical: the file itself can be
/// absent. `None` for a path with no file name.
fn canonical_entry(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Some(std::fs::canonicalize(parent).ok()?.join(name))
}

/// Check the place of the ready file `ready` against the rules of the
/// module. `config_file` is the config file of the command, if any.
pub fn check_ready_path(
    config: &Config,
    config_file: Option<&Path>,
    ready: &Path,
) -> Result<(), StartFailure> {
    let resource = format!("file:{}", ready.display());
    let host_fault = |dir: &Path, e: &std::io::Error| {
        StartFailure::new(
            Stage::Ready,
            &resource,
            reason::UNWRITABLE,
            crate::exit::UNAVAILABLE,
            &format!("{}: {e} ({:?})", dir.display(), e.kind()),
            &[],
        )
    };
    let invalid = |text: &str| {
        StartFailure::new(
            Stage::Ready,
            &resource,
            reason::INVALID,
            crate::exit::CONFIG,
            text,
            &[],
        )
    };
    let Some(name) = ready.file_name() else {
        return Err(invalid("the path has no file name"));
    };
    let parent = match ready.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let path = match std::fs::canonicalize(parent) {
        Ok(dir) => dir.join(name),
        // No directory there: a fault of the command (78).
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Err(invalid("the directory of the path is not a directory"));
        }
        // A permission or an I/O fault of the host: 69, with its kind.
        Err(e) => return Err(host_fault(parent, &e)),
    };
    let dir = path.parent().unwrap_or(Path::new("/"));
    match std::fs::metadata(dir) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(invalid("the directory of the path is not a directory")),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Err(invalid("the directory of the path is not a directory"));
        }
        // A permission or an I/O fault of the host: 69, with its kind.
        Err(e) => return Err(host_fault(dir, &e)),
    }
    // The config file, also through a link.
    let file =
        config_file.and_then(|f| std::fs::canonicalize(f).ok().or_else(|| canonical_entry(f)));
    if file.is_some_and(|f| f == path || std::fs::canonicalize(&path).is_ok_and(|p| p == f)) {
        return Err(invalid("the path is the config file"));
    }
    let run_dir =
        podnet_core::instances::existing_run_dir().and_then(|d| std::fs::canonicalize(d).ok());
    if run_dir.is_some_and(|d| path.starts_with(d)) {
        return Err(invalid("the path is in the run directory of the instances"));
    }
    for dir in state_dirs(config) {
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        if path.starts_with(&dir) {
            return Err(invalid("the path is in a state directory"));
        }
    }
    for (stage, socket) in sockets(config) {
        if canonical_entry(&socket).is_some_and(|s| s == path) {
            return Err(invalid(&format!(
                "the path is also the path of the {} socket",
                stage.word()
            )));
        }
    }
    Ok(())
}
