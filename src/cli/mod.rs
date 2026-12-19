//! The command line of the binary: the parse, the dispatch and the parts
//! that more than one command uses. Only the binary declares this module:
//! it has no public path.

pub(crate) mod argv;
pub(crate) mod cmd;
pub(crate) mod help;
pub(crate) mod opts;
pub(crate) mod signals;
pub(crate) mod start;
pub(crate) mod way;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use podnet::exit::Fault;

use cmd::agent::{agent, AgentCommand};
use cmd::autostart::{autostart, AutostartArgs};
use cmd::bench::{bench, BenchArgs};
use cmd::ci::{ci, CiArgs};
use cmd::components::{components, ComponentsArgs};
use cmd::connect::{connect, ConnectArgs};
use cmd::cover::{cover, CoverArgs};
use cmd::forge::{forge, ForgeArgs};
use cmd::git::{git, GitArgs};
use cmd::host::{DoctorArgs, ManArgs, PortsArgs, QrArgs, UpdateArgs};
use cmd::instances::{instances_logs, instances_ps, instances_stop, instances_wait};
use cmd::link::{link, LinkArgs};
use cmd::net::{net, NetArgs};
use cmd::offline::{offline, OfflineArgs};
use cmd::relay::{relay, RelayArgs};
use cmd::serve::{serve, ServeArgs};
use cmd::service::{service, ServiceArgs};
use cmd::share::{demo, share, DemoArgs, ShareArgs};
use cmd::sidecar::{sidecar, SidecarArgs};
use cmd::ssh_relay::{ssh_relay, SshRelayArgs};
use cmd::tunnel::{tunnel, TunnelArgs};
use cmd::warp::{warp, WarpArgs};

