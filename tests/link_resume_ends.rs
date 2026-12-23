//! `--resume` at one end only (T-701, GitHub #837). A dialer with
//! `--resume` and a listener without it, and the other order, do not start
//! a link: the dialer exits 69 with one line. With `--resume` at both ends
//! or at no end, the link carries the bytes and exits 0. The link crosses
//! a unix socket, and the target of the listener is an echo service on a
//! unix socket.

mod test_host;

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const LIMIT: Duration = Duration::from_secs(60);

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn podnet(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    cmd.args(args)
        .env("PODNET_STATE_DIR", dir.join("state"))
        .env("PODNET_RUN_DIR", dir.join("run"))
        .env_remove("PODNET_LINK_CONTROL")
        .env_remove("RUST_LOG");
    cmd
}

/// An echo service on a unix socket.
fn echo(path: &Path) {
    let listener = UnixListener::bind(path).unwrap();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { return };
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = conn.read(&mut buf) {
                    if n == 0 || conn.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
}

/// Wait until `path` exists.
fn wait_for(path: &Path, listener: &mut Proc) {
    let start = Instant::now();
    while !path.exists() {
        if let Ok(Some(status)) = listener.0.try_wait() {
            panic!("the listener ended: {status}");
        }
        assert!(start.elapsed() < LIMIT, "no socket at {}", path.display());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// One row: `--resume` at the listener, at the dialer, the exit code of
/// the dialer, and a text of its stderr.
#[test]
fn a_resume_mismatch_is_refused_in_both_orders() {
    let rows: [(bool, bool, i32, &str); 4] = [
        (false, true, 69, "the listener has no --resume"),
        // T-760: the line names --resume and the step.
        (
            true,
            false,
            69,
            "it runs --resume, or it is no podnet link; give --resume at both ends",
        ),
        (true, true, 0, "peer "),
        (false, false, 0, "peer "),
    ];
    for (at_listener, at_dialer, code, needle) in rows {
        let row = format!("listener --resume {at_listener}, dialer --resume {at_dialer}");
        let dir = test_host::private_dir().unwrap();
        let dir = dir.path();
        let status = podnet(dir, &["link", "status", "--create", "--json"])
            .output()
            .unwrap();
        let doc: Value = serde_json::from_slice(&status.stdout).unwrap();
        let fp = doc["identity"]["fingerprint"].as_str().unwrap().to_string();
        let allow = dir.join("allow");
        test_host::write_private(&allow, &fp).unwrap();
        let target = dir.join("echo.sock");
        echo(&target);
        let sock = dir.join("l.sock");
        let to = format!("unix:{}", target.display());
        let mut args = vec![
            "link",
            "listen",
            sock.to_str().unwrap(),
            "--allow",
            allow.to_str().unwrap(),
            "--to",
            &to,
        ];
        if at_listener {
            args.push("--resume");
        }
        let mut listener = Proc(
            podnet(dir, &args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        wait_for(&sock, &mut listener);
        let mut args = vec!["link", "dial", sock.to_str().unwrap(), "--peer", &fp];
        if at_dialer {
            args.push("--resume=10m");
        }
        let mut dialer = podnet(dir, &args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        dialer
            .stdin
            .take()
            .unwrap()
            .write_all(b"hello-1\n")
            .unwrap();
        let start = Instant::now();
        while dialer.try_wait().unwrap().is_none() {
            if start.elapsed() > LIMIT {
                let _ = dialer.kill();
                panic!("{row}: the dialer did not end");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let out = dialer.wait_with_output().unwrap();
        let (stdout, stderr) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert_eq!(out.status.code(), Some(code), "{row}: {stderr}");
        assert!(stderr.contains(needle), "{row}: {stderr}");
        if code == 0 {
            assert_eq!(stdout, "hello-1\n", "{row}: {stderr}");
            continue;
        }
        assert!(stdout.is_empty(), "{row}: {stdout}");
        assert_eq!(stderr.lines().count(), 1, "{row}: {stderr}");
        if at_dialer {
            assert!(
                stderr.contains("give --resume at both ends"),
                "{row}: {stderr}"
            );
        }
    }
}
