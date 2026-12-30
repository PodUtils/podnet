//! The report of a failure, for the program in `PODNET_ERROR_PROGRAM`.
//!
//! When podnet fails (an exit code that is not 0), it starts that program by its
//! name, with no shell and no arguments, and writes one JSON object and a line
//! break to its stdin:
//!
//! `schema` (1), `podnet` (the version and the commit), `os`, `arch`, `command`
//! (for example `tunnel` or `warp run`, or null), `exit`, `error` (the error
//! chain) and `messages` (the last [`KEEP`] log lines, each at most
//! [`LINE_MAX`] bytes).
//!
//! * The program gets the environment of podnet without `PODNET_ERROR_PROGRAM`,
//!   so that a podnet that it runs starts no program of its own. Its stdout and
//!   stderr go to the stderr of podnet. After 30 s podnet stops it. Its status
//!   does not change the exit code of podnet.
//! * The report holds no credential: each line goes through [`mask`], which
//!   hides the user and the password of each URL, the value of each proxy
//!   variable with a user part, and the values that [`hide`] names (a tunnel
//!   token).

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The number of log lines that the report keeps.
pub const KEEP: usize = 64;
/// The longest line of the report, in bytes.
pub const LINE_MAX: usize = 2048;
/// The variable that names the program.
pub const PROGRAM_VARIABLE: &str = "PODNET_ERROR_PROGRAM";
/// The longest time that the program may run.
pub const PROGRAM_TIMEOUT: Duration = Duration::from_secs(30);

fn lines() -> &'static Mutex<VecDeque<String>> {
    static LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
    LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(KEEP)))
}

fn secrets() -> &'static Mutex<Vec<String>> {
    static SECRETS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    SECRETS.get_or_init(|| Mutex::new(Vec::new()))
}

/// The words of a key whose value is a secret.
pub const SECRET_KEYS: [&str; 10] = [
    "token",
    "key",
    "secret",
    "password",
    "passwd",
    "pass",
    "auth",
    "sig",
    "signature",
    "credential",
];

/// Hide `value` (for example a tunnel token) in each line of the report. A
/// value that is the name of a key ([`SECRET_KEYS`]) stays: the lines of
/// podnet hold that word, and a hidden word would tell the value.
pub fn hide(value: &str) {
    let name = SECRET_KEYS.iter().any(|k| value.eq_ignore_ascii_case(k));
    let mut secrets = secrets().lock().unwrap_or_else(|e| e.into_inner());
    // A network that is down is read again at each try (T-989).
    if value.len() >= 4 && !name && !secrets.iter().any(|known| known == value) {
        secrets.push(value.to_string());
    }
}

/// Remove the ANSI escape sequences of `text`.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c.is_control() && c != '\t' {
            continue;
        }
        out.push(c);
    }
    out
}

/// Remove the control characters of `text` that a terminal acts on: each
/// escape sequence (ESC and what follows it), BEL, CR, the other C0 and C1
/// controls and DEL. Tab and line feed stay. Text from a peer (an edge
/// error, an HTTP body, a proxy reply) goes through this function before it
/// reaches a terminal.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                // CSI: ESC [ parameters final-byte.
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: ESC ] text, ended by BEL or ESC \.
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                // Another escape: ESC and one character.
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if c == '\t' || c == '\n' || !(c.is_control()) {
            out.push(c);
        }
    }
    out
}

mod filter;
pub use filter::rust_log;
mod marked;
mod spans;
pub use spans::{each_place, mask_spans};

/// Each value that [`mask`] hides whole, longest first: each value given
/// to [`hide`], and the value of each proxy variable that has a user part.
pub fn hidden_values() -> Vec<String> {
    let mut values: Vec<String> = secrets().lock().unwrap_or_else(|e| e.into_inner()).clone();
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        // A value with no user part holds no secret, and a message that
        // names the proxy helps; a value with one is hidden whole.
        if let Ok(v) = std::env::var(key) {
            if v.len() >= 4 && v.contains('@') {
                values.push(v);
            }
        }
    }
    values.sort_by_key(|v| std::cmp::Reverse(v.len()));
    values
}

