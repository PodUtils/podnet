//! TCP through a Cloudflare tunnel that publishes a `socks-proxy` (or a
//! `tcp://` SOCKS5 server) origin, using `pod-egress::cloudflare`.
//!
//! Each outbound stream opens one WebSocket session to `wss://HOST/` (with no
//! local listener or loopback bind) and pipelines the SOCKS5 greeting and
//! `CONNECT` request in one write. The outer TLS to Cloudflare honors
//! `--ca-file` / `SSL_CERT_FILE` and the host proxy (`--proxy` /
//! `HTTPS_PROXY`), while inner WARP mTLS and SPKI pinning remain end to end
//! inside the WebSocket stream.
//!
//! A comma-separated host list (`HOST1,HOST2`) provides failover: each dial
//! tries the last tunnel that worked first, then the remaining hosts in order.
//! Exposed both as a `pod-warp` carrier (`--cloudflare-access HOST`) and as
//! the `cfaccess://HOST[,HOST...]` network scheme for `podnet route`.

use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_core::{BoxFuture, Class, Connected, Dial, Failure, Stage, Target};
use pod_egress::cloudflare::{self, Access, Tunnel};
use pod_egress::AtEnd;
use pod_tls::Trust;
use pod_ws::{Frame, RelaySession, SessionError, Way as WsWay};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::Instant;

use super::secret::{self, Get};
use super::usage;
use crate::exit::Fault;
use crate::network::{Check, Link, Way};
use crate::trust;

/// The environment variable for `--cloudflare-access`.
pub const HOST_VARIABLE: &str = "PODNET_CLOUDFLARE_ACCESS";
/// The environment variable for `--cloudflare-access-client-id-file`.
pub const CLIENT_ID_FILE_VARIABLE: &str = "PODNET_CLOUDFLARE_ACCESS_CLIENT_ID_FILE";
/// The environment variable for `--cloudflare-access-client-secret-file`.
pub const CLIENT_SECRET_FILE_VARIABLE: &str = "PODNET_CLOUDFLARE_ACCESS_CLIENT_SECRET_FILE";

/// The user agent of the WebSocket upgrade to Cloudflare.
const USER_AGENT: &str = concat!("podnet/", env!("CARGO_PKG_VERSION"));
/// The largest binary message of one tunnel stream write (cloudflared 16 KiB limit).
const WRITE_CHUNK: usize = cloudflare::MAX_MESSAGE;
/// The bound of each step of opening one tunnel session.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);
/// The idle read bound: three origin Pings (each 54 s) without an answer.
const IDLE: Duration = Duration::from_secs(3 * 54);

/// A parsed `cfaccess://HOST[,HOST...]` network spec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Spec {
    pub(super) hosts: Vec<String>,
}

impl Spec {
    pub(super) fn label(&self) -> String {
        format!("cfaccess://{}", self.hosts.join(","))
    }

    pub(super) fn checks(&self) -> Vec<Check> {
        self.hosts
            .first()
            .map(|host| {
                vec![Check {
                    name: "cloudflare-access".into(),
                    target: Target::new(host, cloudflare::PORT),
                    tls: true,
                }]
            })
            .unwrap_or_default()
    }
}

/// True when `spec` names the `cfaccess://` network scheme.
pub(super) fn is_cfaccess(spec: &str) -> bool {
    spec.get(..11)
        .is_some_and(|s| s.eq_ignore_ascii_case("cfaccess://"))
}

/// Parse `cfaccess://HOST[,HOST...]`.
pub(super) fn parse(spec: &str) -> Result<Spec, Failure> {
    let rest = &spec[11..];
    let hosts = parse_hosts(rest).map_err(|why| usage(format!("{}: {why}", secret::bare(spec))))?;
    Ok(Spec { hosts })
}

