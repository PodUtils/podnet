//! What a program that owns a relay command hears, as one JSON object on each line:
//!
//! * why the command failed, on stderr (`--json`);
//! * each change of a session: the way that it took, its loss, its return, a move to
//!   another way and its end (`--events PLACE`).
//!
//! The schemas are `docs/schema/relay-failure.schema.json` and
//! `docs/schema/relay-event.schema.json`.

use std::future::Future;
use std::io::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use anyhow::{anyhow, Result};
use pod_session::deadline::client_wait;
use pod_session::resume::Note;
use pod_session::{Established, Settings};
use serde_json::{json, Value};
use tokio::time::Instant;

use super::reason::Reason;
use crate::exit::{code_of, fault, Fault};
use crate::told::{Told, WayTold};

/// A way can come back in this time: nothing is said before.
const SAYS_AFTER: Duration = Duration::from_secs(1);
/// What a lost session waits for is said in this time, and a person hears it then.
const SAYS_WITHIN: Duration = Duration::from_secs(3);
/// The most time of the last event at the end of the process.
const LAST_EVENT: Duration = Duration::from_millis(500);

static JSON: AtomicBool = AtomicBool::new(false);

/// Give the line of a failure as JSON from now on.
pub fn turn_on() {
    JSON.store(true, Ordering::SeqCst);
}

/// Whether the command gives the line of a failure as JSON.
pub fn is_on() -> bool {
    JSON.load(Ordering::SeqCst)
}

/// `doc` with the name of the event and the stamp of each document.
fn stamped(event: &str, mut doc: Value) -> String {
    doc["event"] = event.into();
    doc["schema"] = 1.into();
    doc["podnet"] = podnet_core::build::version().into();
    doc.to_string()
}

/// Write the failure `doc` to stderr as the event `event`, with `--json`.
pub fn say(event: &str, doc: Value) {
    if is_on() {
        // A stderr that is closed is no failure of the command.
        let _ = writeln!(std::io::stderr(), "{}", stamped(event, doc));
    }
}

/// The place of the events. A thread writes them: a reader that is slow holds no
/// session.
struct Sink {
    lines: mpsc::Sender<Line>,
}

enum Line {
    Event(String),
    /// Say when each event before this one is written.
    Written(mpsc::Sender<()>),
}

static SINK: OnceLock<Sink> = OnceLock::new();

/// Refuse the `place` of the events that a session on stdin and stdout has itself: its
/// descriptors 0 and 1, and 2 when the JSON of a failure goes there.
pub fn refuse_own(place: &str, json: bool) -> Result<()> {
    let fd = match place {
        "/dev/stdin" => "0",
        "/dev/stdout" => "1",
        "/dev/stderr" => "2",
        _ => ["/dev/fd/", "/proc/self/fd/"]
            .iter()
            .find_map(|dir| place.strip_prefix(dir))
            .unwrap_or(place),
    };
    let has = match fd.parse::<i32>() {
        Ok(0) => "stdin of the session",
        Ok(1) => "stdout of the session",
        Ok(2) if json => "the JSON line of --json",
        _ => return Ok(()),
    };
    let step = "give another descriptor (--events 3 3>FILE) or a file";
    let err = anyhow!("--events {place}: this descriptor has {has}");
    Err(fault(Fault::Usage, crate::hop::with_step(step, err)))
}

