//! What a pair states about the resumable layer: `relay pair` writes it,
//! `relay node` and `relay connect` follow it, and a flag wins over it. The
//! binary runs against the fake relay of the tests of the reverse mode.

mod test_host;

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};

const NAME: &str = "testnode";
/// The tokens that the fake relay takes: made-up values of a test.
const NODE_TOKEN: &str = "testonlynode0z9y8x7w";
const CONNECT_TOKEN: &str = "testonlyconnect0z9y8x7w";

#[path = "relay_reverse/fake.rs"]
#[allow(dead_code)]
mod fake;

/// The time of each step: less than the 30 s that an operator with the layer
/// waits for a node that says nothing.
const LIMIT: Duration = Duration::from_secs(20);
/// How long a session that waits for the node must give nothing.
const QUIET: Duration = Duration::from_secs(3);
const BANNER: &[u8] = b"SSH-2.0-test\r\n";

fn ms_from_now(ahead: Duration) -> u64 {
    (std::time::SystemTime::now() + ahead)
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// The state directory, the run directory and the files of one host.
struct Host {
    dir: tempfile::TempDir,
}

impl Host {
    fn new() -> Host {
        let dir = test_host::private_dir().unwrap();
        for sub in ["state/relay", "run"] {
            podnet::state::make_dirs(&dir.path().join(sub)).unwrap();
        }
        Host { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn podnet(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(args)
            .env("PODNET_STATE_DIR", self.path("state"))
            .env("PODNET_RUN_DIR", self.path("run"))
            .env_remove("PODNET_RELAY")
            .env_remove("PODNET_RELAY_CONNECT_TOKEN")
            .env_remove("RUST_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cmd
    }

    async fn run(&self, args: &[&str], token: Option<&str>) -> Output {
        let mut cmd = self.podnet(args);
        if let Some(token) = token {
            cmd.env("PODNET_RELAY_CONNECT_TOKEN", token);
        }
        tokio::time::timeout(LIMIT, cmd.output())
            .await
            .expect("an end in time")
            .unwrap()
    }

    /// Write the pair `name` as the store keeps it.
    fn pair(&self, name: &str, url: &str, states: Option<bool>, left: Duration) {
        let mut doc = part(url, states, left);
        doc["name"] = name.into();
        doc["node_token"] = NODE_TOKEN.into();
        doc["stop_token"] = "".into();
        let path = self.path(&format!("state/relay/pair-{name}.json"));
        test_host::write_private(path, doc.to_string()).unwrap();
    }

    /// Write the part of the operator to a private file; its path.
    fn part(&self, url: &str, states: Option<bool>) -> String {
        let path = self.path(&format!("part-{states:?}"));
        let doc = part(url, states, Duration::from_secs(3600));
        test_host::write_private(&path, doc.to_string()).unwrap();
        path.display().to_string()
    }

    /// Start a node to `to` and wait until it is at the relay. Its log goes
    /// to the file `node.log`.
    async fn node(&self, state: &Mutex<fake::State>, args: &[&str], to: &str) -> Child {
        let args = [&["relay", "node", "--to", to], args].concat();
        self.start(state, &args).await
    }

    /// Start a command that runs a node, as [`Host::node`].
    async fn start(&self, state: &Mutex<fake::State>, args: &[&str]) -> Child {
        let before = state.lock().unwrap().node_sockets;
        let log = std::fs::File::create(self.path("node.log")).unwrap();
        let child = self
            .podnet(args)
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        sockets(state, before + 1).await;
        child
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.path("node.log")).unwrap()
    }
}

async fn sockets(state: &Mutex<fake::State>, want: usize) {
    for _ in 0..800 {
        if state.lock().unwrap().node_sockets >= want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no node socket {want}");
}

/// The part of the operator of the pair `NAME`.
fn part(url: &str, states: Option<bool>, left: Duration) -> serde_json::Value {
    let mut doc = serde_json::json!({
        "relay": url, "name": NAME, "connect_token": CONNECT_TOKEN, "expires": ms_from_now(left),
    });
    if let Some(states) = states {
        doc["layered"] = states.into();
    }
    doc
}

/// A TCP target that echoes; with `first`, it sends [`BANNER`] before.
async fn target(first: bool) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                if first {
                    let _ = socket.write_all(BANNER).await;
                }
                let (mut r, mut w) = socket.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    addr
}

/// How a session must go.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Goes {
    /// The bytes arrive in the resumable layer.
    Layer,
    /// The bytes arrive with no layer.
    Plain,
    /// The operator exits 78 and names `--resume`.
    Refused,
    /// A target that sends first is reached with no layer; with a target that
    /// waits for the client, both ends wait for 30 s.
    Waits,
}
use Goes::{Layer, Plain, Refused, Waits};

/// One session of `relay connect` with `args`. Gives its stderr.
async fn session(
    host: &Host,
    state: &Mutex<fake::State>,
    (args, token): (&[&str], Option<&str>),
    first: bool,
    goes: Goes,
    row: &str,
) -> String {
    state.lock().unwrap().tap = Some(Vec::new());
    let mut cmd = host.podnet(&[&["relay", "connect"], args].concat());
    if let Some(token) = token {
        cmd.env("PODNET_RELAY_CONNECT_TOKEN", token);
    }
    let mut child = cmd.stdin(Stdio::piped()).spawn().unwrap();
    // Each byte value, over more than one frame.
    let sent: Vec<u8> = (0..100_000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    // The node ends a session whose bytes are not of the layer. An operator
    // that still sends then can lose the greeting of the node (`broken` of
    // the operator of `pod-relay`): a refused operator sends nothing here.
    let request = match goes {
        Refused => Vec::new(),
        _ => sent.clone(),
    };
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&request).await;
        let _ = stdin.flush().await;
        stdin
    });
    let mut want = if first { BANNER.to_vec() } else { Vec::new() };
    want.extend_from_slice(&sent);
    let mut got = vec![0u8; want.len()];
    let limit = if goes == Waits && !first {
        QUIET
    } else {
        LIMIT
    };
    let read = tokio::time::timeout(limit, stdout.read_exact(&mut got)).await;
    match (goes, read) {
        (Waits, Err(_)) if !first => assert_eq!(got[0], 0, "{row}: bytes came"),
        (Refused, Ok(Err(_))) => {
            let status = tokio::time::timeout(LIMIT, child.wait())
                .await
                .expect("the end in time");
            assert_eq!(status.unwrap().code(), Some(78), "{row}");
        }
        (Layer | Plain, Ok(Ok(_))) | (Waits, Ok(Ok(_))) if goes != Waits || first => {
            assert!(got == want, "{row}: the bytes differ");
        }
        (_, read) => panic!("{row}: {goes:?}: {read:?}\n{}", host.log()),
    }
    let tap = state.lock().unwrap().tap.take().unwrap();
    let magic = pod_session::record::MAGIC;
    let layer = tap.windows(magic.len()).any(|w| w == &magic[..]);
    assert_eq!(layer, matches!(goes, Layer | Refused), "{row}: the layer");
    let _ = child.kill().await;
    drop(writer.await);
    let mut text = String::new();
    let _ = stderr.read_to_string(&mut text).await;
    assert!(!text.contains(CONNECT_TOKEN), "{row}: {text}");
    if goes == Refused {
        assert!(text.contains("--resume"), "{row}: {text}");
    }
    text
}

