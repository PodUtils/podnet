//! The part `relay` of `podnet status` (T-683): the time that is left of
//! each relay token in the cache of `pod-relay` and of each stored pair. It
//! reads only the files of the state directory that exist, makes no
//! directory and never shows a token: the tokens are read through
//! `pod_relay::cache::Cache::peek_all`, which never reads the token field.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pod_relay::cache::Cache;
use serde_json::{json, Value};

/// The time left under which a token or a pair is `expiring`: `pod-relay`
/// mints a new token before that, and does not send a cached one.
pub const EXPIRING: Duration = Duration::from_millis(pod_relay::cache::MIN_REMAINING_MS as u64);

/// The part `relay` of the status of this host.
pub(super) fn part() -> Value {
    let given = std::env::var(crate::ws_relay::TOKEN_VARIABLE).is_ok_and(|t| !t.trim().is_empty());
    let Some(candidates) = crate::state::candidates(&|k| std::env::var_os(k)) else {
        return json!({
            "token_variable": given,
            "tokens": [],
            "pairs": [],
            "reason": "PODNET_STATE_DIR=none",
        });
    };
    let dirs: Vec<PathBuf> = candidates
        .into_iter()
        .map(|(_, dir)| dir)
        .filter(|dir| dir.is_dir())
        .collect();
    let mut doc = part_in(&dirs, now_ms());
    doc["token_variable"] = json!(given);
    doc
}

/// [`part`] over the state directories `dirs`, at `now_ms`: each cached
/// token (T-749; a key comes once, from the first directory that has a
/// file that the cache reads) and each stored pair.
fn part_in(dirs: &[PathBuf], now_ms: i64) -> Value {
    let cache = Cache::in_dirs(dirs.to_vec());
    let tokens: Vec<Value> = cache
        .peek_all()
        .into_iter()
        .map(|(key, peek)| {
            // `minted_by`: the relay that minted the token (`host` or
            // `host:port`), not a time (T-773).
            let mut doc = json!({ "deployment": key, "minted_by": peek.minted_by });
            add_lifetime(&mut doc, peek.expires_ms, now_ms);
            doc
        })
        .collect();
    // `podnet relay pair` keeps its pairs in `relay` of the state directory.
    let dirs: Vec<PathBuf> = dirs
        .iter()
        .map(|dir| dir.join("relay"))
        .filter(|dir| dir.is_dir())
        .collect();
    let store = Cache::in_dirs(dirs.clone());
    let mut labels = pod_relay::pair::labels(&store);
    for dir in &dirs {
        labels.extend(crate::relay_reverse::plain_names(dir));
    }
    labels.sort();
    labels.dedup();
    // The file of the ways beside a pair file is no pair of its own.
    let ways_of = |label: &str| {
        let pair = label.strip_suffix(".ways")?;
        labels.iter().any(|label| label == pair).then_some(())
    };
    let pairs: Vec<Value> = labels
        .iter()
        .filter(|label| ways_of(label).is_none())
        .map(|label| match label.strip_suffix(".ways") {
            // A host with DERP alone has no pair, and no end.
            Some(name) => json!({ "name": name, "relay": null, "layered": true }),
            None => {
                let files: Vec<PathBuf> = dirs
                    .iter()
                    .filter_map(|dir| crate::relay_reverse::file_in(dir, label).ok())
                    .collect();
                let mut doc = pair_of(&store, label, &files, now_ms);
                let stopped = |file: &PathBuf| {
                    let ways = crate::relay_reverse::ways_file::NodeWays::of(file);
                    ways.is_ok_and(|ways| ways.is_some_and(|ways| ways.is_stopped()))
                };
                if files.iter().any(stopped) {
                    doc["state"] = "stopped".into();
                }
                doc
            }
        })
        .collect();
    json!({ "tokens": tokens, "pairs": pairs })
}

