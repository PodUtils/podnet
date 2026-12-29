//! T-963: `relay connect --resume` as the `ProxyCommand` of `ssh`. The client
//! keeps the input of the command open until its output ends, as `ssh` does.
//! Each end of the target must end the output, and then the command.

use std::io::{Read as _, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use podnet::identity::{self, AllowList};
use podnet::relay_reverse::{run_node_resumable, run_node_sealed, Places, Seal, Target};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;

use super::fake::State;
use super::resume::pair_of;
use super::{fake_relay, wait_for_node, CONNECT_TOKEN, NAME};

/// The most time for one session: under the 15 s of `EOF_IDLE`.
const LIMIT: Duration = Duration::from_secs(12);

/// What the target does with its connection.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// It closes at once.
    AtOnce,
    /// It reads the first bytes, sends a line, and closes.
    AfterALine,
    /// It ends its own bytes and reads on.
    HalfClose,
    /// Nothing listens.
    Refuses,
}

/// When the input of the command ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    /// Before the session starts.
    Before,
    /// With the first bytes.
    WithBytes,
    /// After the end of the output, as `ssh` does it.
    AfterOutput,
    /// Bytes go until the end of the output.
    Sends,
}

async fn target(end: End) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    if end == End::Refuses {
        return addr;
    }
    tokio::spawn(async move {
        while let Ok((mut io, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                match end {
                    End::AfterALine => {
                        let _ = io.read(&mut buf).await;
                        let _ = io.write_all(b"goodbye\n").await;
                    }
                    End::HalfClose => {
                        let _ = io.shutdown().await;
                        while matches!(io.read(&mut buf).await, Ok(n) if n > 0) {}
                    }
                    End::AtOnce | End::Refuses => {}
                }
            });
        }
    });
    addr
}

/// Wait for the end of `child`; false when it runs past `until`.
fn ends(child: &mut Child, until: Instant) -> bool {
    while Instant::now() < until {
        if child.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// One session of the command: its output and its exit code. The error names
/// what did not end.
fn session(
    url: &str,
    home: &std::path::Path,
    args: &[String],
    input: Input,
) -> Result<(Vec<u8>, Option<i32>), String> {
    let start = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["relay", "--relay", url, "connect", NAME, "--resume"])
        .args(args)
        .env("PODNET_STATE_DIR", home)
        .env("PODNET_RUN_DIR", home)
        .env("PODNET_RELAY_CONNECT_TOKEN", CONNECT_TOKEN)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take();
    if input == Input::Before {
        stdin = None;
    } else {
        let _ = stdin.as_mut().unwrap().write_all(b"SSH-2.0-test\r\n");
    }
    if input == Input::WithBytes {
        stdin = None;
    }
    let mut stdout = child.stdout.take().unwrap();
    let (done, output) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut got = Vec::new();
        let _ = stdout.read_to_end(&mut got);
        let _ = done.send(got);
    });
    if input == Input::Sends {
        let mut stdin = stdin.take().unwrap();
        std::thread::spawn(move || while stdin.write_all(&[7u8; 8192]).is_ok() {});
    }
    let output = output.recv_timeout(LIMIT);
    drop(stdin);
    let ended = ends(&mut child, start + LIMIT);
    match (output, ended) {
        (Err(_), _) => Err("the output did not end".into()),
        (_, false) => Err("the command did not end".into()),
        (Ok(got), true) => Ok((got, child.wait().unwrap().code())),
    }
}

/// The relay closes each operator socket with a fault: the leg is lost, and
/// the session is not.
fn lose_the_leg(state: &Arc<Mutex<State>>) {
    for (_, operator) in state.lock().unwrap().operators.drain() {
        let _ = operator.send(Message::Close(Some(CloseFrame {
            code: CloseCode::from(1011),
            reason: "leg lost".into(),
        })));
    }
}

// Each end of the target, each end of the input, with and without --seal, and
// with a leg that is lost near that end. The loops of the run come from
// PODNET_TEST_LOOPS (1 by default).
#[tokio::test(flavor = "multi_thread")]
async fn each_end_of_the_target_ends_the_command() {
    crate::test_host::need_loopback!();
    let loops = std::env::var("PODNET_TEST_LOOPS").ok();
    let loops: usize = loops.and_then(|n| n.parse().ok()).unwrap_or(1);
    let mut groups = tokio::task::JoinSet::new();
    for sealed in [false, true] {
        for end in [End::AtOnce, End::AfterALine, End::HalfClose, End::Refuses] {
            groups.spawn(group(sealed, end, loops));
        }
    }
    let failed: Vec<String> = groups.join_all().await.into_iter().flatten().collect();
    assert!(failed.is_empty(), "of {loops} each: {failed:#?}");
}

/// The sessions of one node to one target; gives each case that did not end.
async fn group(sealed: bool, end: End, loops: usize) -> Vec<String> {
    let (url, state) = fake_relay(None).await;
    let node_dir = crate::test_host::private_dir().unwrap();
    let home = crate::test_host::private_dir().unwrap();
    let node_key = identity::create(node_dir.path()).unwrap();
    let op_key = identity::create(home.path()).unwrap();
    let list = AllowList::parse(&op_key.fingerprint()).unwrap();
    let seal = Seal::new(node_key.key(), move |k| list.admits(k));
    let to = Target::parse(&target(end).await).unwrap();
    let (_dir, pair) = pair_of(&url);
    let node = tokio::spawn(async move {
        match sealed {
            true => run_node_sealed(None, pair, &to, &seal, Places::default()).await,
            false => run_node_resumable(None, pair, &to).await,
        }
    });
    wait_for_node(&state, 1).await;
    let args: Vec<String> = match sealed {
        true => vec!["--seal".into(), "--peer".into(), node_key.fingerprint()],
        false => Vec::new(),
    };
    let mut failed = Vec::new();
    for input in [
        Input::Before,
        Input::WithBytes,
        Input::AfterOutput,
        Input::Sends,
    ] {
        // A half close takes the bytes of the client with no end.
        if end == End::HalfClose && input == Input::Sends {
            continue;
        }
        for lost in [None, Some(3), Some(30)].repeat(loops) {
            let (url, home, args) = (url.clone(), home.path().to_path_buf(), args.clone());
            let sockets = state.lock().unwrap().operator_sockets;
            let run = tokio::task::spawn_blocking(move || session(&url, &home, &args, input));
            if let Some(ms) = lost {
                for _ in 0..400 {
                    if state.lock().unwrap().operator_sockets > sockets {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                tokio::time::sleep(Duration::from_millis(ms)).await;
                lose_the_leg(&state);
            }
            let done = run.await.unwrap().and_then(|(got, code)| {
                // Bytes that the target did not read reset its connection, so
                // its line can be lost with `Sends`.
                let whole = end == End::AfterALine && lost.is_none() && input != Input::Sends;
                match whole && (got != b"goodbye\n" || code != Some(0)) {
                    true => Err(format!(
                        "exit {code:?}, output {:?}",
                        String::from_utf8_lossy(&got)
                    )),
                    false => Ok(()),
                }
            });
            if let Err(why) = done {
                failed.push(format!(
                    "sealed {sealed}, {end:?}, {input:?}, leg lost {lost:?}: {why}"
                ));
            }
        }
    }
    node.abort();
    failed
}
