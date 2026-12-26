//! When the task of an optional network checks a network that is up. A check
//! costs a request at the far end, so bytes that arrive take its place:
//!
//! * a flow that spoke (a dial, a write) and heard nothing for [`SILENCE`]
//!   asks for a check;
//! * a stream that arrived for [`STREAM`] or longer and stopped while flows
//!   are open asks for one check;
//! * else one check runs each [`QUIET`], also with traffic: only a check sees
//!   a wrong egress.
//!
//! Two checks that pass are [`super::CHECK_EVERY`] apart or more.

use std::time::Duration;

use tokio::time::Instant;

/// The time between two checks when nothing asks for one.
pub const QUIET: Duration = Duration::from_secs(300);
/// The time with no byte after a flow spoke.
const SILENCE: Duration = Duration::from_secs(3);
/// The time of a stream whose stop asks for a check.
const STREAM: Duration = Duration::from_secs(5);

/// What the flows of a network did up to the last look.
pub(super) struct Pace {
    heard: u64,
    spoke: u64,
    /// The first look after which a flow spoke with no byte since.
    asked: Option<Instant>,
    /// The stream that arrives: its first and its last look with bytes.
    stream: Option<(Instant, Instant)>,
}

impl Pace {
    pub fn new(heard: u64, spoke: u64) -> Pace {
        Pace {
            heard,
            spoke,
            asked: None,
            stream: None,
        }
    }

    /// One look at the counts of the flows, of which `open` are open. True:
    /// something asks for a check.
    pub fn look(&mut self, now: Instant, heard: u64, spoke: u64, open: usize) -> bool {
        let hears = heard != self.heard;
        let speaks = spoke != self.spoke;
        (self.heard, self.spoke) = (heard, spoke);
        if hears {
            self.asked = None;
            let first = match self.stream {
                Some((first, last)) if now - last < SILENCE => first,
                _ => now,
            };
            self.stream = Some((first, now));
            return false;
        }
        if speaks {
            self.asked.get_or_insert(now);
        }
        let silent = self.asked.is_some_and(|at| now - at >= SILENCE);
        let stopped = open > 0
            && self
                .stream
                .is_some_and(|(first, last)| last - first >= STREAM && now - last >= SILENCE);
        silent || stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each row: the counts of each second (heard, spoke), the open flows,
    /// and the second of the first look that asks for a check.
    #[tokio::test(start_paused = true)]
    async fn silence_asks_for_a_check_and_bytes_do_not() {
        let answered = |n: u64| (n, n);
        type Row = (&'static str, fn(u64) -> (u64, u64), usize, Option<u64>);
        let rows: [Row; 6] = [
            ("idle", |_| (0, 0), 3, None),
            ("answers", answered, 1, None),
            ("a keepalive with its answer", |n| (n / 25, n / 25), 1, None),
            ("a write with no answer", |n| (0, n.min(1)), 1, Some(4)),
            ("a stream that stops", |n| (n.min(10), 0), 1, Some(13)),
            ("a download that ended", |n| (n.min(10), 0), 0, None),
        ];
        for (what, counts, open, want) in rows {
            let mut pace = Pace::new(0, 0);
            let start = Instant::now();
            let mut asked = None;
            for n in 1..=100 {
                let (heard, spoke) = counts(n);
                let now = start + Duration::from_secs(n);
                if pace.look(now, heard, spoke, open) {
                    asked = Some(n);
                    break;
                }
            }
            assert_eq!(asked, want, "{what}");
        }
    }
}
