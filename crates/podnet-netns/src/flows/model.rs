//! A model of the two programs of a flow, for the tests of the copy (T-1021). Each
//! seed gives each program a plan: what it writes, how it reads, how it ends. The
//! road between them is the real code. The tests are `door/model_tests.rs` and
//! `src/router/guest/model_tests.rs`.
//!
//! The rule ([`check`]), in each direction, for a reader that reads on:
//!
//! 1. The bytes come in order. The reader gets an end.
//! 2. A clean end says that the writer ended well, and that each byte came.
//! 3. A writer that ended well gives each byte and a clean end.
//! 4. The bytes that the road acknowledged come before a reset.
//!
//! [`Road`] says where the rule is weaker on purpose:
//!
//! | The road | What is weaker |
//! | --- | --- |
//! | It has no reset ([`Road::resets`]) | The end of a cut writer is clean, after each byte (2) |
//! | The owner cuts the flow ([`Owner::Cut`]) | 3 and 4: the last bytes can go, and the reader sees a reset. With no reset, 2 too |
//! | The flow has a limit ([`Owner::Limit`]) | 2, 3 and 4 |
//! | The reader is a guest (T-1042, [`Road::loses`]) | 4 |
//! | The reader sent more than 1 MiB, and the writer left ([`Road::talks`]) | 3 and 4: the road drops a side that sends without an end to nobody, with a reset |
//! | The road itself fails ([`Fault`]) | see there |

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{ready, Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};
use tokio::net::TcpStream;

/// The seeds of a run: `FLOW_MODEL=FIRST:COUNT`, else `count` from 0 and the ones that
/// failed one time (`kept`).
pub(crate) fn seeds(count: u64, kept: &[u64]) -> impl Iterator<Item = u64> {
    let text = std::env::var("FLOW_MODEL").unwrap_or_default();
    let (range, kept) = match text.split_once(':') {
        Some((first, count)) => {
            let first: u64 = first.parse().unwrap();
            (first..first + count.parse::<u64>().unwrap(), Vec::new())
        }
        None => (0..count, kept.to_vec()),
    };
    range.chain(kept)
}

/// The numbers of one seed (splitmix64).
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5851_f42d_4c95_7f2d)
    }

    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    /// True in `percent` of 100.
    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    pub(crate) fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// How a program leaves before its plan is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leaves {
    /// It resets the connection.
    Resets,
    /// It resets after its peer acknowledged each byte.
    ResetsLate,
    /// It closes its socket. A kernel resets it when it holds bytes that the program
    /// did not read, or when more come.
    Closes,
}

/// What one program does. The times are in ms.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    /// The bytes of each write, and the pause before it.
    pub(crate) writes: Vec<(u64, usize)>,
    /// It ends its side after them.
    pub(crate) ends: bool,
    /// The time and the way in which it leaves.
    pub(crate) leaves: Option<(u64, Leaves)>,
    /// It stands still before its first read, and between two reads of `chunk`.
    pub(crate) late: u64,
    pub(crate) chunk: usize,
    pub(crate) pause: u64,
}

impl Plan {
    pub(crate) fn new(rng: &mut Rng) -> Plan {
        let count = rng.below(4);
        let writes = (0..count).map(|_| {
            let pause = rng.pick(&[0, 0, 0, 1, 5, 30, 100, 300]);
            let size = match rng.below(100) {
                0..3 => 5_000_000,
                3..15 => 1_000_000,
                _ => rng.pick(&[1, 100, 5_000, 40_000, 70_000, 200_000]),
            };
            (pause, size)
        });
        let writes = writes.collect();
        let leaves = rng.chance(45).then(|| {
            let at = rng.pick(&[0, 1, 5, 20, 60, 200, 400, 700]);
            let how = rng.pick(&[Leaves::Resets, Leaves::ResetsLate, Leaves::Closes]);
            (at, how)
        });
        let ends = leaves.is_none() || rng.chance(50);
        let pause = rng.pick(&[0, 0, 0, 1, 4]);
        Plan {
            writes,
            ends,
            leaves,
            late: rng.pick(&[0, 0, 0, 50, 300, 900]),
            chunk: match pause {
                0 => rng.pick(&[1_000, 16_384, 65_536]),
                _ => 65_536,
            },
            pause,
        }
    }
}

/// How the bytes ended for a reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Clean,
    Fails(io::ErrorKind),
}

/// What a program did and saw.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    /// The bytes that its socket took.
    pub(crate) sent: usize,
    /// It ended its side.
    pub(crate) ended: bool,
    /// The bytes that it read, and the end of them.
    pub(crate) got: usize,
    pub(crate) end: Option<End>,
    /// The error of a write.
    pub(crate) error: Option<io::ErrorKind>,
    /// A byte that is not the next one.
    pub(crate) wrong: bool,
    /// How it left before the end of its plan.
    pub(crate) left: Option<Leaves>,
    /// The bytes that its peer had not acknowledged then (with its FIN).
    pub(crate) waits: usize,
}

