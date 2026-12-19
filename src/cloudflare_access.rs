//! The way out through a Cloudflare tunnel that has a `socks-proxy` origin,
//! for a host whose proxy terminates TLS. Podnet opens one WebSocket stream to
//! Cloudflare for each outbound connection and speaks SOCKS5 to the origin on
//! that stream, with no local listener.
//!
//! Podnet checks the TLS to Cloudflare with the roots of `--ca-file` or
//! `SSL_CERT_FILE`: the proxy of the host can terminate it. The TLS of WARP,
//! its client certificate and its pinned key stay end to end inside the
//! WebSocket stream. The origin of the tunnel dials the WARP endpoints, and
//! podnet needs no third-party relay.
//!
//! `--cloudflare-access HOST[,HOST...]` names a primary tunnel and any backup
//! tunnels. A dial tries the last tunnel that worked first, then the others
//! in the list, so one changed or unavailable host does not stop the bridge.

use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_core::{BoxFuture, Class, Connected, Dial, Failure, Stage, Target};
use pod_dns::Resolver;
use pod_egress::cloudflare::{self, Access, Tunnel};
use pod_egress::AtEnd;
use pod_proxy::{Dialer, Environment, Origin, Proxy};
use pod_tls::Trust;
use pod_ws::{Frame, RelaySession, SessionError, Way};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::Instant;

use crate::egress::{self, Egress, ProxyChoice};
use crate::exit::Fault;
use crate::trust;

/// The user agent of the WebSocket upgrade to Cloudflare.
const USER_AGENT: &str = concat!("podnet/", env!("CARGO_PKG_VERSION"));
/// The largest binary message of one tunnel stream write.
const WRITE_CHUNK: usize = 16 * 1024;
/// The bound of each step of the open of one tunnel session, as cloudflared's
/// dial.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);
/// The bound of each read of a session: three Pings of the origin (each 54 s)
/// that did not come.
const IDLE: Duration = Duration::from_secs(3 * 54);
/// The name that the process way shows in logs and errors. Podnet binds no
/// listener on it: every dial of the process uses the bridge directly.
const WAY_LABEL: &str = "socks5h://cloudflare-access.invalid:443";

/// The global flags that a detached child (`warp up`, `warp tun --detach`)
/// needs to start the same bridge.
static FORWARD: OnceLock<Vec<String>> = OnceLock::new();
/// The explicit proxy of `--proxy` for the child, in its environment: a
/// password never goes in its command line.
static FORWARD_PROXY: OnceLock<String> = OnceLock::new();
/// The bridge of the process, once `--cloudflare-access` starts it.
static BRIDGE: OnceLock<Arc<BridgeDial>> = OnceLock::new();

/// The global arguments that a detached child needs for the same bridge.
pub fn forward_args(argv: &mut Vec<String>) {
    if let Some(flags) = FORWARD.get() {
        argv.extend(flags.iter().cloned());
    }
}

/// The variable and its value for a detached child: the explicit proxy of
/// `--proxy` in `PODNET_PROXY`, so that its command line holds no password.
pub fn child_env() -> Option<(&'static str, &'static str)> {
    FORWARD_PROXY
        .get()
        .map(|proxy| ("PODNET_PROXY", proxy.as_str()))
}

/// Save the flags and the proxy for the detached children of this process.
fn remember(
    host: &str,
    client_id_file: Option<&Path>,
    client_secret_file: Option<&Path>,
    proxy: Option<&str>,
    no_proxy: bool,
    ca_file: Option<&Path>,
) {
    let mut flags = vec!["--cloudflare-access".to_string(), host.to_string()];
    for (flag, path) in [
        ("--cloudflare-access-client-id-file", client_id_file),
        ("--cloudflare-access-client-secret-file", client_secret_file),
        ("--ca-file", ca_file),
    ] {
        if let Some(path) = path {
            flags.push(flag.into());
            flags.push(path.display().to_string());
        }
    }
    if no_proxy {
        flags.push("--no-proxy".into());
    }
    let _ = FORWARD.set(flags);
    if let Some(spec) = proxy {
        let _ = FORWARD_PROXY.set(spec.to_string());
    }
}

