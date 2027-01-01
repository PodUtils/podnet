//! An endurance run on loopback: doors, networks and guests change by the control
//! socket while flows of a door and of a guest move bytes. Each flow must give its
//! bytes and its end. A flow that ends with a reset can lose bytes, but gets no
//! other byte.
//!
//! Run: `cargo test --test route_churn -- --ignored --nocapture`.
//! `CHURN_SECONDS` is the length (default 1200). `CHURN_SEED` gives the same choices.
#![cfg(target_os = "linux")]
mod route_life_kit;
mod test_host;

use podnet::router::control::request;
use route_life_kit::*;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};

async fn post(ctl: &Path, verb: &str, body: Value) -> Value {
    request(ctl, "POST", &format!("/route/{verb}"), Some(&body))
        .await
        .unwrap()
}

/// The SOCKS5 proxy of each network: it answers, and the test is the far end.
async fn accept(listener: &TcpListener) -> TcpStream {
    let (mut s, _) = listener.accept().await.unwrap();
    let mut buf = [0; 10];
    s.read_exact(&mut buf[..3]).await.unwrap();
    s.write_all(&[5, 0]).await.unwrap();
    s.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf[..4], &[5, 1, 0, 1]);
    buf[1] = 0;
    s.write_all(&buf).await.unwrap();
    s
}