/// Bring a `cfaccess://` network up for `podnet route` or a chain.
pub(super) fn up(
    spec: &Spec,
    get: Get<'_>,
    name: Option<&str>,
    below: Option<&Arc<dyn Dial>>,
) -> Result<Link, Failure> {
    let vars = [CLIENT_ID_FILE_VARIABLE, CLIENT_SECRET_FILE_VARIABLE];
    let suffix = secret::suffix_of(name, get, &vars);
    let id_var = format!("{CLIENT_ID_FILE_VARIABLE}{suffix}");
    let secret_var = format!("{CLIENT_SECRET_FILE_VARIABLE}{suffix}");
    let id_file = get(&id_var)
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from);
    let secret_file = get(&secret_var)
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from);
    let access = access_of(id_file.as_deref(), secret_file.as_deref())
        .map_err(|e| Failure::new(Stage::Host, Class::Config, format!("{e:#}")))?;
    let outer = below
        .cloned()
        .unwrap_or_else(|| crate::egress::egress(None));
    let dial = build_dial(spec.hosts.clone(), access, outer)
        .map_err(|e| Failure::new(Stage::Host, Class::Config, format!("{e:#}")))?;
    let status = serde_json::json!({
        "scheme": "cfaccess",
        "spec": spec.label(),
    });
    Ok(Link::new(Some(Way::destination(dial))).with_status(status))
}

/// Build a reusable `Dial` carrier for `podnet warp --cloudflare-access`.
pub fn dialer(
    host_list: &str,
    client_id_file: Option<&Path>,
    client_secret_file: Option<&Path>,
) -> Result<Arc<dyn Dial>> {
    let access = access_of(client_id_file, client_secret_file)?;
    let hosts = hosts_of(host_list)?;
    let outer = crate::egress::egress(None);
    build_dial(hosts, access, outer)
}

/// Build a `pod_warp::Relay` leg backed by Cloudflare Access (`wss://HOST/`).
pub fn relay_leg(
    host_list: &str,
    client_id_file: Option<&Path>,
    client_secret_file: Option<&Path>,
) -> Result<pod_warp::Relay> {
    let dial = dialer(host_list, client_id_file, client_secret_file)?;
    let name = dial.label();
    Ok(pod_warp::Relay::new(dial, name))
}

fn build_dial(hosts: Vec<String>, access: Access, outer: Arc<dyn Dial>) -> Result<Arc<dyn Dial>> {
    // Validate the roots file now (exit 78) rather than on the first dial.
    trust::context()
        .client_config_with(&[], &[])
        .map_err(|err| trust::config_fault("", &err))?;
    let way = WsWay::new(trust::context().clone(), outer, USER_AGENT)
        .with_records(crate::egress::resolver());
    let tls_trust = trust::ech_trust();
    for name in &hosts {
        Tunnel::new(
            name,
            access.clone(),
            way.clone(),
            tls_trust.clone(),
            AtEnd::AfterPeer,
        )
        .map_err(|err| crate::exit::fault(Fault::Config, anyhow::Error::new(err)))?;
    }
    Ok(Arc::new(CloudflareAccessDial {
        hosts,
        access,
        way,
        trust: tls_trust,
        preferred: AtomicUsize::new(0),
    }))
}

pub(super) fn parse_hosts(list: &str) -> std::result::Result<Vec<String>, String> {
    let hosts: Vec<String> = list.split(',').map(str::trim).map(str::to_string).collect();
    if hosts.is_empty() || hosts.iter().any(String::is_empty) {
        return Err("give one or more comma-separated tunnel host names".into());
    }
    for host in &hosts {
        if host.contains(|c: char| c.is_control() || c.is_whitespace() || "/?#@:".contains(c)) {
            return Err(format!("{host:?} is not a tunnel host name"));
        }
    }
    Ok(hosts)
}

fn hosts_of(list: &str) -> Result<Vec<String>> {
    parse_hosts(list)
        .map_err(|why| crate::exit::fault(Fault::Config, anyhow!("--cloudflare-access: {why}")))
}

