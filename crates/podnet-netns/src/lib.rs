//! podnet-netns: run a program with all its network traffic sent through a
//! SOCKS5 or HTTP proxy. No `LD_PRELOAD` is necessary.
//!
//! The kernel enforces the redirection, so static binaries, Go binaries and
//! programs that do not use libc `connect(3)` get the same treatment.
//!
//! Three backends are available:
//!
//! * `netns`: the child gets a new user and network namespace. A TUN device is
//!   its only interface (a veth pair when the namespace cannot open
//!   `/dev/net/tun`). A `smoltcp` stack on the host side sends each flow to
//!   the upstream proxy. This backend needs unprivileged user namespaces.
//! * `netns-kernel` (opt in; `auto` does not take it): the same namespace,
//!   with `nat OUTPUT REDIRECT` rules of the kernel as the data plane. The
//!   parent serves the listeners that the child made in the namespace. No
//!   TUN and no `smoltcp`. See `kernel`.
//! * `seccomp`: a `SECCOMP_RET_USER_NOTIF` filter stops the socket system
//!   calls of the child. The supervisor answers them and gives the child
//!   connected descriptors with `SECCOMP_IOCTL_NOTIF_ADDFD`. This backend needs
//!   only seccomp.
//!
//! ```text
//!   podnet pod [OPTIONS] -- PROGRAM
//!     |
//!     +- child:  namespace or seccomp filter, then exec PROGRAM
//!     |
//!     +- parent: fake-IP DNS, routing rules, SOCKS5/HTTP/tailnet upstream
//! ```
//!
//! The library also gives the parts that other programs use: the upstream
//! client ([`upstream`]), the proxy server codec ([`socks`]), the DNS codec
//! ([`dns`]), listen addresses ([`listen`]) and the tailnet dialer
//! ([`tailscale`]).
//!
//! Use [`main_with_args`] to run the full command line from another program.

pub mod dns;
pub mod door;
pub mod flows;
pub mod fuzzing;
pub mod host;
pub mod join;
pub mod listen;
pub mod opening;
pub mod raw;
pub mod rules;
pub mod socks;
pub mod tailscale;
pub mod upstream;

mod canrun;
mod child_stop;
mod cli;
mod connect;
mod dgram;
mod dnstcp;
mod doctor;
pub mod fakedns;
mod fdtable;
mod flowlog;
mod frontdoor;
mod handoff;
mod icmp;
mod inbound;
mod inbox;
mod kernel;
mod kernel_serve;
mod learn;
mod log;
mod netns;
mod nfnl;
mod nfprobe;
mod nfrules;
mod notice;
mod outlive;
mod program;
mod recvmmsg;
mod report;
mod seccomp;
mod socket;
mod sockopt;
mod stop;
mod tcp;
mod udp;

pub use child_stop::{end_if_stopped, pass_stop, take_stops};
pub use cli::{set_program_name, set_version_line, usage, usage_for};
pub use listen::ProxyListen;
pub use log::{log_json, set_log_json};
pub use upstream::{Net, Proxy, ProxyKind, Rule, RuleAction, RuleMatch, Upstream};

/// The common imports of the internal modules.
#[allow(unused_imports)]
mod prelude {
    pub(crate) use std::collections::{HashMap, VecDeque};
    pub(crate) use std::ffi::CString;
    pub(crate) use std::io::Write;
    pub(crate) use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    pub(crate) use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    pub(crate) use std::sync::Arc;
    pub(crate) use std::time::Duration;

    pub(crate) use anyhow::{bail, Context, Result};

    pub(crate) use crate::upstream::{
        connect_upstream, connect_upstream_async, dial_proxy, select_chain, socks5_udp_associate,
        within_timeout, Proxy, ProxyKind, Rule, RuleMatch, Upstream,
    };

    pub(crate) use crate::cli::*;
    pub(crate) use crate::dgram::*;
    pub(crate) use crate::doctor::*;
    pub(crate) use crate::fakedns::*;
    pub(crate) use crate::fdtable::Key;
    pub(crate) use crate::frontdoor::*;
    pub(crate) use crate::netns::*;
    pub(crate) use crate::seccomp::*;
}

