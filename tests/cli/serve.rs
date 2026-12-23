//! `podnet serve` and `podnet share`.

use super::*;

/// Issue 250: a bare `podnet share` names the modes, and starts nothing.
#[test]
fn a_bare_share_names_the_modes() {
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["share", "--check"])
        .env("PODNET_EDGE", "bogus::")
        .env_remove("TUNNEL_TOKEN")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(64));
    let text = stderr(&out);
    for flag in ["--mode upload", "--dir", "--file", "--port", "--unix"] {
        assert!(text.contains(flag), "{text}");
    }
}

/// Issue 204: share --mode proxy takes a unix socket origin.
#[test]
fn share_proxy_takes_a_unix_socket() {
    let dir = crate::test_host::private_dir().unwrap();
    let sock = dir.path().join("api.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let sock = sock.to_str().unwrap();
    let out = podnet(&["share", "--unix", sock, "--check", "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let service = doc["plan"]["ingress"][0]["service"].as_str().unwrap();
    assert!(service.contains(&format!("unix:{sock}")), "{doc}");
    let out = podnet(&["share", "--unix", sock, "--port", "1", "--check"]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
    // GitHub #878: a missing socket is 66 (no-input), as for tunnel --unix.
    let out = podnet(&["share", "--unix", "/nonexistent.sock", "--check"]);
    assert_eq!(out.status.code(), Some(66), "{}", stderr(&out));
}

/// Start `podnet serve --dir DIR --local ADDR` and give the child and its
/// first stdout line (issue 307).
pub(super) fn serve_local(dir: &std::path::Path, addr: &str) -> (std::process::Child, String) {
    use std::io::BufRead;
    let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--local", addr])
        .env_remove("PODNET_ERROR_PROGRAM")
        .env_remove("TUNNEL_TOKEN")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = std::io::BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line);
    });
    let line = rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .unwrap_or_default();
    (child, line)
}

/// One GET over `stream`; the status line and the body.
pub(super) fn http_get(
    mut stream: impl std::io::Read + std::io::Write,
    path: &str,
) -> (String, Vec<u8>) {
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    let split = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a head");
    let head = String::from_utf8_lossy(&reply[..split]).into_owned();
    let status = head.lines().next().unwrap_or_default().to_string();
    (status, reply[split + 4..].to_vec())
}

/// Stop the child with SIGTERM: exit 0.
pub(super) fn stop(mut child: std::process::Child) {
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "{status:?}");
}

