//! The services of a link end (T-266, T-291, T-292, T-294, T-295, T-296, T-297): what
//! a stream that the peer opens runs. `link listen` and `link connect`
//! share this code: the first line of the stream names the service, the
//! grant of the peer is checked, and then the service runs.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use clap::Args;
use pod_core::BoxedIo;
use pod_identity::PublicKey;
use podnet::exit::{self, Fault};
use podnet::identity::{AllowList, Grant, Identity};
use podnet::link;
use podnet::link::Link;
use podnet::link_announce::{self as announce, Mesh};
use podnet::link_ctl::{Hub, Slot};
use podnet::link_record::{self as record, Options as RecordOptions};
use podnet::link_service as service;
use podnet::relay_reverse::Target;

/// The most services of one end.
const MAX_SERVICES: usize = 16;

/// The time that a connection to a target can take.
const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// The name of the Shadowsocks service (T-294, the feature `ss`).
const SHADOWSOCKS: &str = "ss";

/// The name of the Trojan service (T-295, the feature `trojan`).
const TROJAN: &str = "trojan";

/// The flags that name the services of an end.
#[derive(Args, Debug, Default)]
pub(crate) struct ServiceArgs {
    /// A service of this listener: NAME=TARGET, with a NAME of 1 to 32
    /// characters from A-Z a-z 0-9 . _ - and a TARGET as in link listen --to. A peer
    /// reaches it with `link dial --service NAME` or `peer:FINGERPRINT/NAME`.
    /// The service `socks5` takes no target: `--service socks5` makes this
    /// end the server side of SOCKS5 (CONNECT, and UDP as frames on the stream with the
    /// command 0x83; a name resolves here; BIND listens here on the loopback or --socks-bind-ip; command 3 gets reply 7).
    /// The service `http` takes no target either: `--service http` makes
    /// this end an HTTP proxy (`CONNECT` and absolute form, one request for
    /// each stream, 16 KiB of head at most). A target is the name of
    /// another service of this listener; there is no DNS lookup.
    /// Repeat it: 16 services at most.
    ///
    /// A TARGET `exec:/ABS/PATH` runs a program for each stream (no shell):
    /// its stdin and stdout are the stream and its stderr goes to the log.
    /// Give its arguments with --exec-arg, its environment with --exec-env
    /// (the environment is empty beyond the names given) and its user with
    /// --exec-user (root only). A TARGET `exec-status:/ABS/PATH` runs the
    /// program in the same way. The peer gets its stdout, its stderr and its
    /// exit status as records (`link dial --status`).
    ///
    /// A TARGET `jobs:/ABS/DIR` is a queue of jobs (`podnet offline job
    /// submit`). A stream to the service runs each job of the queue one
    /// time (no shell; the environment of --exec-env only; 1 MiB of stdout
    /// and of stderr at most, the rest counted; 10 minutes at most), sends
    /// one line for each job that ran (ID stdout KEPT CUT stderr KEPT CUT
    /// OUTCOME), and ends. `podnet offline job collect` gives the result.
    /// A second stream while the queue runs gets the answer 4.
    ///
    /// The service `ss` takes no target: `--service ss` makes this end a
    /// Shadowsocks server of the AEAD form (SIP004; the build feature ss).
    /// The key METHOD:PASSWORD comes from the file in
    /// PODNET_SHADOWSOCKS_SERVICE_KEY_FILE or from
    /// PODNET_SHADOWSOCKS_SERVICE_KEY, never from the command line.
    ///
    /// The service `trojan` takes no target: `--service trojan` makes this
    /// end a Trojan server (TLS 1.3; the build feature trojan). The
    /// password comes from the file in PODNET_TROJAN_SERVICE_PASSWORD_FILE
    /// or from PODNET_TROJAN_SERVICE_PASSWORD; the certificate chain and its
    /// key are the PEM files in PODNET_TROJAN_SERVICE_CERT and
    /// PODNET_TROJAN_SERVICE_CERT_KEY.
    #[arg(long, value_name = "NAME=TARGET")]
    pub(crate) service: Vec<String>,
    /// The address where `BIND` of the service `socks5` listens (default
    /// 127.0.0.1). Give a public address only when the incoming connections
    /// must come from the network.
    #[arg(long, value_name = "IP")]
    pub(crate) socks_bind_ip: Option<String>,
    /// An argument of the program of the service NAME: NAME=ARG. Repeat it
    /// for each argument, in order (64 at most for each service).
    #[arg(long, value_name = "NAME=ARG")]
    pub(crate) exec_arg: Vec<String>,
    /// A name of the environment that the program of the service NAME gets
    /// from this process: NAME=VAR. No other variable passes.
    #[arg(long, value_name = "NAME=VAR")]
    pub(crate) exec_env: Vec<String>,
    /// The user of the program of the service NAME: NAME=USER. It needs
    /// root; without it the listener exits 64.
    #[arg(long, value_name = "NAME=USER")]
    pub(crate) exec_user: Vec<String>,
}

