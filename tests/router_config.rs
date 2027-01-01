//! A fault of the file of `podnet route --config FILE` exits 78 with one
//! line that names the key, with and without `--check` (T-695, T-696,
//! T-697; GitHub #831 to #833). `--check` builds the router of the file
//! with no dial, so it refuses each file that the start refuses. A bad
//! network spec gives one readable line, with no hint of a dial (T-698,
//! GitHub #834).

mod test_host;

use std::path::Path;
use std::process::{Command, Output};

fn podnet(args: &[&str], home: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(args)
        .env("HOME", home)
        .env("XDG_STATE_HOME", home.join("state"))
        .env_remove("PODNET_POLICY")
        .env_remove("PODNET_NODE_CONFIG")
        .output()
        .unwrap()
}

/// The faults of one run: the exit code, the count of the lines, the key.
fn faults(out: &Output, code: i32, key: &str) -> Option<String> {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    if out.status.code() != Some(code) {
        Some(format!(
            "exit {:?}, not {code}: {stderr}",
            out.status.code()
        ))
    } else if lines.len() != 1 {
        Some(format!("{} lines, not one: {stderr}", lines.len()))
    } else if !lines[0].contains(key) {
        Some(format!("the line does not name {key}: {stderr}"))
    } else {
        None
    }
}

