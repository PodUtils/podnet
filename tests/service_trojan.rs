//! The service `trojan` of a peer (T-295, GitHub #471 row E5-6): the accept
//! side of Trojan. The peer is a client of TLS 1.3 (tokio-rustls) that
//! writes the request of `pod-egress` (`trojan::request`) and the published
//! requests of `pod-testkit` (`vectors::TROJAN`). The test of the commands
//! reaches the service through `forward -L LISTEN=peer:FINGERPRINT/trojan`.
#![cfg(feature = "trojan")]

mod test_host;

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_core::BoxedIo;
use pod_egress::trojan::{request, Password};
use podnet::exit::code_of;
use podnet::link_trojan::{
    serve, serve_with, tls_config, Server, CERT_KEY_VARIABLE, CERT_VARIABLE, FALLBACK,
    PASSWORD_FILE_VARIABLE, PASSWORD_VARIABLE,
};
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// A made-up password of the tests: no server has it.
const PASSWORD: &str = "made-up-trojan-test-password";

/// The password of the published vectors.
const VECTOR_PASSWORD: &str = "password";

/// The name of the certificate of the service.
const NAME: &str = "trojan.test";

/// A CA and a leaf for [`NAME`] and 127.0.0.1, as PEM files in `dir`: the
/// paths of the chain and of the key, and the CA for the client.
fn pki(dir: &std::path::Path) -> (PathBuf, PathBuf, CertificateDer<'static>) {
    let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "podnet trojan test CA");
    let ca = params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(params, ca_key);
    let leaf_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let leaf = rcgen::CertificateParams::new(vec![NAME.into(), "127.0.0.1".into()])
        .unwrap()
        .signed_by(&leaf_key, &issuer)
        .unwrap();
    let chain = dir.join("chain.pem");
    let key = dir.join("key.pem");
    std::fs::write(&chain, format!("{}{}", leaf.pem(), ca.pem())).unwrap();
    std::fs::write(&key, leaf_key.serialize_pem()).unwrap();
    (chain, key, ca.der().clone())
}

/// The service with `password`, and the CA of its certificate.
fn server(password: &str) -> (Server, CertificateDer<'static>, tempfile::TempDir) {
    let dir = test_host::private_dir().unwrap();
    let (chain, key, ca) = pki(dir.path());
    let tls = tls_config(&chain, &key).unwrap();
    (Server::new(Password::new(password).unwrap(), tls), ca, dir)
}

/// A TLS 1.3 client of the CA `ca`.
fn client(ca: &CertificateDer<'static>) -> tokio_rustls::TlsConnector {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca.clone()).unwrap();
    let provider = Arc::new(pod_tls::crypto::ring_classical());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    tokio_rustls::TlsConnector::from(Arc::new(config))
}

/// Over TLS, send `wire` and an end; give the bytes back until the end.
async fn speak<S>(ca: &CertificateDer<'static>, io: S, wire: &[u8]) -> Vec<u8>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let name = ServerName::try_from(NAME).unwrap();
    let mut tls = client(ca).connect(name, io).await.unwrap();
    tls.write_all(wire).await.unwrap();
    tls.flush().await.unwrap();
    tls.shutdown().await.unwrap();
    let mut back = Vec::new();
    let _ = tls.read_to_end(&mut back).await;
    back
}

/// What one stream gave: the result of the service, the bytes back to the
/// peer, the targets that it dialed and the bytes that the target got.
struct Session {
    served: anyhow::Result<()>,
    back: Vec<u8>,
    dialed: Vec<(String, u16)>,
    got: Vec<u8>,
}

