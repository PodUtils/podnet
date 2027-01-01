//! The operator of a host with several ways: the race of the ways, and one
//! session that goes to another way when its own is away.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_core::Event;
use pod_relay::cache::Cache;
use pod_session::client::{self, Client};
use pod_session::resume::Note;
use pod_session::{OsEntropy, Settings};
use pod_ways::{Cause, Farewell, Miss, Ways};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;

use super::away::Away;
use super::node::public_road;
use super::{no_way, roads, Off};
use crate::derp::{self, Road};
use crate::exit::{self, fault, Fault};
use crate::relay_reverse::reason::Reason;
use crate::relay_reverse::ways_file::{HostWays, Way};
use crate::relay_reverse::{self as reverse, events, limits, CarryError, FlushEach, Hangup, Reach};
use crate::told::{Told, WayTold};
use crate::ws_relay::Relay;

/// The time in which each way of a race has to give the greeting of the node
/// (`pod_ways`): a race of this length was cut, and says nothing of the node.
const CUT: Duration = Duration::from_secs(6);
/// How long each way must be over before a running session ends. A relay that starts
/// can refuse a good pair for a moment.
const OVER: Duration = Duration::from_secs(10);
/// The pause before the next race.
const PAUSE: Duration = Duration::from_millis(500);
/// The time of the last words of an operator that a signal ends, on ways of
/// their own: with [`reverse::LEAVES_AFTER`] before them, less than the 5 s of
/// [`Hangup`].
const LAST_WORDS: Duration = Duration::from_millis(4200);

/// Carry `input` and `output` to `host` over its ways, with the public servers
/// of DERP, until the session ends or `hangup` stops the operator.
pub async fn connect<R, W>(
    host: &HostWays,
    off: Off,
    io: (R, W),
    reach: Reach,
    hangup: &Hangup,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let cache = crate::ws_relay::context().cache.clone();
    connect_noting(host, off, (&public_road(), cache), io, reach, hangup).await
}

/// Refuse switches that leave no way to `host`, before a command says that it is
/// ready.
pub fn check(host: &HostWays, off: Off) -> Result<()> {
    Roads::new(host, off, &public_road(), Reach::default()).map(drop)
}

/// [`connect`] with `road` as the way to DERP, and no note of the ways that did
/// not answer.
pub async fn connect_over<R, W>(
    host: &HostWays,
    off: Off,
    road: &Road,
    io: (R, W),
    reach: Reach,
    hangup: &Hangup,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    connect_noting(host, off, (road, Cache::none()), io, reach, hangup).await
}

