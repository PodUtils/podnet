//! The TCP path of a guest wire (T-248). The stack of `pod-netstack` ends the
//! handshake before the app sees the flow, so the dial happens at the wire:
//!
//! 1. The pump holds each new SYN, keyed by its tuple. A copy of the SYN (a
//!    retransmit of the guest) is dropped while the dial runs.
//! 2. The dial runs in a task of its own, through the rules and the groups
//!    of the guest. It never blocks the pump or the accept.
//! 3. A dial that succeeds gives the SYN to the stack, and the upstream waits
//!    for its stream. A dial that fails answers the SYN with a RST: the
//!    `connect` of the guest fails.
//! 4. A SYN for a tuple that the router holds (an open flow, a released SYN)
//!    goes to the stack: a guest that forgot a flow gets one challenge ACK,
//!    resets the old flow, and sends its SYN again (1 s). The router then holds
//!    the tuple no more, also when a slow far side still takes the bytes of the old
//!    flow: the SYN gets a dial of its own (T-1013).
//! 5. A flow lives while its guest is there ([`super::alive`]). At the limit
//!    of flows, a silent flow ends for a new one
//!    ([`podnet_netns::flows`]), else the SYN is dropped.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::{TcpListener, TcpStream};
use podnet_netns::door::tail;
use podnet_netns::flows::{Cutoff, Flow, Flows, OnError};
use tokio::sync::{mpsc, Semaphore};
use tokio::time::Instant;

use super::choice::Turn;
use super::guard::Guard;
use super::policy::{Pass, Policy};
use super::publish_tcp::{arrived, resets};
use super::pump::{Pump, SynKey};
use super::share::{Held, Kind};
use super::RouterGuest;
use crate::network::{BoxedIo, Class, Failure, Stage};
use crate::router::opens::flows::Mark;

/// The time that a released SYN waits for its stream.
const RELEASED_TTL: Duration = Duration::from_secs(30);
/// The same when the guest reset the connection: the stack can drop such a stream
/// before the router gets it.
const RESET_TTL: Duration = Duration::from_secs(3);
/// The time that the listener of an idle port stays.
const PORT_IDLE: Duration = Duration::from_secs(5);
/// The buffer of each direction of the copy of a flow (T-859). The default
/// of tokio (8 KiB) makes eight reads and eight messages to the stack for
/// each segment of 64 KiB.
pub(super) const COPY_BUFFER: usize = 64 * 1024;

/// The flows over the limit whose end is not done yet.
const ENDING: usize = 32;

/// The far side of a flow, and the word that resets it when its way carries a reset to
/// the target (T-1011, T-1041).
pub(super) struct Upstream {
    io: BoxedIo,
    cutoff: Cutoff,
    /// The place of the flow in the list of the flows that a rule opened.
    mark: Mark,
}

type Dialed = (SynKey, Result<Upstream, Failure>);

pub struct State {
    /// The SYNs that wait for their dial, with their place in the share of
    /// their source.
    pub(super) held: HashMap<SynKey, (Vec<u8>, Held)>,
    /// The upstreams of released SYNs, until their stream is accepted.
    predialed: HashMap<SynKey, (Upstream, Instant, Held)>,
    /// The number after the FIN of a guest whose stream is not accepted yet: a
    /// short upload can end before that.
    early: HashMap<SynKey, u32>,
    /// The guests that reset their connection before its stream was accepted.
    aborted: HashSet<SynKey>,
    /// The flows of the guest, until they end.
    pub(super) flows: Arc<Flows<SynKey>>,
    /// The places of the upstreams whose guest forgot the flow.
    tails: Arc<Semaphore>,
    /// The last look at the half-closed flows.
    looked: Instant,
    /// The last packet of the guest, of each kind.
    pub(super) heard: Instant,
    /// The destination ports with a listener, and the task that takes the
    /// streams of each.
    ports: HashMap<u16, (tokio::task::JoinHandle<()>, Instant)>,
    dials_tx: mpsc::UnboundedSender<Dialed>,
    pub(super) dials: mpsc::UnboundedReceiver<Dialed>,
    accepted_tx: mpsc::UnboundedSender<TcpStream>,
    pub(super) accepted: mpsc::UnboundedReceiver<TcpStream>,
}