/// Each file of `rows` (the text after `networks:`, the key) as a router
/// file: `--check` and the start both exit 78 with the key.
fn each_file_exits_78(rows: &[(String, &str)]) {
    let dir = test_host::private_dir().unwrap();
    let sock = dir.path().join("r.sock");
    let mut bad = Vec::new();
    for (i, (body, key)) in rows.iter().enumerate() {
        let text = body.replace("SOCK", &sock.display().to_string());
        let path = dir.path().join(format!("r{i}.yml"));
        std::fs::write(&path, &text).unwrap();
        let file = path.display().to_string();
        for args in [
            vec!["route", "--config", &file, "--check"],
            vec!["route", "--config", &file, "--run-for", "1"],
        ] {
            let out = podnet(&args, dir.path());
            if let Some(fault) = faults(&out, 78, key) {
                bad.push(format!("{key} ({}): {fault}", args[3]));
            }
        }
        assert!(!sock.exists(), "{key}: a door opened");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The text of a router file with the network `a` and one door over `via`,
/// and `extra` lines.
fn file(spec: &str, via: &str, extra: &str) -> String {
    format!("networks:\n  a: {spec}\n{extra}doors:\n  - listen: unix:SOCK\n    via: {via}\n")
}

/// T-695: an unknown key and a bad value exit 78 with the key, with and
/// without `--check`; the help of `--check` says 78.
#[test]
fn route_check_exits_78_for_a_wrong_key() {
    let health = "health:\n  target: 192.0.2.1:443\n  down_after: 2\n  up_after: 2\n";
    let rows = [
        (format!("bogus: 1\n{}", file("direct", "a", "")), "bogus"),
        (file("direct", "a", health), "health"),
        (
            "networks:\n  a: direct\nguests:\n  - wire: unix:SOCK\n    net: 10.66.0.0/31\n    via: a\n"
                .to_string(),
            "guests[0].net",
        ),
        (
            "networks:\n  a: direct\nguests:\n  - wire: unix:SOCK\n    net: 10.66.0.0/24\n    via: a\n    dial_timeout: 0s\n"
                .to_string(),
            "guests[0].dial_timeout: it takes a span of time, with s, m, h or d from 1s to 30s",
        ),
        (
            file("direct", "a", "dial_timeout:\n  a: 31s\n"),
            "dial_timeout.a: ",
        ),
        (
            file("direct", "a", "dial_timeout:\n  b: 8s\n"),
            "dial_timeout.b: not a network of the file",
        ),
        (
            "networks:\n  a: direct\nguests:\n  - wire: unix:SOCK\n    net: 10.66.0.0/24\n    via: a\n    rule_opens: yes\n"
                .to_string(),
            "guests[0].rule_opens: ",
        ),
    ];
    each_file_exits_78(&rows);
    let home = test_host::private_dir().unwrap();
    let help = podnet(&["route", "--help"], home.path());
    let help = String::from_utf8_lossy(&help.stdout);
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    let check = help.split("--check ").nth(1).unwrap_or_default();
    let check = check.split(" --").next().unwrap_or_default();
    assert!(check.contains("78 with the key"), "{check}");
}

/// T-696 and T-697: each spec, group and door value that the start
/// refuses, `--check` refuses; both exit 78 with the key, before a network
/// comes up.
#[test]
fn route_check_refuses_each_spec_that_the_run_refuses() {
    let group = "groups:\n  g: a, nonet\n";
    let door = "doors:\n  - listen: unix:SOCK\n    via: a\n    quota: 1GB\n    on_exhaust: bogus\n";
    let rows = [
        (file("bogus://x", "a", ""), "networks.a"),
        (file("notaspec", "a", ""), "networks.a"),
        (file("socks4://127.0.0.1:1080", "a", ""), "networks.a"),
        (file("netbird:0", "a", ""), "networks.a"),
        (file("warp:other", "a", ""), "networks.a"),
        (file("relay:ftp://x", "a", ""), "networks.a"),
        (file("direct", "g", group), "groups.g"),
        (
            format!("networks:\n  a: direct\n{door}"),
            "doors[0].on_exhaust",
        ),
    ];
    each_file_exits_78(&rows);
}

/// T-698: a bad network spec gives one line that names each form readable
/// (no placeholder hidden as a credential) and no hint of a dial: 64 for
/// a flag, 78 for a file.
#[test]
fn a_bad_network_spec_gives_one_readable_line() {
    let dir = test_host::private_dir().unwrap();
    let path = dir.path().join("r.yml");
    let sock = dir.path().join("r.sock").display().to_string();
    std::fs::write(&path, file("bogus://x", "a", "").replace("SOCK", &sock)).unwrap();
    let config = path.display().to_string();
    let rows: [(Vec<&str>, i32); 4] = [
        (
            vec![
                "forward",
                "--network",
                "bogus://x",
                "-L",
                "127.0.0.1:0=example.com:443",
            ],
            64,
        ),
        (
            vec![
                "forward",
                "--network",
                "notaspec",
                "-L",
                "127.0.0.1:0=example.com:443",
            ],
            64,
        ),
        (vec!["route", "--config", &config, "--check"], 78),
        (vec!["route", "--config", &config, "--run-for", "1"], 78),
    ];
    let mut bad = Vec::new();
    for (args, code) in &rows {
        let out = podnet(args, dir.path());
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(fault) = faults(&out, *code, "https://[USER@]HOST[:PORT]") {
            bad.push(format!("{args:?}: {fault}"));
        }
        if stderr.contains("<hidden>") || stderr.contains("hop failed") {
            bad.push(format!("{args:?}: {stderr}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// T-696 (a correction): `--check` and `--check --to` build the router of
/// the file and write nothing: a door with `quota` leaves its `state_dir`
/// empty (no `router-usage.json`), so a dry run does not race with a
/// running router of the same file.
#[test]
fn route_check_writes_nothing_to_the_state_dir() {
    let dir = test_host::private_dir().unwrap();
    let state = dir.path().join("state");
    podnet::state::make_dirs(&state).unwrap();
    let sock = dir.path().join("r.sock");
    let text = format!(
        "networks:\n  a: direct\nstate_dir: {}\ndoors:\n  - listen: unix:{}\n    via: a\n    quota: 1GB\n    period: month\n",
        state.display(),
        sock.display()
    );
    let path = dir.path().join("r.yml");
    std::fs::write(&path, text).unwrap();
    let file = path.display().to_string();
    for args in [
        vec!["route", "--config", &file, "--check"],
        vec![
            "route",
            "--config",
            &file,
            "--check",
            "--to",
            "example.com:443",
        ],
    ] {
        let out = podnet(&args, dir.path());
        assert_eq!(out.status.code(), Some(0), "{args:?}: {out:?}");
        let left: Vec<_> = std::fs::read_dir(&state).unwrap().flatten().collect();
        assert!(left.is_empty(), "{args:?}: {left:?}");
        assert!(!sock.exists(), "{args:?}: a door opened");
    }
}

/// T-944: podnet accepts each directory and each file that it made, with a
/// wide, a usual and a strict umask. The umask is set in the child only: it
/// is of the whole process.
#[test]
fn podnet_accepts_what_it_made_with_each_umask() {
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::process::CommandExt as _;
    for umask in [0o002, 0o022, 0o077] {
        let dir = test_host::private_dir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let file = at("r.yml");
        let text = format!(
            "networks:\n  a: direct\nstate_dir: {}\ncontrol: unix:{}\ndoors:\n  - listen: unix:{}\n    via: a\n    quota: 1GB\n    period: month\n",
            at("made/lib/r").display(),
            at("c.sock").display(),
            at("r.sock").display()
        );
        std::fs::write(&file, text).unwrap();
        let file = file.to_str().unwrap();
        for args in [
            &["link", "status", "--create"][..],
            &["link", "status"],
            &["route", "--config", file, "--run-for", "1"],
            &["route", "--config", file, "--run-for", "1"],
            &["route", "--config", file, "--detach", "--name", "r"],
            &["ps"],
            &["stop", "r"],
        ] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
            cmd.args(args)
                .env("HOME", dir.path())
                .env("PODNET_STATE_DIR", at("made/state/podnet"))
                .env("PODNET_RUN_DIR", at("made/run/podnet"))
                .env_remove("RUST_LOG");
            // SAFETY: umask() is safe between fork and exec.
            unsafe {
                cmd.pre_exec(move || {
                    libc::umask(umask);
                    Ok(())
                });
            }
            let out = cmd.output().unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{umask:03o} {args:?}: {err}");
            assert!(!err.contains("other users"), "{umask:03o} {args:?}: {err}");
        }
        assert!(at("made/lib/r/router-usage.json").exists(), "{umask:03o}");
        // No other user can write a directory or read a file.
        let mut todo = vec![at("made")];
        while let Some(path) = todo.pop() {
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let mode = meta.permissions().mode() & 0o777;
            let bad = if meta.is_dir() { 0o022 } else { 0o077 };
            assert_eq!(mode & bad, 0, "{umask:03o} {}: {mode:03o}", path.display());
            if meta.is_dir() {
                todo.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            }
        }
    }
}

/// `--check` and `--check --to` name the layer that decided for each door
/// and each guest. A bad `user_rules` file is a line, not a fault; the exit
/// code is of the doors, and of the guest of `--guest`.
#[test]
fn route_check_shows_the_layers() {
    let dir = test_host::private_dir().unwrap();
    let at = |name: &str| dir.path().join(name).display().to_string();
    let config = at("r.yml");
    std::fs::write(
        &config,
        format!(
            "networks:\n  out: direct\n  warp: direct\ndoors:\n  - listen: unix:{}\n    via: out\n    user_rules: {}\nguests:\n  - wire: unix:{}\n    net: 10.66.0.0/24\n    via: out\n    dns: fake\n    tailscale: warp\n    user_rules: {}\n",
            at("d.sock"),
            at("missing"),
            at("g.sock"),
            at("user")
        ),
    )
    .unwrap();
    let run = |more: &[&str]| {
        let mut args = vec!["route", "--config", &config, "--check"];
        args.extend(more);
        let out = podnet(&args, dir.path());
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let mesh = ["--to", "162.159.193.5:443"];

    std::fs::write(at("user"), "cidr:162.159.192.0/20=out\ndomain:x=nowhere\n").unwrap();
    let (code, out, _) = run(&[]);
    assert_eq!(code, 0, "{out}");
    for line in [
        format!(
            "door 0: layer 1: user_rules  {}  none  rules 0  error: the file is missing",
            at("missing")
        ),
        format!(
            "guest 0: layer 1: user_rules  {}  none  rules 0  error: line 2: ",
            at("user")
        ),
        "guest 0: layer 2: tailscale  warp\n".to_string(),
        "guest 0: layer 3: via  out\n".to_string(),
    ] {
        assert!(out.contains(&line), "{line:?} is not in {out}");
    }
    let (code, out, err) = run(&mesh);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\tdefault\tout\t-\t-\tvia\n"), "{out}");
    assert!(
        out.contains("\tcidr:0.0.0.0/0\twarp\t-\t-\ttailscale\n"),
        "{out}"
    );
    assert!(
        err.contains("guest 0: warning: user_rules") && err.contains("line 2"),
        "{err}"
    );

    std::fs::write(
        at("user"),
        "cidr:162.159.192.0/20=out\ndomain:x.test=reject\n",
    )
    .unwrap();
    let (code, out, _) = run(&mesh);
    assert_eq!(code, 0);
    assert!(
        out.contains("\tcidr:162.159.192.0/20\tout\t-\t-\tuser_rules\n"),
        "{out}"
    );
    // A rule of a port matches TCP only, and the output says so.
    std::fs::write(at("user"), "port:53=out\ndomain:x.test=reject\n").unwrap();
    let (_, out, err) = run(&["--to", "1.1.1.1:53"]);
    assert!(out.contains("\tport:53\tout\t-\t-\tuser_rules\n"), "{out}");
    let udp =
        "guest 0: the table is for TCP; UDP goes by rule cidr:0.0.0.0/0 to warp (layer tailscale)";
    assert!(err.contains(udp), "{err}");
    let (_, _, err) = run(&["--to", "1.1.1.1:54"]);
    assert_eq!(err.matches("UDP").count(), 0, "{err}");
    for (more, want) in [
        (&["--to", "x.test:1"][..], 0),
        (&["--to", "x.test:1", "--guest", "0"], 1),
        (&["--to", "y.test:1", "--guest", "0"], 0),
        (&["--to", "y.test:1", "--guest", "1"], 64),
        (&["--to", "x.test:1", "--door", "0"], 0),
    ] {
        let (code, out, err) = run(more);
        assert_eq!(code, want, "{more:?}: {out}{err}");
        assert_eq!(
            out.contains("guest\t"),
            want < 64 && !more.contains(&"--door"),
            "{more:?}"
        );
    }
}

/// T-1022: `--check` and a start name each rule that opens a private net, and
/// each rule that a block hides. `--check --to` gives the way of an open net, and
/// the block of another one.
#[test]
fn route_names_what_a_rule_opens() {
    let dir = test_host::private_dir().unwrap();
    let at = |name: &str| dir.path().join(name).display().to_string();
    std::fs::write(
        at("rules"),
        "cidr:100.64.0.0/10=road\ncidr:127.0.0.0/8=out\n",
    )
    .unwrap();
    let config = at("r.yml");
    let run = |opens: &str, more: &[&str]| {
        let text = format!(
            "networks:\n  out: direct\n  road: direct\nguests:\n  - wire: unix:{}\n    name: vm\n    net: 10.66.0.0/24\n    via: out\n    rules: {}\n    rule_opens: {opens}\n",
            at("g.sock"),
            at("rules")
        );
        std::fs::write(&config, text).unwrap();
        let mut args = vec!["route", "--config", &config];
        args.extend(more);
        let out = podnet(&args, dir.path());
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap(),
        )
    };
    let lost = "rules line 2: cidr:127.0.0.0/8=out has no effect for a guest: the block fixed:loopback always refuses it";
    let shut = "rules line 1: cidr:100.64.0.0/10=road has no effect for a guest: the default block fixed:cgnat refuses it; rule_opens: rules opens it";
    let open = "rules line 1 opens 100.64.0.0/10 over road";
    for (opens, first) in [("none", shut), ("rules", open)] {
        for (more, who) in [
            (&["--check"][..], "guest 0"),
            (&["--run-for", "1"], "guest vm"),
        ] {
            let (code, text) = run(opens, more);
            assert_eq!(code, 0, "{opens} {more:?}: {text}");
            for line in [first, lost] {
                let line = format!("podnet: route  {who}: {line}\n");
                assert_eq!(text.matches(&line).count(), 1, "{line:?}: {text}");
            }
        }
    }
    // The document of --check --json has a row for each of the two rules.
    let (code, text) = run("rules", &["--check", "--json"]);
    assert_eq!(code, 0, "{text}");
    let document: serde_json::Value = serde_json::from_str(&text).unwrap();
    let guest = &document["guests"][0];
    assert_eq!(guest["name"], "vm");
    assert_eq!(guest["policy"]["rule_opens"], "rules");
    let layer = &guest["layers"][0];
    assert_eq!(layer["layer"], "rules");
    let rows = serde_json::json!([
        {
            "line": 1, "rule": "cidr:100.64.0.0/10=road", "way": "road", "effect": "opens",
            "net": "100.64.0.0/10", "port": null, "block": null, "reason": null,
        },
        {
            "line": 2, "rule": "cidr:127.0.0.0/8=out", "way": "out", "effect": "no_effect",
            "net": null, "port": null, "block": "fixed:loopback",
            "reason": "the block fixed:loopback always refuses it",
        },
    ]);
    assert_eq!(layer["effects"], rows);
    assert_eq!(layer["effects_left_out"], 0);
    let (code, text) = run("rules", &["--check", "--json", "--to", "100.64.0.9:443"]);
    assert_eq!(code, 64, "{text}");
    for (opens, to, want, row) in [
        (
            "rules",
            "100.64.0.9:443",
            0,
            "\tcidr:100.64.0.0/10\troad\t-\t-\trules\n",
        ),
        (
            "none",
            "100.64.0.9:443",
            1,
            "\tfixed:cgnat\treject\t-\t-\tpolicy\n",
        ),
        (
            "rules",
            "10.1.2.3:443",
            1,
            "\tfixed:private\treject\t-\t-\tpolicy\n",
        ),
        (
            "rules",
            "100.100.100.200:80",
            1,
            "\tfixed:metadata\treject\t-\t-\tpolicy\n",
        ),
    ] {
        let (code, text) = run(opens, &["--check", "--to", to, "--guest", "0"]);
        assert_eq!(code, want, "{opens} {to}: {text}");
        assert!(text.contains(row), "{opens} {to}: {text}");
    }
}

/// The stderr of a router that runs has one line for each change of the user
/// rules, not for each look, with each `RUST_LOG`: a start with a bad file, a
/// good file, a bad edit, a file that is gone. A damaged table of the fake
/// addresses gives one line too.
#[test]
fn route_says_each_change_of_the_user_rules() {
    for level in ["", "off"] {
        let dir = test_host::private_dir().unwrap();
        let at = |name: &str| dir.path().join(name).display().to_string();
        std::fs::write(
            at("r.yml"),
            format!(
                "networks:\n  out: direct\ncontrol: unix:{}\nstate_dir: {}\nguests:\n  - wire: unix:{}\n    name: vm\n    net: 10.66.0.0/24\n    via: out\n    dns: fake\n    user_rules: {}\n",
                at("ctl"), at("state"), at("g.sock"), at("user")
            ),
        )
        .unwrap();
        std::fs::write(at("user"), "domain:a.test=reject\nbad\n").unwrap();
        let start = || {
            let child = Command::new(env!("CARGO_BIN_EXE_podnet"))
                .args(["route", "--config", &at("r.yml")])
                .env("HOME", dir.path())
                .env("RUST_LOG", level)
                .stdout(std::process::Stdio::null())
                .stderr(std::fs::File::create(at("log")).unwrap())
                .spawn()
                .unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !status(&at("ctl"), dir.path()).contains("guest ") {
                assert!(std::time::Instant::now() < end, "the router does not start");
            }
            child
        };
        let stop = |mut child: std::process::Child| {
            // SAFETY: kill() of a child that is not reaped yet.
            unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
            child.wait().unwrap();
            std::fs::read_to_string(at("log")).unwrap()
        };
        // Each step: the new content (`None`: no file), and what the status
        // has after it.
        let step = |text: Option<&str>, want: &str| {
            match text {
                Some(text) => std::fs::write(at("user"), text).unwrap(),
                None => std::fs::remove_file(at("user")).unwrap(),
            }
            let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !status(&at("ctl"), dir.path()).contains(want) {
                assert!(std::time::Instant::now() < end, "no {want:?} in the status");
            }
            // More looks give no more lines.
            for _ in 0..3 {
                status(&at("ctl"), dir.path());
            }
        };
        // With no flow and no status, the router looks by itself.
        let idle = |text: &str, want: &str| {
            std::fs::write(at("user"), text).unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !std::fs::read_to_string(at("log")).unwrap().contains(want) {
                assert!(std::time::Instant::now() < end, "no {want:?} in the log");
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        let child = start();
        idle("domain:a.test=idle\n", "\"idle\"");
        step(
            Some("domain:a.test=reject\ndomain:b.test=out\n"),
            "  file  rules 2",
        );
        step(Some("domain:c.test=nowhere\n"), "nowhere");
        step(None, "missing");
        let text = stop(child);
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("user_rules")).collect();
        let at_user = format!("podnet: route  user_rules {}: ", at("user"));
        let want = [
            "line 2: give MATCH=WAY; it adds no rule",
            "line 1: the way \"idle\" is not a network or a group of the router; it adds no rule",
            "in force, 2 rules",
            "line 1: the way \"nowhere\" is not a network or a group of the router; the last good content stays in force, 2 rules",
            "the file is missing (a file with only a comment removes the rules); the last good content stays in force, 2 rules",
        ]
        .map(|line| format!("{at_user}{line}"));
        assert_eq!(lines, want, "RUST_LOG={level:?}: {text}");

        // The start with no file, and a table of another version.
        for entry in std::fs::read_dir(at("state/names.d")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "names") {
                std::fs::write(path, "other\n").unwrap();
            }
        }
        let text = stop(start());
        assert_eq!(text.matches(want[4].as_str()).count(), 1, "{text}");
        assert_eq!(text.matches("another version").count(), 1, "{text}");
    }
}

/// The text status of the router at `control`; empty while none answers.
fn status(control: &str, home: &Path) -> String {
    std::thread::sleep(std::time::Duration::from_millis(50));
    let out = podnet(&["route", "--status", &format!("unix:{control}")], home);
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn route_publish_needs_a_host_address() {
    let mut rows = Vec::new();
    for (prefix, last) in [(24, 255), (30, 3)] {
        for end in [0, last] {
            for proto in ["tcp", "udp"] {
                rows.push((format!("networks:\n  a: direct\nguests:\n  - wire: unix:SOCK\n    net: 10.66.0.0/{prefix}\n    via: a\n    publish:\n      - {proto}:127.0.0.1:2222=10.66.0.{end}:22\n"),"is not a guest address of the net"));
            }
        }
    }
    each_file_exits_78(&rows);
}

#[test]
fn route_warp_syntax_lists_lanes() {
    let rows = ["warp:", "warp:bad", "warp:lane=2", "warp:identity=x,bad"]
        .map(|spec| (file(spec, "a", ""), "warp:lanes=N"));
    each_file_exits_78(&rows);
}

#[test]
fn route_listener_conflicts_name_both_keys() {
    let dir = test_host::private_dir().unwrap();
    let path = dir.path().join("r");
    for (door, dns, proto, port, key) in [
        (2222, 0, "tcp", 2222, "listen"),
        (0, 2222, "tcp", 2222, "dns"),
        (0, 2222, "udp", 2222, "dns"),
        (2222, 2222, "tcp", 0, "dns"),
        (0, 0, "tcp", 0, ""),
        (2222, 0, "udp", 2222, ""),
    ] {
        let text=format!("networks:\n  a: direct\ndoors:\n  - listen: 127.0.0.1:{door}\n    via: a\n    dns: 127.0.0.1:{dns}\n    dns_upstream: 127.0.0.1:53\nguests:\n  - wire: unix:{}/g\n    net: 10.0.0.0/24\n    via: a\n    publish:\n      - {proto}:127.0.0.1:{port}=10.0.0.2:22\n",dir.path().display());
        std::fs::write(&path, text).unwrap();
        let out = podnet(
            &["route", "--config", path.to_str().unwrap(), "--check"],
            dir.path(),
        );
        if key.is_empty() {
            assert!(out.status.success(), "{out:?}");
            continue;
        }
        let other = if port == 0 {
            "doors[0].listen"
        } else {
            "guests[0].publish[0]"
        };
        assert!(
            faults(&out, 78, other).is_none()
                && String::from_utf8_lossy(&out.stderr).contains(&format!("doors[0].{key}")),
            "{out:?}"
        );
    }
}

#[test]
fn route_yaml_errors_name_the_location() {
    let rows = [
        ("", "line 1", "router"),
        ("# Heading\n---\n\n42", "line 4", "router"),
        (
            "doors:\n  - listen: 127.0.0.1:0\n    via: a\n    allow_shadowed_rules: maybe",
            "doors[0].allow_shadowed_rules",
            "line 4",
        ),
        ("health:\n  interval: ten", "health.interval", "line 2"),
        (
            "doors:\n  - listen: 127.0.0.1:0\n    viaa: a",
            "doors[0].viaa",
            "line 3",
        ),
        ("doors:\n  - listen: 127.0.0.1:0", "doors[0].via", "line 2"),
    ];
    for (text, key, line) in rows {
        let err = podnet::router::parse(text).err().unwrap().to_string();
        assert!(
            err.contains(key)
                && err.contains(line)
                && !err.contains("u64")
                && !err.contains("struct Config"),
            "{err}"
        );
    }
}

#[test]
fn route_config_accepts_json_objects() {
    let dir = test_host::private_dir().unwrap();
    let file = dir.path().join("r");
    let duplicate = r#"{"networks":{"home":"direct","home":"direct"},"doors":[{"listen":"127.0.0.1:0","via":"home"}]}"#;
    let error = podnet::router::parse(duplicate).unwrap_err().to_string();
    assert!(error.contains("duplicate key"), "{error}");
    for (via, code) in [("home", 0), ("missing", 78)] {
        let doc = serde_json::json!({"networks":{"home":"direct"},"doors":[{"listen":"127.0.0.1:0","via":via}]});
        std::fs::write(&file, format!(" \n{doc}")).unwrap();
        let out = podnet(
            &["route", "--config", file.to_str().unwrap(), "--check"],
            dir.path(),
        );
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        if code == 78 {
            assert!(faults(&out, code, "doors[0].via").is_none());
        }
    }
}

#[test]
fn route_help_describes_probes_and_stale_sockets() {
    let dir = test_host::private_dir().unwrap();
    let out = podnet(&["route", "--help"], dir.path());
    let help = String::from_utf8_lossy(&out.stdout);
    for word in ["auto probe", "stale socket"] {
        assert!(
            help.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .contains(word),
            "{word}"
        );
    }
}

#[test]
fn a_json_syntax_error_uses_the_line_in_the_file() {
    let dir = test_host::private_dir().unwrap();
    let path = dir.path().join("route line 7.json");
    std::fs::write(&path, "{").unwrap();
    let out = podnet(&["route", "--config", path.to_str().unwrap()], dir.path());
    assert!(
        faults(&out, 78, "not valid JSON (line 1 column 1)").is_none(),
        "{out:?}"
    );
}

/// T-1022: a start and `--check` refuse a rule with another spelling of an address, with
/// its line and the right rule. Rules of a user give a line, and the router starts.
#[test]
fn route_check_refuses_another_spelling_of_an_address_in_a_rule() {
    let dir = test_host::private_dir().unwrap();
    let rules = dir.path().join("rules");
    let config = dir.path().join("r.yml");
    std::fs::write(&rules, "domain:a.test=a\ntcp:10.1:443=reject\n").unwrap();
    let want = "line 2: tcp:10.1:443: 10.1 is another spelling of the address 10.0.0.1, and the rule would never match; write tcp:10.0.0.1:443";
    for (key, code) in [("rules", 78), ("user_rules", 0)] {
        let text = format!(
            "networks:\n  a: direct\ndoors:\n  - listen: unix:{}\n    via: a\n    {key}: {}\n",
            dir.path().join("d.sock").display(),
            rules.display()
        );
        std::fs::write(&config, text).unwrap();
        for more in [&["--check"][..], &["--run-for", "1"]] {
            let mut args = vec!["route", "--config", config.to_str().unwrap()];
            args.extend(more);
            let out = podnet(&args, dir.path());
            let said = [out.stdout, out.stderr].concat();
            let said = String::from_utf8(said).unwrap();
            assert_eq!(out.status.code(), Some(code), "{key} {more:?}: {said}");
            assert!(said.contains(want), "{key} {more:?}: {said}");
        }
    }
}
