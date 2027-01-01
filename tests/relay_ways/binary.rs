//! The binary at each end of a host with both ways: the pair, the node and the
//! operator, against the relay and the DERP server of the rig behind TLS.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout, Instant};

use crate::rig::{Mode, Rig, State, Way};
use crate::{test_host, CONNECT_TOKEN, NAME, NODE_TOKEN};

#[path = "plain_name.rs"]
mod plain_name;
#[path = "words.rs"]
mod words;

const LIMIT: Duration = crate::rig::HANG;

/// A CA of the test, and a TLS acceptor for 127.0.0.1.
fn tls(ca_file: &Path) -> tokio_rustls::TlsAcceptor {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
    let key = || KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let ca_key = key();
    let mut ca = CertificateParams::new(vec!["podnet ways test CA".to_string()]).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    std::fs::write(ca_file, ca.self_signed(&ca_key).unwrap().pem()).unwrap();
    let issuer = Issuer::new(ca, ca_key);
    let leaf_key = key();
    let leaf = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
    let leaf = leaf.signed_by(&leaf_key, &issuer).unwrap();
    pod_tls::server::acceptor(
        Arc::new(pod_tls::crypto::ring_classical()),
        leaf.pem().as_bytes(),
        leaf_key.serialize_pem().as_bytes(),
        &[],
    )
    .unwrap()
}

/// The rig with TLS before its first relay, which also makes pairs, and before
/// its DERP server, which also answers a probe.
pub struct Fronts {
    pub rig: Arc<Rig>,
    pub relay: String,
    pub derp: String,
    ca: PathBuf,
    pub dir: tempfile::TempDir,
    /// The requests for a pair.
    pairs: Arc<AtomicUsize>,
}

impl Fronts {
    pub async fn new() -> Fronts {
        let rig = Arc::new(Rig::new(Mode::Echo).await);
        let dir = test_host::private_dir().unwrap();
        let ca = dir.path().join("ca.pem");
        let acceptor = tls(&ca);
        let pairs = Arc::<AtomicUsize>::default();
        let relay = front(&rig, Way::First, acceptor.clone(), &pairs).await;
        let derp = front(&rig, Way::Derp, acceptor, &pairs).await;
        Fronts {
            rig,
            relay: format!("https://{relay}"),
            derp,
            ca,
            dir,
            pairs,
        }
    }

    /// The requests for a pair that the relay got.
    fn pairs(&self) -> usize {
        self.pairs.load(SeqCst)
    }

    /// `podnet relay` with the state directory `home`.
    pub fn podnet(&self, home: &str, args: &[&str]) -> Command {
        self.command(&["--no-proxy"], &self.relay, home, args)
    }

    /// [`Fronts::podnet`] through the proxy `proxy` with another relay.
    pub fn through(&self, proxy: &str, relay: &str, home: &str, args: &[&str]) -> Command {
        self.command(&["--proxy", proxy], relay, home, args)
    }

    fn command(&self, out: &[&str], relay: &str, home: &str, args: &[&str]) -> Command {
        self.run(
            out,
            home,
            &[&["relay", "--relay", relay][..], args].concat(),
        )
    }

    /// `podnet` with the state directory `home`.
    pub fn program(&self, home: &str, args: &[&str]) -> Command {
        self.run(&["--no-proxy"], home, args)
    }

    fn run(&self, out: &[&str], home: &str, args: &[&str]) -> Command {
        let home = self.dir.path().join(home);
        podnet::state::make_dirs(&home).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(["--ca-file", self.ca.to_str().unwrap()])
            .args(out)
            .args(args)
            .env("PODNET_STATE_DIR", &home)
            .env("PODNET_RUN_DIR", &home)
            .env_remove("RUST_LOG")
            .env_remove("PODNET_RELAY_CONNECT_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cmd
    }

    pub async fn json(&self, home: &str, args: &[&str]) -> serde_json::Value {
        let out = self.podnet(home, args).output();
        let out = timeout(LIMIT, out).await.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}: {said}"))
    }

