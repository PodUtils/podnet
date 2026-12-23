//! The stop signals of a pod with no front (T-906, GitHub #1043).
//!
//! `podnet warp run` runs its pod in a process with threads. There
//! `outlive::split` makes no front, and no process gives a stop signal to the
//! program. [`take_stops`] starts one relay for the life of this process. The
//! relay takes SIGTERM, SIGINT and SIGHUP from then on:
//!
//! * With no child of a pod, a stop signal has its default action: this
//!   process ends at once.
//! * While a pod starts ([`starting`] to [`forked`]), a stop signal waits for
//!   the child. The child gets it before a later one. When the start hangs, a
//!   later stop signal, or the end of the grace, ends this process.
//! * While the child runs, it gets the first stop signal. The same signal in
//!   the next [`REPEAT`] is the same stop (`timeout` signals podnet two
//!   times). A later stop signal, or the end of [`crate::stop::GRACE`], kills
//!   the program. This process then waits for the status of the program with
//!   no limit.
//! * Ctrl-C goes to the whole foreground group: the program has it, and the
//!   relay does not give it again ([`origin_of`]). A hangup goes to the
//!   session leader only: when that is this process, the relay gives it.
//!
//! The relay signals the direct child of the pod only (the program, or the
//! reaper of the `netns` backends), through a pidfd. On a host with no pidfd
//! it uses `kill` while the child is not reaped: each reap goes through
//! [`waitpid`], under the lock of the relay, so the pid cannot belong to
//! another process. The kernel must keep the dead child for that:
//! [`take_stops`] fails where SIGCHLD is ignored. After a failure, each stop
//! signal keeps the action that it had.
//!
//! There is one relay, and it never ends. Thus a handler that runs late has
//! no later relay to disturb. With no relay (`podnet pod`), each function
//! here does nothing, and [`waitpid`] is the call of the kernel.

use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _, IntoRawFd as _, OwnedFd, RawFd};
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use pod_hostprobe::sys;

use crate::stop::{GRACE, SIGNALS};

/// The time in which the same stop signal is the same stop.
const REPEAT: Duration = Duration::from_secs(1);

/// The time between two requests to a reaper ([`ASK_KILL`]).
const LAST: Duration = Duration::from_secs(2);

/// The time between two looks of a [`waitpid`] that waits.
const LOOK: Duration = Duration::from_millis(10);

/// The relay asks the reaper of a namespace for SIGKILL to the program. The
/// relay does not kill the reaper: its end is no proof that the program
/// ended. The reaper stays, and gives the status of the program.
const ASK_KILL: libc::c_int = libc::SIGUSR2;

/// The bit of the first byte of a message: the terminal gave the signal.
const TERMINAL: u8 = 0x80;

/// A message of the pipe: the signal with [`TERMINAL`], and the launch whose
/// child was there when the signal came ([`HAS`]).
type Stop = [u8; 2];

/// Held while a relay starts, and while a stop signal that came before it has
/// its default action ([`pass_stop`]): the one never comes inside the other.
static GATE: Mutex<()> = Mutex::new(());
/// The state of the relay. None: this process has no relay.
static RELAY: OnceLock<Mutex<State>> = OnceLock::new();
/// The process of the relay. A child of a fork has a copy of the handler
/// until its `execve`.
static OWNER: AtomicI32 = AtomicI32::new(0);
/// The number of the last launch of a pod; `auto` can make more than one.
static LAUNCH: AtomicU8 = AtomicU8::new(0);
/// The launch that has a child, else 0. The handler reads it: what counts is
/// the time of the signal, not the time at which the relay reads the pipe.
static HAS: AtomicU8 = AtomicU8::new(0);
/// The write end of the pipe from the handler to the thread. It stays open.
static WAKE: AtomicI32 = AtomicI32::new(-1);

/// What runs now.
enum Phase {
    /// No child of a pod.
    Idle,
    /// A pod starts: its child is not known.
    Starting,
    Child(Child),
}

/// What the direct child of a pod is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum First {
    Program,
    /// The reaper of a namespace, with the program under it ([`Hold`]).
    Reaper,
}

/// The direct child of the pod. It is not reaped.
struct Child {
    pid: libc::pid_t,
    /// None on a host with no pidfd.
    pidfd: Option<OwnedFd>,
    /// The start of the pod is complete.
    settled: bool,
}

