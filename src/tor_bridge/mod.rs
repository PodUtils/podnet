//! The way out through the Tor network from one host, with no account and
//! no second machine.
//!
//! A host whose HTTP proxy terminates TLS with a custom CA cannot carry the
//! direct TLS of WARP: the proxy replaces the pinned key of the MASQUE front
//! door and removes the client certificate. The same host can carry the
//! outer TLS of a Tor pluggable transport. WebTunnel and `meek_lite` put the
//! Tor protocol inside HTTPS requests or a WebSocket, so the TLS to the
//! bridge can end at the proxy of the host, and the Tor protocol stays end
//! to end to the bridge. Tor then gives a local SOCKS5 listener (a Unix
//! socket) through which the TLS of WARP, its pinned key and its client
//! certificate reach Cloudflare without interception.
//!
//! `--tor` starts this way out:
//!
//! 1. Podnet downloads the official Tor Expert Bundle to the state
//!    directory if it is missing (`tor/16.0.4`), verifies the pinned
//!    SHA-256, and extracts `tor` and `lyrebird`.
//! 2. It asks Moat for WebTunnel bridge lines through the proxy of the host
//!    (or reads its cache), else it uses the built-in `meek_lite` bridge.
//! 3. It starts `tor` as a child with a private torrc: the bridge lines,
//!    `lyrebird` as the pluggable transport, the proxy of the host as
//!    `HTTPSProxy`, and a Unix `SocksPort` in a private runtime directory.
//!    The roots of the custom CA go in `SSL_CERT_FILE` of the child with
//!    the system bundle.
//! 4. When Tor logs `Bootstrapped 100%`, podnet makes the Unix socket its
//!    way out. Each connection of podnet then speaks SOCKS5 to Tor.
//!
//! The Tor data directory lives in the state directory (`tor/data`), so a
//! later start bootstraps in about 2 s instead of about 12 s. If another
//! Tor already holds that directory, the start uses a private directory
//! for this process.
//!
//! `--tor-bridge LINE` gives a bridge line in place of discovery (repeat
//! it for more lines). `--tor-dir DIR` gives an extracted Tor Expert
//! Bundle (or its inner `tor` directory) in place of the cache.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use pod_core::Dial;

use crate::exit::Fault;

mod bridges;
mod bundle;
mod process;
mod upstream;

use process::{
    attempt, bootstrap_failed, install_atexit, stop_signal, stopped, until_stopped, Running,
    StopSignals,
};
pub use upstream::check_ca_file;

/// The transports of the stock `lyrebird` that podnet configures.
pub const SUPPORTED_TRANSPORTS: &[&str] = &[
    "webtunnel",
    "meek_lite",
    "obfs4",
    "obfs3",
    "obfs2",
    "scramblesuit",
];

/// How long one start waits for `Bootstrapped 100%`.
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(50);
/// The most time that one auto-discovered start spends on all its waits,
/// below the 300 s ready timeout that `warp up` uses with `--tor`.
const START_BUDGET: Duration = Duration::from_secs(225);
/// The most time that the requests to Moat of one start spend.
const MOAT_BUDGET: Duration = Duration::from_secs(25);

/// The flags for a detached child (`warp up`, `warp tun --detach`).
static FORWARD: OnceLock<Vec<String>> = OnceLock::new();
/// An explicit `--proxy` for the child, in its environment.
static FORWARD_PROXY: OnceLock<String> = OnceLock::new();
/// The Tor child and the runtime directory of this process.
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
/// The number of Tor starts of this process, for unique names.
static ATTEMPT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// True once this process started the Tor bridge (one way per process).
static STARTED: AtomicBool = AtomicBool::new(false);
/// True when this process reads and starts `--tor` (set for a detached child).
static SELECTED: AtomicBool = AtomicBool::new(false);

/// True when `--tor` is the way out of this process. `warp up` uses it to
/// give the start of Tor its longer ready timeout.
pub fn selected() -> bool {
    SELECTED.load(Ordering::SeqCst)
}

/// Reset [`STARTED`] when a start fails before the bridge is ready.
struct StartGuard {
    armed: bool,
}

impl Drop for StartGuard {
    fn drop(&mut self) {
        if self.armed {
            STARTED.store(false, Ordering::SeqCst);
        }
    }
}

