//! `podnet service`: a podnet command as a hardened service of the system
//! (T-219, ask A-N-11). root installs it; the host starts it at each boot.
//!
//! `pod-unit` (PodUtils/podcrates) renders the unit of systemd and installs
//! and removes it. podnet gives the unit:
//!
//! * the account: `User=ACCOUNT`, or an account of the service alone
//!   (`DynamicUser=yes`);
//! * the secrets in a private file of variables, `/etc/podnet/NAME.env`
//!   (mode 0600, of root), which systemd reads before the start
//!   (`EnvironmentFile=`): `TUNNEL_TOKEN`, `PODNET_PROXY` with a password,
//!   the proxy variables. The unit holds no secret;
//! * a fixed state directory, `StateDirectory=podnet-NAME`, and
//!   `PODNET_STATE_DIR=/var/lib/podnet-NAME`: each start reads the same
//!   `warp.json`, so a restart makes no new WARP device;
//! * `LimitNOFILE=70000`, `Restart=always`, and each line of the hardening of
//!   `pod-unit` (`NoNewPrivileges=yes`, `ProtectSystem=strict`, ...).
//!
//! A removal leaves the state directory: a new install takes it again.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use pod_core::{Class, Failure, Stage};
use pod_unit::{Form, Host, Removed, SystemPlaces, Unit};

use crate::autostart::{check_name, split_secrets, Vars};

/// The mark of each unit of `podnet service` (`pod_unit::Unit::mark`).
pub const MARK: &str = "podnet service";

/// The root of the state directories of systemd (`StateDirectory=`).
pub const STATE_ROOT: &str = "/var/lib";

/// The soft and hard limit of open files of the service.
pub const LIMIT_NOFILE: &str = "70000";

/// What `podnet service install` installs.
#[derive(Debug, Clone, Default)]
pub struct Spec {
    /// The name: 1 to 64 letters, digits, `-` and `_`.
    pub name: String,
    /// The podnet command and its arguments, with the secrets in them.
    pub args: Vec<String>,
    /// The account of the service; None: an account of the service alone.
    pub user: Option<String>,
    /// The paths that the service writes, past its state directory.
    pub write: Vec<PathBuf>,
}

/// The places of a unit of the system and of its file of variables. A test
/// gives its own.
#[derive(Debug, Clone)]
pub struct Places {
    pub units: SystemPlaces,
    /// The private files of variables: `/etc/podnet`.
    pub env_dir: PathBuf,
}

impl Default for Places {
    fn default() -> Places {
        Places {
            units: SystemPlaces::default(),
            env_dir: PathBuf::from("/etc/podnet"),
        }
    }
}

impl Places {
    /// The file of variables of the service `name`.
    pub fn env_file(&self, name: &str) -> PathBuf {
        self.env_dir.join(format!("{name}.env"))
    }

    /// The file of the unit of the service `name`.
    pub fn unit_file(&self, name: &str) -> PathBuf {
        self.units
            .systemd
            .join(format!("{}.service", unit_name(name)))
    }
}

/// The name of the unit: `podnet-NAME`.
pub fn unit_name(name: &str) -> String {
    format!("podnet-{name}")
}

/// The state directory of the service `name`: `/var/lib/podnet-NAME`.
pub fn state_dir(name: &str) -> PathBuf {
    Path::new(STATE_ROOT).join(unit_name(name))
}

/// A failure of the host with the class `class`: [`crate::exit::code_of`]
/// gives its exit code.
fn failure(class: Class, text: String) -> anyhow::Error {
    Failure::new(Stage::Host, class, text).into()
}

