//! A guest wire behind a proxy (T-636, GitHub #812). The stand-in is a
//! proxy that inspects TLS (a MITM): it takes HTTP CONNECT (on TCP, or
//! inside TLS for `https://`) and SOCKS5, refuses each IP-literal target,
//! and signs the TLS of the guest with a root CA of the test. The guest asks
//! the fake-IP DNS of the router (`dns: fake`) and connects to the fake
//! address: the router sends the name to the proxy, and the HTTPS request of
//! the guest reaches its origin through the MITM. An IP literal of the guest
//! gets the refusal of the proxy as a RST.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use podnet_netns::dns;
use rcgen::{BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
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
    Arc::new(podnet_core::net::ring_provider())
}

/// The root CA of the test, and one leaf that it signs for the proxy
/// (`127.0.0.1`) and for the origin (the MITM).
struct Pki {
    ca_pem: String,
    ca_der: CertificateDer<'static>,
    leaf_pem: String,
    key_pem: String,
}

fn pki() -> &'static Pki {
    static MADE: std::sync::OnceLock<Pki> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let ca_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut ca_params = CertificateParams::new(vec!["podnet test MITM root".into()]).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let issuer = rcgen::Issuer::new(ca_params, ca_key);
        let leaf_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut leaf = CertificateParams::new(vec!["127.0.0.1".into(), ORIGIN.into()]).unwrap();
        leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let leaf = leaf.signed_by(&leaf_key, &issuer).unwrap();
        Pki {
            ca_pem: ca.pem(),
            ca_der: ca.der().clone(),
            leaf_pem: leaf.pem(),
            key_pem: leaf_key.serialize_pem(),
        }
    })
}

fn acceptor() -> TlsAcceptor {
    let p = pki();
    let config = pod_tls::server::server_config(
        provider(),
        p.leaf_pem.as_bytes(),
        p.key_pem.as_bytes(),
        &[b"http/1.1"],
    )
    .unwrap();
    TlsAcceptor::from(config)
}

/// The TLS of podnet with the root CA of the test alone, as `--ca-file`
/// gives it.
fn podnet_tls(dir: &std::path::Path) -> (Arc<pod_tls::Context>, pod_tls::Trust) {
    let path = dir.join("mitm-root.pem");
    std::fs::write(&path, &pki().ca_pem).unwrap();
    let mut settings = pod_tls::Settings::new(pod_tls::Words::new("proxy test"));
    settings.ca_file = Some(pod_tls::CaFile::new("--ca-file", path));
    let tls = Arc::new(pod_tls::Context::new(provider(), settings));
    let config = tls.client_config_with(&[], &[]).unwrap();
    let trust = pod_tls::Trust::caller(Arc::new(config)).unwrap();
    (tls, trust)
}

/// Each target that the proxy read, and whether it refused it.
type Seen = Arc<Mutex<Vec<(String, bool)>>>;

/// The proxy: one port for HTTP CONNECT, HTTP CONNECT inside TLS and
/// SOCKS5. `names` maps a name to the address of its origin.
async fn mitm(names: HashMap<String, SocketAddr>) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: Seen = Arc::default();
    let (names, record) = (Arc::new(names), seen.clone());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (names, seen) = (names.clone(), record.clone());
            tokio::spawn(async move {
                let mut first = [0u8; 1];
                if tcp.peek(&mut first).await.unwrap_or(0) == 0 {
                    return;
                }
                match first[0] {
                    0x05 => socks5(tcp, &names, &seen).await,
                    0x16 => {
                        if let Ok(tls) = acceptor().accept(tcp).await {
                            connect(tls, &names, &seen).await;
                        }
                    }
                    _ => connect(tcp, &names, &seen).await,
                }
            });
        }
    });
    (port, seen)
}

/// The origin of `target`: `None` (refused) for an IP literal or a name that
/// the proxy does not know.
fn decide(target: &str, names: &HashMap<String, SocketAddr>, seen: &Seen) -> Option<SocketAddr> {
    let host = target.rsplit_once(':').map_or(target, |(h, _)| h);
    let literal = host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok();
    let origin = names.get(host).copied().filter(|_| !literal);
    seen.lock()
        .unwrap()
        .push((target.to_string(), origin.is_none()));
    origin
}