impl State {
    /// The state of the guest at `wire` (the name in a log line).
    pub fn new(wire: &str) -> State {
        let (dials_tx, dials) = mpsc::unbounded_channel();
        let (accepted_tx, accepted) = mpsc::unbounded_channel();
        State {
            held: HashMap::new(),
            predialed: HashMap::new(),
            early: HashMap::new(),
            aborted: HashSet::new(),
            flows: Flows::new(format!("the guest {wire}")),
            tails: Arc::new(Semaphore::new(tail::MOST)),
            looked: Instant::now(),
            heard: Instant::now(),
            ports: HashMap::new(),
            dials_tx,
            dials,
            accepted_tx,
            accepted,
        }
    }

    /// [`super::alive::hears`], also for a flow that is not accepted yet.
    #[must_use]
    pub(super) fn hears(&mut self, packet: &[u8]) -> bool {
        if !self.predialed.is_empty() && super::alive::ends(packet) {
            let segment = super::alive::segment(packet);
            if let Some(s) = segment.filter(|s| self.predialed.contains_key(&s.key)) {
                if s.reset {
                    if self.early.get(&s.key) == Some(&s.seq) {
                        return false;
                    }
                    self.aborted.insert(s.key);
                    return true;
                }
                self.early.extend(s.fin.map(|end| (s.key, end)));
            }
        }
        super::alive::hears(packet, &self.flows)
    }

    fn known(&self, key: &SynKey) -> bool {
        let open = || self.flows.get(key).is_some_and(|flow| !flow.is_lost());
        self.predialed.contains_key(key) || open()
    }
}

impl Drop for State {
    fn drop(&mut self) {
        for (task, _) in self.ports.values() {
            task.abort();
        }
    }
}

impl Pump {
    /// A SYN of the guest: hold it and dial, unless the tuple is known.
    pub(super) fn syn(&mut self, key: SynKey, packet: Vec<u8>) {
        let stats = self.guest.stats.clone();
        if self.tcp.known(&key) {
            self.link_in.push(packet);
            return;
        }
        if self.tcp.held.contains_key(&key) {
            // A retransmit while the dial runs: the first SYN is held.
            return;
        }
        // The policy refuses before a dial and before the share: a RST at
        // once (T-634).
        let turn = self.guest.turn();
        let pass = match (self.policy).tcp_over(key.2, key.3, Some(&turn.layers)) {
            Ok(pass) => pass,
            Err(e) => {
                stats.add(&stats.policy_refused);
                stats.add(&stats.tcp_refused);
                tracing::debug!("guest {}:{}: {e}", key.0, key.1);
                if let Some(rst) = pod_hold::packet::rst_reply_for_syn(&packet) {
                    self.link_out.push(rst);
                }
                return;
            }
        };
        let Some(place) = self.place(key.0) else {
            return;
        };
        self.tcp.held.insert(key, (packet, place));
        stats.add(&stats.tcp_dialed);
        let guest = self.guest.clone();
        let policy = self.policy.clone();
        let done = self.tcp.dials_tx.clone();
        tokio::spawn(async move {
            let result = dial(&guest, &policy, turn, pass).await;
            let _ = done.send((key, result));
        });
    }

    /// The place of a new flow of `src`. At the limit of the guest or of the
    /// group of `src` (one group cannot take the flows of the others, T-345),
    /// a silent flow ends for it; its own place comes free a little later. It
    /// is a flow of the group of `src`, or, at the limit of the guest only, of
    /// a group that holds more flows. `None`: the SYN is dropped, and the
    /// guest sends it again, as the stack does past its limit.
    fn place(&mut self, src: std::net::Ipv4Addr) -> Option<Held> {
        let (shares, stats) = (self.guest.shares.clone(), self.guest.stats.clone());
        let limits = shares.limits();
        let (group, flows) = (shares.group(src), &self.tcp.flows);
        // A group at its share gives up a flow of its own.
        let full = shares.count(group, Kind::Tcp) >= limits.tcp_share;
        let mut ended = false;
        if self.tcp_flows() >= limits.tcp {
            // The ends that are not done yet are few: the stack has room.
            ended = self.tcp_flows() < limits.tcp + ENDING
                && match full {
                    true => flows.make_room(Some(group)),
                    false => flows.make_fair_room(group, |g| shares.count(g, Kind::Tcp)),
                };
            if !ended {
                flows.full.refuse();
                stats.add(&stats.tcp_syn_dropped);
                return None;
            }
        } else if full {
            ended = flows.make_room(Some(group));
        }
        if ended {
            stats.add(&stats.tcp_ended_for_new);
            return Some(shares.force(src, Kind::Tcp));
        }
        shares.take(src, Kind::Tcp, &stats)
    }

