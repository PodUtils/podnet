//! `route --check-bind` (P9).

use super::*;
use crate::router::parse;

fn free_port() -> u16 {
    crate::test_host::own_port()
}

fn file(dir: &Path, wire: &str, publish: &[String]) -> Config {
    let mut text = format!(
        "networks:\n  a: direct\ncontrol: unix:{}/r.ctl\nguests:\n  - wire: unix-eth:{}/{wire}\n    net: 192.168.127.0/24\n    via: a\n",
        dir.display(),
        dir.display()
    );
    if !publish.is_empty() {
        text.push_str("    publish:\n");
        for p in publish {
            text.push_str(&format!("      - {p}\n"));
        }
    }
    parse(&text).unwrap()
}

/// Free endpoints pass and can be bound at once after the check; an
/// address that a process holds does not.
#[test]
fn free_endpoints_pass_and_stay_free() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let config = file(
        dir.path(),
        "net.sock",
        &[format!("127.0.0.1:{port}=192.168.127.2:22")],
    );
    let rows = check_bind(&config, Some(&dir.path().join("ready.json")), None);
    assert!(rows.iter().all(|r| r.busy.is_none()), "{rows:?}");
    assert_eq!(rows.len(), 4, "{rows:?}");
    drop(std::net::TcpListener::bind(("127.0.0.1", port)).expect("free after the check"));
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = held.local_addr().unwrap().port();
    let config = file(
        dir.path(),
        "net.sock",
        &[format!("127.0.0.1:{busy_port}=192.168.127.2:22")],
    );
    let rows = check_bind(&config, None, None);
    let row = rows.iter().find(|r| r.stage == Stage::Publish).unwrap();
    assert!(row.busy.is_some(), "{rows:?}");
    // Nothing was written.
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert!(names.is_empty(), "{names:?}");
}

/// Two entries of two guests at one address fail in one check.
#[test]
fn duplicate_publishes_fail_in_one_check() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let text = format!(
        "networks:\n  a: direct\nguests:\n  - wire: unix:{d}/g1.sock\n    net: 10.1.0.0/24\n    via: a\n    publish:\n      - 127.0.0.1:{port}=10.1.0.2:22\n  - wire: unix:{d}/g2.sock\n    net: 10.2.0.0/24\n    via: a\n    publish:\n      - 127.0.0.1:{port}=10.2.0.2:22\n",
        d = dir.path().display()
    );
    let error = parse(&text).unwrap_err().to_string();
    for key in ["guests[0].publish[0]", "guests[1].publish[0]"] {
        assert!(error.contains(key), "{error}");
    }
}

/// A regular file at the wire path and a served control socket are busy;
/// the file stays. A served wire socket is busy and gets no connection.
#[test]
fn busy_unix_paths_stay_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let wire = dir.path().join("net.sock");
    std::fs::write(&wire, "keep").unwrap();
    let ctl = dir.path().join("r.ctl");
    let _live = std::os::unix::net::UnixListener::bind(&ctl).unwrap();
    let rows = check_bind(&file(dir.path(), "net.sock", &[]), None, None);
    let of = |stage| rows.iter().find(|r| r.stage == stage).unwrap();
    assert!(of(Stage::Wire).busy.is_some(), "{rows:?}");
    assert!(of(Stage::Control).busy.is_some(), "{rows:?}");
    assert_eq!(std::fs::read_to_string(&wire).unwrap(), "keep");
    let served = std::os::unix::net::UnixListener::bind(dir.path().join("w2.sock")).unwrap();
    served.set_nonblocking(true).unwrap();
    let rows = check_bind(&file(dir.path(), "w2.sock", &[]), None, None);
    assert!(of_stage(&rows, Stage::Wire).busy.is_some(), "{rows:?}");
    assert!(served.accept().is_err(), "no connection came to the wire");
}

fn of_stage(rows: &[Row], stage: Stage) -> Row {
    rows.iter().find(|r| r.stage == stage).cloned().unwrap()
}

