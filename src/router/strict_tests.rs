//! `fallback: reject` over the whole life of an optional network
//! ([`crate::router::optional::lab`]). The time is paused.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::router::optional::lab::*;
use crate::router::{parse, Router, RouterDoor};

/// The first door and the first guest take no fallback; the second ones do.
const FILE: &str = "networks:\n  out: direct\n  warp: warp\noptional:\n  warp: out\ndoors:\n  - listen: unix:/tmp/a.sock\n    via: warp\n    fallback: reject\n  - listen: unix:/tmp/b.sock\n    via: warp\nguests:\n  - wire: unix:/one\n    name: strict\n    net: 10.66.0.0/24\n    via: warp\n    dns: fake\n    fallback: reject\n  - wire: unix:/two\n    name: loose\n    net: 10.67.0.0/24\n    via: warp\n";

/// The targets of the flows that take no fallback: a name, IPv4, IPv6 and a resolver.
const STRICT: [&str; 4] = [
    "strict.test:443",
    "203.0.113.5:443",
    "[2001:db8::5]:443",
    "10.0.0.53:53",
];

/// One dial of each form with each target over `dial`. Each result: the way, or the
/// failure, and its time.
async fn each(dial: &Arc<dyn Dial>) -> Vec<Result<String, (Failure, Duration)>> {
    let mut all = Vec::new();
    for target in STRICT {
        let target: Target = target.parse().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        let addrs = ["203.0.113.5:443".parse().unwrap()];
        let work: Vec<BoxFuture<'_, Result<String, Failure>>> = vec![
            Box::pin(async { label(dial.dial(&target, end).await?).await }),
            Box::pin(async { label(dial.dial_http(&target, end).await?).await }),
            Box::pin(async { label(dial.dial_addrs("strict.test", &addrs, end).await?).await }),
            Box::pin(async { dial.datagrams().await.map(|_| "warp".to_string()) }),
            Box::pin(async { dial.datagrams_to(&target).await.map(|_| "warp".to_string()) }),
        ];
        for one in work {
            let began = Instant::now();
            all.push(one.await.map_err(|e| (e, began.elapsed())));
        }
        assert!(dial.carries_udp());
    }
    all
}

async fn label(conn: Connected) -> Result<String, Failure> {
    use tokio::io::AsyncReadExt as _;
    let mut io = conn.io;
    let mut label = String::new();
    loop {
        match io.read_u8().await {
            Ok(b'|') => return Ok(label),
            Ok(byte) => label.push(char::from(byte)),
            Err(e) => {
                return Err(Failure::new(
                    Stage::Connect,
                    Class::Unavailable,
                    e.to_string(),
                ))
            }
        }
    }
}

