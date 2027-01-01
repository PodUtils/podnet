//! The open of the socket of a UDP flow: the decision, and the check of each
//! address that the way gives.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use super::super::guard::Guard;
use super::super::icmp::{decide_flow, Refusal};
use super::super::policy::Policy;
use super::super::RouterGuest;
use crate::network::{Class, Datagrams, Failure, Stage, Target};
use crate::router::opens::flows::Mark;

/// The socket of a flow to `dst`, and the address that its datagrams go
/// to: the policy first (T-634), with the decision of the pump
/// ([`decide`]), asked again. A fake address goes out as its name
/// (T-887): the way resolves it
/// ([`crate::network::Dial::datagrams_to`]; a way that resolves on this
/// host does it under the [`Guard`] of the flow, as for TCP), the policy
/// checks each address that the way gives, and the flow takes the first
/// one. The open of an address and of a name has the same limit
/// ([`bounded`]). A refusal of a policy by the way ([`Class::Policy`]) is a
/// refusal too; each other failure is for now. The mark is of a flow that a rule
/// opened: the flow keeps it until its end.
pub(super) async fn open(
    guest: &RouterGuest,
    policy: &Arc<Policy>,
    dst: SocketAddr,
) -> Result<(Arc<dyn Datagrams>, SocketAddr, Mark), (Failure, Option<Refusal>)> {
    let (flow, target) =
        decide_flow(guest, policy, dst).map_err(|(e, refusal)| (e, Some(refusal)))?;
    let (way, mark) = (flow.way.clone(), flow.mark.clone());
    flow.begins(&target);
    let guard = Guard {
        policy: policy.clone(),
        resolve: guest.resolver(),
        flow,
    };
    let limit = guest.open_limit();
    let dial = guest.dial_of(&way, &target, true);
    let Target::Name { host, .. } = &target else {
        let work = guard.scope(dial.datagrams());
        let socket = bounded(&target, limit, work).await?;
        return Ok((socket, dst, mark));
    };
    let route = policy.absent.route(&guest.layers, &target, &way.dial);
    let work = guard.clone().scope(dial.datagrams_to(&target));
    let (socket, addrs) = bounded(&target, limit, work)
        .await
        .inspect_err(|(e, _)| policy.absent.failed(route, e))?;
    match guard.checked(host, addrs).map_err(refused)?.first() {
        Some(far) => Ok((socket, *far, mark)),
        None => {
            let text = format!("{target}: {} gave no address", way.label());
            Err((Failure::new(Stage::Dns, Class::NotFound, text), None))
        }
    }
}

/// `work` (the open of the socket of a flow to `target`) within `limit`
/// ([`RouterGuest::open_limit`]). A refusal keeps its ICMP error
/// ([`refused`]); the end of the time is a failure for now: no error, and
/// the flow keeps its place for [`FAIL_HOLD`].
async fn bounded<T>(
    target: &Target,
    limit: Duration,
    work: impl std::future::Future<Output = Result<T, Failure>>,
) -> Result<T, (Failure, Option<Refusal>)> {
    match tokio::time::timeout(limit, work).await {
        Ok(opened) => opened.map_err(refused),
        Err(_) => {
            let text = format!("{target}: the open took more than {limit:?}");
            Err((Failure::new(Stage::Connect, Class::Timeout, text), None))
        }
    }
}

/// The ICMP error of a failed open: a refusal of a policy, or a way that
/// carries no UDP; none for a failure for now.
fn refused(e: Failure) -> (Failure, Option<Refusal>) {
    let refusal = match e.class {
        Class::Policy => Some(Refusal::Policy),
        Class::Unsupported => Some(Refusal::NoUdp),
        _ => None,
    };
    (e, refusal)
}