#[allow(unused_imports)]
use prelude::*;

/// Register a copy (`dup`) of `fd` with the tokio reactor, for readable
/// events. The copy is closed when the `AsyncFd` is dropped; `fd` stays open.
pub(crate) fn readable_copy(fd: RawFd) -> std::io::Result<tokio::io::unix::AsyncFd<OwnedFd>> {
    let copy = unsafe { libc::dup(fd) };
    if copy < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `copy` is a new open descriptor that nothing else owns.
    let owned = unsafe { OwnedFd::from_raw_fd(copy) };
    // SAFETY: the OwnedFd holds `copy` open and returns it from as_raw_fd
    // until the AsyncFd drops it.
    unsafe {
        tokio::io::unix::AsyncFd::register_with_interest(owned, tokio::io::Interest::READABLE)
    }
    .map_err(std::io::Error::from)
}

/// The exit code of a usage error (sysexits `EX_USAGE`).
pub const USAGE: i32 = 64;

/// The exit code of a listener that cannot bind (sysexits `EX_UNAVAILABLE`).
pub const UNAVAILABLE: i32 = 69;

/// The exit code of a configuration that cannot be used (sysexits
/// `EX_CONFIG`): the TLS roots of an `https://` upstream (T-643).
pub const CONFIG: i32 = 78;

/// Run the command line of `podnet pod` with `argv` (without the program name).
/// Return the exit status.
pub fn main_with_args(argv: &[String]) -> i32 {
    let args = match parse_args(argv) {
        Ok(a) => a,
        Err(e) => {
            crate::log::write_exit(USAGE, &format!("{e:#}"));
            return USAGE;
        }
    };
    if args.doctor {
        return doctor(args.doctor_json);
    }
    let report = match report::Report::begin(args.report.clone()) {
        Ok(r) => r,
        Err(e) => {
            crate::log::write_exit(USAGE, &format!("{e:#}"));
            return USAGE;
        }
    };
    let code = run_args(args, &report);
    report.finish(code);
    code
}