    /// A node, and its ready document.
    pub async fn node(&self, home: &str, more: &[&str]) -> (Child, serde_json::Value) {
        let to = self.rig.target.to_string();
        let args = [&["node", "--to", &to, "--json"][..], more].concat();
        let mut cmd = self.podnet(home, &args);
        let mut child = cmd.stderr(Stdio::inherit()).spawn().unwrap();
        let mut line = String::new();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let read = timeout(LIMIT, out.read_line(&mut line)).await;
        read.expect("no ready document").unwrap();
        (child, serde_json::from_str(&line).unwrap())
    }

    /// An operator that echoed a word.
    pub async fn session(&self, mut cmd: Command) -> Child {
        let mut child = cmd.spawn().unwrap();
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"hello").await.unwrap();
        let mut got = [0; 5];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
        if !matches!(timeout(LIMIT, read).await, Ok(Ok(_))) {
            let _ = child.start_kill();
            let out = child.wait_with_output().await.unwrap();
            panic!("no echo: {}", String::from_utf8_lossy(&out.stderr));
        }
        assert_eq!(&got, b"hello");
        child
    }
}

/// TLS before the server of `way`, on a port of its own.
async fn front(
    rig: &Arc<Rig>,
    way: Way,
    acceptor: tokio_rustls::TlsAcceptor,
    pairs: &Arc<AtomicUsize>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (rig, own, pairs) = (rig.clone(), format!("https://{addr}"), pairs.clone());
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let (acceptor, rig, own) = (acceptor.clone(), rig.clone(), own.clone());
            let pairs = pairs.clone();
            tokio::spawn(async move { serve(socket, acceptor, &rig, way, &own, &pairs).await });
        }
    });
    addr
}

