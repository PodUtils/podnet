//! The router of `podnet route` (T-100): a config file of networks, groups,
//! doors and a health probe, read with the YAML reader of `podnet-core`.
//!
//! ```yaml
//! networks:            # NAME: SPEC of the registry (crate::networks)
//!   home: direct
//!   proxy: socks5h://127.0.0.1:1080
//! groups:              # NAME: MEMBER*WEIGHT, ... (T-096)
//!   egress: home*2, proxy*1
//! policies:           # optional: NAME: POLICY of a group (T-178)
//!   egress: minrtt     # weighted, rr, minrtt, leastload, protect (the default of 2 members or more)
//! splits:             # optional: NAME: up=MEMBER down=MEMBER of a group (T-179)
//!   egress: up=home down=proxy  # UDP; tcp=FINGERPRINT@UP|DOWN adds TCP (T-611)
//! probe: auto          # optional: auto (default) or off; with no health section,
//!                      # auto probes each group of two members or more (T-866)
//! health:              # the probe of the members of each group (T-097)
//!   target: 1.1.1.1:443
//!   interval: 10
//!   down_after: 4      # K misses take a member down (K > R > 1, R > K/2)
//!   up_after: 3        # R passes take it up
//!   cooldown: 30       # seconds in cooldown before up
//!   timeout: 5         # seconds of one probe
//!   window: 8          # passing probe times for the floor (0 to 64; minrtt)
//!   egress:            # optional: NETWORK: ECHO_HOST:PORT=IP (WrongEgress, T-097)
//!     proxy: 203.0.113.9:7=198.51.100.4
//! resolvers:           # optional: NETWORK: HOST:PORT, a DNS server at the far end (T-098)
//!   proxy: 10.0.0.53:53
//! optional:            # optional: NETWORK: FALLBACK, a network that can fail
//!   proxy: home        # a network, a group or reject; see `optional`
//! dial_timeout:        # optional: NETWORK: TIME, 1s to 30s; see `dial_limit`
//!   proxy: 8s
//! kernel:              # optional: tables, rules and a multipath route (T-119)
//!   wans:              # see `kernel` for the keys; needs CAP_NET_ADMIN
//!     - {name: a, dev: tun0}
//!     - {name: b, dev: tun1, weight: 2}
//! control: unix:/run/r.ctl  # optional: `podnet route --status` reads it
//! doors:               # SOCKS5 (CONNECT and UDP ASSOCIATE) and HTTP CONNECT doors (T-061)
//!   - listen: unix:/run/r.sock
//!     via: egress      # a network or a group
//!     user_rules: /home/u/net.rules  # optional: the rules of the user, before `rules`
//!     rules: /etc/r.rules   # optional: the rules of T-098
//!     allow_shadowed_rules: false  # true loads a file with a shadowed reject
//!     dns: 127.0.0.1:5353   # optional: a DNS door (UDP and TCP) over the same way
//!     dns_upstream: 10.0.0.53:53  # the resolver at the far end (needed with dns)
//! ```

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use podnet_netns::listen::ProxyListen;
use podnet_vnet::door::Door;
use podnet_vnet::routes::RulesFile;
use serde::Deserialize;
use tokio::time::Instant;

mod alive;
mod auto;
mod board;
pub mod carry;
pub mod change;
pub mod control;
pub mod dial_limit;
pub mod door_limit;
pub mod door_stats;
pub mod events;
pub mod guest;
pub mod kernel;
mod keys;
pub mod life;
pub mod live;
pub mod metrics;
pub mod optional;
mod probe;
pub mod resolving;
pub mod rules_layers;
pub mod split_tcp;
mod up;
pub mod user_rules;

pub use control::{read_metrics, read_status};
pub use rules_layers::Decision;

use crate::network::{parse_group, Balance, Dial, Member, Policy, Target, Thresholds, Way};

