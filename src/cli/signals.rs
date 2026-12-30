//! The stop signals of the commands (SIGINT, SIGTERM, SIGHUP) and the waits
//! that end at a stop signal or at the end of `--run-for`.

use std::time::Duration;

/// The stop request: false until SIGINT, SIGTERM or SIGHUP comes.
static STOP: std::sync::OnceLock<tokio::sync::watch::Receiver<bool>> = std::sync::OnceLock::new();

/// The start of the command: `--run-for` counts from it (T-739).
static COMMAND_START: std::sync::OnceLock<tokio::time::Instant> = std::sync::OnceLock::new();

/// Set by the start guard of a server command ([`begin_start`]): a stop
/// signal during the start is a clean stop (T-740).
static STARTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The start of the command (the start of the runtime).
pub(crate) fn command_start() -> tokio::time::Instant {
    *COMMAND_START.get_or_init(tokio::time::Instant::now)
}

/// From now on, a stop signal is in the stop request also before the
/// ready of the command: the start guard of a server command ends the
/// start cleanly (T-740, GitHub #880).
pub(crate) fn begin_start() {
    install_signals();
    STARTING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// The stop request (false until a stop signal).
pub(crate) fn stop_request() -> tokio::sync::watch::Receiver<bool> {
    install_signals();
    STOP.get().expect("installed").clone()
}

/// Whether the command takes SIGHUP as a stop: not in a detached instance,
/// and not when the parent ignored it (`nohup`).
pub(crate) fn takes_hangup() -> bool {
    !podnet::detach::is_child() && !signal_ignored(libc::SIGHUP)
}

/// Whether the action of `signal` is SIG_IGN (`nohup` gives it for SIGHUP).
fn signal_ignored(signal: libc::c_int) -> bool {
    // SAFETY: sigaction() with no new action only reads the old action.
    unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &mut old) == 0
            && old.sa_sigaction == libc::SIG_IGN
    }
}

/// Record a stop of the router even if the runtime never polls its streams.
pub(crate) fn install_command_signals(route_start: bool, install_runtime: impl FnOnce()) {
    if route_start {
        podnet::router::life::watchdog::install(takes_hangup());
    }
    install_runtime();
}

/// At the start of the runtime: take SIGINT, SIGTERM and SIGHUP (issue
/// 91). In a server command (from the start of its start guard, T-740),
/// and after the ready of a command (or its first wait), each is in the
/// stop request, also when it comes between two waits. Before, and in a
/// command that does not wait, each has the default action. A second
/// signal during the shutdown also has the default action. SIGHUP stays ignored in a detached instance
/// and when the parent ignored it (`nohup`).
pub(crate) fn install_signals() {
    use tokio::signal::unix::{signal, SignalKind};
    command_start();
    STOP.get_or_init(|| {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let mut kinds = vec![
            (SignalKind::interrupt(), libc::SIGINT, "SIGINT"),
            (SignalKind::terminate(), libc::SIGTERM, "SIGTERM"),
        ];
        if takes_hangup() {
            kinds.push((SignalKind::hangup(), libc::SIGHUP, "SIGHUP"));
        }
        let tx = std::sync::Arc::new(tx);
        for (kind, number, name) in kinds {
            match signal(kind) {
                Ok(mut stream) => {
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        while stream.recv().await.is_some() {
                            // No command waits, or the second signal
                            // during the shutdown: the default action.
                            let taken = podnet::detach::stop_armed()
                                || STARTING.load(std::sync::atomic::Ordering::SeqCst);
                            if !taken || *tx.borrow() {
                                if let Some(last_words) = LAST_WORDS.get() {
                                    // The same signal again ends it now.
                                    tokio::select! {
                                        () = last_words() => {}
                                        _ = stream.recv() => {}
                                    }
                                }
                                // T-906: a pod can run since the signal came.
                                // The gate stays closed until the end.
                                let Some(_gate) = podnet_netns::pass_stop(number) else {
                                    continue;
                                };
                                // SAFETY: signal() and raise() with a
                                // valid signal number.
                                unsafe {
                                    libc::signal(number, libc::SIG_DFL);
                                    libc::raise(number);
                                    // Issue 208: PID 1 of a namespace (a
                                    // container with no init) drops a
                                    // signal with the default action, and
                                    // raise returns. Exit as a shell does.
                                    libc::_exit(128 + number);
                                }
                            }
                            // Issue 861: the stop request first, then
                            // the log line. A log line that fails cannot
                            // lose the stop.
                            let _ = tx.send(true);
                            if number == libc::SIGINT {
                                tracing::info!("Ctrl-C: stopping");
                            } else {
                                tracing::info!("{name}: stopping");
                            }
                        }
                    });
                }
                Err(err) => tracing::warn!("{name}: cannot take the signal ({err})"),
            }
        }
        rx
    });
}

