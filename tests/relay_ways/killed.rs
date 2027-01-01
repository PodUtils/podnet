//! One end of a session goes with no goodbye (T-1026): the other end learns it soon,
//! and the place of an operator that is gone goes to the next one. A line that was
//! only cut keeps its session.

use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::time::{sleep, timeout, Instant};

use crate::binary::Fronts;
use crate::failures::{echo, last_line};
use crate::rig::{State, Way, HANG};
use crate::{schema, test_host, NAME};

/// A pair and its operator file.
async fn pair(fronts: &Fronts, several: bool) -> String {
    let file = fronts.dir.path().join("host.json").display().to_string();
    let derp: &[&str] = match several {
        true => &["--derp-server", &fronts.derp],
        false => &["--no-derp"],
    };
    let args = [&["pair", "--json", "--operator-file", &file][..], derp].concat();
    fronts.json("node", &args).await;
    file
}

/// SIGKILL of the node: the operator hears the loss at once, then that the node is
/// absent, and it ends with 74 after its own time and not after the 600 s of the node.
/// A person reads one warning.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_operator_learns_that_its_node_was_killed() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let (mut node, _) = fronts.node("node", &[NAME]).await;
        let events = fronts.dir.path().join("events");
        let connect = ["connect", "-q", "--pair-file", &file, "--json"];
        // The pauses between the tries are random. With less than 12 s, the session can
        // end before the warning, which comes after 3 s.
        let more = ["--resume-wait", "12", "--events", events.to_str().unwrap()];
        let cmd = fronts.podnet("operator", &[&connect[..], &more].concat());
        let operator = fronts.session(cmd).await;
        let start = Instant::now();
        node.kill().await.unwrap();
        let heard = |event: &str| {
            let text = std::fs::read_to_string(&events).unwrap_or_default();
            let mut docs = text.lines().map(|line| {
                let doc: Value = serde_json::from_str(line).unwrap();
                schema::check("relay-event", &doc);
                doc
            });
            docs.find(|doc| doc["event"] == event)
        };
        let mut at = Vec::new();
        for event in ["lost", "waiting"] {
            while heard(event).is_none() {
                assert!(start.elapsed() < HANG, "several {several}: no {event}");
                sleep(Duration::from_millis(20)).await;
            }
            at.push(start.elapsed());
        }
        let out = timeout(HANG, operator.wait_with_output()).await;
        let out = out.expect("no end").unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        let row = format!("several {several}, {at:?}: {said}");
        assert_eq!(out.status.code(), Some(74), "{row}");
        assert!(at[0] < Duration::from_secs(2), "{row}");
        assert!(at[1] < Duration::from_secs(5), "{row}");
        let way = heard("took").unwrap();
        assert_eq!((&way["way"], &way["session"]), (&"relay".into(), &1.into()));
        let waiting = heard("waiting").unwrap();
        assert_eq!(waiting["reason"], "node_absent", "{waiting}");
        assert_eq!(waiting["wait_s"], 12, "{waiting}");
        let ended = heard("ended").unwrap();
        assert_eq!(
            (&ended["reason"], &ended["exit"]),
            (&"cut".into(), &74.into())
        );
        let doc = last_line(&said, 74, &row);
        assert_eq!(doc["reason"], "cut", "{row}");
        let sides = serde_json::json!(["stdin", "stdout"]);
        assert_eq!(doc["moved_sides"], sides, "{row}");
        assert_eq!(doc["ways"][0]["reason"], "node_absent", "{row}");
        assert_eq!(said.matches("has no way for").count(), 1, "{row}");
        assert!(start.elapsed() < Duration::from_secs(25), "{row}");
    }
}

