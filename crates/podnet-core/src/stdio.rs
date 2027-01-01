//! The standard input and output of a command that carries a session on them
//! (`relay connect`, `derp connect`), and whether a byte of them moved.
//!
//! The caller of such a command often has another way. It may take it with nothing
//! lost only while no byte was read from its input and none written to its output. So
//! a failure has the exit code of its cause only until then, and 74 after it
//! ([`settle`]).
//!
//! To keep that time long, [`held`] looks at the bytes of the input and does not take
//! them: `tee` for a pipe, and `MSG_PEEK` for a socket. The reader gets them, and can
//! send them with the opening of its session, while they are still in the pipe of the
//! caller. They are taken when the far side answers with its first byte, when more
//! than [`HOLD`] bytes came, or some time after the first ones. A terminal, a file and
//! a kernel with no `tee` have no such look: the first read there takes the bytes.

use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd, RawFd};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::task::{ready, Context, Poll};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;

use crate::exit::{self, Fault};
use crate::told::Told;

/// The most bytes that wait in the pipe of the caller while the reader has them.
const HOLD: usize = 16 * 1024;
/// How long the bytes wait there when the far side says nothing.
const HOLD_FOR: Duration = Duration::from_secs(30);
/// How often the input is looked at while bytes wait there: a pipe does not say
/// that it got more.
const LOOK: (Duration, Duration) = (Duration::from_millis(5), Duration::from_millis(20));
/// The bytes of one read, and the reads that wait for the session.
const CHUNK: usize = 64 * 1024;
const CHUNKS: usize = 4;

/// A byte of the input was taken by a command that reads it itself.
pub fn byte_taken() {
    MOVED.taken.store(true, SeqCst);
}

/// A byte of the output was written by a command that writes it itself.
pub fn byte_written() {
    MOVED.written.store(true, SeqCst);
}

/// What moved so far.
#[derive(Default)]
struct Moved {
    /// A byte of the input was taken from the caller.
    taken: AtomicBool,
    /// A byte of the input was seen, and is still there for the caller.
    seen: AtomicBool,
    /// A byte of the output was written.
    written: AtomicBool,
}

static MOVED: Moved = Moved {
    taken: AtomicBool::new(false),
    seen: AtomicBool::new(false),
    written: AtomicBool::new(false),
};

impl Moved {
    /// Whether the caller cannot take another way with nothing lost after `err`. The
    /// bytes that were only seen count when the session had started, as the far side
    /// can have them, and when `err` does not say whether it had.
    fn after(&self, err: &anyhow::Error) -> bool {
        let at_far_side = || exit::told_of(err).is_none_or(|told| told.started);
        self.taken.load(SeqCst)
            || self.written.load(SeqCst)
            || (self.seen.load(SeqCst) && at_far_side())
    }
}

/// `err` with the exit code 74 when a byte of the standard input or output moved.
/// The cause stays as the word of the error. An error of a command that did not use
/// [`stdin`], [`held`] or [`output`] stays as it is.
pub fn settle(err: anyhow::Error) -> anyhow::Error {
    match MOVED.after(&err) {
        true => moved(err),
        false => err,
    }
}

/// `err` of a session whose bytes moved.
pub fn moved(err: anyhow::Error) -> anyhow::Error {
    let mut told = Told::of(&err);
    told.started = true;
    let step = "bytes of the session moved before this: look at what ran at the other end before a new try (exit 74)";
    let err = crate::hop::with_step(step, err);
    exit::tell(exit::fault(Fault::Cut, err), told)
}

/// Opens when the bytes of the input are to be taken.
struct Gate {
    open: AtomicBool,
    /// An eventfd that wakes the reader.
    wake: Option<OwnedFd>,
}

impl Gate {
    fn new() -> Arc<Gate> {
        // SAFETY: the call makes a new descriptor, or fails with -1.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        // SAFETY: a good descriptor of this call that nobody else has.
        let wake = (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) });
        Arc::new(Gate {
            open: AtomicBool::new(false),
            wake,
        })
    }

    fn open(&self) {
        if self.open.swap(true, SeqCst) {
            return;
        }
        if let Some(wake) = &self.wake {
            let one = 1u64;
            // SAFETY: a write of 8 live bytes to an eventfd.
            unsafe { libc::write(wake.as_raw_fd(), (&raw const one).cast(), 8) };
        }
    }

    fn is_open(&self) -> bool {
        self.open.load(SeqCst)
    }
}

/// The standard input: each byte is taken when it is read.
pub fn stdin() -> Input {
    Input::new(libc::STDIN_FILENO, None, &MOVED)
}

