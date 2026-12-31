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

pub(super) fn read_file<T: DeserializeOwned>(value: Value, text: &str) -> Result<T, String> {
    let input = text.trim_start_matches('\u{feff}');
    if input.trim_start().starts_with('{') {
        let mut parser = serde_json::Deserializer::from_str(input);
        return serde_path_to_error::deserialize(&mut parser).map_err(|error| {
            let source = error.inner();
            let line = source.line();
            let suffix = format!(" at line {line} column {}", source.column());
            let full = source.to_string();
            let message = file_message(error.path(), full.strip_suffix(&suffix).unwrap_or(&full));
            format!("{message} (line {line})")
        });
    }
    serde_path_to_error::deserialize(value).map_err(|error| {
        let line = source_line(text, error.path());
        let message = file_message(error.path(), &error.inner().to_string());
        format!("{message} (line {line})")
    })
}

fn file_message(path: &serde_path_to_error::Path, cause: &str) -> String {
    let expected = cause.rsplit_once(", expected ").map(|(_, kind)| kind);
    let kind = match expected {
        Some("u8" | "u16" | "u32" | "u64" | "usize") => "a nonnegative whole number",
        Some("a boolean") => "true or false",
        Some("a string") => "text",
        Some("a sequence") => "a list",
        Some("a map") => "a mapping",
        Some(name) if name.starts_with("struct ") => "a mapping",
        _ => return said(&path.to_string(), cause),
    };
    let key = path.to_string();
    let key = if key == "." { "router" } else { &key };
    format!("{key}: invalid type. Give {kind}")
}

/// The YAML subset has one complete scalar per line. Find the first prefix
/// with this path. For a missing field serde gives the path of its parent.
/// Only a file that failed its type check needs these reads.
fn source_line(text: &str, path: &serde_path_to_error::Path) -> usize {
    use serde_path_to_error::Segment;

    let mut pointer = String::new();
    for segment in path {
        let key = match segment {
            Segment::Map { key } => key.replace('~', "~0").replace('/', "~1"),
            Segment::Seq { index } => index.to_string(),
            _ => break,
        };
        pointer.push('/');
        pointer.push_str(&key);
    }
    if pointer.is_empty() {
        for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let mut words = line.split_whitespace();
            let Some(first) = words.next() else { continue };
            if first.starts_with('#') {
                continue;
            }
            if matches!(first, "---" | "...")
                && line.starts_with(first)
                && words.next().is_none_or(|word| word.starts_with('#'))
            {
                continue;
            }
            return index + 1;
        }
        return 1;
    }
    let ends: Vec<_> = text
        .match_indices('\n')
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect();
    let first = ends.partition_point(|&end| {
        !podnet_core::yaml::parse(&text[..end]).is_ok_and(|value| value.pointer(&pointer).is_some())
    });
    first.min(ends.len() - 1) + 1
}
