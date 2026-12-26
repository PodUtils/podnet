//! `RUST_LOG` of another program. A host can set the variable for a program
//! of its own (`some_server=info,error`), and each child gets it: the level
//! `error` for all other targets then hides the warnings of podnet.

/// The levels, from the quietest.
const LEVELS: [&str; 6] = ["off", "error", "warn", "info", "debug", "trace"];

fn rank(word: &str) -> Option<usize> {
    let word = word.trim().to_ascii_lowercase();
    LEVELS
        .iter()
        .position(|l| *l == word)
        .or_else(|| word.parse().ok().filter(|n| *n < LEVELS.len()))
}

/// The filter of the value of `RUST_LOG`, with `level` as the level of podnet
/// (the default, or that of `-q`, `-v` and `-vv`).
///
/// * A value that names podnet or a crate of it (`pod_*`), and a value of one
///   level for all targets, stay as they are: they are meant for podnet too.
/// * A value that names only targets of other programs keeps its directives,
///   and podnet gets `level`, unless the value gives all targets as much.
pub fn rust_log(value: &str, level: &str) -> String {
    let mut all = 0;
    let mut others = false;
    for directive in value.split(',').map(str::trim).filter(|d| !d.is_empty()) {
        if let Some(n) = rank(directive) {
            all = n;
            continue;
        }
        let target = directive.split(['=', '[']).next().unwrap_or("").trim();
        if target.is_empty() || target.starts_with("podnet") || target.starts_with("pod_") {
            return value.to_string();
        }
        others = true;
    }
    if !others || all >= rank(level).unwrap_or(0) {
        return value.to_string();
    }
    format!("{value},{}", super::log_filter(level))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_for_another_program_does_not_hide_podnet() {
        let platform = "some_server=info,some_cli=info,error";
        for (value, level, ours) in [
            // Only other programs: podnet keeps its level.
            (platform, "info", Some("podnet=info")),
            (platform, "warn", Some("podnet=warn")),
            (platform, "debug", Some("podnet=debug")),
            ("rustls=debug", "info", Some("podnet=info")),
            ("hyper=off, off", "info", Some("podnet=info")),
            ("hyper", "info", Some("podnet=info")),
            // The value gives podnet as much or more.
            ("debug,hyper=info", "info", None),
            ("info,hyper=warn", "info", None),
            // Meant for podnet too.
            ("error", "info", None),
            ("off", "debug", None),
            ("2", "info", None),
            ("podnet=error", "info", None),
            ("some_server=info,podnet=error", "info", None),
            ("pod_tls=debug,error", "info", None),
            ("[span]=debug", "info", None),
            ("", "info", None),
        ] {
            let got = rust_log(value, level);
            match ours {
                None => assert_eq!(got, value),
                Some(own) => {
                    assert!(got.starts_with(value), "{value}: {got}");
                    assert!(got.split(',').any(|d| d == own), "{value}: {got}");
                }
            }
        }
    }
}
