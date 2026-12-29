//! The start of a router whose WARP front door shows another key than the
//! pinned one (T-1018, GitHub #1078), against the stand-in API and edge.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pod_warp::key::DeviceKey;

use super::fail::{reason, Stage};
use super::start::{start, Options};
use crate::network::{BoxFuture, Caps, Class, Ctx, Failure, Link, Network};
use crate::networks::warp_tests::{echo, world, World};
use crate::router::control::Connector;
use crate::router::{parse, Config};

/// A network that fails after a time that is longer than one try of WARP.
struct Broken;

impl Network for Broken {
    fn scheme(&self) -> &'static str {
        "broken"
    }

    fn caps(&self) -> Caps {
        Caps::EGRESS_TCP
    }

    fn up<'a>(&'a self, _: &'a Ctx) -> BoxFuture<'a, anyhow::Result<Link>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            Err(Failure::new(crate::network::Stage::Connect, Class::Refused, "no login").into())
        })
    }
}

fn config(dir: &Path, more: &str) -> Config {
    let d = dir.display();
    parse(&format!(
        "networks:\n  w: warp\n{more}state_dir: {d}/state\ndoors:\n  - listen: unix:{d}/r.sock\n    via: w\n"
    ))
    .unwrap()
}

fn connector(world: &World) -> Connector {
    let make = world.maker();
    Arc::new(move |spec| match spec {
        "warp" => Ok(Arc::new(make()) as Arc<dyn Network>),
        _ => Ok(Arc::new(Broken) as Arc<dyn Network>),
    })
}

/// `n` keys that no record has.
fn wrong(n: usize) -> Vec<DeviceKey> {
    (0..n).map(|_| DeviceKey::generate().unwrap()).collect()
}

/// One try makes 5 handshakes (the first door, then 2 doors 2 times). With a
/// wrong key at the first 7, the second try or the third one opens the
/// session: with `--start-timeout`, and with the limit of a start that has
/// none. The device is the one of the first try.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_waits_for_the_right_key_of_warp() {
    crate::test_host::need_loopback!();
    for limit in [Some(Duration::from_secs(60)), None] {
        let world = world().await;
        let mut keys = wrong(7);
        keys.push(DeviceKey::generate().unwrap());
        world.edge.show(keys);
        // The record has the last key.
        world.api.serve_key(&world.edge.pem());
        let dir = tempfile::tempdir().unwrap();
        let opts = Options {
            start_timeout: limit,
            ..Options::default()
        };
        let running = start(&config(dir.path(), ""), opts, connector(&world))
            .await
            .unwrap_or_else(|e| panic!("{limit:?}: {e}"));
        assert!(world.edge.hellos() >= 8, "{limit:?}");
        assert_eq!(world.edge.tunnels(), 1, "{limit:?}");
        assert_eq!(world.api.devices(), 1, "{limit:?}");
        let way = running.router.ways["w"].clone();
        assert_eq!(echo(&*way.dial, b"after the key").await, b"after the key");
        running.stop().await;
    }
}

/// A key that stays wrong: the start tries until its limit, then it ends with
/// 69 and that cause, and no session opened. A stop signal and a network that
/// cannot come up end the wait at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_that_stays_wrong_ends_the_start_at_its_limit() {
    crate::test_host::need_loopback!();
    const LIMIT: Duration = Duration::from_secs(6);
    const LONG: Duration = Duration::from_secs(300);
    type Row = (
        &'static str,
        &'static str,
        Duration,
        bool,
        (i32, &'static str, &'static str),
    );
    let rows: [Row; 3] = [
        (
            "the limit",
            "",
            LIMIT,
            false,
            (69, reason::DOWN, "network:w"),
        ),
        ("a stop signal", "", LONG, true, (0, reason::STOPPED, "-")),
        (
            "another network",
            "  x: relay\n",
            LONG,
            false,
            (69, reason::DOWN, "network:x"),
        ),
    ];
    for (what, more, limit, stops, want) in rows {
        let world = world().await;
        world.edge.show(wrong(1));
        let dir = tempfile::tempdir().unwrap();
        let (stop, cancel) = tokio::sync::watch::channel(false);
        let opts = Options {
            start_timeout: Some(limit),
            cancel: Some(cancel),
            ..Options::default()
        };
        let at = Instant::now();
        let (config, connect) = (config(dir.path(), more), connector(&world));
        let starts = start(&config, opts, connect);
        let stopper = async {
            // The first try ended: the second one shows it.
            while stops && world.edge.hellos() < 6 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            stop.send_replace(stops);
        };
        let (made, ()) = tokio::join!(starts, stopper);
        let Err(err) = made else {
            panic!("{what}: the start passed");
        };
        let took = at.elapsed();
        assert_eq!(
            (err.code, err.reason, &*err.resource),
            want,
            "{what}: {err}"
        );
        assert_eq!(
            world.edge.tunnels(),
            0,
            "{what}: a session with a wrong key"
        );
        assert!(took < LONG / 4, "{what}: {took:?}");
        if limit == LIMIT {
            assert_eq!(err.stage, Stage::Network);
            assert!(err.detail.contains("is not the pinned key"), "{err}");
            assert!(took + Duration::from_secs(1) >= limit, "{what}: {took:?}");
            assert!(world.edge.hellos() >= 10, "{what}: one try only");
        }
    }
}
