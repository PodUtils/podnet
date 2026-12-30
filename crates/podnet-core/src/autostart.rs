//! `podnet autostart`: start a podnet command at boot and after a logout, with
//! no root.
//!
//! The way is found by a probe of `pod-unit` (PodUtils/podcrates, T-219), in
//! this order:
//!
//! 1. a systemd user unit, when `systemctl --user` answers;
//! 2. an `@reboot` line in the crontab, when `crontab -l` answers.
//!
//! With neither, `add` prints the line to run at login and fails with exit
//! 69. With `manual`, `add` installs no unit and no cron line: it writes the
//! entry and gives the line to run at login. Each program that a probe or an
//! install runs has a limit of [`PROGRAM_LIMIT`].
//!
//! Each entry has two private files (mode 0600) in `<state>/autostart/`:
//! `NAME.args` (the arguments of the command, one JSON list) and `NAME.env`
//! (`KEY=VALUE` lines: the token, the proxy and the variables of podnet). The
//! unit and the cron line run `podnet autostart run NAME --dir DIR`, so they
//! hold no secret. `--token` and a `--proxy` with a password move from the
//! arguments to `TUNNEL_TOKEN` and `PODNET_PROXY` in the env file, so `ps`
//! shows no secret either.
//!
//! `pod-unit` renders the unit and the crontab lines, and installs and
//! removes them. `remove` deletes only what `add` wrote: the unit file and
//! the crontab lines have the mark of `pod-unit`. The mark of an older podnet
//! (`# podnet autostart NAME`) counts as podnet's too.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use pod_unit::{Form, Host, Places, Removed, System, Unit};

/// The time limit of each program that a probe or an install runs.
pub const PROGRAM_LIMIT: Duration = Duration::from_secs(10);

/// The mark of each unit and crontab line of `autostart` (`pod_unit::Unit::mark`).
pub const MARK: &str = "podnet autostart";

/// The variables that `add` copies into the env file when they are set.
pub const COPIED: &[&str] = &[
    "TUNNEL_TOKEN",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
    "SSL_CERT_FILE",
    "RUST_LOG",
    "NO_COLOR",
];

/// The variables of an entry: `(KEY, VALUE)` pairs.
pub type Vars = Vec<(String, String)>;

/// How an entry starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Systemd,
    Cron,
    /// No unit and no cron line: the user runs the line at login.
    Manual,
}

impl Way {
    pub fn name(self) -> &'static str {
        match self {
            Way::Systemd => "systemd",
            Way::Cron => "cron",
            Way::Manual => "manual",
        }
    }
}

/// Check a name: letters, digits, `-` and `_`, 1 to 64 bytes.
pub fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !ok {
        bail!("the name {name:?}: give 1 to 64 letters, digits, - or _");
    }
    Ok(())
}

/// The directory of the entries.
pub fn dir() -> Result<PathBuf> {
    let state = crate::state::state_dir()?
        .context("autostart needs a state directory (PODNET_STATE_DIR is none)")?;
    let dir = state.join("autostart");
    crate::state::prepare(&dir)?;
    Ok(dir)
}

/// Whether `args` run `relay connect`: an option of `relay` can stand between the
/// two words (`relay --relay URL connect`).
fn is_relay_connect(args: &[String]) -> bool {
    args.iter()
        .skip_while(|arg| *arg != "relay")
        .find(|arg| ["pair", "node", "connect", "stop"].contains(&arg.as_str()))
        .is_some_and(|command| command == "connect")
}

