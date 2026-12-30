//! The terminal start failure of `podnet route` (P3): one line on stderr
//! with the stage, a safe name of the resource, a stable reason and the
//! exit code, then a clean text of the cause.
//!
//! ```text
//! podnet: route start failed: stage=wire resource=unix:/run/g/net.sock reason=in-use exit=69: ...
//! ```
//!
//! The line holds no secret: the text of the cause goes through the mask
//! of the report, a URL loses its query, a network spec with a user part,
//! a query or a tailnet socket is replaced, and each control character
//! becomes a space.

use std::fmt;

use crate::exit::Fault;

/// The step of the start that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The file, its keys and the features of the build.
    Config,
    /// A published TCP or UDP listener of a guest.
    Publish,
    /// A network of the file.
    Network,
    /// A door of the file.
    Door,
    /// A guest wire.
    Wire,
    /// The control socket.
    Control,
    /// The kernel mode.
    Kernel,
    /// The ready file.
    Ready,
}

impl Stage {
    /// Each stage, in the order of the start.
    pub const ALL: [Stage; 8] = [
        Stage::Config,
        Stage::Publish,
        Stage::Network,
        Stage::Door,
        Stage::Wire,
        Stage::Control,
        Stage::Kernel,
        Stage::Ready,
    ];

    /// The word of the stage in the line.
    pub fn word(self) -> &'static str {
        match self {
            Stage::Config => "config",
            Stage::Publish => "publish",
            Stage::Network => "network",
            Stage::Door => "door",
            Stage::Wire => "wire",
            Stage::Control => "control",
            Stage::Kernel => "kernel",
            Stage::Ready => "ready",
        }
    }
}

/// The stable reasons of the line.
pub mod reason {
    /// The file or a flag cannot be used (78).
    pub const INVALID: &str = "invalid";
    /// The file names a feature that this build does not hold (78).
    pub const UNSUPPORTED: &str = "unsupported";
    /// Another process holds the resource: a port that is in use, or a
    /// unix socket that answers (69).
    pub const IN_USE: &str = "in-use";
    /// A file of another kind is at the path of a unix socket (64, as in
    /// v0.4.0-beta.27).
    pub const NOT_A_SOCKET: &str = "not-a-socket";
    /// The host refused the bind or the open (69).
    pub const REFUSED: &str = "refused";
    /// A network did not come up (69).
    pub const DOWN: &str = "down";
    /// The ready file cannot be written (69).
    pub const UNWRITABLE: &str = "unwritable";
    /// The start was not done before `--start-timeout` (75).
    pub const DEADLINE: &str = "deadline";
    /// A stop signal came before the commit (exit 0, no line).
    pub const STOPPED: &str = "stopped";
}

/// A failure of the start of the router.
#[derive(Debug, Clone)]
pub struct StartFailure {
    pub stage: Stage,
    /// A safe name of the resource: `unix:/PATH`, `tcp:HOST:PORT`,
    /// `network:NAME`, `file:/PATH`.
    pub resource: String,
    pub reason: &'static str,
    /// 78, 69, 75, or 64 for a file of another kind at a socket path.
    pub code: i32,
    /// The clean text of the cause.
    pub detail: String,
}

impl fmt::Display for StartFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "route start failed: stage={} resource={} reason={} exit={}: {}",
            self.stage.word(),
            self.resource,
            self.reason,
            self.code,
            self.detail
        )
    }
}

/// The cause stays out of the chain: the line is the whole text.
impl std::error::Error for StartFailure {}

impl StartFailure {
    /// A failure with the text of `cause`, made safe with `hidden`.
    pub fn new(
        stage: Stage,
        resource: impl Into<String>,
        reason: &'static str,
        code: i32,
        cause: &str,
        hidden: &[String],
    ) -> StartFailure {
        StartFailure {
            stage,
            resource: token(&resource.into(), hidden),
            reason,
            code,
            detail: clean(cause, hidden),
        }
    }

    /// The error that `main` prints, with the class of the exit code.
    pub fn into_error(self) -> anyhow::Error {
        let class = match self.code {
            crate::exit::CONFIG => Fault::Config,
            crate::exit::TEMPFAIL => Fault::TempFail,
            crate::exit::USAGE => Fault::Usage,
            _ => Fault::Unavailable,
        };
        crate::exit::fault_whole(class, anyhow::Error::new(self))
    }
}