/// The rows of `check` once `stage` is free. A child that another test starts has each
/// socket of this process until its exec, so a socket that was closed can be served for
/// some milliseconds.
fn once_free(stage: Stage, check: impl Fn() -> Vec<Row>) -> Vec<Row> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let rows = check();
        if of_stage(&rows, stage).busy.is_none() || std::time::Instant::now() > end {
            return rows;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// E42 item 8: a control socket that no process serves (a router that a
/// SIGKILL ended, or a stopped router of v0.4.0-beta.27) is free: the start
/// takes it. The check leaves the file as it is.
#[test]
fn a_stale_control_socket_is_free() {
    let dir = tempfile::tempdir().unwrap();
    drop(std::os::unix::net::UnixListener::bind(dir.path().join("r.ctl")).unwrap());
    let rows = once_free(Stage::Control, || {
        check_bind(&file(dir.path(), "net.sock", &[]), None, None)
    });
    assert!(of_stage(&rows, Stage::Control).busy.is_none(), "{rows:?}");
    assert!(dir.path().join("r.ctl").exists());
}

/// E21 finding 11: each doubt is busy, with no change on disk (an old
/// socket that no process serves is free: E44), a directory
/// that this user cannot write, a missing directory, a ready file at the
/// path of a wire or at the config file, and a DNS door whose TCP port a
/// process holds.
#[test]
fn each_doubt_is_busy() {
    crate::test_host::need_loopback!();
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let wire_of = |rows: &[Row]| {
        rows.iter()
            .find(|r| r.stage == Stage::Wire)
            .cloned()
            .unwrap()
    };
    // An old socket that no process serves: stale, free (E44 item 5).
    drop(std::os::unix::net::UnixListener::bind(dir.path().join("net.sock")).unwrap());
    let rows = once_free(Stage::Wire, || {
        check_bind(&file(dir.path(), "net.sock", &[]), None, None)
    });
    assert!(wire_of(&rows).busy.is_none(), "{rows:?}");
    assert!(
        dir.path().join("net.sock").exists(),
        "the check removes nothing"
    );
    // A directory that this user cannot write.
    // SAFETY: geteuid() has no arguments and cannot fail.
    if unsafe { libc::geteuid() } != 0 {
        let closed = dir.path().join("closed");
        std::fs::create_dir(&closed).unwrap();
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o500)).unwrap();
        let rows = check_bind(&file(&closed, "net.sock", &[]), None, None);
        assert!(wire_of(&rows).busy.is_some(), "{rows:?}");
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    // A missing directory.
    let rows = check_bind(&file(&dir.path().join("none"), "net.sock", &[]), None, None);
    assert!(wire_of(&rows).busy.is_some(), "{rows:?}");
    assert!(!dir.path().join("none").exists());
    // The ready file at the path of the wire.
    let rows = check_bind(
        &file(dir.path(), "g2.sock", &[]),
        Some(&dir.path().join("g2.sock")),
        None,
    );
    assert!(rows.iter().any(|r| r.busy.is_some()), "{rows:?}");
    // The ready file at the config file, also through a link.
    let config = dir.path().join("r.yml");
    std::fs::write(&config, "x").unwrap();
    let link = dir.path().join("r-link.yml");
    std::os::unix::fs::symlink(&config, &link).unwrap();
    for ready in [&config, &link] {
        let rows = check_bind(
            &file(dir.path(), "g3.sock", &[]),
            Some(ready),
            Some(&config),
        );
        let row = rows.iter().find(|r| r.stage == Stage::Ready).unwrap();
        assert!(row.busy.is_some(), "{rows:?}");
    }
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "x");
    // Next to the config file: free.
    let rows = check_bind(
        &file(dir.path(), "g3.sock", &[]),
        Some(&dir.path().join("ready.json")),
        Some(&config),
    );
    let row = rows.iter().find(|r| r.stage == Stage::Ready).unwrap();
    assert!(row.busy.is_none(), "{rows:?}");
    let row = ready_row(
        &file(dir.path(), "g3.sock", &[]),
        Some(&config),
        &dir.path().join("ready.json"),
        Default::default,
    );
    assert!(row.busy.unwrap().contains("/proc"));
    // A DNS door: UDP free, TCP of the same port held.
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let text = format!(
        "networks:\n  a: direct\ndoors:\n  - listen: unix:{}/d.sock\n    via: a\n    dns: 127.0.0.1:{port}\n    dns_upstream: 10.0.0.53:53\n",
        dir.path().display()
    );
    let rows = check_bind(&parse(&text).unwrap(), None, None);
    let dns = rows
        .iter()
        .find(|r| r.endpoint.starts_with("dns:"))
        .unwrap();
    assert!(dns.busy.is_some(), "{rows:?}");
    // Port 0: the TCP door takes the port of the UDP one, as at the start.
    // The TCP port of that number can be in use by another program (T-1045).
    let text = text.replace(&format!("127.0.0.1:{port}"), "127.0.0.1:0");
    let free = (0..8).any(|_| {
        let rows = check_bind(&parse(&text).unwrap(), None, None);
        let dns = rows.iter().find(|r| r.endpoint.starts_with("dns:"));
        dns.unwrap().busy.is_none()
    });
    assert!(free);
}