    /// A dial ended: give the SYN to the stack, or answer it with a RST.
    pub(super) async fn dial_done(&mut self, (key, result): Dialed) {
        let Some((packet, place)) = self.tcp.held.remove(&key) else {
            return;
        };
        let stats = self.guest.stats.clone();
        let listening = result.is_ok() && self.listen_on(key.3).await;
        let result = match result {
            Ok(upstream) if !listening => {
                drop(upstream);
                Err(Failure::new(
                    Stage::Connect,
                    Class::Unavailable,
                    "the stack has no listener for the port",
                ))
            }
            other => other,
        };
        match result {
            Ok(upstream) => {
                self.tcp
                    .predialed
                    .insert(key, (upstream, Instant::now(), place));
                self.link_in.push(packet);
            }
            Err(e) => {
                stats.add(&stats.tcp_refused);
                tracing::debug!("guest {}:{} to {}:{}: {e}", key.0, key.1, key.2, key.3);
                if let Some(rst) = pod_hold::packet::rst_reply_for_syn(&packet) {
                    self.link_out.push(rst);
                }
            }
        }
    }

    /// Open a listener on any address of `port`, when there is none. False
    /// when the stack refuses.
    async fn listen_on(&mut self, port: u16) -> bool {
        if let Some((_, used)) = self.tcp.ports.get_mut(&port) {
            *used = Instant::now();
            return true;
        }
        let mut listener: TcpListener = match self.stack.listen_any(port).await {
            Ok(listener) => listener,
            Err(e) => {
                tracing::debug!("no listener for port {port}: {e}");
                return false;
            }
        };
        let tx = self.tcp.accepted_tx.clone();
        // The task never waits for a dial: a flow is not lost after its
        // handshake.
        let task = tokio::spawn(async move {
            while let Ok(stream) = listener.accept().await {
                if tx.send(stream).is_err() {
                    break;
                }
            }
        });
        self.tcp.ports.insert(port, (task, Instant::now()));
        true
    }

    /// A stream that the stack accepted: start its flow.
    pub(super) fn accept(&mut self, stream: TcpStream) {
        let (std::net::IpAddr::V4(src), std::net::IpAddr::V4(dst)) =
            (stream.peer_addr().ip(), stream.local_addr().ip())
        else {
            stream.abort();
            return;
        };
        let key = (
            src,
            stream.peer_addr().port(),
            dst,
            stream.local_addr().port(),
        );
        let (upstream, place) = match self.tcp.predialed.remove(&key) {
            Some((upstream, _, place)) => (Some(upstream), place),
            // The stack took the flow: count it, also over the share.
            None => (None, self.guest.shares.force(src, Kind::Tcp)),
        };
        let entry = self.tcp.flows.open(key, self.guest.shares.group(src));
        if let Some(end) = self.tcp.early.remove(&key) {
            entry.entry.peer_ended(end);
        }
        let stats = self.guest.stats.clone();
        stats.tcp_open.fetch_add(1, Ordering::Relaxed);
        let guest = self.guest.clone();
        let policy = self.policy.clone();
        let tails = self.tcp.tails.clone();
        tokio::spawn(async move {
            flow(&guest, &policy, stream, upstream, key, &entry, &tails).await;
            drop(place);
            drop(entry);
            guest.stats.tcp_open.fetch_sub(1, Ordering::Relaxed);
        });
    }

