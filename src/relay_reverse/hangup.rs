//! The end of an operator that a signal stops. A session of the resumable
//! layer whose operator goes with no word keeps its place at the node for 10
//! minutes, as a lost one does, and a node has a limited number of places.
//! `ssh` ends its `ProxyCommand` with a signal at each logout. So an operator
//! that stops says the end of its sessions first.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;

/// The most time for the last words of all sessions. The words go after the
/// bytes that are on their way. When that takes long, a leg of its own ends the
/// session at the node.
pub const LAST_WORDS: Duration = Duration::from_secs(5);
/// The time more when the relay took a leg for the last words: a way that is
/// full takes seconds for its handshakes.
const LEAVING: Duration = Duration::from_secs(5);
/// The part of [`LAST_WORDS`] for a session that did not start: its handshake
/// can be on its way, and the node then has a place for it.
const NOT_STARTED: Duration = Duration::from_secs(1);

/// The sessions of an operator now.
#[derive(Debug, Default)]
struct Count {
    all: usize,
    /// The sessions whose layer carries bytes.
    started: usize,
}

/// The sessions of one operator, which end together at [`Hangup::close`].
#[derive(Clone)]
pub struct Hangup {
    stop: Arc<watch::Sender<bool>>,
    count: Arc<watch::Sender<Count>>,
    /// The output of the one session of the command ended.
    over: Arc<AtomicBool>,
    /// The operator left a session after [`Hangup::close`], for a leg of its
    /// own that ends it.
    left: Arc<AtomicBool>,
    /// The relay took such a leg.
    leaves: Arc<AtomicBool>,
}

impl Default for Hangup {
    fn default() -> Self {
        Hangup {
            stop: Arc::new(watch::Sender::new(false)),
            count: Arc::new(watch::Sender::new(Count::default())),
            over: Arc::default(),
            left: Arc::default(),
            leaves: Arc::default(),
        }
    }
}

/// A session counts while this value lives.
pub struct Live {
    count: Arc<watch::Sender<Count>>,
    started: Arc<AtomicBool>,
    /// [`Hangup::close`] ended the session.
    stopped: Arc<AtomicBool>,
}

impl Drop for Live {
    fn drop(&mut self) {
        let started = self.started.load(Ordering::SeqCst);
        self.count.send_modify(|count| {
            count.all -= 1;
            count.started -= usize::from(started);
        });
    }
}

impl Hangup {
    /// A new session, with its input: a read of it fails after
    /// [`Hangup::close`], and the layer then sends its `CLOSE`.
    pub fn session<R>(&self, input: R) -> (Live, Input<R>) {
        self.count.send_modify(|count| count.all += 1);
        let stopped = self.stopped();
        let live = Live {
            count: self.count.clone(),
            started: Arc::default(),
            stopped: Arc::default(),
        };
        let input = Input {
            input,
            stop: Box::pin(stopped),
            started: live.started.clone(),
            stopped: live.stopped.clone(),
            count: Arc::downgrade(&self.count),
        };
        (live, input)
    }

    /// Ready at [`Hangup::close`].
    pub(super) fn stopped(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut stop = self.stop.subscribe();
        async move {
            if stop.wait_for(|stop| *stop).await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    /// The operator leaves a session after [`Hangup::close`].
    pub(super) fn left(&self) {
        self.left.store(true, Ordering::SeqCst);
    }

    /// The relay took the leg that ends a session.
    pub(super) fn leaves(&self) {
        self.leaves.store(true, Ordering::SeqCst);
    }

    /// End each session, and wait for them for at most [`LAST_WORDS`], and
    /// [`LEAVING`] more for a leg that ends one.
    pub async fn close(&self) {
        self.stop.send_replace(true);
        let mut count = self.count.subscribe();
        let all = count.wait_for(|count| count.all == 0);
        if tokio::time::timeout(NOT_STARTED, all).await.is_err() {
            let mut limit = LAST_WORDS - NOT_STARTED;
            loop {
                let started = count.wait_for(|count| count.started == 0);
                let ended = tokio::time::timeout(limit, started).await.is_ok();
                if ended || limit == LEAVING || !self.leaves.load(Ordering::SeqCst) {
                    return;
                }
                limit = LEAVING;
            }
        }
    }

    /// The one session of a command ended. When [`Hangup::close`] ended it, the
    /// signal gives the exit status of the command, so this waits for it. A
    /// session that ended by itself keeps its exit code and its line, also
    /// when the signal comes at the same time: `ssh` sends it when the output
    /// ends.
    pub async fn ended(&self, live: Live) {
        if live.stopped.load(Ordering::SeqCst) || self.left.load(Ordering::SeqCst) {
            drop(live);
            tokio::time::sleep(LAST_WORDS + LEAVING).await;
        } else {
            // The session counts until the process ends.
            std::mem::forget(live);
        }
    }

    /// The output of the one session of a command, for [`Hangup::is_over`].
    pub fn output<W>(&self, output: W) -> Output<W> {
        Output {
            output,
            over: self.over.clone(),
        }
    }

    /// Whether the output of the session ended. With no layer, the command ends
    /// now.
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }
}

/// The output of [`Hangup::output`]. It notes its end before the reader can see
/// it.
pub struct Output<W> {
    output: W,
    over: Arc<AtomicBool>,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Output<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.output).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.output).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.over.store(true, Ordering::SeqCst);
        Pin::new(&mut self.output).poll_shutdown(cx)
    }
}

