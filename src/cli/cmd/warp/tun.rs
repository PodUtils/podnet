//! `podnet warp tun`: a TUN device whose packets go through WARP.

#[cfg(target_os = "linux")]
use anyhow::Context;
use anyhow::Result;

#[cfg(target_os = "linux")]
use podnet::exit::{Fault, ResultExt};

use super::{WarpArgs, WarpCommand};
#[cfg(target_os = "linux")]
use crate::cli::signals::shutdown_signal;
#[cfg(target_os = "linux")]
use podnet::warp::tun::firewall::Firewall;

pub(super) fn interface_name(name: &str) -> std::result::Result<String, String> {
    if matches!(name, "" | "." | "..")
        || name.len() > pod_core::sockmark::MAX_DEVICE
        || name
            .bytes()
            .any(|b| matches!(b, 0 | b'/' | b':') || b.is_ascii_whitespace())
    {
        return Err("give a Linux device name of 1 to 15 bytes without spaces, / or :".into());
    }
    Ok(name.to_owned())
}

/// The carrier mark and device of the process (`--mark`, `--bind-dev`;
/// GitHub #1005 ask 1): each socket of the carrier takes them
/// (`pod_core::sockmark`). A name of the system resolver (getaddrinfo) does
/// not: a local stub resolver (127.0.0.53) keeps it on the host.
#[cfg(target_os = "linux")]
pub(crate) fn carrier(mark: Option<u32>, dev: Option<&str>) -> Result<()> {
    if let Some(mark) = mark {
        pod_core::sockmark::set(mark)
            .context("--mark")
            .fault(Fault::Usage)?;
        println!("podnet: carrier  fwmark {mark} on each socket of the carrier");
    }
    if let Some(dev) = dev {
        pod_core::sockmark::set_device(dev)
            .context("--bind-dev")
            .fault(Fault::Usage)?;
        let name = std::ffi::CString::new(dev).fault(Fault::Usage)?;
        // SAFETY: name is a live C string.
        if unsafe { libc::if_nametoindex(name.as_ptr()) } == 0 {
            return Err(podnet::exit::fault_whole(
                Fault::Usage,
                anyhow::anyhow!(
                    "--bind-dev {dev}: {}. Give a device in this network namespace.",
                    std::io::Error::last_os_error()
                ),
            ));
        }
        println!("podnet: carrier  use {dev} for IP sockets");
    }
    Ok(())
}

/// Write the count of the refused packets to the record of the instance, and
/// to the log: the first at once, then one line in five minutes at most.
#[cfg(target_os = "linux")]
async fn tell_refused(firewall: &Firewall) {
    const LOOK: std::time::Duration = std::time::Duration::from_secs(5);
    const LOG: std::time::Duration = std::time::Duration::from_secs(300);
    let (mut told, mut logged) = (firewall.refused(), None::<tokio::time::Instant>);
    let mut in_log = told;
    loop {
        tokio::time::sleep(LOOK).await;
        let now = firewall.refused();
        if now != told {
            told = now;
            podnet::detach::update_record(|record| {
                if let Some(doc) = record.ready.as_mut() {
                    doc["refused"] = now.inbound().into();
                    doc["refused_by"] = now.by_kind().into();
                }
            });
        }
        let (full, last) = now.news(&in_log);
        if (full.is_none() && last.is_none()) || logged.is_some_and(|at| at.elapsed() < LOG) {
            continue;
        }
        (in_log, logged) = (now, Some(tokio::time::Instant::now()));
        if let Some(packets) = full {
            tracing::warn!(
                packets,
                "the table of flows is full of open connections: new flows of this host were dropped"
            );
        }
        if let Some((rule, source)) = last {
            tracing::info!(refused = now.inbound(), last = %rule, %source, "new inbound flows were refused (--allow-in opens a port)");
        }
    }
}

