//! The published ports of a guest (`publish`): TCP or UDP listeners of the
//! host whose flows the router opens into the guest, from its own address
//! (the gateway of the guest net). This is the `-t` / `-u` forward of passt
//! and the `hostfwd` of QEMU's user network: the way from the host to the
//! sshd or tailscaled of a VM that has the router as its only network.
//!
//! ```yaml
//! guests:
//!   - wire: unix-eth:/run/g.sock
//!     net: 192.168.127.0/24
//!     via: warp
//!     publish:
//!       - 127.0.0.1:2022=192.168.127.2:22
//!       - udp:127.0.0.1:41641=192.168.127.2:41641
//! ```
//!
//! * The listener binds before the router is ready ([`super::life`]) and
//!   stays open while peers come and go. With no peer on the wire, a TCP
//!   connection waits in the listen queue of the kernel; when a peer comes,
//!   the router opens its flow on the stack of the wire at once. A datagram
//!   with no peer is dropped and counted.
//! * When a peer leaves, its published TCP flows end: no byte of them goes
//!   to the next peer. Each connection and each datagram that waits in the
//!   router carries the number of the peer session that was current
//!   before its accept or its receive began; one of an older session goes
//!   nowhere. A TCP connection that waits in the listen queue of the kernel
//!   at a change goes to the next peer, as the connections that wait for
//!   the first peer. The UDP mappings of the old peer end, and the
//!   datagrams that wait in the kernel at a change of the peer (a peer that
//!   comes, goes, or takes the place of another) are dropped and counted.
//! * The packets of the guest for such a flow (from the published address
//!   and port to the gateway, at the port that the stack took) go to the
//!   stack. The screen drops each other packet to the gateway as before.
//! * A TCP flow keeps its tuple open for 60 s after it ends, so that the
//!   last FIN and ACK of the guest reach the stack.
//! * UDP: each listener, client and guest address has a mapping: a UDP
//!   socket of the stack at a port that the stack takes. The answers of the
//!   guest address go back from the same listener to the client. A mapping
//!   ends after 120 s with no datagram. At most 256 mappings and 4 MiB of
//!   queued datagrams for each guest; a datagram over the limit is dropped
//!   and counted. A datagram of the guest goes in one packet of the wire:
//!   the screen drops the fragments of a longer one.

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Result};
use podnet_netns::door::tail;
use podnet_netns::flows::Flows;
use tokio::sync::mpsc;

use super::pump::{Abort, Pump};
use super::{publish_tcp, GuestNet};

/// The time that the tuple of an ended TCP flow stays open.
const LINGER: Duration = Duration::from_secs(60);
/// The time with no datagram that ends a UDP mapping.
pub(super) const UDP_IDLE: Duration = Duration::from_secs(120);
/// The most UDP mappings of a guest.
pub(super) const MAX_UDP_FLOWS: usize = 256;
/// The datagrams that wait for one UDP mapping.
const UDP_QUEUE: usize = 64;
/// The most bytes of datagrams that wait for the guest, of each mapping.
pub(super) const UDP_QUEUED_BYTES: usize = 4 * 1024 * 1024;

/// Transport protocol of a `publish` entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Proto {
    #[default]
    Tcp,
    Udp,
}

/// One entry of `publish`: `[tcp:|udp:]HOST:PORT=A.B.C.D:PORT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Publish {
    /// TCP (default) or UDP.
    pub proto: Proto,
    /// The host address that the router listens on.
    pub listen: SocketAddr,
    /// The address and the port in the guest.
    pub to: SocketAddrV4,
}

impl FromStr for Publish {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let bad = || anyhow::anyhow!("{text:?}: give [tcp:|udp:]HOST:PORT=A.B.C.D:PORT");
        let (proto, rest) = if let Some(rest) = text.strip_prefix("udp:") {
            (Proto::Udp, rest)
        } else if let Some(rest) = text.strip_prefix("tcp:") {
            (Proto::Tcp, rest)
        } else {
            (Proto::Tcp, text)
        };
        let (listen, to) = rest.split_once('=').ok_or_else(bad)?;
        let listen: SocketAddr = listen.parse().map_err(|_| bad())?;
        let to: SocketAddrV4 = to.parse().map_err(|_| bad())?;
        if to.port() == 0 {
            return Err(bad());
        }
        Ok(Publish { proto, listen, to })
    }
}

