//! The tests of a network that can fail, over the networks of [`super::lab`].
//! The time is paused.

use std::sync::atomic::AtomicUsize;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::lab::*;
use super::*;
use crate::network::{recv_from, send_to, BoxFuture, Caps, Class, Ctx, Link, Network, Target};
use crate::router::control::Connector;
use crate::router::guest::guard::Guard;
use crate::router::guest::kit::{at, names, within};
use crate::router::{parse, Router};

/// The router is ready while the network hangs, with no wait. A try that
/// never ends is given up, and the next one brings the network up: new
/// flows take it, and a flow that is open on the fallback goes on.
#[tokio::test(start_paused = true)]
async fn the_router_is_ready_while_a_network_hangs() {
    let lab = Lab::new([Act::Hang, Act::After(Duration::from_secs(20))]);
    let start = Instant::now();
    let router = lab.router(&file("out")).await;
    assert_eq!(start.elapsed(), Duration::ZERO, "the start waits");
    let (mut old, label) = open(&router).await.unwrap();
    assert_eq!(label, "out");
    let first = row(&router, "warp");
    assert_eq!(first["state"], "starting", "{first}");
    assert_eq!(first["up"], false);
    assert_eq!(first["reason"], Value::Null);
    assert_eq!(
        (&first["fallback"], &first["fallback_in_use"]),
        (&json!("out"), &json!(true))
    );
    until(&router, "down").await;
    assert_eq!(start.elapsed().as_secs(), TRY_LIMIT.as_secs());
    let text = row(&router, "warp")["reason"].to_string();
    assert!(text.contains("no answer in 120 s"), "{text}");
    until(&router, "up").await;
    assert_eq!(carrier(&router).await, "warp");
    echoes(&mut old).await;
    let up = row(&router, "warp");
    assert_eq!((&up["up"], &up["health"]), (&json!(true), &json!("up")));
    assert_eq!(up["fallback_in_use"], false);
    assert_eq!(up["tries"], 2);
    // A network with no entry keeps its keys.
    assert!(row(&router, "out").get("state").is_none());
}

/// A network that fails is tried again with a wait that grows, always with
/// the same state directory. The status has the reason in fixed words: no
/// part of the text of the error.
#[tokio::test(start_paused = true)]
async fn a_failed_network_is_tried_again_with_its_state_directory() {
    let fail = Act::Fail(
        Stage::Warp,
        Class::Unavailable,
        "wss://token@relay.example/s?k=v refused",
    );
    let lab = Lab::new([fail.clone(), fail.clone(), fail]);
    let dir = tempfile::tempdir().unwrap();
    let text = format!("{}state_dir: {}\n", file("out"), dir.path().display());
    let start = Instant::now();
    let router = lab.router(&text).await;
    until(&router, "down").await;
    let down = row(&router, "warp");
    assert_eq!(down["reason"], "the start failed: warp unavailable");
    let status = router.status().to_string();
    assert!(
        !status.contains("relay.example") && !status.contains("token"),
        "{status}"
    );
    assert_eq!(carrier(&router).await, "out");
    until(&router, "up").await;
    // 1 s, 2 s and 4 s, each with the factor 0.5 to 1.5.
    let took = start.elapsed().as_millis();
    assert!((3_500..10_700).contains(&took), "{took} ms");
    assert_eq!(carrier(&router).await, "warp");
    assert_eq!(row(&router, "warp")["tries"], 4);
    let starts = lab.starts.lock().unwrap().clone();
    assert_eq!(starts, vec![Some(dir.path().join("warp")); 4]);
}

