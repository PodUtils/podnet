//! The tests of the glue of `pod-warp`: the files beside an identity file,
//! the exit codes and the mode of an identity file.

use super::*;

#[test]
fn the_files_beside_an_identity_file() {
    assert_eq!(
        door_file_of(Path::new("/s/warp.json")),
        Path::new("/s/warp-door.json")
    );
    assert_eq!(
        leg_file_of(Path::new("/s/warp.json")),
        Path::new("/s/warp-leg.json")
    );
}

// The classes of `pod-warp` give podnet's exit codes.
#[test]
fn a_failure_keeps_its_exit_code() {
    use pod_core::{Class, Stage};
    let code = |class| crate::exit::code_of(&failed(Failure::new(Stage::Warp, class, "x")));
    assert_eq!(code(Class::Usage), crate::exit::USAGE);
    assert_eq!(code(Class::Config), crate::exit::CONFIG);
    assert_eq!(code(Class::Unavailable), crate::exit::UNAVAILABLE);
    assert_eq!(code(Class::Protocol), crate::exit::UNAVAILABLE);
}

// A loose identity file is refused with the remedy (issue 253: a
// directory is a usage error).
#[test]
fn a_loose_identity_file_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state/podnet/warp.json");
    write_private(&path, b"{}").unwrap();
    check_private(&path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let err = format!("{:#}", check_private(&path).unwrap_err());
    assert!(err.contains("chmod 600"), "{err}");
    let err = check_private(dir.path()).unwrap_err();
    assert_eq!(crate::exit::code_of(&err), crate::exit::USAGE, "{err:#}");
}

#[cfg(unix)]
#[test]
fn a_warp_identity_with_a_wrong_mode_exits_71() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("warp.json");
    write_private(&path, b"{}").unwrap();
    for mode in [0o644u32, 0o640, 0o604, 0o666] {
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        let err = check_private(&path).unwrap_err();
        assert_eq!(
            crate::exit::code_of(&err),
            crate::exit::OS_ERROR,
            "{mode:04o}: {err:#}"
        );
        let load_err = WarpClient::load(&path).err().expect("loose mode");
        assert_eq!(
            crate::exit::code_of(&load_err),
            crate::exit::OS_ERROR,
            "{mode:04o}: {load_err:#}"
        );
    }
    // `pod-warp` gives a foreign owner as `Class::Permission` (v0.88.0,
    // PodUtils/podnet#800 ask 4).
    let owner_err = failed(Failure::new(
        pod_core::Stage::Warp,
        pod_core::Class::Permission,
        "/tmp/w.json belongs to user 0, not to this user (1000); it is not used",
    ));
    assert_eq!(
        crate::exit::code_of(&owner_err),
        crate::exit::OS_ERROR,
        "{owner_err:#}"
    );
    if pod_warp::files::this_uid() != 0 && Path::new("/etc/passwd").exists() {
        let err = check_private(Path::new("/etc/passwd")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::OS_ERROR, "{err:#}");
    }
}
