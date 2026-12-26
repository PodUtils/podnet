//! The errors of a file of `podnet route`, and of a door or a guest that the
//! control socket adds: each one starts with the path of its key (T-978).

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Read `value` as a `T`. The text of an error is `doors[2].via: CAUSE`; it
/// has no path when the whole value has the wrong type.
pub fn read<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_path_to_error::deserialize(value)
        .map_err(|e| said(&e.path().to_string(), &e.inner().to_string()))
}

fn said(path: &str, cause: &str) -> String {
    // The path of the root is `.`.
    let path = if path == "." { "" } else { path };
    let missing = cause
        .strip_prefix("missing field `")
        .and_then(|rest| rest.strip_suffix('`'));
    match missing {
        Some(key) if path.is_empty() => format!("{key}: the key is missing"),
        Some(key) => format!("{path}.{key}: the key is missing"),
        None if path.is_empty() => cause.to_string(),
        None => format!("{path}: {cause}"),
    }
}
