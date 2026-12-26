//! The firewall of `warp tun`: closed for the new flows of other devices,
//! open for the answers to the flows of this host.
//!
//! It is in the loop of the TUN, before the kernel gets a packet. So it needs
//! no nftables, and it also covers a port that Docker publishes.
//!
//! * A packet of the host makes a flow in a table with a limit. The answers
//!   of the flow pass until the flow is idle for too long. No packet from
//!   outside makes a flow.
//! * A flow to a port of `--allow-in` needs no entry: the rule decides on each
//!   packet of it. A rule is for the addresses of the tunnel only, not for a
//!   container or another net that this host forwards to.
//! * An ICMP error passes when it quotes a packet of a flow, or of an open
//!   port: the discovery of the path MTU needs it.
//! * In a full table, the flows that are idle go, the longest idle time first.
//!   An open TCP connection stays. When each flow is one, a new flow of the
//!   host gets no place: its packet is dropped.
//! * A packet that does not parse is dropped.

use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

mod flows;
mod packet;
mod rules;
#[cfg(test)]
mod tests;

use flows::Flows;
use packet::{parse, Addr, Malformed, Packet, What, ACK, SYN, TCP};
pub use rules::AllowIn;

/// The most flows of the host in the table.
pub const MAX_FLOWS: usize = 50_000;
/// The most connections to open ports that [`Firewall::open_tcp`] counts.
const MAX_SERVED: usize = 4096;
/// The fragmented packets that the firewall follows at one time, for the
/// answers to the host and for the open ports, and the seconds for which it
/// follows one.
const FRAGMENTS: usize = 64;
const FRAGMENT_LIFE: u32 = 30;

/// Why a packet was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// A new flow to a closed port, or an answer that no flow waits for.
    Closed,
    /// A packet that does not parse.
    Malformed,
    /// A fragment whose first fragment did not pass.
    Fragment,
}

/// The packets that the firewall dropped since its start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refused {
    pub closed: u64,
    pub malformed: u64,
    pub fragments: u64,
    /// New flows of the host with no place in the table.
    pub full: u64,
    last: Option<Last>,
    /// The inbound packets of each of [`KINDS`].
    kinds: [u64; KINDS.len()],
}

/// What a refused packet was. `late`: a TCP packet that opens no flow, or the
/// answer to an echo, with no flow of this host that waits for it.
const KINDS: [&str; 8] = [
    "tcp",
    "udp",
    "ping",
    "late",
    "icmp",
    "other",
    "malformed",
    "fragment",
];

fn kind_of(why: Why, packet: Option<&What<'_>>) -> &'static str {
    match (why, packet) {
        (Why::Fragment, _) => "fragment",
        (Why::Malformed, _) | (_, None) => "malformed",
        (_, Some(What::Tcp { flags, .. })) if flags & (SYN | ACK) == SYN => "tcp",
        (_, Some(What::Tcp { .. } | What::Echo { reply: true, .. })) => "late",
        (_, Some(What::Udp { .. })) => "udp",
        (_, Some(What::Echo { .. })) => "ping",
        (_, Some(What::Error(_) | What::Icmp)) => "icmp",
        (_, Some(What::Other | What::Later(_))) => "other",
    }
}

/// The last packet that opens a flow to a closed port: its rule, and its
/// source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Last {
    rule: Opens,
    source: IpAddr,
}

/// The rule that opens a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opens {
    Tcp(u16),
    Udp(u16),
    Icmp,
}

impl Opens {
    /// The rule for `what`. `None` for a packet that opens no flow: a late
    /// answer, or an ICMP error of a packet that no flow has.
    fn of(what: &What<'_>) -> Option<Opens> {
        match what {
            What::Tcp { dport, flags, .. } if flags & (SYN | ACK) == SYN => {
                Some(Opens::Tcp(*dport))
            }
            What::Udp { dport, .. } => Some(Opens::Udp(*dport)),
            What::Echo { reply: false, .. } => Some(Opens::Icmp),
            _ => None,
        }
    }
}

impl Refused {
    /// The inbound packets that were dropped.
    pub fn inbound(&self) -> u64 {
        self.closed + self.malformed + self.fragments
    }

    /// The refused inbound packets of each kind that came.
    pub fn by_kind(&self) -> serde_json::Map<String, serde_json::Value> {
        let came = KINDS.iter().zip(self.kinds).filter(|(_, n)| *n > 0);
        came.map(|(kind, n)| (kind.to_string(), n.into())).collect()
    }

    /// The value of `--allow-in` that opens the last closed port that a
    /// packet came for, and the source of the packet.
    pub fn last(&self) -> Option<(String, IpAddr)> {
        let last = self.last?;
        let rule = match last.rule {
            Opens::Tcp(port) => format!("tcp:{port}"),
            Opens::Udp(port) => format!("udp:{port}"),
            Opens::Icmp => "icmp".to_string(),
        };
        Some((rule, last.source))
    }

    /// What is new since `told`: the new flows of the host that got no place,
    /// and the last closed port when it is another one. A late answer, or an
    /// error for a packet with no flow, is no news.
    pub fn news(&self, told: &Refused) -> (Option<u64>, Option<(String, IpAddr)>) {
        let full = self.full - told.full;
        let last = self.last().filter(|_| self.last != told.last);
        ((full > 0).then_some(full), last)
    }
}

