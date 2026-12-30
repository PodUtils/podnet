//! The end of the sessions of a pair at their target. The node says it to each
//! operator over the ways that still stand, before it leaves them.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use crate::relay_reverse::PAIR_ENDED;
use pod_relay::reverse::{Handler, SessionId};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;

/// The time for the last words of the sessions.
const LAST_WORDS: Duration = Duration::from_secs(2);

/// Ends the targets of the sessions of one pair.
#[derive(Clone)]
pub(super) struct Ending(Arc<watch::Sender<bool>>);

impl Default for Ending {
    fn default() -> Self {
        Ending(Arc::new(watch::Sender::new(false)))
    }
}

impl Ending {
    /// Whether the pair ended: no session gets a target from now on.
    pub(super) fn is_over(&self) -> bool {
        *self.0.borrow()
    }

    /// End each session, and wait until `kept` gives none, for [`LAST_WORDS`] at
    /// most: a way that is silent takes no word.
    pub(super) async fn end(&self, kept: impl Fn() -> usize) {
        self.0.send_replace(true);
        let said = async {
            while kept() > 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let _ = tokio::time::timeout(LAST_WORDS, said).await;
    }

    /// `inner` with targets that end with the pair.
    pub(super) fn over<H: Handler>(&self, inner: H) -> Ends<H> {
        Ends {
            inner,
            ending: self.clone(),
        }
    }
}

/// A handler of [`Ending::over`].
pub(super) struct Ends<H> {
    inner: H,
    ending: Ending,
}

impl<H: Handler> Handler for Ends<H> {
    type Stream = Until<H::Stream>;

    fn open(&self, id: SessionId) -> pod_relay::reverse::Opening<Self::Stream> {
        if self.ending.is_over() {
            return Box::pin(async { Err(PAIR_ENDED.to_string()) });
        }
        let target = self.inner.open(id);
        let mut over = self.ending.0.subscribe();
        Box::pin(async move {
            let target = target.await?;
            let over = Box::pin(async move {
                if over.wait_for(|over| *over).await.is_err() {
                    std::future::pending::<()>().await;
                }
            });
            Ok(Until { target, over })
        })
    }
}

/// The target of a session. Its reads fail when the pair ended.
pub(super) struct Until<T> {
    target: T,
    over: Pin<Box<dyn Future<Output = ()> + Send>>,
}

fn ended() -> io::Error {
    io::Error::new(
        io::ErrorKind::ConnectionAborted,
        "the pair of the session ended",
    )
}

impl<T: AsyncRead + Unpin> AsyncRead for Until<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.over.as_mut().poll(cx).is_ready() {
            // The next poll of a future that ended is not allowed.
            self.over = Box::pin(std::future::ready(()));
            return Poll::Ready(Err(ended()));
        }
        Pin::new(&mut self.target).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Until<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.target).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.target).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.target).poll_shutdown(cx)
    }
}
