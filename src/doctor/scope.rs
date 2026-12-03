//! What `podnet doctor` may dial (T-635, GitHub #811): each probe
//! (`Scope::Full`), no probe at all (`--offline`), or the URLs of
//! `--probe-target` alone (`--private-only`).
//!
//! Each probe of the doctor that sends a packet asks the `Gate` before it
//! starts: the lookup of a name, a TCP path and its TLS, the UDP probes of
//! 7844 and of MASQUE, the WebSocket upgrade, the NAT probe, the DERP probe,
//! the clock, the SSH relay and the ECH records. A probe that the scope
//! refuses does not run: its row says `skipped`, and the key
//! `scope.skipped` of `--json` names it.
//!
//! Under `--private-only`, a name of a probe target resolves with the pins
//! of `--resolve` and the system resolver only: the chain of podnet asks
//! DoH servers (1.1.1.1 first) when the system resolver has no answer, and
//! the scope forbids that dial.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};

use super::{Target, Tls};
use crate::net::BoxedIo;
use crate::udp::Egress;

/// The dials that a run of the doctor may make.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Each probe (the default).
    #[default]
    Full,
    /// No probe: the local rows only (`--offline`).
    Offline,
    /// The probe targets only (`--private-only --probe-target URL`).
    Private(Vec<ProbeTarget>),
}

/// The reason of a probe that `--offline` skips.
pub const OFFLINE: &str = "skipped: --offline sends no packet";
/// The reason of a probe that `--private-only` skips.
pub const PRIVATE: &str = "skipped: --private-only dials only the --probe-target URLs";

impl Scope {
    /// The word of the scope in `scope.mode` of `--json`.
    pub fn word(&self) -> &'static str {
        match self {
            Scope::Full => "full",
            Scope::Offline => "offline",
            Scope::Private(_) => "private-only",
        }
    }

    pub fn is_full(&self) -> bool {
        matches!(self, Scope::Full)
    }

    /// The probe targets (`--private-only`), else none.
    pub fn targets(&self) -> &[ProbeTarget] {
        match self {
            Scope::Private(list) => list,
            _ => &[],
        }
    }

    /// May `probe` dial `host:port`? The error is the reason of the skip.
    /// A lookup (`Probe::Dns`) matches a target by its host alone.
    pub fn decide(&self, probe: Probe, host: &str, port: u16) -> Result<(), &'static str> {
        match self {
            Scope::Full => Ok(()),
            Scope::Offline => Err(OFFLINE),
            Scope::Private(list) => {
                let host = host.trim_start_matches('[').trim_end_matches(']');
                let hit = |t: &ProbeTarget| {
                    t.host.eq_ignore_ascii_case(host) && (probe == Probe::Dns || t.port == port)
                };
                if probe.targeted() && list.iter().any(hit) {
                    Ok(())
                } else {
                    Err(PRIVATE)
                }
            }
        }
    }
}

/// One URL of `--probe-target`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeTarget {
    /// The URL as given.
    pub url: String,
    /// The host, with no brackets for an IPv6 address.
    pub host: String,
    pub port: u16,
    /// True for `https://` and `wss://`: the path gets a TLS check.
    pub tls: bool,
}

