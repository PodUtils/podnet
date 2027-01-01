//! The log: no secret, colours, controls and formats.

use super::*;

/// The log at the highest level holds no tunnel secret, no WARP token and no
/// proxy password.
#[test]
fn the_log_holds_no_secret() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(b"tunnel-secret-0123456789abcdef!!");
    let token = b64.encode(format!(
        r#"{{"a":"0123456789abcdef0123456789abcdef","t":"6ff42ae2-765d-4adf-8112-31c55c1551ef","s":"{secret}"}}"#
    ));
    let (code, text) = trace(
        &["tunnel", "--token", &token, "--hello-world"],
        &[("PODNET_EDGE", "not-an-address")],
    );
    assert_eq!(code, Some(78), "{text}");
    assert!(!text.contains(&token), "the token is in the log:\n{text}");
    assert!(!text.contains(&secret), "the secret is in the log:\n{text}");

    // A quick tunnel through a proxy with a password; the proxy is closed.
    let password = "Pr0xyPassw0rdValue";
    let proxy = format!("http://alice:{password}@127.0.0.1:9");
    let (code, text) = trace(
        &["tunnel", "--hello-world"],
        &[("HTTPS_PROXY", &proxy), ("ALL_PROXY", &proxy)],
    );
    assert_ne!(code, Some(0), "{text}");
    assert!(
        text.contains("127.0.0.1:9"),
        "the run used the proxy:\n{text}"
    );
    assert!(
        !text.contains(password),
        "the proxy password is in the log:\n{text}"
    );

    // A WARP identity with a bearer token, refreshed through the closed proxy.
    let dir = crate::test_host::private_dir().unwrap();
    let path = dir.path().join("warp.json");
    let warp_token = "warp-bearer-token-0123456789abcdef";
    let device: podnet::warp::register::Device = serde_json::from_value(serde_json::json!({
        "id": "t.0123456789",
        "account": {"id": "acct", "license": "LICENSE-KEY-0123"},
        "config": {},
        "token": warp_token,
        "tunnel_type": "masque",
    }))
    .unwrap();
    let identity = podnet::warp::identity::Identity::generate().unwrap();
    podnet::warp::WarpClient::from_parts(device, identity)
        .save(&path)
        .unwrap();
    let (code, text) = trace(
        &["warp", "--identity", path.to_str().unwrap(), "status"],
        &[("HTTPS_PROXY", &proxy), ("ALL_PROXY", &proxy)],
    );
    assert_ne!(code, Some(0), "{text}");
    assert!(
        !text.contains(warp_token),
        "the WARP token is in the log:\n{text}"
    );
    assert!(
        !text.contains("LICENSE-KEY-0123"),
        "the license is in the log:\n{text}"
    );
    assert!(
        !text.contains(password),
        "the proxy password is in the log:\n{text}"
    );
}

/// A log that goes to a file or a pipe has no escape sequences.
#[test]
fn a_log_to_a_pipe_has_no_colours() {
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["tunnel", "--hello-world"])
        .env("PODNET_EDGE", "not-an-address")
        .env("RUST_LOG", "podnet=debug")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!text.contains('\u{1b}'), "{text:?}");
}

/// --log-format json writes one JSON object for each log line; -q drops
/// the info and debug lines; -v adds the debug lines.
#[test]
fn log_controls() {
    test_host::need_loopback!();
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\n\r\nno");
        }
    });
    let url = format!("http://localhost:{port}");
    let run = |flags: &[&str]| {
        let mut args = vec!["--no-proxy"];
        args.extend_from_slice(flags);
        args.extend_from_slice(&["tunnel", "--hello-world", "--service-url", &url]);
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(&args)
            .env_remove("RUST_LOG")
            .env_remove("PODNET_ERROR_PROGRAM")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let json = run(&["--log-format", "json", "-v"]);
    let lines: Vec<&str> = json.lines().filter(|l| l.starts_with('{')).collect();
    assert!(!lines.is_empty(), "{json}");
    for line in lines {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(value["level"].is_string(), "{line}");
    }
    assert!(run(&["-v"]).contains("DEBUG"));
    let quiet = run(&["-q"]);
    assert!(
        !quiet.contains("DEBUG") && !quiet.contains(" INFO "),
        "{quiet}"
    );
    assert!(quiet.contains("HTTP 403"), "the error line stays: {quiet}");
}