/// The stored pair `label`, else the one of the first of `files` that reads as a pair.
fn pair_of(store: &Cache, label: &str, files: &[PathBuf], now_ms: i64) -> Value {
    let plain = || {
        let mut read = files
            .iter()
            .filter_map(|file| pod_relay::pair::read_file(file).ok());
        read.next()
    };
    match pod_relay::pair::load(store, label).map(|pair| pair.or_else(plain)) {
        Ok(Some(pair)) => {
            let mut doc = json!({
                "name": pair.name,
                "relay": pair.relay.name(),
                "layered": pair.layered,
            });
            add_lifetime(&mut doc, pair.expires_ms, now_ms);
            doc
        }
        Ok(None) => json!({ "name": label, "error": "the pair file is gone or not private" }),
        Err(err) => json!({ "name": label, "error": err.to_string() }),
    }
}

/// Add `expires` (ms since the epoch), `expires_in` (s, 0 after the
/// expiry), `left` (words) and `state` to `doc`.
fn add_lifetime(doc: &mut Value, expires_ms: i64, now_ms: i64) {
    let left_ms = expires_ms.saturating_sub(now_ms);
    let left = Duration::from_millis(u64::try_from(left_ms).unwrap_or(0));
    let (state, words) = lifetime(left_ms);
    doc["expires"] = json!(expires_ms);
    doc["expires_in"] = json!(left.as_secs());
    doc["left"] = json!(words);
    doc["state"] = json!(state);
}

