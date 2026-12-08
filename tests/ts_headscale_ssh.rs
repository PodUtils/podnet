//! T-114: `podnet net ts-shims` with `tailscaled --ssh` against a stand-in
//! tailnet of headscale (`pod-testkit`, feature `headscale`). The shims
//! give a login name that `/etc/passwd` does not have, with the uid of
//! this user. The target node runs with the shims first in its `PATH`; the
//! peer logs in with `tailscale ssh` under that name. Without the shims,
//! `tailscaled` refuses the login ("tailnet policy does not permit you to SSH
//! as user"; measured 2026-12-08 with tailscaled 1.104.7).
//!
//! This file is its own test binary with one test: the test sets `PATH` of
//! the process before it starts a node, and no other test reads it.
//! It prints `ts-headscale: ...` for the workflow ts-headscale.yml. A host
//! without the programs skips, unless `POD_TESTKIT_HEADSCALE=required`.
//! The login needs the OpenSSH client `ssh`.

#[path = "ts_headscale/common.rs"]
mod common;

use std::path::Path;
use std::process::{Command, Stdio};

use pod_testkit::{need_headscale, need_loopback};

/// The login name of the shims. It is not in `/etc/passwd`.
const USER: &str = "podnet-ts-login";

/// The uid of the login: the uid of this process, as a daemon that is not
/// root serves its own uid alone. Under root, 65534: Tailscale SSH refuses
/// a name that is not `root` with the uid 0. A target that is not root
/// cannot change the user of the login ("operation not permitted" on a
/// GitHub runner), so `ts-headscale.yml` runs this test with sudo.
fn uid() -> String {
    let out = Command::new("id").arg("-u").output().expect("id -u");
    match String::from_utf8_lossy(&out.stdout).trim() {
        "0" => "65534".to_string(),
        uid => uid.to_string(),
    }
}

#[test]
fn ts_shims_let_tailscale_ssh_log_in_with_a_user_of_no_passwd_entry() {
    need_loopback!();
    let tools = need_headscale!();
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    assert!(
        !passwd.lines().any(|l| l.starts_with(&format!("{USER}:"))),
        "{USER} is in /etc/passwd"
    );
    let uid = uid();

    let dir = tempfile::tempdir().unwrap();
    let shims = dir.path().join("shims");
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args([
            "net", "ts-shims", "--user", USER, "--shell", "/bin/sh", "--uid", &uid, "--gid", &uid,
            "--out",
        ])
        .arg(&shims)
        .stdin(Stdio::null())
        .output()
        .expect("podnet net ts-shims starts");
    assert!(
        out.status.success(),
        "podnet net ts-shims: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    for leaf in ["getent", "id", "passwd", "group"] {
        assert!(
            Path::new(&shims).join(leaf).is_file(),
            "the shims have no {leaf}"
        );
    }

    // The nodes inherit PATH: the shims come first for tailscaled.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = vec![shims.clone()];
    dirs.extend(std::env::split_paths(&path));
    std::env::set_var("PATH", std::env::join_paths(dirs).unwrap());

    let net = common::tailnet(&tools);
    common::reach(&net, common::service());

    let target = format!("{USER}@{}", net.target.ipv4());
    let mut login = Command::new("timeout");
    for var in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        login.env_remove(var);
    }
    let out = login
        .arg("120")
        .arg(&tools.tailscale)
        .arg(format!("--socket={}", net.peer.socket().display()))
        .args(["ssh", &target, "id", "-u"])
        .stdin(Stdio::null())
        .output()
        .expect("tailscale ssh starts");
    assert!(
        out.status.success(),
        "tailscale ssh {target}: exited with {}: {}\ntarget:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr),
        net.target.log()
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        uid,
        "the login has the uid of the shims"
    );
    eprintln!("ts-headscale: ts-shims let tailscale ssh log in with a user of no passwd entry");
}