/// Write each change of a session to `place`: the number of an open descriptor, or
/// the path of a file, to which the lines are added.
pub fn open(place: &str) -> Result<()> {
    use std::os::fd::{AsFd as _, BorrowedFd};
    let failed = |class, e: &dyn std::fmt::Display| fault(class, anyhow!("--events {place}: {e}"));
    let mut to = match place.parse::<i32>() {
        Ok(fd) => {
            // SAFETY: fcntl() on a number reads the flags of a descriptor, if it is open.
            if fd < 0 || unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
                return Err(failed(Fault::Usage, &"the descriptor is not open"));
            }
            // SAFETY: the descriptor is open, and it is only copied here.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            let own = fd.as_fd().try_clone_to_owned();
            std::fs::File::from(own.map_err(|e| failed(Fault::OsError, &e))?)
        }
        Err(_) => to_path(place).map_err(|e| match e.raw_os_error() {
            Some(libc::ENXIO) => failed(Fault::OsError, &"nobody reads this named pipe"),
            _ => failed(Fault::OsError, &e),
        })?,
    };
    let (lines, next) = mpsc::channel();
    let writes = move || {
        for line in next {
            match line {
                Line::Event(line) => drop(writeln!(to, "{line}")),
                Line::Written(said) => drop(said.send(())),
            }
        }
    };
    let thread = std::thread::Builder::new().name("events".into());
    thread
        .spawn(writes)
        .map_err(|e| failed(Fault::OsError, &e))?;
    let _ = SINK.set(Sink { lines });
    Ok(())
}

/// The file `place` for the events. The open of a named pipe that nobody reads would wait
/// for a reader, and hold the session: it is an error (`ENXIO`).
fn to_path(place: &str) -> std::io::Result<std::fs::File> {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let to = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NONBLOCK)
        .open(place)?;
    // SAFETY: fcntl() on an open descriptor. The writes of the thread can wait again.
    let set = unsafe {
        let flags = libc::fcntl(to.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(to.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK)
    };
    match set {
        -1 => Err(std::io::Error::last_os_error()),
        _ => Ok(to),
    }
}

tokio::task_local! {
    static SESSION: u64;
}
static SESSIONS: AtomicU64 = AtomicU64::new(0);

/// Run one session, which has the next number in its events.
pub async fn session<F: Future>(session: F) -> F::Output {
    let number = SESSIONS.fetch_add(1, Ordering::SeqCst) + 1;
    SESSION.scope(number, session).await
}

/// Say that a session changed: `event` with `doc`.
fn change(event: &str, mut doc: Value) {
    let Some(sink) = SINK.get() else { return };
    // After its end, a command with one session still speaks of that one.
    let last = || SESSIONS.load(Ordering::SeqCst).max(1);
    doc["session"] = SESSION
        .try_with(|number| *number)
        .unwrap_or_else(|_| last())
        .into();
    let _ = sink.lines.send(Line::Event(stamped(event, doc)));
}

/// Say that one of the sessions of a listener ended: well, or with the document of a
/// failure. It is the last event of the session.
pub fn one_ended(failure: Option<Value>) {
    let doc = failure.unwrap_or_else(|| json!({ "reason": null, "exit": 0 }));
    change("ended", doc);
}

/// [`one_ended`] for the session of a command that ends now: the event is written when
/// this returns.
pub fn ended(failure: Option<Value>) {
    one_ended(failure);
    flush();
}

/// Say that a signal ended the session.
pub fn ended_by_a_signal() {
    let doc = json!({ "reason": null, "exit": null, "message": "a signal ended the command" });
    change("ended", doc);
    flush();
}

fn flush() {
    if let Some(sink) = SINK.get() {
        let (said, written) = mpsc::channel();
        if sink.lines.send(Line::Written(said)).is_ok() {
            let _ = written.recv_timeout(LAST_EVENT);
        }
    }
}

/// Each way of a failure for a program.
pub fn ways(ways: &[WayTold]) -> Value {
    let each = ways
        .iter()
        .map(|way| json!({ "way": way.way, "server": way.server, "reason": way.reason }));
    each.collect::<Vec<Value>>().into()
}

/// The document of the failure `err`, whose line for a person is `line`.
pub fn failure(err: &anyhow::Error, line: &str) -> Value {
    let told = Told::of(err);
    let code = code_of(err);
    let lines = line.lines().filter(|line| !line.trim().is_empty());
    let message: Vec<&str> = lines
        .map(|line| line.strip_prefix("podnet: ").unwrap_or(line).trim_end())
        .collect();
    json!({
        "reason": told.reason,
        "exit": code,
        "moved": code == crate::exit::IO_ERROR,
        "moved_sides": told.moved,
        "message": message.join("; "),
        "ways": ways(&told.ways),
        "retry_after_s": told.retry_after_s,
    })
}