/// Issue 307: `serve --local 127.0.0.1:0` serves the files on a local
/// TCP listener with no tunnel, and prints the bound port.
#[test]
fn serve_local_serves_files_on_tcp() {
    test_host::need_loopback!();
    let dir = crate::test_host::private_dir().unwrap();
    std::fs::write(dir.path().join("index.html"), "hello local").unwrap();
    std::fs::write(dir.path().join(".env"), "SECRET=1").unwrap();
    let (child, line) = serve_local(dir.path(), "127.0.0.1:0");
    let url = line
        .split_whitespace()
        .find(|w| w.starts_with("http://127.0.0.1:"))
        .unwrap_or_else(|| panic!("no bound address in {line:?}"));
    let addr = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    assert!(!addr.ends_with(":0"), "{line}");
    let (status, body) = http_get(std::net::TcpStream::connect(&addr).unwrap(), "/");
    assert!(status.contains(" 200 "), "{status}");
    assert_eq!(body, b"hello local");
    let (status, _) = http_get(std::net::TcpStream::connect(&addr).unwrap(), "/.env");
    assert!(status.contains(" 404 "), "{status}");
    stop(child);

    let dir_arg = dir.path().to_str().unwrap();
    // A bad address is a usage error.
    let out = podnet(&["serve", "--dir", dir_arg, "--local", "nowhere"]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
    // GitHub #643: --check with --local checks the listener and starts
    // nothing (exit 0).
    let out = podnet(&[
        "serve",
        "--dir",
        dir_arg,
        "--local",
        "127.0.0.1:0",
        "--check",
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
}

/// Issue 307: `serve --local unix:PATH` serves the files on a unix socket,
/// with the socket rule of docs/decisions.md: a live socket is refused
/// (69), a file that is not a socket is refused (64), a stale socket is
/// removed. The socket is removed at the end.
#[test]
fn serve_local_serves_files_on_a_unix_socket() {
    let dir = crate::test_host::private_dir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "over unix").unwrap();
    let sock = dir.path().join("s.sock");
    let addr = format!("unix:{}", sock.display());
    let dir_arg = dir.path().to_str().unwrap();

    // A stale socket: bound, then the listener is closed.
    drop(std::os::unix::net::UnixListener::bind(&sock).unwrap());
    assert!(sock.exists());
    let (child, line) = serve_local(dir.path(), &addr);
    assert!(line.contains(&addr), "{line:?}");
    let (status, body) = http_get(
        std::os::unix::net::UnixStream::connect(&sock).unwrap(),
        "/a.txt",
    );
    assert!(status.contains(" 200 "), "{status}");
    assert_eq!(body, b"over unix");

    // A live socket (this server) is refused.
    let out = podnet(&["serve", "--dir", dir_arg, "--local", &addr]);
    assert_eq!(out.status.code(), Some(69), "{}", stderr(&out));
    stop(child);
    assert!(!sock.exists(), "the socket stays after the stop");

    // A file that is not a socket is refused and stays.
    std::fs::write(&sock, "keep").unwrap();
    let out = podnet(&["serve", "--dir", dir_arg, "--local", &addr]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
    assert!(stderr(&out).contains("is not a socket"), "{}", stderr(&out));
    assert_eq!(std::fs::read_to_string(&sock).unwrap(), "keep");
}

/// GitHub #613: a client that half-closes its connection after the request
/// (`printf ... | podnet link dial`, `nc -N`) still gets the file.
#[test]
fn serve_local_answers_a_client_that_half_closes() {
    use std::io::{Read as _, Write as _};
    let dir = crate::test_host::private_dir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "after a half close").unwrap();
    let sock = dir.path().join("h.sock");
    let addr = format!("unix:{}", sock.display());
    let (child, line) = serve_local(dir.path(), &addr);
    assert!(line.contains(&addr), "{line:?}");
    for version in ["1.0", "1.1"] {
        let mut stream = std::os::unix::net::UnixStream::connect(&sock).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        write!(stream, "GET /a.txt HTTP/{version}\r\nHost: x\r\n\r\n").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.contains(" 200 "), "HTTP/{version}: {reply:?}");
        assert!(
            reply.ends_with("after a half close"),
            "HTTP/{version}: {reply:?}"
        );
    }
    stop(child);
}

/// One request over `stream` with extra header lines; the status line, the
/// head and the body.
pub(super) fn http_send(
    mut stream: impl std::io::Read + std::io::Write,
    method: &str,
    path: &str,
    headers: &[&str],
    body: &[u8],
) -> (String, String, Vec<u8>) {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for line in headers {
        head.push_str(line);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    // A server can answer (413) and close before the end of the body.
    let _ = stream.write_all(body);
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
    let split = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a head");
    let head = String::from_utf8_lossy(&reply[..split]).into_owned();
    let status = head.lines().next().unwrap_or_default().to_string();
    let body = reply[split + 4..].to_vec();
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        return (status, head, dechunk(&body));
    }
    (status, head, body)
}

/// The data of a chunked body (RFC 9112, section 7.1).
fn dechunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let end = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .expect("a size line");
        let size = std::str::from_utf8(&body[..end]).unwrap();
        let size = usize::from_str_radix(size.split(';').next().unwrap().trim(), 16).unwrap();
        body = &body[end + 2..];
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

/// Start `podnet serve` with `args` and give the child and its first
/// stdout line.
pub(super) fn serve_with(args: &[&str]) -> (std::process::Child, String) {
    use std::io::BufRead;
    let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .arg("serve")
        .args(args)
        .env_remove("PODNET_ERROR_PROGRAM")
        .env_remove("TUNNEL_TOKEN")
        .env_remove("PODNET_AUTH_USER")
        .env_remove("PODNET_AUTH_PASSWORD_FILE")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = std::io::BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line);
    });
    let line = rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .unwrap_or_default();
    (child, line)
}

