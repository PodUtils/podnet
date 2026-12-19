//! The upstream proxy of the host, in the options of Tor and lyrebird, and
//! the roots that the bootstrap requests and the pluggable transports trust.
//!
//! Tor cannot carry TLS to its own upstream proxy. A proxy that terminates
//! TLS for the destinations of the host is an `http://` CONNECT proxy, so
//! Tor gets its address, port and credentials as `HTTPSProxy` and
//! `HTTPSProxyAuthenticator`. A SOCKS5 proxy uses `Socks5Proxy` and its user
//! and password. The proxy of `--proxy`, else the variables of the process,
//! else the files of tools, is the one that the other connections of
//! podnet use.
//!
//! lyrebird is a Go program. Its TLS checks `SSL_CERT_FILE`, not the roots
//! of `--ca-file`. Podnet writes one file of roots: the file of the host
//! (custom CA) and the first system bundle, so that a bridge with a public
//! certificate and one that the proxy terminates both verify.

use std::io::{Read as _, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, Result};
use pod_proxy::{Carrier, Proxy, ProxyKind};

use crate::exit::Fault;

/// The largest custom CA file that --tor reads.
const MAX_CA_FILE: u64 = 16 << 20;

/// The line of the bridge that Tor Browser 16.0.4 ships for `meek_lite`.
/// The `utls` option is not here: the randomized uTLS ClientHello of this
/// lyrebird failed the TLS handshake of the lab proxy with "CurvePreferences
/// includes unsupported curve", while the default ClientHello passed.
pub const BUILTIN_MEEK_LITE: &str =
    "meek_lite 192.0.2.20:80 url=https://1603026938.rsc.cdn77.org front=www.phpmyadmin.net";

/// The raw proxy spec that the process uses before `--tor` installs its own
/// way: `--proxy`, else `--no-proxy` none, else the proxy variables, else the
/// file of a tool. `None` when the process goes directly.
pub fn raw_spec(proxy: Option<&str>, no_proxy: bool) -> Option<String> {
    if let Some(spec) = proxy {
        return Some(spec.trim().to_string());
    }
    if no_proxy {
        return None;
    }
    for name in crate::egress::PROXY_VARIABLES {
        let Some(value) = crate::egress::guarded_var(name) else {
            continue;
        };
        let Some(text) = value.to_str() else {
            continue;
        };
        let spec = text.trim().to_string();
        if spec.is_empty() {
            continue;
        }
        match crate::egress::parse(&spec) {
            Ok(_) => return Some(spec),
            Err(_) => {
                tracing::debug!(variable = %name, "a proxy variable cannot be used");
            }
        }
    }
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from);
    let (spec, _path) = pod_proxy::detect::detect(home.as_deref(), &pod_proxy::detect::read_file)?;
    match crate::egress::parse(&spec) {
        Ok(_) => Some(spec),
        Err(_) => None,
    }
}

/// The options of Tor for the upstream proxy `spec`, as torrc lines with
/// no newline (or a config error). `spec` follows podnet's proxy forms: a
/// value with no scheme is `http://`.
pub fn torrc_lines(spec: &str) -> Result<Vec<String>> {
    let config = |message: String| crate::exit::fault(Fault::Config, anyhow!("--tor: {message}"));
    let proxy = Proxy::parse(spec.trim())
        .map_err(|why| config(format!("the upstream proxy is not valid: {why}")))?;
    if !matches!(proxy.carrier(), Carrier::Tcp) {
        return Err(config(
            "Tor takes an upstream proxy on TCP; a Unix socket or a command is not supported"
                .into(),
        ));
    }
    let (host, port) = proxy.address();
    let credentials = credentials_of(&proxy);
    if let Some((user, password)) = &credentials {
        // Tor places the credential in TOR_PT_PROXY without escaping.
        if let Some(what) = credential_problem(user, password) {
            return Err(config(format!(
                "the {what} of the upstream proxy has a character that Tor cannot pass in TOR_PT_PROXY \
                 (@ / # ? % or whitespace and control characters; no colon in the user)"
            )));
        }
    }
    let mut lines = Vec::new();
    match proxy.kind() {
        ProxyKind::Http => {
            lines.push(format!("HTTPSProxy {}", authority(host, port)));
            if let Some((user, password)) = credentials {
                let value = quote(&format!("{user}:{password}"))?;
                lines.push(format!("HTTPSProxyAuthenticator {value}"));
            }
        }
        ProxyKind::Socks5 { .. } => {
            lines.push(format!("Socks5Proxy {}", authority(host, port)));
            if let Some((user, password)) = credentials {
                lines.push(format!("Socks5ProxyUsername {}", quote(&user)?));
                lines.push(format!("Socks5ProxyPassword {}", quote(&password)?));
            }
        }
        ProxyKind::Https => {
            return Err(config(
                "the upstream proxy uses TLS (https://); Tor takes an HTTP proxy (http://) or SOCKS5 (socks5h://)"
                    .into(),
            ));
        }
    }
    Ok(lines)
}