struct State {
    phase: Phase,
    /// What the child of this launch is.
    kind: First,
    /// The exit code of a child that ended after a complete start.
    code: Option<i32>,
    /// The first stop signal that went to a child or waits for it.
    first: Option<libc::c_int>,
    /// The time of the first stop signal that the child had from the relay
    /// only.
    since: Option<Instant>,
    /// The time of the first stop signal, of each origin, that came in the
    /// start of the pod: a start that hangs has the limit too.
    in_start: Option<Instant>,
    /// Each stop signal that the child has from the relay.
    given: Vec<libc::c_int>,
    /// The signals that wait for the child, in their order.
    held: Vec<libc::c_int>,
    /// The time of the last SIGKILL, or of the last request for it.
    killed: Option<Instant>,
}

/// How a stop signal came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// This process has it, and the child does not.
    Here,
    /// The terminal gave it before the fork of this child: the child does not
    /// have it.
    Before,
    /// The terminal gave it to the child too.
    Both,
}

/// What the relay does at a stop signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Nothing,
    /// This process ends: with the code of a child that ended, else with the
    /// default action of the signal.
    End(libc::c_int),
    /// Give the signal to the child.
    Give(libc::c_int),
    /// Kill the program.
    Kill,
}

impl State {
    const fn new() -> State {
        State {
            phase: Phase::Idle,
            kind: First::Program,
            code: None,
            first: None,
            since: None,
            in_start: None,
            given: Vec::new(),
            held: Vec::new(),
            killed: None,
        }
    }

    /// Decide on `signal`, which came at `now`.
    fn on_stop(&mut self, signal: libc::c_int, origin: Origin, now: Instant) -> Act {
        let recent = |at: Instant| now.saturating_duration_since(at) < REPEAT;
        let repeat = self.since.is_some_and(recent);
        let here = origin == Origin::Here;
        match &self.phase {
            // The child has ended, and this process ends with its code. The
            // second signal of one stop does not cut the end short.
            Phase::Idle if repeat => return Act::Nothing,
            Phase::Idle => return Act::End(signal),
            Phase::Child(c) if origin == Origin::Both && c.settled => return Act::Nothing,
            Phase::Starting | Phase::Child(_) => {}
        }
        self.first.get_or_insert(signal);
        if origin == Origin::Both {
            // It can end the child before its `execve`. Then the start fails,
            // and `first` ends this process: no other pod starts.
            return Act::Nothing;
        }
        if matches!(self.phase, Phase::Starting) {
            self.in_start.get_or_insert(now);
        }
        // SIGKILL is there, or `on_time` asks the reaper again.
        if self.killed.is_some() {
            return Act::Nothing;
        }
        if here && self.since.is_some() && !repeat {
            return Act::Kill;
        }
        let first_here = here && self.since.is_none();
        if first_here {
            self.since = Some(now);
        }
        if !first_here && self.given.contains(&signal) {
            return Act::Nothing;
        }
        self.given.push(signal);
        Act::Give(signal)
    }

    /// The time until [`State::on_time`] has work; None when no stop runs.
    fn left(&self, now: Instant) -> Option<Duration> {
        if matches!(self.phase, Phase::Idle) {
            return None;
        }
        let until = match self.killed {
            Some(_) if self.kind == First::Program => return None,
            Some(at) => at + LAST,
            None if matches!(self.phase, Phase::Starting) => self.in_start? + GRACE,
            None => self.since? + GRACE,
        };
        Some(until.saturating_duration_since(now))
    }

    /// The end of a wait: kill the program. After that, this process waits
    /// for the status of the child with no limit: a program in a call that
    /// the kernel cannot stop still lives.
    fn on_time(&self, now: Instant) -> Act {
        match self.left(now) {
            Some(Duration::ZERO) => Act::Kill,
            _ => Act::Nothing,
        }
    }

    /// Do `act`. The caller holds the lock: no pod starts while this process
    /// ends.
    fn run(&mut self, act: Act, now: Instant) {
        let first = self.first.unwrap_or(libc::SIGTERM);
        let signal = match act {
            Act::Nothing => return,
            Act::End(signal) => self.end(signal),
            Act::Give(signal) => signal,
            Act::Kill => {
                self.killed = Some(now);
                match self.kind {
                    First::Program => libc::SIGKILL,
                    First::Reaper => ASK_KILL,
                }
            }
        };
        match &self.phase {
            // The child does not take a signal of this process: a stop that
            // waits for the child would never end.
            Phase::Child(child) if !child.send(signal) => self.end(first),
            Phase::Child(_) => {}
            // The start hangs, and it does not tell its child (T-912): the
            // action with no relay.
            _ if act == Act::Kill => self.end(first),
            _ if self.held.contains(&signal) => {}
            _ => self.held.push(signal),
        }
    }

