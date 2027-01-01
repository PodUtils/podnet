//! The open TCP flows of a door or of a guest, and what goes first when
//! their places are full.
//!
//! Each flow marks its last byte and the end of a side ([`Watched`]). A flow
//! whose client closed its side can stay for a long time and be good: a
//! long upload whose answer comes late, `ssh` with a slow command after the
//! end of its input. So no time limit ends it. The owner asks the kernel or
//! the peer whether the client is still there ([`hung_up`], a TCP
//! keepalive).
//!
//! A client that sent all its bytes and closed is gone, but its bytes can
//! still be on their way: a slow far side takes them later. So a flow ends for
//! its lost client only after the copy gave each byte and the end to the far
//! side ([`Far`], [`Flow::client_gone`]). The owner then keeps the far side
//! until it has the bytes that wait in the kernel or in the stack.
//!
//! When all places are taken, one flow goes for a new one
//! ([`Flows::make_room`]): the half-closed flow that is silent for the
//! longest time ([`SILENT_HALF`] or more), else the flow that is silent for
//! the longest time ([`SILENT_ANY`] or more). With no such flow, the new one
//! is refused. [`Full`] counts both and writes one line at most in
//! [`LOG_EVERY`], so that a stall names its cause.

use std::collections::HashMap;
use std::hash::Hash;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

mod cutoff;
mod full;
mod sides;

pub use cutoff::{
    after_the_last_byte, hold, is_tcp, reset_after_the_last_byte, to_target, Cutoff, Held,
};
pub use full::Full;
pub use sides::{Far, OnError, Watched};

/// The silence after which a half-closed flow can go for a new one: a
/// client that closed for good is forgotten by its kernel after 60 s
/// (`tcp_fin_timeout` of Linux).
pub const SILENT_HALF: Duration = Duration::from_secs(60);
/// The silence after which each flow can go for a new one. A guest can stand
/// still for 10 min while its disk is busy: 15 min leaves it its flows.
pub const SILENT_ANY: Duration = Duration::from_secs(15 * 60);
/// The least time between two log lines of one owner.
pub const LOG_EVERY: Duration = Duration::from_secs(60);
/// The time between two looks at the socket of a client whose flow is half
/// closed.
pub const LOOK_HALF: Duration = Duration::from_secs(10);
/// The time between two TCP keepalives, and the time of the first one. A
/// connection tracker on the way (a NAT of Linux) forgets a half-closed flow
/// after 60 s with no packet.
pub const KEEPALIVE: Duration = Duration::from_secs(45);
/// The time with no packet of a peer after which its connection ends: the
/// 10 min that a guest can stand still, and half of it more.
pub const PEER_GONE: Duration = Duration::from_secs(15 * 60);

/// A number of TCP in a word where 0 says that there is none.
fn mark(number: u32) -> u64 {
    1 << 32 | u64::from(number)
}

/// What a reset with the address of the peer says ([`Entry::reset`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reset {
    /// It has not the number after the FIN of the peer: the stack looks at it.
    Open,
    /// It has the number after a FIN that this side did not acknowledge yet. The
    /// stack must not get it. It counts with [`Entry::acknowledges`].
    Waits,
    /// The peer ended its side and forgot the flow. This side has each of its
    /// bytes. The stack keeps them for the reader at this reset, and asks the peer
    /// no more (T-1013).
    Forgot,
}

/// The state of one flow.
pub struct Entry {
    epoch: Instant,
    /// The last byte, in ms since `epoch`.
    last: AtomicU64,
    /// The last packet of the peer, for an owner that sees packets.
    heard: AtomicU64,
    /// A side of the flow ended.
    half: AtomicBool,
    /// The time of that end, in ms since `epoch`.
    half_at: AtomicU64,
    halves: Arc<AtomicUsize>,
    /// The far side has each byte of the client and the end.
    handed: AtomicBool,
    /// The client takes no more bytes.
    lost: AtomicBool,
    /// The client was given each byte of the far side and the end.
    given: AtomicBool,
    /// The far side forgot the flow ([`Entry::forget`]).
    forgotten: AtomicBool,
    /// A side was reset before its end ([`Entry::broken`]).
    broken: AtomicBool,
    /// `handed` or `lost` changed.
    news: Notify,
    /// The number that acknowledges the FIN to the peer, with bit 32 set. 0:
    /// no FIN went.
    fin: AtomicU64,
    /// The number after the last FIN on the wire of the peer, with bit 32 set.
    /// 0: none came.
    peer_fin: AtomicU64,
    /// The same number after this side acknowledged it: the peer sent this FIN.
    peer_end: AtomicU64,
    /// The number of a reset of the peer, also of one that came before that
    /// ([`Reset::Waits`]).
    claim: AtomicU64,
    settled: Notify,
    /// The flow must end.
    ended: AtomicBool,
    cut: Notify,
    tag: u32,
}

