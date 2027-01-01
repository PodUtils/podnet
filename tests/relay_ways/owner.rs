//! A program that owns a node or a listener: its ready file, its end with the
//! program, the end of the pair in each state that a program reads (T-1036).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::process::Command;
use tokio::time::{timeout, Instant};

use crate::binary::Fronts;
use crate::rig::{Way, HANG};
use crate::{schema, test_host, NAME};

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn read(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn now_ms() -> u64 {
    std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64
}

/// A pair of `fronts`, with both ways or with the relay alone, and its operator file.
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

fn in_node(fronts: &Fronts, name: &str) -> PathBuf {
    fronts.dir.path().join("node").join(name)
}

/// The node renews its pair. The new end is in the ready file, in `ps --json`, in
/// `relay status --json` and in a line of the node, for each kind of pair.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_renewal_is_in_each_state_of_the_node() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    for several in [true, false] {
        let fronts = Fronts::new().await;
        pair(&fronts, several).await;
        // A pair that ends soon: `pod-relay` renews it at half of its life.
        let stored = in_node(&fronts, &format!("relay/pair-{NAME}.json"));
        let mut doc = read(&stored).unwrap();
        let old = now_ms() + 6000;
        doc["expires"] = old.into();
        std::fs::remove_file(&stored).unwrap();
        test_host::write_private(&stored, doc.to_string()).unwrap();
        fronts.rig.relay(Way::First).life = Some(3_600_000);

        let ready = in_node(&fronts, "ready.json");
        let to = fronts.rig.target.to_string();
        let args = [
            &["node", NAME, "--to", &to, "--json", "--name", "mine"][..],
            &["--ready-file", ready.to_str().unwrap()],
        ]
        .concat();
        let mut cmd = fronts.podnet("node", &args);
        let mut node = cmd.stderr(Stdio::inherit()).spawn().unwrap();
        let mut lines = BufReader::new(node.stdout.take().unwrap()).lines();
        let mut events = Vec::new();
        while events.len() < 2 {
            let line = timeout(HANG, lines.next_line()).await.expect("no line");
            let doc: Value = serde_json::from_str(&line.unwrap().unwrap()).unwrap();
            schema::check("relay-ready", &doc);
            if events.is_empty() {
                // The file is there when the line comes.
                assert_eq!(read(&ready).unwrap()["seq"], 1, "several {several}");
            }
            events.push(doc);
        }
        let end = |doc: &Value| doc["expires"].as_u64().unwrap();
        let (first, second) = (&events[0], &events[1]);
        assert_eq!(first["event"], "ready", "{first}");
        assert_eq!(end(first), old, "{first}");
        assert!(first["renewed_at"].is_null(), "{first}");
        assert_eq!(second["event"], "renewed", "{second}");
        assert!(end(second) > old + 1_000_000, "{second}");
        let new = (end(second), second["renewed_at"].as_u64().unwrap());

        let of = |doc: &Value| (end(doc), doc["renewed_at"].as_u64().unwrap_or_default());
        until("the ready file", || {
            read(&ready).is_some_and(|doc| of(&doc) == new)
        })
        .await;
        let doc = read(&ready).unwrap();
        schema::check("relay-ready", &doc);
        assert_eq!(doc["pid"], node.id().unwrap(), "{doc}");
        assert_eq!(doc.get("ways").is_some(), several, "{doc}");

        let status = fronts.json("node", &["status", NAME, "--json"]).await;
        schema::check("relay-status", &status);
        assert_eq!(of(&status), new, "{status}");
        assert!(status["expires_in"].as_u64().unwrap() > 3000, "{status}");
        assert_eq!(status["node"]["pid"], node.id().unwrap(), "{status}");
        assert_eq!(status["node"]["places"], 64, "{status}");

        let home = fronts.dir.path().join("node");
        let ps = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["ps", "--json"])
            .env("PODNET_STATE_DIR", &home)
            .env("PODNET_RUN_DIR", &home)
            .output();
        let ps = timeout(HANG, ps).await.unwrap().unwrap();
        let ps: Value = serde_json::from_slice(&ps.stdout).unwrap();
        let mine = &ps["instances"][0];
        assert_eq!(mine["name"], "mine", "{ps}");
        assert_eq!(of(mine), new, "{ps}");
        assert!(mine["expires_in"].as_u64().unwrap() > 3000, "{ps}");

        // SAFETY: a signal to a child of this test.
        unsafe { libc::kill(node.id().unwrap() as i32, libc::SIGTERM) };
        timeout(HANG, node.wait()).await.unwrap().unwrap();
        assert!(!ready.exists(), "the ready file goes at the end");
        let state = in_node(&fronts, &format!("relay/node-{NAME}.state"));
        assert!(!state.exists(), "the state goes at the end");
    }
}

/// How the owner of a command goes.
#[derive(Clone, Copy, Debug)]
enum Goes {
    /// SIGKILL of the parent process.
    Killed,
    /// The end of the pipe that the owner holds.
    ClosesPipe,
}

