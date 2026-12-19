//! The Tor child process of the bridge: start it in its own process group,
//! wait for `Bootstrapped 100%`, take stop signals during the start, and
//! stop it with SIGTERM.

use std::collections::VecDeque;
use std::io::{BufRead as _, Read};
use std::os::unix::fs::{
    DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};

use crate::exit::Fault;

use super::bundle;

/// The number of the stop signal that arrived during a start, else 0.
static STOP_SIGNAL: AtomicI32 = AtomicI32::new(0);
static ATEXIT: Once = Once::new();

pub(super) fn stopped() -> bool {
    STOP_SIGNAL.load(Ordering::SeqCst) != 0
}

pub(super) fn stop_signal() -> Option<libc::c_int> {
    let signal = STOP_SIGNAL.load(Ordering::SeqCst);
    (signal != 0).then_some(signal)
}

extern "C" fn note_stop_signal(signal: libc::c_int) {
    STOP_SIGNAL.store(signal, Ordering::SeqCst);
}

/// The stop signals that the start takes to stop its Tor child and remove
/// its runtime directory. The actions of the process are restored at the
/// end, before the command installs its own.
pub(super) struct StopSignals {
    old: Vec<(libc::c_int, libc::sigaction)>,
}

impl StopSignals {
    pub(super) fn install() -> Self {
        let mut old = Vec::new();
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: sigaction with valid signal numbers and zeroed or
            // initialized structures.
            unsafe {
                let mut current: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, std::ptr::null(), &mut current) != 0
                    || current.sa_sigaction == libc::SIG_IGN
                {
                    continue;
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = note_stop_signal as *const () as usize;
                action.sa_flags = 0;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(signal, &action, &mut current) == 0 {
                    old.push((signal, current));
                }
            }
        }
        StopSignals { old }
    }
}

impl Drop for StopSignals {
    fn drop(&mut self) {
        for (signal, old) in &self.old {
            // SAFETY: restoring the action that sigaction gave.
            unsafe {
                libc::sigaction(*signal, old, std::ptr::null_mut());
            }
        }
    }
}

/// Wait until a stop signal arrives, for `select!`.
pub(super) async fn until_stopped() {
    while !stopped() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

extern "C" fn at_exit() {
    super::shutdown();
}

pub(super) fn install_atexit() {
    ATEXIT.call_once(|| {
        // SAFETY: at_exit only takes the Tor child and removes its runtime
        // directory; the handler runs once at a normal exit.
        unsafe {
            libc::atexit(at_exit);
        }
    });
}

/// The started Tor child. Dropping it stops the child and removes the
/// runtime directory.
pub(super) struct Running {
    child: Child,
    run_dir: PathBuf,
    pub(super) socket: PathBuf,
    pub(super) transport: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        // SIGTERM lets Tor write its state and clean the data directory. If
        // it does not end in 800 ms, SIGKILL.
        stop_child(&mut self.child, Duration::from_millis(800));
        let _ = std::fs::remove_dir_all(&self.run_dir);
    }
}

/// Stop `child` and its process group (the pluggable transport children)
/// with SIGTERM, then SIGKILL after `grace`.
fn stop_child(child: &mut Child, grace: Duration) {
    let group = i32::try_from(child.id()).ok().map(|pid| -pid);
    if let Some(group) = group {
        // SAFETY: kill with a valid signal number and process group has no
        // memory precondition.
        unsafe {
            libc::kill(group, libc::SIGTERM);
        }
    }
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                if let Some(group) = group {
                    // SAFETY: as above.
                    unsafe {
                        libc::kill(group, libc::SIGKILL);
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
        }
    }
}

/// A bootstrap error with the cause of each attempt.
pub(super) fn bootstrap_failed(errors: Vec<String>) -> anyhow::Error {
    let text = if errors.is_empty() {
        "no bridge line".to_string()
    } else {
        errors.join("; ")
    };
    crate::exit::fault(
        Fault::Unavailable,
        anyhow!("--tor: the Tor bridge did not bootstrap: {text}"),
    )
}

/// Start Tor with `lines`, else with a private data directory when the
/// persistent one is locked by another Tor.
#[allow(clippy::too_many_arguments)]
pub(super) fn attempt(
    tools: &bundle::Tools,
    lines: &[String],
    proxy_lines: &[String],
    ca_bundle: Option<&Path>,
    run_dir: &Path,
    persistent: Option<&Path>,
    runtime_data: &Path,
    timeout: Duration,
) -> std::result::Result<Running, String> {
    if stopped() {
        return Err("stopped by a signal".into());
    }
    if let Some(data) = persistent {
        match launch(tools, lines, proxy_lines, ca_bundle, run_dir, data, timeout) {
            Ok(running) => return Ok(running),
            Err(LaunchError::Locked(_)) => {
                let _ = std::fs::remove_dir_all(runtime_data);
            }
            Err(LaunchError::Failed(why)) => return Err(why),
        }
    }
    launch(
        tools,
        lines,
        proxy_lines,
        ca_bundle,
        run_dir,
        runtime_data,
        timeout,
    )
    .map_err(|err| match err {
        LaunchError::Locked(why) | LaunchError::Failed(why) => why,
    })
}