/// The state and the words of a lifetime with `left_ms` left: `expired` at
/// or past the expiry, `expiring` under [`EXPIRING`], else `valid`.
fn lifetime(left_ms: i64) -> (&'static str, String) {
    let Ok(left) = u64::try_from(left_ms) else {
        return ("expired", "expired".into());
    };
    let left = Duration::from_millis(left);
    let words = crate::relay_reverse::left_words(left);
    match left {
        Duration::ZERO => ("expired", "expired".into()),
        left if left < EXPIRING => ("expiring", words),
        _ => ("valid", words),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-683: the words and the state of each band of a lifetime. Rows:
    /// (the time that is left in ms, the state, the words).
    #[test]
    fn a_lifetime_has_its_state_and_its_words() {
        let rows: &[(i64, &str, &str)] = &[
            (72 * 3_600_000, "valid", "72 h"),
            (3_600_000 + 5 * 60_000 + 999, "valid", "1 h 5 min"),
            (10 * 60_000, "valid", "10 min"),
            (10 * 60_000 - 1, "expiring", "9 min"),
            (59_999, "expiring", "less than a minute"),
            (1, "expiring", "less than a minute"),
            (0, "expired", "expired"),
            (-1, "expired", "expired"),
            (i64::MIN, "expired", "expired"),
        ];
        for (left_ms, state, words) in rows {
            assert_eq!(lifetime(*left_ms), (*state, words.to_string()), "{left_ms}");
        }
    }

    /// T-683, T-749: the part lists each cached token (also of a deployment
    /// that this process does not use; a key once, from the first directory)
    /// and each stored pair with its time left, and never a token. A file
    /// that is not private, or not a pair, is passed over or named with its
    /// error.
    #[test]
    fn the_relay_part_shows_the_time_left_and_no_token() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        pod_relay::cache::private_dir(&state).unwrap();
        let now = 1_800_000_000_000_i64;
        let cache = Cache::in_dirs(vec![state.clone()]);
        let key = pod_relay::default_relay_host().to_string();
        cache
            .store_noted(&key, "testonly-relay-token-1", now + 5 * 60_000, &key)
            .unwrap();
        // A deployment that no setting of this process names.
        cache
            .store_noted(
                "other.example",
                "testonly-relay-token-2",
                now + 3_600_000,
                "other.example",
            )
            .unwrap();
        // The same key in a second directory: the first directory wins.
        let second = dir.path().join("second");
        pod_relay::cache::private_dir(&second).unwrap();
        Cache::in_dirs(vec![second.clone()])
            .store_noted(&key, "testonly-relay-token-3", now + 7 * 3_600_000, &key)
            .unwrap();
        // A token file of mode 0644 is passed over.
        let open = pod_relay::cache::file_name("open.example");
        std::fs::write(
            state.join(&open),
            br#"{"token":"testonly-relay-token-4","expires":1900000000000}"#,
        )
        .unwrap();
        std::fs::set_permissions(state.join(&open), std::fs::Permissions::from_mode(0o644))
            .unwrap();
        let pairs = state.join("relay");
        let pair = |name: &str, expires: i64, sign: &str| {
            format!(
                r#"{{"relay":"relay.example","name":"{name}","node_token":"testonly-node","connect_token":"testonly-connect","stop_token":"testonly-stop","expires":{expires}{sign}}}"#
            )
        };
        let store = Cache::in_dirs(vec![pairs.clone()]);
        store
            .store_file(
                "pair-long.json",
                pair("long", now + 2 * 3_600_000, r#","layered":true"#).as_bytes(),
            )
            .unwrap();
        store
            .store_file("pair-gone.json", pair("gone", now - 1, "").as_bytes())
            .unwrap();
        store.store_file("pair-bad.json", b"not a pair").unwrap();
        store.store_file("pair-long.ways.json", b"{}").unwrap();
        // A user wrote these: a pair, a second file of a pair, and no pair.
        for (name, left) in [("plain", 3_600_000), ("long", 60_000), ("other", 9)] {
            let named = if name == "other" { "plain" } else { name };
            let text = pair(named, now + left, "");
            store
                .store_file(&format!("{name}.json"), text.as_bytes())
                .unwrap();
        }
        std::fs::write(pairs.join("pair-open.json"), pair("open", now, "")).unwrap();
        std::fs::set_permissions(
            pairs.join("pair-open.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();

        let doc = part_in(&[state.clone(), dir.path().join("missing"), second], now);
        let text = doc.to_string();
        assert!(!text.contains("testonly"), "a token is shown: {text}");
        let tokens = doc["tokens"].as_array().unwrap();
        let mut got: Vec<(&str, &str)> = tokens
            .iter()
            .map(|t| {
                (
                    t["deployment"].as_str().unwrap(),
                    t["left"].as_str().unwrap(),
                )
            })
            .collect();
        got.sort();
        let mut want = vec![(key.as_str(), "5 min"), ("other.example", "1 h")];
        want.sort();
        assert_eq!(got, want, "{text}");
        let token = tokens
            .iter()
            .find(|t| t["deployment"] == key.as_str())
            .unwrap();
        assert_eq!(
            (&token["state"], &token["left"], &token["expires_in"]),
            (&json!("expiring"), &json!("5 min"), &json!(300))
        );
        // T-773: the relay that minted each token is `minted_by`; no key
        // holds a host name in the place of a time.
        for token in tokens {
            assert_eq!(token["minted_by"], token["deployment"], "{text}");
            assert!(token.get("minted_at").is_none(), "{text}");
        }
        let pairs = doc["pairs"].as_array().unwrap();
        let names: Vec<&str> = pairs.iter().map(|p| p["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            ["bad", "gone", "long", "plain"],
            "the file of mode 0644 is passed over: {text}"
        );
        assert!(
            pairs[0]["error"]
                .as_str()
                .unwrap()
                .contains("does not parse as a pair"),
            "{text}"
        );
        assert_eq!(
            (&pairs[1]["state"], &pairs[1]["expires_in"]),
            (&json!("expired"), &json!(0))
        );
        assert_eq!(
            (&pairs[2]["state"], &pairs[2]["left"]),
            (&json!("valid"), &json!("2 h"))
        );
        assert_eq!(pairs[2]["relay"], "relay.example");
        assert_eq!(
            (&pairs[3]["state"], &pairs[3]["left"]),
            (&json!("valid"), &json!("1 h"))
        );
        // What each pair states about the resumable layer; null: nothing.
        assert_eq!(pairs[2]["layered"], json!(true), "{text}");
        assert!(pairs[1]["layered"].is_null(), "{text}");

        let empty = part_in(&[], now);
        assert_eq!(empty, json!({ "tokens": [], "pairs": [] }));
    }
}