/// What the pair states x the flag of the node x the flag of the operator,
/// for a target that sends first and one that waits for the client.
#[tokio::test(flavor = "multi_thread")]
async fn the_ends_of_a_pair_follow_its_statement_and_their_flags() {
    test_host::need_loopback!();
    // (the pair states, the flag of the node, [no flag, --resume, --plain]
    // of the operator).
    type Row = (Option<bool>, Option<&'static str>, [Goes; 3]);
    const ROWS: [Row; 9] = [
        (Some(true), None, [Layer, Layer, Refused]),
        (Some(true), Some("--resume"), [Layer, Layer, Refused]),
        (Some(true), Some("--plain"), [Waits, Waits, Plain]),
        (Some(false), None, [Plain, Waits, Plain]),
        (Some(false), Some("--resume"), [Refused, Layer, Refused]),
        (Some(false), Some("--plain"), [Plain, Waits, Plain]),
        (None, None, [Plain, Waits, Plain]),
        (None, Some("--resume"), [Refused, Layer, Refused]),
        (None, Some("--plain"), [Plain, Waits, Plain]),
    ];
    let runs = ROWS
        .into_iter()
        .flat_map(|row| [(row, true), (row, false)])
        .map(|((states, node_flag, ends), first)| async move {
            let (url, state) = fake::fake_relay(None).await;
            let host = Host::new();
            host.pair(NAME, &url, states, Duration::from_secs(3600));
            let file = host.part(&url, states);
            let to = target(first).await;
            let mut flags = vec![NAME];
            flags.extend(node_flag);
            let _node = host.node(&state, &flags, &to).await;
            for (flag, goes) in [None, Some("--resume"), Some("--plain")]
                .into_iter()
                .zip(ends)
            {
                let row = format!(
                    "states {states:?}, node {node_flag:?}, operator {flag:?}, target first {first}"
                );
                let mut args = vec!["--pair-file", file.as_str()];
                args.extend(flag);
                let text = session(&host, &state, (&args, None), first, goes, &row).await;
                let hint = text.contains("does not state the resumable layer");
                assert_eq!(hint, states.is_none() && flag.is_none(), "{row}: {text}");
            }
            // One warning of the node when its flag is not what the pair
            // states.
            let log = host.log();
            let warned = log.matches("this node runs the").count();
            let differs = matches!(
                (states, node_flag),
                (Some(true), Some("--plain")) | (Some(false), Some("--resume"))
            );
            assert_eq!(warned, usize::from(differs), "{log}");
            assert!(!log.contains(NODE_TOKEN) && !log.contains(CONNECT_TOKEN));
        });
    futures::stream::iter(runs)
        .buffer_unordered(4)
        .collect::<Vec<()>>()
        .await;
}

/// A token states the layer by its mark, in each way to give it. The relay
/// gets the bare token (the fake relay refuses each other one), and no
/// output has the token.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_is_read_in_both_forms_and_an_unknown_mark_is_refused() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new();
    host.pair(NAME, &url, Some(true), Duration::from_secs(3600));
    let to = target(false).await;
    let _node = host.node(&state, &[NAME], &to).await;
    let marked = format!("layer1+{CONNECT_TOKEN}");
    let marked_file = host.path("marked");
    test_host::write_private(&marked_file, format!("{marked}\n")).unwrap();
    let marked_file = marked_file.display().to_string();
    let flag = format!("--token={marked}");
    let base = ["--relay", url.as_str(), NAME];
    let with = |more: &[&str]| -> Vec<String> {
        base.iter()
            .chain(more)
            .map(|w| w.to_string())
            .collect::<Vec<_>>()
    };
    let bad = host.path("bad");
    test_host::write_private(&bad, format!("layer2+{CONNECT_TOKEN}")).unwrap();
    let cases: [(Vec<String>, Option<&str>, Goes); 7] = [
        (with(&[]), Some(marked.as_str()), Layer),
        (with(&[&flag]), None, Layer),
        (with(&["--token-file", &marked_file]), None, Layer),
        // The local pair file states it too.
        (with(&[]), None, Layer),
        (with(&[]), Some(CONNECT_TOKEN), Refused),
        (with(&["--resume"]), Some(CONNECT_TOKEN), Layer),
        // The file of the pair wins over the variable.
        (
            vec!["--pair-file".into(), host.part(&url, Some(true))],
            Some("testonly-other"),
            Layer,
        ),
    ];
    for (args, token, goes) in &cases {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let row = format!("case {}", args.len());
        session(&host, &state, (&args, *token), false, *goes, &row).await;
    }
    let bad = bad.display().to_string();
    let unknown = format!("layer2+{CONNECT_TOKEN}");
    let pair_file = host.part(&url, Some(true));
    let refused: [(&[&str], Option<&str>, i32, &str); 6] = [
        (&[NAME], Some(&unknown), 78, "does not know"),
        (&[NAME, "--token-file", &bad], None, 78, "does not know"),
        // The token in the place of the name.
        (&[&marked], None, 64, "is not a pair name"),
        (
            &["other", "--pair-file", &pair_file],
            None,
            64,
            "not of other",
        ),
        (
            &["--pair-file", &pair_file, "--token", &marked],
            None,
            64,
            "give one of them",
        ),
        (&[], None, 64, "NAME"),
    ];
    for (args, token, code, words) in refused {
        let out = host
            .run(&[&["relay", "connect"], args].concat(), token)
            .await;
        let text = format!("{out:?}");
        assert_eq!(out.status.code(), Some(code), "{words}: {text}");
        assert!(text.contains(words), "{words}: {text}");
        assert!(!text.contains(CONNECT_TOKEN), "{words}: the token shows");
    }
}