/// The arguments and the variables of an entry: the secrets move from the
/// arguments to the variables.
pub fn split_secrets(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> (Vec<String>, Vars) {
    let mut vars: Vars = COPIED
        .iter()
        .filter_map(|k| env(k).map(|v| (k.to_string(), v)))
        .collect();
    for (k, v) in std::env::vars() {
        if crate::detach::spawn::kept_variable(&k) && env(&k).is_some() {
            vars.push((k, v));
        }
    }
    let mut set = |key: &str, value: String| {
        vars.retain(|(k, _)| k != key);
        vars.push((key.to_string(), value));
    };
    // The token of `relay connect` has its own variable (T-199).
    let token_key = if is_relay_connect(args) {
        crate::instances::CONNECT_TOKEN_VARIABLE
    } else {
        "TUNNEL_TOKEN"
    };
    let mut kept = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        let secret_key = match flag {
            "--token" => Some(token_key),
            "--proxy" => Some("PODNET_PROXY"),
            _ => None,
        };
        if let Some(key) = secret_key {
            let value = match inline {
                Some(v) => Some(v),
                None => {
                    i += 1;
                    args.get(i).cloned()
                }
            };
            if let Some(value) = value {
                if key == "PODNET_PROXY" && !value.contains('@') {
                    kept.push("--proxy".to_string());
                    kept.push(value);
                } else {
                    set(key, value);
                }
            }
        } else {
            kept.push(arg.clone());
        }
        i += 1;
    }
    // A token copied on another system can have its line ends. The text of a host
    // with several ways has one line break.
    for (key, value) in &mut vars {
        if key == crate::instances::CONNECT_TOKEN_VARIABLE {
            *value = value.trim().replace("\r\n", "\n");
        }
    }
    (kept, vars)
}

/// Write `text` to `path` with the mode 0600 and a durable rename.
fn write_private(path: &Path, text: &str) -> Result<()> {
    crate::state::replace_file(path, text.as_bytes(), 0o600)
}

/// The text of the env file. A value can have more lines (the connect token of
/// a host with several ways): each next line starts with a space, and has no `=`.
/// An older podnet passes over such a line. Each other value with a newline is
/// refused.
pub fn env_text(vars: &[(String, String)]) -> Result<String> {
    let mut out = String::from("# podnet autostart: the variables of this entry. Mode 0600.\n");
    for (k, v) in vars {
        let more = v.split_once('\n').map_or("", |(_, more)| more);
        if v.contains('\r') || more.contains('=') {
            bail!("the variable {k} has a newline");
        }
        out.push_str(&format!("{k}={}\n", v.replace('\n', "\n ")));
    }
    Ok(out)
}

/// Read an env file.
pub fn parse_env(text: &str) -> Vars {
    let mut vars = Vars::new();
    for line in text.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        match (line.split_once('='), line.strip_prefix(' ')) {
            (Some((k, v)), _) if !k.trim().is_empty() => {
                vars.push((k.trim().to_string(), v.to_string()));
            }
            // The next line of a value (`env_text`).
            (None, Some(more)) => {
                if let Some((_, value)) = vars.last_mut() {
                    value.push('\n');
                    value.push_str(more);
                }
            }
            _ => {}
        }
    }
    vars
}

/// The mark of an older podnet: the first line of its unit, and the end of
/// its crontab line.
pub fn legacy_marker(name: &str) -> String {
    format!("# podnet autostart {name}")
}

/// The name of the unit of the entry `name`: `podnet-NAME`.
pub fn unit_name(name: &str) -> String {
    format!("podnet-{name}")
}

/// The unit of the entry `name`: `podnet autostart run NAME --dir DIR`, with
/// a restart after a failure alone (no watchdog line in the crontab), and
/// no restart after exit 64 (usage) or 78 (configuration): another start
/// cannot fix them (issue 74). The log is the output of the crontab line.
pub fn unit(name: &str, exe: &Path, dir: &Path) -> Unit {
    let mut unit = Unit::new(&unit_name(name), exe, MARK)
        .older_mark(&legacy_marker(name))
        .args(["autostart", "run", name, "--dir"])
        .arg(&dir.display().to_string());
    unit.description = format!("podnet autostart {name}");
    unit.restart.always = false;
    unit.log = Some(dir.join(format!("{name}.log")));
    relax_for_any_command(&mut unit.hardening);
    unit
}