#[derive(Parser, Debug)]
#[command(
    name = "podnet",
    version = concat!(env!("CARGO_PKG_VERSION"), " (", env!("PODNET_BUILD_COMMIT"), ")"),
    about = "Bring your own network to hosts with strong network limits: tunnels, WARP, pods, router, relays, virtual networks and file serving"
)]
pub(crate) struct Cli {
    /// A file of TLS roots (PEM). podnet uses only these roots for each
    /// connection that it opens as a client, except with --tor: then the
    /// custom CA adds to the default roots (the public WebPKI roots and the
    /// system bundle). Without it, podnet reads SSL_CERT_FILE, else
    /// podnet-ca.pem beside the binary, the system bundle and the
    /// compiled-in roots. A file of --ca-file that cannot be used exits 78
    /// before any work; a file of SSL_CERT_FILE, in each command that opens
    /// a TLS connection.
    #[arg(long, global = true, value_name = "PATH")]
    pub(crate) ca_file: Option<PathBuf>,
    /// The proxy for each connection: http://, https:// (TLS to the proxy,
    /// with the roots of --ca-file), socks5:// or socks5h://
    /// [user:password@]host[:port]. A proxy on a unix socket:
    /// socks5h+unix:/PATH (or socks5h://unix:/PATH). A proxy at the stdin
    /// and stdout of a command, one for each connection (as ProxyCommand of
    /// SSH): http+exec:COMMAND or socks5h+exec:COMMAND. Without it, podnet
    /// reads HTTPS_PROXY and ALL_PROXY (no +exec: there). NO_PROXY names
    /// the targets that do not use a proxy. PODNET_PROXY gives the same
    /// value, and keeps a password out of the command line. Percent-encode
    /// / ? # @ : in the user and the password.
    #[arg(
        long,
        global = true,
        value_name = "URL",
        conflicts_with = "no_proxy",
        env = "PODNET_PROXY",
        hide_env_values = true
    )]
    pub(crate) proxy: Option<String>,
    /// Use no proxy, also when HTTPS_PROXY or ALL_PROXY is set.
    #[arg(long, global = true)]
    pub(crate) no_proxy: bool,
    /// Use a Cloudflare tunnel with a socks-proxy origin as the way out:
    /// HOST is the public host name of the tunnel, for example
    /// NAME.trycloudflare.com. A comma-separated list gives a primary host
    /// and backup hosts. podnet opens one WebSocket stream to Cloudflare for
    /// each connection and speaks SOCKS5 to the origin on it, with no local
    /// listener. The proxy of --proxy or the proxy variables carries the TLS
    /// to Cloudflare; the TLS of WARP stays inside the stream. A tunnel
    /// behind Cloudflare Access needs a service token.
    /// PODNET_CLOUDFLARE_ACCESS gives the same value.
    #[arg(
        long,
        global = true,
        value_name = "HOST",
        env = "PODNET_CLOUDFLARE_ACCESS",
        hide_env_values = true
    )]
    pub(crate) cloudflare_access: Option<String>,
    /// The file of the Client ID of a service token of Cloudflare Access for
    /// --cloudflare-access (mode 0600). The variable
    /// PODNET_CLOUDFLARE_ACCESS_CLIENT_ID_FILE gives the same value. Give
    /// both files of the service token, or neither.
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        env = "PODNET_CLOUDFLARE_ACCESS_CLIENT_ID_FILE",
        hide_env_values = true
    )]
    pub(crate) cloudflare_access_client_id_file: Option<PathBuf>,
    /// The file of the Client Secret of a service token of Cloudflare Access
    /// for --cloudflare-access (mode 0600). The variable
    /// PODNET_CLOUDFLARE_ACCESS_CLIENT_SECRET_FILE gives the same value. Give
    /// both files of the service token, or neither.
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        env = "PODNET_CLOUDFLARE_ACCESS_CLIENT_SECRET_FILE",
        hide_env_values = true
    )]
    pub(crate) cloudflare_access_client_secret_file: Option<PathBuf>,
    /// Route each connection through the Tor network, with no account and no
    /// second host: podnet starts its own Tor client with WebTunnel bridges
    /// from Moat (else the built-in meek_lite bridge), through the proxy of
    /// --proxy or the proxy variables. The TLS to the bridge can end at a
    /// proxy of the host; the TLS of WARP, its pinned key and its client
    /// certificate stay end to end inside the Tor tunnel. Podnet downloads
    /// the official Tor Expert Bundle to the state directory when it is
    /// missing. PODNET_TOR=1 gives the same flag.
    #[arg(
        long,
        global = true,
        env = "PODNET_TOR",
        hide_env_values = true,
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub(crate) tor: bool,
    /// A bridge line of --tor, for example a `webtunnel` or `meek_lite`
    /// line. Repeat it for more lines. Without it, podnet asks Moat through
    /// the proxy of the host, else it uses the built-in meek_lite bridge.
    #[arg(long, global = true, value_name = "LINE")]
    pub(crate) tor_bridge: Vec<String>,
    /// The directory of an extracted Tor Expert Bundle for --tor, or its
    /// inner `tor` directory. Without it, podnet uses the cache of the state
    /// directory (`tor/16.0.4`) and downloads the official bundle when it is
    /// missing. PODNET_TOR_DIR gives the same value.
    #[arg(
        long,
        global = true,
        value_name = "DIR",
        env = "PODNET_TOR_DIR",
        hide_env_values = true
    )]
    pub(crate) tor_dir: Option<PathBuf>,
    /// The way out, as a network spec: direct (as --no-proxy), a proxy URL (as
    /// --proxy), relay or relay:URL (as tunnel --transport relay --relay URL). With
    /// podnet pod, each --egress is one -x hop of the chain, in its order (also
    /// tailscale:/PATH, netbird:[PORT] and unix:/PATH). wg:FILE and a chain
    /// (TOP over BELOW) are for podnet forward --network, podnet route and
    /// podnet wg serve. With podnet link dial and podnet link connect, each
    /// --egress is one element of the chain before the tcp carrier (direct, a
    /// proxy, peer:FINGERPRINT/SERVICE). The elements are in order: the last
    /// element reaches the carrier address. With podnet wg serve, one --egress
    /// is the way of the flows of the peers (each spec of podnet forward
    /// --network that carries TCP).
    #[arg(long, global = true, value_name = "SPEC")]
    pub(crate) egress: Vec<String>,
    /// Addresses for names, in place of DNS: HOST=IP[,HOST=IP]. PODNET_RESOLVE
    /// adds to it. TLS still checks the name of the certificate.
    #[arg(long, global = true, value_name = "HOST=IP")]
    pub(crate) resolve: Option<String>,
    /// TLS Encrypted ClientHello (ECH): off (default), auto, on, strict, or a
    /// base64 ECHConfigList. PODNET_ECH sets the same value.
    #[arg(
        long,
        global = true,
        value_name = "VALUE",
        env = "PODNET_ECH",
        hide_env_values = true
    )]
    pub(crate) ech: Option<String>,
    /// Send a GREASE ECH extension in TLS 1.3 ClientHellos when no
    /// ECHConfigList applies. PODNET_ECH_GREASE sets the same flag.
    #[arg(long, global = true, env = "PODNET_ECH_GREASE", hide_env_values = true)]
    pub(crate) ech_grease: bool,
    /// Log warnings and errors only.
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub(crate) quiet: bool,
    /// Log more: -v for debug, -vv for trace. RUST_LOG takes priority.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub(crate) verbose: u8,
    /// Colours in the log: auto (only on a terminal, and not with NO_COLOR),
    /// always or never.
    #[arg(long, global = true, default_value = "auto", value_parser = ["auto", "always", "never"])]
    pub(crate) color: String,
    /// The form of the log on stderr: text, or json (one object for each
    /// line).
    #[arg(long, global = true, default_value = "text", value_parser = ["text", "json"])]
    pub(crate) log_format: String,

    #[command(subcommand)]
    pub(crate) command: Command,
}