/// Hide the credentials in `line`: `user:pass@` of each URL, the value of
/// each proxy variable that has a user part, each value given to
/// [`hide`], the value of an `Authorization:` or `Proxy-Authorization:`
/// header (the scheme word stays), the word after `Bearer`, each run of 32
/// or more hexadecimal characters (issue 267), and the connect token after a
/// mark of the resumable layer (`layer1+`).
pub fn mask(line: &str) -> String {
    let mut out = line.to_string();
    for v in hidden_values() {
        out = out.replace(&v, "<hidden>");
    }
    // scheme://user:pass@host -> scheme://<hidden>@host
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        result.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || c == '/' || c == '"' || c == '\'')
            .unwrap_or(tail.len());
        let authority = &tail[..end];
        match authority.rfind('@') {
            Some(at) if !placeholder(&authority[..at], &authority[at + 1..]) => {
                result.push_str("<hidden>");
                result.push_str(&authority[at..]);
            }
            _ => result.push_str(authority),
        }
        rest = &tail[end..];
    }
    result.push_str(rest);
    marked::hide_marked(&hide_hex(&hide_bearer(&hide_authorization(&result))))
}

/// True for the placeholder of a help text, `[USER@]` or `[USER:PASS@]`
/// (GitHub #834): `[`, capital letters, `_` and `:`, then `@]`. The user
/// part of a URL cannot hold `[` (RFC 3986, 3.2.1), so a credential does
/// not have this form.
fn placeholder(user: &str, after: &str) -> bool {
    let word = user.strip_prefix('[').unwrap_or_default();
    after.starts_with(']')
        && !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b == b'_' || b == b':')
}

const HIDDEN: &str = "<hidden>";

/// `Authorization: Basic abc` -> `Authorization: Basic <hidden>`, to the
/// end of the line. `Proxy-Authorization` has the same suffix.
fn hide_authorization(line: &str) -> String {
    const KEY: &str = "authorization:";
    let lower = line.to_ascii_lowercase();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(KEY) {
        let value_start = at + i + KEY.len();
        out.push_str(&line[at..value_start]);
        let end = line[value_start..]
            .find(['\n', '\r'])
            .map_or(line.len(), |n| value_start + n);
        let value = &line[value_start..end];
        let trimmed = value.trim_start();
        out.push_str(&value[..value.len() - trimmed.len()]);
        // The scheme word stays when a credential comes after it.
        match trimmed.split_once(' ') {
            Some((scheme, rest)) if !rest.trim().is_empty() => {
                out.push_str(scheme);
                out.push(' ');
                out.push_str(HIDDEN);
            }
            _ if trimmed.is_empty() => {}
            _ => out.push_str(HIDDEN),
        }
        at = end;
    }
    out.push_str(&line[at..]);
    out
}

