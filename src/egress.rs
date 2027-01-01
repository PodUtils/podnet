//! Each outbound TCP connection of podnet: the dial of `pod-proxy`
//! (PodUtils/podcrates) with podnet's settings, directly or through a proxy.
//!
//! [`dial`] is the one path. It takes the proxy of the choice of the process:
//!
//! * `--proxy URL` or `PODNET_PROXY` ([`set_proxy`]), a value of the user
//!   that can be a command;
//! * `--no-proxy` ([`set_direct`]);
//! * else the variables, in the order of curl: `HTTPS_PROXY`, `https_proxy`,
//!   `ALL_PROXY`, `all_proxy`; else the proxy of a tool's file (git, npm,
//!   pip, `/etc/environment`).
//!
//! `NO_PROXY` (or `no_proxy`) names the targets that do not use the proxy,
//! `--proxy`'s too, by the rules of [`rules`]. A proxy can be HTTP
//! (`CONNECT`, Basic or Digest), HTTP inside TLS (`https://`, with the roots
//! of podnet) or SOCKS5 (`socks5://` resolves the name on this host,
//! `socks5h://` gives the name to the proxy), on TCP, on a Unix socket or at
//! a command (`https://` is on TCP alone). A direct dial resolves the name with the chain
//! of [`crate::resolve`] and races its addresses (RFC 8305). Each dial is
//! one decision `egress` of [`crate::decisions`].
//!
//! The words and the hops of a failure are podnet's: a proxy's refusal is a
//! [`Refusal`], and a failure through a proxy is at the hop `proxy`.

use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::Result;
use pod_core::{BoxFuture, Class, Connected, Dial, Failure, Stage, Target};
use pod_proxy::{Dialer, Origin, Rules, Settings};
use tokio::net::TcpStream;
use tokio::time::Instant;

use crate::hop::{self, Hop};
use crate::net::BoxedIo;

pub use pod_proxy::{
    group_errors, Carrier, ChildIo, DialError, NoProxy, Proxy, ProxyKind, ATTEMPT_DELAY,
};

/// The variables of the proxy, in the order that podnet reads them.
pub const PROXY_VARIABLES: &[&str] = &pod_proxy::PROXY_VARS_UPPER_FIRST;
/// The variables of the list of targets that do not use the proxy.
pub const NO_PROXY_VARIABLES: &[&str] = &pod_proxy::NO_PROXY_VARS_UPPER_FIRST;
/// podnet's rules of the proxy settings: the upper case first, a URL that
/// cannot be used passed over with a warning, `http://` with no port on port 80
/// (the value of `pod-proxy`, Go and Python; curl reads 1080), an
/// entry `host:port` of `NO_PROXY` for that port only, and the loopback
/// through the proxy unless `NO_PROXY` names it.
pub fn rules() -> Rules {
    Rules {
        proxy_vars: &pod_proxy::PROXY_VARS_UPPER_FIRST,
        http_proxy_vars: &pod_proxy::HTTP_PROXY_VARS_UPPER_FIRST,
        no_proxy_vars: &pod_proxy::NO_PROXY_VARS_UPPER_FIRST,
        skip_unusable: true,
        no_proxy_ports: true,
        loopback_direct: false,
        ..Rules::default()
    }
}

/// The proxy of a URL by podnet's rules, as a variable gives it: no command.
pub fn parse(spec: &str) -> Result<Proxy> {
    check_unix_path(spec)?;
    hide_secrets(spec);
    Proxy::parse(spec).map_err(anyhow::Error::msg)
}

/// Give each secret part of the proxy spec `spec` (a password, the words of
/// an exec command) to the report, so that no line shows it (#754).
pub fn hide_secrets(spec: &str) {
    for secret in Proxy::secret_parts(spec) {
        crate::report::hide(&secret);
    }
}

