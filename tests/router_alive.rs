//! Exercise the supervisor check through the binary and the control socket.
mod route_life_kit;
mod test_host;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use route_life_kit::{route, wait_doc, KillOnDrop};
use serde_json::Value;

fn check(dir: &Path, args: &[&str]) -> Output {
    check_with(dir, args, None)
}

fn check_with(dir: &Path, args: &[&str], policy: Option<&Path>) -> Output {
    let at = format!("unix:{}", dir.join("ctl").display());
    let now = Instant::now();
    let out = route(dir, &["--control", &at, "--alive"])
        .args(args)
        .envs(policy.map(|file| ("PODNET_POLICY", file)))
        .output()
        .unwrap();
    assert!(
        now.elapsed() < Duration::from_millis(2500),
        "late answer: {out:?}"
    );
    out
}

struct Fixture {
    _child: KillOnDrop,
    dir: tempfile::TempDir,
    tcp: u16,
    udp: u16,
    dns_door: u16,
}

impl Fixture {
    fn new(stall: &str) -> Self {
        Self::with_policy(stall, None)
    }

    fn with_policy(stall: &str, policy: Option<&str>) -> Self {
        let dir = test_host::private_dir().unwrap();
        let path = dir.path();
        let root = path.display();
        let tcp = test_host::own_port();
        let udp = test_host::own_port();
        let dns_door = test_host::own_port();
        let config = format!("networks:\n  home: direct\n  spare: tailscale:{root}/absent\noptional:\n  spare: home\nprobe: off\ncontrol: unix:{root}/ctl\ndoors:\n  - listen: unix:{root}/door\n    via: home\n    dns: 127.0.0.1:{dns_door}\n    dns_upstream: 127.0.0.1:9\nguests:\n  - wire: unix:{root}/wire\n    name: box\n    net: 10.66.0.0/24\n    via: home\n    dns: fake\n    publish:\n      - 127.0.0.1:{tcp}=10.66.0.2:22\n      - udp:127.0.0.1:{udp}=10.66.0.2:53\n");
        let file = path.join("route.yml");
        std::fs::write(&file, config).unwrap();
        let ready = path.join("ready.json");
        let rules = policy.map(|text| {
            let file = path.join("policy.json");
            std::fs::write(&file, text).unwrap();
            file
        });
        let child = route(
            path,
            &[
                "--config",
                file.to_str().unwrap(),
                "--ready-file",
                ready.to_str().unwrap(),
            ],
        )
        .env("PODNET_TEST_ROUTE_STALL", stall)
        .envs(rules.map(|file| ("PODNET_POLICY", file)))
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
        let child = KillOnDrop(child);
        wait_doc(&ready, 15);
        Self {
            dir,
            tcp,
            udp,
            dns_door,
            _child: child,
        }
    }
}

