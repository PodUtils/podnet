//! `podnet link`: a link between two installs over a carrier (T-265).

mod connect;
mod dial;
mod door;
mod info;
mod keyed;
pub(crate) mod listen;
mod p2p;
mod query;
mod resume;
pub(crate) mod services;
mod swap;

use keyed::{h2, tcp, ws};
use query::apply_query;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use clap::{Args, Subcommand};

use pod_identity::PublicKey;
use pod_link::Carrier;
use podnet::carriers::{self, Options};
use podnet::hello;
use podnet::identity::{AllowList, Identity};
use podnet::link::{Door, Link, Settings};
use podnet::link_ctl::{Control, Hub};

use crate::cli::opts::DetachArgs;

#[derive(Args, Debug)]
#[command(subcommand_required = true, arg_required_else_help = false)]
pub(crate) struct LinkArgs {
    #[command(subcommand)]
    pub(crate) command: LinkCommand,
}

/// The flags that choose and set a carrier.
#[derive(Args, Debug, Clone)]
pub(crate) struct CarrierArgs {
    /// The carrier (`podnet link carriers` lists them). `tcp` (build feature
    /// `tcp`) runs TLS 1.3 and pins the Ed25519 key of each end: listen at
    /// `IP:PORT`, dial `KEY@HOST:PORT`. `ws` (feature `ws`) and `h2`
    /// (feature `h2`) pin the keys in the same way over a WebSocket and
    /// over one POST of HTTP/2: dial `KEY@wss://HOST[:PORT]/PATH` and
    /// `KEY@https://HOST[:PORT]/PATH`. `quic` (feature `quic`) is one
    /// stream of a QUIC connection with the same pins: listen at `IP:PORT`
    /// (UDP), dial `KEY@HOST:PORT`. `udp` (feature `udp`) is KCP over UDP
    /// with the same pins and addresses; `?kcp-nodelay=1` turns on the
    /// nodelay of KCP (unfair to other flows). `poll`, `sse`, `chunked` and
    /// `httppoll` (feature `poll`) carry the link in requests of HTTP/1.1
    /// over TLS with the same pins: listen at `IP:PORT`, dial
    /// `KEY@https://HOST[:PORT]/PATH`; `?poll=N` sets the hold of a long
    /// poll. `dns` (feature `dns`) carries the link in query names and TXT
    /// answers: listen at `IP:PORT` with --dns-zone, dial `KEY@ZONE`. `icmp`
    /// (feature `icmp`) carries the link in the data of ICMP echo messages
    /// on a raw socket (CAP_NET_RAW, --allow-raw icmp): listen at an IPv4
    /// address, dial `KEY@HOST`. `s3` (feature `s3`) carries the link in
    /// objects of a bucket of the S3 API, TLS 1.3 above them with the same
    /// pins: listen at `BUCKET[/PREFIX]`, dial `KEY@BUCKET[/PREFIX]`, both
    /// with --s3-endpoint. `serial` is AX.25 in KISS framing on a serial
    /// line, point-to-point, 256-byte frames, a window of 4 and a
    /// timeout from the baud rate; give --carrier serial:PATH[,BAUD], or
    /// --carrier serial and the address serial:PATH[,BAUD]. `hf` is an
    /// ARDOP or VARA modem on a serial line at 300 to 3000 bit/s. It is
    /// half duplex, with a busy signal and a turnaround, and the ARQ of
    /// the modem; give --carrier hf:PATH[,BPS]. A key that is refused
    /// exits 77.
    #[arg(long, value_name = "NAME", default_value = "unix")]
    pub(crate) carrier: String,
    /// One session over two carriers: the bytes of the dialer go up on
    /// this carrier, the bytes of the listener come down on
    /// --down-carrier. The address is `UP|DOWN`, the address of each half
    /// in the form of its carrier. The hello proves the keys on the
    /// session. A half that fails, or is silent for 30 s, ends the session
    /// at each end with `up-carrier lost` or `down-carrier lost` (exit 69);
    /// no half takes over the bytes of the other.
    #[arg(
        long,
        value_name = "NAME",
        requires = "down_carrier",
        conflicts_with = "carrier"
    )]
    pub(crate) up_carrier: Option<String>,
    /// The carrier of the bytes of the listener of a split session (see
    /// --up-carrier).
    #[arg(long, value_name = "NAME", requires = "up_carrier")]
    pub(crate) down_carrier: Option<String>,
    /// The unix carrier accepts a peer of another uid. Each end checks the
    /// uid of the other end (SO_PEERCRED), so give the flag at both ends.
    /// Without it, a peer of another uid is refused (exit 69).
    #[arg(long)]
    pub(crate) allow_other_uid: bool,
    /// The bytes of each ring of the memory carrier: 65536 to 67108864
    /// (64 KiB to 64 MiB). Default 1048576.
    #[arg(long, value_name = "BYTES")]
    pub(crate) ring: Option<usize>,
    /// Seal each stream end to end: the two ends of a stream run the handshake
    /// of `pod-e2e` with their keys and send AEAD records (chacha20-poly1305 or
    /// aes-256-gcm, agreed). A hop between them (a mesh node that forwards the
    /// stream) sees ciphertext only. Give it at both ends: a listener with
    /// --seal serves sealed streams only, and a dialer with --seal opens sealed
    /// streams only; with --seal at one end only, the dialer exits 69. A
    /// suite that does not match exits 78; a key that is refused exits 77.
    /// The query keys `pad=on`, `compress=snappy`, `profile=NAME` and
    /// `firstflight=BYTES` need it. `profile` selects the
    /// padding distribution, the first-flight target, the pacer and the
    /// entropy band of one kind of traffic (page-load, video-call, terminal,
    /// file-transfer); `pad=on` stays the fixed-bucket path. The local door
    /// (`link dial --listen`) and the control socket do not seal yet.
    #[arg(long)]
    pub(crate) seal: bool,
    /// The options of the sealed records, from the query of the address.
    #[arg(skip)]
    pub(crate) record: Option<podnet::link_record::Options>,
    /// The dns carrier: the UDP address of the server (a resolver or the
    /// authoritative server of the zone) that a dial sends its queries to.
    /// Default: the first nameserver of /etc/resolv.conf, port 53.
    #[arg(long, value_name = "IP:PORT")]
    pub(crate) dns_server: Option<std::net::SocketAddr>,
    /// The dns carrier: the zone that a listener serves as an authoritative
    /// server (the dialer gives it in KEY@ZONE).
    #[arg(long, value_name = "ZONE")]
    pub(crate) dns_zone: Option<String>,
    /// The s3 carrier: the endpoint of the S3 API,
    /// `http[s]://HOST[:PORT][/PATH]`. There is no default.
    #[arg(long, value_name = "URL")]
    pub(crate) s3_endpoint: Option<String>,
    /// The s3 carrier: the region of the signature. Default `us-east-1`.
    #[arg(long, value_name = "REGION")]
    pub(crate) s3_region: Option<String>,
    /// The s3 carrier: a profile file with the key of the bucket (section
    /// AWS_PROFILE, else `default`). Without it, the key comes from
    /// AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY (and AWS_SESSION_TOKEN),
    /// else from AWS_SHARED_CREDENTIALS_FILE or ~/.aws/credentials. No key
    /// exits 77; a key that the bucket refuses exits 77.
    #[arg(long, value_name = "FILE")]
    pub(crate) s3_credentials: Option<PathBuf>,
    /// The s3 carrier: the reader removes each object that it read, and a
    /// listener the open object of each session. Off by default, as the
    /// bucket can be shared.
    #[arg(long)]
    pub(crate) s3_prune: bool,
    /// Allow a carrier that opens a raw socket: `icmp` needs
    /// `--allow-raw icmp` (else exit 64), and CAP_NET_RAW or uid 0 (else
    /// exit 69).
    #[arg(long, value_name = "CARRIER", value_parser = ["icmp"])]
    pub(crate) allow_raw: Vec<String>,
    /// How long the writer of the link holds small writes, so that they
    /// share one write to the carrier: `Nms` or `Ns`, 0 to 1s. Default 0:
    /// each write goes at once. The end of a stream sends at once; a flush
    /// does not end the wait. A slow carrier (`udp`, `dns`, `icmp`, `hf`)
    /// sends fewer records with a linger of some milliseconds.
    #[arg(long, value_name = "DURATION", value_parser = linger_of, default_value = "0")]
    pub(crate) link_linger: std::time::Duration,
    /// What the query of the address gives to a carrier of
    /// `podnet::link_keyed`.
    #[arg(skip)]
    pub(crate) tune: podnet::link_keyed::Tune,
    /// The address that the flag `--carrier serial:PATH[,BAUD]` or
    /// `--carrier hf:PATH[,BPS]` holds. The value in the flag is the whole
    /// address of the carrier, and the positional address is then unused.
    #[arg(skip)]
    pub(crate) spec_address: Option<String>,
}

