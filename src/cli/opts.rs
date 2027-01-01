//! The options that more than one command shares: the tunnel options, the
//! output form, the options of `--detach` and the global network options.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Args;

use podnet::config::Config;
use podnet::exit::{Fault, ResultExt};
use podnet::ingress::Service;
use podnet::{Protocol, Transport};

use crate::cli::cmd::git::GitCommand;
use crate::cli::cmd::net::NetCommand;
use crate::cli::cmd::relay::RelayCommand;
use crate::cli::cmd::warp::WarpCommand;
use crate::cli::{Cli, Command};

#[derive(Args, Clone, Debug)]
pub(crate) struct TunnelOpts {
    #[command(flatten)]
    pub(crate) detach: DetachArgs,
    /// Quick-tunnel provisioning endpoint.
    #[arg(long, default_value = "https://api.trycloudflare.com", global = true)]
    pub(crate) service_url: String,
    /// User-Agent sent when provisioning.
    #[arg(long, global = true)]
    pub(crate) user_agent: Option<String>,
    /// Edge connections (1-8), for redundancy: when one is lost, the others
    /// carry the visitors. The edge chooses the connection of each request,
    /// and one request uses one connection, so more connections do not make
    /// one transfer faster. Default: ha-connections of the file of
    /// tunnel --config, else 1 for a quick tunnel and 2 for a named tunnel.
    #[arg(long, global = true, value_parser = clap::value_parser!(u8).range(1..=8))]
    pub(crate) ha_connections: Option<u8>,
    /// Edge protocol: quic (UDP 7844), http2 or h2 (TCP 7844), or auto
    /// (quic, then http2). Default: protocol of the file of tunnel --config,
    /// else auto.
    #[arg(long, global = true, value_parser = ["auto", "quic", "http2", "h2"])]
    pub(crate) protocol: Option<String>,
    /// How to reach the edge: auto (try 7844, fall back to WARP on 443), direct
    /// (port 7844), warp (carried on TCP 443) or relay. relay is HTTP/2 in a
    /// WebSocket to the relay of --relay, on TCP 443.
    #[arg(long, default_value = "auto", global = true, value_parser = ["auto", "direct", "warp", "relay"])]
    pub(crate) transport: String,
    /// The WebSocket-to-TCP relay of --transport relay: a URL, or a comma
    /// list of hosts of one deployment. The variable PODNET_RELAY_TOKEN (not
    /// PODNET_RELAY) gives a token; without it, podnet mints one.
    #[arg(long, value_name = "URL", global = true, env = "PODNET_RELAY", hide_env_values = true, default_value = podnet::ws_relay::default_relay())]
    pub(crate) relay: String,
    /// The most bytes (both directions) of one session through the relay
    /// before podnet opens a new session: bytes, or a number with k, m, g or
    /// t (KiB, MiB, GiB, TiB), at least 1MiB. It can only lower the budget of podnet (60
    /// MiB, or less under the cap that the relay publishes). The variable
    /// PODNET_RELAY_SESSION_BUDGET gives it too; the flag wins. The relay
    /// leg of WARP and the HTTP/2 edge leg of a tunnel follow it.
    #[arg(long, value_name = "SIZE", global = true)]
    pub(crate) relay_budget: Option<String>,
    /// Keep the WARP device and MASQUE key here and resume them next run.
    /// Without it, every run registers a new anonymous device.
    #[arg(long, value_name = "PATH", global = true)]
    pub(crate) warp_identity: Option<PathBuf>,
    /// The WARP MASQUE front door of `--transport warp`: IP:PORT, in place of
    /// the doors of the device record. With no IPv4 route, the IPv6 door of
    /// the record goes first.
    #[arg(long, value_name = "IP:PORT", global = true)]
    pub(crate) masque_endpoint: Option<std::net::SocketAddr>,
    /// How the next edge leg starts: staggered (when the leg before has not
    /// registered in 2 s, or at once when it fails) or serial (only after the
    /// leg before failed).
    #[arg(long, global = true, default_value = "staggered", env = "PODNET_LEG_FAILOVER", hide_env_values = true, value_parser = ["staggered", "serial"])]
    pub(crate) leg_failover: String,
    /// Do not fetch the public URL to prove reachability. Origin TLS checks
    /// stay on.
    #[arg(long, global = true)]
    pub(crate) no_verify: bool,
    /// Print a QR code for the public URL.
    #[arg(long, global = true)]
    pub(crate) qr: bool,
    /// Print the state of the tunnel as JSON lines on stdout, in place of
    /// the text lines. Each line is one object with the key "event":
    /// "ready" (url, tunnel_id, locations, and pin for share), "verified"
    /// (url), or "unverified" (url and cause). For "unverified", the fetch of
    /// the public URL did not prove it.
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// Stop this many seconds after the start, instead of at Ctrl-C (a start
    /// not done then exits 124). It also ends the verify of the public URL.
    #[arg(long, global = true)]
    pub(crate) run_for: Option<u64>,
    /// Each visitor must give this user (HTTP Basic), with the password of
    /// --auth-password-file. A visitor with no right credential gets 401
    /// and reaches no origin; the origin does not get the header. For HTTP
    /// origins and tunnel --forward (podnet connect --auth-user); not for
    /// tunnel --tcp.
    #[arg(
        long,
        value_name = "USER",
        global = true,
        env = "PODNET_AUTH_USER",
        hide_env_values = true,
        requires = "auth_password_file"
    )]
    pub(crate) auth_user: Option<String>,
    /// The file with the password of --auth-user on its first line (mode
    /// 0600).
    #[arg(
        long,
        value_name = "FILE",
        global = true,
        env = "PODNET_AUTH_PASSWORD_FILE",
        hide_env_values = true,
        requires = "auth_user"
    )]
    pub(crate) auth_password_file: Option<PathBuf>,
    /// Check the plan and stop: the flags, the config file, each origin, the
    /// files and the directories, and the edge legs. The check of an origin is
    /// a connection, and the TLS handshake for https, with no request. No
    /// Cloudflare API call, no edge connection, no file is written. Exit 0 when
    /// each check passes, 1 when a check fails. With --json, one JSON document.
    /// serve and git serve also check each --local (and --ssh) listener: a TCP
    /// address is bound with no listen and closed at once.
    #[arg(long, global = true)]
    pub(crate) check: bool,
}