/// The record, the log and the command line of an instance have no token,
/// for a marked token and for a pair file.
#[tokio::test(flavor = "multi_thread")]
async fn an_instance_shows_no_token() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new();
    host.pair(NAME, &url, Some(true), Duration::from_secs(3600));
    let to = target(true).await;
    let _node = host.node(&state, &[NAME], &to).await;
    let marked = format!("layer1+{CONNECT_TOKEN}");
    let file = host.part(&url, Some(true));
    let rest = ["--listen", "tcp://127.0.0.1:0", "--detach", "--name"];
    for (name, how) in [
        ("tok", vec!["--relay", &url, NAME, "--token", &marked]),
        ("part", vec!["--pair-file", &file]),
    ] {
        let args = [&["relay", "connect"], &how[..], &rest, &[name]].concat();
        // --detach leaves a child: its pipes stay open.
        let status = host
            .podnet(&args)
            .stdout(std::fs::File::create(host.path("ready")).unwrap())
            .stderr(Stdio::null())
            .status();
        let status = tokio::time::timeout(LIMIT, status).await.unwrap().unwrap();
        let ready = std::fs::read_to_string(host.path("ready")).unwrap();
        assert!(status.success(), "{ready}");
        let doc: serde_json::Value = serde_json::from_str(&ready).unwrap();
        let listen = doc["listen"].as_str().unwrap();
        let addr = listen.strip_prefix("tcp://").unwrap();
        let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut banner = [0u8; BANNER.len()];
        tokio::time::timeout(LIMIT, socket.read_exact(&mut banner))
            .await
            .expect("the banner in time")
            .unwrap();
        assert_eq!(banner, BANNER, "{name}");
        let ps = host.run(&["ps", "--json"], None).await;
        let ps = String::from_utf8(ps.stdout).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&ps).unwrap();
        let pid = doc["instances"][0]["pid"].as_u64().unwrap();
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap();
        let record = std::fs::read_to_string(host.path(&format!("run/{name}.json"))).unwrap();
        let log = std::fs::read_to_string(host.path(&format!("run/{name}.log"))).unwrap();
        host.run(&["stop", name], None).await;
        for text in [
            ready,
            ps,
            record,
            log,
            String::from_utf8_lossy(&line).into(),
        ] {
            assert!(!text.contains(CONNECT_TOKEN), "{name}: the token shows");
        }
    }
}

