//! The life of `podnet route` with the binary, part two: `--start-timeout`,
//! `--check-bind` on a router that runs, the identity of the process, and
//! the change of version with v0.4.0-beta.27 (`PODNET_STOCK_BIN`).

#[path = "route_life_kit/block_host.rs"]
mod block_host;
mod route_life_kit;
#[path = "route_life_kit/rule_opens.rs"]
mod rule_opens;
mod test_host;

use std::process::Stdio;
use std::time::{Duration, Instant};

use route_life_kit::*;
use serde_json::Value;

/// A file whose TURN network never answers (a UDP socket that reads
/// nothing), with the account that the network needs.
fn stalled(dir: &std::path::Path, port: u16) -> (std::path::PathBuf, std::net::UdpSocket) {
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let at = silent.local_addr().unwrap().port();
    let d = dir.display();
    let file = dir.join("stall.yml");
    std::fs::write(
        &file,
        format!(
            "networks:\n  a: turn://127.0.0.1:{at}\ncontrol: unix:{d}/podnet-route.ctl\nguests:\n  - wire: unix-eth:{d}/net.sock\n    net: 192.168.127.0/24\n    via: a\n    publish:\n      - 127.0.0.1:{port}=192.168.127.2:22\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("turn.pw"), "pw").unwrap();
    (file, silent)
}

fn turn(cmd: &mut std::process::Command, dir: &std::path::Path) {
    cmd.env("PODNET_TURN_USER", "u")
        .env("PODNET_TURN_PASSWORD_FILE", dir.join("turn.pw"));
}

/// `--start-timeout 1` ends a start whose network does not come up with
/// exit 75 at the stage `network`: the port is free, no wire and no ready
/// file stay, and a new start works at once. SIGTERM during the start is a
/// clean stop. With `--detach`, the first deadline wins: 75 from the
/// child, 124 from `--ready-timeout`, and the child ends.
#[test]
fn the_start_deadline_ends_a_stalled_start() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    let (file, _silent) = stalled(dir.path(), port);
    let f = file.to_str().unwrap();
    let ready = dir.path().join("ready.json");
    let r = ready.to_str().unwrap();
    let at = Instant::now();
    let mut cmd = route(
        dir.path(),
        &["--config", f, "--ready-file", r, "--start-timeout", "1"],
    );
    turn(&mut cmd, dir.path());
    let out = cmd.output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(75), "{err}");
    assert!(at.elapsed() < Duration::from_secs(5), "{:?}", at.elapsed());
    assert!(
        err.contains("stage=network") && err.contains("reason=deadline"),
        "{err}"
    );
    std::net::TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
    assert!(!ready.exists() && !dir.path().join("net.sock").exists());
    // SIGTERM during the start.
    let mut cmd = route(dir.path(), &["--config", f]);
    turn(&mut cmd, dir.path());
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
    // The start bound its published port before its network (its
    // signals are taken from then on).
    let end = Instant::now() + Duration::from_secs(20);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(term(&mut child), Some(0));
    assert!(!dir.path().join("net.sock").exists());
    // The detached deadlines, in both orders.
    for (start, wait, code) in [("1", "30", 75), ("30", "2", 124)] {
        let mut cmd = route(
            dir.path(),
            &[
                "--config",
                f,
                "--detach",
                "--name",
                "st",
                "--no-restart",
                "--start-timeout",
                start,
                "--ready-timeout",
                wait,
            ],
        );
        turn(&mut cmd, dir.path());
        let out = cmd.output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty());
    }
    // Each child ended: the paths are free, a new start works at once and
    // runs past its own deadline.
    // The digest of a large test program takes its time on a slow host:
    // the deadline is twice that time, and 2 s more.
    let hash = Instant::now();
    podnet::router::life::ready::sha256_of(std::path::Path::new(BIN)).unwrap();
    let limit = hash.elapsed() * 2 + Duration::from_secs(2);
    let good = fixture(dir.path(), "toolkit-out.yml", port);
    let at = Instant::now();
    let secs = limit.as_secs().to_string();
    let mut child = spawn(
        dir.path(),
        &good,
        &dir.path().join("g.err"),
        &["--start-timeout", &secs],
    );
    wait_doc_of(&ready, child.id(), 60);
    std::thread::sleep(
        Duration::from_secs(limit.as_secs()).saturating_sub(at.elapsed())
            + Duration::from_millis(500),
    );
    assert!(
        child.try_wait().unwrap().is_none(),
        "it runs past the deadline"
    );
    assert_eq!(term(&mut child), Some(0));
}

