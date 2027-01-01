//! The input of `relay connect` before the node said yes, in each of its two forms.
//! The usual one is fast: the first bytes of the input go beside the handshakes. With
//! `--hold-stdin`, the input waits for the word of the node, one round trip longer, and
//! a failure has the code of its cause with each kind of input.

use std::io::{Seek as _, SeekFrom, Write as _};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;
use tokio::time::{sleep, timeout, Instant};

use crate::binary::Fronts;
use crate::failures::last_line;
use crate::rig::{Way, HANG};
use crate::{test_host, NAME};

const FIRST: &[u8] = b"SSH-2.0-first\r\n";

/// A pair with both ways or with the relay alone, and its operator file.
pub async fn pair(fronts: &Fronts, several: bool) -> String {
    let file = fronts.dir.path().join("host.json").display().to_string();
    let derp: &[&str] = match several {
        true => &["--derp-server", &fronts.derp],
        false => &["--no-derp"],
    };
    let args = [&["pair", "--json", "--operator-file", &file][..], derp].concat();
    fronts.json("node", &args).await;
    file
}

/// An input that waits costs one round trip, which is 4 flights here: each one is
/// between an end and the relay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_that_waits_costs_one_round_trip() {
    const FLIGHT: Duration = Duration::from_millis(150);
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        fronts.rig.cut(Way::First).slow(FLIGHT);
        let (_node, _) = fronts.node("node", &[NAME, "--no-derp"]).await;
        sleep(4 * FLIGHT).await;
        let login = |hold: bool| {
            let mut args = vec!["connect", "--pair-file", &file, "--no-derp"];
            args.extend(hold.then_some("--hold-stdin"));
            let mut cmd = fronts.podnet("operator", &args);
            async move {
                // A busy host makes a try longer, and never shorter.
                let mut best = f64::MAX;
                for _ in 0..3 {
                    let (input, mut caller) = std::io::pipe().unwrap();
                    caller.write_all(FIRST).unwrap();
                    let start = Instant::now();
                    let mut child = cmd.stdin(Stdio::from(input)).spawn().unwrap();
                    let mut got = [0; FIRST.len()];
                    let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
                    timeout(HANG, read).await.expect("no echo").unwrap();
                    let took = start.elapsed().as_secs_f64() / FLIGHT.as_secs_f64();
                    best = best.min(took);
                    drop(caller);
                    timeout(HANG, child.wait()).await.unwrap().unwrap();
                }
                best
            }
        };
        let (fast, held) = (login(false).await, login(true).await);
        let more = held - fast;
        eprintln!("several {several}: {fast:.1} flights, and {held:.1} with --hold-stdin");
        assert!(
            (3.0..5.5).contains(&more),
            "several {several}: {fast:.1} and {held:.1}"
        );
    }
}

/// The input of the caller.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Pipe,
    File,
}

/// Once a byte of the input was read, each failure is 74 with the word of its cause. A
/// pipe is only looked at, and a file is read, unless the input waits. Then the caller
/// has each byte again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failure_has_the_code_of_its_cause_until_a_byte_is_read() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let to = fronts.rig.target.to_string();
        for (cause, by_cause) in [
            ("node_absent", 75),
            ("target_refused", 69),
            ("node_full", 75),
        ] {
            let mut node = None;
            let mut holds = None;
            if cause != "node_absent" {
                let to = match cause {
                    "node_full" => &to,
                    _ => "127.0.0.1:9",
                };
                let args = ["node", NAME, "--to", to, "--json", "--sessions", "1"];
                let mut cmd = fronts.podnet("node", &args);
                let mut child = cmd.stderr(Stdio::inherit()).spawn().unwrap();
                crate::failures::ready(&mut child).await;
                node = Some(child);
            }
            if cause == "node_full" {
                let args = ["connect", "--pair-file", &file];
                holds = Some(fronts.session(fronts.podnet("operator", &args)).await);
            }
            for (kind, hold, code) in [
                (Kind::Pipe, false, by_cause),
                (Kind::Pipe, true, by_cause),
                (Kind::File, false, 74),
                (Kind::File, true, by_cause),
            ] {
                let row = format!("several {several}, {cause}, {kind:?}, hold {hold}");
                let mut args = vec!["connect", "--pair-file", &file, "--json", "--wait", "0"];
                args.extend(hold.then_some("--hold-stdin"));
                let mut cmd = fronts.podnet("operator", &args);
                let mut lines = tempfile::tempfile().unwrap();
                lines.write_all(FIRST).unwrap();
                lines.seek(SeekFrom::Start(0)).unwrap();
                let (pipe, mut caller) = std::io::pipe().unwrap();
                caller.write_all(FIRST).unwrap();
                let input = match kind {
                    Kind::Pipe => Stdio::from(pipe),
                    Kind::File => Stdio::from(lines.try_clone().unwrap()),
                };
                let out = timeout(HANG, cmd.stdin(input).output()).await;
                let out = out.unwrap_or_else(|_| panic!("{row}: no end")).unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(code), "{row}: {said}");
                let doc = last_line(&said, code, &row);
                assert_eq!(doc["reason"], cause, "{row}: {doc}");
                let sides: &[&str] = if code == 74 { &["stdin"] } else { &[] };
                assert_eq!(doc["moved_sides"], serde_json::json!(sides), "{row}: {doc}");
                if kind == Kind::File {
                    let at = lines.stream_position().unwrap();
                    assert_eq!(at > 0, code == 74, "{row}: the file is at {at}");
                }
                drop(caller);
            }
            drop(holds);
            if let Some(mut node) = node {
                node.kill().await.unwrap();
                fronts.rig.forgets(Way::First).await;
            }
        }
    }
}
