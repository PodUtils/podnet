//! A guest wire behind a proxy (T-636, GitHub #812). The stand-in is the
//! proxy of `pod_egress::standin::via` (T-673): HTTP CONNECT (on TCP, or
//! inside TLS for `https://`) or SOCKS5, in `Mode::NamesOnly` (it refuses
//! each IP-literal target), with a map of names, and with a MITM that signs
//! the TLS of the guest with a root CA of the test. The guest asks the
//! fake-IP DNS of the router (`dns: fake`) and connects to the fake
//! address: the router sends the name to the proxy, and the HTTPS request of
//! the guest reaches its origin through the MITM. An IP literal of the guest
//! gets the refusal of the proxy as a RST.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use pod_egress::standin::via::{self, Ca, Face, Mitm, Mode, Plan, Refusal, Seen, Stand};
use podnet_netns::dns;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, TlsConnector};

use super::kit::{at, guest_config, join, within, GUEST};
use super::wire::{seqpacket_pair, Opened};
use crate::network::{Ctx, Network as _, Way};
use crate::router::{parse, Router};

/// The name of the origin. The host has no address for it: only the proxy
/// knows it.
const ORIGIN: &str = "origin.test";
/// An IP literal that passes the policy of an open guest.
const LITERAL: &str = "93.184.216.34";

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The root CA of the test: it signs the leaf of the proxy (`127.0.0.1`),
/// of the origin, and of the MITM.
fn ca() -> Arc<Ca> {
    static MADE: std::sync::OnceLock<Arc<Ca>> = std::sync::OnceLock::new();
    MADE.get_or_init(|| Arc::new(Ca::new("podnet test MITM root").unwrap()))
        .clone()
}

/// A TLS client that trusts the root CA of the test alone.
fn client_config() -> Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca().der().clone()).unwrap();
    let config = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

/// The TLS of podnet with the root CA of the test alone, as `--ca-file`
/// gives it.
fn podnet_tls(dir: &std::path::Path) -> (Arc<pod_tls::Context>, pod_tls::Trust) {
    let path = dir.join("mitm-root.pem");
    std::fs::write(&path, ca().pem()).unwrap();
    let mut settings = pod_tls::Settings::new(pod_tls::Words::new("proxy test"));
    settings.ca_file = Some(pod_tls::CaFile::new("--ca-file", path));
    let tls = Arc::new(pod_tls::Context::new(provider(), settings));
    let config = tls.client_config_with(&[], &[]).unwrap();
    let trust = pod_tls::Trust::caller(Arc::new(config)).unwrap();
    (tls, trust)
}

/// The proxy for `scheme` (`http`, `https`, `socks5h`): names only, the
/// name of the origin mapped to `origin`, and the MITM.
async fn mitm(scheme: &str, origin: SocketAddr) -> Stand {
    let face = match scheme {
        "http" => Face::Plain,
        "https" => Face::Tls(ca().server_config("127.0.0.1", provider()).unwrap()),
        _ => Face::Socks5,
    };
    let plan = Plan {
        alpn: vec![b"http/1.1".to_vec()],
        mode: Mode::NamesOnly,
        names: vec![(ORIGIN.to_string(), origin)],
        mitm: Some(Mitm {
            ca: ca(),
            origin: client_config(),
        }),
        ..Plan::new()
    };
    via::serve(face, plan).await.unwrap()
}

async fn read_head<S: tokio::io::AsyncRead + Unpin>(s: &mut S) -> Option<String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(s.read_u8().await.ok()?);
    }
    Some(String::from_utf8_lossy(&head).into_owned())
}

/// An HTTPS origin (a leaf of the test CA for its name) that answers
/// `origin HOST` (the `Host` of the request).
async fn origin() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let acceptor = TlsAcceptor::from(ca().server_config(ORIGIN, provider()).unwrap());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut s) = acceptor.accept(tcp).await else {
                    return;
                };
                let Some(head) = read_head(&mut s).await else {
                    return;
                };
                let host = head
                    .lines()
                    .find_map(|l| l.strip_prefix("Host: "))
                    .unwrap_or("none");
                let body = format!("origin {host}");
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(answer.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    addr
}