/// The run of [`main_with_args`] after the parse: each failure goes into
/// `report`.
fn run_args(args: Args, report: &report::Report) -> i32 {
    if let Some(path) = &args.flow_log {
        if let Err(e) = flowlog::open(path) {
            return report.fail(USAGE, &format!("{e:#}"));
        }
    }
    let learned = match &args.learned {
        Some(Learned::Learn(path)) => learn::learn(path),
        Some(Learned::Enforce(path)) => learn::enforce(path),
        None => Ok(()),
    };
    if let Err(e) = learned {
        return report.fail(USAGE, &format!("{e:#}"));
    }
    // T-643: the roots of an https:// upstream load before the run.
    let rule_hops = args.rules.iter().filter_map(|rule| match &rule.action {
        rules::RuleAction::Proxy(proxy) => Some(proxy),
        rules::RuleAction::Reject => None,
    });
    if let Err(e) = upstream::check_tls(args.proxies.iter().chain(rule_hops)) {
        return report.fail(CONFIG, &format!("{e:#}"));
    }
    if args.serve.is_some() {
        if args.proxies.is_empty() {
            return report.fail(USAGE, "--serve needs at least one -x upstream");
        }
        let listen = args.serve.clone().unwrap();
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => return report.fail(EXIT_NO_BACKEND, &format!("{e:#}")),
        };
        let outcome = runtime.block_on(serve_front_door(
            listen,
            args.proxies.clone(),
            args.rules.clone(),
            args.verbose,
            args.early_reply,
        ));
        match outcome {
            Ok(()) => return 0,
            // GitHub #717: a refused bind is not a host with no backend.
            Err(e) if e.is::<frontdoor::BindRefused>() => {
                return report.fail(UNAVAILABLE, &format!("{e}"))
            }
            Err(e) => return report.fail(EXIT_NO_BACKEND, &format!("{e:#}")),
        }
    }
    // Issue 95: no -x and no proxy variable is a usage mistake (exit 64),
    // not a host that has no backend (exit 3). GitHub #876 (T-736): a rule
    // does not make an upstream; only --default-action reject leaves no
    // target for the -x chain.
    if rules::lacks_upstream(&args.proxies, &args.rules) {
        let mut line =
            "no proxy: give -x PROXY, or set ALL_PROXY, HTTPS_PROXY or HTTP_PROXY".to_string();
        if !args.rules.is_empty() {
            line.push_str(
                "; a target that no -r rule matches takes the -x chain (--default-action reject refuses it)",
            );
        }
        return report.fail(USAGE, &line);
    }
    // T-516: a program that cannot run gets one line and exit 3 on each
    // backend (pod-hold exits 127 with no line).
    if let Some(name) = args.program.first() {
        let path = std::env::var_os("PATH");
        if let Err(e) = program::can_run(name, path.as_deref()) {
            return report.fail(EXIT_NO_BACKEND, &format!("{e:#}"));
        }
    }
    warn_unreachable(&args.proxies, args.backend == BackendKind::NetnsKernel);
    // Inbound listeners exist on the seccomp backend only (issue 69).
    if args.inbound_dir_given
        && matches!(args.backend, BackendKind::Netns | BackendKind::NetnsKernel)
    {
        return report.fail(USAGE, "--inbound-dir works with --backend seccomp only");
    }
    let warn_inbound = |backend: &str| {
        if args.inbound_dir_given {
            warn(&format!(
                "warning: the {backend} backend has no inbound listeners; --inbound-dir is not used (give --backend seccomp)"
            ));
        }
    };
    let name_backend = args.name_backend;
    let netns = |args: Args, reason: &str| {
        name_the_backend(name_backend, BackendKind::Netns, reason, true);
        report.backend(BackendKind::Netns, reason);
        run(args)
    };
    // T-153: opt in only. `auto` never takes it: the flow table of the netns
    // backend stays the default.
    let netns_kernel = |args: Args, reason: &str| {
        // GitHub #713: it works only where the netns backend works.
        if let Err(no) = canrun::netns_probe() {
            bail!("{}", no.line("netns-kernel"));
        }
        let probe = nfprobe::probe_netfilter();
        if !probe.ok {
            bail!(
                "the netns-kernel backend cannot run here ({}); use --backend netns",
                probe.detail
            );
        }
        name_the_backend(name_backend, BackendKind::NetnsKernel, reason, true);
        report.backend(BackendKind::NetnsKernel, reason);
        kernel::run(args)
    };
    let seccomp = |args: Args, reason: &str, netns_runs: bool| {
        // T-849 (#1000): verify the seccomp filter and memory read probes
        // before printing --name-backend, and include the seccomp errno.
        let notif = doctor::probe_seccomp_notif();
        if !notif.ok {
            let detail = format!(
                "seccomp(SECCOMP_FILTER_FLAG_NEW_LISTENER): {}",
                notif.detail
            );
            let line = canrun::seccomp_start_line(args.netns_refused.as_deref(), &detail)
                .unwrap_or(detail);
            bail!("{line}");
        }
        // T-231: with no read of the memory of the program, the pod sees no
        // address and refuses each connect: refuse the run at its start.
        seccomp_can_hold(&doctor::probe_mem_read(), || {
            netns_runs && canrun::netns_probe().is_ok()
        })?;
        name_the_backend(name_backend, BackendKind::Seccomp, reason, netns_runs);
        report.backend(BackendKind::Seccomp, reason);
        run_seccomp(args)
    };
    let result = match args.backend {
        // T-382: a refused TCP connect holds in each namespace (Landlock).
        // GitHub #740: the probe of `auto` and of `pod doctor` runs before
        // the start, so a refused namespace gives the cause and the next
        // step, and the report names no backend.
        BackendKind::Netns => match canrun::netns_probe() {
            Err(no) => Err(anyhow::anyhow!(no.line("netns"))),
            Ok(()) => netns(args, "--backend netns"),
        },
        BackendKind::NetnsKernel => netns_kernel(args, "--backend netns-kernel"),
        BackendKind::Seccomp => seccomp(args, "--backend seccomp", true),
        BackendKind::Auto if args.prefer_udp && doctor::probe_seccomp_notif().ok => {
            seccomp(args, "auto with --prefer-udp takes seccomp first", true)
        }
        // T-113: the netns backend needs unshare and a TUN; without them
        // the seccomp backend is the only thing that can work.
        BackendKind::Auto => match canrun::netns_probe() {
            Ok(()) => {
                warn_inbound("netns");
                netns(
                    args,
                    "auto takes netns first; the user and network namespace and the TUN (or a veth pair) work here",
                )
            }
            Err(why) => {
                let reason = format!("auto takes netns first, but netns cannot run here ({why})");
                let args = Args {
                    netns_refused: Some(why.to_string()),
                    ..args
                };
                seccomp(args, &reason, false)
            }
        },
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            report.no_backend();
            report.fail(EXIT_NO_BACKEND, &format!("{e:#}"))
        }
    }
}

