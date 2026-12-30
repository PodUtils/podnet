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
