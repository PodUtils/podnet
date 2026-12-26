//! The reason of a failed start in the status document: words of a fixed
//! list and the status of a proxy. The text of an error can name a secret or
//! an address, so no part of it goes into the reason.

use crate::network::{Class, Failure, Stage};

/// The failure in the chain of `err`, also below the class of an exit code.
pub(super) fn failure_in(err: &anyhow::Error) -> Option<&Failure> {
    err.chain().find_map(|e| {
        e.downcast_ref::<Failure>().or_else(|| {
            e.downcast_ref::<crate::exit::Faulted>()
                .and_then(|f| failure_in(f.inner()))
        })
    })
}

/// The status of a proxy that refused, at the first place of `text`:
/// `... refused CONNECT HOST:PORT: 502 Bad Gateway`, `... with HTTP 403:
/// ...`, `the proxy answered 502`.
fn proxy_status(text: &str) -> Option<(usize, u16)> {
    let from = ["refused CONNECT", "the proxy answered"]
        .iter()
        .filter_map(|word| text.find(word))
        .min()?;
    let mut at = from;
    // The status is a word of its own: a port follows a colon.
    for word in text[from..].split(' ') {
        let digits = word.trim_end_matches([':', ',', ';', ')', '.']);
        if digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit()) {
            let status = digits.parse().ok().filter(|n| (300..600).contains(n))?;
            return Some((at, status));
        }
        at += word.len() + 1;
        if at - from > 400 {
            break;
        }
    }
    Some((from, 0))
}

/// The cause of `err` in fixed words. An error can name more than one (each
/// host that was tried): the first one counts.
fn cause(err: &anyhow::Error) -> String {
    let text = format!("{err:#}");
    let failure = failure_in(err);
    let first = |words: &[&str]| words.iter().filter_map(|w| text.find(w)).min();
    let status = proxy_status(&text);
    let found = [
        (first(&["error 1015", "HTTP 429", " 429 "]), "rate limit"),
        (status.map(|(at, _)| at), "proxy"),
        (
            first(&["timed out", "time limit", "no answer in"]),
            "time limit",
        ),
        (first(&["TLS handshake", "certificate"]), "TLS"),
        (
            first(&[
                "could not resolve",
                "resolves to no address",
                "no such name",
            ]),
            "the name does not resolve",
        ),
    ];
    let word = found
        .iter()
        .filter_map(|(at, word)| at.map(|at| (at, *word)))
        .min_by_key(|(at, _)| *at)
        .map(|(_, word)| word);
    match (word, status) {
        (Some("rate limit"), _) => "rate limit".to_string(),
        (Some("proxy"), Some((_, 0)) | None) => "the proxy refused".to_string(),
        (Some("proxy"), Some((_, status))) => format!("the proxy answered {status}"),
        (Some(word), _) => word.to_string(),
        (None, _) => match failure.map(|f| (f.stage, f.class)) {
            Some((_, Class::Timeout)) => "time limit".to_string(),
            Some((_, Class::Refused | Class::Revoked)) => "the credential was refused".to_string(),
            Some((Stage::Tls, _)) => "TLS".to_string(),
            Some((Stage::Dns, _)) => "the name does not resolve".to_string(),
            Some((stage, class)) => format!("{} {}", stage.name(), class.name()),
            None => "no known cause".to_string(),
        },
    }
}

/// The reason for `err`. `registers`: the network has no saved identity, so
/// its registration failed.
pub(super) fn reason_of(err: &anyhow::Error, registers: bool) -> String {
    let what = if registers { "registration" } else { "start" };
    format!("the {what} failed: {}", cause(err))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each row: the error of a lower layer and the reason. No reason has an
    /// address, a name or a secret.
    #[test]
    fn a_reason_is_made_of_fixed_words() {
        let warp = |class, text: &str| crate::warp::failed(Failure::new(Stage::Warp, class, text));
        let proxy = "TCP to the MASQUE front door 192.0.2.1:443 through the relay https://relay.example: relay.example: the proxy http://u:secret@192.0.2.9:3128 refused CONNECT relay.example:443: 502 Bad Gateway; two.example: timed out after 15 s";
        let rows = [
            (warp(Class::Unavailable, proxy), "the proxy answered 502"),
            (
                warp(Class::Unavailable, "POST https://api.example/reg: the proxy http://192.0.2.9:3128 refused CONNECT to api.example:443 with HTTP 403: Forbidden"),
                "the proxy answered 403",
            ),
            (
                warp(Class::Unavailable, "the proxy http://192.0.2.9:1 refused CONNECT relay.example:443: refused"),
                "the proxy refused",
            ),
            (
                warp(Class::Timeout, "MASQUE connect to 192.0.2.1:443 timed out after 15 s; the other address failed too: the proxy http://192.0.2.9:3128 refused CONNECT x:443: 502 Bad Gateway"),
                "time limit",
            ),
            (warp(Class::Timeout, "secret.example"), "time limit"),
            (
                warp(Class::TempFail, "the WARP service limits new devices for each address (HTTP 429, error 1015); wait"),
                "rate limit",
            ),
            (
                warp(Class::Unavailable, "TLS handshake with the MASQUE front door 192.0.2.1:443: unexpected error"),
                "TLS",
            ),
            (
                anyhow::Error::new(Failure::new(Stage::Dns, Class::NotFound, "secret.example")),
                "the name does not resolve",
            ),
            (warp(Class::Refused, "secret.example"), "the credential was refused"),
            (warp(Class::Protocol, "secret.example"), "warp protocol"),
            (anyhow::anyhow!("secret.example"), "no known cause"),
        ];
        for (err, want) in rows {
            assert_eq!(reason_of(&err, false), format!("the start failed: {want}"));
            assert_eq!(
                reason_of(&err, true),
                format!("the registration failed: {want}")
            );
        }
    }
}
