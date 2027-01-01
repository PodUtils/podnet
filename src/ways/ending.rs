//! The end of the sessions of a pair at their target. The node says it to each
//! operator over the ways that still stand, before it leaves them.

use std::collections::HashSet;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use crate::relay_reverse::PAIR_ENDED;
use pod_relay::reverse::{Handler, SessionId};
use pod_session::keep::Keeper;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};
use tokio::sync::watch;

/// The time for the last words of the sessions.
const LAST_WORDS: Duration = Duration::from_secs(2);

/// Ends the targets of the sessions of one pair.
#[derive(Clone)]
pub(super) struct Ending(Arc<State>);

struct State {
    over: watch::Sender<bool>,
    /// The sessions whose target ended its output while the operator can still send.
    /// Nothing reads such a target, so its end alone does not reach the operator.
    quiet: Mutex<HashSet<SessionId>>,
}

impl State {
    fn quiet(&self) -> MutexGuard<'_, HashSet<SessionId>> {
        self.quiet.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for Ending {
    fn default() -> Self {
        Ending(Arc::new(State {
            over: watch::Sender::new(false),
            quiet: Mutex::default(),
        }))
    }
}

/// The id of the session of the layer whose target opens in this task, for the target.
/// [`Ending::end`] finds the session by it.
pub(super) fn id_of_layer() -> SessionId {
    let id = pod_session::handover::current().map(|id| id.to_string());
    id.and_then(|id| SessionId::parse(id.as_bytes()).ok())
        .unwrap_or_else(|| SessionId::parse(&[b'0'; 32]).expect("32 hex digits are an id"))
}

/// The id of the layer of [`id_of_layer`].
fn layer_of(id: &SessionId) -> pod_session::secret::SessionId {
    let digits = u128::from_str_radix(id.as_str(), 16).unwrap_or_default();
    pod_session::secret::SessionId(digits.to_be_bytes())
}

impl Ending {
    /// Whether the pair ended: no session gets a target from now on.
    pub(super) fn is_over(&self) -> bool {
        *self.0.over.borrow()
    }

    /// End each session, and wait until `kept` gives none, for [`LAST_WORDS`] at
    /// most: a way that is silent takes no word. `keeper` ends a session whose target
    /// is quiet: its operator comes back on a new link and hears why, so the ways then
    /// stand for the whole time.
    pub(super) async fn end(
        &self,
        kept: impl Fn() -> usize,
        keeper: Option<&Keeper<DuplexStream>>,
    ) {
        self.0.over.send_replace(true);
        let quiet: Vec<_> = self.0.quiet().iter().map(layer_of).collect();
        let said = async {
            while kept() > 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let told = async {
            let Some(keeper) = keeper.filter(|_| !quiet.is_empty()) else {
                return;
            };
            let ends = quiet.iter().map(|id| keeper.end(id, PAIR_ENDED));
            futures::future::join_all(ends).await;
            std::future::pending().await
        };
        let both = async { tokio::join!(said, told) };
        let _ = tokio::time::timeout(LAST_WORDS, both).await;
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
        let mut over = self.ending.0.over.subscribe();
        let ending = self.ending.clone();
        Box::pin(async move {
            let target = target.await?;
            let over = Box::pin(async move {
                if over.wait_for(|over| *over).await.is_err() {
                    std::future::pending::<()>().await;
                }
            });
            Ok(Until {
                target,
                over,
                id,
                ending,
            })
        })
    }
}

/// The target of a session. Its reads fail when the pair ended.
pub(super) struct Until<T> {
    target: T,
    over: Pin<Box<dyn Future<Output = ()> + Send>>,
    id: SessionId,
    ending: Ending,
}

impl<T> Drop for Until<T> {
    fn drop(&mut self) {
        self.ending.0.quiet().remove(&self.id);
    }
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
        let before = buf.filled().len();
        let read = Pin::new(&mut self.target).poll_read(cx, buf);
        let end = buf.remaining() > 0 && buf.filled().len() == before;
        if end && matches!(read, Poll::Ready(Ok(()))) {
            self.ending.0.quiet().insert(self.id);
        }
        read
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
