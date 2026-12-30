//! `podnet warp run`: a program in a pod whose traffic goes through WARP.

use std::sync::Arc;

use anyhow::{Context, Result};

use podnet::exit::{Fault, ResultExt};

use super::{WarpArgs, WarpCommand};

/// The backends of `podnet warp run`. `netns-kernel` is the name of the
/// `netns` backend with the kernel stack only.
const BACKENDS: [&str; 5] = ["auto", "netns-raw", "netns", "netns-kernel", "seccomp"];

/// The backend and the flags of `podnet warp run`, before the first
/// connection. T-915 (GitHub #1048): `netns-raw` moves raw packets, so it
/// applies no rule and makes no socket directory. A flag that it cannot
/// obey is an error: a `reject` rule with no effect lets the program reach
/// the target.
pub(crate) fn check(command: &WarpCommand) -> Result<()> {
    let WarpCommand::Run {
        backend,
        rules,
        inbound_dir,
        ..
    } = command
    else {
        return Ok(());
    };
    let why = if !BACKENDS.contains(&backend.as_str()) {
        format!(
            "--backend {backend:?} is not a backend; give one of: {}",
            BACKENDS.join(", ")
        )
    } else if backend == "netns-raw" && !rules.is_empty() {
        "--backend netns-raw applies no -r rule; use --backend auto, netns or seccomp with -r"
            .to_string()
    } else if inbound_dir.is_some() && !matches!(backend.as_str(), "auto" | "seccomp") {
        format!("--backend {backend} has no --inbound-dir; use --backend auto or seccomp with it")
    } else {
        // The pod reads the rules after the session starts: read them here
        // too.
        for rule in rules {
            podnet_netns::rules::Rule::parse(rule)
                .with_context(|| format!("warp run: -r {rule}"))
                .fault(Fault::Usage)?;
        }
        return Ok(());
    };
    Err(podnet::exit::fault(
        Fault::Usage,
        anyhow::anyhow!("warp run: {why}"),
    ))
}

pub(crate) fn no_raw(err: anyhow::Error) -> ! {
    eprintln!("podnet: warp run: netns-raw setup failed ({err:#}). Use --backend seccomp or run podnet pod doctor.");
    std::process::exit(podnet::exit::NO_BACKEND)
}

/// Whether `warp run` takes the raw backend. `auto` takes it when this host
/// can make the namespace, and when no flag needs the pod with a proxy
/// ([`check`]).
pub(crate) fn takes_raw(
    backend: &str,
    rules: &[String],
    inbound_dir: Option<&std::path::Path>,
    available: impl FnOnce() -> bool,
) -> bool {
    backend == "netns-raw"
        || (backend == "auto" && rules.is_empty() && inbound_dir.is_none() && available())
}

/// `podnet warp run`.
pub(crate) async fn run(args: WarpArgs, client: podnet::warp::WarpClient) -> Result<()> {
    match args.command {
        WarpCommand::Run {
            backend,
            rules,
            keep_proxy_env,
            inbound_dir,
            program,
        } => {
            // netns-raw (issue 79): the TUN of a namespace goes to WARP as
            // raw packets: TCP, UDP, ICMP and IPv6 with no root.
            if takes_raw(
                &backend,
                &rules,
                inbound_dir.as_deref(),
                podnet_netns::raw::available,
            ) {
                let ran = warp_run_raw(&client, &program, keep_proxy_env, backend == "auto").await;
                if ran.is_err() {
                    // T-906: a stop ended the start: no other pod starts.
                    podnet_netns::end_if_stopped();
                }
                match ran {
                    Ok(code) => std::process::exit(code),
                    // Issue 251: the program cannot run. The proxy pod
                    // cannot run it either: exit 3, as the netns backend.
                    Err(err) if err.downcast_ref::<podnet_netns::raw::ExecError>().is_some() => {
                        eprintln!("podnet: warp run: {err:#}");
                        std::process::exit(podnet::exit::NO_BACKEND);
                    }
                    Err(err) if backend == "auto" => {
                        tracing::info!(error = %format!("{err:#}"), "the netns-raw backend cannot run here; the pod with a proxy runs");
                    }
                    Err(err) => return Err(podnet::exit::fault(Fault::Unavailable, err)),
                }
            }
            // T-545: a random name; a pid is not unique across PID namespaces.
            let socket = podnet_core::state::temp::random_path(
                &std::env::temp_dir(),
                "podnet-warp-",
                ".sock",
            );
            let pool = Arc::new(client)
                .connect_pool_default()
                .await
                .fault(Fault::Unavailable)?;
            let proxy = podnet::warp::proxy::serve_pool(
                pool,
                podnet::vnet::proxy::ProxyListen::Unix(socket.clone()),
            )
            .await?;
            let mut argv = vec![
                "--backend".to_string(),
                backend.clone(),
                "-x".to_string(),
                format!("socks5://unix:{}", socket.display()),
            ];
            if backend == "auto" {
                argv.push("--prefer-udp".to_string());
            }
            for rule in rules {
                argv.push("-r".to_string());
                argv.push(rule);
            }
            if keep_proxy_env {
                argv.push("--keep-proxy-env".to_string());
            }
            if let Some(dir) = inbound_dir {
                argv.push("--inbound-dir".to_string());
                argv.push(dir.display().to_string());
            }
            argv.push("--".to_string());
            argv.extend(program);
            stops_go_to_the_program();
            // podnet-netns makes its own runtime, so run it on a plain thread.
            let (done_tx, done_rx) = tokio::sync::oneshot::channel();
            std::thread::spawn(move || {
                let _ = done_tx.send(podnet_netns::main_with_args(&argv));
            });
            let code = done_rx.await.unwrap_or(1);
            proxy.abort();
            let _ = std::fs::remove_file(&socket);
            std::process::exit(code);
        }
        _ => unreachable!("warp() gives this function its commands only"),
    }
}