impl ProbeTarget {
    /// Parse `http://`, `https://`, `ws://` or `wss://HOST[:PORT][/PATH]`.
    /// The error is one line for exit 64.
    pub fn parse(url: &str) -> Result<ProbeTarget, String> {
        let text = url.trim();
        let bad = |why: &str| format!("--probe-target {text:?}: {why}");
        let Some((scheme, rest)) = text.split_once("://") else {
            return Err(bad(
                "give a URL: http://, https://, ws:// or wss://HOST[:PORT]",
            ));
        };
        let (tls, default) = match scheme.to_ascii_lowercase().as_str() {
            "https" | "wss" => (true, 443),
            "http" | "ws" => (false, 80),
            _ => return Err(bad("the scheme is not http, https, ws or wss")),
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.contains('@') {
            // The line names no part of the URL: the user info can hold a
            // password.
            return Err(
                "--probe-target: remove the user info of the URL; the doctor sends no credentials"
                    .into(),
            );
        }
        let (host, port) = split_authority(authority, default)
            .ok_or_else(|| bad("give HOST or HOST:PORT (a port of 1 to 65535)"))?;
        if host.parse::<IpAddr>().is_err() {
            pod_core::names::check_host(&host).map_err(|why| bad(&why))?;
        }
        Ok(ProbeTarget {
            url: text.to_string(),
            host,
            port,
            tls,
        })
    }

    /// The TCP path of the target: the row `probe` of `paths`.
    pub fn target(&self) -> Target {
        Target {
            id: "probe",
            host: self.host.clone(),
            port: self.port,
            tls: if self.tls { Tls::Web } else { Tls::Plain },
        }
    }
}

/// `HOST`, `HOST:PORT`, `[IPV6]` or `[IPV6]:PORT`.
fn split_authority(authority: &str, default: u16) -> Option<(String, u16)> {
    let port_of = |p: &str| p.parse::<u16>().ok().filter(|p| *p > 0);
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        host.parse::<std::net::Ipv6Addr>().ok()?;
        let port = match after {
            "" => default,
            _ => port_of(after.strip_prefix(':')?)?,
        };
        return Some((host.to_string(), port));
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port_of(port)?),
        None => (authority, default),
    };
    (!host.is_empty()).then(|| (host.to_ascii_lowercase(), port))
}

/// A probe of the doctor that sends a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Probe {
    /// The lookup of the name of a path.
    Dns,
    /// The TCP samples of a path.
    Path,
    /// The TLS handshake of a path.
    Tls,
    /// One QUIC packet to the edge on UDP 7844.
    Udp,
    /// One QUIC packet to MASQUE on UDP 443.
    MasqueUdp,
    /// The WebSocket upgrade to the edge host.
    WsUpgrade,
    /// STUN to the servers of `pod-services`.
    Nat,
    /// derper's probe of the DERP servers.
    Derp,
    /// A HEAD request for the `Date` of an API.
    Clock,
    /// The SSH relay of `podnet ssh-relay`.
    SshRelay,
    /// The HTTPS records of `--ech`.
    Ech,
}

impl Probe {
    /// Each probe, in the order of `scope.skipped`.
    pub const ALL: [Probe; 11] = [
        Probe::Dns,
        Probe::Path,
        Probe::Tls,
        Probe::Udp,
        Probe::MasqueUdp,
        Probe::WsUpgrade,
        Probe::Nat,
        Probe::Derp,
        Probe::Clock,
        Probe::SshRelay,
        Probe::Ech,
    ];

    /// The name of the probe in `scope.skipped`.
    pub fn name(self) -> &'static str {
        match self {
            Probe::Dns => "dns",
            Probe::Path => "path",
            Probe::Tls => "tls",
            Probe::Udp => "udp",
            Probe::MasqueUdp => "masque_udp443",
            Probe::WsUpgrade => "ws_upgrade",
            Probe::Nat => "nat",
            Probe::Derp => "derp",
            Probe::Clock => "clock",
            Probe::SshRelay => "ssh_relay",
            Probe::Ech => "ech",
        }
    }

    /// The probes that `--private-only` lets dial a probe target.
    fn targeted(self) -> bool {
        matches!(self, Probe::Dns | Probe::Path | Probe::Tls)
    }
}

/// A function that sees each dial that the gate lets through (a test).
pub(crate) type Hook = Arc<dyn Fn(Probe, &str, u16) + Send + Sync>;

/// The one gate of the dials of a run. Each probe asks it before the dial.
pub(crate) struct Gate {
    scope: Scope,
    skipped: Mutex<BTreeSet<Probe>>,
    hook: Option<Hook>,
}

