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
    // SAFETY: a call on a descriptor. A pipe, a file or a terminal gives
    // ENOTSOCK, and nothing changes.
    let _ = unsafe { libc::shutdown(fd, libc::SHUT_WR) };
    give_back(fd)
}

/// Put `/dev/null` in the place of `fd`. The file or the socket of `fd` itself stays
/// as it is for the other processes that have it.
fn give_back(fd: std::os::fd::RawFd) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;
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

/// Give the standard error back when `ssh` left: a program that reads what
/// `ssh` says waits for the end of that pipe, which this process shares, and the
/// last words of a session take two round trips more. This never ends.
pub async fn let_go_of_ssh() {
    // The output can have its end already, and the input shows the end of `ssh`.
    while !gone(libc::STDIN_FILENO) && !gone(libc::STDOUT_FILENO) {
        tokio::time::sleep(LOOK).await;
    }
    // With -v, the lines after the end are wanted. No `shutdown` here: the standard
    // error of a service is one socket of the journal, and its other programs write on.
    if !tracing::enabled!(tracing::Level::DEBUG) {
        let _ = give_back(libc::STDERR_FILENO);
    }
    std::future::pending().await
}
/// How often [`let_go_of_ssh`] looks: `ssh` closes its pipes about the time of
/// its signal.
const LOOK: std::time::Duration = std::time::Duration::from_millis(5);

/// Whether `fd` is a pipe or a socket whose other end is closed.
fn gone(fd: std::os::fd::RawFd) -> bool {
    let mut poll = libc::pollfd {
        fd,
        events: 0,
        revents: 0,
    };
    // SAFETY: one valid pollfd and no wait.
    let ready = unsafe { libc::poll(&mut poll, 1, 0) };
    ready == 1 && poll.revents & (libc::POLLERR | libc::POLLHUP) != 0
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::os::fd::AsRawFd as _;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    /// A pipe or a socket shows that its other end is closed, and a file never does.
    #[test]
    fn an_end_that_left_is_seen() {
        let (read, write) = std::io::pipe().unwrap();
        let (near, far) = UnixStream::pair().unwrap();
        let null = std::fs::File::create("/dev/null").unwrap();
        for fd in [write.as_raw_fd(), near.as_raw_fd(), null.as_raw_fd()] {
            assert!(!super::gone(fd));
        }
        drop((read, far));
        assert!(super::gone(write.as_raw_fd()));
        assert!(super::gone(near.as_raw_fd()));
    }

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
