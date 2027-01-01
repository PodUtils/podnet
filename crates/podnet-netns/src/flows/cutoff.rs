//! The reset of a TCP socket after its last byte: the far side of a broken flow
//! ([`super::Entry::broken`]).
//!
//! A kernel that resets a connection drops the bytes that still wait for a slow
//! peer. So the end of a [`Held`] first waits until the kernel of the peer
//! acknowledged each byte.
//!
//! The dial of a flow runs in [`Cutoff::scope`]. A network whose socket goes to
//! the target itself dials in [`to_target`], and its dialer gives the socket as
//! [`hold`]. WARP and `wg:` have a TCP stack of their own, and their dial gives the
//! same word ([`Cutoff::takes`]). No other way takes a reset: a proxy can drop the
//! bytes that it still has when it gets one, and a relay has no word for it. The
//! target then gets a clean end after each byte. A socket to the server of such a
//! network is no socket to the target: [`hold`] leaves it as it is.

use std::future::Future;
use std::io;
use std::os::fd::{AsRawFd as _, RawFd};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use pod_core::ResetWhenSent;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Sleep;

/// The time between two looks at the bytes that wait: the first and the last one.
const LOOK: (Duration, Duration) = (Duration::from_millis(5), Duration::from_millis(500));

tokio::task_local! {
    /// The word of the flow, and true in [`to_target`].
    static CUTOFF: (Cutoff, bool);
}

/// The word of a flow to the socket of its far side.
#[derive(Clone, Default)]
pub struct Cutoff(Arc<Shared>);

#[derive(Default)]
struct Shared {
    sockets: AtomicUsize,
    resets: AtomicBool,
    /// The reset of a stream that is no socket of the kernel.
    stream: OnceLock<ResetWhenSent>,
}

impl Cutoff {
    /// Run `work`, the dial of a flow: a socket to its target takes this word.
    pub async fn scope<F: Future>(&self, work: F) -> F::Output {
        CUTOFF.scope((self.clone(), false), work).await
    }

    /// `tcp`, which takes this word.
    pub fn hold(&self, tcp: TcpStream) -> Held {
        self.0.sockets.fetch_add(1, Ordering::SeqCst);
        Held {
            tcp,
            cutoff: Some(self.clone()),
            look: None,
        }
    }

    /// The far side takes this word through `reset` of its dial
    /// ([`pod_core::Connected::reset`]). None changes nothing.
    pub fn takes(&self, reset: Option<ResetWhenSent>) {
        if let Some(reset) = reset {
            let _ = self.0.stream.set(reset);
        }
    }

    /// True while a socket takes this word, or when a stream does.
    pub fn holds(&self) -> bool {
        self.0.sockets.load(Ordering::SeqCst) > 0 || self.0.stream.get().is_some()
    }

    /// From now on the end of the socket is a reset. Its shutdown waits until the
    /// peer has each byte, and its drop resets it. A stream gets its reset after
    /// the bytes that it took, also when it drops before. Call this after the last
    /// write and before the drop.
    pub fn reset(&self) {
        self.0.resets.store(true, Ordering::SeqCst);
        if let Some(reset) = self.0.stream.get() {
            reset();
        }
    }

    fn resets(&self) -> bool {
        self.0.resets.load(Ordering::SeqCst)
    }
}

/// Run `work`: its sockets go to the target of the flow.
pub async fn to_target<F: Future>(work: F) -> F::Output {
    match CUTOFF.try_with(|(cutoff, _)| cutoff.clone()) {
        Ok(cutoff) => CUTOFF.scope((cutoff, true), work).await,
        Err(_) => work.await,
    }
}

/// `tcp`, which takes the word of the flow whose dial runs now, if it goes to the
/// target of a flow.
pub fn hold(tcp: TcpStream) -> Held {
    match CUTOFF.try_with(Clone::clone) {
        Ok((cutoff, true)) => cutoff.hold(tcp),
        _ => Held {
            tcp,
            cutoff: None,
            look: None,
        },
    }
}

/// A TCP socket whose end can be a reset.
pub struct Held {
    tcp: TcpStream,
    cutoff: Option<Cutoff>,
    look: Option<(Pin<Box<Sleep>>, Duration)>,
}

impl Held {
    /// Ready when the peer acknowledged each byte, or when it is gone.
    fn poll_sent(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            match unsent(self.tcp.as_raw_fd()) {
                Ok(0) => return Poll::Ready(Ok(())),
                // After a reset of the peer, the count stays as it was.
                Ok(_) if closed(self.tcp.as_raw_fd()) => return Poll::Ready(Ok(())),
                Ok(_) => {}
                // The kernel does not say it: a clean end loses no byte.
                Err(_) => {
                    self.release();
                    return Pin::new(&mut self.tcp).poll_shutdown(cx);
                }
            }
            let (sleep, pause) = self
                .look
                .get_or_insert_with(|| (Box::pin(tokio::time::sleep(LOOK.0)), LOOK.0));
            std::task::ready!(sleep.as_mut().poll(cx));
            *pause = (*pause * 2).min(LOOK.1);
            sleep.as_mut().reset(tokio::time::Instant::now() + *pause);
        }
    }

    fn release(&mut self) {
        if let Some(cutoff) = self.cutoff.take() {
            cutoff.0.sockets.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.cutoff.as_ref().is_some_and(Cutoff::resets) {
            reset_at_close(self.tcp.as_raw_fd());
        }
        self.release();
    }
}

