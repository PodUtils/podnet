//! T-452: the error paths of `podnet pod`. A program in a pod sees a failed
//! connect as `ECONNREFUSED` or a reset; podnet names the cause in one line.
//! Each row runs on each backend that the host has: the program connects
//! to one target two times, and the row checks the end within a limit, the
//! exit code, and each cause in exactly one line of stderr.

use std::process::Command;
use std::time::{Duration, Instant};

/// The program: connect to HOST PORT two times; print one word for each
/// try (ok, refused, reset, or the errno); exit 0.
const CLIENT: &str = r#"
import errno, socket, sys
for _ in range(2):
    s = socket.socket()
    s.settimeout(10)
    try:
        s.connect((sys.argv[1], int(sys.argv[2])))
        s.sendall(b"GET / HTTP/1.0\r\n\r\n")
        print("ok" if s.recv(1) else "reset")
    except ConnectionRefusedError:
        print("refused")
    except ConnectionResetError:
        print("reset")
    except OSError as e:
        print(errno.errorcode.get(e.errno, str(e)))
    s.close()
"#;

/// The backends that `podnet pod doctor` finds on this host.
fn backends() -> Vec<&'static str> {
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["pod", "doctor", "--json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    [
        ("seccomp", "backend_seccomp"),
        ("netns", "backend_netns"),
        ("netns-kernel", "backend_netns_kernel"),
    ]
    .into_iter()
    .filter(|(_, key)| report[*key] == serde_json::Value::Bool(true))
    .map(|(name, _)| name)
    .collect()
}