/// The loss that the network itself knows: its flows end with a reset at
/// once, new flows take the fallback, and they go back only after the
/// network was up with no break for 30 s. The flows of the fallback go on.
#[tokio::test(start_paused = true)]
async fn a_lost_network_resets_its_flows_and_comes_back_when_it_is_stable() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    let (mut flow, label) = open(&router).await.unwrap();
    assert_eq!(label, "warp");
    // A session that is replaced in some seconds is no loss.
    lab.dead.store(true, Ordering::SeqCst);
    sleep(10).await;
    lab.dead.store(false, Ordering::SeqCst);
    sleep(3).await;
    echoes(&mut flow).await;
    lab.dead.store(true, Ordering::SeqCst);
    let took = until(&router, "down").await;
    assert!(took <= LOST_AFTER + Duration::from_secs(2), "{took:?}");
    let now = Instant::now();
    let err = flow.read_u8().await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionReset);
    let err = flow.write_all(b"x").await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionReset);
    assert_eq!(now.elapsed(), Duration::ZERO, "the flow hangs");
    let (mut kept, label) = open(&router).await.unwrap();
    assert_eq!(label, "out");
    assert_eq!(
        row(&router, "warp")["reason"],
        "it has no open session; it is up again, not stable yet"
    );
    assert_eq!(lab.closed.load(Ordering::SeqCst), 1, "the lost link closes");
    lab.dead.store(false, Ordering::SeqCst);
    sleep(20).await;
    // A break of 1 s starts the 30 s again.
    lab.dead.store(true, Ordering::SeqCst);
    sleep(2).await;
    lab.dead.store(false, Ordering::SeqCst);
    let again = Instant::now();
    while again.elapsed() < Duration::from_secs(28) {
        assert_eq!(carrier(&router).await, "out", "{:?}", again.elapsed());
        sleep(1).await;
    }
    until(&router, "up").await;
    let back = again.elapsed();
    assert!(back <= Duration::from_secs(33), "{back:?}");
    assert_eq!(carrier(&router).await, "warp");
    echoes(&mut kept).await;
}

/// A network that sends nothing back and does not know it: three failed
/// checks are a loss. A dial in progress on it ends too. A network that
/// comes up and fails its checks does not get the flows.
#[tokio::test(start_paused = true)]
async fn failed_checks_are_a_loss() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(1).await;
    router
        .control
        .optional("warp")
        .unwrap()
        .set_stable(Duration::from_secs(12));
    lab.fails_checks.store(true, Ordering::SeqCst);
    lab.hangs.store(true, Ordering::SeqCst);
    let start = Instant::now();
    let err = open(&router).await.err().expect("a dial on a dead network");
    assert_eq!(err.class, Class::Unavailable, "{err}");
    let took = start.elapsed();
    assert!(
        took < CHECK_EVERY + Duration::from_secs(4),
        "the dial hangs: {took:?}"
    );
    assert_eq!(row(&router, "warp")["state"], "down");
    let reason = row(&router, "warp")["reason"].to_string();
    assert!(reason.starts_with("\"its checks failed"), "{reason}");
    lab.hangs.store(false, Ordering::SeqCst);
    for _ in 0..60 {
        assert_eq!(carrier(&router).await, "out");
        sleep(1).await;
    }
    assert!(lab.starts() > 2, "a link that is not stable is replaced");
    lab.fails_checks.store(false, Ordering::SeqCst);
    let took = until(&router, "up").await;
    assert!(took >= Duration::from_secs(12), "{took:?}");
    assert_eq!(carrier(&router).await, "warp");
}

/// A failed check is no loss while a flow gets bytes: the uplink is loaded,
/// not dead. With no byte it is a loss.
#[tokio::test(start_paused = true)]
async fn a_network_that_carries_bytes_is_not_lost() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    let (mut flow, _) = open(&router).await.unwrap();
    // The fake check fails at once: a byte must come while it runs.
    lab.slow_checks.store(true, Ordering::SeqCst);
    lab.fails_checks.store(true, Ordering::SeqCst);
    // Longer than the time to the next check with traffic.
    for _ in 0..400 {
        echoes(&mut flow).await;
        sleep(1).await;
    }
    assert_eq!(row(&router, "warp")["state"], "up");
    assert!(lab.checks.load(Ordering::SeqCst) >= 2);
    // The stream stops: that asks for a check.
    let took = until(&router, "down").await;
    assert!(took < Duration::from_secs(30), "{took:?}");
}

