//! `--detach` (issue 70): a command that goes into the background by
//! itself, so that an agent starts it one time and does other work.
//!
//! The parent runs this binary again (`/proc/self/exe`) with
//! [`CHILD_FLAG`] first. No fork happens after the async runtime starts.
//! The child:
//!
//! 1. closes each inherited file descriptor from 3, resets the signal mask
//!    and takes the lock of its instance ([`crate::instances`]);
//! 2. runs the command with the stdin, the stderr and the terminal of the
//!    caller (a prompt and Ctrl-C work until it is ready);
//! 3. at ready ([`ready`]): stdin to `/dev/null`, stderr to the log,
//!    `setsid()`, SIGHUP ignored; one ready line to the parent on the pipe
//!    that is its stdout; then stdout to the log.
//!
//! The parent prints the lines of the child until the ready line, then the
//! ready document (one JSON line), and exits 0. A child that ends first
//! gives the parent its exit code. After `--ready-timeout`, the parent
//! stops the child and exits 75.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Context as _, Result};

use crate::instances::{self, Held, Record};

pub(crate) mod spawn;

/// The first argument of a detached child. Only podnet writes it.
pub const CHILD_FLAG: &str = "--detach-child";
/// The first argument of the supervisor of a detached child (issue 73).
pub const SUPERVISE_FLAG: &str = "--detach-supervise";
/// Set for the child of a supervisor.
pub const SUPERVISED_VARIABLE: &str = "PODNET_DETACH_SUPERVISED";
/// The name of the instance, for the child.
pub const NAME_VARIABLE: &str = "PODNET_DETACH_NAME";
/// The hash of the arguments, for the child.
pub const HASH_VARIABLE: &str = "PODNET_DETACH_HASH";
/// The command (`tunnel`, `warp proxy`), for the child.
pub const COMMAND_VARIABLE: &str = "PODNET_DETACH_COMMAND";
/// The `--ready-timeout` in seconds, for the first child (issue 182): its
/// provision does not wait past it.
pub const READY_TIMEOUT_VARIABLE: &str = "PODNET_DETACH_READY_TIMEOUT";

/// The time that a provision may wait: `budget`, and in the first child of
/// `--detach` at most its `--ready-timeout`.
pub fn provision_budget(budget: Duration) -> Duration {
    std::env::var(READY_TIMEOUT_VARIABLE)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(budget, |secs| budget.min(Duration::from_secs(secs.max(1))))
}

/// The start of the ready line on the pipe.
const READY: &str = "podnet-detached-ready ";
/// The log is cut at this size; the part before goes to `.log.1`.
pub const LOG_CAP: u64 = 1 << 20;
/// Exit code: no ready in time, or the pipe to the parent closed.
pub const TEMPFAIL: i32 = crate::exit::TEMPFAIL;

static CHILD: AtomicBool = AtomicBool::new(false);
static SENT: AtomicBool = AtomicBool::new(false);
/// Set by [`register`]: a foreground process with `--name` (issue 209).
static REGISTERED: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<ChildState>> = Mutex::new(None);

struct ChildState {
    dir: PathBuf,
    record: Record,
    _lock: Held,
}

/// The options of `--detach`.
#[derive(Clone, Debug)]
pub struct Options {
    pub name: Option<String>,
    pub ready_timeout: Duration,
    pub replace: bool,
    /// Run a supervisor that starts the instance again after it ends.
    pub restart: bool,
}

/// At the start of `main`, before any thread: with [`CHILD_FLAG`] after
/// the binary, remove it, close each inherited descriptor from 3, and reset
/// the signals. Gives the arguments with no flag.
pub fn prepare(mut args: Vec<OsString>) -> Vec<OsString> {
    if args.get(1).is_some_and(|a| a == SUPERVISE_FLAG) {
        args.remove(1);
        unix::prepare();
        std::process::exit(supervise::run(&args));
    }
    if args.get(1).is_some_and(|a| a == CHILD_FLAG) {
        args.remove(1);
        CHILD.store(true, Ordering::SeqCst);
        unix::prepare();
    }
    args
}

/// Set when a command is ready, or when it first waits for a stop signal:
/// from then on SIGINT, SIGTERM and SIGHUP start its clean shutdown. Before
/// it, each has its default action.
static STOP_ARMED: AtomicBool = AtomicBool::new(false);