async fn door(listen: &str) -> TcpStream {
    let mut s = TcpStream::connect(listen.strip_prefix("tcp://").unwrap())
        .await
        .unwrap();
    s.write_all(&[5, 1, 0]).await.unwrap();
    let mut buf = [0; 10];
    s.read_exact(&mut buf[..2]).await.unwrap();
    s.write_all(&[5, 1, 0, 1, 93, 184, 216, 34, 0, 80])
        .await
        .unwrap();
    s.read_exact(&mut buf).await.unwrap();
    assert_eq!(buf[1], 0);
    s
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn churn() {
    let mut seed = std::env::var("CHURN_SEED").map_or(35041, |s| s.parse::<u64>().unwrap());
    let seconds = std::env::var("CHURN_SECONDS").map_or(1200, |s| s.parse().unwrap());
    eprintln!("seed={seed} seconds={seconds}");
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        seed >> 32
    };
    let dir = test_host::private_dir().unwrap();
    let d = dir.path();
    let ctl = d.join("ctl");
    let wire = d.join("vm");
    let file = d.join("route.json");
    let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let spec = format!("socks5h://{}", proxy.local_addr().unwrap());
    let config = |extra: bool| {
        let mut doc = json!({"control":format!("unix:{}",ctl.display()),"probe":"off",
            "networks":{"a":spec,"b":spec},
            "guests":[{"wire":format!("unix:{}",wire.display()),"name":"vm","via":"a","net":"10.66.0.0/24"}]});
        if extra {
            doc["networks"]["third"] = spec.clone().into();
            doc["guests"][0]["via"] = "third".into();
            doc["guests"].as_array_mut().unwrap().push(json!({"name":"aux","wire":format!("unix:{}/aux",d.display()),"net":"10.67.0.0/24","via":"third"}));
        }
        fs::write(&file, doc.to_string()).unwrap();
    };
    config(false);
    let log = d.join("err");
    let mut child = spawn(d, &file, &log, &["--no-proxy"]);
    for _ in 0..200 {
        if d.join("ready.json").exists() {
            break;
        }
        assert!(
            child.try_wait().unwrap().is_none(),
            "{}",
            fs::read_to_string(&log).unwrap()
        );
        sleep(Duration::from_millis(25)).await;
    }
    let (stack, pump) = guest_on(&wire);
    let start = Instant::now();
    let mut count = 0;
    let mut report = 0;
    let mut failures = 0;
    while start.elapsed().as_secs() < seconds {
        let mode = next() % 4;
        let delay = next() % 150 + 10;
        let data: Vec<_> = (0..(1024 + next() % 180000))
            .map(|_| next() as u8)
            .collect();
        timeout(Duration::from_secs(12), async {
            post(&ctl, "add-network", json!({"name":"hot","spec":spec})).await;
            let state = post(
                &ctl,
                "add-door",
                json!({"listen":"tcp://127.0.0.1:0","via":"hot"}),
            )
            .await;
            let listen = state["doors"][0]["listen"].as_str().unwrap();
            let (mut client, mut server) = tokio::join!(door(listen), accept(&proxy));
            let (mut guest, mut far) = tokio::join!(
                async {
                    let mut g = stack
                        .connect("93.184.216.34:443".parse::<std::net::SocketAddr>().unwrap())
                        .await
                        .unwrap();
                    g.established().await.unwrap();
                    g
                },
                accept(&proxy)
            );
            guest.write_all(b"start").await.unwrap();
            let mut head = [0; 5];
            far.read_exact(&mut head).await.unwrap();
            assert_eq!(&head, b"start");
            if mode != 2 {
                guest.shutdown();
            }
            let changes = async {
                let via = if next() % 2 == 0 { "a" } else { "b" };
                let state = post(&ctl, "set-guest", json!({"name":"vm","set":{"via":via}})).await;
                assert!(state["guests"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|g| g["name"] == "vm" && g["way"]["asked"] == via));
                post(&ctl, "remove-door", json!({"listen":listen})).await;
                post(&ctl, "remove-network", json!({"name":"hot"})).await;
                let extra = next() % 2 == 0;
                config(extra);
                let state = post(&ctl, "reload", json!({})).await;
                assert_eq!(state["doors"].as_array().unwrap().len(), 0);
                assert_eq!(
                    state["guests"].as_array().unwrap().len(),
                    1 + extra as usize
                );
                assert_eq!(
                    state["networks"].as_array().unwrap().len(),
                    2 + extra as usize
                );
                assert_eq!(d.join("aux").exists(), extra);
            };
            let send = async {
                server.write_all(&data).await.unwrap();
                server.shutdown().await.unwrap();
                if mode == 2 {
                    guest.write_all(&data).await.unwrap();
                    sleep(Duration::from_millis(delay)).await;
                    guest.abort();
                    let mut got = Vec::new();
                    let _ = far.read_to_end(&mut got).await;
                    assert!(data.starts_with(&got), "guest sent different bytes");
                } else {
                    let mut eof = [0; 1];
                    assert_eq!(far.read(&mut eof).await.unwrap(), 0);
                    far.write_all(&data).await.unwrap();
                    if mode == 1 {
                        #[allow(deprecated)]
                        far.set_linger(Some(Duration::ZERO)).unwrap();
                    } else {
                        far.shutdown().await.unwrap();
                    }
                }
                drop(far);
                (guest, server)
            };
            let (_, (mut guest, _)) = tokio::join!(changes, send);
            sleep(Duration::from_millis(delay)).await;
            let mut back = Vec::new();
            client.read_to_end(&mut back).await.unwrap();
            assert!(
                back == data,
                "door {count}: {} of {}",
                back.len(),
                data.len()
            );
            if mode != 2 {
                back.clear();
                let end = guest.read_to_end(&mut back).await;
                let bytes = match mode {
                    1 => data.starts_with(&back),
                    _ => back == data,
                };
                if !bytes || (mode == 1) != end.is_err() {
                    failures += 1;
                    eprintln!(
                        "round={count} mode={mode} got={} want={} end={end:?}",
                        back.len(),
                        data.len()
                    );
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timeout round={count} mode={mode}"));
        count += 1;
        if start.elapsed().as_secs() >= report {
            let root = format!("/proc/{}", child.id());
            let fd = fs::read_dir(format!("{root}/fd")).unwrap().count();
            let rss = fs::read_to_string(format!("{root}/status")).unwrap();
            eprintln!(
                "t={} rounds={count} failures={failures} fd={fd} {}",
                start.elapsed().as_secs(),
                rss.lines().find(|l| l.starts_with("VmRSS")).unwrap()
            );
            report += 30;
        }
    }
    pump.abort();
    assert_eq!(term(&mut child), Some(0));
    let err = fs::read_to_string(log).unwrap();
    assert!(!err.contains("panicked"));
    eprintln!("rounds={count} failures={failures}");
    assert_eq!(failures, 0);
}
