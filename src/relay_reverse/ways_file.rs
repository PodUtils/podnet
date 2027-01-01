//! One operator key for all the ways to one host.
//! The node keeps only the public keys of its operators.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as BASE64, Engine as _};
use pod_identity::{Identity, PublicKey};
use serde::{Deserialize, Serialize};

use super::reason::Reason;
use super::{Pair, Seal};
use crate::exit::{fault, Fault};
use crate::report::hide;
use crate::ws_relay::Relay;
use pod_derp::{Server, Ticket};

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
    /// The home of the node on DERP. With none, the host has no way over DERP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    derp: Option<String>,
    /// The owner stopped the pair. No node stands for it on any way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    stopped: bool,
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

/// The part of the node beside the pair file: its allow list, and its home on
/// DERP.
#[derive(Debug)]
pub struct NodeWays {
    operators: Vec<PublicKey>,
    derp: Option<Server>,
    stopped: bool,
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
        if self.stopped {
            return Ok(NodeWays::stopped());
        }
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
        let derp = match self.derp {
            Some(home) => {
                Some(Server::parse(&home).map_err(|_| bad(source, "invalid DERP server"))?)
            }
            None => None,
        };
        Ok(NodeWays {
            operators,
            derp,
            stopped: false,
        })
    }
}

/// Use the pair name for the host. Make a new operator key for each call.
pub fn make(pair: &Pair, ticket: &Ticket, node: &Identity) -> Result<(HostWays, NodeWays)> {
    make_for(&pair.name, Some(pair), Some(ticket), node)
}

/// [`make`] for the host `name` with the ways that are given.
pub fn make_for(
    name: &str,
    pair: Option<&Pair>,
    ticket: Option<&Ticket>,
    node: &Identity,
) -> Result<(HostWays, NodeWays)> {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed)
        .map_err(|_| fault(Fault::OsError, anyhow!("cannot make the operator key")))?;
    let host = host_of(name, pair, ticket, node.public(), &seed)?;
    let node = NodeWays {
        operators: vec![host.operator.public()],
        derp: ticket.map(|ticket| ticket.server.clone()),
        stopped: false,
    };
    Ok((host, node))
}

fn host_of(
    name: &str,
    pair: Option<&Pair>,
    ticket: Option<&Ticket>,
    node: PublicKey,
    seed: &[u8; 32],
) -> Result<HostWays> {
    let operator_seed = BASE64.encode(seed);
    hide(&operator_seed);
    let relay = pair.map(|pair| {
        hide(pair.connect_token());
        Way::Relay {
            url: pair.relay.clone(),
            name: pair.name.clone(),
            connect_token: pair.connect_token().into(),
        }
    });
    let derp = ticket.map(|ticket| Way::Derp {
        ticket: ticket.to_string(),
    });
    HostFile {
        version: VERSION,
        name: name.into(),
        node: node.hex(),
        operator_seed,
        ways: relay.into_iter().chain(derp).collect(),
    }
    .check(Path::new("host ways"))
}

/// The file of the ways beside the pair file `pair`: `pair-NAME.ways.json`.
pub fn beside(pair: &Path) -> PathBuf {
    pair.with_extension("ways.json")
}

/// The pair file of the ways file `ways`, also when there is no pair at a relay.
pub(crate) fn pair_of(ways: &Path) -> PathBuf {
    // `pair-NAME.ways.json` is `pair-NAME.json` with one extension more.
    ways.with_extension("").with_extension("json")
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

    /// The part of a pair that the owner stopped: it lets nobody in.
    fn stopped() -> NodeWays {
        NodeWays {
            operators: Vec::new(),
            derp: None,
            stopped: true,
        }
    }

    /// Whether the owner stopped the pair.
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// The home of the node on DERP.
    pub fn derp(&self) -> Option<&Server> {
        self.derp.as_ref()
    }

    /// The ticket of `node` at its home.
    pub fn ticket(&self, node: &Identity) -> Option<Ticket> {
        self.ticket_of(node.public())
    }

    fn ticket_of(&self, node: PublicKey) -> Option<Ticket> {
        Some(Ticket {
            node,
            derp: pod_derp::Key::of_member(&node)?,
            server: self.derp.clone()?,
        })
    }

    /// The ways of this host from this host itself. The node lets in its own
    /// key: who has it is the node.
    pub fn here(&self, name: &str, pair: Option<&Pair>, node: &Identity) -> Result<HostWays> {
        let ticket = self.ticket(node);
        host_of(name, pair, ticket.as_ref(), node.public(), &node.seed())
    }

    pub fn seal(&self, node: &Identity) -> Seal {
        let operators = self.operators.clone();
        Seal::new(node, move |key| operators.contains(key))
    }
}

