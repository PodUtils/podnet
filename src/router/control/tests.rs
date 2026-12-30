use std::os::unix::fs::PermissionsExt as _;
use std::sync::atomic::AtomicU32;

use super::*;
use crate::network::{BoxFuture, Caps, Class, Connected, Dial, Stage, Target};
use crate::router::{parse, Router};

const FILE: &str = "networks:\n  home: direct\n  other: direct\ngroups:\n  egress: home*2, other*1\nhealth:\n  target: 192.0.2.1:443\n  interval: 5\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: egress\n";

type Log = Arc<Mutex<Vec<String>>>;

/// A way that only has a label: the generation of its network.
struct Gen(String);

impl Dial for Gen {
    fn label(&self) -> String {
        self.0.clone()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            Err(Failure::new(
                Stage::Connect,
                Class::Usage,
                format!("{}: no dial to {target}", self.0),
            ))
        })
    }
}

/// A network with an identity: each `up` and `rotate` writes a line with the
/// state directory that it got, and each close writes a line.
struct Identity {
    log: Log,
    count: Arc<AtomicU32>,
    fail: bool,
    /// The time of each start.
    slow: Duration,
}

impl Identity {
    fn link(&self, what: &str, ctx: &Ctx) -> anyhow::Result<Link> {
        if self.fail {
            anyhow::bail!("the service refused");
        }
        let n = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        let dir = ctx.state_dir.as_ref().map(|d| d.display().to_string());
        self.log
            .lock()
            .unwrap()
            .push(format!("{what} gen{n} {}", dir.unwrap_or_default()));
        let log = self.log.clone();
        Ok(
            Link::new(Some(crate::network::Way::destination(Arc::new(Gen(
                format!("gen{n}"),
            )))))
            .on_close(Box::new(move || {
                Box::pin(async move { log.lock().unwrap().push(format!("close gen{n}")) })
            })),
        )
    }
}

impl Network for Identity {
    fn scheme(&self) -> &'static str {
        "identity"
    }

    fn caps(&self) -> Caps {
        Caps::EGRESS_TCP
    }

    fn up<'a>(&'a self, ctx: &'a Ctx) -> BoxFuture<'a, anyhow::Result<Link>> {
        Box::pin(async move {
            tokio::time::sleep(self.slow).await;
            self.link("up", ctx)
        })
    }

    fn rotate<'a>(&'a self, ctx: &'a Ctx) -> BoxFuture<'a, anyhow::Result<Link>> {
        Box::pin(async move { self.link("rotate", ctx) })
    }
}

fn identity_router(dir: &Path, fail: bool) -> (Arc<Router>, Log) {
    slow_router(dir, fail, Duration::ZERO)
}

fn slow_router(dir: &Path, fail: bool, slow: Duration) -> (Arc<Router>, Log) {
    let text = format!("{FILE}state_dir: {}\n", dir.display());
    let router = Router::plan(&parse(&text).unwrap()).unwrap();
    let log: Log = Default::default();
    let (l, count) = (log.clone(), Arc::new(AtomicU32::new(0)));
    router.control.set_connector(Arc::new(move |_| {
        Ok(Arc::new(Identity {
            log: l.clone(),
            count: count.clone(),
            fail,
            slow,
        }) as Arc<dyn Network>)
    }));
    router.control.set_drain(Duration::ZERO);
    (Arc::new(router), log)
}

fn way_of(router: &Router, member: &str) -> String {
    let status = router.status();
    let members = status["groups"][0]["members"].as_array().unwrap().clone();
    let m = members.iter().find(|m| m["name"] == member).unwrap();
    m["way"].as_str().unwrap().to_string()
}

async fn serve(router: &Arc<Router>, dir: &Path) -> PathBuf {
    let path = dir.join("r.ctl");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    tokio::spawn(router.clone().serve_control(listener));
    path
}