/// What a service does with its streams.
pub(super) enum Service {
    /// Copy the bytes to a target (`raw` and each `NAME=TARGET`).
    Target(Target),
    /// Serve SOCKS5 on the stream (`--service socks5`, T-291).
    Socks5(IpAddr),
    /// Serve an HTTP proxy on the stream (`--service http`, T-292).
    Http,
    /// Run a program for each stream (`--service NAME=exec:/PATH`, T-296).
    Exec(podnet::link_exec::Spec),
    /// Run the queue of jobs at each stream (`--service NAME=jobs:/DIR`,
    /// T-688).
    Jobs(podnet::link_jobs::Spec),
    /// Serve Shadowsocks on the stream (`--service ss`, T-294).
    #[cfg(feature = "ss")]
    Shadowsocks(Arc<podnet::link_ss::Server>),
    /// Serve Trojan on the stream (`--service trojan`, T-295).
    #[cfg(feature = "trojan")]
    Trojan(Arc<podnet::link_trojan::Server>),
}

impl std::fmt::Display for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Service::Target(target) => write!(f, "{target}"),
            Service::Socks5(_) => f.write_str("socks5"),
            Service::Http => f.write_str("http"),
            Service::Exec(spec) => write!(f, "{spec}"),
            Service::Jobs(spec) => write!(f, "{spec}"),
            #[cfg(feature = "ss")]
            Service::Shadowsocks(server) => write!(f, "{server}"),
            #[cfg(feature = "trojan")]
            Service::Trojan(server) => write!(f, "{server}"),
        }
    }
}

/// The services of a listener: a name and what its streams do.
pub(super) type Services = Arc<BTreeMap<String, Service>>;

