//! The tests of an optional network that is a proxy with rules of its own: it
//! refuses most targets, and says 503 when the road behind it is down. The
//! proxy is a stand-in on the loopback, also over TLS, and the time is real.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU16, AtomicUsize};

use podnet_netns::dns::{build_response, ParsedQuery, TYPE_A};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpSocket;
use tokio::time::Instant;

use super::lab::row;
use super::*;
use crate::network::Network;
use crate::networks::via_tests::{acceptor, Trusted};
use crate::router::control::{registry, Connector};
use crate::router::{parse, Router};

/// A stand-in proxy: 200 for a target of 100.64.0.0/10, 403 for each other
/// one, or the status `mode` for each target. The one of the fallback takes
/// each target. A client that speaks SOCKS5 gets [`socks`].
struct Road {
    /// 0: nobody listens; 200: it lives; [`SILENT`], [`GARBAGE`],
    /// [`CLOSES`]; else the status for each target.
    mode: Arc<AtomicU16>,
    port: u16,
    all: bool,
    tls: bool,
    /// The flows that it took to 100.64.0.9.
    took: Arc<AtomicUsize>,
    /// The port while nobody listens.
    held: Arc<Mutex<Option<TcpSocket>>>,
}

/// A socket that has `port` and does not listen: a connect to it is refused,
/// and no other test gets the port.
fn hold(port: u16) -> std::io::Result<TcpSocket> {
    let socket = TcpSocket::new_v4()?;
    socket.set_reuseaddr(true)?;
    socket.bind(([127, 0, 0, 1], port).into())?;
    Ok(socket)
}

impl Road {
    async fn new(mode: u16, all: bool) -> Road {
        Road::over(mode, all, false).await
    }

    /// The proxy of `spec`: TLS for `https://`.
    async fn of(mode: u16, spec: &str) -> Road {
        Road::over(mode, false, spec.starts_with("https:")).await
    }

    async fn over(mode: u16, all: bool, tls: bool) -> Road {
        let socket = hold(0).unwrap();
        let port = socket.local_addr().unwrap().port();
        let road = Road {
            mode: Arc::default(),
            port,
            all,
            tls,
            took: Arc::default(),
            held: Arc::new(Mutex::new(Some(socket))),
        };
        road.set(mode).await;
        road
    }

    async fn set(&self, mode: u16) {
        // A listener of before takes the new mode; with 0 it ends.
        if self.mode.swap(mode, Ordering::SeqCst) != 0 || mode == 0 {
            return;
        }
        let (shared, all, took) = (self.mode.clone(), self.all, self.took.clone());
        let tls = self.tls;
        let (held, port) = (self.held.clone(), self.port);
        // The listener of before gives the port back in some milliseconds.
        let end = Instant::now() + Duration::from_secs(60);
        let listener = loop {
            let socket = held.lock().unwrap().take();
            if let Some(socket) = socket {
                break socket.listen(64).unwrap();
            }
            assert!(Instant::now() < end, "the port {port} is not back");
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        tokio::spawn(async move {
            loop {
                let next = tokio::time::timeout(Duration::from_millis(50), listener.accept());
                let next = next.await;
                if shared.load(Ordering::SeqCst) == 0 {
                    drop(listener);
                    *held.lock().unwrap() = Some(hold(port).unwrap());
                    return;
                }
                let Ok(Ok((client, _))) = next else {
                    continue;
                };
                let (mode, took) = (shared.load(Ordering::SeqCst), took.clone());
                let tls = tls.then(acceptor);
                tokio::spawn(async move {
                    match tls {
                        None => serve(client, mode, all, took).await,
                        Some(tls) => {
                            if let Ok(client) = tls.accept(client).await {
                                serve(client, mode, all, took).await;
                            }
                        }
                    }
                });
            }
        });
    }
}

/// One connection to the proxy.
async fn serve<S>(mut client: S, mode: u16, all: bool, took: Arc<AtomicUsize>)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if mode == SILENT {
        std::future::pending::<()>().await;
    }
    if mode == GARBAGE {
        let _ = client.write_all(b"what?\r\n").await;
        return;
    }
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        match client.read_u8().await {
            Ok(5) if head.is_empty() => {
                let _ = socks(client, mode, took).await;
                return;
            }
            Ok(byte) => head.push(byte),
            Err(_) => return,
        }
    }
    let inside = head.starts_with(b"CONNECT 100.64.");
    if mode == CLOSES && !inside {
        return;
    }
    let works = matches!(mode, 200 | CLOSES);
    took.fetch_add(usize::from(inside && works), Ordering::SeqCst);
    let answer = match (mode, inside) {
        (200 | CLOSES, true) => "200 OK".to_string(),
        (200, false) if all => "200 OK".to_string(),
        (200, false) => "403 Forbidden".to_string(),
        (status, _) => format!("{status} Scripted"),
    };
    // As a slow proxy whose refusal has no length: the dial of it takes more
    // than 2 s.
    if answer.starts_with("403") {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let answer = format!("HTTP/1.1 {answer}\r\n\r\n");
    let _ = client.write_all(answer.as_bytes()).await;
    let _ = client.read_u8().await;
}

