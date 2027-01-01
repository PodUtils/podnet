//! The node of a host with several ways: one keeper of sessions behind the
//! doors at the relay and at DERP.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_core::{Event, Level};
use pod_identity::{Identity, PublicKey};
use pod_relay::reverse::{E2e, Handler as _, Layered, LocalHandler};
use pod_session::pipe::Pipe;
use pod_ways::{Door, DoorHealth, Open, Shared, Stand, State};
use serde_json::{json, Value};
use tokio::sync::watch;
use tokio::time::Instant;

use super::ending::{Ending, Ends};
use super::{no_way, roads, Off};
use crate::derp::{self, Road, Ticket};
use crate::exit::{fault, Fault};
use crate::relay_reverse::board::{self, Counts};
use crate::relay_reverse::reason::Reason;
use crate::relay_reverse::ways_file::{self, NodeWays};
use crate::relay_reverse::{self as reverse, BySign, NodeEnd, Pair, PairDoor, Said};
use crate::relay_reverse::{Places, Room, Roomy, Seal, Target};

/// How often a node looks at its doors.
const LOOK: Duration = Duration::from_secs(1);
/// How long a start waits for the end of another node of its pair on this host.
const OTHER: Duration = Duration::from_secs(30);
/// How often a node says that its relay refuses its pair.
const SAY_AGAIN: Duration = Duration::from_secs(3600);

/// The keys that a node lets in beside the operators of its pairs.
pub type More = dyn Fn(&PublicKey) -> bool + Send + Sync;

/// What the node of a stored pair runs with.
pub struct NodeSetup {
    pub target: Target,
    pub places: Places,
    /// The mode of the flags, else each pair says it.
    pub force: Option<bool>,
    pub off: Off,
    /// The allow list of `--seal`. A pair with one way is sealed only with it.
    pub more: Option<Arc<More>>,
    /// The way to DERP. `None`: the public servers.
    pub road: Option<Road>,
    /// The key of the node. `None`: the key of this install.
    pub me: Option<Arc<Identity>>,
    /// True: the node leaves. It ends its sessions while its ways stand, so that no
    /// operator waits for it.
    pub leave: Option<watch::Receiver<bool>>,
}

impl NodeSetup {
    /// The node of `target`, with the default of each setting.
    pub fn new(target: Target) -> NodeSetup {
        NodeSetup {
            target,
            places: Places::default(),
            force: None,
            off: Off::default(),
            more: None,
            road: None,
            me: None,
            leave: None,
        }
    }
}

impl NodeSetup {
    /// Why the node ends, when it leaves.
    async fn leaves(&self) -> anyhow::Error {
        let Some(leave) = &self.leave else {
            return std::future::pending().await;
        };
        if leave.clone().wait_for(|leave| *leave).await.is_err() {
            std::future::pending::<()>().await;
        }
        anyhow!("the node was stopped")
    }

    fn key(&self) -> Result<Arc<Identity>> {
        if let Some(me) = &self.me {
            return Ok(me.clone());
        }
        let key = crate::identity::create(&crate::identity::default_dir()?)?;
        Ok(Arc::new(Identity::from_seed(&key.key().seed())))
    }
}

/// The sessions of `--seal` at pairs with one way: one budget for all of them.
fn sealed_alone(setup: &NodeSetup, me: &Identity, more: Arc<More>) -> (Arc<SealedAlone>, Counts) {
    let seal = Seal::new(me, move |key| more(key));
    tracing::info!(
        key = %seal.public().display_fingerprint(),
        "the sessions of the node are sealed end to end"
    );
    let sealed = reverse::sealed(reverse::local_handler(&setup.target), &seal);
    let (handler, counts) = reverse::roomy(sealed, setup.places);
    (Arc::new(handler), counts)
}

type SealedAlone = Layered<Roomy<E2e<LocalHandler>>>;