/// The socket of a program.
pub(crate) trait Side: AsyncRead + AsyncWrite + Unpin + Send + 'static {
    /// The bytes, and the FIN, that the peer did not acknowledge.
    fn waits(&self) -> usize {
        0
    }

    /// The next drop is a reset. False: this socket has none.
    fn resets(&self) -> bool {
        false
    }

    /// A drop sends each byte and a FIN, whatever comes in later.
    fn closes_well(&self) -> bool {
        false
    }
}

/// The last byte of a side that is no byte of the program: the word of a TLS
/// session that ends. The bytes of a program are below it.
const WORD: u8 = 0xfe;

fn byte(at: usize) -> u8 {
    (at % 251) as u8
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Run `plan` on `side`. `seen` has the state at each moment, for a caller that
/// ends this future.
pub(crate) async fn run<S: Side>(mut side: S, plan: &Plan, seen: &Arc<Mutex<Seen>>) {
    let now = || seen.lock().unwrap();
    let leaves = {
        let (mut read, mut write) = tokio::io::split(&mut side);
        let writes = async {
            for (pause, size) in &plan.writes {
                tokio::time::sleep(ms(*pause)).await;
                let mut left = *size;
                while left > 0 {
                    let at = now().sent;
                    let data: Vec<u8> = (at..at + left.min(65_536)).map(byte).collect();
                    match write.write(&data).await {
                        Ok(n) => {
                            now().sent += n;
                            left -= n;
                        }
                        Err(e) => {
                            now().error = Some(e.kind());
                            return;
                        }
                    }
                }
            }
            if plan.ends {
                match write.shutdown().await {
                    Ok(()) => now().ended = true,
                    Err(e) => now().error = Some(e.kind()),
                }
            }
        };
        let reads = async {
            tokio::time::sleep(ms(plan.late)).await;
            let mut buf = vec![0u8; plan.chunk];
            loop {
                let read = read.read(&mut buf).await;
                {
                    let mut seen = now();
                    match read {
                        Ok(0) => {
                            seen.end = Some(End::Clean);
                            return;
                        }
                        Err(e) => {
                            seen.end = Some(End::Fails(e.kind()));
                            return;
                        }
                        Ok(n) => {
                            let n = n - usize::from(buf[n - 1] == WORD);
                            let at = seen.got;
                            seen.wrong |= !(at..at + n).map(byte).eq(buf[..n].iter().copied());
                            seen.got += n;
                        }
                    }
                }
                if plan.pause > 0 {
                    tokio::time::sleep(ms(plan.pause)).await;
                }
            }
        };
        let leaves = async {
            match plan.leaves {
                Some((at, how)) => {
                    tokio::time::sleep(ms(at)).await;
                    how
                }
                None => std::future::pending().await,
            }
        };
        let whole = async {
            tokio::join!(writes, reads);
            // A program that did not end its side is there until it leaves.
            if !plan.ends {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            () = whole => None,
            how = leaves => Some(how),
        }
    };
    let Some(how) = leaves else {
        return;
    };
    if how == Leaves::ResetsLate {
        for _ in 0..100 {
            if side.waits() == 0 {
                break;
            }
            tokio::time::sleep(ms(5)).await;
        }
    }
    let resets = how != Leaves::Closes && side.resets();
    let mut seen = now();
    seen.waits = side.waits();
    if !resets && side.closes_well() {
        (seen.ended, seen.waits) = (true, 0);
    }
    seen.left = Some(if resets { how } else { Leaves::Closes });
    drop(side);
}

/// Wait for `programs`, while a byte moves in each `limit`. None: they stand still.
pub(crate) async fn moves<T>(
    limit: Duration,
    seen: &[Arc<Mutex<Seen>>; 2],
    programs: impl Future<Output = T>,
) -> Option<T> {
    let count = || {
        seen.each_ref()
            .map(|s| s.lock().unwrap().clone())
            .map(|s| (s.sent, s.got))
    };
    tokio::pin!(programs);
    loop {
        let before = count();
        if let Ok(done) = tokio::time::timeout(limit, &mut programs).await {
            return Some(done);
        }
        if count() == before {
            return None;
        }
    }
}

/// What the owner of the flow did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Nothing,
    /// It ended the flow: a new client takes the place, or the guest left.
    Cut,
    /// The flow has a limit.
    Limit,
}

/// A fault of the road itself, between the two sockets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Fault {
    #[default]
    Nothing,
    /// The road takes no more bytes of the writer, and has no word for it: rule 1 alone.
    Silent,
    /// The same for the other direction: the road takes no byte of the reader.
    Deaf,
    /// The road took a reset. The reader sees it also when the writer ended well.
    Told,
}

/// The road from the writer to the reader.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Road {
    /// The reader can get a reset.
    pub(crate) resets: bool,
    /// A reset can come before the last bytes.
    pub(crate) loses: bool,
    /// The road can drop the reader ([`Road::talks_to`]).
    pub(crate) talks: bool,
    pub(crate) fault: Fault,
    pub(crate) owner: Owner,
}

impl Road {
    /// True when `reader` sent more than `most` bytes and `writer` left: the road takes
    /// no more for a program that is gone.
    pub(crate) fn talks_to(reader: &Seen, writer: &Seen, most: usize) -> bool {
        writer.left.is_some() && reader.sent > most
    }
}