/// T-906 (GitHub #1043): from now on a stop signal goes to the program of
/// the pod, and this process waits for its end. When the relay cannot start,
/// a stop signal ends this process, as before.
fn stops_go_to_the_program() {
    if let Err(err) = podnet_netns::take_stops() {
        tracing::warn!("a stop signal does not reach the program ({err})");
    }
}

/// `podnet warp run --backend netns-raw`: the program in a raw pod whose TUN
/// packets go through WARP; a session that ends is opened again. Gives the
/// exit code of the program.
async fn warp_run_raw(
    client: &podnet::warp::WarpClient,
    program: &[String],
    keep_proxy_env: bool,
    auto: bool,
) -> Result<i32> {
    let v4 = client
        .device()
        .ipv4()
        .context("the device has no IPv4 address")?;
    let mut session = Some(client.connect_raw().await?);
    stops_go_to_the_program();
    let options = podnet_netns::raw::RawOptions {
        program: program.to_vec(),
        keep_proxy_env,
        v4,
        v6: client.device().ipv6(),
        mtu: podnet::warp::ip::TUNNEL_MTU,
        nameserver: podnet::warp::route::nameservers_of_service()[0],
    };
    // The program starts after the set-up of the TUN: when that fails, no
    // program runs, and `auto` can start it in the next backend.
    let pod = podnet_netns::raw::spawn_with(&options, |tun| {
        // A test hook: the set-up fails. A release build does not have it.
        #[cfg(debug_assertions)]
        anyhow::ensure!(
            !std::env::var_os("PODNET_TEST_TUN_FAILS").is_some_and(|v| !v.is_empty()),
            "PODNET_TEST_TUN_FAILS is set"
        );
        Ok(podnet::warp::tun::Tun::from_fd(tun, "eth0")?)
    })
    .inspect_err(|_| podnet_netns::end_if_stopped());
    let pod = match pod {
        Err(err) if !auto && err.downcast_ref::<podnet_netns::raw::ExecError>().is_none() => {
            no_raw(err)
        }
        result => result?,
    };
    let (pid, tun) = (pod.pid, pod.tun);
    tracing::info!(pid, "the program runs in a raw pod (netns-raw)");
    let carry = async {
        // The waits of pod_core::backoff (1 s to 30 s, with jitter; T-473).
        let mut retry = 0u32;
        loop {
            let current = match session.take() {
                Some(s) => s,
                None => match client.connect_raw().await {
                    Ok(s) => {
                        tracing::info!("a new WARP session is open");
                        retry = 0;
                        s
                    }
                    Err(err) => {
                        retry += 1;
                        let delay = pod_core::backoff::backoff(retry);
                        tracing::warn!(error = %format!("{err:#}"), next_try_ms = delay.as_millis() as u64, "a new WARP session failed");
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                },
            };
            if let Err(err) = podnet::warp::tun::run(&tun, current).await {
                tracing::warn!(error = %format!("{err:#}"), "the WARP session ended; opening a new one");
            }
        }
    };
    let exited = async {
        loop {
            if let Some(code) = podnet_netns::raw::try_wait(pid) {
                return code;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        code = exited => Ok(code),
        _ = carry => unreachable!("the loop does not end"),
    }
}
