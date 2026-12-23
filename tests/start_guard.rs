//! The start guard of a server command (T-739, T-740; GitHub #879, #880).
//! Each command starts against a stand-in that cannot let the start end: a
//! quick-tunnel service that answers 429 with Retry-After: 100, or a
//! forward endpoint that never answers. A stop signal during the start is
//! a clean stop (its line, exit 0), and `--run-for` ends the start with
//! one line that names what it waits for, and exit 124.

mod test_host;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A stand-in on 127.0.0.1 that counts each connection.
struct StandIn {
    port: u16,
    hits: Arc<AtomicUsize>,
}

/// `refuse`: each request gets 429 with Retry-After: 100. Else the
/// stand-in reads and never answers.
fn stand_in(refuse: bool) -> StandIn {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            count.fetch_add(1, Ordering::SeqCst);
            if !refuse {
                // Hold the connection open with no answer.
                kept.push(stream);
                continue;
            }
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
    StandIn { port, hits }
}

/// One server command: its name, whether its stand-in refuses (else it is
/// silent), and its arguments for the stand-in on `port` and the files in
/// `dir`.
type Row = (&'static str, bool, fn(u16, &Path) -> Vec<String>);

const ROWS: &[Row] = &[
    ("tunnel", true, |port, _| {
        let url = format!("http://127.0.0.1:{port}");
        let args = [
            "tunnel",
            "--port",
            "9",
            "--no-verify",
            "--service-url",
            &url,
        ];
        args.map(String::from).to_vec()
    }),
    ("share", true, |port, dir| {
        let file = dir.join("a.txt");
        std::fs::write(&file, "the file of T-740\n").unwrap();
        let url = format!("http://127.0.0.1:{port}");
        let file = file.display().to_string();
        let args = [
            "share",
            "--file",
            &file,
            "--no-verify",
            "--service-url",
            &url,
        ];
        args.map(String::from).to_vec()
    }),
    ("connect", false, |port, dir| {
        let url = format!("ws://127.0.0.1:{port}/__podnet/ws");
        let local = format!("unix://{}", dir.join("c.sock").display());
        ["connect", &url, "-L", &local].map(String::from).to_vec()
    }),
];

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("podnet-start-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    podnet::state::make_dirs(&dir).unwrap();
    dir
}

/// Start the command of `row` with `extra` arguments; its stderr goes to
/// `dir/err.txt`. Gives the child when the stand-in has its first
/// connection: the command is in its start.
fn start(row: &Row, dir: &Path, extra: &[&str]) -> (Child, StandIn) {
    let (name, refuse, args) = row;
    let stand_in = stand_in(*refuse);
    let mut command = Command::new(env!("CARGO_BIN_EXE_podnet"));
    command
        .arg("--no-proxy")
        .args(args(stand_in.port, dir))
        .args(extra)
        .env("PODNET_STATE_DIR", dir.join("state"))
        .env("PODNET_RUN_DIR", dir.join("run"))
        .env("NO_PROXY", "*")
        .env_remove("PODNET_ERROR_PROGRAM")
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(dir.join("err.txt")).unwrap());
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while stand_in.hits.load(Ordering::SeqCst) == 0 {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("{name} ended before its start: {status:?}\n{}", log(dir));
        }
        assert!(
            Instant::now() < deadline,
            "{name}: no connection to the stand-in\n{}",
            log(dir)
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(300));
    (child, stand_in)
}

fn log(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("err.txt")).unwrap_or_default()
}

/// The status of `child` within `within`; the child is killed at the end.
fn wait(child: &mut Child, within: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// T-740: SIGINT and SIGTERM during the start of each server command give
/// the line of the stop and exit 0 at once, not the default action.
#[test]
fn a_stop_signal_during_the_start_is_a_clean_stop() {
    test_host::need_loopback!();
    let signals = [
        (libc::SIGINT, "Ctrl-C: stopping"),
        (libc::SIGTERM, "SIGTERM: stopping"),
    ];
    for row in ROWS {
        for (number, line) in signals {
            let dir = temp_dir(&format!("{}-{number}", row.0));
            let (mut child, stand_in) = start(row, &dir, &[]);
            // SAFETY: kill() to our own child.
            unsafe { libc::kill(child.id() as i32, number) };
            let status = wait(&mut child, Duration::from_secs(5));
            let log = log(&dir);
            let status =
                status.unwrap_or_else(|| panic!("{} did not stop on {line}\n{log}", row.0));
            assert_eq!(
                status.code(),
                Some(0),
                "{} {line}: {status:?}\n{log}",
                row.0
            );
            assert!(log.contains(line), "{} {line}: no line\n{log}", row.0);
            assert!(stand_in.hits.load(Ordering::SeqCst) >= 1);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// T-739: --run-for counts from the start of the command. A start that
/// is not done at the limit ends with one line that names what the start
/// waits for, and exit 124.
#[test]
fn run_for_ends_a_start_that_is_not_done_with_124() {
    test_host::need_loopback!();
    for row in ROWS {
        let dir = temp_dir(&format!("{}-run-for", row.0));
        let began = Instant::now();
        let (mut child, _stand_in) = start(row, &dir, &["--run-for", "3"]);
        let status = wait(&mut child, Duration::from_secs(15));
        let ran = began.elapsed();
        let log = log(&dir);
        let status = status.unwrap_or_else(|| panic!("{} did not end at --run-for\n{log}", row.0));
        assert_eq!(status.code(), Some(124), "{}: {status:?}\n{log}", row.0);
        let line = format!(
            "--run-for 3 s ended before {} was up; it waited for ",
            row.0
        );
        assert!(log.contains(&line), "{}: no line {line:?}\n{log}", row.0);
        assert!(
            ran < Duration::from_secs(8),
            "{}: ran {ran:?}\n{log}",
            row.0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
