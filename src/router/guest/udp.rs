//! The UDP path of a guest wire (T-248). The stack of `pod-netstack` takes
//! the datagrams of the guest with one socket for each destination port
//! (`bind_udp_any`). Since v0.28.0 the stack has a backlog for each socket
//! (`udp_packets`, `udp_payload`), counts a datagram that it loses
//! (`NetStats::udp_rx_dropped`, `udp_tx_dropped`, `udp_oversize`; the guest
//! counters `stack_udp_*`), and refuses a send over `max_datagram` with
//! `InvalidInput`. A socket serves every flow of its port, so the router keeps
//! its own queue for each flow: a slow flow must not hold the others.
//!
//! * A task for each port reads the socket at once. It never waits for a
//!   flow.
//! * A flow is a guest address, a destination address and a socket from
//!   [`crate::network::Dial::datagrams`] of the way that the rules choose. A
//!   flow takes one member of a group and never moves. With `dns: fake`, a
//!   flow to a fake address goes out as its name: the way resolves it
//!   ([`crate::network::Dial::datagrams_to`]; WARP with its resolver in the
//!   tunnel), the flow sends to the first address that the policy lets go,
//!   and each answer comes back from the fake address (T-887).
//! * A flow has a queue of [`QUEUE`] datagrams. A datagram for a full queue is
//!   dropped and counted (`udp_queue_dropped`).
//! * A datagram to the guest over `UdpSocket::max_datagram` is dropped and
//!   counted (`udp_oversize`). With the feature `ipv4-fragmentation` of
//!   `pod-netstack` (`Cargo.toml`) the limit is 65507 bytes.
//! * When each place is taken, a new flow takes the place of the one that is
//!   silent for the longest time, if that is [`GIVES_WAY`] or more.
//! * A flow ends after [`IDLE`] with no datagram, and when its way takes no
//!   datagram in [`SEND_LIMIT`] (the datagram is counted in `dropped`). It
//!   ends at once when its socket is lost: the next datagram of the guest
//!   opens a new flow, on the way that the rules choose then. A flow whose
//!   way fails or refuses keeps its place for [`FAIL_HOLD`] and drops (and
//!   counts) its datagrams. A flow that the policy or a rule
//!   refuses, or whose way carries no UDP, is refused at its first
//!   datagram, with an ICMP error ([`super::icmp`]).
//! * One [`State`] holds the UDP work of one peer of the wire: its ports,
//!   its flows, its pool of places in the share, the channels of the
//!   admitted first datagrams of its ports, and the
//!   channel of the ends of its opens. A new peer gets a new state; the old
//!   one drops, and its drop aborts each port, open, send and task of
//!   answers (each is owned by a handle that aborts it), and its places die
//!   with its pool. A reply that the old peer left in the stack is dropped
//!   at the writer ([`Gate`]).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pod_netstack::UdpSocket;
use tokio::sync::mpsc;

use super::guard::Guard;
use super::icmp::{decide, Refusal};
use super::policy::Policy;
use super::pump::{Abort, Pump};
use super::share::{BySource, Held, Kind, Shares};
use super::RouterGuest;
use crate::network::{recv_from, send_to, Class, Datagrams, Failure, Stage, Target};

mod gate;

pub use gate::Gate;

/// The datagrams that wait for the socket of one flow.
pub const QUEUE: usize = 32;
/// The datagrams of one port that wait for the stack.
pub const REPLY_QUEUE: usize = 64;
/// The UDP flows of a guest at one time by default
/// ([`super::FlowLimits`]).
pub const MAX_FLOWS: usize = 512;
/// The ports of a guest with a socket at one time.
pub const MAX_PORTS: usize = 256;
/// The time with no datagram after which a flow ends.
pub const IDLE: Duration = Duration::from_secs(60);
/// The time with no datagram after which a flow gives its place to a new one,
/// when each place is taken.
pub const GIVES_WAY: Duration = Duration::from_secs(5);
/// The time that a flow with a failed way drops its datagrams.
pub const FAIL_HOLD: Duration = Duration::from_secs(5);
/// The time that one send of a flow can take. A way that takes no datagram
/// in that time ends the flow: its socket and its place go back.
pub const SEND_LIMIT: Duration = Duration::from_secs(5);

type Key = (SocketAddr, SocketAddr);
type Flows = Arc<Mutex<FlowTable>>;

/// The flows of one peer. `open` is false from the drop of its state: no
/// port registers a flow after it.
struct FlowTable {
    open: bool,
    map: HashMap<Key, Flow>,
    /// No flow can give way before this time, in ms: no search until then.
    none_until: u64,
}