/// `Bearer abc` -> `Bearer <hidden>`.
fn hide_bearer(line: &str) -> String {
    const KEY: &str = "bearer ";
    let lower = line.to_ascii_lowercase();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(KEY) {
        let start = at + i;
        let word_start = start + KEY.len();
        // Only the word "bearer", not the end of a longer word.
        let boundary = start == 0 || !line.as_bytes()[start - 1].is_ascii_alphanumeric();
        let end = line[word_start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .map_or(line.len(), |n| word_start + n);
        out.push_str(&line[at..word_start]);
        let word = &line[word_start..end];
        if boundary && !word.is_empty() && word != HIDDEN {
            out.push_str(HIDDEN);
        } else {
            out.push_str(word);
        }
        at = end;
    }
    out.push_str(&line[at..]);
    out
}

/// Each run of 32 or more hexadecimal characters that is a whole word (a
/// key, a token, an account id) -> `<hidden>`. A shorter run stays. The
/// name of a pair of the relay (`p-` and 32 hexadecimal characters, a
/// whole word) stays: `podnet relay pair` prints it, and it is no secret
/// (T-772). The commit of a podnet stays too ([`is_commit`]).
fn hide_hex(line: &str) -> String {
    let bytes = line.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_hexdigit() && (i == 0 || !word(bytes[i - 1])) {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            let pair_name = j - i == 32
                && i >= 2
                && &bytes[i - 2..i] == b"p-"
                && (i == 2 || !word(bytes[i - 3]));
            if j - i >= 32
                && (j == bytes.len() || !word(bytes[j]))
                && !pair_name
                && !is_commit(bytes, i, j)
                && !spans::offline_id(line, i, j)
            {
                out.push_str(&line[at..i]);
                out.push_str(HIDDEN);
                at = j;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out.push_str(&line[at..]);
    out
}

/// True when `line[from..to]` is the commit of a podnet: the commit of this
/// build, or 40 characters in the form of the version line, `X.Y.Z (COMMIT)`.
fn is_commit(line: &[u8], from: usize, to: usize) -> bool {
    if &line[from..to] == crate::build::COMMIT.as_bytes() {
        return true;
    }
    let Some(version) = line[..from].strip_suffix(b" (") else {
        return false;
    };
    let start = version
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || b".-+".contains(b)))
        .map_or(0, |at| at + 1);
    let mut numbers = version[start..].splitn(3, |b| *b == b'.');
    let number = |part: Option<&[u8]>| {
        part.is_some_and(|p| !p.is_empty() && p.iter().all(u8::is_ascii_digit))
    };
    to - from == 40
        && line.get(to) == Some(&b')')
        && number(numbers.next())
        && number(numbers.next())
        && numbers
            .next()
            .is_some_and(|p| p.first().is_some_and(u8::is_ascii_digit))
}

/// Keep `line` for the report.
pub fn record(line: &str) {
    let line = strip_ansi(line);
    let mut line = mask(line.trim_end());
    if line.is_empty() {
        return;
    }
    if line.len() > LINE_MAX {
        let mut cut = LINE_MAX;
        while !line.is_char_boundary(cut) {
            cut -= 1;
        }
        line.truncate(cut);
    }
    let mut lines = lines().lock().unwrap();
    if lines.len() == KEEP {
        lines.pop_front();
    }
    lines.push_back(line);
}

/// A writer for tracing-subscriber: it writes to stderr and keeps each line
/// for the report.
#[derive(Clone, Copy, Debug, Default)]
pub struct TeeStderr;

/// The log of a detached instance before its ready (issue 103): the lines
/// of the log go to stderr (the starter) and to this file.
static LOG_TEE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// Write each log line to `file` too, until [`clear_log_tee`].
pub fn set_log_tee(file: std::fs::File) {
    *LOG_TEE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
}

/// Stop the copy of [`set_log_tee`] (at the ready, stderr is the log).
pub fn clear_log_tee() {
    *LOG_TEE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

impl Write for TeeStderr {
    /// The write never fails (issue 861). A failed write to stderr (a
    /// closed pipe: EPIPE, a full disk) is dropped, and the line stays in
    /// the report. An error here makes tracing-subscriber write a note with
    /// `eprintln!`, which panics on a closed stderr: the task that logs
    /// (the stop of a signal) dies.
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        let written = buf.len();
        let text = String::from_utf8_lossy(buf);
        for line in text.lines() {
            record(line);
        }
        if let Some(file) = LOG_TEE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let mut out = String::new();
            for line in text.lines() {
                out.push_str(&mask(&strip_ansi(line)));
                out.push('\n');
            }
            let _ = file.write_all(out.as_bytes());
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        Ok(())
    }
}

/// Write `podnet: TEXT` as one line on stderr, in the report and in the log
/// of a detached start. It is no line of `tracing`: no `RUST_LOG` hides it.
/// A closed stderr is no error.
pub fn say(text: &str) {
    let line = format!("podnet: {}\n", text.replace('\n', " "));
    let _ = TeeStderr.write(line.as_bytes());
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for TeeStderr {
    type Writer = TeeStderr;
    fn make_writer(&'a self) -> Self::Writer {
        TeeStderr
    }
}

/// The refusal of a provision in an error chain (issue 210): what a
/// supervisor needs, as fields, not as text. pod-cloudflare gives it.
pub use pod_cloudflare::quicktunnel::Refusal;

/// The function that finds a [`Refusal`] in an error chain. The binary
/// sets it (the quick tunnel of the Cloudflare adapter).
static REFUSAL_READER: OnceLock<fn(&anyhow::Error) -> Option<Refusal>> = OnceLock::new();

/// Set the function that finds a [`Refusal`] in an error chain. The first
/// call sets it; a later call changes nothing.
pub fn read_refusals_with(read: fn(&anyhow::Error) -> Option<Refusal>) {
    let _ = REFUSAL_READER.set(read);
}

/// The report as JSON.
pub fn document(
    command: Option<&str>,
    exit: i32,
    error: Option<&anyhow::Error>,
) -> serde_json::Value {
    let error_hop = error.and_then(crate::hop::of).map(|h| h.name());
    // Issue 210: the refusal of a provision as fields.
    let refusal = error.and_then(|e| REFUSAL_READER.get().and_then(|read| read(e)));
    let error: Vec<String> = error
        .map(|e| e.chain().map(|c| clean(&mask(&c.to_string()))).collect())
        .unwrap_or_default();
    serde_json::json!({
        "schema": 1,
        "podnet": crate::build::version(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "command": command,
        "exit": exit,
        "error": error,
        "hop": error_hop,
        "status": refusal.as_ref().map(|r| r.status),
        "code": refusal.as_ref().and_then(|r| r.code),
        "retry_after_s": refusal.as_ref().and_then(|r| r.retry_after_s),
        "retryable": refusal.as_ref().map(|r| r.retryable),
        "messages": lines().lock().unwrap().iter().cloned().collect::<Vec<_>>(),
    })
}

/// The proxy variables, which hold a secret when they have a user part.
const PROXY_VARIABLES: &[&str] = &[
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
    "HTTP_PROXY",
    "http_proxy",
];

/// The variables that the program of `PODNET_ERROR_PROGRAM` does not get:
/// the secrets ([`crate::instances::SECRET_VARIABLES`]), and a proxy variable with a user and a password.
pub fn withheld(env: &dyn Fn(&str) -> Option<String>) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = crate::instances::SECRET_VARIABLES.to_vec();
    for key in PROXY_VARIABLES {
        if env(key).is_some_and(|v| {
            v.split("://")
                .nth(1)
                .unwrap_or(&v)
                .split('/')
                .next()
                .is_some_and(|authority| authority.contains('@'))
        }) {
            out.push(key);
        }
    }
    out
}

/// Give the report to the program of `PODNET_ERROR_PROGRAM`, when it is set.
/// Errors go to stderr as one line; they do not change the exit code.
pub fn send(command: Option<&str>, exit: i32, error: Option<&anyhow::Error>) {
    let Some(program) = std::env::var_os(PROGRAM_VARIABLE).filter(|v| !v.is_empty()) else {
        return;
    };
    let report = document(command, exit, error).to_string() + "\n";
    // The stdout of the program is the stderr of podnet: stdout is data.
    use std::os::fd::AsFd;
    let stdout = std::io::stderr()
        .as_fd()
        .try_clone_to_owned()
        .map(std::process::Stdio::from)
        .unwrap_or_else(|_| std::process::Stdio::inherit());
    let mut command = std::process::Command::new(&program);
    command.env_remove(PROGRAM_VARIABLE);
    for key in withheld(&|k| std::env::var(k).ok()) {
        command.env_remove(key);
    }
    let mut child = match command
        .stdin(std::process::Stdio::piped())
        .stdout(stdout)
        .stderr(std::process::Stdio::inherit())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!(
                "podnet: {PROGRAM_VARIABLE}: could not start {}: {err}",
                program.to_string_lossy()
            );
            return;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(report.as_bytes());
    }
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if started.elapsed() < PROGRAM_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!(
                    "podnet: {PROGRAM_VARIABLE}: stopped after {} s",
                    PROGRAM_TIMEOUT.as_secs()
                );
                return;
            }
        }
    }
}

