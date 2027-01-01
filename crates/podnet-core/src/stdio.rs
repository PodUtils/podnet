//! The standard input and output of a command that carries a session there, and the rule
//! of its exit code: a cause has its own code only while no byte was taken from the
//! input and none was written to the output. The caller can then take another way, and
//! nothing is lost. After the first byte, each failure is [`exit::IO_ERROR`].
//!
//! [`held`] takes no byte of the input before the node lets the session in. Where the
//! bytes can be seen in their place (`tee` for a pipe, `MSG_PEEK` for a socket), the
//! reader gets the first [`HOLD`] of them before that, and can send them with the opening
//! of its session, while they are still in the input of the caller. A terminal, a file
//! and a kernel with no `tee` have no such look: the first read there waits.
//!
//! The yes of the node is the first read of the session after the verdict of the node
//! ([`Verdict`]), or the first byte of the far side. A session with no end-to-end channel
//! has only the yes of its layer, and the node can still fail to reach its target: the
//! bytes are taken [`UNSURE`] later ([`said_layer`]). The good end of a session takes the
//! bytes that it had ([`finish`]). A refusal takes none.
//!
//! With `--hold-stdin`, no byte is looked at either before the yes, so none is sent. It
//! costs a round trip.

use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd, RawFd};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::task::{ready, Context, Poll, Waker};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;

use crate::exit::{self, Fault};
use crate::told::Told;

/// The most bytes that wait in the pipe of the caller while the reader has them.
const HOLD: usize = 16 * 1024;
/// How often the input is looked at while bytes wait there: a pipe does not say
/// that it got more.
const LOOK: (Duration, Duration) = (Duration::from_millis(5), Duration::from_millis(20));
/// The most time in which [`finish`] waits for the bytes to be taken.
const FINISH: Duration = Duration::from_secs(1);
/// How long the bytes stay in the input after the yes of the layer alone: the word of a
/// node that could not reach its target comes in this time.
const UNSURE: Duration = Duration::from_secs(1);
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
    /// The sides whose bytes moved before `err`: with one, the caller cannot take
    /// another way with nothing lost. The bytes of the input that were only seen count
    /// when the session had started, as the far side can have them, and when `err` does
    /// not say whether it had.
    fn before(&self, err: &anyhow::Error) -> Vec<&'static str> {
        let at_far_side = || exit::told_of(err).is_none_or(|told| told.started);
        let input = self.taken.load(SeqCst) || (self.seen.load(SeqCst) && at_far_side());
        let sides = [(input, "stdin"), (self.written.load(SeqCst), "stdout")];
        let moved = sides.into_iter().filter(|(moved, _)| *moved);
        moved.map(|(_, side)| side).collect()
    }
}

/// `err` with the exit code 74 when a byte of the standard input or output moved.
/// The cause stays as the word of the error. An error of a command that did not use
/// [`stdin`], [`held`] or [`output`] stays as it is.
pub fn settle(err: anyhow::Error) -> anyhow::Error {
    match MOVED.before(&err) {
        sides if sides.is_empty() => err,
        sides => moved(err, sides),
    }
}

/// `err` of a session whose bytes moved on `sides`; none: nobody counted them.
pub fn moved(err: anyhow::Error, sides: Vec<&'static str>) -> anyhow::Error {
    let mut told = Told::of(&err);
    told.started = true;
    told.moved = sides;
    let step = "bytes of the session moved before this: look at what ran at the other end before a new try (exit 74)";
    let err = crate::hop::with_step(step, err);
    exit::tell(exit::fault(Fault::Cut, err), told)
}

/// The gate of the session of this process.
static HELD: OnceLock<Arc<Gate>> = OnceLock::new();

/// The session ended well: take the bytes that it had and that are still in the input,
/// so that the next reader of the input does not get them again, and no byte after
/// them. Call it before the process ends.
pub fn finish() {
    if let Some(gate) = HELD.get() {
        gate.finish();
    }
}

/// Opens when the bytes of the input are to be taken.
#[derive(Default)]
struct Gate {
    open: AtomicBool,
    /// Bytes that the session has are still in the input.
    waits: AtomicBool,
    /// The session ended: no byte is taken that it did not have.
    over: AtomicBool,
    /// The node, or the layer of the session there, said yes.
    said: AtomicBool,
    /// The word was the one of the layer alone.
    layer: AtomicBool,
    /// The reader of the input, which waits for the word.
    reader: Mutex<Option<Waker>>,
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
            wake,
            ..Gate::default()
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

