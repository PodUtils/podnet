//! The JSON line of a relay command that fails (`--json`): one word of a closed
//! list for each cause, for a host with both ways and for a pair with one way.

use std::process::Stdio;
use std::time::Duration;

use podnet::relay_reverse::reason::REASONS;
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::time::timeout;

use crate::binary::Fronts;
use crate::rig::{State, Way, HANG};
use crate::{schema, test_host, NAME};

/// Run `cmd` to its end: its exit code, and its last line of stderr as JSON, after
/// the checks that hold for each failure.
pub async fn failure(mut cmd: Command, row: &str) -> (i32, Value) {
    let out = timeout(HANG, cmd.stdin(Stdio::null()).output()).await;
    let out = out.unwrap_or_else(|_| panic!("{row}: no end")).unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let code = out.status.code().unwrap_or(-1);
    assert!(out.stdout.is_empty(), "{row}: {out:?}");
    (code, last_line(&said, code, row))
}

/// The last line of `said`, which says why a command ended with `code`.
pub fn last_line(said: &str, code: i32, row: &str) -> Value {
    let line = said.lines().last().unwrap_or_default();
    let doc: Value =
        serde_json::from_str(line).unwrap_or_else(|e| panic!("{row}: exit {code}, {e}: {said}"));
    schema::check("relay-failure", &doc);
    assert_eq!(doc["event"], "failed", "{row}: {doc}");
    assert_eq!(doc["exit"], code, "{row}: {doc}");
    let known = REASONS.iter().find(|(_, word, ..)| doc["reason"] == *word);
    let (_, word, exits, _) = known.unwrap_or_else(|| panic!("{row}: {doc}"));
    // After the first byte, each cause has the one code 74.
    let moved = doc["moved"] == true;
    let good = if moved {
        code == 74
    } else {
        exits.contains(&code)
    };
    assert!(good, "{row}: {word} with exit {code}");
    doc
}

/// A proxy that refuses each destination.
async fn refusing_proxy() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = socket.read(&mut [0; 4096]).await;
                let no = b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\n\r\n";
                let _ = socket.write_all(no).await;
            });
        }
    });
    format!("http://{addr}")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cause {
    /// The node stands, and its target takes no connection.
    Target,
    /// The node has one place, and a session has it.
    Full,
    /// No node.
    NoNode,
    /// The relay carries its most sessions, and says it as for no node.
    RelayFull,
    /// No way answers.
    Away,
    /// The owner stopped the pair.
    Stopped,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_failure_of_a_session_has_its_word() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = fronts.dir.path().join("host.json").display().to_string();
        let derp: &[&str] = match several {
            true => &["--derp-server", &fronts.derp],
            false => &["--no-derp"],
        };
        let pair = [&["pair", "--json", "--operator-file", &file][..], derp].concat();
        let doc = fronts.json("node", &pair).await;
        schema::check("relay-pair", &doc);
        let mut node: Option<Child> = None;
        // The reason, the exit code, and the reason of each way.
        let rows: [(Cause, &str, i32, [&str; 2]); 6] = [
            (Cause::Target, "target_refused", 69, ["", ""]),
            (Cause::Full, "node_full", 75, ["", ""]),
            (Cause::NoNode, "node_absent", 75, ["node_absent", ""]),
            (Cause::RelayFull, "node_full", 75, ["node_full", ""]),
            (
                Cause::Away,
                "relay_unreachable",
                69,
                ["relay_unreachable"; 2],
            ),
            (Cause::Stopped, "pair_refused", 78, ["pair_refused", ""]),
        ];
        for (cause, reason, code, of_ways) in rows {
            let row = format!("several {several}, {cause:?}");
            let state = |up| {
                fronts.rig.cut(Way::First).set(up);
                fronts.rig.cut(Way::Derp).set(up);
            };
            let mut held = None;
            match cause {
                Cause::Target | Cause::Full => {
                    if let Some(mut node) = node.take() {
                        node.kill().await.unwrap();
                        fronts.rig.forgets(Way::First).await;
                    }
                    let good = fronts.rig.target.to_string();
                    let to = match cause {
                        Cause::Target => "127.0.0.1:9",
                        _ => &good,
                    };
                    let args = ["node", NAME, "--to", to, "--json", "--sessions", "1"];
                    let mut cmd = fronts.podnet("node", &args);
                    let mut child = cmd.stderr(Stdio::inherit()).spawn().unwrap();
                    schema::check("relay-ready", &ready(&mut child).await);
                    node = Some(child);
                    if cause == Cause::Full {
                        let args = ["connect", "--pair-file", &file];
                        held = Some(fronts.session(fronts.podnet("operator", &args)).await);
                    }
                }
                Cause::NoNode => {
                    node.take().unwrap().kill().await.unwrap();
                    fronts.rig.forgets(Way::First).await;
                }
                Cause::RelayFull => {
                    let mut relay = fronts.rig.relay(Way::First);
                    relay.offline_words = Some("node unavailable");
                    relay.says_sessions = Some(64);
                    relay.says_online = true;
                }
                Cause::Away => state(State::Refused),
                Cause::Stopped => {
                    state(State::Up);
                    fronts.rig.stop_pair(Way::First);
                }
            }
            let mut args = vec!["connect", "--pair-file", &file, "--json", "--wait", "3"];
            if cause == Cause::Stopped && several {
                // DERP cannot say that the pair was stopped.
                args.push("--no-derp");
            }
            let cmd = fronts.podnet("operator", &args);
            let (exit, doc) = failure(cmd, &row).await;
            assert_eq!(
                (exit, &doc["reason"]),
                (code, &reason.into()),
                "{row}: {doc}"
            );
            assert_eq!(doc["moved"], false, "{row}: {doc}");
            for (at, way) in doc["ways"].as_array().unwrap().iter().enumerate() {
                // A DERP server that says nothing of the node looks like one that is
                // away: the race of the ways is cut before the node is missed.
                let silent = ["node_absent", "relay_unreachable"];
                let good = match of_ways[at] {
                    "" => silent.iter().any(|word| way["reason"] == *word),
                    word => way["reason"] == word,
                };
                assert!(good, "{row}: {doc}");
            }
            assert_eq!(doc["ways"].as_array().unwrap().is_empty(), {
                !several || of_ways[0].is_empty()
            });
            drop(held);
        }
    }
}