impl CarrierArgs {
    /// Move `serial:PATH[,BAUD]` and `hf:PATH[,BPS]` from `--carrier` into
    /// [`Self::spec_address`], and leave the name in `--carrier`.
    pub(crate) fn normalize(&mut self) {
        for name in ["serial", "hf"] {
            let prefix = format!("{name}:");
            if self.carrier.starts_with(&prefix) {
                self.spec_address = Some(std::mem::take(&mut self.carrier));
                self.carrier = name.to_string();
                return;
            }
        }
    }

    /// The settings of the link of this command: the default settings of
    /// `pod-link` with `--link-linger`.
    pub(crate) fn link_settings(&self) -> Settings {
        Settings {
            linger: self.link_linger,
            ..Settings::default()
        }
    }

    pub(crate) fn options(&self) -> Options {
        let base = Options::default();
        Options {
            allow_other_uid: self.allow_other_uid,
            ring: self.ring.unwrap_or(base.ring),
        }
    }
}

/// The value of `--link-linger`: `Nms` or `Ns` (a bare `0` is no linger),
/// at most `pod_link::MAX_LINGER` (1 s). Another value is a usage error.
fn linger_of(text: &str) -> std::result::Result<std::time::Duration, String> {
    let (digits, millis) = match (text.strip_suffix("ms"), text.strip_suffix('s')) {
        (Some(digits), _) => (digits, 1),
        (None, Some(digits)) => (digits, 1000),
        (None, None) if text == "0" => (text, 1),
        (None, None) => {
            return Err(format!(
                "{text:?} has no unit: give Nms or Ns, for example 20ms"
            ))
        }
    };
    let n: u64 = digits
        .parse()
        .map_err(|_| format!("{text:?} is not a duration: give Nms or Ns, for example 20ms"))?;
    let linger = std::time::Duration::from_millis(n.saturating_mul(millis));
    let settings = Settings {
        linger,
        ..Settings::default()
    };
    settings.check().map_err(|e| e.to_string())?;
    Ok(linger)
}

