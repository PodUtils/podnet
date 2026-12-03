use std::cell::RefCell;
use std::ffi::OsString;

use pod_core::process::Ran;

use super::*;

const TOKEN: &str = "eyJhIjoiYWNjb3VudCIsInQiOiJ0dW5uZWwiLCJzIjoic2VjcmV0In0=";

/// A host in a test: root or not, systemd or not, and each program that it
/// runs recorded. `id -u ACCOUNT` gives 990. A file of a secret is of root
/// (the test may run as another user); its mode is the real mode.
struct FakeHost {
    admin: bool,
    systemd: bool,
    /// The exit code of `systemctl restart`.
    restart: i32,
    ran: RefCell<Vec<String>>,
}

impl FakeHost {
    fn new(admin: bool, systemd: bool) -> FakeHost {
        FakeHost {
            admin,
            systemd,
            restart: 0,
            ran: RefCell::new(Vec::new()),
        }
    }
}

impl Host for FakeHost {
    fn run(&self, program: &str, args: &[&str], _: Option<&[u8]>) -> Result<Ran, Failure> {
        self.ran
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        let (code, stdout) = match (program, args.first().copied()) {
            ("id", _) => (0, "990\n"),
            ("systemctl", Some("restart")) => (self.restart, ""),
            ("systemctl", Some("show")) => {
                (0, "ActiveState=active\nSubState=running\nNRestarts=0\n")
            }
            _ => (0, ""),
        };
        Ok(Ran {
            code: Some(code),
            stdout: stdout.to_string(),
            stderr: if code == 0 {
                String::new()
            } else {
                "failed".into()
            },
        })
    }

    fn admin(&self) -> bool {
        self.admin
    }

    fn systemd_booted(&self) -> bool {
        self.systemd
    }

    fn file_meta(&self, path: &Path) -> std::io::Result<pod_unit::FileMeta> {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::symlink_metadata(path)?;
        Ok(pod_unit::FileMeta {
            uid: Some(0),
            mode: Some(meta.permissions().mode() & 0o7777),
        })
    }
}

/// The places under a temporary root: the test writes nothing to the host.
fn places(root: &Path) -> Places {
    Places {
        units: SystemPlaces {
            systemd: root.join("etc/systemd/system"),
            launch_daemons: root.join("Library/LaunchDaemons"),
        },
        env_dir: root.join("etc/podnet"),
    }
}

fn spec(name: &str, args: &[&str]) -> Spec {
    Spec {
        name: name.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        user: None,
        write: Vec::new(),
    }
}

const EXE: &str = "/usr/local/bin/podnet";

fn no_env(_: &str) -> Option<String> {
    None
}