/// From now on, a stop signal starts the clean shutdown.
pub fn arm_stop() {
    STOP_ARMED.store(true, Ordering::SeqCst);
}

/// Whether a stop signal starts the clean shutdown ([`arm_stop`]).
pub fn stop_armed() -> bool {
    STOP_ARMED.load(Ordering::SeqCst)
}

/// Whether this process is a detached child (before or after its ready).
pub fn is_child() -> bool {
    CHILD.load(Ordering::SeqCst)
}

/// Change the record of this child (a no-op for another process). The
/// record on disk goes first: the supervisor writes it too.
pub fn update_record(change: impl FnOnce(&mut Record)) {
    if !is_child() && !REGISTERED.load(Ordering::SeqCst) {
        return;
    }
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = guard.as_ref() else {
        return;
    };
    let mut record =
        instances::read(&state.dir, &state.record.name).unwrap_or_else(|| state.record.clone());
    change(&mut record);
    let _ = instances::write(&state.dir, &record);
}

/// The name of the instance that this process is (a detached child, or a
/// process that `--name` registered), and the run directory of its record.
pub fn instance() -> Option<(PathBuf, String)> {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.as_ref()?;
    Some((state.dir.clone(), state.record.name.clone()))
}

/// The end of a detached child is planned (issue 195: `--stop-after`,
/// `--idle-secs`, `--run-for`): the record says `done`, and the supervisor
/// does not start it again. A no-op for another process.
pub fn planned_end() {
    update_record(|r| r.state = "done".into());
}

/// The child asks to wait `secs` before its next start (issues 182 and
/// 210: the Retry-After of a refused provision). A no-op for another
/// process.
pub fn retry_after(secs: u64) {
    update_record(|r| r.retry_after_s = Some(secs));
}

/// In a detached child, after the command line parses: take the lock of the
/// instance and write its record (state `starting`). When another process
/// holds the lock, the error says so.
pub fn child_begin() -> Result<()> {
    let name = std::env::var(NAME_VARIABLE).context("a detached child with no instance name")?;
    let hash = std::env::var(HASH_VARIABLE).unwrap_or_default();
    let command = std::env::var(COMMAND_VARIABLE).unwrap_or_default();
    instances::check_name(&name)?;
    let dir = instances::run_dir()?;
    let paths = instances::paths(&dir, &name)?;
    let supervised = std::env::var_os(SUPERVISED_VARIABLE).is_some();
    let lock_path = if supervised {
        &paths.child_lock
    } else {
        &paths.lock
    };
    let lock = instances::try_lock(lock_path)?
        .with_context(|| format!("the instance {name} runs already"))?;
    if supervised {
        // The supervisor wrote the record: keep its pid, its start and the
        // count of restarts.
        if let Some(mut record) = instances::read(&dir, &name) {
            record.pid = std::process::id();
            record.state = "starting".into();
            instances::write(&dir, &record)?;
            begin_log(&paths.log, &name);
            *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ChildState {
                dir,
                record,
                _lock: lock,
            });
            return Ok(());
        }
    }
    let record = Record {
        name: name.clone(),
        pid: std::process::id(),
        supervisor: None,
        started: instances::now(),
        command,
        args: std::env::args()
            .skip(1)
            .filter(|a| a != CHILD_FLAG)
            .collect(),
        hash,
        cwd: std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default(),
        state: "starting".into(),
        ready: None,
        log: paths.log.display().to_string(),
        restarts: 0,
        retry_after_s: None,
    };
    instances::write(&dir, &record)?;
    begin_log(&paths.log, &name);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ChildState {
        dir,
        record,
        _lock: lock,
    });
    Ok(())
}