/// The rule of the module for the bytes of `from` that `to` read. `Err`: the fault.
pub(crate) fn check(from: &Seen, to: &Seen, road: Road) -> Result<(), String> {
    let fault = |what: &str| {
        let text = format!("{what}: {} of {} bytes, {:?}", to.got, from.sent, to.end);
        Err(text)
    };
    if to.wrong || to.got > from.sent {
        return fault("wrong bytes");
    }
    if to.left.is_some() {
        return Ok(());
    }
    let Some(end) = to.end else {
        return fault("no end");
    };
    if road.fault == Fault::Silent || road.owner == Owner::Limit {
        return Ok(());
    }
    let all = to.got == from.sent;
    // A socket that closed gives its FIN, or a reset.
    let closed = from.ended || from.left == Some(Leaves::Closes);
    let well = closed && road.fault != Fault::Told;
    // A kernel gives a reset one time: a write can take it.
    if end == End::Clean && to.error.is_none() {
        // Without a reset, a writer that left can take its last bytes with it, and a road
        // that was cut has no word.
        let there = from.left.is_none() && well && road.owner == Owner::Nothing;
        if closed && !all && (road.resets || there) {
            return fault("a clean end after a part");
        }
        if !well && road.resets {
            return fault("a clean end of a side that was cut");
        }
    }
    if road.owner == Owner::Cut || road.talks {
        return Ok(());
    }
    let taken = (from.sent + usize::from(from.ended)).saturating_sub(from.waits);
    let taken = taken.min(from.sent);
    if to.got < taken && !road.loses {
        return fault(&format!("the road took {taken} bytes"));
    }
    if well && from.ended && from.waits == 0 {
        if !all || end != End::Clean {
            return fault("no clean end of a side that ended well");
        }
        if from.left.is_none() && to.error.is_some() && road.fault != Fault::Deaf {
            return fault("a failed write to a side that is there");
        }
    }
    Ok(())
}

/// The part of a carrier that fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Read,
    Write,
    Flush,
    Shutdown,
}

/// The part, the calls before the failure, and its kind.
pub(crate) type Fails = (Part, u64, io::ErrorKind);

/// A socket to a proxy. With `word`, it acts as the TLS stream of rustls: a write
/// leaves bytes for a flush, the end has a word of its own ([`WORD`]), and a peer that
/// ends without it gives `UnexpectedEof`.
pub(crate) struct Carrier {
    tcp: TcpStream,
    word: Option<Arc<AtomicBool>>,
    out: Vec<u8>,
    said: bool,
    /// The far end gave its end.
    over: bool,
    dead: bool,
    fails: Option<Fails>,
    /// What the failure is for the reader.
    fault: Arc<Mutex<Fault>>,
}

impl Carrier {
    /// `word` says that the far end gave the word of its end.
    pub(crate) fn new(
        tcp: TcpStream,
        word: Option<Arc<AtomicBool>>,
        fails: Option<Fails>,
        fault: Arc<Mutex<Fault>>,
    ) -> Carrier {
        Carrier {
            tcp,
            word,
            out: Vec::new(),
            said: false,
            over: false,
            dead: false,
            fails,
            fault,
        }
    }

    /// A call of `part`: the failure that is due now.
    fn due(&mut self, part: Part) -> io::Result<()> {
        if self.dead && part != Part::Read {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let Some((_, left, kind)) = self.fails.as_mut().filter(|f| f.0 == part) else {
            return Ok(());
        };
        if *left > 0 {
            *left -= 1;
            return Ok(());
        }
        self.dead = true;
        *self.fault.lock().unwrap() = match *kind == io::ErrorKind::BrokenPipe || self.over {
            true => Fault::Silent,
            false => Fault::Told,
        };
        Err((*kind).into())
    }

    fn drain(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while !self.out.is_empty() {
            let n = ready!(Pin::new(&mut self.tcp).poll_write(cx, &self.out))?;
            self.out.drain(..n);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncRead for Carrier {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        self.due(Part::Read)?;
        ready!(Pin::new(&mut self.tcp).poll_read(cx, buf))?;
        if buf.filled().len() == before && buf.remaining() > 0 {
            self.over = true;
            if self
                .word
                .as_ref()
                .is_some_and(|w| !w.load(Ordering::SeqCst))
            {
                return Poll::Ready(Err(io::ErrorKind::UnexpectedEof.into()));
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Carrier {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.due(Part::Write)?;
        if self.word.is_none() {
            return Pin::new(&mut self.tcp).poll_write(cx, data);
        }
        ready!(self.drain(cx))?;
        let n = data.len().min(16_384);
        self.out.extend_from_slice(&data[..n]);
        match self.drain(cx) {
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
            _ => Poll::Ready(Ok(n)),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.due(Part::Flush)?;
        self.drain(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.word.is_some() && !std::mem::replace(&mut self.said, true) {
            self.due(Part::Shutdown)?;
            self.out.push(WORD);
        }
        ready!(self.drain(cx))?;
        Pin::new(&mut self.tcp).poll_shutdown(cx)
    }
}