impl Gate {
    pub(crate) fn new(scope: Scope) -> Arc<Gate> {
        Arc::new(Gate {
            scope,
            skipped: Mutex::new(BTreeSet::new()),
            hook: None,
        })
    }

    /// A gate that calls `hook` before each dial that it lets through.
    #[cfg(test)]
    pub(crate) fn with_hook(scope: Scope, hook: Hook) -> Arc<Gate> {
        Arc::new(Gate {
            scope,
            skipped: Mutex::new(BTreeSet::new()),
            hook: Some(hook),
        })
    }

    pub(crate) fn scope(&self) -> &Scope {
        &self.scope
    }

    /// Ask before a dial of `probe` to `host:port`. The error is the reason
    /// of the skip, and the probe goes into [`Gate::skipped`].
    pub(crate) fn ask(&self, probe: Probe, host: &str, port: u16) -> Result<(), &'static str> {
        match self.scope.decide(probe, host, port) {
            Ok(()) => {
                if let Some(hook) = &self.hook {
                    hook(probe, host, port);
                }
                Ok(())
            }
            Err(why) => {
                if let Ok(mut skipped) = self.skipped.lock() {
                    skipped.insert(probe);
                }
                Err(why)
            }
        }
    }

    /// The probes that the scope skipped, in the order of [`Probe::ALL`].
    pub(crate) fn skipped(&self) -> Vec<&'static str> {
        self.skipped
            .lock()
            .map(|s| s.iter().map(|p| p.name()).collect())
            .unwrap_or_default()
    }

    /// The addresses of `host`: the chain of podnet for a full run; the pins
    /// and the system resolver alone (no DoH) for a probe target.
    pub(crate) async fn resolve(&self, host: &str) -> Result<Vec<IpAddr>> {
        self.ask(Probe::Dns, host, 0).map_err(|why| anyhow!(why))?;
        if self.scope.is_full() {
            return crate::resolve::resolve(host).await;
        }
        let deadline = tokio::time::Instant::now() + crate::resolve::STEP_TIMEOUT;
        crate::resolve::plain()
            .ips(host, deadline)
            .await
            .map_err(|e| anyhow!("resolving {host} with the pins and the system resolver: {e}"))
    }

    /// A TCP connection of `probe` to `host:port`: through the proxy of the
    /// process when one applies, else direct. A name of a probe target
    /// resolves with [`Gate::resolve`].
    pub(crate) async fn tcp(
        &self,
        probe: Probe,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> Result<BoxedIo> {
        self.ask(probe, host, port).map_err(|why| anyhow!(why))?;
        let direct = crate::egress::proxy_for(host, port).is_none();
        if !self.scope.is_full() && direct && host.parse::<IpAddr>().is_err() {
            // The policy decides on the name before the lookup, as
            // `egress::dial` does; `dial_addrs` checks each address again.
            if let Err(refused) = crate::policy::permit(host, port) {
                return Err(anyhow::Error::new(refused));
            }
            let addrs: Vec<SocketAddr> = self
                .resolve(host)
                .await?
                .into_iter()
                .map(|ip| SocketAddr::new(ip, port))
                .collect();
            if addrs.is_empty() {
                return Err(anyhow!("resolving {host}: no address"));
            }
            let (_, stream) = crate::egress::dial_addrs(&addrs, timeout).await?;
            return Ok(Box::new(stream));
        }
        crate::egress::dial(host, port, None, timeout).await
    }

    /// One QUIC packet of `probe` to `addr`, or `unknown` with the reason
    /// of the skip. This blocks.
    pub(crate) fn udp(&self, probe: Probe, addr: SocketAddr, deadline: Duration) -> Egress {
        match self.ask(probe, &addr.ip().to_string(), addr.port()) {
            Ok(()) => crate::udp::probe(addr, deadline),
            Err(why) => Egress::Unknown(why.into()),
        }
    }
}

#[cfg(test)]
mod tests;
