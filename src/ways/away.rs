//! The ways of a host that lost the last race.
//!
//! `ssh` starts one operator for each login, and a new process knows nothing of
//! its ways: while the relay is silent, each login would wait for the head start
//! of the relay before it asks DERP. So an operator keeps the names of the ways
//! that did not answer, and the next one starts the way behind them at the same
//! time. The order of the ways stays, so a relay that is back carries the session
//! at once.

use pod_relay::cache::Cache;
use serde::{Deserialize, Serialize};

/// How long a note counts.
const COUNTS_MS: i64 = 10 * 60 * 1000;

#[derive(Serialize, Deserialize)]
struct Note {
    at_ms: i64,
    away: Vec<String>,
}

/// The note of one host in the state directory. With no directory there is none,
/// and each operator starts as the first one does.
pub(super) struct Away {
    cache: Cache,
    file: String,
    /// The ways that an operator saw away.
    known: Vec<String>,
}

impl Away {
    /// The note of the host `name` in `cache`.
    pub(super) fn of(cache: Cache, name: &str) -> Away {
        Away::at(cache, name, now_ms())
    }

    fn at(cache: Cache, name: &str, now_ms: i64) -> Away {
        let file = format!("ways-away-{}.json", pod_core::files::exact_name(name));
        let note = cache
            .load_file(&file)
            .and_then(|text| serde_json::from_str::<Note>(&text).ok())
            .filter(|note| (0..COUNTS_MS).contains(&now_ms.saturating_sub(note.at_ms)));
        let known = note.map(|note| note.away).unwrap_or_default();
        Away { cache, file, known }
    }

    pub(super) fn known(&self) -> &[String] {
        &self.known
    }

    /// The way `won` carries the session. `order` has the ways in their order:
    /// each one before `won` had its time and did not answer. A known way that lost
    /// again had no head start: its note keeps its time, so that the way gets the
    /// whole chance again when the note is over. A failure to write is no failure of
    /// the session.
    pub(super) fn learn(&self, order: &[String], won: &str) {
        self.learn_at(order, won, now_ms());
    }

    fn learn_at(&self, order: &[String], won: &str, now_ms: i64) {
        let away: Vec<String> = order.iter().take_while(|id| *id != won).cloned().collect();
        if away.is_empty() {
            // The usual login writes nothing.
            if !self.known.is_empty() {
                pod_relay::cache::remove_named_from(self.cache.dirs(), &self.file);
            }
            return;
        }
        if away.iter().all(|id| self.known.contains(id)) {
            return;
        }
        let note = Note {
            at_ms: now_ms,
            away,
        };
        if let Ok(body) = serde_json::to_vec(&note) {
            let _ = self.cache.store_file(&self.file, &body);
        }
    }
}

fn now_ms() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A way that did not answer is known for a time, and not after it won.
    #[test]
    fn a_way_that_did_not_answer_is_known_until_it_wins() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::in_dirs(vec![dir.path().to_path_buf()]);
        let order = ["relay".to_string(), "derp".to_string()];
        let known = |at| Away::at(cache.clone(), "h", at).known().to_vec();
        let learn = |won, at| Away::at(cache.clone(), "h", at).learn_at(&order, won, at);

        learn("relay", 5);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        learn("derp", 5);
        assert_eq!(known(6), ["relay"]);
        assert!(Away::at(cache.clone(), "other", 6).known().is_empty());
        // It lost again with no head start: the note is not younger for it.
        learn("derp", COUNTS_MS - 1);
        // The end of its time, and a clock that went back.
        assert!(known(5 + COUNTS_MS).is_empty());
        assert!(known(4).is_empty());
        learn("relay", 7);
        assert!(known(8).is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        // No directory: no note, and no error.
        Away::of(Cache::none(), "h").learn(&order, "derp");
    }
}
