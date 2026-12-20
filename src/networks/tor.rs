//! Pure-Rust in-process Tor carrier over `PodUtils/podcrates/crates/pod-tor`
//! (Arti + in-process `webtunnel` and `meek_lite` pluggable transports over
//! in-memory `DuplexStream`: zero external binaries, zero loopback binds).
//!
//! Enabled only with Cargo feature `tor` (`cargo build --features tor`; off by
//! default and out of `release` binaries, matching `PodUtils/podssh`). When
//! built without `--features tor`, calling [`dialer`] or [`relay_leg`] returns
//! a clear configuration error telling the user to rebuild with `--features tor`.
//!
//! Transport selection (`--tor-transport auto|webtunnel|meek`, default `auto`):
//! - Explicit `--tor-bridge` lines override transport selection (lines with
//!   `cert=` pins are skipped because they break under TLS-MITM).
//! - `auto`: fetches fresh `webtunnel` bridges from Tor Moat
//!   (`POST /moat/circumvention/settings` with
//!   `{"country":"ir","transports":["webtunnel"]}`, falling back to
//!   `POST /moat/circumvention/defaults` with `{}`), caches them in the state
//!   directory with stale-cache fallback, skips `cert=` pins, and falls back
//!   to [`BUILTIN_MEEK_BRIDGE`] (unfronted CDN77 `meek_lite`, pure HTTPS POST)
//!   when Moat fails or WebTunnel bootstrap fails (for example behind a proxy
//!   that strips `Upgrade: websocket` such as default Squid 6.13).
//! - `webtunnel`: uses Moat `webtunnel` bridges only (no `meek_lite` fallback).
//! - `meek`: uses [`BUILTIN_MEEK_BRIDGE`] directly (passes 6/6 L7 MITM proxies).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context as _, Result};
use pod_core::Dial;
use serde::{Deserialize, Serialize};

use crate::exit::{fault, Fault};

/// The environment variable for `--tor`.
pub const TOR_VARIABLE: &str = "PODNET_TOR";
/// The environment variable for `--tor-bridge` (newline-separated bridge lines).
pub const BRIDGES_VARIABLE: &str = "PODNET_TOR_BRIDGES";
/// The environment variable for `--tor-transport` (`auto`, `webtunnel`, `meek`).
pub const TRANSPORT_VARIABLE: &str = "PODNET_TOR_TRANSPORT";

/// Cryptographically verified built-in CDN77 `meek_lite` bridge
/// (`UnredactedMeek1`; 40-hex raw RSA fingerprint extracted from live Tor
/// `CERTS` cell and verified against Onionoo hashed fingerprint
/// `0C44DA20B054C30B575048397B3EDC26A852BB97`). Unfronted (`front=` omitted)
/// so Squid 6.13 default `ssl_bump` passes (`TCP_MISS/200`) and WS-stripping
/// proxies still carry pure HTTPS `POST`.
pub const BUILTIN_MEEK_BRIDGE: &str = "meek_lite 192.0.2.20:80 255EE68D31F265C768A43907EB00449D674F0FD2 url=https://1603026938.rsc.cdn77.org";

const MOAT_SETTINGS_URL: &str = "https://bridges.torproject.org/moat/circumvention/settings";
const MOAT_DEFAULTS_URL: &str = "https://bridges.torproject.org/moat/circumvention/defaults";
const MOAT_SETTINGS_BODY: &str = r#"{"country":"ir","transports":["webtunnel"]}"#;
const MOAT_DEFAULTS_BODY: &str = "{}";
const MOAT_CONTENT_TYPE: &str = "application/vnd.api+json";
const MOAT_CACHE_FILE: &str = "tor-moat-bridges.json";
const MOAT_CACHE_TTL_SECS: u64 = 6 * 3600;
const MOAT_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(any(feature = "tor", test))]
const SLOT_CUSTOM: &str = "custom";
#[cfg(any(feature = "tor", test))]
const SLOT_WEBTUNNEL: &str = "webtunnel";
#[cfg(any(feature = "tor", test))]
const SLOT_MEEK: &str = "meek";
#[cfg(feature = "tor")]
const USER_AGENT: &str = concat!("podnet/", env!("CARGO_PKG_VERSION"));
#[cfg(feature = "tor")]
const WEBTUNNEL_AUTO_TIMEOUT: Duration = Duration::from_secs(45);
#[cfg(feature = "tor")]
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(90);

