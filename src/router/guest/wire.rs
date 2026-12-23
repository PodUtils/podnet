//! The wire of a guest (T-248): a source and a sink of IP packets, one
//! packet for each read and each write. The wire is a TUN device
//! (`tun:NAME`), a unix socket of type `SOCK_SEQPACKET` (`unix:/PATH`),
//! where each message is one IPv4 packet, a unix socket of type
//! `SOCK_SEQPACKET` where each message is one Ethernet frame (`unix-eth:/PATH`:
//! the `bess` transport of the vector driver of User-Mode Linux, a QEMU
//! `dgram`/`stream` peer that sends frames), or one end of a veth pair
//! (`veth:NAME`), where each read and write is one Ethernet frame
//! ([`super::veth`]).

use std::fmt;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{bail, Context, Result};
use tokio::io::unix::AsyncFd;

use super::veth::{Frames, Route, Take};

/// The longest packet that a read takes.
pub const PACKET_MAX: usize = 65536;

/// The wire of a guest, as the file names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireSpec {
    /// `unix:/PATH`: the router listens on a `SOCK_SEQPACKET` socket. One
    /// guest is connected at a time; a new connection replaces the old one.
    Unix(PathBuf),
    /// `unix-eth:/PATH`: as `unix:`, but each message is one Ethernet frame.
    /// The router answers ARP for the gateway and strips the Ethernet header
    /// ([`super::veth::Frames`]), as on a `veth:` wire.
    UnixEth(PathBuf),
    /// `tun:NAME`: the router opens the TUN device `NAME`. The operator
    /// sets its address and its routes.
    Tun(String),
    /// `veth:NAME`: the router reads the frames of the interface `NAME` (one
    /// end of a veth pair, with no address) with a packet socket.
    Veth(String),
    /// A socket pair that a command of podnet holds (`podnet wg serve`): the
    /// command gives [`Opened::Packets`] itself. The text is its label.
    Held(String),
}

impl FromStr for WireSpec {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        if let Some(path) = text.strip_prefix("unix-eth:") {
            if path.is_empty() || path.contains('\0') {
                bail!("give unix-eth:/PATH");
            }
            return Ok(WireSpec::UnixEth(PathBuf::from(path)));
        }
        if let Some(path) = text.strip_prefix("unix:") {
            if path.is_empty() || path.contains('\0') {
                bail!("give unix:/PATH");
            }
            return Ok(WireSpec::Unix(PathBuf::from(path)));
        }
        if let Some(name) = text.strip_prefix("tun:") {
            if name.is_empty() || name.len() >= libc::IF_NAMESIZE || name.contains(['\0', '/']) {
                bail!("give tun:NAME (1 to 15 bytes, no /)");
            }
            return Ok(WireSpec::Tun(name.to_string()));
        }
        if let Some(name) = text.strip_prefix("veth:") {
            if name.is_empty() || name.len() >= libc::IF_NAMESIZE || name.contains(['\0', '/']) {
                bail!("give veth:NAME (1 to 15 bytes, no /)");
            }
            return Ok(WireSpec::Veth(name.to_string()));
        }
        bail!("{text:?}: give unix:/PATH, unix-eth:/PATH, tun:NAME or veth:NAME")
    }
}

impl fmt::Display for WireSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireSpec::Unix(path) => write!(f, "unix:{}", path.display()),
            WireSpec::UnixEth(path) => write!(f, "unix-eth:{}", path.display()),
            WireSpec::Tun(name) => write!(f, "tun:{name}"),
            WireSpec::Veth(name) => write!(f, "veth:{name}"),
            WireSpec::Held(label) => f.write_str(label),
        }
    }
}

/// A wire that is open.
pub enum Opened {
    /// A descriptor of packets: the TUN, or one end of a socket pair.
    Packets(OwnedFd),
    /// The listener of a `unix:` wire.
    Listener(OwnedFd),
    /// The listener of a `unix-eth:` wire: each connection carries frames.
    FrameListener(OwnedFd),
    /// A packet socket of Ethernet frames: the `veth:` wire.
    Frames(OwnedFd),
}

