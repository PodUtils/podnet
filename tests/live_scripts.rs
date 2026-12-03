//! T-535: a live script that waits for the ready line of podnet prints the
//! masked lines of podnet when podnet ends before it is ready. A stand-in
//! `podnet` writes one error line with a tunnel host and exits 69; each
//! script must print that line with the host masked, name the exit code,
//! and stop at once (not after its wait of 90 s).

mod test_host;

use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::{Duration, Instant};

const LINE: &str = "podnet: the edge refused the registration: abc-def.trycloudflare.com: Unauthorized (retry: no)";

fn python_has(module: &str) -> bool {
    Command::new("python3")
        .args(["-I", "-c", &format!("import {module}")])
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn a_live_script_prints_the_lines_of_podnet_when_podnet_ends_before_ready() {
    test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("podnet");
    std::fs::write(&fake, format!("#!/bin/sh\necho '{LINE}' >&2\nexit 69\n")).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    // (the script, the Python module that it needs before podnet starts,
    // the command of podnet)
    let cases = [
        ("scripts/live-ws-url.sh", Some("websockets"), "tunnel"),
        ("scripts/live-throughput.sh", None, "tunnel"),
        ("scripts/live-share.sh", None, "share"),
    ];
    for (script, module, command) in cases {
        if let Some(module) = module.filter(|m| !python_has(m)) {
            test_host::skip_line(&format!("{script}: python3 has no module {module}"));
            continue;
        }
        let start = Instant::now();
        let out = Command::new("sh")
            .arg(script)
            .arg(&fake)
            .arg("quic")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        let took = start.elapsed();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{script}: {stdout}{stderr}");
        assert!(
            stdout.contains("<tunnel>.trycloudflare.com: Unauthorized (retry: no)"),
            "{script}: no masked line of podnet: {stdout}{stderr}"
        );
        assert!(
            !stdout.contains("abc-def"),
            "{script}: the host is not masked: {stdout}"
        );
        assert!(
            stdout.contains(&format!(
                "podnet {command} ended before it was ready (exit 69)"
            )),
            "{script}: {stdout}{stderr}"
        );
        assert!(took < Duration::from_secs(30), "{script}: took {took:?}");
    }
}

/// T-659: `scripts/live-step.sh` excuses a failed step by a cause (the
/// quota of the quick-tunnel service, WARP's door) only when no sub-step of
/// the step gave a FAIL verdict. Each case is a stand-in step.
#[test]
fn the_live_step_shell_excuses_a_cause_only_for_the_command_that_met_it() {
    const QUOTA: &str = "podnet: provisioning quick tunnel: quick-tunnel service returned HTTP 429 (Retry-After: 3600 s): error code: 1015";
    const DOOR: &str = "quic+warp: 162.159.198.2:443: WARP's door shows a certificate of Let's Encrypt at times in place of its key";
    // (what, the output lines, the exit code, the exit code of the step,
    // the tag of the warning)
    type Case<'a> = (&'a str, &'a [&'a str], i32, i32, Option<&'a str>);
    let cases: [Case; 9] = [
        ("one command met the quota", &[QUOTA], 75, 0, Some("(T-589)")),
        ("one command met WARP's door", &[DOOR], 1, 0, Some("(T-587, T-406)")),
        ("another failure", &["podnet: no edge leg worked"], 3, 3, None),
        ("a pass", &["box step doctor: ok (x)"], 0, 0, None),
        (
            "the box of live 46754506023: doctor FAIL, warp met the quota",
            &[
                "box step doctor: FAIL (the legs are not quic refused, http2 refused, quic+warp ok)",
                QUOTA,
                "box step warp: skip (the quick-tunnel service refused the provision for now (429, error 1015))",
                "box: 6 ok, 1 FAIL, 2 skip",
            ],
            1,
            1,
            None,
        ),
        (
            "a box sub-step FAIL with WARP's door in another sub-step",
            &[DOOR, "box step binary: FAIL (podnet --version exited 3 in the box)"],
            1,
            1,
            None,
        ),
        (
            "a FAIL block of doc-commands beside an n.a. block of the quota",
            &[
                "n.a. docs/tunnels.md:10 0123456789: not run on this host: the quick-tunnel service refuses this host for now (HTTP 429)",
                QUOTA,
                "FAIL docs/quic.md:168 777e8fadfa (exit 22, 0 s)",
            ],
            1,
            1,
            None,
        ),
        (
            "a report line with FAIL is no verdict of a sub-step",
            &["carry over wireguard: FAIL", QUOTA],
            75,
            0,
            Some("(T-589)"),
        ),
        (
            "a FAIL verdict in a step that passed",
            &["box step doctor: FAIL (x)"],
            0,
            0,
            None,
        ),
    ];
    let shell = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/live-step.sh");
    for (what, lines, exit, want, warning) in cases {
        let dir = tempfile::tempdir().unwrap();
        let step = dir.path().join("step.sh");
        let mut text = String::new();
        for line in lines {
            text.push_str(&format!("echo {}\n", shell_quote(line)));
        }
        text.push_str(&format!("exit {exit}\n"));
        std::fs::write(&step, text).unwrap();
        let env_file = dir.path().join("github_env");
        std::fs::write(&env_file, "").unwrap();
        let out = Command::new("bash")
            .arg(&shell)
            .arg(&step)
            .env("GITHUB_ENV", &env_file)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(want), "{what}: {stdout}");
        let warned = stdout.lines().find(|l| l.starts_with("::warning::"));
        match warning {
            Some(tag) => assert!(
                warned.is_some_and(|l| l.ends_with(tag)),
                "{what}: no warning {tag}: {stdout}"
            ),
            None => assert!(warned.is_none(), "{what}: a warning: {stdout}"),
        }
        let quota = std::fs::read_to_string(&env_file).unwrap();
        assert_eq!(
            quota.contains("LIVE_QUICK_REFUSED=1"),
            warning == Some("(T-589)"),
            "{what}: GITHUB_ENV holds [{quota}]"
        );
        if exit != 0 && want != 0 && lines.iter().any(|l| l.contains("FAIL")) {
            assert!(
                stdout.contains("does not excuse it (T-659)"),
                "{what}: no line of T-659: {stdout}"
            );
        }
    }
}

/// `text` in single quotes for sh.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}
