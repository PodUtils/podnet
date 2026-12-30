//! The arguments of `podnet warp`: the global options and the subcommands.

use clap::{Args, Subcommand};
use std::path::PathBuf;

use crate::cli::opts::DetachArgs;

/// A license key must have at least one character.
pub(crate) fn non_empty_key(value: &str) -> std::result::Result<String, String> {
    let key = value.trim();
    if key.is_empty() {
        return Err("give a license key".into());
    }
    Ok(key.to_string())
}

/// The parsed value of `--probe`: either `off` or a target `IP:PORT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProbeSpec {
    Off,
    Target(podnet::warp::live::Probe),
}

impl ProbeSpec {
    pub(crate) fn into_option(self) -> Option<podnet::warp::live::Probe> {
        match self {
            ProbeSpec::Off => None,
            ProbeSpec::Target(probe) => Some(probe),
        }
    }
}

fn parse_probe_spec(spec: &str) -> std::result::Result<ProbeSpec, String> {
    podnet::warp::live::parse_probe(spec)
        .map(|p| match p {
            Some(probe) => ProbeSpec::Target(probe),
            None => ProbeSpec::Off,
        })
        .map_err(|e| e.to_string())
}

#[derive(Args, Debug)]
#[command(subcommand_required = true, arg_required_else_help = false)]
pub(crate) struct WarpArgs {
    /// The file that keeps the device and its MASQUE key, so that each run
    /// uses the same device. Default: warp.json in the state directory
    /// (see PODNET_STATE_DIR in podnet man environment).
    #[arg(long, value_name = "PATH", global = true)]
    pub(crate) identity: Option<PathBuf>,
    /// Register a new device for this run only, and do not save it.
    #[arg(long, global = true, conflicts_with = "identity")]
    pub(crate) ephemeral: bool,
    /// A resolver of the DNS inside the tunnel, in place of 1.1.1.1:53:
    /// IP[:PORT] (UDP), or tls://IP[:PORT][#NAME] (DNS over TLS, port 853;
    /// the certificate must have NAME, or the IP address). Repeatable; the
    /// first that answers wins. For the L4 door of warp proxy, DNS over TLS only (default
    /// tls://1.1.1.1, tls://1.0.0.1, then their IPv6 addresses).
    #[arg(
        long,
        value_name = "SPEC",
        global = true,
        env = "PODNET_WARP_RESOLVERS",
        hide_env_values = true,
        value_delimiter = ','
    )]
    pub(crate) resolver: Vec<String>,
    /// The name of a new device in the dashboard (1 to 64 characters).
    #[arg(
        long,
        value_name = "NAME",
        global = true,
        env = "PODNET_WARP_DEVICE_NAME",
        hide_env_values = true
    )]
    pub(crate) device_name: Option<String>,
    /// The model that a new device declares (default PC).
    #[arg(
        long,
        value_name = "MODEL",
        global = true,
        env = "PODNET_WARP_DEVICE_MODEL",
        hide_env_values = true
    )]
    pub(crate) device_model: Option<String>,
    /// The locale that a new device declares, as en_US (default en_US).
    #[arg(
        long,
        value_name = "LOCALE",
        global = true,
        env = "PODNET_WARP_DEVICE_LOCALE",
        hide_env_values = true
    )]
    pub(crate) device_locale: Option<String>,
    /// Split the TLS ClientHello of the MASQUE connection into records:
    /// record (records of --fragment-size bytes) or sni (the first record
    /// ends in the server name). off: one record (the default).
    #[arg(
        long,
        value_name = "MODE",
        global = true,
        env = "PODNET_WARP_FRAGMENT", hide_env_values = true,
        num_args = 0..=1,
        default_missing_value = "record"
    )]
    pub(crate) fragment_client_hello: Option<String>,
    /// The bytes of handshake data in each record of
    /// --fragment-client-hello: N or MIN-MAX, 16 to 4096 (default 64-160).
    #[arg(
        long,
        value_name = "MIN[-MAX]",
        global = true,
        env = "PODNET_WARP_FRAGMENT_SIZE",
        hide_env_values = true
    )]
    pub(crate) fragment_size: Option<String>,
    /// The congestion controller of the TCP connections of the userspace
    /// stack (what the stack sends): none (the default), reno or cubic.
    #[arg(
        long,
        value_name = "NAME",
        global = true,
        env = "PODNET_WARP_CC",
        hide_env_values = true
    )]
    pub(crate) cc: Option<String>,
    /// The number of parallel MASQUE sessions (lanes) of the device that carry
    /// new TCP flows, 1 to 16 (default 1). The first lane opens at once; the
    /// other lanes open in the background. With no flag, PODNET_WARP_LANES
    /// gives the count; a bad value of it is a configuration error (exit 78).
    #[arg(
        long,
        value_name = "N",
        global = true,
        value_parser = podnet::warp::pool::parse_lanes
    )]
    pub(crate) lanes: Option<usize>,
    /// The shape of the HTTP/3 endpoint of `warp h3`: common (the default),
    /// cubic, newreno, bbr, or NAME-no-control. warp status and doctor
    /// report the shape. A shape that is no shape is a configuration error
    /// (exit 78).
    #[arg(
        long,
        value_name = "SHAPE",
        global = true,
        env = "PODNET_WARP_H3_SHAPE",
        hide_env_values = true
    )]
    pub(crate) h3_shape: Option<String>,
    /// Go through a TUIC version 5 server (QUIC) for `warp nc HOST PORT`,
    /// with no WARP identity: a link
    /// tuic://UUID:PASSWORD@HOST:PORT?PARAM (allow_insecure=1 for a
    /// self-signed certificate). TCP is one stream; UDP is the bounded
    /// queue of the road, which stops reading stdin when it is full.
    #[arg(
        long,
        value_name = "URL",
        global = true,
        env = "PODNET_WARP_TUIC",
        hide_env_values = true
    )]
    pub(crate) tuic: Option<String>,
    /// Close each MASQUE session on purpose at this age, and open a new one
    /// (a new egress address). The TCP flows of the old session end. warp tun
    /// opens the new session first, near the end of the age, at a moment with
    /// no open TCP connection when there is one. Default: off.
    #[arg(
        long,
        value_name = "SECS",
        global = true,
        env = "PODNET_WARP_SESSION_MAX_AGE", hide_env_values = true,
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    pub(crate) session_max_age: Option<u64>,
    /// The TCP probe of the data path: IP:PORT or off (default 1.1.1.1:443). After 3
    /// failed connects (one each 30 s), a new session takes the new flows (warp tun: a SYN).
    /// warp tun with off, or with a target that does not answer: the other
    /// devices do not reach this one until it has a TCP connection through WARP.
    #[arg(long, value_name = "SPEC", global = true, value_parser = parse_probe_spec)]
    pub(crate) probe: Option<ProbeSpec>,
    /// Do not try the WebSocket relay (--relay, PODNET_RELAY) when the direct
    /// MASQUE path fails. Without it, podnet tries the relay: the TLS to the
    /// front door stays end to end in the WebSocket.
    #[arg(long, global = true)]
    pub(crate) no_relay: bool,
    /// Carry WARP through a Cloudflare tunnel with a socks-proxy or TCP SOCKS5
    /// origin: HOST (or HOST1,HOST2 for failover). Opens wss://HOST/ with no
    /// local port bind; outer TLS honors --ca-file and --proxy while WARP mTLS
    /// and SPKI pinning stay end to end inside the stream.
    #[arg(
        long,
        value_name = "HOST",
        global = true,
        env = "PODNET_CLOUDFLARE_ACCESS",
        hide_env_values = true,
        conflicts_with_all = ["tor", "tor_bridge", "tor_transport"]
    )]
    pub(crate) cloudflare_access: Option<String>,
    /// Cloudflare Access service token Client ID file for --cloudflare-access
    /// (mode 0600). Give both token files or neither.
    #[arg(
        long,
        value_name = "PATH",
        global = true,
        env = "PODNET_CLOUDFLARE_ACCESS_CLIENT_ID_FILE",
        hide_env_values = true
    )]
    pub(crate) cloudflare_access_client_id_file: Option<PathBuf>,
    /// Cloudflare Access service token Client Secret file for
    /// --cloudflare-access (mode 0600). Give both token files or neither.
    #[arg(
        long,
        value_name = "PATH",
        global = true,
        env = "PODNET_CLOUDFLARE_ACCESS_CLIENT_SECRET_FILE",
        hide_env_values = true
    )]
    pub(crate) cloudflare_access_client_secret_file: Option<PathBuf>,
    /// Carry WARP through in-process Tor (Arti, requires Cargo feature tor)
    /// using WebTunnel or meek_lite bridges with zero external binaries and
    /// zero loopback binds. Without --tor-bridge, fetches fresh WebTunnel
    /// bridges from Tor Moat and caches them in the state directory.
    #[arg(long, global = true, env = "PODNET_TOR", hide_env_values = true)]
    pub(crate) tor: bool,
    /// A Tor bridge line for --tor (repeatable; webtunnel or meek_lite with a
    /// 40-hex RSA fingerprint, or a plain bridge). Also read from
    /// PODNET_TOR_BRIDGES (one bridge per line).
    #[arg(
        long,
        value_name = "LINE",
        global = true,
        env = "PODNET_TOR_BRIDGES",
        hide_env_values = true,
        value_delimiter = '\n'
    )]
    pub(crate) tor_bridge: Vec<String>,
    /// The pluggable transport strategy for --tor when no --tor-bridge is
    /// given: auto (default: Moat WebTunnel with fallback to built-in
    /// unfronted meek_lite), webtunnel, or meek (pure HTTPS POST, passes
    /// proxies that strip WebSocket upgrades).
    #[arg(
        long,
        value_name = "MODE",
        global = true,
        env = "PODNET_TOR_TRANSPORT",
        hide_env_values = true,
        value_parser = ["auto", "webtunnel", "meek"]
    )]
    pub(crate) tor_transport: Option<String>,
    /// The MASQUE front door (IP:PORT, HOST:PORT, or https://HOST[:PORT]) in place of the one of the device.
    #[arg(long, value_name = "ENDPOINT", global = true)]
    pub(crate) masque_endpoint: Option<podnet::warp::masque::MasqueEndpoint>,
    /// The TLS name of the MASQUE front door in place of
    /// consumer-masque.cloudflareclient.com.
    #[arg(long, value_name = "NAME", global = true)]
    pub(crate) masque_sni: Option<String>,
    /// The transport of the MASQUE session: h2 (HTTP/2 on TCP 443, the
    /// default) or h3 (HTTP/3 on UDP 443: each packet is a QUIC datagram;
    /// no proxy and no relay).
    #[arg(
        long,
        value_name = "PROTOCOL",
        global = true,
        env = "PODNET_WARP_MASQUE_TRANSPORT", hide_env_values = true,
        value_parser = ["h2", "h3"]
    )]
    pub(crate) masque_transport: Option<String>,
    /// The leg of the tunnel: masque (the default) or wireguard (UDP to the
    /// WireGuard front door, with the device of `podnet warp export`). podnet
    /// registers the device when its file has none.
    #[arg(
        long,
        value_name = "TRANSPORT",
        global = true,
        env = "PODNET_WARP_TRANSPORT", hide_env_values = true,
        value_parser = ["masque", "wireguard"]
    )]
    pub(crate) transport: Option<String>,
    /// The WireGuard front door (IP:PORT) in place of the one of the
    /// device record (port 2408).
    #[arg(
        long,
        value_name = "IP:PORT",
        global = true,
        env = "PODNET_WARP_WG_ENDPOINT",
        hide_env_values = true
    )]
    pub(crate) wireguard_endpoint: Option<std::net::SocketAddr>,
    /// wg: a second WireGuard device inside the tunnel (its own device in
    /// warp-carry.json of the state directory); the tools use its stack.
    /// With --transport wireguard, both hops are WireGuard.
    #[arg(
        long,
        value_name = "CARRY",
        global = true,
        env = "PODNET_WARP_CARRY", hide_env_values = true,
        value_parser = ["none", "wg"]
    )]
    pub(crate) carry: Option<String>,
    /// The front door (IP:PORT) of the carried device in place of the one
    /// of its record.
    #[arg(
        long,
        value_name = "IP:PORT",
        global = true,
        env = "PODNET_WARP_CARRY_ENDPOINT",
        hide_env_values = true
    )]
    pub(crate) carry_endpoint: Option<std::net::SocketAddr>,

    #[command(subcommand)]
    pub(crate) command: WarpCommand,
}

