use super::super::{runner, Options, Verdict};
use super::*;

/// A target of `--private-only`.
fn target(url: &str) -> ProbeTarget {
    ProbeTarget::parse(url).unwrap()
}

// T-635: the decision of each probe in each scope. A full run lets each
// probe dial; `--offline` lets none dial; `--private-only` lets the lookup,
// the TCP samples and the TLS of a probe target dial, and nothing else: no
// UDP, no STUN, no DERP, no clock, no SSH relay, no ECH records, and no
// path to another host or port.
#[test]
fn each_probe_dials_only_what_the_scope_allows() {
    let private = Scope::Private(vec![target("https://relay.internal:8443")]);
    let (host, port) = ("relay.internal", 8443);
    let public = [
        ("1.1.1.1", 443),
        ("derp1f.tailscale.com", 443),
        ("relay.internal", 443),
    ];
    for probe in Probe::ALL {
        assert_eq!(Scope::Full.decide(probe, host, port), Ok(()), "{probe:?}");
        assert_eq!(
            Scope::Offline.decide(probe, host, port),
            Err(OFFLINE),
            "{probe:?}"
        );
        let targeted = matches!(probe, Probe::Dns | Probe::Path | Probe::Tls);
        let want = if targeted { Ok(()) } else { Err(PRIVATE) };
        assert_eq!(private.decide(probe, host, port), want, "{probe:?}");
        assert_eq!(
            private.decide(probe, "RELAY.internal", port),
            want,
            "{probe:?}"
        );
        for (other, other_port) in public {
            // A lookup matches the host alone: relay.internal:443 is the
            // name of the target.
            let same_name = probe == Probe::Dns && other == host;
            let want = if same_name { Ok(()) } else { Err(PRIVATE) };
            assert_eq!(
                private.decide(probe, other, other_port),
                want,
                "{probe:?} {other}:{other_port}"
            );
        }
    }
    let names: Vec<&str> = Probe::ALL.iter().map(|p| p.name()).collect();
    let mut sorted = names.clone();
    sorted.dedup();
    assert_eq!(names.len(), sorted.len(), "{names:?}");
}

/// The host, the port and the TLS of a parsed target.
type Parsed = (&'static str, u16, bool);

// T-635: each form of --probe-target, and each URL that exits 64 with one
// line.
#[test]
fn a_probe_target_is_a_url_with_a_host_and_a_port() {
    let table: [(&str, Option<Parsed>); 12] = [
        (
            "https://relay.internal",
            Some(("relay.internal", 443, true)),
        ),
        ("http://Proxy.Corp:3128/", Some(("proxy.corp", 3128, false))),
        (
            "wss://relay.internal:8443/ws?x=1",
            Some(("relay.internal", 8443, true)),
        ),
        ("ws://10.0.0.5", Some(("10.0.0.5", 80, false))),
        ("https://[fd00::5]:8443", Some(("fd00::5", 8443, true))),
        ("http://[::1]", Some(("::1", 80, false))),
        ("relay.internal:8443", None),
        ("ftp://relay.internal", None),
        ("https://", None),
        ("https://relay.internal:0", None),
        ("https://user:pw@relay.internal", None),
        ("https://relay internal", None),
    ];
    for (url, want) in table {
        let got = ProbeTarget::parse(url);
        match (want, got) {
            (Some((host, port, tls)), Ok(t)) => {
                assert_eq!((t.host.as_str(), t.port, t.tls), (host, port, tls), "{url}");
                assert_eq!(t.url, url);
            }
            (None, Err(why)) => {
                assert!(why.starts_with("--probe-target"), "{url}: {why}");
                assert!(!why.contains('\n'), "{url}: {why}");
                assert!(!why.contains("pw@"), "{url}: {why}");
            }
            (want, got) => panic!("{url}: want {want:?}, got {got:?}"),
        }
    }
}

/// A dial that a scope allows: the host and the port.
type Dial = (&'static str, u16);

/// A loopback listener that accepts each connection and closes it.
async fn listener() -> u16 {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = socket.accept().await {
            drop(stream);
        }
    });
    port
}

