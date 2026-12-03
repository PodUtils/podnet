//! The SSH relay of `podnet ssh-relay` (T-165): the TCP connect, the SSH
//! banner and the auth with the user. The probe opens no session and asks
//! for no forward.

use super::*;
use crate::relay::probe::{probe, Failure, Probe};
use crate::relay::{RelayConfig, UrlRule};

/// The relay to test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshRelayTarget {
    /// `HOST:PORT`.
    pub address: String,
    pub user: String,
    /// An HTTP CONNECT proxy, `HOST:PORT`, or `https://HOST:PORT` for one
    /// inside TLS.
    pub proxy: Option<String>,
    /// Why the probe does not dial: the proxy of the host is one that the
    /// probe cannot use (T-322).
    pub refusal: Option<String>,
    /// Where the target comes from: `flag`, or `instance NAME`.
    pub source: String,
}

impl SshRelayTarget {
    /// The target of the flags `--ssh-relay`, `--ssh-user` and
    /// `--connect-proxy` (T-322). The proxy is the flag, else the proxy that
    /// the rules of the process give for the relay (`--proxy`, `PODNET_PROXY`,
    /// the variables of the environment, `NO_PROXY`), else none.
    pub fn of_flags(address: String, user: String, connect_proxy: Option<String>) -> Self {
        let resolved = address
            .rsplit_once(':')
            .and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)))
            .and_then(|(host, port)| crate::egress::proxy_for(host, port));
        let (proxy, refusal) = match choose_proxy(connect_proxy.as_deref(), resolved.as_ref()) {
            Ok(proxy) => (proxy, None),
            Err(why) => (None, Some(why)),
        };
        Self {
            address,
            user,
            proxy,
            refusal,
            source: "flag".into(),
        }
    }
}

/// The proxy of the probe, as `HOST:PORT` of an HTTP CONNECT proxy: the
/// flag, else the `resolved` proxy, else none (a direct dial). The probe sends
/// CONNECT with no `Proxy-Authorization`, so it refuses a proxy that is not
/// HTTP on TCP, and a proxy with credentials. The text of a refusal names the
/// proxy with no credentials.
pub(super) fn choose_proxy(
    flag: Option<&str>,
    resolved: Option<&pod_proxy::Proxy>,
) -> Result<Option<String>, String> {
    if let Some(flag) = flag {
        return Ok(Some(flag.to_string()));
    }
    let Some(proxy) = resolved else {
        return Ok(None);
    };
    // T-614: an https:// proxy is CONNECT inside TLS, with the roots of the
    // process.
    let kind = proxy.kind();
    let http = matches!(
        kind,
        pod_proxy::ProxyKind::Http | pod_proxy::ProxyKind::Https
    ) && matches!(proxy.carrier(), pod_proxy::Carrier::Tcp);
    if !http {
        return Err(format!(
            "the SSH relay probe needs an HTTP CONNECT proxy; the proxy {} is not one",
            proxy.label()
        ));
    }
    if proxy.has_credentials() {
        return Err(format!(
            "the SSH relay probe needs an unauthenticated HTTP CONNECT proxy; the proxy {} has credentials",
            proxy.label()
        ));
    }
    match kind {
        pod_proxy::ProxyKind::Https => Ok(Some(format!("https://{proxy}"))),
        _ => Ok(Some(proxy.to_string())),
    }
}

/// The row of the SSH relay.
#[derive(Clone, Debug)]
pub struct SshRelay {
    pub verdict: Verdict,
    pub target: Option<SshRelayTarget>,
    pub probe: Option<Probe>,
    pub detail: String,
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10000.0).round() / 10.0
}

impl SshRelay {
    /// The row when no relay is given.
    pub(super) fn none() -> Self {
        Self {
            verdict: Verdict::Unknown,
            target: None,
            probe: None,
            detail: "no SSH relay is given".into(),
        }
    }

    /// The row of a relay that the scope of the run does not dial (T-635).
    pub(super) fn skipped(target: SshRelayTarget, why: &str) -> Self {
        Self {
            verdict: Verdict::Unknown,
            detail: format!("{} ({}): {why}", target.address, target.source),
            target: Some(target),
            probe: None,
        }
    }

    pub(super) fn late() -> Self {
        Self {
            verdict: Verdict::Unknown,
            target: None,
            probe: None,
            detail: LATE.into(),
        }
    }