/// `err` with `fault` when it has no class of its own.
pub(crate) fn faulted(err: anyhow::Error, fault: Fault) -> anyhow::Error {
    if crate::exit::code_of(&err) == crate::exit::FAILURE {
        crate::exit::fault(fault, err)
    } else {
        err
    }
}

/// The global flags that a detached child of this process needs to start
/// the same way out.
pub fn forward_args(argv: &mut Vec<String>) {
    if let Some(flags) = FORWARD.get() {
        argv.extend(flags.iter().cloned());
    }
}

/// The explicit proxy of `--proxy` in `PODNET_PROXY` for a detached child,
/// so that its command line holds no password.
pub fn child_env() -> Option<(&'static str, &'static str)> {
    FORWARD_PROXY
        .get()
        .map(|proxy| ("PODNET_PROXY", proxy.as_str()))
}

/// Save the options of `--tor` for a detached child without starting Tor.
/// `warp up` only writes the surroundings of the proxy, so the parent must
/// not hold the data directory of Tor while the child starts its own.
pub fn forward_to_child(
    bridges: &[String],
    dir: Option<&Path>,
    proxy: Option<&str>,
    no_proxy: bool,
    ca_file: Option<&Path>,
) -> Result<()> {
    let _ = bridges::custom_lines(bridges)?;
    let spec = upstream::raw_spec(proxy, no_proxy);
    if let Some(spec) = &spec {
        crate::egress::hide_secrets(spec);
        let _ = upstream::torrc_lines(spec)?;
    }
    remember(bridges, dir, proxy, no_proxy, ca_file);
    Ok(())
}

