//! The life of a pair of the relay: `relay node` renews its pair, writes the
//! new end into the pair file, and ends when the relay says so, not at an end
//! that is in a file. The binary runs against the fake relay of the tests of
//! the reverse mode.

mod test_host;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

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
const HOUR: Duration = Duration::from_secs(3600);

fn ms_from_now(ahead: Duration) -> u64 {
    (std::time::SystemTime::now() + ahead)
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

struct Host {
    dir: tempfile::TempDir,
    target: String,
}

impl Host {
    async fn new() -> Host {
        let dir = test_host::private_dir().unwrap();
        for sub in ["state/relay", "run"] {
            podnet::state::make_dirs(&dir.path().join(sub)).unwrap();
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = socket.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        Host { dir, target }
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
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    fn pair_file(&self) -> PathBuf {
        self.path(&format!("state/relay/pair-{NAME}.json"))
    }

    /// Write the pair with the end `ends`, and the part of its operator with
    /// the same end.
    fn pair(&self, url: &str, ends: u64) {
        let mut doc = serde_json::json!({
            "relay": url, "name": NAME, "connect_token": CONNECT_TOKEN,
            "expires": ends, "layered": true,
        });
        test_host::write_private(self.path("part"), doc.to_string()).unwrap();
        doc["node_token"] = NODE_TOKEN.into();
        doc["stop_token"] = "".into();
        test_host::write_private(self.pair_file(), doc.to_string()).unwrap();
    }

    fn end_in_file(&self) -> u64 {
        let text = std::fs::read_to_string(self.pair_file()).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        doc["expires"].as_u64().unwrap()
    }

    fn node(&self, log: &str) -> Child {
        let log = std::fs::File::create(self.path(log)).unwrap();
        self.podnet(&["relay", "node", NAME, "--to", &self.target])
            .stderr(log)
            .spawn()
            .unwrap()
    }

    fn log(&self, log: &str) -> String {
        std::fs::read_to_string(self.path(log)).unwrap()
    }

    /// A session of `relay connect` with the part of the operator: an echo.
    async fn echo(&self) {
        let part = self.path("part").display().to_string();
        let mut child = self
            .podnet(&["relay", "connect", "--pair-file", &part])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"hello").await.unwrap();
        let mut got = [0u8; 5];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
        let read = tokio::time::timeout(LIMIT, read).await;
        assert!(matches!(read, Ok(Ok(_))), "{read:?}");
        assert_eq!(&got, b"hello");
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..800 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{what}");
}

fn sockets(state: &Mutex<fake::State>) -> usize {
    state.lock().unwrap().node_sockets
}

/// The node renews the pair and writes the new end into the file. It goes on
/// past the old end, and so does an operator whose part has the old end.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_renews_its_pair_and_goes_on_past_the_old_end() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new().await;
    let old = ms_from_now(Duration::from_secs(4));
    host.pair(&url, old);
    {
        let mut state = state.lock().unwrap();
        state.ends.insert(NAME.into(), old);
        state.life = Some(HOUR.as_millis() as u64);
    }
    let mut node = host.node("log");
    until("the new end in the file", || {
        host.end_in_file() > old + 1000
    })
    .await;
    until("the old end", || ms_from_now(Duration::ZERO) > old + 1000).await;
    assert!(node.try_wait().unwrap().is_none(), "{}", host.log("log"));
    assert_eq!(sockets(&state), 1, "one socket, with no new start");
    host.echo().await;
    let log = host.log("log");
    assert!(!log.contains("expires in"), "no warning: {log}");
    assert!(!log.contains(NODE_TOKEN), "{log}");
}

/// An end in the file that passed does not end a node that the relay takes.
/// A relay that renews no pair is named once, and the warning comes. The
/// Close of the relay ends the node with 78.
#[tokio::test(flavor = "multi_thread")]
async fn the_relay_ends_a_node_and_not_the_end_in_its_file() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new().await;
    // Another program renewed the pair, and this file does not have it.
    let old = ms_from_now(Duration::from_secs(6));
    host.pair(&url, old);
    let mut node = host.node("log");
    until("a renewal that the relay refuses", || {
        state.lock().unwrap().renewals > 0
    })
    .await;
    until("the old end", || ms_from_now(Duration::ZERO) > old + 2000).await;
    assert!(node.try_wait().unwrap().is_none(), "{}", host.log("log"));
    host.echo().await;
    let log = host.log("log");
    assert_eq!(log.matches("renews no pair").count(), 1, "{log}");
    assert!(log.contains(&url), "the line names the relay: {log}");
    assert_eq!(log.matches("expires in").count(), 1, "one warning: {log}");
    state.lock().unwrap().ends.insert(NAME.into(), 1);
    let status = tokio::time::timeout(LIMIT, node.wait()).await;
    let status = status.expect("the node ends").unwrap();
    assert_eq!(status.code(), Some(78), "{}", host.log("log"));
}

/// A node that starts after the end in its file, while the relay still takes
/// the pair: it renews the pair too. When the relay refuses it, the pair
/// expired.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_starts_after_the_end_in_its_file_renews_the_pair() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new().await;
    let old = ms_from_now(Duration::ZERO) - 60_000;
    host.pair(&url, old);
    state.lock().unwrap().life = Some(HOUR.as_millis() as u64);
    let mut node = host.node("log");
    until("the node", || sockets(&state) == 1).await;
    host.echo().await;
    // `pod-relay` spreads such a renewal over 30 s.
    for _ in 0..2 {
        if host.end_in_file() == old {
            tokio::time::sleep(LIMIT).await;
        }
    }
    assert!(host.end_in_file() > old, "{}", host.log("log"));
    node.kill().await.unwrap();
    // The relay ended the pair in the meantime.
    host.pair(&url, old);
    state.lock().unwrap().ends.insert(NAME.into(), old);
    let mut node = host.node("late");
    let status = tokio::time::timeout(LIMIT, node.wait()).await;
    let status = status.expect("the node ends").unwrap();
    let log = host.log("late");
    assert_eq!(status.code(), Some(78), "{log}");
    assert!(log.contains("expired"), "{log}");
}

/// The node asks the relay to replace its older socket only while it holds
/// the lock of the pair file: a second node of the pair does not ask.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_holder_of_the_lock_replaces_the_older_socket() {
    test_host::need_loopback!();
    let (url, state) = fake::fake_relay(None).await;
    let host = Host::new().await;
    host.pair(&url, ms_from_now(HOUR));
    let mut first = host.node("first");
    until("the first node", || sockets(&state) == 1).await;
    let _second = host.node("second");
    until("the second node", || sockets(&state) == 2).await;
    first.kill().await.unwrap();
    let _third = host.node("third");
    until("the third node", || sockets(&state) == 3).await;
    let queries = state.lock().unwrap().queries.clone();
    let asked: Vec<bool> = queries.iter().map(|q| q.contains("replace=1")).collect();
    assert_eq!(asked, [true, false, true], "{queries:?}");
}
