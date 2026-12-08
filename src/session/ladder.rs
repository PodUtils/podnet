//! The carriers of a resumable link, the cheapest first (T-686).
//!
//! A [`Ladder`] is the list of carriers of a dialer: each [`Rung`] is a
//! carrier and the address of the listener on it. The first rung of the
//! list opens the session. After a loss, the session resumes on the
//! cheapest rung that answers: the order of the cost class of each carrier
//! (`Facts::cost`), and the order of the list for an equal class. The lost
//! carrier and each carrier whose dial failed rest for the backoff of
//! `pod_core::backoff` before the next try. A resume on another carrier is
//! a handover: one line `link: handover from A to B after LOSS: N bytes
//! sent again`, and the fields `carrier` and `handovers` of [`Status`].
//!
//! A [`Gate`] is the listener side: one [`Far`] for the carriers of each
//! door, so that a resume on any door joins its session. It names the
//! carrier of each session, and a resume on another carrier is a handover
//! there too.
//!
//! This is not the connection migration of QUIC: each carrier is its own
//! connection, of any kind, and the session of `pod-session` carries the
//! offsets across them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use anyhow::anyhow;
use pod_link::{BoxIo, Carrier, Cost};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;

use super::{Far, Next, Note, Session, SessionId};
use crate::exit::{self, Fault};
use crate::link::{self, carrier_fault, Link};

/// The time limit of one dial of a rung.
pub const DIAL_LIMIT: Duration = pod_core::backoff::CONNECT_TIMEOUT;

/// Where the lines of the session go: one line for each event.
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// One carrier of a ladder, and the address of the listener on it.
pub struct Rung {
    name: String,
    address: String,
    cost: Cost,
    carrier: Arc<dyn Carrier>,
}

impl Rung {
    /// The rung `name` at `address` through `carrier`. Its cost class is
    /// the class of the facts of the carrier.
    pub fn new(name: &str, address: &str, carrier: Arc<dyn Carrier>) -> Rung {
        Rung {
            name: name.to_string(),
            address: address.to_string(),
            cost: carrier.facts().cost,
            carrier,
        }
    }

    /// The name of the carrier.
    pub fn name(&self) -> &str {
        &self.name
    }

    async fn dial(&self) -> Result<BoxIo, String> {
        self.carrier.available().map_err(|e| e.to_string())?;
        match tokio::time::timeout(DIAL_LIMIT, self.carrier.dial(&self.address)).await {
            Ok(Ok(io)) => Ok(io),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(format!("no answer in {} s", DIAL_LIMIT.as_secs())),
        }
    }
}

/// The order in which a resume tries the rungs of `costs`: the cheapest
/// class first, the order of the list for an equal class.
pub fn order(costs: &[Cost]) -> Vec<usize> {
    let mut at: Vec<usize> = (0..costs.len()).collect();
    at.sort_by_key(|i| (costs[*i], *i));
    at
}

/// The state of a resumable link, for `link status` and the log.
pub struct Status {
    window: Duration,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    carrier: String,
    resumes: u64,
    handovers: u64,
    last_loss: Option<String>,
    last_handover: Option<String>,
}

impl Status {
    /// The status of a session with the window `window`, on `carrier`.
    pub fn new(window: Duration, carrier: &str) -> Arc<Status> {
        Arc::new(Status {
            window,
            inner: Mutex::new(Inner {
                carrier: carrier.to_string(),
                ..Inner::default()
            }),
        })
    }

    /// The carrier that carries the session now.
    pub fn carrier(&self) -> String {
        lock(&self.inner).carrier.clone()
    }

    /// The count of the resumes, on the same carrier or another.
    pub fn resumes(&self) -> u64 {
        lock(&self.inner).resumes
    }

    /// The count of the resumes on another carrier.
    pub fn handovers(&self) -> u64 {
        lock(&self.inner).handovers
    }

    /// The object `session` of a row of `link status`: `window_s`,
    /// `carrier`, `resumes`, `handovers`, `last_loss` and `last_handover`.
    pub fn json(&self) -> Value {
        let inner = lock(&self.inner);
        json!({
            "window_s": self.window.as_secs(),
            "carrier": inner.carrier,
            "resumes": inner.resumes,
            "handovers": inner.handovers,
            "last_loss": inner.last_loss,
            "last_handover": inner.last_handover,
        })
    }

    fn lost(&self, why: &str) {
        lock(&self.inner).last_loss = Some(why.to_string());
    }

