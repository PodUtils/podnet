//! The pump of a guest wire (T-248). It reads each packet of the guest and
//! screens it, holds each new SYN while the router dials (`tcp`), gives the
//! UDP ports to the sockets of the stack (`udp`), and gives the rest to the
//! link of the stack. A writer task sends the packets of the stack to the
//! wire.

use std::net::Ipv4Addr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use pod_netstack::smoltcp::phy::{Checksum, ChecksumCapabilities};
use pod_netstack::{NetStack, PacketQueue, StackConfig, Subnet};
use podnet_core::report::say;
use podnet_netns::fakedns::{IDLE, POOL};
use tokio::time::MissedTickBehavior;

use super::policy::Policy;
use super::wire::{Listener, Opened, PacketFd, PACKET_MAX};
use super::{icmp, publish, tcp, udp, RouterGuest};

/// The addresses of a TCP connection of the guest: (source, source port,
/// destination, destination port).
pub type SynKey = (Ipv4Addr, u16, Ipv4Addr, u16);

/// The time between two passes of the housekeeping, and the longest time
/// that a full queue of the stack stops the read of the wire.
const TICK: Duration = Duration::from_millis(50);
/// The time between two passes over the packets that wait for the MAC
/// address of a guest.
const RESOLVE_TICK: Duration = Duration::from_millis(20);

/// What the screen decides for one packet of the guest.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Give the packet to the stack.
    Pass,
    /// A TCP SYN with no ACK: hold it while the router dials.
    Syn(SynKey),
    /// A UDP datagram, or its first fragment, for this port.
    Udp(u16),
    /// An ICMP packet to the gateway: the router answers an echo request.
    Echo,
    /// Drop the packet.
    Drop,
}

pub struct Pump {
    pub(super) guest: Arc<RouterGuest>,
    /// The policy of the guest (T-634).
    pub(super) policy: Arc<Policy>,
    /// The last time that the fake addresses of the open flows were marked.
    marked: Instant,
    /// The log has the pool of fake addresses that is almost full.
    told: bool,
    pub(super) stack: NetStack,
    pub(super) link_in: PacketQueue,
    pub(super) link_out: PacketQueue,
    pub(super) tcp: tcp::State,
    pub(super) udp: udp::State,
    pub(super) publish: publish::State,
    pub(super) icmp: icmp::State,
}

impl Pump {
    /// The pump of `guest`. Call it inside a runtime of tokio: the stack
    /// spawns its reactor.
    pub fn new(guest: Arc<RouterGuest>, policy: Arc<Policy>) -> Result<Pump> {
        let gateway = guest.net.gateway();
        // The program end can send a partial checksum (an offload that stays
        // on): compute the checksums, do not check them.
        let mut checksum = ChecksumCapabilities::default();
        checksum.ipv4 = Checksum::Tx;
        checksum.tcp = Checksum::Tx;
        checksum.udp = Checksum::Tx;
        checksum.icmpv4 = Checksum::Tx;
        let config = StackConfig {
            subnet: Subnet {
                v4: gateway,
                v4_prefix: guest.net.prefix,
                ..Subnet::default()
            },
            local_v4: gateway,
            mtu: guest.mtu,
            random_seed: seed(),
            any_ip: true,
            // The flows of the guest, the published ones, and room for the
            // end of old ones.
            max_connections: super::room::connections(guest.shares.limits().tcp),
            tcp_keepalive: Some(guest.alive().every),
            tcp_timeout: Some(guest.alive().gone),
            // A stream that a reset ends waits for its last byte as long as the
            // guest is there. Its flow ends it before ([`publish_tcp::resets`]).
            linger: guest.alive().gone,
            checksum,
            // A small write goes at once: the guest delays the ACK of the
            // write before it by 40 ms.
            nodelay: true,
            ..StackConfig::default()
        };
        let config = StackConfig {
            tcp_buffer: guest
                .tcp_buffer
                .unwrap_or(super::default_tcp_buffer(guest.mtu)),
            ..config
        };
        let stack = crate::vnet::stack::without_events(NetStack::over_link(config));
        let tcp = tcp::State::new(&guest.wire.to_string());
        let publish = publish::State::new(&guest.wire.to_string());
        guest.halves.watch(&tcp.flows, &publish.flows);
        Ok(Pump {
            link_in: stack.link_in(),
            link_out: stack.link_out(),
            stack,
            tcp,
            udp: udp::State::new(),
            publish,
            icmp: icmp::State::default(),
            guest,
            policy,
            marked: Instant::now(),
            told: false,
        })
    }

