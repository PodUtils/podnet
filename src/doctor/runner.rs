//! The run of the doctor: each probe at the same time, through the one
//! [`Gate`] of the dials (T-635).

use super::scope::{Gate, Probe};
use super::*;

/// Run the doctor.
pub async fn run(options: Options) -> Report {
    let gate = Gate::new(options.scope.clone());
    run_with(options, gate, Locals::HOST).await
}

/// The rows that read this host and send no packet. Each one blocks (a
/// child process, files): each runs on a thread of its own from the start
/// of the run, and the end of `--quick` does not wait for it (T-651).
#[derive(Clone, Copy)]
pub(super) struct Locals {
    pub git: fn() -> Git,
    pub carriers: fn() -> Carriers,
    pub local: fn() -> Local,
}

impl Locals {
    /// The rows of this host.
    pub(super) const HOST: Locals = Locals {
        git: git_of_path,
        carriers: carrier_check::carriers,
        local: census::local,
    };
}

/// The row `git` of the `git` of `PATH`.
fn git_of_path() -> Git {
    git_check::git("git")
}

/// The result of the task `work`; `late(reason)` when it does not end by
/// `end` (`--quick`) or does not run.
pub(super) async fn bounded<T>(
    work: tokio::task::JoinHandle<T>,
    end: Option<tokio::time::Instant>,
    late: fn(&str) -> T,
) -> T {
    let wait = async move {
        match end {
            Some(end) => tokio::time::sleep_until(end).await,
            None => std::future::pending().await,
        }
    };
    // A part that ended before `end` keeps its row, also when the run looks
    // after `end`: the work comes first.
    tokio::select! {
        biased;
        r = work => r.unwrap_or_else(|e| late(&format!("the probe did not run: {e}"))),
        () = wait => late(LATE),
    }
}

/// Run the doctor with `gate`: each probe asks it before it dials. `locals`
/// gives the rows that read this host.
pub(super) async fn run_with(options: Options, gate: Arc<Gate>, locals: Locals) -> Report {
    crate::init_crypto();
    let git = tokio::task::spawn_blocking(locals.git);
    let carriers = tokio::task::spawn_blocking(locals.carriers);
    let local = tokio::task::spawn_blocking(locals.local);
    let full = gate.scope().is_full();
    let targets = match gate.scope() {
        Scope::Private(list) => list.iter().map(ProbeTarget::target).collect(),
        _ => targets(options.relay.as_deref()),
    };
    let proxy = proxy_report(&targets);
    let start = Instant::now();
    let udp_target = crate::udp::probe_target();
    let udp = {
        let gate = gate.clone();
        tokio::task::spawn_blocking(move || {
            gate.udp(Probe::Udp, udp_target, crate::udp::DOCTOR_DEADLINE)
        })
    };
    // The end of the run (`--quick`); a part that is late gets `unknown`.
    // Each select is `biased`: a part that has its answer keeps it, also
    // when the run looks at it after the end (T-651).
    let end = options.deadline.map(|d| tokio::time::Instant::now() + d);
    let late = || async move {
        match end {
            Some(end) => tokio::time::sleep_until(end).await,
            None => std::future::pending().await,
        }
    };
    let lane_probes = lane_probes::start(&targets, options.timeout, gate.clone());
    let derp = derp_check::start(options.derp.as_deref(), options.timeout * 3, end, &gate);
    let paths = futures::future::join_all(targets.into_iter().map(|t| {
        let unfinished = unfinished(&t, options.deadline);
        let (options, gate) = (&options, &gate);
        async move {
            tokio::select! {
                biased;
                p = path(t, options, start, gate) => p,
                () = late() => unfinished,
            }
        }
    }))
    .await;
    let udp = bounded(udp, end, |why| Egress::Unknown(why.into())).await;
    let probes = lane_probes.finish(end, &udp).await;
    let nat = match gate.ask(Probe::Nat, nat_check::SERVERS, nat_check::PORT) {
        Ok(()) => tokio::select! {
            biased;
            n = nat_check::nat(&udp) => n,
            () = late() => Nat::late(LATE),
        },
        Err(why) => Nat::late(why),
    };
    // The legs and the names need the paths of the edge: a run that skips
    // them judges no leg.
    let (names, legs) = match full {
        true => (names(&paths), legs(&paths, &udp)),
        false => (None, skipped_legs(&gate, &paths)),
    };
    let clock = tokio::select! {
        biased;
        c = clock(&paths, options.timeout, &gate) => c,
        () = late() => Clock {
            verdict: Verdict::Unknown,
            skew: None,
            detail: LATE.into(),
        },
    };
    let ssh_relay = match options
        .ssh_relay
        .clone()
        .or_else(ssh_relay_check::instance_target)
    {
        Some(target) => match ssh_relay_check::ask(&gate, &target) {
            Ok(()) => tokio::select! {
                biased;
                r = ssh_relay_check::ssh_relay(target, options.timeout * 3) => r,
                () = late() => SshRelay::late(),
            },
            Err(why) => SshRelay::skipped(target, why),
        },
        None => SshRelay::none(),
    };
    let derp = derp
        .await
        .unwrap_or_else(|e| Derp::unknown(format!("the probe did not run: {e}")));
    let ech = match gate.ask(Probe::Ech, "the hops of --ech", 53) {
        Ok(()) => crate::ech::doctor_probe_if_active(options.timeout, end, LATE).await,
        Err(why) => crate::ech::is_active().then(|| crate::ech::DoctorRow::late(why)),
    };
    let git = bounded(git, end, Git::late).await;
    let carriers = bounded(carriers, end, Carriers::late).await;
    let local = bounded(local, end, Local::late).await;
    Report {
        derp,
        ech,
        proxy,
        paths,
        udp: (udp_target, udp),
        names,
        legs,
        clock,
        git,
        carriers,
        ssh_relay,
        quick: options.deadline.is_some(),
        probes,
        nat,
        local,
        skipped: gate.skipped(),
        scope: gate.scope().clone(),
    }
}

