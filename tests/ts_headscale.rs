//! T-114: the `tailscaled` sidecar against a stand-in tailnet of headscale
//! and real `tailscaled` nodes (`pod-testkit`, feature `headscale`). The
//! peer node is the sidecar of podnet; the target node sends each
//! connection to its tailnet address to a service on the loopback.
//!
//! * `podnet net tailscale --socket SOCK`: SOCKS5 and HTTP CONNECT to the
//!   service through the door.
//! * `podnet pod -x tailscale:SOCK -- curl`: the program reaches the
//!   service through the tailnet.
//! * T-115: `podnet route` with a `tailscale:SOCK` network and a group of
//!   it: `--check` reads the login state, and a door of each reaches the
//!   service. `podnet forward --network tailscale:SOCK` reaches it too.
//!
//! Each test prints one line `ts-headscale: ...` that the workflow
//! ts-headscale.yml must read, so that a skip cannot pass. The programs are
//! in `POD_TESTKIT_HEADSCALE_BIN`, else in `PATH`; a host without them
//! skips, unless `POD_TESTKIT_HEADSCALE=required`. `TS_HS_PLANT=unknown-key`
//! makes each test fail.

#[path = "ts_headscale/common.rs"]
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddrV4;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use pod_testkit::{need_headscale, need_loopback};

/// A command with no proxy of the environment.
fn podnet() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    for var in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("NO_PROXY", "*").stdin(Stdio::null());
    cmd
}

/// The door of `net tailscale`; its drop stops it.
struct Door(Child);