    /// The child is reaped. The status of a reaper that a signal ended is
    /// not the status of the program.
    fn ended(&mut self, reaped: bool, status: libc::c_int) {
        if let Phase::Child(child) = &self.phase {
            let own = self.kind == First::Program || libc::WIFEXITED(status);
            let known = child.settled && reaped && own;
            self.code = known.then(|| crate::outlive::exit_code(status));
        }
        HAS.store(0, Ordering::SeqCst);
        self.phase = Phase::Idle;
    }

    /// End this process at once.
    fn end(&self, signal: libc::c_int) -> ! {
        if let Some(code) = self.code {
            // SAFETY: _exit has no precondition.
            unsafe { libc::_exit(code) };
        }
        end(signal)
    }
}

impl Child {
    /// Send `signal`. False when the host refuses it. A child that has ended
    /// is no failure.
    fn send(&self, signal: libc::c_int) -> bool {
        if let Some(fd) = &self.pidfd {
            match sys::pidfd_send_signal(i64::from(fd.as_raw_fd()), i64::from(signal)) {
                Ok(_) | Err(sys::Errno(libc::ESRCH)) => return true,
                Err(_) => {}
            }
            // A filter of the container can refuse this call alone.
        }
        // SAFETY: a child that is not reaped: `waitpid` of this module ends
        // the phase, and the caller holds the lock.
        unsafe { libc::kill(self.pid, signal) == 0 || last_errno() == libc::ESRCH }
    }
}

fn last_errno() -> libc::c_int {
    io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// The state, when this process has a relay.
fn relay() -> Option<MutexGuard<'static, State>> {
    let state = RELAY.get()?;
    Some(state.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The default action of `signal` for this process.
fn end(signal: libc::c_int) -> ! {
    // SAFETY: calls with a valid signal number and a set that lives.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, signal);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
        libc::raise(signal);
        // PID 1 of a namespace drops a signal with the default action.
        libc::_exit(128 + signal)
    }
}

/// From now on, a stop signal of this process goes to the program of the pod
/// that runs. A second call does nothing. An error changes nothing: each stop
/// signal keeps its action.
pub fn take_stops() -> io::Result<()> {
    let _gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
    if RELAY.get().is_some() {
        return Ok(());
    }
    if exits_are_lost() {
        return Err(io::Error::other(
            "SIGCHLD is ignored, so the end of the program cannot be seen",
        ));
    }
    let mut fds = [0 as RawFd; 2];
    // SAFETY: pipe2 writes two descriptors into `fds`.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: two new descriptors that nothing else owns.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    // The thread first: with no thread, no handler is installed.
    std::thread::Builder::new()
        .name("pod-stop".into())
        .spawn(move || watch(&read))?;
    let _ = RELAY.set(Mutex::new(State::new()));
    // SAFETY: getpid has no precondition.
    OWNER.store(unsafe { libc::getpid() }, Ordering::SeqCst);
    WAKE.store(write.into_raw_fd(), Ordering::SeqCst);
    install();
    Ok(())
}

/// True when the kernel reaps the children of this process itself.
fn exits_are_lost() -> bool {
    // SAFETY: a read of the current action.
    unsafe {
        let mut now: libc::sigaction = std::mem::zeroed();
        // A host that refuses the question gives no proof.
        libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut now) != 0
            || now.sa_sigaction == libc::SIG_IGN
            || now.sa_flags & libc::SA_NOCLDWAIT != 0
    }
}

/// Take each stop signal that this process does not ignore (`nohup`).
fn install() {
    for signal in SIGNALS {
        // SAFETY: a handler that calls only async-signal-safe functions.
        unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(signal, std::ptr::null(), &mut old) == 0
                && old.sa_sigaction == libc::SIG_IGN
            {
                continue;
            }
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as *const () as usize;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
            // One stop signal at a time: the first is in the pipe first.
            action.sa_mask = stop_set();
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

/// The set of the stop signals.
fn stop_set() -> libc::sigset_t {
    // SAFETY: a set that lives, with valid signal numbers.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in SIGNALS {
            libc::sigaddset(&mut set, signal);
        }
        set
    }
}

