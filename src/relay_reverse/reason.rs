//! Why a relay command failed, in one word for a program. The list is closed:
//! `docs/relay.md` and `docs/schema/relay-failure.schema.json` have the same
//! words, and a test compares them.

use pod_proxy::DialError;
use pod_relay::reverse::node::NO_ROOM;
use pod_ways::Cause;
use pod_ws::ConnectError;

use crate::exit::{self, Fault};
use crate::told::Told;

/// One cause of a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    RelayUnreachable,
    ProxyRefused,
    NoNetwork,
    ClockWrong,
    NodeAbsent,
    NodeFull,
    Busy,
    TargetRefused,
    TargetFailed,
    NodeEnded,
    Cut,
    KeyRefused,
    PairOver,
    PairRefused,
    NameTaken,
    Mismatch,
    NoPair,
    Usage,
    NoInput,
    OsError,
    Config,
    Timeout,
    Failed,
}

/// Each reason, its word, its exit codes while no byte of the session moved, and its
/// meaning. After the first byte, each one has 74 (`podnet_core::stdio`).
pub const REASONS: [(Reason, &str, &[i32], &str); 23] = [
    (
        Reason::RelayUnreachable,
        "relay_unreachable",
        &[exit::UNAVAILABLE],
        "the relay, or the DERP server of the way, does not answer",
    ),
    (
        Reason::ProxyRefused,
        "proxy_refused",
        &[exit::UNAVAILABLE],
        "a proxy or another hop on the way refuses the connection",
    ),
    (
        Reason::NoNetwork,
        "no_network",
        &[exit::NO_HOST],
        "the name of no server resolves",
    ),
    (
        Reason::ClockWrong,
        "clock_wrong",
        &[exit::UNAVAILABLE],
        "the clock of this host is wrong",
    ),
    (
        Reason::NodeAbsent,
        "node_absent",
        &[exit::TEMPFAIL],
        "the server answers, and the node is not there or does not answer",
    ),
    (
        Reason::NodeFull,
        "node_full",
        &[exit::TEMPFAIL, exit::NO_PLACE],
        "the node is there and has no free place",
    ),
    (
        Reason::Busy,
        "busy",
        &[exit::TEMPFAIL],
        "the relay limits the requests of this address (429)",
    ),
    (
        Reason::TargetRefused,
        "target_refused",
        &[exit::UNAVAILABLE],
        "the node did not reach its target",
    ),
    (
        Reason::TargetFailed,
        "target_failed",
        &[exit::UNAVAILABLE],
        "the connection of the node to its target broke after the start",
    ),
    (
        Reason::NodeEnded,
        "node_ended",
        &[exit::UNAVAILABLE],
        "the node ended the session: it stopped, or it leaves its pair",
    ),
    (
        Reason::Cut,
        "cut",
        &[exit::UNAVAILABLE],
        "a session that had started lost its way, and no way brought it back",
    ),
    (
        Reason::KeyRefused,
        "key_refused",
        &[exit::NO_PERM],
        "one end does not allow the key of the other end",
    ),
    (
        Reason::PairOver,
        "pair_over",
        &[exit::CONFIG],
        "the pair ended, or its owner stopped it",
    ),
    (
        Reason::PairRefused,
        "pair_refused",
        &[exit::CONFIG],
        "the relay refuses the token: the pair ended, was stopped, or the token is wrong",
    ),
    (
        Reason::NameTaken,
        "name_taken",
        &[exit::CONFIG, exit::UNAVAILABLE],
        "another node has the name of the pair",
    ),
    (
        Reason::Mismatch,
        "mismatch",
        &[exit::CONFIG, exit::UNAVAILABLE],
        "the two ends do not agree on the layer, on the channel or on the suite",
    ),
    (
        Reason::NoPair,
        "no_pair",
        &[exit::UNAVAILABLE],
        "this host has no such pair",
    ),
    (
        Reason::Usage,
        "usage",
        &[exit::USAGE],
        "the command line is wrong",
    ),
    (
        Reason::NoInput,
        "no_input",
        &[exit::NO_INPUT],
        "a file that must exist is missing",
    ),
    (
        Reason::OsError,
        "os_error",
        &[exit::OS_ERROR],
        "a file of the host cannot be used",
    ),
    (
        Reason::Config,
        "config",
        &[exit::CONFIG],
        "a file or a variable cannot be used",
    ),
    (
        Reason::Timeout,
        "timeout",
        &[exit::TIMEOUT],
        "a time limit ended",
    ),
    (
        Reason::Failed,
        "failed",
        &[exit::FAILURE, exit::UNAVAILABLE],
        "another cause; the message names it",
    ),
];

