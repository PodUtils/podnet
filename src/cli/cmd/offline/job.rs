//! `podnet offline job`: a queue of jobs that a peer runs at the next
//! connection, and a collect of each result by its id (T-688). The queue is
//! `pod_offline::jobs`; the runner is the link service `jobs`
//! (`--service NAME=jobs:/DIR`, `podnet::link_jobs`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use clap::{Args, Subcommand};

use podnet::exit::{self, Fault};
use podnet::offline::jobs::{Collected, Job, JobId, Queue};

use super::{key, store_error};

#[derive(Args, Debug)]
pub(crate) struct JobArgs {
    #[command(subcommand)]
    pub(crate) command: JobCommand,
}

#[derive(Subcommand, Debug)]
pub(crate) enum JobCommand {
    /// Put a job into a queue: a program with an absolute path, its
    /// arguments, the names of its variables and its stdin. Print the id of
    /// the job. The link service `jobs` runs it one time, with no shell.
    Submit(SubmitArgs),
    /// Give the result of a job by its id: its stdout to stdout, its stderr
    /// to stderr, and one line on stderr with the outcome and the bytes
    /// that the runner kept and cut. Then remove the job: a second collect
    /// of the id exits 66.
    Collect(CollectArgs),
}

#[derive(Args, Debug)]
pub(crate) struct SubmitArgs {
    /// The directory of the queue. It is made when it does not exist.
    pub(crate) dir: PathBuf,
    /// The key of the sender. Default: the state directory of podnet.
    #[arg(long, value_name = "DIR")]
    pub(crate) key: Option<PathBuf>,
    /// The number of the job for this sender. Default: one above the
    /// highest number of this sender in the queue. A number in the queue
    /// exits 65.
    #[arg(long, value_name = "N")]
    pub(crate) number: Option<u64>,
    /// A variable that the job takes from the allow list of the runner
    /// (the exec-env list of the service). Repeat it. A name out of the list
    /// refuses the job at the runner.
    #[arg(long, value_name = "NAME")]
    pub(crate) env: Vec<String>,
    /// The stdin of the job from this file (`-`: the stdin of podnet).
    /// Default: no stdin.
    #[arg(long, value_name = "FILE")]
    pub(crate) stdin: Option<PathBuf>,
    /// The program (an absolute path) and its arguments, after `--`.
    #[arg(required = true, num_args = 1.., last = true, value_name = "PROGRAM")]
    pub(crate) argv: Vec<String>,
}

#[derive(Args, Debug)]
pub(crate) struct CollectArgs {
    /// The directory of the queue. It must exist (else exit 66).
    pub(crate) dir: PathBuf,
    /// The id that `job submit` printed: NUMBER-SENDER.
    pub(crate) id: String,
}

pub(crate) fn job(args: JobArgs) -> Result<()> {
    match args.command {
        JobCommand::Submit(args) => submit(args),
        JobCommand::Collect(args) => collect(args),
    }
}

fn submit(args: SubmitArgs) -> Result<()> {
    let stdin = match &args.stdin {
        None => Vec::new(),
        Some(path) if path.as_os_str() == "-" => {
            let mut body = Vec::new();
            std::io::stdin()
                .read_to_end(&mut body)
                .map_err(|e| exit::fault(Fault::OsError, anyhow!("stdin: {e}")))?;
            body
        }
        Some(path) => std::fs::read(path)
            .map_err(|e| exit::fault(Fault::NoInput, anyhow!("{}: {e}", path.display())))?,
    };
    let me = key(&args.key, true)?;
    let queue = Queue::open(&args.dir).map_err(store_error)?;
    let number = match args.number {
        Some(number) => number,
        None => next_number(&args.dir, &me.key().public().hex())?,
    };
    let job = Job {
        id: number,
        argv: args.argv,
        env_names: args.env,
        stdin,
    };
    let id = queue.submit(me.key(), &job).map_err(store_error)?;
    println!("{id}");
    Ok(())
}

/// One above the highest number of `sender` in the queue `dir`: in its
/// spool, or in its jobs that ran. 0 for a sender with no job.
fn next_number(dir: &Path, sender: &str) -> Result<u64> {
    let spool = pod_offline::spool::Spool::existing(dir.join("spool")).map_err(store_error)?;
    let mut highest: Option<u64> = None;
    for entry in spool.entries().map_err(store_error)? {
        if entry.sender.hex() == sender {
            highest = highest.max(Some(entry.sequence));
        }
    }
    let jobs = dir.join("jobs");
    let names = std::fs::read_dir(&jobs)
        .map_err(|e| exit::fault(Fault::NoInput, anyhow!("{}: {e}", jobs.display())))?;
    for name in names.flatten() {
        let name = name.file_name();
        let Some((number, owner)) = name.to_str().and_then(|n| n.split_once('-')) else {
            continue;
        };
        if owner == sender {
            highest = highest.max(number.parse().ok());
        }
    }
    Ok(highest.map_or(0, |n| n + 1))
}

fn collect(args: CollectArgs) -> Result<()> {
    let id = JobId::parse(&args.id).ok_or_else(|| {
        exit::fault(
            Fault::Usage,
            anyhow!(
                "{:?} is not a job id: give NUMBER-SENDER as job submit printed it",
                args.id
            ),
        )
    })?;
    let queue = Queue::existing(&args.dir).map_err(store_error)?;
    let collected = queue.collect(&id).map_err(store_error)?;
    give(&collected)?;
    // The job leaves the queue only after its output is on its way.
    queue.forget(&collected).map_err(store_error)?;
    eprintln!("{}", summary(&collected));
    Ok(())
}

/// Write the stdout and the stderr of a job. A failed write exits 71, and
/// the job stays in the queue.
fn give(collected: &Collected) -> Result<()> {
    let mut out = std::io::stdout();
    out.write_all(&collected.stdout)
        .and_then(|()| out.flush())
        .map_err(|e| exit::fault(Fault::OsError, anyhow!("stdout: {e}")))?;
    let mut err = std::io::stderr();
    err.write_all(&collected.stderr)
        .and_then(|()| err.flush())
        .map_err(|e| exit::fault(Fault::OsError, anyhow!("stderr: {e}")))
}

/// The line of a collected job: its id, its outcome, and the bytes that
/// the runner kept and cut of each stream.
fn summary(collected: &Collected) -> String {
    let report = &collected.report;
    format!(
        "job {}: {}; stdout {} bytes, {} cut; stderr {} bytes, {} cut",
        collected.id,
        report.outcome,
        report.stdout.kept,
        report.stdout.cut,
        report.stderr.kept,
        report.stderr.cut
    )
}
