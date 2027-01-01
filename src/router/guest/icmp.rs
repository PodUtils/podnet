//! The ICMP of a guest wire (#1004, stage 1). The router answers on the
//! wire itself, from the address of the gateway, and sends nothing out:
//!
//! * An echo request to the gateway gets its echo reply, when it fits the
//!   MTU of the wire. An echo request to another address is dropped.
//! * A new UDP flow that the router refuses gets a destination unreachable
//!   error: code 13 (administratively prohibited) when the policy or a rule
//!   refuses it, code 3 (port unreachable) when its way carries no UDP
//!   ([`crate::network::Dial::carries_udp`]). The pump decides on the first
//!   datagram ([`decide`]); the task that opens the socket decides again
//!   with the same function, and its refusal goes back to the pump
//!   ([`super::udp::Done`]) with the quote that the pump kept. A connected
//!   UDP socket of the guest then fails at once. The error quotes the IPv4
//!   header of the datagram and its first 8 bytes.
//! * A refused flow keeps its place for [`FAIL_HOLD`]: its next datagrams
//!   are dropped and counted (`udp_refused`) with no error. The router
//!   sends an error only when it holds the flow: with the table of holds
//!   full ([`HELD_MAX`]), a refusal gets no error.
//! * The errors and the echo replies of a guest each have a budget
//!   ([`Budget`]). The router checks the source and the budget before it
//!   reads the packet, and takes a token only for a packet that it sends.
//! * No answer goes to a source that is not a host of the net of the guest
//!   (not its network address, its broadcast address or the gateway). No
//!   error goes for a datagram to the network or the broadcast address of
//!   the net of a guest, a multicast or broadcast address, a fragment, an
//!   ICMP packet, a header with a wrong checksum or a UDP length that does
//!   not fit (the screen, [`quote`] and `pod_hold::icmp`). The UDP checksum
//!   is not read: the guest can leave it to an offload.
//! * A wire of IP packets (`unix:`, `tun:`) trusts each source address of
//!   the net; a wire of frames also binds each address to one MAC address
//!   ([`super::veth`]).
//! * A new peer of the wire starts with no hold, no quote and no UDP flow;
//!   the late result of an open of the old peer is dropped.
//!
//! A way that fails for now (a group with no healthy member, a carrier that
//! is down) is not a refusal: the flow keeps its place and drops its
//! datagrams with no error, as before ([`super::udp`]).

pub(super) mod table;
#[cfg(test)]
mod wire_tests;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use pod_hold::icmp::{ADMIN_PROHIBITED, PORT_UNREACHABLE};

use super::policy::Policy;
use super::pump::Pump;
use super::udp::{Done, FAIL_HOLD};
use super::{Flow, GuestNet, RouterGuest};
use crate::network::{Class, Failure, Stage, Target, Way};
use table::Table;

/// The errors that a guest gets at once, and the errors in each second
/// after.
pub const ERROR_BURST: u32 = 32;
pub const ERROR_RATE: u32 = 16;
/// The echo replies that a guest gets at once, and in each second after.
pub const ECHO_BURST: u32 = 32;
pub const ECHO_RATE: u32 = 16;
/// The refused UDP flows that the router holds at one time.
pub const HELD_MAX: usize = 1024;
/// The new UDP flows whose first quote the router keeps while their socket
/// opens, and for how long.
pub const QUOTES_MAX: usize = 1024;
pub const QUOTE_LIFE: Duration = Duration::from_secs(30);

/// The decision about a UDP datagram before its port: refused, or on, with
/// the id of the admission that it made (a new flow with a quote).
enum Admit {
    Refuse,
    Pass(Option<u64>),
}

/// The addresses and the ports of a UDP datagram.
pub type Tuple = (Ipv4Addr, u16, Ipv4Addr, u16);

/// A token bucket: `burst` tokens, and `rate` new tokens in each second.
#[derive(Debug)]
pub struct Budget {
    /// The tokens, in thousandths.
    milli: u64,
    burst: u64,
    rate: u64,
    at: Option<Instant>,
}

impl Budget {
    pub fn new(burst: u32, rate: u32) -> Budget {
        Budget {
            milli: u64::from(burst) * 1000,
            burst: u64::from(burst) * 1000,
            rate: u64::from(rate),
            at: None,
        }
    }