#[test]
fn service_print_unit_is_hardened() {
    let root = tempfile::tempdir().unwrap();
    let mut with_user = spec("web", &["tunnel", "--token", TOKEN]);
    with_user.user = Some("podnet".into());
    for (spec, account) in [
        (
            spec("web", &["tunnel", "--token", TOKEN]),
            "DynamicUser=yes",
        ),
        (with_user, "User=podnet"),
    ] {
        let (unit, _) = unit(&spec, Path::new(EXE), &places(root.path()), &no_env).unwrap();
        let text = pod_unit::systemd::render(&unit).unwrap();
        for line in [
            account,
            "EnvironmentFile=",
            "LimitNOFILE=70000",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "StateDirectory=podnet-web",
            "Restart=always",
            "Environment=\"PODNET_STATE_DIR=/var/lib/podnet-web\"",
            "ExecStart=/usr/local/bin/podnet tunnel",
            "WantedBy=multi-user.target",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert!(!text.contains(TOKEN), "{text}");
        assert!(pod_unit::systemd::audit(&text, true).is_empty(), "{text}");
    }
    // The text is the same at each render: --print-unit writes nothing.
    assert!(!root.path().join("etc").exists());
}

/// The family of the refusals before any write: each case has its class
/// (its exit code), and no file is written.
#[test]
fn an_install_is_refused_before_any_write() {
    let root = tempfile::tempdir().unwrap();
    let places = places(root.path());
    let cases: [(&str, Spec, &str, FakeHost, Class); 5] = [
        (
            "no root",
            spec("web", &["status"]),
            EXE,
            FakeHost::new(false, true),
            Class::Refused,
        ),
        (
            "no systemd",
            spec("web", &["status"]),
            EXE,
            FakeHost::new(true, false),
            Class::Unavailable,
        ),
        (
            "a bad name",
            spec("a/b", &["status"]),
            EXE,
            FakeHost::new(true, true),
            Class::Usage,
        ),
        (
            "a secret in an argument",
            spec("web", &["serve", "--auth-token", TOKEN]),
            EXE,
            FakeHost::new(true, true),
            Class::Usage,
        ),
        (
            "a binary in a home",
            spec("web", &["status"]),
            "/home/u/podnet",
            FakeHost::new(true, true),
            Class::Config,
        ),
    ];
    for (what, spec, exe, host, class) in cases {
        let err = install(&spec, Path::new(exe), &places, &host, &no_env).unwrap_err();
        let failure = err
            .downcast_ref::<Failure>()
            .unwrap_or_else(|| panic!("{what}: {err:#}"));
        assert_eq!(failure.class, class, "{what}: {err:#}");
        assert!(!root.path().join("etc").exists(), "{what}");
        assert!(host.ran.borrow().is_empty(), "{what}");
    }
}

#[test]
fn service_install_keeps_no_secret_in_the_unit() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let places = places(root.path());
    let host = FakeHost::new(true, true);
    let env = |k: &str| (k == "NO_PROXY").then(|| "localhost".to_string());
    let s = spec(
        "web",
        &[
            "tunnel",
            "--token",
            TOKEN,
            "--proxy=http://u:p$w@proxy:3128",
        ],
    );
    let done = install(&s, Path::new(EXE), &places, &host, &env).unwrap();
    assert!(done.iter().any(|l| l.contains("TUNNEL_TOKEN")), "{done:?}");
    let text = std::fs::read_to_string(places.unit_file("web")).unwrap();
    assert!(!text.contains(TOKEN) && !text.contains("p$w"), "{text}");
    let env_file = places.env_file("web");
    let vars = std::fs::read_to_string(&env_file).unwrap();
    assert!(vars.contains(&format!("TUNNEL_TOKEN={TOKEN}\n")), "{vars}");
    assert!(
        vars.contains("PODNET_PROXY=\"http://u:p\\$w@proxy:3128\"\n"),
        "{vars}"
    );
    assert!(vars.contains("NO_PROXY=localhost\n"), "{vars}");
    let mode = std::fs::metadata(&env_file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let ran = host.ran.borrow().join("\n");
    assert!(
        ran.contains("systemctl restart podnet-web.service"),
        "{ran}"
    );

    // The state of the service names the unit and finds no gap.
    let state = status("web", &places, &host).unwrap();
    assert_eq!(state.systemd["ActiveState"], "active");
    assert_eq!(state.env_mode.as_deref(), Some("600"));
    assert!(state.missing_hardening.is_empty(), "{state:?}");

    // A removal removes the unit and the variables; a second exits 69.
    let removed = remove("web", &places, &host).unwrap();
    assert!(
        removed
            .iter()
            .any(|l| l.contains("kept the state directory")),
        "{removed:?}"
    );
    assert!(!places.unit_file("web").exists() && !env_file.exists());
    let err = remove("web", &places, &host).unwrap_err();
    assert_eq!(
        crate::exit::code_of(&err),
        crate::exit::UNAVAILABLE,
        "{err:#}"
    );
    let err = status("web", &places, &host).unwrap_err();
    assert_eq!(
        crate::exit::code_of(&err),
        crate::exit::UNAVAILABLE,
        "{err:#}"
    );
}

/// A unit that does not start leaves no unit and no file of variables.
#[test]
fn an_install_that_does_not_start_leaves_nothing() {
    let root = tempfile::tempdir().unwrap();
    let places = places(root.path());
    let mut host = FakeHost::new(true, true);
    host.restart = 1;
    let s = spec("web", &["tunnel", "--token", TOKEN]);
    install(&s, Path::new(EXE), &places, &host, &no_env).unwrap_err();
    assert!(!places.unit_file("web").exists());
    assert!(!places.env_file("web").exists());
}

/// A-N-11: each start of the service (PrivateTmp gives a new /tmp, and the
/// home of DynamicUser is not the user's) reads the same `warp.json`, so a
/// restart makes no new WARP device. With no PODNET_STATE_DIR in the unit,
/// the second start would find no identity and register a new device.
#[test]
fn a_restart_of_a_warp_service_reads_the_same_identity() {
    let root = tempfile::tempdir().unwrap();
    let (unit, _) = unit(
        &spec("w", &["warp", "socks"]),
        Path::new(EXE),
        &places(root.path()),
        &no_env,
    )
    .unwrap();
    let text = pod_unit::systemd::render(&unit).unwrap();
    assert!(text.contains("\nStateDirectory=podnet-w\n"), "{text}");
    let fixed = format!("{STATE_ROOT}/podnet-w");
    assert!(
        text.contains(&format!("\"PODNET_STATE_DIR={fixed}\"")),
        "{text}"
    );
    // The fixed directory of the unit, under the temporary root.
    let state = root.path().join(fixed.trim_start_matches('/'));
    let start = |n: u32, with_state: bool| {
        let tmp = root.path().join(format!("private-tmp-{n}"));
        let home = root.path().join(format!("home-{n}"));
        let state = state.clone();
        move |key: &str| -> Option<OsString> {
            match key {
                "PODNET_STATE_DIR" if with_state => Some(state.clone().into()),
                "TMPDIR" => Some(tmp.clone().into()),
                "HOME" => Some(home.clone().into()),
                _ => None,
            }
        }
    };
    for (with_state, kept) in [(true, true), (false, false)] {
        let first = crate::state::choose(&start(1, with_state))
            .unwrap()
            .unwrap();
        std::fs::write(first.join("warp.json"), "{}").unwrap();
        let again = crate::state::find_existing_in(&start(2, with_state), "warp.json").unwrap();
        assert_eq!(
            again.is_some(),
            kept,
            "PODNET_STATE_DIR in the unit: {with_state}"
        );
        if kept {
            assert_eq!(again.unwrap(), state.join("warp.json"));
        }
    }
}

#[test]
fn the_file_of_variables_quotes_for_systemd() {
    let vars: Vars = vec![
        ("A".into(), "plain-1.2:3".into()),
        ("B".into(), "a b\"c\\d$e`f".into()),
    ];
    let text = env_text_systemd(&vars).unwrap();
    assert!(text.contains("\nA=plain-1.2:3\n"), "{text}");
    assert!(text.contains("\nB=\"a b\\\"c\\\\d\\$e\\`f\"\n"), "{text}");
    let err = env_text_systemd(&[("C".into(), "x\ny".into())]).unwrap_err();
    assert_eq!(crate::exit::code_of(&err), crate::exit::USAGE);
}

/// T-219: `--print-unit` renders the unit of each binary; only a binary that
/// `ProtectHome=tmpfs` hides gets the warning text, and only `install`
/// refuses it.
#[test]
fn a_hidden_binary_is_a_warning_of_the_print_and_a_refusal_of_the_install() {
    let root = tempfile::tempdir().unwrap();
    let places = places(root.path());
    let cases = [
        ("/usr/local/bin/podnet", false),
        ("/opt/podnet/podnet", false),
        ("/homes/podnet", false),
        ("/home/runner/work/podnet/target/debug/podnet", true),
        ("/root/podnet", true),
        ("/run/user/1000/podnet", true),
    ];
    for (exe, hidden) in cases {
        let exe = Path::new(exe);
        let text = render(&spec("web", &["status"]), exe, &places)
            .unwrap_or_else(|e| panic!("{}: {e:#}", exe.display()));
        assert!(text.contains("ProtectHome=tmpfs"), "{}", exe.display());
        assert_eq!(hidden_exe(exe).is_some(), hidden, "{}", exe.display());
        let host = FakeHost::new(true, true);
        let refused = install(&spec("web", &["status"]), exe, &places, &host, &no_env)
            .err()
            .and_then(|e| e.downcast_ref::<Failure>().map(|f| f.class));
        if hidden {
            assert_eq!(refused, Some(Class::Config), "{}", exe.display());
        }
    }
}