/// An entry runs any podnet command: a pod backend, a virtual network or
/// the router makes namespaces and mounts, runs `newuidmap` (setuid), and
/// reads links by netlink and frames by `AF_PACKET`.
fn relax_for_any_command(hardening: &mut pod_unit::Hardening) {
    const WHY_NS: &str =
        "an entry may run a pod backend, a virtual network or the router, which make namespaces";
    let relaxed = [
        (
            "NoNewPrivileges",
            "a pod backend runs newuidmap, which is setuid",
        ),
        ("RestrictNamespaces", WHY_NS),
        (
            "SystemCallFilter",
            "a pod backend and the router mount and change namespaces",
        ),
    ];
    for (key, why) in relaxed {
        // Each key is a line of the table of pod-unit.
        let _ = hardening.relax(key, why);
    }
    let _ = hardening.family(
        "AF_NETLINK",
        "the kernel gives the addresses and the links of the host by netlink",
    );
    let _ = hardening.family(
        "AF_PACKET",
        "the router reads the frames of a veth by AF_PACKET",
    );
}

/// The command that the cron line runs (words quoted for `sh`).
pub fn run_line(exe: &Path, name: &str, dir: &Path) -> String {
    format!(
        "{} autostart run {name} --dir {}",
        pod_unit::quote::sh_word(&exe.display().to_string()),
        pod_unit::quote::sh_word(&dir.display().to_string())
    )
}

/// The places of the units of the user: the user units of systemd in
/// `$XDG_CONFIG_HOME/systemd/user`, else `$HOME/.config/systemd/user`.
fn places(dir: &Path) -> Result<Places> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(base) => PathBuf::from(base),
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join(".config"),
    };
    let systemd_user = base.join("systemd/user");
    crate::state::check_own(&systemd_user)?;
    Ok(Places {
        systemd_user,
        launch_agents: PathBuf::new(),
        scratch: dir.to_path_buf(),
        uid: unsafe { libc::geteuid() },
        windows_user: String::new(),
    })
}

/// The way of this host, with the reason when there is none.
pub fn probe(host: &dyn Host, places: &Places) -> std::result::Result<Way, String> {
    match pod_unit::install::probe(host, places) {
        Ok(Form::Systemd) => Ok(Way::Systemd),
        Ok(Form::Cron) => Ok(Way::Cron),
        Ok(form) => Err(format!("{}: podnet runs on Linux alone", form.name())),
        // pod-unit probes the forms of the platform that runs alone
        // (PodUtils/podcrates@T-1971): on Linux, no `launchctl`.
        Err(e) => Err(pod_core::text::plain(&e.chain())),
    }
}

/// The result of `add`.
pub struct Added {
    pub way: Way,
    pub detail: String,
}

/// The command to put in a login script for the run line `line`.
pub fn login_line(line: &str) -> String {
    format!("nohup {line} >/dev/null 2>&1 &")
}

/// The directories that the host clears at a reboot or a logout (GitHub
/// #734): the temporary directory, `/tmp`, `/dev/shm` and the runtime
/// directory of the user. `/var/tmp` is kept across a reboot (FHS 5.15).
fn cleared_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        std::env::temp_dir(),
        PathBuf::from("/tmp"),
        PathBuf::from("/dev/shm"),
    ];
    dirs.extend(std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from));
    dirs.retain(|d| d != Path::new("/var/tmp") && d != Path::new("/"));
    dirs
}

/// The directory of `dirs` that holds `exe`, if one does.
fn cleared_dir(exe: &Path, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .map(|d| d.canonicalize().unwrap_or_else(|_| d.clone()))
        .find(|d| exe.starts_with(d))
}