/// T-349: refuse a proxy on a Unix socket whose path starts with `//HOST` or
/// holds `@` (exit 64). The URL form `socks5h+unix://USER:PASS@HOST` has no
/// authority. Since v0.45.0, `pod-proxy` refuses these paths too (their
/// entry 612); this check stays for the exit 64 of a usage fault and for
/// `unix:PATH` of the pod hops, which `pod-proxy` does not parse. The error
/// names the form of the spec, never its path. The forms are
/// `SCHEME+unix:PATH`, `SCHEME://unix:/PATH` and `unix:PATH`.
pub fn check_unix_path(spec: &str) -> Result<()> {
    let spec = spec.trim();
    let scheme_only = |s: &str| !s.is_empty() && !s.contains(['/', ':', '@']);
    if spec
        .split_once("+exec:")
        .is_some_and(|(s, _)| scheme_only(s))
    {
        return Ok(());
    }
    let unix = (spec.split_once("+unix:").filter(|(s, _)| scheme_only(s)))
        .map(|(s, path)| (format!("{s}+unix:"), path))
        .or_else(|| {
            let (s, path) = spec.split_once("://unix:")?;
            (scheme_only(s) && path.starts_with('/')).then(|| (format!("{s}://unix:"), path))
        })
        .or_else(|| Some(("unix:".to_string(), spec.strip_prefix("unix:")?)));
    match unix {
        Some((form, path)) if has_authority(path) => {
            Err(crate::exit::fault(
                crate::exit::Fault::Usage,
                anyhow::anyhow!(
                    "a proxy on a Unix socket ({form}) takes an absolute path with no user, password or host: \
                     give {form}/PATH"
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// A Unix path with an authority (`//HOST`) or with `@`. `///PATH` has an
/// empty authority, as `socks5+unix:///run/proxy.sock` of the pod hops.
fn has_authority(path: &str) -> bool {
    path.contains('@') || (path.starts_with("//") && !path.starts_with("///"))
}

/// How podnet reaches the network, as `podnet status` names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProxyChoice {
    /// The proxy of the variables, if one is set (the default).
    #[default]
    FromEnvironment,
    /// No proxy (`--no-proxy`).
    Direct,
    /// This proxy (`--proxy URL`).
    Via(Proxy),
}

/// The choice of the process, its dialer and its resolver.
struct Way {
    choice: ProxyChoice,
    dialer: Arc<Dialer>,
    resolver: Arc<pod_dns::Resolver>,
}

static WAY: OnceLock<Way> = OnceLock::new();

/// The way of the process: the one set, else the variables and the proxy
/// of a tool's file, read at the first use.
fn way() -> &'static Way {
    WAY.get_or_init(|| {
        // `pod-proxy` (v0.45.0, their entry 612) refuses the Unix path of a
        // tool's file with `//HOST` or `@`: its warning names no path.
        let env = vars::read(&|name| std::env::var_os(name));
        let (dialer, resolver) = dialer_and_resolver(pod_proxy::ProxyChoice::FromEnvironment(env));
        Way {
            choice: ProxyChoice::FromEnvironment,
            dialer: Arc::new(dialer),
            resolver,
        }
    })
}

/// Use the proxy that the user gave (`--proxy`, `PODNET_PROXY`): it can be
/// a command, and `NO_PROXY` still applies. Call it before the first
/// connection; a later call has no effect. The proxy, or why `spec` cannot
/// be used.
pub fn set_proxy(spec: &str) -> Result<Proxy> {
    check_unix_path(spec)?;
    let env =
        vars::read(&|name| std::env::var_os(name)).with_proxy(spec, Origin::User("--proxy".into()));
    let proxy = match env.proxy.as_ref().map(|given| &given.value) {
        Some(Ok(proxy)) => proxy.clone(),
        Some(Err(why)) => anyhow::bail!("{why}"),
        None => anyhow::bail!("the value names no proxy"),
    };
    let (dialer, resolver) = dialer_and_resolver(pod_proxy::ProxyChoice::FromEnvironment(env));
    let _ = WAY.set(Way {
        choice: ProxyChoice::Via(proxy.clone()),
        dialer: Arc::new(dialer),
        resolver,
    });
    Ok(proxy)
}

/// Connect directly (`--no-proxy`). Call it before the first connection.
pub fn set_direct() {
    let (dialer, resolver) = dialer_and_resolver(pod_proxy::ProxyChoice::Direct);
    let _ = WAY.set(Way {
        choice: ProxyChoice::Direct,
        dialer: Arc::new(dialer),
        resolver,
    });
}

/// The choice of this process.
pub fn choice() -> ProxyChoice {
    way().choice.clone()
}

/// The resolver of the process: the chain of [`crate::resolve`], whose DoH
/// queries take the way of the process.
pub fn resolver() -> Arc<pod_dns::Resolver> {
    way().resolver.clone()
}

/// A dialer with podnet's settings: its program, no user agent and no
/// `TCP_NOTSENT_LOWAT`, its resolver (with no DoH for a proxy's own host:
/// a DoH query can need the same proxy), and its counters.
fn dialer(proxy: pod_proxy::ProxyChoice) -> Dialer {
    dialer_and_resolver(proxy).0
}

/// [`dialer`] and its resolver: the chain of [`crate::resolve`], whose DoH
/// queries go through the same proxy with the chain of no DoH.
fn dialer_and_resolver(proxy: pod_proxy::ProxyChoice) -> (Dialer, Arc<pod_dns::Resolver>) {
    let mut settings = Settings::new("podnet", proxy);
    settings.lowat = None;
    let plain = crate::resolve::plain();
    let doh_dial = with_proxy_tls(Dialer::new(settings.clone(), plain.clone()))
        .with_proxy_resolver(plain.clone())
        .with_observer(counters());
    if pod_core::Dial::names_inside(&doh_dial) {
        crate::resolve::note_names_inside();
    }
    let resolver = Arc::new(crate::resolve::with_doh(Arc::new(doh_dial)));
    let dialer = with_proxy_tls(Dialer::new(settings, resolver.clone()))
        .with_proxy_resolver(plain)
        .with_observer(counters());
    (dialer, resolver)
}

/// T-614: `dialer` with the TLS of an `https://` proxy: the context of the
/// process and the trust of its roots (`--ca-file`, `SSL_CERT_FILE`), as for
/// each other TLS server of podnet. The CONNECT and its credentials go inside
/// the TLS alone.
fn with_proxy_tls(dialer: Dialer) -> Dialer {
    dialer.with_proxy_tls(crate::trust::context().clone(), crate::trust::ws_trust())
}

/// The proxy for `host:port`, after `NO_PROXY`, or `None` for a direct
/// connection.
pub fn proxy_for(host: &str, port: u16) -> Option<Proxy> {
    way().dialer.proxy_at(host, port).ok().flatten()
}

/// True when the process has a proxy that resolves a name at its far end.
pub fn names_go_far() -> bool {
    let far = |p: Proxy| p.kind() != (ProxyKind::Socks5 { remote_dns: false });
    proxy_for("name.example", 443).is_some_and(far)
}

/// Connect to `host:port`: through `via` when it is given, else through the
/// proxy of [`proxy_for`], else directly.
pub async fn dial(
    host: &str,
    port: u16,
    via: Option<&Proxy>,
    timeout: Duration,
) -> Result<BoxedIo> {
    // EGRESS-3 and RUN-1: the policy decides before any dial, and a
    // refusal carries its reason instead of a timeout.
    if let Err(refused) = crate::policy::permit(host, port) {
        return Err(crate::exit::fault(
            crate::exit::Fault::Unavailable,
            anyhow::Error::new(refused),
        ));
    }
    match via {
        Some(proxy) => {
            let via = dialer(pod_proxy::ProxyChoice::Via(proxy.clone()));
            open(&via, host, port, timeout).await
        }
        None => open(&way().dialer, host, port, timeout).await,
    }
}

/// Connect to `host:port` with no proxy: each address of the name, with
/// [`ATTEMPT_DELAY`] between the starts. The policy of the process decides
/// before the first connect, as it does for [`dial`].
pub async fn dial_direct(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    if let Err(refused) = crate::policy::permit(host, port) {
        return Err(crate::exit::fault(
            crate::exit::Fault::Unavailable,
            anyhow::Error::new(refused),
        ));
    }
    // A literal needs no DNS connection. Share its dialer without keeping
    // the DNS connections of a name alive across flows.
    static LITERALS: OnceLock<Dialer> = OnceLock::new();
    let named;
    let dialer = if host.parse::<std::net::IpAddr>().is_ok() {
        LITERALS.get_or_init(|| dialer(pod_proxy::ProxyChoice::Direct))
    } else {
        named = dialer(pod_proxy::ProxyChoice::Direct);
        &named
    };
    let done = match screen::FlowScreen::of(host, port) {
        Some(screen) => dialer.tcp_screened(host, port, timeout, &screen).await,
        None => dialer.tcp(host, port, timeout).await,
    };
    done.map_err(|e| failed(e, host, port, None))
}

/// Connect to the first of `addrs` that answers, with no proxy. The
/// attempts start [`ATTEMPT_DELAY`] apart, or at once when the attempt
/// before fails. Gives the index of the address and the stream.
///
/// The policy of the process decides for each address before the first
/// connect, as [`dial_direct`] does. A refused address is never attempted,
/// and its reason names the address.
pub async fn dial_addrs(addrs: &[SocketAddr], timeout: Duration) -> Result<(usize, TcpStream)> {
    for addr in addrs {
        crate::policy::permit(&addr.ip().to_string(), addr.port()).map_err(|refused| {
            crate::exit::fault(crate::exit::Fault::Unavailable, anyhow::Error::new(refused))
        })?;
    }
    pod_proxy::dial_addrs(addrs, timeout)
        .await
        .map_err(|e| error_of(&e))
}

/// [`dial`] with `dialer`, and podnet's words of a failure.
async fn open(dialer: &Dialer, host: &str, port: u16, timeout: Duration) -> Result<BoxedIo> {
    let proxy = dialer.proxy_at(host, port).ok().flatten();
    let done = match screen::FlowScreen::of(host, port) {
        Some(screen) => dialer.stream_screened(host, port, timeout, &screen).await,
        None => dialer.stream(host, port, timeout).await,
    };
    match done {
        Ok((stream, _)) if proxy.is_some() => Ok(Box::new(stream)),
        // A socket to the target itself: a guest that aborts its flow resets it.
        Ok((stream, _)) => Ok(match stream.into_tcp() {
            Ok(tcp) => Box::new(podnet_netns::flows::hold(tcp)),
            Err(other) => Box::new(other),
        }),
        Err(e) => Err(failed(e, host, port, proxy.as_ref())),
    }
}

/// Format a proxy CONNECT refusal consistently across HTTP and WebSocket
/// clients (T-629): `the proxy X refused CONNECT to HOST:PORT with HTTP STATUS`.
pub fn format_connect_refusal(proxy: &str, target: &str, status: u16, reason: &str) -> String {
    if reason.starts_with("SOCKS5") {
        return if proxy.is_empty() || target.is_empty() {
            reason.to_string()
        } else {
            format!("{target} through the proxy {proxy}: {reason}")
        };
    }
    let who = if proxy.is_empty() {
        "the proxy".to_string()
    } else {
        format!("the proxy {proxy}")
    };
    let dest = if target.is_empty() {
        String::new()
    } else {
        format!(" to {target}")
    };
    let status_part = if status > 0 {
        format!(" with HTTP {status}")
    } else {
        String::new()
    };
    match reason.trim() {
        "" => format!("{who} refused CONNECT{dest}{status_part}"),
        reason => format!("{who} refused CONNECT{dest}{status_part}: {reason}"),
    }
}

/// Build an error for a proxy CONNECT refusal with podnet's text, [`Refusal`],
/// and hop, shared by `egress`, `ws`, `relay_reverse`, and `transfer` (T-629).
pub(crate) fn proxy_refusal_error(
    proxy: &str,
    target: &str,
    status: u16,
    reason: &str,
) -> anyhow::Error {
    // #762: a proxy that answers 502 or 504 (a SOCKS5 reply of the far side is
    // a 502) reached out and the target failed: the hop is the target.
    let hop = match status {
        502 | 504 => Hop::Connect,
        _ => Hop::Proxy,
    };
    let refusal = Refusal::for_connect(proxy, target, status, reason);
    let dial = DialError::ProxyRefused {
        proxy: proxy.to_string(),
        target: target.to_string(),
        status,
        reason: reason.to_string(),
    };
    hop::at(hop, anyhow::Error::new(RefusedDial { refusal, dial }))
}

/// A failed dial in podnet's words: through a proxy, `HOST:PORT through
/// the proxy URL`, at the hop `proxy`, with its [`Refusal`]; directly,
/// `connecting to HOST:PORT`, at the hop `dns` when the name did not
/// resolve.
fn failed(e: DialError, host: &str, port: u16, proxy: Option<&Proxy>) -> anyhow::Error {
    let at = pod_proxy::authority(host, port);
    match proxy {
        Some(proxy) => {
            let e = proxy_named_once(e);
            if let DialError::ProxyRefused { status, reason, .. } = &e {
                return proxy_refusal_error(&proxy.label(), &at, *status, reason);
            }
            let err = match &e {
                // #754: the last line of the stderr of an exec command can
                // hold the words of the command.
                DialError::ProxyExited { word, status, said } => {
                    error_of(&DialError::ProxyExited {
                        word: word.clone(),
                        status: status.clone(),
                        said: crate::report::mask(said),
                    })
                }
                _ => error_of(&e),
            };
            hop::at(
                Hop::Proxy,
                err.context(format!("{at} through the proxy {}", proxy.label())),
            )
        }
        None => {
            let stage = e.stage_and_class().0;
            // A timeout of the dial already names the step (`connecting to
            // HOST:PORT timed out ...`): name it once (T-452).
            let words = format!("connecting to {at}");
            let err = error_of(&e);
            // #753 (podcrates v0.86.0): the line of a name that does not
            // resolve names the host itself; no lead that names it again.
            let err = match err.to_string().starts_with(&words) || stage == Stage::Dns {
                true => err,
                false => err.context(words),
            };
            match stage {
                Stage::Dns => hop::at(Hop::Dns, err),
                Stage::Proxy => hop::at(Hop::Proxy, err),
                _ => err,
            }
        }
    }
}

/// Find a [`DialError`] in `err`, including inside [`RefusedDial`] and
/// [`hop::AtHop`].
fn dial_error_in(err: &anyhow::Error) -> Option<&DialError> {
    err.chain().find_map(|e| {
        e.downcast_ref::<DialError>()
            .or_else(|| e.downcast_ref::<RefusedDial>().map(|r| &r.dial))
            .or_else(|| {
                e.downcast_ref::<hop::AtHop>()
                    .and_then(|h| dial_error_in(h.inner()))
            })
    })
}

/// A failed dial `e` of podnet as the [`Failure`] of a [`Dial`]: the stage
/// of its hop (else `stage`), and the text of its chain, each cause once.
/// A dial that failed at the proxy has its [`DialError`] as the cause (a
/// refusal of the proxy as a [`Failure::said`]):
/// `pod-ws` keeps a cause of that type as it is, and makes any other cause
/// a `Connect` with no stage (GitHub #697).
pub(crate) fn dial_failure(e: anyhow::Error, stage: Stage, class: Class) -> Failure {
    let stage = match hop::of(&e) {
        Some(Hop::Proxy) => Stage::Proxy,
        Some(Hop::Dns) => Stage::Dns,
        _ => stage,
    };
    let text = crate::exit::text(&e);
    // A proxy refusal and a time limit keep their DialError as the cause so
    // pod-ws preserves ProxyRefused (T-629) and timeout duration (#761).
    let dial = dial_error_in(&e);
    let typed = match (stage, dial) {
        (Stage::Proxy, Some(dial)) => Some(dial.clone()),
        (_, Some(dial @ (DialError::Timeout { .. } | DialError::ProxyRefused { .. }))) => {
            Some(dial.clone())
        }
        _ => None,
    };
    match typed {
        // GitHub #865 (PodUtils/podcrates@T-1972): the text says the refusal
        // in the words of podnet; a join of the chain does not name the
        // typed cause again.
        Some(dial @ DialError::ProxyRefused { .. }) => Failure::said(stage, class, text, dial),
        Some(dial) => Failure::caused(stage, class, text, dial),
        None => Failure::caused(stage, class, text, e),
    }
}

/// The class of a failed dial `e` (GitHub #719): the class of the
/// [`DialError`] in its chain (a time limit, a refusal, a name with no
/// address), else the class of its error of I/O, else `default`.
pub(crate) fn class_of(e: &anyhow::Error, default: Class) -> Class {
    if let Some(dial) = dial_error_in(e) {
        return dial.stage_and_class().1;
    }
    match e.chain().find_map(|c| c.downcast_ref::<std::io::Error>()) {
        Some(io) => Class::of_io(io.kind()),
        None => default,
    }
}

/// `e` with the proxy named once: pod-proxy writes `could not reach the
/// proxy P: could not connect to P: ...` (GitHub #697).
fn proxy_named_once(e: DialError) -> DialError {
    match e {
        DialError::ProxyUnreachable { proxy, detail } => {
            let lead = format!("could not connect to {proxy}");
            let detail = pod_core::failure::strip_lead(&detail, &lead).to_string();
            DialError::ProxyUnreachable { proxy, detail }
        }
        other => other,
    }
}

/// The error of a dial: when every address failed, the error of I/O of the
/// last one, with its kind and the words of each address (`podnet doctor`
/// reads a refusal of this host by the kind); else the error of the dial.
fn error_of(e: &DialError) -> anyhow::Error {
    match e {
        DialError::Connect {
            kind: Some(kind),
            detail,
            ..
        } => anyhow::Error::new(std::io::Error::new(*kind, detail.clone())),
        _ => anyhow::Error::new(e.clone()),
    }
}

/// A proxy answered and refused the connection: an HTTP status that is not
/// 2xx (`status`), or a SOCKS5 refusal (`status` 0). A lost connection is
/// not a refusal.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub status: u16,
    pub text: String,
}

impl Refusal {
    /// The refusal of a proxy's `status` and `reason` (`pod-proxy` gives a
    /// SOCKS5 refusal the status of its HTTP case, and a reason that starts
    /// with `SOCKS5`).
    #[cfg(test)]
    pub(crate) fn of(status: u16, reason: &str) -> Refusal {
        Self::for_connect("", "", status, reason)
    }

    /// The refusal of a proxy `proxy` for `target` with `status` and `reason`.
    pub(crate) fn for_connect(proxy: &str, target: &str, status: u16, reason: &str) -> Refusal {
        let code = if reason.starts_with("SOCKS5") {
            0
        } else {
            status
        };
        Refusal {
            status: code,
            text: format_connect_refusal(proxy, target, code, reason),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Refusal {}

/// Holds podnet's [`Refusal`] beside the underlying [`DialError`] so
/// `Display` prints only podnet's text while `dial_failure` and `class_of`
/// still recover `DialError::ProxyRefused`.
#[derive(Debug)]
struct RefusedDial {
    refusal: Refusal,
    dial: DialError,
}

impl std::fmt::Display for RefusedDial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.refusal.text)
    }
}

impl std::error::Error for RefusedDial {}

/// The refusal of a proxy in the chain of `err`, if there is one.
pub fn refusal(err: &anyhow::Error) -> Option<&Refusal> {
    // An error with a hop holds the refusal in its own chain.
    err.chain().find_map(|e| {
        e.downcast_ref::<Refusal>()
            .or_else(|| e.downcast_ref::<RefusedDial>().map(|r| &r.refusal))
            .or_else(|| {
                e.downcast_ref::<hop::AtHop>()
                    .and_then(|h| refusal(h.inner()))
            })
    })
}

/// The dial of podnet for a crate that takes a [`Dial`] (the HTTP client of
/// [`crate::fetch`]): [`dial`], through `via` or the choice of the process,
/// with podnet's words; the error is the cause of the failure.
pub struct Egress {
    via: Option<Proxy>,
    /// A dialer in place of the way of the process (a test, T-674).
    own: Option<Arc<Dialer>>,
}

/// The datagrams of a way, with the policy of the process in front of each
/// send (EGRESS-3 and EGRESS-4). A peer-supplied UDP target is refused with
/// its reason before any datagram leaves.
#[derive(Debug)]
pub struct CheckedDatagrams {
    inner: Arc<dyn pod_core::Datagrams>,
}

impl CheckedDatagrams {
    /// Wrap `inner`.
    pub fn new(inner: Arc<dyn pod_core::Datagrams>) -> CheckedDatagrams {
        CheckedDatagrams { inner }
    }
}

impl pod_core::Datagrams for CheckedDatagrams {
    fn poll_writable(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.inner.poll_writable(cx)
    }

    fn try_send(&self, transmit: &pod_core::Transmit<'_>) -> std::io::Result<()> {
        crate::policy::permit_io(
            &transmit.destination.ip().to_string(),
            transmit.destination.port(),
        )?;
        self.inner.try_send(transmit)
    }

    fn poll_recv(
        &self,
        cx: &mut std::task::Context<'_>,
        bufs: &mut [std::io::IoSliceMut<'_>],
        meta: &mut [pod_core::RecvMeta],
    ) -> std::task::Poll<std::io::Result<usize>> {
        self.inner.poll_recv(cx, bufs, meta)
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        self.inner.max_transmit_segments()
    }

    fn max_receive_segments(&self) -> usize {
        self.inner.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}

/// The dial of the process, or through `via` alone.
pub fn egress(via: Option<Proxy>) -> Arc<dyn Dial> {
    Arc::new(Egress { via, own: None })
}

/// The way of a process whose proxy variables `get` gives, with `tls` and
/// `trust` for an `https://` proxy: a test of the network `process` that
/// changes no variable of the process (T-674).
#[cfg(test)]
pub(crate) fn process_with(
    get: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    tls: Arc<pod_tls::Context>,
    trust: pod_tls::Trust,
) -> Arc<dyn Dial> {
    let env = vars::read(get);
    let mut settings = Settings::new("podnet", pod_proxy::ProxyChoice::FromEnvironment(env));
    settings.lowat = None;
    let dialer = Dialer::new(settings, crate::resolve::plain()).with_proxy_tls(tls, trust);
    let own = Some(Arc::new(dialer.with_observer(counters())));
    Arc::new(Egress { via: None, own })
}

/// The way out of one request through `proxy`, or the client's with none
/// ([`pod_proxy::client::Request::via`]).
pub fn via(proxy: Option<&Proxy>) -> Option<Arc<dyn Dial>> {
    proxy.map(|p| egress(Some(p.clone())))
}

impl Dial for Egress {
    fn label(&self) -> String {
        match (&self.via, &self.own) {
            (Some(proxy), _) => proxy.label(),
            (None, own) => own.as_deref().unwrap_or(&way().dialer).label(),
        }
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        match &self.via {
            Some(proxy) => Some(proxy.to_string()),
            None => proxy_for(&target.host(), target.port()).map(|p| p.to_string()),
        }
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let limit = deadline.saturating_duration_since(Instant::now());
            let (host, port) = (target.host(), target.port());
            let done = match &self.own {
                Some(own) => match crate::policy::permit_fault(&host, port) {
                    Ok(()) => open(own, &host, port, limit).await,
                    Err(e) => Err(e),
                },
                None => dial(&host, port, self.via.as_ref(), limit).await,
            };
            match done {
                Ok(io) => Ok(Connected::new(Box::new(io))),
                Err(e) => {
                    let class = class_of(&e, Class::Unavailable);
                    Err(dial_failure(e, Stage::Connect, class))
                }
            }
        })
    }

    fn names_inside(&self) -> bool {
        match &self.via {
            Some(proxy) => proxy.kind() != (ProxyKind::Socks5 { remote_dns: false }),
            None => self.own.as_deref().unwrap_or(&way().dialer).names_inside(),
        }
    }

    /// True when the settings in effect send UDP direct (`Egress::udp_refusal`).
    fn carries_udp(&self) -> bool {
        self.udp_refusal().is_none()
    }

    /// GitHub #746: the way of the process carries UDP when it has no proxy
    /// (an IPv4 socket of the system, as the dialer `Direct`); a proxy
    /// carries no UDP, and the refusal names it.
    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn pod_core::Datagrams>, Failure>> {
        match self.udp_refusal() {
            None => Box::pin(async move {
                let any = std::net::SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, 0));
                let socket = crate::network::SystemDatagrams::bind(any)
                    .await
                    .map_err(|e| {
                        Failure::io(Stage::Connect, format!("a UDP socket on {any}"), e)
                    })?;
                Ok(Arc::new(CheckedDatagrams::new(Arc::new(socket)))
                    as Arc<dyn pod_core::Datagrams>)
            }),
            Some(text) => {
                Box::pin(async move { Err(Failure::new(Stage::Connect, Class::Unsupported, text)) })
            }
        }
    }
}

/// The counters of the decisions of [`crate::decisions`].
struct Counters;

/// [`Counters`], for a dialer or a resolver.
pub(crate) fn counters() -> Arc<dyn pod_core::Observer> {
    Arc::new(Counters)
}

impl pod_core::Observer for Counters {
    fn decision(&self, decision: &'static str, outcome: &str) {
        crate::decisions::count(decision, outcome);
    }
}

/// The status line of a proxy answer to `CONNECT` (the fuzz target).
pub(crate) fn parse_status(head: &[u8]) -> Result<u16> {
    let line = String::from_utf8_lossy(head);
    let (status, _) = pod_proxy::http::parse_status_line(&line).map_err(anyhow::Error::msg)?;
    Ok(status)
}

pub mod screen;
mod udp;
mod vars;

#[cfg(test)]
#[path = "egress_tests.rs"]
mod tests;

/// T-629 (GitHub #795): a proxy that refuses CONNECT with 403 or 407 names
/// the proxy and the target port across connect, relay connect, send, and
/// bench, never "could not reach the proxy", and gives the right hint.
#[cfg(test)]
#[test]
fn a_connect_refused_by_the_proxy_names_the_target() {
    tests::check_connect_refused_names_the_target();
}