/// Run the node of `pair` until no way is left that can come back. A pair with
/// one way runs as before (`relay_reverse::run_node_by_sign`). For a pair with
/// several ways:
///
/// * A pair that expired closes its door at the relay, and the node stays at DERP.
/// * With `follow`, the next stored pair then takes over. Nothing goes from one pair
///   to the next: the operators and the sessions of the old one are out.
/// * A pair that the owner stopped ends the node on each way. The relay says the
///   stop, or the mark in the part of the node ([`ways_file::mark_stopped`]).
pub async fn run_node(follow: Option<&Path>, pair: Pair, setup: NodeSetup) -> Result<()> {
    let one = BySign::new(follow, &setup.target, setup.force, setup.places);
    let one_sealed = std::sync::OnceLock::new();
    reverse::run_pairs(follow, pair, |pair| {
        let (one, one_sealed, setup) = (&one, &one_sealed, &setup);
        Box::pin(async move {
            // The part of the node, which the owner can mark: with `--plain` too. A
            // pair with one way has it only after its stop.
            let part = pair.ways_file();
            let ways = match pair.ways() {
                Ok(Some(ways)) if ways.is_stopped() => {
                    let stopped = ways_file::stopped_error(&pair.name);
                    return NodeEnd::failed(pair, stopped);
                }
                // `--plain`: as a pair with one way, with its warning.
                Ok(ways) => ways.filter(|_| setup.force != Some(false)),
                Err(e) => return NodeEnd::failed(pair, e),
            };
            match ways {
                Some(ways) => match Host::new(setup, &pair.name, &ways) {
                    Ok(host) => host.run(follow, pair).await,
                    Err(e) => NodeEnd::failed(pair, e),
                },
                None if setup.off.relay => {
                    let why = no_way("--no-relay: the pair has the relay alone");
                    NodeEnd::failed(pair, why)
                }
                None => {
                    let same = pair.copy();
                    let node = match &setup.more {
                        None => one.run(pair),
                        Some(more) => match setup.key() {
                            Ok(me) => {
                                let new = || sealed_alone(setup, &me, more.clone());
                                let (handler, counts) = one_sealed.get_or_init(new).clone();
                                reverse::warn_forced(&pair, Some(true));
                                Box::pin(reverse::node(pair, handler, one.shown(), Some(follow), Some(counts)))
                            }
                            Err(e) => return NodeEnd::failed(pair, e),
                        },
                    };
                    tokio::select! {
                        end = node => end.marked(),
                        why = part_ends(&same.name, part.as_deref(), true) => NodeEnd::failed(same.copy(), why),
                        why = setup.leaves() => NodeEnd::failed(same.copy(), why),
                    }
                }
            }
        })
    })
    .await
}

/// Run the node of the host `name` that has no pair at a relay, until the caller
/// stops it or the owner stops the host. `dir` has the part of the node.
pub async fn run_derp_node(
    dir: &Path,
    name: &str,
    ways: &NodeWays,
    setup: NodeSetup,
) -> Result<()> {
    if ways.is_stopped() {
        return Err(ways_file::stopped_error(name));
    }
    if setup.force == Some(false) {
        let why = anyhow!("the host {name} has DERP alone, where each session is resumable and sealed: --plain has no use there");
        return Err(fault(Fault::Usage, why));
    }
    let host = Host::new(&setup, name, ways)?;
    let Some(ticket) = host.ticket.as_ref().filter(|_| !setup.off.derp) else {
        return Err(no_way("the host has DERP alone, and it is off"));
    };
    let pair = reverse::file_in(dir, name)?;
    alone(name, Some(&pair)).await?;
    let _lock = reverse::lock_pair(&pair);
    let part = ways_file::beside(&pair);
    match host.stand(None, ticket, Some(&part), None).await {
        Ended::Part(why) => Err(why),
        // The other ends are of a pair at a relay.
        Ended::Next(_) | Ended::Stopped => Err(ways_file::stopped_error(name)),
    }
}