/// Add the entry `name` that runs `podnet ARGS`. The variables of `extra`
/// (the secrets of an instance, for `--from`) replace those of the
/// environment. With `manual`, no probe runs and no unit or cron line is
/// written: the detail is the line to run at login.
pub fn add(
    name: &str,
    args: &[String],
    extra: &[(String, String)],
    limit: Duration,
    manual: bool,
) -> Result<Added> {
    // Issue 173: a bad name, command or place of the binary is a usage
    // error (64); a failed write stays an error (1).
    let usage = |err: anyhow::Error| crate::exit::fault(crate::exit::Fault::Usage, err);
    check_name(name).map_err(usage)?;
    let Some(first) = args.first() else {
        return Err(usage(anyhow::anyhow!("give the command after --, for example: podnet autostart add web -- tunnel --config /etc/podnet.yml")));
    };
    if refused_command(first) {
        return Err(usage(anyhow::anyhow!(
            "podnet {first} cannot run as an autostart entry"
        )));
    }
    let exe = lasting_binary()?;
    let dir = dir()?;
    let (kept, mut vars) = split_secrets(args, &|k| std::env::var(k).ok());
    for (key, value) in extra {
        vars.retain(|(k, _)| k != key);
        vars.push((key.clone(), value.clone()));
    }
    let line = run_line(&exe, name, &dir);
    let host = System { limit };
    // The places of systemd need HOME; the probe of cron does not.
    let places = places(&dir);
    let unit = unit(name, &exe, &dir);
    let found = if manual {
        Ok(Way::Manual)
    } else {
        probe(&host, places.as_ref().unwrap_or(&places_or_none()))
    };
    // GitHub #640: with no way to start at boot, the command writes no
    // entry: exit 69 leaves nothing, and a retry is clean.
    let way = match found {
        Ok(way) => way,
        Err(why) => {
            return Err(crate::exit::fault(
                crate::exit::Fault::Unavailable,
                anyhow::anyhow!(
                    "no way to start at boot: {why}. No entry was written. Add the entry with --manual (podnet autostart add --manual {name} -- ...), and run this line at login (for example in ~/.profile):
  {}",
                    login_line(&line)
                ),
            ))
        }
    };
    write_private(
        &dir.join(format!("{name}.args")),
        &serde_json::to_string(&kept)?,
    )?;
    write_private(&dir.join(format!("{name}.env")), &env_text(&vars)?)?;
    // GitHub #640: an install that fails leaves no entry.
    let forget = || {
        for ext in ["args", "env"] {
            let _ = std::fs::remove_file(dir.join(format!("{name}.{ext}")));
        }
    };
    let detail = match way {
        Way::Manual => format!(
            "run this line at login (for example in ~/.profile):\n  {}",
            login_line(&line)
        ),
        Way::Systemd => {
            let places = places.inspect_err(|_| forget())?;
            let done = pod_unit::install::install(&unit, Form::Systemd, &places, &host)
                .inspect_err(|_| forget())?;
            let service = pod_unit::systemd::file_name(&unit);
            format!(
                "{} (systemctl --user status {service}){}",
                done.join("; "),
                linger_hint(&host)
            )
        }
        Way::Cron => {
            pod_unit::install::install(&unit, Form::Cron, &places_or_none(), &host)
                .inspect_err(|_| forget())?;
            // Issue 117: a crontab that took the input and kept nothing is
            // no way to start at boot.
            if !crontab_list(&host).is_ok_and(|t| cron_ours(&t, &unit, name)) {
                // GitHub #640: exit 69 leaves no entry.
                forget();
                return Err(crate::exit::fault(
                    crate::exit::Fault::Unavailable,
                    anyhow::anyhow!("crontab - exited 0, and crontab -l has no line for {name}: cron does not keep the entry"),
                ));
            }
            // Start it now too: cron starts it at the next boot.
            let log = dir.join(format!("{name}.log"));
            let started = start_now(&exe, name, &dir, &log);
            format!(
                "an @reboot line in the crontab; started now: {started}; the log: {}",
                log.display()
            )
        }
    };
    Ok(Added { way, detail })
}

