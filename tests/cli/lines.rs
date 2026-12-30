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
