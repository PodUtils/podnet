//! The WARP client of `podnet warp`: the device, the MASQUE options and the
//! WireGuard peers of the command line.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use podnet::exit::{Fault, ResultExt};

use super::args::WarpArgs;

/// Check carrier flag combinations before any network work (exit 64).
pub(crate) fn validate_carrier_args(args: &WarpArgs) -> Result<()> {
    if args.cloudflare_access.is_none()
        && (args.cloudflare_access_client_id_file.is_some()
            || args.cloudflare_access_client_secret_file.is_some())
    {
        return Err(podnet::exit::fault(
            Fault::Usage,
            anyhow::anyhow!(
                "--cloudflare-access-client-id-file and --cloudflare-access-client-secret-file need --cloudflare-access"
            ),
        ));
    }
    if !args.tor && !args.tor_bridge.is_empty() {
        return Err(podnet::exit::fault(
            Fault::Usage,
            anyhow::anyhow!("--tor-bridge needs --tor"),
        ));
    }
    if !args.tor && args.tor_transport.is_some() {
        return Err(podnet::exit::fault(
            Fault::Usage,
            anyhow::anyhow!("--tor-transport needs --tor"),
        ));
    }
    Ok(())
}

/// Build the outer carrier dial for `--cloudflare-access` or `--tor`, if set.
pub(crate) async fn warp_carrier(
    args: &WarpArgs,
) -> Result<Option<std::sync::Arc<dyn pod_core::Dial>>> {
    validate_carrier_args(args)?;
    if let Some(host) = &args.cloudflare_access {
        let dial = podnet::networks::cloudflare_access::dialer(
            host,
            args.cloudflare_access_client_id_file.as_deref(),
            args.cloudflare_access_client_secret_file.as_deref(),
        )?;
        return Ok(Some(dial));
    }
    if args.tor {
        let transport = match args.tor_transport.as_deref() {
            Some(mode) => podnet::networks::tor::Transport::parse(mode)?,
            None => podnet::networks::tor::Transport::Auto,
        };
        let dial = podnet::networks::tor::dialer(&args.tor_bridge, transport).await?;
        return Ok(Some(dial));
    }
    Ok(None)
}

pub(crate) async fn warp_client(
    args: &WarpArgs,
) -> Result<(podnet::warp::WarpClient, Option<PathBuf>)> {
    let carrier = warp_carrier(args).await?;
    let (client, path) = warp_client_inner(args, carrier.clone()).await?;
    let peer = wireguard_peer(args).await?;
    let carry = carry_peer(args).await?;
    Ok((
        client
            .with_masque(masque_options(args))
            .with_carrier(carrier)
            .with_wireguard(peer)
            .with_carry(carry),
        path,
    ))
}

/// The carried device of `--carry wg` (issues 154 and 155): warp-carry.json
/// of the state directory, registered when the file has none.
pub(crate) async fn carry_peer(args: &WarpArgs) -> Result<Option<podnet::warp::wg::Peer>> {
    if args.carry.as_deref() != Some("wg") {
        return Ok(None);
    }
    let path = podnet::state::state_dir()
        .fault(Fault::Config)?
        .map(|dir| dir.join("warp-carry.json"))
        .context("PODNET_STATE_DIR=none keeps no carried device; --carry wg needs one")
        .fault(Fault::Config)?;
    let exported = podnet::warp::export::load_or_register(&path, false, None)
        .await
        .map_err(unavailable_unless_classed)?;
    let peer =
        podnet::warp::wg::from_exported(&exported, args.carry_endpoint).fault(Fault::Config)?;
    tracing::info!(endpoint = %peer.endpoint, "a second WireGuard device goes inside the tunnel");
    Ok(Some(peer))
}

/// The WireGuard peer of `--transport wireguard` (issue 152): the device of
/// `warp export` (warp-wg.json of the state directory).
pub(crate) async fn wireguard_peer(args: &WarpArgs) -> Result<Option<podnet::warp::wg::Peer>> {
    if args.transport.as_deref() != Some("wireguard") {
        return Ok(None);
    }
    let path = podnet::warp::export::default_path()
        .fault(Fault::Config)?
        .context("PODNET_STATE_DIR=none keeps no WireGuard device; --transport wireguard needs one")
        .fault(Fault::Config)?;
    let exported = podnet::warp::export::load_or_register(&path, false, None)
        .await
        .map_err(unavailable_unless_classed)?;
    let peer =
        podnet::warp::wg::from_exported(&exported, args.wireguard_endpoint).fault(Fault::Config)?;
    tracing::info!(endpoint = %peer.endpoint, "the tunnel goes on WireGuard (UDP)");
    Ok(Some(peer))
}

/// The MASQUE options of the command line.
pub(crate) fn masque_options(args: &WarpArgs) -> podnet::warp::MasqueOptions {
    podnet::warp::MasqueOptions {
        no_relay: args.no_relay,
        endpoint: args.masque_endpoint.and_then(|e| e.socket_addr()),
        target: args.masque_endpoint,
        sni: args.masque_sni.clone().or_else(|| {
            args.masque_endpoint
                .and_then(|e| e.sni().map(str::to_string))
        }),
        h3: args.masque_transport.as_deref() == Some("h3"),
    }
}