fn python3() -> bool {
    Command::new("python3")
        .arg("-V")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// One row: the flags of the pod, the target, and the text of the one
/// line that names the cause (`None`: the program's own `ECONNREFUSED` names
/// the cause, so no line of podnet says "Connection refused"; a host with
/// the loopback down gets a line with its true cause).
struct Row {
    name: &'static str,
    flags: Vec<String>,
    target: (String, u16),
    cause: Option<String>,
}

#[test]
fn each_failed_connect_names_its_cause_once() {
    if !python3() {
        eprintln!("skip: no python3 on this host");
        return;
    }
    let backends = backends();
    if backends.is_empty() {
        eprintln!("skip: no pod backend on this host");
        return;
    }
    // Port 1 of the loopback: nothing listens, and no bind is needed (a
    // restricted host refuses each bind of AF_INET).
    let dead: std::net::SocketAddr = "127.0.0.1:1".parse().unwrap();
    let rows = [
        Row {
            name: "a name with no answer",
            flags: vec!["-x".into(), "direct".into()],
            target: ("nowhere.invalid".into(), 80),
            cause: Some("upstream for nowhere.invalid:80 failed".into()),
        },
        Row {
            name: "a reject rule",
            flags: vec![
                "-x".into(),
                "direct".into(),
                "-r".into(),
                "domain:lab.test=reject".into(),
            ],
            target: ("lab.test".into(), 80),
            cause: Some("refused by the rule domain:lab.test=reject".into()),
        },
        Row {
            name: "a dead upstream",
            flags: vec!["-x".into(), format!("socks5h://{dead}")],
            target: ("lab.test".into(), 80),
            cause: Some(format!("the upstream {dead} does not answer")),
        },
        Row {
            name: "a refused connect on the loopback",
            flags: vec!["-x".into(), "direct".into()],
            target: ("127.0.0.1".into(), dead.port()),
            cause: None,
        },
    ];
    let mut faults = Vec::new();
    for backend in &backends {
        for row in &rows {
            let start = Instant::now();
            let out = Command::new("timeout")
                .arg("60")
                .arg(env!("CARGO_BIN_EXE_podnet"))
                .args(["pod", "--backend", backend])
                .args(&row.flags)
                .args(["--", "python3", "-I", "-c", CLIENT])
                .arg(&row.target.0)
                .arg(row.target.1.to_string())
                .env_remove("PODNET_NETNS_QUIET")
                .env_remove("HTTPS_PROXY")
                .env_remove("https_proxy")
                .env_remove("HTTP_PROXY")
                .env_remove("http_proxy")
                .env_remove("ALL_PROXY")
                .env_remove("all_proxy")
                .env_remove("NO_PROXY")
                .env_remove("no_proxy")
                .output()
                .unwrap();
            let took = start.elapsed();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let id = format!("{backend}, {}", row.name);
            let seen: Vec<&str> = stdout.lines().collect();
            let podnet_lines: Vec<&str> = stderr
                .lines()
                .filter(|l| l.starts_with("podnet") && !l.contains(" backend: "))
                .collect();
            if took > Duration::from_secs(30) {
                faults.push(format!("{id}: took {took:?}"));
            }
            if out.status.code() != Some(0) {
                faults.push(format!("{id}: exit {:?}; {stderr}", out.status.code()));
            }
            // The program fails each try, and does not wait for its limit.
            if seen.len() != 2 || seen.iter().any(|w| !matches!(*w, "refused" | "reset")) {
                faults.push(format!("{id}: the program saw {seen:?}"));
            }
            match &row.cause {
                Some(cause) => {
                    let lines = podnet_lines
                        .iter()
                        .filter(|l| l.contains(cause.as_str()))
                        .count();
                    if lines != 1 || podnet_lines.len() != 1 {
                        faults.push(format!(
                            "{id}: want one line with {cause:?}; got {podnet_lines:?}"
                        ));
                    }
                }
                None if podnet_lines
                    .iter()
                    .any(|l| l.contains("Connection refused")) =>
                {
                    faults.push(format!(
                        "{id}: a second line for the refusal: {podnet_lines:?}"
                    ));
                }
                None => {}
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// T-499: `/etc/resolv.conf` is a mount of a deleted file (the lab
/// `no-proxy-no-dns` of pod-lab; a container whose file was replaced). The
/// pod cannot mount its own file there; the program still resolves each name
/// through the pod, on each backend. Two host files: no nameserver (glibc
/// asks 127.0.0.1), and the file of systemd-resolved (127.0.0.53, edns0) of
/// the GitHub runner, where glibc takes an answer only from 127.0.0.53.
#[test]
fn a_resolv_conf_of_a_deleted_file_still_resolves() {
    if !python3() {
        eprintln!("skip: no python3 on this host");
        return;
    }
    let ok = |args: &[&str]| {
        Command::new("unshare")
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !ok(&["-rm", "true"]) {
        eprintln!("skip: no user and mount namespace on this host");
        return;
    }
    for conf in [
        "options attempts:1 timeout:1",
        "nameserver 127.0.0.53\\noptions edns0 trust-ad attempts:1 timeout:1\\nsearch .",
    ] {
        resolves_with_a_deleted_resolv_conf(conf);
    }
}

fn resolves_with_a_deleted_resolv_conf(conf: &str) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("resolv.conf");
    let script = format!(
        r#"set -e
printf '{conf}\\n' > "{file}"
target=$(readlink -f /etc/resolv.conf)
mount --bind "{file}" "$target"
rm "{file}"
grep -q " $target " /proc/self/mountinfo
for b in "$@"; do
  echo "backend $b"
  timeout 60 "{podnet}" pod --backend "$b" -x direct -- python3 -I -c '
import socket
try:
    print("resolved", socket.getaddrinfo("lab.test", 80)[0][4][0])
except OSError as e:
    print("failed", e)' || echo "exit $?"
done
"#,
        file = file.display(),
        podnet = env!("CARGO_BIN_EXE_podnet"),
    );
    let out = Command::new("unshare")
        .args(["-rm", "sh", "-c", &script, "sh"])
        .args(backends())
        .env_remove("HTTPS_PROXY")
        .env_remove("https_proxy")
        .env_remove("HTTP_PROXY")
        .env_remove("http_proxy")
        .env_remove("ALL_PROXY")
        .env_remove("all_proxy")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    let mut faults = Vec::new();
    for block in stdout.split("backend ").skip(1) {
        let backend = block.lines().next().unwrap_or("");
        // A backend that the user namespace refuses exits 3 with its reason.
        if block.contains("exit 3") {
            eprintln!("{backend}: the namespace refuses the backend");
            continue;
        }
        if !block.contains("resolved 198.18.") {
            faults.push(format!("{conf:?}, {backend}: {block}"));
        }
    }
    assert!(faults.is_empty(), "{}\n{stderr}", faults.join("\n"));
}

/// T-482: each refusal of the netns backends gives one line of podnet with
/// its cause, and its exit code. Where the namespaces are refused, the probe
/// before the start gives the cause and the next step (GitHub #740); before
/// T-482, the parent added a false second line ("write uid/gid maps: the
/// child died before it named its namespace").
#[test]
fn each_refusal_of_the_netns_backend_is_one_line() {
    let backends = backends();
    if !backends.contains(&"netns") {
        eprintln!("skip: no netns backend on this host");
        return;
    }
    let podnet = env!("CARGO_BIN_EXE_podnet");
    // In a user namespace, its root may lower the limits of new namespaces.
    let refused = format!(
        "echo 0 > /proc/sys/user/max_net_namespaces && echo 0 > /proc/sys/user/max_user_namespaces && exec {podnet} \"$@\""
    );
    let ns_ok = Command::new("unshare")
        .args(["-rU", "sh", "-c", &refused, "sh", "--version"])
        .output()
        .is_ok_and(|o| o.status.success());
    let rows: [(&str, bool, &[&str], i32, &str); 3] = [
        (
            "the namespaces are refused",
            true,
            &["pod", "--backend", "netns", "-x", "direct", "--", "true"],
            3,
            "the netns backend cannot run here (unshare(NEWUSER|NEWNET): ",
        ),
        (
            "the program does not exist",
            false,
            &[
                "pod",
                "--backend",
                "netns",
                "-x",
                "direct",
                "--",
                "/nonexistent/prog",
            ],
            3,
            "No such file or directory",
        ),
        (
            "a flag of the seccomp backend",
            false,
            &[
                "pod",
                "--backend",
                "netns",
                "-x",
                "direct",
                "--inbound-dir",
                "/tmp",
                "--",
                "true",
            ],
            64,
            "--inbound-dir works with --backend seccomp only",
        ),
    ];
    let mut faults = Vec::new();
    for (name, in_userns, args, code, cause) in rows {
        let mut cmd = if in_userns {
            if !ns_ok {
                eprintln!("skip {name}: no user namespace for the limits");
                continue;
            }
            let mut c = Command::new("unshare");
            c.args(["-rU", "sh", "-c", &refused, "sh"]).args(args);
            c
        } else {
            let mut c = Command::new(podnet);
            c.args(args);
            c
        };
        for var in [
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "ALL_PROXY",
            "all_proxy",
            "NO_PROXY",
            "no_proxy",
        ] {
            cmd.env_remove(var);
        }
        let out = cmd.output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        let lines: Vec<&str> = stderr.lines().filter(|l| l.starts_with("podnet")).collect();
        if out.status.code() != Some(code) {
            faults.push(format!(
                "{name}: exit {:?}, want {code}: {stderr}",
                out.status.code()
            ));
        }
        if lines.len() != 1 || !lines[0].contains(cause) {
            faults.push(format!(
                "{name}: want one line with {cause:?}; got {lines:?}"
            ));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// T-516 (GitHub #690): a program that cannot run gives exit 3 and one
/// line that names it, on each backend. The seccomp backend exited 127
/// with no line for a path with a `/`.
#[test]
fn a_program_that_cannot_run_exits_3_with_one_line() {
    let backends = backends();
    if backends.is_empty() {
        eprintln!("skip: no pod backend on this host");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::write(&plain, "#!/bin/sh\n").unwrap();
    // T-516: a file with an execute bit that the kernel cannot run
    // (ENOEXEC: no `#!` and no ELF header); pod-hold v0.83.0 reports the
    // errno of `execve`.
    let foreign = dir.path().join("foreign");
    std::fs::write(&foreign, b"\x00\x01\x02not a program\n").unwrap();
    std::fs::set_permissions(
        &foreign,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let rows = [
        ("/nonexistent/prog".to_owned(), "No such file or directory"),
        (dir.path().display().to_string(), "Permission denied"),
        (plain.display().to_string(), "Permission denied"),
        ("podnet-no-such-program".to_owned(), "is not in PATH"),
        (foreign.display().to_string(), "Exec format error"),
    ];
    let mut faults = Vec::new();
    for backend in &backends {
        for (program, cause) in &rows {
            let out = Command::new("timeout")
                .arg("60")
                .arg(env!("CARGO_BIN_EXE_podnet"))
                .args(["pod", "--backend", backend, "-x", "direct", "--", program])
                .env_remove("PODNET_NETNS_QUIET")
                // The proxy variables of the host give a line of their own
                // ("the program does not get HTTPS_PROXY ...").
                .env_remove("HTTPS_PROXY")
                .env_remove("https_proxy")
                .env_remove("HTTP_PROXY")
                .env_remove("http_proxy")
                .env_remove("ALL_PROXY")
                .env_remove("all_proxy")
                .env_remove("NO_PROXY")
                .env_remove("no_proxy")
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr);
            let lines: Vec<&str> = stderr
                .lines()
                .filter(|l| l.starts_with("podnet") && !l.contains(" backend: "))
                .collect();
            let named = lines
                .iter()
                .filter(|l| l.contains(program.as_str()) && l.contains(cause))
                .count();
            if out.status.code() != Some(3) || named != 1 || lines.len() != 1 {
                faults.push(format!(
                    "{backend}, {program}: exit {:?}, want 3 and one line with {cause:?}; got {lines:?}",
                    out.status.code()
                ));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The program of the timed rows: connect to HOST PORT two times, as
/// `CLIENT`; print one word for each try and its seconds. The netns-kernel
/// backend accepts the connect first, and resets it.
const TIMED_CLIENT: &str = r#"
import errno, socket, sys, time
for _ in range(2):
    s = socket.socket()
    s.settimeout(10)
    start = time.monotonic()
    try:
        s.connect((sys.argv[1], int(sys.argv[2])))
        s.sendall(b"GET / HTTP/1.0\r\n\r\n")
        word = "ok" if s.recv(1) else "reset"
    except ConnectionRefusedError:
        word = "refused"
    except ConnectionResetError:
        word = "reset"
    except OSError as e:
        word = errno.errorcode.get(e.errno, str(e))
    print(word, "%.3f" % (time.monotonic() - start))
    s.close()
"#;

/// Run `TIMED_CLIENT` to `target` in a pod on `backend` with `flags`.
/// Return the words of the program, the longest connect, the lines of
/// podnet on stderr, and the exit code.
fn timed_pod(
    backend: &str,
    flags: &[String],
    target: (&str, u16),
) -> (Vec<String>, f64, Vec<String>, Option<i32>) {
    let mut cmd = Command::new("timeout");
    cmd.arg("60")
        .arg(env!("CARGO_BIN_EXE_podnet"))
        .args(["pod", "--backend", backend])
        .args(flags)
        .args(["--", "python3", "-I", "-c", TIMED_CLIENT])
        .arg(target.0)
        .arg(target.1.to_string())
        .env_remove("PODNET_NETNS_QUIET");
    for var in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
        "NO_PROXY",
        "no_proxy",
    ] {
        cmd.env_remove(var);
    }
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut words = Vec::new();
    let mut longest = 0f64;
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        words.push(parts.next().unwrap_or("").to_string());
        let took: f64 = parts.next().and_then(|t| t.parse().ok()).unwrap_or(99.0);
        longest = longest.max(took);
    }
    let lines = stderr
        .lines()
        .filter(|l| l.starts_with("podnet") && !l.contains(" backend: "))
        .map(str::to_string)
        .collect();
    (words, longest, lines, out.status.code())
}

/// A TCP upstream on the loopback that does not answer: a listener with a
/// backlog of 0 and a full accept queue. The kernel drops each next SYN,
/// so a connect times out. `None` where the host gives no such listener.
fn silent_upstream() -> Option<(std::os::fd::OwnedFd, Vec<std::net::TcpStream>, u16)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let raw = std::os::fd::AsRawFd::as_raw_fd(&fd);
    let mut addr: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    addr.sin_family = libc::AF_INET as libc::sa_family_t;
    addr.sin_addr.s_addr = u32::from(std::net::Ipv4Addr::LOCALHOST).to_be();
    let len = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    let ptr = &mut addr as *mut libc::sockaddr_in as *mut libc::sockaddr;
    if unsafe { libc::bind(raw, ptr, len) } != 0 || unsafe { libc::listen(raw, 0) } != 0 {
        return None;
    }
    let mut got = len;
    if unsafe { libc::getsockname(raw, ptr, &mut got) } != 0 {
        return None;
    }
    let port = u16::from_be(addr.sin_port);
    let at = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
    let limit = Duration::from_millis(300);
    let mut fillers = Vec::new();
    for _ in 0..4 {
        match std::net::TcpStream::connect_timeout(&at, limit) {
            Ok(s) => fillers.push(s),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => return Some((fd, fillers, port)),
            Err(_) => return None,
        }
    }
    None
}

/// T-699 (GitHub #835): an upstream that timed out at the start makes each
/// connect through it fail at once (`ECONNREFUSED`, or a reset on
/// netns-kernel), and the warning of the start is the one line. Before, each
/// connect waited 30 s and gave a second line ("upstream connect timed out
/// after 30s"). The rows are the kinds of a TCP upstream.
#[test]
fn a_silent_upstream_refuses_each_connect_at_once() {
    if !python3() {
        eprintln!("skip: no python3 on this host");
        return;
    }
    let backends = backends();
    if backends.is_empty() {
        eprintln!("skip: no pod backend on this host");
        return;
    }
    let Some((_listener, _fillers, port)) = silent_upstream() else {
        eprintln!("skip: no silent listener on the loopback of this host");
        return;
    };
    let mut faults = Vec::new();
    for backend in &backends {
        for scheme in ["socks5h", "http", "https"] {
            let flags = vec!["-x".to_string(), format!("{scheme}://127.0.0.1:{port}")];
            let (words, longest, lines, code) = timed_pod(backend, &flags, ("lab.test", 80));
            let id = format!("{backend}, {scheme}");
            if code != Some(0) {
                faults.push(format!("{id}: exit {code:?}; {lines:?}"));
            }
            if words.len() != 2
                || words
                    .iter()
                    .any(|w| !matches!(w.as_str(), "refused" | "reset"))
            {
                faults.push(format!("{id}: the program saw {words:?}"));
            }
            if longest >= 1.0 {
                faults.push(format!("{id}: a connect took {longest} s"));
            }
            let warning = format!("the upstream 127.0.0.1:{port} does not answer");
            if lines.len() != 1 || !lines[0].contains(&warning) {
                faults.push(format!("{id}: want the warning only; got {lines:?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// A SOCKS5 proxy on a unix socket that refuses each target (reply 0x05,
/// connection refused).
fn refusing_socks5(path: &std::path::Path) {
    use std::io::{Read, Write};
    let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { return };
            std::thread::spawn(move || {
                let mut head = [0u8; 2];
                c.read_exact(&mut head)?;
                let mut methods = vec![0u8; head[1] as usize];
                c.read_exact(&mut methods)?;
                c.write_all(&[5, 0])?;
                let mut req = [0u8; 4];
                c.read_exact(&mut req)?;
                let len = match req[3] {
                    1 => 4,
                    4 => 16,
                    _ => {
                        let mut n = [0u8; 1];
                        c.read_exact(&mut n)?;
                        n[0] as usize
                    }
                };
                let mut rest = vec![0u8; len + 2];
                c.read_exact(&mut rest)?;
                c.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0])?;
                std::io::Result::Ok(())
            });
        }
    });
}

/// T-700 (GitHub #836): a refused target gives one line of podnet, once
/// for each target, through each kind of upstream. Before, `-x direct` gave
/// no line without `-v`. The direct row dials an address of this host that
/// is not the loopback (the kernel of the program connects a loopback
/// address itself, and podnet sees no connect).
#[test]
fn a_refused_target_gives_one_line_for_each_upstream() {
    if !python3() {
        eprintln!("skip: no python3 on this host");
        return;
    }
    let backends = backends();
    if backends.is_empty() {
        eprintln!("skip: no pod backend on this host");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("refusing.sock");
    refusing_socks5(&sock);
    let mut rows = vec![(
        "a SOCKS5 proxy that refuses the target",
        format!("socks5h+unix:{}", sock.display()),
        ("lab.test".to_string(), 80u16),
    )];
    // An address of this host that is not the loopback, and a port of it
    // that refuses each connect: a bound socket that does not listen.
    let own = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr())
        .ok()
        .map(|a| a.ip())
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified());
    let held = own.and_then(|ip| {
        let socket = tokio::net::TcpSocket::new_v4().ok()?;
        socket.bind(std::net::SocketAddr::new(ip, 0)).ok()?;
        let at = socket.local_addr().ok()?;
        Some((socket, at))
    });
    match &held {
        Some((_, at)) => rows.push((
            "direct to a refused target",
            "direct".to_string(),
            (at.ip().to_string(), at.port()),
        )),
        None => eprintln!("skip the row of direct: no address of this host"),
    }
    let mut faults = Vec::new();
    for backend in &backends {
        for (name, upstream, target) in &rows {
            let flags = vec!["-x".to_string(), upstream.clone()];
            let (words, _, lines, code) = timed_pod(backend, &flags, (&target.0, target.1));
            let id = format!("{backend}, {name}");
            let cause = format!("upstream for {}:{} failed", target.0, target.1);
            if code != Some(0) {
                faults.push(format!("{id}: exit {code:?}; {lines:?}"));
            }
            if words.len() != 2
                || words
                    .iter()
                    .any(|w| !matches!(w.as_str(), "refused" | "reset"))
            {
                faults.push(format!("{id}: the program saw {words:?}"));
            }
            if lines.len() != 1 || !lines[0].contains(&cause) {
                faults.push(format!("{id}: want one line with {cause:?}; got {lines:?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// T-729: the pod probes the first hop of a chain at the start, as a
/// single upstream: this host dials it. A silent first hop gives the one
/// warning, and each connect fails at once (T-699). A later hop is reached
/// through the hop in front of it, so a later hop that this host cannot
/// reach gets no warning. Before, the pod probed each hop from this host.
#[test]
fn a_chain_whose_first_hop_is_silent_warns_at_the_start() {
    if !python3() {
        eprintln!("skip: no python3 on this host");
        return;
    }
    let backends = backends();
    if backends.is_empty() {
        eprintln!("skip: no pod backend on this host");
        return;
    }
    let Some((_listener, _fillers, port)) = silent_upstream() else {
        eprintln!("skip: no silent listener on the loopback of this host");
        return;
    };
    // A later hop that this host cannot reach: a refused port.
    let (_held, later) = pod_testkit::refused::refused();
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("refusing.sock");
    refusing_socks5(&sock);
    let later = format!("https://{later}");
    // The flags, and the word of the one line of podnet.
    let rows = [
        (
            vec![format!("socks5://127.0.0.1:{port}"), later.clone()],
            format!("the upstream 127.0.0.1:{port} does not answer"),
        ),
        (
            vec![format!("socks5h+unix:{}", sock.display()), later],
            "upstream for lab.test:80 failed".to_string(),
        ),
    ];
    let mut faults = Vec::new();
    for backend in &backends {
        for (hops, want) in &rows {
            let flags: Vec<String> = hops
                .iter()
                .flat_map(|h| ["-x".to_string(), h.clone()])
                .collect();
            let (words, longest, lines, code) = timed_pod(backend, &flags, ("lab.test", 80));
            let id = format!("{backend}, {hops:?}");
            if code != Some(0) {
                faults.push(format!("{id}: exit {code:?}; {lines:?}"));
            }
            if words.len() != 2
                || words
                    .iter()
                    .any(|w| !matches!(w.as_str(), "refused" | "reset"))
            {
                faults.push(format!("{id}: the program saw {words:?}"));
            }
            if longest >= 1.0 {
                faults.push(format!("{id}: a connect took {longest} s"));
            }
            if lines.len() != 1 || !lines[0].contains(want.as_str()) {
                faults.push(format!("{id}: want one line with {want:?}; got {lines:?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
