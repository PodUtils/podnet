//! UDP ASSOCIATE for the door (T-098): one UDP socket of the door relays the
//! SOCKS5 datagrams (RFC 1928, section 7) of one client over the
//! [`Dial::datagrams`] of the door. The first valid datagram fixes the source
//! of the client; a datagram of another source is dropped. A fragment is
//! dropped. An answer is relayed only when it comes from an address that the
//! client sent to. A name in a datagram resolves with the resolver of this
//! host (the datagrams of a way take an address), or through a way
//! ([`Door::with_names`]). The association ends
//! when the client closes the control stream or when it is idle.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::Duration;

use crate::socks::{self, ProxyHost};
use anyhow::{Context as _, Result};
use pod_core::datagrams::{recv_from, send_to};
use pod_core::{Class, Target};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::UdpSocket;
use tokio::time::Instant;

use super::Door;

/// The idle time after which an association ends (the control stream of
/// the client may stay open with no traffic).
pub const IDLE: Duration = Duration::from_secs(300);
/// The most peers that one association may send to.
pub const MAX_PEERS: usize = 1024;
/// The time to resolve the name of a datagram.
const RESOLVE_LIMIT: Duration = Duration::from_secs(5);
/// A lookup holds the other datagrams of its association. So an association does not
/// ask again for a name that failed for the time that the lookup took, and for this
/// time at least: a dead name holds them for half of the time at most.
const FAILED_LEAST: Duration = Duration::from_secs(1);
/// How long an address of a way counts. When the next question fails, the old address
/// counts on.
const KNOWN_FOR: Duration = Duration::from_secs(60);
/// The largest datagram.
const MAX_DATAGRAM: usize = 65535;

/// Serve one UDP ASSOCIATE on the control stream `stream`: the reply with
/// the address of the relay socket, then the relay until the client closes
/// the control stream, or the association is idle.
pub(super) async fn associate<S>(door: &Door, stream: &mut S) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let datagrams = match door.dial.datagrams().await {
        Ok(datagrams) => datagrams,
        Err(e) => {
            // The kill switch of a group says "not allowed"; a way with no
            // datagrams says "command not supported".
            let code = if e.class == Class::Policy { 0x02 } else { 0x07 };
            socks::socks5_reply(stream, code, None).await?;
            return Ok(());
        }
    };
    let relay = UdpSocket::bind((door.udp_bind, 0))
        .await
        .context("the UDP socket of the door")?;
    socks::socks5_reply(stream, 0, Some(relay.local_addr()?)).await?;
    let mut names = Names::new(door);
    let mut client: Option<SocketAddr> = None;
    let mut peers: HashSet<SocketAddr> = HashSet::new();
    let (mut up, mut down) = (vec![0u8; MAX_DATAGRAM], vec![0u8; MAX_DATAGRAM]);
    let mut hold = [0u8; 64];
    let mut idle_at = Instant::now() + IDLE;
    loop {
        tokio::select! {
            got = relay.recv_from(&mut up) => {
                let (n, from) = got.context("the UDP socket of the door")?;
                if client.is_some_and(|c| c != from) {
                    continue;
                }
                let Some((host, port, payload)) = socks::socks5_udp_unwrap(&up[..n]) else {
                    continue;
                };
                let local = datagrams.local_addr().ok();
                let Some(to) = names.resolve(&host, port, local, &peers).await else {
                    continue;
                };
                if !peers.contains(&to) && peers.len() >= MAX_PEERS {
                    continue;
                }
                client.get_or_insert(from);
                peers.insert(to);
                idle_at = Instant::now() + IDLE;
                if let Err(e) = send_to(&*datagrams, payload, to).await {
                    tracing::debug!("a datagram of the door to {to}: {e}");
                }
            }
            back = recv_from(&*datagrams, &mut down) => {
                let (n, from) = back.context("the datagrams of the door")?;
                let Some(to) = client.filter(|_| peers.contains(&from)) else {
                    continue;
                };
                idle_at = Instant::now() + IDLE;
                let _ = relay.send_to(&wrap(from, &down[..n]), to).await;
            }
            closed = stream.read(&mut hold) => {
                // The client sends nothing on the control stream; its end
                // ends the association.
                if matches!(closed, Ok(0) | Err(_)) {
                    return Ok(());
                }
            }
            _ = tokio::time::sleep_until(idle_at) => return Ok(()),
        }
    }
}