/// The rest of a SOCKS5 connection after its first byte: it takes
/// 100.64.0.0/10 and the DNS server 10.0.0.53:53, whose one address for each
/// name is 192.0.2.7. Its rules refuse each other address, or it closes
/// ([`CLOSES`]).
async fn socks<S>(mut client: S, mode: u16, took: Arc<AtomicUsize>) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut methods = vec![0; client.read_u8().await?.into()];
    client.read_exact(&mut methods).await?;
    client.write_all(&[5, 0]).await?;
    let mut ask = [0; 10];
    client.read_exact(&mut ask).await?;
    let (inside, dns) = (ask[4..6] == [100, 64], ask[4..] == [10, 0, 0, 53, 0, 53]);
    took.fetch_add(usize::from(inside), Ordering::SeqCst);
    if mode == CLOSES && !inside && !dns {
        return Ok(());
    }
    let reply = if inside || dns { 0 } else { 2 };
    client
        .write_all(&[5, reply, 0, 1, 0, 0, 0, 0, 0, 0])
        .await?;
    if dns {
        loop {
            let mut query = vec![0; client.read_u16().await?.into()];
            client.read_exact(&mut query).await?;
            let query = ParsedQuery::parse(&query).unwrap();
            let all: &[IpAddr] = &[[192, 0, 2, 7].into()];
            let answer = build_response(&query, &all[..usize::from(query.qtype == TYPE_A)], 0);
            client.write_u16(answer.len() as u16).await?;
            client.write_all(&answer).await?;
        }
    }
    let _ = client.read_u8().await;
    Ok(())
}

/// A new flow of the door to a target of the road.
async fn dial(router: &Router) -> bool {
    let target = "100.64.0.9:443".parse().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    router.doors[0].dial.dial(&target, end).await.is_ok()
}