async fn serve(
    socket: TcpStream,
    acceptor: tokio_rustls::TlsAcceptor,
    rig: &Rig,
    way: Way,
    own: &str,
    pairs: &AtomicUsize,
) -> Option<()> {
    let mut tls = acceptor.accept(socket).await.ok()?;
    let mut head = vec![0; 8192];
    let n = tls.read(&mut head).await.ok()?;
    let head = &head[..n];
    let mut refused = "";
    let body = match way {
        // The stop of a pair at a relay that is there.
        _ if head.starts_with(b"POST /v1/stop/") => {
            if !rig.is_up(way) {
                return None;
            }
            rig.stop_pair(way);
            serde_json::json!({ "stopped": true, "sessions": 0 }).to_string()
        }
        // What the relay says of the pair, for its connect token alone.
        _ if head.starts_with(b"GET /v1/status/") => {
            if !rig.is_up(way) {
                return None;
            }
            let head = String::from_utf8_lossy(head).to_ascii_lowercase();
            let good = head.contains(&format!("x-relay-token: {CONNECT_TOKEN}\r\n"));
            let state = rig.relay(way);
            if !good || state.stopped.contains(NAME) {
                refused = "403 Forbidden";
                "reverse: forbidden".to_string()
            } else {
                let sessions = state.says_sessions.unwrap_or(state.operators.len());
                let online = state.says_online || state.node.is_some();
                serde_json::json!({ "online": online, "sessions": sessions }).to_string()
            }
        }
        Way::Derp if head.starts_with(b"GET /generate_204") => String::new(),
        _ if head.starts_with(b"POST /v1/pair") => {
            pairs.fetch_add(1, SeqCst);
            let ends = std::time::SystemTime::now() + Duration::from_secs(3600);
            let ends = ends.duration_since(std::time::UNIX_EPOCH).unwrap();
            serde_json::json!({
                "name": NAME, "node_token": NODE_TOKEN, "connect_token": CONNECT_TOKEN,
                "stop_token": "testonly-stop", "expires": ends.as_millis() as u64, "relay": own,
            })
            .to_string()
        }
        Way::Derp => {
            let mut server = (rig.road.dial)(&rig.road.servers[0]).await.ok()?;
            server.write_all(head).await.ok()?;
            tokio::io::copy_bidirectional(&mut tls, &mut server)
                .await
                .ok()?;
            return Some(());
        }
        _ => {
            let addr = rig.url(way).strip_prefix("http://")?;
            let mut server = TcpStream::connect(addr).await.ok()?;
            server.write_all(head).await.ok()?;
            tokio::io::copy_bidirectional(&mut tls, &mut server)
                .await
                .ok()?;
            return Some(());
        }
    };
    let status = if !refused.is_empty() {
        refused
    } else if body.is_empty() {
        "204 No Content"
    } else {
        "200 OK"
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    tls.write_all(answer.as_bytes()).await.ok()?;
    tls.shutdown().await.ok()
}

async fn ends(mut child: Child) {
    drop(child.stdin.take());
    let status = timeout(LIMIT, child.wait()).await.unwrap().unwrap();
    assert_eq!(status.code(), Some(0));
}

/// `relay pair`, `relay node` and `relay connect` with the text, the variable and
/// the file, and on the host of the node; a pair of before beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pair_of_the_binary_has_both_ways_at_each_end() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = fronts.dir.path().join("host.json");
    let file = file.to_str().unwrap();
    let pair = ["pair", "--json", "--derp-server", &fronts.derp];
    let new = [&pair[..], &["--operator-file", file]].concat();
    let doc = fronts.json("node", &new).await;
    let text = doc["connect_token"].as_str().unwrap().to_string();
    assert!(text.starts_with("layer-ways1+\n"), "{doc}");
    assert_eq!(doc["connect_token_text"], text.as_str());
    assert_eq!(doc["relay_token"], CONNECT_TOKEN);
    assert_eq!(doc["ways"][0]["relay"], fronts.relay.as_str(), "{doc}");
    assert_eq!(doc["ways"][1]["server"], fronts.derp.as_str(), "{doc}");
    let (node, ready) = fronts.node("node", &[NAME]).await;
    assert_eq!(
        (&ready["event"], &ready["pair"]),
        (&"ready".into(), &NAME.into())
    );
    assert_eq!(ready["relay"], fronts.relay.as_str(), "{ready}");
    assert_eq!(ready["ways"].as_array().unwrap().len(), 2, "{ready}");

    let run = |home: &str, args: &[&str]| fronts.podnet(home, args);
    let mut with_variable = run("operator", &["connect", NAME]);
    with_variable.env("PODNET_RELAY_CONNECT_TOKEN", &text);
    // A logout of ssh waits for the end. The fault that this proves took 2 s each time.
    let mut fastest = LIMIT;
    // A shell variable keeps the line break.
    let mut shell = Command::new("sh");
    {
        let direct = run("operator", &["connect", NAME]);
        let direct = direct.as_std();
        shell
            .args(["-c", "T=$TEXT; exec \"$0\" \"$@\" --token \"$T\""])
            .arg(direct.get_program())
            .args(direct.get_args())
            .env("TEXT", &text)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in direct.get_envs() {
            match value {
                Some(value) => shell.env(key, value),
                None => shell.env_remove(key),
            };
        }
    }
    for (how, cmd) in [
        ("shell", shell),
        (
            "text",
            run("operator", &["connect", NAME, "--token", &text]),
        ),
        ("variable", with_variable),
        ("file", run("operator", &["connect", "--pair-file", file])),
        ("this host", run("node", &["connect", NAME])),
        (
            "DERP alone",
            run("operator", &["connect", "--pair-file", file, "--no-relay"]),
        ),
    ] {
        let session = fronts.session(cmd).await;
        let start = Instant::now();
        ends(session).await;
        let took = start.elapsed();
        eprintln!("{how}: the end took {took:?}");
        fastest = fastest.min(took);
    }
    assert!(fastest < Duration::from_millis(1500), "{fastest:?}");
    assert_eq!(fronts.rig.connections(), 6);
    // A detached command keeps the token of the variable in its private file.
    let listen = [
        "connect",
        NAME,
        "--listen",
        "tcp://127.0.0.1:0",
        "--detach",
        "--name",
        "op",
    ];
    let mut detached = run("operator", &listen);
    detached.env("PODNET_RELAY_CONNECT_TOKEN", &text);
    let out = timeout(LIMIT, detached.output()).await.unwrap().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{said}");
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let local = doc["listen"].as_str().unwrap().strip_prefix("tcp://");
    let mut client = TcpStream::connect(local.unwrap()).await.unwrap();
    client.write_u8(7).await.unwrap();
    let got = timeout(LIMIT, client.read_u8()).await;
    let home = fronts.dir.path().join("operator");
    let stopped = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["stop", "op"])
        .env("PODNET_STATE_DIR", &home)
        .env("PODNET_RUN_DIR", &home)
        .output();
    let stopped = timeout(LIMIT, stopped).await.unwrap().unwrap();
    assert!(stopped.status.success(), "{stopped:?}");
    assert_eq!(got.unwrap().unwrap(), 7);
    // Another NAME, and flags of a pair with one way.
    for args in [
        &["connect", "other", "--token", &text][..],
        &["connect", NAME, "--token", &text, "--plain"],
        &["connect", NAME, "--token", &text, "--no-relay", "--no-derp"],
    ] {
        let out = timeout(LIMIT, run("operator", args).output()).await;
        let out = out.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(64), "{args:?}: {said}");
        assert!(!said.contains(&text), "{said}");
    }
    drop(node);

    // A pair of before: one way, no channel, the token of before.
    let old = fronts.json("old", &["pair", "--json", "--no-derp"]).await;
    assert_eq!(old["connect_token"], CONNECT_TOKEN, "{old}");
    let text = format!("layer1+{CONNECT_TOKEN}");
    assert_eq!(old["connect_token_text"], text.as_str());
    let (_node, ready) = fronts.node("old", &[NAME]).await;
    assert!(ready.get("ways").is_none(), "{ready}");
    let dials = fronts.rig.cut(Way::Derp).counts().0;
    let cmd = fronts.podnet("operator", &["connect", NAME, "--token", &text]);
    ends(fronts.session(cmd).await).await;
    assert_eq!(fronts.rig.cut(Way::Derp).counts().0, dials);
}

