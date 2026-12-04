//! `podnet doctor`: the path from this host to the Cloudflare edge.
//!
//! The doctor tests each hop that a tunnel needs, and gives a verdict for
//! each: `ok`, `refused` or `unknown`.
//!
//! * The proxy: which proxy each target uses, and if the URL has credentials
//!   (they are never printed).
//! * The TCP path (through the proxy when one applies) to the quick-tunnel
//!   API, the WARP API, the edge on 7844 by name and by address, and the
//!   MASQUE front door on 443. Each path is sampled up to 9 times, 125 ms
//!   apart, in at most 10 s for all paths: best, median, p95, jitter, loss.
//!   A refusal (a proxy 403, a TCP reset) is an answer, not a loss.
//! * TLS on each open path: the issuer of the chain, and if the chain ends at
//!   the roots that podnet expects. A proxy that answers 200 and sends no byte
//!   is named.
//! * UDP 7844: one QUIC packet (see [`crate::udp`]). A bind is not a test.
//!
//! The end is a table of the legs (`quic`, `http2`, `quic+warp`) with the
//! reason for each that cannot work.
//!
//! [`Scope`] limits the dials (T-635): `--offline` sends no packet and
//! gives the local rows only; `--private-only --probe-target URL` dials the
//! given URLs only. Each probe asks the one gate of [`scope`] before it dials.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::net::BoxedIo;
use crate::udp::Egress;

/// The limits of the doctor.
#[derive(Clone, Debug)]
pub struct Options {
    /// Samples of each TCP path.
    pub samples: usize,
    /// The time between two samples of one path.
    pub gap: Duration,
    /// The time limit of all samples.
    pub budget: Duration,
    /// The time limit of one connection, and of one TLS handshake.
    pub timeout: Duration,
    /// The relay to test (`--relay`); else `PODNET_RELAY`, else the default.
    pub relay: Option<String>,
    /// The SSH relay of `podnet ssh-relay` to test (`--ssh-relay`); else the
    /// relay of a running `ssh-relay` instance.
    pub ssh_relay: Option<SshRelayTarget>,
    /// The time limit of the whole run (`--quick`). A part that does not end
    /// in time gets the verdict `unknown`.
    pub deadline: Option<Duration>,
    /// The DERP servers of the row `derp` (`--derp-server`); else the fleet.
    pub derp: Option<Vec<crate::derp::Server>>,
    /// What the run may dial (`--offline`, `--private-only`).
    pub scope: Scope,
}

/// The time limit of `--quick`, measured from the launch of the process.
pub const QUICK_LIMIT: Duration = Duration::from_secs(15);

/// The time that `--quick` leaves inside [`QUICK_LIMIT`] after the run: the
/// print of the report and the exit (0.32 to 0.43 s under a load of 9 on 4
/// CPUs, T-651).
pub const QUICK_RESERVE: Duration = Duration::from_millis(750);

/// The launch cost that `--quick` uses when the process did not call
/// [`mark_launch`] (a caller of the library).
pub const LAUNCH_GUESS: Duration = Duration::from_secs(1);

/// The time of the launch, from [`mark_launch`].
static LAUNCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Keep the time of the launch of the process: call it first in `main`.
/// The limit of `--quick` counts from this time (T-651): the launch cost
/// grows with the load of the host.
pub fn mark_launch() {
    LAUNCH.get_or_init(Instant::now);
}

/// The time since [`mark_launch`], or [`LAUNCH_GUESS`] with no mark.
pub fn since_launch() -> Duration {
    LAUNCH.get().map_or(LAUNCH_GUESS, Instant::elapsed)
}

impl Options {
    /// The limits of `--quick`: one sample for each path and 15 s for the
    /// whole command from launch. The run gets what the launch and
    /// [`QUICK_RESERVE`] leave.
    pub fn quick() -> Self {
        Self {
            samples: 1,
            deadline: Some(quick_deadline(since_launch())),
            ..Self::default()
        }
    }
}