/// The context of a failure of the network NAME in `Router::up`: its
/// text is `networks.NAME`.
#[derive(Debug, Clone)]
pub struct NetworkAt(pub String);

impl fmt::Display for NetworkAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "networks.{}", self.0)
    }
}

/// The start failure in the chain of `err`, if it has one.
pub fn of(err: &anyhow::Error) -> Option<&StartFailure> {
    err.chain().find_map(|e| {
        e.downcast_ref::<StartFailure>().or_else(|| {
            e.downcast_ref::<crate::exit::Faulted>()
                .and_then(|f| f.inner().downcast_ref::<StartFailure>())
        })
    })
}

/// The most bytes of the text of a cause.
const DETAIL_MAX: usize = 400;

/// The text of a cause with no secret and no control character.
///
/// Each sensitive span is found on the original text first: each place of
/// each spec of the file and of its part after the scheme (not a pure
/// scheme word; a part of 1 to 3 bytes only as a whole token), also places
/// that overlap; the value of each secret pair (`KEY=VALUE`, `KEY:
/// VALUE`); and each place that the mask of the report hides (the values
/// that the process hides, the user part, the query and the fragment of a
/// URL, an `Authorization:` value, the word after `Bearer` or `Basic`,
/// long hex). The spans that overlap or touch merge, and each merged span
/// becomes `<hidden>` once. Then only the passes that hide no secret: no
/// control character, a short text.
pub fn clean(text: &str, hidden: &[String]) -> String {
    let out = hide(text, hidden);
    let mut out: String = crate::report::clean(&out)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if out.len() > DETAIL_MAX {
        let mut cut = DETAIL_MAX;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("...");
    }
    out
}

/// `text` with each sensitive span (see [`clean`]) as `<hidden>`, once.
fn hide(text: &str, hidden: &[String]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut spans = secret_pair_spans(&chars);
    // The byte offset of each character: a byte place to a character place.
    let starts: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    let at = |b: usize| starts.partition_point(|&s| s < b);
    let mut bytes = crate::report::mask_spans(text);
    for spec in hidden {
        // A plain proxy address has no credentials or path.
        if let Some(("http" | "https" | "socks5" | "socks5h", host)) = spec.split_once("://") {
            if !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
            {
                continue;
            }
        }
        let rest = spec.split_once(':').map_or("", |(_, rest)| rest);
        // The spec unless it is a pure scheme word; its part after the
        // scheme in each case.
        let whole = (!scheme_word(spec)).then_some(spec.as_str());
        for literal in whole.into_iter().chain([rest]) {
            if literal.is_empty() {
                continue;
            }
            let places = crate::report::each_place(text, literal);
            match literal.len() {
                // A short literal (`/xy`) only as a whole token: never a part
                // of a longer word.
                1..=3 => bytes.extend(places.into_iter().filter(|r| whole_token(text, r))),
                _ => bytes.extend(places),
            }
        }
    }
    spans.extend(bytes.into_iter().map(|r| at(r.start)..at(r.end)));
    replace_spans(&chars, spans)
}