fn access_of(client_id: Option<&Path>, client_secret: Option<&Path>) -> Result<Access> {
    match (client_id, client_secret) {
        (Some(id), Some(secret)) => Access::service_token_files(id, secret)
            .map_err(|err| crate::exit::fault(Fault::Config, anyhow::Error::new(err))),
        (None, None) => Ok(Access::default()),
        _ => Err(crate::exit::fault(
            Fault::Usage,
            anyhow!(
                "--cloudflare-access-client-id-file and --cloudflare-access-client-secret-file go together"
            ),
        )),
    }
}

struct CloudflareAccessDial {
    hosts: Vec<String>,
    access: Access,
    way: WsWay,
    trust: Trust,
    preferred: AtomicUsize,
}

impl Dial for CloudflareAccessDial {
    fn label(&self) -> String {
        format!("cfaccess://{}", self.hosts.join(","))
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

impl CloudflareAccessDial {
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

/// Pipelined SOCKS5 greeting and CONNECT request in one write, saving one RTT
/// to the origin (`socks-proxy` or standard `tcp://` SOCKS5 fallback).
async fn socks5_connect<S>(
    io: &mut S,
    tunnel: &str,
    target: &Target,
) -> std::result::Result<(), Failure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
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
        .map_err(|error| socks_io_failure(tunnel, target, "sending the SOCKS5 request", error))?;
    io.flush()
        .await
        .map_err(|error| socks_io_failure(tunnel, target, "flushing the SOCKS5 request", error))?;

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
    let mut drain = vec![0u8; rest];
    io.read_exact(&mut drain).await.map_err(|error| {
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
    fn a_service_token_needs_both_files_and_hides_values() {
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
        assert_eq!(crate::exit::code_of(&one), crate::exit::USAGE);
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
    fn host_list_and_cfaccess_scheme_parse() {
        assert_eq!(
            hosts_of(" a.trycloudflare.com , b.trycloudflare.com ").unwrap(),
            vec!["a.trycloudflare.com", "b.trycloudflare.com"]
        );
        for bad in ["", "a,,b", ",", "bad/host", "host:443"] {
            let err = hosts_of(bad).unwrap_err();
            assert_eq!(
                crate::exit::code_of(&err),
                crate::exit::CONFIG,
                "{bad:?}: {err:#}"
            );
        }
        assert!(is_cfaccess("cfaccess://a.trycloudflare.com"));
        let parsed = parse("cfaccess://a.trycloudflare.com,b.trycloudflare.com").unwrap();
        assert_eq!(
            parsed.label(),
            "cfaccess://a.trycloudflare.com,b.trycloudflare.com"
        );
        assert_eq!(parsed.checks().len(), 1);
        assert!(parse("cfaccess://").is_err());
        assert!(parse("cfaccess://bad/path").is_err());
    }

    #[tokio::test]
    async fn pipelined_socks5_connect_handles_ipv4_and_long_domain_reply() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let target = Target::Addr("162.159.198.2:443".parse().unwrap());
        let srv = tokio::spawn(async move {
            let mut req = [0u8; 3 + 10];
            server.read_exact(&mut req).await.unwrap();
            assert_eq!(&req[..3], &[0x05, 0x01, 0x00]);
            assert_eq!(&req[3..7], &[0x05, 0x01, 0x00, 0x01]);
            assert_eq!(&req[7..11], &[162, 159, 198, 2]);
            assert_eq!(&req[11..13], &443u16.to_be_bytes());
            let host = b"edge.example.invalid";
            let mut reply = vec![0x05, 0x00, 0x05, 0x00, 0x00, 0x03, host.len() as u8];
            reply.extend_from_slice(host);
            reply.extend_from_slice(&443u16.to_be_bytes());
            server.write_all(&reply).await.unwrap();
        });
        socks5_connect(&mut client, "t.trycloudflare.com", &target)
            .await
            .unwrap();
        srv.await.unwrap();
    }
}