extern "C" fn on_signal(signal: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    // SAFETY: getpid, _exit, write and the errno location are
    // async-signal-safe; the kernel gives a valid siginfo with SA_SIGINFO.
    unsafe {
        if libc::getpid() != OWNER.load(Ordering::SeqCst) {
            // A child before its execve: the signal ends it, as the default
            // action does. Else the stop is lost.
            libc::_exit(128 + signal);
        }
        let errno = *libc::__errno_location();
        let code = info.as_ref().map_or(0, |i| i.si_code);
        let terminal = match crate::stop::sent_by_a_process(code) {
            true => 0,
            false => TERMINAL,
        };
        tell([signal as u8 | terminal, HAS.load(Ordering::SeqCst)]);
        *libc::__errno_location() = errno;
    }
}

/// Write `stop` to the thread of the relay. Async-signal-safe.
fn tell(stop: Stop) {
    // SAFETY: a buffer that lives, to a pipe that this process never closes.
    // A write of this size is one piece.
    unsafe {
        libc::write(
            WAKE.load(Ordering::SeqCst),
            stop.as_ptr().cast(),
            stop.len(),
        )
    };
}

/// Give a stop signal that an earlier handler of this process took to the
/// relay: it came before the relay, so no child has it. None: the relay has
/// it. With no relay, the caller ends this process while it holds the guard:
/// no relay and no pod start in that time.
pub fn pass_stop(signal: libc::c_int) -> Option<MutexGuard<'static, ()>> {
    let gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
    if RELAY.get().is_none() {
        return Some(gate);
    }
    tell([signal as u8, 0]);
    None
}

/// Where the signal of `stop` came from. Of the terminal, the kernel gives
/// a hangup to the session leader only; a session leader that exits gives it
/// to the foreground group. Ctrl-C goes to the group of this process: a
/// child that left the group does not have it. With a namespace, the child
/// is the reaper: the relay does not see that the program left the group.
/// The seccomp backend gives its child after the `execve`: a program that
/// takes Ctrl-C before [`forked`] can get it one more time.
fn origin_of(stop: Stop, launch: u8, phase: &Phase) -> Origin {
    if stop[0] & TERMINAL == 0 {
        return Origin::Here;
    }
    // SAFETY: these calls have no precondition.
    let (leader, group) = unsafe { (libc::getsid(0) == libc::getpid(), libc::getpgrp()) };
    if leader && signal_of(stop) == libc::SIGHUP {
        return Origin::Here;
    }
    // No child, or the child of an earlier launch, had it.
    if stop[1] == 0 || stop[1] != launch {
        return Origin::Before;
    }
    match phase {
        // SAFETY: as above; the child is not reaped.
        Phase::Child(child) if unsafe { libc::getpgid(child.pid) } != group => Origin::Here,
        _ => Origin::Both,
    }
}

fn signal_of(stop: Stop) -> libc::c_int {
    libc::c_int::from(stop[0] & !TERMINAL)
}

/// The thread of the relay.
fn watch(read: &OwnedFd) {
    loop {
        let left = relay().and_then(|state| state.left(Instant::now()));
        let got = next_stop(read, left);
        let Some(mut state) = relay() else { continue };
        let now = Instant::now();
        let act = match got {
            Some(stop) => {
                let origin = origin_of(stop, LAUNCH.load(Ordering::SeqCst), &state.phase);
                state.on_stop(signal_of(stop), origin, now)
            }
            None => state.on_time(now),
        };
        let again = state.killed.is_some();
        state.run(act, now);
        let first = state.first.unwrap_or(libc::SIGTERM);
        drop(state);
        // The line comes after the act: a stderr that nobody reads must not
        // hold the stop.
        match act {
            Act::Give(signal) => say(format!(
                "{}: stopping the program",
                crate::stop::name(signal)
            )),
            Act::Kill if !again => say(format!(
                "{}: the program did not stop; it gets SIGKILL",
                crate::stop::name(first)
            )),
            Act::Nothing | Act::End(_) | Act::Kill => {}
        }
    }
}

/// Write a line on a thread of its own: the relay does not wait for it.
fn say(line: String) {
    let _ = std::thread::Builder::new()
        .name("pod-stop-line".into())
        .spawn(move || crate::log::info(&line));
}