/// Register this foreground process as the instance `name` (issue 209:
/// `--name` with no `--detach`). It is not forked and has no supervisor;
/// `podnet ps`, `logs`, `wait` and `stop` see it. Its stderr stays the one of
/// the caller; the log file gets a copy of the log lines.
pub fn register(name: &str, command: &str) -> Result<()> {
    use crate::exit::{fault, Fault};
    instances::check_name(name).map_err(|e| fault(Fault::Usage, e))?;
    let dir = instances::run_dir().map_err(|e| fault(Fault::Config, e))?;
    let paths = instances::paths(&dir, name).map_err(|e| fault(Fault::Usage, e))?;
    // T-712: a name that a live instance holds is 69, as for `--detach`. A
    // retry fails the same while the instance runs: it is not 75.
    let lock = instances::try_lock(&paths.lock)?.ok_or_else(|| {
        fault(
            Fault::Unavailable,
            anyhow::anyhow!(
                "the instance {name} runs already; run `podnet stop {name}` first, \
                 or use another --name (--replace needs --detach)"
            ),
        )
    })?;
    // Issue 262: the record had the raw command line (a proxy password
    // was in ps --json).
    let (args, vars) = split_args();
    let secrets = instances::secrets_of(&vars);
    instances::write_secrets(&dir, name, &secrets)?;
    let record = Record {
        name: name.to_string(),
        pid: std::process::id(),
        supervisor: None,
        started: instances::now(),
        command: command.to_string(),
        hash: instances::hash_of(&without_detach_options(&args), &secrets),
        args,
        cwd: std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default(),
        state: "starting".into(),
        ready: None,
        log: paths.log.display().to_string(),
        restarts: 0,
        retry_after_s: None,
    };
    instances::write(&dir, &record)?;
    begin_log(&paths.log, name);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ChildState {
        dir,
        record,
        _lock: lock,
    });
    REGISTERED.store(true, Ordering::SeqCst);
    Ok(())
}

/// The arguments of this process with the secrets moved out (issues 262
/// and 265): `--token` and a `--proxy` with a user part go to the
/// variables. The record, `ps --json` and the command line of a child get
/// the arguments; the secret variables go to the environment of a child
/// and to `NAME.secrets`.
pub fn split_args() -> (Vec<String>, crate::autostart::Vars) {
    let typed: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    crate::autostart::split_secrets(&typed, &|k| std::env::var(k).ok())
}

/// At the end of a registered process: remove its record.
pub fn unregister() {
    if !REGISTERED.swap(false, Ordering::SeqCst) {
        return;
    }
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(state) = guard.as_ref() {
        instances::remove(&state.dir, &state.record.name);
    }
}

/// The start of an instance in its log (issue 103): a separator line with
/// the time and the pid, and from now on each log line goes to the log too
/// (before, the lines before the ready went only to the starter, and the log
/// showed the lines of an earlier run).
fn begin_log(path: &Path, name: &str) {
    use std::io::Write as _;
    let Ok(mut file) = open_private(path) else {
        return;
    };
    let _ = writeln!(
        file,
        "podnet: ---- start {} pid {} name {name} ----",
        pod_core::clock::http_date(crate::trust::unix_secs(std::time::SystemTime::now())),
        std::process::id()
    );
    // Issue 182: a restarted child has the log as its stderr (its
    // supervisor's); a tee to it wrote each line two times. #714: copy.
    if !same_file(&file, 2) && !(is_child() && copy::start(&file)) {
        crate::report::set_log_tee(file);
    }
}

/// Whether `file` and the descriptor `fd` are the same file.
fn same_file(file: &std::fs::File, fd: i32) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let Ok(meta) = file.metadata() else {
        return false;
    };
    // SAFETY: fstat() with a zeroed struct to fill.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 {
        return false;
    }
    st.st_dev as u64 == meta.dev() && st.st_ino as u64 == meta.ino()
}

/// The ready document that a command holds until it can be reached (T-236).
static HELD: Mutex<Option<serde_json::Value>> = Mutex::new(None);

/// Hold `doc` as the ready document of this command. The next call of
/// [`ready`] sends `doc` in place of its own document: the node of a relay
/// pair calls it when the relay has its socket, and a visitor can then
/// reach the service (T-236).
pub fn ready_when_reachable(doc: serde_json::Value) {
    arm_stop();
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(doc);
}

/// The document of a call of [`ready`]: the held document, else `doc`.
fn ready_doc(doc: serde_json::Value) -> serde_json::Value {
    HELD.lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or(doc)
}

