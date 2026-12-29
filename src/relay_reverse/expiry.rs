//! The end of a pair in words: the time that is left, and the warnings of a
//! node and of an operator before the expiry.

use std::time::Duration;

use super::{left_of, Pair};

/// The times before the expiry of a pair at which the node warns, the
/// longest first (podssh).
pub const WARN_BEFORE: [Duration; 3] = [
    Duration::from_secs(24 * 3600),
    Duration::from_secs(6 * 3600),
    Duration::from_secs(3600),
];

/// `5 h 59 min`, `59 min`, or `less than a minute`.
pub fn left_words(left: Duration) -> String {
    let minutes = left.as_secs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "less than a minute".to_string(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// The part of [`WARN_BEFORE`] that `left` is in: the index of the shortest
/// time that is not shorter than `left`; none more than 24 h before.
fn band(left: Duration) -> Option<usize> {
    WARN_BEFORE.iter().rposition(|before| *before >= left)
}

/// The warning for `pair` with `left` time. `follow`: the node takes the
/// next stored pair at the expiry.
pub fn expiry_line(pair: &Pair, left: Duration, follow: bool) -> String {
    expiry_words(&pair.name, pair.expires, left, follow)
}

fn expiry_words(name: &str, expires: u64, left: Duration, follow: bool) -> String {
    let when = format!(
        "the pair {name} expires in {}, at {}",
        left_words(left),
        pod_core::clock::utc_minutes(expires / 1000)
    );
    if follow {
        format!("{when}; make the next pair now (podnet relay pair): this node takes it at the expiry, and its operators need its name and connect token")
    } else {
        format!("{when}; the next pair needs podnet relay pair and a new start of the node (a node with no pair name takes the next pair at the expiry)")
    }
}

/// Warn for the pair `name` at each part of [`WARN_BEFORE`] once; the first
/// at once when the node starts within it. Ends at the expiry.
pub(super) async fn warn_expiry(name: String, expires: u64, follow: bool) {
    warn_expiry_with(expires, |left| expiry_words(&name, expires, left, follow)).await
}

/// Warn `words` of the time that is left at each part of [`WARN_BEFORE`]
/// once, before `expires`; the first at once within a part.
pub(crate) async fn warn_expiry_with(expires: u64, words: impl Fn(Duration) -> String) {
    let mut said: Option<usize> = None;
    loop {
        let left = left_of(expires);
        if left.is_zero() {
            return;
        }
        if let Some(part) = band(left) {
            if said.is_none_or(|before| part > before) {
                tracing::warn!("{}", words(left));
                said = Some(part);
            }
        }
        // Look again at the next time of WARN_BEFORE, at most each 10 min
        // (the clock of the host can jump).
        let edge = WARN_BEFORE
            .iter()
            .find(|before| **before < left)
            .map(|before| left - *before);
        let wait = edge
            .unwrap_or(Duration::from_secs(600))
            .min(Duration::from_secs(600))
            .max(Duration::from_secs(1));
        tokio::time::sleep(wait.min(left)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::super::pairfile;
    use super::*;

    #[test]
    fn the_expiry_words_and_parts() {
        assert_eq!(left_words(Duration::from_secs(30)), "less than a minute");
        assert_eq!(left_words(Duration::from_secs(59 * 60 + 59)), "59 min");
        assert_eq!(left_words(Duration::from_secs(6 * 3600)), "6 h");
        assert_eq!(
            left_words(Duration::from_secs(5 * 3600 + 59 * 60)),
            "5 h 59 min"
        );
        assert_eq!(band(Duration::from_secs(25 * 3600)), None);
        assert_eq!(band(Duration::from_secs(24 * 3600)), Some(0));
        assert_eq!(band(Duration::from_secs(7 * 3600)), Some(0));
        assert_eq!(band(Duration::from_secs(6 * 3600)), Some(1));
        assert_eq!(band(Duration::from_secs(59 * 60)), Some(2));
        let dir = tempfile::tempdir().unwrap();
        let pair = pairfile::tests::written(dir.path(), "abc", 0);
        let line = expiry_line(&pair, Duration::from_secs(3600), true);
        assert!(
            line.contains("the pair abc expires in 1 h, at 1970-01-01 00:00 UTC"),
            "{line}"
        );
        assert!(line.contains("takes it at the expiry"), "{line}");
        let line = expiry_line(&pair, Duration::from_secs(3600), false);
        assert!(line.contains("a new start of the node"), "{line}");
    }
}
