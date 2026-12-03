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
//!                     6 the allow list of the node does not grant it
//! ```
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
/// exits 69.
pub async fn request(stream: &mut Stream, name: &str) -> anyhow::Result<()> {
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
    match answer[0] {
        OPEN => Ok(()),
        NO_SERVICE => Err(exit::fault(
            Fault::Unavailable,
            anyhow!("the peer has no service {name:?}"),
        )),
        NO_ORIGIN => Err(exit::fault(
            Fault::Unavailable,
            anyhow!("the origin of the service {name:?} did not answer"),
        )),
        HOPS_EXCEEDED => Err(exit::fault(
            Fault::Unavailable,
            anyhow!("the hop limit of the stream for {name:?} is used up"),
        )),
        RESOURCE_LIMIT => Err(exit::fault(
            Fault::Unavailable,
            anyhow!("the peer has no stream to give for {name:?}"),
        )),
        NO_ROUTE => Err(exit::fault(
            Fault::Unavailable,
            anyhow!("the peer has no route for {name:?}"),
        )),
        FORBIDDEN => Err(exit::fault(
            Fault::NoPermission,
            anyhow!("the peer does not grant the service {name:?} to this install"),
        )),
        other => Err(exit::fault(
            Fault::Unavailable,
            anyhow!("the peer answered {other} to the service {name:?}"),
        )),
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
