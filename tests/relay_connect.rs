//! How `relay connect` reaches its node (T-964): it waits for a node that is
//! offline for a moment, and its exit codes separate a node that is offline,
//! a relay that is away and a token that is refused. The binary runs against
//! the fake relay of the tests of the reverse mode.

mod test_host;

use std::process::Stdio;
use std::time::{Duration, Instant};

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

struct Host {
    dir: tempfile::TempDir,
}

impl Host {
    /// A host with the pair of the relay `url`.
    fn new(url: &str, layered: bool) -> Host {
        let dir = test_host::private_dir().unwrap();
        for sub in ["state/relay", "run"] {
            podnet::state::make_dirs(&dir.path().join(sub)).unwrap();
        }
        let ends = (std::time::SystemTime::now() + Duration::from_secs(3600))
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let doc = serde_json::json!({
            "relay": url, "name": NAME, "node_token": NODE_TOKEN,
            "connect_token": CONNECT_TOKEN, "stop_token": "", "expires": ends,
            "layered": layered,
        });
        let file = dir.path().join(format!("state/relay/pair-{NAME}.json"));
        test_host::write_private(file, doc.to_string()).unwrap();
        Host { dir }
    }

    fn podnet(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(args)
            .env("PODNET_STATE_DIR", self.dir.path().join("state"))
            .env("PODNET_RUN_DIR", self.dir.path().join("run"))
            .env("NO_PROXY", "*")
            .env_remove("PODNET_RELAY_CONNECT_TOKEN")
            .env_remove("RUST_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    fn node(&self, to: &str) -> Child {
        let args = ["relay", "node", NAME, "--to", to];
        self.podnet(&args).spawn().unwrap()
    }
}

async fn echo() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = socket.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    addr
}

/// A node that starts after the operator said that it waits gets the session, with the
/// bytes of the input that came before, in the layer and in the plain mode.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_comes_back_soon_gets_the_session() {
    test_host::need_loopback!();
    let to = echo().await;
    // `podrelay` says `node unavailable`, the default relay `node offline`.
    const PODRELAY: Option<&str> = Some("node unavailable");
    // (the pair has the layer, the relay says it after the upgrade, its words)
    for (layered, late, words) in [
        (true, false, None),
        (false, false, None),
        (true, true, None),
        (true, false, PODRELAY),
        (true, true, PODRELAY),
        (false, false, PODRELAY),
    ] {
        let (url, state) = fake::fake_relay(None).await;
        state.lock().unwrap().late_offline = late;
        state.lock().unwrap().offline_words = words;
        let host = Host::new(&url, layered);
        let mut child = host
            // A busy host can need more than the 5 s of the default to start the node.
            .podnet(&["relay", "connect", NAME, "--wait", "30"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"early bytes").await.unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let mut said = Vec::new();
        let waits = async {
            while !String::from_utf8_lossy(&said).contains("is offline") {
                assert_ne!(stderr.read_buf(&mut said).await.unwrap(), 0, "its end");
            }
        };
        let waits = tokio::time::timeout(LIMIT, waits).await;
        waits.expect("the line of a node that is offline");
        let _node = host.node(&to);
        let mut got = [0u8; 11];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
        let read = tokio::time::timeout(LIMIT, read).await;
        assert!(matches!(read, Ok(Ok(_))), "layered {layered}: {read:?}");
        assert_eq!(&got, b"early bytes", "layered {layered}");
        child.kill().await.unwrap();
        stderr.read_to_end(&mut said).await.unwrap();
        let said = String::from_utf8_lossy(&said);
        assert_eq!(said.matches("is offline").count(), 1, "{said}");
    }
}

