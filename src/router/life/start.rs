//! The start of `podnet route` ([`super`]).
//!
//! One deadline (`--start-timeout`) and one stop request cover each step up
//! to the commit point. The deadline starts after the file is read and
//! checked: the time to read the file is not in it. The commit point
//! (`super::commit`) is one swap of the state of the router: the writer
//! of the ready file makes it after its file is on disk, and renames the
//! file only when it made it. The ready document of `--detach` and
//! `--name` and `READY=1` follow the commit only.

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result};
use podnet_netns::listen::ProxyListen;
use tokio::task::JoinSet;

use super::fail::{reason, Stage, StartFailure};
use super::notify::{Notices, Notify};
use super::ready::{self, Identity, ReadyFile};
pub use super::stop::Running;
use super::stop::Watch;
pub use super::targets::{check_ready_path, state_dirs};
use crate::router::control::Connector;
use crate::router::guest;
use crate::router::live::Phase;
use crate::router::up::{KeyWait, KEY_LIMIT};
use crate::router::{kernel, Config, Router};

/// A hook of the tests.
pub type Hook<T> = Option<Arc<dyn Fn() -> T + Send + Sync>>;

/// A hook of the tests that reads the router.
pub type RouterHook = Option<Arc<dyn Fn(&Router) + Send + Sync>>;

/// The options of a start.
#[derive(Default)]
pub struct Options {
    /// The path of the file, for the ready file.
    pub config: Option<PathBuf>,
    /// `--replace`: no effect on a socket that a process has.
    pub replace: bool,
    /// `--ready-file PATH`.
    pub ready_file: Option<PathBuf>,
    /// `--start-timeout`: the deadline counts from the call, after the
    /// file is read and checked.
    pub start_timeout: Option<Duration>,
    /// The end of `--start-timeout`. With `start_timeout` and no deadline,
    /// the deadline counts from the call.
    pub deadline: Option<tokio::time::Instant>,
    /// The stop request of the command (a stop signal): true ends the start
    /// before its commit.
    pub cancel: Option<tokio::sync::watch::Receiver<bool>>,
    /// The start of the command, in seconds since the epoch.
    pub started: i64,
    /// The notify socket of the service manager (`NOTIFY_SOCKET`).
    pub notify: Option<Notify>,
    /// Tests: a step that runs just before the commit, after the document
    /// is made.
    #[doc(hidden)]
    pub before_commit: RouterHook,
    /// Tests: a step that runs after the commit point (the swap to
    /// COMMITTED) and before the rename of the ready file.
    #[doc(hidden)]
    pub after_commit: RouterHook,
    /// Tests: the thread of the writer of the ready file does not start.
    #[doc(hidden)]
    pub no_writer: bool,
    /// The binary: a thread ends the process when the start does not end
    /// by the deadline and 2 s more, or 2 s after a stop request
    /// ([`super::watchdog`]). Off in the tests of this process.
    pub watchdog: bool,
    /// Tests: the identity of the process.
    #[doc(hidden)]
    pub identity: Hook<Identity>,
}

/// What the steps of the start made. A drop before the commit undoes each
/// of them: the tasks stop and the kernel mode goes.
struct Undo {
    router: Option<Arc<Router>>,
    servers: JoinSet<Result<()>>,
    kernel: Option<(kernel::Plan, std::os::unix::net::UnixDatagram)>,
    armed: bool,
}

impl Drop for Undo {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.servers.abort_all();
        if let Some(router) = &self.router {
            router.live.set_phase(Phase::Closing);
            router.live.halt();
        }
        if let Some((plan, _lock)) = self.kernel.take() {
            if let Err(e) = kernel::remove(&plan) {
                eprintln!("podnet: route  kernel: {e:#}");
            }
        }
    }
}

impl Undo {
    /// Undo each step, and wait (at most 5 s) for each task to end. The
    /// undo stays armed until the end: a drop of this future in a wait
    /// undoes the rest with no wait.
    async fn rollback(mut self) {
        let until = tokio::time::Instant::now() + Duration::from_secs(5);
        self.servers.abort_all();
        while tokio::time::timeout_at(until, self.servers.join_next())
            .await
            .ok()
            .flatten()
            .is_some()
        {}
        if let Some(router) = self.router.clone() {
            router.live.set_phase(Phase::Closing);
            let guests = router.live.guests.all();
            router.live.halt().join(until).await;
            for guest in guests {
                guest.life.quiet(until).await;
            }
        }
        crate::router::optional::settled().await;
        if let Some((plan, _lock)) = self.kernel.take() {
            if let Err(e) = kernel::remove(&plan) {
                eprintln!("podnet: route  kernel: {e:#}");
            }
        }
        self.armed = false;
    }
}