/// Dial through the door each 200 ms until the network has the state `want`
/// and the fallback is in use or not. The time that it took.
async fn until(router: &Router, what: &str, want: &str, fallback: bool) -> Duration {
    let start = Instant::now();
    loop {
        let now = row(router, "road");
        if now["state"] == want && now["fallback_in_use"] == fallback {
            return start.elapsed();
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{what}: {now}");
        dial(router).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The kinds of a proxy that is no way out, each from the start. `(kind, spec,
/// reason)`: PORT is a stand-in with that mode.
const FROM_THE_START: [(&str, u16, &str, &str); 19] = [
    ("refused", 0, "http://127.0.0.1:PORT", "proxy unavailable"),
    (
        "refused",
        0,
        "socks5h://127.0.0.1:PORT",
        "proxy unavailable",
    ),
    ("silent", SILENT, "http://127.0.0.1:PORT", SILENT_HINT),
    ("silent", SILENT, "socks5h://127.0.0.1:PORT", SILENT_HINT),
    ("silent", SILENT, "https://127.0.0.1:PORT", SILENT_HINT),
    ("no such name", 0, "http://proxy.invalid:PORT", ""),
    ("no such name", 0, "socks5h://proxy.invalid:PORT", ""),
    ("503", 503, "http://127.0.0.1:PORT", HINT),
    ("503", 503, "https://127.0.0.1:PORT", HINT),
    ("503 to a login", 503, "http://u:p@127.0.0.1:PORT", HINT),
    (
        "407",
        407,
        "http://u:p@127.0.0.1:PORT",
        "the proxy answered 407",
    ),
    (
        "407",
        407,
        "https://127.0.0.1:PORT",
        "the proxy answered 407",
    ),
    ("refused", 0, "https://127.0.0.1:PORT", ""),
    ("no proxy", GARBAGE, "socks5h://127.0.0.1:PORT", ""),
    // A web server, which takes no CONNECT.
    (
        "405",
        405,
        "http://127.0.0.1:PORT",
        "the proxy answered 405",
    ),
    (
        "501",
        501,
        "http://127.0.0.1:PORT",
        "the proxy answered 501",
    ),
    (
        "302",
        302,
        "http://127.0.0.1:PORT",
        "the proxy answered 302",
    ),
    ("closes", CLOSES, "http://127.0.0.1:PORT", CLOSES_HINT),
    ("closes", CLOSES, "https://127.0.0.1:PORT", CLOSES_HINT),
];
/// The reason names the target of the check and the way out.
const HINT: &str = "the proxy answered 503 for cloudflare.com:443; if it reaches private targets only, set health.target or probe: off";
const SILENT_HINT: &str = "time limit for cloudflare.com:443; if it reaches private targets only, set health.target or probe: off";
const CLOSES_HINT: &str = "proxy protocol for cloudflare.com:443; if it reaches private targets only, set health.target or probe: off";
const SILENT: u16 = 1;
const GARBAGE: u16 = 2;
/// It closes with no byte for each target that is not of 100.64.0.0/10.
const CLOSES: u16 = 3;

/// The road that lives stays up although it refuses the target of the check,
/// also with a `health` section. A 503 and a proxy that is gone are a loss, and
/// the road comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_proxy_that_refuses_the_target_of_the_check_lives() {
    crate::test_host::need_loopback!();
    let mut rows = Vec::new();
    for health in ["", HEALTH] {
        for fallback in ["reject", "out"] {
            for scheme in ["http", "https"] {
                rows.push(tokio::spawn(comes_and_goes(scheme, health, fallback)));
            }
        }
    }
    for row in rows {
        row.await.unwrap();
    }
}

const HEALTH: &str = "health:\n  target: 192.0.2.1:443\n";

async fn up(spec: &str, fallback: &str, health: &str) -> (Router, Road) {
    let out = Road::new(200, true).await;
    let text = format!(
        "networks:\n  out: http://127.0.0.1:{}\n  road: {spec}\noptional:\n  road: {fallback}\n{health}doors:\n  - listen: unix:/tmp/r.sock\n    via: road\n",
        out.port
    );
    // The TLS of the stand-in has a CA of the tests.
    let connect: Connector = Arc::new(|spec| match spec.starts_with("https:") {
        true => Ok(Arc::new(Trusted::new(spec)) as Arc<dyn Network>),
        false => registry()(spec),
    });
    let router = Router::up_with(&parse(&text).unwrap(), connect)
        .await
        .unwrap();
    let optional = router.control.optional("road").unwrap();
    optional.set_stable(Duration::from_secs(1));
    (router, out)
}

/// The flows of now go where they should: over the road, over the fallback, or
/// nowhere.
async fn goes(what: &str, router: &Router, road: &Road, out: &Road, lives: bool, fallback: &str) {
    let before = [road, out].map(|r| r.took.load(Ordering::SeqCst));
    assert_eq!(dial(router).await, lives || fallback == "out", "{what}");
    let after = [road, out].map(|r| r.took.load(Ordering::SeqCst));
    let want = [lives, !lives && fallback == "out"].map(usize::from);
    let took = [after[0] - before[0], after[1] - before[1]];
    assert_eq!(took, want, "{what}");
}

async fn comes_and_goes(scheme: &str, health: &str, fallback: &str) {
    let road = Road::over(200, false, scheme == "https").await;
    let spec = format!("{scheme}://127.0.0.1:{}", road.port);
    let (router, out) = up(&spec, fallback, health).await;
    let what = format!("{scheme}, {health:?}, {fallback}");
    until(&router, &what, "up", false).await;
    // A host that does not run this task for seconds proves nothing: the
    // check has 4 s for its answer, and the refusal takes 2.5 s.
    let mut slow = false;
    for _ in 0..30 {
        let start = Instant::now();
        tokio::time::sleep(Duration::from_millis(100)).await;
        slow |= start.elapsed() > Duration::from_millis(400);
        let now = row(&router, "road");
        assert_eq!(now["state"], "up", "{what}: {now}");
        assert!(slow || now["reason"].is_null(), "{what}: {now}");
    }
    until(&router, &what, "up", false).await;
    for (mode, step) in [
        (503, "503"),
        (200, "back"),
        (0, "gone"),
        (200, "back again"),
    ] {
        let what = format!("{what}, {step}");
        road.set(mode).await;
        let took = match mode {
            200 => until(&router, &what, "up", false).await,
            _ => until(&router, &what, "down", true).await,
        };
        println!("{what}: {took:?}");
        goes(&what, &router, &road, &out, mode == 200, fallback).await;
    }
}

/// A proxy network is not up before it gave an answer: with no `health`
/// section, each flow from the first one takes the fallback, and the status has
/// the reason. The proxy that comes later is up with no restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_proxy_that_never_answered_is_not_up() {
    crate::test_host::need_loopback!();
    let row = |(kind, mode, spec, reason): (&'static str, u16, &'static str, &'static str)| async move {
        let road = Road::of(mode, spec).await;
        let spec = spec.replace("PORT", &road.port.to_string());
        let what = format!("{kind}, {spec}");
        let (router, out) = up(&spec, "out", "").await;
        let start = Instant::now();
        let now = loop {
            goes(&what, &router, &road, &out, false, "out").await;
            let now = super::lab::row(&router, "road");
            assert_ne!(now["state"], "up", "{what}: {now}");
            assert_eq!(now["fallback_in_use"], true, "{what}: {now}");
            if now["state"] == "down" && start.elapsed() > Duration::from_secs(3) {
                break now;
            }
            assert!(start.elapsed() < Duration::from_secs(120), "{what}: {now}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let text = now["reason"].as_str().unwrap();
        assert!(
            text.starts_with("the start failed: ") && text.ends_with(reason),
            "{what}: {text}"
        );
        println!("{what}: {text}");
        if !spec.starts_with("socks") && !spec.contains("invalid") {
            road.set(200).await;
            let took = until(&router, &what, "up", false).await;
            println!("{what}: back after {took:?}");
            goes(&what, &router, &road, &out, true, "out").await;
        }
    };
    let rows: Vec<_> = FROM_THE_START.map(|r| tokio::spawn(row(r))).into();
    for row in rows {
        row.await.unwrap();
    }
}

/// A 502 can come from the target: the proxy answered, so it is up. The answer
/// is no proof, but silence and a 503 count after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bad_gateway_is_an_answer() {
    crate::test_host::need_loopback!();
    let row = |next: u16| async move {
        let road = Road::new(502, false).await;
        let spec = format!("http://127.0.0.1:{}", road.port);
        let (router, out) = up(&spec, "out", "").await;
        let what = format!("502, then {next}");
        until(&router, &what, "up", false).await;
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert_eq!(super::lab::row(&router, "road")["state"], "up", "{what}");
        road.set(next).await;
        until(&router, &what, "down", true).await;
        goes(&what, &router, &road, &out, false, "out").await;
    };
    tokio::join!(row(SILENT), row(503));
}

/// A proxy that takes no names gets an address of the target of the check
/// (`resolvers`). A refusal of that address is a refusal of the target.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_address_of_the_target_is_an_answer() {
    crate::test_host::need_loopback!();
    let road = Road::new(200, false).await;
    let spec = format!("socks5://127.0.0.1:{}", road.port);
    for health in ["", NAMED] {
        let keys = format!("{RESOLVERS}{health}");
        let (router, out) = up(&spec, "out", &keys).await;
        until(&router, "resolvers", "up", false).await;
        for _ in 0..40 {
            let now = super::lab::row(&router, "road");
            assert!(now["state"] == "up" && now["reason"].is_null(), "{now}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        goes("resolvers", &router, &road, &out, true, "out").await;
    }
}

const RESOLVERS: &str = "resolvers:\n  road: 10.0.0.53:53\n";
/// A target of the operator whose name this host does not resolve.
const NAMED: &str = "health:\n  target: check.invalid:443\n";

/// The first connect resolves its name with the DNS server of `resolvers`, as
/// each flow does: this host does not know the name, so only an address of that
/// server lets the proxy show that it is no way out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_connect_resolves_through_the_network() {
    crate::test_host::need_loopback!();
    let road = Road::new(CLOSES, false).await;
    let spec = format!("socks5://127.0.0.1:{}", road.port);
    let (router, _out) = up(&spec, "out", &format!("{RESOLVERS}{NAMED}")).await;
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        let now = super::lab::row(&router, "road");
        let reason = now["reason"].as_str().unwrap_or_default();
        assert!(now["state"] != "up" && !reason.contains("checks"), "{now}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// With `health.egress`, a proxy that is dead is not up at first: the echo
/// endpoint is the target of the first connect.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dead_proxy_with_an_egress_check_is_not_up() {
    crate::test_host::need_loopback!();
    let road = Road::new(503, false).await;
    let spec = format!("http://127.0.0.1:{}", road.port);
    let keys = "health:\n  target: 192.0.2.1:443\n  egress:\n    road: 192.0.2.9:7=192.0.2.8\n";
    let (router, _out) = up(&spec, "out", keys).await;
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        let now = super::lab::row(&router, "road");
        let reason = now["reason"].as_str().unwrap_or_default();
        assert!(now["state"] != "up" && !reason.contains("checks"), "{now}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