impl WireSpec {
    /// Open the wire. A `unix:` path that a router serves is an error unless
    /// `replace`; an old socket file that nothing serves is removed.
    pub fn open(&self, replace: bool) -> Result<Opened> {
        match self {
            WireSpec::Unix(path) => {
                crate::net::claim_socket_path(path, replace)?;
                bind_seqpacket(path)
                    .map(Opened::Listener)
                    .with_context(|| format!("unix:{}", path.display()))
                    .map_err(crate::net::bind_fault_unix(path))
            }
            WireSpec::UnixEth(path) => {
                crate::net::claim_socket_path(path, replace)?;
                bind_seqpacket(path)
                    .map(Opened::FrameListener)
                    .with_context(|| format!("unix-eth:{}", path.display()))
                    .map_err(crate::net::bind_fault_unix(path))
            }
            WireSpec::Tun(name) => open_tun(name)
                .map(Opened::Packets)
                .with_context(|| format!("tun:{name}")),
            WireSpec::Veth(name) => super::veth::open_veth(name)
                .map(Opened::Frames)
                .with_context(|| format!("veth:{name}")),
            WireSpec::Held(label) => bail!("{label}: the wire is held by its command"),
        }
    }
}

fn last_os(what: &str) -> io::Error {
    let e = io::Error::last_os_error();
    io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// Open the TUN device `name`: one IP packet for each read and each write.
pub fn open_tun(name: &str) -> io::Result<OwnedFd> {
    // SAFETY: a valid path; the flags are constants.
    let fd = unsafe {
        libc::open(
            c"/dev/net/tun".as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(last_os("open /dev/net/tun"));
    }
    // SAFETY: a new descriptor that nothing else owns.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut ifr = pod_hold::netns::ifreq_for(name);
    ifr.ifr_ifru.ifru_flags =
        (pod_hold::netns::IFF_TUN | pod_hold::netns::IFF_NO_PI) as libc::c_short;
    // SAFETY: a valid ifreq for TUNSETIFF.
    let rc = unsafe {
        libc::ioctl(
            owned.as_raw_fd(),
            pod_hold::abi::TUNSETIFF as _,
            &mut ifr as *mut libc::ifreq,
        )
    };
    if rc < 0 {
        return Err(last_os("ioctl TUNSETIFF"));
    }
    Ok(owned)
}

/// A pair of connected `SOCK_SEQPACKET` sockets (non-blocking): the wire of a
/// test, and any program that holds one end.
pub fn seqpacket_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: `fds` has room for two descriptors.
    let rc = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    };
    if rc < 0 {
        return Err(last_os("socketpair"));
    }
    // SAFETY: two new descriptors that nothing else owns.
    unsafe { Ok((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))) }
}

fn sockaddr_un(path: &Path) -> io::Result<(libc::sockaddr_un, libc::socklen_t)> {
    use std::os::unix::ffi::OsStrExt as _;
    // SAFETY: a zeroed sockaddr_un is valid.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() >= addr.sun_path.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the path of the socket is too long",
        ));
    }
    for (slot, byte) in addr.sun_path.iter_mut().zip(bytes) {
        *slot = *byte as libc::c_char;
    }
    let len = std::mem::size_of::<libc::sa_family_t>() + bytes.len() + 1;
    Ok((addr, len as libc::socklen_t))
}

/// Listen on a `SOCK_SEQPACKET` socket at `path` with the mode 0600. The
/// socket never exists at `path` with the mode of the umask: it is bound in
/// a new directory of mode 0700, set to 0600, and then moved to `path`. A
/// file at `path` is an error (`AddrInUse`).
pub fn bind_seqpacket(path: &Path) -> io::Result<OwnedFd> {
    use std::os::unix::fs::PermissionsExt as _;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    // T-545: a new directory of mode 0700 with a random name.
    let dir = podnet_core::state::temp::new_temp_dir(parent, ".pnb")?;
    let staged = dir.join("s");
    let bound = (|| {
        // SAFETY: a socket with constant arguments.
        let fd = unsafe {
            libc::socket(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                0,
            )
        };
        if fd < 0 {
            return Err(last_os("socket"));
        }
        // SAFETY: a new descriptor that nothing else owns.
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        let (addr, len) = sockaddr_un(&staged)?;
        // SAFETY: `addr` is a valid sockaddr_un of `len` bytes.
        if unsafe { libc::bind(fd, &addr as *const _ as *const libc::sockaddr, len) } < 0 {
            return Err(last_os("bind"));
        }
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o600))?;
        // SAFETY: a bound socket.
        if unsafe { libc::listen(fd, 4) } < 0 {
            return Err(last_os("listen"));
        }
        // T-918: a socket that came to the path since the claim stays.
        podnet_netns::listen::move_no_replace(&staged, path)?;
        Ok(owned)
    })();
    let _ = std::fs::remove_file(&staged);
    let _ = std::fs::remove_dir(&dir);
    bound
}