/// A node with no pair name takes the next stored pair at the expiry, in the
/// mode that this pair states.
#[tokio::test(flavor = "multi_thread")]
async fn the_next_pair_of_a_node_has_its_own_mode() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new();
    host.pair("old", &url, Some(false), Duration::from_secs(4));
    let soon = ms_from_now(Duration::from_secs(4));
    state.lock().unwrap().ends.insert("old".into(), soon);
    let to = target(false).await;
    let _node = host.node(&state, &[], &to).await;
    host.pair(NAME, &url, Some(true), Duration::from_secs(3600));
    sockets(&state, 2).await;
    session(
        &host,
        &state,
        (&[NAME], None),
        false,
        Layer,
        "the next pair",
    )
    .await;
}

/// Send `request` in a session of `relay connect` with `args`. The first
/// bytes of the answer, as many as `want` has, and whether the layer ran.
async fn answer(
    host: &Host,
    state: &Mutex<fake::State>,
    args: &[&str],
    request: &str,
    want: &str,
) -> (String, bool) {
    state.lock().unwrap().tap = Some(Vec::new());
    let mut child = host
        .podnet(&[&["relay", "connect"], args].concat())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let _ = stdin.write_all(request.as_bytes()).await;
    let mut got = vec![0u8; want.len()];
    let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
    let read = tokio::time::timeout(LIMIT, read).await;
    assert!(
        matches!(read, Ok(Ok(_))),
        "{args:?}: {read:?}\n{}",
        host.log()
    );
    let tap = state.lock().unwrap().tap.take().unwrap();
    let magic = pod_session::record::MAGIC;
    let layer = tap.windows(magic.len()).any(|w| w == &magic[..]);
    (String::from_utf8_lossy(&got).into_owned(), layer)
}