/// The standard input and `output` of one session, which takes no byte of the input
/// before the far side answers.
pub fn held<W>(output: W) -> (Input, Output<W>) {
    held_on(libc::STDIN_FILENO, output, &MOVED)
}

fn held_on<W>(fd: RawFd, output: W, moved: &'static Moved) -> (Input, Output<W>) {
    let gate = Gate::new();
    let input = Input::new(fd, Some(gate.clone()), moved);
    let output = Output {
        inner: output,
        gate: Some(gate),
        moved,
    };
    (input, output)
}

/// `inner` as the standard output of a session.
pub fn output<W>(inner: W) -> Output<W> {
    Output {
        inner,
        gate: None,
        moved: &MOVED,
    }
}

/// The input of a session. A thread of its own reads it from the first read on, so a
/// read that waits does not hold the end of the process.
pub struct Input {
    start: Option<Reader>,
    chunks: mpsc::Receiver<io::Result<Vec<u8>>>,
    chunk: Vec<u8>,
    at: usize,
}

struct Reader {
    fd: RawFd,
    gate: Option<Arc<Gate>>,
    moved: &'static Moved,
    to: mpsc::Sender<io::Result<Vec<u8>>>,
}

impl Input {
    fn new(fd: RawFd, gate: Option<Arc<Gate>>, moved: &'static Moved) -> Input {
        let (to, chunks) = mpsc::channel(CHUNKS);
        Input {
            start: Some(Reader {
                fd,
                gate,
                moved,
                to,
            }),
            chunks,
            chunk: Vec::new(),
            at: 0,
        }
    }
}

impl AsyncRead for Input {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(reader) = self.start.take() {
            let thread = std::thread::Builder::new().name("stdin".into());
            thread.spawn(move || reader.run())?;
        }
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        if self.at == self.chunk.len() {
            match ready!(self.chunks.poll_recv(cx)) {
                Some(Ok(chunk)) => (self.chunk, self.at) = (chunk, 0),
                Some(Err(e)) => return Poll::Ready(Err(e)),
                None => return Poll::Ready(Ok(())),
            }
        }
        let n = buf.remaining().min(self.chunk.len() - self.at);
        buf.put_slice(&self.chunk[self.at..self.at + n]);
        self.at += n;
        Poll::Ready(Ok(()))
    }
}

/// How the bytes of a descriptor can be seen and not taken.
enum Look {
    /// A pipe: `tee` copies them into this one.
    Pipe(OwnedFd, OwnedFd),
    Socket,
}

impl Look {
    /// The way to look at `fd`, and the most bytes that can wait there.
    fn of(fd: RawFd) -> Option<(Look, usize)> {
        // SAFETY: a zeroed stat is a good one to fill, and fstat fills it.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut stat) } != 0 {
            return None;
        }
        match stat.st_mode & libc::S_IFMT {
            libc::S_IFSOCK => Some((Look::Socket, HOLD)),
            libc::S_IFIFO => {
                let mut ends = [0; 2];
                // SAFETY: an array of two numbers, which pipe2 fills.
                let made = unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) };
                if made != 0 {
                    return None;
                }
                // SAFETY: two good descriptors of this call that nobody else has.
                let (read, write) =
                    unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
                // SAFETY: a question about a descriptor.
                let size = unsafe { libc::fcntl(fd, libc::F_GETPIPE_SZ) };
                // Small writes leave parts of its pages empty: a writer must never
                // wait for the room of bytes that are only seen.
                let most = usize::try_from(size).unwrap_or(0) / 4;
                Some((Look::Pipe(read, write), HOLD.min(most)))
            }
            _ => None,
        }
    }

    /// All the bytes that are in `fd` now, [`HOLD`] at most.
    fn see(&self, fd: RawFd) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0u8; HOLD];
        let got = match self {
            Look::Socket => {
                let flags = libc::MSG_PEEK | libc::MSG_DONTWAIT;
                // SAFETY: a live buffer of its length.
                unsafe { libc::recv(fd, bytes.as_mut_ptr().cast(), bytes.len(), flags) }
            }
            Look::Pipe(read, write) => {
                // SAFETY: two pipes; the call waits for neither.
                let copied = unsafe {
                    libc::tee(fd, write.as_raw_fd(), bytes.len(), libc::SPLICE_F_NONBLOCK)
                };
                if copied <= 0 {
                    copied
                } else {
                    // SAFETY: a live buffer, and a pipe that has `copied` bytes.
                    unsafe {
                        libc::read(read.as_raw_fd(), bytes.as_mut_ptr().cast(), copied as usize)
                    }
                }
            }
        };
        match usize::try_from(got) {
            Ok(got) => {
                bytes.truncate(got);
                Ok(bytes)
            }
            Err(_) => match io::Error::last_os_error() {
                e if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
                {
                    Ok(Vec::new())
                }
                e => Err(e),
            },
        }
    }
}