/// A fragmented packet whose first fragment passed.
type Fragment = (bool, Addr, Addr, u32);

/// The last fragmented packets that passed.
#[derive(Debug)]
struct Ring {
    packets: [Option<(Fragment, u32)>; FRAGMENTS],
    next: usize,
}

impl Ring {
    const EMPTY: Ring = Ring {
        packets: [None; FRAGMENTS],
        next: 0,
    };

    fn put(&mut self, packet: Fragment, now: u32) {
        self.packets[self.next] = Some((packet, now));
        self.next = (self.next + 1) % FRAGMENTS;
    }

    fn has(&self, packet: &Fragment, now: u32) -> bool {
        let known =
            |(p, at): &(Fragment, u32)| p == packet && now.saturating_sub(*at) <= FRAGMENT_LIFE;
        self.packets.iter().flatten().any(known)
    }
}

/// Why a packet passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// It belongs to a flow of the host.
    Flow,
    /// A rule of `--allow-in`.
    Rule,
}

#[derive(Debug)]
struct State {
    /// The flows of the host.
    flows: Flows,
    /// The TCP connections to open ports. No decision reads them.
    served: Flows,
    /// The fragments of the answers, and those to open ports: a flood to an
    /// open port takes no place of an answer.
    answers: Ring,
    opened: Ring,
    refused: Refused,
}

/// The firewall of one TUN. It serves each session of the TUN in turn.
#[derive(Debug)]
pub struct Firewall {
    rules: Vec<AllowIn>,
    open: bool,
    /// The addresses of the tunnel: a rule opens no other one.
    own: Vec<IpAddr>,
    start: Instant,
    state: Mutex<State>,
}

impl Firewall {
    /// Closed for each new inbound flow, except those of `rules` to an address
    /// of `own`, the addresses of the tunnel.
    pub fn new(rules: Vec<AllowIn>, own: Vec<IpAddr>) -> Firewall {
        Firewall::with_limit(rules, own, MAX_FLOWS)
    }

    fn with_limit(rules: Vec<AllowIn>, own: Vec<IpAddr>, max: usize) -> Firewall {
        Firewall {
            own,
            open: rules.iter().any(AllowIn::is_open),
            rules,
            start: Instant::now(),
            state: Mutex::new(State {
                flows: Flows::new(max),
                served: Flows::new(max.min(MAX_SERVED)),
                answers: Ring::EMPTY,
                opened: Ring::EMPTY,
                refused: Refused::default(),
            }),
        }
    }

    /// The rules as `--allow-in` takes them. An empty list: closed.
    pub fn rules(&self) -> Vec<String> {
        self.rules.iter().map(ToString::to_string).collect()
    }

    /// The line of the start.
    pub fn line(&self) -> String {
        if self.open {
            return "open: each device that reaches this address reaches each port of this host"
                .into();
        }
        if self.rules.is_empty() {
            return "closed for new flows (--allow-in tcp:PORT opens a port); the answers to this host pass".into();
        }
        format!(
            "open for {}; closed for each other new flow",
            self.rules().join(", ")
        )
    }

    pub fn refused(&self) -> Refused {
        self.lock().refused
    }

    /// The addresses of the tunnel.
    pub fn own(&self) -> &[IpAddr] {
        &self.own
    }

    /// The open TCP connections through the TUN, of the host and to its open
    /// ports.
    pub fn open_tcp(&self) -> usize {
        self.open_tcp_at(self.now())
    }

