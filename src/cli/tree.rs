//! The clap tree of one command line.
//!
//! The tree of all commands has the help of each option, and its start costs
//! more than the rest of a short command. `ssh` starts one `podnet relay
//! connect` for each login, so a command line builds only the tree of its own
//! command. The full tree ([`Cli::command`]) stays the one of the help, of the
//! manual and of each refusal.

use std::ffi::OsString;

use clap::{Args as _, CommandFactory as _, FromArgMatches as _};

use super::argv::next_word;
use super::cmd;
use super::{Cli, Global};

/// The trees of the commands whose options are a type of their own.
macro_rules! commands {
    ($($word:literal => $args:ty,)*) => {
        /// The command `word` with its options and its own commands.
        fn command(word: &str) -> Option<clap::Command> {
            match word {
                $($word => Some(<$args>::augment_args(clap::Command::new($word))),)*
                _ => None,
            }
        }

        #[cfg(test)]
        const WORDS: &[&str] = &[$($word),*];
    };
}

commands! {
    "tunnel" => cmd::tunnel::TunnelArgs,
    "serve" => cmd::serve::ServeArgs,
    "share" => cmd::share::ShareArgs,
    "git" => cmd::git::GitArgs,
    "send" => cmd::transfer::SendArgs,
    "receive" => cmd::transfer::ReceiveArgs,
    "connect" => cmd::connect::ConnectArgs,
    "forward" => cmd::forward::ForwardArgs,
    "route" => cmd::route::RouteArgs,
    "ssh-relay" => cmd::ssh_relay::SshRelayArgs,
    "bench" => cmd::bench::BenchArgs,
    "exit" => cmd::exit::ExitArgs,
    "ports" => cmd::host::PortsArgs,
    "components" => cmd::components::ComponentsArgs,
    "net" => cmd::net::NetArgs,
    "warp" => cmd::warp::WarpArgs,
    "wg" => cmd::wg::WgArgs,
    "relay" => cmd::relay::RelayArgs,
    "derp" => cmd::derp::DerpArgs,
    "link" => cmd::link::LinkArgs,
    "cover" => cmd::cover::CoverArgs,
    "doctor" => cmd::host::DoctorArgs,
}

/// podnet with its global options and no command.
fn top() -> clap::Command {
    Global::augment_args(clap::Command::new("podnet"))
}

/// The tree that parses `argv`: podnet with the one command of `argv`, else
/// the full tree.
pub(crate) fn of(argv: &[String]) -> clap::Command {
    let top = top();
    match next_word(&top, &top, &mut argv.iter().skip(1)).and_then(|word| command(word)) {
        Some(command) => top.subcommand(command),
        None => Cli::command(),
    }
}

/// The command line `args`, when it is good. `None`: the full tree says what is
/// wrong, or prints the help.
pub(crate) fn parse(args: &[OsString]) -> Option<Cli> {
    let argv: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let matches = of(&argv).try_get_matches_from(args).ok()?;
    Cli::from_arg_matches(&matches).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each option, with what the parser does with it, and each command below.
    fn shape(cmd: &clap::Command, path: &str, out: &mut Vec<String>) {
        for arg in cmd.get_arguments() {
            out.push(format!("{path} {arg:?}"));
        }
        for sub in cmd.get_subcommands() {
            shape(sub, &format!("{path} {}", sub.get_name()), out);
        }
    }

    /// The tree of one command is the part of the full tree.
    #[test]
    fn each_small_tree_is_a_part_of_the_full_tree() {
        let mut full = Cli::command();
        full.build();
        for word in WORDS {
            let mut small = of(&["podnet".into(), word.to_string()]);
            assert_eq!(small.get_subcommands().count(), 1, "{word}");
            small.build();
            let (mut want, mut got) = (Vec::new(), Vec::new());
            shape(full.find_subcommand(word).unwrap(), word, &mut want);
            shape(small.find_subcommand(word).unwrap(), word, &mut got);
            assert_eq!(got, want, "{word}");
        }
    }

    /// Global options before the command keep the small tree, and a line that is
    /// not good goes to the full tree.
    #[test]
    fn a_line_finds_its_tree() {
        let tree = |line: &str| {
            let argv: Vec<String> = line.split(' ').map(str::to_string).collect();
            let args: Vec<OsString> = argv.iter().map(OsString::from).collect();
            (of(&argv).get_subcommands().count(), parse(&args).is_some())
        };
        for (line, one, good) in [
            ("podnet relay connect --pair-file f", true, true),
            ("podnet -v --proxy http://p:1 relay connect n", true, true),
            ("podnet relay connect -q n --token t", true, true),
            ("podnet relay connect", true, false),
            ("podnet relay --help", true, false),
            ("podnet relay -V", true, false),
            ("podnet ps --json", false, true),
            ("podnet nothing", false, false),
            ("podnet --nothing relay", false, false),
            ("podnet", false, false),
        ] {
            assert_eq!(
                tree(line),
                (if one { 1 } else { tree("podnet").0 }, good),
                "{line}"
            );
        }
    }

    /// A line that the small tree takes gives what the full tree gives: each command with
    /// each option of its own, and each global one before and after the command.
    #[test]
    fn a_line_has_one_meaning_in_the_two_trees() {
        fn lines(cmd: &clap::Command, path: &str, out: &mut Vec<String>) {
            let top = !path.contains(' ');
            let named = |arg: &&clap::Arg| !arg.is_positional() && (top || !arg.is_global_set());
            // Words for the places of a command that needs them.
            for places in ["", " a 1", " -- -q 1"] {
                out.push(format!("{path}{places}"));
                for arg in cmd.get_arguments().filter(named) {
                    let values = arg.get_possible_values();
                    let value = values.first().map_or("1", |value| value.get_name());
                    let long = arg.get_long().map(|long| format!("--{long}"));
                    let short = arg.get_short().map(|short| format!("-{short}"));
                    for name in long.into_iter().chain(short) {
                        for form in [format!("{name} {value}"), format!("{name}={value}"), name] {
                            out.push(format!("{path} {form}{places}"));
                            if arg.is_global_set() {
                                out.push(format!("{form} {path}{places}"));
                            }
                        }
                    }
                }
            }
            for sub in cmd.get_subcommands() {
                lines(sub, &format!("{path} {}", sub.get_name()), out);
            }
        }
        let mut full = Cli::command();
        full.build();
        let (mut all, mut good) = (Vec::new(), 0);
        for word in WORDS {
            lines(full.find_subcommand(word).unwrap(), word, &mut all);
        }
        for line in all {
            let words = std::iter::once("podnet").chain(line.split(' '));
            let args: Vec<OsString> = words.map(OsString::from).collect();
            if let Some(small) = parse(&args) {
                good += 1;
                let full = full.try_get_matches_from_mut(&args);
                let full = full.and_then(|matches| Cli::from_arg_matches(&matches));
                let full = full.unwrap_or_else(|e| panic!("{line}: {e}"));
                assert_eq!(format!("{small:?}"), format!("{full:?}"), "{line}");
            }
        }
        assert!(good > 500, "{good}");
    }
}
