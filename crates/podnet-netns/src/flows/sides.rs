//! The two sides of the copy of a flow, with the marks of its bytes and ends.
//!
//! A side that is reset before its end (a program that crashed, or that closed
//! with unread input) is not at its end. The copy of tokio drops the bytes that
//! it holds when a side fails, and the other side then gets a clean end: it takes
//! the part that it has for the whole. So a side can end its bytes at a reset
//! ([`OnError::Reset`], [`Far::finishes`], [`Far::breaks`]): the copy gives them to the
//! other side, and the flow is [`Entry::broken`]. A side that can be reset itself
//! ([`Watched::takes_reset`], [`Far::takes_reset`]) then gets no end from the copy:
//! the owner resets it after its bytes.

use std::io;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::Entry;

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
    /// The same, and the flow is broken: see the module.
    Reset,
}

fn fatal(e: &io::Error) -> bool {
    e.kind() != io::ErrorKind::Interrupted
}

/// The error of a write that says how the bytes of that side end. A kernel gives
/// a reset one time: when a write takes it, the next read gives the bytes that are
/// there, and then a clean end. `BrokenPipe` says nothing of the kind: the side
/// can have ended well before.
fn end_of(e: &io::Error) -> Option<io::ErrorKind> {
    Some(e.kind()).filter(|kind| *kind != io::ErrorKind::BrokenPipe)
}

/// True when a failed read says that the side did not send all. A TLS session that
/// ends with no word of its own (`UnexpectedEof`) is a common end of a proxy.
fn cuts(e: &io::Error) -> bool {
    e.kind() != io::ErrorKind::UnexpectedEof
}

/// `polled`, or the error that a write took when the read is at its end.
fn ended(
    polled: Poll<io::Result<()>>,
    empty: bool,
    failed: &mut Option<io::ErrorKind>,
) -> Poll<io::Result<()>> {
    match polled {
        Poll::Ready(Ok(())) if empty => {
            Poll::Ready(failed.take().map_or(Ok(()), |k| Err(k.into())))
        }
        Poll::Ready(Err(e)) if !cuts(&e) && failed.is_some() => {
            Poll::Ready(Err(failed.take().map_or(e, Into::into)))
        }
        polled => polled,
    }
}

/// The client side of a flow: each byte in both directions and the end of
/// each side pass here.
pub struct Watched<S> {
    pub(super) inner: S,
    pub(super) entry: Arc<Entry>,
    pub(super) on_error: OnError,
    pub(super) takes_reset: bool,
    /// The copy gave it each byte of the far side and the end.
    pub(super) shut: bool,
    /// Its read side ended.
    pub(super) over: bool,
    /// The error of a write, for the read ([`end_of`]).
    pub(super) failed: Option<io::ErrorKind>,
}

impl<S> Watched<S> {
    /// True when the client was given each byte of the far side and the end:
    /// the kernel can still hold some of them.
    pub fn has_all(&self) -> bool {
        self.shut
    }

    /// With `yes`, the owner can reset the client: it gets no end when the flow is
    /// broken.
    pub fn takes_reset(self, yes: bool) -> Watched<S> {
        Watched {
            takes_reset: yes,
            ..self
        }
    }

