//! T-643: the kinds of an upstream, and the TLS of an `https://` upstream.

use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::io::AsyncReadExt;

use super::super::{connect_upstream_async, Proxy, ProxyKind};
use super::{check_tls, set_proxy_tls, ProxyTls};

/// The trust of the tests: a context with the system and compiled-in roots.
/// No test here needs a certificate that the roots accept: the recorder
/// below speaks no TLS. The ring provider is deprecated in rustls 0.23.48
/// (no post-quantum group); no handshake happens here.
#[allow(deprecated)]
fn test_tls(_: Option<&Path>) -> ProxyTls {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let words = pod_tls::Words::new("podnet");
    let context = pod_tls::Context::new(provider, pod_tls::Settings::new(words));
    ProxyTls {
        context: Arc::new(context),
        trust: pod_tls::Trust::Default,
    }
}

/// One table for the kinds of an upstream: the spec, the kind, the place
/// (`host:port` or `unix:PATH`) and the proxy in a message.
#[test]
fn each_scheme_of_an_upstream_has_its_kind() {
    use ProxyKind::*;
    let cases: &[(&str, ProxyKind, &str, &str)] = &[
        (
            "socks5://127.0.0.1:1080",
            Socks5,
            "127.0.0.1:1080",
            "127.0.0.1:1080",
        ),
        (
            "socks5h://proxy.test:1080",
            Socks5,
            "proxy.test:1080",
            "proxy.test:1080",
        ),
        (
            "socks://proxy.test:1080",
            Socks5,
            "proxy.test:1080",
            "proxy.test:1080",
        ),
        (
            "proxy.test:1080",
            Socks5,
            "proxy.test:1080",
            "proxy.test:1080",
        ),
        (
            "http://proxy.test:8080",
            Http,
            "proxy.test:8080",
            "proxy.test:8080",
        ),
        (
            "https://proxy.test:8443",
            Https,
            "proxy.test:8443",
            "https://proxy.test:8443",
        ),
        (
            "https://u:p@proxy.test",
            Https,
            "proxy.test:443",
            "https://proxy.test:443",
        ),
        (
            "https://[::1]:8443",
            Https,
            "[::1]:8443",
            "https://[::1]:8443",
        ),
        ("https://[::1]", Https, "[::1]:443", "https://[::1]:443"),
        (
            "unix:/run/p.sock",
            Socks5,
            "unix:/run/p.sock",
            "unix:/run/p.sock",
        ),
        (
            "socks5h+unix:/run/p.sock",
            Socks5,
            "unix:/run/p.sock",
            "unix:/run/p.sock",
        ),
        (
            "http+unix:/run/p.sock",
            Http,
            "unix:/run/p.sock",
            "unix:/run/p.sock",
        ),
        (
            "http://unix:/run/p.sock",
            Http,
            "unix:/run/p.sock",
            "unix:/run/p.sock",
        ),
        (
            "tailscale:/run/ts.sock",
            Tailscale,
            "unix:/run/ts.sock",
            "unix:/run/ts.sock",
        ),
        ("netbird:1081", Socks5, "127.0.0.1:1081", "127.0.0.1:1081"),
        ("direct", Direct, "direct", "direct"),
    ];
    for (spec, kind, endpoint, shown) in cases {
        let proxy = Proxy::parse(spec).unwrap_or_else(|e| panic!("{spec}: {e:#}"));
        assert_eq!(&proxy.kind, kind, "{spec}");
        assert_eq!(proxy.endpoint(), *endpoint, "{spec}");
        assert_eq!(proxy.shown(), *shown, "{spec}");
    }
    for bad in [
        "https://unix:/run/p.sock",
        "https://",
        "https://:8443",
        "ftp://proxy.test:21",
    ] {
        assert!(Proxy::parse(bad).is_err(), "{bad} must be refused");
    }
}

/// The bytes that a plain TCP listener gets from an `https://` upstream:
/// a TLS record, never the CONNECT in cleartext. Before T-643 the first
/// bytes were `CONNECT target HTTP/1.1` with the Basic of the user.
#[tokio::test]
async fn an_https_upstream_sends_tls_first_never_the_connect() {
    pod_testkit::need_loopback!();
    set_proxy_tls(test_tls);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<u8>>> = Arc::default();
    let kept = seen.clone();
    tokio::spawn(async move {
        let (mut peer, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        // The first flight of the client; then close, as a proxy that
        // speaks no TLS does.
        if let Ok(n) = peer.read(&mut buf).await {
            kept.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });
    let proxy = Proxy::parse(&format!("https://user:secret@localhost:{port}")).unwrap();
    check_tls([&proxy]).expect("the roots of the test load");
    let err = match connect_upstream_async(&[proxy], "target.test:80").await {
        Ok(_) => panic!("a proxy with no TLS cannot carry the dial"),
        Err(e) => format!("{e:#}"),
    };
    let bytes = seen.lock().unwrap().clone();
    // 0x16: the content type of a TLS handshake record (RFC 8446, 5.1).
    assert_eq!(bytes.first(), Some(&0x16), "{bytes:?}");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains("CONNECT") && !text.contains("secret"),
        "{text}"
    );
    assert!(
        err.contains(&format!("https://localhost:{port}")) && err.contains("TLS"),
        "{err}"
    );
    assert!(!err.contains("secret"), "{err}");
}

/// A chain `socks5 -> https`: the TLS to the second hop goes inside the
/// tunnel of the first. The SOCKS5 stand-in takes the CONNECT to the
/// second hop, answers it, and records each byte after its reply.
#[tokio::test]
async fn the_tls_of_a_chained_https_hop_goes_inside_the_tunnel() {
    pod_testkit::need_loopback!();
    use tokio::io::AsyncWriteExt;
    set_proxy_tls(test_tls);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: Arc<Mutex<(Vec<u8>, Vec<u8>)>> = Arc::default();
    let kept = seen.clone();
    tokio::spawn(async move {
        let (mut peer, _) = listener.accept().await.unwrap();
        let mut greet = [0u8; 3];
        peer.read_exact(&mut greet).await.unwrap();
        peer.write_all(&[5, 0]).await.unwrap();
        let mut head = [0u8; 5];
        peer.read_exact(&mut head).await.unwrap();
        let mut rest = vec![0u8; head[4] as usize + 2];
        peer.read_exact(&mut rest).await.unwrap();
        kept.lock().unwrap().0 = rest;
        peer.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap();
        let mut buf = [0u8; 4096];
        if let Ok(n) = peer.read(&mut buf).await {
            kept.lock().unwrap().1.extend_from_slice(&buf[..n]);
        }
    });
    let chain = [
        Proxy::parse(&format!("socks5://127.0.0.1:{port}")).unwrap(),
        Proxy::parse("https://proxy.test:8443").unwrap(),
    ];
    assert!(connect_upstream_async(&chain, "target.test:80")
        .await
        .is_err());
    let (asked, after) = seen.lock().unwrap().clone();
    assert!(
        String::from_utf8_lossy(&asked).starts_with("proxy.test"),
        "{asked:?}"
    );
    assert_eq!(after.first(), Some(&0x16), "{after:?}");
    assert!(!String::from_utf8_lossy(&after).contains("CONNECT"));
}