/// The time of the run of `--quick` after a launch of `launch`.
fn quick_deadline(launch: Duration) -> Duration {
    QUICK_LIMIT
        .saturating_sub(QUICK_RESERVE)
        .saturating_sub(launch)
}

impl Default for Options {
    fn default() -> Self {
        Self {
            samples: 9,
            gap: Duration::from_millis(125),
            budget: Duration::from_secs(10),
            timeout: Duration::from_secs(3),
            relay: None,
            ssh_relay: None,
            deadline: None,
            derp: None,
            scope: Scope::Full,
        }
    }
}

/// A verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Refused,
    Unknown,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Ok => "ok",
            Verdict::Refused => "fail",
            Verdict::Unknown => "unknown",
        }
    }
}

/// The TLS that a target speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tls {
    /// A public web name: the roots of podnet (`--ca-file`, the system, webpki).
    Web,
    /// The edge: SNI `h2.cftunnel.com`, and the Cloudflare edge roots.
    Edge,
    /// The MASQUE front door: SNI of MASQUE, ALPN h2. Its certificate is
    /// pinned to a key that only a registered device knows, so the doctor
    /// gives the issuer and does not judge it.
    Masque,
    /// A loopback relay on `http://`: a plain check, no TLS.
    Plain,
}

/// One target of the doctor.
#[derive(Clone, Debug)]
pub struct Target {
    pub id: &'static str,
    pub host: String,
    pub port: u16,
    pub tls: Tls,
}

impl Target {
    fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

pub use crate::services::{masque_address, masque_address_v6};

mod targets;
pub use targets::targets;

/// One sample of a TCP path.
#[derive(Clone, Debug)]
enum Sample {
    Open(Duration),
    Refused(Duration, String),
    Lost(String),
}

/// The result of one TCP path.
#[derive(Clone, Debug)]
pub struct Path {
    pub target: Target,
    pub via: Option<String>,
    pub verdict: Verdict,
    pub detail: String,
    pub sent: usize,
    pub answered: usize,
    pub best: Option<Duration>,
    pub median: Option<Duration>,
    pub p95: Option<Duration>,
    pub jitter: Option<Duration>,
    pub tls: Option<TlsResult>,
    /// The answer of the resolver chain for the host (issue 128): the
    /// addresses and the time, or the error. None for an address, and for
    /// a path through a proxy (the proxy resolves the name).
    pub dns: Option<Result<(Vec<std::net::IpAddr>, Duration), String>>,
}

impl Path {
    pub fn loss(&self) -> f64 {
        if self.sent == 0 {
            0.0
        } else {
            (self.sent - self.answered) as f64 / self.sent as f64
        }
    }

