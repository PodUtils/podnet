//! The next steps of podnet for the failures of a carrier that the user
//! acts on. `pod-link` names the carrier, the peer, a refused key one time
//! (`SHA256:`) and the cause, with the typed cause as the source
//! (PodUtils/podcrates@T-2052 to T-2054). podnet adds the step after the
//! line of `pod-link`, and keeps the error of `pod-link` as the cause.

use pod_link::{CarrierError, CarrierErrorKind};
use pod_tls::peer::{refusal, Refusal};

/// The side of a handshake: the side that dials, or the side that accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Dial,
    Accept,
}

/// What the user acts on: a key that a handshake refused (exit 77), or a
/// peer that cannot be reached (the class of the carrier).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Key(&'static str),
    Reach(&'static str),
}

/// A failure of a carrier with the next step of podnet: the line of
/// `pod-link` (each cause once, with no ` (os error N)`), `; ` and the step.
/// The line says each cause, so it has no source; [`Stepped::cause`] gives
/// the error of `pod-link` to a reader that looks for its type.
#[derive(Debug)]
pub struct Stepped {
    line: String,
    cause: CarrierError,
}

impl Stepped {
    /// The line of `error` and `step`. The source of a refusal of the key
    /// of this end is not named: on `quic` it is the reason of the close of
    /// the peer, with the Debug form of the TLS error of the peer.
    pub fn new(error: CarrierError, step: &str) -> Stepped {
        let line = match error.kind {
            CarrierErrorKind::KeyRefused => {
                format!("the {} carrier: {}", error.carrier, error.text())
            }
            _ => crate::exit::text_of(&error),
        };
        let line = format!("{}; {step}", pod_core::text::plain(&line));
        Stepped { line, cause: error }
    }

    /// The error of `pod-link`.
    pub fn cause(&self) -> &CarrierError {
        &self.cause
    }
}

impl std::fmt::Display for Stepped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.line)
    }
}

impl std::error::Error for Stepped {}

/// The next step for `error` on `side`, when podnet has one: a refused key
/// (T-719), or an ICMP error of the peer of a dial (T-718: a closed port,
/// no route).
pub fn step(error: &CarrierError, side: Side) -> Option<Step> {
    let key = match (error.kind, side) {
        (CarrierErrorKind::Refused, _) => match (refusal(error)?, side) {
            (Refusal::Unpinned(_), Side::Dial) => {
                "the listener proved another key: check the key of the address and --peer"
            }
            (Refusal::Unpinned(_), Side::Accept) => {
                "the allow list does not hold the key: add it to the file of --allow to admit it"
            }
            (Refusal::NotEd25519, _) => "the peer is not a podnet link",
        },
        (CarrierErrorKind::KeyRefused, Side::Dial) => {
            "add the fingerprint of this install to the allow list of the listener; podnet link status prints it"
        }
        (CarrierErrorKind::KeyRefused, Side::Accept) => {
            "the dialer pins another key; give it the fingerprint of this install in its address; podnet link status prints it"
        }
        _ => return reach(error).map(Step::Reach),
    };
    Some(Step::Key(key))
}

/// The step for an ICMP error of the peer, the direct source of `error`.
fn reach(error: &CarrierError) -> Option<&'static str> {
    use std::error::Error as _;
    let io = error.source()?.downcast_ref::<std::io::Error>()?;
    match io.kind() {
        std::io::ErrorKind::ConnectionRefused => Some(
            "no listener answers at the port: check the address and the port, and that podnet link listen runs there",
        ),
        std::io::ErrorKind::NetworkUnreachable | std::io::ErrorKind::HostUnreachable => {
            Some("no route reaches the address: check the address and the routes of this host")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each kind of fault of a carrier: the step, or none.
    #[test]
    fn each_fault_of_a_carrier_gets_its_step() {
        use std::io::{Error, ErrorKind};
        let key = pod_identity::Identity::from_seed(&[7; 32]).public();
        let io = |kind: ErrorKind| {
            CarrierError::io("quic", "the dial of 127.0.0.1:9", Error::from(kind))
        };
        let refused = CarrierError::with_source(
            "tcp",
            CarrierErrorKind::Refused,
            "the TLS handshake with h:1",
            Refusal::Unpinned(key),
        );
        let cases: [(CarrierError, Side, Option<&str>); 7] = [
            (
                io(ErrorKind::ConnectionRefused),
                Side::Dial,
                Some("no listener answers"),
            ),
            (
                io(ErrorKind::NetworkUnreachable),
                Side::Dial,
                Some("no route reaches"),
            ),
            (
                io(ErrorKind::HostUnreachable),
                Side::Dial,
                Some("no route reaches"),
            ),
            (io(ErrorKind::TimedOut), Side::Dial, None),
            (
                refused,
                Side::Dial,
                Some("check the key of the address and --peer"),
            ),
            (
                CarrierError::with_source(
                    "tcp",
                    CarrierErrorKind::Refused,
                    "h",
                    Refusal::NotEd25519,
                ),
                Side::Accept,
                Some("not a podnet link"),
            ),
            (
                CarrierError::new("udp", CarrierErrorKind::KeyRefused, "the listener refused"),
                Side::Dial,
                Some("allow list of the listener"),
            ),
        ];
        for (error, side, want) in cases {
            let got = step(&error, side).map(|s| match s {
                Step::Key(s) | Step::Reach(s) => s,
            });
            match want {
                Some(want) => assert!(got.is_some_and(|g| g.contains(want)), "{error}: {got:?}"),
                None => assert_eq!(got, None, "{error}"),
            }
        }
    }
}
