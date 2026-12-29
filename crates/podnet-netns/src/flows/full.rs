//! The line of an owner whose places are full.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use tokio::time::Instant;

use super::LOG_EVERY;

/// The counts of an owner whose places are full, and its log line.
pub struct Full {
    name: Mutex<String>,
    ended: AtomicU64,
    refused: AtomicU64,
    /// The time of the last line, and the counts at that time.
    said: Mutex<(Option<Instant>, u64, u64)>,
}

impl Full {
    pub(super) fn new(name: impl Into<String>) -> Full {
        Full {
            name: Mutex::new(name.into()),
            ended: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            said: Mutex::default(),
        }
    }

    /// The flows that ended for a new one.
    pub fn ended(&self) -> u64 {
        self.ended.load(Ordering::Relaxed)
    }

    /// The new flows that were refused.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }

    /// Set the words of the log line.
    pub fn rename(&self, name: impl Into<String>) {
        *self.name.lock().unwrap_or_else(|e| e.into_inner()) = name.into();
    }

    /// No place for a new flow: it is refused.
    pub fn refuse(&self) {
        self.note(false);
    }

    pub(super) fn note(&self, ended: bool) {
        match ended {
            true => &self.ended,
            false => &self.refused,
        }
        .fetch_add(1, Ordering::Relaxed);
        if let Some(line) = self.line() {
            tracing::warn!(kind = "flows.full", "{line}");
        }
    }

    /// The line that is due now.
    pub(super) fn line(&self) -> Option<String> {
        let now = Instant::now();
        let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        if said.0.is_some_and(|at| now - at < LOG_EVERY) {
            return None;
        }
        let (ended, refused) = (self.ended(), self.refused());
        let line = format!(
            "{}: each place for a TCP flow is taken: {} silent flows ended for new ones, {} new flows refused",
            self.name.lock().unwrap_or_else(|e| e.into_inner()),
            ended - said.1,
            refused - said.2
        );
        *said = (Some(now), ended, refused);
        Some(line)
    }
}