    /// Serve the wire until it fails.
    pub async fn run(self, opened: Opened) -> Result<()> {
        self.run_acked(opened, None).await
    }

    /// [`Pump::run`]; `ack` gets `()` when the published listeners and the
    /// wire are in the reactor (P1: the router is ready only then).
    pub async fn run_acked(
        mut self,
        opened: Opened,
        mut ack: Option<tokio::sync::oneshot::Sender<()>>,
    ) -> Result<()> {
        let mut served = move || {
            if let Some(ack) = ack.take() {
                let _ = ack.send(());
            }
        };
        self.policy.watch_host();
        // The listeners close with the pump.
        let _closing = Closing(self.guest.clone());
        self.bind_published().await?;
        if self.policy.fake_dns() && !self.ensure_udp(53).await {
            bail!("the guest DNS port did not open");
        }
        let wire = self.guest.wire.to_string();
        match opened {
            Opened::Packets(fd) => {
                let io = PacketFd::new(fd)?;
                served();
                self.guest.life.attach();
                self.session(Arc::new(io), None).await?;
                bail!("the wire {} closed", self.guest.wire)
            }
            Opened::Frames(fd) => {
                let frames = super::veth::Frames::new(self.guest.net);
                let io = PacketFd::with_frames(fd, frames)?;
                served();
                self.guest.life.attach();
                self.session(Arc::new(io), None).await?;
                bail!("the wire {} closed", self.guest.wire)
            }
            Opened::Listener(_) | Opened::FrameListener(_) => {
                let listener = match opened {
                    Opened::FrameListener(fd) => Listener::frames(fd, self.guest.net)?,
                    Opened::Listener(fd) => Listener::new(fd)?,
                    _ => unreachable!(),
                };
                #[cfg(test)]
                test_hook(&self.guest.wire).await?;
                served();
                #[cfg(debug_assertions)]
                crate::router::alive::stall_for_test("pump").await;
                let mut io = self.next_peer(&listener).await?;
                self.guest.life.attach();
                loop {
                    // A new connection replaces the old one (T-868); the
                    // published flows of the old peer end.
                    io = match self.session(Arc::new(io), Some(&listener)).await {
                        Ok(Some(next)) => {
                            self.depart();
                            self.guest.life.replace(&wire);
                            next
                        }
                        other => {
                            let why = match other {
                                Err(e) => e.to_string(),
                                _ => "it closed the connection".to_string(),
                            };
                            self.depart();
                            self.guest.life.detach(&wire, &why);
                            let next = self.next_peer(&listener).await?;
                            self.guest.life.attach();
                            next
                        }
                    };
                }
            }
        }
    }