/// The unit of `spec` that runs `exe`, and the variables of its private
/// file: the secrets leave the arguments (`--token`, a `--proxy` with a
/// password) and the environment of the caller.
pub fn unit(
    spec: &Spec,
    exe: &Path,
    places: &Places,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(Unit, Vars)> {
    if let Some(text) = hidden_exe(exe) {
        return Err(failure(Class::Config, text));
    }
    build(spec, exe, places, env)
}

/// The fault of a binary that `ProtectHome=tmpfs` hides from the service, or
/// `None` when the service can run `exe`.
pub fn hidden_exe(exe: &Path) -> Option<String> {
    ["/home/", "/root/", "/run/user/"]
        .into_iter()
        .find(|dir| exe.starts_with(dir))
        .map(|dir| {
            format!(
                "{} is under {dir}, which ProtectHome=tmpfs hides from the service: copy podnet to /usr/local/bin first",
                exe.display()
            )
        })
}

/// The unit of `spec` with no check of the place of `exe`.
fn build(
    spec: &Spec,
    exe: &Path,
    places: &Places,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(Unit, Vars)> {
    check_name(&spec.name).map_err(|e| failure(Class::Usage, format!("{e:#}")))?;
    let (kept, mut vars) = split_secrets(&spec.args, env);
    // The unit fixes the state directory: a value of the file would replace it.
    vars.retain(|(k, _)| k != crate::state::STATE_DIR_VARIABLE);
    let state = state_dir(&spec.name);
    let mut unit = Unit::new(&unit_name(&spec.name), exe, MARK)
        .system(spec.user.as_deref())
        .args(&kept)
        .env(
            crate::state::STATE_DIR_VARIABLE,
            &state.display().to_string(),
        );
    unit.description = format!("podnet service {}", spec.name);
    unit.env_file = Some(places.env_file(&spec.name));
    unit.state_dir = Some(unit_name(&spec.name));
    let hardening = &mut unit.hardening;
    hardening.add("LimitNOFILE", LIMIT_NOFILE)?;
    hardening.family(
        "AF_NETLINK",
        "the kernel gives the addresses of the host by netlink",
    )?;
    hardening.write = spec.write.clone();
    Ok((unit, vars))
}

/// The text of the unit of `spec`, for `--print-unit`: no write, no root.
/// `uid_of` gives the uid of an account ([`account_uid`]). An account of
/// root is refused (64). A binary that the service cannot see and an
/// account that is not on this host are no fault here: they come back as
/// warning lines for the caller, and `install` refuses them.
pub fn render(
    spec: &Spec,
    exe: &Path,
    places: &Places,
    uid_of: &dyn Fn(&str) -> Option<u32>,
) -> Result<(String, Vec<String>)> {
    let mut warnings = Vec::new();
    if let Some(user) = &spec.user {
        warnings.extend(check_account(user, uid_of)?);
    }
    let (unit, _) = build(spec, exe, places, &|k| std::env::var(k).ok())?;
    warnings.extend(hidden_exe(exe));
    Ok((pod_unit::systemd::render(&unit)?, warnings))
}

/// The check of `--user ACCOUNT`. root (the name, or an account of uid 0)
/// is a usage error (64): the hardening holds an account with no
/// privilege. `Ok(Some(text))`: the host has no such account; `install`
/// refuses it, and `--print-unit` gives the text as a warning.
pub fn check_account(user: &str, uid_of: &dyn Fn(&str) -> Option<u32>) -> Result<Option<String>> {
    let uid = uid_of(user);
    if user == "root" || uid == Some(0) {
        return Err(failure(
            Class::Usage,
            format!(
                "--user {user}: the account has uid 0 (root); give an account with no privilege, or no --user for an account of the service alone"
            ),
        ));
    }
    if uid.is_some() {
        return Ok(None);
    }
    Ok(Some(format!(
        "--user {user}: this host has no such account; make it first (useradd --system {user}), or give no --user for an account of the service alone"
    )))
}

/// The uid of the account `user`, or `None` when the host has no such
/// account. The first path is the passwd database (`getpwnam_r`). A static
/// binary reads `/etc/passwd` alone, so `id -u` of the host is the second
/// path (an account of LDAP or sssd).
pub fn account_uid(user: &str, host: &dyn Host) -> Option<u32> {
    passwd_uid(user).or_else(|| {
        let ran = host.run("id", &["-u", "--", user], None).ok()?;
        if !ran.success() {
            return None;
        }
        ran.stdout.trim().parse().ok()
    })
}

/// The uid of `user` in the passwd database, by `getpwnam_r`.
fn passwd_uid(user: &str) -> Option<u32> {
    let name = std::ffi::CString::new(user).ok()?;
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    // SAFETY: an all-zero passwd is a valid value: its pointers are null.
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: getpwnam_r writes only within `pwd` and `buf`, whose length
    // it is given, and sets `found` to `&mut pwd` or to null.
    let rc = unsafe {
        libc::getpwnam_r(
            name.as_ptr(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut found,
        )
    };
    (rc == 0 && !found.is_null()).then_some(pwd.pw_uid)
}

/// Install the service of `spec` and start it. The checks come before any
/// write: the unit (64 for a secret in it), the account of `--user` (64 for
/// root or for an account that is not on the host), root (77), systemd as
/// the manager (69), the place of the binary (78). The file of variables is
/// written (mode 0600) before the unit; a unit that does not start is
/// removed with it.
pub fn install(
    spec: &Spec,
    exe: &Path,
    places: &Places,
    host: &dyn Host,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<String>> {
    let (unit, vars) = build(spec, exe, places, env)?;
    pod_unit::systemd::render(&unit)?;
    if let Some(user) = &spec.user {
        if let Some(text) = check_account(user, &|u| account_uid(u, host))? {
            return Err(failure(Class::Usage, text));
        }
    }
    if !host.admin() {
        return Err(failure(
            Class::Refused,
            format!(
                "podnet service install changes the services of the host: run it as root (sudo podnet service install {} ...), or use podnet autostart, which needs no root",
                spec.name
            ),
        ));
    }
    if !host.systemd_booted() {
        return Err(failure(
            Class::Unavailable,
            format!(
                "systemd is not the service manager of this host ({} is not there): use podnet autostart",
                pod_unit::install::SYSTEMD_BOOTED
            ),
        ));
    }
    // The place of the binary comes after root and systemd: the first step
    // that a user must take comes first.
    if let Some(text) = hidden_exe(exe) {
        return Err(failure(Class::Config, text));
    }
    let env_file = places.env_file(&spec.name);
    std::fs::create_dir_all(&places.env_dir)
        .with_context(|| format!("making {}", places.env_dir.display()))?;
    crate::state::replace_file(&env_file, env_text_systemd(&vars)?.as_bytes(), 0o600)?;
    let mut done =
        match pod_unit::install::install_system(&unit, Form::Systemd, &places.units, host) {
            Ok(done) => done,
            Err(e) => {
                let _ = std::fs::remove_file(&env_file);
                return Err(e.into());
            }
        };
    let keys: Vec<&str> = vars.iter().map(|(k, _)| k.as_str()).collect();
    done.push(format!(
        "the variables, {} (mode 0600): {}",
        env_file.display(),
        if keys.is_empty() {
            "none".to_string()
        } else {
            keys.join(", ")
        }
    ));
    done.push(format!(
        "the state directory: {}",
        state_dir(&spec.name).display()
    ));
    Ok(done)
}

/// Remove the service `name`: its unit and its file of variables. The state
/// directory stays. A caller that is not root exits 77; an unknown name
/// exits 69.
pub fn remove(name: &str, places: &Places, host: &dyn Host) -> Result<Vec<String>> {
    check_name(name).map_err(|e| failure(Class::Usage, format!("{e:#}")))?;
    // podnet gives its own line: the line of pod-unit names Windows, and
    // podnet runs on Linux alone (T-706).
    if !host.admin() {
        return Err(failure(
            Class::Refused,
            format!(
                "podnet service remove changes the services of the host: run it as root (sudo podnet service remove {name})"
            ),
        ));
    }
    // Only the name and the mark of the unit count for a removal.
    let unit = Unit::new(&unit_name(name), Path::new("/podnet"), MARK).system(None);
    let mut done =
        match pod_unit::install::remove_system(&unit, Form::Systemd, &places.units, host)? {
            Removed::Done(lines) => lines,
            Removed::Nothing => Vec::new(),
        };
    let env_file = places.env_file(name);
    match std::fs::remove_file(&env_file) {
        Ok(()) => done.push(format!("removed {}", env_file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(anyhow::Error::new(e).context(format!("removing {}", env_file.display())))
        }
    }
    if done.is_empty() {
        return Err(failure(
            Class::Unavailable,
            format!("no service {name} is installed (systemctl list-units 'podnet-*')"),
        ));
    }
    done.push(format!(
        "kept the state directory {}",
        state_dir(name).display()
    ));
    Ok(done)
}

/// The text of the file of variables, as systemd reads it
/// (`EnvironmentFile=`): a value that is not plain is in double quotes, with
/// `\`, `"`, `$` and `` ` `` escaped. A value with a line break is refused.
pub fn env_text_systemd(vars: &[(String, String)]) -> Result<String> {
    let plain = |v: &str| {
        v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+=:,@%".contains(&b))
    };
    let mut out =
        String::from("# podnet service: the variables of this service. Mode 0600, of root.\n");
    for (k, v) in vars {
        if v.contains(['\n', '\r']) {
            return Err(failure(
                Class::Usage,
                format!("the variable {k} has a line break"),
            ));
        }
        if plain(v) {
            out.push_str(&format!("{k}={v}\n"));
            continue;
        }
        let mut quoted = String::new();
        for c in v.chars() {
            if matches!(c, '\\' | '"' | '$' | '`') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        out.push_str(&format!("{k}=\"{quoted}\"\n"));
    }
    Ok(out)
}

/// The state of the service `name`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Status {
    pub name: String,
    pub unit: PathBuf,
    /// The words of `systemctl show`: ActiveState, SubState, MainPID,
    /// NRestarts.
    pub systemd: std::collections::BTreeMap<String, String>,
    pub env_file: PathBuf,
    /// The mode of the file of variables, in octal; None: no file.
    pub env_mode: Option<String>,
    pub state_dir: PathBuf,
    /// The lines of the hardening that the unit lacks (a person changed it).
    pub missing_hardening: Vec<String>,
}

/// The state of the service `name`: its unit, the state of systemd, its
/// file of variables and the lines of the hardening that it lacks. An
/// unknown name exits 69; a unit of another program exits 78.
pub fn status(name: &str, places: &Places, host: &dyn Host) -> Result<Status> {
    check_name(name).map_err(|e| failure(Class::Usage, format!("{e:#}")))?;
    let path = places.unit_file(name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(failure(
                Class::Unavailable,
                format!(
                    "no service {name} is installed: {} is not there",
                    path.display()
                ),
            ))
        }
        Err(e) => return Err(anyhow::Error::new(e).context(format!("reading {}", path.display()))),
    };
    if !text.starts_with(&format!("# Written by {MARK}.\n")) {
        return Err(failure(
            Class::Config,
            format!("{} is not written by {MARK}", path.display()),
        ));
    }
    let file = format!("{}.service", unit_name(name));
    let mut args = vec!["show", file.as_str()];
    for key in ["ActiveState", "SubState", "MainPID", "NRestarts"] {
        args.extend(["-p", key]);
    }
    let systemd = match host.run("systemctl", &args, None) {
        Ok(ran) if ran.success() => ran
            .stdout
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        Ok(ran) => [("error".to_string(), ran.said())].into(),
        Err(e) => [("error".to_string(), pod_core::text::plain(&e.chain()))].into(),
    };
    let env_file = places.env_file(name);
    let env_mode = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::symlink_metadata(&env_file)
            .ok()
            .map(|m| format!("{:o}", m.permissions().mode() & 0o7777))
    };
    Ok(Status {
        name: name.to_string(),
        unit: path,
        systemd,
        env_file,
        env_mode,
        state_dir: state_dir(name),
        missing_hardening: pod_unit::systemd::audit(&text, true),
    })
}

#[cfg(test)]
mod tests;
