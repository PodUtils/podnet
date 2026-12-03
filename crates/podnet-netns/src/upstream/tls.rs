//! The TLS of an `https://` upstream (T-643): TLS to the proxy with the TLS
//! hop of `pod-proxy` ([`pod_proxy::hop::tls`]) and the trust of the
//! program, then the CONNECT inside that TLS. The program gives its trust
//! with [`set_proxy_tls`] (podnet: the roots of `--ca-file`,
//! `SSL_CERT_FILE`, `podnet-ca.pem`, the system and the compiled-in roots).
//! A failed handshake ends the dial: the pod never sends the CONNECT in
//! cleartext.
//!
//! The pod reaches the proxy over TCP, or inside the tunnel of the hop in
//! front of it in a chain; TLS goes over each of these. The TLS stream
//! stays in the supervisor, so the hand-off of a plain upstream (T-065)
//! never takes it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{anyhow, Result};

use super::{Proxy, ProxyKind, Upstream, UPSTREAM_TIMEOUT};

pub use pod_proxy::ProxyTls;

/// The protocol that the pod offers to the proxy by ALPN: the CONNECT of
/// the pod is HTTP/1.1.
const ALPN: &[&[u8]] = &[b"http/1.1"];

/// The source of the trust of an `https://` upstream: a function of the
/// program, called one time, at the first need, with the file of the
/// `--ca-file` of the pod ([`set_ca_file`]).
pub type TlsSource = fn(Option<&Path>) -> ProxyTls;

static SOURCE: OnceLock<TlsSource> = OnceLock::new();
static CA_FILE: OnceLock<PathBuf> = OnceLock::new();
static TLS: OnceLock<ProxyTls> = OnceLock::new();

/// Give the trust of each `https://` upstream. Call it before the first
/// dial; a later call has no effect.
pub fn set_proxy_tls(source: TlsSource) {
    let _ = SOURCE.set(source);
}

/// The file of roots of `--ca-file` of the pod: the source gets it. Call it
/// before the first dial; a later call has no effect.
pub fn set_ca_file(path: PathBuf) {
    let _ = CA_FILE.set(path);
}

/// The trust of the process, made one time from the source.
fn proxy_tls() -> Result<&'static ProxyTls> {
    if let Some(tls) = TLS.get() {
        return Ok(tls);
    }
    let source = SOURCE.get().ok_or_else(|| {
        anyhow!(
            "an https:// upstream needs the TLS trust of the program, and this program gives none \
             (podnet_netns::upstream::set_proxy_tls)"
        )
    })?;
    Ok(TLS.get_or_init(|| source(CA_FILE.get().map(PathBuf::as_path))))
}

/// Check the trust before the run when one of `proxies` is `https://`: a
/// roots file that cannot be used fails here, with one line, not at each
/// connect of the program.
pub fn check_tls<'a>(proxies: impl IntoIterator<Item = &'a Proxy>) -> Result<()> {
    let Some(first) = proxies.into_iter().find(|p| p.kind == ProxyKind::Https) else {
        return Ok(());
    };
    let tls = proxy_tls()?;
    match tls.context.config_for(&tls.trust) {
        Ok(_) => Ok(()),
        Err(e) => Err(anyhow!(
            "the TLS roots for the https:// upstream {} cannot be used: {e}",
            first.shown()
        )),
    }
}

/// TLS to `proxy` over `stream`: the certificate is checked for the host of
/// the proxy, within [`UPSTREAM_TIMEOUT`]. The error has the words of
/// `pod-proxy` (`could not reach the proxy https://HOST:PORT: TLS: ...`).
pub async fn tls_hop(stream: Upstream, proxy: &Proxy) -> Result<Upstream> {
    let tls = proxy_tls()?;
    let shown = proxy.shown();
    let stream =
        pod_proxy::hop::tls(stream, &shown, &proxy.host, tls, ALPN, UPSTREAM_TIMEOUT).await?;
    Ok(Box::new(stream))
}

/// `stream` to `proxy`, ready for its handshake: inside TLS for an
/// `https://` proxy, else as it is.
pub(crate) async fn reach(stream: Upstream, proxy: &Proxy) -> Result<Upstream> {
    match proxy.kind {
        ProxyKind::Https => tls_hop(stream, proxy).await,
        _ => Ok(stream),
    }
}

#[cfg(test)]
#[path = "tls_tests.rs"]
mod tests;
