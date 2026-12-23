#[allow(unused_imports)]
use crate::prelude::*;

mod accept;
mod filter;
mod mem;
mod notif;
mod send;

pub(crate) use accept::*;
pub(crate) use filter::*;
pub(crate) use mem::*;
pub(crate) use notif::*;
pub(crate) use send::*;

// ── seccomp user-notification backend ───────────────────────────────────────
//
// Where a network namespace is denied, a seccomp filter that returns
// `SECCOMP_RET_USER_NOTIF` still lets a supervisor mediate syscalls without any
// `LD_PRELOAD`. This backend intercepts `socket(2)` and hands the child a
// socketpair end with `SECCOMP_IOCTL_NOTIF_ADDFD`; the child's own `connect(2)`
// is then answered by the supervisor, which dials the proxy and splices. Only
// `socket` and `connect` need emulating for TCP, because the socketpair carries
// the bytes natively. UDP port 53 is answered from the fake-IP pool, and so
// is a TCP connect to port 53 (DNS over TCP, T-383).

/// Find `name` as `execvp` does: a name with a `/` is used as it is; another
/// name is looked up in the directories of `PATH`.
pub(crate) fn resolve_program(name: &str) -> Result<std::path::PathBuf> {
    let path = std::env::var_os("PATH");
    Ok(pod_hold::spawn::resolve(name, path.as_deref())?)
}

pub(crate) enum Sock {
    Stream {
        pair: tokio::net::UnixStream,
        bound: Option<(IpAddr, u16)>,
        /// The family is `AF_INET6` (T-223: the address of `listen` with no `bind`).
        v6: bool,
        inbound: Option<Inbound>,
        /// The pending error of the socket (`SO_ERROR`): the errno of the
        /// last failed connect, 0 when none. A read of `SO_ERROR` clears it.
        error: i32,
        options: crate::sockopt::Options,
    },
    /// A connected TCP socket (T-063): a relay, or the program (T-065), has it.
    Connected(crate::sockopt::Connected),
    /// A UDP socket (`src/udp.rs`).
    Datagram(crate::udp::Udp),
    /// An ICMP datagram socket (T-066): the pod answers an echo to its gateway.
    Icmp(crate::icmp::Icmp),
    /// T-456: a TCP socket of the kernel, before its `connect`, where the pod
    /// cannot write the memory of the program. The kernel answers each call
    /// on it (socket options, `bind`, the names); a `connect` that does not
    /// go to the loopback gets the socket pair of the pod in its place.
    Kernel { v6: bool },
}

pub(crate) fn run_seccomp(args: Args) -> Result<i32> {
    if args.proxies.is_empty() {
        bail!("the seccomp backend needs -x (there is no direct mode)");
    }
    let verbose = args.verbose;
    crate::inbound::set_end_dir(&args.inbound_dir);
    crate::outlive::split(verbose, |reporter| supervise_pod(args, reporter))
}