/// Start the Tor way out and make it the way of the process.
///
/// `bridges` gives the `--tor-bridge` lines (empty: automatic discovery),
/// `dir` gives `--tor-dir`, and `proxy`/`no_proxy` give the upstream proxy
/// as the rest of podnet reads it. `ca_file` is `--ca-file`; the roots of
/// the process are already set from it before this call.
pub fn start(
    bridges: &[String],
    dir: Option<&Path>,
    proxy: Option<&str>,
    no_proxy: bool,
    ca_file: Option<&Path>,
) -> Result<()> {
    install_atexit();
    if STARTED.swap(true, Ordering::SeqCst) {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!("--tor: the Tor bridge is already started in this process"),
        ));
    }
    let mut start_guard = StartGuard { armed: true };
    let started = Instant::now();
    // A custom roots file that cannot be used exits 78 before any work.
    if let Some((source, path)) = crate::trust::extra_ca_file() {
        upstream::check_ca_file(source, &path)?;
    }
    if let Some(err) = crate::trust::roots_failure() {
        return Err(crate::exit::fault(Fault::Config, err.into()));
    }
    let custom = bridges::custom_lines(bridges)?;
    let proxy_spec = upstream::raw_spec(proxy, no_proxy);
    if let Some(spec) = &proxy_spec {
        crate::egress::hide_secrets(spec);
    }
    let proxy_lines = match &proxy_spec {
        Some(spec) => upstream::torrc_lines(spec)?,
        None => Vec::new(),
    };
    let bootstrap_ctx = upstream::bootstrap_context()?;
    let (base, _resolver) = crate::cloudflare_access::base_way(proxy, no_proxy)?;
    let outer: Arc<dyn Dial> = Arc::new(crate::egress::Egress {
        via: None,
        own: Some(Arc::new(base)),
    });
    let client = pod_proxy::Client::new(bootstrap_ctx, outer)
        .with_keep_alive(false)
        .with_user_agent(format!("podnet/{}", env!("CARGO_PKG_VERSION")));
    let state = crate::state::state_dir().ok().flatten();
    let run_dir = crate::state::temp::new_temp_dir(&runtime_parent(), "podnet-tor-")
        .map_err(|err| faulted(err.into(), Fault::OsError))?;
    let mut cleanup = Cleanup {
        path: Some(run_dir.clone()),
    };
    let ca_bundle = upstream::write_child_ca(&run_dir.join("ca.pem"))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| {
            faulted(
                anyhow!("starting the Tor bootstrap runtime: {err}"),
                Fault::OsError,
            )
        })?;
    let signals = StopSignals::install();
    let deadline = Instant::now() + START_BUDGET;
    let outcome = runtime.block_on(async {
        let tools = tokio::select! {
            result = bundle::ensure(dir, &client, state.as_deref(), &run_dir) => result?,
            () = until_stopped() => {
                return Err(crate::exit::fault(Fault::Unavailable, anyhow!("--tor: stopped by a signal")));
            }
        };
        if stopped() {
            return Err(crate::exit::fault(
                Fault::Unavailable,
                anyhow!("--tor: stopped by a signal"),
            ));
        }
        let persistent = state.as_ref().map(|state| state.join("tor").join("data"));
        let runtime_data = run_dir.join("data");
        let mut errors: Vec<String> = Vec::new();
        let mut tried: Vec<Vec<String>> = Vec::new();
        let cache = bridges::read_cache();
        let now = bridges::unix_now();
        let timeout = || BOOTSTRAP_TIMEOUT.min(deadline.saturating_duration_since(Instant::now()));

        if !custom.is_empty() {
            return attempt(
                &tools,
                &custom,
                &proxy_lines,
                ca_bundle.as_deref(),
                &run_dir,
                persistent.as_deref(),
                &runtime_data,
                timeout(),
            )
            .map_err(|why| bootstrap_failed(vec![format!("custom bridge: {why}")]));
        }

        // Fresh cache first, then a stale one before the requests to Moat:
        // a Moat that is blocked must not delay a cache that still works.
        for (label, cache) in [
            (
                "cached WebTunnel",
                cache.as_ref().filter(|cache| cache.fresh(now)),
            ),
            (
                "stale cached WebTunnel",
                cache.as_ref().filter(|cache| !cache.fresh(now)),
            ),
        ] {
            let Some(cache) = cache else { continue };
            if tried.iter().any(|known| known == &cache.lines) {
                continue;
            }
            if timeout() < Duration::from_secs(3) {
                errors.push("the start budget ended".into());
                break;
            }
            tried.push(cache.lines.clone());
            match attempt(
                &tools,
                &cache.lines,
                &proxy_lines,
                ca_bundle.as_deref(),
                &run_dir,
                persistent.as_deref(),
                &runtime_data,
                timeout(),
            ) {
                Ok(running) => return Ok(running),
                Err(why) => errors.push(format!("{label}: {why}")),
            }
            if stopped() {
                return Err(crate::exit::fault(
                    Fault::Unavailable,
                    anyhow!("--tor: stopped by a signal"),
                ));
            }
        }

        if !stopped() && timeout() >= Duration::from_secs(3) {
            let remaining = timeout().min(MOAT_BUDGET);
            let fetched = tokio::select! {
                result = tokio::time::timeout(remaining, bridges::fetch_webtunnel(&client)) => result,
                () = until_stopped() => {
                    return Err(crate::exit::fault(Fault::Unavailable, anyhow!("--tor: stopped by a signal")));
                }
            };
            match fetched {
                Ok(Ok(lines)) if !lines.is_empty() => {
                    if tried.iter().any(|known| known == &lines) {
                        errors.push("Moat gave again the cached WebTunnel bridge that failed".into());
                    } else if timeout() < Duration::from_secs(3) {
                        errors.push("the start budget ended".into());
                    } else {
                        tried.push(lines.clone());
                        match attempt(
                            &tools,
                            &lines,
                            &proxy_lines,
                            ca_bundle.as_deref(),
                            &run_dir,
                            persistent.as_deref(),
                            &runtime_data,
                            timeout(),
                        ) {
                            Ok(running) => {
                                bridges::write_cache(&lines);
                                return Ok(running);
                            }
                            Err(why) => errors.push(format!("WebTunnel: {why}")),
                        }
                    }
                }
                Ok(Ok(_)) => errors.push("Moat gave no WebTunnel bridge".to_string()),
                Ok(Err(err)) => errors.push(format!("{err:#}")),
                Err(_) => errors.push(format!(
                    "Moat did not answer within {} s",
                    remaining.as_secs()
                )),
            }
        }

        if !stopped() {
            let meek = vec![upstream::BUILTIN_MEEK_LITE.to_string()];
            if !tried.iter().any(|known| known == &meek) {
                if timeout() >= Duration::from_secs(3) {
                    tried.push(meek.clone());
                    match attempt(
                        &tools,
                        &meek,
                        &proxy_lines,
                        ca_bundle.as_deref(),
                        &run_dir,
                        persistent.as_deref(),
                        &runtime_data,
                        timeout(),
                    ) {
                        Ok(running) => return Ok(running),
                        Err(why) => errors.push(format!("meek_lite: {why}")),
                    }
                } else {
                    errors.push("the start budget ended".into());
                }
            }
        }
        Err(bootstrap_failed(errors))
    });
    drop(signals);
    if let Some(signal) = stop_signal() {
        drop(outcome);
        drop(cleanup);
        // SAFETY: raise with a valid signal number after the old action was
        // restored.
        unsafe {
            libc::raise(signal);
        }
        std::process::exit(128 + signal);
    }
    let running = outcome?;
    let socket = running.socket.clone();
    if let Err(err) = install(&socket) {
        drop(running);
        return Err(err);
    }
    cleanup.path = None;
    let transport = running.transport.clone();
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(running);
    start_guard.armed = false;
    remember(bridges, dir, proxy, no_proxy, ca_file);
    tracing::info!(
        transport = %transport,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "the Tor bridge is ready"
    );
    Ok(())
}