/// The services of --to and --service. A bad name, a bad target, a
/// duplicate name or more than 16 services exits 64.
pub(super) fn services_of(
    to: Option<&str>,
    args: &ServiceArgs,
    announce: bool,
) -> Result<BTreeMap<String, Service>> {
    let usage = |text: String| exit::fault(Fault::Usage, anyhow!(text));
    let target =
        |text: &str, flag: &str| Target::parse(text).map_err(|e| usage(format!("{flag}: {e}")));
    let mut out = BTreeMap::new();
    if let Some(text) = to {
        out.insert(
            service::RAW.to_string(),
            Service::Target(target(text, "--to")?),
        );
    }
    for item in &args.service {
        if item == podnet::link_socks::NAME || item == podnet::link_http::NAME {
            let kind = if item == podnet::link_http::NAME {
                Service::Http
            } else {
                Service::Socks5(bind_ip(args)?)
            };
            if out.insert(item.clone(), kind).is_some() {
                return Err(usage(format!("--service {item}: given twice")));
            }
            continue;
        }
        if item == SHADOWSOCKS || item == TROJAN {
            let found = match item == TROJAN {
                true => trojan()?,
                false => shadowsocks()?,
            };
            if out.insert(item.clone(), found).is_some() {
                return Err(usage(format!("--service {item}: given twice")));
            }
            continue;
        }
        let (name, text) = item.split_once('=').ok_or_else(|| {
            usage(format!(
                "--service {item:?}: give NAME=TARGET (or `socks5`, `http`, `ss` or `trojan` with no target)"
            ))
        })?;
        service::check_name(name)?;
        if name == podnet::link_socks::NAME
            || name == podnet::link_http::NAME
            || name == SHADOWSOCKS
            || name == TROJAN
        {
            return Err(usage(format!(
                "--service {name}: the service {name} takes no target: give `--service {name}`"
            )));
        }
        let found = if let Some(program) = text.strip_prefix(podnet::link_exec::STATUS_PREFIX) {
            Service::Exec(exec_of(args, name, program)?.framed())
        } else if let Some(program) = text.strip_prefix(podnet::link_exec::PREFIX) {
            Service::Exec(exec_of(args, name, program)?)
        } else if let Some(dir) = text.strip_prefix(podnet::link_jobs::PREFIX) {
            let env = values_of(&args.exec_env, name);
            Service::Jobs(podnet::link_jobs::Spec::new(
                dir,
                env.into_iter().map(String::from).collect(),
            )?)
        } else {
            Service::Target(target(text, &format!("--service {name}"))?)
        };
        if out.insert(name.to_string(), found).is_some() {
            return Err(usage(format!(
                "--service {name}: the service {name:?} has two targets (--to is the service raw)"
            )));
        }
    }
    for (flag, list) in [
        ("--exec-arg", &args.exec_arg),
        ("--exec-env", &args.exec_env),
        ("--exec-user", &args.exec_user),
    ] {
        for item in list {
            let name = item.split_once('=').map_or("", |(n, _)| n);
            let jobs = flag == "--exec-env" && matches!(out.get(name), Some(Service::Jobs(_)));
            if !jobs && !matches!(out.get(name), Some(Service::Exec(_))) {
                return Err(usage(format!(
                    "{flag} {item:?}: give NAME=VALUE for a service NAME with an exec: target"
                )));
            }
        }
    }
    if announce && out.contains_key(announce::NAME) {
        return Err(usage(format!(
            "--service {}: this name is the stream of --announce",
            announce::NAME
        )));
    }
    if announce && out.contains_key(podnet::link_forward::NAME) {
        return Err(usage(format!(
            "--service {}: this name is the stream of a forwarded stream (--announce)",
            podnet::link_forward::NAME
        )));
    }
    if out.len() > MAX_SERVICES {
        return Err(usage(format!(
            "a listener has {MAX_SERVICES} services at most"
        )));
    }
    Ok(out)
}

/// The Shadowsocks service, with its key from the environment. A build
/// with no feature `ss` exits 69; a missing or bad key exits 64.
#[cfg(feature = "ss")]
fn shadowsocks() -> Result<Service> {
    let key = podnet::link_ss::Key::from_env(&|name| std::env::var(name).ok())?;
    Ok(Service::Shadowsocks(Arc::new(
        podnet::link_ss::Server::new(key),
    )))
}

#[cfg(not(feature = "ss"))]
fn shadowsocks() -> Result<Service> {
    podnet::build_features::require(SHADOWSOCKS)?;
    Err(anyhow!("the feature {SHADOWSOCKS} is off"))
}

/// The Trojan service, with its password and its certificate from the
/// environment. A build with no feature `trojan` exits 69; a missing or bad
/// password, certificate or key exits 64 (66 for a file that cannot be
/// read).
#[cfg(feature = "trojan")]
fn trojan() -> Result<Service> {
    let server = podnet::link_trojan::Server::from_env(&|name| std::env::var(name).ok())?;
    Ok(Service::Trojan(Arc::new(server)))
}

#[cfg(not(feature = "trojan"))]
fn trojan() -> Result<Service> {
    podnet::build_features::require(TROJAN)?;
    Err(anyhow!("the feature {TROJAN} is off"))
}

/// The address of `--socks-bind-ip`. A bad address exits 64.
fn bind_ip(args: &ServiceArgs) -> Result<IpAddr> {
    match &args.socks_bind_ip {
        None => Ok(IpAddr::from([127, 0, 0, 1])),
        Some(text) => text.parse().map_err(|_| {
            exit::fault(
                Fault::Usage,
                anyhow!("--socks-bind-ip {text:?} is no IP address"),
            )
        }),
    }
}

