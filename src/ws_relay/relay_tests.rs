//! Tests of the relay client over `pod-relay` (T-162, T-163, T-680, T-681):
//! the order of the hosts after a stalled host, the pool read again during
//! a run, and the budget under the limits of a pool document and under the
//! budget of the user. The relays are stand-ins on the loopback.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pod_relay::pool::Limits;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::*;

const TOKEN: &str = "testonly-token-0123456789";
/// The stagger of `pod-relay` before it starts the next host.
const STAGGER: Duration = Duration::from_secs(2);

/// A server that answers each byte with the same byte.
async fn echo_server() -> SocketAddr {
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = echo.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = echo.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = socket.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    at
}

/// A stand-in relay at `ip` that takes the forward upgrade with [`TOKEN`],
/// opens TCP to `target` and copies the bytes. While `stalled` is set, it
/// accepts the TCP connection and says nothing. Its port.
async fn stand_in(ip: &str, target: SocketAddr, stalled: Arc<AtomicBool>) -> u16 {
    let relay = TcpListener::bind(format!("{ip}:0")).await.unwrap();
    let port = relay.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = relay.accept().await {
            if stalled.load(Ordering::SeqCst) {
                held.push(socket);
            } else {
                tokio::spawn(serve(socket, target));
            }
        }
    });
    port
}

async fn serve(mut socket: TcpStream, target: SocketAddr) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if socket.read_exact(&mut byte).await.is_err() {
            return;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let header = |name: &str| {
        head.lines().find_map(|l| {
            l.split_once(':')
                .filter(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.trim())
        })
    };
    let (Some(key), Some(TOKEN)) = (header("sec-websocket-key"), header("x-relay-token")) else {
        let _ = socket
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    };
    socket
        .write_all(&pod_ws::server::switching(key))
        .await
        .unwrap();
    let session = pod_ws::server::session(socket, Vec::new(), None);
    let (mut tcp_r, mut tcp_w) = TcpStream::connect(target).await.unwrap().into_split();
    let session = &session;
    let to_target = async {
        while let Ok(message) = session.read_frame().await {
            if message.opcode != pod_ws::frame::OPCODE_BINARY
                || session.send_binary(&[]).await.is_err()
            {
                break;
            }
            if tcp_w.write_all(&message.payload).await.is_err() {
                break;
            }
        }
    };
    let from_target = async {
        let mut buf = vec![0u8; 64 * 1024];
        while let Ok(n @ 1..) = tcp_r.read(&mut buf).await {
            if session.send_binary(&buf[..n]).await.is_err() {
                break;
            }
        }
    };
    tokio::select! { _ = to_target => {}, _ = from_target => {} }
}

/// A relay of the hosts `urls` in this order, with its own cache directory
/// and the token [`TOKEN`].
fn relay_of(urls: &[String], cache: Cache) -> Relay {
    let list = urls.join(",");
    let (hosts, plain, _) = parse(&list).unwrap();
    assert!(plain);
    Relay {
        list: LiveList::fixed(RelayList {
            hosts,
            explicit: true,
        }),
        plain,
        ctx: context_in(cache).with_settings(settings(Some(TOKEN.into()), false)),
    }
}

/// Open a session to `echo` through `relay`, check one echo, and give the
/// time of the open.
async fn timed_connect(relay: &Relay, echo: SocketAddr) -> Duration {
    let started = Instant::now();
    let mut io = relay
        .connect(echo, Duration::from_secs(20))
        .await
        .expect("a session through the relay");
    let took = started.elapsed();
    io.write_all(b"ping").await.unwrap();
    let mut got = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(10), io.read_exact(&mut got))
        .await
        .expect("the echo in time")
        .unwrap();
    assert_eq!(&got, b"ping");
    took
}

