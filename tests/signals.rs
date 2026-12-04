//! Stop signals (issue 91): SIGHUP and SIGTERM start the clean shutdown
//! also with --run-for, and SIGHUP stays ignored when the parent ignored
//! it (nohup).

mod test_host;

use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("podnet-signals-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `podnet net proxy --run-for 300` on a unix socket in `dir`; ready when
/// the line `podnet: proxy` is on stdout. The ready arms the stop signals.
/// Before it, each stop signal has its default action.
fn start(dir: &Path, ignore_hup: bool) -> Child {
    let socket = dir.join("s.sock");
    let mut command = Command::new(env!("CARGO_BIN_EXE_podnet"));
    command
        .args(["net", "proxy", "--run-for", "300", "--listen"])
        .arg(format!("unix:{}", socket.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(dir.join("err.txt")).unwrap());
    if ignore_hup {
        // SAFETY: signal() only, between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                Ok(())
            });
        }
    }
    let mut child = command.spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead as _;
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if line.starts_with("podnet: proxy") {
                let _ = tx.send(());
            }
        }
    });
    let ready = rx.recv_timeout(Duration::from_secs(60));
    assert!(ready.is_ok(), "net proxy did not start");
    // The ready line comes just before the arm of the stop signals.
    std::thread::sleep(Duration::from_millis(200));
    child
}

