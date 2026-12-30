//! One operator key for all the ways to one host.
//! The node keeps only the public keys of its operators.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as BASE64, Engine as _};
use pod_identity::{Identity, PublicKey};
use serde::{Deserialize, Serialize};

use super::{Pair, Seal};
use crate::exit::{fault, Fault};
use crate::report::hide;
use crate::ws_relay::Relay;
use pod_derp::Ticket;

const VERSION: u8 = 1;

/// A relay pair or the address of the node on DERP.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Way {
    Relay {
        url: String,
        name: String,
        #[serde(deserialize_with = "secret")]
        connect_token: String,
    },
    Derp {
        ticket: String,
    },
}

impl fmt::Debug for Way {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Relay { .. } => "Relay(..)",
            Self::Derp { .. } => "Derp(..)",
        })
    }
}

fn secret<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let value = String::deserialize(input)?;
    hide(&value);
    Ok(value)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HostFile {
    version: u8,
    name: String,
    node: String,
    #[serde(deserialize_with = "secret")]
    operator_seed: String,
    ways: Vec<Way>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeFile {
    version: u8,
    operators: Vec<String>,
}

/// The checked operator file. Keep the seed and the tokens private.
pub struct HostWays {
    file: HostFile,
    node: PublicKey,
    operator: Identity,
}

impl fmt::Debug for HostWays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostWays")
            .field("ways", &self.file.ways)
            .finish_non_exhaustive()
    }
}

/// The allow list beside the pair file.
#[derive(Debug)]
pub struct NodeWays {
    operators: Vec<PublicKey>,
}

fn bad(source: &Path, why: &str) -> anyhow::Error {
    fault(Fault::Config, anyhow!("{}: {why}", source.display()))
}

fn public(text: &str) -> Option<PublicKey> {
    PublicKey::parse(text).filter(|key| key.x25519().is_some())
}

fn version(source: &Path, value: u8) -> Result<()> {
    if value != VERSION {
        return Err(bad(source, "the ways file needs version 1"));
    }
    Ok(())
}

impl HostFile {
    fn check(self, source: &Path) -> Result<HostWays> {
        version(source, self.version)?;
        pod_core::names::check_named(&self.name, "a host name")
            .map_err(|_| bad(source, "invalid host name"))?;
        let node = public(&self.node).ok_or_else(|| bad(source, "invalid node key"))?;
        let seed: [u8; 32] = BASE64
            .decode(&self.operator_seed)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(|| bad(source, "invalid operator seed"))?;
        if !(1..=8).contains(&self.ways.len()) {
            return Err(bad(source, "give 1 to 8 ways"));
        }
        let mut relays = HashSet::new();
        let mut servers = HashSet::new();
        for way in &self.ways {
            let new = match way {
                Way::Relay {
                    url,
                    name,
                    connect_token,
                } => {
                    let invalid = || bad(source, "invalid relay URL");
                    if !url.contains("://") || url.contains(',') || url.trim() != url {
                        return Err(invalid());
                    }
                    let relay = Relay::single(url, None).map_err(|_| invalid())?;
                    pod_core::names::check_named(name, "a pair name")
                        .map_err(|_| bad(source, "invalid pair name"))?;
                    if !pod_relay::cache::valid_token(connect_token) || connect_token.contains('+')
                    {
                        return Err(bad(source, "invalid connect token"));
                    }
                    relays.insert((relay.url().to_ascii_lowercase(), name))
                }
                Way::Derp { ticket } => {
                    let invalid = || bad(source, "invalid DERP ticket");
                    if !ticket.starts_with("derp:") || ticket.trim() != ticket {
                        return Err(invalid());
                    }
                    let ticket = Ticket::parse(ticket).map_err(|_| invalid())?;
                    if ticket.node != node {
                        return Err(bad(source, "the DERP ticket names another node"));
                    }
                    servers.insert((ticket.server.host.to_ascii_lowercase(), ticket.server.port))
                }
            };
            if !new {
                return Err(bad(source, "the file lists a way twice"));
            }
        }
        Ok(HostWays {
            file: self,
            node,
            operator: Identity::from_seed(&seed),
        })
    }
}

impl NodeFile {
    fn check(self, source: &Path) -> Result<NodeWays> {
        version(source, self.version)?;
        if self.operators.is_empty() {
            return Err(bad(source, "give at least one operator key"));
        }
        let mut operators = Vec::new();
        for word in self.operators {
            let key = public(&word).ok_or_else(|| bad(source, "invalid operator key"))?;
            if operators.contains(&key) {
                return Err(bad(source, "the file lists an operator twice"));
            }
            operators.push(key);
        }
        Ok(NodeWays { operators })
    }
}