/// How a tunnel command prints its state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Show {
    pub(crate) qr: bool,
    pub(crate) json: bool,
    /// The origin answers 404 for `/` as its normal answer: `serve` of a
    /// directory with no `index.html` (issue 119).
    pub(crate) root_404: bool,
    /// The tunnel has --auth-user: the verify gets 401 (issue 205).
    pub(crate) auth: bool,
}

impl TunnelOpts {
    pub(crate) fn show(&self) -> Show {
        Show {
            qr: self.qr,
            json: self.json,
            root_404: false,
            auth: self.auth_user.is_some(),
        }
    }

    pub(crate) fn apply(&self, mut config: Config) -> Result<Config> {
        config.service_url = self.service_url.clone();
        if let Some(user_agent) = &self.user_agent {
            config.user_agent = user_agent.clone();
        }
        // Issue 171: a flag wins over the file; with no flag, the value of
        // the file stays.
        if let Some(n) = self.ha_connections {
            config.ha_connections = Some(n);
        }
        if let Some(protocol) = &self.protocol {
            config.protocol = Protocol::parse(protocol)?;
        }
        config.transport = Transport::parse(&self.transport)?;
        // Issue 173: a protocol that the transport cannot carry is a usage
        // error before any network call.
        podnet::tunnel::leg_plan(config.protocol, config.transport).fault(Fault::Usage)?;
        // Issue 205: the credential in front of the tunnel.
        if let (Some(user), Some(file)) = (&self.auth_user, &self.auth_password_file) {
            if config
                .ingress
                .rules
                .iter()
                .any(|rule| matches!(rule.service, Service::Tcp(_)))
            {
                return Err(podnet::exit::fault(
                    Fault::Usage,
                    anyhow::anyhow!(
                        "--auth-user is for HTTP origins and --forward, not for a raw --tcp origin"
                    ),
                ));
            }
            config.ingress.auth = Some(
                podnet::ingress::credentials(user, file)
                    .context("--auth-password-file")
                    .fault(Fault::Config)?,
            );
        }
        if let Some(text) = &self.relay_budget {
            let bytes = podnet::ws_relay::parse_budget_flag(text).fault(Fault::Usage)?;
            podnet::ws_relay::set_session_budget(bytes);
        }
        if config.transport == Transport::Relay {
            podnet::ws_relay::set(
                podnet::ws_relay::Relay::from_env(Some(&self.relay)).fault(Fault::Usage)?,
            );
        }
        podnet::tunnel::set_warp(podnet::tunnel::WarpOptions {
            identity: self.warp_identity.clone(),
            masque_endpoint: self.masque_endpoint,
        });
        config.verify = !self.no_verify;
        config.failover = podnet::race::Failover::parse(&self.leg_failover)?;
        Ok(config)
    }
}

