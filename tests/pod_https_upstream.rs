//! T-643: `podnet pod` with an `https://` upstream opens TLS to the proxy,
//! checks its certificate with the roots of the pod (`--ca-file`,
//! `SSL_CERT_FILE`), and sends `CONNECT` inside the TLS. The proxy is the
//! stand-in of `pod-egress` (`standin::via`) or a stand-in of this file
//! that answers each CONNECT itself; the CA is the CA of the stand-ins of
//! `src/networks/egress_stand.rs`. No public server and no account: the
//! password is a made-up value.

mod test_host;

#[path = "../src/networks/turn_mock.rs"]
mod turn_mock;

#[path = "../src/networks/egress_stand.rs"]
mod egress_stand;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egress_stand as stand;
use pod_egress::standin::{self, via as proxy_stand};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The user of the proxy stand-ins.
const USER: &str = "pod-user";
/// The password of the proxy stand-ins (a made-up value).
const PASSWORD: &str = "pod-proxy-secret-for-tests";

/// `podnet pod ARGS`, with no proxy variable and no roots of the host.
fn pod(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    cmd.arg("pod").args(args);
    for name in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
        "NO_PROXY",
        "no_proxy",
        "SSL_CERT_FILE",
        "PODNET_POLICY",
        "PODNET_RESOLVE",
        "RUST_LOG",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_tcp_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The CA of the stand-ins as a file in `dir`.
fn ca_file(dir: &tempfile::TempDir) -> String {
    let ca = dir.path().join("ca.pem");
    std::fs::write(&ca, stand::ca_pem()).unwrap();
    ca.display().to_string()
}

/// A connection to the door at `port`, when it listens (10 s at most).
fn door(port: u16) -> TcpStream {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(stream) => return stream,
            Err(e) if Instant::now() > end => panic!("the door on {port}: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// CONNECT to `target` through the door at `port`: the status line, and
/// the bytes after the head (at most `want` bytes), or the body of a
/// refusal.
fn connect_through(port: u16, target: &str, want: usize) -> (String, Vec<u8>) {
    let mut client = door(port);
    client
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let ask = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n");
    client.write_all(ask.as_bytes()).unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match client.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => break,
        }
    }
    let status = String::from_utf8_lossy(&head)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    if !status.contains(" 200") {
        // The door gives the text of the failure in the body.
        let mut body = Vec::new();
        let _ = client.read_to_end(&mut body);
        return (status, body);
    }
    let _ = client.write_all(b"ping");
    let mut back = vec![0u8; want];
    let n = client.read(&mut back).unwrap_or(0);
    let mut got = back[..n].to_vec();
    while got.len() < want {
        let mut more = vec![0u8; want - got.len()];
        match client.read(&mut more) {
            Ok(0) | Err(_) => break,
            Ok(n) => got.extend_from_slice(&more[..n]),
        }
    }
    (status, got)
}

/// A case of the door: how the upstream is given (`-x` or `HTTPS_PROXY`),
/// how the roots are given (`--ca-file`, `SSL_CERT_FILE` or none), the
/// password, and the words of the failure (none: the bytes go through).
type DoorCase<'a> = (&'a str, &'a str, &'a str, Option<&'a str>);

/// `podnet pod --serve` over an `https://` upstream: TLS to the proxy with
/// the roots of the pod, then CONNECT with Basic inside the TLS. A proxy
/// whose CA the roots do not hold, and a wrong password, fail the CONNECT
/// of the client with 502 and a body that names the proxy; no password is
/// in the output.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_door_of_a_pod_reaches_an_https_upstream_over_tls() {
    test_host::need_loopback!();
    let echo = standin::echo().await.unwrap();
    let plan = proxy_stand::Plan {
        alpn: vec![b"http/1.1".to_vec()],
        mode: proxy_stand::Mode::Carry,
        credentials: Some((USER.into(), PASSWORD.into())),
        mitm: None,
        names: Default::default(),
    };
    let proxy = proxy_stand::start(stand::server_config(), plan)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ca = ca_file(&dir);
    let at = format!("127.0.0.1:{}", proxy.port);
    let target = format!("127.0.0.1:{}", echo.port);
    let cases: [DoorCase<'_>; 5] = [
        ("-x", "--ca-file", PASSWORD, None),
        ("HTTPS_PROXY", "--ca-file", PASSWORD, None),
        ("-x", "SSL_CERT_FILE", PASSWORD, None),
        ("-x", "none", PASSWORD, Some("TLS")),
        ("-x", "--ca-file", "hunter2", Some("407")),
    ];
    for (given, roots, password, fails) in cases {
        let what = format!("{given} {roots} {password}");
        let url = format!("https://{USER}:{password}@{at}");
        let port = free_tcp_port();
        let listen = format!("tcp://127.0.0.1:{port}");
        let mut args = vec!["--serve", &listen];
        if given == "-x" {
            args.extend(["-x", &url]);
        }
        if roots == "--ca-file" {
            args.extend(["--ca-file", &ca]);
        }
        let mut cmd = pod(&args);
        if given == "HTTPS_PROXY" {
            cmd.env("HTTPS_PROXY", &url);
        }
        if roots == "SSL_CERT_FILE" {
            cmd.env("SSL_CERT_FILE", &ca);
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = Proc(cmd.spawn().unwrap());
        let want = standin::BANNER.len() + 4;
        let (status, back) = {
            let target = target.clone();
            tokio::task::spawn_blocking(move || connect_through(port, &target, want))
                .await
                .unwrap()
        };
        let _ = child.0.kill();
        let mut err = String::new();
        child
            .0
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        match fails {
            None => {
                assert!(status.contains(" 200"), "{what}: {status}; {err}");
                assert_eq!(&back[..standin::BANNER.len()], standin::BANNER, "{what}");
                assert_eq!(&back[standin::BANNER.len()..], b"ping", "{what}");
            }
            Some(words) => {
                assert!(status.contains(" 502"), "{what}: {status}; {err}");
                let body = String::from_utf8_lossy(&back);
                assert!(
                    body.contains(words) && body.contains(&format!("https://{at}")),
                    "{what}: {body}"
                );
            }
        }
        let body = String::from_utf8_lossy(&back);
        for output in [&err, &body.to_string()] {
            assert!(
                !output.contains(PASSWORD) && !output.contains("hunter2"),
                "{what}: a password is in the output: {output}"
            );
        }
    }
    let basic = proxy_stand::Plan {
        credentials: Some((USER.into(), PASSWORD.into())),
        ..proxy_stand::Plan::new()
    }
    .basic();
    let carried = proxy
        .seen
        .connects()
        .iter()
        .filter(|c| c.authorization == basic && c.target == target)
        .count();
    assert!(
        carried >= 3,
        "the three streams with the right roots: {carried}"
    );
}

/// TLS roots that cannot be used stop the pod before the program starts:
/// exit 78 and one line that names the upstream and the file.
#[test]
fn roots_that_cannot_be_used_stop_the_pod_with_exit_78() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-ca.pem");
    let missing = missing.display().to_string();
    let garbage = dir.path().join("garbage.pem");
    std::fs::write(&garbage, "not a certificate\n").unwrap();
    let garbage = garbage.display().to_string();
    for (file, words) in [(&missing, "no-such-ca.pem"), (&garbage, "garbage.pem")] {
        let out: Output = pod(&["-x", "https://127.0.0.1:9", "--ca-file", file, "--", "true"])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(78), "{file}: {err}");
        assert!(
            err.contains("https://127.0.0.1:9") && err.contains(words),
            "{file}: {err}"
        );
        assert_eq!(err.trim().lines().count(), 1, "{file}: one line: {err}");
    }
}