/// Use the pair name for the host. Make a new operator key for each call.
pub fn make(pair: &Pair, ticket: &Ticket, node: &Identity) -> Result<(HostWays, NodeWays)> {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed)
        .map_err(|_| fault(Fault::OsError, anyhow!("cannot make the operator key")))?;
    let operator_seed = BASE64.encode(seed);
    hide(&operator_seed);
    hide(pair.connect_token());
    let host = HostFile {
        version: VERSION,
        name: pair.name.clone(),
        node: node.public().hex(),
        operator_seed,
        ways: vec![
            Way::Relay {
                url: pair.relay.clone(),
                name: pair.name.clone(),
                connect_token: pair.connect_token().into(),
            },
            Way::Derp {
                ticket: ticket.to_string(),
            },
        ],
    }
    .check(Path::new("host ways"))?;
    let operators = vec![host.operator.public()];
    Ok((host, NodeWays { operators }))
}

impl HostWays {
    pub fn name(&self) -> &str {
        &self.file.name
    }
    pub fn node(&self) -> PublicKey {
        self.node
    }
    pub fn ways(&self) -> &[Way] {
        &self.file.ways
    }

    pub fn seal(&self) -> Seal {
        let node = self.node;
        Seal::new(&self.operator, move |key| *key == node)
    }
}

impl NodeWays {
    pub fn operators(&self) -> &[PublicKey] {
        &self.operators
    }

    pub fn seal(&self, node: &Identity) -> Seal {
        let operators = self.operators.clone();
        Seal::new(node, move |key| operators.contains(key))
    }
}

const PART: super::pairfile::Words = super::pairfile::Words {
    missing: Fault::NoInput,
    make: "get the ways file",
    private: "use chmod 600 on the ways file",
    again: "get a new ways file",
};
const LIMIT: usize = pod_core::files::MAX_FILE as usize;

fn parse<T: serde::de::DeserializeOwned>(source: &Path, text: &str) -> Result<T> {
    hide(text);
    if text.len() > LIMIT {
        return Err(bad(source, "the ways file is too large"));
    }
    serde_json::from_str(text).map_err(|error| {
        // The parser can put a secret in the error. Give only the cause and position.
        let why = if error.is_data() {
            "unknown or invalid field in the ways file"
        } else {
            "invalid JSON"
        };
        bad(
            source,
            &format!("{why} at line {} column {}", error.line(), error.column()),
        )
    })
}

impl HostWays {
    pub fn read(path: &Path) -> Result<Self> {
        parse::<HostFile>(path, &super::pairfile::private_text(path, &PART)?)?.check(path)
    }
}

impl NodeWays {
    pub fn read(path: &Path) -> Result<Self> {
        parse::<NodeFile>(path, &super::pairfile::private_text(path, &PART)?)?.check(path)
    }
}

fn json(source: &Path, part: &impl Serialize) -> Result<String> {
    let text = serde_json::to_string(part).map_err(|_| bad(source, "cannot write JSON"))?;
    if text.len() > LIMIT {
        return Err(bad(source, "the ways file is too large"));
    }
    hide(&text);
    Ok(text)
}

fn write(path: &Path, replace: bool, part: &impl Serialize) -> Result<()> {
    use std::io::{ErrorKind, Write as _};

    super::check_operator_file(path, replace)?;
    let text = json(path, part)?;
    if replace {
        return crate::state::replace_file(path, text.as_bytes(), 0o600)
            .map_err(|e| fault(Fault::OsError, e));
    }

    // A second writer can make the file after the check.
    let failed = |e: std::io::Error| {
        let class = match e.kind() {
            ErrorKind::AddrInUse | ErrorKind::AlreadyExists => Fault::Usage,
            _ => Fault::OsError,
        };
        fault(class, anyhow!("cannot write {}: {e}", path.display()))
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let (temp, mut file) = pod_core::files::new_temp_file(dir, ".ways", ".tmp").map_err(failed)?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| podnet_netns::listen::move_no_replace(&temp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(temp);
            failed(e)
        })
}

const MARK: &str = "ways1+";
const TEXT_LIMIT: usize = MARK.len() + (LIMIT * 4).div_ceil(3);

impl HostWays {
    pub fn write(&self, path: &Path, replace: bool) -> Result<()> {
        write(path, replace, &self.file)
    }

    /// The operator can copy this line in place of the file.
    pub fn text(&self) -> Result<String> {
        let body = json(Path::new("ways text"), &self.file)?;
        let text = format!("{MARK}{}", BASE64.encode(body));
        hide(&text);
        Ok(text)
    }

    pub fn from_text(text: &str) -> Result<Self> {
        let source = Path::new("ways text");
        if text.len() > TEXT_LIMIT {
            return Err(bad(source, "the ways text is too large"));
        }
        hide(text);
        let word = text
            .strip_prefix(MARK)
            .ok_or_else(|| bad(source, "unknown ways mark"))?;
        let bytes = BASE64
            .decode(word)
            .map_err(|_| bad(source, "invalid base64url"))?;
        let body = std::str::from_utf8(&bytes).map_err(|_| bad(source, "invalid UTF-8"))?;
        parse::<HostFile>(source, body)?.check(source)
    }
}

impl NodeWays {
    pub fn write(&self, path: &Path, replace: bool) -> Result<()> {
        let file = NodeFile {
            version: VERSION,
            operators: self.operators.iter().map(PublicKey::hex).collect(),
        };
        write(path, replace, &file)
    }
}

#[cfg(test)]
mod tests;
