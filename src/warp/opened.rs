//! Whether a proxy on the way of the process opens TLS, as a session of WARP saw it.
//!
//! The key of the front door of WARP is pinned. A door that shows a certificate of
//! another issuer than WARP's side ([`crate::hop::DoorCert::Middlebox`]) proves that a
//! proxy on the way terminates TLS: it can read the TLS of each other flow of
//! that way too. A session on the direct leg proves only that this one went through
//! whole, so it takes the word back.

use std::sync::{Mutex, MutexGuard};

use crate::hop::{door_cert, door_issuer, DoorCert};

/// A proxy on the way of the process opens TLS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    /// The issuer of the certificate that it showed, when it is known.
    pub by: Option<String>,
}

static SEEN: Mutex<Option<Opened>> = Mutex::new(None);

fn seen() -> MutexGuard<'static, Option<Opened>> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What is known now; `None`: nothing.
pub fn now() -> Option<Opened> {
    seen().clone()
}

/// A session opened. `stopped`: the direct leg met a proxy that opens TLS.
/// `direct`: the session is on the direct leg.
fn session(stopped: bool, direct: bool) {
    let mut seen = seen();
    if stopped {
        seen.get_or_insert_with(Opened::default);
    } else if direct {
        *seen = None;
    }
}

/// What the end of a connect of `warp` says. `plain`: the sessions go over the way
/// of the process, with TCP on the direct leg.
pub(super) fn connected<T>(warp: &pod_warp::Warp, plain: bool, result: &anyhow::Result<T>) {
    match result {
        _ if !plain => {}
        Ok(_) => session(
            warp.direct_stopped(),
            warp.leg() == Some(pod_warp::leg::Leg::Direct),
        ),
        Err(e) => failure(&format!("{e:#}")),
    }
}

/// No session opened, with the failure `text`.
fn failure(text: &str) {
    if let Some(by) = proxy_of(text) {
        *seen() = Some(Opened { by: Some(by) });
    }
}

/// The issuer of the certificate that a proxy on the direct leg showed. The words
/// about the relay leg come after it.
fn proxy_of(text: &str) -> Option<String> {
    let direct = text.split("; and through the relay ").next()?;
    let issuer = door_issuer(direct)?;
    (door_cert(issuer) == DoorCert::Middlebox && issuer != "an unnamed issuer")
        .then(|| issuer.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a certificate of a middlebox on the direct leg says that a proxy
    /// opens TLS.
    #[test]
    fn a_door_of_another_issuer_names_the_proxy() {
        let shown = |who: &str| format!("the door showed a certificate of {who}");
        let relay = |text: &str| format!("{text}; and through the relay r: ");
        for (text, want) in [
            (shown("CN=Corp Root"), Some("CN=Corp Root")),
            (relay(&shown("CN=Corp Root")), Some("CN=Corp Root")),
            (relay("no answer") + &shown("CN=Corp Root"), None),
            (shown("CN=YE1, O=Let's Encrypt"), None),
            (shown("O=Cloudflare, Inc."), None),
            (shown("an unnamed issuer"), None),
            ("no route to the host".into(), None),
        ] {
            assert_eq!(proxy_of(&text).as_deref(), want, "{text}");
        }
    }
}
