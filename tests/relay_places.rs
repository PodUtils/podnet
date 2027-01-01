//! The places of a node (T-962): an operator that ends gives its place back at
//! once, whatever ends it, and a node with no place says so with its own exit
//! code. The operator is the binary; the node runs in the test, which reads
//! the sessions that it keeps.

mod test_host;

use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pod_relay::reverse::{Handler, Layered, LocalHandler};
use podnet::identity::{self, AllowList};
use podnet::relay_reverse::{layered_with, load, run_node_with, Places, Seal, Target};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};

const NAME: &str = "testnode";
/// The tokens that the fake relay takes: made-up values of a test.
const NODE_TOKEN: &str = "testonlynode0z9y8x7w";
const CONNECT_TOKEN: &str = "testonlyconnect0z9y8x7w";

#[path = "relay_reverse/fake.rs"]
#[allow(dead_code)]
mod fake;

const LIMIT: Duration = Duration::from_secs(20);

/// The tests run one after another: each one starts many programs, and beside
/// each other they would measure the machine.
async fn alone() -> tokio::sync::MutexGuard<'static, ()> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    ONE.lock().await
}

/// What the target of [`target`] sends for the word `down`.
const DOWN: usize = 300_000;

/// A target that answers the first word of a session: `echo` gives it back and
/// goes on, `down` gives [`DOWN`] bytes and closes, `flood` sends until nobody
/// reads, and `stall` gives one byte and never reads again.
async fn target() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut io, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut word = [0u8; 5];
                if io.read_exact(&mut word).await.is_err() {
                    return;
                }
                match &word {
                    b"echo " => {
                        let (mut r, mut w) = io.split();
                        let _ = w.write_all(&word).await;
                        let _ = tokio::io::copy(&mut r, &mut w).await;
                    }
                    b"stall" => {
                        let _ = io.write_all(b"s").await;
                        std::future::pending::<()>().await;
                    }
                    b"down " => {
                        let _ = io.write_all(&[7u8; DOWN]).await;
                    }
                    _ => while io.write_all(&[7u8; 4096]).await.is_ok() {},
                }
            });
        }
    });
    addr
}

/// A relay, a node of one kind in this process, and a home for the operator.
struct Rig {
    url: String,
    state: Arc<Mutex<fake::State>>,
    home: tempfile::TempDir,
    _node_home: tempfile::TempDir,
    seal: Vec<String>,
    kept: Box<dyn Fn() -> usize + Send + Sync>,
}

impl Rig {
    async fn new(sealed: bool) -> Rig {
        Rig::with(sealed, Places::default()).await
    }

    async fn with(sealed: bool, places: Places) -> Rig {
        let (url, state) = fake::fake_relay(None).await;
        state.lock().unwrap().max_sessions = Some(64);
        let home = test_host::private_dir().unwrap();
        let node_home = test_host::private_dir().unwrap();
        let to = LocalHandler {
            target: Target::parse(&target().await).unwrap(),
            timeout: Duration::from_secs(5),
            dialer: Arc::new(pod_proxy::Dialer::new(
                pod_proxy::Settings::new("podnet-test", pod_proxy::ProxyChoice::Direct),
                podnet::resolve::plain(),
            )),
        };
        let (kept, seal) = if sealed {
            let node_key = identity::create(node_home.path()).unwrap();
            let op_key = identity::create(home.path()).unwrap();
            let list = AllowList::parse(&op_key.fingerprint()).unwrap();
            let seal = Seal::new(node_key.key(), move |k| list.admits(k));
            let kept = node(
                &url,
                node_home.path(),
                layered_with(podnet::relay_reverse::sealed(to, &seal), places),
            );
            let seal = vec!["--seal".into(), "--peer".into(), node_key.fingerprint()];
            (kept, seal)
        } else {
            let node = node(&url, node_home.path(), layered_with(to, places));
            (node, Vec::new())
        };
        until("the node socket", || state.lock().unwrap().node.is_some()).await;
        Rig {
            url,
            state,
            home,
            _node_home: node_home,
            seal,
            kept,
        }
    }

