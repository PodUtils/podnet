//! The WebSocket relay of podnet as the relay leg of a WARP session (issue
//! 76).
//!
//! pod-warp names the door and the way in its own words ("TCP to the MASQUE
//! front door ADDR through the relay URL"), so the failure of this dial
//! gives the cause alone (GitHub #738): no address and no relay again. Its
//! stage is the relay: the step of a failed connect hop (check the host,
//! the port, --proxy) is not true for it.

use std::sync::Arc;

use pod_core::{BoxFuture, Class, Connected, Dial, Failure, Stage, Target};

use super::live;
use crate::ws_relay::observe;

const UNREACHABLE: &str = "could not reach the proxy";

pub(super) fn proxy_retry(event: &pod_core::Event) -> bool {
    matches!(event.kind, "warp.door" | "warp.leg") && event.text.contains(UNREACHABLE)
}

/// pod-warp joins the attempts and keeps only the last typed cause.
/// Report the common proxy fault only when every usable path has it.
pub(super) fn proxy_error(failure: &Failure) -> Option<anyhow::Error> {
    if failure.stage != Stage::Proxy || !failure.text().contains("MASQUE front door") {
        return None;
    }
    let chain = failure.chain();
    let mut common = None;
    for leg in chain.split("; and through the relay ") {
        for attempt in leg.split("; the other address of the front door failed too: ") {
            if attempt.ends_with("the relay has no IPv6 egress") {
                continue;
            }
            let (_, cause) = attempt.split_once(UNREACHABLE)?;
            if common.replace(cause).is_some_and(|old| old != cause) {
                return None;
            }
        }
    }
    let cause = common?;
    let why = match cause.split_once(": the proxy host ") {
        Some((_, detail)) => format!("the proxy host {detail}"),
        None => format!("{UNREACHABLE}{cause}"),
    };
    Some(crate::exit::fault_whole(
        crate::exit::Fault::Unavailable,
        anyhow::anyhow!("{why}. Check the proxy address and port or use --no-proxy."),
    ))
}

/// The relay leg: TCP to an IPv4 address through the WebSocket relay.
pub(super) struct RelayDial(pub(super) Arc<crate::ws_relay::Relay>);

impl Dial for RelayDial {
    fn label(&self) -> String {
        format!("the relay {}", self.0.url())
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let Target::Addr(addr) = target else {
                let text = format!("the relay takes an address, not {target}");
                return Err(Failure::new(Stage::Connect, Class::Usage, text));
            };
            if addr.is_ipv6() {
                let text = "the relay has no IPv6 egress";
                return Err(Failure::new(Stage::Relay, Class::Unavailable, text));
            }
            let limit = deadline.saturating_duration_since(tokio::time::Instant::now());
            let (io, note) =
                self.0.connect_noted(*addr, limit).await.map_err(|e| {
                    Failure::new(Stage::Relay, Class::Unavailable, cause(&self.0, &e))
                })?;
            let io = pod_tls::fragment::wrap(Box::new(io), live::split());
            // The outer stream: pod-warp reads its note ([`relay_leg`]).
            Ok(Connected::new(observe::hold(io, note)))
        })
    }
}

/// The relay leg of `pod-warp` over `relay`, with the budget of a relay
/// session (the owner ruling of 2026-11-04) and the note of each relay
/// stream for the order of the relay hosts (T-869).
pub(super) fn relay_leg(relay: &Arc<crate::ws_relay::Relay>) -> pod_warp::Relay {
    let mut leg = pod_warp::Relay::new(Arc::new(RelayDial(relay.clone())), relay.url());
    leg.meter = Some(Arc::new(|io| {
        let (io, budget) = crate::ws_relay::meter(Box::new(io));
        let renew: pod_warp::net::Renew = Arc::new(move || budget.spent());
        (Box::new(io) as pod_core::BoxedIo, renew)
    }));
    leg.note = Some(Arc::new(observe::note_of));
    leg
}

/// Open a session of `warp`, and keep in the note of its own relay stream
/// (`WarpNet::note`) the time of the first answer of its check
/// (`WarpNet::first_answer`) with when it came (T-869). No file work: the
/// sample goes to the file only when a pool admits the session as a lane
/// ([`credit`]). A direct session, or a check that is off or unclear,
/// gives nothing.
pub(super) async fn connect(warp: &pod_warp::Warp) -> Result<super::WarpStack, Failure> {
    let net = warp.connect().await?;
    if let (Some(cell), Some(took)) = (observe::cell_of(net.note()), net.first_answer()) {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        cell.observe(took, at);
    }
    Ok(net)
}

/// The pool admitted the session `net` as a lane (its exit check passed):
/// its sample goes to the file, held (`ws_relay::sample`). Each hook here
/// updates the session at once and sends the file work to the writer of
/// the process (`ws_relay::writer`), in the order of the events: it never
/// waits.
pub(super) fn credit(net: &super::WarpStack) {
    if let Some(cell) = observe::cell_of(net.note()) {
        cell.admitted();
    }
}

/// A check of the data path of the session `net` passed: it is healthy,
/// and from `sample::PROVEN` after its first answer its sample counts.
pub(super) fn check_passed(net: &super::WarpStack) {
    if let Some(cell) = observe::cell_of(net.note()) {
        cell.passed();
    }
}

/// A check of the data path of the session `net` failed, and the pool
/// counts it: not healthy until a check passes.
pub(super) fn check_missed(net: &super::WarpStack) {
    if let Some(cell) = observe::cell_of(net.note()) {
        cell.missed();
    }
}

/// A confirmed failure of the session `net` (its checks condemned it, or the
/// TCP probe found its path dead): it is never confirmed from now on, and
/// its sample is taken back, held or confirmed.
pub(super) fn withdraw(net: &super::WarpStack) {
    if let Some(cell) = observe::cell_of(net.note()) {
        cell.condemn();
    }
}

/// A session of WARP as a lane of a pool (`pool::LaneStack`): its check,
/// and the steps of the sample of its data path (T-869).
impl super::pool::LaneStack for super::WarpStack {
    fn check(&self) -> BoxFuture<'_, Result<Option<std::time::Duration>, Failure>> {
        Box::pin(async move {
            match super::ip::data_path_check() {
                None => Ok(None),
                Some(check) => self.check_data_path(&check).await.map(Some),
            }
        })
    }

    fn can_check(&self) -> bool {
        super::ip::data_path_check().is_some()
    }

    fn admitted(&self) {
        credit(self);
    }

    fn check_passed(&self) {
        check_passed(self);
    }

    fn check_missed(&self) {
        check_missed(self);
    }

    fn data_path_failed(&self) {
        withdraw(self);
    }
}

/// The text of a failed connect through `relay`, with no lead
/// "the relay URL: ": the label of the dial names the relay.
fn cause(relay: &crate::ws_relay::Relay, err: &anyhow::Error) -> String {
    let text = crate::exit::text(err);
    let lead = format!("the relay {}", relay.url());
    pod_core::failure::strip_lead(&text, &lead).to_string()
}

#[cfg(test)]
#[path = "relay_dial_tests.rs"]
mod tests;