/// The carriers that carry the key of this install in their handshake:
/// [`dial_peer`] and [`listen_door`] build them from the key and the allow
/// list.
const KEYED: [&str; 3] = ["tcp", "ws", "h2"];

/// The carrier that a command opens: a carrier of the registry, or one of
/// the [`KEYED`] carriers that needs the key of this install.
pub(super) enum Chosen {
    Plain(Box<dyn Carrier>),
    Keyed(&'static str),
    /// A carrier of `podnet::link_keyed`, with its tune.
    Peer(&'static str, podnet::link_keyed::Tune),
    /// A split session (`--up-carrier`, `--down-carrier`): the names of
    /// the two halves, the tune and the options.
    Split(Box<Halves>),
}

/// The two halves of a split session.
pub(super) struct Halves {
    up: String,
    down: String,
    tune: podnet::link_keyed::Tune,
    options: Options,
}

impl Halves {
    fn split(&self, me: &Identity, allow: &AllowList) -> Result<pod_link::split::Split> {
        let half =
            |name: &str| podnet::link_split::half(name, &self.tune, me, allow, &self.options, None);
        Ok(pod_link::split::Split::new(
            half(&self.up)?,
            half(&self.down)?,
        ))
    }
}

/// The names of the carriers that `args` opens: one, or the two halves of
/// a split session.
fn names_of(args: &CarrierArgs) -> Vec<String> {
    match (&args.up_carrier, &args.down_carrier) {
        (Some(up), Some(down)) => vec![up.clone(), down.clone()],
        _ => vec![args.carrier.clone()],
    }
}

/// Check the name of one half: the build has its feature (else exit 69),
/// a raw carrier has its word (else exit 64), the name is known (else
/// exit 64).
fn check_half(name: &str, args: &CarrierArgs) -> Result<()> {
    if KEYED.contains(&name) {
        return podnet::build_features::require(name);
    }
    if podnet::link_keyed::NAMES.contains(&name) {
        let feature = podnet::link_keyed::feature_of(name).unwrap_or(name);
        podnet::build_features::require(feature)?;
        return podnet::link_keyed::allow_raw(name, &args.allow_raw);
    }
    carriers::open(name, &args.options()).map(drop)
}

/// The carrier `args` names. A name that is unknown exits 64; a carrier
/// that this build leaves out exits 69.
pub(super) fn open_carrier(args: &CarrierArgs) -> Result<Chosen> {
    if let (Some(up), Some(down)) = (&args.up_carrier, &args.down_carrier) {
        check_half(up, args)?;
        check_half(down, args)?;
        return Ok(Chosen::Split(Box::new(Halves {
            up: up.clone(),
            down: down.clone(),
            tune: args.tune.clone(),
            options: args.options(),
        })));
    }
    if let Some(spec) = &args.spec_address {
        return Ok(Chosen::Plain(carriers::open_spec(
            &args.carrier,
            spec,
            &args.options(),
        )?));
    }
    if let Some(name) = KEYED.iter().find(|n| **n == args.carrier) {
        podnet::build_features::require(name)?;
        return Ok(Chosen::Keyed(name));
    }
    let keyed = &podnet::link_keyed::NAMES;
    if let Some(name) = keyed.iter().find(|n| **n == args.carrier) {
        let feature = podnet::link_keyed::feature_of(name).unwrap_or(name);
        podnet::build_features::require(feature)?;
        podnet::link_keyed::allow_raw(name, &args.allow_raw)?;
        return Ok(Chosen::Peer(name, args.tune.clone()));
    }
    Ok(Chosen::Plain(carriers::open(
        &args.carrier,
        &args.options(),
    )?))
}

/// Connect to `address` and prove the peer. A carrier with no key of its own
/// (unix, memory) runs the hello above it. `tcp` proves the key in the TLS
/// handshake, and `address` is `KEY@HOST:PORT`.
pub(super) async fn dial_peer(
    carrier: Chosen,
    address: &str,
    me: &Identity,
    allow: AllowList,
    via: Option<Arc<dyn podnet::network::Dial>>,
    settings: Settings,
) -> Result<(Link, PublicKey)> {
    match carrier {
        Chosen::Plain(carrier) => {
            let link = podnet::link::dial(&*carrier, address, settings).await?;
            let peer = hello::dial(&link, me, allow).await?;
            Ok((link, peer))
        }
        Chosen::Peer(name, tune) => {
            podnet::link_keyed::dial(name, &tune, me, &allow, address, settings).await
        }
        Chosen::Split(halves) => {
            let split = halves.split(me, &allow)?;
            podnet::link_split::dial(&split, me, allow, address, settings).await
        }
        Chosen::Keyed("ws") => ws::dial(me, allow, address, via, settings).await,
        Chosen::Keyed("h2") => h2::dial(me, allow, address, via, settings).await,
        Chosen::Keyed(_) => tcp::dial(me, allow, address, via, settings).await,
    }
}

/// The chain of the `--egress` elements of `link dial` and `link connect`
/// (T-303), checked and up before the carrier opens. `None` with no element.
/// With `check`, resolve and dial each element once first, and print the
/// result (`json`: the documents are returned in the second value instead).
/// Only the `tcp` carrier opens a network connection: a chain with another
/// carrier exits 64.
pub(super) async fn open_chain(
    egress: &[String],
    carrier: &CarrierArgs,
    address: &str,
    check: bool,
    json: bool,
) -> Result<(Option<podnet::link_chain::Opened>, Vec<serde_json::Value>)> {
    if egress.is_empty() {
        return Ok((None, Vec::new()));
    }
    if carrier.carrier != "tcp" {
        return Err(podnet::exit::fault(
            podnet::exit::Fault::Usage,
            anyhow::anyhow!(
                "--egress: the {} carrier opens no network connection; a chain is for the tcp carrier",
                carrier.carrier
            ),
        ));
    }
    let plan = podnet::link_chain::Plan::parse(egress, address)?;
    let mut docs = Vec::new();
    if check {
        let rows = plan.check().await?;
        for row in &rows {
            if !json {
                println!("{}", row.line(plan.len()));
            }
            docs.push(row.json());
        }
    }
    Ok((Some(plan.open().await?), docs))
}

/// True for the commands that take a chain of `--egress` elements.
pub(crate) fn takes_chain(args: &LinkArgs) -> bool {
    matches!(args.command, LinkCommand::Dial(_) | LinkCommand::Connect(_))
}

/// Listen at `address`. `tcp` takes the clients of `allow` in its handshake.
pub(super) async fn listen_door(
    carrier: Chosen,
    address: &str,
    me: &Identity,
    allow: &AllowList,
) -> Result<Door> {
    match carrier {
        // GitHub #944: the door keeps its carrier (the `memory` carrier
        // closes its doors at its drop).
        Chosen::Plain(carrier) => podnet::link::listen(&*carrier, address)
            .await
            .map(|door| door.keeping(carrier)),
        Chosen::Peer(name, tune) => podnet::link_keyed::listen(name, &tune, me, allow, address)
            .await
            .map_err(|err| bind_words(name, err, address)),
        Chosen::Split(halves) => {
            podnet::link_split::listen(&halves.split(me, allow)?, address).await
        }
        Chosen::Keyed(name) => {
            let door = match name {
                "ws" => ws::listen(me, allow, address).await,
                "h2" => h2::listen(me, allow, address).await,
                _ => tcp::listen(me, allow, address).await,
            };
            door.map_err(|err| bind_words(name, err, address))
        }
    }
}

/// GitHub #858 (T-723) and #948: a refused bind of a carrier names the
/// address of the command (`pod-link`, PodUtils/podcrates@T-1973) and gets
/// the step of podnet for a TCP or a UDP listener. Another error, and a
/// carrier with no IP address (unix, memory, serial), stay as they are.
pub(super) fn bind_words(carrier: &str, err: anyhow::Error, address: &str) -> anyhow::Error {
    let stream = match carrier {
        "tcp" | "ws" | "h2" | "poll" | "sse" | "chunked" | "httppoll" => true,
        "quic" | "udp" | "dns" => false,
        _ => return err,
    };
    podnet::net::carrier_bind_fault_of(stream, address, err)
}

#[derive(Subcommand, Debug)]
pub(crate) enum LinkCommand {
    /// Listen at an address of a carrier. A peer must prove its key, and the
    /// allow list (--allow) must hold it, before it can open a stream. Print
    /// the address (for the unix carrier: the path and its mode 0600) and
    /// the fingerprint of this install. Each stream of an admitted peer goes
    /// to --to. A second listener at a live address exits 69; a peer that
    /// the list does not hold exits 77 at its side.
    Listen(listen::ListenArgs),
    /// Connect to a listener, prove this key, and check the key of the
    /// listener against --peer or --allow. Then copy stdin and stdout over
    /// one stream. A listener that is not allowed exits 77.
    Dial(dial::DialArgs),
    /// Connect to a listener, prove this key, check the key of the listener
    /// against --peer or --allow, and hold the link. With --check: connect,
    /// check, print and exit 0, and start no control socket. Other programs
    /// open streams of the link through its control socket:
    /// `peer:FINGERPRINT/SERVICE` as a network (podnet forward -L
    /// LISTEN=peer:FINGERPRINT/SERVICE). The control verbs reconnect and rotate
    /// (podnet link reconnect, rotate) make a new link to the same peer. The
    /// command ends when no link is left (exit 69) or at a stop signal. --name
    /// is 1 to 32 characters from a-z 0-9 -, unique among the live links (a
    /// duplicate exits 64). It is bound to the fingerprint of the peer: another
    /// key under the same name exits 77.
    Connect(connect::ConnectArgs),
    /// Show the fingerprint of this install and the link instances that run
    /// (podnet ps lists the other instances). With a NAME, show that
    /// instance only. For an instance with a control socket, status asks the
    /// socket for the links it holds (peer, streams, counters) and shows them
    /// under `live`; if the socket does not answer, status shows the record.
    Status {
        /// The name of a link instance (podnet ps). Default: each one.
        name: Option<String>,
        /// Make the key of this install when there is none (mode 0600 in the
        /// state directory). Without it, status writes nothing.
        #[arg(long)]
        create: bool,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
        /// Ask this control socket only (the `control` of the ready
        /// document of an instance). A wrong token exits 77, and a socket
        /// that does not answer exits 69.
        #[arg(long, value_name = "PATH")]
        control: Option<PathBuf>,
        /// The token file of --control. Default: PATH.token.
        #[arg(long, value_name = "FILE", requires = "control")]
        token_file: Option<PathBuf>,
    },
    /// Show the local view of a mesh: the nodes (fingerprint, name, last seq,
    /// hops, services) and the edges (peer, cost, last probe, state). The
    /// announcements of a listener (link listen --announce) taught them. Ask the control
    /// socket of that listener (mode 0600; there is no network endpoint).
    /// --json prints the document; --metrics prints the counters as Prometheus
    /// text. The view holds 4096 nodes, 64 edges for each node and 256 KiB;
    /// `truncated` counts what was cut. A listener (link listen) without --announce exits 69;
    /// a wrong token exits 77.
    Mesh {
        /// The control socket of the listener: unix:/PATH.
        #[arg(long, value_name = "unix:PATH")]
        control: String,
        /// The token file of --control. Default: PATH.token.
        #[arg(long, value_name = "FILE")]
        token_file: Option<PathBuf>,
        /// Print one JSON document.
        #[arg(long, conflicts_with = "metrics")]
        json: bool,
        /// Print the counters as Prometheus text.
        #[arg(long)]
        metrics: bool,
        /// Show at most N nodes (a lower limit than 4096).
        #[arg(long, value_name = "N")]
        max_nodes: Option<u64>,
        /// Show at most N edges for each node (a lower limit than 64).
        #[arg(long, value_name = "N")]
        max_edges: Option<u64>,
    },
    /// Stop a link instance that runs in the background. First end each
    /// link of the instance through its control socket (the verb
    /// close-link), so that the peers get a GOAWAY; then SIGTERM, and
    /// SIGKILL after --timeout. The listener removes its unix socket.
    Close {
        /// The name of the link instance (podnet link status).
        name: String,
        /// Seconds to wait before SIGKILL.
        #[arg(long, default_value_t = 10)]
        timeout: u64,
    },
    /// Make a new link to the peer of a link instance that dialed
    /// (`link connect`), through its control socket. Each reconnect makes a
    /// new session: it resets the open streams (each is named in the verb
    /// answer), ends the link, and dials again with the same key. A listener
    /// exits 69. The new link must prove the key of the old one.
    Reconnect {
        /// The name of the link instance (podnet link status).
        name: String,
        /// The id of one link. Default: each link that is up.
        #[arg(long, value_name = "ID")]
        link: Option<u64>,
    },
    /// Move a link instance that dialed to a new link, with no stream lost:
    /// dial a new link first, send the streams that open from now on to it,
    /// and end the old link when its streams end. A listener exits 69.
    Rotate {
        /// The name of the link instance (podnet link status).
        name: String,
        /// The id of one link. Default: each link that is up.
        #[arg(long, value_name = "ID")]
        link: Option<u64>,
    },
    /// Carry a TCP stream to a peer: the direct path first, and a TURN relay
    /// (turn://HOST[:PORT], with PODNET_TURN_USER and
    /// PODNET_TURN_PASSWORD_FILE) when the direct path is refused or times
    /// out. It prints the path that carried the flow and the allocation
    /// lifetime.
    P2p(p2p::P2pArgs),
    /// List the carriers of this build, with the flags of each and whether
    /// this host can use it. A carrier that this host cannot use gives its
    /// reason. For the TCP and UDP carriers, a bind of 127.0.0.1:0 and a TCP
    /// connect to 127.0.0.1:1 ask the host which sockets it allows; a host
    /// that allows a dial and not a listener gives `dial only`.
    Carriers {
        #[command(flatten)]
        carrier: CarrierArgs,
        /// Print one JSON document: {"carriers": [...]}.
        #[arg(long)]
        json: bool,
        /// Include registered third-party roads with cost class and last-verified date.
        #[arg(long)]
        third_party: bool,
    },
}

/// Start the control socket of an instance at `explicit`, else at
/// `link-PID-NONCE.ctl` in the run directory. A host with no run directory runs
/// with no socket (the ready document says `control: null`); an explicit
/// path that cannot be used exits 69 or 71.
pub(crate) fn start_control(hub: &Arc<Hub>, explicit: Option<&Path>) -> Result<Option<Control>> {
    let path = match explicit {
        Some(path) => path.to_path_buf(),
        None => match podnet::instances::run_dir() {
            // T-545: the pid and a nonce; a pid is not unique across PID
            // namespaces that share the run directory.
            Ok(dir) => podnet_core::state::temp::random_path(
                &dir,
                &format!("link-{}-", std::process::id()),
                ".ctl",
            ),
            Err(err) => {
                tracing::warn!(error = %format!("{err:#}"), "no control socket: there is no run directory");
                return Ok(None);
            }
        },
    };
    Control::start(&path, hub.clone()).map(Some)
}

/// The options of --detach of `link listen` and `link connect`.
pub(crate) fn detach_of(args: &LinkArgs) -> Option<&DetachArgs> {
    match &args.command {
        LinkCommand::Listen(listen) => Some(&listen.detach),
        LinkCommand::Connect(connect) => Some(&connect.detach),
        _ => None,
    }
}

/// `podnet link`.
pub(crate) async fn link(args: LinkArgs, egress: Vec<String>) -> Result<()> {
    match args.command {
        LinkCommand::Listen(args) => listen::listen(args).await,
        LinkCommand::Dial(args) => dial::dial(args, egress).await,
        LinkCommand::Connect(args) => connect::connect(args, egress).await,
        LinkCommand::Status {
            name,
            json,
            create,
            control,
            token_file,
        } => {
            let ask = info::Ask {
                name: name.as_deref(),
                json,
                create,
                control: control.as_deref(),
                token_file: token_file.as_deref(),
            };
            info::status(ask).await
        }
        LinkCommand::Mesh {
            control,
            token_file,
            json,
            metrics,
            max_nodes,
            max_edges,
        } => {
            let ask = info::MeshAsk {
                control: &control,
                token_file: token_file.as_deref(),
                json,
                metrics,
                max_nodes,
                max_edges,
            };
            info::mesh(ask).await
        }
        LinkCommand::Close { name, timeout } => info::close(&name, timeout).await,
        LinkCommand::Reconnect { name, link } => swap::swap("reconnect", &name, link).await,
        LinkCommand::Rotate { name, link } => swap::swap("rotate", &name, link).await,
        LinkCommand::Carriers {
            carrier,
            json,
            third_party,
        } => {
            if third_party {
                carriers_with_third_party(&carrier.options(), json)
            } else {
                info::carriers(&carrier.options(), json)
            }
        }
        LinkCommand::P2p(args) => p2p::p2p(args).await,
    }
}

fn carriers_with_third_party(options: &Options, json: bool) -> Result<()> {
    let reports = carriers::report(options);
    let third_party = carriers::third_party_roads();
    if json {
        let carrier_docs: Vec<serde_json::Value> = reports
            .iter()
            .map(|r| {
                serde_json::json!({
                    "name": r.name, "cost": r.cost, "address": r.address,
                    "built": r.built, "available": r.available.is_ok(),
                })
            })
            .collect();
        let road_docs: Vec<serde_json::Value> = third_party.iter().map(|r| r.to_json()).collect();
        println!(
            "{}",
            podnet::status::stamped(serde_json::json!({
                "carriers": carrier_docs,
                "third_party_roads": road_docs,
            }))
        );
        return Ok(());
    }
    reports.iter().for_each(|r| println!("{}", r.line()));
    third_party.iter().for_each(|r| println!("{}", r.line()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(allow_other_uid: bool, ring: Option<usize>) -> CarrierArgs {
        CarrierArgs {
            carrier: "unix".into(),
            up_carrier: None,
            down_carrier: None,
            allow_other_uid,
            ring,
            seal: false,
            record: None,
            dns_server: None,
            dns_zone: None,
            s3_endpoint: None,
            s3_region: None,
            s3_credentials: None,
            s3_prune: false,
            allow_raw: Vec::new(),
            link_linger: std::time::Duration::ZERO,
            tune: Default::default(),
            spec_address: None,
        }
    }

    /// T-692: each value of --link-linger, and the settings of the link.
    #[test]
    fn the_linger_of_the_link_takes_0_to_1s() {
        let ms = std::time::Duration::from_millis;
        let cases: [(&str, Result<std::time::Duration, &str>); 9] = [
            ("0", Ok(ms(0))),
            ("0ms", Ok(ms(0))),
            ("20ms", Ok(ms(20))),
            ("1s", Ok(ms(1000))),
            ("1000ms", Ok(ms(1000))),
            ("1001ms", Err("give 0 to 1s")),
            ("2s", Err("give 0 to 1s")),
            ("20", Err("no unit")),
            ("fast", Err("no unit")),
        ];
        for (text, want) in cases {
            match (linger_of(text), want) {
                (Ok(got), Ok(want)) => assert_eq!(got, want, "{text}"),
                (Err(got), Err(want)) => assert!(got.contains(want), "{text}: {got}"),
                (got, want) => panic!("{text}: {got:?}, not {want:?}"),
            }
        }
        let mut chosen = args(false, None);
        chosen.link_linger = ms(20);
        assert_eq!(chosen.link_settings().linger, ms(20));
        assert_eq!(
            Settings {
                linger: std::time::Duration::ZERO,
                ..chosen.link_settings()
            },
            Settings::default()
        );
    }

    #[test]
    fn the_flags_reach_the_options_of_the_carriers() {
        let default = Options::default();
        assert!(!args(false, None).options().allow_other_uid);
        assert!(args(true, None).options().allow_other_uid);
        assert_eq!(args(false, None).options().ring, default.ring);
        assert_eq!(args(false, Some(65536)).options().ring, 65536);
    }
}