/// The commands that no entry runs: each one ends at once, or runs
/// another entry.
pub fn refused_command(first: &str) -> bool {
    [
        "autostart",
        "service",
        "pod",
        "update",
        "man",
        "completions",
    ]
    .contains(&first)
}

/// The canonical path of this binary, which a unit runs. A binary in a
/// directory that the host clears at a reboot or a logout is refused with
/// exit 78 (GitHub #734: a fault of the host, not of the command line).
pub fn lasting_binary() -> Result<PathBuf> {
    let exe = crate::self_exe::this_binary().context("the path of this binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    if let Some(cleared) = cleared_dir(&exe, &cleared_dirs()) {
        return Err(crate::exit::fault(
            crate::exit::Fault::Config,
            anyhow::anyhow!(
                "{} is in {}, which the host clears at a reboot or a logout: copy podnet to a lasting place (for example ~/.local/bin or /usr/local/bin) first",
                exe.display(),
                cleared.display()
            ),
        ));
    }
    Ok(exe)
}

/// Start the entry now, in its own session (not in the process group of
/// the caller, and with no descriptor of the caller), with its output in
/// `log`. It counts as started when it still runs after 1 s.
fn start_now(exe: &Path, name: &str, dir: &Path, log: &Path) -> String {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::process::CommandExt;
    let open = || {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(log)
    };
    let (Ok(out), Ok(err)) = (open(), open()) else {
        return format!("no (cannot write {})", log.display());
    };
    let mut cmd = Command::new(exe);
    cmd.args(["autostart", "run", name, "--dir"])
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    // SAFETY: setsid and close_range are async-signal-safe; they run in
    // the child between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32);
            Ok(())
        });
    }
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return format!("no ({e})"),
    };
    std::thread::sleep(Duration::from_secs(1));
    match child.try_wait() {
        Ok(None) => format!("yes (pid {})", child.id()),
        Ok(Some(status)) => format!("no (it ended with {status}; see the log)"),
        Err(e) => format!("unknown ({e})"),
    }
}

/// The crontab of the user; empty when the user has none.
fn crontab_list(host: &dyn Host) -> Result<String> {
    let ran = host.run("crontab", &["-l"], None)?;
    if ran.success() {
        Ok(ran.stdout)
    } else if ran.stderr.contains("no crontab") {
        Ok(String::new())
    } else {
        bail!("crontab -l: {}", ran.said())
    }
}

/// True when `table` holds the lines of the entry `name`: the mark of
/// `pod-unit`, or a line of an older podnet.
fn cron_ours(table: &str, unit: &Unit, name: &str) -> bool {
    let mark = pod_unit::cron::mark(unit);
    let legacy = legacy_marker(name);
    table
        .lines()
        .any(|l| l == mark || l.trim_end().ends_with(&legacy))
}

/// The crontab with each line of an older podnet for `name` removed (the
/// line ended with [`legacy_marker`]). Other lines stay as they are.
pub fn crontab_without_legacy(current: &str, name: &str) -> String {
    let mark = legacy_marker(name);
    current
        .split_inclusive('\n')
        .filter(|l| !l.trim_end().ends_with(&mark))
        .collect()
}

fn linger_hint(host: &dyn Host) -> String {
    let user = std::env::var("USER").unwrap_or_default();
    match host.run("loginctl", &["show-user", &user, "-p", "Linger"], None) {
        Ok(r) if r.stdout.trim() == "Linger=yes" => String::new(),
        _ => "; the user manager stops at logout: run `loginctl enable-linger` to keep it".into(),
    }
}

/// True when the unit text is of podnet: the mark of `pod-unit`, or the
/// first line of an older podnet.
fn systemd_ours(text: &str, name: &str) -> bool {
    text.starts_with(&format!("# Written by {MARK}.\n"))
        || text.lines().next() == Some(legacy_marker(name).as_str())
}