impl Reason {
    /// The word for a program.
    pub fn word(self) -> &'static str {
        REASONS
            .iter()
            .find(|(reason, ..)| *reason == self)
            .map_or("failed", |(_, word, ..)| word)
    }

    /// The part of an error for a program with this reason.
    pub fn told(self) -> Told {
        let started = matches!(self, Reason::Cut | Reason::NodeEnded | Reason::TargetFailed);
        Told {
            started,
            ..Told::new(self.word())
        }
    }

    /// [`Reason::told`] of a session that had started.
    pub(crate) fn told_started(self) -> Told {
        Told {
            started: true,
            ..self.told()
        }
    }

    /// `err` with this reason.
    pub fn tell(self, err: anyhow::Error) -> anyhow::Error {
        exit::tell(err, self.told())
    }

    /// `err` with the exit class `class` and this reason.
    pub(crate) fn fault(self, class: Fault, err: anyhow::Error) -> anyhow::Error {
        self.tell(exit::fault(class, err))
    }

    /// The reason of a node that ended or refused a session with `why`.
    pub(crate) fn of_refusal(why: &str) -> Reason {
        if super::no_place(why) {
            Reason::NodeFull
        } else if why.contains(super::PAIR_ENDED) {
            // The node leaves its pair, and can come back with the next one.
            Reason::NodeAbsent
        } else if why.starts_with("the node could not reach its target")
            || why.starts_with("the node's target did not answer")
        {
            Reason::TargetRefused
        } else if pod_session::cause::is_failure(why) {
            Reason::TargetFailed
        } else {
            Reason::NodeEnded
        }
    }

    /// The reason of a failure of the end-to-end channel.
    pub(crate) fn of_channel(e: &pod_e2e::Error) -> Reason {
        use pod_e2e::{Error, Refusal};
        match e {
            Error::Refused(Refusal::NotAllowed) | Error::NodeKey(_) => Reason::KeyRefused,
            Error::Refused(Refusal::NoTarget(why)) if why.contains(super::PAIR_ENDED) => {
                Reason::NodeAbsent
            }
            Error::Refused(Refusal::NoTarget(_)) => Reason::TargetRefused,
            Error::Refused(Refusal::Other(why)) if super::no_place(why) || why == NO_ROOM => {
                Reason::NodeFull
            }
            Error::Refused(Refusal::Other(_)) => Reason::KeyRefused,
            Error::Target(_) => Reason::TargetFailed,
            Error::Io(_) | Error::Cut => Reason::NodeEnded,
            Error::Timeout(_) => Reason::Timeout,
            Error::NotChannel(_)
            | Error::Handshake(_)
            | Error::Tampered
            | Error::Malformed(_)
            | Error::NoSuite(_) => Reason::Mismatch,
        }
    }

    /// The reason of an operator socket that did not open, or of a question to
    /// the relay with no answer.
    pub(crate) fn of_connect(e: &ConnectError) -> Reason {
        if pod_relay::way_refusal::upgrade_refused(e) {
            return Reason::ProxyRefused;
        }
        if super::reach::node_offline(e).is_some() {
            return Reason::NodeAbsent;
        }
        match e {
            ConnectError::Config(_) | ConnectError::Roots(_) => Reason::Config,
            // The proxy lives, and the relay behind it does not answer it.
            ConnectError::Dial(DialError::ProxyRefused {
                status: 500..=599, ..
            }) => Reason::RelayUnreachable,
            ConnectError::Dial(DialError::ProxyRefused { .. }) => Reason::ProxyRefused,
            ConnectError::Dial(e) if e.at_proxy() => Reason::ProxyRefused,
            ConnectError::Refused { status: 407, .. } => Reason::ProxyRefused,
            ConnectError::Refused {
                status: 401 | 403, ..
            } => Reason::PairRefused,
            ConnectError::Refused { status: 429, .. } => Reason::Busy,
            ConnectError::Tls(failure)
                if failure.cut.is_none() && pod_tls::clock_refused(&failure.why) =>
            {
                Reason::ClockWrong
            }
            _ => Reason::RelayUnreachable,
        }
    }

    /// The reason of a way that failed with `cause`.
    pub(crate) fn of_cause(cause: Cause) -> Reason {
        match cause {
            Cause::Away => Reason::RelayUnreachable,
            Cause::Config => Reason::Config,
            Cause::Proxy => Reason::ProxyRefused,
            Cause::Clock => Reason::ClockWrong,
            Cause::Expired | Cause::Stopped => Reason::PairOver,
            Cause::Refused => Reason::PairRefused,
            Cause::Offline => Reason::NodeAbsent,
            Cause::Busy => Reason::Busy,
            // Only a session that runs comes to the limit of each way.
            Cause::ByteLimit => Reason::Cut,
        }
    }
}

/// The error of a request for a pair, with its class and what the relay asks.
pub(super) fn tell_pair(
    class: Fault,
    error: pod_relay::pair::PairError,
    words: impl FnOnce(pod_relay::pair::PairError) -> anyhow::Error,
) -> anyhow::Error {
    let (reason, retry_after_s) = super::presence::why_unasked(&error);
    let told = Told {
        retry_after_s,
        ..reason.told()
    };
    exit::tell(exit::fault(class, words(error)), told)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_has_one_word() {
        for (at, (reason, word, exits, meaning)) in REASONS.iter().enumerate() {
            assert_eq!(reason.word(), *word);
            assert!(!exits.is_empty() && !meaning.is_empty(), "{word}");
            let again = REASONS[at + 1..].iter().any(|(_, other, ..)| other == word);
            assert!(!again, "{word} is there two times");
        }
    }
}