/// Start the bridge to the tunnel of `host` (or the tunnel list
/// `host1,host2,...`), and make it the way out of the process. Each outbound
/// connection is one WebSocket stream to Cloudflare (`cloudflared access
/// tcp`), and the origin of the tunnel serves it as `socks-proxy`.
///
/// `proxy` is the explicit proxy for the connection to Cloudflare, and
/// `no_proxy` makes that connection direct. Without them, podnet reads the
/// proxy variables and the files of tools as for each other connection.
/// `client_id_file` and `client_secret_file` give the service token of
/// Cloudflare Access; give both or neither.
pub fn start(
    host: &str,
    client_id_file: Option<&Path>,
    client_secret_file: Option<&Path>,
    proxy: Option<&str>,
    no_proxy: bool,
    ca_file: Option<&Path>,
) -> Result<()> {
    let access = access_of(client_id_file, client_secret_file)?;
    // A roots file that cannot be used fails here (exit 78), not on the first
    // connection.
    trust::context()
        .client_config_with(&[], &[])
        .map_err(|err| trust::config_fault("", &err))?;
    let hosts = hosts_of(host)?;
    let (base, resolver) = base_way(proxy, no_proxy)?;
    let outer: Arc<dyn Dial> = Arc::new(Egress {
        via: None,
        own: Some(Arc::new(base)),
    });
    let way = Way::new(trust::context().clone(), outer, USER_AGENT).with_records(resolver);
    let trust = trust::ech_trust();
    // A host or a credential that cannot go in the request fails here (exit
    // 78), before the first connection.
    for name in &hosts {
        Tunnel::new(
            name,
            access.clone(),
            way.clone(),
            trust.clone(),
            AtEnd::AfterPeer,
        )
        .map_err(anyhow::Error::new)?;
    }
    let bridge = Arc::new(BridgeDial {
        hosts,
        access,
        way,
        trust,
        preferred: AtomicUsize::new(0),
    });
    install(&bridge)?;
    let _ = BRIDGE.set(bridge);
    remember(
        host,
        client_id_file,
        client_secret_file,
        proxy,
        no_proxy,
        ca_file,
    );
    Ok(())
}

/// The dial of the process through the bridge when it is set, else through
/// `dialer`. `egress::dial` calls it for a target with no explicit proxy.
pub(crate) async fn dial_or_open(
    host: &str,
    port: u16,
    timeout: Duration,
    dialer: &Dialer,
) -> Result<crate::net::BoxedIo> {
    if let Some(result) = dial_if_set(host, port, timeout).await {
        return result;
    }
    crate::egress::open(dialer, host, port, timeout).await
}

/// One outbound connection of the process, through the bridge, when
/// `--cloudflare-access` started it. `None` for every other process.
pub(crate) async fn dial_if_set(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Option<Result<crate::net::BoxedIo>> {
    let bridge = BRIDGE.get()?.clone();
    let target = Target::new(host, port);
    let deadline = Instant::now() + timeout;
    Some(
        bridge
            .open(&target, deadline)
            .await
            .map(|io| Box::new(io) as crate::net::BoxedIo)
            .map_err(anyhow::Error::new),
    )
}

/// The host names of `--cloudflare-access`: one name, or a comma-separated
/// list whose first name is the primary and the rest are backups.
fn hosts_of(list: &str) -> Result<Vec<String>> {
    let hosts: Vec<String> = list.split(',').map(str::trim).map(str::to_string).collect();
    if hosts.iter().any(String::is_empty) {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!("--cloudflare-access has an empty host name"),
        ));
    }
    Ok(hosts)
}

/// The service token of Cloudflare Access, or no credentials for a tunnel
/// with no Access policy.
fn access_of(client_id: Option<&Path>, client_secret: Option<&Path>) -> Result<Access> {
    match (client_id, client_secret) {
        (Some(id), Some(secret)) => {
            Access::service_token_files(id, secret).map_err(anyhow::Error::new)
        }
        (None, None) => Ok(Access::default()),
        _ => Err(crate::exit::fault(
            Fault::Usage,
            anyhow!(
                "--cloudflare-access-client-id-file and --cloudflare-access-client-secret-file go together"
            ),
        )),
    }
}

/// The dialer and the resolver of the connection to Cloudflare, from the
/// flags of the process: an explicit proxy, a direct connection, or the proxy
/// of the environment and the files of tools.
pub(crate) fn base_way(proxy: Option<&str>, no_proxy: bool) -> Result<(Dialer, Arc<Resolver>)> {
    let choice = if let Some(spec) = proxy {
        // As `--proxy` on the command line: a value with no scheme is a usage
        // error (issue 95), and a secret part is hidden from the report.
        if !spec.contains("://") && !spec.contains("+unix:") && !spec.contains("+exec:") {
            let shown = match spec.rsplit_once('@') {
                Some((_, host)) => format!("***@{host}"),
                None => spec.to_string(),
            };
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!(
                    "--proxy (or PODNET_PROXY) {shown:?} has no scheme; give http://, https://, socks5:// or socks5h://HOST:PORT"
                ),
            ));
        }
        egress::hide_secrets(spec);
        egress::check_unix_path(spec)?;
        let env = Environment::read_with(&egress::guarded_var, egress::rules())
            .with_proxy(spec, Origin::User("--proxy".into()));
        if let Some(Err(why)) = env.proxy.as_ref().map(|given| &given.value) {
            anyhow::bail!("{why}");
        }
        pod_proxy::ProxyChoice::FromEnvironment(env)
    } else if no_proxy {
        pod_proxy::ProxyChoice::Direct
    } else {
        let env = Environment::read_with(&egress::guarded_var, egress::rules())
            .or_detected(&egress::guarded_var, &pod_proxy::detect::read_file);
        pod_proxy::ProxyChoice::FromEnvironment(env)
    };
    Ok(egress::dialer_and_resolver(choice))
}

