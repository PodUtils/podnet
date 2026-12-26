//! The rules of `--allow-in`.

use std::net::IpAddr;
use std::str::FromStr;

use super::packet::{Addr, ICMP, ICMP6, TCP, UDP};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proto {
    All,
    Tcp,
    Udp,
    Icmp,
}

/// One rule: `tcp:PORT`, `udp:PORT`, `tcp:FIRST-LAST`, `icmp` (echo) or
/// `all`, each with `@NET` for the sources of one net.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowIn {
    proto: Proto,
    first: u16,
    last: u16,
    net: Option<(IpAddr, u8)>,
}

const FORMS: &str =
    "give tcp:PORT, udp:PORT, tcp:FIRST-LAST, icmp or all, and @NET for one source net";

impl FromStr for AllowIn {
    type Err = String;

    fn from_str(text: &str) -> Result<AllowIn, String> {
        let (what, net) = match text.split_once('@') {
            Some((what, net)) => (what, Some(parse_net(net)?)),
            None => (text, None),
        };
        let (proto, ports) = match what.split_once(':') {
            Some(("tcp", ports)) => (Proto::Tcp, Some(ports)),
            Some(("udp", ports)) => (Proto::Udp, Some(ports)),
            None if what == "icmp" => (Proto::Icmp, None),
            None if what == "all" => (Proto::All, None),
            _ => return Err(FORMS.into()),
        };
        let (first, last) = match ports {
            None => (0, u16::MAX),
            Some(ports) => {
                let (first, last) = ports.split_once('-').unwrap_or((ports, ports));
                let port = |p: &str| match p.parse::<u16>() {
                    Ok(n) if n > 0 => Ok(n),
                    _ => Err(format!("{p:?} is not a port; {FORMS}")),
                };
                (port(first)?, port(last)?)
            }
        };
        if first > last {
            return Err(format!("the port range {first}-{last} is empty"));
        }
        Ok(AllowIn {
            proto,
            first,
            last,
            net,
        })
    }
}

/// `ADDRESS` or `ADDRESS/BITS`, with the bits of the host cleared.
fn parse_net(text: &str) -> Result<(IpAddr, u8), String> {
    let fault = || format!("{text:?} is not a net (for example 100.96.0.0/12)");
    let (ip, bits) = text.split_once('/').unwrap_or((text, ""));
    let ip: IpAddr = ip.parse().map_err(|_| fault())?;
    let most = if ip.is_ipv4() { 32 } else { 128 };
    let bits = match bits {
        "" if !text.contains('/') => most,
        bits => bits.parse().ok().filter(|b| *b <= most).ok_or_else(fault)?,
    };
    let clear = |value: u128, size: u8| match bits {
        0 => 0,
        bits => value >> (size - bits) << (size - bits),
    };
    let ip = match ip {
        IpAddr::V4(ip) => IpAddr::V4((clear(u32::from(ip).into(), 32) as u32).into()),
        IpAddr::V6(ip) => IpAddr::V6(clear(ip.into(), 128).into()),
    };
    Ok((ip, bits))
}

impl std::fmt::Display for AllowIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.proto {
            Proto::All => f.write_str("all")?,
            Proto::Icmp => f.write_str("icmp")?,
            Proto::Tcp => write!(f, "tcp:{}", self.first)?,
            Proto::Udp => write!(f, "udp:{}", self.first)?,
        }
        if self.last > self.first && matches!(self.proto, Proto::Tcp | Proto::Udp) {
            write!(f, "-{}", self.last)?;
        }
        match self.net {
            Some((ip, bits)) => write!(f, "@{ip}/{bits}"),
            None => Ok(()),
        }
    }
}

impl AllowIn {
    /// Whether the rule opens the host for each source and each protocol.
    pub fn is_open(&self) -> bool {
        self.proto == Proto::All && self.net.is_none()
    }

    /// Whether the rule lets a new flow of `proto` from `remote` in, to the
    /// local port `port` (0 with no port).
    pub(super) fn matches(&self, v6: bool, proto: u8, port: u16, remote: &Addr) -> bool {
        let proto = match self.proto {
            Proto::All => true,
            Proto::Tcp => proto == TCP,
            Proto::Udp => proto == UDP,
            Proto::Icmp => proto == if v6 { ICMP6 } else { ICMP },
        };
        proto && (self.first..=self.last).contains(&port) && self.has_source(v6, remote)
    }

    /// Whether the rule lets each protocol from `remote` in.
    pub(super) fn is_all_of(&self, v6: bool, remote: &Addr) -> bool {
        self.proto == Proto::All && self.has_source(v6, remote)
    }

    fn has_source(&self, v6: bool, remote: &Addr) -> bool {
        let value = u128::from_be_bytes(*remote);
        let same = |net: u128, bits: u8| bits == 0 || (value ^ net) >> (128 - u32::from(bits)) == 0;
        match self.net {
            None => true,
            Some((IpAddr::V4(ip), bits)) => !v6 && same(u128::from(u32::from(ip)) << 96, bits),
            Some((IpAddr::V6(ip), bits)) => v6 && same(ip.into(), bits),
        }
    }
}