/// The legs of a run that tests no path of the edge: each `unknown`, with
/// the reason of the scope. The leg of the relay is there when its path is.
fn skipped_legs(gate: &Gate, paths: &[Path]) -> Vec<Leg> {
    let why = match gate.scope() {
        Scope::Offline => scope::OFFLINE,
        _ => scope::PRIVATE,
    };
    let relay = paths.iter().any(|p| p.target.id == "relay");
    ["quic", "http2", "quic+warp"]
        .into_iter()
        .chain(relay.then_some("http2+relay"))
        .map(|name| Leg {
            name,
            verdict: Verdict::Unknown,
            reason: why.into(),
        })
        .collect()
}

/// The reason of a part that did not end in the time limit.
pub(super) const LATE: &str = "no answer in the time limit of --quick";

/// The path of a target that did not end in the time limit.
fn unfinished(target: &Target, limit: Option<Duration>) -> Path {
    Path {
        detail: format!("{LATE} ({} s)", limit.unwrap_or_default().as_secs()),
        ..untested(target)
    }
}

/// A path with no sample, and the proxy that it would take.
fn untested(target: &Target) -> Path {
    Path {
        target: target.clone(),
        via: crate::egress::proxy_for(&target.host, target.port).map(|p| p.label()),
        verdict: Verdict::Unknown,
        detail: String::new(),
        sent: 0,
        answered: 0,
        best: None,
        median: None,
        p95: None,
        jitter: None,
        tls: None,
        dns: None,
    }
}

async fn path(target: Target, options: &Options, start: Instant, gate: &Gate) -> Path {
    if let Err(why) = gate.ask(Probe::Path, &target.host, target.port) {
        return Path {
            detail: why.into(),
            ..untested(&target)
        };
    }
    let via = crate::egress::proxy_for(&target.host, target.port).map(|p| p.label());
    // Issue 128: the answer of the resolver chain, before the samples.
    let dns = if via.is_none() && target.host.parse::<std::net::IpAddr>().is_err() {
        let took = Instant::now();
        Some(
            match tokio::time::timeout(options.timeout * 3, gate.resolve(&target.host)).await {
                Ok(Ok(addrs)) => Ok((addrs, took.elapsed())),
                Ok(Err(e)) => Err(format!("{e:#}")),
                Err(_) => Err(format!(
                    "no answer in {:.1} s",
                    (options.timeout * 3).as_secs_f64()
                )),
            },
        )
    } else {
        None
    };
    let mut samples = Vec::new();
    // Issue 180: a failed lookup is the answer; the samples would only
    // fail the same lookup again (a second line for one failure).
    let dns_failed = matches!(dns, Some(Err(_)));
    for i in 0..if dns_failed {
        0
    } else {
        options.samples.max(1)
    } {
        let left = options.budget.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        if i > 0 {
            tokio::time::sleep(options.gap.min(left)).await;
        }
        let limit = options
            .timeout
            .min(options.budget.saturating_sub(start.elapsed()));
        if limit.is_zero() {
            break;
        }
        samples.push(sample(&target, limit, gate).await);
    }
    let times: Vec<Duration> = samples
        .iter()
        .filter_map(|s| match s {
            Sample::Open(d) | Sample::Refused(d, _) => Some(*d),
            Sample::Lost(_) => None,
        })
        .collect();
    let (verdict, detail) = if samples.iter().any(|s| matches!(s, Sample::Open(_))) {
        let note = match (target.tls, target.id) {
            (Tls::Plain, "relay") => "open; loopback relay, no TLS",
            (Tls::Plain, _) => "open; no TLS",
            _ => "open",
        };
        (Verdict::Ok, note.to_string())
    } else if let Some(Sample::Refused(_, why)) =
        samples.iter().find(|s| matches!(s, Sample::Refused(..)))
    {
        (Verdict::Refused, why.clone())
    } else if let Some(Sample::Lost(why)) = samples.first() {
        (Verdict::Unknown, why.clone())
    } else if dns_failed {
        (
            Verdict::Unknown,
            "the name does not resolve (see dns)".to_string(),
        )
    } else {
        (Verdict::Unknown, "no sample in the time limit".to_string())
    };
    let tls = if verdict == Verdict::Ok && target.tls != Tls::Plain {
        Some(tls(&target, options.timeout, gate).await)
    } else {
        None
    };
    let (best, median, p95, jitter) = stats(&times);
    Path {
        sent: samples.len(),
        answered: times.len(),
        target,
        via,
        verdict,
        detail,
        best,
        median,
        p95,
        jitter,
        tls,
        dns,
    }
}

async fn sample(target: &Target, limit: Duration, gate: &Gate) -> Sample {
    let t = Instant::now();
    let result = tokio::time::timeout(
        limit,
        gate.tcp(Probe::Path, &target.host, target.port, limit),
    )
    .await;
    let took = t.elapsed();
    match result {
        Err(_) => Sample::Lost(format!("no answer in {} ms", limit.as_millis())),
        Ok(Ok(_)) => Sample::Open(took),
        Ok(Err(err)) => classify(&err, took),
    }
}

#[cfg(test)]
mod tests;