/// The host has no network: the control over the fallback fails too, and the
/// network keeps its flows. The loss comes when only the network is out.
#[tokio::test(start_paused = true)]
async fn an_outage_of_the_host_is_no_loss() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(1).await;
    let (mut flow, _) = open(&router).await.unwrap();
    for session in [true, false] {
        lab.host_out.store(true, Ordering::SeqCst);
        lab.fails_checks.store(true, Ordering::SeqCst);
        // Row 1: the session stays. Row 2: it closes too.
        lab.dead.store(!session, Ordering::SeqCst);
        let before = lab.checks.load(Ordering::SeqCst);
        let stalled = stall(&lab, &router);
        sleep(90).await;
        assert!(lab.checks.load(Ordering::SeqCst) > before + 3, "no check");
        drop(stalled);
        lab.host_out.store(false, Ordering::SeqCst);
        // A new session takes some seconds after the outage.
        sleep(1).await;
        lab.fails_checks.store(false, Ordering::SeqCst);
        lab.dead.store(false, Ordering::SeqCst);
        sleep(20).await;
        assert_eq!(row(&router, "warp")["state"], "up", "session {session}");
        echoes(&mut flow).await;
    }
    lab.dead.store(true, Ordering::SeqCst);
    until(&router, "down").await;
}

/// The time of a frozen process is not a time of a stable network. The last
/// word before new flows go back is a check that passed after the wait.
#[tokio::test(start_paused = true)]
async fn the_wait_for_a_stable_network_needs_a_check_after_it() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    let lose = async || {
        until(&router, "up").await;
        sleep(1).await;
        lab.dead.store(true, Ordering::SeqCst);
        until(&router, "down").await;
        lab.dead.store(false, Ordering::SeqCst);
        sleep(3).await;
    };
    lose().await;
    tokio::time::advance(Duration::from_secs(300)).await;
    let took = until(&router, "up").await;
    assert!(took >= Duration::from_secs(25), "after a freeze: {took:?}");
    lose().await;
    sleep(22).await;
    lab.fails_checks.store(true, Ordering::SeqCst);
    for _ in 0..60 {
        assert_eq!(row(&router, "warp")["state"], "down");
        sleep(1).await;
    }
}