/// True when this binary was compiled with `--features tor`.
pub const ENABLED: bool = cfg!(feature = "tor");

/// Which pluggable transport strategy `--tor` uses when no explicit
/// `--tor-bridge` line is supplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transport {
    /// Try Moat `webtunnel` bridges first; fall back to [`BUILTIN_MEEK_BRIDGE`]
    /// if Moat fails or WebTunnel bootstrap fails.
    #[default]
    Auto,
    /// Use Moat `webtunnel` bridges only.
    Webtunnel,
    /// Use [`BUILTIN_MEEK_BRIDGE`] (pure HTTPS POST, survives WS-stripping
    /// proxies including Squid 6.13 default `ssl_bump`).
    Meek,
}

impl Transport {
    /// Parse `--tor-transport` (`auto`, `webtunnel`, `meek`, `meek_lite`).
    pub fn parse(spec: &str) -> Result<Self> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "webtunnel" => Ok(Self::Webtunnel),
            "meek" | "meek_lite" => Ok(Self::Meek),
            other => Err(fault(
                Fault::Usage,
                anyhow!("--tor-transport={other:?}: give auto, webtunnel or meek"),
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Webtunnel => "webtunnel",
            Self::Meek => "meek",
        }
    }
}

/// Build a reusable `Dial` carrier over Tor (`pod-tor`) for `podnet warp`.
#[cfg(not(feature = "tor"))]
pub async fn dialer(_bridges: &[String], _transport: Transport) -> Result<Arc<dyn Dial>> {
    Err(fault(
        Fault::Config,
        anyhow!(
            "--tor is not included in this build; rebuild podnet with --features tor (cargo build --features tor)"
        ),
    ))
}

/// Build a `pod_warp::Relay` leg backed by Tor (`pod-tor`).
pub async fn relay_leg(bridges: &[String], transport: Transport) -> Result<pod_warp::Relay> {
    let dial = dialer(bridges, transport).await?;
    let name = dial.label();
    Ok(pod_warp::Relay::new(dial, name))
}

#[derive(Debug, Deserialize)]
struct MoatResponse {
    #[serde(default)]
    settings: Vec<MoatSetting>,
}

#[derive(Debug, Deserialize)]
struct MoatSetting {
    bridges: Option<MoatBridges>,
}

#[derive(Debug, Deserialize)]
struct MoatBridges {
    #[serde(rename = "type")]
    transport: Option<String>,
    #[serde(default)]
    bridge_strings: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct BridgeCache {
    fetched_at: u64,
    bridges: Vec<String>,
}

/// True when a bridge line contains a `cert=` TLS pin parameter, which fails
/// behind a TLS-terminating proxy with a custom CA.
pub(crate) fn has_cert_pin(line: &str) -> bool {
    line.split_ascii_whitespace().any(|word| {
        word.get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("cert="))
    })
}