/// The options of a command that can run in the background (issue 70).
#[derive(Args, Clone, Debug, Default)]
pub(crate) struct DetachArgs {
    /// Run in the background: podnet prints one JSON document when the
    /// command is ready (its URL or its listen address) and exits 0. The
    /// instance keeps running when the shell or the terminal closes. podnet
    /// ps, logs, wait and stop manage it.
    #[arg(long)]
    pub(crate) detach: bool,
    /// The name of the detached instance. Default: the command and a hash
    /// of its arguments. A second start with the same name and the same
    /// arguments gives the same instance. With no --detach: register this
    /// process under the name (it is not forked and not restarted); podnet
    /// ps, logs, wait and stop see it.
    #[arg(long, value_name = "NAME")]
    pub(crate) name: Option<String>,
    /// With --detach: seconds to wait for the instance to be ready (else
    /// exit 124). The default covers the check of a new public name (180 s).
    #[arg(long, value_name = "SECS", default_value_t = 240)]
    pub(crate) ready_timeout: u64,
    /// Stop a running instance of the same name that has other arguments,
    /// and start this one (needs --detach). connect: also take a unix
    /// socket of -L that another process serves (by default, a socket that
    /// answers is refused, exit 69; a stale socket file is replaced).
    #[arg(long)]
    pub(crate) replace: bool,
    /// Do not start the instance again when it ends. Without it, a supervisor
    /// starts it again with a backoff (1 s to 30 s). It does not start it after
    /// exit 64 or 78. It does not start it after a planned end either (the
    /// limit of the run time of the command, where it has one). A quick tunnel gets a
    /// new URL; podnet ps shows it. With --name and no --detach, there is no
    /// supervisor.
    #[arg(long)]
    pub(crate) no_restart: bool,
    /// The most bytes of the log of the instance; its part before goes to
    /// NAME.log.1, with the same limit: bytes, or a number with k, m, g or t, at
    /// least 4k. Default: 1m.
    #[arg(long, value_name = "SIZE", value_parser = log_max)]
    pub(crate) log_max: Option<u64>,
}

/// The value of `--log-max`.
fn log_max(text: &str) -> Result<u64, String> {
    use pod_core::number::{check, Kind, Rule, SIZE};
    let rule = Rule::new("--log-max", SIZE, Kind::Bytes, 4096, u64::MAX);
    check(&rule, text.trim())
}

/// [`DetachArgs`] of a command that has its own `--name` (`forward`,
/// `cover`; GitHub #987): the instance name is `--instance`.
#[derive(Args, Clone, Debug, Default)]
pub(crate) struct InstanceDetachArgs {
    /// Run in the background: podnet prints one JSON document when the
    /// command is ready (its listen addresses) and exits 0. The instance
    /// keeps running when the shell or the terminal closes. podnet ps,
    /// logs, wait and stop manage it.
    #[arg(long)]
    pub(crate) detach: bool,
    /// The name of the detached instance (the --name of this command is
    /// another option). Default: the command and a hash of its arguments.
    /// With no --detach: register this process under the name; podnet ps,
    /// logs, wait and stop see it.
    #[arg(long = "instance", value_name = "NAME")]
    pub(crate) instance: Option<String>,
    /// With --detach: seconds to wait for the instance to be ready (else
    /// exit 124).
    #[arg(long, value_name = "SECS", default_value_t = 240)]
    pub(crate) ready_timeout: u64,
    /// Stop a running instance of the same name that has other arguments,
    /// and start this one (needs --detach).
    #[arg(long)]
    pub(crate) replace: bool,
    /// Do not start the instance again when it ends. Without it, a
    /// supervisor starts it again with a backoff (1 s to 30 s). With
    /// --instance and no --detach, there is no supervisor.
    #[arg(long)]
    pub(crate) no_restart: bool,
    /// The most bytes of the log of the instance; its part before goes to
    /// NAME.log.1, with the same limit: bytes, or a number with k, m, g or t, at
    /// least 4k. Default: 1m.
    #[arg(long, value_name = "SIZE", value_parser = log_max)]
    pub(crate) log_max: Option<u64>,
}