fn wait(child: &mut Child, within: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn signal(child: &Child, signal: libc::c_int) {
    // SAFETY: kill() to our own child.
    unsafe { libc::kill(child.id() as i32, signal) };
}

#[test]
fn sighup_and_sigterm_stop_with_run_for_and_exit_0() {
    for (number, name) in [(libc::SIGHUP, "SIGHUP"), (libc::SIGTERM, "SIGTERM")] {
        let dir = temp_dir(name);
        let mut child = start(&dir, false);
        signal(&child, number);
        let status = wait(&mut child, Duration::from_secs(30)).expect("the process did not stop");
        let log = std::fs::read_to_string(dir.join("err.txt")).unwrap();
        assert_eq!(status.code(), Some(0), "{name}: {status:?}\n{log}");
        assert!(log.contains(&format!("{name}: stopping")), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn an_ignored_sighup_stays_ignored() {
    let dir = temp_dir("nohup");
    let mut child = start(&dir, true);
    signal(&child, libc::SIGHUP);
    assert!(
        wait(&mut child, Duration::from_secs(1)).is_none(),
        "SIGHUP stopped a process that started with SIGHUP ignored"
    );
    signal(&child, libc::SIGTERM);
    let status = wait(&mut child, Duration::from_secs(30)).expect("the process did not stop");
    assert_eq!(status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A provisioning service that answers each request with 429 and
/// Retry-After: 100; its port.
fn refusing_service() -> u16 {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = r#"{"success":false,"errors":[{"code":1015,"message":"rate limited"}]}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 100\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}

/// The PID (in this namespace) of the one child of `pid`.
fn child_of(pid: u32) -> Option<u32> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).ok()?;
    text.split_whitespace().next()?.parse().ok()
}

// Issue 208: podnet as PID 1 of a PID namespace (a container with no init)
// stops on SIGTERM before the ready line. Before, the kernel dropped the
// raised signal, and podnet went on. T-740: the start guard takes the
// signal, so the stop is clean (its line, exit 0).
#[test]
fn a_sigterm_to_pid_1_during_provisioning_stops_podnet() {
    test_host::need_loopback!();
    let ok = Command::new("unshare")
        .args([
            "--pid",
            "--fork",
            "--user",
            "--map-root-user",
            "--mount-proc",
            "true",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("skipping: no unshare of a PID namespace");
        return;
    }
    let service = refusing_service();
    let origin = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = origin.local_addr().unwrap().port().to_string();
    let dir = temp_dir("pid1");
    let err = dir.join("err.txt");
    let mut child = Command::new("unshare")
        .args([
            "--pid",
            "--fork",
            "--user",
            "--map-root-user",
            "--mount-proc",
        ])
        .arg(env!("CARGO_BIN_EXE_podnet"))
        .args(["tunnel", "--port", &port, "--no-verify", "--service-url"])
        .arg(format!("http://127.0.0.1:{service}"))
        .env_remove("PODNET_ERROR_PROGRAM")
        .env("NO_PROXY", "*")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let log = std::fs::read_to_string(&err).unwrap_or_default();
        if log.contains("429") || log.to_lowercase().contains("again") {
            break;
        }
        if let Some(status) = child.try_wait().unwrap() {
            panic!("podnet ended before the retry: {status:?}\n{log}");
        }
        assert!(Instant::now() < deadline, "no retry line\n{log}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let podnet = child_of(child.id()).expect("the podnet process");
    // SAFETY: kill() to our own grandchild.
    unsafe { libc::kill(podnet as i32, libc::SIGTERM) };
    let status = wait(&mut child, Duration::from_secs(5));
    let log = std::fs::read_to_string(&err).unwrap_or_default();
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        unsafe { libc::kill(podnet as i32, libc::SIGKILL) };
    }
    let status = status.unwrap_or_else(|| panic!("podnet did not stop\n{log}"));
    assert_eq!(status.code(), Some(0), "{status:?}\n{log}");
    assert!(log.contains("SIGTERM: stopping"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// One row of the closed-pipe table: the name and the arguments of a
/// server command with a listener in `dir`.
type ServerRow = (&'static str, fn(&Path) -> Vec<String>);

/// The server commands, each on a unix socket (no TCP bind) or a UDP port
/// of the system.
const SERVERS: &[ServerRow] = &[
    ("net proxy", |dir| {
        let at = format!("unix:{}", dir.join("p.sock").display());
        vec!["net".into(), "proxy".into(), "--listen".into(), at]
    }),
    ("serve", |dir| {
        let www = dir.join("www");
        std::fs::create_dir_all(&www).unwrap();
        std::fs::write(www.join("a.txt"), "a").unwrap();
        let at = format!("unix:{}", dir.join("s.sock").display());
        let www = www.display().to_string();
        vec!["serve".into(), "--dir".into(), www, "--local".into(), at]
    }),
    ("forward", |dir| {
        let at = format!("unix:{}=127.0.0.1:9", dir.join("f.sock").display());
        vec!["forward".into(), "-L".into(), at]
    }),
    ("wg serve", |dir| {
        let key = |b: u8| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode([b; 32])
        };
        let file = dir.join("wg.conf");
        let text = format!(
            "[Interface]\nPrivateKey = {}\nListenPort = 0\nAddress = 10.9.0.1/24\n\n\
             [Peer]\nPublicKey = {}\nAllowedIPs = 10.9.0.2/32\n",
            key(7),
            key(9)
        );
        std::fs::write(&file, text).unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let file = file.display().to_string();
        vec!["wg".into(), "serve".into(), "--config".into(), file]
    }),
];

/// Start `args` with stdout and stderr on one pipe. Read the pipe up to the
/// ready line (`podnet: ...` on stdout), then close the reader. `None` when
/// the command ends before the ready (the host refuses the listener).
fn start_on_a_closed_pipe(dir: &Path, args: &[String]) -> Option<Child> {
    use std::io::BufRead as _;
    let (reader, writer) = std::io::pipe().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(args)
        .env("PODNET_CRASH_LOG_DIR", dir)
        .env("NO_PROXY", "*")
        .env_remove("PODNET_PROXY")
        .stdin(Stdio::null())
        .stdout(writer.try_clone().unwrap())
        .stderr(writer)
        .spawn()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = std::io::BufReader::new(reader);
        let mut seen = String::new();
        let mut line = String::new();
        while lines.read_line(&mut line).is_ok_and(|n| n > 0) {
            seen.push_str(&line);
            if line.starts_with("podnet: ") && !line.contains("error") {
                let _ = tx.send(Ok(()));
                // The reader drops here: the pipe has no reader.
                return;
            }
            line.clear();
        }
        let _ = tx.send(Err(seen));
    });
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(Ok(())) => {}
        Ok(Err(seen)) => {
            let status = wait(&mut child, Duration::from_secs(5));
            eprintln!("skipping {args:?}: no ready line ({status:?})\n{seen}");
            return None;
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{args:?}: no ready line in 60 s");
        }
    }
    // The ready line comes just before the arm of the stop signals.
    std::thread::sleep(Duration::from_millis(300));
    Some(child)
}

// Issue 861: with stdout and stderr on a pipe whose reader exited, the log
// line of the stop failed, tracing-subscriber wrote a note with the
// `eprintln!` of std, and the panic killed the task of the signal before
// the stop request. No signal ended the server.
#[test]
fn a_server_with_a_closed_stdout_stops_on_a_signal() {
    let signals: &[(&str, &[libc::c_int])] = &[
        ("SIGTERM", &[libc::SIGTERM]),
        ("SIGINT", &[libc::SIGINT]),
        ("SIGHUP", &[libc::SIGHUP]),
        ("two SIGTERM", &[libc::SIGTERM, libc::SIGTERM]),
    ];
    for (command, args_of) in SERVERS {
        for (name, numbers) in signals {
            let dir = temp_dir(&format!(
                "closed-{}-{}",
                command.replace(' ', "-"),
                numbers.len()
            ));
            let args = args_of(&dir);
            let Some(mut child) = start_on_a_closed_pipe(&dir, &args) else {
                continue;
            };
            for number in *numbers {
                signal(&child, *number);
            }
            let status = wait(&mut child, Duration::from_secs(3));
            if status.is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
            let crash = std::fs::read_to_string(dir.join("crash.log")).unwrap_or_default();
            let status =
                status.unwrap_or_else(|| panic!("{command}, {name}: alive after 3 s\n{crash}"));
            // A second signal may come after the clean end, or during the
            // shutdown: then it has the default action.
            use std::os::unix::process::ExitStatusExt as _;
            let ok = status.code() == Some(0)
                || (numbers.len() > 1 && status.signal() == Some(numbers[1]));
            assert!(ok, "{command}, {name}: {status:?}\n{crash}");
            assert!(crash.is_empty(), "{command}, {name}: a panic\n{crash}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