/// What the answering proxy saw: the head of each CONNECT.
type Heads = Arc<Mutex<Vec<String>>>;

/// A proxy over TLS that answers each CONNECT itself: 200, then `HELLO`.
/// The target of a pod is an address that no host here serves.
async fn answering_proxy() -> (u16, Heads) {
    let made = turn_mock::certificates();
    let acceptor = pod_tls::server::acceptor(
        turn_mock::provider(),
        made.leaf.as_bytes(),
        made.key.as_bytes(),
        &[b"http/1.1"],
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let heads: Heads = Arc::default();
    let kept = heads.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (acceptor, kept) = (acceptor.clone(), kept.clone());
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match tls.read(&mut byte).await {
                        Ok(1) => head.push(byte[0]),
                        _ => return,
                    }
                }
                kept.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&head).into_owned());
                let _ = tls
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\nHELLO\n")
                    .await;
                let _ = tls.flush().await;
                let mut rest = [0u8; 64];
                let _ = tls.read(&mut rest).await;
            });
        }
    });
    (port, heads)
}

/// The backends that run on this host (`podnet pod doctor --json`).
fn backends() -> Vec<&'static str> {
    let out = pod(&["doctor", "--json"]).output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    ["netns", "seccomp"]
        .into_iter()
        .filter(|b| report[format!("backend_{b}")] == serde_json::Value::Bool(true))
        .collect()
}

/// A program in a pod with `-x https://...`: its TCP connect goes through
/// TLS to the proxy, and the proxy gets the CONNECT with Basic inside the
/// TLS. Each backend that runs on this host, with a client in Python.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_in_a_pod_reaches_its_target_through_an_https_upstream() {
    test_host::need_loopback!();
    let Ok(python) = which("python3") else {
        test_host::skip_line("no python3 on PATH");
        return;
    };
    let backends = backends();
    if backends.is_empty() {
        test_host::skip_line("no backend of podnet pod runs on this host");
        return;
    }
    let (port, heads) = answering_proxy().await;
    let dir = tempfile::tempdir().unwrap();
    let ca = ca_file(&dir);
    let url = format!("https://{USER}:{PASSWORD}@127.0.0.1:{port}");
    let client = "import socket\n\
                  s = socket.create_connection(('192.0.2.7', 8776), timeout=20)\n\
                  print(s.recv(16).decode().strip())\n";
    for backend in backends {
        let mut cmd = pod(&["--backend", backend, "-x", &url, "--ca-file", &ca, "--"]);
        cmd.arg(&python).args(["-c", client]);
        let out = tokio::task::spawn_blocking(move || cmd.output().unwrap())
            .await
            .unwrap();
        let (stdout, stderr) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert!(out.status.success(), "{backend}: {stdout} {stderr}");
        assert_eq!(stdout.trim(), "HELLO", "{backend}: {stderr}");
        assert!(!stderr.contains(PASSWORD), "{backend}: {stderr}");
    }
    let basic = proxy_stand::Plan {
        credentials: Some((USER.into(), PASSWORD.into())),
        ..proxy_stand::Plan::new()
    }
    .basic()
    .unwrap();
    let heads = heads.lock().unwrap().clone();
    assert!(!heads.is_empty());
    for head in heads {
        assert!(
            head.starts_with("CONNECT 192.0.2.7:8776 HTTP/1.1"),
            "{head}"
        );
        assert!(
            head.contains(&format!("Proxy-Authorization: {basic}")),
            "{head}"
        );
    }
}

/// The first file named `name` on `PATH`.
fn which(name: &str) -> Result<std::path::PathBuf, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
        .ok_or(())
}
