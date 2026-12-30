//! The supervisor check of a running router.
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use podnet::exit::{Fault, ResultExt};
use podnet::router::control::{request, AlivePart, AliveReport, Answer};
use serde_json::json;
use tokio::time::Instant;

/// Parse a plain supervisor invocation with the route argument definitions.
/// Other invocations use the full command tree and its global options.
pub(crate) fn supervisor(args: &[std::ffi::OsString]) -> Option<Result<()>> {
    use clap::{Args, FromArgMatches};
    if args.get(1)? != "route" || !args[2..].iter().any(|arg| arg == "--alive") {
        return None;
    }
    for arg in &args[2..] {
        let arg = arg.to_str()?;
        let flag = arg.split('=').next()?;
        if flag.starts_with('-') && !matches!(flag, "--alive" | "--control" | "--guest" | "--json")
        {
            return None;
        }
    }
    let matches = super::RouteArgs::augment_args(clap::Command::new("route"))
        .try_get_matches_from(&args[1..])
        .ok()?;
    let parsed = super::RouteArgs::from_arg_matches(&matches).ok()?;
    let control = parsed.control.as_deref()?;
    Some(
        tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(anyhow::Error::from)
            .and_then(|runtime| runtime.block_on(super::control_write(control, &parsed))),
    )
}

pub(super) async fn run(path: &Path, guest: Option<&str>, json: bool) -> Result<()> {
    let body = guest.map_or_else(|| json!({}), |name| json!({"guest":name}));
    let start = Instant::now();
    let work = request(path, "POST", "/route/alive", Some(&body));
    // The deadline includes the loader before main, the report and process exit.
    let remaining = Duration::from_secs(2)
        .saturating_sub(podnet::doctor::since_launch() + Duration::from_millis(350));
    let result = tokio::time::timeout(remaining, work).await;
    let failed = |why: &str| AliveReport {
        alive: false,
        parts: vec![AlivePart {
            kind: "control".into(),
            name: format!("unix:{}", path.display()),
            ok: false,
            ms: start.elapsed().as_millis() as u64,
            why: why.into(),
        }],
    };
    let mut code = podnet::exit::UNAVAILABLE;
    let report = match result {
        Ok(Ok(value)) => match serde_json::from_value::<AliveReport>(value) {
            Ok(report) if report.alive == report.parts.iter().all(|p| p.ok) => report,
            _ => failed("the control socket gave an invalid answer to --alive"),
        },
        Ok(Err(e)) => match e.downcast_ref::<Answer>() {
            Some(a) if a.code < 500 => {
                let unknown_guest = guest.is_some_and(|name| {
                    a.text == format!("{name}: no guest has this wire or name")
                });
                let error = if a.code == 404 && !unknown_guest {
                    anyhow::anyhow!("this router does not support --alive")
                } else {
                    e
                };
                if !json {
                    return Err(error).fault(Fault::Usage);
                }
                code = podnet::exit::USAGE;
                failed(&error.to_string())
            }
            Some(_) => failed(&e.to_string()),
            None => failed("the control socket did not answer"),
        },
        Err(_) => failed("the control socket did not answer before the deadline"),
    };
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else if report.alive {
        println!("alive: {} parts answered", report.parts.len());
    } else {
        for part in report.parts.iter().filter(|p| !p.ok) {
            let name = part.name.replace(['\r', '\n'], " ");
            let why = part.why.replace(['\r', '\n'], " ");
            println!("{} {name}: {why} ({} ms)", part.kind, part.ms);
        }
    }
    if !report.alive {
        std::process::exit(code);
    }
    Ok(())
}
