//! A small HTTP/1.1 client for the requests of podnet: the quick-tunnel API,
//! DNS over HTTPS, the WARP API and the fetch of the public URL.
//!
//! It is the client of `pod-proxy` (PodUtils/podcrates) over the dial of
//! [`crate::egress`] (so each request takes the proxy, `NO_PROXY` and the
//! attempt delay of that module), with the roots of [`crate::trust`] for
//! `https://` (ALPN `http/1.1`) and podnet's user agent. Each request sends
//! `Connection: close`; the body of the answer is read by `Content-Length`,
//! by chunks, or to the end of the connection, up to [`MAX_BODY`] bytes, or
//! up to the limit of [`Request::max_body`]. [`send`] gives a failure
//! podnet's words and its hop.

use std::sync::OnceLock;

use anyhow::{Context as _, Result};
use pod_core::{Failure, Stage};

pub use pod_proxy::client::{Request, MAX_BODY};
pub use pod_proxy::http::Response;

use crate::egress::Refusal;
use crate::hop::{self, AtHop};

/// The client of the process.
fn client() -> &'static pod_proxy::Client {
    static CLIENT: OnceLock<pod_proxy::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        pod_proxy::Client::new(crate::trust::context().clone(), crate::egress::egress(None))
            .with_user_agent(format!("podnet/{}", env!("CARGO_PKG_VERSION")))
            .with_records(crate::egress::resolver())
    })
}

/// Send `request` and read the answer, the whole within its time limit. A
/// silent TLS peer is `Stage::Tls` and `Class::Timeout` of `pod-proxy`
/// (PodUtils/podnet#800 ask 1): the hop `tls-timeout`.
pub async fn send(mut request: Request) -> Result<Response> {
    let what = format!("{} {}", request.method, without_query(&request.url));
    if request.url.starts_with("https://")
        && request.trust.is_none()
        && crate::trust::context().ech().mode() != pod_tls::ech::Mode::Off
    {
        request.trust = Some(pod_tls::Trust::Default);
    }
    client()
        .send(request)
        .await
        .map_err(|failure| failed(failure, &what))
}

/// The JSON of the body of an answer.
pub fn json<T: serde::de::DeserializeOwned>(response: &Response) -> Result<T> {
    serde_json::from_slice(&response.body).context("decoding the JSON body")
}

fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// A failed request in podnet's words: the request and why, each cause
/// once. The dial's refusal and hop stay as [`crate::egress`] made them; a
/// handshake that the network ended is at the hop `network`, in the words of
/// [`hop::tls_text`], a silent TLS peer is at `tls-timeout`, and one that TLS
/// refused is at the hop `tls`.
pub(crate) fn failed(failure: Failure, what: &str) -> anyhow::Error {
    // T-799: a TLS configuration that did not load (the roots of
    // --ca-file or SSL_CERT_FILE) is config (78), with the line of the
    // file and its source, and no hop: no byte left this host.
    if failure.stage == Stage::Tls && failure.class == pod_core::Class::Config {
        return crate::trust::config_fault(what, &crate::exit::text_of(&failure));
    }
    let (mut refusal, mut dialed, mut io) = (None, None, None);
    let mut next: Option<&(dyn std::error::Error + 'static)> = Some(&failure);
    while let Some(e) = next {
        refusal = refusal
            .or_else(|| e.downcast_ref::<Refusal>().cloned())
            .or_else(|| match e.downcast_ref::<pod_proxy::DialError>() {
                Some(pod_proxy::DialError::ProxyRefused {
                    proxy,
                    target,
                    status,
                    reason,
                }) => Some(Refusal::for_connect(proxy, target, *status, reason)),
                _ => None,
            });
        dialed = dialed.or_else(|| e.downcast_ref::<AtHop>().map(|h| h.hop));
        io = io.or_else(|| e.downcast_ref::<std::io::Error>());
        next = e.source();
    }
    let (text, hop) = match (failure.stage, io) {
        (Stage::Network, Some(io)) if dialed.is_none() => (
            format!("{what}: TLS: {}", hop::tls_text(io)),
            Some(hop::tls_hop(io)),
        ),
        // exit::text_of says a refusal and its typed cause once (#838).
        _ => (
            crate::exit::text_of(&failure),
            dialed.or_else(|| hop::of_failure(&failure)),
        ),
    };
    let err = match refusal {
        Some(refused) => anyhow::Error::new(Refusal {
            status: refused.status,
            text,
        }),
        None => anyhow::anyhow!(text),
    };
    match hop {
        Some(hop) => hop::at(hop, err),
        None => err,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hop::Hop;
    use pod_core::{BoxFuture, Connected, Dial, Target};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::time::Instant;

    /// Direct loopback dialer for tests that must not depend on process proxy state.
    struct DirectLoopback;

    impl Dial for DirectLoopback {
        fn label(&self) -> String {
            "direct-test".into()
        }

        fn dial<'a>(
            &'a self,
            target: &'a Target,
            _deadline: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async move {
                let addr = format!("{}:{}", target.host(), target.port());
                let stream = tokio::net::TcpStream::connect(&addr)
                    .await
                    .map_err(|e| Failure::io(Stage::Connect, format!("connecting to {addr}"), e))?;
                Ok(Connected::new(Box::new(stream)))
            })
        }
    }

    /// GitHub #838 (T-702): a proxy that answers 502 to each CONNECT. The
    /// error line names its refusal once, and the step names the refusal
    /// of the proxy, not --proxy.
    #[tokio::test]
    async fn a_502_of_a_stand_in_proxy_is_named_once_in_the_line() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        crate::init_crypto();
        crate::test_host::need_loopback!();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).await.unwrap_or(0) == 1
                {
                    head.push(byte[0]);
                }
                let body = "upstream dial failed";
                let answer = format!(
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        let proxy = crate::egress::Proxy::parse_trusted(&format!("http://{addr}")).unwrap();
        let mut req = Request::new("GET", "https://x.invalid/").timeout(Duration::from_secs(5));
        req.via = crate::egress::via(Some(&proxy));
        let err = send(req).await.unwrap_err();
        server.abort();
        let line = crate::report::error_line_in(&err, Some("bench"));
        assert_eq!(line.matches("refused CONNECT").count(), 1, "{line}");
        assert_eq!(line.matches("upstream dial failed").count(), 1, "{line}");
        let hint = line.lines().nth(1).unwrap_or_default();
        assert!(hint.contains("the proxy answered HTTP 502"), "{line}");
        assert!(hint.contains("(URL)"), "{line}");
        assert!(!hint.contains("--proxy"), "{line}");
    }

    /// T-625 (GitHub #791): a silent TLS peer produces Hop::TlsTimeout and one
    /// consistent hint across connect, relay connect, and bench.
    #[tokio::test]
    async fn silent_tls_peer_maps_identically_for_connect_bench_and_relay_connect() {
        crate::init_crypto();
        crate::test_host::need_loopback!();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (_stream, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(10)).await;
        });

        let mut req =
            Request::new("GET", format!("https://{addr}/")).timeout(Duration::from_secs(1));
        req.via = Some(Arc::new(DirectLoopback));
        let bench_err = send(req).await.unwrap_err();
        server.abort();

        let ws_timeout = pod_ws::ConnectError::Timeout {
            step: "the TLS handshake",
            after: Duration::from_secs(20),
        };
        let connect_err =
            crate::ws::failed(&format!("wss://{addr}/__podnet/ws"), ws_timeout.clone());
        let relay_err = crate::relay_reverse::connect_error("pair-a", ws_timeout);

        let cases = [
            ("connect", connect_err),
            ("bench", bench_err),
            ("relay connect", relay_err),
        ];
        let mut hints = Vec::new();
        for (name, err) in cases {
            assert_eq!(hop::of(&err), Some(Hop::TlsTimeout), "{name}: {err:#}");
            let line = crate::report::error_line(&err);
            assert!(
                line.lines().next().unwrap_or_default().contains("TLS"),
                "{name}: {line}"
            );
            let hint = line.lines().nth(1).unwrap_or_default().to_string();
            assert!(
                hint.contains("did not answer the TLS handshake") && hint.contains("speaks TLS"),
                "{name}: {line}"
            );
            for wrong in ["ended the connection", "--ca-file", "clock"] {
                assert!(!hint.contains(wrong), "{name}: {line}");
            }
            hints.push((name, hint));
        }
        assert_eq!(hints[0].1, hints[1].1, "{hints:?}");
        assert_eq!(hints[1].1, hints[2].1, "{hints:?}");
    }
}