/// [`connect_over`] with the note of the ways that did not answer in `cache`.
pub async fn connect_noting<R, W>(
    host: &HostWays,
    off: Off,
    (road, cache): (&Road, Cache),
    (input, output): (R, W),
    reach: Reach,
    hangup: &Hangup,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let roads = Roads::new(host, off, road, reach)?;
    let ways = &roads.ways;
    let away = Away::of(cache, host.name());
    away.known().iter().for_each(|id| ways.doubt(id));
    let begun = host
        .seal()
        .begin()
        .map_err(|e| reverse::failed(host.name(), e))?;
    // The session starts before the first byte of the input is read.
    let client = roads.start(host.name(), reach, begun.first()).await?;
    if let Some(won) = ways.current() {
        let order: Vec<String> = roads.names.iter().map(|(id, _)| id.clone()).collect();
        away.learn(&order, &won.id);
    }
    let farewell = Farewell::of(&client);
    let kept = Settings {
        client_deadline: reach.resume,
        ..Settings::default()
    };
    let steps = events::Steps::of(host.name(), client.established(), &kept, roads.at());
    let note = |note: Note| {
        steps.step(&note, || roads.at());
        reverse::say(note);
    };
    let unsure = AtomicBool::new(false);
    // Each frame of the node reaches the reader at once (T-315).
    let app = tokio::io::join(input, FlushEach::new(output));
    let session = reverse::seal_above(app, begun, &unsure, |app| async {
        let app = reverse::Watched {
            app,
            unsure: &unsure,
        };
        reverse::carried(ways.carry(client, app, note, &mut OsEntropy).await)
    });
    let late = async {
        hangup.stopped().await;
        tokio::time::sleep(reverse::LEAVES_AFTER).await;
        match &farewell {
            Some(farewell) => farewell,
            None => std::future::pending().await,
        }
    };
    let result = tokio::select! {
        result = session => result,
        // As a session of a pair with one way, which ends at the first refusal.
        () = steps.watch(|| roads.told()) => unreachable!("the watch does not end"),
        () = roads.stay_over() => Err(CarryError::Ended("no way to the node is left".into())),
        farewell = late => {
            hangup.left();
            let said = ways.leave(farewell, LAST_WORDS).await;
            tracing::debug!(said, "the operator stopped and left its session");
            return Ok(());
        }
    };
    if let Some(farewell) = farewell.filter(|_| unsure.load(Ordering::SeqCst)) {
        ways.leave(&farewell, reverse::LEAVES_WITHIN).await;
    }
    match result {
        Ok(()) => Ok(()),
        // The layer ended well, and the channel had no end: the node left its target.
        Err(CarryError::Channel(pod_e2e::Error::Cut)) => Err(Reason::NodeEnded.fault(
            Fault::Unavailable,
            anyhow!("the node ended the session to {}: the node or its pair was stopped, the pair is over, or the target failed; the last bytes can be missing", host.name()),
        )),
        // The target had ended its output before the pair ended.
        Err(CarryError::Refused(why)) if why.contains(reverse::PAIR_ENDED) => Err(fault(
            Fault::Unavailable,
            anyhow!("the node ended the session to {}: the node or its pair was stopped, or the pair is over; the last bytes to the target can be missing", host.name()),
        )),
        // No way came back in the time that the node keeps the session.
        Err(CarryError::Ended(why)) => {
            // With each way over, a new pair is necessary, as at the start.
            let (reason, class) = match roads.is_over() {
                true => (Reason::PairOver, Fault::Config),
                false => (Reason::Cut, Fault::Unavailable),
            };
            let error = anyhow!(
                "the session to {} ended: {why}; {}",
                host.name(),
                roads.causes()
            );
            let told = Told {
                ways: roads.told(),
                ..reason.told_started()
            };
            Err(exit::tell(fault(class, error), told))
        }
        Err(e) => Err(reverse::failed(host.name(), e)),
    }
}

/// The ways of one session, with their names for the user.
struct Roads {
    ways: Ways,
    /// The id of each road and its name.
    names: Vec<(String, String)>,
    /// The relays, whose limits can be unknown.
    relays: Vec<Relay>,
}

impl Roads {
    /// The ways of `host` that are on, in their order.
    fn new(host: &HostWays, off: Off, road: &Road, reach: Reach) -> Result<Roads> {
        let mut roads: Vec<Arc<dyn pod_ways::Road>> = Vec::new();
        let (mut names, mut relays) = (Vec::new(), Vec::new());
        for way in host.ways() {
            let (new, name) = match way {
                Way::Relay { .. } if off.relay => continue,
                Way::Derp { .. } if off.derp => continue,
                Way::Relay {
                    url,
                    name,
                    connect_token,
                } => {
                    let relay = Relay::single(url, None).map_err(|e| fault(Fault::Config, e))?;
                    let new = roads::relay_road(&relay, name, connect_token, reach)?;
                    relays.push(relay);
                    (new, format!("the relay {url}"))
                }
                Way::Derp { ticket } => {
                    let ticket = derp::ticket_of(ticket)?;
                    let new = roads::derp_road(&ticket, road)?;
                    (new, format!("DERP at {}", ticket.server))
                }
            };
            names.push((new.facts().id.clone(), name));
            roads.push(new);
        }
        if roads.is_empty() {
            return Err(no_way("the ways of the host that are on"));
        }
        let order: Vec<String> = names.iter().map(|(id, _)| id.clone()).collect();
        Ok(Roads {
            ways: Ways::new(roads, &order, Arc::new(log)).sealed(),
            names,
            relays,
        })
    }