/// Start the program under the filter and supervise it. With a front
/// ([`crate::outlive::Reporter::outlives`]), the supervisor reaps each
/// orphan of the pod and stays until no task uses the filter (T-107).
fn supervise_pod(args: Args, reporter: crate::outlive::Reporter) -> Result<i32> {
    if reporter.outlives() {
        crate::outlive::become_subreaper()?;
    }
    // Issue 306: the inbound directory is private before the program runs.
    crate::listen::private_dir(&args.inbound_dir)?;
    // COORD-142 of podrunner: a socket of a pod that ended with no cleanup
    // goes now.
    crate::inbound::remove_stale_inbound(&args.inbound_dir);
    // T-110: the directory of the session is private too.
    if let Some(dir) = args.dns_state.as_deref().and_then(std::path::Path::parent) {
        crate::listen::private_dir(dir)?;
    }
    // pod-hold starts the program under the filter: a helper thread
    // installs it and forks, so the threads of the supervisor have no
    // filter, and the child allocates nothing after the fork.
    let program = args.program.clone();
    // execv does not search PATH: find the program here.
    let resolved = resolve_program(&program[0])?;
    let mut env = crate::child_env(args.keep_proxy_env);
    crate::with_single_request(&mut env);
    crate::with_dns_over_tcp(&mut env);
    let program = pod_hold::spawn::Program::with_env(&resolved, &program, env)?;
    // GitHub #980: a filter that the host refuses gets the cause and the
    // next step, not the bare errno.
    crate::child_stop::starting(crate::child_stop::First::Program);
    let started =
        pod_hold::spawn::start(program, &crate::seccomp::calls(args.allow_raw)).map_err(|e| {
            crate::child_stop::forked(-1);
            let text = format!("{e:#}");
            match crate::canrun::seccomp_start_line(args.netns_refused.as_deref(), &text) {
                Some(line) => anyhow::anyhow!(line),
                None => anyhow::Error::from(e),
            }
        })?;
    let (lfd, pid) = (
        std::os::fd::IntoRawFd::into_raw_fd(started.listener),
        started.pid,
    );
    crate::child_stop::forked(pid);
    crate::child_stop::settled(pid);
    // T-517: a stop signal to the back goes to the program.
    if reporter.outlives() {
        crate::stop::forward_to(pid);
    }
    // T-181: the program has its own limit now; the supervisor takes the
    // hard limit, and the budget of tracked sockets follows it.
    crate::fdtable::raise_nofile();
    let derived = crate::fdtable::derived_ceiling(crate::fdtable::nofile().0);
    let budget = args.flow_budget.unwrap_or(derived);
    if budget > derived {
        crate::warn(&format!(
            "warning: --flow-budget {budget} is above {derived}, the budget that RLIMIT_NOFILE permits; a socket pair can fail"
        ));
    }
    crate::fdtable::set_ceiling(budget);
    crate::connect::set_loopback_rules(args.loopback_rules);
    crate::socket::set_allow_raw(args.allow_raw);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let inbound_dir = args.inbound_dir.clone();
    let ended = runtime.block_on(supervise_seccomp(
        lfd,
        (pid, reporter),
        args.proxies,
        args.rules,
        args.maps,
        args.verbose,
        (args.inbound_dir, args.dns_state),
    ));
    // COORD-142 of podrunner: the sockets of this pod, and the directory
    // when no other pod has a socket in it.
    crate::inbound::remove_inbound(&inbound_dir);
    ended
}

