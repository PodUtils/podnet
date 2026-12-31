//! `podnet route` (T-100): the router of a config file (`podnet::router`).

use anyhow::{Context as _, Result};
use clap::Args;
use podnet::exit::{Fault, ResultExt};
use podnet::router::life::fail::{reason, Stage, StartFailure};
use podnet_netns::listen::ProxyListen;

use crate::cli::opts::DetachArgs;
use crate::cli::signals::sleep_or_signal;

mod alive;
pub(crate) use alive::supervisor;
mod check;

use check::{check_target, print_faults, print_layers};

#[derive(Args, Debug)]
#[command(group = clap::ArgGroup::new("change").args(["alive", "select", "rotate", "reconnect", "interval", "add_door", "remove_door", "add_network", "remove_network", "add_guest", "remove_guest"]))]
#[command(group = clap::ArgGroup::new("guest_scope").args(["to", "alive"]))]
pub(crate) struct RouteArgs {
    /// The config file of the router: networks, groups, health, doors and
    /// guest wires (YAML, or a JSON object; docs/router.md names the keys). A kernel router
    /// needs CAP_NET_ADMIN. Run one kernel router per network namespace.
    #[arg(long, value_name = "FILE", required_unless_present_any = ["status", "control"])]
    pub(crate) config: Option<std::path::PathBuf>,
    /// Print the state of a running router: each group and member (health,
    /// round-trip time, flows), from its control socket (the key `control`
    /// of its file). Exit 69 when no router answers
    #[arg(long, value_name = "unix:/PATH", conflicts_with_all = ["config", "check"])]
    pub(crate) status: Option<String>,
    /// With --status or a control flag: print the JSON document. With
    /// --detach it changes nothing: the start prints the JSON document
    #[arg(long)]
    pub(crate) json: bool,
    /// With --status: print the metrics rows of the router (one for each
    /// member: health, round-trip time, flows, bytes; the text format of
    /// Prometheus) in place of the state
    #[arg(long, requires = "status", conflicts_with = "json")]
    pub(crate) metrics: bool,
    /// Check or change a running router through its control socket (the key `control`
    /// of its file; mode 0600, the same user or root). Give one of --alive, --select,
    /// --rotate, --reconnect, --interval, --add-door, --remove-door,
    /// --add-network, --remove-network, --add-guest and --remove-guest.
    /// Exit 69 when no router answers,
    /// 64 when it refuses the request, 75 when a rotate came too soon
    #[arg(long, value_name = "unix:/PATH", conflicts_with_all = ["config", "check", "status"])]
    pub(crate) control: Option<String>,
    /// Check each local router task within two seconds. Exit 69 if a part or
    /// the control socket does not answer. Use --guest NAME for one guest
    #[arg(long, requires = "control")]
    pub(crate) alive: bool,
    /// With --control: pin a group to one member, GROUP=MEMBER; GROUP=auto
    /// gives the choice back to the policy. A pinned member that is down
    /// refuses the flows (no direct way)
    #[arg(long, value_name = "GROUP=MEMBER", requires = "control", conflicts_with_all = ["rotate", "reconnect", "interval"])]
    pub(crate) select: Option<String>,
    /// With --control: make a new identity of the network MEMBER, make the
    /// new link before the old one ends, and keep its state directory (the
    /// key `state_dir`). One rotate for each minute and network
    #[arg(long, value_name = "MEMBER", requires = "control", conflicts_with_all = ["select", "reconnect", "interval"])]
    pub(crate) rotate: Option<String>,
    /// With --control: make a new link of the network MEMBER with the same
    /// identity, make before break
    #[arg(long, value_name = "MEMBER", requires = "control", conflicts_with_all = ["select", "rotate", "interval"])]
    pub(crate) reconnect: Option<String>,
    /// With --control: the seconds between two probes (1 to 86400). The
    /// router needs a health section or the auto probe of a group
    #[arg(long, value_name = "SECONDS", requires = "control", conflicts_with_all = ["select", "rotate", "reconnect"])]
    pub(crate) interval: Option<u64>,
    /// With --control: add a door while the router runs. DOOR holds its keys as
    /// YAML (listen, via, user_rules, rules, allow_shadowed_rules, dns,
    /// dns_upstream, dial_timeout, rate, quota, period, on_exhaust) or as a
    /// JSON object. The door listens at once. Exit 64 when the router refuses it
    #[arg(long, value_name = "DOOR", requires = "control")]
    pub(crate) add_door: Option<String>,
    /// With --control: stop the door that listens on LISTEN (as the file
    /// writes it). Its open flows end at their own end; the other doors are
    /// not cut
    #[arg(long, value_name = "LISTEN", requires = "control")]
    pub(crate) remove_door: Option<String>,
    /// With --control: add a network, NAME=SPEC (a spec of docs/egress.md).
    /// A door can name it in `via` at once
    #[arg(long, value_name = "NAME=SPEC", requires = "control")]
    pub(crate) add_network: Option<String>,
    /// With --control: remove a network. Exit 64 when a door, a guest or a
    /// group uses it
    #[arg(long, value_name = "NAME", requires = "control")]
    pub(crate) remove_network: Option<String>,
    /// With --control: add a guest wire while the router runs. GUEST holds
    /// the keys of a guest of the file as YAML (wire, net, via, name, rules,
    /// user_rules, tailscale, ...) or as a JSON object. The wire opens at once; the other guests
    /// are not cut. Exit 64 when the router refuses it
    #[arg(long, value_name = "GUEST", requires = "control")]
    pub(crate) add_guest: Option<String>,
    /// With --add-guest: a pinhole of the guest to a unix socket of the
    /// host, NAME:PORT=unix:/PATH (the key host_gateway). Only NAME:PORT, and
    /// the address of the router at PORT, go to that socket. Repeat the flag
    /// for more pinholes
    #[arg(long, value_name = "NAME:PORT=unix:/PATH", requires = "add_guest")]
    pub(crate) host_gateway: Vec<String>,
    /// With --control: stop the guest GUEST: a wire (unix:/PATH, tun:NAME or
    /// veth:NAME) or the name of a guest. Its flows end; the other guests
    /// are not cut
    #[arg(long, value_name = "GUEST", requires = "control")]
    pub(crate) remove_guest: Option<String>,
    /// Read the file and bring up nothing: exit 0 when it is valid, 78 with
    /// the key that is wrong (each network spec is parsed, with no dial).
    /// In kernel mode, give an IPv4 address or a name in health.target.
    /// Only the start looks up the name.
    /// For each tailscale:/PATH network, print the login state of
    /// tailscaled (one read of its socket).
    #[arg(long)]
    pub(crate) check: bool,
    /// The checks of --check, then a trial of each endpoint with no start:
    /// bind each published listener, each TCP door and each DNS door
    /// together, read each unix path with no connect, and release each one.
    /// A missing path or a stale socket is free. Each doubt is busy.
    /// Exit 0 when each is free now, 69 with each busy endpoint. It starts
    /// no network and writes no file
    #[arg(long, conflicts_with_all = ["status", "control", "to", "export"])]
    pub(crate) check_bind: bool,
    /// Write the ready document to FILE when the router is ready (mode
    /// 0600, one rename): its pid and its start, the digest of the program,
    /// each guest with its peer and its bound listeners, each network. The
    /// router writes it again at each change, and removes it at a clean
    /// stop while it is the file that the router wrote. The start fails
    /// with exit 78 for a path that is not a regular file of this user with
    /// one name. It also fails with exit 78 for the config file and for a
    /// path in the run or state directory. A file that cannot be written
    /// fails the start with exit 69
    #[arg(long, value_name = "FILE", conflicts_with_all = ["status", "control", "check", "export"])]
    pub(crate) ready_file: Option<std::path::PathBuf>,
    /// The longest time of the start, from the end of the check of the file
    /// to the ready signals: a start not done then undoes each step and
    /// exits 75, with the step that waited. A network whose WARP side shows
    /// another key than the pinned one is tried again until then, and exits
    /// 69 (with no limit given: for 60 s). Default: no limit
    #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..=86400))]
    pub(crate) start_timeout: Option<u64>,
    /// Print the kernel section of the file in another form, and run
    /// nothing. mwan-json: the JSON file of the mwan director (wans and
    /// clients). Exit 78 when the file has no kernel section
    #[arg(long, value_name = "FORMAT", value_parser = ["mwan-json"], conflicts_with_all = ["check", "status"])]
    pub(crate) export: Option<String>,
    /// With --check: a dry run for the target HOST:PORT. Print the rule, the
    /// network or the group, and the member of each door and each guest, with
    /// no dial. The last column is the layer of the rules that decided. Exit 1
    /// when a door refuses the target or its group has no member up
    #[arg(long, value_name = "HOST:PORT", requires = "check")]
    pub(crate) to: Option<String>,
    /// With --to: only the door at this position of the file (from 0)
    #[arg(long, value_name = "INDEX", requires = "to")]
    pub(crate) door: Option<usize>,
    /// With --alive, check the guest with this name. With --to, check the
    /// guest at this position in the file (from 0)
    #[arg(
        long,
        value_name = "NAME_OR_INDEX",
        requires = "guest_scope",
        conflicts_with = "door"
    )]
    pub(crate) guest: Option<String>,
    /// Stop this many seconds after the start (a start not done then exits 124).
    #[arg(long, value_name = "SECONDS")]
    pub(crate) run_for: Option<u64>,
    #[command(flatten)]
    pub(crate) detach: DetachArgs,
}