/// The config file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub networks: BTreeMap<String, String>,
    #[serde(default)]
    pub groups: BTreeMap<String, String>,
    /// The policy of a group (T-178); a group with no entry is `weighted`.
    #[serde(default)]
    pub policies: BTreeMap<String, String>,
    /// The split of the directions of the datagrams of a group (T-179):
    /// `up=MEMBER down=MEMBER`, or `off`. A group with no entry has no split.
    #[serde(default)]
    pub splits: BTreeMap<String, String>,
    /// The resolver of a network (T-098): `NETWORK: HOST:PORT`, a DNS server
    /// (DNS over TCP) at the far end of the network. A name that a flow
    /// brings to a member of this network resolves there, never with the
    /// resolver of this host. A network with no entry resolves as its dial
    /// does (a proxy that takes names does it at the far end).
    #[serde(default)]
    pub resolvers: BTreeMap<String, String>,
    /// The networks that can fail: `NETWORK: FALLBACK` ([`optional`]).
    #[serde(default)]
    pub optional: BTreeMap<String, String>,
    /// The time that a dial over a network can take ([`dial_limit`]).
    #[serde(default)]
    pub dial_timeout: BTreeMap<String, dial_limit::DialTimeout>,
    #[serde(default)]
    pub health: Option<Health>,
    /// `auto` (the default) or `off`: with no `health` section, `auto`
    /// probes the members of a group of two destination members or more
    /// (T-866); `off` probes nothing.
    #[serde(default)]
    pub probe: Option<String>,
    /// `unix:/PATH`: the control socket (mode 0600) of `route --status`.
    #[serde(default)]
    pub control: Option<String>,
    /// A directory for the identity of each network, `DIR/NETWORK` (T-180);
    /// a reconnect and a rotate give it to the network again.
    #[serde(default)]
    pub state_dir: Option<PathBuf>,
    /// The kernel mode (T-119): tables, rules and a multipath route.
    #[serde(default)]
    pub kernel: Option<kernel::KernelConfig>,
    /// The doors; none are allowed when `kernel` is set.
    #[serde(default)]
    pub doors: Vec<DoorConfig>,
    /// The guest wires (T-248): a guest uses the router as its gateway.
    #[serde(default)]
    pub guests: Vec<guest::GuestConfig>,
}

/// The health probe of the members of the groups.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    /// HOST:PORT that each member must reach.
    pub target: String,
    /// Seconds between two probes (default 10).
    #[serde(default)]
    pub interval: Option<u64>,
    /// K: the misses in a row that take a member down (default 4).
    #[serde(default)]
    pub down_after: Option<u32>,
    /// R: the passes in a row that take a member up (default 3).
    #[serde(default)]
    pub up_after: Option<u32>,
    /// The least seconds in cooldown before up (default 30).
    #[serde(default)]
    pub cooldown: Option<u64>,
    /// The seconds of one probe (default 5).
    #[serde(default)]
    pub timeout: Option<u64>,
    /// How many passing probe times the floor of `minrtt` reads (default 8).
    #[serde(default)]
    pub window: Option<usize>,
    /// The egress check of a network (T-097): `NETWORK: HOST:PORT=IP`. The
    /// probe also connects through the member to the echo endpoint
    /// `HOST:PORT` of the operator, which writes the address it sees for
    /// the peer. Another address than `IP` is `WrongEgress`. A network with
    /// no entry has no egress check.
    #[serde(default)]
    pub egress: BTreeMap<String, String>,
}

impl Health {
    /// The thresholds of the file over the defaults. They must give K > R >
    /// 1 and R > K/2, and an interval and a timeout of 1 s or more.
    pub fn thresholds(&self) -> Result<Thresholds> {
        let d = Thresholds::default();
        let secs = |key: &str, value: Option<u64>, default: Duration| -> Result<Duration> {
            match value {
                Some(0) => bail!("health.{key}: give 1 or more seconds"),
                Some(n) => Ok(Duration::from_secs(n)),
                None => Ok(default),
            }
        };
        let t = Thresholds {
            down_after: self.down_after.unwrap_or(d.down_after),
            up_after: self.up_after.unwrap_or(d.up_after),
            cooldown: Duration::from_secs(self.cooldown.unwrap_or(d.cooldown.as_secs())),
            interval: secs("interval", self.interval, d.interval)?,
            timeout: secs("timeout", self.timeout, d.timeout)?,
            rtt_window: self.window.unwrap_or(d.rtt_window),
        };
        t.check_given(self.down_after.is_some(), self.up_after.is_some())
            .map_err(|e| anyhow::anyhow!("health: {}", e.text()))?;
        Ok(t)
    }
}

