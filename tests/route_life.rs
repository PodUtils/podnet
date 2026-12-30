//! The life of `podnet route` with the binary (P1 to P9): the ToolKit files
//! of v0.4.0-beta.27, the start failures, the second router, the clean
//! stop, the ready file and the notify socket. `tests/route_life_more.rs`
//! has the deadline, the checks and the versions.

mod route_life_kit;
mod test_host;

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use route_life_kit::*;
use serde_json::Value;

/// Each key of `old` is in `new`, with a value of the same JSON type.
fn same_shape(old: &Value, new: &Value, at: &str) {
    match (old, new) {
        (Value::Object(o), Value::Object(n)) => {
            for (k, v) in o {
                let next = n.get(k).unwrap_or_else(|| panic!("{at}.{k}: gone"));
                same_shape(v, next, &format!("{at}.{k}"));
            }
        }
        (Value::Array(o), Value::Array(n)) => {
            assert!(o.is_empty() || !n.is_empty(), "{at}: the list is empty now");
            for (i, (o, n)) in o.iter().zip(n).enumerate() {
                same_shape(o, n, &format!("{at}[{i}]"));
            }
        }
        // A value that was null can have a value now; a value that had a
        // type keeps it.
        (Value::Null, _) => {}
        (o, n) => assert_eq!(
            std::mem::discriminant(o),
            std::mem::discriminant(n),
            "{at}: {o} became {n}"
        ),
    }
}

/// The two ToolKit files of beta.27 pass `--check`; the file `out` runs:
/// its status keeps each key of beta.27 with its type, the ready file
/// names the process and the bound listener, and SIGTERM ends it with exit
/// 0, one line of the count, and no ready file left. The socket files stay,
/// as with beta.27.
#[test]
fn the_toolkit_files_of_beta27_run() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    for name in ["toolkit-out.yml", "toolkit-warp.yml"] {
        let file = fixture(dir.path(), name, port);
        let out = route(dir.path(), &["--config", file.to_str().unwrap(), "--check"])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let file = fixture(dir.path(), "toolkit-out.yml", port);
    let err = dir.path().join("a.err");
    let mut child = spawn(dir.path(), &file, &err, &[]);
    let ready = wait_doc(&dir.path().join("ready.json"), 30);
    assert_eq!(ready["pid"], child.id());
    assert_eq!(ready["guests"][0]["publish_listeners"][0]["bound"], true);
    assert_eq!(
        ready["guests"][0]["publish_listeners"][0]["listen"],
        format!("127.0.0.1:{port}")
    );
    std::net::TcpStream::connect(("127.0.0.1", port)).expect("bound at the ready file");
    let now = status(&dir.path().join("podnet-route.ctl"));
    let old: Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/tests/data/route_life/beta27-status.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    )
    .unwrap();
    same_shape(&old, &now, "status");
    assert!(now["guests"][0]["publish"][0].is_string());
    assert_eq!(now["pid"], child.id());
    assert_eq!(now["networks"][0]["kind"], "process");
    assert_eq!(term(&mut child), Some(0));
    let log = std::fs::read_to_string(&err).unwrap();
    assert_eq!(
        log.matches("route: stopped, released 3 listeners").count(),
        1,
        "{log}"
    );
    assert!(!dir.path().join("ready.json").exists());
    for kept in ["net.sock", "podnet-route.ctl"] {
        assert!(dir.path().join(kept).exists(), "{kept}");
    }
}

/// A file with a group, a door and a guest: each key of the status of
/// beta.27, in each list item, keeps its type.
#[test]
fn the_full_status_of_beta27_keeps_its_shape() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    let file = fixture(dir.path(), "full.yml", port);
    let mut child = spawn(dir.path(), &file, &dir.path().join("f.err"), &[]);
    wait_doc_of(&dir.path().join("ready.json"), child.id(), 30);
    let now = status(&dir.path().join("podnet-route.ctl"));
    let old: Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/tests/data/route_life/beta27-status-full.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    )
    .unwrap();
    same_shape(&old, &now, "status");
    assert_eq!(term(&mut child), Some(0));
}

