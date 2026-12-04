//! The service of a stream of a link (T-266).
//!
//! The hello admits a peer for the whole link. It binds no service. The
//! opener of a stream names the service it wants in the first line of the
//! stream, and the other end answers with one byte before any data flows:
//!
//! ```text
//! opener -> PNSVC1 NAME\n
//! other  -> one byte: 0 the stream is open, 1 no such service,
//!                     2 the origin of the service did not answer,
//!                     3 the hop limit of a forwarded stream is used up,
//!                     4 the node has no stream to give (resource limit),
//!                     5 the node has no route to the destination,
//!                     6 the allow list of the node does not grant it,
//!                     7 the stream is open and sealed (`--seal`, T-759)
//! ```
//!
//! A listener with `--seal` answers 7, a listener with no `--seal` answers
//! 0. The end of a stream (`link dial`, its SOCKS5 door) checks the answer
//! against its own `--seal`: a mismatch exits 69 before a byte of data or
//! of the handshake of `pod-e2e` flows. An opener that carries the bytes
//! for a client (the control socket) takes both answers.
//!
//! A name is 1 to 32 characters from `A-Z a-z 0-9 . _ -`. The default
//! service is [`RAW`]. The listener maps a name to a target (`--service
//! NAME=TARGET`; `--to TARGET` is the service `raw`).

use anyhow::{anyhow, Context};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::exit::{self, Fault};
use crate::link::Stream;

/// The tag at the start of the first line of a stream.
pub(crate) const TAG: &str = "PNSVC1 ";

/// The most characters of a service name.
pub const NAME_LIMIT: usize = 32;

/// The service that carries bytes to the target of `--to`.
pub const RAW: &str = "raw";

/// The answer: the stream is open.
pub const OPEN: u8 = 0;
/// The answer: the other end has no service of this name.
pub const NO_SERVICE: u8 = 1;
/// The answer: the origin of the service did not answer.
pub const NO_ORIGIN: u8 = 2;

/// The answer: the hop limit of a forwarded stream is used up.
pub const HOPS_EXCEEDED: u8 = 3;
/// The answer: the node cannot allocate a stream. The opener may try the
/// next route.
pub const RESOURCE_LIMIT: u8 = 4;
/// The answer: the node has no route to the destination of a forwarded
/// stream.
pub const NO_ROUTE: u8 = 5;

/// The answer: the allow list of the node does not grant the service, or
/// the forwarding, to the opener (T-290).
pub const FORBIDDEN: u8 = 6;

/// The answer: the stream is open, and the end that serves it seals it
/// (`--seal`): the handshake of `pod-e2e` comes next (T-759).
pub const OPEN_SEALED: u8 = 7;

/// Check a service name. A bad name exits 64.
pub fn check_name(name: &str) -> anyhow::Result<()> {
    let good = !name.is_empty()
        && name.len() <= NAME_LIMIT
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if good {
        return Ok(());
    }
    Err(exit::fault(
        Fault::Usage,
        anyhow!(
            "{name:?} is no service name: use 1 to {NAME_LIMIT} characters from A-Z a-z 0-9 . _ -"
        ),
    ))
}

/// Ask the other end of `stream` for the service `name` and wait for its
/// answer. A service that does not exist, or whose origin does not answer,
/// exits 69. The stream may be plain or sealed: the caller carries its
/// bytes for a client that seals them itself or not (the control socket,
/// `forward -L ...=peer:`). An end of the stream uses [`request_as`].
pub async fn request(stream: &mut Stream, name: &str) -> anyhow::Result<()> {
    ask(stream, name, None).await
}

/// [`request`] for the end of a stream that seals it (`sealed`, `--seal`)
/// or reads it plain. An end that serves the stream in the other form exits
/// 69 (T-759).
pub async fn request_as(stream: &mut Stream, name: &str, sealed: bool) -> anyhow::Result<()> {
    ask(stream, name, Some(sealed)).await
}

async fn ask(stream: &mut Stream, name: &str, sealed: Option<bool>) -> anyhow::Result<()> {
    check_name(name)?;
    let unavailable = |e: anyhow::Error| exit::fault(Fault::Unavailable, e);
    stream
        .write_all(format!("{TAG}{name}\n").as_bytes())
        .await
        .context("the peer ended the stream")
        .map_err(unavailable)?;
    let mut answer = [0u8; 1];
    stream
        .read_exact(&mut answer)
        .await
        .context("the peer ended the stream before it answered")
        .map_err(unavailable)?;
    answer_of(answer[0], name, sealed)
}

/// The result of the answer `answer` to a request for the service `name`,
/// for an opener that seals the stream (`Some(true)`), reads it plain
/// (`Some(false)`) or carries it in either form (`None`).
pub fn answer_of(answer: u8, name: &str, sealed: Option<bool>) -> anyhow::Result<()> {
    let unavailable = |text: String| Err(exit::fault(Fault::Unavailable, anyhow!(text)));
    match answer {
        OPEN if sealed != Some(true) => Ok(()),
        OPEN_SEALED if sealed != Some(false) => Ok(()),
        OPEN => unavailable(format!(
            "the end that serves {name:?} has no --seal: it serves plain streams only; give --seal at both ends"
        )),
        OPEN_SEALED => unavailable(format!(
            "the end that serves {name:?} has --seal: it serves sealed streams only; give --seal at both ends"
        )),
        NO_SERVICE => unavailable(format!("the peer has no service {name:?}")),
        NO_ORIGIN => unavailable(format!("the origin of the service {name:?} did not answer")),
        HOPS_EXCEEDED => unavailable(format!(
            "the hop limit of the stream for {name:?} is used up"
        )),
        RESOURCE_LIMIT => unavailable(format!("the peer has no stream to give for {name:?}")),
        NO_ROUTE => unavailable(format!("the peer has no route for {name:?}")),
        FORBIDDEN => Err(exit::fault(
            Fault::NoPermission,
            anyhow!("the peer does not grant the service {name:?} to this install"),
        )),
        other => unavailable(format!("the peer answered {other} to the service {name:?}")),
    }
}