/// The ready document of `child`, from its stdout.
pub async fn ready(child: &mut Child) -> Value {
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    let mut line = String::new();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let read = timeout(HANG, out.read_line(&mut line)).await;
    read.expect("no ready document").unwrap();
    serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"))
}

/// The failures before a dial, of each relay command.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failure_before_a_dial_has_its_word() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let missing = fronts.dir.path().join("none").display().to_string();
    for (args, reason, code) in [
        (
            &["connect", NAME, "--token-file", &missing][..],
            "no_input",
            66,
        ),
        (&["connect", "--pair-file", &missing], "no_input", 66),
        (&["connect", "--no-such-flag"], "usage", 64),
        (&["connect", NAME, "--listen", "x"], "no_pair", 69),
        (&["node", "--to", "127.0.0.1:9"], "no_pair", 69),
        (&["status", NAME], "no_pair", 69),
        (&["pair", "--no-derp", "--no-relay"], "usage", 64),
    ] {
        let row = format!("{args:?}");
        let cmd = fronts.podnet("operator", &[args, &["--json"]].concat());
        let (exit, doc) = failure(cmd, &row).await;
        assert_eq!(
            (exit, &doc["reason"]),
            (code, &reason.into()),
            "{row}: {doc}"
        );
    }
    // A proxy that refuses the relay. A loopback address goes around a proxy.
    let proxy = refusing_proxy().await;
    let token = format!("layer1+{}", crate::CONNECT_TOKEN);
    let args = ["connect", NAME, "--token", &token, "--json"];
    let cmd = fronts.through(&proxy, "https://relay.test", "operator", &args);
    let (exit, doc) = failure(cmd, "a proxy").await;
    assert_eq!(
        (exit, &doc["reason"]),
        (69, &"proxy_refused".into()),
        "{doc}"
    );
    // A second word for the same line, in the log format of all commands.
    let out = fronts
        .podnet("operator", &["connect", NAME, "--log-format", "json"])
        .output();
    let out = timeout(HANG, out).await.unwrap().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let doc: Value = serde_json::from_str(said.lines().last().unwrap()).unwrap();
    assert_eq!(doc["fields"]["reason"], "no_pair", "{doc}");
    assert_eq!(doc["fields"]["exit_code"], 69, "{doc}");
}

/// A session of `--listen` that fails gives its line, and the command goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_listener_says_each_session_that_failed() {
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = fronts.dir.path().join("host.json").display().to_string();
    let pair = ["pair", "--json", "--no-derp", "--operator-file", &file];
    fronts.json("node", &pair).await;
    let listen = ["--listen", "tcp://127.0.0.1:0", "--json", "--wait", "0"];
    let args = [&["connect", "-q", "--pair-file", &file][..], &listen].concat();
    let mut child = fronts.podnet("operator", &args).spawn().unwrap();
    let doc = ready(&mut child).await;
    schema::check("relay-ready", &doc);
    let local = doc["listen"].as_str().unwrap().strip_prefix("tcp://");
    let mut client = tokio::net::TcpStream::connect(local.unwrap())
        .await
        .unwrap();
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let line = async {
        loop {
            let line = lines.next_line().await.unwrap().expect("the command ended");
            if line.starts_with('{') {
                return line;
            }
        }
    };
    let line = timeout(HANG, line).await.expect("no line");
    let doc: Value = serde_json::from_str(&line).unwrap();
    schema::check("relay-failure", &doc);
    assert_eq!(doc["event"], "session_failed", "{doc}");
    assert_eq!(doc["reason"], "node_absent", "{doc}");
    let end = timeout(Duration::from_secs(20), client.read(&mut [0; 8])).await;
    assert!(matches!(end, Ok(Ok(0) | Err(_))), "{end:?}");
    assert!(child.try_wait().unwrap().is_none(), "the command goes on");
}

/// One echo of `word` over the session `child`.
pub async fn echo(child: &mut Child, word: &[u8]) -> bool {
    let stdin = child.stdin.as_mut().unwrap();
    if stdin.write_all(word).await.is_err() {
        return false;
    }
    let mut got = vec![0; word.len()];
    let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
    matches!(timeout(HANG, read).await, Ok(Ok(_))) && got == word
}