impl FlowTable {
    /// End the flow that is silent for the longest time, if that is
    /// [`GIVES_WAY`] or more. Its place is free at once.
    fn make_room(&mut self, now: u64) {
        if now < self.none_until {
            return;
        }
        let last = |flow: &Flow| flow.last.load(Ordering::Relaxed);
        let Some((key, at)) = self
            .map
            .iter()
            .map(|(key, flow)| (*key, last(flow)))
            .min_by_key(|(_, at)| *at)
        else {
            return;
        };
        let end = at + GIVES_WAY.as_millis() as u64;
        if now < end {
            self.none_until = end;
        } else if let Some(flow) = self.map.remove(&key) {
            flow.task.abort();
        }
    }
}

/// One flow in the table: the queue of its datagrams, and its task (the
/// open, the sends, and, through an [`Abort`] guard, the task of its
/// answers).
struct Flow {
    queue: mpsc::Sender<Vec<u8>>,
    task: tokio::task::AbortHandle,
    /// The time of the last datagram, in ms since the start of the state.
    last: Arc<AtomicU64>,
    /// The place in the share of the source. It ends with this entry.
    _place: Held,
    _open: Open,
}

/// One flow in the count `udp_open`.
struct Open(Arc<super::GuestStats>);

impl Open {
    fn new(stats: &Arc<super::GuestStats>) -> Open {
        stats.udp_open.fetch_add(1, Ordering::Relaxed);
        Open(stats.clone())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.udp_open.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The time until a flow with its last datagram at `last` ends.
fn rest(now: u64, last: u64) -> Duration {
    IDLE.saturating_sub(Duration::from_millis(now.saturating_sub(last)))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The first datagram of a new flow with its admission id: the pump gives
/// it to the task of its port beside the stack, so that the id goes with
/// the datagram that it names (`State::admitted`).
pub struct First {
    pub from: SocketAddr,
    pub to: SocketAddr,
    pub data: Vec<u8>,
    pub admission: u64,
}

/// The first datagrams that wait for the task of one port.
const FIRST_QUEUE: usize = 64;

/// The end of the open of the socket of a new flow: the refusal, if the
/// router refuses the flow ([`super::icmp`] sends its error).
pub struct Done {
    pub key: Key,
    /// The admission of the first datagram of the flow; 0 for none. The
    /// pump matches its quote by it.
    pub admission: u64,
    pub refused: Option<(Refusal, Failure)>,
}

/// The ends of opens that wait for the pump; one more is dropped (no error).
const DONE_QUEUE: usize = 256;

/// A datagram for the guest.
struct Reply {
    data: Vec<u8>,
    guest: SocketAddr,
    source: IpAddr,
}

struct Port {
    task: tokio::task::JoinHandle<()>,
    /// The first datagrams of new flows, with their admission ids.
    firsts: mpsc::Sender<First>,
    /// The time of the last datagram, in ms since `epoch`.
    last: Arc<AtomicU64>,
}

/// The UDP work of one peer of the wire.
pub struct State {
    ports: HashMap<u16, Port>,
    flows: Flows,
    epoch: Instant,
    done_tx: mpsc::Sender<Done>,
    pub(super) done: mpsc::Receiver<Done>,
    /// The places of the flows in the share of their source: a pool of this
    /// peer alone (made at the first port).
    pool: Option<Arc<Shares>>,
    /// False from the drop of this state: no task of it gives a datagram to
    /// the stack after that.
    live: Arc<AtomicBool>,
    /// The check of the writer for replies of an old peer, and the number
    /// of this peer there.
    gate: Arc<Gate>,
    peer: u64,
    /// The port tasks of the old peer, aborted: a port binds again only
    /// after the old task of that port ended (its socket of the stack holds
    /// the port until then).
    previous: HashMap<u16, tokio::task::JoinHandle<()>>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> State {
        let (done_tx, done) = mpsc::channel(DONE_QUEUE);
        State {
            ports: HashMap::new(),
            flows: Arc::new(Mutex::new(FlowTable {
                open: true,
                map: HashMap::new(),
                none_until: 0,
            })),
            epoch: Instant::now(),
            done_tx,
            done,
            pool: None,
            live: Arc::new(AtomicBool::new(true)),
            gate: Arc::new(Gate::default()),
            peer: 0,
            previous: HashMap::new(),
        }
    }

    /// The state of a new peer after this one: all new, except the gate of
    /// the writer, which now drops the replies of the flows of this state.
    /// The aborted port tasks of this state go to the new one, so that a
    /// port of the new peer binds after the old task of that port ended:
    /// its own ports, and each older port task that still runs.
    pub(super) fn successor(&mut self) -> State {
        let keys: Vec<Key> = lock(&self.flows).map.keys().copied().collect();
        let peer = self.gate.stale(keys);
        self.live.store(false, Ordering::Relaxed);
        let mut previous: HashMap<u16, tokio::task::JoinHandle<()>> = self
            .previous
            .drain()
            .filter(|(_, task)| !task.is_finished())
            .collect();
        for (number, port) in self.ports.drain() {
            port.task.abort();
            previous.insert(number, port.task);
        }
        let mut next = State::new();
        next.gate = self.gate.clone();
        next.peer = peer;
        next.previous = previous;
        next
    }

    /// The gate of the writer ([`Gate::passes`]).
    pub(super) fn gate(&self) -> Arc<Gate> {
        self.gate.clone()
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// Give the admitted first datagram of a new flow to the task of its
    /// port, with its id. False when the port has no task or no room: the
    /// caller sends the datagram through the stack with no id.
    pub(super) fn admitted(&mut self, port: u16, first: First) -> Result<(), First> {
        match self.ports.get(&port) {
            Some(open) => open.firsts.try_send(first).map_err(|e| match e {
                mpsc::error::TrySendError::Full(first)
                | mpsc::error::TrySendError::Closed(first) => first,
            }),
            None => Err(first),
        }
    }

    /// The address that each open flow goes to.
    pub(super) fn targets(&self) -> Vec<std::net::Ipv4Addr> {
        let table = lock(&self.flows);
        let ips = table.map.keys().filter_map(|(_, dst)| match dst.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        });
        ips.collect()
    }

    /// True when the flow of `guest` to `dst` is open.
    pub(super) fn has_flow(&self, guest: SocketAddr, dst: SocketAddr) -> bool {
        lock(&self.flows).map.contains_key(&(guest, dst))
    }
}

impl Drop for State {
    /// The end of the UDP work of a peer, at once: no task of it gives a
    /// datagram to the stack, no port registers a flow, and each port, open,
    /// send and task of answers is aborted at its next wait. The places of
    /// the flows go with the pool of this state.
    fn drop(&mut self) {
        self.live.store(false, Ordering::Relaxed);
        let flows: Vec<Flow> = {
            let mut table = lock(&self.flows);
            table.open = false;
            table.map.drain().map(|(_, flow)| flow).collect()
        };
        for flow in &flows {
            flow.task.abort();
        }
        for port in self.ports.values() {
            port.task.abort();
        }
        for task in self.previous.values() {
            task.abort();
        }
    }
}

impl Pump {
    /// Make sure that a socket takes the datagrams for `port`. False when
    /// the datagram cannot go on.
    pub(super) async fn ensure_udp(&mut self, port: u16) -> bool {
        let stats = self.guest.stats.clone();
        if let Some(open) = self.udp.ports.get(&port) {
            open.last.store(self.udp.now_ms(), Ordering::Relaxed);
            return true;
        }
        if self.udp.ports.len() >= MAX_PORTS {
            stats.add(&stats.udp_refused);
            return false;
        }
        // The old peer's task of this port was aborted: its end frees the
        // port (and sends what its socket queued, which the writer drops).
        if let Some(old) = self.udp.previous.remove(&port) {
            let _ = old.await;
        }
        let socket = match self.stack.bind_udp_any(port).await {
            Ok(socket) => socket,
            Err(e) => {
                tracing::debug!("no UDP socket for port {port}: {e}");
                stats.add(&stats.dropped);
                return false;
            }
        };
        let limits = self.guest.shares.limits();
        let pool = self
            .udp
            .pool
            .get_or_insert_with(|| Shares::new(Arc::new(BySource), limits))
            .clone();
        let (replies, inbox) = mpsc::channel(REPLY_QUEUE);
        let (firsts, first_rx) = mpsc::channel(FIRST_QUEUE);
        let last = Arc::new(AtomicU64::new(self.udp.now_ms()));
        let ctx = Ctx {
            guest: self.guest.clone(),
            policy: self.policy.clone(),
            flows: self.udp.flows.clone(),
            replies: replies.clone(),
            epoch: self.udp.epoch,
            done: self.udp.done_tx.clone(),
            pool,
            live: self.udp.live.clone(),
            gate: self.udp.gate.clone(),
            peer: self.udp.peer,
        };
        let task = tokio::spawn(port_task(socket, inbox, first_rx, ctx, last.clone(), port));
        self.udp.ports.insert(port, Port { task, firsts, last });
        true
    }

    /// Close the socket of each port with no flow and no datagram for
    /// [`IDLE`].
    pub(super) fn udp_housekeeping(&mut self) {
        if self.udp.ports.is_empty() {
            return;
        }
        let now = self.udp.now_ms();
        let used: std::collections::HashSet<u16> = lock(&self.udp.flows)
            .map
            .keys()
            .map(|(_, dst)| dst.port())
            .collect();
        self.udp.ports.retain(|port, open| {
            let idle =
                now.saturating_sub(open.last.load(Ordering::Relaxed)) >= IDLE.as_millis() as u64;
            let keep = (*port == 53 && self.policy.fake_dns()) || used.contains(port) || !idle;
            if !keep {
                open.task.abort();
            }
            keep
        });
    }
}

/// What the tasks of a port and of its flows share.
#[derive(Clone)]
struct Ctx {
    guest: Arc<RouterGuest>,
    policy: Arc<Policy>,
    flows: Flows,
    replies: mpsc::Sender<Reply>,
    epoch: Instant,
    done: mpsc::Sender<Done>,
    pool: Arc<Shares>,
    live: Arc<AtomicBool>,
    gate: Arc<Gate>,
    peer: u64,
}

impl Ctx {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }
}

/// Read the socket of `port` at once, and send the replies of its flows.
/// An admitted first datagram ([`First`]) comes first: the pump gave it
/// before any later datagram of its flow reached the stack.
async fn port_task(
    mut socket: UdpSocket,
    mut inbox: mpsc::Receiver<Reply>,
    mut firsts: mpsc::Receiver<First>,
    ctx: Ctx,
    last: Arc<AtomicU64>,
    port: u16,
) {
    #[cfg(debug_assertions)]
    if port == 53 && ctx.policy.fake_dns() {
        crate::router::alive::stall_for_test("dns").await;
    }
    let mut buf = vec![0u8; 65536];
    loop {
        tokio::select! {
            biased;
            reply = ctx.guest.life.dns.next(), if port == 53 && ctx.policy.fake_dns() => {
                let _ = reply.send(dns_question(&ctx.policy));
            }
            Some(first) = firsts.recv() => {
                last.store(ctx.now_ms(), Ordering::Relaxed);
                deliver(&ctx, first.from, first.to, first.data, first.admission);
            }
            got = socket.recv_from_to(&mut buf) => {
                let Ok((n, from, to)) = got else { return };
                last.store(ctx.now_ms(), Ordering::Relaxed);
                deliver(&ctx, from, to, buf[..n].to_vec(), 0);
            }
            Some(reply) = inbox.recv() => {
                // The peer of this state left: nothing more goes to the
                // stack.
                if !ctx.live() {
                    return;
                }
                last.store(ctx.now_ms(), Ordering::Relaxed);
                let stats = &ctx.guest.stats;
                if reply.data.len() > socket.max_datagram(reply.guest.ip()) {
                    stats.add(&stats.udp_oversize);
                    continue;
                }
                match socket.send_to_from(&reply.data, reply.guest, reply.source).await {
                    Ok(_) => stats.add(&stats.udp_down),
                    Err(e) => tracing::debug!("a datagram to the guest: {e}"),
                }
            }
        }
    }
}

fn dns_question(policy: &Policy) -> anyhow::Result<String> {
    use podnet_netns::dns;
    let query = dns::build_query(1027, "alive.invalid", 16)?;
    let answer = policy
        .answer(&query)
        .ok_or_else(|| anyhow::anyhow!("no DNS answer"))?;
    anyhow::ensure!(
        answer.len() >= 12 && answer[..2] == query[..2] && answer[2] & 128 != 0,
        "invalid DNS answer"
    );
    anyhow::ensure!(
        matches!(answer[3] & 15, dns::RCODE_NOERROR | dns::RCODE_NXDOMAIN),
        "the guest DNS refused a local query"
    );
    dns::parse_answers(&answer)?;
    Ok("answered".into())
}

/// Give a datagram of the guest to its flow. The flow is made when it is
/// new; it takes `admission` (0 for none) only when this datagram makes
/// it. This function never waits.
fn deliver(ctx: &Ctx, from: SocketAddr, to: SocketAddr, data: Vec<u8>, admission: u64) {
    let stats = &ctx.guest.stats;
    // The fake-IP DNS takes each datagram to port 53 (T-634): the answer
    // comes from the address that the guest asked.
    if to.port() == 53 && ctx.policy.fake_dns() {
        let Some(answer) = ctx.policy.answer(&data) else {
            stats.add(&stats.dropped);
            return;
        };
        ctx.gate.answered((from, to), ctx.peer);
        let reply = Reply {
            data: answer,
            guest: from,
            source: to.ip(),
        };
        if ctx.replies.try_send(reply).is_err() {
            stats.add(&stats.udp_queue_dropped);
        }
        return;
    }
    let key = (from, to);
    let mut table = lock(&ctx.flows);
    // The peer of this port left: no new flow, no datagram.
    if !table.open {
        return;
    }
    if let Some(flow) = table.map.get(&key) {
        match flow.queue.try_send(data) {
            Ok(()) => return,
            Err(mpsc::error::TrySendError::Full(_)) => {
                stats.add(&stats.udp_queue_dropped);
                return;
            }
            // The flow ended: make it again below.
            Err(mpsc::error::TrySendError::Closed(returned)) => {
                table.map.remove(&key);
                return deliver_new(ctx, &mut table, key, returned, admission);
            }
        }
    }
    deliver_new(ctx, &mut table, key, data, admission);
}

fn deliver_new(ctx: &Ctx, table: &mut FlowTable, key: Key, data: Vec<u8>, admission: u64) {
    let stats = &ctx.guest.stats;
    // A flow that is not made ends its admission: the pump drops the quote
    // of that admission (and of no other one).
    let not_made = || {
        let _ = ctx.done.try_send(Done {
            key,
            admission,
            refused: None,
        });
    };
    let limit = ctx.guest.shares.limits().udp;
    if table.map.len() >= limit {
        table.make_room(ctx.now_ms());
    }
    if table.map.len() >= limit {
        stats.add(&stats.udp_refused);
        return not_made();
    }
    let IpAddr::V4(src) = key.0.ip() else {
        stats.add(&stats.dropped);
        return not_made();
    };
    // One source group cannot take the flows of the others (T-345).
    let Some(place) = ctx.pool.take(src, Kind::Udp, stats) else {
        return not_made();
    };
    // Replies of this flow are of this peer.
    ctx.gate.renewed(&key, ctx.peer);
    let (queue, inbox) = mpsc::channel(QUEUE);
    let _ = queue.try_send(data);
    let last = Arc::new(AtomicU64::new(ctx.now_ms()));
    let work = flow(ctx.clone(), key, admission, inbox, last.clone());
    let flow = Flow {
        queue,
        task: tokio::spawn(work).abort_handle(),
        last,
        _place: place,
        _open: Open::new(stats),
    };
    table.map.insert(key, flow);
}

/// The socket of a flow to `dst`, and the address that its datagrams go
/// to: the policy first (T-634), with the decision of the pump
/// ([`decide`]), asked again. A fake address goes out as its name
/// (T-887): the way resolves it
/// ([`crate::network::Dial::datagrams_to`]; a way that resolves on this
/// host does it under the [`Guard`] of the flow, as for TCP), the policy
/// checks each address that the way gives, and the flow takes the first
/// one. The open of an address and of a name has the same limit
/// ([`bounded`]). A refusal of a policy by the way ([`Class::Policy`]) is a
/// refusal too; each other failure is for now.
async fn open(
    guest: &RouterGuest,
    policy: &Arc<Policy>,
    dst: SocketAddr,
) -> Result<(Arc<dyn Datagrams>, SocketAddr), (Failure, Option<Refusal>)> {
    let (way, target) = decide(guest, policy, dst).map_err(|(e, refusal)| (e, Some(refusal)))?;
    let limit = guest.open_limit();
    let dial = guest.ledger.owned(way.dial.clone());
    let Target::Name { host, .. } = &target else {
        let socket = bounded(&target, limit, dial.datagrams()).await?;
        return Ok((socket, dst));
    };
    let guard = Guard {
        policy: policy.clone(),
        resolve: guest.resolver(),
    };
    let route = policy.absent.route(&guest.layers, &target, &way.dial);
    let work = guard.clone().scope(dial.datagrams_to(&target));
    let (socket, addrs) = bounded(&target, limit, work)
        .await
        .inspect_err(|(e, _)| policy.absent.failed(route, e))?;
    match guard.checked(host, addrs).map_err(refused)?.first() {
        Some(far) => Ok((socket, *far)),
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

/// One flow: send its datagrams out, and bring the answers of `dst` back.
/// The drop of the state of its peer aborts it at its next wait (an open,
/// a send, a receive), and its [`Abort`] guard aborts the task of its
/// answers; its place goes with its entry in the table.
async fn flow(
    ctx: Ctx,
    key: Key,
    admission: u64,
    mut inbox: mpsc::Receiver<Vec<u8>>,
    last: Arc<AtomicU64>,
) {
    let (guest, dst) = key;
    let stats = ctx.guest.stats.clone();
    // The flow opens again when its socket ends: an optional network that
    // comes up can end the socket on its fallback.
    let opened = crate::router::optional::moves(open(&ctx.guest, &ctx.policy, dst)).await;
    let refused = match &opened {
        Err((e, Some(refusal))) => Some((*refusal, Failure::new(e.stage, e.class, e.text()))),
        _ => None,
    };
    let _ = ctx.done.try_send(Done {
        key,
        admission,
        refused,
    });
    match opened {
        Err((e, _)) => {
            tracing::debug!("UDP flow {guest} to {dst}: {e}");
            let end = tokio::time::Instant::now() + FAIL_HOLD;
            while let Ok(Some(_)) = tokio::time::timeout_at(end, inbox.recv()).await {
                stats.add(&stats.udp_refused);
            }
        }
        Ok((socket, far)) => {
            // A flow counts when its socket opens: a refused flow is none.
            stats.add(&stats.udp_flows);
            last.store(ctx.now_ms(), Ordering::Relaxed);
            let mut down = Abort(tokio::spawn(answers(
                ctx.clone(),
                socket.clone(),
                (guest, dst),
                far,
                last.clone(),
            )));
            loop {
                // An answer counts too: the wait goes on from the last one.
                let idle = rest(ctx.now_ms(), last.load(Ordering::Relaxed));
                let got = tokio::select! {
                    biased;
                    // The answers end when the socket is lost (its network
                    // went down): the next datagram opens a new flow, on the
                    // way of now.
                    _ = &mut down.0 => break,
                    got = tokio::time::timeout(idle, inbox.recv()) => got,
                };
                match got {
                    Ok(Some(_)) if !ctx.live() => break,
                    Ok(Some(data)) => {
                        last.store(ctx.now_ms(), Ordering::Relaxed);
                        // egress-exempt: `decide` approved this destination before
                        // `open`, and `open` checked the address of a name
                        let send = send_to(&*socket, &data, far);
                        match tokio::time::timeout(SEND_LIMIT, send).await {
                            Ok(Ok(())) => stats.add(&stats.udp_up),
                            Ok(Err(e)) => tracing::debug!("UDP flow {guest} to {dst}: {e}"),
                            Err(_) => {
                                stats.add(&stats.dropped);
                                tracing::debug!(
                                    "UDP flow {guest} to {dst}: no send in {SEND_LIMIT:?}; the flow ends"
                                );
                                break;
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        if rest(ctx.now_ms(), last.load(Ordering::Relaxed)).is_zero() {
                            break;
                        }
                    }
                }
            }
        }
    }
    // Only the entry of this task: a newer flow of the same addresses stays.
    {
        let mut table = lock(&ctx.flows);
        let mine = tokio::task::try_id();
        if table
            .map
            .get(&key)
            .is_some_and(|f| Some(f.task.id()) == mine)
        {
            table.map.remove(&key);
        }
    }
}

/// The datagrams that come back from `far`, for the guest of the flow
/// `(guest, dst)`: each comes from `dst`, the address that the guest sent
/// to (the fake address of a name). An answer from another address is
/// dropped.
async fn answers(
    ctx: Ctx,
    socket: Arc<dyn Datagrams>,
    (guest, dst): Key,
    far: SocketAddr,
    last: Arc<AtomicU64>,
) {
    let stats = ctx.guest.stats.clone();
    let mut buf = vec![0u8; 65536];
    while let Ok((n, from)) = recv_from(&*socket, &mut buf).await {
        if from != far {
            stats.add(&stats.dropped);
            continue;
        }
        if !ctx.live() {
            return;
        }
        last.store(ctx.now_ms(), Ordering::Relaxed);
        let reply = Reply {
            data: buf[..n].to_vec(),
            guest,
            source: dst.ip(),
        };
        if ctx.replies.try_send(reply).is_err() {
            stats.add(&stats.udp_queue_dropped);
        }
    }
}