/// `--check` on the file of a router that runs exits 0. `--check-bind`
/// exits 69 and names the busy endpoints, with no change to the wire, its
/// peer or the published port. After the stop, the published port is
/// free and the socket files that stay are stale and free (the check reads
/// `/proc/net/unix` and does not connect); the start removes them and binds
/// the same endpoints at once.
#[test]
fn the_checks_leave_a_running_router_alone() {
    use std::os::unix::fs::MetadataExt as _;
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    let file = fixture(dir.path(), "toolkit-out.yml", port);
    let f = file.to_str().unwrap();
    let mut child = spawn(dir.path(), &file, &dir.path().join("a.err"), &[]);
    wait_doc(&dir.path().join("ready.json"), 30);
    let wire = dir.path().join("net.sock");
    let _peer = podnet::router::guest::wire::connect_seqpacket(&wire).unwrap();
    let ctl = dir.path().join("podnet-route.ctl");
    let end = Instant::now() + Duration::from_secs(5);
    while status(&ctl)["guests"][0]["peer_changes"] != 1 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let inode = std::fs::metadata(&wire).unwrap().ino();
    let out = route(dir.path(), &["--config", f, "--check"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    // Modes that do not go together: a usage fault, no check.
    let out = route(
        dir.path(),
        &["--config", f, "--check-bind", "--export", "mwan-json"],
    )
    .output()
    .unwrap();
    assert_eq!(out.status.code(), Some(64));
    let out = route(dir.path(), &["--config", f, "--check-bind"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(69), "{text}");
    for busy in [
        "check-bind wire",
        "check-bind control",
        "check-bind publish",
    ] {
        let line = text.lines().find(|l| l.contains(busy)).unwrap_or_default();
        assert!(line.contains(": busy:"), "{busy}: {text}");
    }
    assert_eq!(std::fs::metadata(&wire).unwrap().ino(), inode);
    let now = status(&ctl);
    assert_eq!(now["guests"][0]["peer_changes"], 1);
    assert_eq!(now["guests"][0]["peer"], "connected");
    std::net::TcpStream::connect(("127.0.0.1", port)).expect("still bound");
    assert_eq!(term(&mut child), Some(0));
    let out = route(dir.path(), &["--config", f, "--check-bind"])
        .output()
        .unwrap();
    // After the stop the socket files stay, stale: each is free (E44
    // item 5: `/proc/net/unix` lists no socket of them), as the start
    // takes them.
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(!text.contains(": busy:"), "{text}");
    assert!(wire.exists(), "the check removes nothing");
    let mut child = spawn(dir.path(), &file, &dir.path().join("b.err"), &[]);
    wait_doc_of(&dir.path().join("ready.json"), child.id(), 30);
    assert_eq!(term(&mut child), Some(0));
}

/// T-981: in a network namespace whose loopback is down, a bind of 127.0.0.1
/// passes and no client connects. The start of a TCP door there fails with 69,
/// and `--check-bind` says busy. A unix door starts.
#[test]
fn a_tcp_door_that_no_client_reaches_does_not_start() {
    use std::os::unix::process::CommandExt as _;
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let command = |listen: &str, last: &[&str]| {
        let file = dir.path().join("r.yml");
        let text = format!("networks:\n  a: direct\ndoors:\n  - listen: {listen}\n    via: a\n");
        let text = if listen == "publish" {
            format!("networks:\n  a: direct\nguests:\n  - wire: unix:{}/g\n    net: 10.0.0.0/24\n    via: a\n    publish:\n      - 127.0.0.1:0=10.0.0.2:22\n",dir.path().display())
        } else {
            text
        };
        let control = dir.path().join("ctl");
        std::fs::write(
            &file,
            format!("{text}control: unix:{}\n", control.display()),
        )
        .unwrap();
        let mut args = vec!["--config", file.to_str().unwrap()];
        args.extend_from_slice(last);
        let mut cmd = route(dir.path(), &args);
        // SAFETY: one system call between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::unshare(libc::CLONE_NEWNET) == 0
                    || libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNET) == 0
                {
                    return Ok(());
                }
                Err(std::io::Error::last_os_error())
            });
        }
        cmd
    };
    let run = |listen: &str, args: &[&str]| command(listen, args).output();
    let out = match run("127.0.0.1:0", &["--run-for", "1"]) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("skipping, no network namespace here: {e}");
            return;
        }
    };
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(69), "{err}");
    assert!(
        err.contains("stage=door") && err.contains("no client can reach the listener"),
        "{err}"
    );
    let out = run("127.0.0.1:1080", &["--check-bind"]).unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(69), "{text}");
    assert!(text.contains("tcp:127.0.0.1:1080: busy:"), "{text}");
    for last in [&["--check-bind"][..], &["--run-for", "1"][..]] {
        let out = run("publish", last).unwrap();
        assert_eq!(out.status.code(), Some(69), "{out:?}");
    }
    let unix = format!("unix:{}", dir.path().join("d.sock").display());
    let out = run(&unix, &["--run-for", "1"]).unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ready = dir.path().join("ready.json");
    let child = command(&unix, &["--ready-file", ready.to_str().unwrap()])
        .spawn()
        .map(KillOnDrop)
        .unwrap();
    wait_doc_of(&ready, child.id(), 30);
    let control = format!("unix:{}", dir.path().join("ctl").display());
    let guest = serde_json::json!({
        "wire": format!("unix:{}", dir.path().join("guest").display()),
        "net": "10.0.0.0/24", "via": "a", "publish": ["127.0.0.1:0=10.0.0.2:22"]
    });
    let out = route(
        dir.path(),
        &["--control", &control, "--add-guest", &guest.to_string()],
    )
    .output()
    .unwrap();
    assert_eq!(out.status.code(), Some(64), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("no client can reach the listener"));
}