/// Check the `publish` entries of a guest of the net `net`.
pub fn parse(what: &str, entries: &[String], net: GuestNet) -> Result<Vec<Publish>> {
    let mut out: Vec<Publish> = Vec::new();
    for (i, text) in entries.iter().enumerate() {
        let entry: Publish = text
            .parse()
            .map_err(|e| anyhow::anyhow!("{what}.publish[{i}]: {e}"))?;
        let ip = *entry.to.ip();
        if !net.contains(ip) || ip == net.gateway() {
            bail!("{what}.publish[{i}]: {ip} is not a guest address of the net");
        }
        // A UDP answer goes from the address that the listener binds: a
        // wildcard address could answer from another address of the host.
        if entry.proto == Proto::Udp
            && (entry.listen.ip().is_unspecified() || entry.listen.port() == 0)
        {
            bail!(
                "{what}.publish[{i}]: a UDP entry needs an address and a port of the host, not {}",
                entry.listen
            );
        }
        if out
            .iter()
            .any(|p| p.proto == entry.proto && p.listen == entry.listen)
        {
            bail!("{what}.publish[{i}]: {} is published twice", entry.listen);
        }
        out.push(entry);
    }
    Ok(out)
}

/// The tuple of a published flow: IP protocol (6=TCP, 17=UDP), the guest
/// address, the guest port and the port of the gateway.
pub(super) type Tuple = (u8, Ipv4Addr, u16, u16);

/// A datagram of a client to a published UDP port. Its bytes count in the
/// budget of the guest until it goes into the guest or is dropped.
pub(super) struct UdpPacket {
    pub(super) host: Arc<tokio::net::UdpSocket>,
    /// The address of the listener: the identity of the published port.
    pub(super) listen: SocketAddr,
    pub(super) client: SocketAddr,
    pub(super) to: SocketAddrV4,
    pub(super) data: Queued,
    /// The peer session that took it.
    pub(super) gen: u64,
}

/// A connection to a published TCP port, the guest address, and the peer
/// session that took it.
pub(super) type Accepted = (tokio::net::TcpStream, SocketAddrV4, u64);

/// The connections that wait for the pump: the others wait in the listen
/// queue of the kernel.
const ACCEPT_QUEUE: usize = 64;

/// The bytes of a datagram that waits, held in the budget `queued`.
pub(super) struct Queued {
    pub(super) data: Vec<u8>,
    queued: Arc<AtomicUsize>,
}

impl Queued {
    /// The bytes of `data` in the budget, or None when it is full.
    fn take(data: &[u8], queued: &Arc<AtomicUsize>) -> Option<Queued> {
        let len = data.len();
        queued
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                (used + len <= UDP_QUEUED_BYTES).then_some(used + len)
            })
            .ok()?;
        Some(Queued {
            data: data.to_vec(),
            queued: queued.clone(),
        })
    }
}

impl Drop for Queued {
    fn drop(&mut self) {
        self.queued.fetch_sub(self.data.len(), Ordering::AcqRel);
    }
}

/// The key of a UDP mapping: the listener, the client and the guest address.
type UdpKey = (SocketAddr, SocketAddr, SocketAddrV4);

/// One UDP mapping: the queue of its datagrams and its task.
struct UdpFlow {
    tx: mpsc::Sender<Queued>,
    /// The number of the mapping: the cleanup of an old mapping does not
    /// remove a new one with the same key.
    id: u64,
    _task: Abort,
}

/// The number of the next UDP mapping.
static NEXT_FLOW: AtomicU64 = AtomicU64::new(0);

/// The datagrams that went nowhere, by cause.
#[derive(Default)]
pub struct UdpDrops {
    /// The budget of queued bytes of the guest was full.
    pub budget: AtomicU64,
    /// The guest had `MAX_UDP_FLOWS` mappings.
    pub mappings: AtomicU64,
    /// The queue of a mapping was full, or the stack took no socket.
    pub queue: AtomicU64,
    /// A datagram of the stack socket came from another address.
    pub peer: AtomicU64,
}