/// The directory under which a private runtime directory of Tor goes: the
/// first of the temporary directories whose path keeps the Unix socket
/// below the 108-byte limit of `sockaddr_un`.
fn runtime_parent() -> PathBuf {
    let candidates = [
        std::env::temp_dir(),
        PathBuf::from("/tmp"),
        PathBuf::from(format!("/run/user/{}", unsafe { libc::geteuid() })),
    ];
    for candidate in candidates {
        if candidate.as_os_str().as_encoded_bytes().len() <= 60 && candidate.is_dir() {
            return candidate;
        }
    }
    std::env::temp_dir()
}

/// Stop the Tor child of this process and remove its runtime directory.
pub fn shutdown() {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).take();
    drop(running);
}

/// The runtime directory before a start succeeds: removed on error.
struct Cleanup {
    path: Option<PathBuf>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

/// The transports of `lines`, in the order of [`SUPPORTED_TRANSPORTS`].
fn transports_of(lines: &[String]) -> Result<Vec<&'static str>> {
    let mut used = Vec::new();
    for line in lines {
        let name = line.split_whitespace().next().unwrap_or("");
        let Some(transport) = SUPPORTED_TRANSPORTS.iter().find(|known| **known == name) else {
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!("the bridge line names the transport {name:?}"),
            ));
        };
        if !used.contains(transport) {
            used.push(*transport);
        }
    }
    if used.is_empty() {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!("--tor needs at least one bridge line"),
        ));
    }
    Ok(SUPPORTED_TRANSPORTS
        .iter()
        .filter(|known| used.contains(known))
        .copied()
        .collect())
}

/// The torrc of one start.
fn torrc_text(
    tools: &bundle::Tools,
    lines: &[String],
    proxy_lines: &[String],
    socket: &Path,
    data_dir: &Path,
) -> Result<String> {
    let transports = transports_of(lines)?;
    let lyrebird = tools.lyrebird.display().to_string();
    if lyrebird.is_empty()
        || lyrebird
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!("the path of lyrebird has a whitespace or control character: {lyrebird}"),
        ));
    }
    let mut text = String::from("UseBridges 1\n");
    text.push_str(&format!(
        "ClientTransportPlugin {} exec {}\n",
        transports.join(","),
        lyrebird
    ));
    for line in lines {
        text.push_str(&format!("Bridge {}\n", upstream::quote(line)?));
    }
    text.push_str(&format!(
        "SocksPort {}\n",
        upstream::quote(&format!("unix:{}", socket.display()))?
    ));
    text.push_str(&format!(
        "DataDirectory {}\n",
        upstream::quote(&data_dir.display().to_string())?
    ));
    for line in proxy_lines {
        text.push_str(line);
        text.push('\n');
    }
    // Tor exits when this process ends, also after SIGKILL.
    text.push_str(&format!(
        "__OwningControllerProcess {}\n",
        std::process::id()
    ));
    text.push_str("Log notice stdout\n");
    Ok(text)
}