/// Each command that runs the node of a pair follows the statement of the
/// pair: an operator with the local pair file does the same, so no session
/// waits.
#[tokio::test(flavor = "multi_thread")]
async fn each_node_command_follows_the_pair() {
    test_host::need_loopback!();
    let to = target(false).await;
    for states in [true, false] {
        let (url, state) = fake::fake_relay(None).await;
        let host = Host::new();
        host.pair(NAME, &url, Some(states), Duration::from_secs(3600));
        let files = host.path("run").display().to_string();
        let get = "GET / HTTP/1.1\r\nhost: x\r\n\r\n";
        let cases: [(&[&str], &str, &str); 3] = [
            (
                &["expose", &to, "--via", "relay", "--", NAME],
                "hello",
                "hello",
            ),
            (
                &["serve", &files, "--ingress", "relay", "--pair", NAME],
                get,
                "HTTP/1.1 ",
            ),
            (
                &[
                    "git",
                    "serve",
                    "--root",
                    &files,
                    "--ingress",
                    "relay",
                    "--pair",
                    NAME,
                    "--anon-read",
                ],
                "",
                "SSH-2.0-",
            ),
        ];
        for (args, request, want) in cases {
            let _node = host.start(&state, args).await;
            let (got, layer) = answer(&host, &state, &[NAME], request, want).await;
            assert_eq!((got.as_str(), layer), (want, states), "{args:?}");
        }
    }
}

/// `--seal` runs the layer with no `--resume`, for a pair that states
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_sealed_session_needs_no_resume_flag() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new();
    host.pair(NAME, &url, None, Duration::from_secs(3600));
    // The two ends have one state directory, so one key.
    let key = host
        .run(&["link", "status", "--create", "--json"], None)
        .await;
    let doc: serde_json::Value = serde_json::from_slice(&key.stdout).unwrap();
    let key = doc["identity"]["fingerprint"].as_str().unwrap();
    let allow = host.path("allow");
    test_host::write_private(&allow, format!("{key}\n")).unwrap();
    let allow = allow.display().to_string();
    let to = target(false).await;
    let _node = host
        .node(&state, &[NAME, "--seal", "--allow", &allow], &to)
        .await;
    let args = [NAME, "--seal", "--peer", key];
    let (got, layer) = answer(&host, &state, &args, "hello", "hello").await;
    assert_eq!((got.as_str(), layer), ("hello", true));
}

