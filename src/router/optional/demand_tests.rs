//! `start: on-demand` over the networks of [`super::super::lab`]. The time is paused.

use std::sync::atomic::Ordering;

use tokio::io::AsyncReadExt as _;

use super::super::lab::*;
use super::*;
use crate::network::{Class, Stage};
use crate::router::{parse, Router};

/// `warp` opens on demand. The second door takes no fallback.
fn file(fallback: &str) -> String {
    format!("networks:\n  out: direct\n  warp: warp\noptional:\n  warp: {fallback}\nstart:\n  warp: on-demand\ndoors:\n  - listen: unix:/tmp/a.sock\n    via: warp\n  - listen: unix:/tmp/b.sock\n    via: warp\n    fallback: reject\n")
}

fn state(router: &Router) -> String {
    row(router, "warp")["state"].as_str().unwrap().to_string()
}

/// A flow of the door `n`: its way or its failure, and its time.
async fn timed(router: &Router, n: usize) -> (Result<String, Class>, u128) {
    let target: Target = TARGET.parse().unwrap();
    let start = Instant::now();
    let end = start + Duration::from_secs(20);
    let done = router.doors[n].dial.dial(&target, end).await;
    let took = start.elapsed().as_millis();
    let mut io = match done {
        Ok(conn) => conn.io,
        Err(e) => return (Err(e.class), took),
    };
    let mut label = String::new();
    loop {
        match io.read_u8().await.unwrap() {
            b'|' => return (Ok(label), took),
            byte => label.push(char::from(byte)),
        }
    }
}

/// Nothing opens the network before the first flow: no time, no status, no check. The
/// first flows wait for it, and each one takes it. A UDP flow asks too.
#[tokio::test(start_paused = true)]
async fn the_first_flow_opens_the_network() {
    for udp in [false, true] {
        let lab = Lab::new([Act::After(Duration::from_millis(630))]);
        let router = lab.router(&file("out")).await;
        sleep(3600).await;
        assert_eq!((lab.starts(), state(&router).as_str()), (0, "idle"));
        let idle = row(&router, "warp");
        assert_eq!(idle["fallback_in_use"], false);
        assert_eq!(idle["way"]["now"], "warp");
        assert_eq!(idle["up"], serde_json::Value::Null);
        assert_eq!(lab.checks.load(Ordering::SeqCst), 0);
        if udp {
            assert!(router.doors[0].dial.carries_udp());
            router.doors[0].dial.datagrams().await.unwrap();
            assert_eq!(*lab.sockets.lock().unwrap(), ["warp"]);
        } else {
            let later = async {
                tokio::time::sleep(Duration::from_millis(400)).await;
                timed(&router, 1).await
            };
            let (first, second) = tokio::join!(timed(&router, 0), later);
            assert_eq!(first.0, Ok("warp".into()));
            assert!((630..700).contains(&first.1), "{first:?}");
            assert_eq!(second.0, Ok("warp".into()));
            assert!(second.1 < 300, "{second:?}");
        }
        assert_eq!((lab.starts(), state(&router).as_str()), (1, "up"));
        assert_eq!(timed(&router, 0).await.1, 0);
    }
}

/// A network that needs longer costs the first flows one second, and the later ones
/// nothing: the fallback, or the refusal of a door with no fallback and of `reject`.
#[tokio::test(start_paused = true)]
async fn a_slow_network_costs_one_second() {
    for fallback in ["out", "reject"] {
        let lab = Lab::new([Act::After(Duration::from_secs(5))]);
        let router = lab.router(&file(fallback)).await;
        let other = match fallback {
            "out" => Ok("out".to_string()),
            _ => Err(Class::Policy),
        };
        let (first, strict) = tokio::join!(timed(&router, 0), timed(&router, 1));
        assert_eq!(first.0, other);
        assert_eq!(strict.0, Err(Class::Policy));
        for (_, took) in [&first, &strict] {
            assert!((1000..1050).contains(took), "{fallback}: {took}");
        }
        assert_eq!(timed(&router, 0).await, (other, 0));
        assert_eq!(timed(&router, 1).await, (Err(Class::Policy), 0));
        sleep(1).await;
        assert_eq!(row(&router, "warp")["way"]["refused"], fallback == "reject");
        until(&router, "up").await;
        assert_eq!(timed(&router, 1).await, (Ok("warp".into()), 0));
        let seen = lab.out_targets.lock().unwrap().clone();
        let flows = seen.iter().filter(|target| *target == TARGET).count();
        assert_eq!(flows, if fallback == "out" { 2 } else { 0 });
    }
}