/// The flags of beta.27 stay.
#[test]
fn the_flags_of_beta27_stay() {
    let help = Command::new(BIN)
        .args(["route", "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    let old = std::fs::read_to_string(format!(
        "{}/tests/data/route_life/beta27-route-flags.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    for flag in old.lines().filter(|l| !l.is_empty()) {
        assert!(
            help.match_indices(flag).any(|(i, _)| {
                let next = help[i + flag.len()..].chars().next().unwrap_or(' ');
                !(next.is_ascii_alphanumeric() || next == '-')
            }),
            "{flag}"
        );
    }
    for new in ["--ready-file", "--start-timeout", "--check-bind"] {
        assert!(help.contains(new), "{new}");
    }
}

/// Each start failure gives exactly one line with its stage and its code,
/// and no secret: a user of a proxy (in a spec and in `HTTPS_PROXY`), a
/// token of a relay URL (a tailnet socket: the unit test of the line). No
/// ready file and no new wire stay.
#[test]
fn each_start_failure_gives_one_line() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let d = dir.path().display().to_string();
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy = held.local_addr().unwrap().port();
    let ctl = dir.path().join("busy.ctl");
    let _live = std::os::unix::net::UnixListener::bind(&ctl).unwrap();
    std::fs::write(dir.path().join("file.sock"), "keep").unwrap();
    let guest = |wire: &str, via: &str, publish: u16| {
        format!(
            "guests:\n  - wire: unix-eth:{d}/{wire}\n    net: 192.168.127.0/24\n    via: {via}\n    publish:\n      - 127.0.0.1:{publish}=192.168.127.2:22\n"
        )
    };
    let free = free_port();
    let mut rows: Vec<(String, i32, &str)> = vec![
        (
            format!(
                "networks:\n  a: direct\nbogus: 1\n{}",
                guest("n.sock", "a", free)
            ),
            78,
            "config",
        ),
        (
            format!(
                "networks:\n  a: relay:https://relay.example:99999/x?token=s3cr3tTOKEN\n{}",
                guest("n.sock", "a", free)
            ),
            78,
            "config",
        ),
        (
            format!("networks:\n  a: direct\n{}", guest("n.sock", "a", busy)),
            69,
            "publish",
        ),
        (
            format!(
                "networks:\n  a: direct\ncontrol: unix:{d}/busy.ctl\n{}",
                guest("n.sock", "a", free)
            ),
            69,
            "control",
        ),
        (
            format!("networks:\n  a: direct\n{}", guest("file.sock", "a", free)),
            64,
            "wire",
        ),
        (
            format!(
                "networks:\n  a: turn://127.0.0.1:9\n{}",
                guest("n.sock", "a", free)
            ),
            69,
            "network",
        ),
        (
            format!(
                "networks:\n  a: socks5h://bob:hunter2@127.0.0.1:9\n  b: turn://127.0.0.1:9\n{}",
                guest("n.sock", "b", free)
            ),
            69,
            "network",
        ),
    ];
    // A file that does not load, with a user of a proxy in it; a tailnet
    // socket whose path names the tailnet.
    rows.push((
        "networks:\n  a: socks5h://bob:hunter2@127.0.0.1:9\n  b: [x\n".to_string(),
        78,
        "config",
    ));
    rows.push((
        format!(
            "networks:\n  a: tailscale:{d}/my-tailnet.sock\n  b: turn://127.0.0.1:9\n{}",
            guest("n.sock", "b", free)
        ),
        69,
        "network",
    ));
    if !podnet::networks::tor::ENABLED {
        rows.push((
            format!(
                "networks:\n  a: warp:tor=auto\nstate_dir: {d}/st\n{}",
                guest("n.sock", "a", free)
            ),
            78,
            "config",
        ));
    }
    for (i, (text, code, stage)) in rows.iter().enumerate() {
        let file = dir.path().join(format!("f{i}.yml"));
        std::fs::write(&file, text).unwrap();
        let ready = dir.path().join("ready.json");
        let out = route(
            dir.path(),
            &[
                "--config",
                file.to_str().unwrap(),
                "--ready-file",
                ready.to_str().unwrap(),
                "--run-for",
                "20",
            ],
        )
        .env("HTTPS_PROXY", "http://bob:hunter2@127.0.0.1:9")
        .env("PODNET_TURN_USER", "")
        .output()
        .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        let all = format!("{err}{}", String::from_utf8_lossy(&out.stdout));
        assert_eq!(out.status.code(), Some(*code), "row {i}: {err}");
        let lines: Vec<&str> = err
            .lines()
            .filter(|l| l.contains("route start failed"))
            .collect();
        assert_eq!(lines.len(), 1, "row {i}: {err}");
        assert!(
            lines[0].starts_with("podnet: route start failed: stage="),
            "row {i}: {err}"
        );
        assert!(
            lines[0].contains(&format!("stage={stage} ")),
            "row {i}: {err}"
        );
        assert!(
            lines[0].contains(&format!("exit={code}:")),
            "row {i}: {err}"
        );
        assert_eq!(err.lines().last(), Some(lines[0]), "row {i}: the last line");
        for secret in ["hunter2", "s3cr3tTOKEN", "my-tailnet"] {
            assert!(!all.contains(secret), "row {i}: {secret}: {all}");
        }
        assert!(!ready.exists(), "row {i}");
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("file.sock")).unwrap(),
        "keep"
    );
    // A detached start that fails: the parent exits with the code of the
    // child, prints no document, and the line comes once.
    let file = dir.path().join("f2.yml");
    let out = route(
        dir.path(),
        &[
            "--config",
            file.to_str().unwrap(),
            "--detach",
            "--name",
            "fails",
            "--no-restart",
        ],
    )
    .output()
    .unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(69), "{err}");
    assert!(out.stdout.is_empty(), "no detached document");
    assert_eq!(
        err.matches("route start failed: stage=publish").count(),
        1,
        "{err}"
    );
    // A detached start with a secret in its file: no secret in its output,
    // its log or its record.
    let file = dir.path().join("f1.yml");
    let out = route(
        dir.path(),
        &[
            "--config",
            file.to_str().unwrap(),
            "--detach",
            "--name",
            "sec",
            "--no-restart",
        ],
    )
    .env("HTTPS_PROXY", "http://bob:hunter2@127.0.0.1:9")
    .output()
    .unwrap();
    assert_eq!(out.status.code(), Some(78));
    let mut all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    for entry in std::fs::read_dir(dir.path().join("run"))
        .into_iter()
        .flatten()
        .flatten()
    {
        all.push_str(&std::fs::read_to_string(entry.path()).unwrap_or_default());
    }
    for secret in ["hunter2", "s3cr3tTOKEN"] {
        assert!(!all.contains(secret), "{secret}: {all}");
    }
}