/// Refuse the seccomp backend when the supervisor cannot read the memory of
/// a program (`probe`, `doctor::probe_mem_read`): no call can be held, and
/// the program would run with each connect refused (T-231).
/// GitHub #749: the next step names `--backend netns` only where
/// `netns_runs` says that the netns backend can run.
pub(crate) fn seccomp_can_hold(
    probe: &doctor::Probe,
    netns_runs: impl FnOnce() -> bool,
) -> Result<()> {
    if probe.ok {
        return Ok(());
    }
    let step = match netns_runs() {
        true => {
            "use --backend netns, or run the pod where /proc/<pid>/mem of a child can be opened"
        }
        false => {
            "the netns backend cannot run here either: run the pod where /proc/<pid>/mem of \
                  a child can be opened (podnet pod doctor shows each probe)"
        }
    };
    bail!(
        "the seccomp backend cannot hold this program: the pod cannot read its memory ({}); {step}",
        probe.detail
    )
}

/// The proxy variables that a program in the pod does not get: the pod is
/// its egress, and a program that used them would send to a host proxy that
/// the pod cannot reach (issue 61).
pub const PROXY_VARIABLES: &[&str] = &[
    "ALL_PROXY",
    "all_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "NO_PROXY",
    "no_proxy",
];

/// The environment of the program, as `KEY=VALUE` C strings for execve:
/// the environment of this process without [`PROXY_VARIABLES`] (unless
/// `keep_proxy`). Built before the fork; this process's own environment is
/// not changed (podnet warp run calls podnet-netns on a thread). Prints one line
/// that names the removed variables.
pub(crate) fn child_env(keep_proxy: bool) -> Vec<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    let mut removed = Vec::new();
    let env: Vec<std::ffi::CString> = std::env::vars_os()
        .filter(|(key, _)| {
            let drop = !keep_proxy && key.to_str().is_some_and(|k| PROXY_VARIABLES.contains(&k));
            if drop {
                removed.push(key.to_string_lossy().into_owned());
            }
            !drop
        })
        .filter_map(|(key, value)| {
            let mut entry = key.as_bytes().to_vec();
            entry.push(b'=');
            entry.extend_from_slice(value.as_bytes());
            std::ffi::CString::new(entry).ok()
        })
        .collect();
    if !removed.is_empty() {
        warn(&format!(
            "the program does not get {} (the pod is its egress; --keep-proxy-env keeps them)",
            removed.join(", ")
        ));
    }
    env
}

/// The variable that silences the warnings of podnet-netns (issue 115): set
/// and not empty. `podnet -q` sets it. Errors are still printed.
pub const QUIET_VARIABLE: &str = "PODNET_NETNS_QUIET";

/// True when [`QUIET_VARIABLE`] is set.
pub fn quiet() -> bool {
    std::env::var_os(QUIET_VARIABLE).is_some_and(|v| !v.is_empty())
}

/// Print a warning on stderr, unless [`quiet`].
pub(crate) fn warn(text: &str) {
    if !quiet() {
        crate::log::warn(text);
    }
}