/// E44 item 5: the check reads `/proc/net/unix` and never connects. A
/// served wire (bound in a staging directory and moved, as the router
/// binds it), a served control socket and a door socket of a process are
/// busy; a stale socket is free; no socket gets a connection.
#[test]
fn the_check_never_connects() {
    use std::os::fd::AsRawFd as _;
    let dir = tempfile::tempdir().unwrap();
    let wire = crate::router::guest::wire::bind_seqpacket(&dir.path().join("net.sock")).unwrap();
    let ctl = std::os::unix::net::UnixListener::bind(dir.path().join("r.ctl")).unwrap();
    ctl.set_nonblocking(true).unwrap();
    let rows = check_bind(&file(dir.path(), "net.sock", &[]), None, None);
    assert!(of_stage(&rows, Stage::Wire).busy.is_some(), "{rows:?}");
    assert!(of_stage(&rows, Stage::Control).busy.is_some(), "{rows:?}");
    assert!(
        ctl.accept().is_err(),
        "a connection came to the control socket"
    );
    // SAFETY: accept4 on a listening socket, no address, non-blocking.
    let got = unsafe {
        libc::accept4(
            wire.as_raw_fd(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            libc::SOCK_NONBLOCK,
        )
    };
    assert!(got < 0, "a connection came to the wire");
    // A stale socket in another directory: free.
    let other = tempfile::tempdir().unwrap();
    drop(std::os::unix::net::UnixListener::bind(other.path().join("r.ctl")).unwrap());
    let rows = once_free(Stage::Control, || {
        check_bind(&file(other.path(), "net.sock", &[]), None, None)
    });
    assert!(of_stage(&rows, Stage::Control).busy.is_none(), "{rows:?}");
}

/// T-918: two routers that found one stale path: the second bind of the wire
/// does not take the socket of the first one.
#[test]
fn a_second_bind_of_a_wire_does_not_replace_the_first() {
    use crate::router::guest::wire::{bind_seqpacket, connect_seqpacket};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("net.sock");
    let _first = bind_seqpacket(&path).unwrap();
    let err = bind_seqpacket(&path).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse, "{err}");
    connect_seqpacket(&path).expect("the first wire answers");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

/// E46 item 5: the names of `/proc/net/unix` keep each byte. A directory
/// whose name holds two spaces side by side, with a live wire as the
/// router binds it: busy; a stale socket there: free.
#[test]
fn a_name_with_two_spaces_keeps_its_bytes() {
    let top = tempfile::tempdir().unwrap();
    let dir = top.path().join("a  b");
    std::fs::create_dir(&dir).unwrap();
    let _wire = crate::router::guest::wire::bind_seqpacket(&dir.join("net.sock")).unwrap();
    let rows = check_bind(&file(&dir, "net.sock", &[]), None, None);
    assert!(of_stage(&rows, Stage::Wire).busy.is_some(), "{rows:?}");
    let other = top.path().join("c  d");
    std::fs::create_dir(&other).unwrap();
    drop(std::os::unix::net::UnixListener::bind(other.join("r.ctl")).unwrap());
    let rows = once_free(Stage::Control, || {
        check_bind(&file(&other, "net.sock", &[]), None, None)
    });
    assert!(of_stage(&rows, Stage::Control).busy.is_none(), "{rows:?}");
}

/// E48 item 4: a bound socket of any type holds its path (a datagram
/// socket too); the line parser takes the 7 fields and the name as it is.
#[test]
fn a_bound_datagram_socket_is_busy() {
    let dir = tempfile::tempdir().unwrap();
    let name = |line: &[u8]| crate::net::unix_table::parse_line(line).map(|entry| entry.name);
    let _held = std::os::unix::net::UnixDatagram::bind(dir.path().join("r.ctl")).unwrap();
    let rows = check_bind(&file(dir.path(), "net.sock", &[]), None, None);
    assert!(of_stage(&rows, Stage::Control).busy.is_some(), "{rows:?}");
    assert_eq!(
        name(b"0000000000000000: 00000002 00000000 00010000 0001 01    42 /a  b/c"),
        Some(Some(b"/a  b/c".to_vec()))
    );
    assert_eq!(
        name(b"0000000000000000: 00000002 00000000 00000000 0002 01 4242"),
        Some(None)
    );
    assert_eq!(name(b"b/c continues a name"), None);
}

/// E50 item 3: a staging name is tested before the rule of relative names.
/// A socket bound as `.pnb-1/s` (relative) and moved to `r.ctl`: busy.
#[test]
fn a_relative_staging_name_is_busy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("r.ctl");
    assert!(super::served(&path, &[b".pnb-1/s".to_vec()]));
    // An absolute staging name in another directory: not this socket.
    let other = tempfile::tempdir().unwrap();
    let name = format!("{}/.pnb-1/s", other.path().display()).into_bytes();
    assert!(!super::served(&path, &[name]));
    // An absolute staging name in this directory: busy.
    let name = format!("{}/.pnb-1/s", dir.path().display()).into_bytes();
    assert!(super::served(&path, &[name]));
}

