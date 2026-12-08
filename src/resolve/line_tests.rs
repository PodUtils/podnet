//! T-820: the line of a dial failure names each part once. A resolve that
//! fails after DNS over HTTPS nests the dial failure of each DoH resolver
//! in the dial failure of the target. The release gate (`connect-no-name`
//! of `scripts/lab-errors.sh`) found "opening the connection" two times.

use std::sync::Arc;
use std::time::Duration;

use pod_core::{BoxFuture, Connected, Dial, Failure, Target};
use pod_dns::{Doh, Resolver, Settings};
use pod_proxy::{DialError, Dialer, ProxyChoice};
use podnet_core::network::{Race, Way};
use tokio::time::Instant;

const URL: &str = "wss://nowhere.invalid/__podnet/ws";

/// The error of a dial of a target.
type Fault = fn(&Target) -> DialError;

/// A way out that fails each dial with the error that its function gives.
struct Down(Fault);

impl Dial for Down {
    fn label(&self) -> String {
        "down".into()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { Err(Failure::from((self.0)(target))) })
    }
}

fn unreachable(target: &Target) -> DialError {
    DialError::Connect {
        target: target.to_string(),
        detail: "Network unreachable".into(),
        cut: None,
        kind: Some(std::io::ErrorKind::NetworkUnreachable),
    }
}

fn dead_proxy(_: &Target) -> DialError {
    DialError::ProxyUnreachable {
        proxy: "127.0.0.1:1".into(),
        detail: "Connection refused".into(),
    }
}

/// Two DoH resolvers, and the system resolver for at most 1 s: each DoH
/// query dials the way of the test.
fn settings() -> Settings {
    let doh = |ip: [u8; 4]| Doh::new(ip.into(), "doh.test").json("/resolve");
    Settings {
        resolvers: vec![doh([192, 0, 2, 53]), doh([192, 0, 2, 54])],
        system: Some(Duration::from_secs(1)),
        ..Settings::default()
    }
}

/// The rule of the checker of the error rows: the parts of a line are the
/// texts between ": ", of 12 bytes or more. No part comes again, and no
/// later part starts with it.
fn repeated(line: &str) -> Option<String> {
    let parts: Vec<&str> = line
        .split(": ")
        .map(str::trim)
        .filter(|p| p.len() >= 12)
        .collect();
    parts.iter().enumerate().find_map(|(i, p)| {
        let again = parts[i + 1..]
            .iter()
            .any(|q| q == p || q.starts_with(&format!("{p} ")));
        again.then(|| p.to_string())
    })
}

/// The failure of a dial of nowhere.invalid with `resolver`, and the lines
/// that podnet makes of it.
async fn lines(resolver: Resolver) -> Vec<(&'static str, String)> {
    let dialer: Arc<dyn Dial> = Arc::new(Dialer::new(
        pod_proxy::Settings::new("podnet", ProxyChoice::Direct),
        Arc::new(resolver),
    ));
    let target = Target::new("nowhere.invalid", 443);
    let deadline = || Instant::now() + Duration::from_secs(10);
    let Err(failure) = dialer.dial(&target, deadline()).await else {
        panic!("nowhere.invalid has no address");
    };
    let dial = std::error::Error::source(&failure)
        .and_then(|e| e.downcast_ref::<DialError>())
        .cloned()
        .expect("the cause is the DialError");
    let remote = crate::ws::failed(URL, pod_ws::ConnectError::Dial(dial));
    let race = Race::new(
        vec![Way::destination(dialer.clone())],
        Duration::from_millis(50),
    )
    .unwrap();
    let Err(race) = race.dial(&target, deadline()).await else {
        panic!("a way reached nowhere.invalid");
    };
    let element = anyhow::anyhow!("{}", failure.chain())
        .context("element 1 of 1 (via): the dial of nowhere.invalid:443");
    vec![
        (
            "connect (ws::failed)",
            format!("{:#}", remote.context(format!("the remote {URL}"))),
        ),
        ("the chain (a via road, a TURN copy)", failure.chain()),
        ("a race of ways", race.chain()),
        ("a check of a link chain", format!("{element:#}")),
    ]
}

#[tokio::test]
async fn each_line_of_a_failed_resolve_names_each_part_once() {
    let faults: [(&str, Fault, &str); 2] = [
        (
            "the network is unreachable",
            unreachable,
            "Network unreachable",
        ),
        ("the proxy is dead", dead_proxy, "could not reach the proxy"),
    ];
    for (fault, doh, words) in faults {
        let resolver = super::doh_chain(settings(), Arc::new(Down(doh)));
        for (what, line) in lines(resolver).await {
            let case = format!("{fault}, {what}: {line}");
            assert_eq!(repeated(&line), None, "{case}");
            for cause in ["could not resolve nowhere.invalid", "DNS over HTTPS", words] {
                assert!(line.contains(cause), "{cause:?} is lost: {case}");
            }
        }
    }
}

/// The rule bites: a DoH way with no words of its dial gives the line of
/// the release gate.
#[tokio::test]
async fn a_doh_way_with_no_words_says_its_lead_two_times() {
    let context = crate::trust::context().clone();
    let resolver = Resolver::new(settings()).with_doh(context, Arc::new(Down(unreachable)));
    let (_, line) = lines(resolver).await.remove(0);
    assert_eq!(
        repeated(&line).as_deref(),
        Some("opening the connection"),
        "{line}"
    );
}
