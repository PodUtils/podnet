//! The doors of `link listen --resume` with a list of carriers (T-720,
//! GitHub #856). The ready event and the detached document put each door
//! in `listens`, in the order of the list, and `listen` is the first.
//! `podnet ps` shows each door. The default build has two carriers with a
//! door (unix, memory); the row of four carriers needs the features `tcp`,
//! `quic`, `udp` and `h2` (CI builds them with `--features full`).

mod test_host;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use serde_json::Value;

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn podnet(dir: &Path, args: &[String]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    cmd.args(args)
        .env("PODNET_STATE_DIR", dir.join("state"))
        .env("PODNET_RUN_DIR", dir.join("run"))
        .env_remove("PODNET_LINK_CONTROL")
        .env_remove("RUST_LOG");
    cmd
}

/// The rows: each carrier of the list and the address of its door. The
/// first address is the address of the command; `SOCK` is a path in the
/// directory of the row.
fn rows() -> Vec<Vec<(&'static str, &'static str)>> {
    let mut rows = vec![vec![("unix", "SOCK"), ("memory", "doors-t720")]];
    if cfg!(all(
        feature = "tcp",
        feature = "quic",
        feature = "udp",
        feature = "h2"
    )) {
        match test_host::loopback() {
            Ok(()) => rows.push(vec![
                ("tcp", "127.0.0.1:0"),
                ("quic", "127.0.0.1:0"),
                ("udp", "127.0.0.1:0"),
                ("h2", "127.0.0.1:0"),
            ]),
            Err(why) => test_host::skip_line(&format!("the row of four carriers: {why}")),
        }
    }
    rows
}

/// The `listens` of `doc`, checked against its `carriers` and `listen`.
fn listens(doc: &Value, count: usize) -> Vec<String> {
    let listens: Vec<String> = doc["listens"]
        .as_array()
        .unwrap_or_else(|| panic!("no listens: {doc}"))
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let carriers: Vec<String> = doc["carriers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["address"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(listens.len(), count, "{doc}");
    assert_eq!(listens, carriers, "{doc}");
    assert_eq!(doc["listen"], listens[0].as_str(), "{doc}");
    listens
}

#[test]
fn the_ready_and_detached_documents_list_each_door() {
    for row in rows() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let allow = dir.join("allow");
        std::fs::write(&allow, "").unwrap();
        let sock = dir.join("l.sock").display().to_string();
        let names: Vec<&str> = row.iter().map(|(n, _)| *n).collect();
        let first = match row[0].1 {
            "SOCK" => sock.clone(),
            at => at.to_string(),
        };
        let mut args: Vec<String> = ["link", "listen", &first, "--carrier"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        args.push(names.join(","));
        for (name, at) in &row[1..] {
            args.push(format!("--address={name}={at}"));
        }
        for arg in [
            "--resume=10m",
            "--allow",
            allow.to_str().unwrap(),
            "--to",
            "unix:/nonexistent/echo.sock",
            "--json",
        ] {
            args.push(arg.to_string());
        }
        let label = names.join(",");

        // The ready event of the foreground.
        let mut child = Proc(
            podnet(dir, &args)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let mut line = String::new();
        BufReader::new(child.0.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        let ready: Value =
            serde_json::from_str(&line).unwrap_or_else(|e| panic!("{label}: {e}: {line:?}"));
        assert_eq!(ready["event"], "ready", "{label}: {ready}");
        let shown = listens(&ready, row.len());
        drop(child);
        let _ = std::fs::remove_file(&sock);

        // The detached document, and the rows of `ps`.
        args.extend(["--detach", "--name", "hol"].map(String::from));
        let out = podnet(dir, &args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{label}: {text}");
        let detached = text
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|d| d["event"] == "detached")
            .unwrap_or_else(|| panic!("{label}: no detached document: {text}"));
        let doors = listens(&detached, row.len());
        if row[0].1 == "SOCK" {
            assert_eq!(doors, shown, "{label}");
        }
        let ps = podnet(dir, &["ps".to_string()]).output().unwrap();
        let table = String::from_utf8_lossy(&ps.stdout).into_owned();
        let stop = podnet(dir, &["stop".to_string(), "hol".to_string()]).output();
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(lines.len(), 1 + doors.len(), "{label}: {table}");
        assert!(lines[1].ends_with(&doors[0]), "{label}: {table}");
        for (line, door) in lines[2..].iter().zip(&doors[1..]) {
            assert_eq!(line.trim(), format!("listen {door}"), "{label}: {table}");
        }
        assert!(stop.unwrap().status.success(), "{label}");
    }
}
