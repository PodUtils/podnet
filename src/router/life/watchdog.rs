//! The hard bound of the start of `podnet route` (E39 item 2, E42, E44).
//!
//! A thread of its own, armed when the start begins. The start can wait
//! in a step that does not give the runtime back (a write or a rename of
//! the ready file, the kernel mode, a check of a path). The thread fires
//! at the first of the deadline of `--start-timeout` + 2 s and a stop
//! signal + 2 s. The exit is 0 when a stop signal came before it fired,
//! else 75 with the one line of the start failure.
//!
//! The thread needs no runtime. [`install`] (called after tokio takes the
//! same signals) registers an action for SIGTERM, SIGINT (and SIGHUP when
//! tokio takes it) with
//! `signal-hook-registry`: it keeps the `CLOCK_MONOTONIC` time of the
//! first stop and writes one byte to a self-pipe. The thread waits with
//! `poll` on that pipe; a stop that tokio took before the action existed
//! comes through the stop request (a small task). The exit does no file work, takes no lock and
//! allocates nothing: the lines are made at the arm; at the exit,
//! `O_NONBLOCK` on stderr, one `write` (its result ignored), `_exit`. A
//! helper thread checks stderr. For a regular file it writes the line.
//! The watchdog waits at most 100 ms for that write. A ready file and the
//! kernel mode stay, as after a SIGKILL (a ready file is valid only while
//! its process lives); the next start takes the stale sockets over. The
//! start disarms the watchdog when it ends: after `READY=1`, or at its
//! failure.

use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use super::fail::{reason, Stage, StartFailure};

/// The time after the deadline, or after a stop signal, before the
/// process ends.
pub const GRACE: Duration = Duration::from_secs(2);

/// The byte of a stop signal and the byte of the disarm on the pipe.
const STOP: u8 = b's';
const DISARM: u8 = b'd';

/// The step of the start now, with no lock: the watchdog reads it at its
/// exit.
#[derive(Default)]
pub struct StageCell(AtomicU8);

impl StageCell {
    pub fn set(&self, stage: Stage) {
        let n = Stage::ALL.iter().position(|s| *s == stage).unwrap_or(0);
        self.0.store(n as u8, Ordering::SeqCst);
    }

    pub fn get(&self) -> Stage {
        Stage::ALL
            .get(usize::from(self.0.load(Ordering::SeqCst)))
            .copied()
            .unwrap_or(Stage::Config)
    }
}

/// The `CLOCK_MONOTONIC` time of the first stop signal, in ns; 0: none.
static STOP_NS: AtomicU64 = AtomicU64::new(0);
/// The self-pipe: (read, write), -1 before [`install`].
static PIPE_READ: AtomicI32 = AtomicI32::new(-1);
static PIPE_WRITE: AtomicI32 = AtomicI32::new(-1);
/// The start ended: the thread must not end the process.
static DISARMED: AtomicBool = AtomicBool::new(false);
/// What stderr is, as the thread found it: 0 not checked, 1 a pipe, a
/// socket or a terminal, 2 another kind, 3 a regular file.
static STDERR: AtomicU8 = AtomicU8::new(0);
static INSTALLED: OnceLock<bool> = OnceLock::new();

/// `CLOCK_MONOTONIC` in ns. `clock_gettime` is async-signal-safe.
fn now_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime with a valid clock and a timespec to fill.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
    let nanos = u64::try_from(ts.tv_nsec).unwrap_or(0);
    secs.saturating_mul(1_000_000_000).saturating_add(nanos)
}

/// The action of SIGTERM and SIGINT: the time of the first stop, then one
/// wake byte (each step async-signal-safe; the pipe never closes).
fn on_stop() {
    let _ = STOP_NS.compare_exchange(0, now_ns().max(1), Ordering::SeqCst, Ordering::SeqCst);
    let fd = PIPE_WRITE.load(Ordering::SeqCst);
    if fd >= 0 {
        // SAFETY: write(2) of one byte on the non-blocking self-pipe; the
        // result is ignored.
        let _ = unsafe { libc::write(fd, [STOP].as_ptr().cast(), 1) };
    }
}