/// The way of a session: its kind and its server.
pub(crate) type At = (&'static str, String);

/// The steps of one session that a program hears, and the one warning for a person.
pub(crate) struct Steps<'a> {
    name: &'a str,
    /// How long a lost session is tried again.
    wait_s: u64,
    lost: Mutex<Lost>,
}

/// What was said of the loss of now.
#[derive(Default)]
struct Lost {
    at: Option<Instant>,
    /// Why the last try failed.
    why: String,
    /// The event `waiting` and the warning went out.
    event: bool,
    warned: bool,
}

impl<'a> Steps<'a> {
    /// The steps of the session `established` to `name`, which started `at` a way,
    /// with the settings of the operator.
    pub(crate) fn of(
        name: &'a str,
        established: Option<&Established>,
        settings: &Settings,
        at: At,
    ) -> Steps<'a> {
        let kept = established.and_then(|session| session.peer_deadline);
        change("took", json!({ "way": at.0, "server": at.1 }));
        Steps {
            name,
            wait_s: client_wait(settings, kept).as_secs(),
            lost: Mutex::default(),
        }
    }

    fn lost(&self) -> std::sync::MutexGuard<'_, Lost> {
        self.lost.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Say `note` of the session, which is `at` a way now.
    pub(crate) fn step(&self, note: &Note, at: impl Fn() -> At) {
        let on = |mut doc: Value| {
            let (way, server) = at();
            doc["way"] = way.into();
            doc["server"] = server.into();
            doc
        };
        match note {
            Note::Lost { why } => {
                let why = pod_core::text::one_line(why);
                change("lost", json!({ "message": why, "wait_s": self.wait_s }));
                *self.lost() = Lost {
                    at: Some(Instant::now()),
                    why,
                    ..Lost::default()
                };
            }
            Note::Retry { why, .. } => self.lost().why = pod_core::text::one_line(why),
            Note::Resumed { after, .. } => {
                let before = std::mem::take(&mut *self.lost());
                let after_ms = after.as_millis() as u64;
                change("resumed", on(json!({ "after_ms": after_ms })));
                if before.warned {
                    tracing::warn!(
                        "the session to {} has a way again after {} s",
                        self.name,
                        after.as_secs()
                    );
                }
            }
            Note::Moved { .. } => change("moved", on(json!({}))),
            _ => {}
        }
    }

    /// Look at a lost session, and say one time what it waits for: the event as soon
    /// as a way says that the node is absent, and the warning after some seconds. It
    /// does not end, and it asks no server.
    pub(crate) async fn watch(&self, tried: impl Fn() -> Vec<WayTold>) {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let Some(since) = self.lost().at.map(|at| at.elapsed()) else {
                continue;
            };
            let tried = tried();
            let absent = tried
                .iter()
                .any(|way| way.reason == Reason::NodeAbsent.word());
            let mut lost = self.lost();
            let known = (absent && since >= SAYS_AFTER) || since >= SAYS_WITHIN;
            if known && !std::mem::replace(&mut lost.event, true) {
                let reason = match (absent, tried.first()) {
                    (true, _) => Reason::NodeAbsent.word(),
                    (false, Some(way)) => way.reason,
                    (false, None) => Reason::RelayUnreachable.word(),
                };
                let doc = json!({
                    "reason": reason,
                    "message": lost.why,
                    "ways": ways(&tried),
                    "wait_s": self.wait_s,
                });
                change("waiting", doc);
            }
            if since >= SAYS_WITHIN && !std::mem::replace(&mut lost.warned, true) {
                let who = match absent {
                    true => "the node does not answer: it stopped, or its link is cut",
                    false => "no server answers",
                };
                tracing::warn!(
                    "the session to {} has no way for {} s: {who}. It waits {} s at most (--resume-wait)",
                    self.name,
                    since.as_secs(),
                    self.wait_s
                );
            }
        }
    }
}
