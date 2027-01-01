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

/// The input of a command with [`SENT`] and its end in it, and the caller's copy of it.
fn ended_input(socket: bool) -> (std::fs::File, Stdio) {
    let own = if socket {
        let (mut caller, own) = UnixStream::pair().unwrap();
        caller.write_all(SENT).unwrap();
        caller.shutdown(Shutdown::Write).unwrap();
        OwnedFd::from(own)
    } else {
        let (own, mut caller) = std::io::pipe().unwrap();
        caller.write_all(SENT).unwrap();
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
            assert_eq!(all, SENT);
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
        for (target, to, code, answer) in [
            ("echo", echo.as_str(), 0, SENT),
            ("silent", silent.as_str(), 0, b""),
            ("refused", "127.0.0.1:9", 69, b""),
        ] {
            let mut cmd = fronts.podnet("node", &["node", NAME, "--to", to, "--json"]);
            let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
            ready(&mut node).await;
            for socket in [false, true] {
                let row = format!("several {several}, {target}, socket {socket}");
                let (mut next, input) = ended_input(socket);
                let args = ["connect", "--pair-file", &file, "--wait", "0"];
                let mut cmd = fronts.podnet("operator", &args);
                let out = timeout(HANG, cmd.stdin(input).output()).await;
                let out = out.unwrap_or_else(|_| panic!("{row}: no end")).unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(code), "{row}: {said}");
                assert_eq!(out.stdout, answer, "{row}: {said}");
                let mut left = Vec::new();
                next.read_to_end(&mut left).unwrap();
                let want = if code == 0 { b"" } else { SENT };
                assert_eq!(left, want, "{row}: {said}");
            }
            node.kill().await.unwrap();
            fronts.rig.forgets(Way::First).await;
        }
    }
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
