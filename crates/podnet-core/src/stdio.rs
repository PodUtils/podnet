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
//! than [`HOLD`] bytes came, some time after the first ones, or at the good end of the
//! session ([`finish`]). A terminal, a file and
//! a kernel with no `tee` have no such look: the first read there takes the bytes.
//!
//! A caller that wants the code of the cause with each kind of input says so
//! (`--hold-stdin`): then no byte is read or looked at before the node said yes
//! ([`said_yes`]), which costs a round trip.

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
/// How long the bytes wait there when the far side says nothing.
const HOLD_FOR: Duration = Duration::from_secs(30);
/// How often the input is looked at while bytes wait there: a pipe does not say
/// that it got more.
const LOOK: (Duration, Duration) = (Duration::from_millis(5), Duration::from_millis(20));
/// The most time in which [`finish`] waits for the bytes to be taken.
const FINISH: Duration = Duration::from_secs(1);
/// How long an input with no look waits for the answer of a target that can be refused.
const UNSURE: Duration = Duration::from_secs(5);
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
struct Gate {
    open: AtomicBool,
    /// Bytes that the session has are still in the input.
    waits: AtomicBool,
    /// The session ended: no byte is taken that it did not have.
    over: AtomicBool,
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
            waits: AtomicBool::new(false),
            over: AtomicBool::new(false),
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

    /// Open, and wait until the bytes are taken, [`FINISH`] at most.
    fn finish(&self) {
        self.over.store(true, SeqCst);
        self.open();
        let end = Instant::now() + FINISH;
        while self.waits.load(SeqCst) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Wait until it opens, up to `end`.
    fn wait(&self, end: Option<Instant>) {
        let Some(wake) = &self.wake else { return };
        while !self.is_open() {
            let left = end.map(|end| end.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) {
                return;
            }
            let mut wake = libc::pollfd {
                fd: wake.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let limit = left.map_or(-1, |left| left.as_millis() as i32 + 1);
            // SAFETY: one valid entry.
            unsafe { libc::poll(&mut wake, 1, limit) };
        }
    }
}

/// The standard input: each byte is taken when it is read.
pub fn stdin() -> Input {
    Input::new(libc::STDIN_FILENO, None, &MOVED)
}

/// The standard input and `output` of one session, which takes no byte of the input
/// before the far side answers. With `hold`, the input gives no byte before
/// [`said_yes`].
pub fn held<W>(output: W, hold: bool) -> (Input, Output<W>) {
    let (mut input, output) = held_on(libc::STDIN_FILENO, output, &MOVED);
    if let Some(gate) = &output.gate {
        let _ = HELD.set(gate.clone());
    }
    input.waits = hold.then(|| YES.get_or_init(Arc::default).clone());
    (input, output)
}

/// The word of the node that lets the session in.
#[derive(Default)]
struct Yes {
    said: AtomicBool,
    /// The node can still refuse: its word was for the layer, and not for its target.
    layer: AtomicBool,
    reader: Mutex<Option<Waker>>,
}

/// The one that the input of the command waits for, with `hold`.
static YES: OnceLock<Arc<Yes>> = OnceLock::new();

impl Yes {
    fn say(&self) {
        self.said.store(true, SeqCst);
        let reader = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(reader) = reader.as_ref() {
            reader.wake_by_ref();
        }
    }

    fn poll(&self, cx: &mut Context<'_>) -> Poll<()> {
        // The waker first: a word that comes between the two is seen.
        let mut reader = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        *reader = Some(cx.waker().clone());
        match self.said.load(SeqCst) {
            true => Poll::Ready(()),
            false => Poll::Pending,
        }
    }
}

/// The node let the session of this command in: its input can be read.
pub fn said_yes() {
    if let Some(yes) = YES.get() {
        yes.say();
    }
}

/// The node took the session of this command, and says later whether it reached its
/// target. An input whose bytes can be seen can be looked at. Another one is read after
/// the first byte of the far side, or after [`UNSURE`].
pub fn said_layer() {
    if let Some(yes) = YES.get() {
        yes.layer.store(true, SeqCst);
        yes.say();
    }
}

/// The records of an end-to-end channel on their way to the layer under it. The node
/// answers the channel, this end proves its key, and the next record of the node is its
/// yes ([`said_yes`]). A refusal is that record too: it ends the channel, which then
/// reads no more of its input.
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
                said_yes();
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
    /// What the first read waits for.
    waits: Option<Arc<Yes>>,
    start: Option<Reader>,
    chunks: mpsc::Receiver<io::Result<Vec<u8>>>,
    chunk: Vec<u8>,
    at: usize,
}

struct Reader {
    fd: RawFd,
    gate: Option<Arc<Gate>>,
    /// The node did not say yet whether it reached its target.
    unsure: bool,
    moved: &'static Moved,
    to: mpsc::Sender<io::Result<Vec<u8>>>,
}

impl Input {
    fn new(fd: RawFd, gate: Option<Arc<Gate>>, moved: &'static Moved) -> Input {
        let (to, chunks) = mpsc::channel(CHUNKS);
        Input {
            waits: None,
            start: Some(Reader {
                fd,
                gate,
                unsure: false,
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
        if let Some(yes) = &self.waits {
            ready!(yes.poll(cx));
            let unsure = yes.layer.load(SeqCst);
            self.waits = None;
            if let Some(reader) = &mut self.start {
                reader.unsure = unsure;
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
    /// them when the gate opens, or at this time.
    Ended(usize, Option<Instant>),
}

impl Reader {
    fn run(self) {
        if let Some(gate) = self.gate.clone() {
            match self.look(&gate) {
                Next::Take(seen) => self.drain(&gate, seen),
                Next::Ended(seen, until) => {
                    let Reader { fd, moved, to, .. } = self;
                    // The session gets the end of its input now.
                    drop(to);
                    if seen > 0 {
                        gate.wait(until);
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

    /// Wait until the far side answers, for [`UNSURE`] at most, when the node can still
    /// refuse the session.
    fn sure(&self, gate: &Gate) {
        if self.unsure {
            gate.wait(Some(Instant::now() + UNSURE));
        }
    }

    /// Give the bytes and leave them in the input, until the gate opens.
    fn look(&self, gate: &Gate) -> Next {
        let Some((look, most)) = Look::of(self.fd) else {
            self.sure(gate);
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
                // Before the session has them: its end can come at once.
                gate.waits.store(true, SeqCst);
                if self.to.blocking_send(Ok(bytes[seen..].to_vec())).is_err() {
                    gate.waits.store(seen > 0, SeqCst);
                    return Next::Ended(seen, None);
                }
                seen = bytes.len();
            } else if self.to.is_closed() {
                return Next::Ended(seen, None);
            } else if ended {
                return Next::Ended(seen, first.map(|at| at + HOLD_FOR));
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
