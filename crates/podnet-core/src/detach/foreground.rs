//! The ready document in the foreground (#631): a command with `--json`
//! that runs in the foreground gets its ready document from [`super::ready`]
//! through a hook, as a detached child sends it to its parent. And the
//! record of a foreground process with `--name` ([`register`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use anyhow::Result;

use super::{begin_log, split_args, without_detach_options, ChildState, REGISTERED, STATE};
use crate::instances::{self, Record};

type Hook = Box<dyn Fn(&serde_json::Value) + Send + Sync>;

static HOOK: OnceLock<Hook> = OnceLock::new();
static SENT: AtomicBool = AtomicBool::new(false);

/// Give the first ready document of this process to `hook`, when the
/// process is not a detached child. A second hook is ignored.
pub fn on_ready(hook: impl Fn(&serde_json::Value) + Send + Sync + 'static) {
    let _ = HOOK.set(Box::new(hook));
}

/// Called by [`super::ready`]: run the hook once, outside a detached child.
pub(super) fn send(doc: &serde_json::Value) {
    if super::is_child() {
        return;
    }
    if let Some(hook) = HOOK.get() {
        if !SENT.swap(true, Ordering::SeqCst) {
            hook(doc);
        }
    }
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
        hash: instances::hash_of(&without_detach_options(&args, command), &secrets),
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