impl Health {
    /// The egress checks of the file, by network name: the echo endpoint
    /// and the address that it must name.
    pub fn egress_checks(&self, config: &Config) -> Result<HashMap<String, (Target, IpAddr)>> {
        let mut checks = HashMap::new();
        for (name, value) in &self.egress {
            if !config.networks.contains_key(name) {
                bail!("health.egress.{name}: not a network of the file");
            }
            let bad = || anyhow::anyhow!("health.egress.{name}: give HOST:PORT=IP");
            let (echo, expect) = value.rsplit_once('=').ok_or_else(bad)?;
            let echo: Target = echo.trim().parse().map_err(|_| bad())?;
            let expect: IpAddr = expect.trim().parse().map_err(|_| bad())?;
            if echo.port() == 0 {
                bail!("health.egress.{name}: the port must be 1 to 65535");
            }
            checks.insert(name.clone(), (echo, expect));
        }
        Ok(checks)
    }
}

/// One door.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorConfig {
    /// `HOST:PORT`, `tcp://HOST:PORT` or `unix:/PATH`.
    pub listen: String,
    /// A network or a group of the file.
    pub via: String,
    /// A rules file (T-098): its rules go first; `via` is the default.
    #[serde(default)]
    pub rules: Option<PathBuf>,
    /// A rules file of the user, before `rules` ([`user_rules`]).
    #[serde(default)]
    pub user_rules: Option<PathBuf>,
    /// Load a rules file in which an earlier rule shadows a later `reject`
    /// (T-242; as `pod --allow-shadowed-rules`). The lint still warns.
    #[serde(default)]
    pub allow_shadowed_rules: bool,
    /// `ADDR:PORT` of a DNS door (UDP and TCP) over the dial of the door.
    #[serde(default)]
    pub dns: Option<String>,
    /// `HOST:PORT` of the resolver at the far end of the way (needed with
    /// `dns`: the router names no resolver of its own).
    #[serde(default)]
    pub dns_upstream: Option<String>,
    /// T-405: bytes each second in each direction (`5MB`), the bytes of a
    /// period (`20GB`), the period (`day`, `week`, `month`, `none`) and
    /// `refuse` or `close` at the quota.
    #[serde(default)]
    pub rate: Option<String>,
    #[serde(default)]
    pub quota: Option<String>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub on_exhaust: Option<String>,
    /// `reject`: no flow of the door takes the fallback of an optional network
    /// ([`carry`]). Default: `allow`.
    #[serde(default)]
    pub fallback: carry::Fallback,
    /// The time that a dial of the door can take ([`dial_limit`]).
    #[serde(default)]
    pub dial_timeout: Option<dial_limit::DialTimeout>,
}

impl DoorConfig {
    /// The rate and the quota of the door (T-405).
    pub fn limits(&self, what: &str) -> Result<door_limit::Limits> {
        door_limit::Limits::parse(
            self.rate.as_deref(),
            self.quota.as_deref(),
            self.period.as_deref(),
            self.on_exhaust.as_deref(),
        )
        .map_err(|e| anyhow::anyhow!("{what}.{e:#}"))
    }

    /// The DNS door: its address and its upstream, or `None`.
    pub fn dns(&self, i: usize) -> Result<Option<(std::net::SocketAddr, Target)>> {
        match (&self.dns, &self.dns_upstream) {
            (None, None) => Ok(None),
            (None, Some(_)) => bail!("doors[{i}].dns_upstream: give doors[{i}].dns too"),
            (Some(_), None) => bail!("doors[{i}].dns: give doors[{i}].dns_upstream (HOST:PORT)"),
            (Some(dns), Some(upstream)) => {
                let addr = dns
                    .parse()
                    .map_err(|_| anyhow::anyhow!("doors[{i}].dns: give ADDR:PORT"))?;
                let upstream: Target = upstream
                    .parse()
                    .map_err(|_| anyhow::anyhow!("doors[{i}].dns_upstream: give HOST:PORT"))?;
                if upstream.port() == 0 {
                    bail!("doors[{i}].dns_upstream: the port must be 1 to 65535");
                }
                Ok(Some((addr, upstream)))
            }
        }
    }
}

/// Read the config file `path`. An error names the key or the line.
pub fn load(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    parse(&text).with_context(|| path.display().to_string())
}

mod config_json;

/// Read the document for the file check and the mask of network specs.
pub fn config_value(text: &str) -> Result<serde_json::Value> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim_start().starts_with('{') {
        Ok(config_json::parse(text)?)
    } else {
        Ok(podnet_core::yaml::parse(text)?)
    }
}

