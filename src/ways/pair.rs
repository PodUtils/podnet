//! The parts of a new host with several ways.

use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_identity::Identity;

use crate::derp::{self, Road, Ticket};
use crate::exit::{fault, Fault};
use crate::relay_reverse::ways_file::{self, HostWays, NodeWays};
use crate::relay_reverse::Pair;

/// The time to find a home on DERP for a new pair.
pub const HOME_WITHIN: Duration = Duration::from_secs(10);

/// The ticket of the key `me` at the nearest server of `road`, or at the first one
/// that answers when the user `named` them. The error says why there is none within
/// [`HOME_WITHIN`].
pub async fn home(me: &Identity, road: &Road, named: bool) -> Result<Ticket> {
    let online = async {
        match named {
            true => derp::online(me, road).await,
            false => derp::online_near(me, road).await,
        }
    };
    match tokio::time::timeout(HOME_WITHIN, online).await {
        Ok(online) => online.map(|online| online.ticket),
        Err(_) => Err(fault(
            Fault::Unavailable,
            anyhow!("no DERP server answered in {} s", HOME_WITHIN.as_secs()),
        )),
    }
}

/// The parts of the host `name`: over the relay of `pair`, then over DERP with
/// `ticket`.
pub fn make(
    name: &str,
    pair: Option<&Pair>,
    ticket: Option<&Ticket>,
    me: &Identity,
) -> Result<(HostWays, NodeWays)> {
    ways_file::make_for(name, pair, ticket, me)
}

/// A name for a host with no pair at a relay.
pub fn new_name() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|e| fault(Fault::OsError, anyhow!("no random name: {e}")))?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("d-{hex}"))
}