/// Make the bridge the processor's way out, with the rules of `NO_PROXY` for
/// the targets of the process. The process way keeps a proxy label for the
/// rules and the route checks, and its resolver asks DoH through the bridge.
fn install(bridge: &Arc<BridgeDial>) -> Result<()> {
    let proxy = Proxy::parse(WAY_LABEL).map_err(anyhow::Error::msg)?;
    let env = Environment::read_with(&egress::guarded_var, egress::rules())
        .with_proxy(WAY_LABEL, Origin::User("--cloudflare-access".into()));
    let (dialer, _) = egress::dialer_and_resolver(pod_proxy::ProxyChoice::FromEnvironment(env));
    let dial: Arc<dyn Dial> = bridge.clone();
    let resolver = Arc::new(crate::resolve::with_doh(dial));
    egress::set_way(ProxyChoice::Via(proxy), dialer, resolver);
    tracing::debug!(hosts = %bridge.label(), "the way out is the Cloudflare Access bridge");
    Ok(())
}

/// The dial of the bridge: one WebSocket session to the tunnel of a host,
/// then the SOCKS5 exchange with its origin for the target.
struct BridgeDial {
    hosts: Vec<String>,
    access: Access,
    way: Way,
    trust: Trust,
    preferred: AtomicUsize,
}

impl Dial for BridgeDial {
    fn label(&self) -> String {
        format!("cloudflare-access://{}", self.hosts.join(","))
    }

    fn proxy_label(&self, _target: &Target) -> Option<String> {
        Some(self.label())
    }

    fn names_inside(&self) -> bool {
        true
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, std::result::Result<Connected, Failure>> {
        Box::pin(async move {
            let io = self.open(target, deadline).await?;
            Ok(Connected::new(Box::new(io)))
        })
    }
}

impl BridgeDial {
    /// One session of the tunnel of the preferred host, or of the next host
    /// of the list when that one does not answer, with its SOCKS5 exchange
    /// to `target` done.
    async fn open(
        &self,
        target: &Target,
        deadline: Instant,
    ) -> std::result::Result<BridgeIo, Failure> {
        let count = self.hosts.len();
        let start = self.preferred.load(Ordering::Relaxed) % count;
        let mut first: Option<Failure> = None;
        for offset in 0..count {
            let index = (start + offset) % count;
            let host = &self.hosts[index];
            match self.dial_host(host, target, deadline).await {
                Ok(io) => {
                    if index != start {
                        tracing::debug!(host = %host, "a backup Cloudflare tunnel host answered");
                    }
                    self.preferred.store(index, Ordering::Relaxed);
                    return Ok(io);
                }
                Err(failure) => {
                    if first.is_none() {
                        first = Some(failure);
                    }
                }
            }
        }
        Err(first.expect("the host list is not empty"))
    }