    pub(super) fn tcp_housekeeping(&mut self) {
        if self.tcp.looked.elapsed() >= Duration::from_secs(1) {
            self.tcp.looked = Instant::now();
            let gone = self.guest.alive().gone;
            // A half-closed stream of the stack does not show its time-out.
            self.tcp.flows.end_unheard_halves(gone);
            self.publish.flows.end_unheard_halves(gone);
            // A guest that does not read its wire stops the timers of the
            // stack: its keepalive cannot go out.
            if self.tcp.heard.elapsed() >= gone {
                self.tcp.flows.end_silent(gone);
                self.publish.flows.end_silent(gone);
            }
        }
        let (aborted, stats) = (&self.tcp.aborted, &self.guest.stats);
        self.tcp.predialed.retain(|key, (upstream, at, _)| {
            let limit = match aborted.contains(key) {
                true => RESET_TTL,
                false => RELEASED_TTL,
            };
            let keeps = at.elapsed() < limit;
            if !keeps {
                // The guest can have sent bytes, and none came here.
                upstream.cutoff.reset();
                if aborted.contains(key) && !upstream.cutoff.holds() {
                    stats.add(&stats.tcp_reset_unavailable);
                }
            }
            keeps
        });
        let predialed = &self.tcp.predialed;
        self.tcp.early.retain(|key, _| predialed.contains_key(key));
        self.tcp.aborted.retain(|key| predialed.contains_key(key));
        // Close the listener of each port with no held SYN, no released SYN
        // and no flow, so that the table of the stack does not grow with the
        // ports that the guest used.
        let mut busy: std::collections::HashSet<u16> = self.tcp.held.keys().map(|k| k.3).collect();
        busy.extend(self.tcp.predialed.keys().map(|k| k.3));
        self.tcp.flows.each_key(|k| {
            busy.insert(k.3);
        });
        self.tcp.ports.retain(|port, (task, used)| {
            let keep = busy.contains(port) || used.elapsed() < PORT_IDLE;
            if !keep {
                task.abort();
            }
            keep
        });
    }
}

/// Dial the way that the policy gave, within [`RouterGuest::open_limit`]: a
/// target through the way of the guest, or the unix socket of a pinhole.
async fn dial(
    guest: &RouterGuest,
    policy: &Arc<Policy>,
    turn: Turn,
    pass: Pass,
) -> Result<Upstream, Failure> {
    let cutoff = Cutoff::default();
    let limit = guest.open_limit();
    let deadline = Instant::now() + limit;
    let late = |what: String| {
        Failure::new(
            Stage::Connect,
            Class::Timeout,
            format!("{what}: the dial took more than {limit:?}"),
        )
    };
    // One choice of the way: the dial and the guard of the addresses use it.
    let pass = match pass {
        Pass::Out(target) => {
            let flow = turn.flow(&target, false)?;
            Ok((target, flow))
        }
        Pass::Opened(target, way) => Ok((target, turn.opened(way.0, false))),
        Pass::Pinhole(path) => Err(path),
    };
    match pass {
        Ok((target, flow)) => {
            // A name that a network resolves on this host is checked
            // address by address (T-654).
            let mark = flow.mark.clone();
            let dial = guest.dial_of(&flow, &target);
            let route = policy.absent.route(&flow.layers, &target, &flow.way.dial);
            flow.begins(&target);
            let guard = Guard {
                policy: policy.clone(),
                resolve: guest.resolver(),
                flow,
            };
            let work = cutoff.scope(guard.scope(dial.dial(&target, deadline)));
            match tokio::time::timeout_at(deadline, work).await {
                Ok(Err(e)) => {
                    policy.absent.failed(route, &e);
                    Err(e)
                }
                Ok(Ok(conn)) => {
                    cutoff.takes(conn.reset);
                    Ok(Upstream {
                        io: conn.io,
                        cutoff,
                        mark,
                    })
                }
                Err(_) => Err(late(target.to_string())),
            }
        }
        Err(path) => {
            let shown = format!("unix:{}", path.display());
            match tokio::time::timeout_at(deadline, tokio::net::UnixStream::connect(&path)).await {
                Ok(Ok(stream)) => Ok(Upstream {
                    io: Box::new(stream),
                    cutoff,
                    mark: Mark::default(),
                }),
                Ok(Err(e)) => Err(Failure::new(
                    Stage::Connect,
                    Class::Unavailable,
                    format!("the host gateway {shown}: {e}"),
                )),
                Err(_) => Err(late(shown)),
            }
        }
    }
}

