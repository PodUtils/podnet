//! The service `trojan` of a stream of a link (T-295, GitHub #471 row
//! E5-6): the accept side of Trojan (trojan-gfw `docs/protocol.md`).
//!
//! The peer that opened the stream speaks Trojan on it, as a client speaks
//! to a Trojan server: a TLS handshake, then the request (the SHA-224 of the
//! password in hex, CRLF, the command, the address, the port, CRLF) and the
//! payload. This end dials the target from this host and copies the bytes
//! both ways. podnet has no code of the protocol: the parser of the
//! request and the check of the password (in constant time) are
//! `trojan::accept` and `trojan::Password` of `pod-egress`.
//!
//! * TLS 1.3 only, with the certificate chain and the key of the files in
//!   [`CERT_VARIABLE`] and [`CERT_KEY_VARIABLE`].
//! * The password comes from the file in [`PASSWORD_FILE_VARIABLE`] or from
//!   [`PASSWORD_VARIABLE`], never from `argv`. The service keeps its hash
//!   alone. No line, no `Debug` and no status holds the password.
//! * A wrong password and bytes of no Trojan client get the static answer
//!   [`FALLBACK`]: a fixed HTTP 400 with no version, no name of the service
//!   and no byte of the peer. The log gets one line.
//! * The command CONNECT (0x01) is served. UDP ASSOCIATE (0x03) is refused
//!   with no byte back: the service carries TCP.
//! * The target is a destination of the egress policy of this host, as the
//!   target of each other service.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use pod_core::BoxedIo;
use pod_egress::trojan::accept::{self, Command, Request, RequestError, MAX_REQUEST};
use pod_egress::trojan::Password;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::exit::{self, Fault};

/// The name of the service.
pub const NAME: &str = "trojan";

/// The variable of the file of the password.
pub const PASSWORD_FILE_VARIABLE: &str = "PODNET_TROJAN_SERVICE_PASSWORD_FILE";
/// The variable of the password. The file is the better choice.
pub const PASSWORD_VARIABLE: &str = "PODNET_TROJAN_SERVICE_PASSWORD";
/// The variable of the path of the certificate chain (PEM).
pub const CERT_VARIABLE: &str = "PODNET_TROJAN_SERVICE_CERT";
/// The variable of the path of the private key of the certificate (PEM).
pub const CERT_KEY_VARIABLE: &str = "PODNET_TROJAN_SERVICE_CERT_KEY";

/// The time that the TLS handshake and the request can take.
pub const FIRST_LIMIT: Duration = Duration::from_secs(30);

/// The answer to a wrong password and to bytes of no Trojan client: the
/// same bytes each time, with no version and nothing of the peer.
pub const FALLBACK: &[u8] = b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: 12\r\nConnection: close\r\n\r\nBad Request\n";

/// The service: the hash of its password and its TLS.
pub struct Server {
    password: Password,
    tls: tokio_rustls::TlsAcceptor,
}

/// The method alone: the password is not shown.
impl std::fmt::Display for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("trojan (TLS 1.3)")
    }
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Server({self})")
    }
}

impl Server {
    /// The service with `password` and the TLS of `tls`.
    pub fn new(password: Password, tls: Arc<rustls::ServerConfig>) -> Server {
        Server {
            password,
            tls: tokio_rustls::TlsAcceptor::from(tls),
        }
    }

    /// The service of the variables that `get` reads. A missing or bad
    /// password, certificate or key exits 64; the line names the variable
    /// and never holds the password.
    pub fn from_env(get: &dyn Fn(&str) -> Option<String>) -> Result<Server> {
        let password = password_from_env(get)?;
        let path = |variable: &str| {
            get(variable).filter(|v| !v.is_empty()).ok_or_else(|| {
                usage(format!(
                    "--service {NAME}: set {CERT_VARIABLE} (the certificate chain, PEM) and \
                     {CERT_KEY_VARIABLE} (its private key, PEM); {variable} is not set"
                ))
            })
        };
        let chain = path(CERT_VARIABLE)?;
        let key = path(CERT_KEY_VARIABLE)?;
        let tls = tls_config(Path::new(&chain), Path::new(&key))?;
        Ok(Server::new(password, tls))
    }
}

fn usage(text: String) -> anyhow::Error {
    exit::fault(Fault::Usage, anyhow!(text))
}

/// The password of the file in [`PASSWORD_FILE_VARIABLE`], else of
/// [`PASSWORD_VARIABLE`], as its hash. A missing or empty password exits
/// 64.
pub fn password_from_env(get: &dyn Fn(&str) -> Option<String>) -> Result<Password> {
    let given = crate::networks::secret::read(get, PASSWORD_FILE_VARIABLE, PASSWORD_VARIABLE)
        .map_err(|e| usage(format!("--service {NAME}: {e}")))?;
    let Some(given) = given else {
        return Err(usage(format!(
            "--service {NAME}: give the password of the Trojan service: set {PASSWORD_FILE_VARIABLE} (a file \
             with the password) or {PASSWORD_VARIABLE}"
        )));
    };
    // A file ends with a newline; the password is the line.
    let text = given.text.trim_end_matches(['\r', '\n']);
    if text.contains(['\n', '\r']) {
        return Err(usage(format!(
            "{}: the password is one line",
            given.variable
        )));
    }
    Password::new(text).map_err(|e| usage(format!("{}: {e}", given.variable)))
}