/// Register the stop action and make the self-pipe, once for the process.
/// `podnet route` calls it after tokio takes the same signals (`hangup`:
/// tokio takes SIGHUP too), so `signal-hook-registry` runs both and the
/// default action is never ours alone. False when it cannot.
pub fn install(hangup: bool) -> bool {
    *INSTALLED.get_or_init(|| {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: pipe2 with an array of two descriptors and valid flags.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) } < 0 {
            return false;
        }
        PIPE_READ.store(fds[0], Ordering::SeqCst);
        PIPE_WRITE.store(fds[1], Ordering::SeqCst);
        let mut signals = vec![libc::SIGTERM, libc::SIGINT];
        if hangup {
            signals.push(libc::SIGHUP);
        }
        signals.into_iter().all(|signal| {
            // SAFETY: the action only calls async-signal-safe functions.
            unsafe { signal_hook_registry::register(signal, on_stop) }.is_ok()
        })
    })
}

/// The line of the failure for each stage, made at the arm.
fn lines(timeout: Option<Duration>) -> Vec<Vec<u8>> {
    let secs = timeout.unwrap_or_default().as_secs_f64();
    Stage::ALL
        .iter()
        .map(|&stage| {
            let line = StartFailure::new(
                stage,
                format!("step:{}", stage.word()),
                reason::DEADLINE,
                crate::exit::TEMPFAIL,
                &format!(
                    "the start was not done in {secs} s (--start-timeout); it waited at this step"
                ),
                &[],
            );
            format!("podnet: {line}\n").into_bytes()
        })
        .collect()
}

/// The watchdog of one start (with the task that passes the stop request
/// on). A drop disarms it.
pub struct Watchdog(Option<tokio::task::JoinHandle<()>>);

impl Watchdog {
    /// Arm the watchdog. `stage` is the step of the start now. A stop that
    /// came before the arm is in the time of the stop action already. An
    /// error: no stop action or no thread.
    pub fn arm(
        deadline: Option<tokio::time::Instant>,
        timeout: Option<Duration>,
        cancel: Option<&tokio::sync::watch::Receiver<bool>>,
        stage: Arc<StageCell>,
    ) -> std::io::Result<Watchdog> {
        if !install(false) {
            return Err(std::io::Error::other("no action for the stop signals"));
        }
        // The deadline + GRACE first (checked), then the time left until
        // it, on the clock of the stop action. An overflow: no bound of
        // the deadline (a stop still has one).
        let late = deadline.and_then(|end| {
            let fire = end.checked_add(GRACE)?;
            let left = fire.saturating_duration_since(tokio::time::Instant::now());
            now_ns().checked_add(u64::try_from(left.as_nanos()).ok()?)
        });
        let lines = lines(timeout);
        DISARMED.store(false, Ordering::SeqCst);
        // A stop that tokio took before the stop action existed reaches the
        // watchdog through the stop request: now, or by a small task.
        let stopper = cancel.cloned().map(|mut cancel| {
            if *cancel.borrow() {
                on_stop();
            }
            tokio::spawn(async move {
                if cancel.wait_for(|stop| *stop).await.is_ok() {
                    on_stop();
                }
            })
        });
        let log = log_thread(&lines);
        std::thread::Builder::new()
            .name("route-watchdog".into())
            .spawn(move || {
                block_sigttou();
                watch(late, &lines, &stage, log)
            })?;
        Ok(Watchdog(stopper))
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        if let Some(stopper) = self.0.take() {
            stopper.abort();
        }
        DISARMED.store(true, Ordering::SeqCst);
        let fd = PIPE_WRITE.load(Ordering::SeqCst);
        if fd >= 0 {
            // SAFETY: write(2) of one byte on the own pipe; the result is
            // ignored (a full pipe has a wake already).
            let _ = unsafe { libc::write(fd, [DISARM].as_ptr().cast(), 1) };
        }
    }
}