    pub(super) fn to_json(&self) -> Value {
        let probe = self.probe.as_ref();
        json!({
            "verdict": self.verdict.name(),
            "status": self.verdict.name(),
            "relay": self.target.as_ref().map(|t| t.address.clone()),
            "user": self.target.as_ref().map(|t| t.user.clone()),
            "source": self.target.as_ref().map(|t| t.source.clone()),
            "connect_ms": probe.and_then(|p| p.connect).map(ms),
            "banner": probe.and_then(|p| p.banner.clone()),
            "proxy": self.target.as_ref().and_then(|t| t.proxy.as_ref()).map(|p| match p.contains("://") {
                true => p.clone(),
                false => format!("http://{p}"),
            }),
            "auth": probe.and_then(|p| p.auth),
            "auth_method": probe.and_then(|p| p.method),
            "total_ms": probe.map(|p| ms(p.total)),
            "detail": self.detail,
        })
    }

    pub(super) fn line(&self) -> String {
        format!("\nssh-relay {}: {}\n", self.verdict.name(), self.detail)
    }
}

/// Ask `gate` before the probe of `target` dials it.
pub(super) fn ask(gate: &scope::Gate, target: &SshRelayTarget) -> Result<(), &'static str> {
    let (host, port) = target
        .address
        .rsplit_once(':')
        .map_or((target.address.as_str(), 0), |(h, p)| {
            (h, p.parse().unwrap_or(0))
        });
    gate.ask(scope::Probe::SshRelay, host, port)
}

/// Test `target`. All stages end in `limit`.
pub(super) async fn ssh_relay(target: SshRelayTarget, limit: Duration) -> SshRelay {
    if let Some(why) = &target.refusal {
        return SshRelay {
            verdict: Verdict::Refused,
            detail: format!("{} ({}): {why}", target.address, target.source),
            target: Some(target),
            probe: None,
        };
    }
    let config = RelayConfig {
        address: target.address.clone(),
        proxy: target.proxy.clone(),
        dial: Some(podnet_serve::relay::Way(crate::egress::egress(None))),
        username: target.user.clone(),
        url_rule: UrlRule::default(),
        ..RelayConfig::default()
    };
    let result = probe(&config, limit).await;
    let (verdict, detail) = judge(&target, &result);
    SshRelay {
        verdict,
        target: Some(target),
        probe: Some(result),
        detail,
    }
}

/// The verdict of a probe: `ok` when each stage passed, `unknown` when a
/// stage had no answer in time, else `fail`.
pub(super) fn judge(target: &SshRelayTarget, probe: &Probe) -> (Verdict, String) {
    let who = format!(
        "{} ({}, proxy {})",
        target.address,
        target.source,
        target.proxy.as_deref().unwrap_or("none")
    );
    match &probe.failure {
        None => (
            Verdict::Ok,
            format!(
                "{who}: connect {} ms, banner {}, auth ok for {} ({}), total {} ms; podnet ssh-relay can run",
                ms(probe.connect.unwrap_or_default()),
                probe.banner.as_deref().unwrap_or("-"),
                target.user,
                probe.method.unwrap_or("-"),
                ms(probe.total),
            ),
        ),
        Some(Failure {
            stage,
            timed_out,
            reason,
        }) => (
            if *timed_out {
                Verdict::Unknown
            } else {
                Verdict::Refused
            },
            format!("{who}: {} failed: {reason}", stage.name()),
        ),
    }
}

/// The relay of a running `ssh-relay` instance, from its record: the
/// flags `--server`, `--user` and `--connect-proxy`.
pub(super) fn target_of_record(record: &crate::instances::Record) -> Option<SshRelayTarget> {
    if record.command != "ssh-relay" {
        return None;
    }
    let flag = |name: &str| {
        let with = format!("{name}=");
        record.args.iter().enumerate().find_map(|(i, a)| {
            a.strip_prefix(&with).map(str::to_string).or_else(|| {
                (a == name)
                    .then(|| record.args.get(i + 1).cloned())
                    .flatten()
            })
        })
    };
    Some(SshRelayTarget {
        address: flag("--server")?,
        user: flag("--user")?,
        proxy: flag("--connect-proxy"),
        refusal: None,
        source: format!("instance {}", record.name),
    })
}

/// The relay of the first live `ssh-relay` instance of the run directory.
pub(super) fn instance_target() -> Option<SshRelayTarget> {
    crate::instances::list(&crate::instances::lookup_dir())
        .iter()
        .filter(|e| e.alive)
        .find_map(|e| target_of_record(&e.record))
}