/// Copy between the stream of the guest and its upstream until both sides
/// end. When the upstream fails, the guest gets a RST. A stream with no
/// released SYN (a tuple that the router already held) dials now: the
/// handshake of the guest has ended, so a failed dial resets the flow.
///
/// A guest that sent its bytes and closed forgets the flow after a minute. The
/// upstream that has not ended then becomes a [`tail`], so that a slow reader
/// gets each byte.
///
/// A guest that reset the flow before its end, or that is gone, did not send all.
/// The upstream gets each byte that came, and then a reset, when its way carries one
/// to the target (T-1011, T-1041). Else it gets an end, and the guest counts it. A
/// reset of the upstream goes to the guest in the same way (T-1042).
async fn flow(
    guest: &RouterGuest,
    policy: &Arc<Policy>,
    mut stream: TcpStream,
    upstream: Option<Upstream>,
    key: SynKey,
    open: &Flow<SynKey>,
    tails: &Arc<Semaphore>,
) {
    let upstream = match upstream {
        Some(upstream) => Ok(upstream),
        None => {
            let turn = guest.turn();
            match policy.tcp_over(key.2, key.3, Some(&turn.layers)) {
                Ok(pass) => dial(guest, policy, turn, pass).await,
                Err(e) => {
                    guest.stats.add(&guest.stats.policy_refused);
                    Err(e)
                }
            }
        }
    };
    let upstream = match upstream {
        Ok(upstream) => upstream,
        Err(e) => {
            tracing::debug!("guest {}:{} to {}:{}: {e}", key.0, key.1, key.2, key.3);
            guest.stats.add(&guest.stats.tcp_refused);
            stream.abort();
            return;
        }
    };
    let (mut done, broke) = {
        // The flow stays in the list of the opened flows until its end.
        let Upstream {
            io,
            cutoff,
            mark: _mark,
        } = upstream;
        let mut client = open.watch(&mut stream, OnError::Reset).takes_reset(true);
        let mut far = open.far(io).breaks().takes_reset(cutoff.holds());
        let (done, short) = tokio::select! {
            done = tokio::io::copy_bidirectional_with_sizes(
                &mut client,
                &mut far,
                COPY_BUFFER,
                COPY_BUFFER,
            ) => (done.is_ok(), false),
            // The guest forgot the flow, and the upstream took each byte.
            () = open.client_gone(None) => (false, false),
            // The guest is gone, or a new flow takes the place. Or the upstream ended and
            // takes no more bytes, and the guest was given each byte of it.
            () = open.cut() => (open.entry.forgot() && client.has_all(), !far.has_all()),
        };
        let broken = open.entry.broken();
        let broke = far.broke();
        if broke {
            // No byte goes to an upstream that reset the flow.
        } else if (broken || short) && cutoff.holds() {
            cutoff.reset();
            tail::reset(tails, far.into_inner());
        } else {
            if broken || short {
                guest.stats.add(&guest.stats.tcp_reset_unavailable);
            }
            if let Some(far) = far.still_open().filter(|_| !done) {
                tail::keep(tails, far);
            }
        }
        (done && !broken, broke && client.has_all())
    };
    if broke && resets(&stream, open).await {
        return;
    }
    // With `done`, both sides ended. The stack can still hold the last bytes for
    // a guest whose program does not read, and a dropped stream loses them after
    // 60 s with no progress (T-1006): so wait until the guest has them.
    if done {
        if open.entry.forgot() {
            open.goes_on().await;
        }
        done = tokio::select! {
            all = arrived(&mut stream, open, guest.alive().linger) => all,
            // The guest forgot the flow.
            () = open.client_gone(None) => false,
        };
    }
    // The guest reset the flow, or the flow was cut: reset the guest.
    if !done {
        stream.abort();
    }
}