    /// A resume on `to`. The line of the event: a handover when `to` is
    /// not the carrier of the session.
    fn resumed(&self, to: &str, tail: &str) -> String {
        let mut inner = lock(&self.inner);
        inner.resumes += 1;
        let loss = inner
            .last_loss
            .clone()
            .unwrap_or_else(|| "the loss of the carrier".to_string());
        if inner.carrier == to {
            return format!("link: resumed on {to} after {loss}{tail}");
        }
        let line = format!(
            "link: handover from {} to {to} after {loss}{tail}",
            inner.carrier
        );
        inner.handovers += 1;
        inner.carrier = to.to_string();
        inner.last_handover = Some(line.clone());
        line
    }
}

#[derive(Default, Clone, Copy)]
struct Rest {
    fails: u32,
    until: Option<Instant>,
}

impl Rest {
    fn fail(&mut self, now: Instant) {
        self.fails = self.fails.saturating_add(1);
        self.until = Some(now + pod_core::backoff::backoff(self.fails));
    }
}

/// The carriers of a dialer, the cheapest first after a loss.
pub struct Ladder {
    rungs: Vec<Rung>,
    order: Vec<usize>,
    rest: Mutex<Vec<Rest>>,
    /// The rung that carries the session, and the rung of the last dial.
    current: Mutex<(usize, usize)>,
    /// True from the first ask after a loss to the resume.
    outage: AtomicBool,
    status: Arc<Status>,
    say: Say,
}

impl Ladder {
    /// The ladder of `rungs`, in the order of the list. A list with no
    /// rung exits 64.
    pub fn new(rungs: Vec<Rung>, window: Duration, say: Say) -> anyhow::Result<Arc<Ladder>> {
        let Some(first) = rungs.first() else {
            return Err(exit::fault(
                Fault::Usage,
                anyhow!("--resume: give one carrier at least"),
            ));
        };
        let status = Status::new(window, &first.name);
        let costs: Vec<Cost> = rungs.iter().map(|r| r.cost).collect();
        Ok(Arc::new(Ladder {
            order: order(&costs),
            rest: Mutex::new(vec![Rest::default(); rungs.len()]),
            rungs,
            current: Mutex::new((0, 0)),
            outage: AtomicBool::new(false),
            status,
            say,
        }))
    }

    /// The status of the session.
    pub fn status(&self) -> Arc<Status> {
        self.status.clone()
    }

    /// Dial the first rung: it opens the session. Its failure exits as
    /// the failure of the carrier (64, 69 or 77).
    pub async fn first(&self) -> anyhow::Result<BoxIo> {
        let rung = &self.rungs[0];
        rung.carrier.available().map_err(carrier_fault)?;
        rung.carrier
            .dial(&rung.address)
            .await
            .map_err(carrier_fault)
    }

    /// A new carrier after a loss: the first rung of the order that does
    /// not rest and that answers. `Next::Retry` when none does.
    pub async fn next(&self) -> Next<BoxIo> {
        if !self.outage.swap(true, Ordering::SeqCst) {
            let lost = lock(&self.current).0;
            lock(&self.rest)[lost].fail(Instant::now());
        }
        let mut why = Vec::new();
        for &i in &self.order {
            let resting = lock(&self.rest)[i]
                .until
                .is_some_and(|t| t > Instant::now());
            if resting {
                continue;
            }
            let rung = &self.rungs[i];
            match rung.dial().await {
                Ok(io) => {
                    lock(&self.rest)[i] = Rest::default();
                    lock(&self.current).1 = i;
                    return Next::Link(io);
                }
                Err(e) => {
                    lock(&self.rest)[i].fail(Instant::now());
                    why.push(format!("{}: {e}", rung.name));
                }
            }
        }
        if why.is_empty() {
            return Next::Retry("each carrier rests after a failure".to_string());
        }
        Next::Retry(why.join("; "))
    }

    /// Hear a note of the session: keep the status, and say one line.
    pub fn note(&self, note: Note) {
        let window = super::window_words(self.status.window);
        let line = match note {
            Note::Lost { why } => {
                // GitHub #857: the words of podnet, not the text of rustls
                // and its link; the raw text goes to the debug log.
                tracing::debug!(why = %why, "the carrier was lost");
                let why = exit::tidy(&why);
                self.status.lost(&why);
                format!(
                    "link: the carrier {} was lost: {why}; the session waits up to {window} for a carrier",
                    self.status.carrier()
                )
            }
            Note::Retry { why, wait } => format!(
                "link: no carrier took the session: {}; the next try in {} s",
                exit::tidy(&why),
                wait.as_secs().max(1)
            ),
            Note::Resumed { resent, .. } => {
                let to = {
                    let mut current = lock(&self.current);
                    current.0 = current.1;
                    current.1
                };
                self.outage.store(false, Ordering::SeqCst);
                let tail = format!(": {resent} bytes sent again");
                self.status.resumed(&self.rungs[to].name, &tail)
            }
            Note::Stall { words } => format!("link: {words}"),
            _ => return,
        };
        (self.say)(&line);
    }
}

