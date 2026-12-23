//! The run loop of the tunnel commands: start, announce, verify, wait
//! and stop.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;

use podnet::config::Config;
use podnet::exit::Fault;
use podnet::share::ShareControl;

use crate::cli::opts::Show;
use crate::cli::signals::{deadline_of, shutdown_signal, sleep_until_opt, until_stop_or};

pub(crate) async fn run_tunnel(
    config: Config,
    show: Show,
    run_for: Option<u64>,
    controls: Vec<Arc<ShareControl>>,
) -> Result<()> {
    run_tunnel_then(config, show, run_for, controls, &|_| {}).await
}

/// [`run_tunnel`], and `ready` gets the public URL before the ready
/// document (`git serve` records it for `git urls`, T-094).
pub(crate) async fn run_tunnel_then(
    config: Config,
    show: Show,
    run_for: Option<u64>,
    controls: Vec<Arc<ShareControl>>,
    ready: &(dyn Fn(Option<&str>) + Sync),
) -> Result<()> {
    let verify = config.verify;
    let (handle, _) = podnet::tunnel::start(config).await?;
    let mut unverified = None;
    announce(&handle, show)?;
    // Issue 179: --run-for also ends the verify.
    let deadline = deadline_of(run_for);
    if verify {
        if let Some(url) = handle.url() {
            // Issue 205: the 401 of --auth-user is the normal answer.
            let accepted: &[u16] = match (show.root_404, show.auth) {
                (true, true) => &[404, 401],
                (true, false) => &[404],
                (false, true) => &[401],
                (false, false) => &[],
            };
            let Some(checked) =
                until_stop_or(deadline, handle.verify_accepting(url, None, accepted)).await
            else {
                handle.shutdown().await;
                return Ok(());
            };
            let checked = match checked {
                Ok(c) => c,
                Err(err) => {
                    // The IPv6-only kit, 0005: the edge connections end
                    // cleanly, not at the exit of the process.
                    handle.shutdown().await;
                    return Err(err.into());
                }
            };
            fetched(show, Some(url), checked.dns, checked.unverified);
            unverified = checked.unverified;
        }
    }
    ready(handle.url());
    podnet::detach::ready(tunnel_doc(&handle, handle.url(), verify, unverified));
    serve_until(&handle, wait(deadline, controls)).await?;
    handle.shutdown().await;
    Ok(())
}

pub(crate) async fn run_share(
    config: Config,
    show: Show,
    run_for: Option<u64>,
    pin: Option<String>,
    path: String,
    idle_secs: u64,
) -> Result<()> {
    let verify = config.verify;
    let (handle, services) = podnet::tunnel::start(config).await?;
    let mut unverified = None;
    let deadline = deadline_of(run_for);
    let base = handle
        .url()
        .unwrap_or("https://<your-named-tunnel-hostname>")
        .to_string();
    let public = format!("{}{}", base.trim_end_matches('/'), path);
    // Issue 101: from the ready line on, a stop signal is a clean stop.
    podnet::detach::arm_stop();
    if show.json {
        println!(
            "{}",
            share_ready_doc(
                &public,
                &handle.tunnel_id().to_string(),
                handle.locations(),
                handle.leg(),
                &pin
            )
        );
    } else {
        println!();
        println!("  podnet: session  {public}");
        if let Some(pin) = &pin {
            println!("  podnet: PIN      {pin}");
            println!("  podnet: unlock   {}", super::unlock_hint(&path));
        }
        println!(
            "  podnet: edge     {} ({})",
            handle.locations().join(", "),
            handle.leg()
        );
        println!();
    }
    if show.qr {
        print!("{}", podnet::qr::render_terminal(&public)?);
    }
    if verify && handle.url().is_some() {
        let Some(check) = until_stop_or(deadline, handle.verify_url(&public, None)).await else {
            handle.shutdown().await;
            return Ok(());
        };
        let check = match check {
            Ok(c) => c,
            Err(err) => {
                handle.shutdown().await;
                return Err(err.into());
            }
        };
        fetched(show, Some(&public), check.dns, check.unverified);
        unverified = check.unverified;
    }
    let mut doc = tunnel_doc(&handle, Some(&public), verify, unverified);
    doc["pin"] = pin.clone().into();
    doc["unlock"] = super::unlock_key(pin.as_deref()).into();
    podnet::detach::ready(doc);
    let controls = services.share_controls();
    serve_until(&handle, wait_with_idle(deadline, controls, idle_secs)).await?;
    handle.shutdown().await;
    Ok(())
}