/// Run the router until a signal or --run-for.
pub(crate) async fn route(args: RouteArgs) -> Result<()> {
    std::sync::LazyLock::force(&START);
    let guest_index = match args.guest.as_deref() {
        Some(value) if args.to.is_some() => Some(
            value
                .parse::<usize>()
                .context("--guest: give a guest index")
                .fault(Fault::Usage)?,
        ),
        _ => None,
    };
    if args.metrics && args.status.is_none() {
        return Err(anyhow::anyhow!("--metrics needs --status unix:/PATH")).fault(Fault::Usage);
    }
    if let Some(control) = &args.status {
        return print_status(control, args.json, args.metrics).await;
    }
    if let Some(control) = &args.control {
        return control_write(control, &args).await;
    }
    // GitHub #642: with --detach the start prints the JSON document anyway.
    if args.json && !args.detach.detach {
        return Err(anyhow::anyhow!(
            "--json needs --status, --control or --detach (the detached document is JSON)"
        ))
        .fault(Fault::Usage);
    }
    let Some(path) = &args.config else {
        return Err(anyhow::anyhow!("give --config FILE")).fault(Fault::Usage);
    };
    // A start gives one line for each failure (P3); the checks keep
    // their lines.
    let starting = !(args.check || args.check_bind || args.export.is_some() || args.to.is_some());
    // The specs of the file, to hide in a line, also when the file does not
    // load (E21 finding 9). An invalid document gives no spec: its line
    // gives only the place of the fault, not the text of the parser (E28
    // finding 9).
    // The file is read once (a FIFO or a file that changes gives one text):
    // the specs to hide and the config come from the same bytes.
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string());
    let raw_specs = match &text {
        Ok(text) => raw_specs(text),
        Err(_) => Some(Vec::new()),
    };
    let json_file = text.as_ref().is_ok_and(|s| {
        s.trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('{')
    });
    let config_fault = |e: anyhow::Error| -> anyhow::Error {
        let text = format!("{e:#}");
        let detail = match &raw_specs {
            Some(_) => text.clone(),
            None if json_file => match e.downcast_ref::<serde_json::Error>() {
                Some(err) => format!(
                    "the file is not valid JSON (line {} column {})",
                    err.line(),
                    err.column()
                ),
                None => "the file is not valid JSON".into(),
            },
            None => syntax_fault(&e.root_cause().to_string(), "YAML"),
        };
        match starting {
            true => StartFailure::new(
                Stage::Config,
                format!("file:{}", path.display()),
                match text.contains("not included in this build") {
                    true => reason::UNSUPPORTED,
                    false => reason::INVALID,
                },
                podnet::exit::CONFIG,
                &detail,
                raw_specs.as_deref().unwrap_or_default(),
            )
            .into_error(),
            false => podnet::exit::fault(Fault::Config, e),
        }
    };
    // GitHub #747: a file that cannot be read or used is a configuration
    // fault (78), as in each command with --config.
    let config = text
        .and_then(|text| podnet::router::parse(&text).with_context(|| path.display().to_string()))
        .map_err(config_fault)?;
    if args.export.is_some() {
        let Some(section) = &config.kernel else {
            return Err(anyhow::anyhow!(
                "--export mwan-json: the file has no kernel section"
            ))
            .fault(Fault::Config);
        };
        let plan = podnet::router::kernel::Plan::new(section).fault(Fault::Config)?;
        let target = config.health.as_ref().map(|h| h.target.as_str());
        println!("{:#}", plan.mwan_json(target));
        return Ok(());
    }
    // GitHub #832, #833: build the router of the file with no dial, before
    // --check answers and before the start. A spec, a group, a door or a
    // guest that the start refuses (also a feature that this build does not
    // hold) is a configuration fault (78), with its key.
    let hidden: Vec<String> = config.networks.values().cloned().collect();
    let dry = podnet::router::Router::plan(&config).map_err(|e| match starting {
        true => config_fault(anyhow::anyhow!(podnet::router::life::fail::clean(
            &format!("{e:#}"),
            &hidden
        ))),
        false => config_fault(e),
    })?;
    if let Some(to) = &args.to {
        print_faults(&dry);
        return check_target(&dry, to, args.door, guest_index);
    }
    if args.check || args.check_bind {
        println!(
            "podnet: route  {}: {} networks, {} groups, {} doors",
            path.display(),
            config.networks.len(),
            config.groups.len(),
            config.doors.len()
        );
        for (i, guest) in config.guests.iter().enumerate() {
            println!(
                "podnet: route  guest {i}: wire {} net {} via {}",
                guest.wire, guest.net, guest.via
            );
        }
        print_layers(&dry);
        for (name, fallback) in &config.optional {
            println!("podnet: route  network {name}: optional, fallback {fallback}");
        }
        if let Some(kernel) = &config.kernel {
            println!("podnet: route  kernel: {} WANs", kernel.wans.len());
            check_kernel_order(kernel);
        }
        // T-115: the login state of each tailnet network.
        for row in podnet::networks::tailscale_rows(&config.networks).await {
            println!("podnet: route  tailnet {row}");
        }
        if args.check_bind {
            return check_bind(&config, args.ready_file.as_deref(), path);
        }
        return Ok(());
    }
    drop(dry);
    // P8: the binary reads the variable; the router gets the address.
    let notify = std::env::var("NOTIFY_SOCKET")
        .ok()
        .and_then(|v| podnet::router::life::notify::Notify::parse(&v));
    // P4: the deadline of --start-timeout starts here, after the file is
    // read and checked (E28 finding 6); the stop request of the signals
    // covers the whole start.
    let start_timeout = args.start_timeout.map(std::time::Duration::from_secs);
    // A test hook: the writer of the ready file waits this long after the
    // commit point, before its rename (a write that does not end).
    let stall = std::env::var("PODNET_TEST_READY_STALL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    let cancel = crate::cli::signals::stop_request();
    if podnet::router::life::watchdog::stop_received() {
        return Ok(());
    }
    let opts = podnet::router::life::start::Options {
        config: Some(path.clone()),
        replace: args.detach.replace,
        ready_file: args.ready_file.clone(),
        start_timeout,
        deadline: None,
        cancel: Some(cancel),
        started: podnet::trust::unix_secs(*START),
        notify,
        watchdog: true,
        after_commit: stall.map(|ms| {
            std::sync::Arc::new(move |_: &podnet::router::Router| {
                std::thread::sleep(std::time::Duration::from_millis(ms))
            }) as std::sync::Arc<dyn Fn(&podnet::router::Router) + Send + Sync>
        }),
        ..Default::default()
    };
    let started =
        podnet::router::life::start::start(&config, opts, podnet::router::control::registry())
            .await;
    let mut running = match started {
        Ok(running) => running,
        // A stop signal before the commit: a clean stop.
        Err(f) if f.reason == reason::STOPPED => return Ok(()),
        Err(f) => return Err(f.into_error()),
    };
    let ended = running.wait(sleep_or_signal(args.run_for)).await;
    running.stop().await;
    ended
}

