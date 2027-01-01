//! The life of the pair of a running node. `pod-relay` renews the pair at
//! half of its life and writes the new end into the pair file. The end in a
//! file can thus be old: the relay says when a pair is over, and no node ends
//! by the clock while the relay can still take it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use super::expiry::{band, expiry_words};
use super::{left_of, pairfile, Pair};
use crate::instances::{try_lock, Held};

/// How often a node looks at the file of its pair.
const LOOK: Duration = Duration::from_secs(30);

/// How often a node says that its relay is still away.
const SAY_AGAIN: Duration = Duration::from_secs(3600);

/// The lines of the tries of a node whose relay is away: the first failure and the
/// return, and one line each hour between them. The log has the others at `debug`.
pub(super) struct Tries {
    /// The caller says the loss itself.
    told: bool,
    last: Mutex<Option<Instant>>,
}

impl Tries {
    pub(super) fn new(told: bool) -> Tries {
        Tries {
            told,
            last: Mutex::default(),
        }
    }

    /// Whether `line` of the node of `pod-relay` goes to the log at `now`.
    pub(super) fn says(&self, line: &str, now: Instant) -> bool {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if line.starts_with("online") {
            *last = None;
        }
        if !line.contains("connecting again") {
            return true;
        }
        match *last {
            Some(at) if now.duration_since(at) < SAY_AGAIN => false,
            // The try after a socket that served goes at once, and can be good. The
            // next line has the cause of a relay that stays away.
            None if line.ends_with("at once") => !self.told,
            before => {
                *last = Some(now);
                before.is_some() || !self.told
            }
        }
    }
}

/// What a node knows of the end of its pair.
pub(super) struct Life {
    name: String,
    file: Option<PathBuf>,
    /// The end when the node started.
    start: u64,
    /// The node has no socket at the relay.
    offline: AtomicBool,
    /// The last renewal failed, or the relay renews no pair.
    failed: AtomicBool,
    /// The pair is renewed, and the file does not have the new end.
    unwritten: AtomicBool,
    changed: Notify,
}

impl Life {
    pub(super) fn new(pair: &Pair) -> Life {
        Life {
            name: pair.name.clone(),
            file: pair.file.clone(),
            start: pair.expires,
            offline: AtomicBool::new(true),
            failed: AtomicBool::new(false),
            unwritten: AtomicBool::new(false),
            changed: Notify::new(),
        }
    }

    /// The end of the pair: the one of its file when that is later, also when
    /// another process renewed the pair.
    pub(super) fn ends(&self) -> u64 {
        let kept = self
            .file
            .as_deref()
            .and_then(|path| end_in(path, &self.name));
        kept.unwrap_or(0).max(self.start)
    }

    /// Learn from a line of the node of `pod-relay`.
    pub(super) fn heard(&self, line: &str) {
        let set = |flag: &AtomicBool, to: bool| {
            if flag.swap(to, Ordering::SeqCst) != to {
                self.changed.notify_one();
            }
        };
        if line.starts_with("online") {
            set(&self.offline, false);
        } else if line.contains("connecting again") {
            set(&self.offline, true);
        } else if line.starts_with("the pair is renewed") {
            set(&self.failed, false);
            set(&self.unwritten, line.contains("does not have the new end"));
        } else if [
            "the pair is not renewed",
            "renews no pair",
            "refused to renew",
        ]
        .iter()
        .any(|words| line.contains(words))
        {
            set(&self.failed, true);
        }
    }

    /// Whether the node has no socket at the relay.
    pub(super) fn is_offline(&self) -> bool {
        self.offline.load(Ordering::SeqCst)
    }

    /// Whether the end that [`Life::ends`] gives is the true one and comes
    /// nearer: no renewal moves it.
    fn runs_out(&self) -> bool {
        let is = |flag: &AtomicBool| flag.load(Ordering::SeqCst);
        !is(&self.unwritten) && (is(&self.failed) || is(&self.offline))
    }

    async fn look_again(&self) {
        tokio::select! {
            () = self.changed.notified() => {}
            () = tokio::time::sleep(LOOK) => {}
        }
    }

    /// Warn at each part of [`super::WARN_BEFORE`] once, while no renewal
    /// moves the end. `follow`: the node takes the next stored pair.
    pub(super) async fn warn(&self, follow: bool) {
        let mut said: Option<(u64, usize)> = None;
        // The first socket and the first renewal say whether the end is true.
        self.look_again().await;
        loop {
            let ends = self.ends();
            let left = left_of(ends);
            if let Some(part) = band(left).filter(|_| self.runs_out() && !left.is_zero()) {
                if said.is_none_or(|(end, before)| end != ends || part > before) {
                    tracing::warn!("{}", expiry_words(&self.name, ends, left, follow));
                    said = Some((ends, part));
                }
            }
            self.look_again().await;
        }
    }