    /// A session of the layer on the first way whose node greets; `first` goes
    /// with its opening. While the time of `reach` for an offline node lasts, the
    /// ways race again.
    async fn start(
        &self,
        name: &str,
        reach: Reach,
        first: &[u8],
    ) -> Result<Client<pod_core::BoxedIo>> {
        let start = Instant::now();
        // The limits of the relays, beside the race. A relay also says them on
        // the leg.
        for relay in &self.relays {
            let relay = relay.clone();
            tokio::spawn(async move { limits::learn(&relay, limits::SESSION_WAITS).await });
        }
        let given = Settings {
            half_close: true,
            spare_links: true,
            move_age: pod_session::resume::MOVE_AGE,
            client_deadline: reach.resume,
            ..Settings::default()
        };
        let wait = reach.wait.unwrap_or(reverse::DEFAULT_WAIT);
        let (mut said, mut alone, mut offline) = (false, true, None);
        loop {
            let race = Instant::now();
            let once = async {
                let link = self.ways.link().await.map_err(|miss| miss.to_string())?;
                let settings = self.ways.settings(given);
                client::start_early(link, settings, &mut OsEntropy, first)
                    .await
                    .map_err(|e| e.to_string())
            };
            let why = match once.await {
                Ok(client) => return Ok(client),
                Err(why) => why,
            };
            tracing::debug!("no way to {name} yet: {why}");
            let (class, error) = self.away(name, &why);
            let away = class == Fault::Unavailable;
            // A race that its bound cut can be the first word of DERP: the server
            // answers, and only the node is silent. The next race says so. A
            // program with another way (`--wait 0`) does not wait for it.
            let cut = std::mem::take(&mut alone) && away && race.elapsed() >= CUT;
            let ends = start.elapsed() + PAUSE > wait && !(cut && !wait.is_zero());
            // What a way said of the node stays, also when a later race is cut.
            offline = match class {
                Fault::TempFail => Some(error),
                _ if ends || self.is_over() => {
                    return Err(offline.filter(|_| away).unwrap_or(error))
                }
                _ => offline,
            };
            if let Some(error) = offline.take_if(|_| ends) {
                return Err(error);
            }
            if !std::mem::replace(&mut said, true) {
                tracing::info!(
                    "no way to {name} answers; the command tries again for {} s (--wait): {}",
                    wait.as_secs(),
                    self.causes()
                );
            }
            tokio::time::sleep(PAUSE).await;
        }
    }

