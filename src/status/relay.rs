//! The part `relay` of `podnet status` (T-683): the time that is left of
//! each relay token in the cache of `pod-relay` and of each stored pair. It
//! reads only the files of the state directory that exist, makes no
//! directory and never shows a token: a token is read through
//! `pod_relay::cache::Cache::peek`, which never reads the token field.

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
    let mut doc = part_in(&dirs, &deployments(), now_ms());
    doc["token_variable"] = json!(given);
    doc
}

/// The keys of the token cache that this process uses: the deployment of
/// the default relay, and the deployment of each host of `PODNET_RELAY`.
fn deployments() -> Vec<String> {
    let default = pod_relay::Relay {
        host: pod_relay::default_relay_host().to_string(),
        port: 443,
    };
    let mut keys = vec![pod_relay::token::token_key(&default)];
    let named = std::env::var(crate::ws_relay::RELAY_VARIABLE).unwrap_or_default();
    for relay in pod_relay::relay::parse_relay_list(&named).unwrap_or_default() {
        let key = pod_relay::token::token_key(&relay);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// [`part`] over the state directories `dirs`, for the token keys `keys`,
/// at `now_ms`.
fn part_in(dirs: &[PathBuf], keys: &[String], now_ms: i64) -> Value {
    let cache = Cache::in_dirs(dirs.to_vec());
    let tokens: Vec<Value> = keys
        .iter()
        .filter_map(|key| {
            let peek = cache.peek(key)?;
            let mut doc = json!({ "deployment": key, "minted_at": peek.minted_at });
            add_lifetime(&mut doc, peek.expires_ms, now_ms);
            Some(doc)
        })
        .collect();
    // `podnet relay pair` keeps its pairs in `relay` of the state directory.
    let store = Cache::in_dirs(
        dirs.iter()
            .map(|dir| dir.join("relay"))
            .filter(|dir| dir.is_dir())
            .collect(),
    );
    let pairs: Vec<Value> = pod_relay::pair::labels(&store)
        .into_iter()
        .map(|label| match pod_relay::pair::load(&store, &label) {
            Ok(Some(pair)) => {
                let mut doc = json!({ "name": pair.name, "relay": pair.relay.name() });
                add_lifetime(&mut doc, pair.expires_ms, now_ms);
                doc
            }
            Ok(None) => json!({ "name": label, "error": "the pair file is gone or not private" }),
            Err(err) => json!({ "name": label, "error": err.to_string() }),
        })
        .collect();
    json!({ "tokens": tokens, "pairs": pairs })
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

    /// T-683: the part lists the cached token of each deployment and each
    /// stored pair with its time left, and never a token. A file that is
    /// not private, or not a pair, is passed over or named with its error.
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
        let pairs = state.join("relay");
        let pair = |name: &str, expires: i64| {
            format!(
                r#"{{"relay":"relay.example","name":"{name}","node_token":"testonly-node","connect_token":"testonly-connect","stop_token":"testonly-stop","expires":{expires}}}"#
            )
        };
        let store = Cache::in_dirs(vec![pairs.clone()]);
        store
            .store_file(
                "pair-long.json",
                pair("long", now + 2 * 3_600_000).as_bytes(),
            )
            .unwrap();
        store
            .store_file("pair-gone.json", pair("gone", now - 1).as_bytes())
            .unwrap();
        store.store_file("pair-bad.json", b"not a pair").unwrap();
        std::fs::write(pairs.join("pair-open.json"), pair("open", now)).unwrap();
        std::fs::set_permissions(
            pairs.join("pair-open.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();

        let keys = vec![key.clone(), "other.example".to_string()];
        let doc = part_in(&[state.clone(), dir.path().join("missing")], &keys, now);
        let text = doc.to_string();
        assert!(!text.contains("testonly"), "a token is shown: {text}");
        assert_eq!(doc["tokens"].as_array().unwrap().len(), 1, "{text}");
        let token = &doc["tokens"][0];
        assert_eq!(token["deployment"], key.as_str());
        assert_eq!(
            (&token["state"], &token["left"], &token["expires_in"]),
            (&json!("expiring"), &json!("5 min"), &json!(300))
        );
        let pairs = doc["pairs"].as_array().unwrap();
        let names: Vec<&str> = pairs.iter().map(|p| p["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            ["bad", "gone", "long"],
            "the file of mode 0644 is passed over: {text}"
        );
        assert!(
            pairs[0]["error"].as_str().unwrap().contains("not readable"),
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

        let empty = part_in(&[], &keys, now);
        assert_eq!(empty, json!({ "tokens": [], "pairs": [] }));
    }
}