/// `chars` with each span (character places) as `<hidden>`, once: spans
/// that overlap or touch merge first.
fn replace_spans(chars: &[char], mut spans: Vec<std::ops::Range<usize>>) -> String {
    spans.retain(|r| r.start < r.end);
    spans.sort_by_key(|r| r.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for r in spans {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    for r in merged {
        out.extend(&chars[i..r.start]);
        out.push_str("<hidden>");
        i = r.end.min(chars.len());
    }
    out.extend(&chars[i..]);
    out
}

/// A pure scheme word (`direct`, `process`, `warp`, `tailscale:`): it
/// holds no secret, and a message names it.
fn scheme_word(literal: &str) -> bool {
    let word = literal.strip_suffix(':').unwrap_or(literal);
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// True when the byte range `r` of `text` is a whole token: no character
/// of a path or a word touches it.
fn whole_token(text: &str, r: &std::ops::Range<usize>) -> bool {
    // `:` and `=` end a token too: `unix:/xy` and `path=/xy` hide `/xy`.
    let path_char = |c: char| !(c.is_whitespace() || "\"'(),;<>[]{}=:`|".contains(c));
    let before = text[..r.start].chars().next_back();
    let after = text[r.end..].chars().next();
    !before.is_some_and(path_char) && !after.is_some_and(path_char)
}

// The words of a key whose value is a secret, in `KEY=VALUE` or
// `KEY: VALUE`.
use crate::report::SECRET_KEYS;

/// A character of a key.
fn key_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// The end of a value with no quotes.
fn value_end(c: char) -> bool {
    c.is_whitespace() || matches!(c, '&' | '"' | '\'' | ',' | ';' | ')' | '}' | ']')
}

/// The value of each `KEY=VALUE` and `KEY: VALUE` of `chars` (character
/// places) whose key ends with a word of [`SECRET_KEYS`] (`access_token=`,
/// `api-key: "..."`, `"token": "..."`): also a key or a value in quotes, a
/// value with escaped quotes, and spaces or tabs around the separator. An
/// error can quote a part of a URL, of a JSON document or of a file. A
/// value in quotes with no end runs to the end of the text. Each
/// separator and each character of any width is safe.
fn secret_pair_spans(chars: &[char]) -> Vec<std::ops::Range<usize>> {
    let blank = |c: char| c.is_whitespace() && c != '\n';
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '=' && c != ':' {
            continue;
        }
        // The key ends before the separator, after spaces and a quote.
        let mut e = i - 1;
        while e > 0 && blank(chars[e - 1]) {
            e -= 1;
        }
        if e > 0 && matches!(chars[e - 1], '"' | '\'') {
            e -= 1;
        }
        let mut k = e;
        while k > 0 && key_char(chars[k - 1]) {
            k -= 1;
        }
        let key: String = chars[k..e].iter().collect::<String>().to_lowercase();
        if key.is_empty() || !SECRET_KEYS.iter().any(|w| key.ends_with(w)) {
            continue;
        }
        let mut j = i;
        while j < chars.len() && blank(chars[j]) {
            j += 1;
        }
        if j < chars.len() && (chars[j] == '"' || chars[j] == '\'') {
            let quote = chars[j];
            let mut m = j + 1;
            while m < chars.len() && chars[m] != quote {
                // An escaped character (`\"`) does not end the value.
                m += if chars[m] == '\\' { 2 } else { 1 };
            }
            let m = m.min(chars.len());
            spans.push(j + 1..m);
            i = m.saturating_add(1);
            continue;
        }
        let mut m = j;
        while m < chars.len() && !value_end(chars[m]) {
            m += 1;
        }
        if m > j {
            spans.push(j..m);
            i = m;
        }
    }
    spans
}

/// The name of a resource as one token: no space and no control
/// character (each becomes `%XX`).
fn token(text: &str, hidden: &[String]) -> String {
    // The secrets first, on the raw name (a spec with a space matches).
    let text = hide(text, hidden);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() || c == '%' {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    clean(&out, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A secret of each kind never reaches the line, and the line is one
    /// line.
    #[test]
    fn the_line_holds_no_secret_and_no_newline() {
        let hidden = vec![
            "relay:https://relay.example/x?token=abcd".to_string(),
            "tailscale:/run/ts/my-tailnet.sock".to_string(),
            "warp".to_string(),
        ];
        let cause = "networks.a: socks5h://bob:hunter2@10.0.0.1:1080 refused\nnext line; \
                     unsupported query parameter \"token=t0k3n\" and api_key=k3y; \
                     relay:https://relay.example/x?token=abcd failed; \
                     https://r.example/p?key=s3cr3t#frag; tailscale:/run/ts/my-tailnet.sock gone; warp is down";
        let failure = StartFailure::new(
            Stage::Network,
            "network:a b\nc",
            reason::DOWN,
            69,
            cause,
            &hidden,
        );
        let line = failure.to_string();
        for secret in [
            "hunter2",
            "abcd",
            "s3cr3t",
            "frag",
            "my-tailnet",
            "t0k3n",
            "k3y",
            "\n",
        ] {
            assert!(!line.contains(secret), "{secret}: {line}");
        }
        assert!(line.contains("warp is down"), "{line}");
        assert!(
            line.starts_with(
                "route start failed: stage=network resource=network:a%20b%0Ac reason=down exit=69: "
            ),
            "{line}"
        );
        let err = failure.into_error();
        assert_eq!(crate::exit::code_of(&err), 69);
        assert!(of(&err).is_some());
    }

    /// Each code maps to its class, and the class to the code.
    #[test]
    fn the_code_of_the_error_is_the_code_of_the_line() {
        for code in [78, 69, 75, 64] {
            let err = StartFailure::new(Stage::Config, "file:/x", reason::INVALID, code, "x", &[])
                .into_error();
            assert_eq!(crate::exit::code_of(&err), code);
        }
    }

    /// E21 finding 9: separators and values of each width, quotes, spaces
    /// and bytes that are not UTF-8 never panic, and each secret value goes.
    /// E39 item 4: a value to hide that is part of a key name (a network
    /// spec that holds `token`, `pass`, `api_key`, or a part of a URL)
    /// never cuts the key before the scan of the pairs: no value stays.
    #[test]
    fn a_hidden_part_of_a_key_never_shows_a_value() {
        let text = "token=s3cret1 password: s3cret2 api_key = 's3cret3' \"secret\": \"s3cret4\" pass=s3cret5";
        let rows: [&[&str]; 5] = [
            &["tailscale:token"],
            &["tailscale:pass"],
            &["tailscale:api_key", "tailscale:secret"],
            &["socks5://user@proxy?password=x"],
            &[
                "tailscale:token",
                "tailscale:pass",
                "tailscale:word",
                "tailscale:cret",
            ],
        ];
        for hidden in rows {
            let hidden: Vec<String> = hidden.iter().map(|h| h.to_string()).collect();
            let out = clean(text, &hidden);
            for secret in ["s3cret1", "s3cret2", "s3cret3", "s3cret4", "s3cret5"] {
                assert!(!out.contains(secret), "{hidden:?}: {secret}: {out}");
            }
        }
    }

    /// E42 item 6: the spans are found on the original text and merged:
    /// a spec that holds a pair, a hidden word inside a key, and a pair
    /// inside a hidden spec leave no part of a secret.
    #[test]
    fn overlapping_secrets_leave_no_part() {
        let rows: [(&[&str], &str, &[&str]); 4] = [
            (
                &["tailscale:PRIVATE password=inner"],
                "dial PRIVATE password=inner failed",
                &["PRIVATE", "inner"],
            ),
            (
                &["tailscale:token"],
                "token=abc12345 and access_token: \"q9q9\"",
                &["abc12345", "q9q9"],
            ),
            (
                &["socks5://u@proxy.example?password=zz77&x=1"],
                "the proxy socks5://u@proxy.example?password=zz77&x=1 did not answer",
                &["zz77", "u@proxy", "x=1"],
            ),
            (
                &["tailscale:/run/ts-PRIV.sock", "tailscale:key=kk55"],
                "the socket /run/ts-PRIV.sock: key=kk55",
                &["PRIV", "kk55"],
            ),
        ];
        for (hidden, text, secrets) in rows {
            let hidden: Vec<String> = hidden.iter().map(|h| h.to_string()).collect();
            let out = clean(text, &hidden);
            for secret in secrets {
                assert!(!out.contains(secret), "{hidden:?}: {secret}: {out}");
            }
        }
    }

    /// E44 item 4: the spans of the mask are found on the original text
    /// too, places of a value overlap, and the name of a resource hides
    /// the values of the file.
    #[test]
    fn each_span_is_found_on_the_original_text() {
        let rows: [(&[&str], &str, &[&str]); 3] = [
            (
                &["tailscale:Bearer"],
                "auth Bearer tok9x failed",
                &["tok9x"],
            ),
            (&["tailscale:abab"], "x ababab y", &["ab"]),
            (
                &["tailscale:Basic"],
                "Authorization: Basic Zm9vYmFy",
                &["Zm9vYmFy"],
            ),
        ];
        for (hidden, text, secrets) in rows {
            let hidden: Vec<String> = hidden.iter().map(|h| h.to_string()).collect();
            let out = clean(text, &hidden);
            for secret in secrets {
                assert!(!out.contains(secret), "{hidden:?}: {secret}: {out}");
            }
        }
        let hidden = vec!["tailscale:/run/ts-secret.sock".to_string()];
        let failure = StartFailure::new(
            Stage::Network,
            "network:tailscale:/run/ts-secret.sock",
            reason::DOWN,
            69,
            "down",
            &hidden,
        );
        assert!(!failure.resource.contains("ts-secret"), "{failure}");
    }

    /// E46 item 4: the query and the fragment of a URL, a scheme word with
    /// more than one blank after it, and a short spec part as a whole token.
    #[test]
    fn each_e46_row_leaves_no_secret() {
        let rows: [(&[&str], &str, &[&str]); 5] = [
            (
                &[],
                "get https://u:p@h/x?session=PRIVATE#frag failed",
                &["PRIVATE", "frag", "u:p"],
            ),
            (&[], "auth Bearer  PRIVATE1 failed", &["PRIVATE1"]),
            (&[], "auth Bearer\tPRIVATE2 failed", &["PRIVATE2"]),
            (
                &["tailscale:/xy"],
                "the socket /xy does not answer",
                &["/xy"],
            ),
            (&["tailscale:/xy"], "the socket /xyz and xy stay", &[]),
        ];
        for (hidden, text, secrets) in rows {
            let hidden: Vec<String> = hidden.iter().map(|h| h.to_string()).collect();
            let out = clean(text, &hidden);
            for secret in secrets {
                assert!(!out.contains(secret), "{hidden:?}: {secret}: {out}");
            }
        }
        // A short part is a whole token only: `/xyz` and `xy` stay.
        let out = clean("the socket /xyz and xy stay", &["tailscale:/xy".into()]);
        assert!(out.contains("/xyz") && out.contains(" xy "), "{out}");
    }

    /// E48: a URL with a comma before its query, a user part with a
    /// quote, `Basic` in parentheses, and a short spec part after `unix:`
    /// in the name of the resource.
    #[test]
    fn each_e48_row_leaves_no_secret() {
        let rows: [(&str, &[&str]); 3] = [
            ("get https://h/a,b?session=PRIVATE1 failed", &["PRIVATE1"]),
            (
                "get https://o'brien:PRIVATE2@h/ failed",
                &["PRIVATE2", "o'brien"],
            ),
            ("auth (Basic dTpw) failed", &["dTpw"]),
        ];
        for (text, secrets) in rows {
            let out = clean(text, &[]);
            for secret in secrets {
                assert!(!out.contains(secret), "{secret}: {out}");
            }
        }
        let hidden = vec!["tailscale:/xy".to_string()];
        let failure = StartFailure::new(
            Stage::Control,
            "unix:/xy",
            reason::REFUSED,
            69,
            "x",
            &hidden,
        );
        assert!(!failure.resource.contains("/xy"), "{failure}");
        assert!(failure.resource.starts_with("unix:"), "{failure}");
    }

    #[test]
    fn the_redactor_is_safe_on_each_character() {
        let bad = String::from_utf8_lossy(b"\xff\xfe token=abc1 \xc3 key=\xe2\x82");
        let rows = [
            bad.into_owned(),
            "→token=abc2 ключ→password: \"two words\" ok".to_string(),
            "x\u{2003}api_key = 'abc3 abc3' é=é auth:abc4".to_string(),
            "パスワード=日本 secret=日本語の秘密 ".to_string(),
            "=:=: token=\"unclosed".to_string(),
            "token".to_string(),
            // E28 finding 9: quoted JSON keys, escaped quotes, tabs.
            r#"{"token": "abc5", "api_key":"abc6"}"#.to_string(),
            r#"password="abc7\" abc7" next"#.to_string(),
            "secret\t=\tabc8 auth\t:\t'abc9'".to_string(),
            "'client_secret' : abc10 \"pass\":\"a\\\"bc11\"".to_string(),
        ];
        for row in rows {
            let out = clean(&row, &[]);
            for secret in [
                "abc1",
                "abc2",
                "two words",
                "abc3",
                "abc4",
                "日本語の秘密",
                "unclosed",
                "abc5",
                "abc6",
                "abc7",
                "abc8",
                "abc9",
                "abc10",
                "bc11",
            ] {
                assert!(!out.contains(secret), "{secret}: {out}");
            }
            let line =
                StartFailure::new(Stage::Config, row.as_str(), reason::INVALID, 78, &row, &[])
                    .to_string();
            assert_eq!(line.lines().count(), 1, "{line}");
        }
    }

    #[test]
    fn route_mask_keeps_public_words() {
        for text in [
            "Dev Tunnels needs a management token. Set PODNET_DEVTUNNEL_TOKEN_FILE",
            "https://127.0.0.1:1: the proxy",
        ] {
            assert_eq!(clean(text, &["https://127.0.0.1:1".into()]), text);
        }
        assert!(!clean("token: set", &[]).contains("set"));
    }
}