async fn connect<S: AsyncRead + AsyncWrite + Unpin>(
    mut s: S,
    names: &HashMap<String, SocketAddr>,
    seen: &Seen,
) {
    let Some(head) = read_head(&mut s).await else {
        return;
    };
    let target = head.split(' ').nth(1).unwrap_or_default().to_string();
    match decide(&target, names, seen) {
        Some(origin) => {
            let ok = b"HTTP/1.1 200 Connection established\r\n\r\n";
            if s.write_all(ok).await.is_ok() {
                intercept(s, origin).await;
            }
        }
        None => {
            let no = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n";
            let _ = s.write_all(no).await;
        }
    }
}

async fn socks5(mut s: TcpStream, names: &HashMap<String, SocketAddr>, seen: &Seen) {
    let mut hello = [0u8; 2];
    if s.read_exact(&mut hello).await.is_err() {
        return;
    }
    let mut methods = vec![0u8; hello[1] as usize];
    if s.read_exact(&mut methods).await.is_err() || s.write_all(&[5, 0]).await.is_err() {
        return;
    }
    let mut request = [0u8; 4];
    if s.read_exact(&mut request).await.is_err() {
        return;
    }
    let host = match request[3] {
        1 => {
            let mut ip = [0u8; 4];
            let _ = s.read_exact(&mut ip).await;
            IpAddr::from(ip).to_string()
        }
        4 => {
            let mut ip = [0u8; 16];
            let _ = s.read_exact(&mut ip).await;
            format!("[{}]", IpAddr::from(ip))
        }
        _ => {
            let len = s.read_u8().await.unwrap_or(0) as usize;
            let mut name = vec![0u8; len];
            let _ = s.read_exact(&mut name).await;
            String::from_utf8_lossy(&name).into_owned()
        }
    };
    let port = s.read_u16().await.unwrap_or(0);
    let origin = decide(&format!("{host}:{port}"), names, seen);
    // 0x02: the rules refuse the connection (RFC 1928).
    let code = if origin.is_some() { 0 } else { 2 };
    if s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .is_err()
    {
        return;
    }
    if let Some(origin) = origin {
        intercept(s, origin).await;
    }
}

/// The MITM: end the TLS of the guest with the leaf of the test CA, and
/// carry the plain bytes to the origin.
async fn intercept<S: AsyncRead + AsyncWrite + Unpin>(s: S, origin: SocketAddr) {
    let Ok(mut tls) = acceptor().accept(s).await else {
        return;
    };
    if let Ok(mut up) = TcpStream::connect(origin).await {
        let _ = tokio::io::copy_bidirectional(&mut tls, &mut up).await;
    }
}

async fn read_head<S: AsyncRead + Unpin>(s: &mut S) -> Option<String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(s.read_u8().await.ok()?);
    }
    Some(String::from_utf8_lossy(&head).into_owned())
}

/// An HTTP origin that answers `origin HOST` (the `Host` of the request).
async fn origin() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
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
        let mut roots = rustls::RootCertStore::empty();
        roots.add(pki().ca_der.clone()).unwrap();
        let config = rustls::ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let server = ServerName::try_from(name.to_string()).unwrap();
        let mut tls = within(
            10,
            "TLS",
            TlsConnector::from(Arc::new(config)).connect(server, tcp),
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
        let (port, seen) = mitm(HashMap::from([(ORIGIN.to_string(), origin)])).await;
        let spec = format!("{scheme}://127.0.0.1:{port}");
        let rig = behind(&spec, way_of(&spec, dir.path()).await).await;
        rig.reaches_by_name(&seen, what).await;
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
        let (port, seen) = mitm(HashMap::from([(ORIGIN.to_string(), origin)])).await;
        let url = format!("{scheme}://127.0.0.1:{port}");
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
        rig.reaches_by_name(&seen, what).await;
    }
}

impl Behind {
    /// The guest reaches the origin by its name through the proxy, and an IP
    /// literal gets the refusal of the proxy as a RST.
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
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            [
                (format!("{ORIGIN}:443"), false),
                (format!("{LITERAL}:443"), true)
            ],
            "{what}"
        );
    }
}