impl Entry {
    fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn since(&self, at: &AtomicU64) -> Duration {
        Duration::from_millis(self.now().saturating_sub(at.load(Ordering::Relaxed)))
    }

    fn touch(&self) {
        self.last.store(self.now(), Ordering::Relaxed);
    }

    /// The time with no byte in either direction.
    pub fn silent(&self) -> Duration {
        self.since(&self.last)
    }

    /// The peer sent a packet.
    pub fn hear(&self) {
        self.heard.store(self.now(), Ordering::Relaxed);
    }

    /// The time since [`Entry::hear`], or since the side of the peer ended.
    pub fn unheard(&self) -> Duration {
        self.since(&self.heard)
    }

    pub fn half_closed(&self) -> bool {
        self.half.load(Ordering::Acquire)
    }

    fn close_half(&self) {
        if self.half_closed() {
            return;
        }
        // Before the mark: who sees the mark sees these times too.
        self.hear();
        self.half_at.store(self.now(), Ordering::Relaxed);
        if !self.half.swap(true, Ordering::AcqRel) {
            self.halves.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn hand_on(&self) {
        self.handed.store(true, Ordering::SeqCst);
        self.news.notify_one();
    }

    /// True after [`Entry::lose`]: a new connection can have the key of this flow.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    /// The client takes no more bytes. The bytes that it sent go on, and
    /// [`Flow::client_gone`] ends after them.
    pub fn lose(&self) {
        if !self.lost.swap(true, Ordering::SeqCst) {
            self.news.notify_one();
        }
    }

    fn break_off(&self) {
        self.broken.store(true, Ordering::SeqCst);
    }

    /// True when a side was reset before its end. The other side gets each byte that
    /// came before, and then a reset, not a clean end ([`OnError::Reset`],
    /// [`Far::finishes`]).
    pub fn broken(&self) -> bool {
        self.broken.load(Ordering::SeqCst)
    }

    /// The far side forgot the flow (a reset after its end). It sent each of its
    /// bytes before, and some of them can still be on their way to a slow
    /// client: the flow ends after them.
    pub fn forget(&self) {
        // It acknowledges no FIN any more.
        self.settled.notify_one();
        self.leave();
    }

    /// The far side takes no more bytes. The same as [`Entry::forget`] for a flow
    /// whose client is the peer that acknowledges the FIN.
    fn leave(&self) {
        // One time: each end is a word for the next wait of the owner too.
        if !self.forgotten.swap(true, Ordering::SeqCst) && self.given.load(Ordering::SeqCst) {
            self.end();
        }
    }

    /// True after [`Entry::forget`], or when the far side took no more bytes.
    pub fn forgot(&self) -> bool {
        self.forgotten.load(Ordering::SeqCst)
    }

    fn give(&self) {
        if !self.given.swap(true, Ordering::SeqCst) && self.forgotten.load(Ordering::SeqCst) {
            self.end();
        }
    }

    /// A FIN came with the address of the peer; `end` is the number after it. It
    /// counts when this side acknowledges that number ([`Entry::acknowledges`]):
    /// another host can write the address, not a number that this side takes.
    /// From now on [`Flows::has_halves`] is true, so that the owner sees that
    /// packet.
    pub fn peer_ended(&self, end: u32) {
        if self.peer_fin.swap(mark(end), Ordering::SeqCst) == 0 {
            self.halves.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// This side acknowledged each number before `next` to the peer. True when a
    /// reset waited for it: the peer forgot the flow.
    #[must_use]
    pub fn acknowledges(&self, next: u32) -> bool {
        let next = mark(next);
        if self.peer_fin.load(Ordering::SeqCst) != next || self.closed(next) {
            return false;
        }
        self.peer_end.store(next, Ordering::SeqCst);
        self.claim.load(Ordering::SeqCst) == next
    }

    fn closed(&self, end: u64) -> bool {
        self.peer_end.load(Ordering::SeqCst) == end
    }

    /// What a reset with the number `seq` says. A kernel that forgot a flow gives
    /// its reset the number that the segment before it acknowledged.
    #[must_use]
    pub fn reset(&self, seq: u32) -> Reset {
        let seq = mark(seq);
        if !self.closed(seq) && self.peer_fin.load(Ordering::SeqCst) != seq {
            return Reset::Open;
        }
        self.claim.store(seq, Ordering::SeqCst);
        // The acknowledgement can go out at this moment.
        match self.closed(seq) {
            true => Reset::Forgot,
            false => Reset::Waits,
        }
    }

    /// True after [`Reset::Forgot`]: the peer sent all, and the flow needs nothing more
    /// of it.
    fn peer_forgot(&self) -> bool {
        let claim = self.claim.load(Ordering::SeqCst);
        claim != 0 && self.closed(claim)
    }

    /// A FIN went to the peer; `end` is the number that acknowledges it. For
    /// an owner that sees packets, as [`Entry::acked`].
    pub fn fin_sent(&self, end: u32) {
        self.fin.store(mark(end), Ordering::Relaxed);
    }

    /// The peer acknowledged each number before `ack`. The number of the FIN:
    /// the peer has each byte ([`Flow::settled`]).
    pub fn acked(&self, ack: u32) {
        if self.fin.load(Ordering::Relaxed) == mark(ack) {
            self.settled.notify_one();
        }
    }

    /// End the flow. False when it ends already.
    pub fn end(&self) -> bool {
        let first = !self.ended.swap(true, Ordering::SeqCst);
        // One waiter: the permit stays for a flow that does not wait yet.
        self.cut.notify_one();
        first
    }
}

/// The open flows: the one of each key, and the older ones whose peer forgot them and
/// opened a new connection with the same key (T-1013). They still give their bytes
/// to a slow side, and have the same limits.
struct Table<K> {
    map: HashMap<K, Arc<Entry>>,
    replaced: Vec<Arc<Entry>>,
}

impl<K> Table<K> {
    fn each(&self) -> impl Iterator<Item = &Arc<Entry>> {
        self.map.values().chain(&self.replaced)
    }
}

/// The flows of one owner by their keys.
pub struct Flows<K: Eq + Hash + Clone> {
    epoch: Instant,
    table: Mutex<Table<K>>,
    halves: Arc<AtomicUsize>,
    /// The last look for a place that found none: [`ANY`], or the group and
    /// the rule of the look.
    barren: Mutex<HashMap<(Option<u32>, bool), Instant>>,
    pub full: Full,
}

/// The key of a look that found no flow that is silent for long enough.
const ANY: (Option<u32>, bool) = (None, false);
/// The time in which a look that found no place is not done again.
const LOOK_AGAIN: Duration = Duration::from_secs(1);
/// The most looks that the table remembers.
const LOOKS: usize = 1024;

impl<K: Eq + Hash + Clone> Flows<K> {
    /// The flows of the owner `name` (the words of a log line).
    pub fn new(name: impl Into<String>) -> Arc<Flows<K>> {
        Arc::new(Flows {
            epoch: Instant::now(),
            table: Mutex::new(Table {
                map: HashMap::new(),
                replaced: Vec::new(),
            }),
            halves: Arc::default(),
            barren: Mutex::default(),
            full: Full::new(name),
        })
    }

    fn table(&self) -> MutexGuard<'_, Table<K>> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new flow with the key `key`, of the group `tag`. The drop of the
    /// value ends its place.
    pub fn open(self: &Arc<Self>, key: K, tag: u32) -> Flow<K> {
        let now = AtomicU64::new(self.epoch.elapsed().as_millis() as u64);
        let entry = Arc::new(Entry {
            epoch: self.epoch,
            heard: AtomicU64::new(now.load(Ordering::Relaxed)),
            last: now,
            half: AtomicBool::new(false),
            half_at: AtomicU64::new(0),
            halves: self.halves.clone(),
            handed: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            given: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
            broken: AtomicBool::new(false),
            news: Notify::new(),
            fin: AtomicU64::new(0),
            peer_fin: AtomicU64::new(0),
            peer_end: AtomicU64::new(0),
            claim: AtomicU64::new(0),
            settled: Notify::new(),
            ended: AtomicBool::new(false),
            cut: Notify::new(),
            tag,
        });
        let mut table = self.table();
        let old = table.map.insert(key.clone(), entry.clone());
        table.replaced.extend(old);
        drop(table);
        Flow {
            flows: self.clone(),
            key,
            entry,
        }
    }

    pub fn len(&self) -> usize {
        self.table().each().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, key: &K) -> bool {
        self.table().map.contains_key(key)
    }

    pub fn get(&self, key: &K) -> Option<Arc<Entry>> {
        self.table().map.get(key).cloned()
    }

    pub fn keys(&self) -> Vec<K> {
        self.table().map.keys().cloned().collect()
    }

    /// Call `f` with each key. `f` must not use the flows.
    pub fn each_key(&self, f: impl FnMut(&K)) {
        self.table().map.keys().for_each(f);
    }

    /// True while a flow has a side that ended, or a FIN of its peer.
    pub fn has_halves(&self) -> bool {
        self.halves.load(Ordering::Relaxed) > 0
    }

    /// The flows with a side that ended, and the longest time since such an end.
    pub fn halves(&self) -> Option<(usize, Duration)> {
        if !self.has_halves() {
            return None;
        }
        let table = self.table();
        let ages = table.each().filter(|e| e.half_closed());
        let ages = ages.map(|e| e.since(&e.half_at));
        ages.fold(None, |all, age| {
            let (count, oldest) = all.unwrap_or_default();
            Some((count + 1, age.max(oldest)))
        })
    }

    /// End each half-closed flow whose peer sent no packet for `limit`, when no byte
    /// went on in that time: a slow side can still take the bytes of a peer that is
    /// gone.
    pub fn end_unheard_halves(&self, limit: Duration) {
        if !self.has_halves() {
            return;
        }
        for entry in self.table().each() {
            if entry.half_closed() && entry.unheard().min(entry.silent()) >= limit {
                entry.end();
            }
        }
    }

    /// End each flow with no byte for `limit`: its peer sends no packet at
    /// all. A flow that the peer forgot before goes on: the buffer of a kernel can
    /// hide for long that a slow side takes its bytes (T-1013).
    pub fn end_silent(&self, limit: Duration) {
        for entry in self.table().each() {
            if entry.silent() >= limit && !entry.peer_forgot() {
                entry.end();
            }
        }
    }

    /// End one flow for a new one (see the module), of the group `tag` when
    /// it is given. False: there is none that can go.
    pub fn make_room(&self, tag: Option<u32>) -> bool {
        self.make_room_in((tag, false), |other| {
            tag.is_none_or(|tag| tag == other).then_some(true)
        })
    }

    /// End one flow for a new one of the group `tag`: a flow of that group,
    /// else one of a group that holds more flows (`held`) than it. So a group
    /// does not push out the flows of a smaller one.
    pub fn make_fair_room(&self, tag: u32, held: impl Fn(u32) -> usize) -> bool {
        let own = held(tag);
        self.make_room_in((Some(tag), true), |other| match other == tag {
            true => Some(true),
            false => (held(other) > own).then_some(false),
        })
    }

    /// `rank` gives the rank of a group: a flow of a group with `true` goes
    /// before each one with `false`, and one with `None` does not go. A look
    /// reads each flow: with no place found, the same look (`key`) finds none
    /// for [`LOOK_AGAIN`].
    fn make_room_in(&self, key: (Option<u32>, bool), rank: impl Fn(u32) -> Option<bool>) -> bool {
        let now = Instant::now();
        let mut barren = self.barren.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = |at: &Instant| now - *at < LOOK_AGAIN;
        if [ANY, key].iter().any(|k| barren.get(k).is_some_and(fresh)) {
            return false;
        }
        let table = self.table();
        let ms = now.saturating_duration_since(self.epoch).as_millis() as u64;
        let mut candidates = false;
        let victim = table
            .each()
            .filter(|e| !e.ended.load(Ordering::SeqCst))
            .filter_map(|e| {
                let last = e.last.load(Ordering::Relaxed);
                let silent = Duration::from_millis(ms.saturating_sub(last));
                let half = e.half_closed() && silent >= SILENT_HALF;
                if !half && silent < SILENT_ANY {
                    return None;
                }
                candidates = true;
                Some(((rank(e.tag)?, half, silent), e))
            })
            .max_by_key(|(order, _)| *order);
        let made = victim.is_some_and(|(_, entry)| entry.end());
        drop(table);
        if made {
            drop(barren);
            self.full.note(true);
            return true;
        }
        if barren.len() >= LOOKS {
            barren.retain(|_, at| fresh(at));
        }
        barren.insert(if candidates { key } else { ANY }, now);
        false
    }
}

/// One open flow; its drop frees its place.
pub struct Flow<K: Eq + Hash + Clone> {
    flows: Arc<Flows<K>>,
    key: K,
    pub entry: Arc<Entry>,
}

impl<K: Eq + Hash + Clone> Flow<K> {
    /// Ends when the flow must end ([`Entry::end`]).
    pub async fn cut(&self) {
        self.entry.cut.notified().await;
    }

    /// The end of a far side that takes no more bytes ends the copy, not the flow: the
    /// owner waits for its client now. A new client can take its place as before.
    pub async fn goes_on(&self) {
        self.entry.ended.store(false, Ordering::SeqCst);
        let _ = tokio::time::timeout(Duration::ZERO, self.cut()).await;
    }

    /// Ends when the client is gone and the far side has each of its bytes
    /// and the end ([`Far`]). The client is gone when its socket `fd` says so
    /// ([`hung_up`]), or when it failed ([`OnError`]). While the far side does
    /// not take the bytes, this future does not end. `fd` must be open as long
    /// as this future lives.
    pub async fn client_gone(&self, fd: Option<RawFd>) {
        let is = |mark: &AtomicBool| mark.load(Ordering::SeqCst);
        loop {
            let looks = tokio::select! {
                () = tokio::time::sleep(LOOK_HALF) => true,
                () = self.entry.news.notified() => false,
            };
            let gone = is(&self.entry.lost) || looks && fd.is_some_and(hung_up);
            if is(&self.entry.handed) && gone {
                return;
            }
        }
    }

    /// Ends when the peer acknowledged the FIN ([`Entry::acked`]).
    pub async fn settled(&self) {
        self.entry.settled.notified().await;
    }

    /// `client` with marks of its bytes and of the end of its sides.
    pub fn watch<S>(&self, client: S, on_error: OnError) -> Watched<S> {
        Watched {
            inner: client,
            entry: self.entry.clone(),
            on_error,
            takes_reset: false,
            shut: false,
            over: false,
            failed: None,
        }
    }

    /// The far side `inner`, with a mark when it has all of the client.
    pub fn far<S>(&self, inner: S) -> Far<S> {
        Far {
            inner,
            entry: self.entry.clone(),
            over: false,
            at_reset: None,
            broke: false,
            takes_reset: false,
            failed: None,
        }
    }
}

impl<K: Eq + Hash + Clone> Drop for Flow<K> {
    fn drop(&mut self) {
        let mut table = self.flows.table();
        let own = |e: &Arc<Entry>| Arc::ptr_eq(e, &self.entry);
        // A newer flow can have the same key.
        match table.map.get(&self.key).is_some_and(own) {
            true => drop(table.map.remove(&self.key)),
            false => table.replaced.retain(|e| !own(e)),
        }
        drop(table);
        let closing = self.entry.peer_fin.load(Ordering::SeqCst) != 0;
        let marks = usize::from(self.entry.half_closed()) + usize::from(closing);
        self.flows.halves.fetch_sub(marks, Ordering::Relaxed);
    }
}

/// True when the peer of the socket `fd` is gone, not only its write side: a
/// closed unix socket, or a TCP connection that a RST or its keepalive
/// ended. `fd` must be an open descriptor.
pub fn hung_up(fd: RawFd) -> bool {
    let mut poll = libc::pollfd {
        fd,
        events: 0,
        revents: 0,
    };
    // SAFETY: one valid pollfd, and no wait.
    let n = unsafe { libc::poll(&mut poll, 1, 0) };
    n > 0 && poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
}

/// The TCP keepalive of the socket of a client: a probe after [`KEEPALIVE`]
/// with no packet, then one each [`KEEPALIVE`], and the end after
/// [`PEER_GONE`]. A peer that is gone answers the first probe with a RST. A
/// socket that is not TCP stays as it is.
pub fn keepalive(fd: RawFd) {
    let every = KEEPALIVE.as_secs() as libc::c_int;
    let count = (PEER_GONE.as_secs() / KEEPALIVE.as_secs()) as libc::c_int;
    for (level, name, value) in [
        (libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1),
        (libc::IPPROTO_TCP, libc::TCP_KEEPIDLE, every),
        (libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, every),
        (libc::IPPROTO_TCP, libc::TCP_KEEPCNT, count),
    ] {
        // SAFETY: `value` is an int that lives through the call.
        unsafe {
            libc::setsockopt(
                fd,
                level,
                name,
                (&raw const value).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
    }
}

#[cfg(test)]
pub(crate) mod model;

#[cfg(test)]
mod tests;
