//! `relay status` (T-1034, T-1058): one word and one exit code for the state of a
//! pair, for the holder of the operator file and on the host of the node.

use std::time::Duration;

use serde_json::Value;
use tokio::process::Command;
use tokio::time::{timeout, Instant};

use crate::binary::Fronts;
use crate::rig::{State, Way, HANG};
use crate::{test_host, NAME};

/// Each question ends in this time, also when no way answers.
const SOON: Duration = Duration::from_secs(20);

/// Run `cmd` to its end: its exit code, its output and its error lines.
async fn run(mut cmd: Command) -> (Option<i32>, String, String) {
    let start = Instant::now();
    let out = timeout(HANG, cmd.output()).await.unwrap().unwrap();
    assert!(start.elapsed() < SOON, "it took {:?}", start.elapsed());
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

/// What a row does before its question.
#[derive(Clone, Copy, Debug)]
enum Before {
    Nothing,
    /// The relay carries as many sessions as it can.
    Full,
    /// No way answers.
    Away,
    /// Only the relay is away.
    RelayAway,
    /// The node ends.
    NodeEnds,
    /// The owner stopped the pair at the relay, from another host.
    StoppedThere,
    /// The owner stops the pair on the host of the node, with no relay.
    StoppedHere,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_state_of_a_pair_has_one_word_and_one_code() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = fronts.dir.path().join("host.json").display().to_string();
    let pair = ["pair", "--json", "--derp-server", &fronts.derp];
    fronts
        .json("node", &[&pair[..], &["--operator-file", &file]].concat())
        .await;
    let (node, _) = fronts.node("node", &[NAME]).await;
    let mut node = Some(node);
    let (relay, derp) = (Way::First, Way::Derp);
    let by_file = ["status", "--pair-file", &file];
    // What comes first, more words, the state, the exit code, the state of the
    // relay and the one of DERP.
    type Row<'a> = (Before, &'a [&'a str], &'a str, i32, &'a str, &'a str);
    let rows: [Row; 9] = [
        (Before::Nothing, &[], "stands", 0, "stands", "stands"),
        (Before::Full, &[], "stands", 0, "full", "stands"),
        (Before::Full, &["--no-derp"], "full", 73, "full", ""),
        (Before::Nothing, &["--no-relay"], "stands", 0, "", "stands"),
        (Before::RelayAway, &[], "stands", 0, "unreachable", "stands"),
        (
            Before::Away,
            &[],
            "unreachable",
            69,
            "unreachable",
            "unreachable",
        ),
        (Before::NodeEnds, &[], "absent", 75, "absent", "absent"),
        (Before::StoppedThere, &["--no-derp"], "over", 78, "over", ""),
        (Before::StoppedHere, &[], "over", 78, "", ""),
    ];
    for (before, more, state, code, at_relay, at_derp) in rows {
        let up = |way, up| fronts.rig.cut(way).set(up);
        match before {
            Before::Nothing => {}
            Before::Full => fronts.rig.relay(relay).says_sessions = Some(64),
            Before::RelayAway => up(relay, State::Refused),
            Before::Away => {
                up(relay, State::Refused);
                up(derp, State::Refused);
            }
            Before::NodeEnds => {
                let mut node = node.take().unwrap();
                // SAFETY: a signal to a child of this test.
                unsafe { libc::kill(node.id().unwrap() as i32, libc::SIGTERM) };
                timeout(HANG, node.wait()).await.unwrap().unwrap();
                fronts.rig.forgets(relay).await;
            }
            Before::StoppedThere => fronts.rig.stop_pair(relay),
            Before::StoppedHere => {
                up(relay, State::Refused);
                let (code, _, said) = run(fronts.podnet("node", &["stop", NAME])).await;
                assert_eq!(code, Some(69), "the relay is away: {said}");
            }
        }
        // The operator's file, then the files of the node. A stop on the host of
        // the node is known there alone.
        let mine: &[&str] = &["status", NAME];
        let ends = match before {
            Before::StoppedHere => &[("node", mine)][..],
            _ => &[("operator", &by_file[..]), ("node", mine)],
        };
        for (home, words) in ends {
            let row = format!("{before:?} {more:?} at {home}");
            let sockets = || fronts.rig.relay(relay).operator_sockets;
            let taken = sockets();
            let args = [words, more, &["--json"]].concat();
            let (exit, out, said) = run(fronts.podnet(home, &args)).await;
            assert_eq!(exit, Some(code), "{row}: {out}{said}");
            let doc: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{row}: {e}"));
            crate::schema::check("relay-status", &doc);
            assert_eq!(doc["state"], state, "{row}: {doc}");
            assert_eq!(doc["exit"], code, "{row}: {doc}");
            assert_eq!(doc["name"], NAME, "{row}: {doc}");
            assert_eq!(doc["reason"].is_null(), code == 0, "{row}: {doc}");
            let of = |way: &str| {
                let ways = doc["ways"].as_array().unwrap();
                let way = ways.iter().find(|one| one["way"] == way);
                way.map_or("", |way| way["state"].as_str().unwrap())
            };
            assert_eq!(
                (of("relay"), of("derp")),
                (at_relay, at_derp),
                "{row}: {doc}"
            );
            // The question takes no session of the pair.
            assert_eq!(sockets(), taken, "{row}");
            assert_eq!(fronts.rig.connections(), 0, "{row}");

            let args = [words, more].concat();
            let (exit, out, _) = run(fronts.podnet(home, &args)).await;
            assert_eq!(exit, Some(code), "{row}: {out}");
            assert!(
                out.starts_with(&format!("{NAME}: {state}\n")),
                "{row}: {out}"
            );
        }
        fronts.rig.relay(relay).says_sessions = None;
        up(relay, State::Up);
        up(derp, State::Up);
    }
}

/// The pair that a question names is not there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_state_of_no_pair_has_the_codes_of_relay_connect() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let missing = fronts.dir.path().join("none.json").display().to_string();
    for (args, code) in [
        (&["status", "--pair-file", &missing][..], 66),
        (&["status", "nosuchpair"], 69),
        (&["status"], 69),
        (&["status", "../x"], 64),
        (&["status", NAME, "--no-relay", "--no-derp"], 64),
    ] {
        let (exit, out, said) = run(fronts.podnet("operator", args)).await;
        assert_eq!(exit, Some(code), "{args:?}: {out}{said}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
}
