//! The host of `podnet relay connect`: what the operator gave, and one session
//! to it.

use std::path::Path;

use anyhow::Result;

use podnet::exit::{Fault, ResultExt};
use podnet::relay_reverse::ways_file::HostWays;
use podnet::relay_reverse::{self as reverse, Hangup, Reach, Resume, Seal};
use podnet::ways::{self, Off};
use podnet::ws_relay::Relay;

/// A pair with one way.
pub(super) struct One {
    name: String,
    /// The bare token.
    pub(super) token: String,
    pub(super) relay: Relay,
    /// What the pair or the token states about the layer.
    pub(super) states: Option<bool>,
}

/// What an operator knows of a host.
pub(super) enum Given {
    One(One),
    Ways(HostWays),
}

impl Given {
    pub(super) fn name(&self) -> &str {
        match self {
            Given::One(one) => &one.name,
            Given::Ways(host) => host.name(),
        }
    }
}

/// Refuse `name` beside a file or a text of the host `has`.
fn same(what: &str, has: &str, name: Option<&str>) -> Result<()> {
    match name.filter(|name| *name != has) {
        Some(name) => Err(anyhow::anyhow!(
            "{what} is of the pair {has}, not of {name}"
        ))
        .fault(Fault::Usage),
        None => Ok(()),
    }
}

/// The pair of `--pair-file`. A NAME beside it must be the name in the file.
pub(super) fn given_file(path: &Path, name: Option<&str>) -> Result<Given> {
    let what = format!("--pair-file {}", path.display());
    if let Some(host) = HostWays::in_file(path)? {
        same(&what, host.name(), name)?;
        return Ok(Given::Ways(host));
    }
    let part = reverse::read_operator_file(path)?;
    same(&what, &part.name, name)?;
    Ok(Given::One(One {
        token: part.connect_token().to_string(),
        relay: Relay::new(&part.relay, None).fault(Fault::Config)?,
        states: part.layer,
        name: part.name,
    }))
}

/// The pair `name` with the token of the user at `relay`, else the local
/// pair file, which has its own relay.
pub(super) fn given_name(
    dir: &Path,
    name: String,
    token: Option<String>,
    relay: Relay,
) -> Result<Given> {
    if let Some(token) = token {
        if HostWays::is_text(&token) {
            let host = HostWays::from_text(&token)?;
            same("the connect token", host.name(), Some(&name))?;
            return Ok(Given::Ways(host));
        }
        let (token, states) = reverse::read_token(&token)?;
        return Ok(Given::One(One {
            name,
            token,
            relay,
            states,
        }));
    }
    let none = "no --token, and the local pair cannot be used";
    let pair = match reverse::load(dir, Some(&name)) {
        Ok(pair) => pair,
        Err(e) => {
            return match reverse::ways_file::alone(dir, Some(&name))? {
                Some((name, ways)) => {
                    let me = super::install_key()?;
                    Ok(Given::Ways(ways.here(&name, None, me.key())?))
                }
                None => Err(e.context(none)),
            }
        }
    };
    if let Some(ways) = pair.ways()? {
        let me = super::install_key()?;
        return Ok(Given::Ways(ways.here(&name, Some(&pair), me.key())?));
    }
    Ok(Given::One(One {
        name,
        token: pair.connect_token().to_string(),
        relay: Relay::new(&pair.relay, None).fault(Fault::Config)?,
        states: pair.layer(),
    }))
}

/// How the sessions of one command reach the host.
pub(super) enum To {
    /// With the layer when it is set, and the end-to-end channel above it with
    /// a seal, else in the plain mode.
    One(One, Option<Resume>, Option<Seal>),
    /// Over its ways, always with both.
    Ways(HostWays, Off),
}

impl To {
    /// Whether a session has the layer, and so its last words.
    pub(super) fn layered(&self) -> bool {
        !matches!(self, To::One(_, None, _))
    }

    /// One session.
    pub(super) async fn session<R, W>(
        &self,
        io: (R, W),
        reach: Reach,
        hangup: &Hangup,
    ) -> Result<()>
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
        W: tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        match self {
            To::One(one, Some(layer), seal) => {
                let how = (*layer, seal.as_ref());
                reverse::connect_until(&one.relay, &one.name, &one.token, io, how, hangup).await
            }
            To::One(one, None, _) => {
                reverse::connect_within(&one.relay, &one.name, &one.token, io, reach).await
            }
            To::Ways(host, off) => ways::connect(host, *off, io, reach, hangup).await,
        }
    }
}