/// The network is idle again after the time of the key with no flow. An open flow keeps it.
/// The next flow opens it, with no wait to be stable.
#[tokio::test(start_paused = true)]
async fn an_unused_network_ends() {
    let lab = Lab::new([]);
    let text = file("out").replace("doors:\n", "idle:\n  warp: 10m\ndoors:\n");
    let router = lab.router(&text).await;
    let (mut io, _) = open(&router).await.unwrap();
    sleep(5000).await;
    assert_eq!(state(&router), "up");
    echoes(&mut io).await;
    drop(io);
    sleep(590).await;
    assert_eq!(state(&router), "up");
    sleep(15).await;
    assert_eq!(state(&router), "idle");
    assert_eq!(lab.closed.load(Ordering::SeqCst), 1);
    let checks = lab.checks.load(Ordering::SeqCst);
    sleep(3600).await;
    assert_eq!(lab.starts(), 1);
    assert_eq!(lab.checks.load(Ordering::SeqCst), checks);
    assert_eq!(timed(&router, 1).await.0, Ok("warp".into()));
    assert_eq!(lab.starts(), 2);
}

/// A network that does not come up is not tried for ever when no flow asks for it. A loss
/// while it is in use is as for each optional network.
#[tokio::test(start_paused = true)]
async fn the_tries_end_with_the_flows() {
    let fail = Act::Fail(Stage::Warp, Class::Unavailable, "scripted");
    let lab = Lab::new(vec![fail; 1000]);
    let router = lab.router(&file("out")).await;
    let (way, took) = timed(&router, 0).await;
    assert_eq!(way, Ok("out".into()));
    assert!(took < 50, "a failure is no reason to wait: {took}");
    sleep(200).await;
    assert_eq!(state(&router), "down");
    sleep(400).await;
    assert_eq!(state(&router), "idle");
    let starts = lab.starts();
    assert!(starts > 5);
    sleep(3600).await;
    assert_eq!(lab.starts(), starts);

    lab.script.lock().unwrap().clear();
    let (_io, way) = open(&router).await.unwrap();
    assert_eq!(way, "warp");
    lab.dead.store(true, Ordering::SeqCst);
    until(&router, "down").await;
    assert_eq!(timed(&router, 0).await, (Ok("out".into()), 0));
}

/// The probe of a group does not open the network, nor does another dial of the router. A flow that the group gives it does.
/// `--reconnect` opens it, and a rotate needs it up.
#[tokio::test(start_paused = true)]
async fn a_probe_opens_nothing() {
    let text = "networks:\n  out: direct\n  warp: warp\ngroups:\n  g: warp*1, out*1\noptional:\n  warp: reject\nstart:\n  warp: on-demand\ndoors:\n  - listen: unix:/tmp/a.sock\n    via: g\n";
    let lab = Lab::new([]);
    let router = lab.router(text).await;
    for _ in 0..5 {
        router.probe_round().await;
    }
    assert_eq!(lab.starts(), 0);
    router.groups[0].1.pin(Some("warp")).unwrap();
    assert_eq!(timed(&router, 0).await.0, Ok("warp".into()));

    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    let ask = async |verb: &str| {
        let route = format!("/route/{verb}");
        router.handle("POST", &route, br#"{"member":"warp"}"#).await
    };
    // A dial that is no flow of a guest or a door: the control of another network.
    let target: Target = TARGET.parse().unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let other = router.ways["warp"].dial.dial(&target, end).await;
    assert!(other.is_ok(), "it takes the fallback");
    assert_eq!((lab.starts(), state(&router).as_str()), (0, "idle"));
    assert_eq!(ask("rotate").await.unwrap_err().code, 409);
    let status = ask("reconnect").await.unwrap();
    assert!(status["note"].to_string().contains("opens now"));
    until(&router, "up").await;
}

/// Each wrong entry names its key.
#[test]
fn a_wrong_entry_names_its_key() {
    let good = file("out");
    parse(&good).unwrap();
    for (old, new, want) in [
        ("  warp: on-demand", "  warp: later", "start.warp"),
        (
            "  warp: on-demand",
            "  out: on-demand",
            "start.out: only a network",
        ),
        ("doors:\n", "idle:\n  warp: 5s\ndoors:\n", "idle.warp"),
        (
            "doors:\n",
            "idle:\n  out: 5m\ndoors:\n",
            "idle.out: it needs start.out",
        ),
        (
            "on-demand\n",
            "now\nidle:\n  warp: 5m\n",
            "idle.warp: it needs",
        ),
    ] {
        let e = format!("{:#}", parse(&good.replacen(old, new, 1)).unwrap_err());
        assert!(e.contains(want), "{new}: {e}");
    }
}

/// A network that no flow asks for starts no new try, also while its starts hang.
#[tokio::test(start_paused = true)]
async fn hung_starts_stop_after_the_idle_time() {
    let lab = Lab::new(vec![Act::Hang; 100]);
    let text = file("out").replace("doors:\n", "idle:\n  warp: 30s\ndoors:\n");
    let router = lab.router(&text).await;
    assert_eq!(timed(&router, 0).await.0, Ok("out".into()));
    sleep(600).await;
    assert_eq!(state(&router), "idle", "{} starts", lab.starts());
}