pub(crate) async fn run_demo(
    config: Config,
    show: Show,
    run_for: Option<u64>,
    exit_on_verify: bool,
) -> Result<()> {
    let (handle, _) = podnet::tunnel::start(config).await?;
    announce(&handle, show)?;
    let deadline = deadline_of(run_for);
    if exit_on_verify {
        let Some(check) =
            until_stop_or(deadline, handle.verify(Some("Hello, world! (podnet)"))).await
        else {
            handle.shutdown().await;
            return Ok(());
        };
        let check = match check {
            Ok(c) => c,
            Err(err) => {
                handle.shutdown().await;
                return Err(err.into());
            }
        };
        // No check: podnet does not know the hostname of a named tunnel, and
        // fetched nothing (T-913).
        let (dns, unverified) = check.map_or(("none", Some(NO_URL)), |c| (c.dns, c.unverified));
        if show.json {
            fetched(show, handle.url(), dns, unverified);
        } else if let Some(url) = handle.url().filter(|_| unverified.is_some()) {
            println!("  podnet: NOT PROVED   {url} (this host cannot resolve the name yet)");
        } else if unverified.is_some() {
            println!(
                "  podnet: NOT PROVED   tunnel {} (podnet does not know the hostname of a named tunnel)",
                handle.tunnel_id()
            );
        } else {
            println!(
                "  podnet: PROOF   {} -> HTTP 200 (built-in hello world)",
                handle.url().unwrap_or("")
            );
        }
        handle.shutdown().await;
        return Ok(());
    }
    let Some(check) = until_stop_or(deadline, handle.verify(Some("Hello, world! (podnet)"))).await
    else {
        handle.shutdown().await;
        return Ok(());
    };
    let unverified = match check {
        Ok(c) => c.and_then(|c| c.unverified),
        Err(err) => {
            handle.shutdown().await;
            return Err(err.into());
        }
    };
    podnet::detach::ready(tunnel_doc(&handle, handle.url(), true, unverified));
    serve_until(&handle, wait(deadline, vec![])).await?;
    handle.shutdown().await;
    Ok(())
}

/// Serve until `done`, or until each edge leg has stopped for a cause: then
/// the command fails with the cause (exit 69).
async fn serve_until(
    handle: &podnet::TunnelHandle,
    done: impl std::future::Future<Output = ()>,
) -> Result<()> {
    tokio::select! {
        _ = done => Ok(()),
        reason = handle.stopped() => Err(podnet::exit::fault(
            Fault::Unavailable,
            anyhow::anyhow!("each edge connection stopped: {reason}"),
        )),
    }
}

/// The ready document of a tunnel for --detach.
fn tunnel_doc(
    handle: &podnet::TunnelHandle,
    url: Option<&str>,
    verified: bool,
    unverified: Option<&str>,
) -> serde_json::Value {
    let forward = handle
        .forward_path()
        .map(|path| (url.and_then(|u| podnet::ws::forward_url(u, path)), path));
    let mut doc = detach_doc(
        url,
        verified,
        unverified,
        &handle.tunnel_id().to_string(),
        handle.locations(),
        handle.leg(),
        forward,
    );
    // T-244: the socket of `tunnel --inspect`.
    if let Some(path) = podnet::tunnel::inspect::served_path() {
        doc["inspect"] = path.display().to_string().into();
    }
    doc
}

/// The keys of the ready document of a tunnel (T-218: the connector profile,
/// `docs/protocol.md`, section 10). A key is added, never removed.
fn detach_doc(
    url: Option<&str>,
    verified: bool,
    unverified: Option<&str>,
    tunnel_id: &str,
    locations: &[String],
    leg: &str,
    forward: Option<(Option<String>, &str)>,
) -> serde_json::Value {
    let mut doc = serde_json::json!({
        "url": url,
        "verified": verified && url.is_some() && unverified.is_none(),
        "tunnel_id": tunnel_id,
        "locations": locations,
        "leg": leg,
    });
    if let Some(why) = unverified {
        doc["unverified"] = why.into();
    }
    // Issue 203: the endpoint for podnet connect.
    if let Some((forward, path)) = forward {
        doc["forward"] = forward.into();
        doc["forward_path"] = path.into();
    }
    doc
}