/// GitHub #644: `podnet status` with a proxy writes nothing on stderr at
/// the default level; the line of the egress is for `-v`.
#[test]
fn status_is_quiet_with_a_proxy() {
    let run = |flags: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(flags)
            .arg("status")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env_remove("RUST_LOG")
            .env_remove("PODNET_ERROR_PROGRAM")
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    assert_eq!(run(&[]), "");
    assert!(run(&["-v"]).contains("the egress resolves names"));
}

/// The error line of `update --check` with no way to GitHub names the
/// step "reading the list of releases" once; the feed through the same
/// proxy is not tried (T-582).
#[test]
fn update_error_names_its_step_once() {
    test_host::need_loopback!();
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["-q", "update", "--check"])
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env_remove("RUST_LOG")
        .env_remove("PODNET_ERROR_PROGRAM")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{err}");
    assert_eq!(
        err.matches("reading the list of releases").count(),
        1,
        "{err}"
    );
    // GitHub #751: a failed proxy hop ends the command after one try.
    assert!(!err.contains("releases.atom"), "{err}");
}

/// Issue 181: with --log-format json, each line of stderr is JSON, also
/// the last error line and a usage error.
#[test]
fn log_format_json_gives_json_lines_only() {
    for args in [
        &[
            "--log-format",
            "json",
            "tunnel",
            "--url",
            "http://127.0.0.1:1",
            "--check",
        ][..],
        &["--log-format=json", "tunnel", "--bogus"],
    ] {
        let out = podnet(args);
        assert!(!out.status.success());
        let err = stderr(&out);
        for line in err.lines().filter(|l| !l.trim().is_empty()) {
            let v: serde_json::Value = serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {line}"));
            assert!(v["level"].is_string(), "{line}");
            // GitHub #743: the last error object has the keys of the others.
            let ts = v["timestamp"]
                .as_str()
                .unwrap_or_else(|| panic!("{args:?}: no timestamp: {line}"));
            assert!(
                ts.len() == 27 && ts.ends_with('Z') && ts.as_bytes()[10] == b'T',
                "{ts}"
            );
        }
    }
}

/// A token file that other users can read gives one line of the log: JSON with
/// `--log-format json`. The variable of an image counts for a command that takes the
/// token, and not for each other one.
#[test]
fn an_open_token_file_has_one_line_of_the_log() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = crate::test_host::private_dir().unwrap();
    let file = dir.path().join("token");
    // No token of a tunnel: the command ends before it dials.
    std::fs::write(&file, "abc").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let file = file.to_str().unwrap();
    let tunnel = ["--log-format", "json", "tunnel", "--hello-world"];
    for (args, lines, code) in [
        ([&tunnel[..], &["--token-file", file]].concat(), 1, 78),
        (tunnel.to_vec(), 1, 78),
        (vec!["--log-format", "json", "ps"], 0, 0),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(&args)
            .env("TUNNEL_TOKEN_FILE", file)
            .env("PODNET_RUN_DIR", dir.path())
            .env_remove("TUNNEL_TOKEN")
            .env_remove("RUST_LOG")
            .output()
            .unwrap();
        let said = stderr(&out);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {said}");
        let warns = said.lines().filter(|line| line.contains("chmod 600"));
        let warns: Vec<serde_json::Value> = warns
            .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}")))
            .collect();
        assert_eq!(warns.len(), lines, "{args:?}: {said}");
        assert!(warns.iter().all(|line| line["level"] == "WARN"), "{said}");
    }
}