/// The values of the flag `list` (NAME=VALUE) for the service `name`.
fn values_of<'a>(list: &'a [String], name: &str) -> Vec<&'a str> {
    list.iter()
        .filter_map(|i| i.split_once('=').filter(|(n, _)| *n == name))
        .map(|(_, v)| v)
        .collect()
}

/// What a listener needs to seal the streams that reach it (`--seal`).
#[derive(Clone)]
pub(super) struct Seal {
    pub(super) me: Arc<Identity>,
    /// The keys that may seal a stream to this end: the allow list.
    pub(super) allow: AllowList,
    pub(super) options: RecordOptions,
}

/// The bytes of a stream, as the service sees them: the stream itself or its
/// sealed form.
pub(super) trait Wire: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Wire for T {}

/// The stream of a service: plain, or sealed (`--seal`).
enum Io<'a> {
    Plain(&'a mut link::Stream),
    Sealed(record::Sealed),
}

macro_rules! each {
    ($self:ident, $io:ident => $call:expr) => {
        match $self.get_mut() {
            Io::Plain($io) => $call,
            Io::Sealed($io) => $call,
        }
    };
}

impl tokio::io::AsyncRead for Io<'_> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        each!(self, io => std::pin::Pin::new(io).poll_read(cx, buf))
    }
}

impl tokio::io::AsyncWrite for Io<'_> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        each!(self, io => std::pin::Pin::new(io).poll_write(cx, buf))
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        each!(self, io => std::pin::Pin::new(io).poll_flush(cx))
    }
    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        each!(self, io => std::pin::Pin::new(io).poll_shutdown(cx))
    }
}

/// Answer OPEN, then run `serve` over the stream. With --seal, the two ends
/// run the end-to-end handshake first, and `serve` gets the sealed stream
/// (T-298).
async fn over<'a, Fut: std::future::Future<Output = Result<()>>>(
    stream: &'a mut link::Stream,
    seal: Option<&Seal>,
    serve: impl FnOnce(Io<'a>) -> Fut,
) -> Result<()> {
    // T-759: the answer says whether this end seals the stream.
    let Some(seal) = seal else {
        service::reply(stream, service::OPEN).await?;
        return serve(Io::Plain(stream)).await;
    };
    service::reply(stream, service::OPEN_SEALED).await?;
    let shape = seal
        .options
        .shape
        .clone()
        .unwrap_or_else(record::ShapeCounters::new);
    let out = record::accept_with(
        stream,
        &seal.me,
        &seal.allow,
        seal.options.clone(),
        |sealed| serve(Io::Sealed(sealed)),
    )
    .await?;
    // PAD-5: the summary of the sealed side of a transfer.
    eprintln!("podnet: {}", shape.line());
    out
}

/// The program of the service `name`, from `--exec-*`.
fn exec_of(args: &ServiceArgs, name: &str, program: &str) -> Result<podnet::link_exec::Spec> {
    let own = |list: &[String]| -> Vec<String> {
        values_of(list, name)
            .into_iter()
            .map(String::from)
            .collect()
    };
    let users = values_of(&args.exec_user, name);
    if users.len() > 1 {
        return Err(exit::fault(
            Fault::Usage,
            anyhow!("--exec-user: the service {name:?} has two users"),
        ));
    }
    podnet::link_exec::Spec::new(
        program,
        own(&args.exec_arg),
        own(&args.exec_env),
        users.first().copied(),
    )
}

