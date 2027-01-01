//! `podnet link dial`.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use clap::Args;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use pod_identity::PublicKey;
use podnet::exit::{self, Fault};
use podnet::identity::{self, AllowList};
use podnet::link;
use podnet::link_announce::{self as announce, Guard, Mesh};
use podnet::mesh_announce::INTERVAL_MS;

use super::CarrierArgs;

/// The values of `--resolve`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ResolveArg {
    Peer,
    Local,
}

#[derive(Args, Debug)]
pub(crate) struct DialArgs {
    /// The address of the listener, in the form of the carrier (for `tcp`:
    /// `KEY@HOST:PORT`, with the key of the listener). A query can follow the
    /// address: `ADDRESS?key=value&key=value` (keys: carrier, tls, retry, lb,
    /// compress, pad, profile, firstflight, mtu, maxhops, poll, window, name).
    /// `pad`, `compress`, `profile` and `firstflight` need --seal; a key with
    /// no effect, a repeated key, an unknown key or a secret key (password,
    /// key, token, identity) exits 64. No message shows a value.
    #[arg(value_name = "ADDRESS")]
    pub(crate) address: String,
    #[command(flatten)]
    pub(crate) carrier: CarrierArgs,
    #[command(flatten)]
    pub(crate) resume: super::resume::ResumeArgs,
    /// The fingerprint that the listener must prove (the line that its
    /// `podnet link listen` prints). Repeat it for more than one.
    #[arg(long, value_name = "FINGERPRINT", conflicts_with = "allow")]
    pub(crate) peer: Vec<String>,
    /// An allow list file, as `link listen --allow`, of the listeners that
    /// this install trusts. Give --peer or --allow: the list is default
    /// deny, and a listener that it does not hold exits 77.
    #[arg(long, value_name = "FILE")]
    pub(crate) allow: Option<PathBuf>,
    /// The service to ask the listener for (`link listen --service`). A name
    /// of 1 to 32 characters from A-Z a-z 0-9 . _ -. A listener with no such
    /// service, or whose origin does not answer, exits 69.
    #[arg(long, value_name = "NAME", default_value = podnet::link_service::RAW)]
    pub(crate) service: String,
    /// With `--service socks5`: do not copy stdin and stdout. Listen here
    /// instead (`HOST:PORT`, or `unix:/PATH`) and serve a SOCKS5 door
    /// (also HTTP `CONNECT`) whose requests go to the service `socks5` of
    /// the peer: `CONNECT`, `BIND` (the peer listens) and `UDP ASSOCIATE`
    /// (the datagrams are frames of the command 0x83 on one stream; a name
    /// in a datagram resolves here). The door runs until a stop signal or
    /// the end of the link. No default address: give a loopback address
    /// unless other hosts may use the door.
    #[arg(long, value_name = "ADDRESS", conflicts_with_all = ["check", "announce"])]
    pub(crate) listen: Option<String>,
    /// With --listen: where a name of a `CONNECT` resolves: `peer` (the
    /// name goes to the peer, the default) or `local` (this host resolves
    /// it and the peer gets an address).
    #[arg(long, value_enum, default_value = "peer", requires = "listen")]
    pub(crate) resolve_at: ResolveArg,
    /// Send and take signed route announcements on this link (the service
    /// `announce`; see `link listen --announce`). The listener must run it
    /// too. The dialer has no control socket: it logs a dropped announcement
    /// and shows no routes.
    #[arg(long, conflicts_with = "check")]
    pub(crate) announce: bool,
    /// With --announce: the cost of the link (1 or more). Default: the RTT.
    #[arg(long, value_name = "COST", requires = "announce", value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) announce_weight: Option<u32>,
    /// With --announce: reach the service of the node with this fingerprint
    /// (as `routes` shows it), which may be many links away. The stream goes
    /// to the next hop of the best route and is opened again at each hop. The
    /// dialer waits up to 20 s for a route. A node with no route, a service
    /// that the node does not have, or a path longer than --hops exits 69.
    #[arg(long, value_name = "FINGERPRINT", requires = "announce")]
    pub(crate) node: Option<String>,
    /// With --node: the most links that the stream may cross, 1 to 16.
    #[arg(long, value_name = "N", requires = "node", default_value_t = podnet::link_forward::DEFAULT_HOPS, value_parser = clap::value_parser!(u8).range(1..=16))]
    pub(crate) hops: u8,
    /// For a service `exec-status:` of the listener: write the stdout of the
    /// program to stdout and its stderr to stderr, and exit with its exit
    /// status. A stream that ends with no status exits 69.
    #[arg(long, conflicts_with_all = ["check", "listen"])]
    pub(crate) status: bool,
    /// Connect and check the peer, print its fingerprint, and exit 0. It
    /// opens no stream. With --egress elements, first resolve and dial each
    /// element once and print the result (exit 69, naming the element, when
    /// one fails).
    #[arg(long)]
    pub(crate) check: bool,
    /// With --check: print one JSON document.
    #[arg(long, requires = "check")]
    pub(crate) json: bool,
}