/// Dial with each form, without a pause, until the end of the test.
fn hammer(router: &Arc<Router>) -> Vec<tokio::task::JoinHandle<()>> {
    let dials = [router.doors[0].dial.clone(), router.guests[0].dial()];
    let work = dials.map(|dial| {
        tokio::spawn(async move {
            loop {
                for way in each(&dial).await.into_iter().flatten() {
                    assert_eq!(way, "warp");
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
    });
    work.into()
}

/// No flow of a guest or a door with `fallback: reject` reaches the fallback, with no
/// name, address or resolver: in the first seconds, while the network is silent, after
/// a loss, while it must be stable, and through a reconnect and a rotate. The others
/// take the fallback in the same moments.
#[tokio::test(start_paused = true)]
async fn no_flow_reaches_the_fallback_in_any_state() {
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    lab.others_udp.store(true, Ordering::SeqCst);
    let router = Arc::new(lab.router(FILE).await);
    let hammers = hammer(&router);
    let loose: Target = "loose.test:443".parse().unwrap();
    let took_fallback = async || {
        let end = Instant::now() + Duration::from_secs(20);
        let mut ways = Vec::new();
        for dial in [router.doors[1].dial.clone(), router.guests[1].dial()] {
            ways.push(label(dial.dial(&loose, end).await.unwrap()).await.unwrap());
        }
        ways.iter().all(|way| way == "out")
    };
    let refused_at_once = async |when: &str| {
        for dial in [router.doors[0].dial.clone(), router.guests[0].dial()] {
            for done in each(&dial).await {
                let (e, took) = done.expect_err(when);
                assert_eq!(e.class, Class::Policy, "{when}: {e}");
                assert!(e.text().contains("no fallback is allowed"), "{when}: {e}");
                assert_eq!(took, Duration::ZERO, "{when}");
            }
        }
    };

    refused_at_once("the first try runs").await;
    assert!(took_fallback().await);
    let shown = router.status()["guests"][0].clone();
    assert_eq!(shown["fallback"], "reject");
    assert_eq!(shown["way"]["now"], Value::Null);
    assert_eq!(shown["way"]["refused"], true);
    assert_eq!(router.status()["guests"][1]["way"]["now"], "out");

    until(&router, "up").await;
    for verb in ["reconnect", "rotate"] {
        let route = format!("/route/{verb}");
        router
            .handle("POST", &route, br#"{"member":"warp"}"#)
            .await
            .unwrap();
    }
    assert!(!took_fallback().await);

    // Silence, then the loss.
    lab.script.lock().unwrap().extend([
        Act::Fail(Stage::Warp, Class::Unavailable, "scripted"),
        Act::After(Duration::from_secs(3)),
    ]);
    lab.dead.store(true, Ordering::SeqCst);
    while row(&router, "warp")["fallback_in_use"] == false {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(row(&router, "warp")["state"], "up");
    refused_at_once("it has no session").await;
    assert!(took_fallback().await);
    until(&router, "down").await;
    lab.dead.store(false, Ordering::SeqCst);
    refused_at_once("it is lost").await;
    // Up again, and not stable yet.
    while !row(&router, "warp")["reason"]
        .to_string()
        .contains("not stable")
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    refused_at_once("it is not stable").await;
    assert!(took_fallback().await);
    until(&router, "up").await;
    let up = each(&router.guests[0].dial()).await;
    let ways = up
        .iter()
        .filter(|done| matches!(done, Ok(way) if way == "warp"));
    // The network of the test resolves no name for UDP.
    assert_eq!(ways.count(), up.len() - 1, "{up:?}");

    for hammer in hammers {
        assert!(!hammer.is_finished(), "a flow took another way");
        hammer.abort();
    }
    let seen = lab.out_targets.lock().unwrap().clone();
    let strict = seen.iter().filter(|t| STRICT.contains(&t.as_str()));
    assert_eq!(strict.count(), 0, "{seen:?}");
    assert!(seen.iter().any(|t| t == "loose.test:443"));
    let sockets = lab.sockets.lock().unwrap().clone();
    assert!(!sockets.contains(&"out"), "a UDP flow on the fallback");
    assert!(sockets.contains(&"warp"));
}

/// The dial that the network fails while it is lost does not go to the fallback.
#[tokio::test(start_paused = true)]
async fn a_dial_that_meets_the_loss_is_refused() {
    let lab = Lab::new([]);
    let router = lab
        .router(&format!("{FILE}dial_timeout:\n  warp: 1s\n"))
        .await;
    until(&router, "up").await;
    lab.hangs.store(true, Ordering::SeqCst);
    lab.fails_checks.store(true, Ordering::SeqCst);
    let end = || Instant::now() + Duration::from_secs(30);
    let (strict, loose) = (
        "strict.test:443".parse().unwrap(),
        "loose.test:443".parse().unwrap(),
    );
    let dials = [router.guests[0].dial(), router.guests[1].dial()];
    let (one, two) = tokio::join!(dials[0].dial(&strict, end()), dials[1].dial(&loose, end()),);
    assert!(one.is_err());
    assert_eq!(label(two.unwrap()).await.unwrap(), "out");
    let seen = lab.out_targets.lock().unwrap().clone();
    assert!(!seen.contains(&"strict.test:443".to_string()), "{seen:?}");
}

/// In a group, a flow that takes no fallback goes to another member, never over the
/// fallback of a member that is away.
#[tokio::test(start_paused = true)]
async fn a_group_gives_a_strict_flow_another_member() {
    let lab = Lab::new([Act::Hang]);
    let text = "networks:\n  out: direct\n  warp: warp\n  spare: socks5h://127.0.0.1:9\ngroups:\n  g: warp*99, spare*1\npolicies:\n  g: weighted\noptional:\n  warp: out\nprobe: off\ndoors:\n  - listen: unix:/tmp/a.sock\n    via: g\n    fallback: reject\n  - listen: unix:/tmp/b.sock\n    via: g\n";
    let router = lab.router(text).await;
    let target: Target = TARGET.parse().unwrap();
    let mut loose = Vec::new();
    for _ in 0..40 {
        let end = Instant::now() + Duration::from_secs(5);
        let strict = router.doors[0].dial.dial(&target, end).await.unwrap();
        assert_eq!(label(strict).await.unwrap(), "proxy");
        let other = router.doors[1].dial.dial(&target, end).await.unwrap();
        loose.push(label(other).await.unwrap());
    }
    assert!(loose.contains(&"out".to_string()));
}

/// The answers of an association of `door`: `name` for a datagram to `localhost`, which
/// only the resolver of this host knows, and `addr` for one to an address after it.
async fn answers(door: &RouterDoor) -> Vec<&'static str> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let (mut control, stream) = tokio::io::duplex(4096);
    door.door.clone().spawn(stream);
    let ask = [5, 1, 0, 5, 3, 0, 1, 0, 0, 0, 0, 0, 0];
    control.write_all(&ask).await.unwrap();
    let mut reply = [0u8; 12];
    control.read_exact(&mut reply).await.unwrap();
    assert_eq!(reply[..4], [5, 0, 5, 0]);
    let port = u16::from_be_bytes([reply[10], reply[11]]);
    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client.connect(("127.0.0.1", port)).await.unwrap();
    let named = [&[0, 0, 0, 3, 9], &b"localhost"[..], &[1, 187, b'n']].concat();
    let plain = [0, 0, 0, 1, 203, 0, 113, 5, 1, 187, b'a'];
    client.send(&named).await.unwrap();
    client.send(&plain).await.unwrap();
    let mut all = Vec::new();
    let mut buf = [0u8; 64];
    while !all.contains(&"addr") {
        let got = tokio::time::timeout(Duration::from_secs(20), client.recv(&mut buf));
        let n = got.await.unwrap().unwrap();
        all.push(if buf[n - 1] == b'n' { "name" } else { "addr" });
    }
    all
}

/// The resolver of this host gets no question for the name of a datagram of a door that
/// can end in `reject`: with `fallback: reject`, and over an optional network with the
/// fallback `reject`, alone, in a group, as the fallback of another one, and by a rule.
/// Another door sends the datagram when its way has no resolver. It sends none when the
/// resolver of its way (`resolvers`) gives no address.
#[tokio::test]
async fn a_door_that_can_refuse_asks_this_host_for_no_name() {
    pod_testkit::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    std::fs::write(&rules, "domain:localhost=warp\n").unwrap();
    let rule = format!("out\n    rules: {}", rules.display());
    let both = ["name", "addr"];
    for (fallback, via, want) in [
        ("out", "warp", &both[..]),
        ("out", "g", &both),
        ("out", &rule, &both),
        ("reject", "out", &both),
        ("out", "warp\n    fallback: reject", &both[1..]),
        ("reject", "warp", &both[1..]),
        ("reject", "g", &both[1..]),
        ("reject", "over", &both[1..]),
        ("reject", &rule, &both[1..]),
        ("out", "out\nresolvers:\n  out: 10.0.0.53:53", &both[1..]),
    ] {
        let text = format!("networks:\n  out: direct\n  warp: warp\n  top: socks5h://127.0.0.1:9\ngroups:\n  g: warp*1\n  over: top*1\noptional:\n  warp: {fallback}\n  top: warp\nprobe: off\ndoors:\n  - listen: unix:/tmp/a.sock\n    via: {via}\n");
        let lab = Lab::new([]);
        lab.others_udp.store(true, Ordering::SeqCst);
        lab.holds_proxy.store(true, Ordering::SeqCst);
        let router = lab.router(&text).await;
        until(&router, "up").await;
        assert_eq!(answers(&router.doors[0]).await, want, "{fallback}, {via}");
    }
    // A reload turns the fallback, and the door knows it.
    let lab = Lab::new([]);
    lab.others_udp.store(true, Ordering::SeqCst);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    for (fallback, want) in [("out", &both[..]), ("reject", &both[1..]), ("out", &both)] {
        let path = dir.path().join("route.yml");
        std::fs::write(&path, file(fallback)).unwrap();
        let body = json!({ "config": path }).to_string();
        router
            .handle("POST", "/route/reload", body.as_bytes())
            .await
            .unwrap();
        assert_eq!(answers(&router.doors[0]).await, want, "reload: {fallback}");
    }
    // The same for a door that comes later.
    let lab = Lab::new([]);
    let router = lab.router(&file("reject")).await;
    until(&router, "up").await;
    let path = dir.path().join("d.sock");
    let body = json!({ "listen": format!("unix:{}", path.display()), "via": "warp" }).to_string();
    router
        .handle("POST", "/route/add-door", body.as_bytes())
        .await
        .unwrap();
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut door = tokio::net::UnixStream::connect(&path).await.unwrap();
    let ask = [5, 1, 0, 5, 3, 0, 1, 0, 0, 0, 0, 0, 0];
    door.write_all(&ask).await.unwrap();
    let mut reply = [0u8; 12];
    door.read_exact(&mut reply).await.unwrap();
    let port = u16::from_be_bytes([reply[10], reply[11]]);
    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let named = [&[0, 0, 0, 3, 9], &b"localhost"[..], &[1, 187, b'n']].concat();
    client.send_to(&named, ("127.0.0.1", port)).await.unwrap();
    let got = tokio::time::timeout(Duration::from_secs(1), client.recv(&mut reply)).await;
    assert!(got.is_err(), "{got:?}");
}

/// The key takes two words, at a guest and at a door.
#[test]
fn a_wrong_word_names_the_key() {
    for (key, text) in [
        (
            "doors[0].fallback",
            FILE.replacen("fallback: reject", "fallback: none", 1),
        ),
        (
            "guests[0].fallback",
            FILE.replace("fake\n    fallback: reject", "fake\n    fallback: no"),
        ),
    ] {
        let e = format!("{:#}", parse(&text).unwrap_err());
        assert!(e.contains(key) && e.contains("`allow` or `reject`"), "{e}");
    }
}
