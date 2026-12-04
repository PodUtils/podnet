//! The load of a cover script (T-728, GitHub #863). The parser is
//! `pod_cover::Script`: it refuses an unknown key at each level, and each
//! fault names its key, its allowed values and its units
//! (PodUtils/podcrates@T-1974). `docs/link.md` ("The cover script") gives the
//! keys, their types and units, and one example that loads.

use std::path::Path;

use pod_cover::{Script, ScriptError};

/// Read the script at `path`. An error is one line that names the path.
pub fn load(path: &Path) -> Result<Script, String> {
    Script::load(path).map_err(|e| line(&e, path))
}

/// Read a script from its TOML text.
#[cfg(test)]
fn parse(text: &str) -> Result<Script, String> {
    Script::parse(text).map_err(|e| line(&e, Path::new("cover.toml")))
}

/// The text of `error` on one line, with `path`. The parser of TOML gives
/// the place of the fault on its first line and the fault on its last line;
/// the lines between them show the text of the document with a caret.
fn line(error: &ScriptError, path: &Path) -> String {
    let text = error.to_string();
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let text = match lines.as_slice() {
        [first, .., last] => format!("{first}: {last}"),
        _ => text.trim().to_string(),
    };
    match error {
        // The crate names the path.
        ScriptError::MissingFile(_) | ScriptError::Io { .. } => text,
        _ => match text.strip_prefix("the cover script ") {
            Some(rest) => format!("the cover script {} {rest}", path.display()),
            None => format!("the cover script {}: {text}", path.display()),
        },
    }
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
