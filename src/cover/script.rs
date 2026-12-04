//! The load of a cover script (T-728, GitHub #863): the parser is
//! `pod_cover::Script`; this wrapper names the key of each fault and its
//! allowed values. `docs/link.md` ("The cover script") gives the keys, their
//! types and units, and one example that loads.

use std::path::Path;

use pod_cover::script::{MAX_RECORD, MIN_RECORD};
use pod_cover::{Script, ScriptError};

/// The keys of the script: a key, its kind, and the keys of each of its
/// tables (empty for a value).
const KEYS: [(&str, &[&str]); 6] = [
    ("date", &[]),
    ("cover_version", &[]),
    ("seed", &[]),
    ("record_size", &["min", "max", "count"]),
    ("timing", &["micros", "jitter_micros", "count"]),
    ("split", &["min", "max"]),
];

/// Read the script at `path`. An error is one line that names the key.
pub fn load(path: &Path) -> Result<Script, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        // The text of the crate names the path and the cause.
        Err(_) => return Script::load(path).map_err(|e| e.to_string()),
    };
    parse(&text)
}

/// Read a script from its TOML text.
pub fn parse(text: &str) -> Result<Script, String> {
    if let Ok(table) = text.parse::<toml::Table>() {
        unknown_keys(&table)?;
    }
    Script::parse(text).map_err(|e| line(&e))
}

/// The first key of `table` that the script does not have, with the keys
/// that it has. `pod_cover` skips an unknown key, and then names the item
/// that is missing (`split_policy = "none"` gave "no split policy").
fn unknown_keys(table: &toml::Table) -> Result<(), String> {
    let names = |keys: &[&str]| keys.join(", ");
    let top: Vec<&str> = KEYS.iter().map(|(k, _)| *k).collect();
    for (key, value) in table {
        let Some((_, inner)) = KEYS.iter().find(|(k, _)| k == key) else {
            return Err(format!(
                "the key {key} is not a key of a cover script; the keys are {}",
                names(&top)
            ));
        };
        let tables: Vec<&toml::Table> = match value {
            toml::Value::Table(t) => vec![t],
            toml::Value::Array(list) => list.iter().filter_map(|v| v.as_table()).collect(),
            _ => Vec::new(),
        };
        for t in tables {
            if let Some(bad) = t.keys().find(|k| !inner.contains(&k.as_str())) {
                return Err(format!(
                    "the key {key}.{bad} is not a key of {key}; its keys are {}",
                    names(inner)
                ));
            }
        }
    }
    Ok(())
}

/// The line of a fault of `pod_cover`, with the key and its values. The
/// words of `pod-cover` v0.89.0 name the key in backquotes, for example
/// "the `split` policy" and "the `[[record_size]]` bucket"
/// (PodUtils/podcrates@T-1974).
fn line(error: &ScriptError) -> String {
    let split = format!(
        "[split] with min and max, the bytes of one TLS record ({MIN_RECORD} to {MAX_RECORD}, min not above max)"
    );
    let record_size = format!(
        "[[record_size]] tables, each with min and max (the bytes of a record, 1 to {MAX_RECORD}) and count (1 or more)"
    );
    let timing =
        "[[timing]] tables, each with micros (the delay after a record, in microseconds), \
                  jitter_micros (0 to 1000000, default 0) and count (1 or more)";
    match error {
        ScriptError::MissingDate => {
            "no key date: give date = \"YYYY-MM-DD\", the day of the measurement".into()
        }
        ScriptError::MissingCoverVersion => {
            "no key cover_version: give cover_version = \"VERSION\", \
                                             the version of the cover that the measurement read"
                .into()
        }
        ScriptError::MissingSplit => format!("no table split: give {split}"),
        ScriptError::Invalid(why) if why.contains("record-size histogram is empty") => {
            format!("no table record_size: give one or more {record_size}")
        }
        ScriptError::Invalid(why) if why.contains("timing distribution is empty") => {
            format!("no table timing: give one or more {timing}")
        }
        ScriptError::Invalid(why) if why.contains("record_size") => {
            format!("record_size: {why}; give {record_size}")
        }
        ScriptError::Invalid(why) if why.contains("timing") => {
            format!("timing: {why}; give {timing}")
        }
        ScriptError::Invalid(why) if why.contains("`split` policy") => {
            format!("split: {why}; give {split}")
        }
        ScriptError::Invalid(why) if why.contains("date") => {
            format!("date: {why}; give date = \"YYYY-MM-DD\" (2000 to 2100)")
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
