//! `podnet offline spool`: a directory of entries, not a database.

use std::io::{Read, Write};
use std::path::PathBuf;

use anyhow::{anyhow, Result};
use clap::{Args, Subcommand};

use podnet::exit::{self, Fault};
use podnet::offline::spool::Spool;

use super::{hex, key, next_sequence, refuse_existing_out, store_error, write_new};

#[derive(Args, Debug)]
pub(crate) struct SpoolArgs {
    #[command(subcommand)]
    pub(crate) command: SpoolCommand,
}

#[derive(Subcommand, Debug)]
pub(crate) enum SpoolCommand {
    /// Write one entry: a body, a sequence and the sender of this install.
    Add(AddArgs),
    /// List each entry that verifies, in the order of its sequence.
    List(ListArgs),
    /// Take the entry with the lowest sequence: write its body, then
    /// remove the file. A process that dies before the write keeps it.
    Take(TakeArgs),
    /// Check each file of the spool, and name each fault at its offset.
    Check(CheckArgs),
}

#[derive(Args, Debug)]
pub(crate) struct AddArgs {
    /// The directory of the spool. It is made when it does not exist.
    pub(crate) path: PathBuf,
    /// The key of the sender. Default: the state directory of podnet.
    #[arg(long, value_name = "DIR")]
    pub(crate) key: Option<PathBuf>,
    /// The sequence of the entry. Default: one above the highest entry.
    #[arg(long, value_name = "N")]
    pub(crate) sequence: Option<u64>,
    /// The body from this file. Default: stdin.
    #[arg(long, value_name = "FILE")]
    pub(crate) file: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub(crate) struct ListArgs {
    /// The directory of the spool. It must exist (else exit 66).
    pub(crate) path: PathBuf,
    /// One JSON document: {"entries": [...]}.
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Args, Debug)]
pub(crate) struct TakeArgs {
    /// The directory of the spool. It must exist (else exit 66).
    pub(crate) path: PathBuf,
    /// Write the body to this new file (a file that exists exits 64, and the
    /// entry stays). Default: stdout.
    #[arg(long, value_name = "FILE")]
    pub(crate) out: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub(crate) struct CheckArgs {
    /// The directory of the spool. It must exist (else exit 66).
    pub(crate) path: PathBuf,
}

pub(crate) fn spool(args: SpoolArgs) -> Result<()> {
    match args.command {
        SpoolCommand::Add(args) => add(args),
        SpoolCommand::List(args) => list(args),
        SpoolCommand::Take(args) => take(args),
        SpoolCommand::Check(args) => check(args),
    }
}

fn add(args: AddArgs) -> Result<()> {
    let spool = Spool::open(&args.path).map_err(store_error)?;
    let sequence = match args.sequence {
        Some(sequence) => sequence,
        None => next_sequence(&spool)?,
    };
    let body = match &args.file {
        Some(path) => std::fs::read(path)
            .map_err(|e| exit::fault(Fault::NoInput, anyhow!("{}: {e}", path.display())))?,
        None => {
            let mut body = Vec::new();
            std::io::stdin()
                .read_to_end(&mut body)
                .map_err(|e| anyhow!("stdin: {e}"))?;
            body
        }
    };
    let me = key(&args.key, true)?;
    let entry = spool.put(me.key(), sequence, &body).map_err(store_error)?;
    println!(
        "{} {} {} {}",
        entry.sequence,
        hex(&entry.digest),
        entry.body.len(),
        entry.path().display()
    );
    Ok(())
}

fn list(args: ListArgs) -> Result<()> {
    let spool = pod_offline::spool::Spool::existing(&args.path).map_err(store_error)?;
    let entries = spool.entries().map_err(store_error)?;
    if args.json {
        let rows: Vec<serde_json::Value> = entries
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "sequence": entry.sequence,
                    "sender": entry.sender.hex(),
                    "length": entry.body.len(),
                    "checksum": hex(&entry.digest),
                    "file": entry.path().display().to_string(),
                })
            })
            .collect();
        println!(
            "{}",
            podnet::status::stamped(serde_json::json!({ "entries": rows }))
        );
    } else {
        for entry in &entries {
            println!(
                "{} {} {} {} {}",
                entry.sequence,
                entry.sender.hex(),
                entry.body.len(),
                hex(&entry.digest),
                entry.path().display()
            );
        }
    }
    Ok(())
}

fn take(args: TakeArgs) -> Result<()> {
    if let Some(path) = &args.out {
        refuse_existing_out(path, "take")?;
    }
    let spool = pod_offline::spool::Spool::existing(&args.path).map_err(store_error)?;
    // One read of the spool gives the entry and the count of the faults
    // (`Spool::receive_counted`, podcrates v0.91.0, T-3060).
    let (entry, faults) = spool.receive_counted().map_err(store_error)?;
    let entry = match entry {
        Some(entry) => entry,
        None => return Err(no_entry(faults, &args.path)),
    };
    match &args.out {
        // T-613: take writes a new file; the entry stays in the spool, and
        // nothing is done.
        Some(path) => write_new(path, &entry.body, "take")?,
        None => {
            let mut out = std::io::stdout();
            out.write_all(&entry.body)
                .and_then(|()| out.flush())
                .map_err(|e| anyhow!("stdout: {e}"))?;
        }
    }
    // The entry leaves the spool only after its body is on its way.
    spool.consume(&entry).map_err(store_error)?;
    eprintln!(
        "took sequence {} of {} ({} bytes)",
        entry.sequence,
        entry.sender.hex(),
        entry.body.len()
    );
    Ok(())
}

/// The failure of a take that finds no entry that verifies (T-782, GitHub
/// #937): exit 65 when the spool holds `faults` entries that do not
/// verify, else exit 66 for an empty spool.
fn no_entry(faults: usize, dir: &std::path::Path) -> anyhow::Error {
    if faults == 0 {
        return exit::fault(Fault::NoInput, anyhow!("the spool is empty"));
    }
    let what = if faults == 1 {
        "1 entry does not verify".to_string()
    } else {
        format!("{faults} entries do not verify")
    };
    exit::fault(
        Fault::DataError,
        anyhow!(
            "the spool has no entry to take: {what}; podnet offline spool check {} names each fault",
            dir.display()
        ),
    )
}

fn check(args: CheckArgs) -> Result<()> {
    let spool = pod_offline::spool::Spool::existing(&args.path).map_err(store_error)?;
    let faults = spool.check().map_err(store_error)?;
    for fault in &faults {
        println!("{} {} {}", fault.file.display(), fault.offset, fault.why);
    }
    if faults.is_empty() {
        println!("ok: no fault");
        return Ok(());
    }
    let verb = if faults.len() == 1 {
        "entry does"
    } else {
        "entries do"
    };
    Err(exit::fault(
        Fault::DataError,
        anyhow!("{} {} not verify", faults.len(), verb),
    ))
}