/// A session over its changes: each one has its event, the two warnings come one time
/// each, and the end has exit 0.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_change_of_a_session_has_its_event() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, true).await;
    let (_node, _) = fronts.node("node", &[NAME]).await;
    // The events go to a descriptor: the shell gives the file as 9.
    let events = fronts.dir.path().join("events");
    let own = fronts.podnet(
        "operator",
        &["connect", "--pair-file", &file, "--events", "9"],
    );
    let own = own.as_std();
    let mut cmd = tokio::process::Command::new("sh");
    cmd.args(["-c", "exec \"$0\" \"$@\" 9>\"$EVENTS\""])
        .arg(own.get_program())
        .args(own.get_args())
        .env("EVENTS", &events)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (key, value) in own.get_envs() {
        match value {
            Some(value) => cmd.env(key, value),
            None => cmd.env_remove(key),
        };
    }
    let mut session = fronts.session(cmd).await;
    for way in [Way::First, Way::Derp] {
        fronts.rig.cut(way).set(State::Refused);
    }
    sleep(Duration::from_secs(5)).await;
    fronts.rig.cut(Way::Derp).set(State::Up);
    assert!(echo(&mut session, b"again").await);
    drop(session.stdin.take());
    let out = timeout(HANG, session.wait_with_output()).await;
    let out = out.expect("no end").unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{said}");
    let text = std::fs::read_to_string(&events).unwrap();
    let docs: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    docs.iter()
        .for_each(|doc| schema::check("relay-event", doc));
    let names: Vec<&str> = docs
        .iter()
        .filter_map(|doc| doc["event"].as_str())
        .collect();
    assert_eq!(
        names,
        ["took", "lost", "waiting", "resumed", "ended"],
        "{text}"
    );
    assert_eq!(docs[0]["way"], "relay", "{text}");
    assert_eq!(docs[3]["way"], "derp", "{text}");
    assert_eq!(docs[4]["exit"], 0, "{text}");
    assert_eq!(said.matches("has no way for").count(), 1, "{said}");
    assert_eq!(said.matches("has a way again").count(), 1, "{said}");
}

/// The caller of a command that failed before its session gets its input back: the
/// same pipe goes to the next command, which has each byte. After a byte of the far
/// side, the failure has 74.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failure_before_the_first_byte_leaves_the_input_to_the_caller() {
    use std::io::Write as _;
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let good = fronts.rig.target.to_string();
        // No node, a node whose target is away, and a node with no place.
        for (to, sessions, code, word) in [
            (None, "1", 75, "node_absent"),
            (Some("127.0.0.1:9"), "1", 69, "target_refused"),
            (Some(good.as_str()), "1", 75, "node_full"),
        ] {
            let row = format!("several {several}, {word}");
            let mut node = None;
            if let Some(to) = to {
                let args = ["node", NAME, "--to", to, "--json", "--sessions", sessions];
                let mut cmd = fronts.podnet("node", &args);
                let mut child = cmd.stderr(Stdio::inherit()).spawn().unwrap();
                crate::failures::ready(&mut child).await;
                node = Some(child);
            }
            let connect = ["connect", "--pair-file", &file, "--wait", "0"];
            let mut holds = None;
            if word == "node_full" {
                holds = Some(fronts.session(fronts.podnet("operator", &connect)).await);
            }
            let (mut input, mut caller) = std::io::pipe().unwrap();
            caller.write_all(b"SSH-2.0-first\r\n").unwrap();
            let mut cmd = fronts.podnet("operator", &connect);
            let out = cmd.stdin(Stdio::from(input.try_clone().unwrap())).output();
            let out = timeout(HANG, out).await.expect("no end").unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(code), "{row}: {said}");
            assert!(said.contains(&format!("[cause: {word}]")), "{row}: {said}");
            drop(caller);
            let mut left = String::new();
            std::io::Read::read_to_string(&mut input, &mut left).unwrap();
            assert_eq!(left, "SSH-2.0-first\r\n", "{row}");
            drop(holds);
            if let Some(mut node) = node {
                node.kill().await.unwrap();
                fronts.rig.forgets(Way::First).await;
            }
        }
    }
}

/// A node with one place. An operator is killed: the next one has the place after 15 s, and not after the 600 s of `--keep`. An operator whose line was cut for
/// longer than that has its session again, while nobody asks for its place.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_killed_operator_gives_its_place_and_a_cut_line_keeps_it() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let to = fronts.rig.target.to_string();
        let args = ["node", NAME, "--to", &to, "--json", "--sessions", "1"];
        let mut cmd = fronts.podnet("node", &args);
        let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
        crate::failures::ready(&mut node).await;
        // DERP alone does not say that an operator is gone.
        let connect = ["connect", "--pair-file", &file, "--no-derp", "--wait", "0"];
        let new = || fronts.podnet("operator", &connect);

        let mut cut = fronts.session(new()).await;
        fronts.rig.cut(Way::First).set(State::Refused);
        sleep(Duration::from_secs(4)).await;
        fronts.rig.cut(Way::First).set(State::Up);
        assert!(echo(&mut cut, b"again").await, "several {several}");

        // While its operator lives, the place is taken.
        let out = timeout(HANG, new().stdin(Stdio::null()).output()).await;
        let out = out.unwrap().unwrap();
        assert_eq!(out.status.code(), Some(75), "several {several}: {out:?}");

        cut.kill().await.unwrap();
        let killed = Instant::now();
        let status = async {
            loop {
                let doc = fronts.json("node", &["status", NAME, "--json"]).await;
                if doc["node"]["waiting"] == 1 {
                    return;
                }
                sleep(Duration::from_millis(100)).await;
            }
        };
        timeout(HANG, status).await.expect("the session waits");
        let mut next = loop {
            let mut child = new().spawn().unwrap();
            if echo(&mut child, b"next!").await {
                break child;
            }
            let took = killed.elapsed();
            assert!(
                took < Duration::from_secs(40),
                "several {several}: {took:?}"
            );
            sleep(Duration::from_millis(500)).await;
        };
        let took = killed.elapsed();
        eprintln!("several {several}: the place was free after {took:?}");
        assert!(echo(&mut next, b"still").await);
        assert_eq!(fronts.rig.connections(), 2, "one target for each session");
    }
}