/// A descriptor of packets with a wait for readiness.
pub struct PacketFd {
    fd: AsyncFd<OwnedFd>,
    /// A socket: a write uses `send` with `MSG_NOSIGNAL`.
    socket: bool,
    /// The frames of a `veth:` wire; `None` for a wire of IP packets.
    frames: Option<Frames>,
}

impl PacketFd {
    /// Take `fd`. Call it inside a runtime of tokio.
    pub fn new(fd: OwnedFd) -> io::Result<Self> {
        let raw = fd.as_raw_fd();
        // SAFETY: fcntl on a descriptor that this value owns.
        unsafe {
            let flags = libc::fcntl(raw, libc::F_GETFL);
            if flags < 0 || libc::fcntl(raw, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
                return Err(last_os("fcntl O_NONBLOCK"));
            }
        }
        let mut kind = 0 as libc::c_int;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: `kind` has room for an int.
        let socket = unsafe {
            libc::getsockopt(
                raw,
                libc::SOL_SOCKET,
                libc::SO_TYPE,
                &mut kind as *mut _ as *mut libc::c_void,
                &mut len,
            )
        } == 0;
        Ok(Self {
            // SAFETY: the AsyncFd owns the descriptor and keeps it open until
            // it drops.
            fd: unsafe { AsyncFd::register(fd) }.map_err(io::Error::from)?,
            socket,
            frames: None,
        })
    }

    /// Take the packet socket `fd` of a `veth:` wire, with the frames of the
    /// guest net.
    pub fn with_frames(fd: OwnedFd, frames: Frames) -> io::Result<Self> {
        let mut this = Self::new(fd)?;
        this.frames = Some(frames);
        Ok(this)
    }