/// The allow list of --peer or --allow. Exit 64 when there is none.
pub(super) fn trusted(allow: &Option<PathBuf>, peer: &[String]) -> Result<AllowList> {
    match allow {
        Some(path) => AllowList::read(path),
        None if peer.is_empty() => Err(exit::fault(
            Fault::Usage,
            anyhow!(
                "give --peer FINGERPRINT or --allow FILE: the dialer trusts no listener by default"
            ),
        )),
        None => AllowList::of_peers(peer),
    }
}

/// The time that the dialer waits for a route to the node of --node.
const ROUTE_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Open a stream to the service of the node with the fingerprint `node`.
async fn open_node(
    mesh: &Arc<Mesh>,
    node: &str,
    service: &str,
    hops: u8,
    sealed: bool,
) -> Result<(link::Stream, PublicKey)> {
    let unavailable = |e: anyhow::Error| exit::fault(Fault::Unavailable, e);
    let end = std::time::Instant::now() + ROUTE_WAIT;
    let dest = loop {
        if let Some(dest) = mesh.origin_named(node) {
            break dest;
        }
        if std::time::Instant::now() >= end {
            return Err(unavailable(anyhow!(
                "no route to the node {node} in {} s",
                ROUTE_WAIT.as_secs()
            )));
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    };
    let (stream, served_sealed) = podnet::link_forward::open_with(mesh, &dest, service, hops)
        .await
        .map_err(|e| unavailable(anyhow!("the stream to the node {node}: {e}")))?;
    let answer = if served_sealed {
        podnet::link_service::OPEN_SEALED
    } else {
        podnet::link_service::OPEN
    };
    podnet::link_service::answer_of(answer, service, Some(sealed))?;
    Ok((stream, dest))
}

/// The bytes of the stream of a dialer: the stream itself or, with --seal,
/// its sealed form (T-298), and the counters of its records (T-370). The
/// end that serves the stream must prove `expect`: the node of --node, or
/// the listener of the link.
pub(super) struct Wired {
    pub(super) io: Box<dyn super::services::Wire>,
    pub(super) shape: Option<Arc<podnet::link_record::ShapeCounters>>,
}

async fn wire(
    stream: link::Stream,
    me: &identity::Identity,
    expect: &PublicKey,
    options: Option<podnet::link_record::Options>,
) -> Result<Wired> {
    match options {
        None => Ok(Wired {
            io: Box::new(stream),
            shape: None,
        }),
        Some(options) => {
            let sealed = podnet::link_record::dial(stream, me, Some(expect), options).await?;
            let shape = Some(sealed.shape_counters());
            Ok(Wired {
                io: Box::new(sealed),
                shape,
            })
        }
    }
}

/// A read error of a sealed stream that the resume window ended.
fn is_expired(e: &std::io::Error) -> bool {
    e.get_ref()
        .is_some_and(|e| e.is::<podnet::session::ResumeExpired>())
}

pub(crate) async fn dial(mut args: DialArgs, egress: Vec<String>) -> Result<()> {
    if args.listen.is_some() && args.service != podnet::link_socks::NAME {
        return Err(exit::fault(
            Fault::Usage,
            anyhow!("--listen serves SOCKS5: give --service socks5"),
        ));
    }
    if args.listen.is_some() && args.carrier.seal {
        return Err(exit::fault(
            Fault::Usage,
            anyhow!("--listen does not seal the streams of its door yet: leave out --seal"),
        ));
    }
    let (address, plan) = super::resume::prepare(&args.address, &mut args.carrier, &args.resume)?;
    args.address = address;
    // The first carrier: an unknown name exits 64, a carrier of no build 69.
    drop(super::open_carrier(&args.carrier)?);
    let allow = trusted(&args.allow, &args.peer)?;
    let me = Arc::new(identity::create(&identity::default_dir()?)?);
    let (chain, rows) =
        super::open_chain(&egress, &args.carrier, &args.address, args.check, args.json).await?;
    let via = chain.as_ref().map(podnet::link_chain::Opened::dial);
    let dialed = super::resume::dial(
        plan.as_ref(),
        &args.carrier,
        &args.address,
        &me,
        allow.clone(),
        via,
    )
    .await?;
    let (link, peer) = (dialed.link, dialed.peer);
    // The task of the layer of --resume lives as long as the link.
    let session = dialed.session.map(|(_, end)| end);
    let grant = allow.grant(&peer).unwrap_or_default();
    let (mine, theirs) = (me.fingerprint(), peer.display_fingerprint());
    if args.check {
        if args.json {
            println!(
                "{}",
                podnet::status::stamped(serde_json::json!({
                    "carrier": args.carrier.carrier,
                    "address": args.address,
                    "fingerprint": mine,
                    "peer": theirs,
                    "elements": rows,
                }))
            );
        } else {
            println!("podnet: peer admitted   {theirs}");
        }
        link.close().await;
        return Ok(());
    }
    eprintln!("podnet: peer {theirs}, this install {mine}");
    let link = Arc::new(link);
    if let Some(listen) = &args.listen {
        return super::door::run(link, listen, args.resolve_at == ResolveArg::Local).await;
    }
    // The guard stops the announcements and ends the route at the exit.
    let mesh = args
        .announce
        .then(|| Mesh::new(me.clone(), Vec::new(), announce::now_ms()));
    let _guard = mesh.as_ref().map(|mesh| {
        tokio::spawn(announce::serve_streams_with(
            mesh.clone(),
            link.clone(),
            peer,
            args.announce_weight,
            grant,
        ));
        Guard::start(mesh, &link, peer, args.announce_weight, INTERVAL_MS)
    });
    let (stream, expect) = match (&args.node, &mesh) {
        (Some(node), Some(mesh)) => {
            open_node(mesh, node, &args.service, args.hops, args.carrier.seal).await?
        }
        _ => {
            let mut stream = link.open().map_err(link::fault)?;
            podnet::link_service::request_as(&mut stream, &args.service, args.carrier.seal).await?;
            (stream, peer)
        }
    };
    let wired = wire(stream, &me, &expect, args.carrier.record.clone()).await?;
    let shape = wired.shape;
    let (mut down, mut up) = tokio::io::split(wired.io);
    let send = tokio::spawn(async move {
        let mut stdin = podnet::stdio::stdin();
        let _ = tokio::io::copy(&mut stdin, &mut up).await;
        let _ = up.shutdown().await;
    });
    let mut stdout = podnet::stdio::output(tokio::io::stdout());
    if args.status {
        // T-403: the records of `exec-status:`.
        let code = status_records(&mut down, &mut stdout).await;
        send.abort();
        link.close().await;
        stdout.flush().await?;
        if let Some(shape) = &shape {
            eprintln!("podnet: {}", shape.line());
        }
        let code = code?;
        tokio::io::stderr().flush().await?;
        std::process::exit(code);
    }
    if let Err(e) = copy_down(&mut down, &mut stdout).await {
        send.abort();
        link.close().await;
        return Err(e);
    }
    let stdin_done = send.is_finished();
    send.abort();
    link.close().await;
    // The end of the window of --resume exits 69.
    super::resume::finish(session).await?;
    // PAD-5: the summary of the transfer, with the padded fraction.
    if let Some(shape) = &shape {
        eprintln!("podnet: {}", shape.line());
    }
    if !stdin_done {
        // A blocking read of stdin cannot be stopped, and the runtime would
        // wait for it at exit: the far end has ended the stream, so exit now.
        stdout.flush().await?;
        std::process::exit(0);
    }
    Ok(())
}

/// Copy the stream of the far end to `out` until the far end ends it (its
/// FIN). A read error is a cut stream, and the output can be cut: the end
/// of the resume window (T-301), a lost half of a split session (T-302),
/// and each other error (a reset, the end of the link with no FIN: T-761)
/// exit 69.
async fn copy_down<R, W>(down: &mut R, out: &mut W) -> Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match down.read(&mut buf).await {
            Ok(n) => n,
            Err(e) if is_expired(&e) => return Err(podnet::link_record::ended(e)),
            Err(e) if podnet::link_split::is_lost(&e) => return Err(podnet::link_split::ended(e)),
            Err(e) => {
                return Err(exit::fault(
                    Fault::Unavailable,
                    anyhow!(
                        "the link ended before the stream ended, so the output can be cut: {e}"
                    ),
                ))
            }
        };
        if n == 0 {
            return Ok(());
        }
        out.write_all(&buf[..n]).await?;
        out.flush().await?;
    }
}

