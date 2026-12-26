//! A standard output that ends when the far end ends its bytes (T-963).
//!
//! `shutdown` of `tokio::io::stdout()` flushes and leaves the descriptor open.
//! With the resumable layer, the end of the target ends one direction only:
//! the session waits for the end of the input. `ssh` closes the input of its
//! `ProxyCommand` only after the end of its output. So neither side ended, and
//! `ssh` waited with no limit for a target that closed at once. This writer
//! closes the standard output at `shutdown`.

use std::io;
use std::pin::Pin;
use std::task::{ready, Context, Poll};

use tokio::io::AsyncWrite;

/// The standard output of the process, whose reader gets the end of the bytes
/// at `shutdown`. Each write is flushed ([`super::FlushEach`]).
pub fn stdout() -> ClosesAtEnd<super::FlushEach<tokio::io::Stdout>> {
    ClosesAtEnd::new(super::FlushEach::new(tokio::io::stdout()), close_stdout)
}

/// A writer that runs `close` once, after the shutdown of the inner writer.
pub struct ClosesAtEnd<W> {
    inner: W,
    close: Option<fn() -> io::Result<()>>,
}

impl<W> ClosesAtEnd<W> {
    /// Wrap `inner`; `close` runs after its shutdown.
    pub fn new(inner: W, close: fn() -> io::Result<()>) -> ClosesAtEnd<W> {
        ClosesAtEnd {
            inner,
            close: Some(close),
        }
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for ClosesAtEnd<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.close.is_none() {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.close.is_none() {
            return Poll::Ready(Ok(()));
        }
        let ended = ready!(Pin::new(&mut self.inner).poll_shutdown(cx));
        let closed = self.close.take().map_or(Ok(()), |close| close());
        Poll::Ready(ended.and(closed))
    }
}

/// End the standard output of the process ([`end_output`]).
fn close_stdout() -> io::Result<()> {
    end_output(libc::STDOUT_FILENO)
}

/// End the bytes that go out at `fd`, and put `/dev/null` in its place: the
/// reader of a pipe gets the end, and no later file of the process takes the
/// number. A client can give one end of a socket pair as the input and as the
/// output (libssh does): the input holds that socket open, so the shutdown of
/// its write side ends the bytes, and the input goes on.
fn end_output(fd: std::os::fd::RawFd) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;
    // SAFETY: a call on a descriptor. A pipe, a file or a terminal gives
    // ENOTSOCK, and nothing changes.
    let _ = unsafe { libc::shutdown(fd, libc::SHUT_WR) };
    let done = match std::fs::OpenOptions::new().write(true).open("/dev/null") {
        // SAFETY: both descriptors are open; dup2 replaces `fd` in one step.
        Ok(null) => unsafe { libc::dup2(null.as_raw_fd(), fd) },
        // SAFETY: nothing in the process writes to `fd` after its end.
        Err(_) => unsafe { libc::close(fd) },
    };
    match done {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::os::fd::AsRawFd as _;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    /// One end of a socket pair is the input and the output (libssh): the
    /// client gets the end of the output, and its bytes still come in.
    #[test]
    fn a_socket_that_is_the_input_too_ends_its_output_only() {
        let (mut client, output) = UnixStream::pair().unwrap();
        let mut input = output.try_clone().unwrap();
        for end in [&client, &input] {
            end.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        }
        (&output).write_all(b"last").unwrap();
        super::end_output(output.as_raw_fd()).unwrap();
        let mut got = Vec::new();
        client.read_to_end(&mut got).expect("the end of the output");
        assert_eq!(got, b"last");
        client.write_all(b"more").unwrap();
        let mut more = [0u8; 4];
        input.read_exact(&mut more).expect("the input goes on");
        assert_eq!(&more, b"more");
    }
}