impl InstanceDetachArgs {
    /// The same options as [`DetachArgs`].
    pub(crate) fn as_detach(&self) -> DetachArgs {
        DetachArgs {
            detach: self.detach,
            name: self.instance.clone(),
            ready_timeout: self.ready_timeout,
            replace: self.replace,
            no_restart: self.no_restart,
            log_max: self.log_max,
        }
    }
}

impl DetachArgs {
    pub(crate) fn options(&self) -> podnet::detach::Options {
        podnet::detach::Options {
            name: self.name.clone(),
            ready_timeout: std::time::Duration::from_secs(self.ready_timeout.max(1)),
            replace: self.replace,
            restart: !self.no_restart,
        }
    }
}

/// Whether `--replace` works with no `--detach`: `connect -L` and
/// `relay connect --listen` take a unix socket that another process serves.
pub(crate) fn replaces_a_socket(command: &Command) -> bool {
    matches!(
        command,
        Command::Connect(_)
            | Command::Relay(crate::cli::cmd::relay::RelayArgs {
                command: RelayCommand::Connect { .. },
                ..
            })
    )
}

/// The options of --detach of a command that can run in the background.
pub(crate) fn detach_of(command: &Command) -> Option<std::borrow::Cow<'_, DetachArgs>> {
    use std::borrow::Cow;
    // GitHub #987: the commands with an own --name take --instance.
    match command {
        Command::Forward(args) => return Some(Cow::Owned(args.detach.as_detach())),
        Command::Cover(args) => return Some(Cow::Owned(args.detach.as_detach())),
        Command::Wg(args) => return crate::cli::cmd::wg::detach_of(args).map(Cow::Borrowed),
        _ => {}
    }
    borrowed_detach_of(command).map(Cow::Borrowed)
}

fn borrowed_detach_of(command: &Command) -> Option<&DetachArgs> {
    match command {
        Command::Tunnel(args) => Some(&args.common.detach),
        Command::Serve(args) => Some(&args.common.detach),
        Command::Share(args) => Some(&args.common.detach),
        Command::Demo(args) => Some(&args.common.detach),
        Command::Git(args) => match &args.command {
            GitCommand::Serve(args) => Some(&args.common.detach),
            _ => None,
        },
        // Issue 207: connect has --detach, --name and ps.
        Command::Connect(args) => Some(&args.detach),
        // T-165: the SSH relay leg.
        Command::SshRelay(args) => Some(args.detach()),
        // T-100: the router.
        Command::Route(args) => Some(&args.detach),
        Command::Warp(args) => match &args.command {
            WarpCommand::Proxy { detach, .. } => Some(detach),
            WarpCommand::Forward { detach, .. } => Some(detach),
            WarpCommand::Tun { detach, .. } => Some(detach),
            // T-109: the pod of warp exec under the supervisor.
            WarpCommand::Exec { detach, .. } => Some(detach),
            _ => None,
        },
        Command::Relay(args) => match &args.command {
            RelayCommand::Node { detach, .. } => Some(detach),
            // T-199: the flags have no effect without --listen.
            RelayCommand::Connect {
                detach,
                listen: Some(_),
                ..
            } => Some(detach),
            _ => None,
        },
        // T-128: the node of the DERP road.
        Command::Derp(args) => crate::cli::cmd::derp::detach_of(args),
        // T-265: the listener of the link.
        Command::Link(args) => crate::cli::cmd::link::detach_of(args),
        Command::Net(args) => match &args.command {
            NetCommand::Proxy(args) => Some(&args.detach),
            NetCommand::Switch(args) => Some(&args.detach),
            _ => None,
        },
        _ => None,
    }
}

