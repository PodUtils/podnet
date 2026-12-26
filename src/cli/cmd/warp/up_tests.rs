use clap::Parser;

use super::*;
use crate::cli::{Cli, Command};

fn warp_args(extra: &[&str]) -> Result<WarpArgs, clap::Error> {
    let mut argv = vec!["podnet", "warp", "up"];
    argv.extend_from_slice(extra);
    match Cli::try_parse_from(argv)?.command {
        Command::Warp(args) => Ok(*args),
        _ => panic!("not warp"),
    }
}

#[test]
fn warp_up_tun_args_replace_only_when_set() {
    let args = warp_args(&["--tun"]).unwrap();
    let plain = warp_up_tun_args(&args, 30, false);
    assert!(!plain.contains(&"--replace".to_string()), "{plain:?}");
    let replaced = warp_up_tun_args(&args, 30, true);
    assert!(replaced.contains(&"--replace".to_string()), "{replaced:?}");
    let parsed = Cli::try_parse_from(std::iter::once("podnet".to_string()).chain(replaced));
    assert!(parsed.is_ok(), "the argv parses");
}

/// The firewall of `warp tun`: `warp up --tun` gives each rule to it, and the
/// proxy mode takes none.
#[test]
fn warp_up_tun_keeps_the_rules_of_allow_in() {
    let rules = ["tcp:22", "udp:5000-5100@100.96.0.0/12", "icmp"];
    let flags = rules.map(|r| ["--allow-in", r]).concat();
    let args = warp_args(&[&["--tun"], &flags[..]].concat()).unwrap();
    let argv = warp_up_tun_args(&args, 30, false);
    let parsed = Cli::try_parse_from(std::iter::once("podnet".to_string()).chain(argv));
    let Command::Warp(args) = parsed.unwrap().command else {
        panic!("not warp")
    };
    let WarpCommand::Tun { allow_in, .. } = args.command else {
        panic!("not tun")
    };
    let given: Vec<String> = allow_in.iter().map(ToString::to_string).collect();
    assert_eq!(given, rules);
    assert!(warp_args(&["--allow-in", "tcp:22"]).is_err());
    assert!(warp_args(&["--tun", "--allow-in", "tcp:0"]).is_err());
}

#[test]
fn warp_up_tun_refuses_the_proxy_flags() {
    for flags in [
        &["--tun", "--env-d"][..],
        &["--tun", "--dns", "127.0.0.1:5353"],
        &["--tun", "--proxy-user", "u", "--proxy-password-file", "/f"],
    ] {
        let err = warp_args(flags)
            .err()
            .unwrap_or_else(|| panic!("{flags:?}"));
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
    }
    assert!(warp_args(&["--tun", "--replace"]).is_ok());
}