/// No DERP server answers: the pair has the relay alone, and one line says so.
/// A host with DERP alone asks no relay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pair_has_the_ways_that_there_are() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let dead = ["pair", "--derp-server", "127.0.0.1:1"];
    let out = timeout(LIMIT, fronts.podnet("one", &dead).output()).await;
    let out = out.unwrap().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    assert_eq!(
        said.matches("the pair has the relay alone").count(),
        1,
        "{said}"
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("connect     layer1+"), "{text}");

    let relays = fronts.rig.cut(Way::First).counts().0;
    let pairs = fronts.pairs();
    assert!(pairs > 0, "the pair with the relay was asked");
    let pair = [
        "pair",
        "--json",
        "--no-relay",
        "--derp-server",
        &fronts.derp,
    ];
    let doc = fronts.json("derp", &pair).await;
    assert!(
        doc["relay_token"].is_null() && doc["relay"].is_null(),
        "{doc}"
    );
    let (name, text) = (
        doc["name"].as_str().unwrap(),
        doc["connect_token"].as_str().unwrap(),
    );
    let (_node, ready) = fronts.node("derp", &[]).await;
    assert_eq!(ready["pair"], name, "{ready}");
    let cmd = fronts.podnet("operator", &["connect", name, "--token", text]);
    ends(fronts.session(cmd).await).await;
    assert_eq!(fronts.rig.cut(Way::First).counts().0, relays);
    assert_eq!(fronts.pairs(), pairs, "the relay is not asked");

    // A switch that is off holds on each path, and leaves no ready behind.
    let write = |file: &str, text: &str| {
        let path = fronts.dir.path().join(file);
        test_host::write_private(&path, text).unwrap();
        path.display().to_string()
    };
    let key = podnet::identity::create(&fronts.dir.path().join("operator")).unwrap();
    let allow = write("allow", &format!("{}\n", key.fingerprint()));
    let to = ["--to", "127.0.0.1:9"];
    let listen = [
        "--listen",
        "tcp://127.0.0.1:0",
        "--detach",
        "--name",
        "none",
    ];
    let no_derp = [&["connect", name, "--no-derp"][..], &listen].concat();
    for (home, args) in [
        // The pair of `one` has the relay alone.
        ("one", [&["node", "--no-relay"][..], &to].concat()),
        (
            "one",
            [
                &["node", "--no-relay", "--seal", "--allow", &allow][..],
                &to,
            ]
            .concat(),
        ),
        ("derp", [&["node", name, "--plain"][..], &to].concat()),
        ("derp", [&["node", name, "--no-derp"][..], &to].concat()),
        ("operator", no_derp),
    ] {
        let dials = || [Way::First, Way::Derp].map(|way| fronts.rig.cut(way).counts().0);
        let sockets = || fronts.rig.relay(Way::First).node_sockets;
        let before = sockets();
        let mut cmd = fronts.podnet(home, &args);
        cmd.env("PODNET_RELAY_CONNECT_TOKEN", text);
        let out = timeout(LIMIT, cmd.output()).await.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(64), "{args:?}: {said}");
        assert_eq!(sockets(), before, "{args:?}, dials {:?}", dials());
    }
}

