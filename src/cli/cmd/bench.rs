//! `podnet bench URL` (T-221): send GET requests to a URL through the way out
//! of the process (`--egress`, `--proxy`) and measure the latency, the rate
//! and the errors.

use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Args;
use serde_json::{json, Value};

use podnet::exit::Fault;

#[derive(Args, Debug)]
pub(crate) struct BenchArgs {
    /// The http:// or https:// URL to request.
    #[arg(value_name = "URL")]
    url: String,
    /// Print one JSON document (schema 2) in place of the text.
    #[arg(long)]
    json: bool,
    /// Requests in flight, each one on its own connection.
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=256))]
    connections: u32,
    /// Seconds to send requests. A request that started in time ends. A stop
    /// signal (Ctrl-C) ends the run before: the result has the requests
    /// done. Each worker waits between failed requests.
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u64).range(1..=3600))]
    duration: u64,
    /// The time limit of one request, in seconds.
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u64).range(1..=300))]
    timeout: u64,
}

/// The result of one worker.
#[derive(Default)]
struct Tally {
    /// The latency of each good request (status below 400), in seconds.
    good: Vec<f64>,
    errors: u64,
    bytes: u64,
    /// The first error, with its chain: its hop gives the second line of
    /// the error (GitHub #697).
    first_error: Option<anyhow::Error>,
}

/// The value at the percentile `p` (0-100) of the sorted `v`, by the
/// nearest rank. `None` for an empty list.
pub(crate) fn percentile(v: &[f64], p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let rank = ((p / 100.0) * v.len() as f64).ceil() as usize;
    Some(v[rank.clamp(1, v.len()) - 1])
}

fn ms(seconds: Option<f64>) -> Value {
    match seconds {
        Some(s) => json!((s * 1_000_000.0).round() / 1000.0),
        None => Value::Null,
    }
}

/// Send requests until `deadline` or the stop request (GitHub #925: a stop
/// signal ends the run, and the requests done make the result). A request
/// in flight at the stop is dropped and not counted.
async fn worker(
    url: String,
    deadline: Instant,
    timeout: Duration,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Tally {
    let mut tally = Tally::default();
    let mut failures = 0u32;
    while Instant::now() < deadline && !*stop.borrow() {
        let request = podnet::fetch::Request::new("GET", url.clone()).timeout(timeout);
        let start = Instant::now();
        let sent = tokio::select! {
            sent = podnet::fetch::send(request) => sent,
            _ = stop.wait_for(|stop| *stop) => break,
        };
        match sent {
            Ok(response) if response.status < 400 => {
                tally.good.push(start.elapsed().as_secs_f64());
                tally.bytes += response.body.len() as u64;
                failures = 0;
                continue;
            }
            Ok(response) => {
                tally.errors += 1;
                tally
                    .first_error
                    .get_or_insert_with(|| anyhow::anyhow!("HTTP {}", response.status));
            }
            Err(err) => {
                tally.errors += 1;
                tally.first_error.get_or_insert(err);
            }
        }
        failures = failures.saturating_add(1);
        let wait = pod_core::backoff::backoff(failures)
            .min(deadline.saturating_duration_since(Instant::now()));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {},
            _ = stop.wait_for(|stop| *stop) => break,
        }
    }
    tally
}

/// The document of a run (before the stamp), with `first_error` in the
/// words of the error line.
fn document(
    url: &str,
    connections: u32,
    elapsed: f64,
    tallies: Vec<Tally>,
    first_error: Option<&anyhow::Error>,
) -> Value {
    let first_error = first_error.map(podnet::report::chain_text);
    let mut good: Vec<f64> = Vec::new();
    let (mut errors, mut bytes) = (0, 0);
    for t in tallies {
        good.extend(t.good);
        errors += t.errors;
        bytes += t.bytes;
    }
    good.sort_by(f64::total_cmp);
    let ok = good.len() as u64;
    let rate = if elapsed > 0.0 {
        json!((ok as f64 / elapsed * 100.0).round() / 100.0)
    } else {
        Value::Null
    };
    // T-711: `ok` is the verdict of the run, as in the other documents of
    // podnet; it is true when at least one request worked, which is the
    // rule of the exit code 0. `ok_requests` is the count (schema 2).
    json!({
        "schema": 2,
        "url": url,
        "connections": connections,
        "duration_s": (elapsed * 1000.0).round() / 1000.0,
        "requests": ok + errors,
        "ok": ok > 0,
        "ok_requests": ok,
        "errors": errors,
        "first_error": first_error,
        "rate": rate,
        "bytes": bytes,
        "latency_ms": {
            "min": ms(good.first().copied()),
            "p50": ms(percentile(&good, 50.0)),
            "p95": ms(percentile(&good, 95.0)),
            "p99": ms(percentile(&good, 99.0)),
            "max": ms(good.last().copied()),
        },
    })
}