// The variants are the clap tree of the commands. `Link` is the largest
// because its carrier flags are flattened into it, and a box would change
// the tree that clap builds for no run-time gain: the value lives for the
// length of the process.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    /// Expose a service (cloudflared-style).
    Tunnel(TunnelArgs),
    /// Serve a directory over a tunnel.
    Serve(ServeArgs),
    /// Share files or a local port in a session with a PIN.
    Share(ShareArgs),
    /// Git hosting with the installed git: serve the repositories of a
    /// root over smart HTTP and SSH, make a repository, print the clone
    /// URLs.
    Git(GitArgs),
    /// A forge without one host: clone a local seed and check its hash.
    Forge(ForgeArgs),
    /// Check a pipeline's declared egress against the installed policy,
    /// before its first step.
    Ci(CiArgs),
    /// Send a file, a directory or a text with a short code, as
    /// magic-wormhole does: the code meets at a public mailbox, and the
    /// bytes go direct or through a transit relay, sealed end to end.
    Send(cmd::transfer::SendArgs),
    /// Receive what podnet send offers: type the code at the prompt, or
    /// give it on stdin (never on the command line).
    Receive(cmd::transfer::ReceiveArgs),
    /// Bridge a local socket to a remote WebSocket forward endpoint.
    Connect(ConnectArgs),
    /// Publish a local service by one word: --via tunnel (a Cloudflare
    /// tunnel), relay (a node of the reverse relay) or switch (a virtual
    /// address). It runs `tunnel`, `relay node` or `net proxy --forward`.
    Expose(cmd::expose::ExposeArgs),
    /// Forward local ports through a network: -L LISTEN=HOST:PORT (TCP, or UDP
    /// with udp:LISTEN) and a DNS door with --dns. --network SPEC is direct, a
    /// proxy, the relay, a tailnet, wg:FILE, turn://HOST for UDP,
    /// devtunnel://TUNNEL, warp, or a server (https://, wstunnel:, vless://,
    /// ss://, wisp:).
    Forward(cmd::forward::ForwardArgs),
    /// A router of networks, groups, doors and guest wires from a config file
    /// (--config FILE), with health probes and --detach. A guest uses the
    /// router as its gateway.
    Route(cmd::route::RouteArgs),
    /// Publish a unix socket through an SSH relay (a remote forward on port
    /// 443), and keep the session: when the relay ends it, podnet connects
    /// again with a backoff and prints the new URL. The relay (--service),
    /// its endpoints, its user and its URL rule are data of pod-services;
    /// --server, --user, --url-match and --url-skip override them.
    SshRelay(SshRelayArgs),
    /// The packet sidecar, behind the feature `sidecar`:
    /// probe, search, run, split, faketcp and bond against a local
    /// simulator. A default build exits 69 with the feature name.
    Sidecar(SidecarArgs),
    /// Send GET requests to a URL through the way out (--egress, --proxy) and
    /// measure the latency (p50, p95, p99), the rate and the errors. When
    /// no request works, the exit code is 1.
    Bench(BenchArgs),
    /// A SOCKS5 exit on stdin and stdout, with no listener: one session
    /// for a pipe (ssh, `exec:`). CONNECT is the stream. UDP uses the
    /// command 0x83 of pod-proxy, UDP in the stream: a pipe has no UDP
    /// socket, so each datagram is a frame (2 bytes of length, then a SOCKS5
    /// UDP datagram) on the same stream. See docs/proxies.md.
    Exit(cmd::exit::ExitArgs),
    /// List local TCP ports that are listening.
    Ports(PortsArgs),
    /// List the carriers and services of this build: kind, framing, duplex,
    /// privilege, whether this host can use each, the reason if not, the
    /// cost class and the build feature.
    Components(ComponentsArgs),
    /// Print a text for a bug report: the version, podnet status, the
    /// detached instances and the end of their logs, and the names of the
    /// variables that are set. Device IDs, tunnel IDs, tokens and
    /// credentials are hidden. No network unless --doctor.
    BugReport {
        /// Also run podnet doctor and add its JSON (network).
        #[arg(long)]
        doctor: bool,
        /// Also add the dump of each link instance that runs (the verb dump
        /// of its control socket): the peers, the counters, the streams, the
        /// last errors and the build features. No seed and no token.
        #[arg(long)]
        include_link: bool,
    },
    /// Print a completion script for a shell: bash, zsh, fish, elvish or
    /// powershell.
    ///
    /// Bash: podnet completions bash > ~/.local/share/bash-completion/completions/podnet.
    /// Zsh: podnet completions zsh > ~/.zfunc/_podnet (with ~/.zfunc in fpath).
    /// Fish: podnet completions fish > ~/.config/fish/completions/podnet.fish.
    /// Elvish: podnet completions elvish > ~/.config/elvish/lib/podnet.elv, and
    /// use podnet in ~/.config/elvish/rc.elv.
    /// PowerShell: podnet completions powershell > ~/.config/powershell/podnet.ps1,
    /// and . ~/.config/powershell/podnet.ps1 in $PROFILE.
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Replace this binary with the binary of a release, after checking its
    /// signature (cosign, release.yml at the tag, the entry of Rekor) and its
    /// SHA-256.
    Update(UpdateArgs),
    /// Print a QR code for a URL.
    Qr(QrArgs),
    /// Test the full path: a built-in origin, a tunnel, a fetch of the URL.
    Demo(DemoArgs),
    /// Userspace virtual networking (no kernel interfaces).
    Net(NetArgs),
    /// Cloudflare WARP client: registration, account, proxy, run.
    Warp(Box<WarpArgs>),
    /// WireGuard: serve, a userspace WireGuard peer for a list of peers
    /// (a wg-quick file), whose flows go out through --egress.
    Wg(cmd::wg::WgArgs),
    /// Inbound access to this host through the WebSocket relay (--relay):
    /// pair, run a node for a local port, connect as the operator.
    Relay(RelayArgs),
    /// Two hosts meet at a DERP server (Tailscale's fleets need no account,
    /// or a derper of your own) through the way out: node (serve a local
    /// service and print a derp: ticket), connect (copy stdin and stdout to
    /// the node of a ticket). Sealed end to end; the session resumes.
    Derp(cmd::derp::DerpArgs),
    /// A link between two installs over a carrier (a unix socket, memory;
    /// TCP and more behind build features): each end proves its Ed25519 key,
    /// and an allow list (default deny) says which peers may open streams.
    /// Listen, dial, connect, status, mesh, close, carriers.
    Link(LinkArgs),
    /// A session with no network: a store-and-forward spool on a directory,
    /// a signed mDNS announcement, and an offline bundle with a delta. One
    /// capture format with a merge, an eight-word single-use pairing code,
    /// and a replication log. The carriers of a session without a network
    /// are those of `podnet link`: serial:PATH[,BAUD] and hf:PATH[,BPS].
    Offline(OfflineArgs),
    /// A TLS listener that answers as a static site until a client proves
    /// that it holds the switch key. An authenticated client gets the
    /// tunnel; every other byte goes to the site with the same certificate
    /// and no close. The cover script and its record sizes are data; with
    /// --mux one connection carries the page load and the session.
    Cover(CoverArgs),
    /// Run a program with all its traffic sent through a proxy (podnet-netns).
    ///
    /// Give the podnet-netns arguments after `pod`. See `podnet pod --help`.
    /// podnet gives the line after `pod` to podnet-netns: the global options of
    /// podnet (-q, -v, --color, --log-format) do not apply to it.
    #[command(disable_help_flag = true)]
    Pod {
        /// The podnet-netns arguments.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Show the manual, generated from this binary.
    Man(ManArgs),
    /// Print one line of JSON about this host. It opens no connection.
    ///
    /// With --page, print the status page of the tree: each repository,
    /// its version, its last commit and its state. --check names each
    /// entry that has gone stale.
    Status {
        /// The output is JSON; this flag is accepted for scripts.
        #[arg(long)]
        json: bool,
        /// Print the status page of the tree.
        #[arg(long, conflicts_with = "json")]
        page: bool,
        /// Write the page there rather than to stdout.
        #[arg(long, value_name = "FILE", requires = "page")]
        out: Option<PathBuf>,
        /// Compare a page with the tree; exit 78 when an entry is stale.
        #[arg(long, value_name = "FILE")]
        check: Option<PathBuf>,
        /// The root of the tree (default: the current directory).
        #[arg(long, value_name = "DIR")]
        root: Option<PathBuf>,
    },
    /// State the five properties of a file system, and the fallback that
    /// the runtime uses.
    Host(cmd::runtime::HostArgs),
    /// Measure throughput, latency and loss from a peer that timestamps
    /// each arrival, and write a capture file.
    Stat(cmd::runtime::StatArgs),
    /// Check an egress policy: name each rule that an earlier rule covers.
    Rules(cmd::runtime::RulesArgs),
    /// Generate, check or enrol a node configuration.
    Init(cmd::runtime::InitArgs),
    /// Run the road by profile verification matrix and print the table.
    Harness(cmd::runtime::HarnessArgs),
    /// Test the path from this host to the edge: the proxy, TCP and TLS to
    /// the APIs, the edge (7844) and MASQUE (443), and UDP 7844. Exit 0 when
    /// at least one leg (quic, http2, quic+warp, http2+relay) can work, 1
    /// when none can.
    Doctor(DoctorArgs),
    /// Start a podnet command at boot, with no root: a systemd user unit (it
    /// stops at logout unless linger is on), else an @reboot line in the
    /// crontab.
    Autostart(AutostartArgs),
    /// Run a podnet command as a hardened systemd service of the system, as
    /// root: its own account, the token in a private file of variables, a
    /// fixed state directory, LimitNOFILE=70000 and Restart=always.
    Service(ServiceArgs),
    /// One command for a sandbox with basic networking: test
    /// what works, start WARP when it is needed, expose ports, and print
    /// what works now and the commands to use.
    #[command(subcommand_required = true, arg_required_else_help = false)]
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// List the instances that run in the background (for example tunnel --detach).
    Ps {
        /// Print one JSON document: {"instances": [...]}.
        #[arg(long)]
        json: bool,
    },
    /// Stop a detached instance: SIGTERM, then SIGKILL after --timeout.
    #[command(group = clap::ArgGroup::new("target").args(["name", "all"]).required(true))]
    Stop {
        /// The name of the instance (podnet ps).
        name: Option<String>,
        /// Stop each instance.
        #[arg(long, conflicts_with = "name")]
        all: bool,
        /// Seconds to wait before SIGKILL.
        #[arg(long, default_value_t = 10)]
        timeout: u64,
    },
    /// Print the log of a detached instance.
    Logs {
        /// The name of the instance (podnet ps).
        name: String,
        /// Print new lines as they come, until Ctrl-C.
        #[arg(short, long)]
        follow: bool,
        /// Print only the last lines.
        #[arg(short = 'n', long, value_name = "LINES")]
        lines: Option<usize>,
    },
    /// Wait until a detached instance is ready, and print its ready
    /// document.
    Wait {
        /// The name of the instance (podnet ps).
        name: String,
        /// Seconds to wait (else exit 124, as timeout(1) exits).
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },
}

