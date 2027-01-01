//! How an operator reaches its node before the first byte of a session: how
//! long a relay may say nothing, and how long an offline node is awaited. The
//! exit codes separate the causes: 75 for a node that is offline, 69 for a
//! relay that is away, 78 for a token that the relay refuses.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::Result;
use pod_ws::ConnectError;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

use super::{connect_error, offline_error, TIMEOUT};
use crate::ws_relay::Relay;

/// The wait for an offline node with no `--wait`. A node that lost its socket
/// is back within one or two seconds; a person does not type the command
/// again. A program that has another way gives `--wait 0`.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(5);
/// A user knows after this time what the command waits for. With `--wait 0`,
/// a relay that did not answer by then is away.
pub const SAYS_WITHIN: Duration = Duration::from_secs(2);
/// The least time for a node to answer that the relay holds. A node whose host
/// is gone stays at the relay for a while, and does not answer.
const ANSWERS: Duration = Duration::from_secs(5);
/// The same with no `--wait`: more than the 15 s after which the relay ends
/// the session.
const ANSWERS_MOST: Duration = Duration::from_secs(20);
/// The pause before the next try at a node that is offline.
const PAUSE: Duration = Duration::from_millis(500);

/// How long an operator tries to reach its node (`--wait`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reach {
    /// The wait that the user set. `None`: [`DEFAULT_WAIT`] for a node that is
    /// offline, and the usual limit of each step for a slow relay.
    pub wait: Option<Duration>,
    /// The longest time that a session that lost its way is tried again
    /// (`--resume-wait`). `None`: the time that the node keeps it.
    pub resume: Option<Duration>,
}

impl Reach {
    /// The time for a node that is offline.
    fn node(&self) -> Duration {
        self.wait.unwrap_or(DEFAULT_WAIT)
    }

    /// The time for a relay that says nothing.
    fn relay(&self) -> Duration {
        self.wait.map_or(TIMEOUT, |wait| wait.max(SAYS_WITHIN))
    }

    /// The time for the `ready` of a node.
    pub(crate) fn answers(&self) -> Duration {
        self.wait
            .map_or(ANSWERS_MOST, |wait| wait.clamp(ANSWERS, ANSWERS_MOST))
    }

    /// The tries at the node `name` of `relay`, from now on.
    pub(super) fn tries<'a>(&self, relay: &'a Relay, name: &'a str) -> Tries<'a> {
        Tries {
            reach: *self,
            relay,
            name,
            start: Instant::now(),
            said: false,
            offline: None,
        }
    }
}

/// The tries of one operator at its node. All of them have one time.
pub(super) struct Tries<'a> {
    reach: Reach,
    relay: &'a Relay,
    name: &'a str,
    start: Instant,
    /// The line of what the command waits for was given.
    said: bool,
    /// The last words of the relay for a node that is offline.
    offline: Option<String>,
}

impl Tries<'_> {
    /// Run `open` until it gives its value. A node that is offline is tried
    /// again within the wait; each other failure ends it.
    pub(super) async fn open<T, F>(&mut self, mut open: impl FnMut() -> F) -> Result<T>
    where
        F: Future<Output = Result<T, ConnectError>>,
    {
        loop {
            match self.once(open()).await {
                Ok(value) => return Ok(value),
                // The relay said that the node is offline, and the time ended
                // in the next try: the relay is not away.
                Err(ConnectError::Timeout { .. }) if self.offline.is_some() => {
                    let words = self.offline.as_deref().unwrap_or_default();
                    return Err(offline_error(self.name, words));
                }
                Err(e) => match node_offline(&e) {
                    Some(words) if self.again(words).await => {}
                    _ => return Err(connect_error(self.name, e)),
                },
            }
        }
    }

    /// The node is offline, in the `words` of the relay: wait for the next
    /// try, or false when the time is over.
    pub(super) async fn again(&mut self, words: &str) -> bool {
        self.offline = Some(words.to_string());
        if self.start.elapsed() + PAUSE > self.reach.node() {
            return false;
        }
        if !self.said {
            self.said = true;
            tracing::info!(
                "the node {} is offline; the command tries again for {} s (--wait)",
                self.name,
                self.reach.node().as_secs()
            );
        }
        tokio::time::sleep(PAUSE).await;
        true
    }

    /// One try, in the time for a relay that says nothing.
    async fn once<T>(
        &mut self,
        open: impl Future<Output = Result<T, ConnectError>>,
    ) -> Result<T, ConnectError> {
        let mut open = std::pin::pin!(open);
        let quiet = self.start + SAYS_WITHIN;
        if let Ok(opened) = tokio::time::timeout_at(quiet, &mut open).await {
            return opened;
        }
        let after = self.reach.relay();
        if !self.said && after > SAYS_WITHIN {
            self.said = true;
            tracing::info!(
                "the relay {} did not answer for {} s; the command waits for it",
                self.relay.url(),
                SAYS_WITHIN.as_secs()
            );
        }
        if self.reach.wait.is_none() {
            return open.await;
        }
        let late = ConnectError::Timeout {
            step: "the connect to the relay",
            after,
        };
        let opened = tokio::time::timeout_at(self.start + after, open).await;
        opened.unwrap_or(Err(late))
    }
}

/// The words of a relay that answers for a pair whose node has no socket.
pub(super) fn node_offline(e: &ConnectError) -> Option<&str> {
    match e {
        ConnectError::Refused {
            status: 503, body, ..
        } if says_offline(body) => Some(body),
        _ => None,
    }
}

