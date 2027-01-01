//! The options of a program that owns a command in the foreground: a ready file,
//! and an end with the program.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{anyhow, Result};
use clap::Args;
use serde_json::Value;
use tokio::sync::watch;

use podnet::exit::{fault, Fault};
use podnet::router::life::ready::{Identity, ReadyFile};

#[derive(Args, Clone, Debug, Default)]
pub(crate) struct OwnerArgs {
    /// Write the ready document to this file when the command is ready, in one
    /// step (a new private file, then a rename). It is written again when the
    /// document changes, also at each renewal of the pair, and it goes at the
    /// end. It has the identity of the process too. A regular file of this user at the
    /// path is replaced; each other thing there is an error (78).
    #[arg(long, value_name = "PATH")]
    pub(crate) ready_file: Option<PathBuf>,
    /// Stop as at SIGTERM when the parent process ends, however it ends. Give
    /// the process id of the parent (--exit-with-parent=PID) to end at once
    /// also when it ended before podnet looked.
    #[arg(long, value_name = "PID", num_args = 0..=1, require_equals = true, default_missing_value = "0", conflicts_with = "detach")]
    pub(crate) exit_with_parent: Option<u32>,
    /// Stop as at SIGTERM when the open file descriptor FD gives its end: the
    /// program holds the other end of a pipe, and the kernel closes it with the
    /// program. The bytes of FD are read and dropped.
    #[arg(long, value_name = "FD", conflicts_with = "detach", value_parser = clap::value_parser!(i32).range(0..))]
    pub(crate) exit_on_eof: Option<i32>,
}

impl OwnerArgs {
    /// Whether one of the options is there.
    pub(crate) fn any(&self) -> bool {
        self.ready_file.is_some() || self.exit_with_parent.is_some() || self.exit_on_eof.is_some()
    }

    /// Start what the options ask. Keep the value until the command ends: the ready
    /// file goes with it.
    pub(crate) fn start(&self) -> Result<Owner> {
        if let Some(parent) = self.exit_with_parent {
            with_parent(parent)?;
        }
        if let Some(fd) = self.exit_on_eof {
            on_eof(fd)?;
        }
        let file = match &self.ready_file {
            None => None,
            Some(path) => {
                let file = ReadyFile::new(path);
                file.check().map_err(|e| ready_error(path, &e))?;
                Some(file)
            }
        };
        Ok(Owner(Arc::new(Shared {
            file,
            started: podnet::trust::unix_secs(std::time::SystemTime::now()),
            failed: watch::Sender::new(None),
            first: Mutex::new(true),
        })))
    }
}

fn ready_error(path: &Path, e: &podnet::router::life::fail::StartFailure) -> anyhow::Error {
    let class = match e.code {
        podnet::exit::CONFIG => Fault::Config,
        _ => Fault::Unavailable,
    };
    fault(
        class,
        anyhow!("--ready-file {}: {}", path.display(), e.detail),
    )
}

struct Shared {
    file: Option<ReadyFile>,
    started: i64,
    /// The first write failed: a program would wait for the file for ever.
    failed: watch::Sender<Option<(i32, String)>>,
    first: Mutex<bool>,
}

/// The ready file of a command that runs.
#[derive(Clone)]
pub(crate) struct Owner(Arc<Shared>);

impl Owner {
    /// Write `doc` to the ready file.
    pub(crate) fn show(&self, doc: &Value) {
        let Some(file) = &self.0.file else { return };
        let mut first = self.0.first.lock().unwrap_or_else(PoisonError::into_inner);
        let mut id = Identity {
            pid: std::process::id(),
            started: self.0.started,
            ..Identity::default()
        };
        id.boot_id = podnet::router::life::ready::boot_id();
        id.start_ticks = podnet::router::life::ready::start_ticks(id.pid);
        let make = |seq: u64| {
            let mut doc = podnet::status::stamped(doc.clone());
            doc["state"] = "ready".into();
            doc["seq"] = seq.into();
            doc["pid"] = id.pid.into();
            doc["boot_id"] = id.boot_id.clone().into();
            doc["start_ticks"] = id.start_ticks.into();
            doc["started"] = id.started.into();
            doc
        };
        let written = file.write(make, || true);
        let was_first = std::mem::replace(&mut *first, false);
        let Err(e) = written else { return };
        if was_first {
            let why = ready_error(&file.path, &e);
            let failed = (podnet::exit::code_of(&why), format!("{why:#}"));
            self.0.failed.send_replace(Some(failed));
        } else {
            tracing::warn!("--ready-file {}: {}", file.path.display(), e.detail);
        }
    }