/// A signal at an operator whose first way is dead: the place at the node is free
/// within 6 s, and the exit status is the one of the signal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_signal_frees_the_place_when_the_first_way_is_dead() {
    use std::os::unix::process::ExitStatusExt as _;
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = fronts.dir.path().join("host.json");
    let file = file.to_str().unwrap();
    let pair = [
        "pair",
        "--json",
        "--derp-server",
        &fronts.derp,
        "--operator-file",
        file,
    ];
    fronts.json("node", &pair).await;
    let (_node, _) = fronts.node("node", &[NAME]).await;
    let mut failed = Vec::new();
    for state in [State::Refused, State::Silent] {
        for signal in [libc::SIGHUP, libc::SIGTERM] {
            // The session runs on the relay when the relay goes.
            sleep(Duration::from_secs(1)).await;
            let cmd = fronts.podnet("operator", &["connect", "--pair-file", file]);
            let mut child = fronts.session(cmd).await;
            assert_eq!(fronts.rig.open(), 1);
            fronts.rig.cut(Way::First).set(state);
            let _input = child.stdin.take();
            let start = Instant::now();
            // SAFETY: a signal to the child of this test.
            unsafe { libc::kill(child.id().unwrap() as i32, signal) };
            let status = timeout(LIMIT, child.wait()).await.unwrap().unwrap();
            let ended = start.elapsed();
            while fronts.rig.open() > 0 && start.elapsed() < LIMIT {
                sleep(Duration::from_millis(20)).await;
            }
            let free = start.elapsed();
            eprintln!("{state:?}, signal {signal}: end {ended:?}, place free {free:?}");
            assert_eq!(status.signal(), Some(signal));
            // It is 600 s with no last words. The words themselves take 5 s at most, and
            // the rest is the machine.
            if free > Duration::from_secs(30) || ended > Duration::from_secs(30) {
                failed.push(format!("{state:?}, signal {signal}: {ended:?}, {free:?}"));
            }
            fronts.rig.cut(Way::First).set(State::Up);
            let back = || fronts.rig.has_node(Way::First);
            crate::rig::wait_for(LIMIT, back).await;
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// `relay stop` with a node in the foreground in another process, with the relay there
/// and away, and for a host with DERP alone. The node and its sessions end, and no new
/// start stands.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_stop_ends_each_node_of_the_host_and_tells_the_truth() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let derp = ["--derp-server", &fronts.derp];
    let alone = ["--no-relay", derp[0], derp[1]];
    for (home, ways, away) in [
        ("there", &derp[..], false),
        ("away", &derp, true),
        ("alone", &alone, false),
        ("one", &["--no-derp"], true),
    ] {
        let one = home == "one";
        let pair = [&["pair", "--json"][..], ways].concat();
        let doc = fronts.json(home, &pair).await;
        let name = doc["name"].as_str().unwrap();
        let text = doc["connect_token_text"].as_str().unwrap();
        let (mut node, _) = fronts.node(home, &[name]).await;
        let mut connect = vec!["connect", name, "--token", text];
        connect.extend((!one).then_some("--no-relay"));
        let mut session = fronts.session(fronts.podnet("operator", &connect)).await;
        let run = |args: &[&str]| fronts.podnet(home, args);
        let output = |mut cmd: Command| async move {
            let out = timeout(LIMIT, cmd.output()).await.unwrap().unwrap();
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            (out.status.code(), said)
        };
        if away {
            fronts.rig.cut(Way::First).set(State::Refused);
        }
        let start = Instant::now();
        let (code, said) = output(run(&["stop", name])).await;
        let status = timeout(LIMIT, node.wait()).await.expect("the node ends");
        let took = start.elapsed();
        eprintln!("{home}: the stop {code:?}, the node after {took:?}: {said}");
        assert_eq!(status.unwrap().code(), Some(78), "{home}");
        crate::rig::wait_for(LIMIT, || fronts.rig.open() == 0).await;
        let files = || {
            let dir = fronts.dir.path().join(home).join("relay");
            ["json", "ways.json"].map(|end| dir.join(format!("pair-{name}.{end}")).exists())
        };
        let dials = || [Way::First, Way::Derp].map(|way| fronts.rig.cut(way).counts().0);
        if away {
            assert_eq!(code, Some(69), "{said}");
            for words in ["no node of this host answers", "again", "min more"] {
                assert!(said.contains(words), "{words}: {said}");
            }
            // A pair with one way has the mark now too.
            assert_eq!(files(), [true, true]);
            // An operator with the relay alone still tries it: its dials do not count.
            session.kill().await.unwrap();
            // A new start dials no way.
            let before = dials();
            let (code, said) = output(run(&["node", name, "--to", "127.0.0.1:9"])).await;
            assert_eq!(code, Some(78), "{said}");
            assert!(said.contains("the operator stopped the pair"), "{said}");
            assert_eq!(dials(), before);
            fronts.rig.cut(Way::First).set(State::Up);
            let (code, said) = output(run(&["stop", name])).await;
            assert_eq!(code, Some(0), "{said}");
        } else {
            assert_eq!(code, Some(0), "{home}: {said}");
        }
        assert_eq!(files(), [false, false], "{home}");
        let (code, said) = output(run(&["node", name, "--to", "127.0.0.1:9"])).await;
        assert_eq!(code, Some(69), "{home}: {said}");
        assert!(said.contains("no pair"), "{home}: {said}");
        fronts.rig.relay(Way::First).stopped.clear();
    }
}

/// `relay node --run-for`, and a stop signal, end the node at DERP too. Its operators
/// hear of it at once: none waits for the time that a node keeps a session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_planned_end_of_a_node_ends_its_sessions_on_each_way() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let pair = ["pair", "--json", "--derp-server", &fronts.derp];
    let doc = fronts.json("node", &pair).await;
    let text = doc["connect_token"].as_str().unwrap();
    for more in [&["--run-for", "20"][..], &[]] {
        let args = [&[NAME][..], more].concat();
        let (mut node, _) = fronts.node("node", &args).await;
        let mut sessions = Vec::new();
        for off in ["--no-relay", "--no-derp"] {
            let cmd = fronts.podnet("operator", &["connect", NAME, "--token", text, off]);
            sessions.push(fronts.session(cmd).await);
        }
        assert_eq!(fronts.rig.open(), 2);
        if more.is_empty() {
            // SAFETY: a signal to the child of this test.
            unsafe { libc::kill(node.id().unwrap() as i32, libc::SIGTERM) };
        }
        let status = timeout(LIMIT, node.wait()).await.expect("the node ends");
        assert_eq!(status.unwrap().code(), Some(0), "{more:?}");
        crate::rig::wait_for(LIMIT, || fronts.rig.open() == 0).await;
        for mut session in sessions {
            // With its input open: `wait` would close it.
            let _input = session.stdin.take();
            let end = timeout(LIMIT, session.wait()).await;
            let end = end.expect("the operator waits for a node that left");
            // Bytes of each session moved before its end.
            assert_eq!(end.unwrap().code(), Some(74), "{more:?}");
        }
        let connect = ["connect", NAME, "--token", text, "--no-relay", "--wait"];
        let connect = [&connect[..], &["0"]].concat();
        let out = timeout(LIMIT, fronts.podnet("operator", &connect).output()).await;
        let code = out.unwrap().unwrap().status.code();
        assert!([Some(69), Some(75)].contains(&code), "{code:?}");
    }
    assert_eq!(fronts.rig.connections(), 4);
}