/// The way of the network `spec` (the proxy of the test), as the router
/// brings it up: `https://` with the TLS of `podnet_tls`.
async fn way_of(spec: &str, dir: &std::path::Path) -> Way {
    let link = if spec.starts_with("https://") {
        let (tls, trust) = podnet_tls(dir);
        crate::networks::up_https_with(spec, tls, trust)
            .await
            .unwrap()
    } else {
        let network = crate::networks::parse(spec).unwrap();
        network.up(&Ctx::default()).await.unwrap()
    };
    link.way.clone().expect("a way")
}

/// The router with one guest (`dns: fake`) over `way`, and the guest stack.
struct Behind {
    router: Router,
    guest: pod_netstack::NetStack,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Behind {
    fn drop(&mut self) {
        self.tasks.iter().for_each(|t| t.abort());
    }
}

async fn behind(spec: &str, way: Way) -> Behind {
    let text = format!("networks:\n  p: {spec}\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: p\n    dns: fake\n");
    let router = Router::build(&parse(&text).unwrap(), HashMap::from([("p".into(), way)])).unwrap();
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = router.guests[0]
        .clone()
        .serve_with(Opened::Packets(near), policy);
    let guest = pod_netstack::NetStack::over_link(guest_config());
    let mut tasks = join(&guest, far);
    tasks.push(tokio::spawn(async move {
        let _ = served.await;
    }));
    Behind {
        router,
        guest,
        tasks,
    }
}

impl Behind {
    /// The fake address of `name` from the DNS of the router.
    async fn resolve(&self, name: &str) -> IpAddr {
        let mut socket = self.guest.bind_udp(at(GUEST, 40053)).await.unwrap();
        let query = dns::build_query(3, name, dns::TYPE_A).unwrap();
        socket.send_to(&query, at("10.66.0.1", 53)).await.unwrap();
        let mut buf = vec![0u8; 512];
        let (n, _) = within(5, "the DNS answer", socket.recv_from(&mut buf))
            .await
            .unwrap();
        dns::parse_answers(&buf[..n]).unwrap()[0]
    }

    /// One HTTPS request of the guest to `name` at `ip`, with the root CA of
    /// the test (the guest trusts the MITM). The body of the answer.
    async fn https_get(&self, ip: IpAddr, name: &str) -> std::io::Result<String> {
        let mut tcp = self.guest.connect(SocketAddr::new(ip, 443)).await?;
        within(10, "the handshake", tcp.established()).await?;
        let server = ServerName::try_from(name.to_string()).unwrap();
        let mut tls = within(
            10,
            "TLS",
            TlsConnector::from(client_config()).connect(server, tcp),
        )
        .await?;
        let request = format!("GET / HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n");
        tls.write_all(request.as_bytes()).await?;
        let mut answer = Vec::new();
        let read = within(10, "the answer", tls.read_to_end(&mut answer)).await;
        // A peer that ends the TCP with no close_notify still gave its body.
        if let Err(e) = read {
            if e.kind() != std::io::ErrorKind::UnexpectedEof {
                return Err(e);
            }
        }
        let text = String::from_utf8_lossy(&answer).into_owned();
        Ok(text
            .split("\r\n\r\n")
            .nth(1)
            .unwrap_or_default()
            .to_string())
    }
}

/// GitHub #812, the acceptance: behind a MITM proxy that refuses IP-literal
/// targets and needs its own root CA, a guest flow to a name of the fake-IP
/// DNS goes to the proxy as the name (CONNECT NAME:PORT, or a SOCKS5 domain
/// address), and the HTTPS of the guest reaches its origin. A flow to an IP
/// literal gets the refusal of the proxy as a RST. One row for each form of
/// the proxy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_behind_a_mitm_proxy_sends_the_name_and_reaches_the_origin() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let origin = origin().await;
    let rows: &[(&str, &str)] = &[
        ("http", "HTTP CONNECT on TCP"),
        (
            "https",
            "HTTP CONNECT inside TLS, with the root CA of the test",
        ),
        ("socks5h", "SOCKS5 with a domain address"),
    ];
    for (scheme, what) in rows {
        let proxy = mitm(scheme, origin).await;
        let spec = format!("{scheme}://127.0.0.1:{}", proxy.port);
        let rig = behind(&spec, way_of(&spec, dir.path()).await).await;
        rig.reaches_by_name(&proxy.seen, what).await;
    }
}