/// The team flags of `warp register` (T-003, GitHub #149): a new device of
/// a Zero Trust team.
#[derive(Args, Debug, Default)]
pub(crate) struct TeamArgs {
    /// Enrol a new device in a Zero Trust team with this team token (a JWT
    /// of Cloudflare Access). Prefer the variable or --team-token-file: a
    /// value on the command line is in the process list. An expired or
    /// malformed token exits 78 before any request. With a saved device,
    /// it has no effect.
    #[arg(
        long,
        value_name = "TOKEN",
        env = "PODNET_WARP_TEAM_TOKEN",
        hide_env_values = true
    )]
    pub(crate) team_token: Option<String>,
    /// Read the team token from this file (this user's, mode 0600).
    #[arg(
        long,
        value_name = "PATH",
        env = "PODNET_WARP_TEAM_TOKEN_FILE",
        hide_env_values = true
    )]
    pub(crate) team_token_file: Option<PathBuf>,
    /// The MASQUE TLS name of the team device in place of
    /// zt-masque.cloudflareclient.com. The identity file keeps it;
    /// --masque-sni has priority.
    #[arg(
        long,
        value_name = "NAME",
        env = "PODNET_WARP_TEAM_SNI",
        hide_env_values = true
    )]
    pub(crate) team_sni: Option<String>,
}

