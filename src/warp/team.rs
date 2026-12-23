//! A device of a Zero Trust team (GitHub #149, T-003): the team token of
//! `warp register`, its local parse, and the record `team` of the identity
//! file.
//!
//! The token is a JWT of Cloudflare Access. podnet reads `iss`, `aud` and
//! `exp` and checks no signature: the WARP API is the authority. The token
//! goes on the `POST /reg` of a new device only (`pod_warp::Api::with_team`
//! sends it as `CF-Access-Jwt-Assertion`). podnet writes the token to no
//! file and to no log line; the identity file records the domain of the
//! team and the time of the enrolment.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::exit::{fault, Fault};

/// The variable of `--team-token`.
pub const TOKEN_VARIABLE: &str = "PODNET_WARP_TEAM_TOKEN";
/// The variable of `--team-token-file`.
pub const TOKEN_FILE_VARIABLE: &str = "PODNET_WARP_TEAM_TOKEN_FILE";
/// The variable of `--team-sni`.
pub const SNI_VARIABLE: &str = "PODNET_WARP_TEAM_SNI";
/// The largest token that podnet reads (a file or a value).
pub const MAX_TOKEN: usize = 16 * 1024;
/// The label of the MASQUE TLS name of a team.
pub const SNI_LABEL: &str = "zt-masque";
/// The default MASQUE TLS name of a Zero Trust team device.
pub const DEFAULT_SNI: &str = "zt-masque.cloudflareclient.com";

/// Where the token comes from.
#[derive(Clone)]
pub enum Source {
    /// The value of `--team-token` or of [`TOKEN_VARIABLE`].
    Value(String),
    /// The file of `--team-token-file` or of [`TOKEN_FILE_VARIABLE`].
    File(PathBuf),
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Value(_) => f.write_str("Value(..)"),
            Source::File(path) => f.debug_tuple("File").field(path).finish(),
        }
    }
}

/// The team flags of `warp register`.
#[derive(Clone, Debug)]
pub struct Flags {
    pub source: Source,
    /// `--team-sni`: the MASQUE TLS name in place of `zt-masque.cloudflareclient.com`.
    pub sni: Option<String>,
}

/// A parsed team token. The secret is hidden in each log line.
#[derive(Clone)]
pub struct Token {
    secret: String,
    /// The host of `iss`, as `example.cloudflareaccess.com`.
    pub domain: String,
    /// The audiences of `aud` (none when the token has no `aud`).
    pub audiences: Vec<String>,
    /// `exp`, in seconds since the Unix epoch.
    pub expires: i64,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Token")
            .field("domain", &self.domain)
            .field("expires", &self.expires)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Claims {
    iss: Option<String>,
    aud: Option<serde_json::Value>,
    exp: Option<serde_json::Value>,
}

impl Token {
    /// Parse `text` at the time `now` (seconds since the Unix epoch). A
    /// malformed or expired token is a configuration error (exit 78).
    pub fn parse(text: &str, now: i64) -> Result<Token> {
        let secret = text.trim();
        crate::report::hide(secret);
        Self::parse_inner(secret, now).map_err(|why| {
            fault(
                Fault::Config,
                anyhow!("the team token cannot be used: {why}"),
            )
        })
    }

    fn parse_inner(secret: &str, now: i64) -> std::result::Result<Token, String> {
        if secret.is_empty() {
            return Err("it is empty".into());
        }
        if secret.len() > MAX_TOKEN {
            return Err(format!("it has more than {MAX_TOKEN} bytes"));
        }
        let parts: Vec<&str> = secret.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
            return Err("a JWT has three parts that are not empty, with a dot between".into());
        }
        let decode = |part: &str, what: &str| {
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(part.trim_end_matches('='))
                .map_err(|_| format!("its {what} is not base64url"))
        };
        let header = decode(parts[0], "header")?;
        serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&header)
            .map_err(|_| "its header is not a JSON object".to_string())?;
        decode(parts[2], "signature")?;
        let payload = decode(parts[1], "payload")?;
        let claims: Claims = serde_json::from_slice(&payload)
            .map_err(|_| "its payload is not a JSON object".to_string())?;
        let iss = claims.iss.ok_or("it has no iss")?;
        let domain = domain_of(&iss)
            .ok_or_else(|| format!("its iss {iss:?} is not https://DOMAIN of a team"))?;
        let audiences = match claims.aud {
            None => Vec::new(),
            Some(serde_json::Value::String(one)) => vec![one],
            Some(serde_json::Value::Array(list)) => list
                .into_iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()
                .ok_or("its aud is not a list of strings")?,
            Some(_) => return Err("its aud is not a string or a list of strings".into()),
        };
        let expires = claims
            .exp
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
            .ok_or("it has no exp (a number of seconds)")?;
        if expires <= now {
            return Err(format!(
                "it expired at {}; get a new token from the team",
                pod_core::clock::http_date(expires)
            ));
        }
        Ok(Token {
            secret: secret.to_string(),
            domain,
            audiences,
            expires,
        })
    }

    /// The token, for `pod_warp::Api::with_team`.
    pub fn secret(&self) -> &str {
        &self.secret
    }
}

/// The host of `iss`: `https://HOST[/...]`, a DNS name with a dot.
fn domain_of(iss: &str) -> Option<String> {
    let rest = iss.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    is_dns_name(host).then(|| host.to_string())
}

