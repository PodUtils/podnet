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
    const SIDE: &str = "podnet: The key of the device record read again does not match either. WARP's side shows a certificate of Let's Encrypt at times in place of its key; a later try passes then.";
    const LEVEL: &str = "podnet: quick tunnel hostname label is invalid: a-b-c-d.***";
    // (what, the output lines, the exit code, the exit code of the step,
    // the tag of the warning)
    type Case<'a> = (&'a str, &'a [&'a str], i32, i32, Option<&'a str>);
    let cases: [Case; 12] = [
        ("one command met the quota", &[QUOTA], 75, 0, Some("(T-589)")),
        ("one command met WARP's door", &[DOOR], 1, 0, Some("(T-587, T-406)")),
        ("one command met WARP's side", &[SIDE], 1, 0, Some("(T-587, T-406)")),
        ("a report met WARP's side", &[&format!("report: {SIDE}")], 1, 1, None),
        ("a name with one more level", &[LEVEL], 78, 0, Some("(T-1016)")),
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

const DOWN_403: &str = "podnet: provisioning quick tunnel: quick-tunnel service returned HTTP 403: Your request was blocked.";
const NO_NAME: &str =
    "  podnet: NOT PROVED   https://<host> (this host cannot resolve the name yet)";

/// The client of Cloudflare, `curl` and the clock as stand-ins in `dir`: each look
/// at the clock is one minute later, so that the 180 s of the control pass soon. `client` is the
/// shell text of the client (empty: there is none); `answers` is the code that
/// its URL gives, and `network` whether a page that is up answers this host.
fn stand_ins(dir: &std::path::Path, client: &str, answers: u16, network: bool) {
    let trace = if network { 200 } else { 0 };
    for (name, text) in [
        ("cloudflared", format!("#!/bin/sh\n{client}\n")),
        (
            "curl",
            format!("#!/bin/sh\ncase \"$*\" in *cdn-cgi*) printf {trace} ;; *) printf {answers} ;; esac\n"),
        ),
        (
            "date",
            format!("#!/bin/sh\n[ \"$*\" = +%s ] || exec /bin/date \"$@\"\necho x >> {0}/looks\necho $(($(/bin/date +%s) + 60 * $(wc -l < {0}/looks)))\n", dir.display()),
        ),
        // No variable names the client of the control.
        ("liar", format!("#!/bin/sh\n{GIVES}\n")),
    ] {
        if name == "cloudflared" && client.is_empty() {
            continue;
        }
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn path_with(dir: &std::path::Path) -> String {
    format!("{}:{}", dir.display(), std::env::var("PATH").unwrap())
}

const ASKS: &str = "echo 'INF Requesting new quick Tunnel on trycloudflare.com...'";

/// The client of Cloudflare with a tunnel that is registered.
const GIVES: &str = "echo 'INF Requesting new quick Tunnel on trycloudflare.com...'; echo 'INF |  https://stand-in-name.trycloudflare.com  |'; echo 'INF Registered tunnel connection connIndex=0'; exec sleep 30";

/// A quick tunnel is not judged only when podnet registered it and no resolver
/// knows its name, and the client of Cloudflare registered one in the same
/// minutes whose name does not answer either. Each other case stays a failure.
#[test]
fn a_failed_quick_tunnel_is_not_judged_only_when_the_client_of_cloudflare_fails_too() {
    let refused =
        format!("{ASKS}; echo 'quick tunnel provisioning failed with status 403'; exit 1");
    let unregistered = GIVES.replace("INF Registered tunnel connection", "ERR no edge");
    // (what, the lines of podnet, the client (none: it cannot be fetched), the
    // code of its URL, a page that is up answers, the code of the step)
    type Case<'a> = (&'a str, &'a [&'a str], &'a str, u16, bool, i32);
    let cases: [Case; 11] = [
        ("no name works", &[NO_NAME], GIVES, 0, true, 0),
        ("the client works", &[NO_NAME], GIVES, 200, true, 1),
        ("the client is refused", &[NO_NAME], &refused, 0, true, 1),
        (
            "the client registers no tunnel",
            &[NO_NAME],
            &unregistered,
            0,
            true,
            1,
        ),
        (
            "the client does not start",
            &[NO_NAME],
            "echo 'unknown flag'; exit 1",
            0,
            true,
            1,
        ),
        ("the client cannot be fetched", &[NO_NAME], "", 0, true, 1),
        ("no page answers this host", &[NO_NAME], GIVES, 0, false, 1),
        ("podnet is refused", &[DOWN_403], GIVES, 0, true, 1),
        (
            "podnet fails in another way",
            &["podnet: no edge leg worked for abc.trycloudflare.com"],
            GIVES,
            0,
            true,
            1,
        ),
        (
            "podnet panics",
            &[NO_NAME, "thread 'main' panicked at src/x.rs:1:1:"],
            GIVES,
            0,
            true,
            1,
        ),
        (
            "a FAIL verdict of a sub-step",
            &[NO_NAME, "FAIL docs/tunnels.md:1"],
            GIVES,
            0,
            true,
            1,
        ),
    ];
    let shell = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/live-step.sh");
    for (what, lines, client, answers, network, want) in cases {
        let dir = tempfile::tempdir().unwrap();
        stand_ins(dir.path(), client, answers, network);
        let step = dir.path().join("step.sh");
        let text: String = lines
            .iter()
            .map(|line| format!("echo {}\n", shell_quote(line)))
            .collect();
        std::fs::write(&step, text + "exit 1\n").unwrap();
        let summary = dir.path().join("summary");
        let out = Command::new("bash")
            .arg(&shell)
            .arg(&step)
            .env("PATH", path_with(dir.path()))
            .env("RUNNER_TEMP", dir.path())
            .env("GITHUB_STEP_SUMMARY", &summary)
            .env("QUICK_CONTROL_LIMIT", "1")
            .env("CLOUDFLARED", dir.path().join("liar"))
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(want), "{what}: {stdout}");
        assert!(!stdout.contains("stand-in-name"), "{what}: {stdout}");
        let loud = std::fs::read_to_string(&summary).unwrap_or_default();
        for text in [&*stdout, &loud] {
            assert_eq!(text.contains("NOT JUDGED"), want == 0, "{what}: {text}");
        }
    }
}

/// After the control answered, a later step with a quick tunnel does not run,
/// and is not judged. Each other step runs, and so does a step of a job in which
/// the control did not answer, or answered long ago.
#[test]
fn a_later_step_with_a_quick_tunnel_does_not_run_after_the_control_answered() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let shell = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/live-step.sh");
    // (what, the script of the step, the age of the answer, the step runs)
    for (what, script, age, runs) in [
        (
            "a quick tunnel",
            "echo ran; : demo --exit-on-verify",
            Some(60),
            false,
        ),
        ("another step", "echo ran", Some(60), true),
        ("no answer", "echo ran; : demo --exit-on-verify", None, true),
        (
            "an old answer",
            "echo ran; : demo --exit-on-verify",
            Some(4000),
            true,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let step = dir.path().join("step.sh");
        std::fs::write(&step, script).unwrap();
        if let Some(age) = age {
            let answer = format!("{} cloudflared too\n", now - age);
            std::fs::write(dir.path().join("quick-tunnel-control"), answer).unwrap();
        }
        let out = Command::new("bash")
            .arg(&shell)
            .arg(&step)
            .env("RUNNER_TEMP", dir.path())
            .env_remove("GITHUB_STEP_SUMMARY")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{what}: {stdout}");
        assert_eq!(stdout.contains("ran\n"), runs, "{what}: {stdout}");
        assert_eq!(
            stdout.contains("::warning::NOT JUDGED"),
            !runs,
            "{what}: {stdout}"
        );
    }
}
/// The row `way-tunnel` of the gate with a lab that runs its command as it is:
/// not judged when the client of Cloudflare fails too. When that client works, podnet
/// gets a second tunnel, and only its answer makes the row good. The notes
/// of the release name a row that is not judged, and refuse a failure.
#[test]
fn the_gate_does_not_judge_a_quick_tunnel_when_the_service_is_down() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for (client, answers, down, second) in [
        (GIVES, 0, true, false),
        (GIVES, 200, false, false),
        (GIVES, 200, false, true),
        ("", 0, false, false),
    ] {
        let good = down || second;
        // The lane refuses a directory in /tmp: a lab hides it.
        let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        stand_ins(dir.path(), client, answers, true);
        for (name, text) in [
            ("podlab", "#!/bin/sh\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n".into()),
            (
                "podnet",
                format!("#!/bin/sh\ncase $1 in\ndemo) if [ -e {0}/tried ]; then echo {1}; else : > {0}/tried; echo {2}; fi; exit 0 ;;\nrelay) echo 'podnet: the relay refused the connect token'; exit 78 ;;\nesac\n", dir.path().display(), shell_quote(if second { "verified public URL" } else { NO_NAME }), shell_quote(NO_NAME)),
            ),
        ] {
            let file = dir.path().join(name);
            std::fs::write(&file, text).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let out = Command::new("sh")
            .arg(root.join("scripts/lab-lane.sh"))
            .args([dir.path().join("podlab"), dir.path().join("podnet")])
            .arg("way-out")
            .env("PATH", path_with(dir.path()))
            .env("LANE_DIR", dir.path().join("lane"))
            // The control keeps its answer there: each case has its own.
            .env("RUNNER_TEMP", dir.path())
            .env("QUICK_CONTROL_LIMIT", "1")
            .env("CLOUDFLARED", dir.path().join("liar"))
            .output()
            .unwrap();
        let rows = String::from_utf8_lossy(&out.stdout);
        let row = rows
            .lines()
            .find(|l| l.contains("way-tunnel"))
            .unwrap_or_else(|| panic!("{rows}{}", String::from_utf8_lossy(&out.stderr)));
        assert!(rows.contains("way-relay         pass"), "{rows}");
        assert_eq!(out.status.code(), Some(i32::from(!good)), "{rows}");
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            said.contains("once more: control: cloudflared works"),
            answers == 200,
            "{said}"
        );
        let one = rows.lines().filter(|l| l.contains(" way-tunnel "));
        assert_eq!(one.count(), 1, "{rows}");
        assert_eq!(
            row.contains("n.a.: NOT JUDGED: the names of quick tunnels do not work"),
            down,
            "{row}"
        );
        assert_eq!(row.contains(" fail (exit 1"), !good, "{row}");
        assert_eq!(row.ends_with(" pass"), second, "{row}");
        let lane = dir.path().join("lane.txt");
        std::fs::write(&lane, &out.stdout).unwrap();
        let notes = Command::new("sh")
            .arg(root.join("scripts/gate-notes.sh"))
            .arg(&lane)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&notes.stdout);
        assert_eq!(notes.status.success(), good, "{text}");
        let loud = "**The row `way-out` `way-tunnel` is not judged.** NOT JUDGED: the names of quick tunnels do not work";
        assert_eq!(text.contains(loud), down, "{text}");
    }
}

