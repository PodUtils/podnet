//! The words of podnet for the failures of a carrier that the user acts
//! on. `pod-link` gives its own text and the chain of its causes: the
//! Debug form of a TLS error, a key three times, a URL of the TLS library.
//! These functions give one line of podnet in place of it. The text of
//! `pod-link` goes to the debug log.

use pod_identity::PublicKey;
use pod_link::{CarrierError, CarrierErrorKind};
use pod_tls::peer::{refusal, Refusal};

/// The side of a handshake: the side that dials, or the side that accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Dial,
    Accept,
}

/// The words of `pod-link` that name the peer of a handshake, and the
/// address after each one.
const PLACES: [&str; 4] = [
    "handshake with ",
    "handshake of ",
    "listener at ",
    "peer at ",
];

/// The address of the peer in the text of `pod-link`: the word after one
/// of [`PLACES`], up to `": "`, `", "` or a space.
fn address_in(text: &str) -> Option<&str> {
    let (at, place) = PLACES
        .iter()
        .filter_map(|p| text.find(p).map(|i| (i, *p)))
        .min_by_key(|(i, _)| *i)?;
    let rest = &text[at + place.len()..];
    let end = [": ", ", ", " "]
        .iter()
        .filter_map(|stop| rest.find(stop))
        .min()
        .unwrap_or(rest.len());
    let address = &rest[..end];
    (!address.is_empty()).then_some(address)
}

/// One line of podnet for a key that a handshake refused (T-719): the
/// carrier, the peer, the key once (the fingerprint that `podnet link
/// status` prints), and the next step. `None` when `error` is no refusal
/// of a key.
pub fn key_refused(error: &CarrierError, side: Side) -> Option<String> {
    let found = match error.kind {
        CarrierErrorKind::KeyRefused => None,
        CarrierErrorKind::Refused => Some(refusal(error)?),
        _ => return None,
    };
    let handshake = match (side, address_in(error.text())) {
        (Side::Dial, Some(at)) => format!("the handshake with {at}"),
        (Side::Accept, Some(at)) => format!("the handshake of {at}"),
        (_, None) => "the handshake".to_string(),
    };
    let words = match (found, side) {
        (Some(Refusal::Unpinned(key)), Side::Dial) => unpinned_at_dial(&key),
        (Some(Refusal::Unpinned(key)), Side::Accept) => unpinned_at_accept(&key),
        (Some(Refusal::NotEd25519), _) => {
            "the certificate of the peer holds no Ed25519 key: the peer is not a podnet link"
                .to_string()
        }
        (None, Side::Dial) => "the listener refused the key of this end: add the fingerprint of this install to the allow list of the listener; podnet link status prints it".to_string(),
        (None, Side::Accept) => "the dialer refused the key of this end: the dialer pins another key; give it the fingerprint of this install in its address; podnet link status prints it".to_string(),
    };
    Some(format!(
        "the {} carrier: {handshake}: {words}",
        error.carrier
    ))
}

fn unpinned_at_dial(key: &PublicKey) -> String {
    format!(
        "the listener proved the key {}, not the key of the address: check the key of the address and --peer",
        key.display_fingerprint()
    )
}

fn unpinned_at_accept(key: &PublicKey) -> String {
    format!(
        "the dialer proved the key {}, which the allow list does not hold: add it to the file of --allow to admit it",
        key.display_fingerprint()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_comes_from_each_form_of_pod_link() {
        let cases = [
            (
                "the TLS handshake with 127.0.0.1:1: the peer's key",
                Some("127.0.0.1:1"),
            ),
            ("the TLS handshake of [::1]:2: x", Some("[::1]:2")),
            ("the acceptance of the listener at h:3: x", Some("h:3")),
            (
                "the peer at 10.0.0.1:4 refused the key of this end, SHA256:x",
                Some("10.0.0.1:4"),
            ),
            (
                "the listener at h:5 refused the key of this end, SHA256:x (Alert)",
                Some("h:5"),
            ),
            (
                "the QUIC handshake with 127.0.0.1:6: x",
                Some("127.0.0.1:6"),
            ),
            ("no place", None),
        ];
        for (text, want) in cases {
            assert_eq!(address_in(text), want, "{text}");
        }
    }
}