/// The percent-decoded user and password of `proxy`, from its URL form.
fn credentials_of(proxy: &Proxy) -> Option<(String, String)> {
    if !proxy.has_credentials() {
        return None;
    }
    let url = proxy.url();
    let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    let (info, _) = rest.rsplit_once('@')?;
    let (user, password) = info.split_once(':').unwrap_or((info, ""));
    Some((
        pod_proxy::proxy::percent_decode(user).ok()?,
        pod_proxy::proxy::percent_decode(password).ok()?,
    ))
}

/// The user or password that Tor's unescaped `TOR_PT_PROXY` cannot carry,
/// and which part it is.
fn credential_problem(user: &str, password: &str) -> Option<&'static str> {
    let bad = |text: &str, colon: bool| {
        text.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '@' | '/' | '#' | '?' | '%')
                || (colon && c == ':')
        })
    };
    if bad(user, true) {
        Some("user")
    } else if bad(password, false) {
        Some("password")
    } else {
        None
    }
}

/// `HOST:PORT` for a torrc listener: a host with colons in brackets.
fn authority(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// A quoted value of a torrc line. A line break or a NUL byte is a config
/// error, so that a bridge line or a credential cannot add an option.
pub fn quote(value: &str) -> Result<String> {
    if value.chars().any(char::is_control) {
        return Err(crate::exit::fault(
            Fault::Config,
            anyhow!("--tor: a value of the Tor configuration has a control character"),
        ));
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out.push('"');
    Ok(out)
}

/// Check the custom CA file that `--tor` adds to the default roots: a
/// regular file of at most 16 MiB with usable PEM roots. A missing,
/// unreadable, empty or unusable file is a configuration error (exit 78).
pub fn check_ca_file(source: &str, path: &Path) -> Result<()> {
    let config = |why: String| {
        crate::exit::fault(Fault::Config, anyhow!("{source} {}: {why}", path.display()))
    };
    let meta = std::fs::metadata(path).map_err(|err| config(err.to_string()))?;
    if !meta.is_file() {
        return Err(config("not a regular file".into()));
    }
    if meta.len() > MAX_CA_FILE {
        return Err(config(format!(
            "the file is larger than {} MiB",
            MAX_CA_FILE >> 20
        )));
    }
    pod_tls::roots_from_bundle(path)
        .map(|_| ())
        .map_err(|err| config(err.to_string()))
}

/// The bounded bytes of the custom CA file `path`.
fn read_ca_file(source: &str, path: &Path) -> Result<Vec<u8>> {
    check_ca_file(source, path)?;
    let config = |why: String| {
        crate::exit::fault(Fault::Config, anyhow!("{source} {}: {why}", path.display()))
    };
    let file = std::fs::File::open(path).map_err(|err| config(err.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAX_CA_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| config(err.to_string()))?;
    if bytes.len() as u64 > MAX_CA_FILE {
        return Err(config(format!(
            "the file is larger than {} MiB",
            MAX_CA_FILE >> 20
        )));
    }
    Ok(bytes)
}

/// Write the roots of the custom CA of the host and the first system
/// bundle to `dest` (mode 0600), for the variable `SSL_CERT_FILE` of Tor
/// and lyrebird. `None` when the host gave no custom file: the child keeps
/// the system roots of Go.
pub fn write_child_ca(dest: &Path) -> Result<Option<PathBuf>> {
    let Some((source, path)) = crate::trust::ca_bundle_file() else {
        return Ok(None);
    };
    let custom = read_ca_file(source, &path)?;
    let mut bytes = custom;
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    for bundle in pod_tls::SYSTEM_BUNDLES {
        let bundle = Path::new(bundle);
        if let Ok(system) = std::fs::read(bundle) {
            if system != bytes {
                if !bytes.ends_with(b"\n") {
                    bytes.push(b'\n');
                }
                bytes.extend_from_slice(&system);
            }
            break;
        }
    }
    let io = |err: std::io::Error| {
        crate::exit::fault(Fault::OsError, anyhow!("writing {}: {err}", dest.display()))
    };
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(dest)
        .map_err(io)?;
    file.write_all(&bytes).map_err(io)?;
    Ok(Some(dest.to_path_buf()))
}

/// The TLS context of the requests that get the bridge lines and the Tor
/// Expert Bundle: the roots of the host (custom CA) plus the roots of the
/// public WebPKI, so that an intercepted host and a bridge with a public
/// certificate both verify.
pub fn bootstrap_context() -> Result<Arc<pod_tls::Context>> {
    if let Some(err) = crate::trust::roots_failure() {
        return Err(crate::exit::fault(Fault::Config, err.into()));
    }
    let Some((_source, path)) = crate::trust::ca_bundle_file() else {
        return Ok(crate::trust::context().clone());
    };
    let mut settings = pod_tls::Settings::new(pod_tls::Words::new("podnet"));
    settings.extra_bundle = Some(path);
    let context = Arc::new(pod_tls::Context::new(
        Arc::new(crate::net::tls_provider()),
        settings,
    ));
    if let Err(err) = context.roots() {
        return Err(crate::exit::fault(Fault::Config, err.into()));
    }
    Ok(context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_http_proxy_with_a_credential() {
        let lines = torrc_lines("http://us%65r:p%2Bss@proxy.example:3128").unwrap();
        assert_eq!(lines[0], "HTTPSProxy proxy.example:3128");
        assert_eq!(lines[1], "HTTPSProxyAuthenticator \"user:p+ss\"");
    }

    #[test]
    fn an_http_proxy_a_value_with_no_scheme_is_http() {
        let lines = torrc_lines("proxy.example:3128").unwrap();
        assert_eq!(lines, ["HTTPSProxy proxy.example:3128"]);
        let lines = torrc_lines("proxy.example:3128/").unwrap();
        assert_eq!(lines, ["HTTPSProxy proxy.example:3128"]);
    }

    #[test]
    fn an_http_proxy_takes_port_80_by_default() {
        let lines = torrc_lines("http://proxy.example").unwrap();
        assert_eq!(lines, ["HTTPSProxy proxy.example:80"]);
        let lines = torrc_lines("http://[2001:db8::1]:8080").unwrap();
        assert_eq!(lines, ["HTTPSProxy [2001:db8::1]:8080"]);
    }

    #[test]
    fn a_proxy_with_a_path_or_a_command_is_refused() {
        for spec in [
            "http://proxy.example:3128/path",
            "http://proxy.example:3128?q",
            "http://proxy.example:3128#f",
            "http+unix:/run/p.sock",
        ] {
            let err = torrc_lines(spec).unwrap_err();
            assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG, "{spec}");
        }
    }

    #[test]
    fn a_credential_that_breaks_tor_pt_proxy_is_refused_with_no_secret() {
        for spec in [
            "http://us%40er:p%3Ass@proxy.example:3128",
            "http://user:p%2Fass@proxy.example:3128",
            "http://us%3Aer:pass@proxy.example:3128",
        ] {
            let err = torrc_lines(spec).unwrap_err();
            let text = format!("{err:#}");
            assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG, "{spec}");
            assert!(!text.contains("p:ss"), "{text}");
            assert!(!text.contains("secret"), "{text}");
        }
    }

    #[test]
    fn a_socks5_proxy_with_a_credential() {
        let lines = torrc_lines("socks5h://u:p@127.0.0.1:1080").unwrap();
        assert_eq!(lines[0], "Socks5Proxy 127.0.0.1:1080");
        assert_eq!(lines[1], "Socks5ProxyUsername \"u\"");
        assert_eq!(lines[2], "Socks5ProxyPassword \"p\"");
        let lines = torrc_lines("socks5://u:p@127.0.0.1").unwrap();
        assert_eq!(lines[0], "Socks5Proxy 127.0.0.1:1080");
    }

    #[test]
    fn a_tls_proxy_is_refused() {
        let err = torrc_lines("https://proxy.example:443").unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
        assert!(err.to_string().contains("https://"));
    }

    #[test]
    fn a_bad_spec_does_not_show_the_credential() {
        let err = torrc_lines("http://user:secret@proxy.example:notaport").unwrap_err();
        let text = format!("{err:#}");
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn a_quoted_value_escapes_a_quote_and_refuses_a_line_break() {
        assert_eq!(quote("a\"b\\c").unwrap(), "\"a\\\"b\\\\c\"");
        assert!(quote("a\nb").is_err());
    }

    #[test]
    fn a_bad_custom_ca_file_is_a_config_error() {
        let base = std::env::temp_dir().join(format!(
            "podnet-tor-ca-test-{}",
            crate::state::temp::nonce()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let missing = base.join("missing.pem");
        let err = check_ca_file("--ca-file", &missing).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
        let dir = base.join("dir.pem");
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(
            crate::exit::code_of(&check_ca_file("--ca-file", &dir).unwrap_err()),
            crate::exit::CONFIG
        );
        let empty = base.join("empty.pem");
        std::fs::write(&empty, b"").unwrap();
        let err = check_ca_file("--ca-file", &empty).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
        assert!(format!("{err:#}").contains("empty.pem"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
