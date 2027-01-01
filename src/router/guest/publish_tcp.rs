//! One connection of a client of the host to a published TCP port, and its
//! flow into the guest. It ends when one of them is gone:
//!
//! * The connect into the guest has [`CONNECT_LIMIT`]. A client that closed
//!   its side with no byte (a check of the port) has [`LEFT_LIMIT`], and one
//!   with no byte whose socket is gone ends at once.
//! * An open flow ends when the guest is gone ([`super::alive`]). A client
//!   that is gone ends it too ([`podnet_netns::flows`]), after the guest has
//!   each byte of the client ([`arrived`]). A half-closed flow whose client is
//!   there stays.

use std::hash::Hash;
use std::os::fd::AsRawFd as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::TcpStream;
use podnet_netns::door::tail::{self, ANSWER_MOST};
use podnet_netns::flows::{hung_up, keepalive, Cutoff, Flow, Flows, OnError, Reset as Word};
use tokio::io::AsyncReadExt as _;
use tokio::sync::Semaphore;

use super::publish::Tuple;
use super::GuestStats;

/// The time that the guest has to answer a connect: about the 127 s that
/// Linux gives its own connect. A guest that stands still for a shorter time
/// gets the connection when it goes on.
pub const CONNECT_LIMIT: Duration = Duration::from_secs(120);
/// The same for a client that closed its side and sent nothing. It can still
/// read (`nc HOST PORT </dev/null` for a banner), so it does not end at once.
pub const LEFT_LIMIT: Duration = Duration::from_secs(10);
/// The time between two looks at the client before the flow is open.
const LOOK: Duration = Duration::from_secs(1);

/// The end of the connection after this call: its flow is reset, unless the
/// guest has each byte of the client.
struct Reset(Option<TcpStream>);

impl Drop for Reset {
    fn drop(&mut self) {
        if let Some(stream) = self.0.take() {
            stream.abort();
        }
    }
}

/// The place of a connection in the counters of the guest: it waits, then it
/// is open. The drop takes it out.
pub(super) struct Count {
    stats: Arc<GuestStats>,
    open: bool,
}

impl Count {
    pub(super) fn waits(stats: Arc<GuestStats>) -> Count {
        stats.add(&stats.publish_waiting);
        Count { stats, open: false }
    }

    fn gauge(&self) -> &AtomicU64 {
        match self.open {
            true => &self.stats.publish_open,
            false => &self.stats.publish_waiting,
        }
    }

    fn opens(&mut self) {
        self.gauge().fetch_sub(1, Ordering::Relaxed);
        self.open = true;
        self.gauge().fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        self.gauge().fetch_sub(1, Ordering::Relaxed);
    }
}

/// Carry the connection `host` over `stream` until it ends. A drop of the
/// future resets the flow of the guest.
pub(super) async fn carry(
    host: tokio::net::TcpStream,
    stream: TcpStream,
    flow: &Flow<Tuple>,
    mut count: Count,
    linger: Duration,
    tails: &Arc<Semaphore>,
) {
    let fd = host.as_raw_fd();
    keepalive(fd);
    let mut inner = Reset(Some(stream));
    let Some(stream) = inner.0.as_mut() else {
        return;
    };
    let answered = tokio::select! {
        up = stream.established() => up.is_ok(),
        () = tokio::time::sleep(CONNECT_LIMIT) => false,
        () = left(&host) => false,
        () = flow.cut() => false,
    };
    if !answered {
        return;
    }
    count.opens();
    let _ = host.set_nodelay(true);
    let cutoff = Cutoff::default();
    let mut host = cutoff.hold(host);
    let mut client = flow.watch(&mut host, OnError::Reset).takes_reset(true);
    let mut guest = flow.far(&mut *stream).finishes().takes_reset(true);
    let handed = tokio::select! {
        done = tokio::io::copy_bidirectional_with_sizes(
            &mut client,
            &mut guest,
            super::tcp::COPY_BUFFER,
            super::tcp::COPY_BUFFER,
        ) => done.is_ok(),
        () = flow.client_gone(Some(fd)) => true,
        () = flow.cut() => false,
    };
    let has_all = client.has_all();
    let cut_off = flow.entry.broken() && !guest.broke();
    if flow.entry.broken() || !handed && !has_all {
        // The program of the guest aborted the connection, or the guest is gone: it
        // did not send all. The client gets each byte that came, and then a reset
        // (T-1011, T-1017).
        cutoff.reset();
        tail::reset(tails, host);
    } else if !handed {
        // The guest closed for good and forgot the flow, and a slow client did not
        // take each byte: a close now loses them when the client sends something.
        tail::keep(tails, host);
    }
    // A client that reset its connection did not send all: no end for the guest.
    let ends = match cut_off {
        true => handed && resets(stream, flow).await,
        false => handed && arrived(stream, flow, linger).await,
    };
    if ends {
        inner.0 = None;
    }
}