/// What a command does before the default action of a stop signal ends it.
type LastWords = Box<dyn Fn() -> futures::future::BoxFuture<'static, ()> + Send + Sync>;
static LAST_WORDS: std::sync::OnceLock<LastWords> = std::sync::OnceLock::new();

/// Run `words` before the default action of a stop signal: the command has no
/// clean stop of its own, and its exit status stays the one of the signal.
/// `words` must end soon.
pub(crate) fn before_the_signal(words: LastWords) {
    install_signals();
    let _ = LAST_WORDS.set(words);
}

/// Ready on SIGINT (Ctrl-C), SIGTERM (systemd, Docker, Kubernetes, podnet
/// stop) or SIGHUP (the terminal closed): each starts the same clean
/// shutdown, and the exit code is 0. A detached instance ignores SIGHUP.
/// A signal that came before this call is not lost.
pub(crate) async fn shutdown_signal() -> std::io::Result<()> {
    install_signals();
    podnet::detach::arm_stop();
    let mut rx = STOP.get().expect("installed").clone();
    let _ = rx.wait_for(|stop| *stop).await;
    Ok(())
}

/// The stop request of a command that waits but serves nothing (`bench`,
/// GitHub #925): from now on each stop signal is in the request, with its
/// log line, in place of the default action.
pub(crate) fn armed_stop() -> tokio::sync::watch::Receiver<bool> {
    install_signals();
    podnet::detach::arm_stop();
    STOP.get().expect("installed").clone()
}

/// Ready `run_for` seconds after the start of the command (when given,
/// T-739), or on a stop signal. The end of `run_for` is a planned end
/// (issue 195).
pub(crate) async fn sleep_or_signal(run_for: Option<u64>) {
    match run_for {
        Some(secs) => {
            tokio::select! {
                _ = tokio::time::sleep_until(command_start() + Duration::from_secs(secs)) => {
                    // A planned end is not silent (live 44105534873: the proxy
                    // ended at its --run-for, and its log said nothing).
                    tracing::info!("--run-for {secs} s ended: the command stops");
                    podnet::detach::planned_end();
                }
                _ = shutdown_signal() => {}
            }
        }
        None => {
            let _ = shutdown_signal().await;
        }
    }
}

/// The deadline of `--run-for` (issue 179): from the start of the command
/// (T-739), not from the end of its start.
pub(crate) fn deadline_of(run_for: Option<u64>) -> Option<tokio::time::Instant> {
    run_for.map(|s| command_start() + Duration::from_secs(s))
}

/// Ready at `deadline`, never with none.
pub(crate) async fn sleep_until_opt(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending::<()>().await,
    }
}

/// `Some(out)` when `work` ends; `None` when a stop signal comes first
/// (issue 101: the verify after the ready line can be stopped cleanly), or
/// at `deadline` (issue 179: `--run-for` during the verify; a planned end).
pub(crate) async fn until_stop_or<T>(
    deadline: Option<tokio::time::Instant>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _ = shutdown_signal() => None,
        _ = sleep_until_opt(deadline) => {
            podnet::detach::planned_end();
            None
        }
        out = work => Some(out),
    }
}