/// The command is ready, with `doc` (a JSON object: `url`, or `listen`, and
/// more). In a detached child, the first call leaves the terminal of the
/// caller and sends the ready line; each other call, and a call in a
/// process that is not a detached child, does nothing.
pub fn ready(doc: serde_json::Value) {
    arm_stop();
    let mut doc = instances::envelope(ready_doc(doc));
    foreground::send(&doc);
    if REGISTERED.load(Ordering::SeqCst) && !is_child() {
        // Issue 209: a registered process records its ready document; its
        // terminal and its stdout stay.
        if SENT.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = guard.as_mut() {
            if let Some(object) = doc.as_object_mut() {
                object.insert("name".into(), state.record.name.clone().into());
                object.insert("pid".into(), state.record.pid.into());
                object.insert("command".into(), state.record.command.clone().into());
            }
            state.record.state = "ready".into();
            state.record.ready = Some(doc);
            let _ = instances::write(&state.dir, &state.record);
            let log_path = PathBuf::from(&state.record.log);
            if let Ok(file) = open_private(&log_path) {
                cap(log_path, file);
            }
        }
        return;
    }
    if !is_child() || SENT.swap(true, Ordering::SeqCst) {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = guard.as_mut() else {
        return;
    };
    let log_path = PathBuf::from(&state.record.log);
    let log = open_private(&log_path).ok();
    if let Some(object) = doc.as_object_mut() {
        object.insert("event".into(), "detached".into());
        object.insert("name".into(), state.record.name.clone().into());
        object.insert("pid".into(), state.record.pid.into());
        object.insert("command".into(), state.record.command.clone().into());
        object.insert("log".into(), state.record.log.clone().into());
    }
    state.record.state = "ready".into();
    state.record.ready = Some(doc.clone());
    let _ = instances::write(&state.dir, &state.record);
    let line = format!("{READY}{doc}\n");
    let _ = std::io::stdout().flush();
    crate::report::clear_log_tee(); // from the leave on, stderr is the log
    copy::stop();
    if !unix::leave(log.as_ref(), line.as_bytes()) {
        std::process::exit(TEMPFAIL);
    }
    if let Some(file) = log {
        cap(log_path, file);
    }
}

fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

/// Past [`LOG_CAP`], copy the log to `.log.1` and cut it (checked each
/// minute).
fn cap(path: PathBuf, file: std::fs::File) {
    let _ = std::thread::Builder::new()
        .name("detach-log".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            let Ok(meta) = file.metadata() else { return };
            if meta.len() > LOG_CAP {
                let mut aside = path.clone().into_os_string();
                aside.push(".1");
                let _ = std::fs::copy(&path, &aside);
                if file.set_len(0).is_ok() {
                    let _ = (&file)
                        .write_all(b"podnet: the log passed 1 MiB; its part before is in .log.1\n");
                }
            }
        });
}

/// The ways to run this binary again: `/proc/self/exe` (this image, also
/// after `podnet update` replaced the file), then the path of the system,
/// then `argv[0]` (a host with no `/proc`, T-401).
fn binaries() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if Path::new("/proc/self/exe").exists() {
        out.push(PathBuf::from("/proc/self/exe"));
    }
    if let Ok(path) = std::env::current_exe() {
        if path.exists() && !out.contains(&path) {
            out.push(path);
        }
    }
    out.extend(crate::self_exe::from_argv0().filter(|p| !out.contains(p)));
    out
}

/// Why `--detach` cannot work here, if it cannot.
fn refusal() -> Option<&'static str> {
    (std::process::id() == 1).then_some(
        "podnet is process 1 (a container entry point): a detached child would end with the container; run it in the foreground",
    )
}

/// The default name: the command and 6 characters of the hash.
pub fn default_name(command: &str, hash: &str) -> String {
    let command: String = command
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let mut name = format!("{command}-{}", &hash[..hash.len().min(6)]);
    name.truncate(32);
    name
}

/// The parent part of `--detach` for `command`. Gives the exit code.
pub fn start(command: &str, options: &Options) -> i32 {
    match start_inner(command, options) {
        Ok(code) => code,
        Err(err) => {
            let code = crate::exit::code_of(&err);
            eprintln!("podnet: --detach: {err:#}");
            if code == crate::exit::FAILURE {
                crate::exit::UNAVAILABLE
            } else {
                code
            }
        }
    }
}