/// The pairs of --listen-identity LISTEN=PATH (issue 150). Each PATH once,
/// and not the identity of --identity (`main`): one device has one
/// session in a process.
pub(crate) fn identity_pairs(
    specs: &[String],
    main: Option<&std::path::Path>,
    listens: &[String],
) -> Result<Vec<(podnet::vnet::proxy::ProxyListen, PathBuf)>> {
    // Issue 178: a listener of --listen is not a listener of an identity.
    let mains: Vec<podnet::vnet::proxy::ProxyListen> = listens
        .iter()
        .flat_map(|l| l.split(','))
        .filter_map(|l| podnet::vnet::proxy::ProxyListen::parse(l.trim()).ok())
        .collect();
    let mut out: Vec<(podnet::vnet::proxy::ProxyListen, PathBuf)> = Vec::new();
    for spec in specs {
        let (listen, path) = spec
            .split_once('=')
            .filter(|(l, p)| !l.is_empty() && !p.is_empty())
            .with_context(|| format!("{spec:?}: give LISTEN=PATH"))?;
        let listen = podnet::vnet::proxy::ProxyListen::parse(listen)?;
        let path = PathBuf::from(path);
        let same = |a: &std::path::Path, b: &std::path::Path| {
            a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
        };
        if main.is_some_and(|m| same(m, &path)) {
            bail!("{spec:?}: {} is the identity of --identity", path.display());
        }
        if out.iter().any(|(_, p)| same(p, &path)) {
            bail!("{spec:?}: {} is given twice", path.display());
        }
        if out.iter().any(|(l, _)| *l == listen) {
            bail!("{spec:?}: the listener is given twice");
        }
        if mains.contains(&listen) {
            bail!("{spec:?}: the listener is in --listen and in --listen-identity");
        }
        out.push((listen, path));
    }
    Ok(out)
}

/// The class `Unavailable` for an error that has no class. A class that the
/// library gave stays (T-173: an identity of another user is a `Config`
/// error).
fn unavailable_unless_classed(err: anyhow::Error) -> anyhow::Error {
    if podnet::exit::code_of(&err) == podnet::exit::FAILURE {
        podnet::exit::fault(Fault::Unavailable, err)
    } else {
        err
    }
}

/// The team flags of `warp register` (T-003). Two token forms, a token with
/// --ephemeral, and --team-sni that is no DNS name are usage errors (64).
pub(crate) fn team_flags(args: &WarpArgs) -> Result<Option<podnet::warp::team::Flags>> {
    use podnet::warp::team::{is_dns_name, Flags, Source};
    let super::WarpCommand::Register { team } = &args.command else {
        return Ok(None);
    };
    let usage = |text: String| podnet::exit::fault(Fault::Usage, anyhow::anyhow!(text));
    if let Some(token) = &team.team_token {
        podnet::report::hide(token.trim());
    }
    let source = match (&team.team_token, &team.team_token_file) {
        (Some(_), Some(_)) => {
            return Err(usage(
                "--team-token and --team-token-file (or their variables): give one of them".into(),
            ))
        }
        (Some(token), None) => Source::Value(token.clone()),
        (None, Some(path)) => Source::File(path.clone()),
        (None, None) if team.team_sni.is_some() => {
            return Err(usage(
                "--team-sni goes with --team-token or --team-token-file".into(),
            ))
        }
        (None, None) => return Ok(None),
    };
    if args.ephemeral {
        return Err(usage(
            "--ephemeral and a team token: a team device is kept; give --identity PATH or no --ephemeral".into(),
        ));
    }
    if let Some(name) = team.team_sni.as_deref().filter(|n| !is_dns_name(n)) {
        return Err(usage(format!("--team-sni {name:?} is not a DNS name")));
    }
    Ok(Some(Flags {
        source,
        sni: team.team_sni.clone(),
    }))
}

pub(crate) async fn warp_client_inner(
    args: &WarpArgs,
    carrier: Option<std::sync::Arc<dyn pod_core::Dial>>,
) -> Result<(podnet::warp::WarpClient, Option<PathBuf>)> {
    use podnet::warp::WarpClient;
    let team = team_flags(args)?;
    if args.ephemeral {
        return Ok((
            WarpClient::register_with_carrier(None, carrier)
                .await
                .fault(Fault::Unavailable)?,
            None,
        ));
    }
    let path = match args.identity.clone() {
        Some(path) => path,
        None => match WarpClient::default_identity_path().fault(Fault::Config)? {
            Some(path) => path,
            None if team.is_some() => {
                return Err(podnet::exit::fault(
                    Fault::Usage,
                    anyhow::anyhow!(
                        "PODNET_STATE_DIR=none and a team token: a team device is kept; give --identity PATH"
                    ),
                ))
            }
            None => {
                eprintln!("podnet: PODNET_STATE_DIR=none: the WARP device is not saved");
                return Ok((
                    WarpClient::register_with_carrier(None, carrier)
                        .await
                        .fault(Fault::Unavailable)?,
                    None,
                ));
            }
        },
    };
    Ok((
        WarpClient::register_or_load_in_team_with_carrier(&path, team.as_ref(), carrier)
            .await
            .map_err(unavailable_unless_classed)?,
        Some(path),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_of_the_library_stays() {
        let classed = podnet::exit::fault(Fault::Config, anyhow::anyhow!("foreign owner"));
        let err = unavailable_unless_classed(classed);
        assert_eq!(podnet::exit::code_of(&err), podnet::exit::CONFIG);
        let err = unavailable_unless_classed(anyhow::anyhow!("no network"));
        assert_eq!(podnet::exit::code_of(&err), Fault::Unavailable.code());
    }
}
