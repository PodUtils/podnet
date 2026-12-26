use std::sync::atomic::Ordering;

use super::optional::lab::Lab;
use super::*;

/// T-979: the auto probe gives a WARP member the time for its exit trace, and
/// each other member 800 ms. The status names the cause of a miss.
#[tokio::test(start_paused = true)]
async fn the_auto_probe_gives_a_warp_member_more_time() {
    let lab = Lab::new([]);
    // The trace of the member takes 3 s.
    lab.slow_checks.store(true, Ordering::SeqCst);
    let text = "networks:\n  home: direct\n  w: warp\ngroups:\n  g: w*1, home*1\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: g\n";
    let router = lab.router(text).await;
    let member = |i: usize| router.status()["groups"][0]["members"][i].clone();
    router.probe_round().await;
    for i in [0, 1] {
        let now = member(i);
        assert_eq!(now["health"], "up", "{now}");
        assert!(now["reason"].is_null(), "{now}");
    }
    lab.others_hang.store(true, Ordering::SeqCst);
    lab.fails_checks.store(true, Ordering::SeqCst);
    let start = Instant::now();
    router.probe_round().await;
    let took = start.elapsed();
    assert!(took < Duration::from_millis(3200), "{took:?}");
    for i in [0, 1] {
        let now = member(i);
        assert_eq!(now["reason"], "the probe had no answer in time", "{now}");
        assert_ne!(now["health"], "up", "{now}");
    }
    let ms = Duration::from_millis;
    for (kind, floor, want) in [
        ("warp", None, 5000),
        ("chain", None, 5000),
        ("warp", Some(100), 800),
        ("warp", Some(700), 2800),
        ("warp", Some(3000), 5000),
        ("proxy", None, 800),
        ("direct", Some(700), 800),
    ] {
        let got = super::probe::auto_limit(kind, floor.map(ms), ms(800));
        assert_eq!(got, ms(want), "{kind} {floor:?}");
    }
}

/// A TCP echo endpoint of the operator: it writes the address that it sees
/// for the peer, and closes.
async fn echo(says: &'static str) -> std::net::SocketAddr {
    use tokio::io::AsyncWriteExt as _;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.write_all(format!("{says}\n").as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    addr
}

fn file(extra: &str) -> String {
    format!(
        "networks:\n  home: direct\n  other: direct\ngroups:\n  egress: home*1, other*1\nhealth:\n  target: 192.0.2.1:443\n{extra}doors:\n  - listen: unix:/tmp/r.sock\n    via: egress\n"
    )
}

/// T-097 item 9: `health.egress` is operator input; each error names the key.
#[test]
fn route_config_health_egress_errors_name_the_key() {
    let ok = parse(&file("  egress:\n    home: 192.0.2.7:7=198.51.100.4\n")).unwrap();
    let checks = ok.health.as_ref().unwrap().egress_checks(&ok).unwrap();
    assert_eq!(
        checks["home"].1,
        "198.51.100.4".parse::<std::net::IpAddr>().unwrap()
    );
    let cases = [
        (
            "  egress:\n    nowhere: 192.0.2.7:7=198.51.100.4\n",
            "health.egress.nowhere",
        ),
        ("  egress:\n    home: 192.0.2.7:7\n", "health.egress.home"),
        (
            "  egress:\n    home: 192.0.2.7:7=not-an-ip\n",
            "health.egress.home",
        ),
        (
            "  egress:\n    home: 192.0.2.7=198.51.100.4\n",
            "health.egress.home",
        ),
        (
            "  egress:\n    home: 192.0.2.7:0=198.51.100.4\n",
            "health.egress.home",
        ),
    ];
    for (extra, key) in cases {
        let err = format!("{:#}", parse(&file(extra)).expect_err(key));
        assert!(err.contains(key), "{key}: {err}");
    }
}

/// T-097 item 9, T-098 item 3: a member whose echo names another address
/// leaves the pick in one round, and the group never falls back to direct.
#[tokio::test]
async fn route_health_wrong_egress_member_leaves_the_pick() {
    crate::test_host::need_loopback!();
    let (good, bad) = (echo("127.0.0.1").await, echo("203.0.113.5").await);
    let text = file(&format!(
        "  egress:\n    home: {good}=127.0.0.1\n    other: {bad}=127.0.0.1\n"
    ))
    .replace("192.0.2.1:443", &good.to_string());
    let router = Router::up(&parse(&text).unwrap()).await.unwrap();
    router.probe_round().await;
    let members = router.status()["groups"][0]["members"].clone();
    assert_eq!(members[0]["name"], "home");
    assert_eq!(members[0]["health"], "up");
    assert_eq!(members[1]["name"], "other");
    assert_eq!(members[1]["health"], "down", "the wrong egress");
    let target: Target = "example.com:443".parse().unwrap();
    for _ in 0..20 {
        let (member, _) = router.decide(0, &target).member.unwrap();
        assert_eq!(member, "home");
    }
}