#[derive(Subcommand, Debug)]
pub(crate) enum WarpCommand {
    /// Register a device (or load the saved one) and print it.
    Register {
        #[command(flatten)]
        team: TeamArgs,
    },
    /// Print the device and the account (type, WARP+ state, quota).
    /// Exit 77 if the WARP API refuses the device (HTTP 401, 403 or 404).
    Status {
        /// Print the account record as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Attach a WARP+ license key to the device.
    /// Exit 77 if the WARP API refuses the device (HTTP 401, 403 or 404).
    License {
        /// The license key, or - to read it from stdin (it is then not on
        /// the command line).
        #[arg(value_parser = non_empty_key)]
        key: String,
    },
    /// Make a new MASQUE key and enrol it. The old key stops working.
    /// Exit 77 if the WARP API refuses the device (HTTP 401, 403 or 404).
    Rotate,
    /// Remove the device from the WARP service and delete the saved file.
    Delete,
    /// Open the tunnel and test TCP connects through it. Exit 69 when a
    /// target fails.
    Probe {
        /// A TCP destination to reach through the tunnel, host:port.
        #[arg(long, value_delimiter = ',')]
        target: Vec<String>,
    },
    /// Open the tunnel and print its exit: the data center (colo), the country
    /// and the address that a destination sees (from
    /// http://1.1.1.1/cdn-cgi/trace). Also the IPv6 egress address (the trace
    /// at 2606:4700:4700::1111, else the TXT of whoami.cloudflare). Exit 69
    /// when there is no answer.
    Exit {
        /// Print one JSON object.
        #[arg(long)]
        json: bool,
        /// Do not ask for the IPv6 egress address.
        #[arg(long)]
        no_ipv6: bool,
    },
    /// Print a WireGuard config of a new WARP device (wg-quick or JSON),
    /// for other clients. The device and its private key are in
    /// warp-wg.json of the state directory, not in warp.json. Its data
    /// path is WireGuard on UDP (port 2408), not MASQUE on TCP 443. The
    /// output holds the private key: a terminal is refused with no --out
    /// (--out - prints it), and a redirected file becomes mode 0600. WARP
    /// reads 3 reserved bytes in each message; kernel WireGuard and
    /// wg-quick send zeros. --check tells if the device needs the bytes.
    Export(podnet::warp::export::command::Args),
    /// Measure front doors of WARP: the TCP connect and the TLS handshake
    /// with the pinned key, for each --candidate and the front doors of the
    /// device record. The fastest goes first. Exit 69 when none answers.
    Scan {
        /// A front door to measure: IP or IP:PORT (port 443); an IPv6
        /// address with a port is in brackets. Repeatable.
        #[arg(long, value_name = "IP[:PORT]", value_delimiter = ',')]
        candidate: Vec<String>,
        /// The time limit of each front door, in milliseconds (100 to
        /// 60000).
        #[arg(long, value_name = "MS", default_value_t = 3000,
              value_parser = clap::value_parser!(u64).range(100..=60_000))]
        timeout_ms: u64,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Forward local listeners through WARP (as ssh -L): each connection to
    /// LISTEN goes through the tunnel to HOST:PORT.
    Forward {
        /// LISTEN=HOST:PORT. LISTEN is PORT (on 127.0.0.1), ADDR:PORT,
        /// tcp://ADDR:PORT or unix:/PATH. HOST is resolved inside the
        /// tunnel; a tunnel: prefix is accepted. Repeatable.
        #[arg(
            short = 'L',
            long = "local",
            value_name = "LISTEN=HOST:PORT",
            required_unless_present = "list",
            env = "PODNET_WARP_FORWARD",
            hide_env_values = true,
            value_delimiter = ','
        )]
        local: Vec<String>,
        /// Print the forwards of the detached instances (podnet ps) and exit.
        #[arg(long)]
        list: bool,
        /// Exit 69 when any listener does not start.
        #[arg(long)]
        strict: bool,
        /// The most connections of each listener at the same time. 0: no
        /// limit.
        #[arg(long, value_name = "N", default_value_t = 32)]
        max_connections: usize,
        /// Stop this many seconds after the start (a start not done then exits 124).
        #[arg(long)]
        run_for: Option<u64>,
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Run a local SOCKS5 and HTTP CONNECT proxy whose traffic goes through
    /// WARP. If the upstream proxy is out of reach, check --proxy (exit 69).
    Proxy {
        /// Where to accept clients: tcp://host:port or unix:/path.
        /// Repeatable: each listener serves the same WARP session.
        /// A listener that the host refuses is reported, and the proxy
        /// starts with the others; with none, the exit code is 69.
        #[arg(long, default_value = "tcp://127.0.0.1:40000")]
        listen: Vec<String>,
        /// Exit 69 when any listener does not start.
        #[arg(long)]
        strict: bool,
        /// The most clients at the same time; a client over it is closed
        /// at once, with a warning in the log. 0: no limit.
        #[arg(long, value_name = "N", default_value_t = 0)]
        max_connections: u64,
        /// Also answer DNS on this UDP address (for example
        /// 127.0.0.1:5353): each query goes through WARP to 1.1.1.1.
        #[arg(long, value_name = "ADDR")]
        dns: Option<std::net::SocketAddr>,
        /// Clients must give this user (SOCKS5 user and password, or HTTP
        /// Basic), with the password of --proxy-password-file.
        #[arg(
            long,
            value_name = "USER",
            env = "PODNET_PROXY_USER",
            hide_env_values = true,
            requires = "proxy_password_file"
        )]
        proxy_user: Option<String>,
        /// The file with the password of --proxy-user on its first line
        /// (mode 0600).
        #[arg(
            long,
            value_name = "FILE",
            env = "PODNET_PROXY_PASSWORD_FILE",
            hide_env_values = true,
            requires = "proxy_user"
        )]
        proxy_password_file: Option<PathBuf>,
        /// A rule for the destinations: KIND:VALUE=ACTION. KIND is domain,
        /// cidr, port or tcp. domain takes NAME, or .NAME for the name and
        /// each name under it. cidr takes ADDR/PREFIX (IPv4 or IPv6), or
        /// @FILE with one prefix on each line. port takes N or N-M and
        /// matches these TCP ports of each host. tcp takes HOST:PORT (a name,
        /// an IPv4 address or [IPv6]) and matches one host and one TCP port
        /// (a name matches the same name only: no lookup). ACTION is tunnel,
        /// direct (from the host, with no proxy) or reject. The first rule
        /// that matches wins. Repeatable.
        #[arg(
            short = 'r',
            long = "rule",
            value_name = "KIND:VALUE=ACTION",
            env = "PODNET_WARP_RULES",
            hide_env_values = true,
            value_delimiter = ','
        )]
        rules: Vec<String>,
        /// Serve each TCP client on its own HTTP/3 CONNECT stream to the L4
        /// door of WARP (UDP 443), with no IP stack. UDP is not served. The
        /// rules (-r, --rules-file, --rule-default) apply; an address rule
        /// (cidr:) decides an address, not a name, as no name is resolved.
        #[arg(long, env = "PODNET_WARP_L4", hide_env_values = true, conflicts_with_all = ["dns", "listen_identity"])]
        l4: bool,
        /// The TLS name of the L4 door.
        #[arg(long, value_name = "NAME", default_value = podnet::warp::l4::l4_sni(), requires = "l4")]
        l4_sni: String,
        /// LISTEN=PATH: a listener whose clients use the WARP device of the
        /// identity file PATH (made when it does not exist: that registers
        /// a new device), with a session of its own. The --listen listeners
        /// use --identity. Repeatable; each PATH once.
        #[arg(long, value_name = "LISTEN=PATH")]
        listen_identity: Vec<String>,
        /// A file with one rule on each line (# starts a comment), after
        /// the --rule rules. A change counts after 0.5 s without a write.
        /// A file of 0 bytes is an error. Write only a comment to clear it.
        #[arg(
            long,
            value_name = "FILE",
            env = "PODNET_WARP_RULES_FILE",
            hide_env_values = true
        )]
        rules_file: Option<PathBuf>,
        /// The action when no rule matches.
        #[arg(long, value_name = "ACTION", default_value = "tunnel")]
        rule_default: String,
        /// Load the rules when an earlier rule shadows a later reject rule.
        /// Without it, such a rule is an error (exit 64); a shadowed rule of
        /// another action gives a warning.
        #[arg(long)]
        allow_shadowed_rules: bool,
        /// Check the rules, print them, and exit (0, or 64 for a bad rule).
        #[arg(long)]
        check: bool,
        /// Stop this many seconds after the start (a start not done then exits 124).
        #[arg(long)]
        run_for: Option<u64>,
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Start WARP for this sandbox, in the background: a
    /// detached warp proxy on 127.0.0.1:PORT and on a unix socket, and an
    /// env file with the proxy variables. Later shells join it with
    /// `eval "$(podnet warp env)"`, `podnet warp exec -- CMD`, `podnet warp
    /// shell`, or --persist.
    Up {
        /// The TCP port of the proxy on 127.0.0.1.
        #[arg(long, default_value_t = 40000)]
        port: u16,
        /// Add a marked block to ~/.bashrc and ~/.profile: each new shell
        /// loads the env file, and an interactive shell runs under the pod
        /// (static binaries and UDP go through WARP too). podnet warp down
        /// removes it.
        #[arg(long)]
        persist: bool,
        /// Also write the proxy variables to
        /// $XDG_CONFIG_HOME/environment.d/90-podnet-warp.conf (else
        /// ~/.config/environment.d/90-podnet-warp.conf): the systemd user
        /// manager gives them to the programs of the next login (a
        /// desktop, a user unit). podnet warp down removes the file. A file
        /// of that name that podnet did not write is not changed.
        #[arg(long, conflicts_with = "tun")]
        env_d: bool,
        /// Seconds to wait for WARP to be ready.
        #[arg(long, default_value_t = 90)]
        ready_timeout: u64,
        /// With CAP_NET_ADMIN: send the whole host through WARP with warp
        /// tun --default-route (instance warp-tun), in place of the proxy.
        #[arg(long, conflicts_with = "persist")]
        tun: bool,
        /// With --tun: let new inbound flows in, as --allow-in of warp tun
        /// (tcp:22, udp:5000-5100@NET, icmp, all). The default is closed.
        #[arg(long, value_name = "SPEC", requires = "tun")]
        allow_in: Vec<podnet::warp::tun::firewall::AllowIn>,
        /// Stop a running warp up with other arguments (another --port),
        /// and start this one.
        #[arg(long)]
        replace: bool,
        /// Also answer DNS on this UDP address (for example
        /// 127.0.0.1:5353): each query goes through WARP to 1.1.1.1.
        #[arg(long, value_name = "ADDR", conflicts_with = "tun")]
        dns: Option<std::net::SocketAddr>,
        /// Clients must give this user (SOCKS5 user and password, or HTTP
        /// Basic), with the password of --proxy-password-file.
        #[arg(
            long,
            value_name = "USER",
            env = "PODNET_PROXY_USER",
            hide_env_values = true,
            requires = "proxy_password_file",
            conflicts_with = "tun"
        )]
        proxy_user: Option<String>,
        /// The file with the password of --proxy-user on its first line
        /// (mode 0600).
        #[arg(
            long,
            value_name = "FILE",
            env = "PODNET_PROXY_PASSWORD_FILE",
            hide_env_values = true,
            requires = "proxy_user",
            conflicts_with = "tun"
        )]
        proxy_password_file: Option<PathBuf>,
    },
    /// Stop what podnet warp up started, and remove its env file and its
    /// block in ~/.bashrc and ~/.profile.
    Down,
    /// Print the proxy variables of the running podnet warp up, for
    /// `eval "$(podnet warp env)"`. Exit 69 with no output when warp up has no
    /// TCP listener (no proxy variables).
    Env {
        /// Print the variables of podnet for the unix socket of warp up
        /// (PODNET_PROXY=socks5h+unix:SOCKET and PODNET_WARP_SOCKET), with
        /// or without the TCP listener. Only podnet reads them. Exit 69 when
        /// the socket is absent.
        #[arg(long)]
        unix: bool,
    },
    /// Run a program under the pod of the running podnet warp up: TCP, DNS
    /// and UDP go through WARP, also for static binaries. With --detach or
    /// --name, the pod is an instance (podnet ps, logs, stop): it lives
    /// until each process of the pod ends, also a daemon that the program
    /// started.
    Exec {
        /// A podnet-netns rule, repeatable (see podnet pod --help).
        #[arg(short = 'r', long = "rule", value_name = "SPEC")]
        rules: Vec<String>,
        #[command(flatten)]
        at: podnet::warp::pod::PodOptions,
        #[command(flatten)]
        detach: DetachArgs,
        /// Run the program in the pod of the instance NAME (warp exec with
        /// --detach or --name): it reaches the loopback listeners and the
        /// names of that pod. netns: the program enters the namespaces of
        /// the pod. seccomp: a new pod shares the inbound listeners and the
        /// fake DNS table of that pod
        #[arg(
            long,
            value_name = "NAME",
            conflicts_with_all = ["detach", "name", "no_restart", "replace", "rules"]
        )]
        join: Option<String>,
        /// The program and its arguments.
        #[arg(trailing_var_arg = true, required = true, allow_hyphen_values = true)]
        program: Vec<String>,
    },
    /// Run $SHELL under the pod of the running podnet warp up. When it does
    /// not run, the shell starts as it is (with the proxy variables when
    /// the env file is there).
    Shell(podnet::warp::pod::PodOptions),
    /// A byte pipe from stdin and stdout to HOST:PORT through WARP, for
    /// `ssh -o ProxyCommand='podnet warp nc %h %p'` and git over SSH.
    /// It uses the running podnet warp up, else a WARP session of its
    /// own. A SOCKS5 CONNECT refusal gives the reason and the code.
    Nc {
        host: String,
        port: u16,
        #[command(flatten)]
        at: podnet::warp::find::At,
        /// Go through the WebSocket relay (--relay) to HOST:PORT, with no
        /// WARP (TCP, IPv4).
        #[arg(long, conflicts_with = "udp")]
        via_relay: bool,
        /// UDP: each read of stdin is one datagram to HOST:PORT; each
        /// datagram that comes back goes to stdout.
        #[arg(short = 'u', long)]
        udp: bool,
        /// After the end of stdin, end when no data came for this many
        /// seconds (default 3 with -u, else 5). TCP: podnet then sends the FIN.
        #[arg(long, value_name = "SECS")]
        idle: Option<u64>,
        /// TCP: send the FIN at the end of stdin, then wait for the far end
        /// to close (as nc -N). Without it, podnet sends no FIN until the end:
        /// some servers drop a half-closed connection before they answer.
        #[arg(short = 'N', long, conflicts_with = "udp")]
        shutdown: bool,
    },
    /// Print an SSH config block and GIT_SSH_COMMAND that use podnet warp nc.
    /// With --write, --remove or --check: own the block in the SSH config
    /// file, between two marker lines.
    SshConfig {
        /// The Host pattern of the block (default * for the printed block;
        /// --write and --check need one).
        #[arg(long)]
        host: Option<String>,
        /// Add the block for --host to the SSH config file, or replace it.
        /// The block goes before the first Host or Match line. A Host line
        /// of the file that names the same pattern is an error (exit 1).
        #[arg(long, conflicts_with_all = ["remove", "check"])]
        write: bool,
        /// Remove the block for --host (with no --host: each block of podnet).
        #[arg(long, conflicts_with = "check")]
        remove: bool,
        /// Exit 1 when the block for --host is missing or names another
        /// binary. Writes nothing.
        #[arg(long)]
        check: bool,
        /// The SSH config file.
        #[arg(long, value_name = "FILE", default_value = "~/.ssh/config")]
        config: String,
    },
    /// Make a TUN interface whose packets go through WARP. Needs
    /// CAP_NET_ADMIN and /dev/net/tun. Routes are not changed.
    Tun {
        /// The Linux interface name (1 to 15 bytes). A bad name exits 64.
        #[arg(long, default_value = "podnet0", value_parser = super::tun::interface_name)]
        interface: String,
        /// Send the whole host through WARP: host routes keep the
        /// MASQUE connection outside, default routes go to the TUN (IPv4 and
        /// IPv6). DNS goes to 1.1.1.1 when the resolver serves this network
        /// namespace. The default routes go away while the
        /// session is down; each change is put back at the end.
        #[arg(long)]
        default_route: bool,
        /// Keep the rp_filter of the interface. Without it, podnet writes 0.
        #[arg(long)]
        keep_rp_filter: bool,
        /// Give each socket of the carrier the fwmark N. The carrier is
        /// MASQUE, the WireGuard leg, the relay and DNS over HTTPS. A rule
        /// `fwmark N lookup main` then keeps the carrier out of the TUN when
        /// the TUN is a default route. The kernel mode of `podnet route`
        /// writes that rule with kernel.carrier_mark. Needs CAP_NET_ADMIN
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        mark: Option<u32>,
        /// Bind IP sockets to DEV (SO_BINDTODEVICE). Needs CAP_NET_ADMIN.
        /// A missing device exits 64. Unix sockets do not use DEV.
        #[arg(long, value_name = "DEV")]
        bind_dev: Option<String>,
        /// Let new inbound flows in through the TUN. The default is closed: only
        /// the answers to the flows of this host pass. Repeatable: tcp:PORT,
        /// udp:PORT, tcp:FIRST-LAST, icmp (echo), each with @NET for the sources
        /// of one net (tcp:22@100.96.0.0/12). all opens each port and each
        /// protocol. The rules also cover the ports that Docker publishes.
        #[arg(long, value_name = "SPEC")]
        allow_in: Vec<podnet::warp::tun::firewall::AllowIn>,
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Serve the HTTP/3 shape: a QUIC listener with the `h3` ALPN, a control
    /// stream with SETTINGS that stays open, and a GET of the body. It uses
    /// no WARP identity and no WARP session.
    H3 {
        /// The address to serve: ADDR:PORT. Port 0 takes a free port, which
        /// the command prints as `h3 listen ADDR`.
        #[arg(long, value_name = "ADDR", default_value = "127.0.0.1:0")]
        listen: std::net::SocketAddr,
        /// Write the qlog trace of the HTTP/3 events to this file. The
        /// transport qlog of QUIC goes beside it.
        #[arg(long, value_name = "FILE")]
        qlog: Option<PathBuf>,
        /// Stop this many seconds after the start (a start not done then exits 124).
        #[arg(long, value_name = "SECS")]
        run_for: Option<u64>,
    },
    /// Run a program with all its traffic sent through WARP. No root and no
    /// TUN device are necessary (podnet-netns).
    Run {
        /// The backend: auto, netns-raw, netns, netns-kernel or seccomp.
        /// netns-raw moves the raw packets of a namespace through WARP (TCP,
        /// UDP, ICMP, IPv6; no root). Setup failure exits 3. Try --backend seccomp.
        /// auto takes netns-raw when it works and
        /// there is no -r and no --inbound-dir, else seccomp, so that UDP
        /// goes through WARP too.
        #[arg(long, default_value = "auto")]
        backend: String,
        /// A podnet-netns rule, repeatable: domain:NAME=PROXY,
        /// domain:.SUFFIX=PROXY, cidr:NET/LEN=PROXY; PROXY may be direct.
        /// --backend netns-raw applies no rule: with -r it exits 64.
        #[arg(short = 'r', long = "rule", value_name = "SPEC")]
        rules: Vec<String>,
        /// The program keeps the proxy variables of this shell.
        #[arg(long)]
        keep_proxy_env: bool,
        /// Where a port that the program listens on is a unix socket
        /// (seccomp backend). The directory must be of this user and not
        /// writable by the group or others [default:
        /// $XDG_RUNTIME_DIR/podnet-netns-inbound, else
        /// $TMPDIR/podnet-netns-inbound-UID].
        #[arg(long, value_name = "DIR")]
        inbound_dir: Option<PathBuf>,
        /// The program and its arguments.
        #[arg(trailing_var_arg = true, required = true, allow_hyphen_values = true)]
        program: Vec<String>,
    },
}