const PART: super::pairfile::Words = super::pairfile::Words {
    missing: Fault::NoInput,
    make: "get the ways file",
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

impl HostWays {
    /// The ways of the file `path`; none for a file of one pair.
    pub fn in_file(path: &Path) -> Result<Option<Self>> {
        let text = super::pairfile::private_text(path, &PART)?;
        let has = serde_json::from_str::<serde_json::Value>(&text)
            .is_ok_and(|doc| doc.get("ways").is_some());
        if !has {
            return Ok(None);
        }
        parse::<HostFile>(path, &text)?.check(path).map(Some)
    }

    /// Whether `text` has a mark of the ways, of any version.
    pub fn is_text(text: &str) -> bool {
        text.trim_start().starts_with(MARKS)
    }
}

impl NodeWays {
    pub fn read(path: &Path) -> Result<Self> {
        parse::<NodeFile>(path, &super::pairfile::private_text(path, &PART)?)?.check(path)
    }

    /// The part beside the pair file `pair`; none for a pair with one way.
    pub fn of(pair: &Path) -> Result<Option<Self>> {
        let path = beside(pair);
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Self::read(&path).map(Some),
        }
    }
}

/// Mark the part of the node at `path` as stopped by the owner, in one step. Each
/// node of the pair on this host then ends, and none starts. The file is not
/// deleted alone: the pair file with no ways is a pair with one way.
pub fn mark_stopped(path: &Path) -> Result<()> {
    NodeWays::stopped().write(path, true)
}

/// The error of a pair that the owner stopped.
pub fn stopped_error(name: &str) -> anyhow::Error {
    let words = format!(
        "the operator stopped the pair {name}: it has no way now; make a new pair (podnet relay pair)"
    );
    Reason::PairOver.fault(Fault::Config, anyhow!(words))
}

/// The host `name` of `dir` that has no pair at a relay, with its name; with no
/// name, the newest one. A host that the owner stopped is an error with its name,
/// and is passed over with none.
pub fn alone(dir: &Path, name: Option<&str>) -> Result<Option<(String, NodeWays)>> {
    if let Some(name) = name {
        return match alone_named(dir, name)? {
            Some(ways) if ways.stopped => Err(stopped_error(name)),
            ways => Ok(ways.map(|ways| (name.to_string(), ways))),
        };
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(None);
    };
    let mut names: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let name = file.strip_prefix("pair-")?.strip_suffix(".ways.json")?;
            Some((entry.metadata().ok()?.modified().ok()?, name.to_string()))
        })
        .collect();
    names.sort();
    let mut hosts = names.into_iter().rev().filter_map(|(_, name)| {
        let ways = alone_named(dir, &name).ok().flatten()?;
        (!ways.stopped).then_some((name, ways))
    });
    Ok(hosts.next())
}

/// The part of the node of the host `name` that has no pair at a relay, also when
/// the owner stopped it.
pub fn alone_named(dir: &Path, name: &str) -> Result<Option<NodeWays>> {
    let pair = super::file_in(dir, name)?;
    match std::fs::symlink_metadata(&pair) {
        Ok(_) => Ok(None),
        Err(_) => NodeWays::of(&pair),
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

/// The text goes to operators, and a released podnet must never send it to a
/// relay as a token: it holds the key of the operator. v0.4.0-beta.31 refuses each
/// mark that starts with `layer`. Older versions refuse a token with a line break.
/// So the text is this mark, a line break and the file in base64url.
const MARK: &str = "layer-ways1+";
/// The start of the mark of each version.
const MARKS: &str = "layer-ways";
/// The mark, white space and the file.
const TEXT_LIMIT: usize = MARK.len() + 16 + (LIMIT * 4).div_ceil(3);

impl HostWays {
    pub fn write(&self, path: &Path, replace: bool) -> Result<()> {
        write(path, replace, &self.file)
    }

    /// The operator can copy these two lines in place of the file.
    pub fn text(&self) -> Result<String> {
        let body = json(Path::new("ways text"), &self.file)?;
        let word = BASE64.encode(body);
        hide(&word);
        let text = format!("{MARK}\n{word}");
        hide(&text);
        Ok(text)
    }

    /// Read [`HostWays::text`]. People copy badly: other white space, or none, can
    /// stand after the mark and at the ends.
    pub fn from_text(text: &str) -> Result<Self> {
        let source = Path::new("ways text");
        if text.len() > TEXT_LIMIT {
            return Err(bad(source, "the ways text is too large"));
        }
        hide(text);
        let text = text.trim();
        let word = text
            .strip_prefix(MARK)
            .ok_or_else(|| bad(source, "unknown ways mark"))?
            .trim_start();
        hide(word);
        let cut = |why: &str| {
            let step = "the connect token is cut or changed: copy its two lines again and put them in quotes, or use the operator file of the pair";
            bad(source, &format!("{why}; {step}"))
        };
        let bytes = BASE64.decode(word).map_err(|_| cut("invalid base64url"))?;
        let body = std::str::from_utf8(&bytes).map_err(|_| cut("invalid UTF-8"))?;
        if serde_json::from_str::<serde::de::IgnoredAny>(body).is_err() {
            return Err(cut("invalid JSON"));
        }
        parse::<HostFile>(source, body)?.check(source)
    }
}

impl NodeWays {
    pub fn write(&self, path: &Path, replace: bool) -> Result<()> {
        let file = NodeFile {
            version: VERSION,
            operators: self.operators.iter().map(PublicKey::hex).collect(),
            derp: self.derp.as_ref().map(Server::to_string),
            stopped: self.stopped,
        };
        write(path, replace, &file)
    }
}

#[cfg(test)]
mod tests;
