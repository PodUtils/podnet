//! The tests of the guest wires of a router that runs (T-633): `add-guest`,
//! `remove-guest` and `GET /route/guests` on the control socket.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::NetStack;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::kit::*;
use super::wire;
use crate::router::{parse, Router};

const DST: &str = "93.184.216.34";

/// A router with the networks `a` and `b` (fake ways) and one guest of the
/// file, `b1`, on the wire `unix:DIR/g1.sock`; its guests are open.
fn router(dir: &std::path::Path) -> (Arc<Router>, Arc<Fake>, Arc<Fake>) {
    let text = format!(
        "networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:{}\n    name: b1\n    net: 10.66.0.0/24\n    via: a\n",
        dir.join("g1.sock").display()
    );
    let (a, b) = (Fake::new("A"), Fake::new("B"));
    let mut ways = std::collections::HashMap::new();
    ways.insert("a".to_string(), a.way());
    ways.insert("b".to_string(), b.way());
    let router = Arc::new(Router::build(&parse(&text).unwrap(), ways).unwrap());
    router.open_guests(false).unwrap();
    (router, a, b)
}

/// A guest stack on the `unix:` wire at `path`.
fn attach(path: &std::path::Path) -> (NetStack, Vec<tokio::task::JoinHandle<()>>) {
    let guest = NetStack::over_link(guest_config());
    let fd = wire::connect_seqpacket(path).unwrap();
    let tasks = join(&guest, fd);
    (guest, tasks)
}

async fn post(router: &Router, route: &str, body: Value) -> Result<Value, u16> {
    router
        .handle("POST", route, body.to_string().as_bytes())
        .await
        .map_err(|a| a.code)
}