/// The time of the start of the command.
static START: std::sync::LazyLock<std::time::SystemTime> =
    std::sync::LazyLock::new(std::time::SystemTime::now);

/// The network specs of the text of the file, read with no check:
/// the words to hide in the line of a file that does not load. `None` for
/// an invalid document: it can hold a secret at any place.
fn raw_specs(text: &str) -> Option<Vec<String>> {
    let doc = podnet::router::config_value(text).ok()?;
    Some(
        doc["networks"]
            .as_object()
            .map(|m| {
                m.values()
                    .filter_map(|v| v.as_str())
                    .flat_map(secret_parts)
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// The parts of a network spec to hide in a line: the user part, the query
/// and the fragment of each URL in it, and the socket path of `tailscale:`.
/// The rest of the spec stays, so that a line about a bad spec names it
/// (T-698). `report::mask` also hides the secret pairs of a line.
fn secret_parts(spec: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in spec.split(|c: char| c == '>' || c == ',' || c.is_whitespace()) {
        if let Some(path) = part.strip_prefix("tailscale:") {
            out.push(path.to_string());
            continue;
        }
        let Some(at) = part.find("://") else { continue };
        let after = &part[at + 3..];
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        if let Some(user) = after[..end].rfind('@') {
            out.push(after[..user].to_string());
        }
        if let Some(query) = after.find(['?', '#']) {
            out.push(after[query + 1..].to_string());
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

/// The text of a file that is not YAML: only the place of the fault
/// (`line N column M`), never a part of the file.
fn syntax_fault(text: &str, format: &str) -> String {
    let number_after = |word: &str| -> Option<String> {
        let at = text.find(word)? + word.len();
        let digits: String = text[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        (!digits.is_empty()).then_some(digits)
    };
    match (number_after("line "), number_after("column ")) {
        (Some(l), Some(c)) => format!("the file is not valid {format} (line {l} column {c})"),
        (Some(l), None) => format!("the file is not valid {format} (line {l})"),
        _ => format!("the file is not valid {format}"),
    }
}

/// `route --check-bind` (P9): one line for each endpoint; exit 69 when
/// one is busy.
fn check_bind(
    config: &podnet::router::Config,
    ready: Option<&std::path::Path>,
    file: &std::path::Path,
) -> Result<()> {
    let rows = podnet::router::life::check::check_bind(config, ready, Some(file));
    let mut busy = 0;
    for row in &rows {
        match &row.busy {
            None => println!(
                "podnet: route  check-bind {} {}: free",
                row.stage.word(),
                row.endpoint
            ),
            Some(why) => {
                busy += 1;
                println!(
                    "podnet: route  check-bind {} {}: busy: {why}",
                    row.stage.word(),
                    row.endpoint
                );
            }
        }
    }
    match busy {
        0 => Ok(()),
        n => Err(anyhow::anyhow!(
            "--check-bind: {n} of {} endpoints are busy",
            rows.len()
        ))
        .fault(Fault::Unavailable),
    }
}

/// `route --control unix:/PATH --select|--rotate|--reconnect|--interval`
/// (T-180): one write to a running router, then its new state.
async fn control_write(control: &str, args: &RouteArgs) -> Result<()> {
    use serde_json::json;
    let Ok(ProxyListen::Unix(path)) = ProxyListen::parse(control) else {
        return Err(anyhow::anyhow!("--control {control:?}: give unix:/PATH")).fault(Fault::Usage);
    };
    if args.alive {
        return alive::run(&path, args.guest.as_deref(), args.json).await;
    }
    let (method, route, body) = if let Some(spec) = &args.select {
        let Some((group, member)) = spec
            .split_once('=')
            .filter(|(g, m)| !g.is_empty() && !m.is_empty())
        else {
            return Err(anyhow::anyhow!(
                "--select {spec:?}: give GROUP=MEMBER or GROUP=auto"
            ))
            .fault(Fault::Usage);
        };
        (
            "POST",
            "/route/select",
            json!({"group": group, "member": member}),
        )
    } else if let Some(member) = &args.rotate {
        ("POST", "/route/rotate", json!({"member": member}))
    } else if let Some(member) = &args.reconnect {
        ("POST", "/route/reconnect", json!({"member": member}))
    } else if let Some(seconds) = args.interval {
        ("PATCH", "/route/interval", json!({"seconds": seconds}))
    } else if let Some(door) = &args.add_door {
        ("POST", "/route/add-door", keys("--add-door", door)?)
    } else if let Some(listen) = &args.remove_door {
        ("POST", "/route/remove-door", json!({"listen": listen}))
    } else if let Some(spec) = &args.add_network {
        let Some((name, spec)) = spec
            .split_once('=')
            .filter(|(n, s)| !n.is_empty() && !s.is_empty())
        else {
            return Err(anyhow::anyhow!("--add-network {spec:?}: give NAME=SPEC"))
                .fault(Fault::Usage);
        };
        (
            "POST",
            "/route/add-network",
            json!({"name": name, "spec": spec}),
        )
    } else if let Some(name) = &args.remove_network {
        ("POST", "/route/remove-network", json!({"name": name}))
    } else if let Some(guest) = &args.add_guest {
        let mut body = keys("--add-guest", guest)?;
        if !args.host_gateway.is_empty() {
            let mut holes = match body["host_gateway"].take() {
                serde_json::Value::Null => Vec::new(),
                serde_json::Value::Array(list) => list,
                _ => {
                    return Err(anyhow::anyhow!(
                        "--add-guest: host_gateway is a list of NAME:PORT=unix:/PATH"
                    ))
                    .fault(Fault::Usage)
                }
            };
            holes.extend(args.host_gateway.iter().map(|h| json!(h)));
            body["host_gateway"] = holes.into();
        }
        ("POST", "/route/add-guest", body)
    } else if let Some(key) = &args.remove_guest {
        let wire = ["unix:", "tun:", "veth:"]
            .iter()
            .any(|p| key.starts_with(p));
        let body = match wire {
            true => json!({"wire": key}),
            false => json!({"name": key}),
        };
        ("POST", "/route/remove-guest", body)
    } else {
        return Err(anyhow::anyhow!(
            "--control: give one of --alive, --select, --rotate, --reconnect, --interval, --add-door, --remove-door, --add-network, --remove-network, --add-guest and --remove-guest"
        ))
        .fault(Fault::Usage);
    };
    let work = podnet::router::control::request(&path, method, route, Some(&body));
    tokio::pin!(work);
    let answer = tokio::select! {
        answer = &mut work => answer,
        () = tokio::time::sleep(std::time::Duration::from_secs(3)) => {
            eprintln!("podnet: route  the router works on it (120 s at most); it goes on when this command ends");
            work.await
        }
    };
    let status = match answer {
        Ok(status) => status,
        Err(e) => {
            let fault = match e.downcast_ref::<podnet::router::control::Answer>() {
                Some(a) if a.code == 429 => Fault::TempFail,
                Some(a)
                    if a.code == 502 && matches!(route, "/route/add-door" | "/route/add-guest") =>
                {
                    Fault::Usage
                }
                Some(a) if a.code < 500 => Fault::Usage,
                _ => Fault::Unavailable,
            };
            return Err(e).fault(fault);
        }
    };
    print_state(&status, args.json);
    Ok(())
}

/// The keys of a door (`--add-door`) or of a guest (`--add-guest`): a JSON
/// object, or YAML.
fn keys(flag: &str, text: &str) -> Result<serde_json::Value> {
    let value = match serde_json::from_str::<serde_json::Value>(text) {
        Ok(v) => v,
        Err(_) => podnet_core::yaml::parse(text)
            .map_err(|e| anyhow::anyhow!("{flag}: {e:#}"))
            .fault(Fault::Usage)?,
    };
    if !value.is_object() {
        return Err(anyhow::anyhow!(
            "{flag}: give the keys as YAML or as a JSON object"
        ))
        .fault(Fault::Usage);
    }
    Ok(value)
}

/// `route --status unix:/PATH [--json]` (T-097): the state of a running
/// router.
async fn print_status(control: &str, json: bool, metrics: bool) -> Result<()> {
    let Ok(ProxyListen::Unix(path)) = ProxyListen::parse(control) else {
        return Err(anyhow::anyhow!("--status {control:?}: give unix:/PATH")).fault(Fault::Usage);
    };
    if metrics {
        let rows = podnet::router::read_metrics(&path)
            .await
            .fault(Fault::Unavailable)?;
        print!("{rows}");
        return Ok(());
    }
    let status = podnet::router::read_status(&path)
        .await
        .fault(Fault::Unavailable)?;
    print_state(&status, json);
    Ok(())
}

/// Print the status document of a router: the JSON, or the lines.
fn print_state(status: &serde_json::Value, json: bool) {
    if json {
        println!("{status:#}");
        return;
    }
    if let Some(note) = status["note"].as_str() {
        println!("note: {note}");
    }
    if let Some(seconds) = status["interval"].as_u64() {
        println!("probe every {seconds} s");
    }
    for door in status["doors"].as_array().into_iter().flatten() {
        println!(
            "door {}  via {}  flows {}  open {}  bytes {}",
            door["listen"].as_str().unwrap_or("?"),
            door["via"].as_str().unwrap_or("?"),
            door["flows"],
            door["open"],
            door["bytes"]
        );
        print_status_layers(&door["layers"]);
    }
    if let Some(addrs) = status["host_addresses"].as_array() {
        let words: Vec<_> = addrs.iter().filter_map(|a| a.as_str()).collect();
        println!("host_addresses {}", words.join(" "));
    }
    for guest in status["guests"].as_array().into_iter().flatten() {
        let name = guest["name"]
            .as_str()
            .map(|n| format!("  name {n}"))
            .unwrap_or_default();
        println!(
            "guest {}{name}  net {}  via {}  tcp_open {}  udp_open {}  udp_flows {} since the start",
            guest["wire"].as_str().unwrap_or("?"),
            guest["net"].as_str().unwrap_or("?"),
            guest["via"].as_str().unwrap_or("?"),
            guest["counters"]["tcp_open"],
            guest["counters"]["udp_open"],
            guest["counters"]["udp_flows"]
        );
        if let Some(on) = guest["policy"]["block_host"].as_bool() {
            println!("  block_host {on}");
        }
        if let Some(line) = half_closed_line(&guest["flows"]) {
            println!("{line}");
        }
        print_status_layers(&guest["layers"]);
    }
    for network in status["networks"].as_array().into_iter().flatten() {
        // Only an optional network has a state.
        let Some(state) = network["state"].as_str() else {
            continue;
        };
        let name = network["name"].as_str().unwrap_or("?");
        let fallback = network["fallback"].as_str().unwrap_or("?");
        let carrier = match network["fallback_in_use"].as_bool() {
            Some(true) => fallback,
            _ => name,
        };
        println!(
            "network {name}  state {state}  since {}  tries {}  fallback {fallback}  new flows take {carrier}  reason {}",
            network["since"],
            network["tries"],
            network["reason"].as_str().unwrap_or("-")
        );
    }
    for group in status["groups"].as_array().into_iter().flatten() {
        println!(
            "group {}  policy {}  pinned {}  split {}  head {}  refused {}",
            group["group"].as_str().unwrap_or("?"),
            group["policy"].as_str().unwrap_or("weighted"),
            group["pinned"].as_str().unwrap_or("-"),
            split_text(&group["split"]),
            group["head"].as_str().unwrap_or("-"),
            group["refused"]
        );
        for m in group["members"].as_array().into_iter().flatten() {
            let rtt = m["rtt_ms"]
                .as_f64()
                .map_or("-".to_string(), |ms| format!("{ms:.1} ms"));
            let floor = m["rtt_floor_ms"]
                .as_f64()
                .map_or("-".to_string(), |ms| format!("{ms:.1} ms"));
            let reason = m["reason"]
                .as_str()
                .map_or(String::new(), |why| format!("  reason {why}"));
            println!(
                "  {}  {}  rtt {rtt}  floor {floor}  flows {}  bytes {}  weight {}{reason}",
                m["name"].as_str().unwrap_or("?"),
                m["health"].as_str().unwrap_or("?"),
                m["flows"],
                m["bytes"],
                m["weight"]
            );
        }
    }
}

/// The line of the half-closed flows of a guest, when it has some: a program
/// that waits for an end shows here.
fn half_closed_line(flows: &serde_json::Value) -> Option<String> {
    let count = flows["half_closed"].as_u64().filter(|n| *n > 0)?;
    let oldest = flows["half_closed_oldest"].as_u64().unwrap_or(0);
    Some(format!(
        "  half-closed flows {count}, the oldest for {oldest} s: one end closed, the other one did not"
    ))
}

/// The layers of a door or a guest under its line.
fn print_status_layers(layers: &serde_json::Value) {
    for line in podnet::router::rules_layers::status_lines(layers) {
        println!("  {line}");
    }
}

/// `route --check`: the first priority of the kernel rules, and a warning
/// when the rules come before Tailscale's (GitHub #1005, ask 2).
fn check_kernel_order(section: &podnet::router::kernel::KernelConfig) {
    use podnet::router::kernel::coexist;
    let ts = coexist::detect();
    let first = section
        .priority
        .unwrap_or_else(|| coexist::default_priority(&ts, coexist::selectors(section)));
    println!("podnet: route  kernel: the rules start at {first}");
    if let Some(warning) = coexist::order_warning(first, &ts) {
        println!("podnet: route  kernel: warning: {warning}");
    }
}

/// The state of the split of a group: `off`, or `udp(up A, down B)` with
/// the count of its sockets and of its fallbacks (T-179).
fn split_text(split: &serde_json::Value) -> String {
    match split["mode"].as_str() {
        Some("udp") => format!(
            "udp(up {}, down {}; sockets {}, fallbacks {})",
            split["up"].as_str().unwrap_or("?"),
            split["down"].as_str().unwrap_or("?"),
            split["sockets"],
            split["fallbacks"]
        ),
        _ => "off".to_string(),
    }
}

#[cfg(test)]
mod secret_parts_tests {
    use super::secret_parts;

    /// Each row: a spec and the parts that a line hides; a bad spec with no
    /// secret keeps its words (T-698).
    #[test]
    fn a_spec_hides_its_secrets_and_keeps_its_words() {
        for (spec, want) in [
            ("bogus://x", vec![]),
            ("notaspec", vec![]),
            ("socks5://user:pw@127.0.0.1:1080", vec!["user:pw"]),
            (
                "https://u:p@proxy:3128/?token=abc#frag",
                vec!["u:p", "token=abc#frag"],
            ),
            ("relay:https://h/x?k=v", vec!["k=v"]),
            ("tailscale:/run/ts.sock", vec!["/run/ts.sock"]),
            ("warp > socks5://a:b@h:1", vec!["a:b"]),
        ] {
            assert_eq!(secret_parts(spec), want, "{spec}");
        }
    }
}

#[cfg(test)]
mod tests {
    /// T-1024: the text of the status names the half-closed flows and their age.
    #[test]
    fn the_status_names_half_closed_flows() {
        let line = |flows| super::half_closed_line(&flows);
        let none = serde_json::json!({"half_closed": 0, "half_closed_oldest": null});
        assert_eq!(line(none), None);
        assert_eq!(line(serde_json::json!({})), None);
        let some = line(serde_json::json!({"half_closed": 2, "half_closed_oldest": 660}));
        let some = some.unwrap();
        assert!(
            some.contains("half-closed flows 2, the oldest for 660 s"),
            "{some}"
        );
    }
}