/// The command 0x83 of `pod-proxy`: UDP in the stream.
pub const CMD_UDP_IN_STREAM: u8 = 0x83;

/// Serve UDP in the stream (T-329, the command 0x83 of `pod-proxy`) on
/// `stream`. The reply is the one of a UDP ASSOCIATE with the address
/// 0.0.0.0:0. Then each datagram in each direction is a frame: a length of
/// 2 bytes (big endian, at most 65535), then a SOCKS5 UDP datagram (RFC 1928,
/// section 7: RSV 2 bytes, FRAG 0, the address type, the address, the port,
/// the payload). No UDP socket is open for the client: a pipe carries the
/// frames. The rules of [`associate`] hold: no fragment, an answer only from
/// an address that the client sent to, at most [`MAX_PEERS`] peers, the end
/// when the client closes the stream or is idle for [`IDLE`]. An answer
/// that does not fit in a frame is dropped.
pub(super) async fn in_stream<S>(door: &Door, stream: &mut S) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let datagrams = match door.dial.datagrams().await {
        Ok(datagrams) => datagrams,
        Err(e) => {
            let code = if e.class == Class::Policy { 0x02 } else { 0x07 };
            socks::socks5_reply(stream, code, None).await?;
            return Ok(());
        }
    };
    socks::socks5_reply(stream, 0, None).await?;
    let mut names = Names::new(door);
    let mut peers: HashSet<SocketAddr> = HashSet::new();
    let mut down = vec![0u8; MAX_DATAGRAM];
    // A read into a buffer is safe to cancel; a frame is cut out of it.
    let mut held: Vec<u8> = Vec::new();
    let mut idle_at = Instant::now() + IDLE;
    loop {
        while let Some(frame) = take_frame(&mut held) {
            let Some((host, port, payload)) = socks::socks5_udp_unwrap(&frame) else {
                continue;
            };
            let local = datagrams.local_addr().ok();
            let Some(to) = names.resolve(&host, port, local, &peers).await else {
                continue;
            };
            if !peers.contains(&to) && peers.len() >= MAX_PEERS {
                continue;
            }
            peers.insert(to);
            idle_at = Instant::now() + IDLE;
            if let Err(e) = send_to(&*datagrams, payload, to).await {
                tracing::debug!("a datagram of the door to {to}: {e}");
            }
        }
        tokio::select! {
            read = stream.read_buf(&mut held) => {
                if matches!(read, Ok(0) | Err(_)) {
                    return Ok(());
                }
            }
            back = recv_from(&*datagrams, &mut down) => {
                let (n, from) = back.context("the datagrams of the door")?;
                if !peers.contains(&from) {
                    continue;
                }
                let datagram = wrap(from, &down[..n]);
                let Ok(len) = u16::try_from(datagram.len()) else {
                    continue;
                };
                idle_at = Instant::now() + IDLE;
                let mut frame = Vec::with_capacity(2 + datagram.len());
                frame.extend_from_slice(&len.to_be_bytes());
                frame.extend_from_slice(&datagram);
                stream.write_all(&frame).await?;
                stream.flush().await?;
            }
            _ = tokio::time::sleep_until(idle_at) => return Ok(()),
        }
    }
}

/// Cut the first whole frame off `held`: the length, then the datagram.
fn take_frame(held: &mut Vec<u8>) -> Option<Vec<u8>> {
    let len = usize::from(u16::from_be_bytes([*held.first()?, *held.get(1)?]));
    if held.len() < 2 + len {
        return None;
    }
    let frame = held[2..2 + len].to_vec();
    held.drain(..2 + len);
    Some(frame)
}

/// The names of the datagrams of one association.
struct Names<'a> {
    door: &'a Door,
    /// The names that a way resolved, and the time of the next question
    /// ([`KNOWN_FOR`]): each lookup there opens a socket.
    known: HashMap<(String, u16), (SocketAddr, Instant)>,
    /// The names with no address, and the time of the next question ([`FAILED_LEAST`]).
    failed: HashMap<(String, u16), Instant>,
}