pub(crate) async fn supervise_seccomp(
    lfd: RawFd,
    (pid, reporter): (i32, crate::outlive::Reporter),
    proxies: Vec<Proxy>,
    rules: Vec<Rule>,
    maps: Vec<(String, IpAddr)>,
    verbose: bool,
    (inbound_dir, dns_state): (std::path::PathBuf, Option<std::path::PathBuf>),
) -> Result<i32> {
    // The listener of pod-hold takes each notification when poll(2) reports
    // it: the loop sleeps on readiness, and the shutdown flag is observed.
    // SAFETY: dup of the open notification descriptor.
    let copy = unsafe { libc::dup(lfd) };
    if copy < 0 {
        bail!("dup: {}", std::io::Error::last_os_error());
    }
    // SAFETY: a new descriptor that nothing else owns.
    let copy = unsafe { OwnedFd::from_raw_fd(copy) };
    let listener = pod_hold::listen::Listener::new(copy, crate::seccomp::mem_access())?;

    let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first = Arc::new(std::sync::Mutex::new(None));
    tokio::spawn(watch_children(
        (pid, lfd),
        reporter,
        shutdown.clone(),
        first.clone(),
        verbose,
    ));

    let mut map = crate::fdtable::Table::new(pid, crate::fdtable::ceiling());
    let mut dns = FakeDns::new();
    let mut dials = crate::connect::Dials::new();
    // T-383: the queries of the DNS connections of the program.
    let mut dns_tcp = crate::dnstcp::Queries::new();
    let (writes_tx, mut writes) = tokio::sync::mpsc::channel(crate::udp::WRITES);
    let route = crate::connect::Route {
        proxies: &proxies,
        rules: &rules,
        inbound_dir: &inbound_dir,
        dns_tcp: dns_tcp.asker(),
        verbose,
    };
    let egress = crate::udp::Egress {
        proxies: &proxies,
        rules: &rules,
        verbose,
    };
    dns.v6 = true;
    dns.shared = dns_state;
    for (name, ip) in &maps {
        dns.pin(name, *ip);
    }

    while !shutdown.load(std::sync::atomic::Ordering::Relaxed) {
        // T-067: a dial that ended gets its answer here.
        let n = tokio::select! {
            n = listener.recv() => match n {
                Some(n) => n,
                // No task uses the filter any more.
                None => break,
            },
            Some(done) = dials.next() => {
                crate::connect::finish(lfd, done, &mut map, &mut dials, verbose);
                continue;
            }
            // T-143: a datagram that the program wrote with `write(2)`.
            Some(written) = writes.recv() => {
                crate::udp::relay_written(&mut map, written, &mut dns, &egress).await;
                continue;
            }
            // T-383: a query of a DNS connection of the program.
            Some(query) = dns_tcp.next() => {
                query.answer(&mut dns);
                continue;
            }
            _ = tokio::time::sleep(Duration::from_millis(50)) => continue,
        };
        let id = n.id;
        let nr = n.nr;
        let a = n.args;
        // T-064: the entry of a socket follows the socket, not the number.
        let key = match nr == libc::SYS_socket as i32 {
            true => 0,
            false => map.key_of(n.pid, a[0] as i32),
        };
        // pod-hold opened the memory of the task that made this call, and
        // checked with NOTIF_ID_VALID after the open that the task waits.
        crate::seccomp::note_task(n.pid, n.memory.writable());
        let (mem, mem_writable) = (n.memory.raw(), n.memory.writable());
        let req_pid = n.pid;

        // T-456: the kernel answers each call on a kernel socket but `connect`
        // and `listen`. A kernel socket is a real TCP socket of the host, so a
        // continued `listen` opens a host port; an unbound `listen` also makes
        // the kernel autobind a wildcard address, which no earlier hook sees.
        // `handle_listen` refuses it.
        if nr != libc::SYS_connect as i32
            && nr != libc::SYS_listen as i32
            && matches!(map.get(&key), Some(Sock::Kernel { .. }))
        {
            if let Err(e) = notif_continue(lfd, id) {
                if verbose {
                    crate::log::warn(&format!("notif {nr}: {e:#}"));
                }
            }
            continue;
        }
        let call = (nr, a, req_pid, (mem, mem_writable));
        let tcp = crate::tcp::handle(lfd, id, call, (&mut map, key), &mut dials);
        let icmp = crate::icmp::handle(lfd, id, nr, a, (mem, mem_writable), (&mut map, key));
        let outcome = if let Some(outcome) = tcp {
            outcome
        } else if let Some(outcome) = icmp.await {
            outcome
        } else if nr == libc::SYS_socket as i32 {
            crate::socket::handle_socket(lfd, id, a, &mut map, (&writes_tx, mem_writable), verbose)
        } else if nr == libc::SYS_connect as i32 {
            let entry = (&mut *map, key, req_pid);
            let mem = (mem, mem_writable);
            crate::connect::handle_connect(lfd, id, a, mem, entry, &mut dns, &mut dials, &route)
        } else if nr == libc::SYS_sendto as i32 {
            handle_sendto(lfd, id, a, mem, (&mut map, key), &mut dns, &egress).await
        } else if nr == libc::SYS_sendmsg as i32 {
            handle_sendmsg(lfd, id, a, mem, (&mut map, key), &mut dns, &egress).await
        } else if nr == libc::SYS_sendmmsg as i32 {
            handle_sendmmsg(
                lfd,
                id,
                a,
                (mem, mem_writable),
                (&mut map, key),
                &mut dns,
                &egress,
            )
            .await
        } else if nr == libc::SYS_setsockopt as i32 {
            crate::sockopt::handle_setsockopt(lfd, id, a, mem, (&mut map, key), verbose)
        } else if nr == libc::SYS_getsockopt as i32 {
            crate::sockopt::handle_getsockopt(lfd, id, a, mem, mem_writable, (&mut map, key))
        } else if nr == libc::SYS_close as i32 {
            // Drop the entry when the last copy of the socket closes.
            crate::fdtable::handle_close(lfd, id, a[0] as i32, key, req_pid, &mut map)
        } else if nr == libc::SYS_io_uring_setup as i32 {
            // io_uring submits network operations without the intercepted
            // syscalls, which would bypass this filter entirely. Refuse it.
            notif_respond(lfd, id, -1, libc::EPERM)
        } else if nr == libc::SYS_bind as i32 {
            crate::sockopt::handle_bind(lfd, id, a, mem, (&mut map, key))
        } else if nr == libc::SYS_listen as i32 {
            handle_listen(lfd, id, a, (&mut map, key), &inbound_dir, req_pid).await
        } else if nr == SYS_ACCEPT as i32 || nr == libc::SYS_accept4 as i32 {
            handle_accept(
                lfd,
                id,
                a,
                (&mut map, key),
                nr == libc::SYS_accept4 as i32,
                (req_pid, verbose),
            )
            .await
        } else if crate::inbox::is_recv(nr) {
            crate::inbox::handle_recv(lfd, id, a, (mem, mem_writable), &map, key, nr, req_pid)
        } else if nr == libc::SYS_getsockname as i32 || nr == libc::SYS_getpeername as i32 {
            let peer = nr == libc::SYS_getpeername as i32;
            crate::sockopt::handle_sockname(lfd, id, a, mem, mem_writable, (&mut map, key), peer)
        } else {
            notif_continue(lfd, id)
        };
        if let Err(e) = outcome {
            if verbose {
                crate::log::warn(&format!("notif {nr}: {e:#}"));
            }
            crate::fdtable::refuse(crate::fdtable::Refusal::Other, "a call", verbose);
            // A handler that fails before it answers must not leave the child
            // blocked. If the handler answered already, the kernel refuses
            // this second answer with ENOENT, which is correct.
            let errno = if nr == libc::SYS_connect as i32 {
                libc::ECONNREFUSED
            } else {
                libc::EIO
            };
            let _ = notif_respond(lfd, id, -1, errno);
        }
    }

    // The child can exit while a relay still carries its last bytes (a server
    // that writes a reply and exits). Let the relays finish, for a short time.
    // The UDP relays of the program stop now (T-142).
    map.retain(|_, sock| !matches!(sock, Sock::Datagram(_)));
    drain_relays(RELAY_DRAIN).await;

    // The watcher reaps the first program; wait for its status.
    loop {
        if let Some(status) = *first.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(crate::outlive::exit_code(status));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Reap the first program `pid`, and put its status in `first`. Set
/// `shutdown` when the pod ends: at the exit of the first program when no
/// other task uses the filter `lfd` (or with no front), else when no child
/// is left. With a front, reap each orphan of the pod, and give the code
/// of the first program to the front at once (T-107).
async fn watch_children(
    (pid, lfd): (i32, RawFd),
    reporter: crate::outlive::Reporter,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    first: Arc<std::sync::Mutex<Option<i32>>>,
    verbose: bool,
) {
    use std::sync::atomic::Ordering;
    let outlives = reporter.outlives();
    let target = if outlives { -1 } else { pid };
    let mut reaped = false;
    loop {
        let mut status = 0;
        let r = crate::child_stop::waitpid(target, &mut status, libc::WNOHANG);
        if r == pid {
            reaped = true;
            // T-517: the id of the program can belong to another process now.
            crate::stop::forget_child();
            *first.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
            if !outlives || pod_hold::listen::filter_unused(lfd) {
                shutdown.store(true, Ordering::Relaxed);
                return;
            }
            let code = crate::outlive::exit_code(status);
            if verbose {
                crate::log::info(&format!(
                    "the program exited {code}; the pod stays while its other processes live"
                ));
            }
            reporter.report(code, verbose);
            continue;
        }
        if r > 0 {
            continue; // an orphan of the pod
        }
        if r < 0 && reaped {
            shutdown.store(true, Ordering::Relaxed);
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The number of byte relays that are in progress.
static ACTIVE_RELAYS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The longest time to wait for relays after the child exits.
pub(crate) const RELAY_DRAIN: Duration = Duration::from_secs(3);

/// Spawn a relay task and count it until it ends.
pub(crate) fn spawn_relay<F>(relay: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    use std::sync::atomic::Ordering;
    ACTIVE_RELAYS.fetch_add(1, Ordering::SeqCst);
    tokio::spawn(async move {
        relay.await;
        ACTIVE_RELAYS.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Wait until no relay is in progress, or until `limit` elapses.
pub(crate) async fn drain_relays(limit: Duration) {
    let deadline = tokio::time::Instant::now() + limit;
    while ACTIVE_RELAYS.load(std::sync::atomic::Ordering::SeqCst) > 0
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Above this many tracked descriptors the child is refused more, so a program
/// that leaks sockets cannot grow the supervisor without bound.
pub(crate) const MAX_TRACKED_FDS: usize = 4096;