/// Remove the entry `name`: what `add` wrote, and nothing else.
pub fn remove(name: &str, limit: Duration) -> Result<Vec<String>> {
    check_name(name)?;
    let host = System { limit };
    let dir = dir();
    let scratch = dir.as_deref().unwrap_or(Path::new("/"));
    // Only the name and the marks of the unit count for a removal.
    let unit = unit(name, Path::new("/podnet"), scratch);
    let mut done = Vec::new();
    if let Ok(places) = places(scratch) {
        match pod_unit::install::remove(&unit, Form::Systemd, &places, &host) {
            Ok(Removed::Done(lines)) => done.extend(lines),
            Ok(Removed::Nothing) => {}
            // A unit of another program: it stays.
            Err(e) if e.class == pod_core::Class::Config => done.push(e.to_string()),
            Err(e) => return Err(e.into()),
        }
    }
    // A host with no crontab has no line to remove.
    if let Ok(current) = crontab_list(&host) {
        let without = crontab_without_legacy(&current, name);
        if without != current {
            let ran = host.run("crontab", &["-"], Some(without.as_bytes()))?;
            if !ran.success() {
                bail!("crontab -: {}", ran.said());
            }
            done.push("removed the crontab line of an older podnet".into());
        }
        if let Removed::Done(lines) =
            pod_unit::install::remove(&unit, Form::Cron, &places_or_none(), &host)?
        {
            done.extend(lines);
        }
    }
    if let Ok(dir) = dir {
        for ext in ["args", "env", "log"] {
            let path = dir.join(format!("{name}.{ext}"));
            if path.exists() {
                std::fs::remove_file(&path)?;
                done.push(format!("removed {}", path.display()));
            }
        }
    }
    if done.is_empty() {
        // T-532: an unknown name exits 69, as `stop` and `logs` do.
        return Err(crate::exit::fault(
            crate::exit::Fault::Unavailable,
            anyhow::anyhow!("no autostart entry {name} (podnet autostart list)"),
        ));
    }
    Ok(done)
}

/// The places for a removal of the crontab lines, which reads none of them.
fn places_or_none() -> Places {
    Places::of_home(Path::new("/"), Path::new("/"), 0, "")
}

/// The names of the entries.
pub fn list() -> Result<Vec<String>> {
    let dir = dir()?;
    let mut names: Vec<String> = std::fs::read_dir(&dir)?
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".args"))
                .map(str::to_string)
        })
        .collect();
    names.sort();
    Ok(names)
}

/// How the entry `name` starts: its unit, its crontab line, or neither
/// (`Manual`).
pub fn way_of(name: &str, limit: Duration) -> Way {
    let unit_there = places(Path::new("/")).is_ok_and(|places| {
        let path = places
            .systemd_user
            .join(format!("{}.service", unit_name(name)));
        std::fs::read_to_string(path).is_ok_and(|text| systemd_ours(&text, name))
    });
    if unit_there {
        return Way::Systemd;
    }
    let unit = unit(name, Path::new("/podnet"), Path::new("/"));
    if crontab_list(&System { limit }).is_ok_and(|t| cron_ours(&t, &unit, name)) {
        return Way::Cron;
    }
    Way::Manual
}

/// The arguments and the variables of the entry `name` in `dir`.
pub fn load(name: &str, dir: &Path) -> Result<(Vec<String>, Vars)> {
    check_name(name)?;
    let args_path = dir.join(format!("{name}.args"));
    let args: Vec<String> = serde_json::from_str(
        &std::fs::read_to_string(&args_path)
            .with_context(|| format!("reading {}", args_path.display()))?,
    )
    .with_context(|| format!("parsing {}", args_path.display()))?;
    let env_path = dir.join(format!("{name}.env"));
    let vars = parse_env(&std::fs::read_to_string(&env_path).unwrap_or_default());
    Ok((args, vars))
}

#[cfg(test)]
mod tests;