/// The Prove of T-633 (GitHub #805, acceptance criterion 1): a second guest
/// is added, carries a flow, and is removed, while a TCP stream of the first
/// guest runs. The stream stays open and loses no byte; the second wire and
/// its socket file go.
#[tokio::test]
async fn guest_wires_add_and_remove_keep_the_stream_of_another_guest() {
    let dir = tempfile::tempdir().unwrap();
    let (router, _a, b) = router(dir.path());
    let (g1, _t1) = attach(&dir.path().join("g1.sock"));
    let c1 = g1.connect(at(DST, 443)).await.unwrap();
    let mut c1 = c1;
    within(5, "handshake of b1", c1.established())
        .await
        .unwrap();
    let data: Vec<u8> = (0..2_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let (mut read, mut write) = tokio::io::split(c1);
    let copy = data.clone();
    // The stream of b1 runs during each change of the guests.
    let writer = tokio::spawn(async move {
        for chunk in copy.chunks(8192) {
            write.write_all(chunk).await.unwrap();
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        write.shutdown().await.unwrap();
    });
    let reader = tokio::spawn(async move {
        let mut got = Vec::new();
        read.read_to_end(&mut got).await.map(|_| got)
    });
    let w2 = dir.path().join("g2.sock");
    let added = post(
        &router,
        "/route/add-guest",
        json!({"wire": format!("unix:{}", w2.display()), "name": "b2",
               "net": "10.66.0.0/24", "via": "b"}),
    )
    .await
    .unwrap();
    assert_eq!(added["guests"].as_array().unwrap().len(), 2, "{added}");
    let listed = router.handle("GET", "/route/guests", b"").await.unwrap();
    assert_eq!(listed["guests"][1]["name"], "b2", "{listed}");
    assert_eq!(listed["guests"][1]["via"], "B", "{listed}");
    {
        let (g2, _t2) = attach(&w2);
        let mut c2 = g2.connect(at("1.1.1.1", 443)).await.unwrap();
        within(5, "handshake of b2", c2.established())
            .await
            .unwrap();
        c2.write_all(b"two").await.unwrap();
        let mut got = [0u8; 5];
        within(5, "echo of b2", c2.read_exact(&mut got))
            .await
            .unwrap();
        assert_eq!(&got, b"B|two");
        assert_eq!(b.dialed(), ["1.1.1.1:443".to_string()]);
        let second = router.live.guests.list()[1].clone();
        assert_eq!(second.stats.tcp_open.load(Ordering::Relaxed), 1);
        let removed = post(&router, "/route/remove-guest", json!({"name": "b2"}))
            .await
            .unwrap();
        assert_eq!(removed["guests"].as_array().unwrap().len(), 1);
        // The flow of b2 ends with its pump: its upstream closes.
        let mut open = 1;
        for _ in 0..100 {
            open = second.stats.tcp_open.load(Ordering::Relaxed);
            if open == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(open, 0, "the flow of b2 stays after remove-guest");
    }
    assert!(!w2.exists(), "the socket file of b2 stays");
    assert!(wire::connect_seqpacket(&w2).is_err());
    within(60, "the writer of b1", writer).await.unwrap();
    let got = within(60, "the reader of b1", reader)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&got[..2], b"A|");
    assert!(
        got[2..] == data[..],
        "the stream of b1 changed: {} of {} bytes",
        got.len() - 2,
        data.len()
    );
    let guests = router.status()["guests"].clone();
    assert_eq!(guests.as_array().unwrap().len(), 1, "{guests}");
    assert_eq!(guests[0]["name"], "b1");
    assert_eq!(
        router.guests[0].stats.tcp_refused.load(Ordering::Relaxed),
        0
    );
}

/// The dry run reads the policy of its own guest: another guest that comes
/// after a guest that went does not take its place, and nothing panics.
#[tokio::test]
async fn the_dry_run_of_a_guest_that_went_has_no_policy() {
    let dir = tempfile::tempdir().unwrap();
    let (router, ..) = router(dir.path());
    let to = |text: &str| router.decide_guest(0, &text.parse().unwrap()).layer;
    assert_eq!(to("10.66.0.1:22"), "policy");
    assert_eq!(to("1.1.1.1:443"), "via");
    post(&router, "/route/remove-guest", json!({"name": "b1"}))
        .await
        .unwrap();
    assert_eq!(to("10.66.0.1:22"), "via");
    let wire = format!("unix:{}", dir.path().join("g2.sock").display());
    let other = json!({"wire": wire, "name": "b2", "net": "10.67.0.0/24", "via": "b"});
    post(&router, "/route/add-guest", other).await.unwrap();
    assert_eq!(to("10.67.0.1:22"), "via");
}

/// Each refusal of `add-guest` and `remove-guest` has its code, and the
/// router stays as it was.
#[tokio::test]
async fn guest_wires_add_and_remove_refuse_with_a_code() {
    let dir = tempfile::tempdir().unwrap();
    let (router, ..) = router(dir.path());
    let g1 = format!("unix:{}", dir.path().join("g1.sock").display());
    let free = format!("unix:{}", dir.path().join("g9.sock").display());
    let guest = |wire: &str, name: &str, via: &str| json!({"wire": wire, "name": name, "net": "10.67.0.0/24", "via": via});
    let cases: Vec<(&str, Value, u16)> = vec![
        (
            "/route/add-guest",
            json!({"wire": free, "net": "10.67.0.0/24"}),
            400,
        ),
        (
            "/route/add-guest",
            json!({"wire": free, "net": "10.67.0.0/24", "via": "a", "port": 1}),
            400,
        ),
        ("/route/add-guest", guest("tcp:/x", "x", "a"), 400),
        ("/route/add-guest", guest(&free, "bad name", "a"), 400),
        ("/route/add-guest", guest(&free, "x", "nowhere"), 404),
        ("/route/add-guest", guest(&g1, "x", "a"), 409),
        ("/route/add-guest", guest(&free, "b1", "a"), 409),
        ("/route/remove-guest", json!({}), 400),
        (
            "/route/remove-guest",
            json!({"wire": g1, "name": "b1"}),
            400,
        ),
        ("/route/remove-guest", json!({"wire": free}), 404),
        ("/route/remove-guest", json!({"name": "b9"}), 404),
    ];
    for (prefix, last) in [(24, 255), (30, 3)] {
        for end in [0, last] {
            for proto in ["tcp", "udp"] {
                let body = json!({
                    "wire": free, "via": "a", "net": format!("10.67.0.0/{prefix}"),
                    "publish": [format!("{proto}:127.0.0.1:2222=10.67.0.{end}:22")]
                });
                let error = router.add_guest(body).await.unwrap_err();
                assert_eq!(error.code, 400);
                assert!(error.to_string().contains("guest.publish[0]"), "{error}");
            }
        }
    }
    for (route, body, code) in cases {
        assert_eq!(
            post(&router, route, body.clone()).await.err(),
            Some(code),
            "{route} {body}"
        );
    }
    assert_eq!(
        router
            .handle("POST", "/route/guests", b"{}")
            .await
            .unwrap_err()
            .code,
        405
    );
    assert_eq!(router.status()["guests"].as_array().unwrap().len(), 1);
    assert!(!dir.path().join("g9.sock").exists());
}