/// Read a config of `text`.
pub fn parse(text: &str) -> Result<Config> {
    let value = config_value(text)?;
    let config: Config = keys::read_file(value, text).map_err(|e| anyhow::anyhow!("{e}"))?;
    match &config.kernel {
        Some(kernel) => {
            kernel::Plan::new(kernel)?;
        }
        None if config.doors.is_empty() && config.guests.is_empty() => {
            bail!("doors: give one door or more (or a guests entry, or a kernel section)")
        }
        None => {}
    }
    for (name, _) in config.networks.iter().chain(config.groups.iter()) {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            bail!("the name {name:?}: letters, digits, - and _");
        }
    }
    // GitHub #832, #833: the parser of the run reads each spec, with no
    // dial. A spec that the run refuses is a fault of the file.
    for (name, spec) in &config.networks {
        crate::networks::parse(spec)
            .map_err(|e| anyhow::anyhow!("networks.{name}: {}", e.text()))?;
    }
    if let Some(name) = config
        .groups
        .keys()
        .find(|g| config.networks.contains_key(*g))
    {
        bail!("groups.{name}: a network has the same name");
    }
    for (name, policy) in &config.policies {
        if !config.groups.contains_key(name) {
            bail!("policies.{name}: not a group of the file");
        }
        if Policy::parse(policy).is_none() {
            bail!(
                "policies.{name}: {policy:?} is not a policy (weighted, rr, minrtt, leastload, protect)"
            );
        }
    }
    for (name, value) in &config.splits {
        let Some(list) = config.groups.get(name) else {
            bail!("splits.{name}: not a group of the file");
        };
        split_tcp::read(name, value, list)?;
    }
    for name in config.resolvers.keys() {
        resolver_of(&config, name)?;
    }
    optional::check(&config)?;
    let mut limited = config.dial_timeout.keys();
    if let Some(name) = limited.find(|name| !config.networks.contains_key(*name)) {
        bail!("dial_timeout.{name}: not a network of the file");
    }
    for (i, door) in config.doors.iter().enumerate() {
        if !config.networks.contains_key(&door.via) && !config.groups.contains_key(&door.via) {
            bail!(
                "doors[{i}].via: {:?} is not a network or a group of the file",
                door.via
            );
        }
    }
    guest::check_file(&config.guests, |via| {
        config.networks.contains_key(via) || config.groups.contains_key(via)
    })?;
    check_listeners(&config)?;
    if let Some(probe) = &config.probe {
        if probe != "auto" && probe != "off" {
            bail!("probe: {probe:?} is not auto or off");
        }
    }
    if let Some(health) = &config.health {
        let target = health
            .target
            .parse::<Target>()
            .map_err(|_| anyhow::anyhow!("health.target: give HOST:PORT"))?;
        if config.kernel.is_some()
            && target
                .host()
                .trim_start_matches('[')
                .split('%')
                .next()
                .is_some_and(|host| host.parse::<std::net::Ipv6Addr>().is_ok())
        {
            bail!(
                "health.target {}: the kernel mode probes IPv4 only. Give an IPv4 address",
                health.target
            );
        }
        health.thresholds()?;
        health.egress_checks(&config)?;
    }
    if let Some(control) = &config.control {
        match ProxyListen::parse(control) {
            Ok(ProxyListen::Unix(_)) => {}
            _ => bail!("control: give unix:/PATH"),
        }
    }
    Ok(config)
}

fn check_listeners(config: &Config) -> Result<()> {
    use guest::publish::Proto::{Tcp, Udp};
    let mut seen = HashMap::new();
    let mut reserve = |proto, addr: std::net::SocketAddr, key: String| -> Result<()> {
        if addr.port() == 0 {
            return Ok(());
        }
        if let Some(first) = seen.insert((proto, addr), key.clone()) {
            bail!(
                "{key} and {first} use {} {addr}. Give another port",
                if proto == Tcp { "TCP" } else { "UDP" }
            );
        }
        Ok(())
    };
    for (i, door) in config.doors.iter().enumerate() {
        if let ProxyListen::Tcp(addr) = ProxyListen::parse(&door.listen)
            .map_err(|e| anyhow::anyhow!("doors[{i}].listen: {e}"))?
        {
            reserve(Tcp, addr, format!("doors[{i}].listen"))?;
        }
        if let Some((addr, _)) = door.dns(i)? {
            for proto in [Tcp, Udp] {
                reserve(proto, addr, format!("doors[{i}].dns"))?;
            }
        }
    }
    for (i, guest) in config.guests.iter().enumerate() {
        let what = format!("guests[{i}]");
        let net: guest::GuestNet = guest.net.parse()?;
        for (j, entry) in guest::publish::parse(&what, &guest.publish, net)?
            .iter()
            .enumerate()
        {
            reserve(entry.proto, entry.listen, format!("{what}.publish[{j}]"))?;
        }
    }
    Ok(())
}