/// A node and a listener end with their owner, and their ready file goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_ends_with_its_owner() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, true).await;
    let node = ["node", NAME, "--to", "127.0.0.1:9"];
    let listen = [
        "connect",
        "--pair-file",
        &file,
        "--listen",
        "tcp://127.0.0.1:0",
    ];
    for (args, goes) in [
        (&node[..], Goes::Killed),
        (&node, Goes::ClosesPipe),
        (&listen, Goes::Killed),
        (&listen, Goes::ClosesPipe),
    ] {
        let row = format!("{} {goes:?}", args[0]);
        let ready = in_node(&fronts, "owned.json");
        let how = match goes {
            Goes::Killed => "--exit-with-parent",
            Goes::ClosesPipe => "--exit-on-eof=0",
        };
        let args = [args, &["--ready-file", ready.to_str().unwrap(), how]].concat();
        let own = fronts.podnet("node", &args);
        let own = own.as_std();
        // The shell is the owner. It waits, and does not become podnet.
        let mut shell = Command::new("sh");
        shell
            .args(["-c", "\"$0\" \"$@\" <&3 & exec 3<&-; wait"])
            .arg(own.get_program())
            .args(own.get_args())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (key, value) in own.get_envs() {
            match value {
                Some(value) => shell.env(key, value),
                None => shell.env_remove(key),
            };
        }
        // A shell gives a background command /dev/null as its input: fd 3 is ours.
        // SAFETY: dup2 of the open stdin of the child, before its exec.
        unsafe {
            shell.pre_exec(|| match libc::dup2(0, 3) {
                3 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            })
        };
        let mut owner = shell.spawn().unwrap();
        until(&row, || read(&ready).is_some()).await;
        let doc = read(&ready).unwrap();
        schema::check("relay-ready", &doc);
        let pid = doc["pid"].as_i64().unwrap() as i32;
        let start = Instant::now();
        // SAFETY: a question about a process of this test.
        let runs = || unsafe { libc::kill(pid, 0) } == 0 && !is_zombie(pid);
        assert!(runs(), "{row}");
        match goes {
            Goes::Killed => owner.start_kill().unwrap(),
            Goes::ClosesPipe => drop(owner.stdin.take()),
        }
        until(&row, || !runs()).await;
        let took = start.elapsed();
        assert!(took < Duration::from_secs(8), "{row}: {took:?}");
        assert!(!ready.exists(), "{row}: the ready file goes at the end");
    }
}

fn is_zombie(pid: i32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let state = stat.rsplit(')').next().unwrap_or_default().trim_start();
    state.starts_with('Z')
}

/// Options that cannot work end the command before it dials.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_owner_that_cannot_be_watched_is_an_error() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let file = pair(&fronts, true).await;
    let taken = in_node(&fronts, "taken");
    std::fs::create_dir(&taken).unwrap();
    let taken = taken.to_str().unwrap();
    let node = ["node", NAME, "--to", "127.0.0.1:9"];
    let connect = ["connect", "--pair-file", &file];
    for (args, more, code) in [
        (&node[..], &["--exit-with-parent=1"][..], 69),
        (&node, &["--exit-on-eof", "99"], 64),
        (&node, &["--ready-file", taken], 78),
        (&node, &["--exit-with-parent", "--detach"], 64),
        (&node, &["--log-max", "64k"], 64),
        (&node, &["--log-max", "1", "--detach"], 64),
        (&connect, &["--ready-file", "/x"], 64),
        (&connect, &["--exit-on-eof", "0"], 64),
    ] {
        let mut cmd = fronts.podnet("node", &[args, more].concat());
        let out = timeout(HANG, cmd.stdin(Stdio::null()).output()).await;
        let out = out.unwrap().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{more:?}: {said}");
    }
}

/// `--log-max`: the log of an instance is cut at the size of the user.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_log_of_an_instance_has_the_limit_of_the_user() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    pair(&fronts, true).await;
    let args = [
        &["node", NAME, "--to", "127.0.0.1:9", "--detach"][..],
        &["--name", "logs", "--log-max", "8k"],
    ]
    .concat();
    let doc = fronts.json("node", &args).await;
    schema::check("relay-ready", &doc);
    let log = PathBuf::from(doc["log"].as_str().unwrap());
    let mut file = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    std::io::Write::write_all(&mut file, &[b'x'; 9000]).unwrap();
    let old = log.with_extension("log.1");
    until("the log is cut", || {
        old.exists() && std::fs::metadata(&log).unwrap().len() < 8192
    })
    .await;
    assert!(std::fs::metadata(&old).unwrap().len() > 9000);
    let home = fronts.dir.path().join("node");
    let stop = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["stop", "logs"])
        .env("PODNET_STATE_DIR", &home)
        .env("PODNET_RUN_DIR", &home)
        .output();
    let stop = timeout(HANG, stop).await.unwrap().unwrap();
    assert!(stop.status.success(), "{stop:?}");
}