    fn open_tcp_at(&self, now: u32) -> usize {
        let state = self.lock();
        state.flows.open_tcp(now) + state.served.open_tcp(now)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> u32 {
        self.start.elapsed().as_secs() as u32
    }

    fn is_own(&self, v6: bool, local: &Addr) -> bool {
        self.own.contains(&packet::ip(v6, local))
    }

    /// Whether a rule lets a flow of `proto` from `remote` in, to `port` of
    /// the address `local`.
    fn allows(&self, v6: bool, proto: u8, local: (&Addr, u16), remote: &Addr) -> bool {
        let mut rules = self.rules.iter();
        self.open
            || rules.any(|r| r.matches(v6, proto, local.1, remote)) && self.is_own(v6, local.0)
    }

    /// Whether a packet of the host goes into the session.
    pub fn outbound(&self, packet: &[u8]) -> bool {
        self.outbound_at(packet, self.now())
    }

    fn outbound_at(&self, packet: &[u8], now: u32) -> bool {
        let Ok(p) = parse(packet, false) else {
            return true;
        };
        let flags = match p.what {
            What::Tcp { flags, .. } => flags,
            What::Udp { .. } | What::Echo { reply: false, .. } | What::Other => 0,
            // An answer to an echo, an ICMP message and a later fragment open
            // no flow.
            _ => return true,
        };
        let key = p.key_out();
        let state = &mut *self.lock();
        let local = (&p.src, key.lport);
        if self.allows(p.v6, p.proto, local, &p.dst) && !matches!(p.what, What::Echo { .. }) {
            if p.proto == TCP {
                state.served.outbound(key, flags, now);
            }
            return true;
        }
        // The answer to a SYN that did not pass here opens no port.
        if flags & (SYN | ACK) == SYN | ACK && !state.flows.has(&key, now) {
            return true;
        }
        let placed = state.flows.outbound(key, flags, now);
        if !placed {
            state.refused.full += 1;
        }
        placed || self.open
    }

    /// Whether a packet of the session goes to the host.
    pub fn inbound(&self, packet: &[u8]) -> bool {
        self.inbound_at(packet, self.now())
    }

    fn inbound_at(&self, packet: &[u8], now: u32) -> bool {
        let parsed = parse(packet, false);
        let state = &mut *self.lock();
        let verdict = match &parsed {
            Ok(p) => self.judge(state, p, now),
            Err(Malformed) => Err(Why::Malformed),
        };
        let why = match (verdict, &parsed) {
            (Ok(by), Ok(p)) => {
                if let (Some(id), false) = (p.fragment, matches!(p.what, What::Later(_))) {
                    let ring = match by {
                        By::Flow => &mut state.answers,
                        By::Rule => &mut state.opened,
                    };
                    ring.put((p.v6, p.src, p.dst, id), now);
                }
                return true;
            }
            (Err(why), _) => why,
            (Ok(_), Err(_)) => return true,
        };
        if self.open {
            return true;
        }
        let kind = kind_of(why, parsed.as_ref().ok().map(|p| &p.what));
        for (name, n) in KINDS.iter().zip(&mut state.refused.kinds) {
            *n += u64::from(*name == kind);
        }
        match why {
            Why::Closed => state.refused.closed += 1,
            Why::Malformed => state.refused.malformed += 1,
            Why::Fragment => state.refused.fragments += 1,
        }
        if let (Why::Closed, Ok(p)) = (why, &parsed) {
            if let Some(rule) = Opens::of(&p.what).filter(|_| self.is_own(p.v6, &p.dst)) {
                let source = packet::ip(p.v6, &p.src);
                state.refused.last = Some(Last { rule, source });
            }
        }
        false
    }

    fn judge(&self, state: &mut State, p: &Packet<'_>, now: u32) -> Result<By, Why> {
        let key = p.key_in();
        let rule = |proto, port| self.allows(p.v6, proto, (&p.dst, port), &p.src);
        let flow = match p.what {
            What::Later(offset) => {
                let packet = (p.v6, p.src, p.dst, p.fragment.unwrap_or(0));
                let known = state.answers.has(&packet, now) || state.opened.has(&packet, now);
                // A fragment at offset 1 writes over the flags of a TCP
                // header that was checked before (RFC 3128).
                return match offset > 1 && known {
                    true => Ok(By::Flow),
                    false => Err(Why::Fragment),
                };
            }
            What::Tcp { flags, .. } if rule(p.proto, key.lport) => {
                state.served.inbound(key, flags, now);
                return Ok(By::Rule);
            }
            What::Tcp { flags, .. } => state.flows.inbound(key, flags, now),
            What::Udp { .. } if rule(p.proto, key.lport) => return Ok(By::Rule),
            What::Echo { reply: false, .. } => false,
            What::Udp { .. } | What::Echo { .. } | What::Other => state.flows.inbound(key, 0, now),
            What::Error(quote) => self.is_of_a_flow(state, p, quote, now),
            What::Icmp => false,
        };
        let ping = matches!(p.what, What::Echo { reply: false, .. });
        let all = || self.rules.iter().any(|r| r.is_all_of(p.v6, &p.src));
        if flow {
            Ok(By::Flow)
        } else if ping && rule(p.proto, 0) || all() && self.is_own(p.v6, &p.dst) {
            Ok(By::Rule)
        } else {
            Err(Why::Closed)
        }
    }

    /// Whether the packet that an ICMP error quotes is one that this host
    /// sent, in a flow of the table or from an open port.
    fn is_of_a_flow(&self, state: &State, p: &Packet<'_>, quote: &[u8], now: u32) -> bool {
        let Ok(quoted) = parse(quote, true) else {
            return false;
        };
        if quoted.v6 != p.v6 || quoted.src != p.dst {
            return false;
        }
        let (port, _) = quoted.ports();
        match quoted.what {
            What::Tcp { .. } | What::Udp { .. } => {
                state.flows.has(&quoted.key_out(), now)
                    || self.allows(p.v6, quoted.proto, (&quoted.src, port), &quoted.dst)
            }
            What::Echo { reply: false, .. } | What::Other => {
                state.flows.has(&quoted.key_out(), now)
            }
            What::Echo { reply: true, .. } => {
                self.allows(p.v6, quoted.proto, (&quoted.src, 0), &quoted.dst)
            }
            _ => false,
        }
    }
}

impl pod_warp::tun::PacketFilter for Firewall {
    fn outbound(&self, packet: &[u8]) -> bool {
        Firewall::outbound(self, packet)
    }
    fn inbound(&self, packet: &[u8]) -> bool {
        Firewall::inbound(self, packet)
    }
}
