//! The veth wire of a guest (T-248): `veth:NAME`. The operator makes a veth
//! pair, puts one end in the guest (a container, a namespace) and leaves the
//! end `NAME` in the namespace of the router, with no address. The router
//! sets `NAME` up and reads its Ethernet frames with an `AF_PACKET` socket.
//!
//! The frames are those of the veth wire of `pod-hold`: the router answers
//! ARP for its address in the guest net (the first host) with the MAC address
//! `GATEWAY_MAC`, so the kernel of the router drops the frames of the guest to
//! the gateway, and only the packet socket reads them. The router learns the
//! MAC address of each guest address from its frames, and sends a packet to a
//! guest address with no MAC address to nowhere: the guest opens each flow,
//! so its address is known first.
//!
//! An address keeps the first MAC address that it came with while it is in
//! use (T-347): a frame of a known address from another MAC address is
//! dropped, until the address is idle for [`MAC_IDLE`]. So a guest on a
//! shared wire cannot take the address of another guest. The table holds
//! [`MACS_MAX`] addresses; at the limit an idle address goes out, and a new
//! address waits when no address is idle.
//!
//! A guest kernel with segmentation offloads on (the default of veth) sends
//! one frame of up to 64 KiB for many TCP segments, with a partial checksum.
//! The wire takes frames up to [`PACKET_MAX`], and the stack does not check
//! the checksums of the guest.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pod_hold::netns::{take_frame, Frame, ETH_HEADER, GATEWAY_MAC};

use super::wire::PACKET_MAX;
use super::GuestNet;

/// The most guest addresses that a wire keeps a MAC address for. At the
/// limit, an idle address goes out; a new address waits when none is idle.
pub const MACS_MAX: usize = 4096;
/// The time with no frame after which the MAC address of a guest address
/// can change, and its place can go to another address.
pub const MAC_IDLE: Duration = Duration::from_secs(60);
/// The longest frame that a read takes.
pub const FRAME_MAX: usize = PACKET_MAX + ETH_HEADER;
/// On a wire with one peer: the packets that wait for the MAC address of
/// one guest address. At the limit the oldest goes.
pub const HELD_MAX: usize = 32;
/// The time that a packet waits for the MAC address of its guest.
pub const HELD_TTL: Duration = Duration::from_secs(30);
/// The time between two ARP requests for a guest address that packets wait
/// for.
pub const ASK_EVERY: Duration = Duration::from_millis(200);
/// The guest addresses that packets wait for at one time.
const HELD_ADDRESSES: usize = 16;

/// Where one packet of the stack goes ([`Frames::route`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    /// Send it after this Ethernet header.
    Header([u8; ETH_HEADER]),
    /// It waits for the MAC address of its guest; send this ARP request now,
    /// if any.
    Held(Option<Vec<u8>>),
    /// It goes nowhere.
    Drop,
}

/// The packets that wait for the MAC address of one guest address.
struct Held {
    packets: VecDeque<(Vec<u8>, Instant)>,
    asked: Option<Instant>,
}

/// What one frame of the guest gives.
#[derive(Debug, PartialEq, Eq)]
pub enum Take {
    /// An IP packet of this length, in the buffer of the caller.
    Packet(usize),
    /// A frame to send back at once (the ARP reply for the gateway).
    Reply(Vec<u8>),
    /// Not for the router.
    Drop,
}

/// The frames of a veth wire: the ARP answer and the MAC addresses of the
/// guests.
pub struct Frames {
    net: GuestNet,
    /// The MAC address of each guest address, and the time of its last
    /// frame.
    macs: Mutex<HashMap<Ipv4Addr, ([u8; 6], Instant)>>,
    /// The buffer of a read: one reader at a time.
    pub(super) frame: Mutex<Vec<u8>>,
    /// A wire with one peer (`unix-eth:`): a packet to a guest address with
    /// no MAC address waits ([`HELD_MAX`], [`HELD_TTL`]), and the router asks
    /// ARP for that address at once and each [`ASK_EVERY`]. The ARP reply of
    /// the guest (or any frame of it) teaches its MAC address, and the
    /// packets that wait go at the next [`Frames::resolve`]. So the first SYN
    /// of a flow to the guest (`publish`) reaches the guest as soon as its
    /// interface is up, with no wait for the backoff of the stack. (A Linux
    /// guest drops a TCP segment that came to the broadcast address, so a
    /// flood does not work.)
    ask: bool,
    held: Mutex<HashMap<Ipv4Addr, Held>>,
}