    /// True when the bucket has a token at `now` (it takes none).
    pub fn ready(&mut self, now: Instant) -> bool {
        self.refill(now);
        self.milli >= 1000
    }

    /// Take one token at `now`. False when the bucket is empty.
    pub fn take(&mut self, now: Instant) -> bool {
        self.refill(now);
        if self.milli < 1000 {
            return false;
        }
        self.milli -= 1000;
        true
    }

    fn refill(&mut self, now: Instant) {
        match self.at {
            None => self.at = Some(now),
            Some(at) => {
                let micros = now.saturating_duration_since(at).as_micros();
                let gained = u64::try_from(micros)
                    .unwrap_or(u64::MAX)
                    .saturating_mul(self.rate)
                    / 1000;
                if gained > 0 {
                    self.milli = self.milli.saturating_add(gained).min(self.burst);
                    self.at = Some(now);
                }
            }
        }
    }
}

/// Why the router refuses a new UDP flow at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The policy of the guest or a rule refuses it: code 13.
    Policy,
    /// Its way carries no UDP: code 3.
    NoUdp,
}

impl Refusal {
    pub fn code(self) -> u8 {
        match self {
            Refusal::Policy => ADMIN_PROHIBITED,
            Refusal::NoUdp => PORT_UNREACHABLE,
        }
    }
}

/// The ICMP state of one guest.
#[derive(Debug)]
pub struct State {
    pub errors: Budget,
    pub echoes: Budget,
    /// The refused flows, until the end of their hold.
    pub holds: Table<()>,
    /// The quote of the first datagram of each new flow whose socket opens,
    /// with the id of its admission: an end matches the id.
    pub quotes: Table<(u64, Vec<u8>)>,
    /// The id of the last admission.
    admitted: u64,
}

impl Default for State {
    fn default() -> Self {
        State::new(
            Budget::new(ERROR_BURST, ERROR_RATE),
            Budget::new(ECHO_BURST, ECHO_RATE),
        )
    }
}

impl State {
    pub fn new(errors: Budget, echoes: Budget) -> State {
        State {
            errors,
            echoes,
            holds: Table::new(HELD_MAX, FAIL_HOLD),
            quotes: Table::new(QUOTES_MAX, QUOTE_LIFE),
            admitted: 0,
        }
    }

    /// A new admission id (never 0).
    fn admit(&mut self) -> u64 {
        self.admitted += 1;
        self.admitted
    }

    /// Take the quote of `tuple` when it belongs to the admission `id`.
    fn take_quote(&mut self, tuple: &Tuple, id: u64, now: Instant) -> Option<Vec<u8>> {
        let own = self.quotes.get(tuple, now).is_some_and(|(at, _)| *at == id);
        (id != 0 && own)
            .then(|| self.quotes.remove(tuple))
            .flatten()
            .map(|(_, quote)| quote)
    }

    /// A new peer takes the wire: the holds and the quotes of the old peer
    /// go. The budgets stay, so a reconnect does not refill them.
    pub fn new_peer(&mut self) {
        self.holds.clear();
        self.quotes.clear();
    }

    /// Hold the refused flow `tuple`, and say whether its error goes: true
    /// when the hold is new and the budget has a token. A flow that the
    /// table cannot hold gets no error.
    pub fn refused(&mut self, tuple: Tuple, now: Instant) -> bool {
        self.holds.insert(tuple, (), now) && self.errors.take(now)
    }
}

/// The way and the target of a new UDP flow to `dst`, or why the router
/// refuses it: the policy of the guest first (a fake address gives its
/// name), then the rules, then the way (no carrier is asked). The pump and
/// the task that opens the socket both ask it.
pub fn decide(
    guest: &RouterGuest,
    policy: &Policy,
    dst: SocketAddr,
) -> Result<(Way, Target), (Failure, Refusal)> {
    decide_flow(guest, policy, dst).map(|(flow, target)| (flow.way, target))
}