fn start_inner(command: &str, options: &Options) -> Result<i32> {
    use crate::exit::{fault, Fault};
    if let Some(why) = refusal() {
        return Err(fault(Fault::Unavailable, anyhow::anyhow!(why)));
    }
    let dir = instances::run_dir().map_err(|e| fault(Fault::Config, e))?;
    let (args, vars) = split_args();
    let secrets = instances::secrets_of(&vars);
    // The hash leaves out the options of --detach itself: a second start
    // with another --ready-timeout is the same instance.
    let hashed = without_detach_options(&args);
    let hash = instances::hash_of(&hashed, &secrets);
    let name = match &options.name {
        Some(name) => name.clone(),
        None => default_name(command, &hash),
    };
    let paths = instances::paths(&dir, &name).map_err(|e| fault(Fault::Usage, e))?;
    // One start at a time for each name.
    let _start = instances::lock(&paths.start)?;
    if instances::is_alive(&dir, &name) {
        let record = instances::read(&dir, &name);
        let same = record.as_ref().is_some_and(|r| r.hash == hash);
        if same {
            let doc = wait_ready_record(&dir, &name, options.ready_timeout)?;
            println!("{doc}");
            return Ok(0);
        }
        if !options.replace {
            return Err(fault(
                Fault::Unavailable,
                anyhow::anyhow!(
                    "the instance {name} runs with other arguments; use --replace, or another --name"
                ),
            ));
        }
        stop(&dir, &name, Duration::from_secs(10))?;
    } else {
        instances::remove(&dir, &name);
    }
    // Issue 265: autostart add --from NAME copies the secrets from here.
    instances::write_secrets(&dir, &name, &secrets).map_err(|e| fault(Fault::Config, e))?;
    let mut tried = Vec::new();
    for program in binaries() {
        let mut cmd =
            spawn::child_command(&program, &args, &vars, (&name, &hash), command, options);
        match cmd.spawn() {
            Ok(child) => return Ok(wait_ready_child(child, &dir, &name, options.ready_timeout)),
            Err(err) => tried.push(format!("{}: {err}", program.display())),
        }
    }
    bail!("podnet could not run itself again: {}", tried.join("; "))
}

/// The arguments with no `--detach`, `--name`, `--ready-timeout`,
/// `--replace` or `--no-restart` (and their values). The words after `--`
/// (a program and its arguments) stay.
pub fn without_detach_options(args: &[String]) -> Vec<String> {
    strip(args, &["--detach", "--replace", "--no-restart"])
}

/// The arguments for an autostart entry (issue 265): no `--detach`,
/// `--name`, `--ready-timeout` or `--no-restart`. The entry runs in the
/// foreground under its service manager. `--replace` stays: `connect`
/// uses it for its own socket.
pub fn without_start_options(args: &[String]) -> Vec<String> {
    strip(args, &["--detach", "--no-restart"])
}

fn strip(args: &[String], flags: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for (i, arg) in args.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if arg == "--" {
            out.extend(args[i..].iter().cloned());
            break;
        }
        let flag = arg.split('=').next().unwrap_or("");
        match flag {
            f if flags.contains(&f) => {}
            "--name" | "--ready-timeout" => skip = !arg.contains('='),
            _ => out.push(arg.clone()),
        }
    }
    out
}

/// Wait for the ready line of a child that this process started.
fn wait_ready_child(
    mut child: std::process::Child,
    dir: &Path,
    name: &str,
    timeout: Duration,
) -> i32 {
    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(Some(line)).is_err() {
                    return;
                }
            }
            let _ = tx.send(None);
        });
    }
    let deadline = Instant::now() + timeout;
    let mut out = std::io::stdout();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Some(line)) => {
                if let Some(doc) = line.strip_prefix(READY) {
                    let _ = writeln!(out, "{doc}");
                    let _ = out.flush();
                    return 0;
                }
                // Issue 263: stdout has the ready document only; the
                // lines of the child before it go to stderr.
                eprintln!("{line}");
            }
            Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                eprintln!(
                    "podnet: --detach: {name} was not ready in {} s; it is stopped",
                    timeout.as_secs()
                );
                terminate(child.id(), &mut child);
                instances::remove(dir, name);
                // Issue 210: 124, as timeout(1); 75 is a refusal for now.
                return crate::exit::TIMEOUT;
            }
        }
    }
    let code = match child.wait() {
        Ok(status) => code_of(status),
        Err(_) => crate::exit::FAILURE,
    };
    instances::remove(dir, name);
    if code == 0 {
        // A command that ends with no ready (for example --run-for 0).
        eprintln!("podnet: --detach: {name} ended before it was ready");
    }
    code
}

