//! The service `jobs` of a stream of a link (T-688, GitHub #498 rule
//! SHELL-1).
//!
//! A sender puts a job into a queue directory while no peer is there
//! (`podnet offline job submit`). The queue is the job queue of
//! `pod-offline` (`pod_offline::jobs`). When a peer opens a stream to the
//! service, the listener runs each job of the queue one time, sends one
//! line for each job that ran, and ends the stream. The sender then
//! collects the result by its id (`podnet offline job collect`).
//!
//! Rules (the rules of the service `exec`, [`crate::link_exec`]):
//!
//! * The program of a job is an absolute path. There is no shell.
//! * The environment of a job is empty except the names of the allow list
//!   of the listener (`--exec-env NAME=VAR`). A job that names a variable
//!   out of the list is refused, and its result says so.
//! * Each of stdout and stderr keeps [`OUTPUT_LIMIT`] bytes at most. The
//!   runner reads and counts the rest (SHELL-2): the result keeps the count.
//! * A job runs [`TIME_LIMIT`] at most.
//! * One runner holds the queue at one time. A second stream while the
//!   queue runs gets the answer 4 (resource limit).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_offline::jobs::{JobId, Limits, Queue, Report, Runner};

use crate::exit::{self, Fault};
use crate::link_service as service;

/// The prefix of the target in `--service NAME=jobs:/ABS/DIR`.
pub const PREFIX: &str = "jobs:";

/// The most bytes of stdout, and of stderr, that a job keeps: 1 MiB.
pub const OUTPUT_LIMIT: u64 = 1 << 20;

/// The time limit of one job: 10 minutes.
pub const TIME_LIMIT: Duration = Duration::from_secs(600);

/// The queue of a service, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    dir: PathBuf,
    env: Vec<String>,
    limits: Limits,
}

fn usage(text: String) -> anyhow::Error {
    exit::fault(Fault::Usage, anyhow!(text))
}

impl Spec {
    /// Check the queue directory and the environment allow list. The
    /// directory is an absolute path; a fault exits 64. The directory is
    /// read at each stream, not here.
    pub fn new(dir: &str, env: Vec<String>) -> Result<Spec> {
        let path = Path::new(dir);
        if !path.is_absolute() {
            return Err(usage(format!(
                "{PREFIX}{dir}: the queue directory is not an absolute path"
            )));
        }
        if env.len() > crate::link_exec::MAX_ENV {
            return Err(usage(format!(
                "--exec-env: {} names at most",
                crate::link_exec::MAX_ENV
            )));
        }
        if let Some(bad) = env.iter().find(|name| !variable_name(name)) {
            return Err(usage(format!("--exec-env: {bad:?} is not a variable name")));
        }
        Ok(Spec {
            dir: path.to_path_buf(),
            env,
            limits: Limits {
                output: OUTPUT_LIMIT,
                time: TIME_LIMIT,
            },
        })
    }

    /// The same queue with other limits (a test).
    pub fn with_limits(self, limits: Limits) -> Spec {
        Spec { limits, ..self }
    }

    /// The queue directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The variables of the allow list with their values in this process.
    /// A name with no value is left out.
    fn allow(&self) -> Vec<(String, OsString)> {
        self.env
            .iter()
            .filter_map(|name| std::env::var_os(name).map(|value| (name.clone(), value)))
            .collect()
    }

    /// Take the queue as its one runner. The error carries the answer for
    /// the opener: [`service::RESOURCE_LIMIT`] when another runner holds
    /// the queue, else [`service::NO_ORIGIN`].
    pub fn runner(&self) -> Result<Runner, (u8, anyhow::Error)> {
        let opened = Queue::existing(&self.dir)
            .and_then(|queue| Runner::open(queue, self.allow(), self.limits));
        opened.map_err(|e| {
            let answer = match e {
                pod_offline::Error::RunnerBusy { .. } => service::RESOURCE_LIMIT,
                _ => service::NO_ORIGIN,
            };
            (answer, anyhow::Error::new(e))
        })
    }
}

impl std::fmt::Display for Spec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{PREFIX}{}", self.dir.display())
    }
}

/// The line of one job that ran: the id, the bytes kept and cut of stdout
/// and of stderr, and the outcome (last, as it can hold spaces).
pub fn line(id: &JobId, report: &Report) -> String {
    format!(
        "{id} stdout {} {} stderr {} {} {}",
        report.stdout.kept,
        report.stdout.cut,
        report.stderr.kept,
        report.stderr.cut,
        report.outcome
    )
}

/// Run each job of the queue of `runner`, and give the line of each job
/// that ran. It blocks: call it off the async threads.
pub fn run(runner: &Runner) -> Result<Vec<String>> {
    let ran = runner.run_pending().map_err(anyhow::Error::new)?;
    Ok(ran.iter().map(|(id, report)| line(id, report)).collect())
}

/// A name of the environment: a letter or `_`, then letters, digits and
/// `_`.
fn variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_needs_an_absolute_path_and_good_names() {
        let cases: [(&str, &[&str], Option<&str>); 4] = [
            ("/var/q", &["LANG"], None),
            ("q", &[], Some("not an absolute path")),
            ("/var/q", &["1X"], Some("not a variable name")),
            ("/var/q", &["A=B"], Some("not a variable name")),
        ];
        for (dir, env, want) in cases {
            let env = env.iter().map(|s| s.to_string()).collect();
            match (Spec::new(dir, env), want) {
                (Ok(spec), None) => assert_eq!(spec.to_string(), format!("jobs:{dir}")),
                (Err(e), Some(want)) => {
                    assert!(e.to_string().contains(want), "{dir}: {e}");
                    assert_eq!(exit::code_of(&e), 64, "{dir}");
                }
                (got, want) => panic!("{dir}: {got:?}, not {want:?}"),
            }
        }
    }
}
