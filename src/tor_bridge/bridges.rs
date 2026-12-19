//! The bridge lines of the managed Tor client: the built-in `meek_lite`
//! bridge, the `webtunnel` bridges from the Moat API of the Tor Project, and
//! the cached copy of the last WebTunnel lines.
//!
//! Moat gives WebTunnel bridges for a country whose distribution pool has
//! them. An exit in the United States gets no bridges when it gives no
//! country, so podnet asks for the first of a short list of countries until
//! an answer holds lines. The request goes through the proxy of the host
//! with the roots of podnet, so an intercepting proxy passes it.
//!
//! If Moat does not answer, a cached answer is used. If that fails too, the
//! built-in `meek_lite` bridge of Tor Browser is the fallback. Tor carries
//! its protocol inside the HTTP requests of meek and inside the WebSocket of
//! WebTunnel, so the TLS to the bridge can end at the proxy of the host.

use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context as _, Result};
use serde_json::Value;

use crate::exit::Fault;

/// The endpoint of the circumvention settings of Moat.
pub const MOAT_URL: &str = "https://bridges.torproject.org/moat/circumvention/settings";
/// The endpoint of the default bridges of Moat. It gives WebTunnel lines
/// without a country.
pub const MOAT_DEFAULTS_URL: &str = "https://bridges.torproject.org/moat/circumvention/defaults";
/// The countries whose Moat pool gives WebTunnel bridges. The first answer
/// with a bridge line ends the search.
pub const MOAT_COUNTRIES: &[&str] = &["ir", "cn", "ru", "mm", "by"];
/// How long a cached answer of Moat is used without a new request.
pub const CACHE_FRESH: u64 = 24 * 60 * 60;
/// The most WebTunnel bridge lines of one answer that podnet uses.
const MAX_LINES: usize = 4;
/// The timeout of one Moat request.
const MOAT_TIMEOUT: Duration = Duration::from_secs(8);
/// The largest answer of Moat that podnet reads.
const MOAT_MAX_BODY: usize = 64 * 1024;

/// The bridge lines that the user gave with `--tor-bridge`, checked.
pub fn custom_lines(bridges: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for raw in bridges {
        let line = raw.trim();
        if line.is_empty() {
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!("--tor-bridge has an empty bridge line"),
            ));
        }
        if line.len() > 1024 {
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!("--tor-bridge has a line that is longer than 1024 bytes"),
            ));
        }
        if line.chars().any(char::is_control) {
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!("--tor-bridge has a line with a control character"),
            ));
        }
        let transport = line.split_whitespace().next().unwrap_or("");
        if !crate::tor_bridge::SUPPORTED_TRANSPORTS.contains(&transport) {
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!(
                    "--tor-bridge gives the transport {transport:?}; the managed lyrebird supports {}",
                    crate::tor_bridge::SUPPORTED_TRANSPORTS.join(", ")
                ),
            ));
        }
        if !valid_bridge_line(line) {
            return Err(crate::exit::fault(
                Fault::Usage,
                anyhow!(
                    "--tor-bridge {line:?} is not a valid bridge line: it needs the transport, \
                     HOST:PORT, a fingerprint (40 hex for webtunnel) and a url=https://... field"
                ),
            ));
        }
        out.push(line.to_string());
    }
    Ok(out)
}

/// The WebTunnel lines of a Moat answer. Each line starts with `webtunnel `
/// and has no control byte; duplicate lines are removed.
pub fn parse_moat(body: &[u8]) -> Result<Vec<String>> {
    let value: Value = serde_json::from_slice(body).context("the Moat answer is not JSON")?;
    let mut lines = Vec::new();
    let settings = value
        .get("settings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for setting in settings {
        let Some(bridges) = setting.get("bridges") else {
            continue;
        };
        if bridges.get("type").and_then(Value::as_str) != Some("webtunnel") {
            continue;
        }
        let Some(strings) = bridges.get("bridge_strings").and_then(Value::as_array) else {
            continue;
        };
        for line in strings.iter().filter_map(Value::as_str) {
            let line = line.trim();
            if valid_bridge_line(line) && !lines.iter().any(|known| known == line) {
                lines.push(line.to_string());
                if lines.len() >= MAX_LINES {
                    return Ok(lines);
                }
            }
        }
    }
    Ok(lines)
}