    /// `polled`, or `instead` for an error of a client that takes no more
    /// bytes.
    fn written<T>(&mut self, polled: Poll<io::Result<T>>, instead: T) -> Poll<io::Result<T>> {
        match polled {
            Poll::Ready(Err(e)) if self.on_error != OnError::End && fatal(&e) => {
                if !self.over {
                    self.failed = self.failed.or(end_of(&e));
                }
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
        let empty = buf.filled().len() == before && buf.remaining() > 0;
        let polled = ended(polled, empty, &mut this.failed);
        if let Poll::Ready(Ok(())) = &polled {
            match buf.filled().len() > before {
                true => this.entry.touch(),
                false if empty => {
                    this.over = true;
                    this.entry.close_half();
                }
                false => {}
            }
        }
        if let Poll::Ready(Err(e)) = &polled {
            if matches!(this.on_error, OnError::Finish | OnError::Reset) && fatal(e) {
                if this.on_error == OnError::Reset && cuts(e) {
                    this.entry.break_off();
                }
                this.over = true;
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
        let polled = match this.takes_reset && this.entry.broken() {
            true => Pin::new(&mut this.inner).poll_flush(cx),
            false => Pin::new(&mut this.inner).poll_shutdown(cx),
        };
        this.shut |= matches!(polled, Poll::Ready(Ok(())));
        if polled.is_ready() {
            this.entry.give();
        }
        this.written(polled, ())
    }
}

/// The far side of a flow. The copy shuts it down after it wrote each byte of
/// the client: that is the mark for [`super::Flow::client_gone`].
pub struct Far<S> {
    pub(super) inner: S,
    pub(super) entry: Arc<Entry>,
    /// The far side ended or failed.
    pub(super) over: bool,
    /// A failed read is the end of its bytes, and this is the word for the flow when it
    /// takes no more ([`Entry::forget`] or `leave`).
    pub(super) at_reset: Option<fn(&Entry)>,
    /// A failed read ended its bytes.
    pub(super) broke: bool,
    pub(super) takes_reset: bool,
    /// The error of a write, for the read ([`end_of`]).
    pub(super) failed: Option<io::ErrorKind>,
}

impl<S> Far<S> {
    /// The far side, when it has each byte of the client and has not ended:
    /// the kernel or the stack can still hold some of them.
    pub fn still_open(self) -> Option<S> {
        (self.has_all() && !self.over).then_some(self.inner)
    }

    /// True when the copy gave the far side each byte of the client and the end.
    pub fn has_all(&self) -> bool {
        self.entry.handed.load(Ordering::SeqCst)
    }

    /// A fatal error of the write side: the client still gets the bytes that came.
    fn refuses(&mut self, e: &io::Error) -> bool {
        let refuses = fatal(e);
        if refuses {
            if !self.over {
                self.failed = self.failed.or(end_of(e));
            }
            self.at_reset.unwrap_or(Entry::leave)(&self.entry);
        }
        refuses
    }

    pub fn into_inner(self) -> S {
        self.inner
    }

    /// A reset of the far side is the end of its bytes, and the flow is broken. The far
    /// side is the peer that acknowledges the FIN ([`super::Flow::settled`]).
    pub fn finishes(self) -> Far<S> {
        Far {
            at_reset: Some(Entry::forget),
            ..self
        }
    }

    /// The same for a flow whose client is that peer.
    pub fn breaks(self) -> Far<S> {
        Far {
            at_reset: Some(Entry::leave),
            ..self
        }
    }

    /// True when the far side was reset before its end: it did not send all.
    pub fn broke(&self) -> bool {
        self.broke
    }

    /// With `yes`, the owner can reset the far side: it gets no end when the
    /// flow is broken.
    pub fn takes_reset(self, yes: bool) -> Far<S> {
        Far {
            takes_reset: yes,
            ..self
        }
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
        let empty = buf.filled().len() == before && buf.remaining() > 0;
        let polled = ended(polled, empty, &mut this.failed);
        match &polled {
            Poll::Ready(Ok(())) => this.over |= empty,
            Poll::Ready(Err(e)) if fatal(e) && (this.at_reset.is_some() || !cuts(e)) => {
                this.over = true;
                this.entry.close_half();
                // With no word of its own, a TLS session can still take bytes.
                if let Some(word) = this.at_reset.filter(|_| cuts(e)) {
                    this.broke = true;
                    this.entry.break_off();
                    word(&this.entry);
                }
                return Poll::Ready(Ok(()));
            }
            Poll::Ready(Err(e)) => this.over |= fatal(e),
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
        // The last bytes of a client that ended: no read of the client shows them.
        if matches!(polled, Poll::Ready(Ok(n)) if n > 0) && this.entry.half_closed() {
            this.entry.touch();
        }
        if let Poll::Ready(Err(e)) = &polled {
            // It takes no more bytes. Those that it sent are still there, here or
            // in the copy: the client gets them, and then the flow ends.
            if this.refuses(e) {
                return Poll::Ready(Ok(data.len()));
            }
        }
        polled
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_flush(cx) {
            Poll::Ready(Err(e)) if this.refuses(&e) => Poll::Ready(Ok(())),
            polled => polled,
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let polled = match this.takes_reset && this.entry.broken() {
            true => Pin::new(&mut this.inner).poll_flush(cx),
            false => Pin::new(&mut this.inner).poll_shutdown(cx),
        };
        let Poll::Ready(done) = polled else {
            return Poll::Pending;
        };
        let refused = done.as_ref().is_err_and(|e| this.refuses(e));
        this.over |= done.is_err();
        this.entry.hand_on();
        Poll::Ready(if refused { Ok(()) } else { done })
    }
}