/// Send `wire` to the service over TLS (or as it is with `plain`), with a
/// target of the test.
async fn session(
    server: &Server,
    ca: &CertificateDer<'static>,
    wire: &[u8],
    plain: bool,
) -> Session {
    let (mut near, far) = tokio::io::duplex(1 << 20);
    let (near_target, mut target) = tokio::io::duplex(1 << 20);
    let dialed = Arc::new(Mutex::new(Vec::new()));
    let seen = dialed.clone();
    let connect = move |host: String, port: u16| {
        seen.lock().unwrap().push((host, port));
        async move { Ok(Box::new(near_target) as BoxedIo) }
    };
    let reader = tokio::spawn(async move {
        let mut got = Vec::new();
        let _ = target.read_to_end(&mut got).await;
        got
    });
    let peer = async {
        if plain {
            near.write_all(wire).await.unwrap();
            near.shutdown().await.unwrap();
            let mut back = Vec::new();
            let _ = near.read_to_end(&mut back).await;
            back
        } else {
            speak(ca, &mut near, wire).await
        }
    };
    let (served, back) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(serve_with(server, far, connect), peer)
    })
    .await
    .expect("the service ends");
    let got = reader.await.unwrap();
    let dialed = dialed.lock().unwrap().clone();
    Session {
        served,
        back,
        dialed,
        got,
    }
}

/// The published requests (`pod_testkit::vectors::TROJAN`): a name, an IPv4
/// and an IPv6 address. The service dials the target of each one and sends
/// the payload after the request to it.
#[tokio::test]
async fn the_published_trojan_requests_open_at_the_service() {
    let (server, ca, _dir) = server(VECTOR_PASSWORD);
    for vector in pod_testkit::vectors::TROJAN {
        assert_eq!(vector.password, VECTOR_PASSWORD);
        let mut wire = vector.request.to_vec();
        wire.extend_from_slice(b"hello");
        let done = session(&server, &ca, &wire, false).await;
        assert!(done.served.is_ok(), "{}: {:?}", vector.name, done.served);
        assert_eq!(
            done.dialed,
            [(vector.host.to_string(), vector.port)],
            "{}",
            vector.name
        );
        assert_eq!(done.got, b"hello", "{}", vector.name);
        assert!(
            done.back.is_empty(),
            "{}: the target said nothing",
            vector.name
        );
    }
}

/// An echo target on the loopback.
async fn echo() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut conn, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = conn.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

/// A session of 100 KB goes to an echo target through the direct dial and
/// comes back whole.
#[tokio::test]
async fn a_session_carries_bytes_both_ways() {
    test_host::need_loopback!();
    let (server, ca, _dir) = server(PASSWORD);
    let port = echo().await;
    let payload: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    let mut wire = request(PASSWORD, "127.0.0.1", port).unwrap();
    wire.extend_from_slice(&payload);
    let (near, far) = tokio::io::duplex(1 << 16);
    let (served, back) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(serve(&server, far), speak(&ca, near, &wire))
    })
    .await
    .expect("the session ends");
    assert!(served.is_ok(), "{served:?}");
    assert_eq!(back.len(), payload.len());
    assert!(back == payload, "the echo is the payload");
}

/// A stream that does not open: its name, the wire, sent as it is (true)
/// or over TLS, the exit code (0: no fault), the words of the line, and
/// whether the static answer comes back.
type Refusal = (&'static str, Vec<u8>, bool, i32, &'static str, bool);

/// The variables of the environment, the exit code (0: the service starts)
/// and the words of the line.
type Setting<'a> = (&'a [(&'a str, &'a str)], i32, &'a str);

/// A setting of the command: the word of `--service`, the variables, the
/// exit code and the words of the line.
type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], i32, &'a str);

