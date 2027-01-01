//! The places of a node, and who has them. A session whose operator went with no
//! goodbye waits for it with its place. The relay has one word for the end of an
//! operator socket, whatever ended it: a SIGKILL and a link that was cut are the
//! same for the node. So the session waits for the whole time of `--keep`, and it
//! gives its place to a new session only when the node has no free one, and only after
//! [`GIVES_AFTER`]. The time in which the operators cannot come back does not count:
//! the node had no way, or lost one of them a short time ago ([`Room::still`]).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use pod_relay::reverse::node::Admit;
use pod_relay::reverse::{Handler, Layered, Opening, Said, SessionId};
use pod_session::budget::{self, Census};
use pod_session::keep::Keeper;
use pod_session::replay::DEFAULT_CAPACITY;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;

use super::board::{Count, Counts, Sessions};
use super::Places;

/// How long a session waits for its operator before it can give its place: an operator
/// that lives tries again each few seconds.
pub(crate) const GIVES_AFTER: Duration = Duration::from_secs(15);
/// The time of the operators to come back after a way of the node is back. It does not
/// count either.
const COME_BACK: Duration = Duration::from_secs(5);

/// The places of one node.
pub(crate) struct Room<A> {
    pub(crate) keeper: Arc<Keeper<A>>,
    places: Places,
    /// One session at a time asks for a place.
    turn: Mutex<()>,
    /// The waits count from this time on.
    counts_from: Mutex<Option<Instant>>,
}

impl<A> Room<A>
where
    A: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    pub(crate) fn new(places: Places) -> Arc<Room<A>> {
        Arc::new(Room {
            keeper: Arc::new(Keeper::new(places.keep).with_tell(super::tell())),
            places,
            turn: Mutex::new(()),
            counts_from: Mutex::default(),
        })
    }

    /// The budget for the keeper: one place more than the node has, so that a new
    /// session comes as far as [`Room::let_in`], which counts the places.
    pub(crate) fn budget(&self) -> usize {
        self.places.budget().saturating_add(DEFAULT_CAPACITY)
    }

    /// `admit` when there is a place for its session. A session that waits for its
    /// operator for [`GIVES_AFTER`] or more gives its place, the oldest one first.
    fn let_in(&self, admit: Admit) -> bool {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let full =
            |census: &Census| census.held.saturating_add(DEFAULT_CAPACITY) > self.places.budget();
        let mut census = self.keeper.census(DEFAULT_CAPACITY);
        while full(&census) {
            let waited = census.first_free.map(|left| self.waited(left));
            let (Some(left), Some(waited)) = (census.first_free, waited) else {
                return self.refuse(&census);
            };
            if waited < GIVES_AFTER.min(self.places.keep) {
                return self.refuse(&census);
            }
            self.forget(Instant::now() + left);
            let after = self.keeper.census(DEFAULT_CAPACITY);
            if after.held >= census.held {
                return self.refuse(&census);
            }
            tracing::info!(
                waited_s = waited.as_secs(),
                "a session that waited for its operator gave its place to a new one"
            );
            census = after;
        }
        admit()
    }

    /// The operators cannot come back now: no wait counts up to now.
    fn still(&self) {
        let mut from = self
            .counts_from
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *from = Some(Instant::now() + COME_BACK);
    }

    /// How long a session waited that has `left` of its time, as it counts.
    fn waited(&self, left: Duration) -> Duration {
        let waited = self.places.keep.saturating_sub(left);
        let from = *self
            .counts_from
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let counted = from.map(|from| Instant::now().saturating_duration_since(from));
        counted.map_or(waited, |counted| counted.min(waited))
    }

    /// Forget the sessions whose time ends at `until` or before it.
    fn forget(&self, until: Instant) {
        let keeper = self.keeper.clone();
        let mut forget = Box::pin(async move { keeper.expire_at(until).await });
        // The first poll takes the sessions out. The end of a target can take longer.
        if futures::FutureExt::now_or_never(forget.as_mut()).is_none() {
            tokio::spawn(forget);
        }
    }

    /// Say that the node is full, one time in a minute at most.
    fn refuse(&self, census: &Census) -> bool {
        let said = self.keeper.told().refusal(Instant::now());
        if said {
            let tell = self.keeper.tell();
            let words = budget::refusal(census, self.places.budget(), &tell.change);
            tell.say(budget::REFUSED, &words);
        }
        false
    }

    /// `admit` that asks for a place first.
    pub(crate) fn asks(self: &Arc<Self>, admit: Admit) -> Admit {
        let room = self.clone();
        Box::new(move || room.let_in(admit))
    }
}

