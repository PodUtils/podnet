//! `podnet warp`: the WARP client. The prologue of the global options and the
//! dispatch to the files of the subcommands.

pub(crate) mod account;
pub(crate) mod args;
pub(crate) mod client;
pub(crate) mod export;
pub(crate) mod front;
pub(crate) mod h3;
pub(crate) mod join;
pub(crate) mod kept;
pub(crate) mod pod;
pub(crate) mod probe;
pub(crate) mod run;
pub(crate) mod tuic;
pub(crate) mod tun;
pub(crate) mod up;

#[cfg(test)]
mod cli_tests;

use std::time::Duration;

use anyhow::Result;

use podnet::exit::{Fault, ResultExt};

pub(crate) use args::{WarpArgs, WarpCommand};
use client::warp_client;

/// `podnet warp`. `network` is the network options of the command line
/// ([`crate::cli::opts::network_args`]), for the instance of `warp up`.
pub(crate) async fn warp(mut args: WarpArgs, network: &[String]) -> Result<()> {
    // Issue 111: a bad PODNET_WARP_TCP_BURST fails before any network wait.
    podnet::warp::check_tcp_burst()?;
    podnet::warp::check_tcp_buffer()?;
    // E13 finding 8: `--lanes` goes first; the variable is checked only
    // when no flag gives the count (exit 78 on a bad value).
    if let Some(lanes) = args.lanes {
        podnet::warp::ip::set_lanes(lanes);
    }
    podnet::warp::check_lanes()?;
    // Issue 134: the congestion controller of the stack.
    if let Some(cc) = &args.cc {
        podnet::warp::ip::set_cc(podnet::warp::ip::parse_cc(cc)?);
    }
    // Issue 486 (QUIC-6): the shape of the HTTP/3 session.
    podnet::warp::h3::set_shape(args.h3_shape.as_deref()).fault(Fault::Config)?;
    // Issue 185: the renewal of the session.
    if let Some(secs) = args.session_max_age {
        podnet::warp::live::set_max_age(Some(Duration::from_secs(secs)));
    }
    if let Some(probe) = args.probe {
        podnet::warp::live::set_probe(probe.into_option());
    }
    client::validate_carrier_args(&args)?;
    run::check(&args.command)?;
    if matches!(&args.command, WarpCommand::Run { backend, .. } if backend == "netns-raw") {
        if let Err(err) = podnet_netns::raw::check_host() {
            run::no_raw(err);
        }
    }
    // Issue 145: the resolvers of the tunnel.
    let resolvers = podnet::warp::proxy::parse_resolvers(&args.resolver).fault(Fault::Usage)?;
    podnet::warp::proxy::set_resolvers(resolvers);
    // Issue 135: the split of the ClientHello of the MASQUE connection.
    if let Some(split) = podnet::warp::live::parse_split(
        args.fragment_client_hello.as_deref().unwrap_or("off"),
        args.fragment_size.as_deref(),
    )
    .fault(Fault::Config)?
    {
        podnet::warp::live::set_split(split);
    }
    // Issue 141: the name, the model and the locale of a new device.
    podnet::warp::hints::set(podnet::warp::register::DeviceHints {
        name: args.device_name.clone(),
        model: args.device_model.clone(),
        locale: args.device_locale.clone(),
    })
    .fault(Fault::Usage)?;
    // Issue 486 (QUIC-8): `warp nc` through a TUIC road, with no WARP
    // identity and no WARP session.
    if let Some(link) = &args.tuic {
        let WarpCommand::Nc {
            host,
            port,
            udp,
            idle,
            shutdown,
            via_relay,
            ..
        } = &args.command
        else {
            return Err(podnet::exit::fault(
                Fault::Usage,
                anyhow::anyhow!("--tuic goes with nc HOST PORT"),
            ));
        };
        if *via_relay {
            return Err(podnet::exit::fault(
                Fault::Usage,
                anyhow::anyhow!("--tuic and --via-relay are exclusive"),
            ));
        }
        return tuic::nc(link, host, *port, *udp, *idle, *shutdown).await;
    }
    // Issue 486 (QUIC-6): the HTTP/3 shape as a real endpoint. It uses no
    // WARP identity and no session.
    if let WarpCommand::H3 {
        listen,
        qlog,
        run_for,
    } = args.command
    {
        return h3::run(listen, qlog, run_for).await;
    }
    // These commands use the running instance of podnet warp up.
    if up::before_client(&args, network).await? {
        return Ok(());
    }
    if export::before_client(&args).await? || front::before_client(&args)? {
        return Ok(());
    }
    // These commands use a saved device and register none.
    if matches!(
        args.command,
        WarpCommand::Status { .. }
            | WarpCommand::License { .. }
            | WarpCommand::Rotate
            | WarpCommand::Delete
    ) {
        // T-911: a new device has nothing to report, rotate or delete.
        if args.ephemeral {
            return Err(podnet::exit::fault(
                Fault::Usage,
                anyhow::anyhow!(
                    "--ephemeral saves no device; status, license, rotate and delete are for a saved one"
                ),
            ));
        }
        // Issue 178: find the saved identity with no directory made, in each
        // candidate directory; a stat error is a configuration error.
        let path = match args.identity.clone() {
            Some(path) => Some(path),
            None => match podnet::state::find_existing("warp.json").fault(Fault::Config)? {
                Some(found) => {
                    args.identity = Some(found.clone());
                    Some(found)
                }
                None => podnet::state::candidates(&|k| std::env::var_os(k))
                    .and_then(|c| c.into_iter().next())
                    .map(|(_, dir)| dir.join("warp.json")),
            },
        };
        match path {
            Some(path) if podnet::state::exists(&path).fault(Fault::Config)? => {
                return match args.command {
                    WarpCommand::Delete => account::delete(&args, &path).await,
                    _ => account::saved(args, &path).await,
                };
            }
            Some(path) => return Err(podnet::warp::saved::missing(&path)),
            None => {
                return Err(podnet::exit::fault(
                    Fault::Config,
                    anyhow::anyhow!(
                        "PODNET_STATE_DIR=none keeps no WARP identity; give --identity PATH"
                    ),
                ))
            }
        }
    }
    // GitHub #1005 ask 1: the carrier's mark and device, before the first
    // socket of the carrier (the registration included).
    #[cfg(target_os = "linux")]
    if let WarpCommand::Tun { mark, bind_dev, .. } = &args.command {
        tun::carrier(*mark, bind_dev.as_deref())?;
    }
    // T-523: the listeners of warp proxy and warp forward bind before the
    // registration of a device and before the session.
    let early = front::bind_early(&args).await?;
    let (client, path) = warp_client(&args).await?;
    if let WarpCommand::Nc {
        host,
        port,
        udp,
        idle,
        shutdown,
        ..
    } = &args.command
    {
        return up::nc_session(client, host, *port, *udp, *idle, *shutdown).await;
    }
    match args.command {
        WarpCommand::Register { .. } => {
            account::print_device(&client, path.as_deref(), args.masque_endpoint);
            Ok(())
        }
        WarpCommand::Scan { .. } | WarpCommand::Exit { .. } | WarpCommand::Probe { .. } => {
            probe::run(args, client).await
        }
        WarpCommand::Proxy { .. } | WarpCommand::Forward { .. } => {
            front::run(args, client, path, early).await
        }
        WarpCommand::Tun { .. } => tun::run(args, client).await,
        WarpCommand::Run { .. } => run::run(args, client).await,
        WarpCommand::Up { .. }
        | WarpCommand::Down
        | WarpCommand::Status { .. }
        | WarpCommand::License { .. }
        | WarpCommand::Rotate
        | WarpCommand::Delete
        | WarpCommand::Export(_)
        | WarpCommand::Env { .. }
        | WarpCommand::Exec { .. }
        | WarpCommand::Shell(_)
        | WarpCommand::SshConfig { .. }
        | WarpCommand::Nc { .. }
        | WarpCommand::H3 { .. } => unreachable!("handled before this function"),
    }
}