impl Names<'_> {
    fn new(door: &Door) -> Names<'_> {
        Names {
            door,
            known: HashMap::new(),
            failed: HashMap::new(),
        }
    }

    /// The address of a datagram; `None`: the datagram is dropped. The rules see
    /// each address that is not in `peers`, and each name.
    async fn resolve(
        &mut self,
        host: &ProxyHost,
        port: u16,
        local: Option<SocketAddr>,
        peers: &HashSet<SocketAddr>,
    ) -> Option<SocketAddr> {
        let target = match host {
            ProxyHost::Ip(ip) => Target::Addr(SocketAddr::new(*ip, port)),
            ProxyHost::Domain(name) => crate::host::target(name, port).ok()?,
        };
        let key = match &target {
            Target::Addr(to) if peers.contains(to) => return Some(*to),
            Target::Addr(to) => return self.lets(&target, None).then_some(*to),
            Target::Name { host, .. } => (host.clone(), port),
        };
        let now = Instant::now();
        let old = self.known.get(&key).copied();
        if let Some((known, _)) = old.filter(|(_, until)| now < *until) {
            return Some(known);
        }
        if !self.lets(&target, None) {
            return None;
        }
        // The rules can be other ones than at the last question.
        let old = old.map(|(known, _)| known);
        let old = old.filter(|at| self.lets(&target, Some(*at)));
        if self.failed.get(&key).is_some_and(|until| now < *until) {
            return old;
        }
        let lookup = tokio::time::timeout(RESOLVE_LIMIT, self.lookup(&key, local));
        let (found, on_way) = lookup.await.unwrap_or((None, false));
        self.failed.retain(|_, until| now < *until);
        match found {
            Some(to) if on_way && (old.is_some() || self.known.len() < MAX_PEERS) => {
                self.known.insert(key, (to, Instant::now() + KNOWN_FOR));
            }
            None if self.failed.len() < MAX_PEERS => {
                let end = Instant::now();
                let rest = (end - now).clamp(FAILED_LEAST, RESOLVE_LIMIT);
                self.failed.insert(key, end + rest);
            }
            _ => {}
        }
        found.or(old)
    }

    /// True when the rules let a datagram to `target` go, with the address `found`
    /// that a lookup gave.
    fn lets(&self, target: &Target, found: Option<SocketAddr>) -> bool {
        let lets = self.door.datagrams.as_ref();
        let lets = lets.is_none_or(|lets| lets(target, found));
        if !lets {
            tracing::debug!("a datagram of the door to {target}: a rule refuses it");
        }
        lets
    }

    /// Ask for the address of a name, and say whether a way gave it.
    /// The address has the family of the socket when the name has one: a socket
    /// on `0.0.0.0` cannot send to `::1`, and `localhost` can give `::1` first.
    /// A socket on `[::]` takes the first address.
    async fn lookup(
        &self,
        (name, port): &(String, u16),
        local: Option<SocketAddr>,
    ) -> (Option<SocketAddr>, bool) {
        let target = Target::Name {
            host: name.clone(),
            port: *port,
        };
        let lets = |at: &SocketAddr| self.lets(&target, Some(*at));
        if let Some(names) = &self.door.names {
            match names.datagrams_to(&target).await {
                Ok((_, mut found)) => {
                    found.retain(lets);
                    return (pick(&found, local), true);
                }
                Err(e) if e.class == Class::Unsupported => {}
                Err(e) => {
                    tracing::debug!("a datagram of the door to {target}: {e}");
                    return (None, true);
                }
            }
        }
        let found = tokio::net::lookup_host((name.as_str(), *port)).await;
        let mut found: Vec<SocketAddr> = found.map(Iterator::collect).unwrap_or_default();
        found.retain(lets);
        (pick(&found, local), false)
    }
}

/// The first address of the family of `local`, else the first address.
fn pick(found: &[SocketAddr], local: Option<SocketAddr>) -> Option<SocketAddr> {
    let same = |a: &&SocketAddr| match local {
        Some(l) if l.ip().is_unspecified() && l.is_ipv6() => true,
        Some(l) => l.is_ipv4() == a.is_ipv4(),
        None => true,
    };
    found.iter().find(same).or(found.first()).copied()
}

/// The SOCKS5 datagram for an answer of `from`.
fn wrap(from: SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0, 0];
    match from {
        SocketAddr::V4(a) => {
            out.push(0x01);
            out.extend_from_slice(&a.ip().octets());
        }
        SocketAddr::V6(a) => {
            out.push(0x04);
            out.extend_from_slice(&a.ip().octets());
        }
    }
    out.extend_from_slice(&from.port().to_be_bytes());
    out.extend_from_slice(payload);
    out
}

#[cfg(test)]
#[path = "udp_tests.rs"]
mod tests;
