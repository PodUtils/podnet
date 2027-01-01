//! The tries of an optional network that is not up, and what the log says.
//!
//! The wait after a failure grows from 1 s, and it is 10 s to 15 s at most in
//! the first [`SHORT`] of an outage, then 15 s to 45 s. A try can hang for
//! long on a way that is dead, also when the way works again meanwhile: so a
//! new try starts beside one that has no end after such a wait, [`BESIDE`] at
//! the same time at most, and the first link counts. A registration has no
//! second one beside it: it could make a second device.
//!
//! An outage writes one line at its begin, one at its end, and between them
//! at most one line in [`SUMMARY`] with the count of the tries.

use std::time::Duration;

use futures::stream::{FuturesUnordered, StreamExt as _};
use tokio::time::Instant;

use super::task::{Job, TRY_LIMIT};
use super::words::reason_of;
use super::{State, Try};
use crate::network::{Class, Failure, Link, Stage};

/// The time of an outage with short waits.
pub const SHORT: Duration = Duration::from_secs(600);
/// The least time between two lines about one outage.
pub const SUMMARY: Duration = Duration::from_secs(600);
/// The most tries at the same time.
const BESIDE: usize = 3;

/// One time in which the network is not up.
pub(super) struct Outage {
    since: Instant,
    /// The time of the last line.
    said: Instant,
}

impl Outage {
    pub fn new() -> Outage {
        let now = Instant::now();
        Outage {
            since: now,
            said: now,
        }
    }

    /// A try failed: true when a line about it is due.
    fn line_due(&mut self) -> bool {
        let due = self.said.elapsed() >= SUMMARY;
        if due {
            self.said = Instant::now();
        }
        due
    }
}

/// 10 s to 15 s.
fn cap() -> Duration {
    // The factor of the first backoff is 0.5 to 1.5.
    let part = pod_core::backoff::backoff(1).saturating_sub(Duration::from_millis(500));
    Duration::from_secs(10) + (part * 5).min(Duration::from_secs(5))
}

/// The wait after `failures` failures, `age` after the begin of the outage.
pub(in crate::router) fn wait(failures: u32, age: Duration) -> Duration {
    let time = pod_core::backoff::backoff(failures);
    match age < SHORT {
        true => time.min(cap()),
        false => time,
    }
}

impl Job {
    /// Try until the network gives a link. `None`: it opens on demand, and no flow asks
    /// for it any more.
    pub(super) async fn next_link(
        &mut self,
        first: Option<Try>,
        failures: &mut u32,
    ) -> Option<Link> {
        let mut tries = FuturesUnordered::new();
        tries.push(limited(self.tested(first.unwrap_or_else(|| self.again()))));
        // The count of the tries alone writes no ready file.
        self.optional.trying();
        let mut beside = Instant::now() + cap();
        loop {
            let more = tries.len() < BESIDE;
            tokio::select! {
                () = self.optional.answer_question() => continue,
                Some(done) = tries.next() => match done {
                    Ok(link) => return Some(link),
                    Err(e) => {
                        self.failed(&e);
                        if !tries.is_empty() {
                            continue;
                        }
                        self.pause(failures).await;
                        if self.optional.demand.as_ref().is_some_and(|demand| demand.over()) {
                            return None;
                        }
                    }
                },
                () = tokio::time::sleep_until(beside), if more => {
                    // No new try when no flow asks any more: those that run end, and
                    // the network is idle.
                    let over = self.optional.demand.as_ref().is_some_and(|demand| demand.over());
                    if over || self.control.unsaved(&self.optional.name) {
                        beside = Instant::now() + cap();
                        continue;
                    }
                }
            }
            tries.push(limited(self.tested(self.again())));
            self.optional.trying();
            beside = Instant::now() + cap();
        }
    }

    /// The wait after one more failure; `--reconnect` ends it.
    pub(super) async fn pause(&self, failures: &mut u32) {
        *failures = failures.saturating_add(1);
        let age = self
            .outage
            .as_ref()
            .map_or(Duration::ZERO, |o| o.since.elapsed());
        self.optional.pause(wait(*failures, age)).await;
    }

    /// The next try, as the control socket makes a link for a reconnect.
    fn again(&self) -> Try {
        match self.control.try_of(&self.optional.name) {
            Ok(work) => work,
            Err(e) => Box::pin(std::future::ready(Err(e))),
        }
    }

    /// A try failed: keep the reason, and write a line when the state
    /// changes or when the last line is old.
    fn failed(&mut self, err: &anyhow::Error) {
        let name = self.optional.name.clone();
        let mut reason = reason_of(err, self.control.unsaved(&name));
        let hint = self.hint(&reason);
        reason.push_str(&hint);
        let before = self.optional.reason();
        let starting = self.optional.state() == State::Starting;
        self.optional.down(&reason);
        if before.as_deref() != Some(&reason) {
            self.turned();
        }
        let specs = self.control.spec_texts();
        let mut detail = crate::router::life::fail::clean(&crate::exit::text(err), &specs);
        if !hint.is_empty() {
            detail = format!("{detail} ({reason})");
        }
        let outage = self.outage.get_or_insert_with(Outage::new);
        if starting {
            eprintln!(
                "podnet: route  network {name}  down, new flows take the fallback {}: {detail}",
                self.optional.fallback()
            );
        } else if outage.line_due() {
            eprintln!(
                "podnet: route  network {name}  still down after {} min and {} tries: {detail}",
                outage.since.elapsed().as_secs() / 60,
                self.optional.tries()
            );
        } else {
            tracing::debug!(network = %name, "the network did not come up: {detail}");
        }
    }
}

/// `work` with the limit of one try.
fn limited(work: Try) -> Try {
    Box::pin(async move {
        match tokio::time::timeout(TRY_LIMIT, work).await {
            Ok(done) => done,
            Err(_) => {
                let text = format!("no answer in {} s", TRY_LIMIT.as_secs());
                Err(Failure::new(Stage::Connect, Class::Timeout, text).into())
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The waits of an outage stay short at first.
    #[test]
    fn a_wait_is_capped_for_the_first_ten_minutes() {
        let secs = Duration::from_secs;
        for _ in 0..200 {
            assert!(wait(1, secs(0)) <= Duration::from_millis(1500));
            let early = wait(9, secs(599));
            assert!((secs(10)..=secs(15)).contains(&early), "{early:?}");
            let late = wait(9, secs(600));
            assert!((secs(15)..=secs(45)).contains(&late), "{late:?}");
        }
    }

    /// An hour of failures each 12 s: six lines.
    #[tokio::test(start_paused = true)]
    async fn an_outage_writes_few_lines() {
        let mut outage = Outage::new();
        let mut lines = 0;
        for _ in 0..300 {
            tokio::time::sleep(Duration::from_secs(12)).await;
            lines += u32::from(outage.line_due());
        }
        assert!((5..=6).contains(&lines), "{lines}");
    }
}