impl Frames {
    pub fn new(net: GuestNet) -> Frames {
        Frames {
            net,
            macs: Mutex::new(HashMap::new()),
            frame: Mutex::new(vec![0; FRAME_MAX]),
            ask: false,
            held: Mutex::new(HashMap::new()),
        }
    }

    /// The frames of a wire with one peer (`unix-eth:`).
    pub fn point_to_point(net: GuestNet) -> Frames {
        Frames {
            ask: true,
            ..Frames::new(net)
        }
    }

    /// Learn the MAC address of `ip` from a frame at `now`. False when the
    /// frame must be dropped: `ip` is in use with another MAC address, or
    /// the table is full of addresses in use.
    pub(super) fn learn_at(&self, ip: Ipv4Addr, mac: &[u8], now: Instant) -> bool {
        let Ok(mac) = <[u8; 6]>::try_from(mac) else {
            return true;
        };
        if !self.net.contains(ip) || mac[0] & 1 == 1 {
            return true;
        }
        let idle = |at: &Instant| now.saturating_duration_since(*at) >= MAC_IDLE;
        let mut macs = self.macs.lock().unwrap_or_else(|e| e.into_inner());
        let full = macs.len() >= MACS_MAX;
        match macs.get_mut(&ip) {
            Some((known, at)) if *known == mac => {
                *at = now;
                return true;
            }
            Some((_, at)) if !idle(at) => {
                tracing::debug!(
                    "veth: {ip} is in use by another MAC address: the frame is dropped"
                );
                return false;
            }
            Some(_) => {}
            None if full => {
                macs.retain(|_, (_, at)| !idle(at));
                if macs.len() >= MACS_MAX {
                    tracing::debug!("veth: {MACS_MAX} addresses are in use: {ip} waits");
                    return false;
                }
            }
            None => {}
        }
        macs.insert(ip, (mac, now));
        true
    }

    /// The MAC address of the guest address `ip`, when the wire knows it.
    pub fn mac_of(&self, ip: Ipv4Addr) -> Option<[u8; 6]> {
        let macs = self.macs.lock().unwrap_or_else(|e| e.into_inner());
        macs.get(&ip).map(|(mac, _)| *mac)
    }

    /// Take one frame of the guest. An IP packet goes into `out`.
    pub fn take(&self, frame: &[u8], out: &mut [u8]) -> Take {
        if self.ask {
            if let Some((ip, mac)) = arp_answer(frame, self.net.gateway()) {
                self.learn_at(ip, &mac, Instant::now());
                return Take::Drop;
            }
        }
        // An IPv4 packet to a broadcast or multicast MAC address is dropped:
        // the router routes no broadcast, and it answers no such packet (no
        // RST, no ICMP; RFC 1122, 3.2.2).
        if frame.len() >= ETH_HEADER && frame[12..14] == ETH_P_IP.to_be_bytes() && frame[0] & 1 == 1
        {
            return Take::Drop;
        }
        // The common frame, an IPv4 packet to the gateway, with one copy
        // (the rules of `take_frame`, which the other frames take).
        if frame.len() >= ETH_HEADER + 20
            && frame.len() <= PACKET_MAX + ETH_HEADER
            && frame[12..14] == ETH_P_IP.to_be_bytes()
            && frame[ETH_HEADER] >> 4 == 4
            && frame[6..12] != GATEWAY_MAC
            && frame[0..6] == GATEWAY_MAC
        {
            let total = usize::from(u16::from_be_bytes([frame[16], frame[17]]));
            if total < 20 || total > frame.len() - ETH_HEADER || total > out.len() {
                return Take::Drop;
            }
            let src = Ipv4Addr::new(frame[26], frame[27], frame[28], frame[29]);
            if !self.learn_at(src, &frame[6..12], Instant::now()) {
                return Take::Drop;
            }
            out[..total].copy_from_slice(&frame[ETH_HEADER..ETH_HEADER + total]);
            return Take::Packet(total);
        }
        match take_frame(frame, self.net.gateway(), PACKET_MAX) {
            Frame::Ip(packet) => {
                if packet[0] >> 4 == 4 && packet.len() >= 20 {
                    let src = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
                    if !self.learn_at(src, &frame[6..12], Instant::now()) {
                        return Take::Drop;
                    }
                }
                if packet.len() > out.len() {
                    return Take::Drop;
                }
                out[..packet.len()].copy_from_slice(&packet);
                Take::Packet(packet.len())
            }
            Frame::Reply(reply) => {
                // The reply goes to the sender: its MAC and its address.
                let ip = Ipv4Addr::new(reply[38], reply[39], reply[40], reply[41]);
                if !self.learn_at(ip, &reply[0..6], Instant::now()) {
                    return Take::Drop;
                }
                Take::Reply(reply)
            }
            Frame::Drop => Take::Drop,
        }
    }