/// T-985: the optional network `process` with a proxy in `HTTPS_PROXY` is up
/// only after the proxy gave an answer. A proxy that refuses the target lives.
/// With no proxy, or with the target in `NO_PROXY`, the network is up at once.
#[test]
fn an_optional_process_network_needs_a_proxy_that_answers() {
    use std::io::{Read as _, Write as _};
    test_host::need_loopback!();
    // Nobody serves this port.
    let dead = "http://127.0.0.1:1".to_string();
    let refuses = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let lives = format!("http://{}", refuses.local_addr().unwrap());
    std::thread::spawn(move || {
        for client in refuses.incoming().flatten() {
            let mut client = client;
            let _ = client.read(&mut [0u8; 1024]);
            let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
        }
    });
    for (what, proxy, no_proxy, want) in [
        ("dead", Some(&dead), None, "down"),
        ("lives", Some(&lives), None, "up"),
        ("not for the target", Some(&dead), Some("192.0.2.1"), "up"),
        ("none", None, None, "up"),
    ] {
        let dir = test_host::private_dir().unwrap();
        let ctl = dir.path().join("r.ctl");
        let file = dir.path().join("r.yml");
        let text = format!(
            "networks:\n  home: direct\n  out: process\noptional:\n  out: home\ncontrol: unix:{}\nhealth:\n  target: 192.0.2.1:443\ndoors:\n  - listen: unix:{}\n    via: out\n",
            ctl.display(),
            dir.path().join("d.sock").display()
        );
        std::fs::write(&file, text).unwrap();
        let mut cmd = route(dir.path(), &["--config", file.to_str().unwrap()]);
        for name in [
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
            "NO_PROXY",
            "no_proxy",
            "PODNET_PROXY",
        ] {
            cmd.env_remove(name);
        }
        cmd.envs(proxy.map(|url| ("HTTPS_PROXY", url)))
            .envs(no_proxy.map(|list| ("NO_PROXY", list)))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = KillOnDrop(cmd.spawn().unwrap());
        let end = Instant::now() + Duration::from_secs(20);
        let row = loop {
            assert!(Instant::now() < end, "{what}: no state");
            std::thread::sleep(Duration::from_millis(50));
            if !ctl.exists() {
                continue;
            }
            let now = status(&ctl);
            let rows = now["networks"].as_array().cloned().unwrap_or_default();
            match rows.into_iter().find(|r| r["name"] == "out") {
                Some(row) if row["state"] != "starting" => break row,
                _ => {}
            }
        };
        assert_eq!(row["state"], want, "{what}: {row}");
        assert_eq!(row["fallback_in_use"], want == "down", "{what}: {row}");
        assert_eq!(term(&mut child), Some(0), "{what}");
    }
}