impl Drop for Door {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start `cmd`, and wait for `count` lines of its output that start with
/// `ready`. Then drain the rest of the output, so that a write never blocks.
fn started(mut cmd: Command, ready: &str, count: usize) -> Door {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("podnet starts");
    let out = child.stdout.take().unwrap();
    let mut started = Door(child);
    let mut lines = BufReader::new(out).lines();
    let mut seen = 0;
    while seen < count {
        match lines.next() {
            Some(Ok(line)) if line.starts_with(ready) => seen += 1,
            Some(Ok(_)) => continue,
            _ => {
                let status = started.0.wait().unwrap();
                panic!("podnet ended before its line {ready:?} came {count} times: {status}");
            }
        }
    }
    std::thread::spawn(move || for _ in lines {});
    started
}

/// Start `podnet net tailscale` on the socket of the peer, with the door on
/// the unix socket `door`, and wait for its line `podnet: proxy`.
fn door(socket: &Path, door: &Path) -> Door {
    let mut cmd = podnet();
    cmd.args(["net", "tailscale", "--run-for", "600", "--socket"])
        .arg(socket)
        .arg("--listen")
        .arg(format!("unix:{}", door.display()));
    started(cmd, "podnet: proxy", 1)
}

/// A connection to the door with a bound on each read.
fn connect(door: &Path) -> UnixStream {
    let s = UnixStream::connect(door).unwrap_or_else(|e| panic!("connect {}: {e}", door.display()));
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    s
}

/// A GET on an open tunnel, and the whole reply.
fn get(mut s: UnixStream) -> Vec<u8> {
    s.write_all(b"GET / HTTP/1.1\r\nHost: service\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut reply = Vec::new();
    s.read_to_end(&mut reply).unwrap();
    reply
}

/// SOCKS5 CONNECT to `to` through the door (RFC 1928, no authentication).
fn socks5(door: &Path, to: SocketAddrV4) -> Vec<u8> {
    let mut s = connect(door);
    s.write_all(&[5, 1, 0]).unwrap();
    let mut method = [0u8; 2];
    s.read_exact(&mut method).unwrap();
    assert_eq!(method, [5, 0], "the door chose no authentication");
    let mut ask = vec![5, 1, 0, 1];
    ask.extend_from_slice(&to.ip().octets());
    ask.extend_from_slice(&to.port().to_be_bytes());
    s.write_all(&ask).unwrap();
    let mut head = [0u8; 4];
    s.read_exact(&mut head).unwrap();
    assert_eq!(
        head[..2],
        [5, 0],
        "the SOCKS5 reply code of the door to {to}"
    );
    let rest = match head[3] {
        1 => 6,
        4 => 18,
        3 => {
            let mut n = [0u8; 1];
            s.read_exact(&mut n).unwrap();
            usize::from(n[0]) + 2
        }
        other => panic!("the SOCKS5 reply has the address type {other}"),
    };
    let mut bound = vec![0u8; rest];
    s.read_exact(&mut bound).unwrap();
    get(s)
}

/// HTTP CONNECT to `to` through the door.
fn http_connect(door: &Path, to: SocketAddrV4) -> Vec<u8> {
    let mut s = connect(door);
    s.write_all(format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n\r\n").as_bytes())
        .unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    assert!(
        head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200"),
        "CONNECT {to}: {head}"
    );
    get(s)
}

#[test]
fn net_tailscale_door_reaches_a_service_of_a_peer() {
    need_loopback!();
    let tools = need_headscale!();
    let net = common::tailnet(&tools);
    let to = common::reach(&net, common::service());
    let path = net.headscale.dir().join("door.sock");
    let _door = door(&net.peer.socket(), &path);

    assert_eq!(common::body_of(&socks5(&path, to)), common::BODY);
    eprintln!("ts-headscale: net tailscale gave SOCKS5 to a service of a peer");
    assert_eq!(common::body_of(&http_connect(&path, to)), common::BODY);
    eprintln!("ts-headscale: net tailscale gave HTTP CONNECT to a service of a peer");
}

#[test]
fn pod_through_tailscale_reaches_a_service_of_a_peer() {
    need_loopback!();
    let tools = need_headscale!();
    let net = common::tailnet(&tools);
    let to = common::reach(&net, common::service());
    let out = podnet()
        .arg("pod")
        .arg("-x")
        .arg(format!("tailscale:{}", net.peer.socket().display()))
        .args(["--", "curl", "--noproxy", "*", "-fsS", "--max-time", "60"])
        .arg(format!("http://{to}/"))
        .output()
        .expect("podnet pod starts");
    assert!(
        out.status.success(),
        "podnet pod -x tailscale: exited with {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), common::BODY);
    eprintln!("ts-headscale: pod -x tailscale reached a service of a peer");
}

/// T-115: the tailnet as a network of the router, as the `via` of a door
/// and as the member of a group, and as the network of a forward.
#[test]
fn route_and_forward_through_a_tailnet_network_reach_a_service_of_a_peer() {
    need_loopback!();
    let tools = need_headscale!();
    let net = common::tailnet(&tools);
    let to = common::reach(&net, common::service());
    let dir = net.headscale.dir();
    let socket = net.peer.socket();
    let (by_net, by_group) = (dir.join("route-net.sock"), dir.join("route-group.sock"));
    let file = dir.join("router.yml");
    std::fs::write(
        &file,
        format!(
            "networks:\n  tail: tailscale:{}\n  home: direct\ngroups:\n  g: tail*1\n\
             doors:\n  - listen: unix:{}\n    via: tail\n  - listen: unix:{}\n    via: g\n",
            socket.display(),
            by_net.display(),
            by_group.display()
        ),
    )
    .unwrap();

    let check = podnet()
        .args(["route", "--check", "--config"])
        .arg(&file)
        .output()
        .expect("podnet route --check starts");
    let stdout = String::from_utf8_lossy(&check.stdout);
    assert!(
        check.status.success(),
        "podnet route --check: {}: {stdout}{}",
        check.status,
        String::from_utf8_lossy(&check.stderr)
    );
    let row = format!(
        "podnet: route  tailnet tail: socket={} BackendState=Running tailnet=",
        socket.display()
    );
    assert!(
        stdout.lines().any(|line| line.starts_with(&row)),
        "no row {row:?} in: {stdout}"
    );
    eprintln!("ts-headscale: route --check read the tailnet network as Running");

    let mut cmd = podnet();
    cmd.args(["route", "--run-for", "600", "--config"])
        .arg(&file);
    let _router = started(cmd, "podnet: route  door ", 2);
    for door in [&by_net, &by_group] {
        assert_eq!(
            common::body_of(&socks5(door, to)),
            common::BODY,
            "{}",
            door.display()
        );
        assert_eq!(
            common::body_of(&http_connect(door, to)),
            common::BODY,
            "{}",
            door.display()
        );
    }
    eprintln!(
        "ts-headscale: route gave a tailnet network and a group of it to a service of a peer"
    );

    let local = dir.join("forward.sock");
    let mut cmd = podnet();
    cmd.args(["forward", "--run-for", "600", "--network"])
        .arg(format!("tailscale:{}", socket.display()))
        .arg("-L")
        .arg(format!("unix:{}={to}", local.display()));
    let _forward = started(cmd, "podnet: forward  unix:", 1);
    assert_eq!(common::body_of(&get(connect(&local))), common::BODY);
    eprintln!("ts-headscale: forward --network tailscale reached a service of a peer");
}