/// The published flows of a pump.
pub struct State {
    pub(super) rx: mpsc::Receiver<Accepted>,
    tx: mpsc::Sender<Accepted>,
    pub(super) udp_rx: mpsc::Receiver<UdpPacket>,
    udp_tx: mpsc::Sender<UdpPacket>,
    tuples: Arc<Mutex<HashSet<Tuple>>>,
    udp_flows: Arc<Mutex<HashMap<UdpKey, UdpFlow>>>,
    udp_queued: Arc<AtomicUsize>,
    pub(super) udp_drops: Arc<UdpDrops>,
    listeners: Vec<Abort>,
    /// The published TCP flows; a silent one ends for a new one at the limit.
    pub(super) flows: Arc<Flows<Tuple>>,
    /// The places of the clients whose guest forgot the flow.
    tails: Arc<tokio::sync::Semaphore>,
    /// The number of the peer session: a change ends the published TCP
    /// flows of the peer before it.
    session: tokio::sync::watch::Sender<u64>,
    /// The tuples of the published TCP flows of the peers that left.
    pub(super) departed: Departed,
}

/// The tuples of the flows of a peer that left: no packet of them goes to
/// the next peer, and no packet of the next peer reaches them.
pub(super) type Departed = Arc<Mutex<HashSet<Tuple>>>;

/// Whether `packet` of the stack belongs to a flow of `departed`: TCP from
/// the gateway to the guest address and port of the tuple.
pub(super) fn of_departed(departed: &Departed, packet: &[u8]) -> bool {
    if packet.len() < 24 || packet[0] >> 4 != 4 || packet[9] != 6 {
        return false;
    }
    let set = departed.lock().unwrap_or_else(|e| e.into_inner());
    if set.is_empty() {
        return false;
    }
    let ihl = usize::from(packet[0] & 0x0f) * 4;
    if packet.len() < ihl + 4 {
        return false;
    }
    let dst = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
    let sport = u16::from_be_bytes([packet[ihl], packet[ihl + 1]]);
    let dport = u16::from_be_bytes([packet[ihl + 2], packet[ihl + 3]]);
    set.contains(&(6, dst, dport, sport))
}

/// The end of the pump ends each UDP mapping: a mapping holds the map in
/// its cleanup, so the map does not drop by itself.
impl Drop for State {
    fn drop(&mut self) {
        let flows = std::mem::take(&mut *self.udp_flows.lock().unwrap_or_else(|e| e.into_inner()));
        drop(flows);
    }
}