/// A write to a terminal of a background process group must not stop the
/// thread (SIGTTOU).
fn block_sigttou() {
    // SAFETY: a signal set with one signal, for this thread only.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTTOU);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

/// The helper stops on EOF when the watchdog disarms. A byte selects
/// the line. The reply means the write returned.
fn log_thread(lines: &[Vec<u8>]) -> Option<UnixStream> {
    use std::io::{Read as _, Write as _};
    let (watch, mut writer) = UnixStream::pair().ok()?;
    watch.set_nonblocking(true).ok()?;
    let lines = lines.to_vec();
    std::thread::Builder::new()
        .name("route-stderr".into())
        .spawn(move || {
            block_sigttou();
            let kind = stderr_kind();
            STDERR.store(kind, Ordering::SeqCst);
            let mut index = [0];
            if kind == 3 && writer.read_exact(&mut index).is_ok() {
                if let Some(line) = lines.get(usize::from(index[0])) {
                    // SAFETY: fd 2 and the line are valid for this write.
                    unsafe {
                        libc::write(2, line.as_ptr().cast(), line.len());
                    }
                }
                let _ = writer.write_all(&index);
            }
        })
        .ok()?;
    Some(watch)
}

fn log_file(stream: &UnixStream, index: u8) {
    use std::os::fd::AsRawFd as _;
    let fd = stream.as_raw_fd();
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one nonblocking send on the local socket. One poll with
    // a valid descriptor. A signal can shorten the wait.
    unsafe {
        if libc::send(fd, [index].as_ptr().cast(), 1, libc::MSG_NOSIGNAL) == 1 {
            libc::poll(&mut pfd, 1, 100);
        }
    }
}

/// 1 when stderr is a pipe, a socket or a terminal, 3 for a regular file, else 2.
fn stderr_kind() -> u8 {
    // SAFETY: fstat on fd 2 into a zeroed stat; isatty on fd 2.
    let line = unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        libc::fstat(2, &mut st) == 0 && {
            let kind = st.st_mode & libc::S_IFMT;
            if kind == libc::S_IFREG {
                return 3;
            }
            kind == libc::S_IFIFO || kind == libc::S_IFSOCK || libc::isatty(2) == 1
        }
    };
    if line {
        1
    } else {
        2
    }
}

/// Read each byte on the pipe.
fn drain(fd: libc::c_int) {
    let mut buf = [0u8; 64];
    // SAFETY: read(2) into a buffer of its length, until it is empty.
    while unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
}

/// The loop of the thread: wait on the pipe until the first bound, then end
/// the process; return at the disarm.
fn watch(late: Option<u64>, lines: &[Vec<u8>], stage: &StageCell, log: Option<UnixStream>) {
    let read = PIPE_READ.load(Ordering::SeqCst);
    let grace = u64::try_from(GRACE.as_nanos()).unwrap_or(u64::MAX);
    loop {
        if DISARMED.load(Ordering::SeqCst) {
            return;
        }
        let stop = match STOP_NS.load(Ordering::SeqCst) {
            0 => None,
            at => at.checked_add(grace),
        };
        let fire = match (late, stop) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let wait = match fire {
            None => -1,
            Some(fire) => {
                let now = now_ns();
                if now >= fire {
                    // The bound: read what is queued, then decide.
                    drain(read);
                    if DISARMED.load(Ordering::SeqCst) {
                        return;
                    }
                    break;
                }
                // Round up: never wake before the bound.
                let ms = (fire - now) / 1_000_000 + 1;
                libc::c_int::try_from(ms).unwrap_or(libc::c_int::MAX)
            }
        };
        let mut pfd = libc::pollfd {
            fd: read,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll on one valid pollfd. EINTR and a timeout loop.
        if unsafe { libc::poll(&mut pfd, 1, wait) } > 0 {
            drain(read);
        }
    }
    match STOP_NS.load(Ordering::SeqCst) {
        0 => {
            let line = Stage::ALL
                .iter()
                .position(|s| *s == stage.get())
                .inspect(|&i| {
                    if STDERR.load(Ordering::SeqCst) == 3 {
                        if let Some(stream) = &log {
                            log_file(stream, i as u8);
                        }
                    }
                })
                .and_then(|i| lines.get(i))
                .filter(|_| STDERR.load(Ordering::SeqCst) == 1);
            hard_exit(line.map(Vec::as_slice), crate::exit::TEMPFAIL)
        }
        _ => hard_exit(None, 0),
    }
}

/// End the process with `code`: `O_NONBLOCK` on stderr (no write when that
/// fails), one write of `line` (its result ignored), then `_exit` (no
/// destructor, no flush, no wait for another thread).
fn hard_exit(line: Option<&[u8]>, code: i32) -> ! {
    if let Some(line) = line {
        // SAFETY: fcntl and write on fd 2 with a valid buffer; each result
        // is ignored.
        unsafe {
            let flags = libc::fcntl(2, libc::F_GETFL);
            if flags >= 0 && libc::fcntl(2, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0 {
                let _ = libc::write(2, line.as_ptr().cast(), line.len());
            }
        }
    }
    // SAFETY: _exit ends the process; it takes an exit code only.
    unsafe { libc::_exit(code) }
}