/// Each cause has its exit code, and `--wait 0` gives it soon.
#[tokio::test(flavor = "multi_thread")]
async fn each_cause_has_its_exit_code_and_comes_soon() {
    test_host::need_loopback!();
    let (offline, _state) = fake::fake_relay(None).await;
    let (late, state) = fake::fake_relay(None).await;
    state.lock().unwrap().late_offline = true;
    let (pod, state) = fake::fake_relay(None).await;
    state.lock().unwrap().offline_words = Some("node unavailable");
    let (pod_late, state) = fake::fake_relay(None).await;
    state.lock().unwrap().offline_words = Some("node unavailable");
    state.lock().unwrap().late_offline = true;
    // It takes each connection and says nothing.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_url = format!("http://{}", silent.local_addr().unwrap());
    let free = {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", closed.local_addr().unwrap())
    };
    let zero = ["--wait", "0"];
    // (the relay, the arguments, the code, the words, the least seconds). The
    // exact times are a test of `reach` on a paused clock; here each row ends
    // long before the 20 s of a step with no --wait.
    const MOST: Duration = Duration::from_secs(12);
    let rows: [(&str, &[&str], i32, &str, u64); 9] = [
        (&late, &zero, 75, "is offline", 0),
        (&offline, &zero, 75, "is offline", 0),
        (&pod, &zero, 75, "is offline", 0),
        (&pod_late, &zero, 75, "is offline", 0),
        (&offline, &["--wait", "3"], 75, "is offline", 2),
        (&silent_url, &zero, 69, "timed out", 2),
        (&free, &zero, 69, "refused", 0),
        (&free, &[], 69, "refused", 0),
        (
            &offline,
            &["--wait", "0", "--token", "testonlywrong0z9y"],
            78,
            "refused the connect token",
            0,
        ),
    ];
    for layered in [true, false] {
        for (url, more, code, words, least) in rows {
            let host = Host::new(url, layered);
            let args = [&["relay", "--relay", url, "connect", NAME], more].concat();
            let start = Instant::now();
            let out = host.podnet(&args).stderr(Stdio::piped()).output();
            let out = tokio::time::timeout(LIMIT, out).await.unwrap().unwrap();
            let took = start.elapsed();
            let said = String::from_utf8_lossy(&out.stderr);
            let row = format!("{more:?}, layered {layered}, {took:?}: {said}");
            assert_eq!(out.status.code(), Some(code), "{row}");
            assert!(said.contains(words), "{row}");
            if code == 75 {
                assert!(said.contains("podnet: try again soon"), "{row}");
            }
            assert!(took >= Duration::from_secs(least) && took < MOST, "{row}");
        }
    }
}

/// An operator that a signal ends says the end of its session first, so its
/// place at the node is free at once: `ssh` ends its `ProxyCommand` so. A node
/// has 64 places. The exit status stays the one of the signal.
#[tokio::test(flavor = "multi_thread")]
async fn an_operator_that_a_signal_ends_leaves_no_session_at_the_node() {
    use std::os::unix::process::ExitStatusExt as _;
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new(&url, true);
    let _node = host.node(&echo().await);
    while state.lock().unwrap().node.is_none() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    for round in 0..10 {
        let signal = [libc::SIGHUP, libc::SIGTERM][round % 2];
        let sessions = (0..7).map(|_| async {
            let mut child = session(&host).await;
            // `Child::wait` closes the input of the command first.
            let _input = child.stdin.take();
            // SAFETY: a signal to the child of this test.
            unsafe { libc::kill(child.id().unwrap() as i32, signal) };
            let status = tokio::time::timeout(LIMIT, child.wait()).await;
            assert_eq!(status.unwrap().unwrap().signal(), Some(signal));
        });
        futures::future::join_all(sessions).await;
    }
    session(&host).await;
}

/// A session that echoed a word.
async fn session(host: &Host) -> Child {
    session_of(&mut host.podnet(&["relay", "connect", NAME])).await
}

/// [`session`] of `command`.
async fn session_of(command: &mut Command) -> Child {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"hello")
        .await
        .unwrap();
    let mut got = [0u8; 5];
    let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
    let read = tokio::time::timeout(LIMIT, read).await;
    assert!(matches!(read, Ok(Ok(_))), "{read:?}");
    child
}