/// The ready file, the record of `--name` and the document of `--detach`
/// name the same process. A new file at the path of the program does not
/// change the digest. After SIGKILL, the identity of the old file does not
/// match.
#[test]
fn the_identity_names_the_process_that_runs() {
    use podnet::router::life::ready::{matches, sha256_of};
    use std::os::unix::fs::PermissionsExt as _;
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let program = dir.path().join("podnet-copy");
    std::fs::copy(BIN, &program).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let digest = sha256_of(&program).unwrap();
    let file = fixture(dir.path(), "toolkit-out.yml", free_port());
    let ready = dir.path().join("ready.json");
    let mut child = std::process::Command::new(&program)
        .args([
            "route",
            "--config",
            file.to_str().unwrap(),
            "--ready-file",
            ready.to_str().unwrap(),
            "--name",
            "nm",
        ])
        .env("PODNET_RUN_DIR", dir.path().join("run"))
        .env_remove("PODNET_ERROR_PROGRAM")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
    let doc = wait_doc(&ready, 30);
    assert_eq!(doc["pid"], child.id());
    assert_eq!(doc["exe_sha256"], digest.as_str());
    assert!(matches(&doc));
    // The record follows the ready file.
    let end = Instant::now() + Duration::from_secs(10);
    let record = loop {
        let text = std::fs::read_to_string(dir.path().join("run/nm.json")).unwrap_or_default();
        let record: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if record["state"] == "ready" || Instant::now() > end {
            break record;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    for key in ["pid", "start_ticks", "boot_id", "exe_sha256"] {
        assert_eq!(record["ready"]["identity"][key], doc[key], "{key}");
    }
    // A new program at the path; a change makes a new ready file.
    let next = dir.path().join("next");
    std::fs::write(&next, b"another program").unwrap();
    std::fs::rename(&next, &program).unwrap();
    let ctl = format!("unix:{}", dir.path().join("podnet-route.ctl").display());
    let out = route(
        dir.path(),
        &["--control", &ctl, "--add-network", "x=direct"],
    )
    .output()
    .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let end = Instant::now() + Duration::from_secs(5);
    let mut again = doc.clone();
    while again["seq"] == doc["seq"] && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
        again = wait_doc(&ready, 5);
    }
    assert!(again["seq"].as_u64() > doc["seq"].as_u64(), "{again}");
    assert_eq!(again["exe_sha256"], digest.as_str());
    let _ = child.kill();
    let _ = child.wait();
    assert!(!matches(&again), "the process ended");
    // --detach prints the same identity as its ready file.
    let r2 = dir.path().join("r2.json");
    let out = route(
        dir.path(),
        &[
            "--config",
            file.to_str().unwrap(),
            "--ready-file",
            r2.to_str().unwrap(),
            "--detach",
            "--name",
            "dd",
            "--no-restart",
        ],
    )
    .output()
    .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let detached: Value = serde_json::from_slice(&out.stdout).unwrap();
    let doc = wait_doc(&r2, 10);
    assert_eq!(detached["identity"]["pid"], doc["pid"]);
    assert_eq!(detached["identity"]["start_ticks"], doc["start_ticks"]);
    assert_eq!(detached["pid"], doc["pid"]);
    let _ = std::process::Command::new(BIN)
        .args(["stop", "dd"])
        .env("PODNET_RUN_DIR", dir.path().join("run"))
        .output();
}

/// With `PODNET_STOCK_BIN` (a podnet v0.4.0-beta.27): the ToolKit file runs
/// on this version, then on beta.27, then on this version again, on the
/// same paths and state, with each process ended first. A router of
/// beta.27 that runs (with a peer) refuses this version at its published
/// port, also with `--replace`, and its peer stays. The sockets that
/// beta.27 leaves go at the next start.
#[test]
fn versions_hand_over_on_the_same_paths() {
    test_host::need_loopback!();
    let Some(stock) = std::env::var_os("PODNET_STOCK_BIN") else {
        eprintln!("skip: set PODNET_STOCK_BIN to a podnet v0.4.0-beta.27");
        return;
    };
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    let file = fixture(dir.path(), "toolkit-out.yml", port);
    let f = file.to_str().unwrap();
    let ctl = dir.path().join("podnet-route.ctl");
    let ready = dir.path().join("ready.json");
    let stock_run = |err: &str| {
        std::process::Command::new(&stock)
            .args(["route", "--config", f])
            .env_remove("PODNET_ERROR_PROGRAM")
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(dir.path().join(err)).unwrap())
            .spawn()
            .map(KillOnDrop)
            .unwrap()
    };
    let wait_ctl = || {
        let end = Instant::now() + Duration::from_secs(30);
        while status(&ctl).is_null() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!status(&ctl).is_null(), "the router answers");
    };
    let mut ours = spawn(dir.path(), &file, &dir.path().join("1.err"), &[]);
    wait_doc_of(&ready, ours.id(), 30);
    assert_eq!(term(&mut ours), Some(0));
    let mut old = stock_run("2.err");
    wait_ctl();
    let _peer =
        podnet::router::guest::wire::connect_seqpacket(&dir.path().join("net.sock")).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let replace = ["--detach", "--name", "rp", "--replace", "--no-restart"];
    for extra in [&[][..], &replace[..]] {
        let mut args = vec!["--config", f];
        args.extend_from_slice(extra);
        let out = route(dir.path(), &args).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(69), "{err}");
        assert!(err.contains("stage=publish"), "{err}");
    }
    assert!(!status(&ctl).is_null(), "beta.27 still serves");
    assert_eq!(term(&mut old), Some(0));
    let log = std::fs::read_to_string(dir.path().join("2.err")).unwrap();
    assert!(!log.contains("new peer"), "{log}");
    // beta.27 leaves its sockets: this version removes them (no process
    // answers on them).
    assert!(dir.path().join("net.sock").exists());
    let mut ours = spawn(dir.path(), &file, &dir.path().join("3.err"), &[]);
    let doc = wait_doc_of(&ready, ours.id(), 30);
    assert_eq!(doc["guests"][0]["publish_listeners"][0]["bound"], true);
    assert_eq!(term(&mut ours), Some(0));
}