/// The relay `a` stalls and `b` carries: a connect pays the stagger for `a`
/// once. The next connect tries `b` first and pays nothing (T-162).
#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_relay_host_is_tried_last_on_the_next_connect() {
    crate::test_host::need_loopback!();
    let echo = echo_server().await;
    let a_stalls = Arc::new(AtomicBool::new(true));
    let a = stand_in("127.0.0.1", echo, a_stalls.clone()).await;
    let b = stand_in("127.0.0.2", echo, Arc::new(AtomicBool::new(false))).await;
    let dir = tempfile::tempdir().unwrap();
    let relay = relay_of(
        &[
            format!("http://127.0.0.1:{a}"),
            format!("http://127.0.0.2:{b}"),
        ],
        Cache::in_dirs(vec![dir.path().to_path_buf()]),
    );

    let first = timed_connect(&relay, echo).await;
    assert!(first >= STAGGER - Duration::from_millis(100), "{first:?}");
    let second = timed_connect(&relay, echo).await;
    assert!(
        second < STAGGER / 2,
        "the stalled host went last: {second:?}"
    );
}

/// A host that lost is restored when it opens: `a` stalls and loses, then
/// `a` answers and `b` stalls. The connect that follows pays the stagger for
/// `b` and `a` carries it; the next connect goes to `a` first (T-162).
#[tokio::test(flavor = "multi_thread")]
async fn a_demoted_relay_host_recovers_on_success() {
    crate::test_host::need_loopback!();
    let echo = echo_server().await;
    let (a_stalls, b_stalls) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicBool::new(false)),
    );
    let a = stand_in("127.0.0.1", echo, a_stalls.clone()).await;
    let b = stand_in("127.0.0.2", echo, b_stalls.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let relay = relay_of(
        &[
            format!("http://127.0.0.1:{a}"),
            format!("http://127.0.0.2:{b}"),
        ],
        Cache::in_dirs(vec![dir.path().to_path_buf()]),
    );
    timed_connect(&relay, echo).await;
    assert!(timed_connect(&relay, echo).await < STAGGER / 2, "b leads");

    // The roles change: b stalls, a answers.
    a_stalls.store(false, Ordering::SeqCst);
    b_stalls.store(true, Ordering::SeqCst);
    let third = timed_connect(&relay, echo).await;
    assert!(third >= STAGGER - Duration::from_millis(100), "{third:?}");
    let fourth = timed_connect(&relay, echo).await;
    assert!(fourth < STAGGER / 2, "a leads again: {fourth:?}");
}