/// The ready line of `tunnel --json` (T-218: the connector profile).
fn ready_line(
    url: Option<&str>,
    tunnel_id: &str,
    locations: &[String],
    leg: &str,
    forward: Option<(Option<String>, &str)>,
) -> serde_json::Value {
    let mut doc = serde_json::json!({
        "event": "ready",
        "url": url,
        "tunnel_id": tunnel_id,
        "locations": locations,
        "leg": leg,
    });
    if let Some((forward, path)) = forward {
        doc["forward"] = forward.into();
        doc["forward_path"] = path.into();
    }
    podnet::status::stamped(doc)
}

/// The ready line of `share --json`: stamped with `schema` and `podnet` (T-203).
fn share_ready_doc(
    url: &str,
    tunnel_id: &str,
    locations: &[String],
    leg: &str,
    pin: &Option<String>,
) -> serde_json::Value {
    podnet::status::stamped(serde_json::json!({
        "event": "ready",
        "url": url,
        "tunnel_id": tunnel_id,
        "locations": locations,
        "leg": leg,
        "pin": pin,
        "unlock": super::unlock_key(pin.as_deref()),
    }))
}

/// The ready document of a listener for --detach.
pub(crate) fn listen_doc(listen: &podnet::vnet::proxy::ProxyListen) -> serde_json::Value {
    serde_json::json!({ "listen": listen.to_string() })
}

/// The cause of "unverified" when podnet has no public URL to fetch.
const NO_URL: &str = "no-url";

/// After the fetch of the public URL: one JSON line with --json.
fn fetched(show: Show, url: Option<&str>, dns: &str, unverified: Option<&str>) {
    if show.json {
        println!("{}", fetched_line(url, dns, unverified));
    }
}

/// The line of [`fetched`]. `dns` is the step of the resolver chain that
/// resolves the name (issue 94). A fetch that did not prove the URL gives
/// "unverified" with the cause, as the ready document does (T-913).
fn fetched_line(url: Option<&str>, dns: &str, unverified: Option<&str>) -> serde_json::Value {
    podnet::status::stamped(match unverified {
        Some(why) => serde_json::json!({"event": "unverified", "url": url, "unverified": why}),
        None => serde_json::json!({"event": "verified", "url": url, "dns": dns}),
    })
}

fn announce(handle: &podnet::TunnelHandle, show: Show) -> Result<()> {
    // Issue 101: from the ready line on, a stop signal is a clean stop
    // (before, only after the verify).
    podnet::detach::arm_stop();
    if show.json {
        let forward = handle.forward_path().map(|path| (handle.forward(), path));
        let doc = ready_line(
            handle.url(),
            &handle.tunnel_id().to_string(),
            handle.locations(),
            handle.leg(),
            forward,
        );
        println!("{doc}");
    } else {
        announce_text(handle);
    }
    if show.qr {
        match handle.url() {
            Some(url) => print!("{}", podnet::qr::render_terminal(url)?),
            None => tracing::warn!(
                "--qr: a named tunnel has its hostname in Cloudflare, and podnet does not know it; no QR code"
            ),
        }
    }
    Ok(())
}

fn announce_text(handle: &podnet::TunnelHandle) {
    println!();
    match handle.url() {
        Some(url) => println!("  podnet: public   {url}"),
        None => println!(
            "  podnet: tunnel   {} (named; hostname configured in Cloudflare)",
            handle.tunnel_id()
        ),
    }
    println!(
        "  podnet: edge     {} ({})",
        handle.locations().join(", "),
        handle.leg()
    );
    match (handle.forward(), handle.forward_path()) {
        (Some(url), _) => println!("  podnet: forward  {url} (podnet connect {url} -L ...)"),
        (None, Some(path)) => println!("  podnet: forward  path {path} of the hostname"),
        _ => {}
    }
    println!();
}

/// Wait for a stop signal, the deadline of `--run-for`, or a stop of a
/// share (`--stop-after`). Each end but a signal is a planned end (issue
/// 195): a supervisor does not start the instance again.
async fn wait(deadline: Option<tokio::time::Instant>, controls: Vec<Arc<ShareControl>>) {
    tokio::select! {
        _ = shutdown_signal() => {}
        _ = sleep_until_opt(deadline) => podnet::detach::planned_end(),
        _ = wait_controls(controls) => podnet::detach::planned_end(),
    }
}

