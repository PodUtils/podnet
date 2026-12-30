//! The places of the secrets that [`super::mask`] hides, on the original
//! text (E44 item 4): a caller merges them with its own spans and replaces
//! each merged span once.

use std::ops::Range;

/// The byte range of each place that [`super::mask`] hides in `line`: each
/// place of each value of [`super::hidden_values`] (also places that
/// overlap), the user part of each URL, the value of each
/// `Authorization:` header (after its scheme word), the word after
/// `Bearer` or `Basic` (after spaces and tabs), the query and the fragment
/// of each URL, and each whole word of 32 or more hexadecimal characters.
pub fn mask_spans(line: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    for value in super::hidden_values() {
        spans.extend(each_place(line, &value));
    }
    userinfo(line, &mut spans);
    query(line, &mut spans);
    authorization(line, &mut spans);
    scheme_word(line, "bearer", false, &mut spans);
    scheme_word(line, "basic", true, &mut spans);
    hex(line, &mut spans);
    spans
}

/// Each place of `needle` in `text`, also places that overlap: the search
/// goes on one character after each start.
pub fn each_place(text: &str, needle: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut from = 0;
    while let Some(at) = text[from..].find(needle) {
        let start = from + at;
        out.push(start..start + needle.len());
        let step = text[start..].chars().next().map_or(1, char::len_utf8);
        from = start + step;
    }
    out
}

fn userinfo(line: &str, spans: &mut Vec<Range<usize>>) {
    let mut from = 0;
    while let Some(i) = line[from..].find("://") {
        let start = from + i + 3;
        // The authority runs to the next `/`, `?`, `#` or blank: a quote in
        // the user part (`o'brien`) does not end it.
        let end = line[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#'))
            .map_or(line.len(), |n| start + n);
        let authority = &line[start..end];
        if let Some(at) = authority.rfind('@') {
            if !super::placeholder(&authority[..at], &authority[at + 1..]) {
                spans.push(start..start + at);
            }
        }
        from = end.max(start);
    }
}

/// The query and the fragment of each URL (after `?` or `#`): a token can
/// be there.
fn query(line: &str, spans: &mut Vec<Range<usize>>) {
    let mut from = 0;
    while let Some(i) = line[from..].find("://") {
        let start = from + i + 3;
        // The URL runs to a blank, a quote, `<`, `>` or the end (a comma or
        // a parenthesis can be in a path or a query).
        let end = line[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
            .map_or(line.len(), |n| start + n);
        if let Some(q) = line[start..end].find(['?', '#']) {
            if start + q + 1 < end {
                spans.push(start + q + 1..end);
            }
        }
        from = end.max(start);
    }
}

fn authorization(line: &str, spans: &mut Vec<Range<usize>>) {
    const KEY: &str = "authorization:";
    let lower = line.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find(KEY) {
        let value_start = at + i + KEY.len();
        let end = line[value_start..]
            .find(['\n', '\r'])
            .map_or(line.len(), |n| value_start + n);
        let value = &line[value_start..end];
        let trimmed = value.trim_start();
        let start = value_start + (value.len() - trimmed.len());
        match trimmed.split_once([' ', '\t']) {
            // The scheme word stays when a credential comes after it (after
            // each space and tab).
            Some((scheme, rest)) if !rest.trim().is_empty() => {
                let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
                spans.push(start + scheme.len() + 1 + blanks..end);
            }
            _ if trimmed.is_empty() => {}
            _ => spans.push(start..end),
        }
        at = end.max(value_start);
    }
}

/// The word after the scheme word `key` (`bearer`, `basic`), after each
/// space and tab. `token_only`: only a word of base64 characters, 4 or
/// more (the word `basic` is also a word of prose).
fn scheme_word(line: &str, key: &str, token_only: bool, spans: &mut Vec<Range<usize>>) {
    let lower = line.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find(key) {
        let start = at + i;
        let after = start + key.len();
        let boundary = start == 0 || !line.as_bytes()[start - 1].is_ascii_alphanumeric();
        let blanks = line[after..].len() - line[after..].trim_start_matches([' ', '\t']).len();
        let word_start = after + blanks;
        let end = line[word_start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .map_or(line.len(), |n| word_start + n);
        // Punctuation after the word is not part of it: `(Basic dTpw)`.
        let end = word_start
            + line[word_start..end]
                .trim_end_matches([')', ']', '}', '>', ',', '.', ';', ':', '\'', '"'])
                .len();
        let word = &line[word_start..end];
        let token = !token_only
            || (word.len() >= 4
                && word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')));
        if boundary && blanks > 0 && end > word_start && token {
            spans.push(word_start..end);
        }
        at = end.max(after);
    }
}

/// Public identifiers in the error messages of pod-offline.
pub(super) fn offline_id(line: &str, from: usize, to: usize) -> bool {
    if to - from != 64 {
        return false;
    }
    let before = line[..from]
        .strip_prefix("podnet: ")
        .unwrap_or(&line[..from]);
    let after = &line[to..];
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    if let Some(job) = before.strip_suffix('-') {
        return (after.is_empty() && job.strip_prefix("no such job: ").is_some_and(number))
            || (after.starts_with(" has no result: it is ")
                && job.strip_prefix("the job ").is_some_and(number));
    }
    if after == " already" {
        return before
            .strip_prefix("the spool has sequence ")
            .and_then(|n| n.strip_suffix(" of the sender "))
            .is_some_and(number);
    }
    let base = "the delta expects the base ";
    let middle = ", and the bundle is ";
    let digest = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    (before == base && after.strip_prefix(middle).is_some_and(digest))
        || (after.is_empty()
            && before
                .strip_prefix(base)
                .and_then(|s| s.strip_suffix(middle))
                .is_some_and(digest))
}

fn hex(line: &str, spans: &mut Vec<Range<usize>>) {
    let bytes = line.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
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
                && !super::is_commit(bytes, i, j)
                && !offline_id(line, i, j)
            {
                spans.push(i..j);
            }
            i = j;
        } else {
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each span is a place that `mask` hides; `abab` in `ababab` has two
    /// places that overlap.
    #[test]
    fn each_place_of_the_mask_is_a_span() {
        assert_eq!(each_place("ababab", "abab"), vec![0..4, 2..6]);
        let line = "GET https://u:p@h/x?session=q1#f2\nAuthorization: Basic Zm9v\nBearer  \ttok1 0123456789abcdef0123456789abcdef\nhttps://h/a,b?session=q3 https://o'brien:p4@h/ (Basic dTpw)";
        let spans = mask_spans(line);
        let parts: Vec<&str> = spans.iter().map(|r| &line[r.clone()]).collect();
        for want in [
            "u:p",
            "session=q1#f2",
            "Zm9v",
            "tok1",
            "0123456789abcdef0123456789abcdef",
            "session=q3",
            "o'brien:p4",
            "dTpw",
        ] {
            assert!(parts.contains(&want), "{want}: {parts:?}");
        }
    }

    #[test]
    fn mask_keeps_public_offline_ids() {
        let id = "ab".repeat(32);
        for text in [
            format!("no such job: 9-{id}"),
            format!("the job 0-{id} has no result: it is queued"),
            format!("the spool has sequence 0 of the sender {id} already"),
            format!("the delta expects the base {id}, and the bundle is {id}"),
        ] {
            assert_eq!(crate::report::mask(&text), text);
        }
        for text in [
            format!("token: {id}"),
            format!("token: 9-{id}"),
            format!("the sender {id}"),
        ] {
            assert!(!crate::report::mask(&text).contains(&id));
        }
    }
}