/// A cache with the pool document of the host `127.0.0.1` and `limits`.
fn cache_with_limits(dir: &std::path::Path, limits: Option<&str>) -> Cache {
    let cache = Cache::in_dirs(vec![dir.to_path_buf()]);
    let limits = limits.map_or(String::new(), |l| format!(r#","limits":{l}"#));
    let body = format!(r#"{{"fetched_ms":{},"hosts":[]{limits}}}"#, now_ms());
    cache
        .store_file(&pod_relay::pool::file_name("127.0.0.1"), body.as_bytes())
        .unwrap();
    cache
}

/// A session through a stand-in relay at `127.0.0.1` with `cache`, then the
/// budget that [`meter_in`] gives for the context of that relay.
async fn budget_after_a_session(cache: Cache) -> (BoxedIo, RelayBudget) {
    let echo = echo_server().await;
    let port = stand_in("127.0.0.1", echo, Arc::new(AtomicBool::new(false))).await;
    let relay = relay_of(&[format!("http://127.0.0.1:{port}")], cache);
    drop(
        relay
            .connect(echo, Duration::from_secs(20))
            .await
            .expect("a session"),
    );
    meter_in(
        relay.ctx(),
        Box::new(tokio::io::join(tokio::io::empty(), tokio::io::sink())),
    )
}

/// Write `bytes` to `io` in blocks.
async fn write_bytes(io: &mut BoxedIo, mut bytes: u64) {
    let block = vec![0u8; 1 << 20];
    while bytes > 0 {
        let n = bytes.min(block.len() as u64) as usize;
        io.write_all(&block[..n]).await.unwrap();
        bytes -= n as u64;
    }
}

/// A relay that publishes smaller caps than the constants gives a smaller
/// budget, with the margins of the constants: 4 MiB under the byte cap, 30
/// min under the time cap (T-163).
#[tokio::test(flavor = "multi_thread")]
async fn a_pool_with_limits_sets_the_budget() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_with_limits(
        dir.path(),
        Some(r#"{"max_session_bytes":16777216,"max_session_ms":7200000}"#),
    );
    let (mut io, budget) = budget_after_a_session(cache).await;
    write_bytes(&mut io, (12 << 20) - 1).await;
    assert!(!budget.spent(), "12 MiB less 1 byte of 12 MiB");
    write_bytes(&mut io, 1).await;
    assert!(budget.spent(), "12 MiB is the budget under a cap of 16 MiB");

    let (_io, budget) = budget_after_a_session(cache_with_limits(
        dir.path(),
        Some(r#"{"max_session_ms":7200000}"#),
    ))
    .await;
    assert!(!budget.spent());
}

/// A relay that publishes no limits keeps the 60 MiB constant (T-163);
/// one that publishes a larger `max_session_bytes` adopts the higher cap.
#[tokio::test(flavor = "multi_thread")]
async fn a_pool_with_no_limits_keeps_the_constants() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let (mut io, budget) = budget_after_a_session(cache_with_limits(dir.path(), None)).await;
    write_bytes(&mut io, SESSION_BYTES - 1).await;
    assert!(!budget.spent(), "None: the constant is 60 MiB");
    write_bytes(&mut io, 1).await;
    assert!(budget.spent(), "None: spent at the constant");

    let dir = tempfile::tempdir().unwrap();
    let (mut io, budget) = budget_after_a_session(cache_with_limits(
        dir.path(),
        Some(r#"{"max_session_bytes":1073741824,"max_session_ms":86400000}"#),
    ))
    .await;
    write_bytes(&mut io, SESSION_BYTES).await;
    assert!(
        !budget.spent(),
        "advertised 1 GiB cap lifts the 60 MiB budget"
    );
}

/// The age of the budget follows `max_session_ms`: 30 min under it, and the
/// constant of 11.5 h when the relay says nothing (T-163).
#[tokio::test(start_paused = true)]
async fn the_age_of_the_budget_follows_the_limits_of_the_relay() {
    let idle: fn() -> BoxedIo = || Box::new(tokio::io::join(tokio::io::empty(), tokio::io::sink()));
    let ctx = context_in(Cache::none());
    ctx.set_in_use(Limits {
        max_session_ms: Some(2 * 3600 * 1000),
        ..Limits::default()
    });
    let (_io, budget) = meter_in(&ctx, idle());
    tokio::time::advance(Duration::from_secs(89 * 60)).await;
    assert!(!budget.spent(), "89 min of 90 min");
    tokio::time::advance(Duration::from_secs(61)).await;
    assert!(budget.spent(), "spent 30 min under a cap of 2 h");

    let (_io, budget) = meter_in(&context_in(Cache::none()), idle());
    tokio::time::advance(SESSION_AGE - Duration::from_secs(1)).await;
    assert!(!budget.spent());
    tokio::time::advance(Duration::from_secs(1)).await;
    assert!(budget.spent(), "spent at the constant");
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

/// The pool file of the default host in `cache`: `hosts`, or the text
/// `raw`, or no file.
fn write_pool(cache: &Cache, pool: &Pool) {
    let name = pod_relay::pool::file_name(pod_relay::default_relay_host());
    let body = match pool {
        Pool::Seed => {
            for dir in cache.dirs() {
                let _ = std::fs::remove_file(dir.join(&name));
            }
            return;
        }
        Pool::Hosts(hosts) => {
            format!(r#"{{"fetched_ms":{},"hosts":{hosts:?}}}"#, now_ms())
        }
        Pool::Raw(text) => text.to_string(),
    };
    cache.store_file(&name, body.as_bytes()).unwrap();
}

/// A pool file of a test.
enum Pool {
    /// No file: `pod-relay` gives its seed.
    Seed,
    Hosts(&'static [&'static str]),
    Raw(&'static str),
}

/// The URLs of the default host and of `alternates`.
fn default_and(alternates: &[&str]) -> Vec<String> {
    std::iter::once(pod_relay::default_relay_host())
        .chain(alternates.iter().copied())
        .map(|h| format!("https://{h}"))
        .collect()
}

/// T-680: one relay for the run reads the pool again at the next connect
/// when `pod-relay` wrote the file again (`pod_relay::relay::LiveList`; its
/// own table is `crates/pod-relay/tests/live_list.rs` of podcrates). A list
/// of the user stays as it is. Rows: (the relay, the pool at the start, the pool written during
/// the run, the hosts of the next connect). The next connect reads
/// [`Relay::hosts`], as [`Relay::urls`] does.
#[test]
fn the_next_connect_reads_the_pool_that_changed_during_the_run() {
    // The list of pod-relay with no pool file: the default host and its seed.
    let seed = pod_relay::pool::alternates(&Cache::none(), pod_relay::default_relay_host());
    let seed = pod_relay::relay::select_relays(None, None, &seed).unwrap();
    let seed: Vec<&str> = seed.hosts[1..].iter().map(|h| h.host.as_str()).collect();
    assert!(!seed.is_empty(), "the default relay has a seed");
    const A: &str = "a.ssh.relay.ajam.dev";
    const B: &str = "b.ssh.relay.ajam.dev";
    const C: &str = "c.ssh.relay.ajam.dev";
    let named = "https://x.example,https://y.example";
    let rows: Vec<(&str, Pool, Pool, Vec<String>)> = vec![
        (
            default_relay(),
            Pool::Seed,
            Pool::Hosts(&[A, B]),
            default_and(&[A, B]),
        ),
        (
            default_relay(),
            Pool::Hosts(&[A, B]),
            Pool::Hosts(&[C]),
            default_and(&[C]),
        ),
        (
            default_relay(),
            Pool::Hosts(&[A, B]),
            Pool::Hosts(&[B, A]),
            default_and(&[B, A]),
        ),
        (
            default_relay(),
            Pool::Hosts(&[A]),
            Pool::Hosts(&[A]),
            default_and(&[A]),
        ),
        (
            default_relay(),
            Pool::Hosts(&[A]),
            Pool::Seed,
            default_and(&seed),
        ),
        // A host of another deployment is not taken (pod-relay).
        (
            default_relay(),
            Pool::Hosts(&[A]),
            Pool::Hosts(&["evil.example.org"]),
            default_and(&[]),
        ),
        // A file that does not parse is no pool: the seed (pod-relay).
        (
            default_relay(),
            Pool::Hosts(&[A]),
            Pool::Raw("{not json"),
            default_and(&seed),
        ),
        (
            named,
            Pool::Seed,
            Pool::Hosts(&[A, B]),
            vec!["https://x.example".into(), "https://y.example".into()],
        ),
        (
            named,
            Pool::Hosts(&[A]),
            Pool::Hosts(&[C]),
            vec!["https://x.example".into(), "https://y.example".into()],
        ),
    ];
    for (n, (url, start, during, want)) in rows.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::in_dirs(vec![dir.path().to_path_buf()]);
        write_pool(&cache, &start);
        let relay = Relay::new_in(url, context_in(cache.clone())).unwrap();
        let before = relay.urls();
        assert_eq!(relay.url(), want[0], "row {n}: the first host stays");
        write_pool(&cache, &during);
        assert_eq!(
            relay.urls(),
            want,
            "row {n}: {url} after the write (before: {before:?})"
        );
        assert_eq!(
            relay.clone().urls(),
            want,
            "row {n}: a clone reads the same pool"
        );
        assert_eq!(
            relay.host(),
            want[0].trim_start_matches("https://"),
            "row {n}"
        );
    }
}

/// T-681, T-682: the budget of the user lowers the byte budget and never
/// raises it, for each caller of the context: `byte_budget(ctx, None)` (the
/// call of the HTTP/2 edge leg of `pod-cloudflare`) and the meter of the
/// relay leg. Rows: (the setting, the cap that the relay publishes, the
/// budget). A setting that does not parse or is under 1 MiB is refused
/// before a run (`budget::tests`), so it has no budget here.
#[tokio::test(start_paused = true)]
async fn the_budget_of_the_user_only_lowers_the_budget() {
    const MIB: u64 = 1 << 20;
    let rows: &[(Option<&str>, Option<u64>, Option<u64>)] = &[
        (None, None, Some(SESSION_BYTES)),
        (None, Some(16 * MIB), Some(12 * MIB)),
        (Some("8MiB"), None, Some(8 * MIB)),
        (Some("8MiB"), Some(16 * MIB), Some(8 * MIB)),
        (Some("1GiB"), None, Some(SESSION_BYTES)),
        (Some("40MiB"), Some(16 * MIB), Some(12 * MIB)),
        (Some("1MiB"), None, Some(MIB)),
        (Some("512KiB"), None, None),
        (Some("lots"), None, None),
    ];
    for (setting, cap, want) in rows {
        let user = setting.map(parse_budget);
        let Some(want) = want else {
            assert!(matches!(user, Some(Err(_))), "{setting:?} is refused");
            continue;
        };
        let user = user.transpose().unwrap();
        let ctx = context_in(Cache::none()).with_settings(Settings {
            session_budget: user,
            ..settings(None, false)
        });
        ctx.set_in_use(Limits {
            max_session_bytes: *cap,
            ..Limits::default()
        });
        assert_eq!(
            pod_relay::relay::byte_budget(&ctx, None),
            *want,
            "the edge leg: {setting:?} under {cap:?}"
        );
        // The meter of the relay leg is spent at that budget.
        let (mut io, budget) = meter_in(
            &ctx,
            Box::new(tokio::io::join(tokio::io::empty(), tokio::io::sink())),
        );
        assert_eq!(budget.bytes(), *want, "the relay leg: {setting:?}");
        write_bytes(&mut io, want - 1).await;
        assert!(!budget.spent(), "{setting:?} under {cap:?}: one byte left");
        write_bytes(&mut io, 1).await;
        assert!(budget.spent(), "{setting:?} under {cap:?}: spent");
    }
}

/// The note of a relay stream (T-869) needs an egress that the open
/// proved. podnet gives its word for port 443 (its choice of proxy, read
/// once); the stand-in relays are on the loopback on another port: no
/// note, with no proxy, and with a proxy, which also ends the word. (The
/// rule: `pod-relay`, `proven_egress`; the chain from a note to the file:
/// `observe` tests.)
#[tokio::test(flavor = "multi_thread")]
async fn a_relay_stream_carries_no_note_that_its_open_did_not_prove() {
    crate::test_host::need_loopback!();
    let echo = echo_server().await;
    let port = stand_in("127.0.0.1", echo, Arc::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let direct = relay_of(
        std::slice::from_ref(&url),
        Cache::in_dirs(vec![dir.path().into()]),
    );
    let (_, none) = direct
        .connect_noted(echo, Duration::from_secs(20))
        .await
        .unwrap();
    assert!(none.is_none(), "no proxy: no note");
    let mut proxied = relay_of(&[url], Cache::in_dirs(vec![dir.path().into()]));
    assert_eq!(
        proxied.ctx.fixed_port(),
        Some(443),
        "podnet reads its proxy once"
    );
    let proxy_of: pod_relay::context::ProxyOf =
        Arc::new(|_: &str| pod_proxy::Proxy::parse("http://192.0.2.8:3128").ok());
    proxied.ctx = proxied.ctx.clone().with_proxy_of(proxy_of);
    assert_eq!(
        proxied.ctx.fixed_port(),
        None,
        "a new selector ends the word"
    );
    let (_, note) = proxied
        .connect_noted(echo, Duration::from_secs(20))
        .await
        .unwrap();
    assert!(note.is_none(), "a relay on another port than 443");
}
