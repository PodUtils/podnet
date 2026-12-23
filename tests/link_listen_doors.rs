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
fn listens_holds_each_door_of_a_list_of_carriers() {
    for row in rows() {
        let dir = test_host::private_dir().unwrap();
        let dir = dir.path();
        let allow = dir.join("allow");
        test_host::write_private(&allow, "").unwrap();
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

/// GitHub #944: a listener of the memory carrier keeps its door. It waits
/// for a peer of its own process and writes no warning.
#[test]
fn a_memory_listener_waits_and_writes_no_warning() {
    let dir = test_host::private_dir().unwrap();
    let dir = dir.path();
    let allow = dir.join("allow");
    test_host::write_private(&allow, "").unwrap();
    let err = dir.join("stderr");
    let args: Vec<String> = [
        "link",
        "listen",
        "mem-t789",
        "--carrier",
        "memory",
        "--allow",
        allow.to_str().unwrap(),
        "--to",
        "unix:/nonexistent/echo.sock",
        "--json",
    ]
    .map(String::from)
    .to_vec();
    let mut child = Proc(
        podnet(dir, &args)
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&err).unwrap())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(child.0.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("\"ready\""), "{line:?}");
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert!(child.0.try_wait().unwrap().is_none(), "the listener ended");
    drop(child);
    let text = std::fs::read_to_string(&err).unwrap();
    assert!(!text.contains("could not connect"), "{text}");
}

/// GitHub #948: a bind of each carrier of `link listen` at a port that
/// another socket holds exits 69 with the cause and the step. A carrier
/// that this build does not hold has no row.
#[test]
fn a_refused_bind_of_each_carrier_gives_the_step() {
    if let Err(why) = test_host::loopback() {
        return test_host::skip_line(&format!("a refused bind: {why}"));
    }
    let tcp = ["tcp", "ws", "h2", "poll", "sse", "chunked", "httppoll"];
    let rows: [(&str, bool, bool); 10] = [
        ("tcp", cfg!(feature = "tcp"), true),
        ("ws", cfg!(feature = "ws"), true),
        ("h2", cfg!(feature = "h2"), true),
        ("poll", cfg!(feature = "poll"), true),
        ("sse", cfg!(feature = "poll"), true),
        ("chunked", cfg!(feature = "poll"), true),
        ("httppoll", cfg!(feature = "poll"), true),
        ("quic", cfg!(feature = "quic"), false),
        ("udp", cfg!(feature = "udp"), false),
        ("dns", cfg!(feature = "dns"), false),
    ];
    for (name, built, stream) in rows {
        if !built {
            continue;
        }
        assert_eq!(tcp.contains(&name), stream, "{name}");
        // The socket that holds the port, of the family of the carrier.
        let (port, _held): (u16, Box<dyn std::any::Any>) = if stream {
            let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            (held.local_addr().unwrap().port(), Box::new(held))
        } else {
            let held = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            (held.local_addr().unwrap().port(), Box::new(held))
        };
        let dir = test_host::private_dir().unwrap();
        let dir = dir.path();
        let allow = dir.join("allow");
        test_host::write_private(&allow, "").unwrap();
        let mut args: Vec<String> = vec![
            "link".into(),
            "listen".into(),
            format!("127.0.0.1:{port}"),
            "--carrier".into(),
            name.into(),
            "--allow".into(),
            allow.display().to_string(),
            "--to".into(),
            "unix:/nonexistent/echo.sock".into(),
        ];
        if name == "dns" {
            args.extend(["--dns-zone".into(), "t.example.com".into()]);
        }
        let out = podnet(dir, &args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(69), "{name}: {text}");
        let want = if stream {
            "another process has this address"
        } else {
            "another process has this UDP port"
        };
        assert!(
            text.contains(&format!("bind 127.0.0.1:{port}")),
            "{name}: {text}"
        );
        assert!(text.contains(want), "{name}: {text}");
        assert_eq!(text.trim().lines().count(), 1, "{name}: {text}");
    }
}

/// GitHub #949: the two promises of docs/background.md for a link instance.
/// A second start under the name of a live link instance exits 64, with
/// other arguments and with the same ones; `listen` of the detached
/// document is the address of the carrier (a path for unix), not
/// `tcp://HOST:PORT`.
#[test]
fn a_second_start_of_a_link_with_other_arguments_exits_64() {
    let docs = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/background.md"))
        .unwrap();
    let docs = docs.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        docs.contains(
            "exit 64 for a name that a live link instance holds, also with the same arguments"
        ),
        "background.md"
    );
    assert!(
        docs.contains("`link listen` gives the address of its carrier"),
        "background.md"
    );
    let dir = test_host::private_dir().unwrap();
    let dir = dir.path();
    let allow = dir.join("allow");
    test_host::write_private(&allow, "").unwrap();
    let sock = dir.join("l.sock");
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        podnet(dir, &args).output().unwrap()
    };
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let start = |to: &str| {
        run(&[
            "link",
            "listen",
            sock.to_str().unwrap(),
            "--allow",
            allow.to_str().unwrap(),
            "--to",
            to,
            "--detach",
            "--name",
            "l794",
        ])
    };
    let first = start("unix:/nonexistent/a.sock");
    assert_eq!(first.status.code(), Some(0), "{}", text(&first.stderr));
    let doc = text(&first.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|d| d["event"] == "detached")
        .unwrap_or_else(|| panic!("no detached document: {}", text(&first.stdout)));
    assert_eq!(doc["listen"], sock.to_str().unwrap(), "{doc}");
    let rows = [
        ("other arguments", "unix:/nonexistent/b.sock"),
        ("the same arguments", "unix:/nonexistent/a.sock"),
    ];
    let mut codes = Vec::new();
    for (label, to) in rows {
        let again = start(to);
        codes.push((label, again.status.code(), text(&again.stderr)));
    }
    let stop = run(&["stop", "l794"]);
    for (label, code, err) in codes {
        assert_eq!(code, Some(64), "{label}: {err}");
        assert!(err.contains("--name l794"), "{label}: {err}");
    }
    assert_eq!(stop.status.code(), Some(0), "{}", text(&stop.stderr));
}