/// GitHub #812 with the proxy of the process (T-674): the network `process`
/// takes `HTTPS_PROXY` or `ALL_PROXY`, and the roots of podnet for an
/// `https://` proxy. The variables come from a table, not from the process.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_behind_the_proxy_of_the_process_sends_the_name() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let origin = origin().await;
    let rows: &[(&str, &str, &str)] = &[
        ("HTTPS_PROXY", "http", "HTTPS_PROXY=http://"),
        ("ALL_PROXY", "socks5h", "ALL_PROXY=socks5h://"),
        (
            "HTTPS_PROXY",
            "https",
            "HTTPS_PROXY=https:// with --ca-file",
        ),
    ];
    for (var, scheme, what) in rows {
        let proxy = mitm(scheme, origin).await;
        let url = format!("{scheme}://127.0.0.1:{}", proxy.port);
        let vars = HashMap::from([(var.to_string(), url.clone())]);
        let get = move |name: &str| vars.get(name).map(std::ffi::OsString::from);
        let (tls, trust) = podnet_tls(dir.path());
        let dial = crate::egress::process_with(&get, tls, trust);
        assert_eq!(dial.label(), format!("{url} of {var}"), "{what}");
        // The guard of a network `process` (T-654) reads the proxy of this
        // process; the dialer of this row has its own variables, so the file
        // names the proxy (a far end that resolves the name).
        let rig = behind(&url, Way::destination(dial)).await;
        let via = rig.router.status()["guests"][0]["via"].clone();
        assert_eq!(via, format!("{url} of {var}"), "{what}: the status");
        rig.reaches_by_name(&proxy.seen, what).await;
    }
}

impl Behind {
    /// The guest reaches the origin by its name through the proxy, and an IP
    /// literal gets the refusal of the proxy as a RST. The proxy saw the
    /// name, refused the literal, and ended the TLS of the guest once.
    async fn reaches_by_name(&self, seen: &Seen, what: &str) {
        let fake = self.resolve(ORIGIN).await;
        assert!(podnet_netns::fakedns::in_pool(match fake {
            IpAddr::V4(v4) => v4,
            IpAddr::V6(_) => panic!("{what}: an IPv6 answer"),
        }));
        let body = self.https_get(fake, ORIGIN).await;
        assert_eq!(
            body.as_deref().map_err(|e| e.to_string()),
            Ok("origin origin.test"),
            "{what}"
        );
        let refused = self.https_get(LITERAL.parse().unwrap(), ORIGIN).await;
        assert_eq!(
            refused.map_err(|e| e.kind()),
            Err(std::io::ErrorKind::ConnectionRefused),
            "{what}: an IP literal"
        );
        let connects: Vec<_> = seen
            .connects()
            .into_iter()
            .map(|c| (c.target, c.refused))
            .collect();
        assert_eq!(
            connects,
            [
                (format!("{ORIGIN}:443"), None),
                (format!("{LITERAL}:443"), Some(Refusal::Literal))
            ],
            "{what}"
        );
        let intercepted = seen.intercepted();
        assert_eq!(intercepted.len(), 1, "{what}: {intercepted:?}");
        assert_eq!(intercepted[0].sni.as_deref(), Some(ORIGIN), "{what}");
        assert_eq!(intercepted[0].origin_error, None, "{what}");
        assert!(
            intercepted[0].first.starts_with(b"GET / HTTP/1.1"),
            "{what}"
        );
    }
}