/// The namespaces of `systemd --user` cannot be read. One socket that both
/// tables have says that it is the same network; a table with others is a doubt.
#[test]
fn a_shared_socket_shows_the_same_network() {
    let table = |inodes: &[u64]| -> Vec<unix_table::Entry> {
        let line = |i| format!("0000000000000000: 00000002 00000000 00010000 0001 01 {i} /a");
        let parse = |i| unix_table::parse_line(line(i).as_bytes()).unwrap();
        inodes.iter().map(|i| parse(*i)).collect()
    };
    let known = table(&[1, 2, 3]);
    for (other, same) in [(&[3, 9][..], true), (&[], true), (&[8, 9], false)] {
        assert_eq!(
            super::same_network(&table(other), &known),
            same,
            "{other:?}"
        );
    }
}

/// A process in another namespace (a container of this user) holds the wire:
/// busy. Its socket with the name of the stale control socket is in another
/// directory: the stale one is free.
#[test]
fn a_wire_in_another_namespace_is_busy() {
    for namespaces in ["-rn", "-rnm"] {
        wire_in(namespaces);
    }
}

fn wire_in(namespaces: &str) {
    use std::io::BufRead as _;
    use std::process::{Command, Stdio};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wire");
    let other = dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    drop(std::os::unix::net::UnixListener::bind(dir.path().join("r.ctl")).unwrap());
    let listener = r#"
import socket
import sys
with socket.socket(socket.AF_UNIX) as server, socket.socket(socket.AF_UNIX) as other:
    server.bind(sys.argv[1])
    server.listen()
    other.bind(sys.argv[2])
    print("ready", flush=True)
    sys.stdin.read()
"#;
    let mut child = Command::new("unshare")
        .args([namespaces, "python3", "-c", listener])
        .args([&path, &other.join("r.ctl")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    if line.is_empty() {
        let _ = child.wait();
        eprintln!("skip: no network namespace");
        return;
    }
    let rows = check_bind(&file(dir.path(), "wire", &[]), None, None);
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(of_stage(&rows, Stage::Wire).busy.is_some(), "{rows:?}");
    assert!(of_stage(&rows, Stage::Control).busy.is_none(), "{rows:?}");
}