/// [`decide`] with the whole choice of the flow.
pub fn decide_flow(
    guest: &RouterGuest,
    policy: &Policy,
    dst: SocketAddr,
) -> Result<(Flow, Target), (Failure, Refusal)> {
    let (target, opened) = match dst {
        SocketAddr::V4(v4) => policy
            .udp_over(*v4.ip(), v4.port(), Some(&guest.layers))
            .map_err(|e| {
                guest.stats.add(&guest.stats.policy_refused);
                (e, Refusal::Policy)
            })?,
        SocketAddr::V6(_) => (Target::Addr(dst), None),
    };
    let flow = match opened {
        Some(way) => guest.opened(way, true),
        None => guest
            .flow(&target, true)
            .map_err(|e| (e, Refusal::Policy))?,
    };
    if !guest.dial_of(&flow.way, &target, true).carries_udp() {
        let text = format!("{target}: {} carries no UDP", flow.way.label());
        return Err((
            Failure::new(Stage::Connect, Class::Unsupported, text),
            Refusal::NoUdp,
        ));
    }
    Ok((flow, target))
}

/// True when the router answers `src`: a host of the net, not the network
/// address, its broadcast address or the gateway.
pub fn answers(net: &GuestNet, src: Ipv4Addr) -> bool {
    let hosts = !net.mask();
    let host = u32::from(src) & hosts;
    net.contains(src) && host != 0 && host != hosts && src != net.gateway()
}

/// The UDP payload of the datagram `pkt` (the screen checked its header):
/// the bytes after the UDP header, as its UDP length gives them.
fn udp_payload(pkt: &[u8]) -> &[u8] {
    let ihl = usize::from(pkt[0] & 0x0f) * 4;
    let length = pkt
        .get(ihl + 4..ihl + 6)
        .map_or(0, |l| usize::from(u16::from_be_bytes([l[0], l[1]])));
    pkt.get(ihl + 8..ihl + length.max(8)).unwrap_or_default()
}

/// The tuple of the UDP datagram `pkt` (the screen checked its header).
fn tuple(pkt: &[u8]) -> Option<Tuple> {
    let ihl = usize::from(pkt.first()? & 0x0f) * 4;
    let udp = pkt.get(ihl..ihl + 4)?;
    let src = Ipv4Addr::new(pkt[12], pkt[13], pkt[14], pkt[15]);
    let dst = Ipv4Addr::new(pkt[16], pkt[17], pkt[18], pkt[19]);
    let sport = u16::from_be_bytes([udp[0], udp[1]]);
    let dport = u16::from_be_bytes([udp[2], udp[3]]);
    Some((src, sport, dst, dport))
}

/// The quote of an error about the UDP datagram `pkt`, when one may go: a
/// whole datagram whose UDP length fits in the packet ([`pod_hold::icmp::quote`]
/// checks the rest).
pub fn quote(pkt: &[u8]) -> Option<&[u8]> {
    let quote = pod_hold::icmp::quote(pkt)?;
    let ihl = quote.len() - 8;
    let total = usize::from(u16::from_be_bytes([pkt[2], pkt[3]]));
    let length = usize::from(u16::from_be_bytes([pkt[ihl + 4], pkt[ihl + 5]]));
    (pkt[9] == 17 && length >= 8 && ihl + length <= total).then_some(quote)
}

impl Pump {
    /// A datagram of the guest: false when the router refuses its flow. A
    /// new flow is decided once ([`decide`]); the router keeps the quote of
    /// its first datagram while its socket opens, or holds it and sends the
    /// error of the refusal ([`Pump::refuse`]).
    pub(super) async fn deliver_udp(&mut self, packet: Vec<u8>, port: u16) {
        let Admit::Pass(admission) = self.screen_udp(&packet) else {
            return;
        };
        let now = Instant::now();
        let first = admission.zip(tuple(&packet));
        if !self.ensure_udp(port).await {
            if let Some((id, tuple)) = first {
                self.icmp.take_quote(&tuple, id, now);
            }
            return;
        }
        // The admitted first datagram goes to the task of its port with its
        // id, beside the stack: the id names exactly this datagram. When
        // the port takes no more, it goes through the stack with no id, and
        // its quote goes (no error rather than a wrong one).
        let Some((id, tuple @ (src, sport, dst, dport))) = first else {
            self.link_in.push(packet);
            return;
        };
        let given = super::udp::First {
            from: SocketAddr::from((src, sport)),
            to: SocketAddr::from((dst, dport)),
            data: udp_payload(&packet).to_vec(),
            admission: id,
        };
        if self.udp.admitted(port, given).is_err() {
            self.icmp.take_quote(&tuple, id, now);
            self.link_in.push(packet);
        }
    }