/// Read the first line of a stream that a peer opened: the service name.
/// A line that is no request exits 69 (the peer does not speak it).
pub async fn accept(stream: &mut Stream) -> anyhow::Result<String> {
    let mut line = Vec::with_capacity(TAG.len() + NAME_LIMIT + 1);
    let mut byte = [0u8; 1];
    loop {
        stream
            .read_exact(&mut byte)
            .await
            .context("the peer ended the stream before it named a service")
            .map_err(|e| exit::fault(Fault::Unavailable, e))?;
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
        if line.len() > TAG.len() + NAME_LIMIT {
            return Err(exit::fault(
                Fault::Unavailable,
                anyhow!("the first line of the stream is too long"),
            ));
        }
    }
    let line = String::from_utf8_lossy(&line).into_owned();
    let name = line.strip_prefix(TAG).ok_or_else(|| {
        exit::fault(
            Fault::Unavailable,
            anyhow!("the stream does not start with a service request"),
        )
    })?;
    check_name(name).map_err(|e| exit::fault(Fault::Unavailable, e))?;
    Ok(name.to_string())
}

/// Send the answer to a request.
pub async fn reply(stream: &mut Stream, answer: u8) -> anyhow::Result<()> {
    stream
        .write_all(&[answer])
        .await
        .context("the peer ended the stream")
        .map_err(|e| exit::fault(Fault::Unavailable, e))
}

/// The time that a connection to the target of a protocol service (`ss`,
/// `trojan`) can take.
pub const DIAL_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// A TCP connection from this host to `host:port`, the target that a
/// stream of the protocol service `what` names. The egress policy decides
/// before the socket opens. A refusal or no answer within [`DIAL_LIMIT`]
/// exits 69; the line names the service and the target.
pub async fn dial_target(what: &str, host: String, port: u16) -> anyhow::Result<pod_core::BoxedIo> {
    let shown = pod_proxy::host::authority(&host, port);
    crate::policy::permit_fault(&host, port)
        .map_err(|e| exit::fault(Fault::Unavailable, anyhow!("the target {shown}: {e:#}")))?;
    let unavailable = |text: String| {
        exit::fault(
            Fault::Unavailable,
            anyhow!("{what}: the target {shown}: {text}"),
        )
    };
    let work = tokio::net::TcpStream::connect((host.as_str(), port));
    match tokio::time::timeout(DIAL_LIMIT, work).await {
        Err(_) => Err(unavailable(format!(
            "no answer in {} s",
            DIAL_LIMIT.as_secs()
        ))),
        Ok(Err(e)) => Err(unavailable(e.to_string())),
        Ok(Ok(tcp)) => {
            let _ = tcp.set_nodelay(true);
            Ok(Box::new(tcp))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-759, T-763: each pair of ends, with --seal or not, and the other
    /// answers: the exit code and the words of the line.
    #[test]
    fn the_answer_of_a_service_checks_the_seal_of_both_ends() {
        type Want = Option<(i32, &'static str)>;
        const PLAIN_ONLY: &str =
            "has no --seal: it serves plain streams only; give --seal at both ends";
        const SEALED_ONLY: &str =
            "has --seal: it serves sealed streams only; give --seal at both ends";
        let cases: [(u8, Option<bool>, Want); 11] = [
            (OPEN, Some(false), None),
            (OPEN_SEALED, Some(true), None),
            (OPEN, None, None),
            (OPEN_SEALED, None, None),
            (OPEN, Some(true), Some((69, PLAIN_ONLY))),
            (OPEN_SEALED, Some(false), Some((69, SEALED_ONLY))),
            (
                NO_SERVICE,
                Some(true),
                Some((69, "the peer has no service \"raw\"")),
            ),
            (NO_ORIGIN, None, Some((69, "did not answer"))),
            (NO_ROUTE, Some(false), Some((69, "no route"))),
            (FORBIDDEN, Some(true), Some((77, "does not grant"))),
            (9, None, Some((69, "the peer answered 9"))),
        ];
        for (answer, sealed, want) in cases {
            let got = answer_of(answer, RAW, sealed);
            match want {
                None => assert!(got.is_ok(), "{answer} {sealed:?}: {got:?}"),
                Some((code, words)) => {
                    let err = got.expect_err(&format!("{answer} {sealed:?}"));
                    let text = format!("{err:#}");
                    assert_eq!(exit::code_of(&err), code, "{answer} {sealed:?}: {text}");
                    assert!(text.contains(words), "{answer} {sealed:?}: {text}");
                }
            }
        }
    }
}