/// The log filter of `level` (`warn`, `info`, `debug`, `trace`): podnet and
/// the crates of PodUtils/podcrates that write its diagnostics (the resolver,
/// the dial, TLS), so that `-v` shows their lines too.
pub fn log_filter(level: &str) -> String {
    // Each crate of PodUtils/podcrates that podnet runs: a line of a crate
    // that is not here is hidden at the default level (T-332: the TUN of
    // `warp tun` and the relay leg of WARP log as `pod_warp`).
    [
        "podnet",
        "pod_core",
        "pod_dns",
        "pod_hostprobe",
        "pod_proxy",
        "pod_tls",
        "pod_services",
        "pod_warp",
        "pod_relay",
        "pod_link",
        "pod_ws",
        "pod_quic",
        "pod_netstack",
        "pod_hold",
        "pod_wg",
        "pod_turn",
        "pod_devtunnel",
        "pod_session",
        "pod_identity",
        "pod_e2e",
        "pod_wormhole",
        "pod_extract",
        "pod_cloudflare",
        "pod_offline",
        "pod_sidecar",
        "pod_harness",
        "pod_shape",
        "pod_cover",
        "pod_manual",
        "pod_release",
        "pod_natprobe",
        "pod_unit",
        "pod_derp",
        "pod_ways",
        "pod_alloc",
        "pod_acme",
        "pod_egress",
        "pod_tor",
    ]
    .map(|target| format!("{target}={level}"))
    .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-332: the default filter holds each crate of podcrates that podnet
    // depends on, so a line of pod-warp shows at the default level.
    #[test]
    fn the_log_filter_names_each_pod_crate_of_podnet() {
        let manifest = include_str!("../../../Cargo.toml");
        let filter = log_filter("info");
        for line in manifest.lines() {
            let Some(name) = line.strip_prefix("pod-") else {
                continue;
            };
            let name = name.split([' ', '=']).next().unwrap_or("");
            if name.is_empty() || name == "testkit" || name == "todo" {
                continue;
            }
            let target = format!("pod_{}=info", name.replace('-', "_"));
            assert!(filter.contains(&target), "{target} is not in {filter}");
        }
    }

    // The program of PODNET_ERROR_PROGRAM gets no secret of podnet.
    #[test]
    fn the_error_program_gets_no_secret() {
        let env = |k: &str| match k {
            "PODNET_PROXY" => Some("http://user:pw@proxy:3128".to_string()),
            "HTTPS_PROXY" => Some("http://proxy:3128".to_string()),
            "ALL_PROXY" => Some("socks5h://u:p@10.0.0.1:1080".to_string()),
            _ => None,
        };
        let out = withheld(&env);
        for key in [
            "TUNNEL_TOKEN",
            "PODNET_RELAY_TOKEN",
            "PODNET_RELAY_CONNECT_TOKEN",
            "PODNET_PROXY",
            "ALL_PROXY",
        ] {
            assert!(out.contains(&key), "{key}: {out:?}");
        }
        assert!(!out.contains(&"HTTPS_PROXY"), "{out:?}");
    }

    // Issue 459: the error program gets none of the secrets that the record
    // of an instance keeps out (one list).
    #[test]
    fn the_error_program_withholds_the_list_of_the_instances() {
        let out = withheld(&|_| None);
        for key in crate::instances::SECRET_VARIABLES {
            assert!(out.contains(key), "{key}: {out:?}");
        }
        assert_eq!(out.iter().filter(|k| **k == "PODNET_PROXY").count(), 1);
    }

    // Issue 267: the lines of the issue, and the limits of each rule.
    #[test]
    fn mask_hides_authorization_values_and_hex_tokens() {
        assert_eq!(
            mask("auth Authorization: Basic dXNlcjpwYXNzd29yZA=="),
            "auth Authorization: Basic <hidden>"
        );
        assert_eq!(
            mask("proxy-authorization:Bearer abc.def"),
            "proxy-authorization:Bearer <hidden>"
        );
        assert_eq!(mask("authorization: tok"), "authorization: <hidden>");
        assert_eq!(
            mask("sent header Bearer eyJabc, then"),
            "sent header Bearer <hidden>, then"
        );
        assert_eq!(
            mask("account 0123456789abcdef0123456789abcdef and api 0123456789abcdef0123456789abcdef01234567"),
            "account <hidden> and api <hidden>"
        );
        let short = "id 0123456789abcdef0123456789abcde";
        assert_eq!(mask(short), short, "31 hex characters stay");
        let word = "x0123456789abcdef0123456789abcdef";
        assert_eq!(mask(word), word, "part of a longer word");
        assert_eq!(mask("hash 1a2b3c4d5e6f7a8b"), "hash 1a2b3c4d5e6f7a8b");
    }

    /// T-772: the name of a pair of the relay (`p-` and 32 hexadecimal
    /// characters, a whole word) stays, also in the name of its file; a
    /// token next to it, a longer run and a run in a longer word do not.
    #[test]
    fn mask_keeps_the_name_of_a_pair_and_hides_the_tokens() {
        const NAME: &str = "p-f573a944a7c776e384f236583585d18d";
        const HEX: &str = "f573a944a7c776e384f236583585d18d";
        let cases: [(String, String); 6] = [
            (format!("pair {NAME} made"), format!("pair {NAME} made")),
            (
                format!("/s/relay/pair-{NAME}.json: it does not parse"),
                format!("/s/relay/pair-{NAME}.json: it does not parse"),
            ),
            (format!("token {HEX}"), "token <hidden>".into()),
            (format!("p-{HEX}0a"), "p-<hidden>".into()),
            (format!("xp-{HEX}"), "xp-<hidden>".into()),
            (format!("{NAME} {HEX}"), format!("{NAME} <hidden>")),
        ];
        for (line, want) in cases {
            assert_eq!(mask(&line), want, "{line}");
        }
    }

    #[test]
    fn mask_hides_url_credentials_and_hidden_values() {
        // The second one takes no place (T-989).
        hide("eyJsecret-token-value");
        hide("eyJsecret-token-value");
        let hidden = secrets().lock().unwrap().clone();
        let same = hidden.iter().filter(|v| *v == "eyJsecret-token-value");
        assert_eq!(same.count(), 1);
        let line = "dial http://alice:pw1@proxy:3128 with token eyJsecret-token-value";
        let masked = mask(line);
        assert_eq!(
            masked,
            "dial http://<hidden>@proxy:3128 with token <hidden>"
        );
        assert_eq!(mask("http://host:80/path"), "http://host:80/path");
    }

    /// GitHub #834: a placeholder of a help text stays readable; each user
    /// part of a URL that is not a placeholder is hidden.
    #[test]
    fn mask_keeps_a_placeholder_and_hides_each_user_part() {
        let cases = [
            (
                "https://[USER@]HOST[:PORT], x",
                "https://[USER@]HOST[:PORT], x",
            ),
            (
                "http://[USER:PASS@]HOST[:PORT]",
                "http://[USER:PASS@]HOST[:PORT]",
            ),
            (
                "http://[USER_NAME:PASSWORD@]HOST",
                "http://[USER_NAME:PASSWORD@]HOST",
            ),
            ("http://alice:pw@[::1]:3128", "http://<hidden>@[::1]:3128"),
            ("http://[alice:pw@]host", "http://<hidden>@]host"),
            ("http://[USER@]x:pw@host", "http://<hidden>@host"),
            ("http://[@]host", "http://<hidden>@]host"),
            ("http://USER:PASS@host", "http://<hidden>@host"),
        ];
        for (line, want) in cases {
            assert_eq!(mask(line), want, "{line}");
        }
    }

    #[test]
    fn the_ring_keeps_the_last_lines_and_strips_controls() {
        for i in 0..(KEEP + 10) {
            record(&format!("\u{1b}[32mline {i}\u{1b}[0m"));
        }
        let doc = document(
            Some("tunnel"),
            69,
            Some(&anyhow::anyhow!("no edge leg worked")),
        );
        let messages = doc["messages"].as_array().unwrap();
        assert_eq!(messages.len(), KEEP);
        assert_eq!(messages.last().unwrap(), &format!("line {}", KEEP + 9));
        assert_eq!(doc["exit"], 69);
        assert_eq!(doc["command"], "tunnel");
        assert_eq!(doc["error"][0], "no edge leg worked");
    }

    #[test]
    fn the_program_gets_the_report_on_stdin() {
        let dir = std::env::temp_dir().join(format!("podnet-report-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("report.json");
        let script = dir.join("program.sh");
        std::fs::write(&script, format!("#!/bin/sh\ncat > {}\n", out.display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // The variable is read by `send`; this test runs it with the value.
        std::env::set_var(PROGRAM_VARIABLE, &script);
        send(Some("warp run"), 1, Some(&anyhow::anyhow!("failed")));
        std::env::remove_var(PROGRAM_VARIABLE);
        let report: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(report["command"], "warp run");
        assert_eq!(report["schema"], 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