/// SIGTERM, then SIGKILL after 5 s.
fn terminate(pid: u32, child: &mut std::process::Child) {
    // SAFETY: a signal to a child of this process.
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn code_of(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .or_else(|| status.signal().map(|s| 128 + s))
        .unwrap_or(crate::exit::FAILURE)
}

/// Wait until the record of the live instance `name` is ready, and give
/// its ready document.
pub fn wait_ready_record(dir: &Path, name: &str, timeout: Duration) -> Result<serde_json::Value> {
    use crate::exit::{fault, Fault};
    let deadline = Instant::now() + timeout;
    loop {
        let record = instances::read(dir, name);
        let known = record.is_some();
        if let Some(record) = record {
            if let Some(doc) = record.ready.filter(|_| record.state == "ready") {
                return Ok(doc);
            }
        }
        // Issue 182: a name with no record and no lock is not an instance.
        if !known && !instances::is_alive(dir, name) {
            return Err(fault(
                Fault::Unavailable,
                anyhow::anyhow!("no instance {name} (podnet ps)"),
            ));
        }
        if !instances::is_alive(dir, name) {
            return Err(fault(
                Fault::Unavailable,
                anyhow::anyhow!("the instance {name} ended before it was ready; see its log"),
            ));
        }
        // podssh: the time limit of podnet wait exits 124, as the ready
        // timeout of --detach and timeout(1) do (before: 69).
        if Instant::now() >= deadline {
            return Err(fault(
                Fault::Timeout,
                anyhow::anyhow!(
                    "the instance {name} was not ready in {} s",
                    timeout.as_secs()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Stop the instance `name`: SIGTERM to its supervisor (or to it), wait
/// until its lock is free for `timeout`, then SIGKILL. Remove its record.
pub fn stop(dir: &Path, name: &str, timeout: Duration) -> Result<()> {
    let Some(record) = instances::read(dir, name) else {
        if instances::is_alive(dir, name) {
            return Err(unreadable(dir, name));
        }
        bail!("no instance {name}");
    };
    if !instances::is_alive(dir, name) {
        instances::remove(dir, name);
        return Ok(());
    }
    // A pid gets a signal only while its process holds its lock: a pid of
    // the record can belong to another process after a crash.
    let p = instances::paths(dir, name)?;
    let held = |lock: &Path| matches!(instances::try_lock(lock), Ok(None));
    let targets = || -> Vec<u32> {
        match record.supervisor {
            Some(sup) if held(&p.lock) => vec![sup],
            Some(_) if held(&p.child_lock) && record.pid != 0 => vec![record.pid],
            None if held(&p.lock) && record.pid != 0 => vec![record.pid],
            _ => Vec::new(),
        }
    };
    // With a supervisor, only the supervisor gets SIGTERM: it stops its
    // child, and does not start it again.
    for pid in targets() {
        // SAFETY: a signal to a process that holds a lock of the instance.
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    }
    let deadline = Instant::now() + timeout;
    while instances::is_alive(dir, name) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if instances::is_alive(dir, name) {
        // The record now has the pid of a child that the supervisor
        // started again, if it did.
        let record = instances::read(dir, name).unwrap_or(record.clone());
        let mut pids = Vec::new();
        if record.supervisor.is_some() && held(&p.lock) {
            pids.extend(record.supervisor);
        }
        if record.pid != 0
            && (held(&p.child_lock) || (record.supervisor.is_none() && held(&p.lock)))
        {
            pids.push(record.pid);
        }
        for pid in pids {
            // SAFETY: as above.
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while instances::is_alive(dir, name) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // Issue 264: the files of an instance that still runs stay.
    if !instances::remove(dir, name) {
        return Err(crate::exit::fault(
            crate::exit::Fault::Unavailable,
            anyhow::anyhow!("the instance {name} still runs after SIGKILL; its files stay"),
        ));
    }
    Ok(())
}

/// The error of a live instance whose record does not parse (issue 264).
pub fn unreadable(dir: &Path, name: &str) -> anyhow::Error {
    crate::exit::fault(
        crate::exit::Fault::Unavailable,
        anyhow::anyhow!(
            "the record of {name} cannot be read, but the instance runs; its files stay. \
             Find its process with: fuser {}/{name}.lock",
            dir.display()
        ),
    )
}

/// The kept binary beside `path`: `podnet.prev` for `podnet`.
pub fn previous_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".prev");
    path.with_file_name(name)
}

mod copy;
pub mod foreground;
/// The supervisor of a detached child (issue 73). It has no async runtime.
mod supervise;

mod unix;

#[cfg(test)]
mod tests;