/// A DNS name with two labels or more: letters, digits and `-`.
pub fn is_dns_name(name: &str) -> bool {
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// Read the token of `source`. A file must be a regular file of this user
/// with the mode 0600: a missing file exits 66, another file exits 71.
pub fn read(source: &Source) -> Result<String> {
    match source {
        Source::Value(text) => Ok(text.clone()),
        Source::File(path) => {
            if !crate::state::exists(path).map_err(|e| fault(Fault::OsError, e))? {
                return Err(fault(
                    Fault::NoInput,
                    anyhow!("the team token file {} does not exist", path.display()),
                ));
            }
            pod_core::files::read_private_up_to(path, MAX_TOKEN as u64).map_err(|why| {
                fault(
                    Fault::OsError,
                    anyhow!("the team token file: {why}; it must be a file of this user with the mode 0600 (chmod 600)"),
                )
            })
        }
    }
}

/// The record `team` of an identity file. It never holds the token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The domain of the team (the host of `iss`).
    pub domain: String,
    /// The time of the enrolment, in seconds since the Unix epoch.
    pub enrolled_at: u64,
    /// The MASQUE TLS name of `--team-sni`, when it was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sni: Option<String>,
}

impl Record {
    /// The MASQUE TLS name of the team: `--team-sni`, else
    /// `zt-masque.cloudflareclient.com`.
    pub fn masque_sni(&self) -> String {
        self.sni.clone().unwrap_or_else(|| DEFAULT_SNI.to_string())
    }
}

/// What an identity file holds before a registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// No file: the registration makes a new device.
    Absent,
    /// A device that is created and not enrolled (`"state": "created"`).
    Created,
    /// A complete device, or a file that podnet cannot read (the load
    /// reports it).
    Other,
}

/// What the identity file at `path` holds.
pub fn before(path: &Path) -> Before {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Before::Absent,
        Err(_) => Before::Other,
        Ok(_) => {
            let state = std::fs::read(path)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v.get("state").and_then(|s| s.as_str()).map(str::to_string));
            match state.as_deref() {
                Some("created") => Before::Created,
                _ => Before::Other,
            }
        }
    }
}

/// The record `team` of the identity file at `path`, if any.
pub fn load(path: &Path) -> Option<Record> {
    let bytes = std::fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let team = value.get("team")?;
    match serde_json::from_value(team.clone()) {
        Ok(record) => Some(record),
        Err(err) => {
            tracing::debug!(error = %err, path = %path.display(), "the record team of the identity file does not parse");
            None
        }
    }
}

/// Add the record `team` to the identity file at `path` (mode 0600).
pub fn store(path: &Path, record: &Record) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut value: serde_json::Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("the WARP identity in {} does not parse", path.display()))?;
    let object = value
        .as_object_mut()
        .with_context(|| format!("the WARP identity in {} is not an object", path.display()))?;
    object.insert("team".into(), serde_json::to_value(record)?);
    let text = serde_json::to_string_pretty(&value)?;
    super::write_private(path, text.as_bytes())
        .with_context(|| format!("writing the WARP identity to {}", path.display()))
}

/// The time of now, in seconds since the Unix epoch.
fn now() -> i64 {
    i64::try_from(super::unix_now()).unwrap_or(i64::MAX)
}

impl super::WarpClient {
    /// [`super::WarpClient::register_or_load`] with the team flags of
    /// `warp register`. The token goes on the `POST /reg` of a new device
    /// only. With a device in the file, the flags have no effect, and podnet
    /// reads no token. A malformed or expired token exits 78 before any
    /// call of the API.
    pub async fn register_or_load_in_team(path: &Path, flags: Option<&Flags>) -> Result<Self> {
        Self::register_or_load_in_team_with_carrier(path, flags, None).await
    }

    /// [`Self::register_or_load_in_team`] with an optional outer carrier dial.
    pub async fn register_or_load_in_team_with_carrier(
        path: &Path,
        flags: Option<&Flags>,
        carrier: Option<std::sync::Arc<dyn pod_core::Dial>>,
    ) -> Result<Self> {
        let Some(flags) = flags else {
            return Self::register_or_load_as(path, None, carrier).await;
        };
        let was = before(path);
        if was == Before::Other {
            tracing::debug!(path = %path.display(), "the identity file holds a device: the team token has no effect");
            return Self::register_or_load_as(path, None, carrier).await;
        }
        let token = Token::parse(&read(&flags.source)?, now())?;
        let mut client = Self::register_or_load_as(path, Some(&token), carrier)
            .await
            .with_context(|| format!("registering a device of the team {}", token.domain))?;
        let record = Record {
            domain: token.domain.clone(),
            enrolled_at: super::unix_now(),
            sni: flags.sni.clone(),
        };
        if !client.foreign {
            let _held = super::saved::lock(path).await?;
            store(path, &record)?;
        }
        tracing::info!(domain = %record.domain, "enrolled a managed device in {} (team)", record.domain);
        client.team = Some(record);
        Ok(client.rebuild())
    }

    /// The record `team` of the device: a device of a Zero Trust team.
    pub fn team(&self) -> Option<&Record> {
        self.team.as_ref()
    }

    /// The MASQUE TLS name: `--masque-sni` (or the name of
    /// `--masque-endpoint`), else the name of the team of the device.
    pub(super) fn sni(&self) -> Option<String> {
        self.masque
            .sni
            .clone()
            .or_else(|| self.team.as_ref().map(Record::masque_sni))
    }
}

#[cfg(test)]
mod tests;