/// Read the service of a stream, connect to its target, and copy the
/// stream to the connection and back.
pub(super) async fn bridge(
    stream: &mut link::Stream,
    (services, hub): (&BTreeMap<String, Service>, &Hub),
    announced: Option<(Arc<Mesh>, Arc<Link>, Option<u32>)>,
    peer: PublicKey,
    (grant, refusals): (&Grant, &podnet::link_ctl::Refusals),
    seal: Option<&Seal>,
) -> Result<()> {
    let mut name = service::accept(stream).await?;
    if let Some((mesh, link, weight)) = announced {
        if name == announce::NAME {
            announce::receive_stream(mesh, link, peer, weight, stream).await;
            return Ok(());
        }
        // A stream for another node goes on; a stream for this node is a
        // request for its service.
        if name == podnet::link_forward::NAME {
            let counted = || refusals.forward();
            match podnet::link_forward::accept_with(&mesh, stream, grant.may_forward(), counted)
                .await?
            {
                podnet::link_forward::Arrived::Local(local) => name = local,
                podnet::link_forward::Arrived::Done => return Ok(()),
            }
        }
    }
    // One decision for each OPEN: the grant of the peer, then the service.
    if !grant.allows_service(&name) {
        refusals.service();
        service::reply(stream, service::FORBIDDEN).await?;
        tracing::warn!(peer = %peer.display_fingerprint(), service = %name, "a stream is refused: no grant");
        return Ok(());
    }
    // A service of a client of the control socket (`accept`) is a unix target.
    let registered = hub.claimed(&name).map(|p| Service::Target(Target::Unix(p)));
    let Some(found) = services.get(&name).or(registered.as_ref()) else {
        service::reply(stream, service::NO_SERVICE).await?;
        return Err(anyhow!(
            "the peer asked for the service {name:?}, which this listener does not have"
        ));
    };
    let target = match found {
        Service::Target(target) => target,
        Service::Exec(spec) => {
            let running = match podnet::link_exec::start(&name, spec) {
                Ok(running) => running,
                Err((answer, err)) => {
                    service::reply(stream, answer).await?;
                    return Err(err);
                }
            };
            return over(stream, seal, |io| running.pump(io)).await;
        }
        Service::Jobs(spec) => return jobs(stream, seal, spec.clone()).await,
        Service::Socks5(bind_ip) => {
            return over(stream, seal, |io| {
                podnet::link_socks::serve_with(io, *bind_ip)
            })
            .await;
        }
        Service::Http => {
            let resolve = resolver(services);
            return over(stream, seal, |io| podnet::link_http::serve(io, resolve)).await;
        }
        #[cfg(feature = "ss")]
        Service::Shadowsocks(server) => {
            return over(stream, seal, |io| podnet::link_ss::serve(server, io)).await;
        }
        #[cfg(feature = "trojan")]
        Service::Trojan(server) => {
            return over(stream, seal, |io| podnet::link_trojan::serve(server, io)).await;
        }
    };
    let mut io = match connect(target).await {
        Ok(io) => io,
        Err(err) => {
            service::reply(stream, service::NO_ORIGIN).await?;
            return Err(err);
        }
    };
    over(stream, seal, |mut wire| async move {
        tokio::io::copy_bidirectional(&mut wire, &mut io).await?;
        Ok(())
    })
    .await
}

/// The service `jobs` (T-688): take the queue as its one runner, answer
/// OPEN, run each job, and send the line of each job that ran. A queue
/// that another runner holds gets the answer 4; a queue that cannot be
/// read gets the answer 2.
async fn jobs(
    stream: &mut link::Stream,
    seal: Option<&Seal>,
    spec: podnet::link_jobs::Spec,
) -> Result<()> {
    let opened = tokio::task::spawn_blocking(move || spec.runner()).await?;
    let runner = match opened {
        Ok(runner) => runner,
        Err((answer, err)) => {
            service::reply(stream, answer).await?;
            return Err(err);
        }
    };
    over(stream, seal, |mut io| async move {
        use tokio::io::AsyncWriteExt;
        let lines = tokio::task::spawn_blocking(move || podnet::link_jobs::run(&runner)).await?;
        let (lines, failed) = match lines {
            Ok(lines) => (lines, None),
            Err(err) => (vec![format!("error: {err:#}")], Some(err)),
        };
        for line in lines {
            io.write_all(format!("{line}\n").as_bytes()).await?;
        }
        io.shutdown().await?;
        failed.map_or(Ok(()), Err)
    })
    .await
}

/// The names that the service `http` reaches: each service with a target.
fn resolver(services: &BTreeMap<String, Service>) -> podnet::link_http::Resolver {
    use podnet::link_http::Origin;
    let map: BTreeMap<String, Origin> = services
        .iter()
        .filter_map(|(name, service)| match service {
            Service::Target(Target::Tcp { host, port }) => {
                Some((name.clone(), Origin::Tcp(host.clone(), *port)))
            }
            Service::Target(Target::Unix(path)) => Some((name.clone(), Origin::Unix(path.clone()))),
            _ => None,
        })
        .collect();
    Arc::new(move |name| map.get(name).cloned())
}