fn answer_of(err: &anyhow::Error) -> &Answer {
    err.downcast_ref::<Answer>()
        .unwrap_or_else(|| panic!("not an answer of the socket: {err:#}"))
}

/// T-473: the control socket reads a head with the request reader of
/// `pod_proxy::http`. Each head that it refuses gets one status and one
/// JSON error; a good head with its body gets 200.
#[tokio::test]
async fn route_control_answers_each_bad_head_with_its_status() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let dir = tempfile::tempdir().unwrap();
    let (router, _) = identity_router(&dir.path().join("state"), false);
    let path = serve(&router, dir.path()).await;
    let long = format!(
        "GET /route/status HTTP/1.0\r\nx: {}\r\n\r\n",
        "y".repeat(16 * 1024)
    );
    let cases: [(&[u8], u16); 7] = [
        (b"GET /route/status HTTP/1.0\r\n\r\n", 200),
        (b"GET /route/status HTTP/1.0\nHost: x\n\n", 200),
        (
            b"PATCH /route/interval HTTP/1.0\r\ncontent-length: 14\r\n\r\n{\"seconds\": 5}",
            200,
        ),
        (long.as_bytes(), 431),
        (b"GET /route/status HTTP/2.0\r\n\r\n", 505),
        (b"GET /route/status HTTP/1.0\r\nx\x1b: y\r\n\r\n", 400),
        (
            b"GET /route/status HTTP/1.0\r\ncontent-length: x\r\n\r\n",
            400,
        ),
    ];
    for (sent, code) in cases {
        let mut stream = tokio::net::UnixStream::connect(&path).await.unwrap();
        let _ = stream.write_all(sent).await;
        let mut answer = Vec::new();
        // A close with bytes unread can end the read with a reset after the
        // answer: the answer is what counts.
        let _ = stream.read_to_end(&mut answer).await;
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.starts_with(&format!("HTTP/1.0 {code} ")),
            "{:?}: {text}",
            String::from_utf8_lossy(&sent[..sent.len().min(60)])
        );
        if code != 200 {
            assert!(text.contains("{\"error\":"), "{text}");
        }
    }
}