/// The other side of the flow was reset, and the copy gave the guest's stream each byte
/// that came before. Give them to the guest, and then a reset, not an end (T-1042).
///
/// While the guest is there and its program does not read, the flow waits as in
/// [`arrived`], 15 min with no progress at most ([`super::alive::Limits::gone`]). True:
/// the connection ended. False: a new flow takes the place, or the guest is gone.
pub(super) async fn resets<K: Eq + Hash + Clone>(stream: &TcpStream, flow: &Flow<K>) -> bool {
    if flow.entry.forgot() {
        flow.goes_on().await;
    }
    let closed = stream.closed();
    stream.reset_when_sent();
    tokio::select! {
        _ = closed => true,
        () = flow.cut() => false,
    }
}

/// Wait until the guest has each byte and the end of the client, and closed its
/// own side. The copy gave the bytes to the stack, which can still hold some MB
/// for a slow guest. A drop of the stream does not do it: the stack resets a
/// dropped stream after 60 s with no progress, and until then it takes and
/// drops what the guest sends, at full speed.
///
/// The result is true when both sides ended. Else the flow must be reset:
///
/// * The guest acknowledged each byte and does not close its side in `linger`.
/// * The guest sent more than [`ANSWER_MOST`] to the client that is gone: a
///   download that the client left.
/// * The guest is gone, or it reset the flow: 15 min with no packet
///   ([`super::alive::Limits::gone`]), or at once.
///
/// While the guest is there and its program does not read, the flow waits. When
/// the places are full, such a flow goes first. A flow that the guest opened
/// ends in the same way ([`super::tcp`]).
pub(super) async fn arrived<K: Eq + Hash + Clone>(
    stream: &mut TcpStream,
    flow: &Flow<K>,
    linger: Duration,
) -> bool {
    let mut answer = vec![0u8; 16 * 1024];
    let mut left = ANSWER_MOST;
    let (mut open, mut settled) = (true, false);
    let end = tokio::time::sleep(linger);
    tokio::pin!(end);
    while open || !settled {
        tokio::select! {
            () = flow.settled(), if !settled => {
                settled = true;
                end.as_mut().reset(tokio::time::Instant::now() + linger);
            }
            () = &mut end, if settled => return false,
            () = flow.cut() => return false,
            // The stack sends the FIN only when no byte of the guest waits.
            read = stream.read(&mut answer), if open => match read {
                Ok(0) => open = false,
                Ok(n) if n < left => left -= n,
                Ok(_) | Err(_) => return false,
            },
        }
    }
    true
}

/// Look at a packet of the stack to the guest for a published flow
/// ([`super::alive::sends`]).
pub(super) fn sends(packet: &[u8], flows: &Flows<Tuple>) {
    if !flows.has_halves() {
        return;
    }
    let Some(segment) = super::alive::segment(packet) else {
        return;
    };
    let (_, gateway, guest, port) = segment.key;
    if let Some(entry) = flows.get(&(6, guest, port, gateway)) {
        if super::alive::note(&segment, &entry) {
            entry.forget();
        }
    }
}

impl super::publish::State {
    /// Look at a packet of the guest for a published flow: after the end of
    /// the side of the guest, the stream of the stack shows no reset, and it
    /// never shows what the guest acknowledged.
    ///
    /// A reset here is the word that the guest forgot the flow. It also answers
    /// a segment of the router to a flow that ended well (a new window, when a
    /// slow client reads again). So the client gets each byte first: the stack
    /// keeps them, also when it gets the reset.
    ///
    /// False: the stack must not get the packet, as for [`super::alive::hears`].
    #[must_use]
    pub(super) fn hears(&self, packet: &[u8]) -> bool {
        if !self.flows.has_halves() && !super::alive::ends(packet) {
            return true;
        }
        let Some(segment) = super::alive::segment(packet) else {
            return true;
        };
        let (guest, port, _, gateway) = segment.key;
        let Some(entry) = self.flows.get(&(6, guest, port, gateway)) else {
            return true;
        };
        match super::alive::word(&segment, &entry) {
            Word::Open => true,
            Word::Waits => false,
            Word::Forgot => {
                entry.forget();
                true
            }
        }
    }
}

/// Ends when the client of `host` left before its flow was open. A client
/// that sent bytes and closed has not left: the guest gets them.
async fn left(host: &tokio::net::TcpStream) {
    match host.peek(&mut [0u8; 1]).await {
        // It reset the connection.
        Err(_) => {}
        Ok(0) => {
            let end = tokio::time::sleep(LEFT_LIMIT);
            tokio::pin!(end);
            loop {
                tokio::select! {
                    () = &mut end => return,
                    () = tokio::time::sleep(LOOK) => {}
                }
                if hung_up(host.as_raw_fd()) {
                    return;
                }
            }
        }
        Ok(_) => std::future::pending().await,
    }
}