/// E37: the file is read once. A FIFO gives its text one time: the check
/// passes and does not wait for a second writer.
#[test]
fn the_config_file_is_read_once() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let text =
        std::fs::read_to_string(fixture(dir.path(), "toolkit-out.yml", free_port())).unwrap();
    let fifo = dir.path().join("fifo.yml");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    // SAFETY: mkfifo with a valid path and a mode.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let to = fifo.clone();
    // One writer: it opens the FIFO, writes the text once and closes it.
    std::thread::spawn(move || std::fs::write(to, text));
    let mut child = route(dir.path(), &["--config", fifo.to_str().unwrap(), "--check"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            Instant::now() < end,
            "the check waits for a second read of the FIFO"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut err = String::new();
    std::io::Read::read_to_string(child.0.stderr.as_mut().unwrap(), &mut err).unwrap();
    assert_eq!(status.code(), Some(0), "{err}");
}

/// E39 item 2: a write of the ready file that does not end after the
/// commit point holds the start. The watchdog of the start ends the
/// process by the deadline and 3 s, with the one line of the failure
/// (exit 75), and no ready file has its name.
#[test]
fn the_watchdog_ends_a_stuck_start() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    for file_log in [true, false] {
        let log = dir.path().join("watch.log");
        let file = fixture(dir.path(), "toolkit-out.yml", free_port());
        let ready = dir.path().join("ready.json");
        // The digest of a large test program takes time on a slow host: the
        // deadline is long enough for the steps, so the stall is the wait.
        let timeout = 10;
        let at = Instant::now();
        let out = route(
            dir.path(),
            &[
                "--config",
                file.to_str().unwrap(),
                "--ready-file",
                ready.to_str().unwrap(),
                "--start-timeout",
                &timeout.to_string(),
            ],
        )
        .env("PODNET_TEST_READY_STALL_MS", "600000")
        .stdout(Stdio::null())
        .stderr(if file_log {
            Stdio::from(std::fs::File::create(&log).unwrap())
        } else {
            Stdio::piped()
        })
        .output()
        .unwrap();
        let took = at.elapsed();
        let err = if file_log {
            std::fs::read_to_string(log).unwrap()
        } else {
            String::from_utf8_lossy(&out.stderr).into_owned()
        };
        assert_eq!(out.status.code(), Some(75), "{err}");
        assert!(
            took < Duration::from_secs(timeout + 3) + Duration::from_millis(500),
            "{took:?}"
        );
        assert_eq!(err.matches("route start failed").count(), 1, "{err}");
        assert!(
            err.contains("stage=ready") && err.contains("reason=deadline"),
            "{err}"
        );
        assert!(!ready.exists());
    }
}