/// One rule for each stream that does not open: its class, the static
/// answer or no byte back, no dial, and one line with no password.
#[tokio::test]
async fn a_stream_that_does_not_open_gets_its_class_and_one_line() {
    let (server, ca, _dir) = server(PASSWORD);
    let mut short = request(PASSWORD, "h.example", 22).unwrap();
    short.truncate(60);
    let mut udp = request(PASSWORD, "h.example", 53).unwrap();
    udp[58] = 0x03;
    let mut command = request(PASSWORD, "h.example", 22).unwrap();
    command[58] = 0x07;
    let table: [Refusal; 7] = [
        (
            "another password",
            request("another made-up password", "h.example", 22).unwrap(),
            false,
            77,
            "hash of another password",
            true,
        ),
        (
            "an HTTP request",
            b"GET / HTTP/1.1\r\nHost: x\r\n\r\n".repeat(20),
            false,
            65,
            "no Trojan request",
            true,
        ),
        (
            "a command of no Trojan",
            command,
            false,
            65,
            "the command 0x07",
            true,
        ),
        (
            "a request cut short",
            short,
            false,
            65,
            "before its request",
            true,
        ),
        (
            "UDP ASSOCIATE",
            udp,
            false,
            65,
            "UDP ASSOCIATE (0x03) is not served",
            false,
        ),
        (
            "no TLS",
            b"hello there".to_vec(),
            true,
            65,
            "TLS handshake of the peer failed",
            false,
        ),
        ("no byte (a reach probe)", Vec::new(), true, 0, "", false),
    ];
    for (name, wire, plain, code, words, answered) in table {
        let done = session(&server, &ca, &wire, plain).await;
        assert!(done.dialed.is_empty(), "{name}: no dial");
        match &done.served {
            Ok(()) => assert_eq!(code, 0, "{name}: no fault"),
            Err(err) => {
                let line = format!("{err:#}");
                assert_eq!(code_of(err), code, "{name}: {line}");
                assert!(line.contains(words), "{name}: {line}");
                assert!(
                    line.starts_with("a Trojan stream is refused: "),
                    "{name}: {line}"
                );
                assert!(!line.contains(PASSWORD), "{name}: {line}");
                assert!(!line.contains('\n'), "{name}: one line: {line}");
            }
        }
        if answered {
            assert_eq!(done.back, FALLBACK, "{name}: the static answer");
        } else if !plain {
            assert!(done.back.is_empty(), "{name}: no byte back");
        }
    }
}

/// A target that refuses: one line that names the target, exit 69.
#[tokio::test]
async fn a_target_that_refuses_is_named() {
    test_host::need_loopback!();
    let (server, ca, _dir) = server(PASSWORD);
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let wire = request(PASSWORD, "127.0.0.1", port).unwrap();
    let (near, far) = tokio::io::duplex(1 << 16);
    let (served, back) = tokio::join!(serve(&server, far), speak(&ca, near, &wire));
    let err = served.unwrap_err();
    assert_eq!(code_of(&err), 69, "{err:#}");
    assert!(
        format!("{err:#}").contains(&format!("127.0.0.1:{port}")),
        "{err:#}"
    );
    assert!(back.is_empty());
}

/// One rule for each setting of the environment: the password and the
/// two PEM files. A fault names the variable or the file, with its exit
/// code, and holds no password.
#[test]
fn the_password_and_the_certificate_come_from_the_environment() {
    let dir = test_host::private_dir().unwrap();
    let (chain, key, _) = pki(dir.path());
    let other = test_host::private_dir().unwrap();
    let (_, other_key, _) = pki(other.path());
    let file = dir.path().join("password");
    test_host::write_private(&file, format!("{PASSWORD}\n")).unwrap();
    let (chain, key, other_key) = (
        chain.to_str().unwrap(),
        key.to_str().unwrap(),
        other_key.to_str().unwrap(),
    );
    let file = file.to_str().unwrap();
    let missing = dir.path().join("missing.pem");
    let missing = missing.to_str().unwrap();
    let table: [Setting; 7] = [
        (&[], 64, PASSWORD_FILE_VARIABLE),
        (
            &[
                (PASSWORD_VARIABLE, PASSWORD),
                (PASSWORD_FILE_VARIABLE, file),
            ],
            64,
            "not both",
        ),
        (&[(PASSWORD_FILE_VARIABLE, file)], 64, CERT_VARIABLE),
        (
            &[
                (PASSWORD_FILE_VARIABLE, file),
                (CERT_VARIABLE, missing),
                (CERT_KEY_VARIABLE, key),
            ],
            66,
            "missing.pem",
        ),
        (
            &[
                (PASSWORD_FILE_VARIABLE, file),
                (CERT_VARIABLE, key),
                (CERT_KEY_VARIABLE, key),
            ],
            64,
            "no CERTIFICATE",
        ),
        (
            &[
                (PASSWORD_FILE_VARIABLE, file),
                (CERT_VARIABLE, chain),
                (CERT_KEY_VARIABLE, other_key),
            ],
            64,
            "does not fit",
        ),
        (
            &[
                (PASSWORD_VARIABLE, PASSWORD),
                (CERT_VARIABLE, chain),
                (CERT_KEY_VARIABLE, key),
            ],
            0,
            "",
        ),
    ];
    for (vars, code, words) in table {
        let get = |name: &str| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        };
        match Server::from_env(&get) {
            Ok(server) => {
                assert_eq!(code, 0, "{vars:?}");
                assert!(!format!("{server:?}").contains(PASSWORD));
            }
            Err(err) => {
                let line = format!("{err:#}");
                assert_eq!(code_of(&err), code, "{vars:?}: {line}");
                assert!(line.contains(words), "{vars:?}: {line}");
                assert!(!line.contains(PASSWORD), "{line}");
            }
        }
    }
}