    /// Ends when each way of a running session is over for [`OVER`]: the pair ended,
    /// and no way comes back.
    async fn stay_over(&self) {
        let mut since = None;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !self.is_over() {
                since = None;
            } else if since.get_or_insert_with(Instant::now).elapsed() >= OVER {
                return;
            }
        }
    }

    /// Whether no way can be good again soon.
    fn is_over(&self) -> bool {
        let over = |cause: Cause| class_of(cause) == Fault::Config;
        self.states().iter().all(|(_, _, cause)| over(*cause))
    }

    /// Each way, its last failure and the class of it.
    fn states(&self) -> Vec<(&str, String, Cause)> {
        let health = self.ways.health();
        let of = |id: &str| health.iter().find(|(facts, _)| facts.id == id);
        self.names
            .iter()
            .map(
                |(id, name)| match of(id).and_then(|(_, h)| h.failure.clone()) {
                    Some(miss) => (
                        name.as_str(),
                        pod_core::text::one_line(&miss.to_string()),
                        miss.cause(),
                    ),
                    None => (name.as_str(), "no answer".to_string(), Cause::Away),
                },
            )
            .collect()
    }

    /// Each way with its cause, in one line. One proxy can be on each way: its cause
    /// comes one time.
    fn causes(&self) -> String {
        let states = self.states();
        let mut proxy = None;
        let words = states.iter().map(|(name, why, _)| {
            let this = proxy_of(why);
            if this.is_some() && this == proxy {
                return format!("{name}: the same proxy failed");
            }
            proxy = proxy.or(this);
            format!("{name}: {why}")
        });
        words.collect::<Vec<_>>().join("; ")
    }

    /// The way that carries the session, for a program.
    fn at(&self) -> events::At {
        let on = self.ways.current().map(|facts| facts.id.clone());
        let mut of = self.names.iter().filter(|(id, _)| Some(id) == on.as_ref());
        of.next()
            .map_or(("relay", String::new()), |(id, name)| way_of(id, name))
    }

    /// Each way with the word of its cause, for a program.
    fn told(&self) -> Vec<WayTold> {
        let health = self.ways.health();
        let busy = |id: &str| {
            let mut of = health.iter().filter(|(facts, _)| facts.id == id);
            of.any(|(_, h)| h.failure.as_ref().is_some_and(is_busy))
        };
        let states = self.states().into_iter().zip(&self.names);
        states
            .map(|((name, _, cause), (id, _))| {
                let (way, server) = way_of(id, name);
                let reason = match busy(id) {
                    true => Reason::Busy.word(),
                    false => Reason::of_cause(cause).word(),
                };
                WayTold {
                    way,
                    server,
                    reason,
                }
            })
            .collect()
    }

    /// The error of a host that no way reached, and its class.
    fn away(&self, name: &str, why: &str) -> (Fault, anyhow::Error) {
        let (class, error) = self.away_words(name, why);
        let states = self.states().into_iter().map(|(_, _, cause)| cause);
        let cause = states.max().unwrap_or(Cause::Away);
        let reason = match (class, Reason::of_cause(cause)) {
            (Fault::TempFail, Reason::RelayUnreachable) => Reason::Busy,
            (_, reason) => reason,
        };
        let told = Told {
            ways: self.told(),
            retry_after_s: retry_after(&self.causes()),
            ..reason.told()
        };
        (class, exit::tell(error, told))
    }

    fn away_words(&self, name: &str, why: &str) -> (Fault, anyhow::Error) {
        // As `Ways::link` of pod-ways: the cause that stands last in the list.
        let causes = self.states().into_iter().map(|(_, _, cause)| cause);
        let class = class_of(causes.max().unwrap_or(Cause::Away));
        let causes = self.causes();
        tracing::debug!("the last race: {why}");
        let health = self.ways.health();
        let busy = health
            .iter()
            .any(|(_, h)| h.failure.as_ref().is_some_and(is_busy));
        if busy && class == Fault::Unavailable {
            let class = Fault::TempFail;
            let step = match causes.contains("Retry-After") {
                true => "try again after the time that the relay asks for (exit 75)",
                false => "try again in a minute (exit 75)",
            };
            let error =
                anyhow!("the relay limits the requests, and {name} has no other way now: {causes}");
            return (class, fault(class, crate::hop::with_step(step, error)));
        }
        let (words, step) = match class {
            Fault::TempFail => (
                format!("the node {name} is offline: {causes}"),
                "try again soon, or start the node (podnet relay node); --wait SECONDS waits for it (exit 75)",
            ),
            Fault::Config => (
                format!("the ways to {name} are over: {causes}"),
                "make a new pair on the host of the node (podnet relay pair)",
            ),
            _ => {
                let error = anyhow!("no way to {name} answers: {causes}");
                return (class, fault(class, error));
            }
        };
        let error = crate::hop::with_step(step, anyhow!(words));
        (class, fault(class, error))
    }
}

/// The proxy that `why` blames: "the proxy URL refused ..." of a relay and of DERP.
fn proxy_of(why: &str) -> Option<&str> {
    let (_, rest) = why.split_once("the proxy ")?;
    Some(rest.split_whitespace().next()?.trim_end_matches(':'))
}

/// The seconds that a relay asks to wait, in the words of its 429 (`pod-ws`).
fn retry_after(why: &str) -> Option<u64> {
    let (_, rest) = why.split_once("(Retry-After: ")?;
    rest.split_once(" s)")?.0.parse().ok()
}

/// The kind and the server of the way `id`, whose name for the user is `name`: `the
/// relay URL` or `DERP at SERVER`.
fn way_of(id: &str, name: &str) -> events::At {
    let way = if id.starts_with("derp") {
        "derp"
    } else {
        "relay"
    };
    (way, name.rsplit(' ').next().unwrap_or(name).to_string())
}

/// Whether the relay limits the requests of this address (429). A cause `Busy` of
/// pod-ways replaces this comparison of words.
fn is_busy(miss: &Miss) -> bool {
    miss.cause() == Cause::Away && miss.to_string().contains("HTTP 429")
}

/// The exit class of a host whose ways failed with `cause`.
fn class_of(cause: Cause) -> Fault {
    match cause {
        Cause::Offline => Fault::TempFail,
        Cause::Away | Cause::Proxy | Cause::Clock => Fault::Unavailable,
        Cause::Config | Cause::Expired | Cause::Stopped | Cause::Refused => Fault::Config,
    }
}

/// The lines of the ways: at `debug`. A command that fails names each way itself.
fn log(event: Event) {
    tracing::debug!(kind = event.kind, "{event}");
}