/// `podnet warp tun`.
pub(crate) async fn run(args: WarpArgs, client: podnet::warp::WarpClient) -> Result<()> {
    match args.command {
        #[cfg(target_os = "linux")]
        WarpCommand::Tun {
            interface: name,
            default_route,
            keep_rp_filter,
            allow_in,
            ..
        } => {
            podnet::warp::tun::rp_filter::set_keep(keep_rp_filter);
            let address = client
                .device()
                .ipv4()
                .context("the device has no IPv4 address")
                .fault(Fault::Unavailable)?;
            // Issue 102: a TUN that cannot be made, or a session that
            // cannot open, is an unavailable path (69), as for warp up --tun.
            let tun =
                podnet::warp::tun::Tun::create(&name, address, 1280).fault(Fault::Unavailable)?;
            let session = client.connect_raw().await.fault(Fault::Unavailable)?;
            // The IPv6-only kit, 0001: the front door of the session, not
            // the first address of the device record.
            let endpoint = client
                .endpoint_in_use()
                .map(|e| e.ip().to_string())
                .unwrap_or_default();
            println!("podnet: tun      {} {address}/32 mtu 1280", tun.name);
            if let Some(v6) = client.device().ipv6() {
                match tun.add_ipv6(v6) {
                    Ok(()) => println!("podnet: tun      {} {v6}/128", tun.name),
                    Err(err) => {
                        tracing::warn!(error = %format!("{err:#}"), "the TUN has no IPv6 address")
                    }
                }
            }
            let ipv6 = client.device().ipv6().map(std::net::IpAddr::V6);
            let own = [Some(address.into()), ipv6].into_iter().flatten().collect();
            let firewall = std::sync::Arc::new(Firewall::new(allow_in, own));
            println!("podnet: inbound  {}", firewall.line());
            println!(
                "podnet: masque   {endpoint} (do not route this address into {})",
                tun.name
            );
            println!(
                "  ip route add 1.1.1.1/32 dev {}        # one destination",
                tun.name
            );
            println!(
                "  ip route add 0.0.0.0/1 dev {0}; ip route add 128.0.0.0/1 dev {0}",
                tun.name
            );
            let host_prefix = if endpoint.contains(':') {
                "-6 route add {}/128"
            } else {
                "route add {}/32"
            };
            println!(
                "  ip {} via <your gateway>   # keep the session outside",
                host_prefix.replace("{}", &endpoint)
            );
            // --default-route (issue 77): the addresses of the MASQUE
            // connection stay outside the tunnel.
            let routes = if default_route {
                let door = args.masque_endpoint.as_ref();
                let (required, optional) =
                    podnet::warp::tun::outside::addresses(&client, door, !args.no_relay).await;
                let routes = podnet::warp::route::Routes::setup(
                    &tun.name,
                    required,
                    optional,
                    client.device().ipv6().is_some(),
                )
                .fault(Fault::Unavailable)?;
                let outside = routes
                    .exempted()
                    .iter()
                    .map(|ip| ip.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                println!(
                    "podnet: routes   the default routes go to {}; outside: {}",
                    tun.name,
                    if outside.is_empty() {
                        "none needed (the MASQUE connection goes through loopback or a connected subnet)".to_string()
                    } else {
                        outside
                    }
                );
                match routes.no_names() {
                    // On stderr: `warp up --tun` shows it too.
                    Some(why) => eprintln!("podnet: dns      {why}"),
                    None => println!("podnet: dns      {}", routes.resolver()),
                }
                Some(std::sync::Mutex::new(routes))
            } else {
                None
            };
            let dns = routes.as_ref().map(|routes| {
                let routes = routes.lock().unwrap_or_else(|e| e.into_inner());
                routes.resolver()
            });
            podnet::detach::ready(serde_json::json!({
                "tun": tun.name,
                "address": address.to_string(),
                "default_route": default_route,
                "dns": dns,
                "allow_in": firewall.rules(),
                "refused": 0,
                "refused_by": {},
                "rp_filter": podnet::warp::tun::rp_filter::apply(&tun.name),
            }));
            // The TUN stays; a session that ends is opened again (issue 75).
            let keep = podnet::warp::tun::keep::keep(
                &tun,
                session,
                || client.connect_raw(),
                routes.as_ref(),
                &firewall,
            );
            tokio::select! {
                _ = keep => {}
                _ = tell_refused(&firewall) => {}
                _ = shutdown_signal() => {}
            }
            // Dropped: the routes and the resolver are put back.
            drop(routes);
        }
        #[cfg(not(target_os = "linux"))]
        WarpCommand::Tun { .. } => anyhow::bail!("podnet warp tun is available on Linux only"),
        _ => unreachable!("warp() gives this function its commands only"),
    }
    Ok(())
}