/// One value of the text output: `-` when the document has no sample (`null`).
fn shown(v: &Value) -> String {
    match v {
        Value::Null => "-".to_owned(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn text(doc: &Value) -> String {
    let l = &doc["latency_ms"];
    format!(
        "podnet bench: {}\n  requests {} (ok {}, errors {}) in {} s on {} connections\n  \
         rate {} requests/s\n  latency ms: min {} p50 {} p95 {} p99 {} max {}\n",
        doc["url"].as_str().unwrap_or_default(),
        shown(&doc["requests"]),
        shown(&doc["ok_requests"]),
        shown(&doc["errors"]),
        shown(&doc["duration_s"]),
        shown(&doc["connections"]),
        shown(&doc["rate"]),
        shown(&l["min"]),
        shown(&l["p50"]),
        shown(&l["p95"]),
        shown(&l["p99"]),
        shown(&l["max"]),
    )
}

pub(crate) async fn bench(args: BenchArgs) -> Result<()> {
    if !(args.url.starts_with("http://") || args.url.starts_with("https://")) {
        return Err(podnet::exit::fault(
            Fault::Usage,
            anyhow::anyhow!("bench: the URL must start with http:// or https://"),
        ));
    }
    let timeout = Duration::from_secs(args.timeout);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(args.duration);
    let stop = crate::cli::signals::armed_stop();
    let workers: Vec<_> = (0..args.connections)
        .map(|_| tokio::spawn(worker(args.url.clone(), deadline, timeout, stop.clone())))
        .collect();
    let mut tallies = Vec::new();
    for w in workers {
        tallies.push(w.await?);
    }
    let elapsed = started.elapsed().as_secs_f64();
    let first = tallies.iter_mut().find_map(|t| t.first_error.take());
    let doc = document(
        &args.url,
        args.connections,
        elapsed,
        tallies,
        first.as_ref(),
    );
    if args.json {
        println!("{}", podnet::status::stamped(doc.clone()));
    } else {
        print!("{}", text(&doc));
    }
    if doc["ok"] != true {
        return Err(no_request(
            first.unwrap_or_else(|| anyhow::anyhow!("no request")),
        ));
    }
    Ok(())
}

/// The error of a run with no good request: the first error in the words
/// of the error line, with its hop (GitHub #697, #698). The exit code stays
/// 1, as the help of bench says: the error has no class.
/// The refusal of a proxy stays with the error (GitHub #838): the step
/// after the line names the refusal, not --proxy.
/// T-799: a configuration that did not load (the roots file of --ca-file
/// or SSL_CERT_FILE) keeps the class config (78): no request left this
/// host.
fn no_request(first: anyhow::Error) -> anyhow::Error {
    let text = format!(
        "bench: no request worked: {}",
        podnet::report::chain_text(&first)
    );
    if podnet::exit::code_of(&first) == podnet::exit::CONFIG {
        return podnet::exit::fault(Fault::Config, anyhow::anyhow!(text));
    }
    let err = match podnet::egress::refusal(&first) {
        Some(refusal) => anyhow::Error::new(podnet::egress::Refusal {
            status: refusal.status,
            text,
        }),
        None => anyhow::anyhow!(text),
    };
    match podnet::hop::of(&first) {
        Some(hop) => podnet::hop::at(hop, err),
        None => err,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_is_the_nearest_rank() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&v, 50.0), Some(50.0));
        assert_eq!(percentile(&v, 95.0), Some(95.0));
        assert_eq!(percentile(&v, 99.0), Some(99.0));
        assert_eq!(percentile(&v, 100.0), Some(100.0));
        assert_eq!(percentile(&[7.0], 99.0), Some(7.0));
        assert_eq!(percentile(&[], 50.0), None);
    }

    /// The text output never shows the JSON word `null`: a value with no
    /// sample is `-`, and the JSON document keeps `null` (T-530).
    #[test]
    fn the_text_of_bench_has_no_null() {
        let tally = |good: Vec<f64>, errors: u64| Tally {
            good,
            errors,
            bytes: 0,
            first_error: None,
        };
        let rows: [(&str, Value, &str); 4] = [
            (
                "samples",
                document(
                    "http://a/",
                    1,
                    1.0,
                    vec![tally(vec![0.010, 0.020], 0)],
                    None,
                ),
                "min 10",
            ),
            (
                "no sample",
                document("http://a/", 4, 2.8, vec![tally(vec![], 50)], None),
                "min - p50 - p95 - p99 - max -",
            ),
            (
                "no time",
                document("http://a/", 1, 0.0, vec![tally(vec![], 0)], None),
                "rate - requests/s",
            ),
            ("empty document", json!({}), "min - p50 -"),
        ];
        for (name, doc, want) in rows {
            let out = text(&doc);
            assert!(!out.contains("null"), "{name}: {out}");
            assert!(out.contains(want), "{name}: want {want:?} in {out}");
        }
        let none = document("http://a/", 1, 1.0, vec![tally(vec![], 1)], None);
        assert!(none["latency_ms"]["p50"].is_null(), "the JSON keeps null");
    }

    /// T-711: `ok` is a boolean verdict, as in each other document of
    /// podnet, and it agrees with the exit code; `ok_requests` is the
    /// count. The document has schema 2.
    #[test]
    fn the_bench_document_keeps_ok_a_boolean() {
        let tally = |good: Vec<f64>, errors: u64| Tally {
            good,
            errors,
            bytes: 0,
            first_error: None,
        };
        let rows: [(&str, Vec<Tally>, bool, u64); 4] = [
            (
                "each request worked",
                vec![tally(vec![0.01, 0.02], 0)],
                true,
                2,
            ),
            ("one request worked", vec![tally(vec![0.01], 9)], true, 1),
            ("no request worked", vec![tally(vec![], 3)], false, 0),
            ("no request", vec![tally(vec![], 0)], false, 0),
        ];
        for (name, tallies, ok, count) in rows {
            let doc = document("http://a/", 1, 1.0, tallies, None);
            assert_eq!(doc["ok"], json!(ok), "{name}: {doc}");
            assert_eq!(doc["ok_requests"], json!(count), "{name}: {doc}");
            assert_eq!(doc["schema"], 2, "{name}: {doc}");
            let stamped = podnet::status::stamped(doc.clone());
            assert_eq!(stamped["schema"], 2, "{name}: the stamp keeps 2");
            assert!(
                text(&doc).contains(&format!("(ok {count},")),
                "{name}: {}",
                text(&doc)
            );
        }
    }
}