/// The next message of the pipe. None at the end of `left`.
fn next_stop(read: &OwnedFd, left: Option<Duration>) -> Option<Stop> {
    // One more millisecond: the wait does not end before the grace.
    let timeout = left.map_or(-1, |left| {
        i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX)
    });
    let mut poll = libc::pollfd {
        fd: read.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let mut stop: Stop = [0; 2];
    // SAFETY: one pollfd and one buffer that live; the pipe does not block.
    let n = unsafe {
        libc::poll(&mut poll, 1, timeout);
        libc::read(read.as_raw_fd(), stop.as_mut_ptr().cast(), stop.len())
    };
    (n == 2).then_some(stop)
}

/// Call this immediately before the fork of a pod. A stop signal waits for
/// the child from now on. A stop that an earlier pod of this process took
/// ends this process: no program starts after a stop. `kind` says what the
/// child will be.
pub(crate) fn starting(kind: First) {
    if let Some(mut state) = relay() {
        if let Some(signal) = state.first {
            end(signal);
        }
        HAS.store(0, Ordering::SeqCst);
        // `auto` has a few backends: the number does not come to 0 again.
        LAUNCH.fetch_add(1, Ordering::SeqCst);
        state.kind = kind;
        state.code = None;
        state.phase = Phase::Starting;
    }
}

/// Call this in the parent immediately after the fork, with the pid of the
/// child, or with a negative number when there is no child.
pub(crate) fn forked(pid: libc::pid_t) {
    if pid > 0 {
        HAS.store(LAUNCH.load(Ordering::SeqCst), Ordering::SeqCst);
    }
    let Some(mut state) = relay() else { return };
    if pid <= 0 {
        state.phase = Phase::Idle;
        if let Some(signal) = state.first {
            end(signal);
        }
        return;
    }
    state.phase = Phase::Child(Child {
        pid,
        pidfd: pidfd_open(pid),
        settled: false,
    });
    for signal in std::mem::take(&mut state.held) {
        state.run(Act::Give(signal), Instant::now());
    }
}

/// The start of the pod of `pid` is complete.
pub(crate) fn settled(pid: libc::pid_t) {
    if let Some(mut state) = relay() {
        if let Phase::Child(child) = &mut state.phase {
            child.settled |= child.pid == pid;
        }
    }
}

/// `waitpid(pid, status, flags)` for the direct child of a pod. The reap and
/// the end of the pid in the relay are one step under its lock. A wait that
/// blocks looks again after [`LOOK`], and does not hold the lock.
pub(crate) fn waitpid(
    pid: libc::pid_t,
    status: &mut libc::c_int,
    flags: libc::c_int,
) -> libc::pid_t {
    loop {
        let state =
            relay().filter(|state| matches!(&state.phase, Phase::Child(child) if child.pid == pid));
        let Some(mut state) = state else {
            // SAFETY: waitpid with a valid status pointer.
            return unsafe { libc::waitpid(pid, status, flags) };
        };
        // SAFETY: as above; it does not block.
        let reaped = unsafe { libc::waitpid(pid, status, flags | libc::WNOHANG) };
        if reaped != 0 {
            state.ended(reaped == pid, *status);
        }
        drop(state);
        if reaped != 0 || flags & libc::WNOHANG != 0 {
            return reaped;
        }
        std::thread::sleep(LOOK);
    }
}

/// End this process with the default action of the stop signal that a pod
/// took, when there is one. For a pod that failed: its error is the effect of
/// the stop, and no other backend starts the program.
pub fn end_if_stopped() {
    if let Some(state) = relay() {
        if let Some(signal) = state.first {
            end(signal);
        }
    }
}