    /// Wait for the next peer of the wire. The flows of a guest that does not
    /// come back end at their limit meanwhile.
    async fn next_peer(&mut self, listener: &Listener) -> std::io::Result<PacketFd> {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                reply = self.guest.life.pump.next() => { let _ = reply.send(Ok("no peer".into())); }
                next = listener.accept() => return next,
                _ = tick.tick() => self.tcp_housekeeping(),
            }
        }
    }

    /// Serve one connection of the wire until it ends, or until another
    /// guest connects (then that connection is returned).
    async fn session(
        &mut self,
        io: Arc<PacketFd>,
        listener: Option<&Listener>,
    ) -> std::io::Result<Option<PacketFd>> {
        self.new_peer();
        if self.policy.fake_dns() && !self.ensure_udp(53).await {
            return Err(std::io::Error::other("the guest DNS port did not open"));
        }
        self.link_out.clear();
        let out = self.link_out.clone();
        let gate = self.udp.gate();
        let departed = self.publish.departed.clone();
        let (published, flows) = (self.publish.flows.clone(), self.tcp.flows.clone());
        // The writer stops with the session, also when `remove-guest`
        // drops the pump at an await (T-633).
        let _writer = Abort({
            let io = io.clone();
            tokio::spawn(async move {
                // The packets that wait for the MAC address of a guest
                // (`unix-eth:`) go, or ask ARP again, at each tick.
                let mut resolve = tokio::time::interval(RESOLVE_TICK);
                resolve.set_missed_tick_behavior(MissedTickBehavior::Skip);
                loop {
                    let sent = tokio::select! {
                        // A packet of a flow of a peer that left goes nowhere; the gate
                        // drops a UDP reply of an old peer after a change of peer.
                        packet = out.recv() => match !publish::of_departed(&departed, &packet) && gate.passes(&packet) {
                            true => {
                                super::publish_tcp::sends(&packet, &published);
                                super::alive::sends(&packet, &flows);
                                io.send(&packet).await
                            }
                            false => Ok(()),
                        },
                        _ = resolve.tick() => io.resolve().await,
                    };
                    if sent.is_err() {
                        return;
                    }
                }
            })
        });
        self.read_loop(&io, listener).await
    }

    async fn read_loop(
        &mut self,
        io: &PacketFd,
        listener: Option<&Listener>,
    ) -> std::io::Result<Option<PacketFd>> {
        let mut buf = vec![0u8; PACKET_MAX];
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                reply = self.guest.life.pump.next() => { let _ = reply.send(Ok("answered".into())); }
                Some(done) = self.tcp.dials.recv() => self.dial_done(done).await,
                Some(stream) = self.tcp.accepted.recv() => self.accept(stream),
                Some((host, to, gen)) = self.publish.rx.recv() => {
                    // A connection that an older peer session took closes.
                    if gen == self.publish.generation() {
                        self.published(host, to).await;
                    }
                }
                Some(pkt) = self.publish.udp_rx.recv() => self.published_udp(pkt).await,
                Some(done) = self.udp.done.recv() => self.udp_done(done),
                _ = tick.tick() => self.housekeeping(),
                // A new peer takes the wire: the old peer is cut (T-868).
                next = next_guest(listener) => return next.map(Some),
                // The stack has no wait for room: a full queue stops the
                // read, and the guest or the kernel holds the packets.
                n = io.recv(&mut buf), if !self.link_in.is_full() => {
                    let n = n?;
                    if n == 0 {
                        return Ok(None);
                    }
                    self.packet(buf[..n].to_vec()).await;
                }
            }
        }
    }

    async fn packet(&mut self, packet: Vec<u8>) {
        self.tcp.heard = tokio::time::Instant::now();
        if self.carries_published(&packet) {
            if self.publish.hears(&packet) {
                self.link_in.push(packet);
            }
            return;
        }
        if !self.tcp.hears(&packet) {
            return;
        }
        match screen(&self.guest, &self.policy, &packet) {
            Verdict::Drop => self.guest.stats.add(&self.guest.stats.dropped),
            Verdict::Pass => {
                self.link_in.push(packet);
            }
            Verdict::Syn(key) => self.syn(key, packet),
            Verdict::Udp(port) => self.deliver_udp(packet, port).await,
            Verdict::Echo => self.echo(&packet),
        }
    }

    fn housekeeping(&mut self) {
        let stack = self.stack.stats();
        let stats = &self.guest.stats;
        stats
            .stack_udp_rx_dropped
            .store(stack.udp_rx_dropped, Ordering::Relaxed);
        stats
            .stack_udp_tx_dropped
            .store(stack.udp_tx_dropped, Ordering::Relaxed);
        stats
            .stack_udp_oversize
            .store(stack.udp_oversize, Ordering::Relaxed);
        self.tcp_housekeeping();
        self.udp_housekeeping();
        if self.policy.fake_dns() {
            self.fake_housekeeping();
        }
    }

    fn fake_housekeeping(&mut self) {
        // An address goes to another name after `IDLE` with no use (T-973).
        if self.marked.elapsed() >= IDLE / 24 {
            self.marked = Instant::now();
            let mut open = self.udp.targets();
            self.tcp.flows.each_key(|key| open.push(key.2));
            self.policy.in_use(open);
        }
        let names = self.policy.fake_names();
        let stats = &self.guest.stats;
        stats.fake_names.store(names as u64, Ordering::Relaxed);
        if names > POOL as usize / 10 * 8 && !std::mem::replace(&mut self.told, true) {
            say(&format!("route  the guest {}: {names} of the {POOL} fake addresses have a name. At the end, a new name gets an address that was idle for 24 hours, and SERVFAIL when there is none", self.guest.wire));
        }
    }

    /// The number of the TCP flows now: the held SYNs and the open flows.
    pub(super) fn tcp_flows(&self) -> usize {
        self.tcp.held.len() + self.guest.stats.tcp_open.load(Ordering::Relaxed) as usize
    }
}