    /// The frame of one IPv4 packet of the stack; `None` when the wire does
    /// not know the MAC address of its destination. On a wire with one peer
    /// that frame is the ARP request for it, and the packet waits.
    pub fn frame(&self, packet: &[u8]) -> Option<Vec<u8>> {
        match self.route(packet, Instant::now()) {
            Route::Header(header) => {
                let mut frame = Vec::with_capacity(ETH_HEADER + packet.len());
                frame.extend_from_slice(&header);
                frame.extend_from_slice(packet);
                Some(frame)
            }
            Route::Held(ask) => ask,
            Route::Drop => None,
        }
    }

    /// Where one IPv4 packet of the stack goes at `now`: the Ethernet header
    /// to send it with, or (on a wire with one peer) the queue of its guest
    /// until the wire knows the MAC address.
    pub fn route(&self, packet: &[u8], now: Instant) -> Route {
        if packet.len() < 20 || packet[0] >> 4 != 4 {
            return Route::Drop;
        }
        let dst = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
        if let Some(mac) = self.mac_of(dst) {
            return Route::Header(header(mac));
        }
        if !self.ask || !self.net.contains(dst) || dst == self.net.gateway() {
            return Route::Drop;
        }
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if !held.contains_key(&dst) && held.len() >= HELD_ADDRESSES {
            return Route::Drop;
        }
        let entry = held.entry(dst).or_insert_with(|| Held {
            packets: VecDeque::new(),
            asked: None,
        });
        if entry.packets.len() >= HELD_MAX {
            entry.packets.pop_front();
        }
        entry.packets.push_back((packet.to_vec(), now));
        if entry
            .asked
            .is_some_and(|at| now.saturating_duration_since(at) < ASK_EVERY)
        {
            return Route::Held(None);
        }
        entry.asked = Some(now);
        Route::Held(Some(arp_request(self.net.gateway(), dst)))
    }

    /// The frames to send at `now` for the packets that wait: each packet
    /// whose guest the wire knows now, and an ARP request for each other
    /// guest address each [`ASK_EVERY`]. A packet older than [`HELD_TTL`]
    /// goes.
    pub fn resolve(&self, now: Instant) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if !self.ask {
            return out;
        }
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_empty() {
            return out;
        }
        held.retain(|ip, entry| {
            entry
                .packets
                .retain(|(_, at)| now.saturating_duration_since(*at) < HELD_TTL);
            if entry.packets.is_empty() {
                return false;
            }
            if let Some(mac) = self.mac_of(*ip) {
                let header = header(mac);
                for (packet, _) in entry.packets.drain(..) {
                    let mut frame = Vec::with_capacity(ETH_HEADER + packet.len());
                    frame.extend_from_slice(&header);
                    frame.extend_from_slice(&packet);
                    out.push(frame);
                }
                return false;
            }
            if entry
                .asked
                .is_none_or(|at| now.saturating_duration_since(at) >= ASK_EVERY)
            {
                entry.asked = Some(now);
                out.push(arp_request(self.net.gateway(), *ip));
            }
            true
        });
        out
    }

    /// True when packets wait for the MAC address of a guest.
    pub fn holds(&self) -> bool {
        self.ask
            && !self
                .held
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
    }
}

/// The Ethernet header of an IPv4 frame from the gateway to `mac`.
fn header(mac: [u8; 6]) -> [u8; ETH_HEADER] {
    let mut out = [0u8; ETH_HEADER];
    out[0..6].copy_from_slice(&mac);
    out[6..12].copy_from_slice(&GATEWAY_MAC);
    out[12..14].copy_from_slice(&ETH_P_IP.to_be_bytes());
    out
}

const ETH_P_ARP: u16 = 0x0806;
const ETH_P_IP: u16 = 0x0800;

