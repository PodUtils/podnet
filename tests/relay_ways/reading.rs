//! What `relay connect` leaves in the input of its caller, when that input ends before
//! the far side answers, and the places that `--events` cannot have.

use std::io::{Read as _, Write as _};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;
use tokio::time::timeout;

use crate::binary::Fronts;
use crate::failures::ready;
use crate::hold::pair;
use crate::rig::{Way, HANG};
use crate::{test_host, NAME};

const SENT: &[u8] = b"all of it\n";
/// More than a look holds, and less than a pipe and a socket do.
const MUCH: &[u8] = &[b'm'; 50_000];

/// The input of a command with `sent` and its end in it, and the caller's copy of it.
fn ended_input(socket: bool, sent: &[u8]) -> (std::fs::File, Stdio) {
    let own = if socket {
        let (mut caller, own) = UnixStream::pair().unwrap();
        caller.write_all(sent).unwrap();
        caller.shutdown(Shutdown::Write).unwrap();
        OwnedFd::from(own)
    } else {
        let (own, mut caller) = std::io::pipe().unwrap();
        caller.write_all(sent).unwrap();
        OwnedFd::from(own)
    };
    let copy = own.try_clone().unwrap();
    (copy.into(), own.into())
}

/// A target that reads to the end and answers nothing.
async fn silent_target() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut all = Vec::new();
            socket.read_to_end(&mut all).await.unwrap();
            assert!(all == SENT || all == MUCH, "{}", all.len());
        }
    });
    addr
}

/// After an exit with 0, the next reader of the input gets nothing again. After a
/// refusal it gets each byte.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_input_that_ended_first_goes_with_its_session() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let echo = fronts.rig.target.to_string();
        let silent = silent_target().await;
        for (target, to, code) in [
            ("echo", echo.as_str(), 0),
            ("silent", silent.as_str(), 0),
            ("refused", "127.0.0.1:9", 69),
        ] {
            let mut cmd = fronts.podnet("node", &["node", NAME, "--to", to, "--json"]);
            let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
            ready(&mut node).await;
            for (socket, sent) in [(false, SENT), (true, SENT), (false, MUCH), (true, MUCH)] {
                let n = sent.len();
                let row = format!("several {several}, {target}, socket {socket}, {n}");
                let (mut next, input) = ended_input(socket, sent);
                let args = ["connect", "--pair-file", &file, "--wait", "0"];
                let mut cmd = fronts.podnet("operator", &args);
                let out = timeout(HANG, cmd.stdin(input).output()).await;
                let out = out.unwrap_or_else(|_| panic!("{row}: no end")).unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(code), "{row}: {said}");
                let answer = if target == "echo" { sent } else { b"" };
                assert!(out.stdout == answer, "{row}: {}: {said}", out.stdout.len());
                let mut left = Vec::new();
                next.read_to_end(&mut left).unwrap();
                let want = if code == 0 { b"" } else { sent };
                assert!(left == want, "{row}: {} left: {said}", left.len());
            }
            node.kill().await.unwrap();
            fronts.rig.forgets(Way::First).await;
        }
    }
}

/// A target that reads to the end, answers nothing, and says how much it got.
async fn counting_target() -> (String, tokio::sync::mpsc::Receiver<usize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (to, counts) = tokio::sync::mpsc::channel(4);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let count = tokio::io::copy(&mut socket, &mut tokio::io::sink()).await;
            to.send(count.unwrap() as usize).await.unwrap();
        }
    });
    (addr, counts)
}

/// The allow list with the key of the operator, and the fingerprint of the node.
fn keys(fronts: &Fronts) -> (String, String) {
    let key = |home: &str| {
        let home = fronts.dir.path().join(home);
        podnet::state::make_dirs(&home).unwrap();
        podnet::identity::create(&home).unwrap().fingerprint()
    };
    let allow = fronts.dir.path().join("allow");
    test_host::write_private(&allow, format!("{}\n", key("operator"))).unwrap();
    (allow.display().to_string(), key("node").to_string())
}

/// Much input for a target that says nothing: it goes with no stall, and all of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn much_input_reaches_a_silent_target_at_once() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let mut slow = Vec::new();
    for (several, seal) in [(true, false), (false, false), (false, true)] {
        let fronts = Fronts::new().await;
        let file = pair(&fronts, several).await;
        let (to, mut counts) = counting_target().await;
        let mut args = vec!["node", NAME, "--to", &to, "--json"];
        let (allow, peer) = keys(&fronts);
        if seal {
            args.extend(["--seal", "--allow", &allow]);
        }
        let mut cmd = fronts.podnet("node", &args);
        let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
        ready(&mut node).await;
        for size in [200_000, 5_000_000] {
            for kind in ["pipe", "file"] {
                let row = format!("several {several}, seal {seal}, {size}, {kind}");
                let bytes = vec![b'u'; size];
                let input = if kind == "pipe" {
                    let (own, mut caller) = std::io::pipe().unwrap();
                    std::thread::spawn(move || caller.write_all(&bytes));
                    Stdio::from(own)
                } else {
                    let mut file = tempfile::tempfile().unwrap();
                    file.write_all(&bytes).unwrap();
                    std::io::Seek::rewind(&mut file).unwrap();
                    Stdio::from(file)
                };
                let mut args = vec!["connect", "--pair-file", &file, "--wait", "0"];
                if seal {
                    args.extend(["--seal", "--peer", &peer]);
                }
                let start = std::time::Instant::now();
                let mut cmd = fronts.podnet("operator", &args);
                let out = timeout(HANG, cmd.stdin(input).output()).await;
                let out = out.unwrap_or_else(|_| panic!("{row}: no end")).unwrap();
                let took = start.elapsed();
                let said = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(0), "{row}: {said}");
                let got = timeout(HANG, counts.recv()).await;
                assert_eq!(got.expect("no end at the target"), Some(size), "{row}");
                eprintln!("{row}: {took:?}");
                if took > Duration::from_secs(8) {
                    slow.push(format!("{row}: {took:?}"));
                }
            }
        }
        node.kill().await.unwrap();
    }
    assert!(slow.is_empty(), "{slow:?}");
}

/// The events never go into the bytes of the session, or between the lines of `--json`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_events_refuse_the_descriptors_of_the_session() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, false).await;
    for (place, more, refuses) in [
        ("0", &[][..], true),
        ("1", &[], true),
        ("/dev/stdout", &[], true),
        ("/dev/fd/1", &[], true),
        ("2", &["--json"], true),
        // No node answers: the code of that cause.
        ("2", &[], false),
    ] {
        let args = [
            &["connect", "--pair-file", &file, "--wait", "0"][..],
            &["--events", place],
            more,
        ];
        let mut cmd = fronts.podnet("operator", &args.concat());
        let out = timeout(Duration::from_secs(60), cmd.stdin(Stdio::null()).output()).await;
        let out = out.expect("no end").unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        let code = if refuses { 64 } else { 75 };
        assert_eq!(out.status.code(), Some(code), "{place} {more:?}: {said}");
        assert!(out.stdout.is_empty(), "{place} {more:?}: {out:?}");
        assert!(
            !refuses || said.contains(&format!("--events {place}: ")),
            "{said}"
        );
    }
}