/// A second router with the file of a router that runs fails at once with
/// exit 69 at its published port, before any wire, also with `--replace`;
/// the peer of the first router stays.
#[test]
fn a_second_router_leaves_the_first_alone() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    let file = fixture(dir.path(), "toolkit-out.yml", port);
    let mut first = spawn(dir.path(), &file, &dir.path().join("a.err"), &[]);
    wait_doc(&dir.path().join("ready.json"), 30);
    let _peer =
        podnet::router::guest::wire::connect_seqpacket(&dir.path().join("net.sock")).unwrap();
    let ctl = dir.path().join("podnet-route.ctl");
    let end = Instant::now() + Duration::from_secs(5);
    while status(&ctl)["guests"][0]["peer"] != "connected" && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    // `--replace` needs `--detach`: the detached child fails, and the
    // parent exits with its code.
    let replace = ["--detach", "--name", "rp", "--replace", "--no-restart"];
    for extra in [&[][..], &replace[..]] {
        let mut args = vec!["--config", file.to_str().unwrap()];
        args.extend_from_slice(extra);
        let at = Instant::now();
        let out = route(dir.path(), &args).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(at.elapsed() < Duration::from_secs(5), "{:?}", at.elapsed());
        assert_eq!(out.status.code(), Some(69), "{err}");
        assert!(
            err.contains("stage=publish") && err.contains("reason=in-use"),
            "{err}"
        );
    }
    let now = status(&ctl);
    assert_eq!(now["guests"][0]["peer"], "connected");
    assert_eq!(now["guests"][0]["peer_changes"], 1);
    // A router that SIGKILL ended leaves its files: the next one starts on
    // them.
    let _ = first.kill();
    let _ = first.wait();
    assert!(dir.path().join("net.sock").exists());
    let mut next = spawn(dir.path(), &file, &dir.path().join("b.err"), &[]);
    let doc = wait_doc_of(&dir.path().join("ready.json"), next.id(), 30);
    assert_eq!(doc["guests"][0]["peer"], "none");
    assert_eq!(term(&mut next), Some(0));
}