/// T-180, the Prove: a rotate makes the new link before it ends the old one,
/// gives the network the same state directory both times (so a WARP network
/// registers no new device), logs each rotation, and keeps a gap between two
/// rotations of one network.
#[tokio::test]
async fn route_control_rotate_reuses_the_state_dir() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let (router, log) = identity_router(&state, false);
    let path = serve(&router, dir.path()).await;
    let body = serde_json::json!({"member": "home"});
    request(&path, "POST", "/route/reconnect", Some(&body))
        .await
        .unwrap();
    let status = request(&path, "POST", "/route/rotate", Some(&body))
        .await
        .unwrap();
    assert_eq!(status["groups"][0]["group"], "egress");
    // The new flows take the new way; the other member is as it was.
    assert_eq!(way_of(&router, "home"), "gen2");
    assert_eq!(way_of(&router, "other"), "other");
    // The close of the old link runs in a task: wait for it, so that the
    // order of the log does not depend on the scheduler.
    for _ in 0..200 {
        if log.lock().unwrap().len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The gap: a second rotate at once is refused and makes no link.
    let err = request(&path, "POST", "/route/rotate", Some(&body))
        .await
        .unwrap_err();
    assert_eq!(answer_of(&err).code, 429, "{err:#}");
    router.control.set_rotate_gap(Duration::ZERO);
    request(&path, "POST", "/route/rotate", Some(&body))
        .await
        .unwrap();
    for _ in 0..200 {
        if log.lock().unwrap().len() >= 5 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let want = state.join("home").display().to_string();
    // Make before break: the close of a link follows the up of the next.
    assert_eq!(
        *log.lock().unwrap(),
        [
            format!("up gen1 {want}"),
            format!("rotate gen2 {want}"),
            "close gen1".to_string(),
            format!("rotate gen3 {want}"),
            "close gen2".to_string(),
        ]
    );
    assert!(state.join("home").is_dir());
    // A network that does not come up leaves the way as it was.
    let (router, log) = identity_router(&state, true);
    let err = router
        .handle("POST", "/route/rotate", body.to_string().as_bytes())
        .await
        .unwrap_err();
    assert_eq!(err.code, 502, "{err:?}");
    assert_eq!(way_of(&router, "home"), "home");
    assert!(log.lock().unwrap().is_empty());
    let err = router
        .handle("POST", "/route/rotate", br#"{"member":"nowhere"}"#)
        .await
        .unwrap_err();
    assert_eq!(err.code, 404);
}

/// T-180, the Prove: the control socket has the gate of the status socket (a
/// mode of 0600 and a peer of the same user, or root). A peer that the gate
/// refuses gets 403 for a read and for each write, and nothing changes.
#[tokio::test]
async fn route_control_needs_the_gate() {
    assert!(peer_allowed(1000, 1000));
    assert!(peer_allowed(0, 1000));
    assert!(!peer_allowed(1001, 1000));
    let dir = tempfile::tempdir().unwrap();
    let (router, log) = identity_router(&dir.path().join("state"), false);
    let path = dir.path().join("gate.ctl");
    let listener = podnet_netns::listen::bind_private(&path).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    tokio::spawn(
        router
            .clone()
            .serve_control_gated(listener, Arc::new(|_| false)),
    );
    let select = serde_json::json!({"group": "egress", "member": "other"});
    for (method, route, body) in [
        ("GET", "/route/status", None),
        ("POST", "/route/select", Some(&select)),
        (
            "POST",
            "/route/rotate",
            Some(&serde_json::json!({"member": "home"})),
        ),
        (
            "POST",
            "/route/reconnect",
            Some(&serde_json::json!({"member": "home"})),
        ),
        (
            "PATCH",
            "/route/interval",
            Some(&serde_json::json!({"seconds": 1})),
        ),
    ] {
        let err = request(&path, method, route, body).await.unwrap_err();
        assert_eq!(answer_of(&err).code, 403, "{route}: {err:#}");
    }
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(router.groups[0].1.pinned(), None);
    assert_eq!(router.control.interval(), Some(Duration::from_secs(5)));
    // The gate of the router: the same peer gets through when it is allowed.
    let open = dir.path().join("open.ctl");
    let listener = tokio::net::UnixListener::bind(&open).unwrap();
    tokio::spawn(router.clone().serve_control(listener));
    request(&open, "POST", "/route/select", Some(&select))
        .await
        .unwrap();
    assert_eq!(router.groups[0].1.pinned(), Some("other".to_string()));
}

/// T-180: select pins a member and `auto` frees it; the interval changes
/// the probe; a bad request gets 400, an unknown name 404, a wrong method 405.
#[tokio::test]
async fn route_control_select_and_interval() {
    let dir = tempfile::tempdir().unwrap();
    let (router, _) = identity_router(&dir.path().join("state"), false);
    let path = serve(&router, dir.path()).await;
    let pin = |m: serde_json::Value| serde_json::json!({"group": "egress", "member": m});
    let status = request(&path, "POST", "/route/select", Some(&pin("other".into())))
        .await
        .unwrap();
    assert_eq!(status["groups"][0]["pinned"], "other");
    let target: Target = "example.com:443".parse().unwrap();
    for _ in 0..30 {
        assert_eq!(router.decide(0, &target).member.unwrap().0, "other");
    }
    let status = request(&path, "POST", "/route/select", Some(&pin("auto".into())))
        .await
        .unwrap();
    assert_eq!(status["groups"][0]["pinned"], serde_json::Value::Null);
    let status = request(
        &path,
        "PATCH",
        "/route/interval",
        Some(&serde_json::json!({"seconds": 2})),
    )
    .await
    .unwrap();
    assert_eq!(status["interval"], 2);
    assert_eq!(router.control.interval(), Some(Duration::from_secs(2)));
    // A change of the interval ends the wait of the probe at once.
    let waiting = router.clone();
    let pause = tokio::spawn(async move { waiting.control.pause().await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    request(
        &path,
        "PATCH",
        "/route/interval",
        Some(&serde_json::json!({"seconds": 9})),
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(1), pause)
        .await
        .unwrap()
        .unwrap();
    for (method, route, body, code) in [
        (
            "POST",
            "/route/select",
            br#"{"group":"nope","member":null}"#.as_slice(),
            404,
        ),
        (
            "POST",
            "/route/select",
            br#"{"group":"egress","member":"nope"}"#,
            404,
        ),
        ("POST", "/route/select", b"", 400),
        ("POST", "/route/select", br#"{"member":"home"}"#, 400),
        ("PATCH", "/route/interval", br#"{"seconds":0}"#, 400),
        ("PATCH", "/route/interval", br#"{"seconds":"x"}"#, 400),
        ("GET", "/route/rotate", b"", 405),
        ("POST", "/route/status", b"", 405),
        ("POST", "/route/nothing", b"", 404),
    ] {
        let err = router.handle(method, route, body).await.unwrap_err();
        assert_eq!(err.code, code, "{method} {route}: {err:?}");
    }
    let plain = Router::plan(
        &parse(&FILE.replace(
            "health:\n  target: 192.0.2.1:443\n  interval: 5\n",
            "probe: off\n",
        ))
        .unwrap(),
    )
    .unwrap();
    let err = plain
        .handle("PATCH", "/route/interval", br#"{"seconds":3}"#)
        .await
        .unwrap_err();
    assert_eq!(err.code, 409);
    assert!(
        err.text.contains("auto probe") && err.text.contains("health"),
        "{err}"
    );
}

/// A router over the WARP network of the stand-in edge and `direct`: the
/// member `w` is WARP and has a state directory. The probe target is the
/// echo route inside the tunnel.
fn warp_router(
    world: &crate::networks::warp_tests::World,
    state: &Path,
    extra: &str,
) -> Arc<Router> {
    let text = format!(
        "networks:\n  w: warp\n  d: direct\ngroups:\n  g: w*1, d*1\nhealth:\n  target: 203.0.113.9:80\n  interval: 5\n  timeout: 10\n{extra}state_dir: {}\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: g\n",
        state.display()
    );
    let router = Router::plan(&parse(&text).unwrap()).unwrap();
    let make = world.maker();
    router.control.set_connector(Arc::new(move |spec| {
        if spec == "warp" {
            Ok(Arc::new(make()) as Arc<dyn Network>)
        } else {
            Ok(Arc::new(crate::networks::parse(spec)?) as Arc<dyn Network>)
        }
    }));
    router.control.set_drain(Duration::from_millis(50));
    router.control.set_rotate_gap(Duration::ZERO);
    router.control.set_renew_gap(Duration::ZERO);
    Arc::new(router)
}

/// T-180, the Prove with a real WARP device (on the stand-in edge): the
/// first reconnect registers the device in `DIR/w`, and each later reconnect
/// and each rotate reuses that directory, so the service sees one device and
/// one registration. The new link carries data, and the flows of the old
/// link go on during the drain.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn route_control_rotate_of_a_warp_member_registers_no_new_device() {
    crate::test_host::need_loopback!();
    let world = crate::networks::warp_tests::world().await;
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let router = warp_router(&world, &state, "");
    let path = serve(&router, dir.path()).await;
    let body = serde_json::json!({"member": "w"});
    request(&path, "POST", "/route/reconnect", Some(&body))
        .await
        .unwrap();
    assert_eq!(world.api.devices(), 1);
    let posts = world.api.asked("POST");
    let file = state.join("w").join("warp.json");
    let stored = std::fs::read_to_string(&file).unwrap();
    assert_eq!(way_of(&router, "w"), "WARP");
    let flow = router.ways["w"].dial.clone();
    assert_eq!(
        crate::networks::warp_tests::echo(&*flow, b"first").await,
        b"first"
    );
    for what in ["rotate", "rotate", "reconnect"] {
        request(&path, "POST", &format!("/route/{what}"), Some(&body))
            .await
            .unwrap();
        assert_eq!(
            crate::networks::warp_tests::echo(&*flow, what.as_bytes()).await,
            what.as_bytes()
        );
    }
    assert_eq!(world.api.devices(), 1, "no new device");
    assert_eq!(world.api.asked("POST"), posts, "no new registration");
    assert_ne!(std::fs::read_to_string(&file).unwrap(), stored, "a new key");
}

/// T-097, items 3 and 9 and 10, with a real WARP session on the stand-in
/// edge: the probe goes through the session of the member and passes; the
/// trace that says WARP is off takes the member down at once and renews its
/// link (the same device); a trace that says on again brings it back through
/// probation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn router_health_probes_and_renews_a_warp_member() {
    crate::test_host::need_loopback!();
    let world = crate::networks::warp_tests::world().await;
    let dir = tempfile::tempdir().unwrap();
    let router = warp_router(&world, &dir.path().join("state"), "");
    router
        .control
        .renew_for_health("w")
        .await
        .expect("the first link");
    let posts = world.api.asked("POST");
    let health = |m: &str| {
        let members = router.status()["groups"][0]["members"].clone();
        let m = members
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == m)
            .unwrap()
            .clone();
        (
            m["health"].as_str().unwrap().to_string(),
            m["rtt_ms"].is_number(),
        )
    };
    router.probe_round().await;
    assert_eq!(health("w"), ("up".into(), true), "the probe passed");
    let tunnels = world.edge.tunnels();
    *world.trace.lock().unwrap() = crate::networks::warp_tests::TRACE_OFF;
    router.probe_round().await;
    assert_eq!(health("w").0, "down", "WARP is off: the wrong egress");
    // The renew made new sessions on the same device: each one also traces
    // WARP off, so the pool admits none of them (T-861) and tries again.
    assert!(
        world.edge.tunnels() > tunnels,
        "{} tunnels",
        world.edge.tunnels()
    );
    assert_eq!(world.api.devices(), 1);
    assert_eq!(world.api.asked("POST"), posts);
    *world.trace.lock().unwrap() = crate::networks::warp_tests::TRACE_OK;
    router.probe_round().await;
    assert_eq!(health("w").0, "probation");
}

/// T-095: two WARP identities in one router. Each member is a network
/// `warp` with its own directory of the state directory, so each has its own
/// device, and the group meters each member apart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_warp_identities_keep_their_counters() {
    crate::test_host::need_loopback!();
    let world = crate::networks::warp_tests::world().await;
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let text = format!(
        "networks:\n  a: warp\n  b: warp\ngroups:\n  g: a*1, b*1\nstate_dir: {}\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: g\n",
        state.display()
    );
    let router = Router::plan(&parse(&text).unwrap()).unwrap();
    let make = world.maker();
    router.control.set_connector(Arc::new(move |spec| {
        assert_eq!(spec, "warp");
        Ok(Arc::new(make()) as Arc<dyn Network>)
    }));
    for member in ["a", "b"] {
        router
            .control
            .renew_for_health(member)
            .await
            .expect("the first link");
    }
    assert_eq!(world.api.devices(), 2, "one device for each identity");
    let (file_a, file_b) = (state.join("a/warp.json"), state.join("b/warp.json"));
    assert_ne!(
        std::fs::read_to_string(&file_a).unwrap(),
        std::fs::read_to_string(&file_b).unwrap()
    );
    let group = router.groups[0].1.clone();
    for (member, len) in [("a", 1000usize), ("b", 5000)] {
        group.pin(Some(member)).unwrap();
        let data = vec![b'x'; len];
        assert_eq!(
            crate::networks::warp_tests::echo(&*group, &data).await,
            data
        );
    }
    let bytes = |m: &str| {
        let members = router.status()["groups"][0]["members"].clone();
        members
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == m)
            .unwrap()["bytes"]
            .as_u64()
            .unwrap()
    };
    // Each echo counts both ways for its member only.
    let (a, b) = (bytes("a"), bytes("b"));
    assert!((2000..5000).contains(&a), "a: {a}");
    assert!(b >= 10_000, "b: {b}");
    assert_eq!(world.api.devices(), 2, "no new device");
}

/// T-101: when the front door of a WARP member stops answering, the probe
/// of the member is a clean miss, so that a passed control takes the member
/// `Down` (the tests of the tracker). A miss that is not clean would keep it
/// in `Cooldown`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn router_probe_of_a_warp_member_with_a_stopped_door_is_a_clean_miss() {
    crate::test_host::need_loopback!();
    let world = crate::networks::warp_tests::world().await;
    let dir = tempfile::tempdir().unwrap();
    let router = warp_router(&world, &dir.path().join("state"), "");
    router
        .control
        .renew_for_health("w")
        .await
        .expect("the first link");
    let target: crate::network::Target = "203.0.113.9:80".parse().unwrap();
    let up = crate::network::probe(&router.ways["w"], &target, Duration::from_secs(10)).await;
    assert!(matches!(up, crate::network::ProbeResult::Ok(_)), "{up:?}");
    world.edge.stop();
    // The first probe can still meet the old session as it ends.
    let mut last = None;
    for _ in 0..3 {
        last =
            Some(crate::network::probe(&router.ways["w"], &target, Duration::from_secs(5)).await);
    }
    assert_eq!(
        last,
        Some(crate::network::ProbeResult::ConnectFailed { clean: true })
    );
}

/// T-636 (GitHub #812): the start of the router gives each WARP network its
/// file `state_dir/NAME/warp.json`, as a renew does. A restart reads the
/// files: it registers no new device, and the files do not change. Two WARP
/// networks have a device each from the first start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn route_restart_reuses_the_warp_json_of_each_network() {
    crate::test_host::need_loopback!();
    let world = crate::networks::warp_tests::world().await;
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let text = format!(
        "networks:\n  a: warp\n  b: warp\nstate_dir: {}\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: a\n",
        state.display()
    );
    let config = parse(&text).unwrap();
    let make = world.maker();
    let connect: Connector = Arc::new(move |spec| {
        assert_eq!(spec, "warp");
        Ok(Arc::new(make()) as Arc<dyn Network>)
    });
    let read = |m: &str| std::fs::read_to_string(state.join(m).join("warp.json")).unwrap();
    let mut first: Option<(Vec<String>, usize)> = None;
    for start in ["the first start", "a restart"] {
        let router = Router::up_with(&config, connect.clone()).await.unwrap();
        assert_eq!(
            world.api.devices(),
            2,
            "{start}: one device for each network"
        );
        for m in ["a", "b"] {
            let flow = router.ways[m].dial.clone();
            assert_eq!(
                crate::networks::warp_tests::echo(&*flow, start.as_bytes()).await,
                start.as_bytes(),
                "{start}: {m}"
            );
        }
        let files = vec![read("a"), read("b")];
        assert_ne!(files[0], files[1], "{start}: two devices");
        let posts = world.api.asked("POST");
        match &first {
            None => first = Some((files, posts)),
            Some((before, posts_before)) => {
                assert_eq!(&files, before, "{start}: the files are the same");
                assert_eq!(posts, *posts_before, "{start}: no new registration");
            }
        }
        for link in router.control.links.lock().await.drain().map(|(_, l)| l) {
            link.close().await;
        }
    }
}

/// T-944: the state directory that a router makes is of this user only, with
/// each umask, and podnet accepts it for the usage file of the doors.
#[test]
fn a_new_state_directory_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("lib/r");
    ctx_in(Some(&state), "home").unwrap();
    for made in ["lib", "lib/r", "lib/r/home"] {
        let mode = std::fs::metadata(dir.path().join(made)).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o700, "{made}");
    }
    crate::state::prepare(&state).unwrap();
}