    /// The verdict of the path and of its TLS together. A path with no TLS
    /// (an `http://` target) is usable when TCP works (T-709).
    pub fn usable(&self) -> (Verdict, String) {
        match (&self.verdict, &self.tls) {
            (Verdict::Ok, Some(tls)) => (tls.verdict, tls.detail.clone()),
            (Verdict::Ok, None) if self.target.tls == Tls::Plain => {
                (Verdict::Ok, self.detail.clone())
            }
            (Verdict::Ok, None) => (Verdict::Unknown, "no TLS result".into()),
            (verdict, _) => (*verdict, self.detail.clone()),
        }
    }
}

/// The result of a TLS handshake.
#[derive(Clone, Debug)]
pub struct TlsResult {
    pub verdict: Verdict,
    pub issuer: Option<String>,
    pub detail: String,
    /// The key exchange of a handshake that ended: `X25519MLKEM768
    /// (hybrid)` or `X25519 (classical)` (`pod_tls::groups::Taken`).
    pub exchange: Option<pod_tls::groups::Taken>,
}

impl TlsResult {
    /// The lines of the text report: the verdict, then the key exchange of
    /// a handshake that ended (PodUtils/podcrates@T-2101).
    pub fn lines(&self) -> String {
        let mut out = format!("    tls {}: {}\n", self.verdict.name(), self.detail);
        if let Some(taken) = &self.exchange {
            out.push_str(&format!("    key exchange {taken}\n"));
        }
        out
    }
}

/// One leg and its verdict.
#[derive(Clone, Debug)]
pub struct Leg {
    pub name: &'static str,
    pub verdict: Verdict,
    pub reason: String,
}

/// The report of the doctor.
#[derive(Clone, Debug)]
pub struct Report {
    pub proxy: Value,
    pub paths: Vec<Path>,
    pub udp: (std::net::SocketAddr, Egress),
    pub names: Option<String>,
    pub legs: Vec<Leg>,
    /// The clock of this host against the Date of an API (issue 128).
    pub clock: Clock,
    /// The installed git, for git serve (T-094).
    pub git: Git,
    /// The SSH relay of `podnet ssh-relay` (T-165).
    pub ssh_relay: SshRelay,
    /// The carriers of `podnet link` (T-265).
    pub carriers: Carriers,
    /// True for a run of `--quick`.
    pub quick: bool,
    /// The probes of the lanes `masque_udp443` and `ws_upgrade` (T-260).
    pub probes: Probes,
    /// The class of the NAT of this host (T-543, `pod-natprobe`).
    pub nat: Nat,
    /// derper's probe of the DERP servers (T-128).
    pub derp: Derp,
    /// TLS ECH probe row when `--ech` or `--ech-grease` is active.
    pub ech: Option<crate::ech::DoctorRow>,
    /// The local census of this host (T-635).
    pub local: Local,
    /// What the run could dial (T-635).
    pub scope: Scope,
    /// The probes that the scope skipped, by name.
    pub skipped: Vec<&'static str>,
}

/// The clock of this host against the `Date` header of an answer.
#[derive(Clone, Debug)]
pub struct Clock {
    pub verdict: Verdict,
    /// This host minus the remote, in seconds.
    pub skew: Option<i64>,
    pub detail: String,
}

/// A skew of the clock above this breaks TLS (certificates) and tokens.
pub const CLOCK_LIMIT: i64 = 300;

/// The roads of podnet and their legs: a road works when one of its legs
/// works.
pub const ROADS: &[(&str, &[&str])] = &[
    ("direct", &["quic", "http2"]),
    ("warp", &["quic+warp"]),
    ("relay", &["http2+relay"]),
];

impl Report {
    /// True when at least one leg can work.
    pub fn ok(&self) -> bool {
        self.legs.iter().any(|l| l.verdict == Verdict::Ok)
    }

    /// The verdict of the run, for the exit code and `scope.ok`: a full run
    /// passes when a leg can work ([`Report::ok`]); `--offline` always
    /// passes; `--private-only` passes when each probe target has TCP (and
    /// TLS for `https://` and `wss://`).
    pub fn passed(&self) -> bool {
        match &self.scope {
            Scope::Full => self.ok(),
            Scope::Offline => true,
            Scope::Private(list) => !list.is_empty() && self.answering() == list.len(),
        }
    }

    /// The probe targets that answer: TCP, and TLS for `https://`.
    fn answering(&self) -> usize {
        let usable = |p: &&Path| match p.target.tls {
            Tls::Plain => p.verdict == Verdict::Ok,
            _ => p.usable().0 == Verdict::Ok,
        };
        self.paths
            .iter()
            .filter(|p| p.target.id == "probe")
            .filter(usable)
            .count()
    }

    /// The line of the scope: the mode, the targets and the skipped probes.
    fn scope_line(&self) -> String {
        let mut line = format!("scope  {}", self.scope.word());
        let targets: Vec<&str> = self
            .scope
            .targets()
            .iter()
            .map(|t| t.url.as_str())
            .collect();
        if !targets.is_empty() {
            line.push_str(&format!(": dials only {}", targets.join(", ")));
        }
        if !self.skipped.is_empty() {
            line.push_str(&format!("; skipped: {}", self.skipped.join(", ")));
        }
        line + "\n"
    }