/// `NOTIFY_SOCKET` (a path, or an abstract name): READY=1 when the ready
/// file is there and the listener is bound, from the pid of the router;
/// STOPPING=1 at the stop. A start that fails sends nothing; a socket that
/// does not answer changes nothing and does not show in the log.
#[test]
fn the_notify_socket_gets_ready_and_stopping() {
    use std::os::linux::net::SocketAddrExt as _;
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let port = free_port();
    let file = fixture(dir.path(), "toolkit-out.yml", port);
    let path = dir.path().join("notify.sock");
    let abs = format!("podnet-route-test-{}", std::process::id());
    let kinds = [
        (
            std::os::unix::net::UnixDatagram::bind(&path).unwrap(),
            path.display().to_string(),
        ),
        (
            std::os::unix::net::UnixDatagram::bind_addr(
                &std::os::unix::net::SocketAddr::from_abstract_name(abs.as_bytes()).unwrap(),
            )
            .unwrap(),
            format!("@{abs}"),
        ),
    ];
    for (socket, value) in kinds {
        socket
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let err = dir.path().join("n.err");
        let mut child = route(
            dir.path(),
            &[
                "--config",
                file.to_str().unwrap(),
                "--ready-file",
                dir.path().join("ready.json").to_str().unwrap(),
            ],
        )
        .env("NOTIFY_SOCKET", &value)
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&err).unwrap())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut buf = [0u8; 512];
        let n = socket.recv(&mut buf).expect("READY=1");
        let ready = String::from_utf8_lossy(&buf[..n]).into_owned();
        assert!(ready.starts_with("READY=1\n"), "{ready}");
        assert!(
            ready.contains(&format!("MAINPID={}\n", child.id())),
            "{ready}"
        );
        let doc: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("ready.json")).unwrap())
                .unwrap();
        assert_eq!(doc["pid"], child.id());
        std::net::TcpStream::connect(("127.0.0.1", port)).expect("bound before READY=1");
        assert_eq!(term(&mut child), Some(0));
        let n = socket.recv(&mut buf).expect("STOPPING=1");
        assert_eq!(&buf[..n], b"STOPPING=1\n");
    }
    // A failed start sends nothing.
    let quiet = std::os::unix::net::UnixDatagram::bind(dir.path().join("quiet.sock")).unwrap();
    let held = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let out = route(dir.path(), &["--config", file.to_str().unwrap()])
        .env("NOTIFY_SOCKET", dir.path().join("quiet.sock"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(69));
    quiet.set_nonblocking(true).unwrap();
    let mut buf = [0u8; 64];
    assert!(quiet.recv(&mut buf).is_err(), "no READY=1 after a failure");
    drop(held);
    // A socket that is not there: the router runs, and the log does not
    // name it.
    let gone = dir.path().join("secret-notify-path");
    let err = dir.path().join("g.err");
    let mut child = route(
        dir.path(),
        &[
            "--config",
            file.to_str().unwrap(),
            "--ready-file",
            dir.path().join("ready.json").to_str().unwrap(),
        ],
    )
    .env("NOTIFY_SOCKET", &gone)
    .stdout(Stdio::null())
    .stderr(std::fs::File::create(&err).unwrap())
    .spawn()
    .map(KillOnDrop)
    .unwrap();
    wait_doc_of(&dir.path().join("ready.json"), child.id(), 30);
    assert_eq!(term(&mut child), Some(0));
    let mut log = String::new();
    std::fs::File::open(&err)
        .unwrap()
        .read_to_string(&mut log)
        .unwrap();
    assert!(!log.contains("secret-notify-path"), "{log}");
}

#[test]
fn route_ready_update_warns_once() {
    let dir = test_host::private_dir().unwrap();
    let d = dir.path();
    let ready = d.join("ready.json");
    let err = d.join("err");
    let file = d.join("r.yml");
    let ctl = format!("unix:{}/ctl", d.display());
    std::fs::write(&file, format!("networks:\n  home: direct\ncontrol: {ctl}\ndoors:\n  - listen: unix:{}/door\n    via: home\n",d.display())).unwrap();
    let mut child = spawn(d, &file, &err, &[]);
    wait_doc(&ready, 30);
    let other = d.join("other");
    std::fs::write(&other, "other").unwrap();
    std::fs::rename(other, &ready).unwrap();
    let out = route(d, &["--control", &ctl, "--add-network", "lab=direct"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    for _ in 0..200 {
        if std::fs::read_to_string(&err)
            .unwrap()
            .contains("another file")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(term(&mut child), Some(0));
    assert_eq!(std::fs::read_to_string(ready).unwrap(), "other");
    let log = std::fs::read_to_string(err).unwrap();
    assert_eq!(log.matches("another file").count(), 1, "{log}");
    assert!(
        log.contains("warning")
            && log.contains("ready.json")
            && !log.contains("route start failed")
            && !log.contains("exit="),
        "{log}"
    );
}

#[test]
fn route_busy_endpoints_name_the_listener() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let d = dir.path();
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let t = tcp.local_addr().unwrap();
    let u = udp.local_addr().unwrap();
    let mut bad = Vec::new();
    for (kind, addr) in [("dns", u), ("dns", t), ("door", t), ("tcp", t), ("udp", u)] {
        let body = match kind {
            "dns"=>format!("doors:\n  - listen: 127.0.0.1:0\n    via: a\n    dns: {addr}\n    dns_upstream: 127.0.0.1:53"),
            "door"=>format!("doors:\n  - listen: {addr}\n    via: a"),
            _=>format!("guests:\n  - wire: unix:{}/g\n    net: 10.0.0.0/24\n    via: a\n    publish:\n      - {kind}:{addr}=10.0.0.2:22",d.display()),
        };
        let file = d.join("r.yml");
        std::fs::write(&file, format!("networks:\n  a: direct\n{body}\n")).unwrap();
        let out = route(d, &["--config", file.to_str().unwrap(), "--run-for", "2"])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stderr);
        if out.status.code() != Some(69)
            || log.lines().count() != 1
            || !log.contains(&format!("{addr} reason=in-use"))
            || (kind == "dns" && (!log.contains("resource=dns:") || log.contains("--dns")))
        {
            bad.push(log.into_owned());
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