/// The ARP request of the gateway for `ip` (a frame to each host).
pub fn arp_request(gateway: Ipv4Addr, ip: Ipv4Addr) -> Vec<u8> {
    let mut out = Vec::with_capacity(60);
    out.extend_from_slice(&[0xff; 6]);
    out.extend_from_slice(&GATEWAY_MAC);
    out.extend_from_slice(&ETH_P_ARP.to_be_bytes());
    out.extend_from_slice(&[0, 1, 8, 0, 6, 4, 0, 1]);
    out.extend_from_slice(&GATEWAY_MAC);
    out.extend_from_slice(&gateway.octets());
    out.extend_from_slice(&[0; 6]);
    out.extend_from_slice(&ip.octets());
    out.resize(60, 0);
    out
}

/// The sender of an ARP reply to the gateway: its address and its MAC
/// address.
fn arp_answer(frame: &[u8], gateway: Ipv4Addr) -> Option<(Ipv4Addr, [u8; 6])> {
    if frame.len() < ETH_HEADER + 28
        || frame[0..6] != GATEWAY_MAC
        || frame[12..14] != ETH_P_ARP.to_be_bytes()
    {
        return None;
    }
    let arp = &frame[ETH_HEADER..];
    if arp[0..8] != [0, 1, 8, 0, 6, 4, 0, 2] || arp[24..28] != gateway.octets() {
        return None;
    }
    let mac: [u8; 6] = arp[8..14].try_into().ok()?;
    Some((Ipv4Addr::new(arp[14], arp[15], arp[16], arp[17]), mac))
}

fn last_os(what: &str) -> io::Error {
    let e = io::Error::last_os_error();
    io::Error::new(e.kind(), format!("{what}: {e}"))
}

const ETH_P_ALL: u16 = 0x0003;
const PACKET_IGNORE_OUTGOING: libc::c_int = 23;

/// Set the interface `name` up and open a packet socket of its frames (not
/// blocking).
pub fn open_veth(name: &str) -> io::Result<OwnedFd> {
    let c_name = std::ffi::CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a name with a NUL"))?;
    // SAFETY: a C string that lives for the call.
    let index = unsafe { libc::if_nametoindex(c_name.as_ptr()) };
    if index == 0 {
        return Err(last_os(&format!("the interface {name:?}")));
    }
    let proto = ETH_P_ALL.to_be();
    // SAFETY: a socket with constant arguments.
    let fd = unsafe {
        libc::socket(
            libc::AF_PACKET,
            libc::SOCK_RAW | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            libc::c_int::from(proto),
        )
    };
    if fd < 0 {
        return Err(last_os("packet socket"));
    }
    // SAFETY: a new descriptor that nothing else owns.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut ifr = pod_hold::netns::ifreq_for(name);
    // SAFETY: SIOCGIFFLAGS and SIOCSIFFLAGS with a valid ifreq.
    unsafe {
        if libc::ioctl(fd, libc::SIOCGIFFLAGS as _, &mut ifr as *mut libc::ifreq) < 0 {
            return Err(last_os("ioctl SIOCGIFFLAGS"));
        }
        ifr.ifr_ifru.ifru_flags |= libc::IFF_UP as libc::c_short;
        if libc::ioctl(fd, libc::SIOCSIFFLAGS as _, &mut ifr as *mut libc::ifreq) < 0 {
            return Err(last_os("ioctl SIOCSIFFLAGS"));
        }
    }
    // SAFETY: a zeroed sockaddr_ll is valid.
    let mut addr: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
    addr.sll_family = libc::AF_PACKET as libc::c_ushort;
    addr.sll_protocol = proto;
    addr.sll_ifindex = index as libc::c_int;
    // SAFETY: `addr` is a valid sockaddr_ll.
    let rc = unsafe {
        libc::bind(
            owned.as_raw_fd(),
            std::ptr::from_ref(&addr).cast(),
            std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        return Err(last_os("bind the packet socket"));
    }
    // The frames that the router sends do not come back. A kernel before
    // 4.20 has no such option; `take_frame` drops them too.
    let one: libc::c_int = 1;
    // SAFETY: an int that lives for the call.
    unsafe {
        libc::setsockopt(
            owned.as_raw_fd(),
            libc::SOL_PACKET,
            PACKET_IGNORE_OUTGOING,
            std::ptr::from_ref(&one).cast(),
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    Ok(owned)
}
