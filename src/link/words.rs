//! The next steps of podnet for the failures of a carrier that the user
//! acts on. `pod-link` names the carrier, the peer, a refused key one time
//! (`SHA256:`) and the cause, with the typed cause as the source
//! (PodUtils/podcrates@T-2052 to T-2054). podnet adds the step after the
//! line of `pod-link`, and keeps the error of `pod-link` as the cause.

use pod_link::{CarrierError, CarrierErrorKind};
use pod_tls::peer::{refusal, Refusal};

/// The side of a handshake: the side that dials, or the side that accepts;
/// or the bind of a door, which has no peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Dial,
    Accept,
    Bind,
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
    /// The line of `error` and `step`. `pod-link` gives the refusal of the
    /// key of this end on `quic` a plain source, and its line has no
    /// ` (os error N)` (podcrates v0.91.0, T-3052). The walk of the chain
    /// (`text_of`) still adds the words of the I/O source with
    /// ` (os error N)`: `plain` drops the mark, and `tidy` says the
    /// repeated cause once.
    pub fn new(error: CarrierError, step: &str) -> Stepped {
        let text = pod_core::text::plain(&crate::exit::text_of(&error));
        let line = format!("{}; {step}", crate::exit::tidy(&text));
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
/// (T-719), an ICMP error of the peer of a dial (T-718: a closed port, no
/// route), or a socket of a dial that the host refused (GitHub #947). A
/// bind has no step here: `link listen` gives the step of a bind (#948).
pub fn step(error: &CarrierError, side: Side) -> Option<Step> {
    if side == Side::Bind {
        return None;
    }
    let refused = match error.kind {
        CarrierErrorKind::Refused => refusal(error),
        _ => None,
    };
    let key = match (error.kind, refused, side) {
        (CarrierErrorKind::Refused, Some(Refusal::Unpinned(_)), Side::Dial) => {
            "the listener proved another key: check the key of the address and --peer"
        }
        (CarrierErrorKind::Refused, Some(Refusal::Unpinned(_)), _) => {
            "the allow list does not hold the key: add it to the file of --allow to admit it"
        }
        (CarrierErrorKind::Refused, Some(Refusal::NotEd25519), _) => {
            "the peer is not a podnet link"
        }
        (CarrierErrorKind::KeyRefused, _, Side::Dial) => {
            "add the fingerprint of this install to the allow list of the listener; podnet link status prints it"
        }
        (CarrierErrorKind::KeyRefused, _, _) => {
            "the dialer pins another key; give it the fingerprint of this install in its address; podnet link status prints it"
        }
        // A `Refused` with no refusal of a key: the host refused the socket.
        _ => return reach(error, side).map(Step::Reach),
    };
    Some(Step::Key(key))
}

/// The step of a socket of a dial that the host refused (EACCES, EPERM).
pub const DENIED_STEP: &str = "this host refuses the socket (a seccomp or LSM rule, or a policy of the host), so no peer refused this end; give the unix carrier, or a way out through --proxy (podnet net doctor)";

/// The first I/O error of the chain of `error`: the direct source, or the
/// cause under a failure of a crate (`pod_core::Failure`).
fn io_of(error: &CarrierError) -> Option<&std::io::Error> {
    use std::error::Error as _;
    let mut next = error.source();
    while let Some(e) = next {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            return Some(io);
        }
        next = e.source();
    }
    None
}

/// The step for a socket path of the unix carrier with no listener (T-851).
const UNIX_STEP: &str = "start podnet link listen at this address, or check the path";

/// The step for an ICMP error of the peer, or for a socket that the host
/// refused, from the I/O error of the chain of `error`.
fn reach(error: &CarrierError, side: Side) -> Option<&'static str> {
    let io = io_of(error)?;
    // On the unix carrier an EACCES is the mode of the socket file.
    let denied = io.kind() == std::io::ErrorKind::PermissionDenied;
    if denied && side == Side::Dial && error.carrier != "unix" {
        return Some(DENIED_STEP);
    }
    match io.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            if side == Side::Dial && error.carrier == "unix" =>
        {
            Some(UNIX_STEP)
        }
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

    /// The line of a fault of a carrier says each cause once, with no
    /// ` (os error N)`; a refused key of `quic` has its plain source.
    #[test]
    fn the_line_of_a_stepped_fault_says_each_cause_once() {
        use std::io::Error;
        let io = CarrierError::io("tcp", "connect 127.0.0.1:9", Error::from_raw_os_error(111));
        let failure = CarrierError::with_source(
            "tcp",
            CarrierErrorKind::Refused,
            "connect to 127.0.0.1:7300 through direct",
            pod_core::Failure::io(
                pod_core::Stage::Connect,
                "connecting to 127.0.0.1:7300",
                Error::from_raw_os_error(libc::EACCES),
            ),
        );
        let key = CarrierError::new("quic", CarrierErrorKind::KeyRefused, "the listener refused");
        let cases = [
            (io, "the tcp carrier: connect 127.0.0.1:9: Connection refused; STEP"),
            (
                failure,
                "the tcp carrier: connect to 127.0.0.1:7300 through direct: connecting to 127.0.0.1:7300: Permission denied; STEP",
            ),
            (key, "the quic carrier: the listener refused; STEP"),
        ];
        for (error, want) in cases {
            assert_eq!(Stepped::new(error, "STEP").to_string(), want);
        }
    }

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
        let failure = |e: Error| {
            CarrierError::with_source(
                "tcp",
                CarrierErrorKind::Refused,
                "connect to 127.0.0.1:7300 through direct",
                pod_core::Failure::io(pod_core::Stage::Connect, "connecting to 127.0.0.1:7300", e),
            )
        };
        let bind = || {
            let addr = "127.0.0.1:81".parse().unwrap();
            CarrierError::bind("quic", addr, Error::from(ErrorKind::PermissionDenied))
        };
        let unix =
            |kind: ErrorKind| CarrierError::io("unix", "connect /run/x.sock", Error::from(kind));
        let cases: [(CarrierError, Side, Option<&str>); 15] = [
            // T-851 (GitHub #1002): a missing or refused socket of the unix
            // carrier gives the step of `link listen`.
            (
                unix(ErrorKind::NotFound),
                Side::Dial,
                Some("start podnet link listen at this address"),
            ),
            (
                unix(ErrorKind::ConnectionRefused),
                Side::Dial,
                Some("start podnet link listen at this address"),
            ),
            (unix(ErrorKind::NotFound), Side::Accept, None),
            // GitHub #947: the host refused the socket of a dial (EACCES,
            // EPERM), under a failure of a crate or as the direct source.
            (
                failure(Error::from_raw_os_error(libc::EACCES)),
                Side::Dial,
                Some("this host refuses the socket"),
            ),
            (
                io(ErrorKind::PermissionDenied),
                Side::Dial,
                Some("this host refuses the socket"),
            ),
            (
                failure(Error::from(ErrorKind::PermissionDenied)),
                Side::Accept,
                None,
            ),
            (
                CarrierError::io(
                    "unix",
                    "connect /run/x.sock",
                    Error::from(ErrorKind::PermissionDenied),
                ),
                Side::Dial,
                None,
            ),
            // A refused bind gets the step of `link listen` (#948).
            (bind(), Side::Bind, None),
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
