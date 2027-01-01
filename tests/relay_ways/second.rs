//! The word of a wrong clock for each command, and a named pipe of `--events` that nobody
//! reads.

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use serde_json::Value;
use tokio::process::Command;
use tokio::time::timeout;

use crate::binary::Fronts;
use crate::hold::pair;
use crate::rig::HANG;
use crate::{test_host, CONNECT_TOKEN, NAME};

/// A server with a certificate for the years `years`, whose CA goes to `ca_file`.
async fn server(ca_file: &std::path::Path, years: (i32, i32)) -> String {
    let key = || KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let (ca_key, leaf_key) = (key(), key());
    let mut ca = CertificateParams::new(vec!["podnet clock test CA".to_string()]).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    std::fs::write(ca_file, ca.self_signed(&ca_key).unwrap().pem()).unwrap();
    let issuer = Issuer::new(ca, ca_key);
    let mut leaf = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
    leaf.not_before = rcgen::date_time_ymd(years.0, 1, 1);
    leaf.not_after = rcgen::date_time_ymd(years.1, 1, 1);
    let leaf = leaf.signed_by(&leaf_key, &issuer).unwrap();
    let acceptor = pod_tls::server::acceptor(
        Arc::new(pod_tls::crypto::ring_classical()),
        leaf.pem().as_bytes(),
        leaf_key.serialize_pem().as_bytes(),
        &[],
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move { drop(acceptor.accept(socket).await) });
        }
    });
    url
}

/// The clock of this host refuses the certificate of the relay. Each command says it
/// with the same word, for a pair with one way and for a host with several.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wrong_clock_has_one_word_for_each_command() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, true).await;
    let path = |name: &str| fronts.dir.path().join(name);
    for years in [(2100, 2110), (2001, 2005)] {
        let url = server(&path("clock.pem"), years).await;
        let mut host: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        host["ways"][0]["url"] = url.clone().into();
        let _ = std::fs::remove_file(path("clock.json"));
        test_host::write_private(path("clock.json"), host.to_string()).unwrap();
        let host = path("clock.json").display().to_string();
        let token = format!("layer1+{CONNECT_TOKEN}");
        for args in [
            &["connect", NAME, "--token", &token, "--wait", "0"][..],
            &["connect", "--pair-file", &host, "--no-derp", "--wait", "0"],
            &["status", NAME, "--token", &token],
            &["status", "--pair-file", &host, "--no-derp"],
            &["pair", "--no-derp"],
        ] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
            cmd.args(["--ca-file", path("clock.pem").to_str().unwrap()])
                .args(["--no-proxy", "relay", "--relay", &url])
                .args(args)
                .arg("--json")
                .env("PODNET_STATE_DIR", path("operator"))
                .stdin(Stdio::null());
            let out = timeout(HANG, cmd.output()).await.expect("no end").unwrap();
            // A state is on stdout, and a failure on stderr.
            let said = [out.stdout.clone(), out.stderr.clone()].concat();
            let said = String::from_utf8_lossy(&said).into_owned();
            let doc: Value = serde_json::from_str(said.lines().last().unwrap()).unwrap();
            assert_eq!(out.status.code(), Some(69), "{args:?}: {said}");
            assert_eq!(doc["reason"], "clock_wrong", "{args:?}: {said}");
        }
    }
}

/// The open of a named pipe with no reader would hold the session for ever.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pipe_of_the_events_that_nobody_reads_is_an_error() {
    use std::io::BufRead as _;
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, false).await;
    let pipe = fronts.dir.path().join("pipe").display().to_string();
    let name = std::ffi::CString::new(pipe.clone()).unwrap();
    // SAFETY: a path that ends with a zero byte.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let args = ["connect", "--pair-file", &file, "--events", &pipe];
    let mut cmd = fronts.podnet("operator", &args);
    let out = timeout(Duration::from_secs(60), cmd.stdin(Stdio::null()).output()).await;
    let out = out.expect("the command waits for a reader").unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(71), "{said}");
    assert!(said.contains("nobody reads this named pipe"), "{said}");
    // With a reader, the events go there.
    let (_node, _) = fronts.node("node", &[NAME]).await;
    let (ready, opened) = std::sync::mpsc::channel();
    let read = pipe.clone();
    let reader = std::thread::spawn(move || {
        let flags = libc::O_NONBLOCK;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut open = std::fs::OpenOptions::new();
        let first = open.read(true).custom_flags(flags).open(&read).unwrap();
        ready.send(()).unwrap();
        // This open waits for the writer.
        let lines = std::io::BufReader::new(std::fs::File::open(&read).unwrap());
        drop(first);
        lines.lines().map_while(Result::ok).collect::<Vec<_>>()
    });
    opened.recv().unwrap();
    let mut session = fronts.session(fronts.podnet("operator", &args)).await;
    drop(session.stdin.take());
    let status = timeout(HANG, session.wait()).await.unwrap().unwrap();
    assert_eq!(status.code(), Some(0));
    let lines = reader.join().unwrap();
    assert!(lines[0].contains(r#""event":"took""#), "{lines:?}");
    assert!(lines[1].contains(r#""event":"ended""#), "{lines:?}");
}