/// True when a bridge line carries a 40-hex-digit RSA fingerprint as required
/// by Arti (`pod-tor`).
fn has_rsa_fingerprint(line: &str) -> bool {
    let mut words = line.split_ascii_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let first = if first.eq_ignore_ascii_case("bridge") {
        let Some(next) = words.next() else {
            return false;
        };
        next
    } else {
        first
    };
    let fp = if first.contains(':') {
        words.next()
    } else {
        let _addr = words.next();
        words.next()
    };
    fp.map(|w| w.trim_start_matches('$'))
        .is_some_and(|f| f.len() == 40 && f.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Filter raw bridge lines from Moat: keep `webtunnel` and `meek_lite` lines
/// that carry a 40-hex RSA fingerprint and no `cert=` pin.
pub(crate) fn filter_moat_lines(lines: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() || has_cert_pin(line) || !has_rsa_fingerprint(line) {
            continue;
        }
        let first = line
            .split_ascii_whitespace()
            .find(|w| !w.eq_ignore_ascii_case("bridge"))
            .unwrap_or_default();
        if !first.eq_ignore_ascii_case("webtunnel") && !first.eq_ignore_ascii_case("meek_lite") {
            continue;
        }
        let owned = line.to_string();
        if !out.contains(&owned) {
            out.push(owned);
        }
    }
    out
}

/// Extract usable `webtunnel` / `meek_lite` bridge lines from a Moat JSON body.
pub(crate) fn extract_moat_bridges(body: &[u8]) -> Result<Vec<String>> {
    let parsed: MoatResponse =
        serde_json::from_slice(body).context("parsing Tor Moat JSON response")?;
    let mut raw = Vec::new();
    for setting in parsed.settings {
        let Some(group) = setting.bridges else {
            continue;
        };
        if let Some(kind) = group.transport.as_deref() {
            if !kind.eq_ignore_ascii_case("webtunnel") && !kind.eq_ignore_ascii_case("meek_lite") {
                continue;
            }
        }
        raw.extend(group.bridge_strings);
    }
    Ok(filter_moat_lines(raw))
}

#[allow(dead_code)]
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Distinct Arti `state` and `cache` directories for one transport slot
/// (`webtunnel`, `meek`, `custom`) under `base`, preventing `tor_dirmgr` lock
/// collisions when `auto` mode falls back from WebTunnel to `meek_lite`.
#[allow(dead_code)]
fn slot_dirs(base: &Path, slot: &str) -> Result<(PathBuf, PathBuf)> {
    let root = base.join(slot);
    let state_dir = root.join("state");
    let cache_dir = root.join("cache");
    for dir in [base, &root, &state_dir, &cache_dir] {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    Ok((state_dir, cache_dir))
}

#[allow(dead_code)]
fn cache_path() -> Option<PathBuf> {
    crate::state::state_dir()
        .ok()
        .flatten()
        .map(|dir| dir.join(MOAT_CACHE_FILE))
}

#[allow(dead_code)]
fn read_cache(path: &Path) -> Option<BridgeCache> {
    let bytes = std::fs::read(path).ok()?;
    let mut cache: BridgeCache = serde_json::from_slice(&bytes).ok()?;
    cache.bridges = filter_moat_lines(cache.bridges);
    if cache.bridges.is_empty() {
        return None;
    }
    Some(cache)
}

#[allow(dead_code)]
fn cache_is_fresh(cache: &BridgeCache, now: u64) -> bool {
    cache.fetched_at <= now && now - cache.fetched_at < MOAT_CACHE_TTL_SECS
}

#[allow(dead_code)]
fn write_cache(path: &Path, bridges: &[String], now: u64) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let cache = BridgeCache {
        fetched_at: now,
        bridges: bridges.to_vec(),
    };
    let text = serde_json::to_string_pretty(&cache)?;
    crate::warp::write_private_file(path, text.as_bytes())
        .with_context(|| format!("writing Tor Moat bridge cache {}", path.display()))
}

#[allow(dead_code)]
async fn post_moat(url: &str, body: &str) -> Result<Vec<String>> {
    let req = crate::fetch::Request::new("POST", url)
        .header("Content-Type", MOAT_CONTENT_TYPE)
        .body(body.as_bytes().to_vec())
        .timeout(MOAT_TIMEOUT);
    let resp = crate::fetch::send(req).await?;
    if !(200..300).contains(&resp.status) {
        anyhow::bail!("Tor Moat {url} returned HTTP {}", resp.status);
    }
    extract_moat_bridges(&resp.body)
}

#[allow(dead_code)]
async fn fetch_moat_bridges_with_cache(cache_file: Option<&Path>) -> Result<Vec<String>> {
    let now = unix_now();
    let cached = cache_file.and_then(read_cache);
    if let Some(ref c) = cached {
        if cache_is_fresh(c, now) {
            tracing::debug!(count = c.bridges.len(), "using cached Tor Moat bridges");
            return Ok(c.bridges.clone());
        }
    }
    let live = match post_moat(MOAT_SETTINGS_URL, MOAT_SETTINGS_BODY).await {
        Ok(lines) if !lines.is_empty() => Ok(lines),
        first => {
            if let Err(ref err) = first {
                tracing::debug!(error = %format!("{err:#}"), "Tor Moat settings failed; trying defaults");
            }
            match post_moat(MOAT_DEFAULTS_URL, MOAT_DEFAULTS_BODY).await {
                Ok(lines) if !lines.is_empty() => Ok(lines),
                Ok(_) => Err(anyhow!(
                    "Tor Moat returned no usable webtunnel/meek_lite bridges without cert= pins"
                )),
                Err(err) => Err(err),
            }
        }
    };
    match live {
        Ok(lines) => {
            if let Some(path) = cache_file {
                if let Err(err) = write_cache(path, &lines, now) {
                    tracing::debug!(error = %format!("{err:#}"), "Tor Moat bridge cache was not written");
                }
            }
            Ok(lines)
        }
        Err(err) => {
            if let Some(stale) = cached {
                tracing::warn!(
                    error = %format!("{err:#}"),
                    count = stale.bridges.len(),
                    "Tor Moat fetch failed; falling back to stale cached bridges"
                );
                return Ok(stale.bridges);
            }
            Err(fault(
                Fault::Unavailable,
                anyhow!(
                    "could not fetch Tor bridges from Moat ({err:#}); pass --tor-bridge LINE or PODNET_TOR_BRIDGES"
                ),
            ))
        }
    }
}

#[cfg(feature = "tor")]
mod live {
    use super::*;
    use pod_core::{BoxFuture, Class, Connected, Failure, Stage, Target};
    use pod_tor::{Bridge, Options, Tor};
    use pod_ws::Way as WsWay;
    use tokio::time::Instant;

    /// Build a reusable `Dial` carrier over in-process Arti (`pod-tor`).
    pub async fn dialer(
        explicit_bridges: &[String],
        transport: Transport,
    ) -> Result<Arc<dyn Dial>> {
        crate::trust::context()
            .client_config_with(&[], &[])
            .map_err(|err| crate::trust::config_fault("", &err))?;

        let (base_dir, temp) = tor_base_dir()?;
        let way = WsWay::new(
            crate::trust::context().clone(),
            crate::egress::egress(None),
            USER_AGENT,
        )
        .with_records(crate::egress::resolver());
        let trust = crate::trust::ech_trust();

        if !explicit_bridges.is_empty() {
            let (state_dir, cache_dir) = slot_dirs(&base_dir, SLOT_CUSTOM)?;
            let raw: Vec<String> = explicit_bridges
                .iter()
                .flat_map(|s| s.lines())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            let bridges = parse_bridges(&raw)?;
            let tor = bootstrap_with(
                &state_dir,
                &cache_dir,
                &way,
                &trust,
                bridges,
                BOOTSTRAP_TIMEOUT,
            )
            .await?;
            return Ok(Arc::new(TorDial { tor, _temp: temp }));
        }

        match transport {
            Transport::Meek => {
                let (state_dir, cache_dir) = slot_dirs(&base_dir, SLOT_MEEK)?;
                let bridges = parse_bridges(&[BUILTIN_MEEK_BRIDGE.to_string()])?;
                let tor = bootstrap_with(
                    &state_dir,
                    &cache_dir,
                    &way,
                    &trust,
                    bridges,
                    BOOTSTRAP_TIMEOUT,
                )
                .await?;
                Ok(Arc::new(TorDial { tor, _temp: temp }))
            }
            Transport::Webtunnel => {
                let (state_dir, cache_dir) = slot_dirs(&base_dir, SLOT_WEBTUNNEL)?;
                let path = cache_path();
                let raw = fetch_moat_bridges_with_cache(path.as_deref()).await?;
                let bridges = parse_bridges(&raw)?;
                let tor = bootstrap_with(
                    &state_dir,
                    &cache_dir,
                    &way,
                    &trust,
                    bridges,
                    BOOTSTRAP_TIMEOUT,
                )
                .await?;
                Ok(Arc::new(TorDial { tor, _temp: temp }))
            }
            Transport::Auto => {
                let path = cache_path();
                match fetch_moat_bridges_with_cache(path.as_deref()).await {
                    Ok(raw) => match parse_bridges(&raw) {
                        Ok(bridges) => {
                            let (wt_state, wt_cache) = slot_dirs(&base_dir, SLOT_WEBTUNNEL)?;
                            match bootstrap_with(
                                &wt_state,
                                &wt_cache,
                                &way,
                                &trust,
                                bridges,
                                WEBTUNNEL_AUTO_TIMEOUT,
                            )
                            .await
                            {
                                Ok(tor) => return Ok(Arc::new(TorDial { tor, _temp: temp })),
                                Err(err) => {
                                    tracing::warn!(
                                        error = %format!("{err:#}"),
                                        "WebTunnel Tor bootstrap failed; falling back to built-in unfronted meek_lite bridge"
                                    );
                                }
                            }
                        }
                        Err(err) => {
                            tracing::warn!(
                                error = %format!("{err:#}"),
                                "no usable WebTunnel bridges; falling back to built-in unfronted meek_lite bridge"
                            );
                        }
                    },
                    Err(err) => {
                        tracing::warn!(
                            error = %format!("{err:#}"),
                            "Tor Moat WebTunnel fetch failed; falling back to built-in unfronted meek_lite bridge"
                        );
                    }
                }
                let (meek_state, meek_cache) = slot_dirs(&base_dir, SLOT_MEEK)?;
                let bridges = parse_bridges(&[BUILTIN_MEEK_BRIDGE.to_string()])?;
                let tor = bootstrap_with(
                    &meek_state,
                    &meek_cache,
                    &way,
                    &trust,
                    bridges,
                    BOOTSTRAP_TIMEOUT,
                )
                .await?;
                Ok(Arc::new(TorDial { tor, _temp: temp }))
            }
        }
    }

    async fn bootstrap_with(
        state_dir: &Path,
        cache_dir: &Path,
        way: &WsWay,
        trust: &pod_tls::Trust,
        bridges: Vec<Bridge>,
        timeout: Duration,
    ) -> Result<Tor> {
        let options = Options {
            state_dir: state_dir.to_path_buf(),
            cache_dir: cache_dir.to_path_buf(),
            way: way.clone(),
            first_hop_ports: None,
            trust_directories: true,
            network: None,
            bridges,
            trust: trust.clone(),
        };
        tracing::info!(
            summary = %pod_tor::bridges::summary(&options.bridges),
            "bootstrapping in-process Tor (Arti) for WARP"
        );
        Tor::bootstrap(&options, timeout).await.map_err(|err| {
            fault(
                Fault::Unavailable,
                anyhow!("in-process Tor failed at {}: {}", err.step, err.detail),
            )
        })
    }

    pub(super) fn parse_bridges(lines: &[String]) -> Result<Vec<Bridge>> {
        let mut out = Vec::with_capacity(lines.len());
        for line in lines {
            if has_cert_pin(line) {
                tracing::warn!(
                    "skipping Tor bridge line with cert= pin (incompatible with TLS-terminating proxies)"
                );
                continue;
            }
            let bridge = Bridge::parse(line)
                .map_err(|why| fault(Fault::Config, anyhow!("--tor-bridge: {why}")))?;
            out.push(bridge);
        }
        if out.is_empty() {
            return Err(fault(
                Fault::Config,
                anyhow!("no usable Tor bridge lines (bridges with cert= pins are skipped)"),
            ));
        }
        Ok(out)
    }

    struct TempTorDir(PathBuf);

    impl Drop for TempTorDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tor_base_dir() -> Result<(PathBuf, Option<TempTorDir>)> {
        let (base, temp) = match crate::state::state_dir().map_err(|e| fault(Fault::Config, e))? {
            Some(dir) => (dir.join("tor"), None),
            None => {
                let p = pod_core::files::new_temp_dir(&std::env::temp_dir(), "podnet-tor")
                    .context("creating temporary Tor state directory")?;
                (p.clone(), Some(TempTorDir(p)))
            }
        };
        Ok((base, temp))
    }

    struct TorDial {
        tor: Tor,
        _temp: Option<TempTorDir>,
    }

    impl Dial for TorDial {
        fn label(&self) -> String {
            "tor://arti".into()
        }

        fn proxy_label(&self, _target: &Target) -> Option<String> {
            Some(self.label())
        }

        fn names_inside(&self) -> bool {
            true
        }

        fn dial<'a>(
            &'a self,
            target: &'a Target,
            deadline: Instant,
        ) -> BoxFuture<'a, std::result::Result<Connected, Failure>> {
            Box::pin(async move {
                let now = Instant::now();
                if deadline <= now {
                    return Err(Failure::new(
                        Stage::Connect,
                        Class::Timeout,
                        format!("Tor stream to {target} timed out"),
                    ));
                }
                let wait = deadline.saturating_duration_since(now);
                let host = target.host();
                let port = target.port();
                let stream = self.tor.connect(&host, port, wait).await.map_err(|err| {
                    Failure::new(
                        Stage::Proxy,
                        Class::Unavailable,
                        format!(
                            "Tor stream to {target} failed at {}: {}",
                            err.step, err.detail
                        ),
                    )
                })?;
                Ok(Connected::new(Box::new(stream)))
            })
        }
    }
}