enum LaunchError {
    /// Another Tor holds the data directory.
    Locked(String),
    Failed(String),
}

enum Event {
    Ready,
    Locked,
    Closed,
}

/// One Tor process with one torrc, waiting for `Bootstrapped 100%`.
fn launch(
    tools: &bundle::Tools,
    lines: &[String],
    proxy_lines: &[String],
    ca_bundle: Option<&Path>,
    run_dir: &Path,
    data_dir: &Path,
    timeout: Duration,
) -> std::result::Result<Running, LaunchError> {
    let id = super::ATTEMPT.fetch_add(1, Ordering::Relaxed);
    let socket = run_dir.join(format!("sock-{id}"));
    let torrc = run_dir.join(format!("torrc-{id}"));
    let _ = std::fs::remove_file(&socket);
    prepare_private(data_dir).map_err(|err| LaunchError::Failed(format!("{err:#}")))?;
    // Tor splits the exec path of a pluggable transport on whitespace. A
    // link in the private runtime directory gives lyrebird a path with none,
    // also when the Tor directory of the host holds a space.
    let mut tools = tools.clone();
    if tools
        .lyrebird
        .to_string_lossy()
        .chars()
        .any(char::is_whitespace)
    {
        let link = run_dir.join(format!("lyrebird-{id}"));
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&tools.lyrebird, &link)
            .map_err(|err| LaunchError::Failed(format!("linking {}: {err}", link.display())))?;
        tools.lyrebird = link;
    }
    let text = super::torrc_text(&tools, lines, proxy_lines, &socket, data_dir)
        .map_err(|err| LaunchError::Failed(format!("{err:#}")))?;
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&torrc)
            .map_err(|err| LaunchError::Failed(format!("writing {}: {err}", torrc.display())))?;
        use std::io::Write as _;
        file.write_all(text.as_bytes())
            .map_err(|err| LaunchError::Failed(format!("writing {}: {err}", torrc.display())))?;
    }
    let mut command = Command::new(&tools.tor);
    command
        .arg("-f")
        .arg(&torrc)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A process group of its own keeps terminal and process-group
        // signals from reaching Tor; the parent-death signal ends Tor when
        // this process dies even by SIGKILL.
        .process_group(0);
    // SAFETY: pre_exec runs between fork and exec; prctl(PR_SET_PDEATHSIG)
    // is async-signal-safe and only sets the signal of this child.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let lib_dir = tools.lib_dir.display().to_string();
    let library_path = match std::env::var_os("LD_LIBRARY_PATH") {
        Some(old) if !old.is_empty() => format!("{lib_dir}:{}", old.to_string_lossy()),
        _ => lib_dir,
    };
    command.env("LD_LIBRARY_PATH", library_path);
    if let Some(ca) = ca_bundle {
        command.env("SSL_CERT_FILE", ca);
        command.env_remove("SSL_CERT_DIR");
    }
    for variable in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        command.env_remove(variable);
    }
    let mut child = command
        .spawn()
        .map_err(|err| LaunchError::Failed(format!("starting {}: {err}", tools.tor.display())))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel::<Event>();
    let tail = Arc::new(Mutex::new(VecDeque::<String>::new()));
    let mut readers = Vec::new();
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        stdout.map(|p| Box::new(p) as Box<dyn Read + Send>),
        stderr.map(|p| Box::new(p) as Box<dyn Read + Send>),
    ];
    for pipe in pipes.into_iter().flatten() {
        let tx = tx.clone();
        let tail = Arc::clone(&tail);
        readers.push(std::thread::spawn(move || read_lines(pipe, &tx, &tail)));
    }
    drop(tx);
    let deadline = Instant::now() + timeout;
    let mut ready = false;
    let mut lock_hint = false;
    let mut closed = 0u32;
    loop {
        if stopped() {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match rx.recv_timeout((deadline - now).min(Duration::from_millis(100))) {
            Ok(Event::Ready) => {
                ready = true;
                break;
            }
            Ok(Event::Locked) => {
                lock_hint = true;
                break;
            }
            Ok(Event::Closed) => {
                closed += 1;
                if closed >= 2 {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if !ready {
        stop_child(&mut child, Duration::from_millis(800));
        for reader in readers {
            let _ = reader.join();
        }
        let _ = std::fs::remove_file(&torrc);
        let _ = std::fs::remove_file(&socket);
        let text = tail
            .lock()
            .map(|lines| lines.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default();
        if stopped() {
            return Err(LaunchError::Failed("stopped by a signal".into()));
        }
        let lowered = text.to_ascii_lowercase();
        let locked = lock_hint || locked_log(&lowered);
        let shown = if text.is_empty() {
            format!("no answer in {} s", timeout.as_secs())
        } else {
            format!(
                "no bootstrap in {} s: {}",
                timeout.as_secs(),
                text.lines().rev().take(3).collect::<Vec<_>>().join(" | ")
            )
        };
        return Err(if locked {
            LaunchError::Locked(shown)
        } else {
            LaunchError::Failed(shown)
        });
    }
    // Tor read its torrc at the start. Remove it now so the runtime
    // directory holds no proxy credential after a hard exit.
    let _ = std::fs::remove_file(&torrc);
    // The reader threads continue to drain the log until Tor ends.
    drop(readers);
    let transport = lines
        .first()
        .and_then(|line| line.split_whitespace().next())
        .unwrap_or("bridge")
        .to_string();
    Ok(Running {
        child,
        run_dir: run_dir.to_path_buf(),
        socket,
        transport,
    })
}

/// The specific log lines of Tor that say another process holds the data
/// directory. Tor waits 5 s, then logs `No, it's still there` and exits.
pub(super) fn locked_log(lowered: &str) -> bool {
    lowered.contains("another tor process is running with the same data directory")
        || lowered.contains("no, it's still there")
}

fn read_lines<R: Read>(pipe: R, tx: &mpsc::Sender<Event>, tail: &Mutex<VecDeque<String>>) {
    let mut reader = std::io::BufReader::new(pipe);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = crate::report::mask(line.trim_end());
                let lowered = text.to_ascii_lowercase();
                if lowered.contains("bootstrapped 100%") {
                    let _ = tx.send(Event::Ready);
                }
                if locked_log(&lowered) {
                    let _ = tx.send(Event::Locked);
                }
                tracing::debug!(target: "podnet::tor", "{text}");
                if let Ok(mut tail) = tail.lock() {
                    if tail.len() >= 12 {
                        tail.pop_front();
                    }
                    tail.push_back(text);
                }
            }
        }
    }
    let _ = tx.send(Event::Closed);
}

/// Make a private directory for the Tor data directory: a real directory
/// of this user, never a symbolic link or a file.
fn prepare_private(dir: &Path) -> Result<()> {
    if let Some(parent) = dir.parent() {
        if let Ok(meta) = std::fs::symlink_metadata(parent) {
            // SAFETY: geteuid has no precondition.
            let euid = unsafe { libc::geteuid() };
            if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != euid {
                return Err(crate::exit::fault(
                    Fault::Config,
                    anyhow!(
                        "the parent {} of the Tor data directory is not a directory of uid {euid}",
                        parent.display()
                    ),
                ));
            }
        }
    }
    match std::fs::symlink_metadata(dir) {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            match std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
            {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => {
                    return Err(crate::exit::fault(
                        Fault::OsError,
                        anyhow!("creating {}: {err}", dir.display()),
                    ));
                }
            }
        }
        Err(err) => {
            return Err(crate::exit::fault(
                Fault::OsError,
                anyhow!("reading {}: {err}", dir.display()),
            ));
        }
    }
    let meta = std::fs::symlink_metadata(dir).map_err(|err| {
        crate::exit::fault(Fault::OsError, anyhow!("reading {}: {err}", dir.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!("{} is not a directory", dir.display()),
        ));
    }
    // SAFETY: geteuid has no precondition.
    let euid = unsafe { libc::geteuid() };
    if meta.uid() != euid {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!(
                "{} belongs to uid {}, not {}",
                dir.display(),
                meta.uid(),
                euid
            ),
        ));
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|err| {
        crate::exit::fault(
            Fault::OsError,
            anyhow!("changing the mode of {}: {err}", dir.display()),
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_directory_is_0700() {
        let base = std::env::temp_dir().join(format!(
            "podnet-tor-private-{}",
            crate::state::temp::nonce()
        ));
        let dir = base.join("data");
        prepare_private(&dir).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let file = base.join("file");
        std::fs::write(&file, b"x").unwrap();
        assert!(prepare_private(&file).is_err());
        let link = base.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        let err = prepare_private(&link).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_lock_lines_of_tor() {
        assert!(locked_log(
            "[warn] it looks like another tor process is running with the same data directory"
        ));
        assert!(locked_log("[err] no, it's still there. exiting."));
        assert!(!locked_log("[notice] bootstrapped 100%"));
    }
}