/// The line that names the backend that runs and its limits (T-071).
/// GitHub #713: where the netns backend cannot run (`netns_runs` false),
/// the seccomp line does not send the user to it.
fn backend_line(kind: BackendKind, netns_runs: bool) -> &'static str {
    match kind {
        BackendKind::Seccomp if !netns_runs => "seccomp backend: socket options and addresses are emulated; the netns backend cannot run here",
        BackendKind::Seccomp => "seccomp backend: socket options and addresses are emulated; use --backend netns when a program fails",
        BackendKind::NetnsKernel => "netns-kernel backend: IPv4 TCP and UDP only; the program has the loopback and no other interface, a destination on 127.0.0.0/8 stays in the pod, and a ping of another address is answered by the pod; use --backend netns when a program needs more",
        _ => "netns backend: a loopback listener of the program is not seen from outside, and a UDP datagram larger than 1500 bytes does not go through; use --backend seccomp when a program needs them",
    }
}

/// Print [`backend_line`] and the reason of the choice (T-113) once on
/// stderr when `on`, unless [`quiet`].
fn name_the_backend(on: bool, kind: BackendKind, reason: &str, netns_runs: bool) {
    if on {
        warn(&format!(
            "{}. Choice: {reason}",
            backend_line(kind, netns_runs)
        ));
    }
}

/// Add `single-request` to `RES_OPTIONS` of a program environment (issue
/// 113). glibc then sends the A and the AAAA query one after the other.
/// Without it, glibc sends both with one `sendmmsg`; when the seccomp
/// supervisor cannot write `msg_len` into the program, glibc sees the
/// first message as not sent, and `getaddrinfo` with `AF_UNSPEC` fails.
/// A value that has `single-request` or `single-request-reopen` stays.
pub(crate) fn with_single_request(env: &mut Vec<std::ffi::CString>) {
    with_res_option(env, "single-request", &["single-request-reopen"]);
}

/// Add `use-vc` to `RES_OPTIONS` of a program environment when this
/// process cannot make a UDP socket (T-383). The program gets the same
/// filter, so its resolver cannot send a datagram; with `use-vc`, glibc
/// sends each query over TCP, and the pod answers it from its fake DNS
/// ([`dnstcp`]). Prints one line when it adds the option. musl does not
/// read `use-vc`: a musl program cannot resolve a name there.
pub(crate) fn with_dns_over_tcp(env: &mut Vec<std::ffi::CString>) {
    let Some(why) = dnstcp::udp_socket_refused() else {
        return;
    };
    if with_res_option(env, "use-vc", &[]) {
        warn(&format!(
            "the program gets RES_OPTIONS use-vc ({why}): glibc asks the fake DNS of the pod over TCP; a musl program cannot resolve a name"
        ));
    }
}

/// Add `option` to `RES_OPTIONS` of `env`. A value that has `option` or
/// one of `same` stays. True when the option was added.
fn with_res_option(env: &mut Vec<std::ffi::CString>, option: &str, same: &[&str]) -> bool {
    const KEY: &[u8] = b"RES_OPTIONS=";
    match env.iter_mut().find(|e| e.as_bytes().starts_with(KEY)) {
        Some(entry) => {
            let value = String::from_utf8_lossy(&entry.as_bytes()[KEY.len()..]).into_owned();
            if value
                .split_whitespace()
                .any(|o| o == option || same.contains(&o))
            {
                return false;
            }
            let value = format!("{} {option}", value.trim());
            match std::ffi::CString::new(format!("RES_OPTIONS={}", value.trim())) {
                Ok(new) => {
                    *entry = new;
                    true
                }
                Err(_) => false,
            }
        }
        None => match std::ffi::CString::new(format!("RES_OPTIONS={option}")) {
            Ok(new) => {
                env.push(new);
                true
            }
            Err(_) => false,
        },
    }
}

