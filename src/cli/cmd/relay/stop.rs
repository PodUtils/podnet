//! `podnet relay stop`: the owner takes the access to a host away.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};

use podnet::exit::{Fault, ResultExt};
use podnet::relay_reverse::{self as reverse, ways_file};

/// Stop the pair `name` of `dir`. For a pair with several ways, the nodes of this
/// host end first, so that the stop needs no relay.
pub(super) async fn stop(dir: &Path, name: &str) -> Result<()> {
    let file = reverse::file_of(dir, name)?;
    let pair = match reverse::load_to_stop(dir, name) {
        Ok(pair) => pair,
        Err(e) => {
            // A host with DERP alone: only this host knows it.
            if ways_file::alone_named(dir, name)?.is_none() {
                return Err(e);
            }
            end_here(&file, name).await?;
            reverse::remove(dir, name)?;
            println!("podnet: relay    {name} stopped");
            return Ok(());
        }
    };
    let several = ways_file::beside(&file).exists();
    let ended = match several {
        true => end_here(&file, name).await?,
        false => false,
    };
    // Check the pair before the first local stop of a pair with one way: a stop
    // that the relay cannot get must not leave a node that is stopped.
    podnet::ws_relay::Relay::single(&pair.relay, None).fault(Fault::Config)?;
    if pair.stop_token().is_empty() {
        return Err(anyhow::anyhow!("the pair {name} has no stop token")).fault(Fault::Unavailable);
    }
    if !several {
        // Issue 119: the local node of the pair stops first, so that it does not
        // connect again.
        stop_nodes(name)?;
    }
    let left = reverse::left_words(pair.left());
    let stopped = reverse::stop(&pair).await;
    match stopped {
        Ok(known) if known || several => {
            reverse::remove(dir, name)?;
            match known {
                true => println!("podnet: relay    {name} stopped"),
                false => println!(
                    "podnet: relay    {name} stopped; the relay takes no token of it, so it was over there before"
                ),
            }
            Ok(())
        }
        Ok(_) => Err(anyhow::anyhow!(
            "the relay did not stop {name}: it refuses its stop token; the pair file {} stays",
            file.display()
        ))
        .fault(Fault::Unavailable),
        Err(e) if several => {
            let here = match ended {
                true => "DERP and each node of this host have ended, and no node of this host answers its connect token",
                false => "DERP and the nodes of this host end at their mark, and one of them did not end yet",
            };
            Err(e)
                .with_context(|| {
                    format!("{here}; the relay takes the token for {left} more: run podnet relay stop {name} again")
                })
                .fault(Fault::Unavailable)
        }
        Err(e) => Err(e)
            .with_context(|| {
                format!(
                    "the relay side of {name} is live for {left} more; the pair file {} stays",
                    file.display()
                )
            })
            .fault(Fault::Unavailable),
    }
}

/// End each node of the pair file `file` on this host, on each way. Whether they
/// ended.
async fn end_here(file: &Path, name: &str) -> Result<bool> {
    let nodes = stop_nodes(name);
    // The mark ends the nodes that are no instance, and holds for a new start.
    ways_file::mark_stopped(&ways_file::beside(file))
        .with_context(|| format!("the pair {name} has no mark of its stop"))?;
    nodes?;
    Ok(reverse::nodes_ended(file).await)
}

/// Stop each local node instance of the pair `name`.
fn stop_nodes(name: &str) -> Result<()> {
    let Ok(run) = podnet::instances::run_dir() else {
        return Ok(());
    };
    let records: Vec<_> = podnet::instances::list(&run)
        .into_iter()
        .filter(|e| e.alive)
        .map(|e| e.record)
        .collect();
    for instance in reverse::instances_of_pair(&records, name) {
        podnet::detach::stop(&run, &instance, Duration::from_secs(10))?;
        println!("podnet: relay    stopped the node instance {instance}");
    }
    Ok(())
}