    async fn dial_host(
        &self,
        host: &str,
        target: &Target,
        deadline: Instant,
    ) -> std::result::Result<BridgeIo, Failure> {
        let now = Instant::now();
        if deadline <= now {
            return Err(open_timeout(host));
        }
        let remaining = deadline.saturating_duration_since(now);
        let attempt = async {
            let session = cloudflare::connect(
                host,
                &self.access,
                &self.way,
                &self.trust,
                remaining.min(OPEN_TIMEOUT),
                Some(IDLE),
            )
            .await
            .map_err(|err| cloudflare::failure(host, err))?;
            let mut io = BridgeIo::new(session);
            socks5_connect(&mut io, host, target).await?;
            Ok(io)
        };
        match tokio::time::timeout(remaining, attempt).await {
            Ok(result) => result,
            Err(_) => Err(open_timeout(host)),
        }
    }
}

fn open_timeout(host: &str) -> Failure {
    Failure::new(
        Stage::Connect,
        Class::Timeout,
        format!("the Cloudflare tunnel of {host} timed out while it opened a session"),
    )
}

/// A byte stream of one WebSocket session, with no pipe in memory and no
/// local socket: each write is one binary message (up to 16 KiB each), and
/// each message of the origin is read as bytes.
type BridgeRead = Pin<Box<dyn Future<Output = std::result::Result<Frame, SessionError>> + Send>>;
type BridgeWrite =
    Pin<Box<dyn Future<Output = (std::result::Result<(), SessionError>, usize)> + Send>>;

struct BridgeIo {
    session: Arc<RelaySession>,
    payload: Vec<u8>,
    pos: usize,
    read: Option<BridgeRead>,
    write: Option<BridgeWrite>,
    ended: bool,
}

impl BridgeIo {
    fn new(session: RelaySession) -> BridgeIo {
        BridgeIo {
            session: Arc::new(session),
            payload: Vec::new(),
            pos: 0,
            read: None,
            write: None,
            ended: false,
        }
    }
}

impl AsyncRead for BridgeIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            if this.pos < this.payload.len() {
                let rest = &this.payload[this.pos..];
                let n = rest.len().min(buf.remaining());
                buf.put_slice(&rest[..n]);
                this.pos += n;
                if this.pos >= this.payload.len() {
                    this.payload.clear();
                    this.pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if this.ended {
                return Poll::Ready(Ok(()));
            }
            if this.read.is_none() {
                let session = this.session.clone();
                this.read = Some(Box::pin(async move { session.read_frame().await }));
            }
            let ready = {
                let future = this.read.as_mut().expect("the read future");
                match future.as_mut().poll(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(result) => result,
                }
            };
            this.read = None;
            match ready {
                Ok(frame) if frame.opcode == pod_ws::frame::OPCODE_CLOSE => {
                    this.ended = true;
                    return Poll::Ready(Ok(()));
                }
                Ok(frame) => {
                    this.payload = frame.payload;
                    this.pos = 0;
                }
                Err(error) => {
                    tracing::debug!(error = %error, "a Cloudflare tunnel session ended");
                    this.ended = true;
                    return Poll::Ready(Ok(()));
                }
            }
        }
    }
}

impl AsyncWrite for BridgeIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if this.ended {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the Cloudflare tunnel session ended",
            )));
        }
        if this.write.is_none() {
            let len = buf.len().min(WRITE_CHUNK);
            let data = buf[..len].to_vec();
            let session = this.session.clone();
            this.write = Some(Box::pin(async move {
                let result = session.send_binary(&data).await;
                (result, len)
            }));
        }
        let ready = {
            let future = this.write.as_mut().expect("the write future");
            match future.as_mut().poll(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(result) => result,
            }
        };
        this.write = None;
        match ready {
            (Ok(()), len) => Poll::Ready(Ok(len)),
            (Err(error), _) => {
                this.ended = true;
                Poll::Ready(Err(session_io_error(error)))
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if let Some(future) = this.write.as_mut() {
            match future.as_mut().poll(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready((result, _)) => {
                    this.write = None;
                    if let Err(error) = result {
                        this.ended = true;
                        return Poll::Ready(Err(session_io_error(error)));
                    }
                }
            }
        }
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

fn session_io_error(error: SessionError) -> io::Error {
    match error {
        SessionError::Io { kind, text } => io::Error::new(kind, text),
        other => io::Error::new(io::ErrorKind::ConnectionReset, other.to_string()),
    }
}

/// The SOCKS5 greeting and CONNECT request in one write, so that a session
/// pays one round trip less on the way to the origin. The origin reads the
/// request after its method answer; the bytes stay in the stream in between.
async fn socks5_connect(
    io: &mut BridgeIo,
    tunnel: &str,
    target: &Target,
) -> std::result::Result<(), Failure> {
    let mut request = Vec::with_capacity(64 + target.host().len());
    request.extend_from_slice(&[0x05, 0x01, 0x00]);
    match target {
        Target::Name { host, port } => {
            if host.is_empty() || host.len() > 255 {
                return Err(socks_failure(
                    tunnel,
                    target,
                    "the host name does not fit in a SOCKS5 request",
                ));
            }
            request.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host.len() as u8]);
            request.extend_from_slice(host.as_bytes());
            request.extend_from_slice(&port.to_be_bytes());
        }
        Target::Addr(addr) => {
            match addr.ip() {
                IpAddr::V4(ip) => {
                    request.extend_from_slice(&[0x05, 0x01, 0x00, 0x01]);
                    request.extend_from_slice(&ip.octets());
                }
                IpAddr::V6(ip) => {
                    request.extend_from_slice(&[0x05, 0x01, 0x00, 0x04]);
                    request.extend_from_slice(&ip.octets());
                }
            }
            request.extend_from_slice(&addr.port().to_be_bytes());
        }
    }
    io.write_all(&request)
        .await
        .map_err(|error| socks_io_failure(tunnel, target, "writing the SOCKS5 request", error))?;
    let mut method = [0u8; 2];
    io.read_exact(&mut method).await.map_err(|error| {
        socks_io_failure(tunnel, target, "reading the SOCKS5 method answer", error)
    })?;
    if method[0] != 0x05 {
        return Err(socks_failure(
            tunnel,
            target,
            &format!("the origin answered SOCKS version {}", method[0]),
        ));
    }
    if method[1] != 0x00 {
        return Err(socks_failure(
            tunnel,
            target,
            "the origin accepts no SOCKS5 authentication method that podnet offers",
        ));
    }
    let mut reply = [0u8; 4];
    io.read_exact(&mut reply)
        .await
        .map_err(|error| socks_io_failure(tunnel, target, "reading the SOCKS5 reply", error))?;
    if reply[0] != 0x05 {
        return Err(socks_failure(
            tunnel,
            target,
            &format!("the origin answered SOCKS version {}", reply[0]),
        ));
    }
    if reply[1] != 0x00 {
        return Err(socks_failure(
            tunnel,
            target,
            &format!("SOCKS5: {}", socks_reply_text(reply[1])),
        ));
    }
    let rest = match reply[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut len = [0u8; 1];
            io.read_exact(&mut len).await.map_err(|error| {
                socks_io_failure(tunnel, target, "reading the SOCKS5 reply address", error)
            })?;
            usize::from(len[0]) + 2
        }
        other => {
            return Err(socks_failure(
                tunnel,
                target,
                &format!("the origin gave address type {other:#x}"),
            ));
        }
    };
    let mut drain = [0u8; 18];
    io.read_exact(&mut drain[..rest]).await.map_err(|error| {
        socks_io_failure(tunnel, target, "reading the SOCKS5 reply address", error)
    })?;
    Ok(())
}