// T-635: a whole run of the doctor under `--offline` and under
// `--private-only`, with a hook on the one gate of the dials. The hook
// fails the test at a dial outside the allowed set. `--offline` makes no
// dial; `--private-only` dials only its loopback targets. Each probe that
// dials elsewhere is named in `scope.skipped`.
#[tokio::test]
async fn a_run_dials_nothing_outside_its_scope() {
    crate::test_host::need_loopback!();
    let (plain, tls) = (listener().await, listener().await);
    let private = vec![
        target(&format!("http://127.0.0.1:{plain}")),
        target(&format!("https://127.0.0.1:{tls}")),
    ];
    // Each probe that dials a public host by default.
    let public = [
        "path",
        "udp",
        "masque_udp443",
        "ws_upgrade",
        "nat",
        "derp",
        "clock",
        "ech",
    ];
    // (scope, the allowed dials, the probes that must be skipped)
    let table: [(Scope, Vec<Dial>, Vec<&str>); 2] = [
        (Scope::Offline, Vec::new(), public.to_vec()),
        (
            Scope::Private(private),
            vec![("127.0.0.1", plain), ("127.0.0.1", tls)],
            public[1..].to_vec(),
        ),
    ];
    for (scope, allowed, skipped) in table {
        let word = scope.word();
        // The hook only logs: a panic in a probe task would read as a probe
        // that did not run. The test fails below on each dial outside.
        let seen: Arc<Mutex<Vec<(Probe, String, u16)>>> = Arc::default();
        let log = seen.clone();
        let hook: Hook = Arc::new(move |probe, host: &str, port| {
            if let Ok(mut log) = log.lock() {
                log.push((probe, host.to_string(), port));
            }
        });
        let options = Options {
            samples: 1,
            timeout: Duration::from_secs(1),
            scope: scope.clone(),
            ..Options::default()
        };
        let report = runner::run_with(
            options,
            Gate::with_hook(scope.clone(), hook),
            runner::Locals::HOST,
        )
        .await;
        let seen = seen.lock().unwrap().clone();
        for (probe, host, port) in &seen {
            assert!(
                allowed.contains(&(host.as_str(), *port)),
                "{word}: {probe:?} dials {host}:{port}, outside {allowed:?}"
            );
        }
        for name in &skipped {
            assert!(
                report.skipped.contains(name),
                "{word}: {name} in {:?}",
                report.skipped
            );
        }
        let json = report.to_json();
        assert_eq!(json["scope"]["mode"], word);
        assert_eq!(
            json["scope"]["skipped"].as_array().unwrap().len(),
            report.skipped.len()
        );
        for leg in &report.legs {
            assert_eq!(leg.verdict, Verdict::Unknown, "{word}: {leg:?}");
        }
        match scope {
            Scope::Offline => {
                assert!(seen.is_empty(), "{seen:?}");
                assert!(report.passed());
                assert!(report.text().contains("--offline sent no packet"));
                assert!(report
                    .paths
                    .iter()
                    .all(|p| p.sent == 0 && p.detail == OFFLINE));
            }
            _ => {
                let probes: BTreeSet<Probe> = seen.iter().map(|s| s.0).collect();
                assert!(probes.contains(&Probe::Path), "{seen:?}");
                // The https target asks for TLS when its TCP path opens.
                let ids: Vec<&str> = report.paths.iter().map(|p| p.target.id).collect();
                assert_eq!(ids, ["probe", "probe"], "{word}");
                let direct = crate::egress::proxy_for("127.0.0.1", plain).is_none();
                if direct {
                    assert!(probes.contains(&Probe::Tls), "{seen:?}");
                    // The http target answers; the https one fails its TLS.
                    assert_eq!(
                        report.paths[0].verdict,
                        Verdict::Ok,
                        "{:?}",
                        report.paths[0]
                    );
                    assert!(!report.passed());
                }
                assert_eq!(json["scope"]["targets"].as_array().unwrap().len(), 2);
            }
        }
    }
}