/// Open a session over the first rung of `ladder` and run a link over it
/// as the dialer. After a loss, the session resumes on the ladder.
pub async fn dial(
    ladder: Arc<Ladder>,
    window: Duration,
    link_settings: link::Settings,
) -> anyhow::Result<Session> {
    dial_under(ladder, (window, super::Profile::DEFAULT), link_settings).await
}

/// [`dial`] with the window and the profile of `under` (T-687).
pub async fn dial_under(
    ladder: Arc<Ladder>,
    under: (Duration, super::Profile),
    link_settings: link::Settings,
) -> anyhow::Result<Session> {
    let first = ladder.first().await?;
    let asked = ladder.clone();
    let connect = move |_: &super::Ended| {
        let ladder = asked.clone();
        async move { ladder.next().await }
    };
    let heard = ladder.clone();
    Session::dial_under(first, connect, under, link_settings, move |n| heard.note(n)).await
}

/// The listener side of resumable links over many doors: one [`Far`], and
/// the [`Status`] of each session that has a link.
pub struct Gate {
    far: Far,
    window: Duration,
    sessions: Mutex<HashMap<SessionId, Weak<Status>>>,
    new: AtomicU64,
    say: Say,
}

impl Gate {
    /// A gate that keeps a lost session for `window`.
    pub fn new(window: Duration, say: Say) -> Arc<Gate> {
        Gate::under(window, super::Profile::DEFAULT, say)
    }

    /// [`Gate::new`] under `profile` (T-687).
    pub fn under(window: Duration, profile: super::Profile, say: Say) -> Arc<Gate> {
        Arc::new(Gate {
            far: Far::under(window, profile),
            window,
            sessions: Mutex::default(),
            new: AtomicU64::new(0),
            say,
        })
    }

    /// The far end of the sessions.
    pub fn far(&self) -> &Far {
        &self.far
    }

    /// The count of the sessions that started here.
    pub fn started(&self) -> u64 {
        self.new.load(Ordering::SeqCst)
    }

    /// Take one carrier `name` from a door. A new session gives its
    /// [`Link`] and its [`Status`]; a resume joins its session and gives
    /// `None`. A refused resume is an error.
    pub async fn accept<C>(
        &self,
        name: &str,
        io: C,
        settings: link::Settings,
    ) -> anyhow::Result<Option<(Link, Arc<Status>)>>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (id, link) = self.far.take(io, settings).await?;
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, status| status.strong_count() > 0);
        if let Some(link) = link {
            self.new.fetch_add(1, Ordering::SeqCst);
            let status = Status::new(self.window, name);
            sessions.insert(id, Arc::downgrade(&status));
            return Ok(Some((link, status)));
        }
        if let Some(status) = sessions.get(&id).and_then(Weak::upgrade) {
            drop(sessions);
            let line = status.resumed(name, ": the dialer resumed the session");
            (self.say)(&line);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GitHub #857: the loss line, the line of the resume after it and
    /// `last_loss` name a TCP close with no TLS close_notify in the words of
    /// podnet, with no text or link of rustls.
    #[test]
    fn a_loss_line_names_the_close_in_the_words_of_podnet() {
        let raw = "the link failed: peer closed connection without sending TLS close_notify: https://docs.rs/rustls/latest/rustls/manual/_03_howto/index.html#unexpected-eof";
        let unix = crate::carriers::open("unix", &crate::carriers::Options::default()).unwrap();
        let rung = Rung::new("tcp", "/nowhere", Arc::from(unix));
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let into = said.clone();
        let say: Say = Arc::new(move |line: &str| lock(&into).push(line.to_string()));
        let ladder = Ladder::new(vec![rung], Duration::from_secs(600), say).unwrap();
        ladder.note(Note::Lost { why: raw.into() });
        ladder.note(Note::Resumed {
            resent: 7,
            after: Duration::from_secs(1),
        });
        let lines = lock(&said).clone();
        assert_eq!(lines.len(), 2, "{lines:?}");
        let want = "the link failed: the far end closed the connection with no TLS close";
        assert!(
            lines[0].starts_with("link: the carrier tcp was lost: "),
            "{}",
            lines[0]
        );
        let kept = ladder.status().json()["last_loss"]
            .as_str()
            .map(str::to_string);
        for line in lines.iter().chain(kept.iter()) {
            assert!(line.contains(want), "{line}");
            for raw in ["close_notify", "docs.rs", "rustls", "https://"] {
                assert!(!line.contains(raw), "{raw}: {line}");
            }
        }
    }
}
