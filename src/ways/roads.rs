//! The four types of `pod-ways` for the relay and for DERP: a road of an
//! operator and a door of a node for each. No other file of podnet names them.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_derp::far::{Node, Roam};
use pod_derp::{Dialer, Secret};
use pod_identity::Identity;
use pod_relay::pair::given::UNKNOWN_EXPIRY;
use pod_relay::pair::OperatorPart;
use pod_relay::reverse::several::leg::With;
use pod_relay::reverse::OperatorLimits;
use pod_ways::derp::{DerpDoor, DerpRoad};
use pod_ways::relay::{NodeWith, RelayDoor, RelayRoad};
use pod_ways::Door;
use tokio::time::{timeout_at, Instant};

use crate::derp::{self, Road, Server, Ticket};
use crate::exit::{fault, Fault};
use crate::relay_reverse::reason::Reason;
use crate::relay_reverse::{PairDoor, Reach, TIMEOUT};
use crate::ws_relay::Relay;

/// The way of an operator over `relay` to the node `name`.
pub(super) fn relay_road(
    relay: &Relay,
    name: &str,
    token: &str,
    reach: Reach,
) -> Result<Arc<dyn pod_ways::Road>> {
    let config = |why: String| fault(Fault::Config, anyhow!(why));
    // The operator file has no end of the pair: the relay says it.
    let part = OperatorPart::checked(
        &relay.primary().name(),
        name.to_string(),
        token.to_string().into(),
        UNKNOWN_EXPIRY,
        0,
    )
    .map_err(|e| config(e.to_string()))?;
    let with = With {
        trust: crate::trust::ws_trust(),
        ctx: relay.ctx().clone(),
        timeout: TIMEOUT,
        limits: OperatorLimits {
            ready_limit: reach.answers(),
            ..OperatorLimits::default()
        },
        wire: relay.wire(),
    };
    let facts = pod_ways::relay::facts(relay.primary());
    let road = RelayRoad::new(facts, part, with).map_err(config)?;
    Ok(Arc::new(road))
}

/// The way of an operator over DERP to the node of `ticket`.
pub(super) fn derp_road(ticket: &Ticket, road: &Road) -> Result<Arc<dyn pod_ways::Road>> {
    let mut facts = pod_ways::derp::facts(&ticket.server);
    // A host can have more than one way over DERP.
    facts.id = format!("derp:{}", ticket.server);
    let (dial, events) = (road.dial.clone(), road.events.clone());
    let dialer = Dialer::new(ticket, &road.servers, dial, events, derp::names())
        .map_err(|e| fault(Fault::OsError, anyhow!("{e}")))?;
    Ok(Arc::new(DerpRoad::new(facts, dialer)))
}

/// Whether the node of `ticket` greets on a new link within `limit`. It opens no
/// session. The error says why there is no greeting.
pub(super) async fn derp_greets(
    ticket: &Ticket,
    road: &Road,
    limit: Duration,
) -> Result<(), (Reason, String)> {
    let end = Instant::now() + limit;
    let (dial, events) = (road.dial.clone(), road.events.clone());
    let dialer = Dialer::new(ticket, &road.servers, dial, events, derp::names())
        .map_err(|e| (Reason::OsError, e.to_string()))?;
    let greeted = async {
        let link = dialer.link_within(limit).await.map_err(|why| {
            // A server that took this client says that the node is missing.
            let reason = if dialer.node_missing() {
                Reason::NodeAbsent
            } else if pod_derp::servers::at_proxy(&why) {
                Reason::ProxyRefused
            } else {
                Reason::RelayUnreachable
            };
            (reason, pod_core::text::one_line(&why.chain()))
        })?;
        let silent = |why: String| (Reason::NodeAbsent, why);
        match timeout_at(end, pod_session::client::greeted(link)).await {
            Ok(Ok(greeting)) if greeting.layer() => Ok(()),
            Ok(Ok(_)) => Err(silent("the node gave no greeting of a session".into())),
            Ok(Err(e)) => Err(silent(e.to_string())),
            Err(_) => Err(silent("the node did not answer in time".into())),
        }
    };
    let greeted = greeted.await;
    dialer.close().await;
    greeted
}

/// The door of a node at the relay of its pair.
pub(super) fn relay_door(pair: &PairDoor) -> Arc<dyn Door> {
    let relay = pair.relay();
    let with = NodeWith {
        trust: crate::trust::ws_trust(),
        ctx: relay.ctx().clone(),
        timeout: TIMEOUT,
        settings: pair.settings(),
        label: None,
        wire: relay.wire(),
    };
    let facts = pod_ways::relay::facts(relay.primary());
    Arc::new(RelayDoor::new(facts, pair.pair(), with))
}

/// The door of the node `me` at the home of `ticket`, and at the other servers of
/// `road` while the home is away.
pub(super) fn derp_door(me: &Identity, ticket: &Ticket, road: &Road) -> Arc<dyn Door> {
    let node = Node {
        secret: Arc::new(Secret::of_node(me)),
        server: ticket.server.clone(),
        dial: road.dial.clone(),
        events: road.events.clone(),
        names: derp::names(),
    };
    // An operator looks for the node in the rest of the list only when the home
    // is of the list (`pod_derp::servers::for_client_in`).
    let servers = match road.servers.contains(&ticket.server) {
        true => road.servers.clone(),
        false => Vec::new(),
    };
    let moved = Arc::new(|server: &Server| {
        tracing::info!("the node is at the DERP server {server} now");
    });
    let facts = pod_ways::derp::facts(&ticket.server);
    Arc::new(DerpDoor::new(facts, node, Roam { servers, moved }))
}