/// The input of a session of [`Hangup::session`].
pub struct Input<R> {
    input: R,
    stop: Pin<Box<dyn Future<Output = ()> + Send>>,
    started: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    count: std::sync::Weak<watch::Sender<Count>>,
}

impl<R: AsyncRead + Unpin> AsyncRead for Input<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        // The layer reads the input only after its handshake.
        if !self.started.swap(true, Ordering::SeqCst) {
            if let Some(count) = self.count.upgrade() {
                count.send_modify(|count| count.started += 1);
            }
        }
        if self.stop.as_mut().poll(cx).is_ready() {
            // The next poll of a future that ended is not allowed.
            self.stop = Box::pin(std::future::ready(()));
            self.stopped.store(true, Ordering::SeqCst);
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "the operator stopped",
            )));
        }
        Pin::new(&mut self.input).poll_read(cx, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt as _;

    /// A close wakes a read that waits, and ends when each session ended. A
    /// session that carries bytes has more time than one that did not start.
    #[tokio::test(start_paused = true)]
    async fn a_close_ends_each_session_and_waits_for_a_short_time() {
        let hangup = Hangup::default();
        let (quiet, _open) = tokio::io::duplex(8);
        let (live, mut input) = hangup.session(quiet);
        let read = tokio::spawn(async move {
            let got = input.read(&mut [0u8; 8]).await;
            drop(live);
            got.unwrap_err().kind()
        });
        tokio::task::yield_now().await;
        let start = tokio::time::Instant::now();
        hangup.close().await;
        assert_eq!(read.await.unwrap(), io::ErrorKind::ConnectionAborted);
        assert!(start.elapsed().is_zero());

        let (stays, mut input) = hangup.session(tokio::io::empty());
        hangup.close().await;
        assert_eq!(start.elapsed(), NOT_STARTED, "it did not start");
        let _ = input.read(&mut [0u8; 8]).await;
        hangup.close().await;
        assert_eq!(start.elapsed(), NOT_STARTED + LAST_WORDS);
        hangup.ended(stays).await;
        let end = NOT_STARTED + 2 * LAST_WORDS + LEAVING;
        assert_eq!(start.elapsed(), end);
        hangup.close().await;
        assert_eq!(start.elapsed(), end, "none left");
    }

    /// A session that ended by itself gives the exit code of the command: its
    /// end waits for no signal, and a signal that comes then waits for the end
    /// of the process.
    #[tokio::test(start_paused = true)]
    async fn a_session_that_ended_by_itself_does_not_wait_for_the_signal() {
        let hangup = Hangup::default();
        let (live, mut input) = hangup.session(tokio::io::empty());
        assert_eq!(input.read(&mut [0u8; 8]).await.unwrap(), 0);
        let start = tokio::time::Instant::now();
        let signal = tokio::spawn({
            let hangup = hangup.clone();
            async move { hangup.close().await }
        });
        tokio::task::yield_now().await;
        hangup.ended(live).await;
        assert!(start.elapsed().is_zero());
        signal.await.unwrap();
        assert_eq!(start.elapsed(), LAST_WORDS);
    }
}