/// A connection to `target`. A name resolves with the resolver of this
/// host, and no proxy is used: the service is on this host or its network.
async fn connect(target: &Target) -> Result<BoxedIo> {
    // EGRESS-3 and EGRESS-4: the target of a service is a destination of
    // the deployment's policy, checked before the socket opens.
    if let Target::Tcp { host, port } = target {
        podnet::policy::permit_fault(host, *port)?;
    }
    let work = async {
        Ok::<BoxedIo, std::io::Error>(match target {
            Target::Tcp { host, port } => {
                let s = tokio::net::TcpStream::connect((host.as_str(), *port)).await?;
                let _ = s.set_nodelay(true);
                Box::new(s)
            }
            Target::Unix(path) => Box::new(tokio::net::UnixStream::connect(path).await?),
        })
    };
    tokio::time::timeout(CONNECT_LIMIT, work)
        .await
        .map_err(|_| anyhow!("no answer from {target} in {} s", CONNECT_LIMIT.as_secs()))?
        .with_context(|| format!("connecting to {target}"))
}

/// What the task of each stream that a peer opens needs.
pub(super) struct Streams {
    pub(super) hub: Arc<Hub>,
    pub(super) services: Services,
    pub(super) grant: Grant,
    pub(super) peer: PublicKey,
    pub(super) shown: String,
    /// The route announcements, for a listener with `--announce`.
    pub(super) mesh: Option<(Arc<Mesh>, Arc<Link>, Option<u32>)>,
    /// Seal the streams that reach a service (`--seal`).
    pub(super) seal: Option<Seal>,
}

impl Streams {
    /// Serve one stream that the peer opened, in its own task.
    pub(super) fn spawn(&self, stream: link::Stream, slot: &Slot) {
        slot.count_accepted();
        // `close-stream` of the control socket names the stream by its id.
        let tracked = slot.track(&stream);
        let refusals = slot.refusals();
        let (hub, services, grant) = (self.hub.clone(), self.services.clone(), self.grant.clone());
        let (peer, shown, mesh) = (self.peer, self.shown.clone(), self.mesh.clone());
        // PACE-3 and PAD-5: the session owns the pacer and the counters, so
        // a forwarded port gets both and the instance reports them.
        let seal = self.seal.clone().map(|mut seal| {
            seal.options.shape = Some(slot.shape());
            seal
        });
        tokio::spawn(async move {
            let mut stream = stream;
            tokio::select! {
                done = bridge(&mut stream, (&services, &hub), mesh, peer, (&grant, &refusals), seal.as_ref()) => {
                    if let Err(err) = done {
                        // Tell the opener that the stream is over.
                        let _ = tokio::io::AsyncWriteExt::shutdown(&mut stream).await;
                        hub.note_error(&format!("a stream of {shown} ended: {err:#}"));
                        tracing::warn!(peer = shown, error = %format!("{err:#}"), "a stream ended");
                    }
                }
                _ = tracked.cancelled() => stream.reset(link::ResetCode::CANCEL),
            }
        });
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn link_targets_name_the_accepted_form() {
        for (value, error) in [
            ("host:80", None),
            ("[::1]:80", None),
            ("unix:/p", None),
            ("::1:80", Some("brackets")),
            ("tcp:h:1", Some("host:port or unix:/path")),
            ("udp:h:1", Some("host:port or unix:/path")),
            ("h", Some("host:port or unix:/path")),
        ] {
            for to in [true, false] {
                let mut args = ServiceArgs::default();
                if !to {
                    args.service.push(format!("web={value}"));
                }
                let result = services_of(to.then_some(value), &args, false);
                match error {
                    None => assert!(result.is_ok(), "{value}"),
                    Some(hint) => {
                        let text = result.err().expect(value).to_string();
                        let flag = if to { "--to" } else { "--service web" };
                        assert!(
                            text.contains(flag) && text.contains(value) && text.contains(hint),
                            "{text}"
                        );
                    }
                }
            }
        }
    }
}
