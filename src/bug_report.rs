//! `podnet bug-report` (issue 117): one text with what a report needs, and no
//! secret. It opens no connection unless `--doctor` is given.
//!
//! The text has the version, the document of `podnet status`, the detached
//! instances, the last lines of the log of each instance, and the names of
//! the variables of podnet and of the proxies that are set (not their values).
//! Each line goes through [`scrub`]: the credentials of [`crate::report`],
//! UUIDs (device ids, tunnel ids), tokens (`eyJ...`, `t.` tokens, runs of 32
//! or more hex characters, `Authorization` values) and the
//! names of quick tunnels are replaced.

/// The lines of the log of each instance in the report.
pub const LOG_LINES: usize = 100;

/// Hide the secrets of `line`.
pub fn scrub(line: &str) -> String {
    let line = crate::report::mask(line);
    let mut out = String::with_capacity(line.len());
    for word in split_keep(&line) {
        out.push_str(&scrub_word(word));
    }
    out
}

/// Split into words and the characters between them, all kept.
fn split_keep(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_word = false;
    for (i, c) in text.char_indices() {
        let word_char = c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '+' | '/' | '=');
        if word_char != in_word {
            if i > start {
                out.push(&text[start..i]);
            }
            start = i;
            in_word = word_char;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn is_uuid(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(n, p)| p.len() == *n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn scrub_word(word: &str) -> String {
    if word.contains('-') && word.split(['/', '.', '=']).any(is_uuid) {
        return word
            .split_inclusive(['/', '.', '='])
            .map(|part| {
                let bare = part.trim_end_matches(['/', '.', '=']);
                if is_uuid(bare) {
                    format!("<uuid>{}", &part[bare.len()..])
                } else {
                    part.to_string()
                }
            })
            .collect();
    }
    if word.starts_with("eyJ") && word.len() > 20 {
        return "<token>".into();
    }
    if word.starts_with("t.") && word.len() > 20 {
        return "<token>".into();
    }
    if let Some(i) = word.find(".trycloudflare.com") {
        let host_start = word[..i].rfind('/').map(|j| j + 1).unwrap_or(0);
        if i > host_start {
            return format!("{}<tunnel>{}", &word[..host_start], &word[i..]);
        }
    }
    word.to_string()
}

/// The names of the variables of podnet and of the proxies that are set.
fn variables() -> Vec<String> {
    let mut names: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| {
            k.starts_with("PODNET_")
                || k.to_ascii_uppercase().ends_with("_PROXY")
                || k == "TUNNEL_TOKEN"
                || k == "SSL_CERT_FILE"
                || k == "RUST_LOG"
        })
        .collect();
    names.sort();
    names
}

/// Read the whole file at `path` (a byte that is not UTF-8 becomes U+FFFD),
/// and keep its last `n` lines.
fn tail(path: &str, n: usize) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else {
        return vec![format!("(the log {path} cannot be read)")];
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|l| l.to_string())
        .collect()
}

/// The text of the report. `doctor` is the JSON of `podnet doctor`, when it
/// ran.
pub fn text(doctor: Option<&serde_json::Value>) -> String {
    text_with(doctor, None)
}

/// [`text`] with the dump of each link instance (`--include-link`, T-309):
/// one value for each control socket, from
/// [`crate::link_ctl::dump_all`].
pub fn text_with(doctor: Option<&serde_json::Value>, link: Option<&[serde_json::Value]>) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "podnet bug-report\n\npodnet {} ({})\n\n## status\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        env!("PODNET_BUILD_COMMIT"),
        serde_json::to_string_pretty(&crate::status::document()).unwrap_or_default()
    ));
    out.push_str("\n## variables that are set (no values)\n\n");
    let vars = variables();
    if vars.is_empty() {
        out.push_str("(none)\n");
    }
    for name in vars {
        out.push_str(&format!("{name}\n"));
    }
    out.push_str("\n## detached instances\n\n");
    let entries = crate::instances::list(&crate::instances::lookup_dir());
    if entries.is_empty() {
        out.push_str("(none)\n");
    }
    for e in &entries {
        let r = &e.record;
        out.push_str(&format!(
            "{} {} state={} alive={} restarts={}\n",
            r.name, r.command, r.state, e.alive, r.restarts
        ));
    }
    for e in &entries {
        out.push_str(&format!(
            "\n## the last {LOG_LINES} lines of the log of {}\n\n",
            e.record.name
        ));
        for line in tail(&e.record.log, LOG_LINES) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    if let Some(doctor) = doctor {
        out.push_str("\n## podnet doctor --json\n\n");
        out.push_str(&serde_json::to_string_pretty(doctor).unwrap_or_default());
        out.push('\n');
    }
    if let Some(link) = link {
        out.push_str("\n## podnet link dump (the control socket of each instance)\n\n");
        if link.is_empty() {
            out.push_str("(no link instance runs)\n");
        }
        for dump in link {
            out.push_str(&serde_json::to_string_pretty(dump).unwrap_or_default());
            out.push('\n');
        }
    }
    out.lines().map(scrub).collect::<Vec<_>>().join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_scrubbed() {
        let line = "device 1f2e3d4c-aaaa-bbbb-cccc-0123456789ab url=https://big-red-dog.trycloudflare.com/s/x token eyJhIjoiYWNjb3VudCIsInQiOiJ0dW5uZWwifQ== t.0123456789abcdef0123";
        let out = scrub(line);
        assert!(!out.contains("1f2e3d4c"), "{out}");
        assert!(out.contains("<uuid>"), "{out}");
        assert!(
            out.contains("https://<tunnel>.trycloudflare.com/s/x"),
            "{out}"
        );
        assert!(!out.contains("eyJhIjoi"), "{out}");
        assert!(!out.contains("t.0123456789"), "{out}");
        assert!(out.starts_with("device "), "{out}");
        assert_eq!(
            scrub("plain text: 127.0.0.1:40000"),
            "plain text: 127.0.0.1:40000"
        );
        assert_eq!(
            scrub("/run/1f2e3d4c-aaaa-bbbb-cccc-0123456789ab.json"),
            "/run/<uuid>.json"
        );
    }

    /// T-983: the version line of a podnet keeps its commit, in the report,
    /// in a ready document and in a line of a log. Another run of 40
    /// hexadecimal characters is hidden.
    #[test]
    fn the_commit_of_podnet_is_shown() {
        let commit = "ebcd4424ebcd4424ebcd4424ebcd4424ebcd4424";
        for shown in [
            format!("podnet 0.4.0-beta.31 ({commit})"),
            format!("  \"podnet\": \"0.4.0 ({commit})\","),
        ] {
            assert_eq!(scrub(&shown), shown);
            assert!(crate::report::mask_spans(&shown).is_empty(), "{shown}");
        }
        for hidden in [
            format!("key {commit}"),
            format!("({commit})"),
            format!("the peer ({commit})"),
            format!("4.0 ({commit})"),
            format!("0.4.0 ({commit}"),
            format!("0.4.0 ({commit}00)"),
        ] {
            let out = scrub(&hidden);
            assert!(!out.contains("ebcd4424"), "{out}");
            assert_eq!(crate::report::mask_spans(&hidden).len(), 1, "{hidden}");
        }
    }

    // Issue 459: a byte that is not UTF-8 does not hide the log.
    #[test]
    fn tail_reads_a_log_with_an_invalid_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        std::fs::write(&path, b"one\ntw\xffo\nthree\n").unwrap();
        let out = tail(path.to_str().unwrap(), 2);
        assert_eq!(out, vec!["tw\u{fffd}o".to_string(), "three".to_string()]);
        assert_eq!(tail(path.to_str().unwrap(), 9).len(), 3);
        assert!(tail("/nonexistent/log", 2)[0].contains("cannot be read"));
    }

    #[test]
    fn the_report_has_its_parts() {
        let text = text(None);
        for part in [
            "podnet bug-report",
            "## status",
            "## variables",
            "## detached instances",
        ] {
            assert!(text.contains(part), "{part}");
        }
    }
}