/// Ready when a control has no activity for `idle_secs` (never for 0).
///
/// Issue 271: the idle clock starts at the call, when the session serves,
/// not when the session was built (before the provisioning).
pub(crate) fn idle_watch(
    controls: Vec<Arc<ShareControl>>,
    idle_secs: u64,
) -> impl std::future::Future<Output = ()> {
    for control in &controls {
        control.touch();
    }
    let idle = (idle_secs > 0).then(|| Duration::from_secs(idle_secs));
    async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if let Some(idle) = idle {
                if controls.iter().any(|c| c.idle_for() >= idle) {
                    return;
                }
            }
        }
    }
}

/// [`wait`] that also ends after `idle_secs` with no request (a planned
/// end too).
pub(crate) async fn wait_with_idle(
    deadline: Option<tokio::time::Instant>,
    controls: Vec<Arc<ShareControl>>,
    idle_secs: u64,
) {
    let watch = idle_watch(controls.clone(), idle_secs);
    tokio::select! {
        _ = shutdown_signal() => {}
        _ = sleep_until_opt(deadline) => podnet::detach::planned_end(),
        _ = wait_controls(controls) => podnet::detach::planned_end(),
        _ = watch => podnet::detach::planned_end(),
    }
}

async fn wait_controls(controls: Vec<Arc<ShareControl>>) {
    if controls.is_empty() {
        std::future::pending::<()>().await;
    }
    let mut set = tokio::task::JoinSet::new();
    for control in controls {
        set.spawn(async move { control.wait_stop().await });
    }
    let _ = set.join_next().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(doc: &serde_json::Value) -> Vec<&str> {
        let mut keys: Vec<&str> = doc
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.as_str())
            .collect();
        keys.sort();
        keys
    }

    // T-218: the keys of the ready line and of the ready document are the
    // keys of the connector profile (`docs/protocol.md`, section 10).
    #[test]
    fn the_ready_keys_are_fixed() {
        let loc = ["fra01".to_string()];
        let line = ready_line(Some("https://x/"), "id", &loc, "quic", None);
        assert_eq!(
            keys(&line),
            [
                "event",
                "leg",
                "listen",
                "listens",
                "locations",
                "podnet",
                "schema",
                "tunnel_id",
                "url"
            ]
        );
        let fwd = Some((Some("wss://x/f".to_string()), "/f"));
        let line = ready_line(Some("https://x/"), "id", &loc, "quic", fwd.clone());
        assert_eq!(
            keys(&line),
            [
                "event",
                "forward",
                "forward_path",
                "leg",
                "listen",
                "listens",
                "locations",
                "podnet",
                "schema",
                "tunnel_id",
                "url"
            ]
        );
        let doc = detach_doc(Some("https://x/"), true, None, "id", &loc, "quic", None);
        assert_eq!(
            keys(&doc),
            ["leg", "locations", "tunnel_id", "url", "verified"]
        );
        let doc = detach_doc(None, false, Some("resolution"), "id", &loc, "quic", fwd);
        assert_eq!(
            keys(&doc),
            [
                "forward",
                "forward_path",
                "leg",
                "locations",
                "tunnel_id",
                "unverified",
                "url",
                "verified"
            ]
        );
    }

    /// T-913: only a proved URL gives the event "verified".
    #[test]
    fn an_unproved_url_is_not_verified() {
        for (unverified, event) in [(None, "verified"), (Some("resolution"), "unverified")] {
            let line = fetched_line(Some("https://x/"), "none", unverified);
            assert_eq!(line["event"], event);
            assert_eq!(line["url"], "https://x/");
            assert_eq!(line["schema"], 1);
            assert_eq!(line["unverified"].as_str(), unverified);
            assert_eq!(line["dns"].as_str(), unverified.is_none().then_some("none"));
        }
    }

    #[test]
    fn share_ready_doc_is_stamped() {
        let doc = share_ready_doc("https://x/s/t/", "id", &["fra01".into()], "quic", &None);
        assert_eq!(doc["schema"], 1);
        assert!(!doc["podnet"].as_str().unwrap().is_empty());
        assert_eq!(doc["event"], "ready");
        assert_eq!(doc["url"], "https://x/s/t/");
        assert_eq!(doc["pin"], serde_json::Value::Null);
    }
}