/// A bridge line of a transport that the managed lyrebird supports, with
/// no control character, an endpoint `HOST:PORT` and, for `webtunnel` and
/// `meek_lite`, a fingerprint and an `url=https://` field.
fn valid_bridge_line(line: &str) -> bool {
    if line.is_empty() || line.len() > 1024 || line.chars().any(char::is_control) {
        return false;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 3 {
        return false;
    }
    let transport = tokens[0];
    if !crate::tor_bridge::SUPPORTED_TRANSPORTS.contains(&transport) {
        return false;
    }
    if !endpoint_ok(tokens[1]) {
        return false;
    }
    let https_url = |field: &&str| {
        field
            .strip_prefix("url=https://")
            .is_some_and(|rest| !rest.is_empty())
    };
    let fingerprint =
        |token: &&str| token.len() == 40 && token.bytes().all(|b| b.is_ascii_hexdigit());
    let cert = |token: &&str| {
        token
            .strip_prefix("cert=")
            .is_some_and(|value| value.len() >= 20)
    };
    match transport {
        "webtunnel" => {
            tokens.len() >= 4 && fingerprint(&tokens[2]) && tokens.iter().skip(2).any(https_url)
        }
        "meek_lite" => tokens.iter().skip(2).any(https_url),
        "obfs4" => tokens.len() >= 4 && fingerprint(&tokens[2]) && tokens.iter().skip(2).any(cert),
        _ => true,
    }
}

/// `HOST:PORT` or `[IPV6]:PORT` with a port from 1 to 65535.
fn endpoint_ok(text: &str) -> bool {
    let Some((host, port)) = text.rsplit_once(':') else {
        return false;
    };
    if host.is_empty() || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if !port.parse::<u16>().is_ok_and(|port| port > 0) {
        return false;
    }
    if let Some(inner) = host.strip_prefix('[') {
        inner.ends_with(']') && inner.len() > 2
    } else {
        !host.contains(':') && !host.contains(['[', ']', ' '])
    }
}

/// Ask Moat for WebTunnel bridges through `client` (the proxy of the host
/// and the roots of podnet). It tries each country of [`MOAT_COUNTRIES`]
/// until one answers with lines.
pub async fn fetch_webtunnel(client: &pod_proxy::Client) -> Result<Vec<String>> {
    let defaults = post_moat(
        client,
        MOAT_DEFAULTS_URL,
        r#"{"transports":["webtunnel"]}"#.to_string(),
    )
    .await;
    let mut last_error: Option<String> = match defaults {
        Ok(body) => match parse_moat(&body) {
            Ok(lines) if !lines.is_empty() => return Ok(lines),
            Ok(_) => Some("Moat defaults gave no WebTunnel line".to_string()),
            Err(err) => Some(err.to_string()),
        },
        Err(why) => Some(why),
    };
    for country in MOAT_COUNTRIES {
        let body = format!(r#"{{"country":"{country}","transports":["webtunnel"]}}"#);
        match post_moat(client, MOAT_URL, body).await {
            Ok(body) => match parse_moat(&body) {
                Ok(lines) if !lines.is_empty() => return Ok(lines),
                Ok(_) => {
                    last_error = Some(format!("Moat gave no WebTunnel line for {country}"));
                }
                Err(err) => {
                    last_error = Some(err.to_string());
                }
            },
            Err(why) => {
                last_error = Some(why);
            }
        }
    }
    Err(anyhow!(
        "Moat gave no WebTunnel bridge: {}",
        last_error.unwrap_or_else(|| "no answer".to_string())
    ))
}

async fn post_moat(
    client: &pod_proxy::Client,
    url: &str,
    body: String,
) -> std::result::Result<Vec<u8>, String> {
    let request = pod_proxy::client::Request::new("POST", url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body)
        .timeout(MOAT_TIMEOUT)
        .max_body(MOAT_MAX_BODY);
    match client.send(request).await {
        Ok(response) if response.is_success() => Ok(response.body),
        Ok(response) => Err(format!("Moat answered HTTP {}", response.status)),
        Err(failure) => Err(crate::exit::text_of(&failure)),
    }
}

/// The bridge cache: the time of the fetch and the lines of Moat.
pub struct Cache {
    pub fetched_at: u64,
    pub lines: Vec<String>,
}

impl Cache {
    /// True when a new Moat request is not needed.
    pub fn fresh(&self, now: u64) -> bool {
        now >= self.fetched_at && now - self.fetched_at <= CACHE_FRESH
    }
}

fn cache_path() -> Option<PathBuf> {
    let state = crate::state::state_dir().ok().flatten()?;
    Some(state.join("tor").join("bridges.json"))
}

/// The cached WebTunnel lines, when the file exists and has a valid form.
pub fn read_cache() -> Option<Cache> {
    let path = cache_path()?;
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .ok()?;
    let mut text = String::new();
    file.take(64 * 1024 + 1).read_to_string(&mut text).ok()?;
    if text.len() > 64 * 1024 {
        return None;
    }
    let value: Value = serde_json::from_str(&text).ok()?;
    let fetched_at = value.get("fetched_at")?.as_u64()?;
    let lines: Vec<String> = value
        .get("bridges")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|line| valid_bridge_line(line))
        .take(MAX_LINES)
        .map(str::to_string)
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(Cache { fetched_at, lines })
}

/// Write the WebTunnel lines that Moat gave to the cache (mode 0600). A
/// failure writes a debug line and does not stop the bridge.
pub fn write_cache(lines: &[String]) {
    let Some(path) = cache_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(err) = crate::state::prepare(parent) {
        tracing::debug!(error = %err, "the Tor bridge cache directory cannot be made");
        return;
    }
    let now = unix_now();
    let body = serde_json::json!({
        "fetched_at": now,
        "bridges": lines,
    });
    let Ok(text) = serde_json::to_vec(&body) else {
        return;
    };
    let (temp, mut file) = match crate::state::temp::new_temp_file(parent, "bridges-", ".json") {
        Ok(pair) => pair,
        Err(err) => {
            tracing::debug!(error = %err, "the Tor bridge cache file cannot be made");
            return;
        }
    };
    use std::io::Write as _;
    if let Err(err) = file.write_all(&text).and_then(|()| file.flush()) {
        tracing::debug!(error = %err, "the Tor bridge cache file cannot be written");
        let _ = std::fs::remove_file(&temp);
        return;
    }
    drop(file);
    if let Err(err) = std::fs::rename(&temp, &path) {
        tracing::debug!(error = %err, "the Tor bridge cache file cannot be moved");
        let _ = std::fs::remove_file(&temp);
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_moat_answer_of_a_country() {
        let body = br#"{"settings":[{"bridges":{"type":"webtunnel","source":"bridgedb","bridge_strings":["webtunnel [2001:db8::1]:443 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 url=https://a.example/x ver=0.0.5","webtunnel [2001:db8::2]:443 CE1F7CC312600E02CAAAB1E3031CC8BEB25677F0 url=https://b.example/y ver=0.0.7"]}}],"country":"ir"}"#;
        let lines = parse_moat(body).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("webtunnel "));
        assert!(lines[1].contains("b.example"));
    }

    #[test]
    fn an_empty_moat_answer() {
        assert!(parse_moat(br#"{"settings":[],"country":"us"}"#)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_line_with_a_newline_is_dropped() {
        let body = br#"{"settings":[{"bridges":{"type":"webtunnel","bridge_strings":["webtunnel x y z\nBridge bad"]}}]}"#;
        assert!(parse_moat(body).unwrap().is_empty());
    }

    #[test]
    fn a_custom_bridge_needs_a_supported_transport_and_a_valid_line() {
        let good = vec![
            "webtunnel [2001:db8::1]:443 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 url=https://a.example/x ver=0.0.5".to_string(),
        ];
        assert_eq!(custom_lines(&good).unwrap().len(), 1);
        let good = vec!["meek_lite 192.0.2.20:80 url=https://x front=y".to_string()];
        assert_eq!(custom_lines(&good).unwrap().len(), 1);
        assert!(custom_lines(&["x y z".to_string()]).is_err());
        assert!(custom_lines(&["".to_string()]).is_err());
        assert!(custom_lines(&["webtunnel".to_string()]).is_err());
        assert!(
            custom_lines(&["webtunnel [2001:db8::1]:443 nothex url=https://a/x".to_string()])
                .is_err()
        );
        assert!(custom_lines(&[
            "webtunnel [2001:db8::1]:443 5140B63E8D497EA6DAA35F3B54A8F2F69074D742".to_string()
        ])
        .is_err());
        assert!(
            custom_lines(&["meek_lite 192.0.2.20:80 url=https://x\nBridge y".to_string()]).is_err()
        );
        assert!(custom_lines(&[
            "obfs4 192.0.2.1:443 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 cert=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA iat-mode=0".to_string()
        ])
        .is_ok());
        assert!(custom_lines(&[
            "obfs4 192.0.2.1:443 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 cert=x".to_string()
        ])
        .is_err());
        assert!(custom_lines(&[
            "obfs4 192.0.2.1:443 nothex cert=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string()
        ])
        .is_err());
    }

    #[test]
    fn a_web_tunnel_line_with_a_bad_fingerprint_or_url_is_dropped() {
        for line in [
            "webtunnel [2001:db8::1]:443 FP url=https://a/x",
            "webtunnel [2001:db8::1]:443 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 url=http://a/x",
            "webtunnel [2001:db8::1] 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 url=https://a/x",
            "webtunnel [2001:db8::1]:0 5140B63E8D497EA6DAA35F3B54A8F2F69074D742 url=https://a/x",
        ] {
            let body = serde_json::json!({
                "settings": [{"bridges": {"type": "webtunnel", "bridge_strings": [line]}}]
            });
            let text = serde_json::to_vec(&body).unwrap();
            assert!(parse_moat(&text).unwrap().is_empty(), "{line}");
        }
    }

    #[test]
    fn the_cache_age() {
        let cache = Cache {
            fetched_at: 1000,
            lines: vec!["webtunnel a b c d".into()],
        };
        assert!(cache.fresh(1000));
        assert!(cache.fresh(1000 + CACHE_FRESH));
        assert!(!cache.fresh(1001 + CACHE_FRESH));
        assert!(!cache.fresh(999));
    }
}