/// A relay over TLS that makes a pair: its URL, and the file of its CA.
async fn pair_maker(dir: &Path) -> (String, String) {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};
    let key = || KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let ca_key = key();
    let mut ca = CertificateParams::new(vec!["podnet pair test CA".to_string()]).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_file = dir.join("ca.pem");
    std::fs::write(&ca_file, ca.self_signed(&ca_key).unwrap().pem()).unwrap();
    let issuer = rcgen::Issuer::new(ca, ca_key);
    let leaf_key = key();
    let leaf = CertificateParams::new(vec!["127.0.0.1".to_string()])
        .unwrap()
        .signed_by(&leaf_key, &issuer)
        .unwrap();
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
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(socket).await else {
                    return;
                };
                let mut head = [0u8; 4096];
                let _ = tls.read(&mut head).await;
                let body = serde_json::json!({
                    "name": NAME, "node_token": NODE_TOKEN, "connect_token": CONNECT_TOKEN,
                    "stop_token": "testonlystop0z9y8x7w",
                    "expires": ms_from_now(Duration::from_secs(3600)),
                })
                .to_string();
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.write_all(answer.as_bytes()).await;
                let _ = tls.shutdown().await;
            });
        }
    });
    (url, ca_file.display().to_string())
}

/// `relay pair` states the layer in the pair file, the token, the JSON and
/// the operator file; `--plain` states the plain mode.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_pair_states_the_layer_and_writes_the_operator_file() {
    use std::os::unix::fs::PermissionsExt as _;
    test_host::need_loopback!();
    let host = Host::new();
    let (url, ca) = pair_maker(host.dir.path()).await;
    let base = [
        "--ca-file",
        &ca,
        "--no-proxy",
        "relay",
        "--relay",
        &url,
        "pair",
        "--no-derp",
    ];
    let marked = format!("layer1+{CONNECT_TOKEN}");
    let file = host.path("operator.json");
    let shown = file.display().to_string();
    let read = |path: &Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    };
    let file_flags = ["--operator-file", shown.as_str()];
    for (flags, layered, text) in [
        (&["--json"][..], true, marked.as_str()),
        (&["--json", "--plain", "--replace"], false, CONNECT_TOKEN),
    ] {
        let out = host
            .run(&[&base[..], &file_flags, flags].concat(), None)
            .await;
        assert!(out.status.success(), "{out:?}");
        let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["layered"], layered, "{doc}");
        for field in ["connect_token", "relay_token"] {
            assert_eq!(doc[field], CONNECT_TOKEN, "the bare token: {field}");
        }
        assert_eq!(doc["connect_token_text"], text, "{doc}");
        assert_eq!(doc["operator_file"], shown.as_str(), "{doc}");
        assert_eq!(
            read(Path::new(doc["file"].as_str().unwrap()))["layered"],
            layered
        );
        let part = read(&file);
        assert_eq!(part["layered"], layered);
        assert!(part.get("node_token").is_none() && part.get("stop_token").is_none());
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
    }
    // The file exists: no pair is made, and the file stays.
    let out = host.run(&[&base[..], &file_flags].concat(), None).await;
    assert_eq!(out.status.code(), Some(64), "{out:?}");
    assert_eq!(read(&file)["layered"], false);
    // The text for a person has the marked token, and no node token.
    let out = host.run(&base, None).await;
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(&format!("connect     {marked}\n")), "{text}");
    assert!(!text.contains(NODE_TOKEN), "{text}");
    let out = host.run(&[&base[..], &["--plain"]].concat(), None).await;
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains(&format!("connect     {CONNECT_TOKEN}\n")),
        "{text}"
    );
}
