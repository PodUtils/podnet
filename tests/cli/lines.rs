//! The lines and exit codes of local commands.

use std::process::Command;

fn command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_podnet"))
}

#[test]
fn a_missing_input_path_exits_66() {
    for args in [
        &["relay", "connect", "--pair-file", "/nonexistent/missing"][..],
        &["share", "--file", "/nonexistent/missing"],
    ] {
        let out = command().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(66), "{out:?}");
    }
}

#[test]
fn a_wide_pair_file_gives_one_step() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let relay = dir.path().join("relay");
    std::fs::create_dir(&relay).unwrap();
    for path in [dir.path(), &relay] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let path = relay.join("pair-wide.json");
    std::fs::write(&path, "{}").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    for args in [
        &["connect", "--pair-file", path.to_str().unwrap()][..],
        &["connect", "wide"],
        &["stop", "wide"],
    ] {
        let out = command()
            .env("PODNET_STATE_DIR", dir.path())
            .arg("relay")
            .args(args)
            .output()
            .unwrap();
        let line = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(78), "{line}");
        assert_eq!(line.matches("chmod 600").count(), 1, "{line}");
    }
}

#[test]
fn a_derp_proxy_failure_has_one_cause() {
    let dir = tempfile::tempdir().unwrap();
    let ticket = "derp:ajmgmztgmztgmztgmztgmztgmztgmztgmztgmztgmztgmztgmztgmciaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaag5tcmrxfyyc4mboge";
    for servers in ["127.0.0.1", "127.0.0.1,127.0.0.2,127.0.0.3"] {
        let out = command()
            .env("PODNET_STATE_DIR", dir.path())
            .env("NO_PROXY", "")
            .env("no_proxy", "")
            .env_remove("RUST_LOG")
            .args([
                "derp",
                "connect",
                ticket,
                "--server",
                servers,
                // Another host than each server, as a proxy is.
                "--proxy",
                "http://127.0.0.9:1",
            ])
            .output()
            .unwrap();
        let line = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(69), "{line}");
        assert_eq!(
            line.matches("could not reach the proxy").count(),
            1,
            "{line}"
        );
    }
}

#[test]
fn an_optional_network_names_the_cause_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("route.yml");
    std::fs::write(&file, "networks:\n  home: direct\n  out: process\noptional:\n  out: home\nhealth:\n  target: 127.0.0.1:4321\ndoors:\n  - listen: unix:d.sock\n    via: out\n").unwrap();
    let out = command()
        .current_dir(dir.path())
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env_remove("PODNET_PROXY")
        .env("NO_PROXY", "")
        .env("no_proxy", "")
        .args(["route", "--config", "route.yml", "--run-for", "1"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    let line = text
        .lines()
        .find(|s| s.contains("fallback home:"))
        .unwrap_or_else(|| panic!("{text}"));
    assert_eq!(
        line.matches("could not reach the proxy").count(),
        1,
        "{line}"
    );
}

#[test]
fn add_door_lists_the_door_keys() {
    let out = command().args(["route", "--help"]).output().unwrap();
    let help = String::from_utf8_lossy(&out.stdout);
    let door = help
        .split_once("--add-door <DOOR>")
        .unwrap()
        .1
        .split("\n      --")
        .next()
        .unwrap();
    for key in [
        "listen",
        "via",
        "user_rules",
        "rules",
        "allow_shadowed_rules",
        "dns",
        "dns_upstream",
        "dial_timeout",
        "rate",
        "quota",
        "period",
        "on_exhaust",
    ] {
        assert!(
            door.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|word| word == key),
            "{key}: {door}"
        );
    }
}
