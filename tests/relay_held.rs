//! A relay that still holds the socket of a node (T-1043). A node whose link
//! ended with no Close takes the place of its own lost socket at once. A node
//! whose name another node took does not take it back. The binary runs against
//! the fake relay of the tests of the reverse mode.

mod test_host;

use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use podnet::identity;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};
use tokio::sync::watch;

const NAME: &str = "testnode";
/// The tokens that the fake relay takes: made-up values of a test.
const NODE_TOKEN: &str = "testonlynode0z9y8x7w";
const CONNECT_TOKEN: &str = "testonlyconnect0z9y8x7w";

#[path = "relay_reverse/fake.rs"]
#[allow(dead_code)]
mod fake;

const LIMIT: Duration = Duration::from_secs(20);

/// A hop between a node and its relay. A cut ends each link of the node with no
/// Close, and the relay sees nothing: its side stays open and silent.
struct Hop {
    url: String,
    cuts: watch::Sender<usize>,
}

impl Hop {
    async fn new(relay: &str) -> Hop {
        let relay = relay.trim_start_matches("http://").to_string();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let cuts = watch::Sender::new(0);
        let seen = cuts.clone();
        tokio::spawn(async move {
            while let Ok((mut node, _)) = listener.accept().await {
                let (relay, mut cut) = (relay.clone(), seen.subscribe());
                tokio::spawn(async move {
                    let mut far = tokio::net::TcpStream::connect(relay).await.unwrap();
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut node, &mut far) => {}
                        _ = cut.changed() => {
                            drop(node);
                            tokio::time::sleep(LIMIT * 6).await;
                        }
                    }
                });
            }
        });
        Hop { url, cuts }
    }

    fn cut(&self) {
        self.cuts.send_modify(|n| *n += 1);
    }
}

/// A host with the pair of `url`: a node, and an operator at `relay`.
struct Host {
    dir: tempfile::TempDir,
}

impl Host {
    fn new(url: &str) -> Host {
        let dir = test_host::private_dir().unwrap();
        for sub in ["state/relay", "run"] {
            podnet::state::make_dirs(&dir.path().join(sub)).unwrap();
        }
        let ends = std::time::SystemTime::now() + Duration::from_secs(3600);
        let ends = ends.duration_since(std::time::UNIX_EPOCH).unwrap();
        let doc = serde_json::json!({
            "relay": url, "name": NAME, "node_token": NODE_TOKEN, "connect_token": CONNECT_TOKEN,
            "stop_token": "", "expires": ends.as_millis() as u64,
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
            .env("PODNET_RELAY_CONNECT_TOKEN", CONNECT_TOKEN)
            .env_remove("PODNET_RELAY")
            .env_remove("RUST_LOG")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    fn node(&self, to: &str, more: &[&str]) -> Child {
        let log = std::fs::File::create(self.dir.path().join("log")).unwrap();
        let args = [&["relay", "node", NAME, "--to", to], more].concat();
        self.podnet(&args).stderr(log).spawn().unwrap()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("log")).unwrap()
    }

    /// Whether a session of `relay connect` at `relay` echoes a word.
    async fn echoes(&self, relay: &str, more: &[&str]) -> bool {
        let args = [&["relay", "--relay", relay, "connect", NAME], more].concat();
        let mut child = self
            .podnet(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(b"hello").await;
        let mut got = [0u8; 5];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
        matches!(tokio::time::timeout(LIMIT, read).await, Ok(Ok(_))) && &got == b"hello"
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

async fn sockets(state: &Mutex<fake::State>, count: usize, log: impl Fn() -> String) {
    let end = Instant::now() + LIMIT;
    while state.lock().unwrap().node_sockets < count {
        assert!(Instant::now() < end, "{count} node sockets: {}", log());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// In each mode of a node: the relay still holds the lost socket, and the next
/// one has the name at once, with no 409.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_takes_the_place_of_its_lost_socket_at_once() {
    test_host::need_loopback!();
    let to = echo().await;
    let modes = ["", "--resume", "--seal"].map(|mode| {
        let to = to.clone();
        async move {
            let (relay, state) = fake::fake_relay(None).await;
            state.lock().unwrap().holds = true;
            let hop = Hop::new(&relay).await;
            let host = Host::new(&hop.url);
            let key = identity::create(&host.dir.path().join("state")).unwrap();
            let allow = host.dir.path().join("allow");
            std::fs::write(&allow, format!("{}\n", key.fingerprint())).unwrap();
            let allow = allow.display().to_string();
            let (node, operator) = match mode {
                "--seal" => {
                    let sealed = vec!["--resume", mode, "--allow", &allow];
                    (sealed.clone(), sealed)
                }
                // A pair that states nothing has a plain node.
                "" => (vec![], vec![]),
                _ => (vec![mode], vec![mode]),
            };
            let _node = host.node(&to, &node);
            sockets(&state, 1, || host.log()).await;
            assert!(
                host.echoes(&relay, &operator).await,
                "{mode}: {}",
                host.log()
            );
            let start = Instant::now();
            hop.cut();
            sockets(&state, 2, || host.log()).await;
            let took = start.elapsed();
            assert!(
                host.echoes(&relay, &operator).await,
                "{mode}: {}",
                host.log()
            );
            let state = state.lock().unwrap();
            assert!(took < Duration::from_secs(5), "{mode}: {took:?}");
            assert_eq!(state.conflicts, 0, "{mode}: {}", host.log());
            assert!(
                state.queries[1].contains("replace=1"),
                "{:?}",
                state.queries
            );
        }
    });
    futures::future::join_all(modes).await;
}

/// Two hosts with one pair: the node that came last has the name. The other
/// one ends with 78, so that no supervisor starts it again: its new start would
/// take the name back.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_another_node_replaced_does_not_take_the_name_back() {
    test_host::need_loopback!();
    let to = echo().await;
    let (relay, state): (String, Arc<_>) = fake::fake_relay(None).await;
    state.lock().unwrap().holds = true;
    let (first, second) = (Host::new(&relay), Host::new(&relay));
    let mut older = first.node(&to, &[]);
    sockets(&state, 1, || first.log()).await;
    let mut newer = second.node(&to, &[]);
    sockets(&state, 2, || second.log()).await;
    let status = tokio::time::timeout(Duration::from_secs(60), older.wait()).await;
    let status = status.expect("the older node ends").unwrap();
    let log = first.log();
    assert_eq!(status.code(), Some(78), "{log}");
    assert!(log.contains("two nodes use one pair"), "{log}");
    {
        let state = state.lock().unwrap();
        assert!(state.conflicts > 0, "it waited for the name: {log}");
        assert_eq!(state.node_sockets, 2, "{log}");
    }
    assert!(newer.try_wait().unwrap().is_none(), "{}", second.log());
    assert!(second.echoes(&relay, &[]).await, "{}", second.log());
}