/// Warn when an upstream does not answer a connect in 2 s. The program
/// still runs (it may open no connection), but each connection that it
/// opens fails; before, a dead upstream gave no line at all. T-699: an
/// upstream that timed out refuses each dial at once
/// ([`upstream::silent`]); it does not wait 30 s for each connect.
/// T-729: only the first hop of a chain is probed: this host dials it, and
/// the first hop reaches the next hops. A later hop that this host cannot
/// reach gets no false warning. GitHub #981: the egress policy of the
/// process ([`rules::set_permit`]) decides before the dial of the probe.
fn warn_unreachable(proxies: &[upstream::Proxy], reset: bool) {
    if let Some(proxy) = proxies.first() {
        match unreachable_line(proxy, reset, rules::permit()) {
            Some(Unreachable::Refused(line)) => warn(&line),
            Some(Unreachable::Dead(line, kind)) => {
                warn(&line);
                notice::upstream_dead(proxy.connect_context());
                if kind == std::io::ErrorKind::TimedOut {
                    upstream::silent::mark(proxy);
                }
            }
            None => {}
        }
    }
}

/// The result of the probe of the first upstream.
#[derive(Debug, PartialEq)]
enum Unreachable {
    /// The egress policy refuses the upstream: no dial was made.
    Refused(String),
    /// The upstream did not answer the connect, with the kind of the error.
    Dead(String, std::io::ErrorKind),
}

