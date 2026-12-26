//! Whether a guest is still there: the TCP keepalive of its stack.
//!
//! A flow ends when its guest is gone, not when it is silent:
//!
//! * The stack asks the guest after [`Limits::every`] with no packet. A
//!   program that closed a flow for good is forgotten by its kernel after 60 s
//!   (`tcp_fin_timeout` of Linux): the kernel answers the next question with
//!   a RST, and the flow ends. A real half-close (the end of the input of
//!   `ssh`, a long upload with a late answer) gets an ACK and stays.
//! * A guest that sends no packet for [`Limits::gone`] is gone. A guest can
//!   stand still for 10 min while its disk is busy: it keeps its flows.
//! * A guest that does not read its wire stops the timers of the stack. So
//!   the pump also ends the silent flows when no packet of any kind came from
//!   the guest for [`Limits::gone`].
//! * After the end of its read side, a stream of the stack does not show
//!   its reset. So the pump looks at the packets of the guest for a flow
//!   that is half closed (`hears`). The guest that forgot a flow sent each of
//!   its bytes before: the far side still gets them.
//! * A new peer of the wire can be the same guest (its link went down and up,
//!   its wire was opened again) or another kernel. The router cannot know it
//!   from the wire, and it sends no question of its own: the keepalive finds
//!   it. Its numbers are the ones of the flow, so a connection tracker in the
//!   guest (a NAT for containers) passes it to the container that has the
//!   flow. A kernel that does not have the flow answers with a RST.

use std::net::Ipv4Addr;
use std::time::Duration;

use podnet_netns::flows::{Flows, KEEPALIVE, PEER_GONE};

use super::pump::SynKey;

/// The keepalive of a guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The time with no packet before a question, and between two.
    pub every: Duration,
    /// The time with no packet after which the guest is gone.
    pub gone: Duration,
    /// The time that the stack holds a dropped stream with no progress.
    pub linger: Duration,
}

/// The FIN-WAIT-2 time of Linux (`tcp_fin_timeout`).
const LINGER: Duration = Duration::from_secs(60);

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            every: KEEPALIVE,
            gone: PEER_GONE,
            linger: LINGER,
        }
    }
}

impl Limits {
    /// The peers of a WireGuard server: a telephone sleeps for hours, and
    /// each question wakes it. 2 h 4 min is the time that a NAT must keep an
    /// idle TCP flow (RFC 5382, REQ-5).
    pub const ROAMING: Limits = Limits {
        every: Duration::from_secs(20 * 60),
        gone: Duration::from_secs(124 * 60),
        linger: LINGER,
    };
}

/// The parts of a TCP packet that the owner of a flow looks at.
pub(super) struct Segment {
    /// (source, source port, destination, destination port).
    pub(super) key: SynKey,
    pub(super) seq: u32,
    pub(super) reset: bool,
    /// The number that it acknowledges.
    pub(super) ack: Option<u32>,
    /// The number after its FIN.
    pub(super) fin: Option<u32>,
}

/// The parts of `packet`. None: it is not an IPv4 packet of TCP.
pub(super) fn segment(packet: &[u8]) -> Option<Segment> {
    if packet.len() < 40 || packet[0] >> 4 != 4 || packet[9] != 6 {
        return None;
    }
    let ihl = usize::from(packet[0] & 0x0f) * 4;
    let tcp = packet.get(ihl..ihl + 20)?;
    let ip = |at: usize| Ipv4Addr::new(packet[at], packet[at + 1], packet[at + 2], packet[at + 3]);
    let port = |at: usize| u16::from_be_bytes([tcp[at], tcp[at + 1]]);
    let number = |at: usize| u32::from_be_bytes([tcp[at], tcp[at + 1], tcp[at + 2], tcp[at + 3]]);
    let flag = |bit: u8| tcp[13] & bit != 0;
    let head = ihl + usize::from(tcp[12] >> 4) * 4;
    let bytes = usize::from(u16::from_be_bytes([packet[2], packet[3]])).saturating_sub(head);
    Some(Segment {
        key: (ip(12), port(0), ip(16), port(2)),
        seq: number(4),
        reset: flag(0x04),
        ack: flag(0x10).then(|| number(8)),
        fin: flag(0x01).then(|| number(4).wrapping_add(bytes as u32).wrapping_add(1)),
    })
}

/// True for a TCP packet with a FIN or a RST.
pub(super) fn ends(packet: &[u8]) -> bool {
    let ihl = packet.first().map_or(0, |b| usize::from(b & 0x0f) * 4);
    packet.get(9) == Some(&6) && packet.get(ihl + 13).is_some_and(|flags| flags & 0x05 != 0)
}