impl AsyncRead for Held {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_read(cx, buf)
    }
}

impl AsyncWrite for Held {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.tcp).poll_write(cx, data)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.tcp).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.tcp.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match this.cutoff.as_ref().is_some_and(Cutoff::resets) {
            true => this.poll_sent(cx),
            false => Pin::new(&mut this.tcp).poll_shutdown(cx),
        }
    }
}

/// True when `fd` is a TCP socket.
pub fn is_tcp(fd: RawFd) -> bool {
    let mut protocol: libc::c_int = 0;
    let mut len = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `protocol` and `len` live through the call, and `len` is the size of
    // `protocol`.
    let done = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PROTOCOL,
            (&raw mut protocol).cast(),
            &raw mut len,
        )
    };
    done == 0 && protocol == libc::IPPROTO_TCP
}

/// Wait until the peer of the TCP socket `fd` has each byte, for `limit` at most.
/// The next close of `fd` is then a reset. `fd` must be open as long as this future
/// lives.
pub async fn reset_after_the_last_byte(fd: RawFd, limit: Duration) {
    after_the_last_byte(fd, limit).await;
    reset_at_close(fd);
}

/// The same wait with no reset.
pub async fn after_the_last_byte(fd: RawFd, limit: Duration) {
    let sent = async {
        let mut pause = LOOK.0;
        while matches!(unsent(fd), Ok(1..)) && !closed(fd) {
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(LOOK.1);
        }
    };
    let _ = tokio::time::timeout(limit, sent).await;
}

/// True when the connection of the TCP socket `fd` is over: a reset, or a time-out. Its
/// bytes go nowhere. [`super::hung_up`] is true also when both sides ended and the
/// last bytes are still on their way.
fn closed(fd: RawFd) -> bool {
    const TCP_CLOSE: u8 = 7;
    // The first byte of `tcp_info` is the state.
    let mut state = 0u8;
    let mut len = 1 as libc::socklen_t;
    // SAFETY: `state` and `len` live through the call, and `len` is the size of `state`.
    let done = unsafe {
        libc::getsockopt(
            fd,
            libc::IPPROTO_TCP,
            libc::TCP_INFO,
            (&raw mut state).cast(),
            &raw mut len,
        )
    };
    match done {
        0 => state == TCP_CLOSE,
        // A kernel that does not say it.
        _ => super::hung_up(fd),
    }
}

/// The bytes that the peer of the TCP socket `fd` did not acknowledge.
fn unsent(fd: RawFd) -> io::Result<usize> {
    let mut bytes: libc::c_int = 0;
    // SAFETY: `bytes` is an int that lives through the call.
    match unsafe { libc::ioctl(fd, libc::TIOCOUTQ, &raw mut bytes) } {
        0 => Ok(bytes.max(0) as usize),
        _ => Err(io::Error::last_os_error()),
    }
}

/// The next close of the TCP socket `fd` resets it (`SO_LINGER` 0).
fn reset_at_close(fd: RawFd) {
    let linger = libc::linger {
        l_onoff: 1,
        l_linger: 0,
    };
    // SAFETY: `linger` is a value of the type of this option, and it lives through
    // the call.
    unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_LINGER,
            (&raw const linger).cast(),
            size_of::<libc::linger>() as libc::socklen_t,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    /// A peer that reads late gets each byte, and then the end that the flow says.
    /// With no word, and for a socket that does not go to the target, it is a clean
    /// end.
    #[tokio::test]
    async fn a_reset_comes_after_the_last_byte() {
        pod_testkit::need_loopback!();
        const BYTES: usize = 3_000_000;
        for (scoped, resets) in [(true, true), (true, false), (false, true)] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
            let Ok(listener) = listener else {
                return;
            };
            let to = listener.local_addr().unwrap();
            let cutoff = Cutoff::default();
            let dial = async { hold(TcpStream::connect(to).await.unwrap()) };
            let mut near = match scoped {
                true => cutoff.scope(to_target(dial)).await,
                false => cutoff.scope(dial).await,
            };
            assert_eq!(cutoff.holds(), scoped);
            let (mut far, _) = listener.accept().await.unwrap();
            let sends = tokio::spawn(async move {
                near.write_all(&vec![7; BYTES]).await.unwrap();
                if resets {
                    cutoff.reset();
                }
                near.shutdown().await.unwrap();
                drop(near);
                assert!(!cutoff.holds());
            });
            tokio::time::sleep(Duration::from_millis(300)).await;
            let mut got = Vec::new();
            let end = far.read_to_end(&mut got).await.map_err(|e| e.kind());
            assert_eq!(got.len(), BYTES, "scoped {scoped}, resets {resets}");
            let want = match scoped && resets {
                true => Err(io::ErrorKind::ConnectionReset),
                false => Ok(BYTES),
            };
            assert_eq!(end, want, "scoped {scoped}, resets {resets}");
            sends.await.unwrap();
        }
    }
}