impl<A> Sessions for Room<A>
where
    A: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn count(&self) -> Count {
        let census = self.keeper.census(DEFAULT_CAPACITY);
        Count {
            sessions: census.live,
            waiting: census.waiting,
            places: self.places.sessions,
            keep_s: self.places.keep.as_secs(),
        }
    }

    fn still(&self) {
        Room::still(self);
    }
}

/// A handler whose sessions ask `room` for a place.
pub struct Roomy<H: Handler> {
    inner: H,
    room: Arc<Room<H::Stream>>,
}

/// The far end of the layer over `inner` with `places`, and its count.
pub(crate) fn roomy<H: Handler>(inner: H, places: Places) -> (Layered<Roomy<H>>, Counts) {
    let room = Room::new(places);
    let (keeper, budget, counts): (_, _, Counts) =
        (room.keeper.clone(), room.budget(), room.clone());
    let inner = Roomy { inner, room };
    let layer = Layered::with_keeper(inner, places.settings(), budget, keeper);
    (layer, counts)
}

impl<H: Handler> Handler for Roomy<H> {
    type Stream = H::Stream;

    fn open(&self, id: SessionId) -> Opening<H::Stream> {
        self.inner.open(id)
    }

    fn open_admitted(&self, id: SessionId, admit: Admit) -> Opening<H::Stream> {
        self.inner.open_admitted(id, self.room.asks(admit))
    }

    fn queue_bytes(&self) -> usize {
        self.inner.queue_bytes()
    }

    fn attach(&self, frames: Option<pod_e2e::legs::Frames>) {
        self.inner.attach(frames);
    }

    fn registers(&self, frames: Option<pod_e2e::legs::Frames>) {
        self.inner.registers(frames);
    }

    fn spent(&self, digest: &str) {
        self.inner.spent(digest);
    }

    fn liveness(&self, pace: Option<Duration>) {
        self.inner.liveness(pace);
    }

    fn window(&self, published: Option<usize>) {
        self.inner.window(published);
    }

    fn limits_said(&self, said: Said) {
        self.inner.limits_said(said);
    }

    fn backpressure(&self) {
        self.inner.backpressure();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wait of a session counts only while its operator can come back.
    #[tokio::test(start_paused = true)]
    async fn the_time_without_a_way_does_not_count() {
        let keep = Duration::from_secs(600);
        let room: Arc<Room<tokio::io::DuplexStream>> = Room::new(Places { sessions: 1, keep });
        let after = |s| keep - Duration::from_secs(s);
        assert_eq!(room.waited(after(20)).as_secs(), 20, "no loss of a way");
        // The node has no way for 30 s. The session waits since its start.
        for _ in 0..30 {
            room.still();
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        assert_eq!(room.waited(after(30)).as_secs(), 0);
        // The way is back: 5 s for the operators, and then the wait counts.
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert_eq!(room.waited(after(34)).as_secs(), 0);
        tokio::time::sleep(Duration::from_secs(20)).await;
        assert_eq!(room.waited(after(54)).as_secs(), 20);
        // A session that is lost later has its own time.
        assert_eq!(room.waited(after(3)).as_secs(), 3);
    }
}