    /// Run `command`. It ends with an error when the first write of the ready file
    /// failed. The file goes at the end.
    pub(crate) async fn run<T>(
        &self,
        command: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut failed = self.0.failed.subscribe();
        let ended = tokio::select! {
            ended = command => ended,
            Ok(why) = failed.wait_for(Option::is_some) => {
                let (code, text) = why.clone().unwrap_or_default();
                let class = match code {
                    podnet::exit::CONFIG => Fault::Config,
                    _ => Fault::Unavailable,
                };
                Err(fault(class, anyhow!(text)))
            }
        };
        if let Some(file) = &self.0.file {
            file.remove_if_ours();
        }
        ended
    }
}

/// End this process as at SIGTERM.
fn stop() {
    // SAFETY: a signal to this process itself.
    unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
}

/// Stop when the parent ends. The kernel says it over a pidfd: a parent that ends
/// only the thread that started podnet does not count. A kernel with no pidfd sends
/// SIGTERM at the end of that thread.
fn with_parent(expected: u32) -> Result<()> {
    // SAFETY: getppid() has no arguments and cannot fail.
    let parent = unsafe { libc::getppid() };
    let gone = || {
        fault(
            Fault::Unavailable,
            anyhow!("--exit-with-parent: the parent process ended before the start"),
        )
    };
    if expected != 0 && i64::from(parent) != i64::from(expected) {
        return Err(gone());
    }
    // SAFETY: the system call opens a descriptor for a process id.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, parent, 0u32) } as i32;
    if fd >= 0 {
        watch(fd, false)?;
    } else {
        // SAFETY: prctl() with a signal number.
        unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) };
    }
    // The parent can end between the two calls: then this process has another one.
    // SAFETY: as above.
    if unsafe { libc::getppid() } != parent {
        return Err(gone());
    }
    Ok(())
}

/// Stop when `fd` gives its end.
fn on_eof(fd: i32) -> Result<()> {
    // SAFETY: fcntl() on a number reads the flags of a descriptor, if it is open.
    if unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
        return Err(fault(
            Fault::Usage,
            anyhow!("--exit-on-eof {fd}: the descriptor is not open"),
        ));
    }
    // SAFETY: as above; no child of podnet gets the descriptor.
    unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    watch(fd, true)
}

/// A thread that waits for `fd` and then stops the process: at its end for a
/// descriptor with bytes (`reads`), else when it is ready.
fn watch(fd: i32, reads: bool) -> Result<()> {
    let wait = move || {
        let mut one = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut bytes = [0u8; 4096];
        loop {
            // SAFETY: one valid pollfd, with no time limit.
            let ready = unsafe { libc::poll(&mut one, 1, -1) };
            let interrupted =
                || std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted;
            if ready < 0 && interrupted() {
                continue;
            }
            if ready > 0 && reads && one.revents & libc::POLLNVAL == 0 {
                // SAFETY: a read into a live buffer of its length.
                let got = unsafe { libc::read(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
                let again = || {
                    let kind = std::io::Error::last_os_error().kind();
                    matches!(
                        kind,
                        std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                    )
                };
                if got > 0 || (got < 0 && again()) {
                    continue;
                }
            }
            return stop();
        }
    };
    let thread = std::thread::Builder::new().name("owner".into());
    match thread.spawn(wait) {
        Ok(_) => Ok(()),
        Err(e) => Err(fault(
            Fault::OsError,
            anyhow!("no thread for the owner: {e}"),
        )),
    }
}
