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
use std::io;
use std::os::fd::RawFd;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Notify;
use tokio::time::Instant;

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
    /// bytes, and the stack must not drop them: it must not get this reset.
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
    halves: Arc<AtomicUsize>,
    /// The far side has each byte of the client and the end.
    handed: AtomicBool,
    /// The client takes no more bytes.
    lost: AtomicBool,
    /// The client was given each byte of the far side and the end.
    given: AtomicBool,
    /// The far side forgot the flow ([`Entry::forget`]).
    forgotten: AtomicBool,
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
    /// The number of a reset that came before that ([`Reset::Waits`]).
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
        // Before the mark: who sees the mark sees this time too.
        self.hear();
        if !self.half.swap(true, Ordering::AcqRel) {
            self.halves.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn hand_on(&self) {
        self.handed.store(true, Ordering::SeqCst);
        self.news.notify_one();
    }

    /// The client takes no more bytes. The bytes that it sent go on, and
    /// [`Flow::client_gone`] ends after them.
    pub fn lose(&self) {
        if !self.lost.swap(true, Ordering::SeqCst) {
            self.news.notify_one();
        }
    }

    /// The far side forgot the flow (a reset after its end). It sent each of its
    /// bytes before, and some of them can still be on their way to a slow
    /// client: the flow ends after them.
    pub fn forget(&self) {
        self.forgotten.store(true, Ordering::SeqCst);
        // It acknowledges no FIN any more.
        self.settled.notify_one();
        if self.given.load(Ordering::SeqCst) {
            self.end();
        }
    }

    fn give(&self) {
        self.given.store(true, Ordering::SeqCst);
        if self.forgotten.load(Ordering::SeqCst) {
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
        if !self.closed(seq) {
            if self.peer_fin.load(Ordering::SeqCst) != seq {
                return Reset::Open;
            }
            self.claim.store(seq, Ordering::SeqCst);
            // The acknowledgement can go out at this moment.
            if !self.closed(seq) {
                return Reset::Waits;
            }
        }
        Reset::Forgot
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

/// The flows of one owner by their keys.
pub struct Flows<K: Eq + Hash + Clone> {
    epoch: Instant,
    map: Mutex<HashMap<K, Arc<Entry>>>,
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
            map: Mutex::default(),
            halves: Arc::default(),
            barren: Mutex::default(),
            full: Full::new(name),
        })
    }

    fn map(&self) -> MutexGuard<'_, HashMap<K, Arc<Entry>>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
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
            halves: self.halves.clone(),
            handed: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            given: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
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
        self.map().insert(key.clone(), entry.clone());
        Flow {
            flows: self.clone(),
            key,
            entry,
        }
    }

    pub fn len(&self) -> usize {
        self.map().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, key: &K) -> bool {
        self.map().contains_key(key)
    }

    pub fn get(&self, key: &K) -> Option<Arc<Entry>> {
        self.map().get(key).cloned()
    }

    pub fn keys(&self) -> Vec<K> {
        self.map().keys().cloned().collect()
    }

    /// Call `f` with each key. `f` must not use the flows.
    pub fn each_key(&self, f: impl FnMut(&K)) {
        self.map().keys().for_each(f);
    }

    /// True while a flow has a side that ended, or a FIN of its peer.
    pub fn has_halves(&self) -> bool {
        self.halves.load(Ordering::Relaxed) > 0
    }

    /// End each half-closed flow whose peer sent no packet for `limit`.
    pub fn end_unheard_halves(&self, limit: Duration) {
        if !self.has_halves() {
            return;
        }
        for entry in self.map().values() {
            if entry.half_closed() && entry.unheard() >= limit {
                entry.end();
            }
        }
    }

    /// End each flow with no byte for `limit`: its peer sends no packet at
    /// all.
    pub fn end_silent(&self, limit: Duration) {
        for entry in self.map().values() {
            if entry.silent() >= limit {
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
        let map = self.map();
        let ms = now.saturating_duration_since(self.epoch).as_millis() as u64;
        let mut candidates = false;
        let victim = map
            .values()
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
        drop(map);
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
            shut: false,
        }
    }

    /// The far side `inner`, with a mark when it has all of the client.
    pub fn far<S>(&self, inner: S) -> Far<S> {
        Far {
            inner,
            entry: self.entry.clone(),
            over: false,
        }
    }
}

impl<K: Eq + Hash + Clone> Drop for Flow<K> {
    fn drop(&mut self) {
        let mut map = self.flows.map();
        // A newer flow can have the same key.
        if map
            .get(&self.key)
            .is_some_and(|e| Arc::ptr_eq(e, &self.entry))
        {
            map.remove(&self.key);
        }
        drop(map);
        let closing = self.entry.peer_fin.load(Ordering::SeqCst) != 0;
        let marks = usize::from(self.entry.half_closed()) + usize::from(closing);
        self.flows.halves.fetch_sub(marks, Ordering::Relaxed);
    }
}

/// What an error of the client does to the copy of its flow. The copy of
/// tokio drops the bytes that it holds when a side fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnError {
    /// It ends the copy.
    End,
    /// A failed write says only that the client takes no more bytes: they are
    /// dropped, and the bytes that it sent go on. A failed read (a reset) ends
    /// the copy.
    SendOn,
    /// The same, and a failed read is the end of the bytes of the client.
    Finish,
}