/// The warning for an upstream that does not answer a connect in
/// [`upstream::silent::PROBE_LIMIT`], and the kind of the error, else
/// `None`. Issue 621: `direct` is no upstream to dial, so it gets no line.
/// Issue 610: the line gives what the program sees: `ECONNREFUSED`, or a
/// reset on the netns-kernel backend (`reset`), which accepts the connect
/// first (T-452). GitHub #981: a TCP upstream that `permit` refuses gets
/// the line of the policy, and no connect.
fn unreachable_line(
    proxy: &upstream::Proxy,
    reset: bool,
    permit: Option<rules::Permit>,
) -> Option<Unreachable> {
    use std::net::ToSocketAddrs;
    let limit = upstream::silent::PROBE_LIMIT;
    if proxy.kind == upstream::ProxyKind::Direct {
        return None;
    }
    let (shown, result) = match &proxy.unix_path {
        Some(path) => (
            format!("unix:{path}"),
            std::os::unix::net::UnixStream::connect(path).map(drop),
        ),
        None => {
            let shown = format!("{}:{}", proxy.host, proxy.port);
            let host = proxy.host.trim_start_matches('[').trim_end_matches(']');
            if let Some(Err(reason)) = permit.map(|check| check(host, proxy.port)) {
                return Some(Unreachable::Refused(format!(
                    "warning: the upstream {shown} is not probed: PODNET_POLICY: {reason}"
                )));
            }
            let result = (proxy.host.as_str(), proxy.port)
                .to_socket_addrs()
                .and_then(|mut addrs| {
                    addrs.next().ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::NotFound, "no address")
                    })
                })
                .and_then(|addr| std::net::TcpStream::connect_timeout(&addr, limit).map(drop));
            (shown, result)
        }
    };
    let err = result.err()?;
    let seen = match reset {
        true => "is reset",
        false => "fails with ECONNREFUSED",
    };
    Some(Unreachable::Dead(
        format!(
            "warning: the upstream {shown} does not answer ({err}); each connection of the program through it {seen}"
        ),
        err.kind(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{unreachable_line, with_res_option, with_single_request, Unreachable};
    use crate::prelude::*;

    // Issue 621: -x direct dials no upstream, so it gets no warning. Issue
    // 610: a dead upstream gets a line that names what the program sees:
    // ECONNREFUSED, or a reset on the netns-kernel backend (T-452).
    #[test]
    fn only_a_dead_upstream_gets_the_warning() {
        let direct = crate::upstream::Proxy::parse("direct").unwrap();
        assert_eq!(unreachable_line(&direct, false, None), None);
        let dir = std::env::temp_dir().join(format!("podnet-netns-dead-{}", std::process::id()));
        let spec = format!("socks5h+unix:{}", dir.join("no-such.sock").display());
        let dead = crate::upstream::Proxy::parse(&spec).unwrap();
        for (reset, seen) in [(false, "fails with ECONNREFUSED"), (true, "is reset")] {
            let Some(Unreachable::Dead(line, _)) = unreachable_line(&dead, reset, None) else {
                panic!("a line for a dead upstream");
            };
            assert!(line.contains("does not answer"), "{line}");
            assert!(line.ends_with(seen), "{reset}: {line}");
        }
    }

    fn refuse(host: &str, port: u16) -> std::result::Result<(), String> {
        Err(format!("no rule matches {host}:{port} (any family), so the policy refuses it before any connect (EGRESS-3)"))
    }

    fn allow(_: &str, _: u16) -> std::result::Result<(), String> {
        Ok(())
    }

    // GitHub #981 (T-823): the policy decides before the dial of the probe.
    // A refused upstream gets the line of the policy and no connect; an
    // allowed one is probed as before.
    #[test]
    fn unreachable_line_asks_the_policy_before_the_dial() {
        pod_testkit::need_loopback!();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let live = crate::upstream::Proxy::parse(&format!("socks5://127.0.0.1:{port}")).unwrap();
        let accepts = |listener: &std::net::TcpListener| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::iter::from_fn(|| listener.accept().ok()).count()
        };
        let policy = format!(
            "warning: the upstream 127.0.0.1:{port} is not probed: PODNET_POLICY: no rule matches 127.0.0.1:{port}"
        );
        let refuse: crate::rules::Permit = refuse;
        let allow: crate::rules::Permit = allow;
        for (permit, line, dials) in [
            (Some(refuse), Some(policy.as_str()), 0),
            (Some(allow), None, 1),
            (None, None, 1),
        ] {
            let got = unreachable_line(&live, false, permit);
            match (line, got) {
                (Some(line), Some(Unreachable::Refused(got))) => {
                    assert!(got.starts_with(line), "{got}")
                }
                (None, None) => {}
                (line, got) => panic!("{line:?}: {got:?}"),
            }
            assert_eq!(accepts(&listener), dials, "{line:?}");
        }
    }

    fn res_options(env: &[std::ffi::CString]) -> Vec<String> {
        env.iter()
            .filter_map(|e| {
                e.to_str()
                    .ok()?
                    .strip_prefix("RES_OPTIONS=")
                    .map(str::to_string)
            })
            .collect()
    }

    // Issue 113: the pod adds single-request, and keeps a value that has it.
    #[test]
    fn res_options_gets_single_request() {
        let c = |s: &str| std::ffi::CString::new(s).unwrap();
        let mut env = vec![c("PATH=/bin")];
        with_single_request(&mut env);
        assert_eq!(res_options(&env), ["single-request"]);
        let mut env = vec![c("RES_OPTIONS=ndots:2")];
        with_single_request(&mut env);
        assert_eq!(res_options(&env), ["ndots:2 single-request"]);
        let mut env = vec![c("RES_OPTIONS=single-request-reopen")];
        with_single_request(&mut env);
        assert_eq!(res_options(&env), ["single-request-reopen"]);
        with_single_request(&mut env);
        assert_eq!(res_options(&env).len(), 1);
    }

    // T-383: use-vc goes after the options of the program, once.
    #[test]
    fn res_options_gets_use_vc_once() {
        let c = |s: &str| std::ffi::CString::new(s).unwrap();
        let mut env = vec![c("RES_OPTIONS=ndots:2")];
        with_single_request(&mut env);
        assert!(with_res_option(&mut env, "use-vc", &[]));
        assert_eq!(res_options(&env), ["ndots:2 single-request use-vc"]);
        assert!(!with_res_option(&mut env, "use-vc", &[]));
        assert_eq!(res_options(&env), ["ndots:2 single-request use-vc"]);
    }

    #[test]
    fn fake_dns_is_stable_and_reversible() {
        let mut dns = FakeDns::new();
        let a = dns.address_for("example.com").unwrap();
        let b = dns.address_for("example.com").unwrap();
        assert_eq!(a, b, "the same name must map to the same fake ip");
        assert_eq!(dns.name_for(a), Some("example.com"));
        let other = dns.address_for("example.org").unwrap();
        assert_ne!(a, other);
        assert!(a.octets()[0] == 198 && a.octets()[1] == 18);
    }
}