fn pidfd_open(pid: libc::pid_t) -> Option<OwnedFd> {
    let fd = RawFd::try_from(sys::pidfd_open(i64::from(pid)).ok()?).ok()?;
    // SAFETY: a new descriptor (with FD_CLOEXEC) that nothing else owns.
    Some(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// The stop signals, [`ASK_KILL`] and SIGCHLD are blocked in the reaper of a
/// namespace, from before the fork of the program. Else a stop in this window
/// ends the reaper and leaves the program. In the program, the drop restores
/// the mask.
pub(crate) struct Hold {
    old: libc::sigset_t,
    reaper: libc::pid_t,
}

/// Block these signals in this process (one thread). None with no relay.
pub(crate) fn hold() -> Option<Hold> {
    RELAY.get()?;
    // SAFETY: sets that live; getpid has no precondition.
    unsafe {
        let mut old: libc::sigset_t = std::mem::zeroed();
        let mut set = stop_set();
        libc::sigaddset(&mut set, ASK_KILL);
        libc::sigaddset(&mut set, libc::SIGCHLD);
        libc::sigprocmask(libc::SIG_BLOCK, &set, &mut old);
        Some(Hold {
            old,
            reaper: libc::getpid(),
        })
    }
}

impl Hold {
    /// In the reaper, after the fork: from now on `program` gets the stop
    /// signals of this process, and SIGKILL when the relay asks for it. The
    /// signals stay blocked but in [`Served::wait`].
    pub(crate) fn serve(self, program: libc::pid_t) -> Served {
        self.give_to(program);
        crate::stop::forward_to(program);
        for (signal, handler) in [
            (ASK_KILL, on_ask_kill as *const () as usize),
            (libc::SIGCHLD, on_child as *const () as usize),
        ] {
            // SAFETY: handlers that call only async-signal-safe functions.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = handler;
                action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
        let mut open = self.old;
        // SAFETY: a set that lives. The caller of podnet can block these two.
        unsafe {
            libc::sigdelset(&mut open, ASK_KILL);
            libc::sigdelset(&mut open, libc::SIGCHLD);
        }
        std::mem::forget(self);
        Served { open }
    }

    /// In the reaper, after the fork: give each stop signal that waits to
    /// `program`. One of the terminal can be older than the program, so it
    /// goes too. The program blocks the signals until just before its
    /// `execve`, and two pending signals of one number are one.
    fn give_to(&self, program: libc::pid_t) {
        // SAFETY: a time of zeros is valid.
        let now: libc::timespec = unsafe { std::mem::zeroed() };
        loop {
            // SAFETY: a set and a time that live, no siginfo; the program is
            // a child of this process that is not reaped.
            unsafe {
                let signal = libc::sigtimedwait(&stop_set(), std::ptr::null_mut(), &now);
                if signal > 0 {
                    libc::kill(program, signal);
                } else if last_errno() != libc::EINTR {
                    return;
                }
            }
        }
    }

    /// In the program, before its `execve`: the kernel ends the program with
    /// its reaper, when another process kills the reaper.
    pub(crate) fn end_with_reaper(&self) {
        // SAFETY: prctl, getppid and _exit have no precondition.
        unsafe {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0);
            if libc::getppid() != self.reaper {
                libc::_exit(128 + libc::SIGKILL);
            }
        }
    }
}

/// The reaper of a namespace that gives the signals of the relay on.
pub(crate) struct Served {
    /// The mask while the reaper waits.
    open: libc::sigset_t,
}

impl Served {
    /// `waitpid(-1, status, 0)`. A handler runs only in the wait. Thus, when
    /// this gives the program, the caller can clear its pid
    /// (`stop::forget_child`) before a handler uses it.
    pub(crate) fn wait(&self, status: &mut libc::c_int) -> libc::pid_t {
        loop {
            // SAFETY: a valid status pointer, and a mask that lives.
            unsafe {
                let r = libc::waitpid(-1, status, libc::WNOHANG);
                if r != 0 {
                    return r;
                }
                // A SIGCHLD from after the look is pending: it ends this.
                libc::sigsuspend(&self.open);
            }
        }
    }
}

/// In the reaper: a child ended. The handler makes `sigsuspend` return.
extern "C" fn on_child(_: libc::c_int, _: *mut libc::siginfo_t, _: *mut libc::c_void) {}

/// In the reaper: the relay (the parent) asks for the end of the program.
extern "C" fn on_ask_kill(_: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    // SAFETY: getppid and kill are async-signal-safe; the kernel gives a
    // valid siginfo with SA_SIGINFO. The program is not reaped here
    // (`Served::wait`).
    unsafe {
        let program = crate::stop::child();
        if program > 0 && info.as_ref().is_some_and(|i| i.si_pid() == libc::getppid()) {
            libc::kill(program, libc::SIGKILL);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        // SAFETY: the mask that `hold` read.
        unsafe { libc::sigprocmask(libc::SIG_SETMASK, &self.old, std::ptr::null_mut()) };
    }
}

#[cfg(test)]
mod tests;