/// The umask is of the process: the tests of the paths that podnet makes run
/// again in a new process with a wide, a usual and a strict umask.
#[test]
fn the_umask_does_not_change_what_podnet_makes() {
    let exe = std::env::current_exe().unwrap();
    for umask in ["0002", "0022", "0077"] {
        let out = std::process::Command::new("sh")
            .args(["-c", "umask \"$1\"; shift; exec \"$@\"", "sh", umask])
            .arg(&exe)
            .args([
                "--exact",
                "router::control::tests::a_new_state_directory_is_private",
                "router::life::check::tests::a_second_bind_of_a_wire_does_not_replace_the_first",
                "crashlog::tests::the_log_rotates_at_its_bound",
                "networks::tor::tests::bridge_cache_roundtrip_freshness_and_cert_filtering",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("4 passed; 0 failed"), "umask {umask}: {text}");
    }
}

/// A reconnect whose network is lost between its swap and the store of its
/// link: the new link closes too, and none stays behind.
#[tokio::test(start_paused = true)]
async fn a_loss_after_the_swap_of_a_reconnect_closes_the_new_link() {
    use crate::router::optional::lab::{file, sleep, until, Lab};
    let lab = Lab::new([]);
    let router = lab.router(&file("out")).await;
    until(&router, "up").await;
    sleep(1).await;
    let links = router.control.links.lock().await;
    let body = br#"{"member":"warp"}"#;
    let ask = router.handle("POST", "/route/reconnect", body);
    let lose = async {
        sleep(1).await;
        assert_eq!(lab.starts(), 2, "the new link is made");
        lab.dead.store(true, Ordering::SeqCst);
        until(&router, "down").await;
        lab.dead.store(false, Ordering::SeqCst);
        drop(links);
    };
    let (answer, ()) = tokio::join!(ask, lose);
    assert_eq!(answer.unwrap_err().code, 502);
    sleep(1).await;
    assert_eq!(
        lab.closed.load(Ordering::SeqCst),
        2,
        "the old and the new link"
    );
}

/// T-970: a new link that needs more than 5 s comes, and the caller gets the
/// answer. A caller that leaves does not stop it.
#[tokio::test]
async fn a_slow_reconnect_gives_its_link() {
    let dir = tempfile::tempdir().unwrap();
    let (router, log) = slow_router(&dir.path().join("state"), false, Duration::from_secs(6));
    let path = serve(&router, dir.path()).await;
    let body = serde_json::json!({"member": "home"});
    let ask = || request(&path, "POST", "/route/reconnect", Some(&body));
    let left = tokio::time::timeout(Duration::from_secs(1), ask()).await;
    assert!(left.is_err(), "the start needs 6 s");
    // The second one waits for the first one.
    ask().await.unwrap();
    assert_eq!(way_of(&router, "home"), "gen2");
    let ups = log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with("up"))
        .count();
    assert_eq!(ups, 2);
}

/// T-970: a stop does not wait for a slow verb to its end.
#[tokio::test]
async fn a_stop_ends_a_slow_verb() {
    let dir = tempfile::tempdir().unwrap();
    let (router, _) = slow_router(&dir.path().join("state"), false, Duration::from_secs(60));
    let path = serve(&router, dir.path()).await;
    let body = serde_json::json!({"member": "home"});
    let ask =
        tokio::spawn(async move { request(&path, "POST", "/route/reconnect", Some(&body)).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    router.live.set_phase(crate::router::live::Phase::Closing);
    let until = Instant::now() + Duration::from_secs(5);
    assert!(router.live.drained(until).await, "the verb still runs");
    assert_eq!(answer_of(&ask.await.unwrap().unwrap_err()).code, 503);
}