#[cfg(feature = "tor")]
pub use live::dialer;

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_WT_1: &str = "webtunnel [2001:db8:b887:cccd:1dac:3978:7306:ad7e]:443 88B217C47DD8D2AC604CAFF464B88B0BCB952E54 url=https://nas.iconsult.nl/WYhYJqgcJLepS0FYjqB2vVEY ver=0.0.5";
    const SAMPLE_WT_2: &str = "webtunnel [2001:db8:96a0:6b96:633:3273:a1d9:f817]:443 46236662AFAC0016C5032C7B3C3C9718EE9C3A9A url=https://btr-static-assets.com/omoic2qckv6gey91xbdd0jmyk8b730ku ver=0.0.7";
    const SAMPLE_WT_CERT: &str = "webtunnel [2001:db8::1]:443 0BAC39417268B96B9F514EF763FA6FBA1A788956 url=https://pinned.test/p cert=abcdef1234";
    const SAMPLE_OBFS4: &str =
        "obfs4 192.0.2.55:38114 0BAC39417268B96B9F514EF763FA6FBA1A788956 cert=xyz iat-mode=0";
    const SAMPLE_MEEK_NO_FP: &str =
        "meek_lite 192.0.2.20:80 url=https://1603026938.rsc.cdn77.org front=www.phpmyadmin.net";

    #[test]
    fn builtin_meek_bridge_is_unfronted_has_fingerprint_and_no_cert_pin() {
        assert!(!has_cert_pin(BUILTIN_MEEK_BRIDGE));
        assert!(has_rsa_fingerprint(BUILTIN_MEEK_BRIDGE));
        assert!(!BUILTIN_MEEK_BRIDGE.contains("front="));
        assert_eq!(
            filter_moat_lines([BUILTIN_MEEK_BRIDGE.to_string()]),
            vec![BUILTIN_MEEK_BRIDGE]
        );
    }

    #[test]
    fn tor_transport_parses_modes_and_rejects_unknown() {
        assert_eq!(Transport::parse("auto").unwrap(), Transport::Auto);
        assert_eq!(Transport::parse("webtunnel").unwrap(), Transport::Webtunnel);
        assert_eq!(Transport::parse("meek").unwrap(), Transport::Meek);
        assert_eq!(Transport::parse("meek_lite").unwrap(), Transport::Meek);
        let err = Transport::parse("obfs4").unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::USAGE);
    }

    #[test]
    fn moat_json_extracts_webtunnel_and_skips_cert_pins_and_unsupported() {
        let body = serde_json::json!({
            "country": "ir",
            "settings": [
                {
                    "bridges": {
                        "type": "obfs4",
                        "source": "bridgedb",
                        "bridge_strings": [SAMPLE_OBFS4]
                    }
                },
                {
                    "bridges": {
                        "type": "webtunnel",
                        "source": "bridgedb",
                        "bridge_strings": [SAMPLE_WT_1, SAMPLE_WT_CERT, SAMPLE_WT_2, SAMPLE_MEEK_NO_FP, SAMPLE_WT_1]
                    }
                }
            ]
        });
        let got = extract_moat_bridges(body.to_string().as_bytes()).unwrap();
        assert_eq!(got, vec![SAMPLE_WT_1, SAMPLE_WT_2]);
        assert!(has_cert_pin(SAMPLE_WT_CERT));
        assert!(!has_cert_pin(SAMPLE_WT_1));
    }

    #[test]
    fn bridge_cache_roundtrip_freshness_and_cert_filtering() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MOAT_CACHE_FILE);
        let now = 1_800_000_000;
        write_cache(
            &path,
            &[SAMPLE_WT_1.to_string(), SAMPLE_WT_CERT.to_string()],
            now,
        )
        .unwrap();
        let loaded = read_cache(&path).unwrap();
        assert_eq!(loaded.bridges, vec![SAMPLE_WT_1]);
        assert!(cache_is_fresh(&loaded, now + 60));
        assert!(!cache_is_fresh(&loaded, now + MOAT_CACHE_TTL_SECS));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn transport_slots_use_distinct_state_and_cache_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("tor");
        let (wt_s, wt_c) = slot_dirs(&base, SLOT_WEBTUNNEL).unwrap();
        let (mk_s, mk_c) = slot_dirs(&base, SLOT_MEEK).unwrap();
        let (cu_s, cu_c) = slot_dirs(&base, SLOT_CUSTOM).unwrap();
        let all = [&wt_s, &wt_c, &mk_s, &mk_c, &cu_s, &cu_c];
        for (i, a) in all.iter().enumerate() {
            assert!(a.is_dir(), "{} missing", a.display());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = std::fs::metadata(a).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o700, "{}", a.display());
            }
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(wt_s.ends_with("webtunnel/state"));
        assert!(mk_s.ends_with("meek/state"));
        assert!(cu_s.ends_with("custom/state"));
    }

    #[cfg(not(feature = "tor"))]
    #[tokio::test]
    async fn without_tor_feature_returns_rebuild_hint() {
        let err = dialer(&[], Transport::Auto)
            .await
            .err()
            .expect("stub must error");
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
        assert!(format!("{err:#}").contains("--features tor"), "{err:#}");
    }

    #[cfg(feature = "tor")]
    #[test]
    fn tor_feature_parses_live_moat_webtunnel_and_builtin_meek_lines() {
        let bridges = live::parse_bridges(&[
            SAMPLE_WT_1.to_string(),
            SAMPLE_WT_CERT.to_string(),
            SAMPLE_WT_2.to_string(),
            BUILTIN_MEEK_BRIDGE.to_string(),
        ])
        .unwrap();
        assert_eq!(bridges.len(), 3);
        let meek = pod_tor::Bridge::parse(BUILTIN_MEEK_BRIDGE).unwrap();
        assert_eq!(meek.transport(), Some(pod_tor::transport::Kind::Meek));
        let err = live::parse_bridges(&[SAMPLE_OBFS4.to_string()]).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
    }
}