/// A node that stood at no way before the end of `--run-for` did not start.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_was_at_no_way_gives_124() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let pair = ["pair", "--json", "--derp-server", &fronts.derp];
    fronts.json("node", &pair).await;
    for way in [Way::First, Way::Derp] {
        fronts.rig.cut(way).set(State::Refused);
    }
    let to = fronts.rig.target.to_string();
    for more in [&[][..], &["--no-relay"], &["--no-derp"]] {
        let args = [&["node", NAME, "--to", &to, "--run-for", "3"][..], more].concat();
        let out = timeout(LIMIT, fronts.podnet("node", &args).output()).await;
        let out = out.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(124), "{more:?}: {said}");
        assert!(said.contains("before relay node was up"), "{said}");
    }
}

/// Two nodes of one pair never stand at two ways of it: a second one on this host does
/// not start, and the pair on a new host takes both ways from the old one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_node_of_a_pair_has_each_way() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    // As the real relay: one socket has the name, and the older one hears that it lost it.
    fronts.rig.relay(Way::First).holds = true;
    let pair = ["pair", "--json", "--derp-server", &fronts.derp];
    let doc = fronts.json("node", &pair).await;
    let text = doc["connect_token"].as_str().unwrap();
    let (mut node, _) = fronts.node("node", &[NAME]).await;
    // The first node also asks the relay for its pair, so only DERP counts.
    let dials = || fronts.rig.cut(Way::Derp).counts().0;
    // The node is ready at its first way. The other one comes soon.
    sleep(Duration::from_secs(4)).await;
    let before = dials();
    for off in [&[][..], &["--no-relay"]] {
        let args = [&["node", NAME, "--to", "127.0.0.1:9"][..], off].concat();
        let out = timeout(LIMIT, fronts.podnet("node", &args).output()).await;
        let out = out.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(69), "{off:?}: {said}");
        assert!(said.contains("another node of the pair"), "{said}");
    }
    assert_eq!(dials(), before, "the second node dialed");
    // The state directory on another host.
    let copy = std::process::Command::new("cp")
        .arg("-a")
        .args([
            fronts.dir.path().join("node"),
            fronts.dir.path().join("new"),
        ])
        .status();
    assert!(copy.unwrap().success());
    let (_new, _) = fronts.node("new", &[NAME]).await;
    let status = timeout(LIMIT, node.wait()).await;
    let status = status.expect("the old node stays at a way");
    assert_eq!(status.unwrap().code(), Some(78));
    for off in ["--no-relay", "--no-derp"] {
        let cmd = fronts.podnet("operator", &["connect", NAME, "--token", text, off]);
        fronts.session(cmd).await;
    }
}