/// A full node whose relay is away. Its operators live, and come back with it. A new
/// one that waits for the node in that time takes the place of none of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_outage_of_the_relay_costs_no_live_session_its_place() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    // The last one is longer than the time after which a session gives its place.
    for (several, away) in [(true, 5), (false, 5), (false, 20)] {
        let row = format!("several {several}, {away} s");
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let to = fronts.rig.target.to_string();
        let args = ["node", NAME, "--to", &to, "--json", "--sessions", "3"];
        let mut cmd = fronts.podnet("node", &args);
        let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
        crate::failures::ready(&mut node).await;
        let connect = ["connect", "--pair-file", &file, "--no-derp", "--json"];
        let mut old = Vec::new();
        for _ in 0..3 {
            old.push(fronts.session(fronts.podnet("operator", &connect)).await);
        }
        fronts.rig.cut(Way::First).set(State::Refused);
        sleep(Duration::from_secs(away - 1)).await;
        // It tries each half second, and the old ones have a pause between their tries.
        let mut new = connect.to_vec();
        new.extend(["--wait", "8"]);
        let new = fronts.podnet("operator", &new).spawn().unwrap();
        sleep(Duration::from_secs(1)).await;
        fronts.rig.cut(Way::First).set(State::Up);
        let out = timeout(HANG, new.wait_with_output()).await;
        let out = out.expect("no end").unwrap();
        for operator in &mut old {
            assert!(
                echo(operator, b"again").await,
                "{row}: an old session is lost"
            );
        }
        let said = String::from_utf8_lossy(&out.stderr);
        let doc = last_line(&said, out.status.code().unwrap_or(-1), &row);
        eprintln!("{row}: the new one: {}", doc["reason"]);
        assert_eq!(fronts.rig.connections(), 3, "{row}");
    }
}

/// The same full node after an outage that is longer than the time after which a session
/// gives its place. The old operators are late: a new one asks when the node is back
/// and they are not.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_time_of_an_outage_does_not_count_for_a_late_operator() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, false).await;
    let to = fronts.rig.target.to_string();
    let args = ["node", NAME, "--to", &to, "--json", "--sessions", "1"];
    let mut cmd = fronts.podnet("node", &args);
    let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
    crate::failures::ready(&mut node).await;
    let connect = ["connect", "--pair-file", &file, "--json"];
    let mut old = fronts.session(fronts.podnet("operator", &connect)).await;
    fronts.rig.cut(Way::First).set(State::Refused);
    let pid = old.id().unwrap() as i32;
    // SAFETY: signals to the child of this test.
    unsafe { libc::kill(pid, libc::SIGSTOP) };
    sleep(Duration::from_secs(18)).await;
    fronts.rig.cut(Way::First).set(State::Up);
    // The pause of the node between its tries grows with the outage, and has a random
    // part: the relay says when the node is back. It does not count the session, which has
    // no line.
    let status = ["status", "--pair-file", &file];
    let back = async {
        loop {
            let asked = fronts.podnet("operator", &status).output().await.unwrap();
            if matches!(asked.status.code(), Some(0 | podnet::exit::NO_PLACE)) {
                return;
            }
            sleep(Duration::from_millis(200)).await;
        }
    };
    let back = timeout(Duration::from_secs(90), back).await;
    back.expect("the node does not come back");
    let new = [&connect[..], &["--wait", "0"]].concat();
    let out = timeout(HANG, fronts.podnet("operator", &new).output()).await;
    let out = out.expect("no end").unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    // SAFETY: as above.
    unsafe { libc::kill(pid, libc::SIGCONT) };
    assert!(
        echo(&mut old, b"again").await,
        "the old session is lost: {said}"
    );
    let doc = last_line(&said, out.status.code().unwrap_or(-1), "the new one");
    assert_eq!(doc["reason"], "node_full", "{doc}");
    assert_eq!(fronts.rig.connections(), 1);
}