fn with<R>(slot: &Mutex<Option<Undo>>, f: impl FnOnce(&mut Undo) -> R) -> Option<R> {
    lock(slot).as_mut().map(f)
}

/// Start the router of `config` with the networks of `connect`. A failure
/// undoes each step before it and gives the one line of the failure. A stop
/// request before the commit gives the reason `stopped` and the code 0.
pub async fn start(
    config: &Config,
    mut opts: Options,
    connect: Connector,
) -> Result<Running, StartFailure> {
    let hidden: Vec<String> = config.networks.values().cloned().collect();
    if opts.deadline.is_none() {
        // An overflow gives no limit (and a log line), never a panic.
        opts.deadline = opts.start_timeout.and_then(|d| {
            let end = tokio::time::Instant::now().checked_add(d);
            if end.is_none() {
                tracing::warn!(
                    "route: --start-timeout {d:?} is out of range: the start has no limit"
                );
            }
            end
        });
    }
    let at = Arc::new(super::watchdog::StageCell::default());
    // Disarmed at each return of this call (a drop): after `READY=1`, or
    // after the undo of a failure.
    let _watchdog = match opts.watchdog {
        false => None,
        true => match super::watchdog::Watchdog::arm(
            opts.deadline,
            opts.start_timeout,
            opts.cancel.as_ref(),
            at.clone(),
        ) {
            Ok(watchdog) => Some(watchdog),
            Err(e) => {
                return Err(StartFailure::new(
                    Stage::Config,
                    "watchdog",
                    reason::REFUSED,
                    crate::exit::UNAVAILABLE,
                    &format!(
                        "no thread for the watchdog of the start ({:?}): {e}",
                        e.kind()
                    ),
                    &[],
                ))
            }
        },
    };
    let late_at = |stage| late(&opts, stage, &hidden);
    if opts
        .deadline
        .is_some_and(|end| tokio::time::Instant::now() >= end)
    {
        return Err(late_at(Stage::Config));
    }
    // The undo of the steps lives here: a failure waits for its tasks
    // before it returns (a drop of this call undoes with no wait).
    let slot = Mutex::new(None);
    let keys = KeyWait::until(
        opts.deadline
            .unwrap_or_else(|| tokio::time::Instant::now() + KEY_LIMIT),
    );
    let steps = steps(config, &opts, connect, &hidden, &at, &slot, &keys);
    // A stop request ends each step at once (also a network that comes up
    // and a pump that does not acknowledge): the undo follows, exit 0.
    let cancel = opts.cancel.clone();
    let steps = async {
        tokio::select! {
            biased;
            () = stop_request(cancel) => Err(stopped(at.get())),
            made = steps => made,
        }
    };
    let made = match opts.deadline {
        None => steps.await,
        Some(end) => match tokio::time::timeout_at(end, steps).await {
            Ok(made) => made,
            // A network that waits for the right key of WARP is down.
            Err(_) => Err(match keys.take() {
                Some(e) => network_failure(e, &hidden),
                None => late_at(at.get()),
            }),
        },
    };
    let undo = lock(&slot).take();
    let (made, mut undo) = match (made, undo) {
        (Ok(made), Some(undo)) => (made, undo),
        (made, undo) => {
            if let Some(undo) = undo {
                undo.rollback().await;
            }
            return Err(made.err().unwrap_or_else(|| late_at(Stage::Config)));
        }
    };
    match made.commit(&mut undo, config, &opts, &hidden).await {
        Ok(running) => Ok(running),
        Err(e) => {
            undo.rollback().await;
            Err(e)
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ends when the stop request is true. With no request (or a sender that
/// went), it never ends.
pub(super) async fn stop_request(cancel: Option<tokio::sync::watch::Receiver<bool>>) {
    if let Some(mut cancel) = cancel {
        if cancel.wait_for(|stop| *stop).await.is_ok() {
            return;
        }
    }
    std::future::pending().await
}

/// The failure of a start that `--start-timeout` ended at `stage`.
fn late(opts: &Options, stage: Stage, hidden: &[String]) -> StartFailure {
    late_after(opts.start_timeout, stage, hidden)
}

pub(super) fn late_after(
    timeout: Option<Duration>,
    stage: Stage,
    hidden: &[String],
) -> StartFailure {
    let secs = timeout.unwrap_or_default().as_secs_f64();
    StartFailure::new(
        stage,
        format!("step:{}", stage.word()),
        reason::DEADLINE,
        crate::exit::TEMPFAIL,
        &format!("the start was not done in {secs} s (--start-timeout); it waited at this step"),
        hidden,
    )
}

/// The end of a start that a stop request ended: no line, exit 0.
pub(super) fn stopped(stage: Stage) -> StartFailure {
    StartFailure::new(stage, "-", reason::STOPPED, 0, "a stop signal came", &[])
}

/// The router after each step but the commit.
struct Made {
    router: Arc<Router>,
    /// The control socket, bound: it serves after the commit.
    control: Option<tokio::net::UnixListener>,
    watch: Watch,
    ready: Option<Arc<ReadyFile>>,
    identity: Identity,
    notices: Arc<Notices>,
    state_dirs: Vec<PathBuf>,
}

async fn steps(
    config: &Config,
    opts: &Options,
    connect: Connector,
    hidden: &[String],
    at: &super::watchdog::StageCell,
    slot: &Mutex<Option<Undo>>,
    keys: &KeyWait,
) -> Result<Made, StartFailure> {
    let set = |stage| at.set(stage);
    let state_dirs = state_dirs(config);
    let ready = opts
        .ready_file
        .as_ref()
        .map(|p| Arc::new(ReadyFile::new(p)));
    if let Some(file) = &ready {
        set(Stage::Ready);
        check_ready_path(config, opts.config.as_deref(), &file.path)?;
        file.check()?;
    }
    if config.kernel.is_some() {
        kernel::require_net_admin()
            .map_err(|e| endpoint_failure(Stage::Kernel, "kernel", e, hidden))?;
    }
    *lock(slot) = Some(Undo {
        router: None,
        servers: JoinSet::new(),
        kernel: None,
        armed: true,
    });
    // The digest of the program reads the whole file: on a thread of its
    // own, after the cheap checks, while the networks come up. Only a
    // ready file and the document of an instance (`--detach`, `--name`)
    // carry it.
    let started = opts.started;
    let needed = opts.ready_file.is_some() || crate::detach::instance().is_some();
    let identity = match opts.identity.clone() {
        Some(hook) => Some(tokio::task::spawn_blocking(move || hook())),
        None if needed => Some(tokio::task::spawn_blocking(move || {
            Identity::of_self(started)
        })),
        None => None,
    };
    set(Stage::Publish);
    let mut prebound = Vec::new();
    for (i, g) in config.guests.iter().enumerate() {
        let what = format!("guests[{i}]");
        let invalid = |e: anyhow::Error| {
            StartFailure::new(
                Stage::Config,
                what.clone(),
                reason::INVALID,
                78,
                &format!("{e:#}"),
                hidden,
            )
        };
        let (_, net) = g.check(&what).map_err(invalid)?;
        let entries = guest::publish::parse(&what, &g.publish, net).map_err(invalid)?;
        let bound = guest::life::bind_all(&entries).map_err(|(entry, e)| {
            let why = match e.kind() {
                std::io::ErrorKind::AddrInUse => reason::IN_USE,
                _ => reason::REFUSED,
            };
            let text = format!("publish {}: {e}", entry.listen);
            StartFailure::new(
                Stage::Publish,
                guest::life::shown(&entry),
                why,
                69,
                &text,
                hidden,
            )
        })?;
        prebound.push(bound);
    }
    set(Stage::Network);
    let router = Router::up_waiting(config, connect, keys)
        .await
        .map_err(|e| network_failure(e, hidden))?;
    let router = Arc::new(router);
    // The verbs of the control socket wait for the commit.
    router.live.set_phase(Phase::Starting);
    with(slot, |u| u.router = Some(router.clone()));
    for (g, bound) in router.guests.iter().zip(prebound) {
        g.life.hand(bound);
    }
    set(Stage::Door);
    router
        .open_doors_at(opts.replace)
        .await
        .map_err(|(at, e)| endpoint_failure(Stage::Door, &at, e, hidden))?;
    set(Stage::Wire);
    let acks = router
        .open_guests_at(opts.replace)
        .map_err(|(at, e)| endpoint_failure(Stage::Wire, &at, e, hidden))?;
    set(Stage::Control);
    let mut control_listener = None;
    if let Some(control) = &config.control {
        let Ok(ProxyListen::Unix(path)) = ProxyListen::parse(control) else {
            let e = anyhow::anyhow!("control: give unix:/PATH");
            return Err(endpoint_failure(Stage::Control, control, e, hidden));
        };
        let shown = format!("unix:{}", path.display());
        let listener = crate::net::claim_socket_path(&path, opts.replace)
            .and_then(|()| {
                podnet_netns::listen::bind_private(&path)
                    .with_context(|| format!("control {shown}"))
                    .map_err(crate::net::bind_fault_unix(&path))
            })
            .map_err(|e| endpoint_failure(Stage::Control, &shown, e, hidden))?;
        println!("podnet: route  control {shown}");
        // The socket is bound now; it serves after the commit (a client
        // waits in its listen queue until then).
        control_listener = Some(listener);
    }
    // Each pump serves: its published listeners and its wire are in the
    // reactor.
    set(Stage::Wire);
    for (wire, ack) in acks {
        if ack.await.is_err() {
            let text = router
                .live
                .failure()
                .unwrap_or_else(|| "the pump ended before it served".into());
            return Err(StartFailure::new(
                Stage::Wire,
                wire,
                reason::REFUSED,
                69,
                &text,
                hidden,
            ));
        }
    }
    set(Stage::Kernel);
    let kernel_fail = |e: anyhow::Error| endpoint_failure(Stage::Kernel, "kernel", e, hidden);
    let plan = if let Some(section) = &config.kernel {
        use crate::exit::{Fault, ResultExt};
        let (section, line) = kernel::coexist::with_priority(section, &kernel::coexist::detect());
        if let Some(line) = line {
            println!("podnet: route  kernel  {line}");
        }
        let plan = kernel::Plan::new(&section)
            .fault(Fault::Config)
            .map_err(kernel_fail)?;
        Some(plan)
    } else {
        None
    };
    let watch = watch_kernel(config, plan.as_ref())
        .await
        .map_err(kernel_fail)?;
    if let Some(plan) = plan {
        let lock = kernel::coexist::namespace_lock().map_err(kernel_fail)?;
        // Arm the undo before the first write.
        with(slot, |u| u.kernel = Some((plan.clone(), lock)));
        apply_kernel(&plan).map_err(kernel_fail)?;
    }
    set(Stage::Ready);
    let identity = match identity {
        Some(task) => task.await.unwrap_or_default(),
        None => Identity::default(),
    };
    Ok(Made {
        router,
        control: control_listener,
        watch: Box::pin(watch),
        ready,
        identity,
        notices: Arc::new(Notices::new(opts.notify.clone())),
        state_dirs,
    })
}

/// The failure that a door or a guest reported before the commit.
pub(super) fn task_failure(text: &str, hidden: &[String]) -> StartFailure {
    let stage = match text.starts_with("the guest") {
        true => Stage::Wire,
        false => Stage::Door,
    };
    StartFailure::new(stage, "-", reason::REFUSED, 69, text, hidden)
}

impl Made {
    /// The commit: the commit point (`super::commit`) and the rename of
    /// the ready file, then the ready document of `--detach` and `--name`,
    /// then `READY=1`. "Ready" means that the start passed the commit point;
    /// a failure of a task after it ends the router that runs.
    async fn commit(
        mut self,
        undo: &mut Undo,
        config: &Config,
        opts: &Options,
        hidden: &[String],
    ) -> Result<Running, StartFailure> {
        let id = Arc::new(std::mem::take(&mut self.identity));
        if self.ready.is_some() && !id.complete() {
            return Err(StartFailure::new(
                Stage::Ready,
                format!("file:{}", opts.ready_file.as_deref().unwrap_or(std::path::Path::new("-")).display()),
                reason::UNWRITABLE,
                69,
                "the identity of the process is not whole (pid, boot_id, start_ticks, exe_sha256): /proc gives no answer, or the program cannot be read",
                &[],
            ));
        }
        let ctx = ready::Context {
            config: opts.config.clone(),
            control: config.control.clone(),
            state_dirs: self.state_dirs.clone(),
        };
        let router = self.router.clone();
        // One state for the ready file and for the writer that follows.
        let committed = router.status();
        let point = super::commit::Point {
            router: router.clone(),
            cancel: opts.cancel.clone(),
            deadline: opts.deadline,
            timeout: opts.start_timeout,
            hidden: hidden.to_vec(),
            before: opts.before_commit.clone(),
            after: opts.after_commit.clone(),
            no_writer: opts.no_writer,
        };
        let ready = self.ready.clone().map(|file| {
            let (doc, id, ctx) = (committed.clone(), id.clone(), ctx.clone());
            let make: super::commit::MakeDoc =
                Box::new(move |seq| ready::document(&doc, &id, &ctx, seq));
            (file, make)
        });
        point.pass(ready).await?;
        let updater = self.ready.clone().map(|file| {
            let last = steady(&committed["networks"]);
            updater(file, router.clone(), id.clone(), ctx, last)
        });
        let mut doc = start_doc(&router);
        doc["identity"] = match id.complete() {
            true => id.json(),
            false => serde_json::Value::Null,
        };
        let summary = format!(
            "{} guests, {} doors",
            router.guests.len(),
            router.doors.len()
        );
        undo.armed = false;
        let mut servers = std::mem::take(&mut undo.servers);
        router.live.set_phase(Phase::Open);
        if let Some(listener) = self.control.take() {
            servers.spawn(router.clone().serve_control(listener));
        }
        let running = Running {
            router,
            ready: self.ready.clone(),
            ready_doc: doc.clone(),
            servers,
            kernel: undo.kernel.take(),
            watch: Some(self.watch),
            updater,
            notices: self.notices,
            control: config.control.is_some(),
            stopped: false,
        };
        crate::detach::ready(doc);
        running.notices.ready(&summary);
        Ok(running)
    }
}

/// The state of the networks with no count of the tries: a network that stays
/// down does not write the ready file at each try.
fn steady(networks: &serde_json::Value) -> serde_json::Value {
    let mut networks = networks.clone();
    for row in networks.as_array_mut().into_iter().flatten() {
        if let Some(row) = row.as_object_mut() {
            row.remove("tries");
        }
    }
    networks
}

/// The writer of the ready file: after each change of the router, and each
/// 5 s when the state of a network changed. A write that fails tries again
/// at the next pass. When another file came to the path, the writer ends
/// and that file stays.
fn updater(
    file: Arc<ReadyFile>,
    router: Arc<Router>,
    id: Arc<Identity>,
    ctx: ready::Context,
    mut last: serde_json::Value,
) -> tokio::task::JoinHandle<()> {
    let changed = router.live.changed();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut due = false;
        loop {
            tokio::select! {
                _ = changed.notified() => due = true,
                _ = tick.tick() => {}
            }
            // A burst of changes gives one write.
            tokio::time::sleep(Duration::from_millis(50)).await;
            let status = router.status();
            if !due && steady(&status["networks"]) == last {
                continue;
            }
            let wrote = file.write(|seq| ready::document(&status, &id, &ctx, seq), || true);
            match wrote {
                Ok(()) => {
                    due = false;
                    last = steady(&status["networks"]);
                }
                Err(e) => {
                    eprintln!(
                        "podnet: route warning: cannot update {}: {}",
                        e.resource, e.detail
                    );
                    if file.lost() {
                        return;
                    }
                    due = true;
                }
            }
        }
    })
}

/// The status document with `listen` (the first door) and `listens` (each
/// door), as the other detached commands give them (GitHub #641).
pub fn with_listens(mut doc: serde_json::Value) -> serde_json::Value {
    let listens: Vec<serde_json::Value> = doc["doors"]
        .as_array()
        .map(|doors| doors.iter().map(|d| d["listen"].clone()).collect())
        .unwrap_or_default();
    if let Some(object) = doc.as_object_mut() {
        let first = listens.first().cloned().unwrap_or_default();
        object.insert("listen".into(), first);
        object.insert("listens".into(), listens.into());
    }
    doc
}

fn start_doc(router: &Router) -> serde_json::Value {
    with_listens(router.status())
}

/// The failure of `Router::up`: 78 for a network that the file or the
/// build cannot give, else 69.
fn network_failure(err: anyhow::Error, hidden: &[String]) -> StartFailure {
    if let Some(f) = super::fail::of(&err) {
        return f.clone();
    }
    let name = err
        .downcast_ref::<super::fail::NetworkAt>()
        .map_or("network:-".to_string(), |n| format!("network:{}", n.0));
    let (why, code) = match crate::exit::code_of(&err) {
        crate::exit::CONFIG => (reason::INVALID, crate::exit::CONFIG),
        _ => (reason::DOWN, crate::exit::UNAVAILABLE),
    };
    StartFailure::new(
        Stage::Network,
        name,
        why,
        code,
        &crate::exit::text(&err),
        hidden,
    )
}

/// The failure of a bind or of the kernel mode at `stage`.
fn endpoint_failure(
    stage: Stage,
    resource: &str,
    err: anyhow::Error,
    hidden: &[String],
) -> StartFailure {
    if let Some(f) = super::fail::of(&err) {
        return f.clone();
    }
    // The source of a `Faulted` skips its inner error: read that one too.
    let busy = |e: &(dyn std::error::Error + 'static)| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
    };
    let in_use = err.chain().any(|e| {
        busy(e)
            || e.downcast_ref::<crate::exit::Faulted>()
                .is_some_and(|f| f.inner().chain().any(busy))
    });
    // The claim of a socket path (`net::claim_socket_path`, as in
    // v0.4.0-beta.27): a socket that answers, or a file of another kind.
    let text = format!("{err:#}");
    let (why, code) = match crate::exit::code_of(&err) {
        crate::exit::CONFIG => (reason::INVALID, crate::exit::CONFIG),
        crate::exit::USAGE => (reason::NOT_A_SOCKET, crate::exit::USAGE),
        _ if in_use || text.contains("is served by another process") => {
            (reason::IN_USE, crate::exit::UNAVAILABLE)
        }
        _ => (reason::REFUSED, crate::exit::UNAVAILABLE),
    };
    StartFailure::new(stage, resource, why, code, &text, hidden)
}

/// Write the kernel mode of `plan` (T-119).
fn apply_kernel(plan: &kernel::Plan) -> Result<()> {
    use crate::exit::{Fault, ResultExt};
    kernel::apply(plan, None).fault(Fault::Unavailable)?;
    match kernel::coexist::remove_left_rules(plan) {
        Ok(left) => {
            let list = |all: &[u32]| all.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
            if !left.removed.is_empty() {
                println!(
                    "podnet: route  kernel  removed the rules {} of an earlier router that did not stop",
                    list(&left.removed)
                );
            }
            if !left.live.is_empty() {
                eprintln!(
                    "podnet: route  kernel  another router runs in this network namespace with the same tables (its rules start at {}): run one kernel mode for each network namespace",
                    list(&left.live)
                );
            }
            if let Some(e) = left.failed {
                eprintln!("podnet: route  kernel  the rules of an earlier router: {e:#}");
            }
        }
        Err(e) => eprintln!("podnet: route  kernel  the rules of an earlier router: {e:#}"),
    }
    println!(
        "podnet: route  kernel  {} WANs, aggregate table {}",
        plan.wans.len(),
        plan.aggregate
    );
    let g = plan.guard;
    let on = |b: bool| if b { "on" } else { "off" };
    println!(
        "podnet: route  kernel  masquerade {}, mss clamp {}, kill switch {}, per-device rp_filter 0 {}",
        on(g.masquerade),
        on(g.mss_clamp),
        on(g.kill_switch),
        on(g.rp_filter)
    );
    Ok(())
}

/// The keeper of the kernel mode: it writes the plan again when another
/// program deletes a rule or a route (GitHub #1005), and, with a `health`
/// section, probes the WANs (T-120): each WAN that fails its probe leaves
/// the aggregate route. With no kernel section, it never ends.
async fn watch_kernel(
    config: &Config,
    plan: Option<&kernel::Plan>,
) -> Result<impl Future<Output = Result<()>> + Send + 'static> {
    use crate::exit::{Fault, ResultExt};
    use kernel::{keep, watch};
    let probe = match (plan, &config.health) {
        (Some(plan), Some(health)) => {
            let target = watch::resolve_target(&health.target)
                .await
                .fault(Fault::Unavailable)?;
            let thresholds = health.thresholds().fault(Fault::Config)?;
            let probe =
                watch::Watch::new(plan.clone(), target, thresholds).fault(Fault::Unavailable)?;
            println!(
                "podnet: route  kernel  probe {target} through each WAN, each {} s",
                thresholds.interval.as_secs()
            );
            Some(probe)
        }
        _ => None,
    };
    let plan = plan.cloned();
    Ok(async move {
        match plan {
            Some(plan) => keep::run(plan, probe).await,
            None => std::future::pending().await,
        }
    })
}