pub(crate) async fn async_main(cli: Cli) -> Result<()> {
    let egress = cli.egress.clone();
    match cli.command {
        Command::Tunnel(args) => tunnel(args).await,
        Command::Serve(args) => serve(args).await,
        Command::Share(args) => share(args).await,
        Command::Git(args) => git(args).await,
        Command::Forge(args) => forge(args),
        Command::Ci(args) => ci(args),
        Command::Send(args) => cmd::transfer::send(args).await,
        Command::Receive(args) => cmd::transfer::receive(args).await,
        Command::Connect(args) => connect(args).await,
        Command::Update(args) => cmd::host::update(args).await,
        Command::Agent { command } => agent(command).await,
        Command::Ps { json } => instances_ps(json),
        Command::Stop { name, all, timeout } => instances_stop(name, all, timeout),
        Command::Logs {
            name,
            follow,
            lines,
        } => instances_logs(&name, follow, lines).await,
        Command::Wait { name, timeout } => instances_wait(&name, timeout),
        Command::Completions { shell } => cmd::host::completions(shell),
        Command::Expose(args) => cmd::expose::expose(args).await,
        Command::Forward(args) => cmd::forward::forward(args).await,
        Command::Route(args) => cmd::route::route(args).await,
        Command::Bench(args) => bench(args).await,
        Command::Exit(args) => cmd::exit::exit(args).await,
        Command::Ports(args) => cmd::host::ports(args).await,
        Command::Components(args) => components(args),
        Command::Qr(args) => cmd::host::qr(args),
        Command::Demo(args) => demo(args).await,
        Command::Net(args) => net(args).await,
        Command::Warp(args) => warp(*args).await,
        Command::Wg(args) => cmd::wg::wg(args, egress).await,
        Command::Relay(args) => relay(args).await,
        Command::Derp(args) => cmd::derp::derp(args).await,
        Command::Link(args) => link(args, egress).await,
        Command::Offline(args) => offline(args),
        Command::Cover(args) => cover(args).await,
        Command::SshRelay(args) => ssh_relay(args).await,
        Command::Sidecar(args) => sidecar(args).await,
        Command::Pod { .. } => Err(podnet::exit::fault(
            Fault::Usage,
            anyhow::anyhow!("podnet pod runs before the runtime"),
        )),
        Command::Man(args) => cmd::host::man(args),
        Command::Doctor(args) => cmd::host::doctor(args).await,
        Command::Autostart(args) => autostart(args.command),
        Command::Service(args) => service(args.command),
        Command::Status {
            page,
            out,
            check,
            root,
            ..
        } => cmd::host::status(page, out, check, root),
        Command::Host(args) => cmd::runtime::host(args),
        Command::Stat(args) => cmd::runtime::stat(args),
        Command::Rules(args) => cmd::runtime::rules(args),
        Command::Init(args) => cmd::runtime::init(args).await,
        Command::Harness(args) => cmd::runtime::harness(args),
        Command::BugReport {
            doctor,
            include_link,
        } => cmd::host::bug_report(doctor, include_link).await,
    }
}

#[cfg(test)]
mod listen_table;

#[cfg(test)]
mod argv_tests;
#[cfg(test)]
mod help_tests;
#[cfg(test)]
mod manual_tests;
#[cfg(test)]
mod signals_tests;
#[cfg(test)]
mod way_tests;