/// `--reconnect` of a network that is not up says what goes on, and it
/// leaves nothing behind that cuts a later wait.
#[tokio::test(start_paused = true)]
async fn a_reconnect_says_what_goes_on() {
    let fail = Act::Fail(Stage::Warp, Class::Unavailable, "scripted");
    let lab = Lab::new([Act::After(Duration::from_secs(4)), fail]);
    let router = lab.router(&file("out")).await;
    let reconnect = async || {
        let body = br#"{"member":"warp"}"#;
        let status = router.handle("POST", "/route/reconnect", body).await;
        status.unwrap()["note"].to_string()
    };
    sleep(1).await;
    assert!(reconnect().await.contains("a try runs now"));
    until(&router, "up").await;
    sleep(1).await;
    lab.dead.store(true, Ordering::SeqCst);
    until(&router, "down").await;
    lab.dead.store(false, Ordering::SeqCst);
    // The next try is the one that fails: the wait after it is a whole one.
    let starts = lab.starts();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(lab.starts(), starts, "a stored word cut the wait");
    assert!(reconnect().await.contains("the next try starts now"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(lab.starts(), starts + 1);
    assert!(reconnect().await.contains("it is up again"));
    let status = router.status();
    assert!(status.get("note").is_none(), "only the answer has it");
}

/// A reconnect that waited for another one looks again: the network was lost
/// since, so it makes no link. The first one closes its late link.
#[tokio::test(start_paused = true)]
async fn a_reconnect_of_a_network_that_was_lost_since_is_refused() {
    let lab = Lab::new([Act::Up, Act::After(Duration::from_secs(40))]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(1).await;
    let body = br#"{"member":"warp"}"#;
    let ask = || router.handle("POST", "/route/reconnect", body);
    let lose = async {
        sleep(1).await;
        lab.dead.store(true, Ordering::SeqCst);
        until(&router, "down").await;
        let starts = lab.starts();
        lab.dead.store(false, Ordering::SeqCst);
        starts
    };
    let (first, second, starts) = tokio::join!(ask(), ask(), lose);
    assert_eq!(first.unwrap_err().code, 502);
    assert_eq!(second.unwrap_err().code, 409);
    // The start, the first reconnect, and the one try after the loss.
    assert!(
        starts <= 3 && lab.starts() == 3,
        "{starts} {}",
        lab.starts()
    );
}

/// A start that is given up while `warp` registers a device goes on until
/// the device is saved, and its link closes: after the failure of a network
/// beside it, needed or optional, and at a stop.
#[tokio::test(start_paused = true)]
async fn a_registration_is_not_cut() {
    let second = Duration::from_secs(1);
    for (case, optional, stop) in [
        ("needed", false, false),
        ("optional", true, false),
        ("stop", true, true),
    ] {
        for saves in [true, false] {
            let act = if saves { Act::After(second) } else { Act::Hang };
            let lab = Lab::new([act]);
            lab.unsaved.store(true, Ordering::SeqCst);
            lab.others_fail.store(!stop, Ordering::SeqCst);
            let mut text = file("out");
            if !optional {
                text = text.replace(
                    "optional:
  warp: out
",
                    "",
                );
            }
            let config = parse(&text).unwrap();
            let start = Instant::now();
            let up = Router::up_with(&config, lab.connector()).await;
            assert_eq!(up.is_ok(), stop, "{case}");
            if let Ok(router) = up {
                let halted = router.live.halt();
                halted.join(Instant::now() + second).await;
                settled().await;
            }
            // One that never ends does not hold the end for long.
            assert!(start.elapsed() <= Duration::from_secs(4), "{case}");
            let closed = lab.closed.load(Ordering::SeqCst);
            assert_eq!(closed, usize::from(saves), "{case}, saves {saves}");
        }
    }
}

/// The check of the network itself stays away when the user turned the exit
/// check off, and the one of the operator goes first.
#[test]
fn the_exit_check_of_warp_can_be_off() {
    use super::task::{choose, Check};
    let own = Warp(Lab::new([])).egress_check();
    let target: Target = TARGET.parse().unwrap();
    let echo = Some((target.clone(), "192.0.2.1".parse().unwrap()));
    let kind = |check| match check {
        Check::Echo(..) => "echo",
        Check::Own(_) => "own",
        Check::Connect(_) => "connect",
        Check::None => "none",
    };
    let connect = Some(target);
    assert_eq!(
        kind(choose(echo, own.clone(), true, connect.clone())),
        "echo"
    );
    assert_eq!(
        kind(choose(None, own.clone(), true, connect.clone())),
        "own"
    );
    assert_eq!(kind(choose(None, own.clone(), false, connect)), "connect");
    assert_eq!(kind(choose(None, own, false, None)), "none");
}

/// A network with no check of its own gets a TCP connect. With no target of
/// the operator, a connect that never passed is no evidence.
#[tokio::test(start_paused = true)]
async fn a_connect_is_the_check_of_each_other_network() {
    let health = "health:\n  target: 192.0.2.1:443\n";
    let rows = [
        // The keys of the file, passed first, lost.
        ("", true, true),
        ("", false, false),
        (health, false, true),
        ("probe: off\n", true, false),
    ];
    for (keys, passes, lost) in rows {
        let lab = Lab::new([]);
        lab.hangs.store(!passes, Ordering::SeqCst);
        let text = file("out").replace("warp: warp", "warp: socks5h://127.0.0.1:9");
        let router = lab.router(&format!("{text}{keys}")).await;
        until(&router, "up").await;
        sleep(1).await;
        let stalled = stall(&lab, &router);
        sleep(30).await;
        // A loss lasts: the network is up at once again, and its checks fail.
        for _ in 0..60 {
            let state = row(&router, "warp")["state"].clone();
            let want = if lost { "down" } else { "up" };
            assert_eq!(state, want, "{keys:?} passes {passes}");
            sleep(1).await;
        }
        drop(stalled);
        until(&router, "up").await;
        assert_eq!(carrier(&router).await, "proxy");
    }
}

/// `reject`: each flow is refused as a rule refuses it, TCP and UDP.
#[tokio::test(start_paused = true)]
async fn the_fallback_reject_refuses_each_flow() {
    let lab = Lab::new([Act::After(Duration::from_secs(9))]);
    let router = lab.router(&file("reject")).await;
    let dial = &router.doors[0].dial;
    let name: Target = TARGET.parse().unwrap();
    assert!(dial.carries_udp(), "a refusal is not a lack of UDP");
    for err in [
        open(&router).await.err().unwrap(),
        dial.datagrams().await.err().unwrap(),
        dial.datagrams_to(&name).await.err().unwrap(),
    ] {
        assert_eq!(err.class, Class::Policy, "{err}");
    }
    until(&router, "up").await;
    assert_eq!(carrier(&router).await, "warp");
}

/// UDP takes the way of TCP, with the capability of that way. The socket of
/// a lost network ends with a reset.
#[tokio::test(start_paused = true)]
async fn udp_follows_the_network_in_use() {
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    let router = lab.router(&file("out")).await;
    let dial = router.ways["warp"].dial.clone();
    assert!(!dial.carries_udp(), "the fallback carries no UDP");
    let err = dial.datagrams().await.unwrap_err();
    assert_eq!(err.class, Class::Unsupported, "{err}");
    until(&router, "up").await;
    assert!(dial.carries_udp());
    let socket = dial.datagrams().await.unwrap();
    let to = at("192.0.2.7", 53);
    let mut buf = [0u8; 16];
    send_to(&*socket, b"query", to).await.unwrap();
    assert_eq!(recv_from(&*socket, &mut buf).await.unwrap(), (5, to));
    let receive = tokio::spawn(async move {
        let mut buf = [0u8; 16];
        let err = recv_from(&*socket, &mut buf).await.unwrap_err();
        (err.kind(), send_to(&*socket, b"x", to).await)
    });
    lab.dead.store(true, Ordering::SeqCst);
    let (kind, sent) = receive.await.unwrap();
    assert_eq!(kind, std::io::ErrorKind::ConnectionReset);
    assert_eq!(
        sent.unwrap_err().kind(),
        std::io::ErrorKind::ConnectionReset
    );
    assert!(!dial.carries_udp());
}

/// A group whose optional member refuses (the fallback `reject`): the other
/// members take the flows, whatever the weights, and the group refuses none.
#[tokio::test(start_paused = true)]
async fn a_member_that_refuses_takes_no_flow_of_its_group() {
    let text = "networks:\n  out: direct\n  warp: warp\n  wg: socks5h://127.0.0.1:9\ngroups:\n  g: warp*99, out*1\noptional:\n  warp: wg\n  wg: reject\npolicies:\n  g: weighted\nprobe: off\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: g\n";
    let lab = Lab::new([Act::After(Duration::from_secs(9))]);
    lab.holds_proxy.store(true, Ordering::SeqCst);
    let router = lab.router(text).await;
    let wg = router.control.optional("wg").unwrap();
    let group = |key: &str| router.status()["groups"][0][key].clone();
    // Neither is up: the fallback of the fallback refuses.
    for _ in 0..30 {
        assert_eq!(carrier(&router).await, "out");
    }
    assert_eq!(group("refused"), 0);
    assert_eq!(group("members")[0]["health"], "down");
    // The fallback carries flows: the member takes them.
    lab.holds_proxy.store(false, Ordering::SeqCst);
    while wg.state() != State::Up {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut seen = String::new();
    for _ in 0..30 {
        seen = carrier(&router).await;
        if seen == "proxy" {
            break;
        }
    }
    assert_eq!(seen, "proxy");
    until(&router, "up").await;
    assert_eq!(group("members")[0]["health"], "up");
}

/// A quiet network costs few checks: one each 5 min.
#[tokio::test(start_paused = true)]
async fn an_idle_network_gets_few_checks() {
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    let (_idle, _) = open(&router).await.unwrap();
    sleep(3600).await;
    let checks = lab.checks.load(Ordering::SeqCst);
    assert!((11..=14).contains(&checks), "{checks}");
}

/// The tries of a network that stays down do not write the ready file.
#[tokio::test(start_paused = true)]
async fn the_tries_alone_write_no_ready_file() {
    use crate::router::life::start::{start, Options};
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("ready.json");
    let text = file("out").replace("/tmp/r.sock", &format!("{}/r.sock", dir.path().display()));
    let fail = Act::Fail(Stage::Warp, Class::Unavailable, "scripted");
    // The time runs on while a thread writes the file: many tries.
    let lab = Lab::new(vec![fail; 5000]);
    let opts = Options {
        ready_file: Some(ready.clone()),
        ..Options::default()
    };
    let running = start(&parse(&text).unwrap(), opts, lab.connector())
        .await
        .unwrap();
    let seq = || -> u64 {
        let text = std::fs::read_to_string(&ready).unwrap();
        serde_json::from_str::<Value>(&text).unwrap()["seq"]
            .as_u64()
            .unwrap()
    };
    until(&running.router, "down").await;
    sleep(10).await;
    let (before, starts) = (seq(), lab.starts());
    sleep(120).await;
    assert!(lab.starts() >= starts + 2, "{} tries", lab.starts());
    assert_eq!(seq(), before);
    running.stop().await;
}

/// A group as the fallback: its pick carries the flows.
#[tokio::test(start_paused = true)]
async fn a_group_is_a_fallback() {
    let text = "networks:\n  a: direct\n  b: direct\n  warp: warp\ngroups:\n  both: a*1, b*1\n  mine: warp*1\noptional:\n  warp: both\nprobe: off\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: mine\n";
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    let router = lab.router(text).await;
    for _ in 0..4 {
        assert_eq!(carrier(&router).await, "out");
    }
    let flows = |group: usize| -> u64 {
        let status = router.status();
        let members = status["groups"][group]["members"].as_array().unwrap();
        members.iter().map(|m| m["flows"].as_u64().unwrap()).sum()
    };
    assert_eq!((flows(0), flows(1)), (4, 4), "the pick of the fallback");
    until(&router, "up").await;
    assert_eq!(carrier(&router).await, "warp");
    assert_eq!((flows(0), flows(1)), (4, 5));
}

/// Each refused file, with the words that name the fault.
#[test]
fn a_bad_optional_entry_is_a_fault_of_the_file() {
    let head = "networks:\n  out: direct\n  warp: warp\n  wg: warp\n  far: peer:SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU/ssh\ngroups:\n  egress: warp*1, out*1\n  plain: out*1\n  links: far*1\n";
    let tail = "doors:\n  - listen: unix:/tmp/r.sock\n    via: warp\n";
    let rows = [
        ("  none: out\n", "optional.none: not a network"),
        ("  plain: out\n", "optional.plain: not a network"),
        ("  warp: none\n", "optional.warp: \"none\" is not a network"),
        ("  warp: \"\"\n", "optional.warp: \"\" is not a network"),
        ("  warp: warp\n", "optional.warp: the network is its own"),
        ("  warp: wg\n  wg: warp\n", "warp -> wg -> warp"),
        ("  warp: egress\n", "warp -> egress -> warp"),
        (
            "  wg: egress\n  warp: wg\n",
            "optional.warp: the fallback leads back to the network (warp -> wg -> egress -> warp)",
        ),
        ("  warp: far\n", "its fallback far dials a peer"),
        ("  warp: links\n", "its fallback links dials a peer"),
        ("  far: out\n", "far dials a peer"),
    ];
    for (entries, want) in rows {
        let text = format!("{head}optional:\n{entries}{tail}");
        let err = parse(&text).err().unwrap_or_else(|| panic!("{entries}"));
        assert!(format!("{err:#}").contains(want), "{entries}: {err:#}");
    }
    for good in [
        "  warp: out\n  wg: warp\n",
        "  wg: egress\n",
        "  far: reject\n",
    ] {
        let config = parse(&format!("{head}optional:\n{good}{tail}")).unwrap();
        Router::plan(&config).unwrap();
    }
}

/// A fault of the spec or of a file that the spec names ends the start with
/// 78, also for an optional network. A fault of the stored WARP device and
/// each other failure do not end it.
#[tokio::test(start_paused = true)]
async fn a_fault_of_the_file_ends_the_start() {
    for (stage, class, ends) in [
        (Stage::Connect, Class::Config, true),
        (Stage::Warp, Class::Config, false),
        (Stage::Connect, Class::Unavailable, false),
    ] {
        let lab = Lab::new([Act::Fail(stage, class, "scripted")]);
        let config = parse(&file("out")).unwrap();
        let up = Router::up_with(&config, lab.connector()).await;
        assert_eq!(up.is_err(), ends, "{stage} {class}");
        if let Err(e) = up {
            assert_eq!(crate::exit::code_of(&e), 78, "{e:#}");
            assert!(format!("{e:#}").contains("networks.warp"), "{e:#}");
        }
    }
}

/// The needed networks come up at the same time. The failure that the start
/// reports is the first one by name, not the first one in time.
#[tokio::test(start_paused = true)]
async fn needed_networks_come_up_side_by_side() {
    let text = "networks:\n  a: direct\n  b: direct\n  c: direct\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: a\n";
    /// Up, or a failure, after some seconds.
    struct Slow(u64, bool);
    impl Network for Slow {
        fn scheme(&self) -> &'static str {
            "slow"
        }
        fn caps(&self) -> Caps {
            Caps::EGRESS_TCP
        }
        fn up<'a>(&'a self, ctx: &'a Ctx) -> BoxFuture<'a, Result<Link>> {
            Box::pin(async move {
                sleep(self.0).await;
                match self.1 {
                    true => Plain(Lab::new([])).up(ctx).await,
                    false => bail!("slow"),
                }
            })
        }
    }
    for (fails, took, want) in [(false, 3, None), (true, 3, Some("networks.b"))] {
        let next = AtomicUsize::new(0);
        let connect: Connector = Arc::new(move |_| {
            // `c` fails first in time, `b` is first by name.
            let n = next.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(Slow([2, 3, 1][n], n == 0 || !fails)) as Arc<dyn Network>)
        });
        let start = Instant::now();
        let up = Router::up_with(&parse(text).unwrap(), connect).await;
        assert_eq!(start.elapsed().as_secs(), took);
        let err = up.err().map(|e| format!("{e:#}"));
        assert_eq!(err.is_some(), want.is_some());
        if let (Some(err), Some(want)) = (err, want) {
            assert!(err.contains(want), "{err}");
        }
    }
}

/// The verbs of the control socket. Not up: a rotate is refused, and a
/// reconnect starts the next try now. Up: a reconnect makes a new link, and
/// a loss ends the flows of both links. A removal needs that nothing uses
/// the network, also as a fallback, and it ends the try that runs.
#[tokio::test(start_paused = true)]
async fn the_verbs_know_a_network_that_is_not_up() {
    let fail = Act::Fail(Stage::Warp, Class::Unavailable, "scripted");
    let lab = Lab::new(vec![fail; 12]);
    let text = file("out").replace("    via: warp\n", "    via: out\n");
    let text = text.replace("  out: direct\n", "  out: direct\n  spare: direct\n");
    let text = text.replace("  warp: out\n", "  warp: spare\n");
    let router = lab.router(&text).await;
    let ask = async |verb: &str, body: &str| {
        let route = format!("/route/{verb}");
        router.handle("POST", &route, body.as_bytes()).await
    };
    // The waits are 15 s or more after some tries.
    while lab.starts() < 8 {
        sleep(1).await;
    }
    let err = ask("rotate", r#"{"member":"warp"}"#).await.unwrap_err();
    assert_eq!(err.code, 409, "{err}");
    assert!(err.text.contains("not up"), "{err}");
    lab.script.lock().unwrap().clear();
    let before = lab.starts();
    ask("reconnect", r#"{"member":"warp"}"#).await.unwrap();
    let took = until(&router, "up").await;
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert_eq!(lab.starts(), before + 1);

    let warp = router.ways["warp"].dial.clone();
    let target: Target = TARGET.parse().unwrap();
    let soon = || Instant::now() + Duration::from_secs(5);
    let mut old = warp.dial(&target, soon()).await.unwrap().io;
    ask("reconnect", r#"{"member":"warp"}"#).await.unwrap();
    assert_eq!(lab.starts(), before + 2);
    let mut new = warp.dial(&target, soon()).await.unwrap().io;
    let mut label = [0u8; 5];
    for io in [&mut old, &mut new] {
        io.read_exact(&mut label).await.unwrap();
        echoes(io).await;
    }
    lab.dead.store(true, Ordering::SeqCst);
    until(&router, "down").await;
    for io in [&mut old, &mut new] {
        assert!(io.read_u8().await.is_err(), "a flow of a lost network");
    }

    let err = ask("remove-network", r#"{"name":"spare"}"#)
        .await
        .unwrap_err();
    assert_eq!(err.code, 409, "{err}");
    assert!(err.text.contains("the fallback of the network warp"));
    // The next try hangs: the removal ends it.
    lab.script.lock().unwrap().push_back(Act::Hang);
    let dropped = lab.dropped.load(Ordering::SeqCst);
    let starts = lab.starts();
    while lab.starts() == starts {
        sleep(1).await;
    }
    ask("remove-network", r#"{"name":"warp"}"#).await.unwrap();
    within(1, "the end of the try", lab.gives_up(dropped + 1)).await;
    assert!(!router.status()["networks"].to_string().contains("warp"));
    ask("remove-network", r#"{"name":"spare"}"#).await.unwrap();
    let starts = lab.starts();
    sleep(100).await;
    assert_eq!(lab.starts(), starts, "a removed network is not tried");
}

/// A name resolves by the rules of the way that carries it. `direct`
/// resolves here: the guard of a guest refuses a private address. WARP gets
/// the name.
#[tokio::test(start_paused = true)]
async fn a_name_resolves_by_the_rules_of_its_carrier() {
    let text = format!(
        "{}guests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: warp\n    dns: fake\n",
        file("out")
    );
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    let router = lab.router(&text).await;
    let guard = Guard {
        policy: router.live.guests.policy(0),
        resolve: names(),
    };
    let target: Target = "private.test:443".parse().unwrap();
    let dial = router.guests[0].dial.clone();
    let soon = Instant::now() + Duration::from_secs(60);
    let refused = guard.clone().scope(dial.dial(&target, soon)).await;
    let err = refused.expect_err("a private address through direct");
    assert_eq!(err.class, Class::Policy, "{err}");
    until(&router, "up").await;
    guard.scope(dial.dial(&target, soon)).await.unwrap();
}