/// The client side of a flow: each byte in both directions and the end of
/// each side pass here.
pub struct Watched<S> {
    inner: S,
    entry: Arc<Entry>,
    on_error: OnError,
    /// The copy gave it each byte of the far side and the end.
    shut: bool,
}

impl<S> Watched<S> {
    /// True when the client was given each byte of the far side and the end:
    /// the kernel can still hold some of them.
    pub fn has_all(&self) -> bool {
        self.shut
    }

    /// `polled`, or `instead` for an error of a client that takes no more
    /// bytes.
    fn written<T>(&self, polled: Poll<io::Result<T>>, instead: T) -> Poll<io::Result<T>> {
        match polled {
            Poll::Ready(Err(e))
                if self.on_error != OnError::End && e.kind() != io::ErrorKind::Interrupted =>
            {
                self.entry.lose();
                Poll::Ready(Ok(instead))
            }
            polled => polled,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let polled = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &polled {
            match buf.filled().len() > before {
                true => this.entry.touch(),
                false if buf.remaining() > 0 => this.entry.close_half(),
                false => {}
            }
        }
        if let Poll::Ready(Err(e)) = &polled {
            if this.on_error == OnError::Finish && e.kind() != io::ErrorKind::Interrupted {
                this.entry.close_half();
                this.entry.lose();
                return Poll::Ready(Ok(()));
            }
        }
        polled
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Watched<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_write(cx, data);
        if matches!(polled, Poll::Ready(Ok(n)) if n > 0) {
            this.entry.touch();
        }
        this.written(polled, data.len())
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_flush(cx);
        this.written(polled, ())
    }

    /// The far side ended.
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.entry.close_half();
        let polled = Pin::new(&mut this.inner).poll_shutdown(cx);
        this.shut |= matches!(polled, Poll::Ready(Ok(())));
        if polled.is_ready() {
            this.entry.give();
        }
        this.written(polled, ())
    }
}

/// The far side of a flow. The copy shuts it down after it wrote each byte of
/// the client: that is the mark for [`Flow::client_gone`].
pub struct Far<S> {
    inner: S,
    entry: Arc<Entry>,
    /// The far side ended or failed.
    over: bool,
}

impl<S> Far<S> {
    /// The far side, when it has each byte of the client and has not ended:
    /// the kernel or the stack can still hold some of them.
    pub fn still_open(self) -> Option<S> {
        (self.entry.handed.load(Ordering::SeqCst) && !self.over).then_some(self.inner)
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Far<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let polled = Pin::new(&mut this.inner).poll_read(cx, buf);
        match &polled {
            Poll::Ready(Ok(())) => {
                this.over |= buf.filled().len() == before && buf.remaining() > 0;
            }
            Poll::Ready(Err(e)) => this.over |= e.kind() != io::ErrorKind::Interrupted,
            Poll::Pending => {}
        }
        polled
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Far<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_write(cx, data);
        if let Poll::Ready(Err(e)) = &polled {
            this.over |= e.kind() != io::ErrorKind::Interrupted;
        }
        polled
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_shutdown(cx);
        if let Poll::Ready(done) = &polled {
            this.over |= done.is_err();
            this.entry.hand_on();
        }
        polled
    }
}

/// The counts of an owner whose places are full, and its log line.
pub struct Full {
    name: Mutex<String>,
    ended: AtomicU64,
    refused: AtomicU64,
    /// The time of the last line, and the counts at that time.
    said: Mutex<(Option<Instant>, u64, u64)>,
}

impl Full {
    fn new(name: impl Into<String>) -> Full {
        Full {
            name: Mutex::new(name.into()),
            ended: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            said: Mutex::default(),
        }
    }

    /// The flows that ended for a new one.
    pub fn ended(&self) -> u64 {
        self.ended.load(Ordering::Relaxed)
    }

    /// The new flows that were refused.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }

    /// Set the words of the log line.
    pub fn rename(&self, name: impl Into<String>) {
        *self.name.lock().unwrap_or_else(|e| e.into_inner()) = name.into();
    }

    /// No place for a new flow: it is refused.
    pub fn refuse(&self) {
        self.note(false);
    }

    fn note(&self, ended: bool) {
        match ended {
            true => &self.ended,
            false => &self.refused,
        }
        .fetch_add(1, Ordering::Relaxed);
        if let Some(line) = self.line() {
            tracing::warn!(kind = "flows.full", "{line}");
        }
    }

    /// The line that is due now.
    fn line(&self) -> Option<String> {
        let now = Instant::now();
        let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        if said.0.is_some_and(|at| now - at < LOG_EVERY) {
            return None;
        }
        let (ended, refused) = (self.ended(), self.refused());
        let line = format!(
            "{}: each place for a TCP flow is taken: {} silent flows ended for new ones, {} new flows refused",
            self.name.lock().unwrap_or_else(|e| e.into_inner()),
            ended - said.1,
            refused - said.2
        );
        *said = (Some(now), ended, refused);
        Some(line)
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
mod tests;