    /// The verdict of each road of [`ROADS`], with the reason of its first
    /// leg.
    pub fn roads(&self) -> Vec<(&'static str, Verdict, String)> {
        ROADS
            .iter()
            .filter_map(|(road, legs)| {
                let legs: Vec<&Leg> = self
                    .legs
                    .iter()
                    .filter(|l| legs.contains(&l.name))
                    .collect();
                let first = legs.first()?;
                Some(match legs.iter().find(|l| l.verdict == Verdict::Ok) {
                    Some(ok) => (*road, Verdict::Ok, format!("{}: {}", ok.name, ok.reason)),
                    None => (
                        *road,
                        first.verdict,
                        format!("{}: {}", first.name, first.reason),
                    ),
                })
            })
            .collect()
    }

    pub fn text(&self) -> String {
        let ms = |d: Option<Duration>| match d {
            Some(d) => format!("{:.1}", d.as_secs_f64() * 1000.0),
            None => "-".into(),
        };
        let mut out = self.scope_line();
        out.push_str(&self.local.line());
        out.push_str(&format!(
            "proxy  {}\n\n",
            self.proxy["text"].as_str().unwrap_or("")
        ));
        out.push_str(
            "path                                  verdict  best ms  median   p95  jitter  loss\n",
        );
        for p in &self.paths {
            out.push_str(&format!(
                "{:<37} {:<8} {:>7} {:>7} {:>5} {:>7} {:>4.0}%\n",
                p.target.authority(),
                p.verdict.name(),
                ms(p.best),
                ms(p.median),
                ms(p.p95),
                ms(p.jitter),
                p.loss() * 100.0
            ));
            match &p.dns {
                Some(Ok((addrs, took))) => out.push_str(&format!(
                    "    dns {} ({} ms)\n",
                    addrs
                        .iter()
                        .map(|a| a.to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                    ms(Some(*took))
                )),
                Some(Err(e)) => out.push_str(&format!("    dns failed: {e}\n")),
                None => {}
            }
            if p.verdict != Verdict::Ok && !matches!(p.dns, Some(Err(_))) {
                out.push_str(&format!("    {}\n", p.detail));
            }
            if let Some(tls) = &p.tls {
                out.push_str(&tls.lines());
            }
        }
        out.push_str(&format!(
            "\nudp    {}  {}: {}\n",
            self.udp.0,
            self.udp.1.name(),
            self.udp.1.detail()
        ));
        out.push_str(&format!(
            "nat    {}: {}\n",
            self.nat.verdict.name(),
            self.nat.detail
        ));
        out.push_str(&self.derp.line());
        if let Some(names) = &self.names {
            out.push_str(&format!("names  {names}\n"));
        }
        out.push_str("\nlegs\n");
        for leg in &self.legs {
            out.push_str(&format!(
                "  {:<10} {:<8} {}\n",
                leg.name,
                leg.verdict.name(),
                leg.reason
            ));
        }
        out.push_str(&format!(
            "\nclock  {}: {}\n",
            self.clock.verdict.name(),
            self.clock.detail
        ));
        out.push_str(&self.git.line());
        out.push_str(&self.ssh_relay.line());
        out.push_str(&self.carriers.text());
        out.push_str(&crate::warp::h3::doctor_lines().join("\n"));
        let ech_line = self
            .ech
            .as_ref()
            .map_or_else(crate::ech::DoctorRow::off_line, |e| {
                e.text().trim_end().into()
            });
        out.push_str(&format!("\n{ech_line}\n\nroads\n"));
        for (road, verdict, reason) in self.roads() {
            out.push_str(&format!("  {road:<10} {:<8} {reason}\n", verdict.name()));
        }
        let can = self
            .legs
            .iter()
            .filter(|l| l.verdict == Verdict::Ok)
            .count();
        out.push_str(&match &self.scope {
            Scope::Full => format!(
                "\npodnet doctor: {can} of {} legs can work on this host\n",
                self.legs.len()
            ),
            Scope::Offline => "\npodnet doctor: --offline sent no packet\n".into(),
            Scope::Private(list) => format!(
                "\npodnet doctor: {} of {} probe targets answer\n",
                self.answering(),
                list.len()
            ),
        });
        out.push_str(&format!("next: {}\n", self.next()));
        out
    }

    /// The step to take now (E5): the command that uses a leg that can
    /// work, else what to look at first.
    pub fn next(&self) -> String {
        match &self.scope {
            Scope::Full => {}
            Scope::Offline => {
                return "podnet doctor --private-only --probe-target URL dials one private target; podnet doctor dials the public paths".into()
            }
            Scope::Private(_) if self.passed() => {
                return "each probe target answers; podnet doctor with no --private-only also dials the public paths".into()
            }
            Scope::Private(_) => {
                return "a probe target does not answer: read its path line above".into()
            }
        }
        if self.clock.verdict == Verdict::Refused {
            // The detail names the fix (timedatectl, ntpdate).
            return self.clock.detail.clone();
        }
        let ok = |name: &str| {
            self.legs
                .iter()
                .any(|l| l.name == name && l.verdict == Verdict::Ok)
        };
        let url = "--url http://localhost:8080";
        if ok("quic") || ok("http2") || ok("quic+warp") {
            // --transport auto tries quic, http2 and quic+warp in turn.
            format!("podnet tunnel {url} (the default legs work here)")
        } else if ok("http2+relay") {
            format!("podnet tunnel --transport relay {url} (only the relay works here)")
        } else {
            "no leg works: read the proxy and path lines above, then podnet bug-report --doctor for an issue".to_string()
        }
    }
}

mod carrier_check;
mod clock_check;
mod git_check;
mod json;
mod lane_probes;
pub use carrier_check::{CarrierRow, Carriers};
use clock_check::clock;
pub use clock_check::parse_imf_fixdate;
pub use git_check::Git;
pub use json::{lanes, Lane, LANES};
pub use lane_probes::{LaneProbe, Probes};
mod ssh_relay_check;
pub use ssh_relay_check::{SshRelay, SshRelayTarget};
mod tls_check;
use tls_check::tls;
mod nat_check;
pub use nat_check::Nat;
mod derp_check;
pub use derp_check::{Derp, MAIN_PROBES};
mod proxy_row;
use proxy_row::proxy_report;
mod census;
pub use census::Local;
mod runner;
pub use runner::run;
use runner::LATE;
pub mod scope;
pub use scope::{ProbeTarget, Scope};

/// Best, median, 95th percentile, and jitter (the mean difference of two
/// samples in a row).
fn stats(
    times: &[Duration],
) -> (
    Option<Duration>,
    Option<Duration>,
    Option<Duration>,
    Option<Duration>,
) {
    if times.is_empty() {
        return (None, None, None, None);
    }
    let mut sorted = times.to_vec();
    sorted.sort();
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    let jitter = (times.len() > 1).then(|| {
        let sum: Duration = times.windows(2).map(|w| w[1].abs_diff(w[0])).sum();
        sum / (times.len() - 1) as u32
    });
    (Some(sorted[0]), Some(at(0.5)), Some(at(0.95)), jitter)
}

fn classify(err: &anyhow::Error, took: Duration) -> Sample {
    if let Some(refusal) = crate::egress::refusal(err) {
        let text = if refusal.status > 0 {
            format!("proxy {}: {}", refusal.status, refusal.text)
        } else {
            format!("proxy: {}", refusal.text)
        };
        return Sample::Refused(took, text);
    }
    // Issue 180: a local answer is a refusal: the port is closed, the
    // network or the host is unreachable, a firewall refused (EPERM).
    let refused = err.chain().find_map(|e| {
        e.downcast_ref::<std::io::Error>().and_then(|io| {
            use std::io::ErrorKind::*;
            match io.kind() {
                ConnectionRefused => Some("connection refused"),
                NetworkUnreachable => Some("network unreachable"),
                HostUnreachable => Some("host unreachable"),
                PermissionDenied => Some("not permitted"),
                _ => None,
            }
        })
    });
    if let Some(what) = refused {
        return Sample::Refused(took, format!("{what}: {err:#}"));
    }
    Sample::Lost(format!("{err:#}"))
}

/// What the proxy does with names and with addresses (the edge on 7844).
fn names(paths: &[Path]) -> Option<String> {
    let find = |id: &str| paths.iter().find(|p| p.target.id == id);
    let (name, address) = (find("edge-name")?, find("edge-address")?);
    name.via.as_ref()?;
    let text = match (name.verdict, address.verdict) {
        (Verdict::Ok, Verdict::Ok) => "the proxy carries names and IP addresses",
        (Verdict::Ok, Verdict::Refused) => {
            "the proxy allows names and refuses IP addresses; the edge legs dial addresses"
        }
        (Verdict::Refused, Verdict::Ok) => "the proxy refuses names and allows IP addresses",
        (Verdict::Refused, Verdict::Refused) => "the proxy refuses names and IP addresses on 7844",
        _ => "no answer for a name or an address on 7844",
    };
    Some(text.to_string())
}

fn legs(paths: &[Path], udp: &Egress) -> Vec<Leg> {
    let find = |id: &str| paths.iter().find(|p| p.target.id == id);
    let via_proxy = crate::egress::proxy_for(crate::services::edge_region_name(), 7844).is_some();
    let udp_off = crate::udp::choice_from_env().ok() == Some(crate::udp::Choice::Off);
    let quic = if udp_off {
        Leg {
            name: "quic",
            verdict: Verdict::Refused,
            reason: "PODNET_UDP=off".into(),
        }
    } else if via_proxy {
        Leg {
            name: "quic",
            verdict: Verdict::Refused,
            reason: "a proxy is set, and no proxy carries UDP".into(),
        }
    } else {
        match udp {
            Egress::Answered(d) => Leg {
                name: "quic",
                verdict: Verdict::Ok,
                reason: format!("UDP 7844 answered: {d}"),
            },
            Egress::Refused(d) => Leg {
                name: "quic",
                verdict: Verdict::Refused,
                reason: format!("UDP 7844: {d}"),
            },
            Egress::Unknown(d) => Leg {
                name: "quic",
                verdict: Verdict::Unknown,
                reason: format!("UDP 7844: {d}"),
            },
        }
    };
    let leg = |name: &'static str, ids: &[&str]| {
        for id in ids {
            let Some(p) = find(id) else { continue };
            let (verdict, why) = p.usable();
            if verdict != Verdict::Ok {
                return Leg {
                    name,
                    verdict,
                    reason: format!("{}: {why}", p.target.authority()),
                };
            }
        }
        // T-709: an `http://` relay has no TLS; its leg checks TCP only.
        let plain = ids
            .iter()
            .any(|id| find(id).is_some_and(|p| p.target.tls == Tls::Plain));
        Leg {
            name,
            verdict: Verdict::Ok,
            reason: ids
                .iter()
                .filter_map(|id| find(id).map(|p| p.target.authority()))
                .collect::<Vec<_>>()
                .join(" and ")
                + match plain {
                    true => ": TCP works; no TLS (http:// relay)",
                    false => ": TCP and TLS work",
                },
        }
    };
    // The front door of IPv6 counts when the one of IPv4 does not work.
    let masque = match find("masque-v6") {
        Some(p)
            if p.usable().0 == Verdict::Ok
                && find("masque").is_none_or(|m| m.usable().0 != Verdict::Ok) =>
        {
            "masque-v6"
        }
        _ => "masque",
    };
    let mut legs = vec![
        quic,
        leg("http2", &["edge-address"]),
        leg("quic+warp", &[masque, "warp-api"]),
    ];
    if find("relay").is_some() {
        let mut relay = leg("http2+relay", &["relay"]);
        if relay.verdict == Verdict::Ok {
            relay.reason.push_str("; the relay protocol is not tried");
        }
        legs.push(relay);
    }
    legs
}

#[cfg(test)]
mod tests;
