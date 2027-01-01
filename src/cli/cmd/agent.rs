//! `podnet agent`: test the host, start WARP when it is needed, expose
//! ports, and print one JSON document.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::Subcommand;

use podnet::exit::Fault;

use crate::cli::cmd::instances::{instances_doc, instances_ps};

#[derive(Subcommand, Debug)]
pub(crate) enum AgentCommand {
    /// Test the host (podnet doctor --agent), and start podnet warp up when
    /// direct networking does not do each task. Start a detached quick tunnel
    /// for each --expose PORT, and print one JSON document.
    Up {
        /// Also add the block of podnet warp up --persist to the shell files.
        #[arg(long)]
        persist: bool,
        /// A local port to expose with a quick tunnel (repeatable).
        #[arg(long = "expose", value_name = "PORT")]
        expose: Vec<u16>,
        /// The TCP port of the WARP proxy on 127.0.0.1.
        #[arg(long, default_value_t = 40000)]
        port: u16,
        /// Start WARP also when direct networking works.
        #[arg(long)]
        warp: bool,
    },
    /// Stop what podnet agent up started and put back each change.
    Down,
    /// Print the state: the instances, podnet warp up, and the doctor.
    Status {
        /// Print one JSON document: the instances and the report. The exit
        /// code is 0; the state is in the document.
        #[arg(long)]
        json: bool,
    },
}

/// Run `podnet ARGS` and give its last line as JSON (the ready document of
/// a detached start), with its stderr on this stderr.
pub(crate) fn run_self_json(args: &[String]) -> Result<serde_json::Value> {
    let exe = std::env::current_exe()?;
    run_json(&exe, args, &label_of(args))
}

/// `podnet` and the command words of `args` (the words before the first
/// option): `podnet warp up`.
fn label_of(args: &[String]) -> String {
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .take_while(|w| !w.starts_with('-'))
        .collect();
    format!("podnet {}", words.join(" "))
}

/// Run `program ARGS` and give its last line of stdout as JSON. Each line
/// of its stderr goes to this stderr as it comes, except the error lines
/// (`podnet: ...`): they come at the end. On a failure (GitHub #992), the
/// last error line is the cause in the error, not a second line, and the
/// error says the code once: `LABEL failed (exit 69): CAUSE`.
fn run_json(program: &std::path::Path, args: &[String], label: &str) -> Result<serde_json::Value> {
    use std::io::BufRead as _;
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("{label}: the start"))?;
    let stderr = child.stderr.take().context("the stderr of the child")?;
    let errors = std::thread::spawn(move || {
        let mut errors = Vec::new();
        for line in std::io::BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if line.starts_with("podnet: ") {
                errors.push(line);
            } else {
                eprintln!("{line}");
            }
        }
        errors
    });
    let mut text = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        use std::io::Read as _;
        let _ = stdout.read_to_string(&mut text);
    }
    let status = child.wait()?;
    let mut errors = errors.join().unwrap_or_default();
    let cause = if status.success() { None } else { errors.pop() };
    for line in &errors {
        eprintln!("{line}");
    }
    if !status.success() {
        bail!("{}", failure_line(label, status, cause.as_deref()));
    }
    let last = text.lines().last().unwrap_or("");
    serde_json::from_str(last).with_context(|| format!("the output of {label}"))
}

/// The line of a child that failed: the code (or the signal) once, then
/// its last error line with no `podnet: ` before it.
fn failure_line(label: &str, status: std::process::ExitStatus, cause: Option<&str>) -> String {
    use std::os::unix::process::ExitStatusExt as _;
    let how = match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit {code}"),
        (None, Some(signal)) => format!("killed by signal {signal}"),
        (None, None) => "no exit code".to_string(),
    };
    match cause.map(|c| c.trim_start_matches("podnet: ").trim()) {
        Some(cause) if !cause.is_empty() => format!("{label} failed ({how}): {cause}"),
        _ => format!("{label} failed ({how}); its stderr has no cause"),
    }
}