/// The TLS of the service: TLS 1.3 only, the chain of `chain` and the key
/// of `key` (PEM files). A file that cannot be read exits 66; a file with
/// no certificate or no key, or a key that is not of the certificate, exits
/// 64. The line names the file.
pub fn tls_config(chain: &Path, key: &Path) -> Result<Arc<rustls::ServerConfig>> {
    let read = |path: &Path| {
        std::fs::read(path).map_err(|e| {
            exit::fault(
                Fault::NoInput,
                anyhow!("--service {NAME}: {}: {e}", path.display()),
            )
        })
    };
    let bad =
        |path: &Path, why: String| usage(format!("--service {NAME}: {}: {why}", path.display()));
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(&read(chain)?)
        .collect::<Result<_, _>>()
        .map_err(|e| bad(chain, format!("not a PEM certificate chain: {e}")))?;
    if certs.is_empty() {
        return Err(bad(chain, "holds no CERTIFICATE block".into()));
    }
    let private = PrivateKeyDer::from_pem_slice(&read(key)?)
        .map_err(|e| bad(key, format!("holds no PEM private key: {e}")))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| usage(format!("--service {NAME}: TLS 1.3: {e}")))?
        .with_no_client_auth()
        .with_single_cert(certs, private)
        .map_err(|e| bad(key, format!("the key does not fit the certificate: {e}")))?;
    Ok(Arc::new(tls))
}

/// A refusal of the stream of the peer: one line, the class `class`.
fn refused(class: Fault, text: String) -> anyhow::Error {
    exit::fault(class, anyhow!("a Trojan stream is refused: {text}"))
}

/// Serve one stream: the TLS handshake, the request of the peer, a dial of
/// its target from this host, and a copy of the bytes both ways. Each fault
/// is one line. A stream that ends with no byte (the reach probe of a
/// client) is no fault.
pub async fn serve<S>(server: &Server, stream: S) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    serve_with(server, stream, direct).await
}

/// [`serve`] with `connect` in place of the direct dial: a test gives a
/// target of its own.
pub async fn serve_with<S, C, F>(server: &Server, stream: S, connect: C) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
    C: FnOnce(String, u16) -> F,
    F: Future<Output = Result<BoxedIo>>,
{
    let opened = tokio::time::timeout(FIRST_LIMIT, open(server, stream))
        .await
        .map_err(|_| {
            refused(
                Fault::Timeout,
                format!(
                    "no TLS handshake and request within {} s",
                    FIRST_LIMIT.as_secs()
                ),
            )
        })??;
    let Some((mut tls, request, buf)) = opened else {
        return Ok(());
    };
    if request.command == Command::UdpAssociate {
        return Err(refused(
            Fault::DataError,
            "the command UDP ASSOCIATE (0x03) is not served: this service carries TCP (CONNECT)"
                .into(),
        ));
    }
    let mut target = connect(request.host, request.port).await?;
    let write = "a Trojan stream: writing to the target";
    if buf.len() > request.used {
        target
            .write_all(&buf[request.used..])
            .await
            .context(write)?;
    }
    tokio::io::copy_bidirectional(&mut tls, &mut target)
        .await
        .context("a Trojan stream: the copy")?;
    Ok(())
}

/// The TLS stream of the peer, its request and the bytes that came with
/// it; `None` when the peer ended the stream with no byte.
type Opened<S> = (tokio_rustls::server::TlsStream<Joined<S>>, Request, Vec<u8>);

/// The stream with its first byte put back in front.
type Joined<S> = tokio::io::Join<
    tokio::io::Chain<std::io::Cursor<Vec<u8>>, tokio::io::ReadHalf<S>>,
    tokio::io::WriteHalf<S>,
>;

async fn open<S>(server: &Server, stream: S) -> Result<Option<Opened<S>>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let (mut read, write) = tokio::io::split(stream);
    let mut first = vec![0u8; 1];
    let n = read
        .read(&mut first)
        .await
        .context("a Trojan stream: reading the peer")?;
    if n == 0 {
        return Ok(None);
    }
    let joined = tokio::io::join(std::io::Cursor::new(first).chain(read), write);
    let mut tls = server.tls.accept(joined).await.map_err(|e| {
        refused(
            Fault::DataError,
            format!("the TLS handshake of the peer failed: {e}"),
        )
    })?;
    let mut buf = Vec::with_capacity(MAX_REQUEST);
    let mut chunk = vec![0u8; MAX_REQUEST];
    loop {
        match accept::parse(&buf, &server.password) {
            Ok(Some(request)) => return Ok(Some((tls, request, buf))),
            Ok(None) if buf.len() < MAX_REQUEST => {}
            Ok(None) => {
                return Err(fallback(
                    &mut tls,
                    "no request in the first bytes".into(),
                    Fault::DataError,
                )
                .await)
            }
            Err(e @ RequestError::WrongPassword) => {
                return Err(fallback(&mut tls, e.to_string(), Fault::NoPermission).await)
            }
            Err(e @ RequestError::NotTrojan(_)) => {
                let why = format!("the bytes are no Trojan request: {e}");
                return Err(fallback(&mut tls, why, Fault::DataError).await);
            }
        }
        let n = tls
            .read(&mut chunk)
            .await
            .context("a Trojan stream: reading the peer")?;
        if n == 0 {
            let why = "the peer ended the stream before its request".to_string();
            return Err(fallback(&mut tls, why, Fault::DataError).await);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Give the peer the static answer, end the stream, and give the line of
/// the refusal.
async fn fallback<S: AsyncWrite + Unpin>(tls: &mut S, why: String, class: Fault) -> anyhow::Error {
    let _ = tls.write_all(FALLBACK).await;
    let _ = tls.shutdown().await;
    refused(class, why)
}

/// A TCP connection from this host to the target of a stream
/// ([`crate::link_service::dial_target`]).
async fn direct(host: String, port: u16) -> Result<BoxedIo> {
    crate::link_service::dial_target("a Trojan stream", host, port).await
}