/// One install: a state directory and a run directory of its own.
struct Host {
    dir: tempfile::TempDir,
}

impl Host {
    fn new() -> Host {
        Host {
            dir: test_host::private_dir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(args)
            .env("PODNET_STATE_DIR", self.path("state"))
            .env("PODNET_RUN_DIR", self.path("run"));
        for name in [
            "PODNET_LINK_CONTROL",
            "RUST_LOG",
            PASSWORD_FILE_VARIABLE,
            PASSWORD_VARIABLE,
            CERT_VARIABLE,
            CERT_KEY_VARIABLE,
            "PODNET_PROXY",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
        ] {
            cmd.env_remove(name);
        }
        cmd
    }

    fn fingerprint(&self) -> String {
        let out = self
            .command(&["link", "status", "--create", "--json"])
            .output()
            .unwrap();
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        doc["identity"]["fingerprint"].as_str().unwrap().to_string()
    }
}

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start `cmd` and read its first line of stdout.
fn start(cmd: &mut Command) -> (Proc, String) {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    if line.is_empty() {
        let mut err = String::new();
        let _ = child.stderr.take().unwrap().read_to_string(&mut err);
        let _ = child.kill();
        panic!("no first line: {err}");
    }
    (Proc(child), line)
}

fn free_tcp_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The whole road: `link listen --service trojan` at one install; at the
/// other, `link connect` and `forward -L PORT=peer:FINGERPRINT/trojan`. A
/// client of TLS 1.3 at PORT reaches an echo target with the password, and
/// gets the static answer with another one. No output holds a password.
#[tokio::test(flavor = "multi_thread")]
async fn a_trojan_client_reaches_a_target_through_the_service_of_a_peer() {
    test_host::need_loopback!();
    let (server, client_host) = (Host::new(), Host::new());
    let (sfp, cfp) = (server.fingerprint(), client_host.fingerprint());
    let allow = server.path("allow");
    test_host::write_private(&allow, &cfp).unwrap();
    let (chain, key, ca) = pki(server.dir.path());
    let password = server.path("password");
    test_host::write_private(&password, format!("{PASSWORD}\n")).unwrap();
    let sock = server.path("l.sock");
    let mut listen = server.command(&[
        "link",
        "listen",
        sock.to_str().unwrap(),
        "--allow",
        allow.to_str().unwrap(),
        "--service",
        "trojan",
        "--json",
    ]);
    listen
        .env(PASSWORD_FILE_VARIABLE, &password)
        .env(CERT_VARIABLE, &chain)
        .env(CERT_KEY_VARIABLE, &key);
    let (mut listener, line) = start(&mut listen);
    let ready: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ready["services"]["trojan"], "trojan (TLS 1.3)", "{ready}");
    let control = client_host.path("ctl.sock");
    let (_connector, _) = start(&mut client_host.command(&[
        "link",
        "connect",
        sock.to_str().unwrap(),
        "--peer",
        &sfp,
        "--control",
        control.to_str().unwrap(),
        "--json",
    ]));
    let at = free_tcp_port();
    let rule = format!("127.0.0.1:{at}=peer:{sfp}/trojan");
    let mut door = client_host.command(&["forward", "-L", &rule, "--run-for", "60"]);
    door.env("PODNET_LINK_CONTROL", &control);
    let (_door, _) = start(&mut door);
    let target = echo().await;
    let visit = |password: &'static str, text: &'static [u8]| {
        let ca = ca.clone();
        async move {
            let tcp = tokio::net::TcpStream::connect(("127.0.0.1", at))
                .await
                .unwrap();
            let mut wire = request(password, "127.0.0.1", target).unwrap();
            wire.extend_from_slice(text);
            let name = ServerName::try_from(NAME).unwrap();
            let mut tls = client(&ca).connect(name, tcp).await.unwrap();
            tls.write_all(&wire).await.unwrap();
            let mut back = vec![0u8; text.len().max(FALLBACK.len())];
            let mut have = 0;
            while have < text.len() {
                match tls.read(&mut back[have..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => have += n,
                }
            }
            back.truncate(have);
            back
        }
    };
    for text in [&b"first"[..], b"second"] {
        let back = tokio::time::timeout(Duration::from_secs(20), visit(PASSWORD, text))
            .await
            .expect("an echo through the service of the peer");
        assert_eq!(back, text);
    }
    let wrong = tokio::time::timeout(
        Duration::from_secs(20),
        visit("another made-up password", b"third"),
    )
    .await
    .unwrap();
    assert!(FALLBACK.starts_with(&wrong), "the static answer: {wrong:?}");
    let _ = listener.0.kill();
    let mut err = String::new();
    listener
        .0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(
        err.contains("a Trojan stream is refused: the request holds the hash of another password"),
        "{err}"
    );
    assert!(!err.contains(PASSWORD), "a password is in the log: {err}");
}

/// One rule for each bad setting of `--service trojan` at the command:
/// exit 64 or 66 before the listener listens, no password.
#[test]
fn a_bad_setting_of_the_service_exits_before_it_listens() {
    let host = Host::new();
    let allow = host.path("allow");
    test_host::write_private(&allow, host.fingerprint()).unwrap();
    let (chain, key, _) = pki(host.dir.path());
    let (chain, key) = (chain.to_str().unwrap(), key.to_str().unwrap());
    let cases: [Case<'_>; 3] = [
        ("trojan", &[], 64, PASSWORD_FILE_VARIABLE),
        (
            "trojan",
            &[
                (PASSWORD_VARIABLE, PASSWORD),
                (CERT_VARIABLE, "/nonexistent/c.pem"),
                (CERT_KEY_VARIABLE, key),
            ],
            66,
            "/nonexistent/c.pem",
        ),
        (
            "trojan=127.0.0.1:9",
            &[
                (PASSWORD_VARIABLE, PASSWORD),
                (CERT_VARIABLE, chain),
                (CERT_KEY_VARIABLE, key),
            ],
            64,
            "takes no target",
        ),
    ];
    for (n, (service, vars, code, words)) in cases.into_iter().enumerate() {
        let sock = host.path(&format!("{n}.sock"));
        let mut cmd = host.command(&[
            "link",
            "listen",
            sock.to_str().unwrap(),
            "--allow",
            allow.to_str().unwrap(),
            "--service",
            service,
        ]);
        for (name, value) in vars {
            cmd.env(name, value);
        }
        let out: Output = cmd.output().unwrap();
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.status.code(), Some(code), "{service} {words}: {all}");
        assert!(all.contains(words), "{words}: {all}");
        assert!(!all.contains(PASSWORD), "{all}");
        assert!(!sock.exists(), "no listener: {all}");
    }
}
