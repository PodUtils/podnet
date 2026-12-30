use super::*;

const TOKEN: &str = "eyJhIjoiYSIsInQiOiJ0IiwicyI6InMifQ==";

#[test]
fn the_secrets_leave_the_arguments() {
    let args: Vec<String> = [
        "tunnel",
        "--token",
        TOKEN,
        "--proxy=http://u:pw@proxy:3128",
        "--url",
        "http://127.0.0.1:8080",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let env = |k: &str| (k == "NO_PROXY").then(|| "localhost".to_string());
    let (kept, vars) = split_secrets(&args, &env);
    assert_eq!(kept, ["tunnel", "--url", "http://127.0.0.1:8080"]);
    assert!(vars.contains(&("TUNNEL_TOKEN".into(), TOKEN.into())));
    assert!(vars.contains(&("PODNET_PROXY".into(), "http://u:pw@proxy:3128".into())));
    assert!(vars.contains(&("NO_PROXY".into(), "localhost".into())));
    // A proxy with no password stays on the command line.
    let (kept, _) = split_secrets(
        &["tunnel".into(), "--proxy".into(), "http://p:3128".into()],
        &|_| None,
    );
    assert_eq!(kept, ["tunnel", "--proxy", "http://p:3128"]);
    // The env file reads back, also a value of two lines, whose second line is no
    // variable for an older podnet. No value can give another variable.
    let mut vars = vars;
    vars.insert(
        1,
        ("PODNET_RELAY_CONNECT_TOKEN".into(), "mark+\nword".into()),
    );
    let text = env_text(&vars).unwrap();
    assert_eq!(parse_env(&text), vars);
    let old = text.lines().find(|line| line.contains("word")).unwrap();
    assert!(old.split_once('=').is_none(), "{old}");
    for value in ["x\nB=y", "x\ny\rz"] {
        assert!(
            env_text(&[("A".into(), value.into())]).is_err(),
            "{value:?}"
        );
    }
}

/// The token goes to the variable that the command reads, wherever the options of
/// `relay` stand.
#[test]
fn the_token_of_a_relay_connect_has_its_own_variable() {
    let connect = crate::instances::CONNECT_TOKEN_VARIABLE;
    for (line, key) in [
        ("relay connect NAME --token T", connect),
        (
            "relay --relay https://r.test connect NAME --token T",
            connect,
        ),
        (
            "relay --relay=https://r.test connect node --token=T",
            connect,
        ),
        ("relay node connect --token T", "TUNNEL_TOKEN"),
        ("tunnel --token T --url http://127.0.0.1:80", "TUNNEL_TOKEN"),
    ] {
        let args: Vec<String> = line.split(' ').map(str::to_string).collect();
        let (kept, vars) = split_secrets(&args, &|_| None);
        assert_eq!(vars, [(key.to_string(), "T".to_string())], "{line}");
        assert!(!kept.iter().any(|arg| arg.contains("token")), "{line}");
    }
}
/// A token with the line ends of another system goes into the file of an entry.
#[test]
fn a_token_that_was_copied_badly_is_a_good_variable() {
    let args = ["relay", "connect", "NAME", "--token", " mark+\r\nword\r\n"];
    let (_, vars) = split_secrets(&args.map(str::to_string), &|_| None);
    assert_eq!(vars[0].1, "mark+\nword");
    assert_eq!(parse_env(&env_text(&vars).unwrap()), vars);
}

/// The unit and the crontab lines of `pod-unit`: no secret, the run line,
/// no restart after 64 and 78, a restart after a failure alone (no
/// watchdog line in the crontab), and the log after the crontab line.
#[test]
fn the_unit_and_the_cron_line_hold_no_secret() {
    let exe = Path::new("/home/u/.local/bin/podnet");
    let dir = Path::new("/home/u/.local/state/podnet/autostart");
    let line = run_line(exe, "web", dir);
    assert_eq!(
        line,
        "/home/u/.local/bin/podnet autostart run web --dir /home/u/.local/state/podnet/autostart"
    );
    let unit = unit("web", exe, dir);
    let text = pod_unit::systemd::render(&unit).unwrap();
    for want in [
        "# Written by podnet autostart.\n",
        &format!("\nExecStart={line}\n"),
        "\nRestart=on-failure\n",
        "\nRestartPreventExitStatus=64 78\n",
        "\nWantedBy=default.target\n",
        "AF_NETLINK",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    assert!(!text.contains(TOKEN));
    assert!(systemd_ours(&text, "web"));
    let cron = pod_unit::cron::lines(&unit).unwrap();
    assert_eq!(
        cron,
        [format!(
            "@reboot {line} >>/home/u/.local/state/podnet/autostart/web.log 2>&1"
        )]
    );
}

// Issue 265: a unit takes % and $ as its own specifiers.
#[test]
fn the_unit_line_quotes_for_systemd() {
    let unit = unit(
        "web",
        Path::new("/opt/c f/podnet"),
        Path::new("/tmp/%h/$X/a\"b"),
    );
    let text = pod_unit::systemd::render(&unit).unwrap();
    let want = r#"ExecStart="/opt/c f/podnet" autostart run web --dir "/tmp/%%h/$$X/a\"b""#;
    assert!(text.contains(want), "{text}");
}

/// A unit and a crontab line of an older podnet count as podnet's: an
/// upgrade replaces and removes them. Other lines stay.
#[test]
fn the_marks_of_an_older_podnet_are_podnets() {
    let old_unit = "# podnet autostart web\n[Unit]\nDescription=podnet autostart web\n";
    assert!(systemd_ours(old_unit, "web"));
    assert!(!systemd_ours(old_unit, "webx"));
    assert!(!systemd_ours("[Unit]\n", "web"));
    let unit = unit("web", Path::new("/b/podnet"), Path::new("/d"));
    let other = "MAILTO=\"\"\n0 3 * * * backup # podnet autostart webx\n@daily x\n";
    let old = format!("{other}@reboot /b/podnet autostart run web --dir /d >> /d/web.log 2>&1 # podnet autostart web\n");
    assert!(cron_ours(&old, &unit, "web"));
    assert!(!cron_ours(other, &unit, "web"));
    assert_eq!(crontab_without_legacy(&old, "web"), other);
    let (new, found) =
        pod_unit::cron::table(other, &unit, Some(&pod_unit::cron::lines(&unit).unwrap()));
    assert!(
        !found && new.starts_with(other) && cron_ours(&new, &unit, "web"),
        "{new}"
    );
    assert_eq!(
        pod_unit::cron::table(&new, &unit, None),
        (other.to_string(), true)
    );
}

#[test]
fn names() {
    assert!(check_name("web-1_a").is_ok());
    for bad in ["", "a/b", "a b", "..", &"x".repeat(65)] {
        assert!(check_name(bad).is_err(), "{bad}");
    }
}

/// GitHub #734: a binary under `/var/tmp` (kept across a reboot) or a home
/// is lasting; a binary under `/tmp`, `/dev/shm` or the runtime directory is
/// in a directory that the host clears.
#[test]
fn a_binary_is_refused_only_in_a_directory_that_the_host_clears() {
    let dirs = [
        PathBuf::from("/tmp"),
        PathBuf::from("/dev/shm"),
        PathBuf::from("/run/user/1000"),
    ];
    let cases = [
        ("/var/tmp/home/.local/bin/podnet", None),
        ("/home/u/.local/bin/podnet", None),
        ("/usr/local/bin/podnet", None),
        ("/tmp/x/podnet", Some("/tmp")),
        ("/dev/shm/podnet", Some("/dev/shm")),
        ("/run/user/1000/podnet", Some("/run/user/1000")),
    ];
    for (exe, want) in cases {
        let got = cleared_dir(Path::new(exe), &dirs);
        assert_eq!(got.as_deref(), want.map(Path::new), "{exe}");
    }
    assert!(!cleared_dirs().contains(&PathBuf::from("/var/tmp")));
}

/// T-706, T-708 (GitHub #842, #844): with no systemd user manager and no
/// crontab, the reason of `autostart add` names only the forms of Linux.
/// pod-unit probes launchd also on Linux; podnet drops its reason.
#[test]
fn the_line_of_no_autostart_names_only_the_forms_of_linux() {
    struct NoForm(std::cell::RefCell<Vec<String>>);
    impl Host for NoForm {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            _: Option<&[u8]>,
        ) -> std::result::Result<pod_core::process::Ran, pod_core::Failure> {
            self.0.borrow_mut().push(program.to_string());
            let io = std::io::Error::from(std::io::ErrorKind::NotFound);
            Err(pod_core::Failure::caused(
                pod_core::Stage::Host,
                pod_core::Class::Unavailable,
                format!("{program} {}", args.join(" ")),
                io,
            ))
        }
    }
    let places = Places {
        systemd_user: PathBuf::from("/nonexistent/systemd/user"),
        launch_agents: PathBuf::new(),
        scratch: PathBuf::from("/nonexistent"),
        uid: 30033,
        windows_user: String::new(),
    };
    let host = NoForm(Default::default());
    let Err(why) = probe(&host, &places) else {
        panic!("a form with no program")
    };
    for form in ["systemctl --user", "crontab -l"] {
        assert!(why.contains(form), "{form}: {why}");
    }
    for word in [
        "launchctl",
        "gui/",
        "launchd",
        "macOS",
        "Windows",
        "schtasks",
    ] {
        assert!(!why.contains(word), "{word}: {why}");
    }
    // The probe runs the programs of Linux alone.
    assert_eq!(*host.0.borrow(), ["systemctl", "crontab"]);
}