/// A target that the node cannot reach is an error of the operator with the
/// reason of the node, in the layer and in the plain mode. `ssh` sends SIGHUP
/// when the output ends: the line and the exit code stay.
#[tokio::test(flavor = "multi_thread")]
async fn a_target_that_the_node_cannot_reach_exits_69_with_the_reason() {
    test_host::need_loopback!();
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().to_string()
    };
    for layered in [true, false] {
        let (url, state) = fake::fake_relay(None).await;
        let host = Host::new(&url, layered);
        let _node = host.node(&closed);
        while state.lock().unwrap().node.is_none() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        for as_ssh in [false, true] {
            let mut child = host
                .podnet(&["relay", "connect", NAME])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut got = Vec::new();
            let read = child.stdout.as_mut().unwrap().read_to_end(&mut got);
            tokio::time::timeout(LIMIT, read).await.unwrap().unwrap();
            assert!(got.is_empty());
            if as_ssh {
                // SAFETY: a signal to the child of this test.
                unsafe { libc::kill(child.id().unwrap() as i32, libc::SIGHUP) };
            }
            let out = tokio::time::timeout(LIMIT, child.wait_with_output()).await;
            let out = out.unwrap().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            let row = format!("layered {layered}, as ssh {as_ssh}, {}: {said}", out.status);
            assert_eq!(out.status.code(), Some(69), "{row}");
            assert!(said.contains(&closed), "{row}");
        }
    }
}

/// `ssh` left. The program that reads what `ssh` says gets its end at once, while the
/// operator still waits to say its last words: over a pipe and over a socket. Another
/// program that has the same socket, as each one of a service has the one of the
/// journal, still writes to it.
#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_ssh_gives_the_standard_error_back() {
    use std::io::{Read as _, Write as _};
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new(&url, true);
    let _node = host.node(&echo().await);
    while state.lock().unwrap().node.is_none() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    for (row, socket, shared) in [
        ("a pipe", false, false),
        ("a socket", true, false),
        ("a socket of a service", true, true),
    ] {
        let (mut reader, writer): (std::fs::File, OwnedFd) = match socket {
            true => {
                let (reader, writer) = UnixStream::pair().unwrap();
                (OwnedFd::from(reader).into(), writer.into())
            }
            false => {
                let (reader, writer) = std::io::pipe().unwrap();
                (OwnedFd::from(reader).into(), writer.into())
            }
        };
        let other = shared.then(|| std::fs::File::from(writer.try_clone().unwrap()));
        let mut command = host.podnet(&["relay", "connect", NAME]);
        let mut child = session_of(command.stderr(writer)).await;
        drop(command);
        {
            // The way of the operator is full: its last words take seconds.
            let mut state = state.lock().unwrap();
            state.stuck = state.operators.keys().cloned().collect();
        }
        drop((child.stdin.take(), child.stdout.take()));
        // SAFETY: a signal to the child of this test.
        unsafe { libc::kill(child.id().unwrap() as i32, libc::SIGHUP) };
        if let Some(mut other) = other {
            tokio::time::timeout(LIMIT, child.wait())
                .await
                .unwrap()
                .unwrap();
            other.write_all(b"still here").expect(row);
        }
        let read = tokio::task::spawn_blocking(move || {
            let mut said = String::new();
            reader.read_to_string(&mut said).map(|_| said)
        });
        let said = tokio::time::timeout(LIMIT, read).await;
        let said = said.expect(row).unwrap().expect(row);
        assert_eq!(said.ends_with("still here"), shared, "{row}: {said}");
        if !shared {
            let lives = child.try_wait().unwrap().is_none();
            assert!(lives, "{row}: the end came with the end of the process");
            child.kill().await.unwrap();
        }
    }
}