/// The DNS server of the network `name` (`resolvers.NAME`), or `None`.
fn resolver_of(config: &Config, name: &str) -> Result<Option<Target>> {
    let Some(value) = config.resolvers.get(name) else {
        return Ok(None);
    };
    if !config.networks.contains_key(name) {
        bail!("resolvers.{name}: not a network of the file");
    }
    let upstream: Target = value
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("resolvers.{name}: give HOST:PORT"))?;
    if upstream.port() == 0 {
        bail!("resolvers.{name}: the port must be 1 to 65535");
    }
    Ok(Some(upstream))
}

/// One door of a router.
pub struct RouterDoor {
    pub listen: ProxyListen,
    pub door: Arc<Door>,
    /// The label of the dial of the door.
    pub label: String,
    /// The network or the group of `via`.
    pub via: String,
    /// The rules file of the door, if any.
    pub rules: Option<Arc<RulesFile>>,
    /// The rules, by their layers, and the way of `via` after them.
    pub layers: Arc<rules_layers::Layers>,
    /// The DNS door over the same dial: its address and its upstream.
    pub dns: Option<(std::net::SocketAddr, Target)>,
    /// The dial of the door (its rules, or the way of `via`), with the
    /// counters of the door (T-327).
    pub dial: Arc<dyn Dial>,
    /// The flows and the bytes of the door.
    pub stats: Arc<door_stats::DoorStats>,
    /// The same by the way that carried them.
    pub(super) ledger: Arc<carry::Ledger>,
}

impl RouterDoor {
    /// The door of `config` over the `ways`. `what` names it in an error
    /// (`doors[0]`, or `door` for a door that the control socket adds).
    /// `usage` is the usage file of a door with limits; `None` keeps no
    /// usage (a dry run writes nothing).
    pub(super) fn build(
        what: &str,
        door: &DoorConfig,
        ways: &HashMap<String, Way>,
        usage: Option<PathBuf>,
        keep: &user_rules::Keep,
    ) -> Result<RouterDoor> {
        let keys = rules_layers::Keys {
            user_rules: door.user_rules.as_deref(),
            rules: door.rules.as_deref(),
            allow_shadowed: door.allow_shadowed_rules,
            tailscale: None,
            via: &door.via,
        };
        let layers = Arc::new(rules_layers::Layers::build(what, &keys, ways, keep)?);
        let ledger = Arc::new(carry::Ledger::default());
        let inner = dial_limit::wrap(what, layers.dial(), door.dial_timeout.as_ref());
        ledger.change(door.fallback);
        let inner = ledger.owned(inner);
        let label = inner.label();
        let limits = door.limits(what)?;
        let stats = Arc::new(if limits.is_none() {
            door_stats::DoorStats::default()
        } else {
            let file = usage.map(|f| (f, door.listen.clone()));
            door_stats::DoorStats::limited(Arc::new(door_limit::Limiter::new(limits, file)))
        });
        let dial: Arc<dyn Dial> =
            Arc::new(door_stats::Counting::new(inner, stats.clone()).logged(&door.listen));
        let listen =
            ProxyListen::parse(&door.listen).map_err(|e| anyhow::anyhow!("{what}.listen: {e}"))?;
        // A UDP ASSOCIATE answers with the address of the door (T-098).
        let mut udp_door = Door::new(dial.clone())
            .with_local_check()
            // No other way gets the question for the name of a datagram.
            .with_names_on_way(door.fallback == carry::Fallback::Reject)
            .named(&format!("the door {}", door.listen));
        if let ProxyListen::Tcp(addr) = &listen {
            udp_door = udp_door.with_udp_bind(addr.ip());
        }
        Ok(RouterDoor {
            listen,
            door: Arc::new(udp_door),
            label,
            via: door.via.clone(),
            rules: layers.rules().cloned(),
            layers,
            dns: door
                .dns(0)
                .map_err(|e| anyhow::anyhow!("{}", e.to_string().replace("doors[0]", what)))?,
            dial,
            stats,
            ledger,
        })
    }
}