    /// Ends when the node must take the next stored pair of `dir`: the end
    /// passed, the node cannot ask its relay about it, and there is a next
    /// pair. With no `dir`, never: the relay says when the pair is over.
    pub(super) async fn over(&self, dir: Option<&Path>, pair: &pod_relay::pair::Pair) {
        let Some(dir) = dir else {
            return std::future::pending().await;
        };
        loop {
            if left_of(self.ends()).is_zero()
                && self.runs_out()
                && self.offline.load(Ordering::SeqCst)
                && pairfile::next(dir, pair).is_some()
            {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

/// The end of the pair `name` in the file `path`.
fn end_in(path: &Path, name: &str) -> Option<u64> {
    let kept = pod_relay::pair::read_file(path).ok()?;
    (kept.name == name)
        .then(|| u64::try_from(kept.expires_ms).ok())
        .flatten()
}

/// Whether another program holds the lock of the pair file `path`.
pub(super) fn taken(path: &Path) -> bool {
    matches!(try_lock(&path.with_extension("lock")), Ok(None))
}

/// Wait until no other node of this host runs the pair file `path`, for `limit` at
/// most: a new start can meet the end of the node before it.
pub(crate) async fn alone(path: &Path, limit: Duration) -> bool {
    let end = tokio::time::Instant::now() + limit;
    while taken(path) {
        if tokio::time::Instant::now() >= end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    true
}

/// The lock of the pair file `path`: the file `pair-NAME.lock` beside it. The
/// pair file itself cannot hold a lock, because a renewal replaces it. `None`
/// when another program holds it, or when it cannot be made.
pub(crate) fn lock(path: &Path) -> Option<Held> {
    try_lock(&path.with_extension("lock")).unwrap_or_else(|why| {
        tracing::debug!("no lock of the pair file: {why:#}");
        None
    })
}

#[cfg(test)]
mod tests {
    use super::super::pairfile::tests::written;
    use super::*;

    /// The end follows the file, and a warning needs an end that no renewal
    /// moves. The lines are the ones of `pod-relay`.
    #[test]
    fn the_end_follows_the_file_and_the_lines_of_the_node() {
        let dir = tempfile::tempdir().unwrap();
        let pair = written(dir.path(), "a", 5);
        let life = Life::new(&pair);
        assert_eq!(life.ends(), 5);
        assert!(life.runs_out(), "a node that never was online");
        for (line, runs_out) in [
            ("online: the relay takes this pair's sessions", false),
            ("the relay renews no pair; give this node a new pair", true),
            ("the pair is renewed; it ends at 5", false),
            ("the relay refused to renew the pair (403; x)", true),
            ("the pair is renewed; it ends at 5", false),
            ("the pair is not renewed (x); the node tries again", true),
            (
                "the pair is renewed, and its file does not have the new end (x)",
                false,
            ),
            ("the link ended; connecting again at once", false),
            ("the pair is renewed; it ends at 5", true),
            ("online again: the relay takes this pair's sessions", false),
        ] {
            life.heard(line);
            assert_eq!(life.runs_out(), runs_out, "{line}");
        }
        // Another process renewed the pair; a file of another pair says
        // nothing, and an earlier end neither.
        written(dir.path(), "a", 9_000);
        assert_eq!(life.ends(), 9_000);
        written(dir.path(), "a", 3);
        assert_eq!(life.ends(), 5);
        let file = pair.file.as_deref().unwrap();
        written(dir.path(), "b", 10_000);
        std::fs::rename(dir.path().join("pair-b.json"), file).unwrap();
        assert_eq!(life.ends(), 5);
    }

    /// T-1059: a relay that is away for three hours. A try each 30 s, and the lines
    /// that go to the log, by the time in s.
    #[test]
    fn a_relay_that_is_away_has_one_line_each_hour() {
        const AGAIN: &str = "the relay did not answer; connecting again in 30.0 s";
        for told in [false, true] {
            let (tries, start) = (Tries::new(told), Instant::now());
            let mut said = Vec::new();
            let mut hear = |at: u64, line: &str| {
                if tries.says(line, start + Duration::from_secs(at)) {
                    said.push(at);
                }
            };
            hear(0, "online: the relay takes this pair's sessions");
            hear(1, "the socket ended; connecting again at once");
            for n in 1..=360 {
                hear(30 * n, AGAIN);
            }
            hear(10_810, "the pair is not renewed (x); the node tries again");
            hear(10_820, "online again: the relay takes this pair's sessions");
            hear(10_830, "the socket ended; connecting again at once");
            hear(10_831, "online again: the relay takes this pair's sessions");
            hear(10_840, AGAIN);
            let first = |at: u64| (!told).then_some(at);
            let want: Vec<u64> = [Some(0), first(1), first(30), Some(3630), Some(7230)]
                .into_iter()
                .chain([
                    Some(10_810),
                    Some(10_820),
                    first(10_830),
                    Some(10_831),
                    first(10_840),
                ])
                .flatten()
                .collect();
            assert_eq!(said, want, "told {told}");
        }
    }

    #[test]
    fn one_program_holds_the_lock_of_a_pair_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pair-a.json");
        let held = lock(&file).expect("the first");
        assert!(lock(&file).is_none(), "the second");
        drop(held);
        assert!(lock(&file).is_some(), "after the first");
        assert!(lock(&dir.path().join("none/pair-a.json")).is_none());
    }
}