impl State {
    /// The state of the guest at `wire` (the name in a log line).
    pub fn new(wire: &str) -> State {
        let (tx, rx) = mpsc::channel(ACCEPT_QUEUE);
        let (udp_tx, udp_rx) = mpsc::channel(256);
        State {
            rx,
            tx,
            udp_rx,
            udp_tx,
            tuples: Arc::new(Mutex::new(HashSet::new())),
            udp_flows: Arc::new(Mutex::new(HashMap::new())),
            udp_queued: Arc::new(AtomicUsize::new(0)),
            udp_drops: Arc::new(UdpDrops::default()),
            listeners: Vec::new(),
            flows: Flows::new(format!("the published ports of the guest {wire}")),
            tails: Arc::new(tokio::sync::Semaphore::new(tail::MOST)),
            session: tokio::sync::watch::Sender::new(0),
            departed: Arc::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<Tuple>> {
        self.tuples.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The number of the peer session now.
    pub(super) fn generation(&self) -> u64 {
        *self.session.borrow()
    }
}

impl Pump {
    /// Serve the listeners of `publish`: the ones that the start bound, or
    /// new ones (a guest of `add-guest`, a test). Once for each pump.
    pub(super) async fn bind_published(&mut self) -> Result<()> {
        if !self.publish.listeners.is_empty() {
            return Ok(());
        }
        let bound = match self.guest.life.take() {
            Some(bound) => bound,
            None => {
                let bound = super::life::bind_all(&self.guest.publish).map_err(|(entry, e)| {
                    anyhow::anyhow!("publish {}: {e}", super::life::shown(&entry))
                })?;
                self.guest.life.listening(&bound);
                bound
            }
        };
        for one in bound {
            let entry = one.entry;
            let mut attached = self.guest.life.attached();
            let mut session = self.publish.session.subscribe();
            let token = self.guest.life.token();
            match one.socket {
                super::life::Socket::Tcp(listener) => {
                    listener.set_nonblocking(true)?;
                    let listener = tokio::net::TcpListener::from_std(listener)?;
                    let tx = self.publish.tx.clone();
                    let task = tokio::spawn(async move {
                        let _token = token;
                        loop {
                            // With no peer, a connection waits in the
                            // listen queue of the kernel.
                            if attached.wait_for(|on| *on).await.is_err() {
                                return;
                            }
                            // The session before the accept: a connection
                            // of an older session goes nowhere.
                            let gen = *session.borrow_and_update();
                            let got = tokio::select! {
                                got = listener.accept() => got,
                                _ = attached.wait_for(|on| !*on) => continue,
                                _ = session.changed() => continue,
                            };
                            match got {
                                Ok((stream, _)) => {
                                    if tx.send((stream, entry.to, gen)).await.is_err() {
                                        return;
                                    }
                                }
                                Err(e) => {
                                    tracing::debug!("publish {}: {e}", entry.listen);
                                    tokio::time::sleep(Duration::from_millis(100)).await;
                                }
                            }
                        }
                    });
                    self.publish.listeners.push(Abort(task));
                }
                super::life::Socket::Udp(socket) => {
                    socket.set_nonblocking(true)?;
                    let socket = Arc::new(tokio::net::UdpSocket::from_std(socket)?);
                    let tx = self.publish.udp_tx.clone();
                    let (queued, drops) = (
                        self.publish.udp_queued.clone(),
                        self.publish.udp_drops.clone(),
                    );
                    let stats = self.guest.stats.clone();
                    let task = tokio::spawn(async move {
                        let _token = token;
                        let mut buf = vec![0u8; 65536];
                        let mut on = *attached.borrow_and_update();
                        let drain = |buf: &mut [u8]| {
                            while socket.try_recv_from(buf).is_ok() {
                                stats.add(&stats.publish_udp_no_peer);
                            }
                        };
                        let mut seen = *session.borrow_and_update();
                        loop {
                            // The session before the receive. A new session
                            // drains the socket before the receive takes its
                            // number: no datagram of the old peer gets it.
                            let gen = *session.borrow_and_update();
                            if gen != seen {
                                drain(&mut buf);
                                seen = gen;
                            }
                            let got = tokio::select! {
                                changed = attached.changed() => {
                                    if changed.is_err() {
                                        return;
                                    }
                                    let now = *attached.borrow_and_update();
                                    if now && !on {
                                        // The datagrams that came with no
                                        // peer go: none reaches the new one.
                                        drain(&mut buf);
                                    }
                                    on = now;
                                    continue;
                                }
                                changed = session.changed() => {
                                    if changed.is_err() {
                                        return;
                                    }
                                    // A new peer session (also a peer that
                                    // takes the place of another): the top
                                    // of the loop drains the old datagrams.
                                    continue;
                                }
                                got = socket.recv_from(&mut buf) => got,
                            };
                            match got {
                                Ok(_) if !on => {
                                    stats.add(&stats.publish_udp_no_peer);
                                }
                                Ok((n, client)) => {
                                    // The budget first: a full budget copies nothing.
                                    let Some(data) = Queued::take(&buf[..n], &queued) else {
                                        drops.budget.fetch_add(1, Ordering::Relaxed);
                                        continue;
                                    };
                                    let pkt = UdpPacket {
                                        host: socket.clone(),
                                        listen: entry.listen,
                                        client,
                                        to: entry.to,
                                        data,
                                        gen,
                                    };
                                    if tx.try_send(pkt).is_err() {
                                        drops.queue.fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                                Err(e) => {
                                    tracing::debug!("publish udp:{}: {e}", entry.listen);
                                    tokio::time::sleep(Duration::from_millis(100)).await;
                                }
                            }
                        }
                    });
                    self.publish.listeners.push(Abort(task));
                }
            }
        }
        Ok(())
    }

    /// The peer left: its published TCP flows end, and their tuples stay
    /// closed to the next peer until they go.
    pub(super) fn depart(&mut self) {
        let tcp: Vec<Tuple> = self
            .publish
            .lock()
            .iter()
            .filter(|t| t.0 == 6)
            .copied()
            .collect();
        self.publish
            .departed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(tcp);
        self.publish.session.send_modify(|n| *n += 1);
        // The UDP mappings of the old peer end (out of the lock: each one
        // takes it in its cleanup).
        let flows = std::mem::take(
            &mut *self
                .publish
                .udp_flows
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        drop(flows);
    }

    /// A connection to a published TCP port: open its flow into the guest.
    /// The published flows have the limit of the flows of the guest, beside
    /// them.
    pub(super) async fn published(&mut self, host: tokio::net::TcpStream, to: SocketAddrV4) {
        let (flows, stats) = (self.publish.flows.clone(), self.guest.stats.clone());
        if flows.len() >= self.guest.shares.limits().tcp {
            if !flows.make_room(None) {
                flows.full.refuse();
                stats.add(&stats.publish_refused);
                return;
            }
            stats.add(&stats.tcp_ended_for_new);
        }
        let stream = match self.stack.connect(SocketAddr::V4(to)).await {
            Ok(stream) => stream,
            Err(e) => {
                tracing::debug!("publish to {to}: {e}");
                stats.add(&stats.publish_refused);
                return;
            }
        };
        let tuple = (6u8, *to.ip(), to.port(), stream.local_addr().port());
        self.publish.lock().insert(tuple);
        let tuples = self.publish.tuples.clone();
        let departed = self.publish.departed.clone();
        let mut session = self.publish.session.subscribe();
        let flow = flows.open(tuple, 0);
        let count = publish_tcp::Count::waits(stats);
        let linger = self.guest.alive().linger;
        let tails = self.publish.tails.clone();
        tokio::spawn(async move {
            // The flow ends when its peer leaves (a new session).
            // Its client did not get all: the end of the flow resets it.
            {
                let carried = publish_tcp::carry(host, stream, &flow, count, linger, &tails);
                tokio::pin!(carried);
                tokio::select! {
                    () = &mut carried => {}
                    _ = session.changed() => {
                        flow.entry.end();
                        carried.await;
                    }
                }
            }
            drop(flow);
            tokio::time::sleep(LINGER).await;
            tuples
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&tuple);
            departed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&tuple);
        });
    }

    /// A datagram to a published UDP port: into the guest, through the
    /// mapping of its listener, client and guest address; a new mapping
    /// takes a UDP socket of the stack.
    pub(super) async fn published_udp(&mut self, mut pkt: UdpPacket) {
        if pkt.gen != self.publish.generation() {
            // A datagram that an older peer session took.
            self.publish.udp_drops.peer.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let key = (pkt.listen, pkt.client, pkt.to);
        let flows = self.publish.udp_flows.clone();
        let drops = self.publish.udp_drops.clone();
        {
            let mut map = flows.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(flow) = map.get(&key) {
                match flow.tx.try_send(pkt.data) {
                    Ok(()) => return,
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        drops.queue.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                    // The mapping ended: a new one takes the datagram.
                    Err(mpsc::error::TrySendError::Closed(data)) => {
                        pkt.data = data;
                        map.remove(&key);
                    }
                }
            }
            if map.len() >= MAX_UDP_FLOWS {
                drops.mappings.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
        // The stack takes a free port of its dynamic range, in one step.
        let gateway = SocketAddr::V4(SocketAddrV4::new(self.guest.net.gateway(), 0));
        let stack_sock = match self.stack.bind_udp(gateway).await {
            Ok(sock) => sock,
            Err(e) => {
                tracing::debug!("publish udp to {}: {e}", pkt.to);
                drops.queue.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        let tuple = (
            17u8,
            *pkt.to.ip(),
            pkt.to.port(),
            stack_sock.local_addr().port(),
        );
        self.publish.lock().insert(tuple);
        let (tx, rx) = mpsc::channel::<Queued>(UDP_QUEUE);
        let _ = tx.try_send(pkt.data);
        let id = NEXT_FLOW.fetch_add(1, Ordering::Relaxed);
        let cleanup = UdpCleanup {
            key,
            id,
            tuple,
            flows: flows.clone(),
            tuples: self.publish.tuples.clone(),
            _token: self.guest.life.token(),
        };
        // The lock holds until the flow is in the map: a task that ends at
        // once removes it after, not before.
        let mut map = flows.lock().unwrap_or_else(|e| e.into_inner());
        let task = tokio::spawn(udp_mapping(
            stack_sock, rx, pkt.host, pkt.client, pkt.to, drops, cleanup,
        ));
        map.insert(
            key,
            UdpFlow {
                tx,
                id,
                _task: Abort(task),
            },
        );
    }

    /// True when `packet` of the guest belongs to a published flow: TCP or
    /// UDP from the published address and port to the gateway, at a port that
    /// the stack took for it.
    pub(super) fn carries_published(&self, packet: &[u8]) -> bool {
        if self.publish.listeners.is_empty() || packet.len() < 20 || packet[0] >> 4 != 4 {
            return false;
        }
        let ihl = usize::from(packet[0] & 0x0f) * 4;
        let offset = u16::from_be_bytes([packet[6], packet[7]]) & 0x1fff;
        let proto = packet[9];
        if !matches!(proto, 6 | 17) || ihl < 20 || packet.len() < ihl + 4 || offset != 0 {
            return false;
        }
        // A fragment of a UDP answer: the screen takes no fragment.
        if proto == 17 && packet[6] & 0x20 != 0 {
            return false;
        }
        let src = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
        let dst = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
        if dst != self.guest.net.gateway() {
            return false;
        }
        let sport = u16::from_be_bytes([packet[ihl], packet[ihl + 1]]);
        let dport = u16::from_be_bytes([packet[ihl + 2], packet[ihl + 3]]);
        let tuple = (proto, src, sport, dport);
        self.publish.lock().contains(&tuple)
            && !self
                .publish
                .departed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&tuple)
    }
}

/// The end of a UDP mapping, also when its task is aborted: its key and its
/// tuple go.
struct UdpCleanup {
    key: UdpKey,
    id: u64,
    tuple: Tuple,
    flows: Arc<Mutex<HashMap<UdpKey, UdpFlow>>>,
    tuples: Arc<Mutex<HashSet<Tuple>>>,
    /// The mapping holds the published listener ([`super::life::GuestLife::token`]).
    _token: Arc<()>,
}

impl Drop for UdpCleanup {
    fn drop(&mut self) {
        self.tuples
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.tuple);
        // The flow holds the handle of this task: take it out of the lock
        // before it drops. A new mapping with the same key stays.
        let flow = {
            let mut map = self.flows.lock().unwrap_or_else(|e| e.into_inner());
            match map.get(&self.key) {
                Some(flow) if flow.id == self.id => map.remove(&self.key),
                _ => None,
            }
        };
        drop(flow);
    }
}

/// The task of one UDP mapping: the datagrams of the client into the
/// guest, and the answers of the guest address back to the client from the
/// published port. A datagram of another address goes nowhere.
async fn udp_mapping(
    mut stack_sock: pod_netstack::UdpSocket,
    mut rx: mpsc::Receiver<Queued>,
    host: Arc<tokio::net::UdpSocket>,
    client: SocketAddr,
    to: SocketAddrV4,
    drops: Arc<UdpDrops>,
    _cleanup: UdpCleanup,
) {
    let mut buf = vec![0u8; 65536];
    let dst = SocketAddr::V4(to);
    let mut idle_until = tokio::time::Instant::now() + UDP_IDLE;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(idle_until) => return,
            maybe = rx.recv() => {
                let Some(data) = maybe else { return };
                idle_until = tokio::time::Instant::now() + UDP_IDLE;
                // egress-exempt: a datagram into the guest, on its own wire.
                let sent = tokio::time::timeout_at(idle_until, stack_sock.send_to(&data.data, dst)).await;
                if !matches!(sent, Ok(Ok(_))) {
                    return;
                }
            }
            got = stack_sock.recv_from(&mut buf) => {
                let Ok((n, from)) = got else { return };
                if from != dst {
                    drops.peer.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                idle_until = tokio::time::Instant::now() + UDP_IDLE;
                // egress-exempt: the answer to the client that sent to the listener.
                let sent = tokio::time::timeout_at(idle_until, host.send_to(&buf[..n], client)).await;
                if !matches!(sent, Ok(Ok(_))) {
                    return;
                }
            }
        }
    }
}