    /// Read one packet into `buf`; its length. 0: the peer closed.
    pub async fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = self.fd.readable().await?;
            match self.read_now(buf) {
                Ok(Some(n)) => return Ok(n),
                Ok(None) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => ready.clear_ready(),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn read_raw(&self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: `buf` is a valid buffer of its length.
        let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        match n {
            0.. => Ok(n as usize),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// One read: a packet, or `None` for a frame that gives no packet.
    fn read_now(&self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        let Some(frames) = &self.frames else {
            return self.read_raw(buf).map(Some);
        };
        let mut frame = frames.frame.lock().unwrap_or_else(|e| e.into_inner());
        let n = self.read_raw(&mut frame)?;
        if n == 0 {
            // The peer of a `unix-eth:` wire closed (a packet socket never
            // reads 0): the end of the session, not a frame to drop. A
            // drop here would read the closed socket again at once.
            return Ok(Some(0));
        }
        match frames.take(&frame[..n], buf) {
            Take::Packet(len) => Ok(Some(len)),
            Take::Reply(reply) => {
                // One try: the guest asks again for a reply that is lost.
                // SAFETY: `reply` is a valid buffer of its length.
                unsafe {
                    libc::send(
                        self.fd.as_raw_fd(),
                        reply.as_ptr().cast(),
                        reply.len(),
                        libc::MSG_NOSIGNAL,
                    )
                };
                Ok(None)
            }
            Take::Drop => Ok(None),
        }
    }

    /// Write one packet. A packet that the peer's queue cannot hold waits for
    /// room. On a `veth:` wire, a packet to a guest address with no MAC
    /// address goes nowhere; on a `unix-eth:` wire it waits for the MAC
    /// address ([`Frames::route`], [`PacketFd::resolve`]). The Ethernet
    /// header goes as a second part of the same message: the packet is not
    /// copied.
    pub async fn send(&self, packet: &[u8]) -> io::Result<()> {
        let Some(frames) = &self.frames else {
            return self.send_parts(&[packet]).await;
        };
        match frames.route(packet, std::time::Instant::now()) {
            Route::Header(header) => self.send_parts(&[&header, packet]).await,
            Route::Held(Some(ask)) => self.send_parts(&[&ask]).await,
            Route::Held(None) | Route::Drop => Ok(()),
        }
    }

    /// Send the frames of the packets that waited for the MAC address of
    /// their guest, and the ARP requests that are due. Call it each few tens
    /// of milliseconds.
    pub async fn resolve(&self) -> io::Result<()> {
        let Some(frames) = &self.frames else {
            return Ok(());
        };
        if !frames.holds() {
            return Ok(());
        }
        for frame in frames.resolve(std::time::Instant::now()) {
            self.send_parts(&[&frame]).await?;
        }
        Ok(())
    }

    /// Write `parts` (one or two) as one message: one packet, or one frame
    /// with its header apart.
    async fn send_parts(&self, parts: &[&[u8]]) -> io::Result<()> {
        loop {
            let mut ready = self.fd.writable().await?;
            match self.write_parts(parts) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => ready.clear_ready(),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// One try of [`PacketFd::send_parts`], with no wait.
    fn write_parts(&self, parts: &[&[u8]]) -> io::Result<()> {
        let mut iov = [libc::iovec {
            iov_base: std::ptr::null_mut(),
            iov_len: 0,
        }; 2];
        let count = parts.len().min(iov.len());
        for (slot, part) in iov.iter_mut().zip(parts) {
            slot.iov_base = part.as_ptr() as *mut libc::c_void;
            slot.iov_len = part.len();
        }
        let fd = self.fd.as_raw_fd();
        // SAFETY: each iovec points to a part that lives for the call; a
        // zeroed msghdr is valid.
        let n = unsafe {
            match self.socket {
                true => {
                    let mut msg: libc::msghdr = std::mem::zeroed();
                    msg.msg_iov = iov.as_mut_ptr();
                    msg.msg_iovlen = count as _;
                    libc::sendmsg(fd, &msg, libc::MSG_NOSIGNAL)
                }
                false => libc::writev(fd, iov.as_ptr(), count as libc::c_int),
            }
        };
        match n {
            0.. => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

/// The listener of a `unix:` or a `unix-eth:` wire.
pub struct Listener(AsyncFd<OwnedFd>, Option<super::GuestNet>);

impl Listener {
    pub fn new(fd: OwnedFd) -> io::Result<Self> {
        // SAFETY: the AsyncFd owns the descriptor and keeps it open until
        // it drops.
        Ok(Self(
            unsafe { AsyncFd::register(fd) }.map_err(io::Error::from)?,
            None,
        ))
    }

    /// The listener of a `unix-eth:` wire: each connection carries the
    /// Ethernet frames of the guest net `net`, and gets a new table of MAC
    /// addresses. One guest sits at the far end, so a packet to a guest
    /// address with no MAC address yet becomes an ARP request for it.
    pub fn frames(fd: OwnedFd, net: super::GuestNet) -> io::Result<Self> {
        let mut this = Self::new(fd)?;
        this.1 = Some(net);
        Ok(this)
    }

    /// Wait for a guest to connect.
    pub async fn accept(&self) -> io::Result<PacketFd> {
        loop {
            let mut ready = self.0.readable().await?;
            // SAFETY: accept4 on a listening socket; the peer address is not read.
            let fd = unsafe {
                libc::accept4(
                    self.0.as_raw_fd(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                )
            };
            if fd >= 0 {
                // SAFETY: a new descriptor that nothing else owns.
                let fd = unsafe { OwnedFd::from_raw_fd(fd) };
                return match self.1 {
                    Some(net) => PacketFd::with_frames(fd, Frames::point_to_point(net)),
                    None => PacketFd::new(fd),
                };
            }
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::WouldBlock => ready.clear_ready(),
                io::ErrorKind::Interrupted => {}
                _ => return Err(e),
            }
        }
    }
}

/// Connect to a `unix:` wire (a guest program, and the tests).
pub fn connect_seqpacket(path: &Path) -> io::Result<OwnedFd> {
    // SAFETY: a socket with constant arguments.
    let fd = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        )
    };
    if fd < 0 {
        return Err(last_os("socket"));
    }
    // SAFETY: a new descriptor that nothing else owns.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    let (addr, len) = sockaddr_un(path)?;
    // SAFETY: `addr` is a valid sockaddr_un of `len` bytes.
    if unsafe { libc::connect(fd, &addr as *const _ as *const libc::sockaddr, len) } < 0 {
        return Err(last_os("connect"));
    }
    Ok(owned)
}