/// E42 item 4: a stop signal while a start waits after its commit point
/// ends the process with exit 0 at the first of the deadline + 2 s and the
/// stop + 2 s: a stop before the deadline, and a stop 1 s after it. Each
/// row waits until the writer of the ready file holds its temporary file
/// (the commit point comes just after it), so the watchdog ends the
/// process, not the deadline of the steps (a slow digest of the test
/// program).
#[test]
fn a_stop_during_a_stuck_start_exits_0() {
    test_host::need_loopback!();
    let timeout = 20u64;
    for late_stop in [false, true] {
        let dir = test_host::private_dir().unwrap();
        let port = free_port();
        let file = fixture(dir.path(), "toolkit-out.yml", port);
        let ready = dir.path().join("ready.json");
        let spawned = Instant::now();
        let mut child = route(
            dir.path(),
            &[
                "--config",
                file.to_str().unwrap(),
                "--ready-file",
                ready.to_str().unwrap(),
                "--start-timeout",
                &timeout.to_string(),
            ],
        )
        .env("PODNET_TEST_READY_STALL_MS", "600000")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        // The writer holds its temporary file: the commit point.
        let limit = Instant::now() + Duration::from_secs(60);
        let temp = || {
            std::fs::read_dir(dir.path()).unwrap().flatten().any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with(".ready.json.") && name.ends_with(".tmp")
            })
        };
        while !temp() {
            assert!(Instant::now() < limit, "the writer did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        let stop_at = match late_stop {
            // The deadline starts after the parse, after the spawn: this is
            // after the deadline and before the deadline + 2 s.
            true => spawned + Duration::from_secs(timeout + 1),
            false => Instant::now() + Duration::from_millis(500),
        };
        assert!(
            Instant::now() < stop_at,
            "late={late_stop}: the commit came after the deadline"
        );
        std::thread::sleep(stop_at.saturating_duration_since(Instant::now()));
        let at = Instant::now();
        // SAFETY: kill() with the pid of the child and a signal number.
        unsafe { libc::kill(child.0.id() as i32, libc::SIGTERM) };
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                at.elapsed() < Duration::from_secs(3) + Duration::from_millis(700),
                "late={late_stop}: the process did not end"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut err = String::new();
        std::io::Read::read_to_string(child.0.stderr.as_mut().unwrap(), &mut err).unwrap();
        assert_eq!(status.code(), Some(0), "late={late_stop}: {err}");
        assert!(!ready.exists(), "late={late_stop}");
    }
}

/// E42 item 7: `--start-timeout` takes 1 to 86400 seconds; 0, 86401 and a
/// number past the clock are a usage fault (64, one line), never a panic.
#[test]
fn each_start_timeout_out_of_range_is_a_usage_fault() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let file = fixture(dir.path(), "toolkit-out.yml", free_port());
    let max = u64::MAX.to_string();
    for (value, code) in [
        ("0", 64),
        ("1", 0),
        ("86400", 0),
        ("86401", 64),
        (max.as_str(), 64),
    ] {
        let out = route(
            dir.path(),
            &[
                "--config",
                file.to_str().unwrap(),
                "--check",
                "--start-timeout",
                value,
            ],
        )
        .output()
        .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(code), "{value}: {err}");
        assert!(!err.contains("panicked"), "{value}: {err}");
    }
}