/// Refuse a second node of the pair `name` on this host, before it stands at a way.
async fn alone(name: &str, file: Option<&Path>) -> Result<()> {
    match file {
        Some(file) if !reverse::alone_here(file, OTHER).await => Err(Reason::NameTaken.fault(
            Fault::Unavailable,
            anyhow!("another node of the pair {name} runs on this host (podnet ps lists the detached ones): stop it first, or make a pair for each node (podnet relay pair)"),
        )),
        _ => Ok(()),
    }
}

/// How the doors of a pair ended.
enum Ended {
    /// The next stored pair takes over, for this reason.
    Next(&'static str),
    /// The relay says that the owner stopped the pair.
    Stopped,
    /// The part of the node has the mark of a stop, or it is gone; or the node leaves.
    Part(anyhow::Error),
}

/// The node of one pair: its operators, its sessions and its target. Nothing of it
/// goes to the next pair.
struct Host<'a> {
    setup: &'a NodeSetup,
    name: String,
    shown: String,
    me: Arc<Identity>,
    seal: Seal,
    ticket: Option<Ticket>,
    road: OnceLock<Road>,
    room: Arc<Room<Pipe>>,
    ending: Ending,
}

impl<'a> Host<'a> {
    fn new(setup: &'a NodeSetup, name: &str, ways: &NodeWays) -> Result<Host<'a>> {
        let me = setup.key()?;
        // The node lets in its own key too, for an operator on this host.
        let (operators, more, own) = (ways.operators().to_vec(), setup.more.clone(), me.public());
        let ending = Ending::default();
        let over = ending.clone();
        let seal = Seal::new(&me, move |key| {
            let known = *key == own || operators.contains(key);
            // After the end, no session gets a target, whoever asks: a refusal of the
            // key would be false for an operator of the next pair.
            over.is_over() || known || more.as_ref().is_some_and(|more| more(key))
        });
        Ok(Host {
            setup,
            name: name.to_string(),
            shown: setup.target.to_string(),
            seal,
            ticket: ways.ticket(&me),
            me,
            road: OnceLock::new(),
            room: Room::new(setup.places),
            ending,
        })
    }

    fn sealed(&self) -> E2e<Ends<LocalHandler>> {
        let target = reverse::local_handler(&self.setup.target);
        reverse::sealed(self.ending.over(target), &self.seal)
    }

    /// Run the ways of `pair` until the node needs another pair, or ends.
    async fn run(self, follow: Option<&Path>, pair: Pair) -> NodeEnd {
        let off = self.setup.off;
        let part = pair.ways_file();
        let Some(ticket) = self.ticket.as_ref().filter(|_| !off.derp) else {
            if off.relay {
                return NodeEnd::failed(pair, no_way("--no-relay: the pair has the relay alone"));
            }
            // One way: the node of one pair, with its exit codes.
            let (handler, counts) = reverse::roomy(self.sealed(), self.setup.places);
            let handler = Arc::new(handler);
            let same = pair.copy();
            let node = reverse::node(
                pair,
                handler.clone(),
                &self.shown,
                Some(follow),
                Some(counts),
            );
            tokio::pin!(node);
            let why = tokio::select! {
                end = &mut node => {
                    // The relay ended the sessions. Those that wait end here.
                    self.ending.end(|| 0, None).await;
                    return end.marked();
                }
                why = part_ends(&self.name, part.as_deref(), false) => why,
                why = self.setup.leaves() => why,
            };
            tokio::select! {
                _ = node => {}
                () = self.ending.end(|| handler.kept(), None) => {}
            }
            return NodeEnd::failed(same, why);
        };
        if let Err(e) = alone(&self.name, pair.file()).await {
            return NodeEnd::failed(pair, e);
        }
        let (door, _lock) = match off.relay {
            true => (None, pair.lock()),
            false => match PairDoor::new(&pair).await {
                Ok(door) => (Some(door), None),
                Err(e) => return NodeEnd::failed(pair, e),
            },
        };
        let doors = door.as_ref().map(|door| (&pair, door));
        match self.stand(doors, ticket, part.as_deref(), follow).await {
            Ended::Next(why) => NodeEnd::next(pair, why),
            Ended::Stopped => NodeEnd::stopped(pair).marked(),
            Ended::Part(why) => NodeEnd::failed(pair, why),
        }
    }

    /// Stand at the doors until the pair ends on each way. `part` is the file of the
    /// part of the node.
    async fn stand(
        &self,
        pair: Option<(&Pair, &PairDoor)>,
        ticket: &Ticket,
        part: Option<&Path>,
        follow: Option<&Path>,
    ) -> Ended {
        let mut doors: Vec<Arc<dyn Door>> = Vec::new();
        if let Some((_, door)) = pair {
            doors.push(roads::relay_door(door));
        }
        doors.push(roads::derp_door(&self.me, ticket, self.road()));
        let stand = Stand::start(doors, self.shared(), Arc::new(log));
        let of_pair = async {
            let Some((pair, door)) = pair else {
                return std::future::pending().await;
            };
            tokio::select! {
                end = door_ends(&stand, pair, door, follow) => end,
                () = door.over(follow, pair) => Ended::Next("the pair expired"),
                () = door.warn(follow.is_some()) => unreachable!("the warnings do not end"),
            }
        };
        let ready = async {
            stand.ready().await;
            let now = || self.ready(pair, ticket, &stand.doors());
            let file = part.map(ways_file::pair_of);
            let sessions: Counts = self.room.clone();
            board::keep(file.as_deref(), now, || cut(&stand.doors()), Some(sessions)).await;
        };
        let end = tokio::select! {
            why = part_ends(&self.name, part, false) => Ended::Part(why),
            why = self.setup.leaves() => Ended::Part(why),
            end = of_pair => end,
            () = ready => unreachable!("the ready does not end"),
        };
        // Nothing goes to the next pair: the sessions end while the ways stand.
        self.ending
            .end(|| self.room.keeper.kept(), Some(&self.room.keeper))
            .await;
        stand.stop().await;
        end
    }

    /// One keeper, one target and one budget for each door.
    fn shared(&self) -> Shared {
        let handler = Arc::new(self.sealed());
        let (room, asks) = (&self.room, self.room.clone());
        let open: Open = Arc::new(move |admit| {
            let admit = asks.asks(admit);
            handler.open_admitted(super::ending::id_of_layer(), admit)
        });
        Shared {
            keeper: room.keeper.clone(),
            open,
            settings: self.setup.places.settings(),
            budget: room.budget(),
        }
    }

    fn road(&self) -> &Road {
        self.road.get_or_init(|| match &self.setup.road {
            Some(road) => road.clone(),
            None => public_road(),
        })
    }

    /// The ready document: the one of a pair, and each way with whether it stands
    /// now.
    fn ready(
        &self,
        pair: Option<(&Pair, &PairDoor)>,
        ticket: &Ticket,
        doors: &[DoorHealth],
    ) -> Value {
        let ways: Vec<Value> = doors
            .iter()
            .map(|door| {
                let mut way = json!({ "kind": door.facts.kind, "up": door.state == State::Up });
                match pair {
                    Some((pair, _)) if door.facts.kind == "relay" => {
                        way["relay"] = pair.relay.clone().into();
                    }
                    _ => {
                        way["server"] = ticket.server.to_string().into();
                        way["ticket"] = ticket.to_string().into();
                    }
                }
                way
            })
            .collect();
        let mut doc = match pair {
            Some((pair, door)) => {
                reverse::ready_document(&self.name, &pair.relay, door.ends(), &self.shown)
            }
            None => json!({ "pair": self.name, "target": self.shown }),
        };
        doc["ways"] = ways.into();
        doc
    }
}

/// The public servers of DERP through the way out of podnet.
pub(super) fn public_road() -> Road {
    // The default list has no value to refuse.
    Road::out(derp::servers_of(None, None).unwrap_or_default())
}

/// Whether the operators of a node with these doors cannot all come back now: it has no
/// way, or it lost one of them a short time ago.
fn cut(doors: &[DoorHealth]) -> bool {
    let up = |door: &DoorHealth| door.state == State::Up;
    let lately = |door: &DoorHealth| !up(door) && door.since.elapsed() < board::ONE_WAY_LOST;
    !doors.iter().any(up) || doors.iter().any(lately)
}

/// Look at the file `part` of the node until the owner stops the pair: the mark, or
/// no file that can be read. This needs no relay. Why the node ends. With `one`, the
/// pair can have one way, and no such file.
async fn part_ends(name: &str, part: Option<&Path>, one: bool) -> anyhow::Error {
    let Some(part) = part else {
        return std::future::pending().await;
    };
    let one = one && !part.exists();
    let mut lost = false;
    loop {
        tokio::time::sleep(LOOK).await;
        match NodeWays::read(part) {
            Ok(ways) if ways.is_stopped() => return ways_file::stopped_error(name),
            Ok(_) => lost = false,
            Err(_) if one && !part.exists() => {}
            // Once more: the host can be short of file descriptors for a moment.
            Err(_) if !std::mem::replace(&mut lost, true) => {}
            Err(e) => {
                let why = anyhow!(
                    "the part of the node of {name} is gone, as after podnet relay stop, or it cannot be read: the node ends on each way ({e:#})"
                );
                return Reason::PairOver.fault(Fault::Config, why);
            }
        }
    }
}

/// Look at the door of the pair until the relay says that the owner stopped the
/// pair, or until it is over and there is a next pair.
async fn door_ends(stand: &Stand, pair: &Pair, door: &PairDoor, follow: Option<&Path>) -> Ended {
    let name = &pair.name;
    let (mut over, mut refused) = (false, None::<Instant>);
    loop {
        tokio::time::sleep(LOOK).await;
        let doors = stand.doors();
        let relay = doors.iter().find(|door| door.facts.kind == "relay");
        let Some(relay) = relay.filter(|door| door.state == State::Down) else {
            (over, refused) = (false, None);
            continue;
        };
        match relay.failure.as_ref().map(Said::of) {
            Some(Said::Stopped) => return Ended::Stopped,
            // Two nodes of one pair would give each operator another target at each
            // way. The new node has the name, so this one leaves DERP too.
            Some(Said::Taken) => {
                if door.has_next(follow, pair) {
                    return Ended::Next("another node took the name");
                }
                return Ended::Part(Reason::NameTaken.fault(Fault::Config, anyhow!("another node took the name {name} at the relay: two nodes use one pair; this one ends on each way; make a pair for each node (podnet relay pair)")));
            }
            Some(Said::Over(why)) => {
                if door.has_next(follow, pair) {
                    return Ended::Next("the pair is over");
                }
                if !std::mem::replace(&mut over, true) {
                    tracing::warn!(
                        "the pair {name} is over at its relay ({why}): the node goes on over DERP alone; for the relay, make a new pair (podnet relay pair)"
                    );
                }
            }
            // The relay gives the same answer for a pair that was stopped from
            // elsewhere and for one whose keys it changed: no proof of a stop.
            Some(Said::Refused(why)) => {
                if refused.is_none_or(|at| at.elapsed() >= SAY_AGAIN) {
                    refused = Some(Instant::now());
                    tracing::warn!(
                        "{why}: the relay refuses the pair {name} before its end; it was stopped from elsewhere, or the relay changed its keys. The node goes on over DERP alone. Make a new pair (podnet relay pair), or stop this one (podnet relay stop {name})"
                    );
                }
            }
            Some(Said::Nothing) | None => {}
        }
    }
}

/// The lines of the doors.
fn log(event: Event) {
    match (event.kind, event.level) {
        // Two ways are the usual number here.
        ("way.few" | "way.enough", _) => tracing::debug!(kind = event.kind, "{event}"),
        (_, Level::Info) => tracing::info!(kind = event.kind, "{event}"),
        (_, Level::Warn) => tracing::warn!(kind = event.kind, "{event}"),
    }
}