/// Write `text` to `path` with mode 0600.
pub(super) fn private_file(path: &std::path::Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

/// T-089: `serve --local unix:PATH --users FILE` checks the users on the
/// local listener; --auth-user adds a write user there too. A hash of
/// --hash-password is a valid secret. --pin prints the PIN and locks the
/// files.
#[test]
fn serve_local_checks_users_and_the_pin() {
    use std::io::Write as _;
    let base = crate::test_host::private_dir().unwrap();
    let dir = base.path().join("www");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "alpha").unwrap();
    let mut hash = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["serve", "--hash-password"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    hash.stdin.take().unwrap().write_all(b"pw-one\n").unwrap();
    let out = hash.wait_with_output().unwrap();
    assert!(out.status.success());
    let hash = String::from_utf8(out.stdout).unwrap();
    assert!(hash.starts_with("pbkdf2-sha256$"), "{hash}");
    let users = base.path().join("users");
    private_file(&users, &format!("reader:read:{}", hash.trim()));
    let pass = base.path().join("pass");
    private_file(&pass, "pw-two\n");
    let sock = base.path().join("s.sock");
    let addr = format!("unix:{}", sock.display());
    let (dir_arg, users_arg, pass_arg) = (
        dir.to_str().unwrap(),
        users.to_str().unwrap(),
        pass.to_str().unwrap(),
    );
    let (child, line) = serve_with(&[
        "--dir",
        dir_arg,
        "--local",
        &addr,
        "--users",
        users_arg,
        "--auth-user",
        "writer",
        "--auth-password-file",
        pass_arg,
    ]);
    assert!(line.contains(&addr), "{line:?}");
    let get = |auth: Option<&str>| {
        let header = auth.map(|a| format!("Authorization: Basic {a}"));
        let headers: Vec<&str> = header.iter().map(String::as_str).collect();
        let stream = std::os::unix::net::UnixStream::connect(&sock).unwrap();
        http_send(stream, "GET", "/a.txt", &headers, b"")
    };
    let (status, head, _) = get(None);
    assert!(status.contains(" 401 "), "{status}");
    assert!(
        head.to_lowercase().contains("www-authenticate: basic"),
        "{head}"
    );
    // reader:pw-one and writer:pw-two.
    let (status, _, body) = get(Some("cmVhZGVyOnB3LW9uZQ=="));
    assert!(status.contains(" 200 "), "{status}");
    assert_eq!(body, b"alpha");
    let (status, _, _) = get(Some("d3JpdGVyOnB3LXR3bw=="));
    assert!(status.contains(" 200 "), "{status}");
    let (status, _, _) = get(Some("cmVhZGVyOnB3LXR3bw=="));
    assert!(status.contains(" 401 "), "{status}");
    stop(child);

    let (child, line) = serve_with(&["--dir", dir_arg, "--local", &addr, "--pin", "--json"]);
    let doc: serde_json::Value = serde_json::from_str(&line).unwrap();
    let pin = doc["pin"].as_str().unwrap().to_string();
    assert_eq!(pin.len(), 6, "{doc}");
    let (status, _, body) = get(None);
    assert!(status.contains(" 200 "), "{status}");
    let body = String::from_utf8_lossy(&body);
    assert!(
        body.contains("6-digit code") && !body.contains("alpha"),
        "{body}"
    );
    // #628: the ready line names the unlock path, and the form of the
    // unlock (password and next) sets the cookie of the PIN.
    let unlock = doc["unlock"].as_str().unwrap_or_else(|| panic!("{doc}"));
    let form = format!("password={pin}&next=/a.txt");
    let (status, head, _) = http_send(
        std::os::unix::net::UnixStream::connect(&sock).unwrap(),
        "POST",
        unlock,
        &["Content-Type: application/x-www-form-urlencoded"],
        form.as_bytes(),
    );
    assert!(
        status.contains(" 303 ") || status.contains(" 302 "),
        "{head}"
    );
    assert!(head.contains("podnet_pin="), "{head}");
    stop(child);

    // #628: the text output says how to unlock.
    let out = podnet(&[
        "serve",
        "--dir",
        dir_arg,
        "--local",
        &addr,
        "--pin",
        "--run-for",
        "1",
    ]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("podnet: unlock") && text.contains("/__podnet/unlock"),
        "{text}"
    );

    // --anon-read alone has no meaning.
    let out = podnet(&["serve", "--dir", dir_arg, "--local", &addr, "--anon-read"]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
}

/// T-091: `podnet serve DIR` with two local listeners, --list, --upload,
/// --tar and --users: the listing (JSON), a range, a PUT of 1 MiB by a
/// write user, a 403 for a read user, a 401 with no user, and a tar of a
/// directory, on each listener.
#[test]
fn serve_dir_with_list_upload_and_users() {
    let base = crate::test_host::private_dir().unwrap();
    let dir = base.path().join("www");
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::write(dir.join("a.txt"), "0123456789").unwrap();
    std::fs::write(dir.join(".env"), "SECRET=1").unwrap();
    let pass = base.path().join("pass");
    private_file(&pass, "pw\n");
    let users = base.path().join("users");
    private_file(&users, "w:write:@pass\nr:read:@pass\n");
    let socks = [base.path().join("one.sock"), base.path().join("two.sock")];
    let addrs: Vec<String> = socks
        .iter()
        .map(|s| format!("unix:{}", s.display()))
        .collect();
    let (child, line) = serve_with(&[
        dir.to_str().unwrap(),
        "--local",
        &addrs[0],
        "--local",
        &addrs[1],
        "--list",
        "--upload",
        "--max-upload",
        "2000000",
        "--tar",
        "--users",
        users.to_str().unwrap(),
        "--json",
    ]);
    let doc: serde_json::Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("{line:?}"));
    assert_eq!(doc["listens"].as_array().unwrap().len(), 2, "{doc}");
    // w:pw and r:pw.
    let (w, r) = (
        "Authorization: Basic dzpwdw==",
        "Authorization: Basic cjpwdw==",
    );
    let send = |sock: &std::path::Path, method: &str, path: &str, headers: &[&str], body: &[u8]| {
        let stream = std::os::unix::net::UnixStream::connect(sock).unwrap();
        http_send(stream, method, path, headers, body)
    };
    for sock in &socks {
        let (status, _, body) = send(sock, "GET", "/", &[r, "Accept: application/json"], b"");
        assert!(status.contains(" 200 "), "{status}");
        let listing: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let names: Vec<&str> = listing["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert!(
            names.contains(&"a.txt") && !names.contains(&".env"),
            "{listing}"
        );
        let (status, _, body) = send(sock, "GET", "/a.txt", &[r, "Range: bytes=2-4"], b"");
        assert!(status.contains(" 206 "), "{status}");
        assert_eq!(body, b"234");
        let (status, _, _) = send(sock, "GET", "/a.txt", &[], b"");
        assert!(status.contains(" 401 "), "{status}");
        let (status, _, _) = send(sock, "PUT", "/in/r.bin", &[r], b"x");
        assert!(status.contains(" 403 "), "{status}");
    }
    let mib = vec![0x5au8; 1 << 20];
    let (status, _, _) = send(&socks[0], "PUT", "/in/one.bin", &[w], &mib);
    assert!(status.contains(" 201 "), "{status}");
    assert_eq!(std::fs::read(dir.join("in/one.bin")).unwrap(), mib);
    // The second listener sees the file of the first one.
    let (status, _, body) = send(&socks[1], "GET", "/in/one.bin", &[r], b"");
    assert!(status.contains(" 200 "), "{status}");
    assert_eq!(body.len(), 1 << 20);
    let (status, head, body) = send(&socks[1], "GET", "/in/?tar", &[r], b"");
    assert!(status.contains(" 200 "), "{status}");
    assert!(head.contains("application/x-tar"), "{head}");
    assert!(body.starts_with(b"in/"), "{:?}", &body[..8]);
    // Over --max-upload: 413, and no file.
    let big = vec![0u8; 2_000_001];
    let (status, _, _) = send(&socks[0], "PUT", "/in/big.bin", &[w], &big);
    assert!(status.contains(" 413 "), "{status}");
    assert!(!dir.join("in/big.bin").exists());
    stop(child);
    for sock in &socks {
        assert!(!sock.exists(), "{} stays", sock.display());
    }

    // --ingress none needs --local; --upload needs a write user.
    let dir_arg = dir.to_str().unwrap();
    let out = podnet(&["serve", dir_arg, "--ingress", "none"]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
    let out = podnet(&["serve", dir_arg, "--local", &addrs[0], "--upload"]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
    let out = podnet(&["serve", "--local", &addrs[0]]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
}

/// T-091: `share --file DIR --local unix:PATH` gives the directory as one
/// tar stream on a local listener, with no tunnel. --stop-after ends the
/// command after the download.
#[test]
fn share_local_serves_a_directory() {
    let base = crate::test_host::private_dir().unwrap();
    let dir = base.path().join("photos");
    std::fs::create_dir_all(dir.join("2026")).unwrap();
    std::fs::write(dir.join("2026/a.jpg"), vec![1u8; 3000]).unwrap();
    let sock = base.path().join("share.sock");
    let addr = format!("unix:{}", sock.display());
    use std::io::BufRead;
    let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["share", "--file", dir.to_str().unwrap(), "--local", &addr])
        .args(["--stop-after", "--json"])
        .env_remove("PODNET_ERROR_PROGRAM")
        .env_remove("TUNNEL_TOKEN")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let doc: serde_json::Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("{line:?}"));
    let path = doc["path"].as_str().unwrap().to_string();
    assert!(path.starts_with("/s/"), "{doc}");
    assert_eq!(doc["listen"], addr.as_str());
    let (status, _, body) = http_send(
        std::os::unix::net::UnixStream::connect(&sock).unwrap(),
        "GET",
        &format!("{path}file"),
        &[],
        b"",
    );
    assert!(status.contains(" 200 "), "{status}");
    assert!(body.starts_with(b"photos/"), "{:?}", &body[..8]);
    assert!(body.len() > 3000);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(std::time::Instant::now() < deadline, "share did not stop");
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    assert_eq!(status.code(), Some(0), "{status:?}");
    assert!(!sock.exists());
    // #628: with --password, the ready line and the text name the unlock.
    let out = podnet(&[
        "share",
        "--file",
        dir.to_str().unwrap(),
        "--local",
        &addr,
        "--password",
        "--json",
        "--run-for",
        "1",
    ]);
    let line = String::from_utf8_lossy(&out.stdout);
    let doc: serde_json::Value = serde_json::from_str(line.lines().next().unwrap()).unwrap();
    assert_eq!(doc["unlock"], "/__podnet/unlock", "{doc}");
    let out = podnet(&[
        "share",
        "--file",
        dir.to_str().unwrap(),
        "--local",
        &addr,
        "--password",
        "--run-for",
        "1",
    ]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("podnet: unlock"), "{text}");
    // Proxy mode needs the tunnel.
    let out = podnet(&["share", "--port", "1", "--local", &addr]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
}

/// #633: --add-user USER:ROLE --users FILE adds a line with the hash of the
/// password of stdin. A new file gets mode 0600. A user in the file is
/// refused (64), and --replace-user replaces its line.
#[test]
fn serve_add_user_writes_the_users_file() {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    let base = crate::test_host::private_dir().unwrap();
    let users = base.path().join("users");
    let add = |spec: &str, password: &str, more: &[&str]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args([
                "serve",
                "--add-user",
                spec,
                "--users",
                users.to_str().unwrap(),
            ])
            .args(more)
            .env_remove("PODNET_ERROR_PROGRAM")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{password}\n").as_bytes());
        child.wait_with_output().unwrap()
    };
    let out = add("alice:read", "pw-one", &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let mode = std::fs::metadata(&users).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let out = add("bob:write", "pw-two", &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = std::fs::read_to_string(&users).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].starts_with("alice:read:pbkdf2-sha256$"), "{text}");
    assert!(lines[1].starts_with("bob:write:pbkdf2-sha256$"), "{text}");
    let out = add("alice:write", "pw-three", &[]);
    assert_eq!(out.status.code(), Some(64), "{}", stderr(&out));
    assert!(stderr(&out).contains("--replace-user"), "{}", stderr(&out));
    assert_eq!(std::fs::read_to_string(&users).unwrap(), text);
    let out = add("alice:write", "pw-three", &["--replace-user"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = std::fs::read_to_string(&users).unwrap();
    assert!(
        text.lines().next().unwrap().starts_with("alice:write:"),
        "{text}"
    );
    assert_eq!(text.lines().count(), 2, "{text}");
    // The file serves: the users of the file are valid.
    let sock = base.path().join("s.sock");
    let out = podnet(&[
        "serve",
        "--dir",
        base.path().to_str().unwrap(),
        "--users",
        users.to_str().unwrap(),
        "--local",
        &format!("unix:{}", sock.display()),
        "--run-for",
        "1",
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
}

/// Run podnet with its state in `state`: stdout and stderr, and the code.
fn run_in(state: &std::path::Path, args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(args)
        .env_remove("PODNET_ERROR_PROGRAM")
        .env_remove("PODNET_EDGE")
        .env("PODNET_STATE_DIR", state)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code(), text)
}

/// GitHub #920, #921: `--listen` of `--acme` is `tcp://ADDR:PORT`. Each
/// other form exits 64 with the line of `--listen`, also with `--check`,
/// in `serve` and in `git serve`. A good form gives the row `listen 1`.
#[test]
fn a_bad_listen_of_acme_exits_64_with_and_without_check() {
    let dir = crate::test_host::private_dir().unwrap();
    let state = dir.path().join("state");
    let root = dir.path().to_str().unwrap();
    let serve = ["serve", root];
    let git = ["git", "serve", "--anon-read", "--root", root];
    for listen in [
        "127.0.0.1:0",
        "bogus",
        "unix:/tmp/podnet-acme.sock",
        "tcp://0.0.0.0",
    ] {
        for command in [&serve[..], &git[..]] {
            for end in [&["--check"][..], &["--run-for", "5"]] {
                let mut args = command.to_vec();
                args.extend(["--acme", "files.example.com", "--listen", listen]);
                args.extend(end);
                let (code, text) = run_in(&state, &args);
                assert_eq!(code, Some(64), "{args:?}: {text}");
                assert!(
                    text.contains(&format!("--listen {listen}: ")),
                    "{args:?}: {text}"
                );
                assert!(!text.contains("--local"), "{args:?}: {text}");
            }
        }
    }
    // The good --listen binds the loopback: restricted-host and no-loopback skip it.
    match test_host::loopback() {
        Err(why) => test_host::skip_line(&why),
        Ok(_) => {
            for command in [&serve[..], &git[..]] {
                let mut args = command.to_vec();
                args.extend([
                    "--acme",
                    "files.example.com",
                    "--listen",
                    "tcp://127.0.0.1:0",
                    "--check",
                ]);
                let (code, text) = run_in(&state, &args);
                assert_eq!(code, Some(0), "{args:?}: {text}");
                assert!(text.contains("listen 1"), "{args:?}: {text}");
                assert!(
                    !text.contains("--local") && !text.contains("local 1"),
                    "{args:?}: {text}"
                );
            }
        }
    }
    assert!(
        !state.join("acme").exists(),
        "a check or a bad --listen made state"
    );
}

/// GitHub #929: one rule for an input path of `share`, `serve` and `git
/// serve`, as for `--unix` (T-738): a path that does not exist exits 66, a
/// path of the wrong kind 64, a path that cannot be made 71. Each line
/// names the path.
#[test]
fn a_missing_or_unusable_input_path_has_one_code() {
    let dir = crate::test_host::private_dir().unwrap();
    let state = dir.path().join("state");
    let missing = dir.path().join("missing");
    let file = dir.path().join("file");
    std::fs::write(&file, "x").unwrap();
    let under_file = file.join("x");
    let (missing, file, under_file) = (
        missing.to_str().unwrap(),
        file.to_str().unwrap(),
        under_file.to_str().unwrap(),
    );
    let local = ["--local", "127.0.0.1:0", "--run-for", "3"];
    let rows: [(&[&str], &str, i32); 9] = [
        (&["share", "--file", missing], missing, 66),
        (
            &["share", "--mode", "download", "--file", missing],
            missing,
            66,
        ),
        (&["share", "--file", "/dev/null"], "/dev/null", 64),
        (&["share", "--dir", file], file, 64),
        (&["share", "--dir", under_file], under_file, 71),
        (&["serve", missing], missing, 66),
        (&["serve", file], file, 64),
        (
            &["git", "serve", "--ingress", "none", "--root", missing],
            missing,
            66,
        ),
        (
            &["git", "serve", "--ingress", "none", "--root", file],
            file,
            64,
        ),
    ];
    for (command, path, want) in rows {
        let mut args = command.to_vec();
        args.extend(local);
        let (code, text) = run_in(&state, &args);
        assert_eq!(code, Some(want), "{args:?}: {text}");
        assert!(text.contains(path), "{args:?}: {text}");
    }
    // Through the tunnel the service keeps its code: the start fails before
    // the network.
    for (command, path, want) in [rows[0], rows[2], rows[4], rows[5]] {
        let mut args = command.to_vec();
        args.extend(["--run-for", "20"]);
        let (code, text) = run_in(&state, &args);
        assert_eq!(code, Some(want), "{args:?}: {text}");
        assert!(text.contains(path), "{args:?}: {text}");
    }
}