fn report(out: &Output, code: i32) -> Value {
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[cfg(debug_assertions)]
#[test]
fn stalled_workers() {
    test_host::need_loopback!();
    let mut faults = Vec::new();
    for stalled in [
        "pump",
        "dns",
        "tcp",
        "udp",
        "door",
        "DNS door",
        "network",
        "pump,dns,door,network",
    ] {
        let fix = Fixture::new(stalled);
        let path = fix.dir.path();
        let out = check(path, &["--json"]);
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        let text = check(path, &[]);
        let lines = String::from_utf8(text.stdout).unwrap();
        let mut good = doc["alive"] == false
            && out.status.code() == Some(69)
            && text.status.code() == Some(69);
        let expected = [
            ("pump", "pump", "box".to_owned()),
            ("dns", "dns", "box".to_owned()),
            ("tcp", "publish", format!("box tcp:127.0.0.1:{}", fix.tcp)),
            ("udp", "publish", format!("box udp:127.0.0.1:{}", fix.udp)),
            (
                "door",
                "door",
                format!("unix:{}", path.join("door").display()),
            ),
            (
                "DNS door",
                "door",
                format!("dns:127.0.0.1:{}", fix.dns_door),
            ),
            ("network", "network", "spare".into()),
            ("", "network", "home".into()),
        ];
        good &= lines.lines().count() == stalled.split(',').count();
        for (hook, kind, name) in expected {
            let failed = stalled.split(',').any(|s| s == hook);
            let row = doc["parts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["kind"] == kind && r["name"] == name);
            good &=
                row.is_some_and(|r| r["ok"] == !failed && r["ms"].is_u64() && r["why"].is_string());
            if failed {
                good &= lines.contains(&format!("{kind} {name}:"));
            }
        }
        if !good {
            faults.push((stalled, doc, lines));
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn healthy_with_and_without_a_peer_and_under_load() {
    test_host::need_loopback!();
    let fix = Fixture::new("");
    let path = fix.dir.path();
    let queued = TcpStream::connect(("127.0.0.1", fix.tcp)).unwrap();
    let doc = report(&check(path, &["--json"]), 0);
    let parts = doc["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 8);
    assert!(
        parts
            .iter()
            .any(|p| p["name"] == "spare" && p["why"] == "down (fallback home)"),
        "{doc}"
    );
    assert!(
        parts
            .iter()
            .any(|p| p["kind"] == "pump" && p["why"] == "no peer"),
        "{doc}"
    );
    let guest = report(&check(path, &["--guest", "box", "--json"]), 0);
    assert_eq!(guest["parts"].as_array().unwrap().len(), 4);
    assert_eq!(check(path, &["--guest", "absent"]).status.code(), Some(64));

    let addr = format!("unix:{}", path.join("ctl").display());
    let extra = serde_json::json!({
        "wire": format!("unix:{}",path.join("spare-wire").display()),
        "name": "idle", "net":"10.67.0.0/24", "via":"home"
    });
    let added = route(
        path,
        &["--control", &addr, "--add-guest", &extra.to_string()],
    )
    .output()
    .unwrap();
    assert!(added.status.success(), "{added:?}");
    let idle = report(&check(path, &["--guest", "idle", "--json"]), 0);
    let rows = idle["parts"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "idle");
    assert_eq!(rows[0]["why"], "no peer");

    let _peer = podnet::router::guest::wire::connect_seqpacket(&path.join("wire")).unwrap();
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = target.local_addr().unwrap().port().to_be_bytes();
    let mut flows = Vec::new();
    for i in 0..40 {
        let mut flow = UnixStream::connect(path.join("door")).unwrap();
        flow.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        flow.write_all(&[5, 1, 0]).unwrap();
        let mut method = [0; 2];
        flow.read_exact(&mut method).unwrap();
        assert_eq!(method, [5, 0]);
        flow.write_all(&[5, 1, 0, 1, 127, 0, 0, 1, port[0], port[1]])
            .unwrap();
        let mut reply = [0; 10];
        flow.read_exact(&mut reply).unwrap();
        assert_eq!(reply[1], 0);
        let (reader, _) = target.accept().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        if i == 0 {
            flow.set_nonblocking(true).unwrap();
            loop {
                match flow.write(&[42; 65536]) {
                    Ok(n) => assert!(n > 0),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) => panic!("the slow flow: {e}"),
                }
            }
        } else {
            flow.write_all(b"x").unwrap();
        }
        flows.push((flow, reader));
    }
    for _ in 0..20 {
        let mut byte = [0];
        flows[0].1.read_exact(&mut byte).unwrap();
        assert_eq!(byte, [42]);
        let out = check(path, &[]);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            "alive: 9 parts answered"
        );
    }
    let after = report(&check(path, &["--guest", "box", "--json"]), 0);
    assert!(after["parts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["kind"] == "pump" && p["why"] == "answered"));
    drop((queued, flows));
}

/// A policy that refuses each destination refuses the own ports of the
/// router too. No part is dead for that reason, and a stalled part still is.
#[cfg(debug_assertions)]
#[test]
fn a_strict_policy_is_no_fault() {
    test_host::need_loopback!();
    let refuse = Some(r#"{"default":"refuse","rules":[]}"#);
    for (stall, code) in [("", 0), ("tcp", 69)] {
        let fix = Fixture::with_policy(stall, refuse);
        let path = fix.dir.path();
        let rules = path.join("policy.json");
        let doc = report(&check_with(path, &["--json"], Some(&rules)), code);
        let parts = doc["parts"].as_array().unwrap();
        let refused = parts
            .iter()
            .filter(|p| {
                p["why"]
                    .as_str()
                    .unwrap()
                    .contains("the egress policy refuses it")
            })
            .count();
        assert_eq!(refused, if stall.is_empty() { 2 } else { 1 }, "{doc}");
        let dead: Vec<_> = parts.iter().filter(|p| p["ok"] == false).collect();
        assert_eq!(dead.len(), stall.split_terminator(',').count(), "{doc}");
    }
}

/// A required adapter supplies its own session state. Exercise its actual
/// state callback with a failed session and with a slow reply.
#[tokio::test]
async fn required_network_state() {
    use podnet::network::{Link, Session};
    use podnet::router::{parse, Router};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    let dir = test_host::private_dir().unwrap();
    let config = parse(&format!(
        "networks:\n  local: direct\ndoors:\n  - listen: unix:{}/door\n    via: local\n",
        dir.path().display()
    ))
    .unwrap();
    let router = Arc::new(Router::up(&config).await.unwrap());
    router.open_doors(false).await.unwrap();
    let stalled = Arc::new(AtomicBool::new(false));
    let state = stalled.clone();
    let link = Link::new(Some(router.ways["local"].clone())).with_alive(Arc::new(move || {
        if state.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(2));
        }
        Session::Failed
    }));
    router
        .control
        .keep([("local".into(), link)].into_iter().collect())
        .await;
    let listener = tokio::net::UnixListener::bind(dir.path().join("ctl")).unwrap();
    let server = tokio::spawn(router.serve_control(listener));
    for (slow, code, why) in [(false, 0, "Failed"), (true, 69, "no answer in 1 s")] {
        stalled.store(slow, Ordering::Relaxed);
        let path = dir.path().to_owned();
        let out = tokio::task::spawn_blocking(move || check(&path, &["--json"]))
            .await
            .unwrap();
        let doc = report(&out, code);
        let rows = doc["parts"].as_array().unwrap();
        assert!(
            rows.iter().any(|r| r["kind"] == "network"
                && r["name"] == "local"
                && r["why"] == why
                && r["ok"] == !slow),
            "{doc}"
        );
        assert!(
            rows.iter().any(|r| r["kind"] == "door" && r["ok"] == true),
            "{doc}"
        );
    }
    server.abort();
}

#[test]
fn control_timeout() {
    let dir = test_host::private_dir().unwrap();
    let listener = UnixListener::bind(dir.path().join("ctl")).unwrap();
    let slow = listener.try_clone().unwrap();
    let late = std::thread::spawn(move || {
        let (mut stream, _) = slow.accept().unwrap();
        std::thread::sleep(Duration::from_millis(2300));
        let body = br#"{"alive":true,"parts":[]}"#;
        let _ = write!(
            stream,
            "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(body);
    });
    let out = check(dir.path(), &["--json"]);
    late.join().unwrap();
    let doc = report(&out, 69);
    assert_eq!(doc["parts"][0]["kind"], "control");
    assert!(doc["parts"][0]["why"]
        .as_str()
        .unwrap()
        .contains("control socket did not answer"));
}

#[test]
fn old_router() {
    let dir = test_host::private_dir().unwrap();
    let listener = UnixListener::bind(dir.path().join("ctl")).unwrap();
    let old = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buf = [0; 512];
        while !request.ends_with(b"{}") {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            request.extend_from_slice(&buf[..n]);
        }
        let body = br#"{"error":"the control socket answers /route/status, metrics, guests"}"#;
        write!(
            stream,
            "HTTP/1.0 404 Not Found\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
    });
    let out = check(dir.path(), &[]);
    old.join().unwrap();
    assert_eq!(out.status.code(), Some(64));
    assert!(String::from_utf8(out.stderr)
        .unwrap()
        .contains("does not support --alive"));
}
