//! The way of a guest and of a network, over the networks of
//! [`crate::router::optional::lab`]. The time is paused.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::network::Target;
use crate::router::optional::lab::*;
use crate::router::Router;

/// `warp` with the fallback `out`; `spare` has the fallback `warp`. The guest asks for
/// `spare`, its Tailscale for `warp`.
const FILE: &str = "networks:\n  out: direct\n  warp: warp\n  spare: socks5h://127.0.0.1:9\ngroups:\n  both: warp*1, out*1\noptional:\n  warp: out\n  spare: warp\nprobe: off\ndoors:\n  - listen: unix:/tmp/r.sock\n    via: spare\nguests:\n  - wire: unix:/unused\n    name: vm\n    net: 10.66.0.0/24\n    via: spare\n    dns: fake\n    tailscale: warp\n";

fn guest(router: &Router, key: &str) -> Value {
    router.status()["guests"][0][key].clone()
}

fn words(way: &Value) -> (&str, Option<&str>, bool, bool) {
    (
        way["asked"].as_str().unwrap(),
        way["now"].as_str(),
        way["fallback_in_use"].as_bool().unwrap(),
        way["refused"].as_bool().unwrap(),
    )
}

/// The way of each guest and each network follows each change of the networks, over
/// a fallback of a fallback too, with its reason and its time.
#[tokio::test(start_paused = true)]
async fn the_status_names_the_way_of_now() {
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    lab.holds_proxy.store(true, Ordering::SeqCst);
    let router = lab.router(FILE).await;
    let way = guest(&router, "way");
    assert_eq!(words(&way), ("spare", Some("out"), true, false));
    assert_eq!(way["reason"], "its first try has not ended");
    assert!(way["since"].as_i64().unwrap() > 1_700_000_000);
    let plain = row(&router, "out")["way"].clone();
    assert_eq!(words(&plain), ("out", Some("out"), false, false));
    assert_eq!(plain["reason"], Value::Null);

    until(&router, "up").await;
    assert_eq!(
        words(&guest(&router, "way")),
        ("spare", Some("warp"), true, false)
    );
    let tailscale = guest(&router, "tailscale_way");
    assert_eq!(words(&tailscale), ("warp", Some("warp"), false, false));
    assert_eq!(tailscale["tls_opened"], false, "WARP pins its key");

    // No session for some seconds: the state stays up, the way changes.
    lab.dead.store(true, Ordering::SeqCst);
    while row(&router, "warp")["fallback_in_use"] == false {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(row(&router, "warp")["state"], "up");
    let now = guest(&router, "tailscale_way");
    assert_eq!(words(&now), ("warp", Some("out"), true, false));
    assert_eq!(now["reason"], "it has no open session");
}

/// `reject`: the way has no name, and the group takes its other member.
#[tokio::test(start_paused = true)]
async fn a_way_that_refuses_has_no_name() {
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    let text = FILE
        .replace("  warp: out\n", "  warp: reject\n")
        .replace("via: spare\n    dns", "via: both\n    dns");
    let router = lab.router(&text).await;
    let way = guest(&router, "tailscale_way");
    assert_eq!(words(&way), ("warp", None, false, true));
    assert_eq!(
        words(&guest(&router, "way")),
        ("both", Some("out"), false, false)
    );
    until(&router, "up").await;
    // Two members take flows: the group has the choice.
    assert_eq!(
        words(&guest(&router, "way")),
        ("both", Some("both"), false, false)
    );
    router.groups[0].1.pin(Some("warp")).unwrap();
    assert_eq!(
        words(&guest(&router, "way")),
        ("both", Some("warp"), false, false)
    );
}

/// The flows and the bytes count for the way that carried them: at the guest, at
/// the network that they asked for, and at the one that took them. The checks of
/// the network count nowhere. A door that went keeps its part.
#[tokio::test(start_paused = true)]
async fn the_flows_count_for_the_way_that_carried_them() {
    let lab = Lab::new([Act::After(Duration::from_secs(5))]);
    let router = lab.router(&file("out")).await;
    let (mut old, _) = open(&router).await.unwrap();
    echoes(&mut old).await;
    let used = |name: &str| row(&router, name)["used"].clone();
    let out = json!({"way": "out", "tcp": 1, "udp": 0, "open": 1, "bytes_up": 4, "bytes_down": 8});
    assert_eq!(used("warp"), json!([out]));
    assert_eq!(used("out"), json!([out]));
    until(&router, "up").await;
    let (mut new, _) = open(&router).await.unwrap();
    echoes(&mut new).await;
    drop(old);
    sleep(400).await;
    assert!(lab.checks.load(Ordering::SeqCst) > 1);
    let closed =
        json!({"way": "out", "tcp": 1, "udp": 0, "open": 0, "bytes_up": 4, "bytes_down": 8});
    let warp =
        json!({"way": "warp", "tcp": 1, "udp": 0, "open": 1, "bytes_up": 4, "bytes_down": 9});
    assert_eq!(used("warp"), json!([closed, warp]));
    assert_eq!(used("out"), json!([closed]));
    let socket = router.doors[0].dial.datagrams().await.unwrap();
    assert_eq!(used("warp")[1]["udp"], 1);
    drop(socket);
    router.live.take("unix:/tmp/r.sock").unwrap();
    assert_eq!(used("warp")[1]["open"], 1, "the flow goes on");
    drop(new);
    assert_eq!(used("warp")[1]["bytes_down"], 9);
    assert_eq!(used("warp")[1]["open"], 0);
}

/// A flow of a guest counts at the guest too, through a rule and a name.
#[tokio::test(start_paused = true)]
async fn a_guest_counts_its_own_flows() {
    let lab = Lab::new([]);
    let router = lab.router(FILE).await;
    until(&router, "up").await;
    let target: Target = TARGET.parse().unwrap();
    let guest_dial = router.guests[0].dial.clone();
    let end = tokio::time::Instant::now() + Duration::from_secs(9);
    let conn = guest_dial.dial(&target, end).await.unwrap();
    assert_eq!(guest(&router, "used")[0]["tcp"], 1);
    assert_eq!(guest(&router, "used")[0]["open"], 1);
    drop(conn);
    assert_eq!(guest(&router, "used")[0]["open"], 0);
}

/// What podnet knows of the TLS on a path, and nothing more.
#[test]
fn only_a_known_proxy_opens_tls() {
    let seen = || {
        Some(Opened {
            by: Some("CN=Corp".into()),
        })
    };
    let by = Some("CN=Corp".to_string());
    for (kind, proxied, seen, want) in [
        ("warp", true, seen(), Some((false, None))),
        ("process", true, seen(), Some((true, by.clone()))),
        ("process", true, None, None),
        ("direct", false, seen(), Some((true, by))),
        ("direct", true, seen(), None),
        ("proxy", true, seen(), None),
        ("chain", false, seen(), None),
    ] {
        assert_eq!(tls_of(kind, proxied, seen), want, "{kind} {proxied}");
    }
}