    fn connect(&self, more: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(["relay", "--relay", &self.url, "connect", NAME, "--resume"])
            .args(&self.seal)
            .args(more)
            .env("PODNET_STATE_DIR", self.home.path())
            .env("PODNET_RUN_DIR", self.home.path())
            .env("PODNET_RELAY_CONNECT_TOKEN", CONNECT_TOKEN)
            .env_remove("RUST_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    /// A session that sent `word` and got the first `n` bytes of the answer.
    async fn session(&self, word: &[u8], n: usize) -> Child {
        let mut child = self.connect(&[]).spawn().unwrap();
        child.stdin.as_mut().unwrap().write_all(word).await.unwrap();
        let mut got = vec![0u8; n];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
        let read = tokio::time::timeout(LIMIT, read).await;
        assert!(matches!(read, Ok(Ok(_))), "{read:?}");
        child
    }
}

/// Write the pair to `dir`, with one hour left. It states the layer.
fn write_pair(url: &str, dir: &std::path::Path) {
    podnet::state::make_dirs(dir).unwrap();
    let ends = (std::time::SystemTime::now() + Duration::from_secs(3600))
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let doc = serde_json::json!({
        "relay": url, "name": NAME, "node_token": NODE_TOKEN,
        "connect_token": CONNECT_TOKEN, "stop_token": "", "expires": ends, "layered": true,
    });
    test_host::write_private(dir.join(format!("pair-{NAME}.json")), doc.to_string()).unwrap();
}

/// Run a node with `handler`; gives the count of the sessions that it keeps.
fn node<H: Handler>(
    url: &str,
    dir: &std::path::Path,
    handler: Layered<H>,
) -> Box<dyn Fn() -> usize + Send + Sync> {
    write_pair(url, dir);
    let pair = load(dir, Some(NAME)).unwrap();
    let handler = Arc::new(handler);
    let counted = handler.clone();
    tokio::spawn(async move { run_node_with(None, pair, handler, "the target").await });
    Box::new(move || counted.kept())
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + LIMIT * 3;
    while !done() {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Each end of an operator frees its place at the node, with and without
/// `--seal`. A signal stays the exit status of the command, and it ends the
/// command soon.
#[tokio::test(flavor = "multi_thread")]
async fn each_end_of_an_operator_frees_its_place() {
    let _one = alone().await;
    use std::os::unix::process::ExitStatusExt as _;
    test_host::need_loopback!();
    #[derive(Debug, Clone, Copy)]
    enum End {
        Signal(libc::c_int),
        /// The input ends, and the target ends after it.
        Input,
        /// Nobody reads the output of a target that sends on.
        Output,
        /// The target ends after its last byte.
        Target,
        /// The leg is lost, and then the signal comes.
        LostLeg,
        /// The target reads no more, bytes of the input wait at each step, and
        /// then the signal comes: the last words cannot go after them.
        Stall,
        /// The way to the relay is full, and the output closes together with
        /// the signal, as `ssh` does it in the middle of an upload.
        FullWay,
    }
    const AT_ONCE: usize = 8;
    let mut failed = Vec::new();
    for sealed in [false, true] {
        let rig = Rig::new(sealed).await;
        for end in [
            End::Signal(libc::SIGHUP),
            End::Signal(libc::SIGTERM),
            End::Signal(libc::SIGINT),
            End::Input,
            End::Output,
            End::Target,
            End::LostLeg,
            End::Stall,
            End::FullWay,
        ] {
            let (word, n): (&[u8], usize) = match end {
                End::Output | End::FullWay => (b"flood", 1),
                End::Target => (b"down ", DOWN),
                End::Stall => (b"stall", 1),
                _ => (b"echo ", 5),
            };
            let children = (0..AT_ONCE).map(|_| rig.session(word, n));
            let mut children = futures::future::join_all(children).await;
            if let End::LostLeg = end {
                for (_, operator) in rig.state.lock().unwrap().operators.drain() {
                    let _ = operator.send(tokio_tungstenite::tungstenite::Message::Close(None));
                }
            }
            // `Child::wait` closes the input of the command first.
            let mut inputs = Vec::new();
            if let End::Stall | End::FullWay = end {
                for child in &mut children {
                    let mut stdin = child.stdin.take().unwrap();
                    tokio::spawn(async move { stdin.write_all(&vec![7u8; 16 << 20]).await });
                }
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
            if let End::FullWay = end {
                let mut state = rig.state.lock().unwrap();
                state.stuck = state.operators.keys().cloned().collect();
                for child in &mut children {
                    child.stdout = None;
                }
            }
            let start = Instant::now();
            for child in &mut children {
                inputs.push(child.stdin.take());
                let signal = match end {
                    End::Signal(signal) => signal,
                    End::LostLeg | End::Stall | End::FullWay => libc::SIGHUP,
                    // The end of the target ends the output alone; the client
                    // then ends the input, as `ssh` does it.
                    End::Input | End::Target => {
                        inputs.clear();
                        continue;
                    }
                    End::Output => {
                        child.stdout = None;
                        continue;
                    }
                };
                // SAFETY: a signal to a child of this test.
                unsafe { libc::kill(child.id().unwrap() as i32, signal) };
            }
            for child in &mut children {
                let status = tokio::time::timeout(LIMIT, child.wait()).await;
                let status = status.expect("the command ends").unwrap();
                let good = match end {
                    End::Signal(signal) => status.signal() == Some(signal),
                    End::LostLeg | End::Stall => status.signal() == Some(libc::SIGHUP),
                    End::Input | End::Target => status.code() == Some(0),
                    // The output or the signal can be the first.
                    End::Output | End::FullWay => true,
                };
                if !good {
                    failed.push(format!("sealed {sealed}, {end:?}: {status}"));
                }
            }
            let took = start.elapsed();
            let free = Instant::now() + Duration::from_secs(3);
            while (rig.kept)() > 0 && Instant::now() < free {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let kept = (rig.kept)();
            println!("sealed {sealed}, {end:?}: {kept} places taken, {took:?}");
            if kept > 0 || took > Duration::from_secs(4) {
                failed.push(format!(
                    "sealed {sealed}, {end:?}: {kept} of {AT_ONCE} places stay taken, {took:?}"
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A stop in the middle of moves to new legs and of losses of a leg, with bytes
/// both ways: the session ends at the node too, on whichever leg.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_while_a_leg_moves_or_is_lost_frees_the_place() {
    let _one = alone().await;
    use podnet::relay_reverse::{connect_resumable, Hangup, Resume};
    test_host::need_loopback!();
    let rig = Rig::new(false).await;
    rig.state.lock().unwrap().cap = Some(1 << 20);
    let relay = podnet::ws_relay::Relay::new(&rig.url, None).unwrap();
    let resume = Resume {
        move_bytes: Some(160 << 10),
        cap: Some(1 << 20),
        ..Resume::default()
    };
    for round in 0..24u64 {
        // A session moves some 20 times in a second here, and an old leg stays at
        // the node for some 2 s (`HALF_CLOSE_IDLE` of `pod-relay`): the old legs
        // of quick rounds would take the 64 of the node. A leg that a stop meets
        // in its move has 35 s.
        let legs = || rig.state.lock().unwrap().at_node.len();
        let start = Instant::now();
        while legs() > 24 {
            assert!(
                start.elapsed() < 3 * LIMIT,
                "round {round}: {} legs",
                legs()
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let hangup = Hangup::default();
        // The sessions that ended before the stop, for the line of a failure.
        let ends = Arc::new(std::sync::Mutex::new(Vec::new()));
        for _ in 0..4 {
            let word = std::io::Cursor::new(b"echo ".to_vec());
            let input = word.chain(tokio::io::repeat(7));
            let (live, input) = hangup.session(input);
            let (relay, ends) = (relay.clone(), ends.clone());
            tokio::spawn(async move {
                let output = tokio::io::sink();
                let ended =
                    connect_resumable(&relay, NAME, CONNECT_TOKEN, input, output, resume).await;
                drop(live);
                ends.lock().unwrap().push(format!("{ended:?}"));
            });
        }
        let start = Instant::now();
        while (rig.kept)() != 4 {
            let (kept, ends) = ((rig.kept)(), ends.lock().unwrap());
            assert!(
                start.elapsed() < 3 * LIMIT,
                "round {round}: {kept} sessions; ended: {ends:#?}"
            );
            drop(ends);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(40 + 11 * round)).await;
        if round % 3 == 2 {
            for (_, operator) in rig.state.lock().unwrap().operators.drain() {
                let _ = operator.send(tokio_tungstenite::tungstenite::Message::Close(None));
            }
        }
        let start = Instant::now();
        hangup.close().await;
        let took = start.elapsed();
        // The node keeps a lost session for 600 s: a place that is free in this
        // time was given back.
        let free = Instant::now() + LIMIT * 3;
        while (rig.kept)() > 0 && Instant::now() < free {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!((rig.kept)(), 0, "round {round}, the stop took {took:?}");
        // The answer of the node can be lost with the leg: then the stop takes
        // its whole time.
        let lost = round % 3 == 2;
        assert!(
            lost || took < Duration::from_secs(4),
            "round {round}: {took:?}"
        );
    }
    let sockets = rig.state.lock().unwrap().operator_sockets;
    assert!(sockets > 24 * 4 * 2, "the sessions moved: {sockets} legs");
}

/// A node with no place for a session exits 75 at the operator: also when the
/// limit is the one of the node socket, and in the plain mode.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_with_no_place_is_a_later_try() {
    let _one = alone().await;
    test_host::need_loopback!();
    let rig = Rig::new(false).await;
    // The node reads the limit at its next socket.
    rig.state.lock().unwrap().max_sessions = Some(2);
    let sockets = rig.state.lock().unwrap().node_sockets;
    let node = rig.state.lock().unwrap().node.take().unwrap();
    let close = tokio_tungstenite::tungstenite::Message::Close(None);
    node.send(close).unwrap();
    until("the next node socket", || {
        rig.state.lock().unwrap().node_sockets > sockets
    })
    .await;
    let _first = rig.session(b"echo ", 5).await;
    let second = rig.session(b"echo ", 5).await;
    for more in [&["--wait", "0"][..], &[]] {
        let out = rig.connect(more).stderr(Stdio::piped()).output().await;
        let out = out.unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(75), "{more:?}: {said}");
        assert!(said.contains("2 sessions"), "{more:?}: {said}");
    }
    drop(second);
}

/// A node has 64 places. Operators that go with no word (SIGKILL) keep them, and
/// each more session takes the one of the operator that waited longest. While each
/// place has a live operator, one more session exits 75 with the reason of the node,
/// with and without `--seal`.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_has_64_places_and_a_lost_operator_gives_its_place() {
    let _one = alone().await;
    test_host::need_loopback!();
    for sealed in [false, true] {
        let rig = Rig::new(sealed).await;
        for _ in 0..8 {
            let children = (0..8).map(|_| rig.session(b"echo ", 5));
            for mut child in futures::future::join_all(children).await {
                child.kill().await.unwrap();
            }
        }
        assert_eq!((rig.kept)(), 64, "sealed {sealed}");
        // A lost session gives its place after 15 s.
        tokio::time::sleep(Duration::from_secs(16)).await;
        let mut live = Vec::new();
        for _ in 0..8 {
            let children = (0..8).map(|_| rig.session(b"echo ", 5));
            live.extend(futures::future::join_all(children).await);
            assert_eq!((rig.kept)(), 64, "sealed {sealed}");
        }
        let out = rig.connect(&[]).stderr(Stdio::piped()).output().await;
        let out = out.unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(75), "sealed {sealed}: {said}");
        // With 64 legs, the socket of the node refuses before the layer does.
        assert!(said.contains("64 sessions"), "sealed {sealed}: {said}");
        assert!(out.stdout.is_empty());
    }
}

/// Many operators that start at the same moment (T-1020): each gets its answer,
/// or exit 75 with the reason of the node, and no start keeps a place. After
/// the burst, the node has all its places again.
#[tokio::test(flavor = "multi_thread")]
async fn a_burst_is_answered_or_refused_and_leaves_no_place_taken() {
    let _one = alone().await;
    test_host::need_loopback!();
    const BURST: usize = 64;
    for (sealed, sessions) in [(false, BURST), (false, 8), (true, 8)] {
        let places = Places {
            sessions,
            ..Places::default()
        };
        let rig = Rig::with(sealed, places).await;
        for round in 0..2 {
            let row = format!("sealed {sealed}, {sessions} places, round {round}");
            let starts = (0..BURST).map(|_| async {
                let mut child = rig.connect(&[]).stderr(Stdio::piped()).spawn().unwrap();
                let mut stdin = child.stdin.take().unwrap();
                let _ = stdin.write_all(b"echo ").await;
                let mut got = [0u8; 5];
                let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
                let read = tokio::time::timeout(LIMIT * 2, read).await;
                (child, stdin, read.expect("an answer or an end").is_ok())
            });
            let all = futures::future::join_all(starts).await;
            let (open, refused): (Vec<_>, Vec<_>) = all.into_iter().partition(|(.., ok)| *ok);
            // The node counts a session after the dial of its target, so some
            // starts of the same moment can pass the limit.
            assert!(open.len() >= sessions, "{row}: {} answered", open.len());
            for (child, stdin, _) in refused {
                let out = tokio::time::timeout(LIMIT, child.wait_with_output()).await;
                let out = out.expect("the command ends").unwrap();
                drop(stdin);
                let said = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(75), "{row}: {said}");
                assert!(said.contains("this node keeps "), "{row}: {said}");
            }
            // As `ssh` ends its `ProxyCommand`, and at the end of the input.
            let ends = open
                .into_iter()
                .enumerate()
                .map(|(n, (mut child, stdin, _))| async move {
                    let stdin = (n % 2 == 0).then_some(stdin);
                    if stdin.is_some() {
                        // SAFETY: a signal to a child of this test.
                        unsafe { libc::kill(child.id().unwrap() as i32, libc::SIGHUP) };
                    }
                    let ended = tokio::time::timeout(LIMIT, child.wait()).await;
                    ended.expect("the command ends").unwrap();
                    drop(stdin);
                });
            futures::future::join_all(ends).await;
            until(&row, || (rig.kept)() == 0).await;
        }
    }
}

/// `relay node --sessions` sets the places and `--keep` the time that a lost
/// session holds one (GitHub #1079): operators that end by a signal hold none,
/// SIGKILL costs some seconds, and a node with no place says so.
#[tokio::test(flavor = "multi_thread")]
async fn the_places_of_a_node_and_their_time_are_options() {
    let _one = alone().await;
    test_host::need_loopback!();
    const KEEP: u64 = 120;
    let (url, state) = fake::fake_relay(None).await;
    let node_home = test_host::private_dir().unwrap();
    write_pair(&url, &node_home.path().join("relay"));
    let rig = Rig {
        url,
        state,
        home: test_host::private_dir().unwrap(),
        _node_home: node_home,
        seal: Vec::new(),
        kept: Box::new(|| 0),
    };
    let to = target().await;
    let _node = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["relay", "node", NAME, "--to", &to, "--sessions", "2"])
        .args(["--keep", &KEEP.to_string()])
        .env("PODNET_STATE_DIR", rig._node_home.path())
        .env("PODNET_RUN_DIR", rig._node_home.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let state = rig.state.clone();
    until("the node socket", || state.lock().unwrap().node.is_some()).await;
    // Nine times the places of the node, for each signal.
    for signal in [libc::SIGHUP, libc::SIGTERM] {
        for _ in 0..18 {
            let mut child = rig.session(b"echo ", 5).await;
            // SAFETY: a signal to a child of this test.
            unsafe { libc::kill(child.id().unwrap() as i32, signal) };
            // `Child::wait` closes the input of the command first.
            let stdin = child.stdin.take();
            tokio::time::timeout(LIMIT, child.wait())
                .await
                .expect("the command ends")
                .unwrap();
            drop(stdin);
        }
    }
    for _ in 0..2 {
        rig.session(b"echo ", 5).await.kill().await.unwrap();
    }
    let lost = Instant::now();
    // The two places go to the next sessions after 15 s, and not after `--keep`.
    let most = Duration::from_secs(40);
    let mut live = Vec::new();
    loop {
        let mut child = rig.connect(&[]).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(b"echo ").await;
        let mut got = [0u8; 5];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got).await;
        if read.is_ok() {
            live.push((child, stdin));
            if live.len() == 2 {
                break;
            }
            continue;
        }
        assert!(lost.elapsed() < most, "the places stay taken");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let out = rig.connect(&[]).stderr(Stdio::piped()).output().await;
    let out = out.unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(75), "{said}");
    assert!(said.contains("this node keeps "), "{said}");
}

/// The two options need the resumable layer: a plain session ends with its leg.
#[test]
fn the_places_of_a_plain_node_are_a_usage_error() {
    let home = test_host::private_dir().unwrap();
    write_pair("http://127.0.0.1:9", &home.path().join("relay"));
    let file = home.path().join(format!("relay/pair-{NAME}.json"));
    let plain = std::fs::read_to_string(&file).unwrap();
    let plain = plain.replace("\"layered\":true", "\"layered\":false");
    std::fs::remove_file(&file).unwrap();
    test_host::write_private(&file, plain).unwrap();
    for (more, words) in [
        (&["--keep", "5"][..], "--resume"),
        (&["--sessions", "5"], "--resume"),
        (&["--sessions", "5", "--plain"], "--plain"),
        (&["--sessions", "0", "--resume"], "--sessions"),
        (&["--keep", "0", "--resume"], "--keep"),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["relay", "node", NAME, "--to", "127.0.0.1:9"])
            .args(more)
            .env("PODNET_STATE_DIR", home.path())
            .env("PODNET_RUN_DIR", home.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(64), "{more:?}: {said}");
        assert!(said.contains(words), "{more:?}: {said}");
    }
}

/// A target that sends [`DOWN`] bytes with no question, and closes.
async fn speaks_first() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut io, _)) = listener.accept().await {
            let _ = io.write_all(&[7u8; DOWN]).await;
        }
    });
    addr
}

/// The plain mode says how the relay ended the session, also when the flag of
/// the operator asked for the layer: an output that is cut is no exit 0.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_session_with_a_plain_node_is_an_error() {
    let _one = alone().await;
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let home = test_host::private_dir().unwrap();
    let to = Target::parse(&speaks_first().await).unwrap();
    let ends = u64::MAX / 4;
    let doc = serde_json::json!({
        "relay": url, "name": NAME, "node_token": NODE_TOKEN,
        "connect_token": CONNECT_TOKEN, "stop_token": "", "expires": ends,
    });
    let file = home.path().join(format!("pair-{NAME}.json"));
    test_host::write_private(file, doc.to_string()).unwrap();
    let pair = load(home.path(), Some(NAME)).unwrap();
    tokio::spawn(async move { podnet::relay_reverse::run_node(None, pair, &to).await });
    until("the node socket", || state.lock().unwrap().node.is_some()).await;
    // (the byte limit of the relay, the exit code)
    for (cap, code) in [(None, 0), (Some(100_000), 74)] {
        for mode in ["--resume", "--plain"] {
            state.lock().unwrap().cap = cap;
            let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
                .args(["relay", "--relay", &url, "connect", NAME, mode])
                .env("PODNET_STATE_DIR", home.path())
                .env("PODNET_RUN_DIR", home.path())
                .env("PODNET_RELAY_CONNECT_TOKEN", CONNECT_TOKEN)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            // The end of the input: the command waits for the target alone.
            drop(child.stdin.take());
            let out = tokio::time::timeout(LIMIT * 2, child.wait_with_output()).await;
            let out = out.expect("the command ends").unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            let row = format!("{mode}, cap {cap:?}, {} bytes: {said}", out.stdout.len());
            assert_eq!(out.status.code(), Some(code), "{row}");
            assert_eq!(out.stdout.len() == DOWN, code == 0, "{row}");
        }
    }
}

/// `--wait 0` ends soon at a node whose host is gone while the relay still
/// holds its socket.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_does_not_answer_is_a_later_try() {
    let _one = alone().await;
    test_host::need_loopback!();
    let rig = Rig::new(false).await;
    rig.state.lock().unwrap().mute = true;
    for mode in ["--resume", "--plain"] {
        let start = Instant::now();
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["relay", "--relay", &rig.url, "connect", NAME])
            .args([mode, "--wait", "0"])
            .env("PODNET_STATE_DIR", rig.home.path())
            .env("PODNET_RUN_DIR", rig.home.path())
            .env("PODNET_RELAY_CONNECT_TOKEN", CONNECT_TOKEN)
            .stdin(Stdio::null())
            .output();
        let out = tokio::time::timeout(LIMIT * 3, out).await.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(75), "{mode}: {said}");
        let took = start.elapsed();
        // 5 s, and the load of the other tests; with no `--wait` it is 20 s.
        assert!(took < Duration::from_secs(14), "{mode}: {took:?}: {said}");
    }
}
