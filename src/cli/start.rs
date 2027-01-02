//! The start guard of a server command (T-739, T-740; GitHub #879, #880).
//!
//! A command that takes `--run-for` serves until a stop signal or the end
//! of `--run-for`. Its start can take long: it dials a quick-tunnel
//! service, an edge, a relay or a peer. The guard covers that start:
//!
//! - `--run-for` counts from the start of the command. When it ends before
//!   the command is up, the command ends with one line that names what the
//!   start waits for, and exit 124 (a planned end for `--detach`).
//! - A first stop signal during the start logs `Ctrl-C: stopping` (or
//!   `SIGTERM: stopping`) and ends the command with exit 0. A second signal
//!   has the default action (128 and its number).
//! - Each [`BEAT`] of the start, one line names what the start waits for.
//!
//! The command is up when it arms the stop ([`podnet::detach::arm_stop`]:
//! its ready line, or its first wait for a stop signal). From then on, the
//! command takes the signals and its deadline itself.

use std::future::Future;
use std::time::Duration;

use anyhow::Result;

use crate::cli::signals::{begin_start, command_start, deadline_of, sleep_until_opt, stop_request};

/// The time between two lines of a slow start.
pub(crate) const BEAT: Duration = Duration::from_secs(10);

/// A server command: its name and its `--run-for`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Serving {
    pub(crate) name: String,
    pub(crate) run_for: Option<u64>,
    /// A request to a server that runs (`route --control`): nothing starts here.
    pub(crate) asks: bool,
}

/// The flags that make a server command do one task and exit (as
/// `ENDS_ALONE` of `argv.rs`): no start guard.
const ONE_TASK: &[&str] = &[
    "--check",
    "--check-bind",
    "--hash-password",
    "--add-user",
    "--replace-user",
    "--stdio",
];

/// The server command of `argv`: a command whose flags hold `--run-for`,
/// with no flag of [`ONE_TASK`]. None for each other command, and for a
/// command line that does not parse.
pub(crate) fn serving(argv: &[String]) -> Option<Serving> {
    let own = argv.iter().take_while(|arg| *arg != "--");
    if own.into_iter().any(|arg| {
        ONE_TASK
            .iter()
            .any(|flag| arg == flag || arg.starts_with(&format!("{flag}=")))
    }) {
        return None;
    }
    let mut command = crate::cli::tree::of(argv);
    command.build();
    let matches = command.try_get_matches_from_mut(argv).ok()?;
    let (mut leaf, mut found) = (&command, &matches);
    let mut words = Vec::new();
    while let Some((name, sub)) = found.subcommand() {
        leaf = leaf.find_subcommand(name)?;
        found = sub;
        words.push(name.to_string());
    }
    if !leaf.get_arguments().any(|arg| arg.get_id() == "run_for") {
        return None;
    }
    let run_for = found.try_get_one::<u64>("run_for").ok().flatten().copied();
    let asks = argv
        .iter()
        .any(|arg| arg == "--control" || arg.starts_with("--control="));
    Some(Serving {
        name: words.join(" "),
        run_for,
        asks,
    })
}

/// Whether the command is up: it takes the stop signals itself.
fn up() -> bool {
    podnet::detach::stop_armed()
}

/// Run `command` under the start guard of `serving` (no guard for None).
pub(crate) async fn guard(
    serving: Option<Serving>,
    command: impl Future<Output = Result<()>>,
) -> Result<()> {
    let Some(serving) = serving else {
        return command.await;
    };
    begin_start();
    tokio::select! {
        biased;
        out = command => out,
        end = cut(&serving) => end,
    }
}

/// Ready when the start ends before the command is up: Ok for a stop
/// signal, the timeout for the end of `--run-for`. Never ready after the
/// command is up.
async fn cut(serving: &Serving) -> Result<()> {
    let mut stop = stop_request();
    let deadline = deadline_of(serving.run_for);
    let mut beat = tokio::time::interval_at(command_start() + BEAT, BEAT);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        if up() {
            return std::future::pending().await;
        }
        tokio::select! {
            biased;
            _ = stop.wait_for(|stop| *stop) => {
                if !up() {
                    // The handler of the signal logged the line.
                    return Ok(());
                }
            }
            _ = sleep_until_opt(deadline) => {
                if !up() {
                    podnet::detach::planned_end();
                    return Err(run_for_ended(serving));
                }
            }
            _ = beat.tick() => {
                if !up() {
                    tracing::info!(kind = "start.wait", "{}", slow_line(serving));
                }
            }
        }
    }
}

/// The line of a slow start.
fn slow_line(serving: &Serving) -> String {
    if serving.asks {
        let time = command_start().elapsed().as_secs();
        return format!(
            "{}: no answer of the server after {time} s; it works on the request",
            serving.name
        );
    }
    format!(
        "{} is not up after {} s; it waits for {}",
        serving.name,
        command_start().elapsed().as_secs(),
        podnet::detach::progress::describe()
    )
}

/// [`run_for_ended`] of the command `name`, which waits for a stop from its start on.
pub(crate) fn never_up(name: &str, run_for: Option<u64>) -> anyhow::Error {
    run_for_ended(&Serving {
        name: name.to_string(),
        run_for,
        asks: false,
    })
}

/// The error of a start that `--run-for` ended: exit 124.
fn run_for_ended(serving: &Serving) -> anyhow::Error {
    podnet::exit::fault(
        podnet::exit::Fault::Timeout,
        anyhow::anyhow!(
            "--run-for {} s ended before {} was up; it waited for {}",
            serving.run_for.unwrap_or_default(),
            serving.name,
            podnet::detach::progress::describe()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(line: &str) -> Vec<String> {
        std::iter::once("podnet")
            .chain(line.split_whitespace())
            .map(String::from)
            .collect()
    }

    /// The guard takes each command whose flags hold --run-for, with its
    /// value, and no other command.
    #[test]
    fn the_guard_takes_each_command_with_run_for() {
        let want = |name: &str, run_for| {
            Some(Serving {
                name: name.to_string(),
                run_for,
                asks: false,
            })
        };
        let asks = want("route", None).map(|serving| Serving {
            asks: true,
            ..serving
        });
        let rows = [
            ("route --control unix:/run/r.ctl --reload", asks),
            ("route --config r.yml", want("route", None)),
            ("tunnel --port 8080 --run-for 5", want("tunnel", Some(5))),
            ("tunnel --port 8080", want("tunnel", None)),
            ("share --run-for=3 --file ./a.txt", want("share", Some(3))),
            (
                "connect https://x.example -L 8022 --run-for 2",
                want("connect", Some(2)),
            ),
            ("net proxy --run-for 7", want("net proxy", Some(7))),
            ("offline spool check ./spool", None),
            ("connect https://x.example --stdio", None),
            ("serve --dir . --check", None),
            ("doctor", None),
            ("tunnel --run-for not-a-number", None),
        ];
        for (line, want) in rows {
            assert_eq!(serving(&argv(line)), want, "{line}");
        }
    }
}
