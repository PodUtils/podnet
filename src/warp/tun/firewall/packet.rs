//! The parts of an IP packet that the firewall reads. No part allocates.

use super::flows::Key;

pub const ICMP: u8 = 1;
pub const TCP: u8 = 6;
pub const UDP: u8 = 17;
pub const ICMP6: u8 = 58;

pub const FIN: u8 = 0x01;
pub const SYN: u8 = 0x02;
pub const RST: u8 = 0x04;
pub const ACK: u8 = 0x10;

/// The most extension headers of an IPv6 packet. More of them is a fault.
const MAX_HEADERS: usize = 8;

/// An address of 16 bytes. An IPv4 address has its 4 bytes first.
pub type Addr = [u8; 16];

/// The address `a` of the family `v6`, for a line of text.
pub fn ip(v6: bool, a: &Addr) -> std::net::IpAddr {
    if v6 {
        std::net::IpAddr::from(*a)
    } else {
        std::net::IpAddr::from([a[0], a[1], a[2], a[3]])
    }
}

/// A packet that is too short, or whose lengths do not agree.
#[derive(Debug, PartialEq, Eq)]
pub struct Malformed;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What<'a> {
    Tcp {
        sport: u16,
        dport: u16,
        flags: u8,
    },
    Udp {
        sport: u16,
        dport: u16,
    },
    /// An ICMP echo request or its reply.
    Echo {
        id: u16,
        reply: bool,
    },
    /// An ICMP error (unreachable, too big, time exceeded, a bad parameter),
    /// with the packet that it quotes.
    Error(&'a [u8]),
    /// Another ICMP message, for example a redirect.
    Icmp,
    /// A fragment after the first, with its offset in units of 8 bytes: it
    /// has no ports.
    Later(u16),
    /// Another protocol.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    pub v6: bool,
    pub proto: u8,
    pub src: Addr,
    pub dst: Addr,
    pub what: What<'a>,
    /// The identification of a fragment.
    pub fragment: Option<u32>,
}

impl Packet<'_> {
    /// The key of the flow, for a packet of the host.
    pub fn key_out(&self) -> Key {
        let (lport, rport) = self.ports();
        Key {
            v6: self.v6,
            proto: self.proto,
            local: self.src,
            remote: self.dst,
            lport,
            rport,
        }
    }

    /// The key of the flow, for a packet of the session.
    pub fn key_in(&self) -> Key {
        let (rport, lport) = self.ports();
        Key {
            v6: self.v6,
            proto: self.proto,
            local: self.dst,
            remote: self.src,
            lport,
            rport,
        }
    }

    /// The port of the source and of the destination. The number of an echo
    /// stands for both.
    pub fn ports(&self) -> (u16, u16) {
        match self.what {
            What::Tcp { sport, dport, .. } | What::Udp { sport, dport } => (sport, dport),
            What::Echo { id, .. } => (id, id),
            _ => (0, 0),
        }
    }
}

fn be16(p: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([p[at], p[at + 1]])
}

/// Read a whole packet. `quoted`: the start of a packet in an ICMP error, of
/// which only 8 bytes after the IP header must be there.
pub fn parse(p: &[u8], quoted: bool) -> Result<Packet<'_>, Malformed> {
    match p.first().map(|b| b >> 4) {
        Some(4) => parse4(p, quoted),
        Some(6) => parse6(p, quoted),
        _ => Err(Malformed),
    }
}

fn parse4(p: &[u8], quoted: bool) -> Result<Packet<'_>, Malformed> {
    if p.len() < 20 {
        return Err(Malformed);
    }
    let header = usize::from(p[0] & 0x0f) * 4;
    let end = if quoted {
        p.len()
    } else {
        usize::from(be16(p, 2))
    };
    if header < 20 || end < header || end > p.len() {
        return Err(Malformed);
    }
    let field = be16(p, 6);
    let (offset, more) = (field & 0x1fff, field & 0x2000 != 0);
    let (mut src, mut dst) = ([0; 16], [0; 16]);
    src[..4].copy_from_slice(&p[12..16]);
    dst[..4].copy_from_slice(&p[16..20]);
    let proto = p[9];
    Ok(Packet {
        v6: false,
        proto,
        src,
        dst,
        what: if offset > 0 {
            What::Later(offset)
        } else {
            layer4(false, proto, &p[header..end], quoted)?
        },
        fragment: (more || offset > 0).then(|| u32::from(be16(p, 4))),
    })
}

fn parse6(p: &[u8], quoted: bool) -> Result<Packet<'_>, Malformed> {
    if p.len() < 40 {
        return Err(Malformed);
    }
    let end = if quoted {
        p.len()
    } else {
        40 + usize::from(be16(p, 4))
    };
    if end > p.len() {
        return Err(Malformed);
    }
    let (mut src, mut dst) = ([0; 16], [0; 16]);
    src.copy_from_slice(&p[8..24]);
    dst.copy_from_slice(&p[24..40]);
    let (mut proto, mut at) = (p[6], 40);
    let (mut fragment, mut later) = (None, 0);
    for headers in 0.. {
        // Hop-by-hop, routing, fragment, authentication, destination.
        if !matches!(proto, 0 | 43 | 44 | 51 | 60) {
            break;
        }
        if headers == MAX_HEADERS || at + 8 > end {
            return Err(Malformed);
        }
        let units = usize::from(p[at + 1]);
        let len = match proto {
            44 => {
                let field = be16(p, at + 2);
                later = field >> 3;
                if field & 0xfff9 != 0 {
                    fragment = Some(u32::from_be_bytes([
                        p[at + 4],
                        p[at + 5],
                        p[at + 6],
                        p[at + 7],
                    ]));
                }
                8
            }
            51 => (units + 2) * 4,
            _ => (units + 1) * 8,
        };
        proto = p[at];
        at += len;
        if at > end {
            return Err(Malformed);
        }
        if later > 0 {
            break;
        }
    }
    Ok(Packet {
        v6: true,
        proto,
        src,
        dst,
        what: if later > 0 {
            What::Later(later)
        } else {
            layer4(true, proto, &p[at..end], quoted)?
        },
        fragment,
    })
}

/// The header after the IP header. It must be whole, also in the first
/// fragment (RFC 7112): the rest of it can not come in a later one.
fn layer4(v6: bool, proto: u8, p: &[u8], quoted: bool) -> Result<What<'_>, Malformed> {
    let least = match (proto, quoted) {
        (TCP, false) => 20,
        (TCP | UDP, _) => 8,
        (ICMP, _) if !v6 => 8,
        (ICMP6, _) if v6 => 8,
        _ => return Ok(What::Other),
    };
    if p.len() < least {
        return Err(Malformed);
    }
    Ok(match proto {
        TCP => {
            if !quoted && p[12] >> 4 < 5 {
                return Err(Malformed);
            }
            What::Tcp {
                sport: be16(p, 0),
                dport: be16(p, 2),
                flags: p.get(13).copied().unwrap_or(0),
            }
        }
        UDP => What::Udp {
            sport: be16(p, 0),
            dport: be16(p, 2),
        },
        _ => match (v6, p[0]) {
            (false, 8) | (true, 128) => What::Echo {
                id: be16(p, 4),
                reply: false,
            },
            (false, 0) | (true, 129) => What::Echo {
                id: be16(p, 4),
                reply: true,
            },
            (false, 3 | 11 | 12) | (true, 1..=4) => What::Error(&p[8..]),
            _ => What::Icmp,
        },
    })
}