/// Check the variables that each command reads, before any work: a bad
/// value is a configuration error (exit 78). `network_options` and the
/// branch of `podnet pod` in `main` call it (T-531: the pod skipped it).
pub(crate) fn variable_checks() -> Result<()> {
    if let Ok(list) = std::env::var(podnet::resolve::PINS_VARIABLE) {
        // Issue 252: a bad PODNET_RESOLVE is an error here, not a warning at the first dial.
        podnet::resolve::parse_pins(&list)
            .context(podnet::resolve::PINS_VARIABLE)
            .fault(Fault::Config)?;
    }
    podnet::ech::validate_env().fault(Fault::Config)?;
    Ok(())
}

/// The network options of `cli` for a podnet that this process starts (the
/// instance of `warp up`, T-916). A value that comes from its variable is
/// not here: the child has the variable. The start of an instance moves a
/// proxy with a password out of the arguments.
pub(crate) fn network_args(cli: &Cli, env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(path) = &cli.ca_file {
        out.extend(["--ca-file".to_string(), path.display().to_string()]);
    }
    for (flag, value, variable) in [
        ("--proxy", &cli.proxy, Some("PODNET_PROXY")),
        ("--resolve", &cli.resolve, None),
        ("--ech", &cli.ech, Some("PODNET_ECH")),
    ] {
        if let Some(value) = value {
            if variable.and_then(env).as_ref() != Some(value) {
                out.extend([flag.to_string(), value.clone()]);
            }
        }
    }
    if cli.no_proxy {
        out.push("--no-proxy".into());
    }
    if cli.ech_grease {
        out.push("--ech-grease".into());
    }
    out
}

/// Apply --proxy, --no-proxy, --resolve, --ech and --ech-grease.
pub(crate) fn network_options(cli: &Cli) -> Result<()> {
    use podnet::egress::Proxy;
    // T-060: main rewrites each --egress into its old flag before the parse.
    // T-303: link dial and link connect keep the elements of the chain.
    // T-125: wg serve keeps its way.
    let chain = matches!(&cli.command, Command::Link(a) if crate::cli::cmd::link::takes_chain(a))
        || matches!(&cli.command, Command::Wg(_));
    if let Some(spec) = cli.egress.first().filter(|_| !chain) {
        bail!("--egress {spec}: give --egress before the -- of the program");
    }
    // The pins first: the first dialer, of --proxy or --no-proxy, takes them.
    if let Some(list) = &cli.resolve {
        podnet::resolve::set_pins(list).context("--resolve")?;
    } else if let Ok(list) = std::env::var(podnet::resolve::PINS_VARIABLE) {
        podnet::resolve::parse_pins(&list)
            .context(podnet::resolve::PINS_VARIABLE)
            .fault(Fault::Config)?;
    }
    podnet::ech::configure_cli(cli.ech.as_deref(), cli.ech_grease)?;
    // T-681: a bad session budget of the relay is a usage error (64) before
    // a command starts, also for a command with no --relay-budget.
    podnet::ws_relay::budget_from_env().fault(Fault::Usage)?;
    if let Some(spec) = &cli.proxy {
        // Issue 95: a value with no scheme (PODNET_PROXY=notaurl) became
        // http://notaurl:8080, and each leg then failed on a name. The
        // proxy variables of other tools keep the lenient form.
        if !spec.contains("://") && !spec.contains("+unix:") && !spec.contains("+exec:") {
            let shown = match spec.rsplit_once('@') {
                Some((_, host)) => format!("***@{host}"),
                None => spec.clone(),
            };
            bail!(
                "--proxy (or PODNET_PROXY) {shown:?} has no scheme; give http://, https://, socks5:// or socks5h://HOST:PORT"
            );
        }
        for secret in Proxy::secret_parts(spec) {
            podnet::report::hide(&secret);
        }
        podnet::egress::set_proxy(spec).context("--proxy")?;
    } else if cli.no_proxy {
        podnet::egress::set_direct();
    }
    Ok(())
}