/// `podnet agent up`, `down` and `status`.
pub(crate) async fn agent(command: AgentCommand) -> Result<()> {
    let timeout = Duration::from_secs(4);
    match command {
        AgentCommand::Up {
            persist,
            expose,
            port,
            warp,
        } => {
            podnet::warp::check_tcp_burst()?;
            podnet::warp::check_cc()?;
            let before = podnet::agent::run(timeout).await;
            let direct_enough = before
                .rows
                .iter()
                .all(|r| r.direct == podnet::agent::Outcome::Ok)
                && before.udp_dns.works();
            let mut doc = serde_json::json!({});
            let mut warp_doc = serde_json::Value::Null;
            let warp_wanted = warp || !direct_enough || before.warp_up;
            if warp_wanted {
                let mut args = vec![
                    "warp".to_string(),
                    "up".into(),
                    "--port".into(),
                    port.to_string(),
                ];
                if persist {
                    args.push("--persist".into());
                }
                match run_self_json(&args) {
                    Ok(d) => warp_doc = d,
                    // GitHub #992: the cause is in warp_error and in the
                    // one error line at the end, not in a line here too.
                    Err(err) => doc["warp_error"] = format!("{err:#}").into(),
                }
            }
            let mut exposed = Vec::new();
            for p in &expose {
                let name = format!("expose-{p}");
                // Issue 119: a port with no origin gets no tunnel (it gave
                // a URL that answered 502).
                // T-523: the error names the cause (a refusal, or a connect
                // that the host refuses).
                if let Err(error) = podnet::ports::origin(*p, Duration::from_secs(2)).await {
                    exposed.push(serde_json::json!({
                        "port": p,
                        "state": "origin-unreachable",
                        "error": error,
                    }));
                    continue;
                }
                let base = vec![
                    "tunnel".to_string(),
                    "--port".into(),
                    p.to_string(),
                    "--detach".into(),
                    "--name".into(),
                    name.clone(),
                ];
                let result = run_self_json(&base).or_else(|first| {
                    eprintln!("podnet: agent up: the tunnel of port {p} failed ({first:#}); trying --transport relay");
                    let mut relay = base.clone();
                    relay.extend(["--transport".into(), "relay".into(), "--replace".into()]);
                    run_self_json(&relay)
                });
                match result {
                    Ok(d) => exposed.push(exposed_port(*p, &name, &d)),
                    Err(err) => exposed.push(
                        serde_json::json!({"port": p, "state": "failed", "error": format!("{err:#}")}),
                    ),
                }
            }
            let after = podnet::agent::run(timeout).await;
            let mut works = serde_json::Map::new();
            for row in &after.rows {
                works.insert(
                    row.task.to_string(),
                    serde_json::to_value(row.working()).unwrap_or_default(),
                );
            }
            let mode = if !warp_doc.is_null() {
                "warp"
            } else {
                "direct"
            };
            let warp_tcp = warp_doc["tcp"].as_bool().unwrap_or(true);
            let commands = agent_commands(mode == "warp", warp_tcp);
            doc["event"] = "agent".into();
            doc["mode"] = mode.into();
            doc["warp"] = warp_doc;
            doc["exposed"] = exposed.into();
            doc["works"] = works.into();
            doc["udp_dns"] = after.udp_dns.works().into();
            doc["ipv6"] = after.ipv6.works().into();
            doc["commands"] = commands.into();
            let mut advice = after.advice.clone();
            if let Some(err) = doc["warp_error"].as_str().map(str::to_string) {
                // Issue 97: do not give the command that just failed as advice.
                advice.retain(|line| !line.contains("podnet warp up"));
                advice.push(format!(
                    "{err}; see podnet doctor, and use podnet warp run -- CMD for one program"
                ));
            }
            // Issue 117: say what --persist changed.
            let files: Vec<&str> = doc["warp"]["persist_files"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
                .unwrap_or_default();
            if !files.is_empty() {
                advice.push(format!(
                    "--persist: new shells load WARP from {}; podnet warp down removes it",
                    files.join(", ")
                ));
            }
            doc["advice"] = advice.into();
            let doc = podnet::status::stamped(doc);
            println!("{doc}");
            // Issue 97: WARP was needed and did not start: not a success.
            if let Some(err) = doc["warp_error"].as_str().filter(|_| warp_wanted) {
                return Err(podnet::exit::fault(
                    Fault::Unavailable,
                    anyhow::anyhow!(
                        "agent up: WARP was needed, and {err}; podnet doctor shows each probe"
                    ),
                ));
            }
            // Issue 173: an expose that failed is not a success.
            let failed = podnet::agent::exposes_failed(&doc["exposed"]);
            if failed > 0 {
                return Err(podnet::exit::fault(
                    Fault::Unavailable,
                    anyhow::anyhow!(
                        "agent up: {failed} of {} exposes failed (see \"exposed\")",
                        expose.len()
                    ),
                ));
            }
            Ok(())
        }
        AgentCommand::Down => {
            let dir = podnet::instances::lookup_dir();
            for entry in podnet::instances::list(&dir) {
                if entry.record.name.starts_with("expose-") {
                    podnet::detach::stop(&dir, &entry.record.name, Duration::from_secs(10))?;
                    println!("podnet: agent down: stopped {}", entry.record.name);
                }
            }
            podnet::warp::up::down()
        }
        AgentCommand::Status { json: true } => {
            let dir = podnet::instances::lookup_dir();
            podnet::instances::prune(&dir);
            let mut doc = instances_doc(&podnet::instances::list(&dir), &dir);
            doc["report"] = serde_json::to_value(podnet::agent::run(timeout).await)?;
            println!("{}", podnet::status::stamped(doc));
            Ok(())
        }
        AgentCommand::Status { json: false } => {
            instances_ps(false).await?;
            println!();
            let report = podnet::agent::run(timeout).await;
            print!("{}", podnet::agent::text(&report));
            Ok(())
        }
    }
}

/// The `commands` of the document of `agent up` (issues 110 and 116): the
/// eval line only when the TCP listener of warp up runs; `warp exec` and
/// `warp ssh-config` use the unix socket, so they are always there in the
/// WARP mode.
pub(crate) fn agent_commands(warp: bool, warp_tcp: bool) -> Vec<String> {
    let mut commands: Vec<String> = Vec::new();
    if warp && warp_tcp {
        commands.push("eval \"$(podnet warp env)\"   # proxy variables for this shell".into());
    }
    if warp {
        commands
            .push("podnet warp exec -- CMD   # any program, also static binaries and UDP".into());
        commands.push("podnet warp ssh-config --write --host github.com   # git over SSH".into());
    }
    commands.push("podnet agent status".into());
    commands.push("podnet agent down".into());
    commands
}

/// The entry of an exposed port, from the ready document `ready` of its tunnel.
/// It keeps `unverified`: the tunnel is up, and its URL did not answer this host.
fn exposed_port(port: u16, name: &str, ready: &serde_json::Value) -> serde_json::Value {
    let mut entry =
        serde_json::json!({"port": port, "state": "ready", "name": name, "url": ready["url"]});
    if let Some(why) = ready.get("unverified") {
        entry["unverified"] = why.clone();
    }
    entry
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    /// GitHub #992: a child that fails gives one line with its code (or
    /// its signal) once and its last error line as the cause.
    #[test]
    fn run_self_json_names_the_code_once_and_the_cause() {
        let sh = std::path::Path::new("/bin/sh");
        // The script of the stand-in child, and the error line.
        let rows = [
            (
                "echo 'podnet: a log' >&2; echo 'podnet: the WARP API does not answer' >&2; exit 69",
                "podnet warp up failed (exit 69): the WARP API does not answer",
            ),
            (
                "echo 'podnet: --port: bad' >&2; exit 78",
                "podnet warp up failed (exit 78): --port: bad",
            ),
            (
                "kill -9 $$",
                "podnet warp up failed (killed by signal 9); its stderr has no cause",
            ),
        ];
        for (script, want) in rows {
            let args = vec!["-c".to_string(), script.to_string()];
            let err = super::run_json(sh, &args, "podnet warp up").unwrap_err();
            let line = format!("{err:#}");
            assert_eq!(line, want, "{script}");
            assert!(!line.contains("exit status"), "{line}");
        }
        let args = vec!["-c".to_string(), "echo '{\"a\": 1}'".to_string()];
        let doc = super::run_json(sh, &args, "podnet warp up").unwrap();
        assert_eq!(doc["a"], 1);
        let words: Vec<String> = ["warp", "up", "--port", "40000"].map(String::from).to_vec();
        assert_eq!(super::label_of(&words), "podnet warp up");
    }

    #[test]
    fn agent_status_accepts_json_flag() {
        let cli = crate::cli::Cli::try_parse_from(["podnet", "agent", "status", "--json"]);
        assert!(cli.is_ok(), "{:?}", cli.err());
    }

    /// T-1055: an exposed port says that its URL did not answer.
    #[test]
    fn an_exposed_port_keeps_the_word_of_its_tunnel() {
        use serde_json::json;
        let ready = json!({"url": "https://x", "verified": true});
        let entry = json!({"port": 3000, "state": "ready", "name": "n", "url": "https://x"});
        assert_eq!(super::exposed_port(3000, "n", &ready), entry);
        let ready = json!({"url": "https://x", "verified": false, "unverified": "resolution"});
        let entry = super::exposed_port(3000, "n", &ready);
        assert_eq!(entry["unverified"], "resolution");
    }
}