    /// The decision of [`Pump::deliver_udp`] for `packet`, before its port.
    fn screen_udp(&mut self, packet: &[u8]) -> Admit {
        let Some(tuple @ (src, sport, dst, dport)) = tuple(packet) else {
            return Admit::Pass(None);
        };
        // The fake-IP DNS answers each datagram to port 53.
        if dport == 53 && self.policy.fake_dns() {
            return Admit::Pass(None);
        }
        let (from, to) = (
            SocketAddr::from((src, sport)),
            SocketAddr::from((dst, dport)),
        );
        let now = Instant::now();
        if self.udp.has_flow(from, to) || self.icmp.quotes.get(&tuple, now).is_some() {
            return Admit::Pass(None);
        }
        let stats = self.guest.stats.clone();
        if self.icmp.holds.get(&tuple, now).is_some() {
            stats.add(&stats.udp_refused);
            return Admit::Refuse;
        }
        let quote = quote(packet)
            .filter(|_| answers(&self.guest.net, src) && !self.policy.net_edge(dst))
            .map(<[u8]>::to_vec);
        match decide(&self.guest, &self.policy, to) {
            Ok(_) => {
                let Some(quote) = quote else {
                    return Admit::Pass(None);
                };
                let id = self.icmp.admit();
                if !self.icmp.quotes.insert(tuple, (id, quote), now) {
                    return Admit::Pass(None);
                }
                Admit::Pass(Some(id))
            }
            Err((failure, refusal)) => {
                stats.add(&stats.udp_refused);
                if let Some(quote) = quote {
                    self.refuse(tuple, &quote, refusal, &failure, now);
                }
                Admit::Refuse
            }
        }
    }

    /// The error of the refused flow `tuple` with `quote`, once in its hold
    /// and within the budget. One log line for each hold.
    fn refuse(
        &mut self,
        tuple: Tuple,
        quote: &[u8],
        refusal: Refusal,
        why: &Failure,
        now: Instant,
    ) {
        if !self.icmp.refused(tuple, now) {
            return;
        }
        tracing::debug!("a UDP flow of the guest is refused: {why}");
        let gateway = self.guest.net.gateway();
        if let Some(error) = pod_hold::icmp::unreachable_of_quote(quote, refusal.code(), gateway) {
            self.link_out.push(error);
        }
    }

    /// The socket of a new flow opened, or failed ([`super::udp::flow`]). A
    /// refusal there gets its error with the quote of the first datagram,
    /// when the peer that sent it still holds the wire.
    pub(super) fn udp_done(&mut self, done: Done) {
        let (SocketAddr::V4(from), SocketAddr::V4(to)) = done.key else {
            return;
        };
        let tuple = (*from.ip(), from.port(), *to.ip(), to.port());
        let now = Instant::now();
        // Only the quote of the admission of this flow: a later admission of
        // the same addresses keeps its own.
        let quote = self.icmp.take_quote(&tuple, done.admission, now);
        if let (Some((refusal, why)), Some(quote)) = (done.refused, quote) {
            self.refuse(tuple, &quote, refusal, &why, now);
        }
    }

    /// A new peer takes the wire. Its UDP work gets a new state
    /// ([`super::udp::State`]: ports, flows, pool of places, admissions,
    /// ends of opens), and the old state drops at once: its drop aborts
    /// each task of the old peer. The holds and the quotes of the old peer
    /// go, and so do its packets that wait for the stack. The new peer is
    /// served at once.
    pub(super) fn new_peer(&mut self) {
        let next = self.udp.successor();
        drop(std::mem::replace(&mut self.udp, next));
        self.icmp.new_peer();
        self.link_in.clear();
    }

    /// An echo request of the guest to the gateway: the reply goes on the
    /// wire within the budget and the MTU. The source and the budget come
    /// first; a packet that gets no reply takes no token. Each other packet
    /// is dropped and counted.
    pub(super) fn echo(&mut self, packet: &[u8]) {
        let stats = self.guest.stats.clone();
        let now = Instant::now();
        let src = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
        let reply = (answers(&self.guest.net, src) && self.icmp.echoes.ready(now))
            .then(|| pod_hold::icmp::echo_reply(packet))
            .flatten()
            .filter(|reply| reply.len() <= self.guest.mtu);
        match reply {
            Some(reply) if self.icmp.echoes.take(now) => {
                self.link_out.push(reply);
            }
            _ => stats.add(&stats.dropped),
        }
    }
}