/// Copy the records of `exec-status:` to stdout and stderr; the exit status
/// of the program, or exit 69 when the stream ends with no status.
async fn status_records<R, W>(down: &mut R, stdout: &mut W) -> Result<i32>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    use podnet::link_exec::{read_record, STATUS, STDERR, STDOUT};
    let mut stderr = tokio::io::stderr();
    loop {
        let record = read_record(down).await.map_err(|e| {
            exit::fault(Fault::Unavailable, e.context("the records of exec-status:"))
        })?;
        match record {
            Some((STDOUT, data)) => stdout.write_all(&data).await?,
            Some((STDERR, data)) => stderr.write_all(&data).await?,
            Some((STATUS, data)) if data.len() == 4 => {
                let code = i32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                // An exit code is 0 to 255.
                return Ok(code.clamp(0, 255));
            }
            Some((kind, _)) => {
                return Err(exit::fault(
                    Fault::Unavailable,
                    anyhow::anyhow!("a record of type {kind}: is the service exec-status:?"),
                ))
            }
            None => {
                return Err(exit::fault(
                    Fault::Unavailable,
                    anyhow::anyhow!(
                        "the stream ended with no exit status (is the service exec-status:?)"
                    ),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    /// A reader that gives `data`, then `end`: the FIN (`None`) or an error.
    struct Scripted {
        data: Option<Vec<u8>>,
        end: Option<Error>,
    }

    impl tokio::io::AsyncRead for Scripted {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if let Some(data) = self.data.take() {
                buf.put_slice(&data);
                return std::task::Poll::Ready(Ok(()));
            }
            std::task::Poll::Ready(self.end.take().map_or(Ok(()), Err))
        }
    }

    fn reader(data: &[u8], end: Option<Error>) -> Scripted {
        Scripted {
            data: Some(data.to_vec()),
            end,
        }
    }

    /// T-761: the copy of a dial ends with 0 at the FIN of the far end
    /// alone. A reset, the end of the link with no FIN and the end of the
    /// resume window exit 69, with the bytes before them copied.
    #[tokio::test]
    async fn a_cut_stream_of_a_dial_exits_69() {
        let link = |e: podnet::link::Error| Error::from(e);
        let expired = Error::other(podnet::session::ResumeExpired {
            window: std::time::Duration::from_secs(1),
            reason: "no new link".into(),
        });
        let cases: [(Option<Error>, Option<&str>); 5] = [
            (None, None),
            (
                Some(link(podnet::link::Error::CarrierEnded)),
                Some("the link ended before the stream ended"),
            ),
            (
                Some(link(podnet::link::Error::Reset {
                    id: 1,
                    code: podnet::link::ResetCode::CANCEL,
                    by_peer: true,
                })),
                Some("the output can be cut"),
            ),
            (
                Some(Error::from(ErrorKind::UnexpectedEof)),
                Some("the output can be cut"),
            ),
            (Some(expired), Some("the sealed stream ended")),
        ];
        for (end, want) in cases {
            let shown = format!("{end:?}");
            let mut down = reader(b"part", end);
            let mut out = Vec::new();
            let got = copy_down(&mut down, &mut out).await;
            assert_eq!(out, b"part", "{shown}");
            match want {
                None => assert!(got.is_ok(), "{shown}: {got:?}"),
                Some(words) => {
                    let err = got.expect_err(&shown);
                    let text = format!("{err:#}");
                    assert_eq!(exit::code_of(&err), 69, "{shown}: {text}");
                    assert!(text.contains(words), "{shown}: {text}");
                }
            }
        }
    }
}