fn socks_reply_text(code: u8) -> &'static str {
    match code {
        0x01 => "general failure",
        0x02 => "connection not allowed by ruleset",
        0x03 => "network unreachable",
        0x04 => "host unreachable",
        0x05 => "connection refused",
        0x06 => "TTL expired",
        0x07 => "command not supported",
        0x08 => "address type not supported",
        _ => "unknown error",
    }
}

fn socks_failure(tunnel: &str, target: &Target, why: &str) -> Failure {
    Failure::new(
        Stage::Proxy,
        Class::Unavailable,
        format!("the Cloudflare tunnel of {tunnel} could not connect to {target}: {why}"),
    )
}

fn socks_io_failure(tunnel: &str, target: &Target, step: &str, error: io::Error) -> Failure {
    Failure::new(
        Stage::WebSocket,
        Class::Unavailable,
        format!("the Cloudflare tunnel of {tunnel} ended while {step} for {target}: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_token_needs_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let id = dir.path().join("id");
        let secret = dir.path().join("secret");
        std::fs::write(&id, "test-client-id\n").unwrap();
        std::fs::write(&secret, "test-secret\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&id, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let one = access_of(Some(&id), None).unwrap_err();
        assert_eq!(crate::exit::code_of(&one), 64);
        let both = access_of(Some(&id), Some(&secret)).unwrap();
        assert!(both.client_id.is_some() && both.client_secret.is_some());
        let shown = format!("{both:?}");
        assert!(
            !shown.contains("test-client-id") && !shown.contains("test-secret"),
            "{shown}"
        );
        assert!(access_of(None, None).unwrap().client_id.is_none());
    }

    #[test]
    fn a_bad_proxy_is_a_configuration_error() {
        assert!(base_way(Some("notaurl"), false).is_err());
        let err = base_way(Some("socks5h+unix://user:hunter2@x"), false).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 64, "{err:#}");
        assert!(base_way(None, true).is_ok());
    }

    #[test]
    fn a_bad_host_is_a_configuration_error() {
        let err = start("bad/host", None, None, None, true, None).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
    }

    #[test]
    fn a_host_list_holds_the_primary_and_the_backups() {
        assert_eq!(
            hosts_of(" a.trycloudflare.com , b.trycloudflare.com ").unwrap(),
            vec!["a.trycloudflare.com", "b.trycloudflare.com"]
        );
        for bad in ["", "a,,b", ","] {
            let err = hosts_of(bad).unwrap_err();
            assert_eq!(crate::exit::code_of(&err), 78, "{bad:?}: {err:#}");
        }
    }
}