/// A router that is up: its ways, its groups and its doors.
pub struct Router {
    pub ways: HashMap<String, Way>,
    pub groups: Vec<(String, Arc<Balance>)>,
    pub doors: Vec<RouterDoor>,
    /// The guest wires (T-248).
    pub guests: Vec<Arc<guest::RouterGuest>>,
    pub health: Option<(Target, Thresholds)>,
    /// The groups that the probe covers: all with a `health` section (None).
    pub probed: Option<std::collections::HashSet<String>>,
    /// The egress checks of the networks (`health.egress`, T-097).
    pub egress: HashMap<String, (Target, IpAddr)>,
    /// The write side of the control socket (T-180).
    pub control: Arc<control::ControlState>,
    /// The doors and the networks that run, with the counters (T-327).
    pub live: Arc<live::Live>,
    /// The TCP split of each group that has one (T-611).
    pub tcp_splits: Vec<(String, Arc<split_tcp::TcpSplit>)>,
    /// The way that carries the flows of each guest and each network now.
    board: Arc<board::Board>,
    /// False with `probe: off`: no check connects to a target.
    connects: bool,
}

/// A way that names a network and does not dial: the ways of a dry run.
struct Named(String);

impl Dial for Named {
    fn label(&self) -> String {
        self.0.clone()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> podnet_core::network::BoxFuture<
        'a,
        Result<podnet_core::network::Connected, podnet_core::network::Failure>,
    > {
        Box::pin(async move {
            Err(podnet_core::network::Failure::new(
                podnet_core::network::Stage::Connect,
                podnet_core::network::Class::Usage,
                format!("{}: a dry run does not dial {target}", self.0),
            ))
        })
    }
}

impl Router {
    /// Bring up each network, build the groups and the doors.
    pub async fn up(config: &Config) -> Result<Router> {
        Router::up_with(config, control::registry()).await
    }

    /// The router of `config` with no network up and no dial: each network
    /// is a way that only names it (`route --check --to`, T-177). The specs
    /// are parsed. `route` builds it before each start and in `--check`:
    /// a fault of the file is a fault of the plan (GitHub #832, #833). It
    /// reads no usage file of the doors and writes none.
    pub fn plan(config: &Config) -> Result<Router> {
        let mut ways = HashMap::new();
        for (name, spec) in &config.networks {
            crate::networks::parse(spec)
                .map_err(|e| anyhow::anyhow!("networks.{name}: {}", e.text()))?;
            ways.insert(
                name.clone(),
                Way::destination(Arc::new(Named(name.clone()))),
            );
        }
        let keep = user_rules::Keep::dry(config.state_dir.as_deref());
        Router::build_in(config, ways, None, &keep)
    }

    fn build(config: &Config, ways: HashMap<String, Way>) -> Result<Router> {
        let usage = door_limit::usage_file(config.state_dir.as_deref());
        let keep = user_rules::Keep::new(config.state_dir.as_deref());
        Router::build_in(config, ways, usage, &keep)
    }