/// Whether these are the words for a node that takes no session now, before
/// the session started. The default relay says `node offline`, and `podrelay`
/// says `node unavailable`, also for a node that has all its sessions. A node
/// that left in the meantime is `node disconnected`. One that does not answer
/// is `node open timeout`, or the words of `pod-relay` for this end's limit.
pub(super) fn says_offline(words: &str) -> bool {
    let words = words.to_ascii_lowercase();
    [
        "node offline",
        "node unavailable",
        "node disconnected",
        "node open timeout",
        "did not answer ready",
    ]
    .iter()
    .any(|known| words.contains(known))
}

/// A leg whose end before its first byte is an error. The layer takes a leg
/// that ends so for a node with no layer; the outcome of the leg says why it
/// ended (a node that is offline, a close of the relay).
pub(super) struct Speaks<L> {
    link: L,
    spoke: bool,
}

impl<L> Speaks<L> {
    pub(super) fn new(link: L) -> Speaks<L> {
        Speaks { link, spoke: false }
    }
}

impl<L: AsyncRead + Unpin> AsyncRead for Speaks<L> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        std::task::ready!(Pin::new(&mut self.link).poll_read(cx, buf))?;
        if !self.spoke && buf.filled().len() == before && buf.remaining() > 0 {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the session ended before its first byte",
            )));
        }
        self.spoke = true;
        Poll::Ready(Ok(()))
    }
}

impl<L: AsyncWrite + Unpin> AsyncWrite for Speaks<L> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.link).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.link).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.link).poll_shutdown(cx)
    }
}

/// Stops a task when it is dropped.
pub(super) struct Stop(pub(super) tokio::task::AbortHandle);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A stream that a second try takes again: a try that opened no session read
/// nothing from it.
pub(super) struct Again<T>(Arc<Mutex<T>>);

impl<T> Again<T> {
    pub(super) fn new(io: T) -> Again<T> {
        Again(Arc::new(Mutex::new(io)))
    }

    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl<T> Clone for Again<T> {
    fn clone(&self) -> Again<T> {
        Again(self.0.clone())
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Again<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        self.with(|io| Pin::new(io).poll_read(cx, buf))
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Again<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.with(|io| Pin::new(io).poll_write(cx, buf))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.with(|io| Pin::new(io).poll_flush(cx))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.with(|io| Pin::new(io).poll_shutdown(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exit::code_of;

    fn refused(status: u16, body: &str) -> ConnectError {
        ConnectError::Refused {
            status,
            body: body.into(),
            relay: true,
        }
    }

    /// What each answer of a relay costs in time and gives as exit code, for
    /// each `--wait`, on the paused clock.
    #[tokio::test(start_paused = true)]
    async fn an_offline_node_is_awaited_and_a_silent_relay_is_named() {
        #[derive(Clone, Copy, Debug)]
        enum Relays {
            /// The node is offline for this time.
            Offline(u64),
            /// The relay takes the dial and says nothing for this time.
            Silent(u64),
            Refuses(u16, &'static str),
            /// The node is offline, and the next try gets no answer.
            OfflineThenSilent,
        }
        use Relays::*;
        const S: u64 = 1000;
        // (the relay, --wait in s, the exit code, the least and the most ms)
        let rows: [(Relays, Option<u64>, i32, u64, u64); 13] = [
            (OfflineThenSilent, Some(3), 75, 3000, 3000),
            (Offline(1500), None, 0, 1500, 2000),
            (Offline(1500), Some(0), 75, 0, 10),
            (Offline(1500), Some(3), 0, 1500, 2000),
            (Offline(60 * S), None, 75, 4000, 5000),
            (Offline(60 * S), Some(20), 75, 19 * S, 20 * S),
            (Silent(60 * S), Some(0), 69, 2000, 2000),
            (Silent(60 * S), Some(4), 69, 4000, 4000),
            (Silent(6 * S), None, 0, 6000, 6000),
            (Refuses(429, "slow down"), None, 75, 0, 10),
            (Refuses(403, "reverse: forbidden"), None, 78, 0, 10),
            (Refuses(502, "bad"), None, 69, 0, 10),
            (Refuses(503, "reverse: overload"), None, 69, 0, 10),
        ];
        let relay = Relay::new("http://127.0.0.1:9", None).unwrap();
        for (relays, wait, code, least, most) in rows {
            let start = Instant::now();
            let reach = Reach {
                wait: wait.map(Duration::from_secs),
                ..Reach::default()
            };
            let got = reach
                .tries(&relay, "n1")
                .open(|| async move {
                    match relays {
                        Offline(ms) if start.elapsed() < Duration::from_millis(ms) => {
                            Err(refused(503, "reverse: node offline"))
                        }
                        Silent(ms) => {
                            tokio::time::sleep(Duration::from_millis(ms)).await;
                            Ok(())
                        }
                        OfflineThenSilent if start.elapsed().is_zero() => {
                            Err(refused(503, "reverse: node offline"))
                        }
                        OfflineThenSilent => std::future::pending().await,
                        Refuses(status, body) => Err(refused(status, body)),
                        Offline(_) => Ok(()),
                    }
                })
                .await;
            let took = start.elapsed().as_millis() as u64;
            let row = format!("{relays:?}, --wait {wait:?}: {got:?} after {took} ms");
            let exit = got.as_ref().err().map_or(0, code_of);
            assert_eq!(exit, code, "{row}");
            assert!((least..=most).contains(&took), "{row}");
        }
    }
}