const PROOF: &str = "  podnet: PROOF   https://<host> -> HTTP 200 (built-in hello world)";

/// A stand-in `podnet` in `dir`: each check of `release-short.sh` passes, and
/// `demo` prints `line` and exits 0.
fn podnet_that_says(dir: &std::path::Path, line: &str) -> std::path::PathBuf {
    let file = dir.join("podnet");
    let text = format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n--version*) echo 'podnet 1.0.0' ;;\n'net demo') echo 'PROOF tcp' ;;\n'demo '*) echo {} ;;\nesac\n",
        shell_quote(line)
    );
    std::fs::write(&file, text).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    file
}

/// T-1055: `demo --exit-on-verify` exits 0 when this host cannot resolve the
/// name of the tunnel. `live-run.sh` and `release-short.sh` do not take this for
/// an answer of the public URL: it is not judged when the client of Cloudflare
/// fails too, and else a failure. `live-run.sh` starts no client: it takes an
/// answer of the same job, or fails.
#[test]
fn a_check_takes_only_an_answer_of_the_public_url_for_a_proof() {
    const JSON: &str = r#"{"event":"unverified","unverified":"resolution","url":"https://x"}"#;
    const JSON_PROOF: &str = r#"{"dns":"system","event":"verified","url":"https://x"}"#;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // (what, the line of demo, the client of Cloudflare works, the exit codes of
    // live-run.sh before and after an answer of the control in this job, the one of
    // release-short.sh, the words of the last two)
    for (what, line, works, live, short, words) in [
        ("an answer", PROOF, false, [0, 0], 0, ""),
        ("an answer as JSON", JSON_PROOF, false, [0, 0], 0, ""),
        ("no name works", NO_NAME, false, [69, 0], 0, "NOT JUDGED"),
        ("no name works, JSON", JSON, false, [69, 0], 0, "NOT JUDGED"),
        (
            "other names work",
            NO_NAME,
            true,
            [69, 69],
            1,
            "is not proved",
        ),
        ("no word", "demo", true, [69, 69], 1, "is not proved"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        stand_ins(dir.path(), GIVES, if works { 200 } else { 0 }, true);
        let podnet = podnet_that_says(dir.path(), line);
        let run = |script: &str, before: &[&str], after: &[&str]| {
            let out = Command::new("sh")
                .arg(root.join(script))
                .args(before)
                .arg(&podnet)
                .args(after)
                .current_dir(dir.path())
                .env("PATH", path_with(dir.path()))
                .env("RUNNER_TEMP", dir.path())
                .env("RELEASE_SHORT_PAUSE", "0")
                .env_remove("GITHUB_STEP_SUMMARY")
                .env_remove("PODNET_BUILD_COMMIT")
                .output()
                .unwrap();
            let text = [out.stdout, out.stderr].concat();
            (out.status.code(), String::from_utf8(text).unwrap())
        };
        let demo = || run("scripts/live-run.sh", &["x"], &["demo", "--exit-on-verify"]);
        let (code, text) = demo();
        assert_eq!(code, Some(live[0]), "live-run first, {what}: {text}");
        let (code, text) = run("scripts/release-short.sh", &[], &["--net"]);
        assert_eq!(code, Some(short), "release-short, {what}: {text}");
        assert!(text.contains(words), "release-short, {what}: {text}");
        let ok = text.contains("quick tunnel: ok");
        assert_eq!(ok, words.is_empty(), "release-short, {what}: {text}");
        let (code, text) = demo();
        assert_eq!(code, Some(live[1]), "live-run, {what}: {text}");
        assert!(text.contains(words), "live-run, {what}: {text}");
        // Another command keeps its exit code.
        let (code, text) = run("scripts/live-run.sh", &["y"], &["demo", "--run-for"]);
        assert_eq!(code, Some(0), "{what}: {text}");
    }
}

/// The download and the upload of `live` with a stand-in `curl`: `first` and `second`
/// are the answers of the two servers (status, bytes, exit code of curl, page).
/// Only a server that refuses the client leads to the next one, and only a
/// refusal of each is not judged.
#[test]
fn a_page_for_a_browser_is_no_result_of_podnet() {
    const ALL: &str = "20000000";
    const PAGE: &str = "<!DOCTYPE html><html lang=\"en-US\"><head><title>Just a moment...</title>";
    type Answer = (u16, &'static str, u8, &'static str);
    let good: Answer = (206, ALL, 0, "");
    let page: Answer = (403, "4626", 0, PAGE);
    let limit: Answer = (429, "9", 0, "too many");
    // (what, the two answers, the first word, the exit code, the server)
    type Case = (
        &'static str,
        Answer,
        Answer,
        &'static str,
        i32,
        &'static str,
    );
    const FIRST: &str = "speed.cloudflare.com";
    const NEXT: &str = "github.com";
    let cases: [Case; 10] = [
        ("whole", (200, ALL, 0, ""), page, "ok", 0, FIRST),
        ("a page for a browser", page, good, "ok", 0, NEXT),
        (
            "a header of the page",
            (403, "9", 0, "cf-mitigated: challenge"),
            good,
            "ok",
            0,
            NEXT,
        ),
        ("a limit", limit, good, "ok", 0, NEXT),
        ("both refuse", page, limit, "not-judged", 3, NEXT),
        (
            "the next one is cut",
            page,
            (206, "5000000", 28, ""),
            "failed",
            1,
            NEXT,
        ),
        ("cut", (200, "5000000", 28, ""), good, "failed", 1, FIRST),
        (
            "a wrong size",
            (200, "19999999", 0, ""),
            good,
            "failed",
            1,
            FIRST,
        ),
        ("no answer", (0, "0", 97, ""), good, "failed", 1, FIRST),
        (
            "another 403",
            (403, "20", 0, "forbidden"),
            good,
            "failed",
            1,
            FIRST,
        ),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |first: Answer, second: Answer, way: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        let answer = |(status, bytes, code, page): Answer| {
            format!(
                "echo {0} > \"$head\"; echo {0} > \"$body\"; echo '1500000 {bytes} {status:03}'; exit {code}",
                shell_quote(page)
            )
        };
        let curl = format!(
            "#!/bin/sh\nfor a; do case $prev in -D) head=$a ;; -o) body=$a ;; esac; prev=$a; done\ncase \"$*\" in *github.com*) {} ;; *) {} ;; esac\n",
            answer(second),
            answer(first)
        );
        let file = dir.path().join("curl");
        std::fs::write(&file, curl).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = Command::new("sh")
            .arg(root.join("scripts/live-bytes.sh"))
            .args([way[0], "socks5h://127.0.0.1:9", "5"])
            .args(&way[1..])
            .env("PATH", path_with(dir.path()))
            .output()
            .unwrap();
        let said = String::from_utf8(out.stdout).unwrap();
        let words: Vec<String> = said.split_whitespace().map(String::from).collect();
        assert_eq!(
            words.len(),
            6,
            "{said}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        (words, out.status.code())
    };
    for (what, first, second, word, code, server) in cases {
        let (words, exit) = run(first, second, &["down"]);
        assert_eq!((&*words[0], exit), (word, Some(code)), "{what}: {words:?}");
        assert_eq!(words[5], server, "{what}");
        assert_eq!(
            words[2],
            if server == FIRST { first.1 } else { second.1 },
            "{what}"
        );
    }
    // An upload has one server.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("up");
    std::fs::write(&file, [7; 1000]).unwrap();
    let up = ["up", file.to_str().unwrap()];
    for (answer, word, code) in [
        ((200, "1000", 0, ""), "ok", 0),
        ((200, "999", 0, ""), "failed", 1),
        (page, "not-judged", 3),
        ((0, "0", 97, ""), "failed", 1),
    ] {
        let (words, exit) = run(answer, good, &up);
        assert_eq!((&*words[0], exit), (word, Some(code)), "{words:?}");
    }
}

/// T-1098: the feed of the releases lists a tag that has no release too.
#[test]
fn the_check_of_the_download_takes_the_newest_tag_that_has_files() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    let curl = r#"#!/bin/sh
for url; do :; done
case $url in
*.atom) printf '<a href="x/releases/tag/%s">\n' v3 v2 v2 v1 ;;
*/v3/*) exit 22 ;;
*) echo "$url" > "${url##*/}" ;;
esac
"#;
    let fake = dir.path().join("curl");
    std::fs::write(&fake, curl).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new("sh")
        .args(["-c", ". \"$0\"; set -e; setup; cat SHA256SUMS podnet-*"])
        .arg(root.join("scripts/doc-scenarios/c068c96a13.sh"))
        .env("PATH", path_with(dir.path()))
        .current_dir(dir.path())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{said}{out:?}");
    assert_eq!(said.lines().count(), 2, "{said}");
    assert!(said.lines().all(|l| l.contains("/v2/")), "{said}");
}

/// `text` in single quotes for sh.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}