/// Look at a packet of the guest. A RST says that the guest forgot the flow. A
/// stream shows no reset after the end of its read side, and the copy can still
/// have that end before it, behind the bytes of a slow far side: so the word
/// counts at each time. The flow ends when the far side has each byte. The
/// stack handles the RST of a flow that is not half closed.
///
/// False: the stack must not get the packet. It is the RST of a guest that
/// ended the flow before ([`Entry::is_late`]), and the stack would drop what it
/// still holds for a slow far side.
///
/// [`Entry::is_late`]: podnet_netns::flows::Entry::is_late
#[must_use]
pub(super) fn hears(packet: &[u8], flows: &Flows<SynKey>) -> bool {
    if !flows.has_halves() && !ends(packet) {
        return true;
    }
    let Some(segment) = segment(packet) else {
        return true;
    };
    let Some(entry) = flows.get(&segment.key) else {
        return true;
    };
    entry.hear();
    if let Some(end) = segment.fin {
        entry.peer_ended(end);
    }
    if segment.reset {
        entry.lose();
    }
    !(segment.reset && entry.is_late(segment.seq))
}
#[cfg(test)]
mod tests {
    use super::*;
    use podnet_netns::flows::OnError;

    const GUEST: Ipv4Addr = Ipv4Addr::new(10, 66, 0, 4);
    const FAR: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 7);

    fn key(port: u16) -> SynKey {
        (GUEST, port, FAR, 443)
    }

    /// A packet of the guest for `key` with `bytes` of data.
    fn packet(key: &SynKey, seq: u32, ack: u32, flags: u8, bytes: usize) -> Vec<u8> {
        let mut p = vec![0u8; 40 + bytes];
        p[0] = 0x45;
        p[2..4].copy_from_slice(&(40 + bytes as u16).to_be_bytes());
        p[9] = 6;
        p[12..16].copy_from_slice(&key.0.octets());
        p[16..20].copy_from_slice(&key.2.octets());
        p[20..22].copy_from_slice(&key.1.to_be_bytes());
        p[22..24].copy_from_slice(&key.3.to_be_bytes());
        p[24..28].copy_from_slice(&seq.to_be_bytes());
        p[28..32].copy_from_slice(&ack.to_be_bytes());
        p[32] = 5 << 4;
        p[33] = flags;
        p
    }

    /// The parts of each kind of packet: (flags, sequence number, bytes) and
    /// (reset, acknowledged number, number after the FIN).
    #[test]
    fn the_parts_of_a_packet() {
        for (flags, seq, bytes, want) in [
            (0x10, 7, 3, (false, Some(99), None)),
            (0x11, 7, 3, (false, Some(99), Some(11))),
            (0x11, u32::MAX, 0, (false, Some(99), Some(0))),
            (0x04, 7, 0, (true, None, None)),
        ] {
            let got = segment(&packet(&key(1), seq, 99, flags, bytes)).unwrap();
            assert_eq!(got.key, key(1));
            assert_eq!((got.reset, got.ack, got.fin), want, "flags {flags:#x}");
            let packet = packet(&key(1), seq, 99, flags, bytes);
            let last = want.0 || want.2.is_some();
            assert_eq!(ends(&packet), last, "flags {flags:#x}");
        }
        assert!(segment(&[0x45; 39]).is_none());
        assert!(!ends(&[]) && !ends(&[0x4f; 40]));
    }

    /// A RST ends a half-closed flow when the far side has each byte: its
    /// stream shows no reset. The stack handles the RST of each other flow.
    #[tokio::test(start_paused = true)]
    async fn a_reset_ends_a_half_closed_flow() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let flows = Flows::new("the test");
        let ended = |flow| async move {
            let gone = podnet_netns::flows::Flow::client_gone(flow, None);
            tokio::time::timeout(Duration::ZERO, gone).await.is_ok()
        };
        let (whole, half) = (flows.open(key(1), 0), flows.open(key(2), 0));
        let (near, far) = tokio::io::duplex(8);
        drop(far);
        let mut near = half.watch(near, OnError::SendOn);
        assert_eq!(near.read(&mut [0u8; 1]).await.unwrap(), 0);
        for port in [1, 2] {
            assert!(hears(&packet(&key(port), 9, 0, 0x14, 0), &flows));
        }
        assert!(!ended(&half).await, "the far side does not have each byte");
        let (upstream, _far) = tokio::io::duplex(8);
        half.far(upstream).shutdown().await.unwrap();
        assert!(ended(&half).await);
        assert!(!ended(&whole).await);
    }
}