    /// Open, and wait until the bytes are taken, [`FINISH`] at most.
    fn finish(&self) {
        self.over.store(true, SeqCst);
        self.open();
        let end = Instant::now() + FINISH;
        while self.waits.load(SeqCst) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Wait until it opens.
    fn wait(&self) {
        while !self.is_open() {
            let Some(wake) = &self.wake else {
                std::thread::sleep(LOOK.0);
                continue;
            };
            let mut wake = libc::pollfd {
                fd: wake.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid entry.
            unsafe { libc::poll(&mut wake, 1, -1) };
        }
    }

    /// The word of the node came.
    fn say(&self) {
        self.said.store(true, SeqCst);
        let reader = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(reader) = reader.as_ref() {
            reader.wake_by_ref();
        }
    }

    /// Wait for the word of the node.
    fn poll_said(&self, cx: &mut Context<'_>) -> Poll<()> {
        // The waker first: a word that comes between the two is seen.
        let mut reader = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        *reader = Some(cx.waker().clone());
        match self.said.load(SeqCst) {
            true => Poll::Ready(()),
            false => Poll::Pending,
        }
    }
}

/// The standard input: each byte is taken when it is read.
pub fn stdin() -> Input {
    Input::new(libc::STDIN_FILENO, None, &MOVED)
}

/// The standard input and `output` of one session, which takes no byte of the input
/// before the node lets it in. With `hold`, the input gives no byte before that.
pub fn held<W>(output: W, hold: bool) -> (Input, Output<W>) {
    let (mut input, output) = held_on(libc::STDIN_FILENO, output, &MOVED);
    if let Some(gate) = &output.gate {
        let _ = HELD.set(gate.clone());
    }
    input.holds = hold;
    (input, output)
}

/// The node took the session of this command, and says later whether it reached its
/// target.
pub fn said_layer() {
    let Some(gate) = HELD.get() else { return };
    gate.layer.store(true, SeqCst);
    gate.say();
    tokio::spawn(async {
        tokio::time::sleep(UNSURE).await;
        gate.open();
    });
}

/// The records of an end-to-end channel on their way to the layer under it. The node
/// answers the channel, this end proves its key, and the next record of the node is its
/// verdict. A refusal ends the channel, which then reads no more of its input. So the
/// next read of the input is the yes.
pub struct Verdict<A> {
    records: A,
    answered: bool,
    proved: bool,
}

impl<A> Verdict<A> {
    pub fn new(records: A) -> Verdict<A> {
        Verdict {
            records,
            answered: false,
            proved: false,
        }
    }
}

impl<A: AsyncRead + Unpin> AsyncRead for Verdict<A> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let read = Pin::new(&mut self.records).poll_read(cx, buf);
        self.proved |= self.answered && buf.filled().len() > before;
        read
    }
}

impl<A: AsyncWrite + Unpin> AsyncWrite for Verdict<A> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.records).poll_write(cx, buf);
        if let Poll::Ready(Ok(1..)) = written {
            self.answered = true;
            if self.proved {
                if let Some(gate) = HELD.get() {
                    gate.say();
                }
            }
        }
        written
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.records).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.records).poll_shutdown(cx)
    }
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
    /// No byte is given before the word of the node.
    holds: bool,
    /// The gate that the first read after the word opens.
    gate: Option<Arc<Gate>>,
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
            holds: false,
            gate: gate.clone(),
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
        if let Some(gate) = self.gate.clone() {
            if self.holds {
                ready!(gate.poll_said(cx));
            }
            if gate.said.load(SeqCst) {
                if !gate.layer.load(SeqCst) {
                    gate.open();
                }
                self.gate = None;
            }
        }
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
    /// The input ended, or the session is gone. The session has the `usize` bytes: take
    /// them when the gate opens.
    Ended(usize),
}

impl Reader {
    fn run(self) {
        if let Some(gate) = self.gate.clone() {
            match self.look(&gate) {
                Next::Take(seen) => self.drain(&gate, seen),
                Next::Ended(seen) => {
                    let Reader { fd, moved, to, .. } = self;
                    // The session gets the end of its input now.
                    drop(to);
                    if seen > 0 {
                        gate.wait();
                        drain(fd, moved, seen);
                        gate.waits.store(false, SeqCst);
                    }
                    return;
                }
            }
            if gate.over.load(SeqCst) {
                return;
            }
        }
        self.take();
    }

    /// Take the first `seen` bytes, which the session has.
    fn drain(&self, gate: &Gate, seen: usize) {
        drain(self.fd, self.moved, seen);
        gate.waits.store(false, SeqCst);
    }

    /// Give the bytes and leave them in the input, until the gate opens.
    fn look(&self, gate: &Gate) -> Next {
        let (Some((look, most)), Some(wake)) = (Look::of(self.fd), &gate.wake) else {
            gate.wait();
            return Next::Take(0);
        };
        let (mut seen, mut first) = (0, None::<Instant>);
        loop {
            if seen >= most {
                gate.wait();
            }
            if gate.is_open() {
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
                // Before the session has them: its end can come at once.
                gate.waits.store(true, SeqCst);
                if self.to.blocking_send(Ok(bytes[seen..].to_vec())).is_err() {
                    gate.waits.store(seen > 0, SeqCst);
                    return Next::Ended(seen);
                }
                seen = bytes.len();
            } else if ended || self.to.is_closed() {
                return Next::Ended(seen);
            }
        }
    }

    /// Take each byte and give it.
    fn take(&self) {
        loop {
            let mut bytes = vec![0u8; CHUNK];
            // SAFETY: a read into a live buffer of its length.
            let got = unsafe { libc::read(self.fd, bytes.as_mut_ptr().cast(), bytes.len()) };
            let given = match usize::try_from(got) {
                Ok(0) => return,
                Ok(got) => {
                    self.moved.taken.store(true, SeqCst);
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

/// Take `seen` bytes out of `fd`, which are there.
fn drain(fd: RawFd, moved: &Moved, mut seen: usize) {
    let mut bytes = vec![0u8; seen];
    while seen > 0 {
        // SAFETY: a read into a live buffer of this length at least.
        let got = unsafe { libc::read(fd, bytes.as_mut_ptr().cast(), seen) };
        match usize::try_from(got) {
            Ok(got @ 1..) => seen -= got,
            Err(_) if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => continue,
            // Another reader of the input took them.
            _ => return,
        }
        moved.taken.store(true, SeqCst);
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