/// Decide what to do with `packet` of the guest. Only IPv4 TCP and UDP go
/// on. The source must be in the net of the guest, and the destination must
/// be a unicast address outside it: the router does not route a flow back
/// into the net of the guest. The exceptions are the address of the router
/// at a port of the policy (the fake-IP DNS, a pinhole), each TCP SYN to the
/// router (the policy refuses a closed port with a RST), and ICMP to the
/// router (it answers an echo request). A TCP SYN to the loopback or the
/// link-local nets goes on, so that the policy refuses it with a RST at once
/// (T-634); each other packet to them is dropped.
pub fn screen(guest: &RouterGuest, policy: &Policy, packet: &[u8]) -> Verdict {
    if packet.len() < 20 || packet[0] >> 4 != 4 {
        return Verdict::Drop;
    }
    let ihl = usize::from(packet[0] & 0x0f) * 4;
    let total = usize::from(u16::from_be_bytes([packet[2], packet[3]]));
    if ihl < 20 || total < ihl || total > packet.len() {
        return Verdict::Drop;
    }
    let src = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
    let dst = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
    let routable = !(dst.is_multicast() || dst.is_broadcast() || dst.is_unspecified());
    let local = dst.is_loopback() || dst.is_link_local();
    let offset = u16::from_be_bytes([packet[6], packet[7]]) & 0x1fff;
    let port = match total >= ihl + 4 && offset == 0 {
        true => u16::from_be_bytes([packet[ihl + 2], packet[ihl + 3]]),
        false => 0,
    };
    let to_router = dst == guest.net.gateway() && policy.at_gateway(packet[9], port);
    // A guest with no policy keys (`Policy::none`) has no gateway to guard:
    // its SYN to the router stays dropped.
    let to_gateway = dst == guest.net.gateway()
        && match packet[9] {
            6 => {
                dst == policy.gateway()
                    && icmp::answers(&guest.net, src)
                    && pod_hold::packet::parse_tcp_syn(packet).is_some()
            }
            1 => offset == 0,
            _ => false,
        };
    let inside = guest.net.contains(dst) && !to_router && !to_gateway;
    if !guest.net.contains(src) || inside || !routable {
        return Verdict::Drop;
    }
    match packet[9] {
        6 => match pod_hold::packet::parse_tcp_syn(packet) {
            Some(key) => Verdict::Syn(key),
            None if local => Verdict::Drop,
            None => Verdict::Pass,
        },
        1 if to_gateway => Verdict::Echo,
        _ if local => Verdict::Drop,
        17 if offset == 0 && total >= ihl + 8 => {
            Verdict::Udp(u16::from_be_bytes([packet[ihl + 2], packet[ihl + 3]]))
        }
        // A later fragment of a datagram: the stack joins it.
        17 if offset != 0 => Verdict::Pass,
        _ => Verdict::Drop,
    }
}

/// The faults of the tests, by the name of the socket of a wire: a panic,
/// an error before the pump serves, a slow start.
#[cfg(test)]
async fn test_hook(wire: &super::WireSpec) -> Result<()> {
    let (super::WireSpec::Unix(p) | super::WireSpec::UnixEth(p)) = wire else {
        return Ok(());
    };
    match p.file_name().and_then(|n| n.to_str()) {
        Some("panic.sock") => panic!("a test panic of the pump"),
        Some("fail.sock") => bail!("a test failure before the pump serves"),
        Some("slow.sock") => tokio::time::sleep(Duration::from_millis(700)).await,
        _ => {}
    }
    Ok(())
}

/// At the end of the pump, each published listener is closed.
struct Closing(Arc<RouterGuest>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.life.closed();
    }
}

/// A task that stops when this value drops.
pub(super) struct Abort(pub(super) tokio::task::JoinHandle<()>);

impl Drop for Abort {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15)
}

/// The next guest that connects to a `unix:` wire; never ends for a wire
/// with no listener.
async fn next_guest(listener: Option<&Listener>) -> std::io::Result<PacketFd> {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}