/// Make the Unix SOCKS5 socket of Tor the way of the process.
fn install(socket: &Path) -> Result<()> {
    let spec = format!("socks5h+unix:{}", socket.display());
    let proxy =
        crate::egress::parse(&spec).map_err(|err| crate::exit::fault(Fault::Config, err))?;
    let env =
        pod_proxy::Environment::read_with(&crate::egress::guarded_var, crate::egress::rules())
            .with_proxy(&spec, pod_proxy::Origin::User("--tor".into()));
    let (dialer, _) =
        crate::egress::dialer_and_resolver(pod_proxy::ProxyChoice::FromEnvironment(env));
    let dial: Arc<dyn Dial> = crate::egress::egress(Some(proxy.clone()));
    let resolver = Arc::new(crate::resolve::with_doh(dial));
    crate::egress::set_way(crate::egress::ProxyChoice::Via(proxy), dialer, resolver);
    tracing::debug!(socket = %socket.display(), "the way out is the Tor SOCKS5 bridge");
    Ok(())
}

/// Save the flags and the explicit proxy for the detached children.
fn remember(
    bridges: &[String],
    dir: Option<&Path>,
    proxy: Option<&str>,
    no_proxy: bool,
    ca_file: Option<&Path>,
) {
    let mut flags = vec!["--tor".to_string()];
    for line in bridges {
        flags.push("--tor-bridge".into());
        flags.push(line.clone());
    }
    if let Some(dir) = dir {
        flags.push("--tor-dir".into());
        flags.push(dir.display().to_string());
    }
    if let Some(ca) = ca_file {
        flags.push("--ca-file".into());
        flags.push(ca.display().to_string());
    }
    if no_proxy {
        flags.push("--no-proxy".into());
    }
    SELECTED.store(true, Ordering::SeqCst);
    let _ = FORWARD.set(flags);
    if let Some(proxy) = proxy {
        let _ = FORWARD_PROXY.set(proxy.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> bundle::Tools {
        bundle::Tools {
            tor: PathBuf::from("/opt/tor/tor"),
            lyrebird: PathBuf::from("/opt/tor/lyrebird"),
            lib_dir: PathBuf::from("/opt/tor"),
        }
    }

    #[test]
    fn a_torrc_with_webtunnel_and_a_proxy_credential() {
        let lines =
            vec!["webtunnel [2001:db8::1]:443 FP url=https://a.example/x ver=0.0.5".to_string()];
        let proxy = upstream::torrc_lines("http://u:p@proxy.example:3128").unwrap();
        let text = torrc_text(
            &tools(),
            &lines,
            &proxy,
            Path::new("/tmp/r/sock"),
            Path::new("/tmp/r/data"),
        )
        .unwrap();
        assert!(text.contains("UseBridges 1\n"));
        assert!(text.contains("ClientTransportPlugin webtunnel exec /opt/tor/lyrebird\n"));
        assert!(text.contains(
            "Bridge \"webtunnel [2001:db8::1]:443 FP url=https://a.example/x ver=0.0.5\"\n"
        ));
        assert!(text.contains("SocksPort \"unix:/tmp/r/sock\"\n"));
        assert!(text.contains("DataDirectory \"/tmp/r/data\"\n"));
        assert!(text.contains("HTTPSProxy proxy.example:3128\n"));
        assert!(text.contains("HTTPSProxyAuthenticator \"u:p\"\n"));
        assert!(text.contains("__OwningControllerProcess "));
        assert!(!text.contains("\nBridge \"meek_lite"));
    }

    #[test]
    fn the_transports_of_a_mixed_list() {
        let lines = vec![
            "meek_lite 192.0.2.20:80 url=https://x front=y".to_string(),
            "webtunnel [2001:db8::1]:443 FP url=https://a/x ver=0.0.5".to_string(),
            "meek_lite 192.0.2.21:80 url=https://z front=y".to_string(),
        ];
        assert_eq!(
            transports_of(&lines).unwrap(),
            vec!["webtunnel", "meek_lite"]
        );
        assert!(transports_of(&["snowflake x y z".to_string()]).is_err());
    }
}