    /// [`Router::build`] with the usage file `usage` of the doors, and the
    /// place `keep` of the files of the guests.
    fn build_in(
        config: &Config,
        mut ways: HashMap<String, Way>,
        usage: Option<PathBuf>,
        keep: &user_rules::Keep,
    ) -> Result<Router> {
        // Each network sits behind a `Swap`: a reconnect or a rotate (T-180)
        // reaches each group, each rule and each door.
        let optionals = optional::of(config);
        let mut swaps = HashMap::new();
        for (name, way) in ways.iter_mut() {
            let swap = Arc::new(crate::network::Swap::new(way.dial.clone()));
            way.dial = swap.clone();
            // A name resolves through the network of its member (T-098).
            if let Some(upstream) = resolver_of(config, name)? {
                optional::resolves(&optionals, name, &upstream);
                let spec = config.networks.get(name).map_or("", String::as_str);
                let dial = guest::guard::to_target(spec, swap.clone());
                way.dial = Arc::new(resolving::Resolving::new(dial, upstream));
            } else if let Some(spec) = config.networks.get(name) {
                // A name of a guest flow is checked by address (T-654).
                way.dial = guest::guard::wrap(spec, way.dial.clone());
            }
            swaps.insert(name.clone(), swap);
            way.dial = carry::carrier(name, way.dial.clone());
            optional::wrap(&optionals, name, way, config.dial_timeout.get(name));
        }
        let mut groups = Vec::new();
        let mut tcp_splits = Vec::new();
        for (name, list) in &config.groups {
            let (_, members) = parse_group(&format!("{name}={list}"))
                .map_err(|e| anyhow::anyhow!("groups.{name}: {}", e.text()))?;
            let mut built = Vec::new();
            for (member, weight) in members {
                let way = ways.get(&member).with_context(|| {
                    format!("groups.{name}: {member:?} is not a network of the file")
                })?;
                let open = optional::open_gate(&optionals, &member);
                built.push(Member::new(&member, way.clone(), weight).open_while(open));
            }
            let policy = auto::policy(config, name, &built);
            // A group of links (`peer:FINGERPRINT/SERVICE`, T-288) takes the
            // limits of the link group and is a peer way.
            let peers = built
                .iter()
                .any(|m| m.way.addressing == crate::network::Addressing::Peer);
            if peers {
                crate::link_group::check_limits(&built)
                    .map_err(|e| anyhow::anyhow!("groups.{name}: {}", e.text()))?;
            }
            let made = if peers {
                Balance::peers(name, built)
            } else {
                Balance::new(name, built)
            };
            let mut group = made
                .map_err(|e| anyhow::anyhow!("groups.{name}: {}", e.text()))?
                .with_policy(policy);
            let split = config.splits.get(name);
            let split = split.map(|v| split_tcp::read(name, v, list)).transpose()?;
            if let Some(split) = split.as_ref().and_then(|s| s.as_ref()) {
                group = group
                    .with_split(&split.up, &split.down)
                    .map_err(|e| anyhow::anyhow!("splits.{name}: {}", e.text()))?;
            }
            let group = Arc::new(group);
            let mut way = group.way();
            if let Some(spec) = split.flatten().and_then(|s| s.tcp) {
                let tcp = Arc::new(split_tcp::TcpSplit::new(group.clone(), spec)?);
                way.dial = tcp.clone();
                tcp_splits.push((name.clone(), tcp));
            }
            ways.insert(name.clone(), way);
            groups.push((name.clone(), group));
        }
        optional::arm(&optionals, &ways);
        let doors = config
            .doors
            .iter()
            .enumerate()
            .map(|(i, d)| RouterDoor::build(&format!("doors[{i}]"), d, &ways, usage.clone(), keep))
            .collect::<Result<Vec<_>>>()?;
        let guests = config
            .guests
            .iter()
            .enumerate()
            .map(|(i, g)| {
                guest::RouterGuest::build(&format!("guests[{i}]"), g, &ways, keep).map(Arc::new)
            })
            .collect::<Result<Vec<_>>>()?;
        let (health, probed) = match &config.health {
            Some(h) => {
                let target = h.target.parse();
                let target = target.map_err(|_| anyhow::anyhow!("health.target"))?;
                (Some((target, h.thresholds()?)), None)
            }
            None => auto::health(config, &groups),
        };
        let egress = match &config.health {
            Some(h) => h.egress_checks(config)?,
            None => HashMap::new(),
        };
        let routes = guest::absent::Routes::new(&ways, &groups, &swaps, &optionals);
        let control = control::ControlState::new(
            swaps,
            &config.networks,
            config.state_dir.clone(),
            health.as_ref().map(|(_, t)| t.interval),
        );
        let control = Arc::new(control.with_optional(optionals));
        let live = Arc::new(live::Live::new(&doors));
        let _ = live.guests.routes.set(Arc::new(routes));
        let board = Arc::new(board::Board::new(control.clone(), groups.clone()));
        for (i, (g, c)) in guests.iter().zip(&config.guests).enumerate() {
            let spec = guest::hot::Spec::new(&format!("guests[{i}]"), c, &live.guests, keep)?;
            live.guests.insert(g.clone(), spec);
        }
        board.watch(&live);
        Ok(Router {
            board,
            ways,
            groups,
            doors,
            guests,
            health,
            probed,
            egress,
            control,
            live,
            tcp_splits,
            connects: config.probe.as_deref() != Some("off"),
        })
    }
}

#[cfg(test)]
mod auto_tests;
#[cfg(test)]
mod health_tests;
#[cfg(test)]
mod renew_tests;
#[cfg(test)]
mod resolver_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod udp_tests;