/// What ended the time in which the bytes are only seen.
enum Next {
    /// Take the `usize` bytes that the session has, and go on.
    Take(usize),
    /// The input ended, or the session is gone.
    End,
}

impl Reader {
    fn run(self) {
        let seen = match &self.gate {
            Some(gate) => match self.look(gate) {
                Next::Take(seen) => seen,
                Next::End => return,
            },
            None => 0,
        };
        self.take(seen);
    }

    /// Give the bytes and leave them in the input, until the gate opens.
    fn look(&self, gate: &Gate) -> Next {
        let Some((look, most)) = Look::of(self.fd) else {
            return Next::Take(0);
        };
        let Some(wake) = gate.wake.as_ref().filter(|_| most > 0) else {
            return Next::Take(0);
        };
        let (mut seen, mut first) = (0, None::<Instant>);
        loop {
            let held_long = first.is_some_and(|at| at.elapsed() >= HOLD_FOR);
            if gate.is_open() || seen >= most || held_long {
                return Next::Take(seen);
            }
            let limit = match first {
                // The input says when its first byte comes.
                None => -1,
                Some(at) if at.elapsed() < Duration::from_secs(1) => LOOK.0.as_millis() as i32,
                Some(_) => LOOK.1.as_millis() as i32,
            };
            let of = |fd, events| libc::pollfd {
                fd,
                events,
                revents: 0,
            };
            let asks = if seen == 0 { libc::POLLIN } else { 0 };
            let mut polls = [
                of(wake.as_raw_fd(), libc::POLLIN),
                of(self.fd, asks | libc::POLLRDHUP),
            ];
            // An input that ended would wake each poll: then only the time counts.
            let count = if seen == 0 { 2 } else { 1 };
            // SAFETY: `count` valid entries.
            unsafe { libc::poll(polls.as_mut_ptr(), count, limit) };
            // SAFETY: one valid entry, and no wait.
            unsafe { libc::poll(&mut polls[1], 1, 0) };
            let ended = polls[1].revents & (libc::POLLHUP | libc::POLLRDHUP | libc::POLLERR) != 0;
            // After the question for the end: what came before the end is here.
            let Ok(bytes) = look.see(self.fd) else {
                return Next::Take(seen);
            };
            if bytes.len() > seen {
                self.moved.seen.store(true, SeqCst);
                first.get_or_insert_with(Instant::now);
                let new = bytes[seen..].to_vec();
                seen = bytes.len();
                if self.to.blocking_send(Ok(new)).is_err() {
                    return Next::End;
                }
            } else if ended || self.to.is_closed() {
                return Next::End;
            }
        }
    }

    /// Take the first `seen` bytes, which the session has, and give each one after
    /// them.
    fn take(&self, mut seen: usize) {
        loop {
            let mut bytes = vec![0u8; if seen > 0 { seen } else { CHUNK }];
            // SAFETY: a read into a live buffer of its length.
            let got = unsafe { libc::read(self.fd, bytes.as_mut_ptr().cast(), bytes.len()) };
            let given = match usize::try_from(got) {
                Ok(0) => return,
                Ok(got) => {
                    self.moved.taken.store(true, SeqCst);
                    if seen > 0 {
                        seen -= got;
                        continue;
                    }
                    bytes.truncate(got);
                    Ok(bytes)
                }
                Err(_) => match io::Error::last_os_error() {
                    e if e.kind() == io::ErrorKind::Interrupted => continue,
                    // A parent can make its end of a socket not wait.
                    e if e.kind() == io::ErrorKind::WouldBlock => {
                        let mut poll = libc::pollfd {
                            fd: self.fd,
                            events: libc::POLLIN,
                            revents: 0,
                        };
                        // SAFETY: one valid entry.
                        unsafe { libc::poll(&mut poll, 1, -1) };
                        continue;
                    }
                    e => Err(e),
                },
            };
            let failed = given.is_err();
            if self.to.blocking_send(given).is_err() || failed {
                return;
            }
        }
    }
}

/// The output of a session ([`held`], [`output`]).
pub struct Output<W> {
    inner: W,
    gate: Option<Arc<Gate>>,
    moved: &'static Moved,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Output<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if !buf.is_empty() {
            self.moved.written.store(true, SeqCst);
            if let Some(gate) = self.gate.take() {
                gate.open();
            }
        }
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests;
