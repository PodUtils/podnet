//! The tests of the key `dial_timeout`. The ways of the tests take a dial and
//! never answer, as a proxy that is silent.

use std::collections::HashMap;

use tokio::sync::Notify;

use super::*;
use crate::router::guest::kit::*;
use crate::router::{parse, Router};

const DST: &str = "93.184.216.34";

/// A way whose dials have no end.
fn silent(label: &'static str) -> Arc<Fake> {
    Fake::with(label, false, Some(Arc::new(Notify::new())))
}

/// The lines of the key of the networks.
fn of_networks(limits: &str) -> String {
    match limits {
        "" => String::new(),
        limits => format!("dial_timeout:\n  {limits}\n"),
    }
}

/// The key of the file takes `8s` and a count of seconds. Another value names
/// its key, and so does a name that is no network.
#[test]
fn the_value_is_a_time_of_1_s_to_30_s() {
    let guest = "networks:\n  a: direct\nguests:\n  - wire: unix:/x\n    net: 10.66.0.0/24\n    via: a\n    dial_timeout: ";
    for (text, secs) in [("8s", 8), ("8", 8), ("1s", 1), ("30s", 30)] {
        let read = parse(&format!("{guest}{text}\n")).unwrap();
        let want = DialTimeout(Duration::from_secs(secs));
        assert_eq!(read.guests[0].dial_timeout, Some(want), "{text}");
    }
    let door = "networks:\n  a: direct\ndoors:\n  - listen: unix:/x\n    via: a\n";
    let mut bad = Vec::new();
    // A string of digits has no unit.
    for text in [
        "0s", "0", "31s", "1m", "\"8\"", "8 s", "1.5s", "1.5", "-1", "ms", "true",
    ] {
        bad.push((format!("{guest}{text}\n"), "guests[0].dial_timeout: "));
        bad.push((
            format!("{door}    dial_timeout: {text}\n"),
            "doors[0].dial_timeout: ",
        ));
        bad.push((
            format!("{door}dial_timeout:\n  a: {text}\n"),
            "dial_timeout.a: ",
        ));
    }
    for (file, key) in bad {
        let err = format!("{:#}", parse(&file).expect_err(&file));
        assert!(err.starts_with(key), "{key}: {err}");
        assert!(err.contains("from 1s to 30s"), "{err}");
    }
    let file = format!("{door}groups:\n  g: a\ndial_timeout:\n  g: 8s\n");
    let err = parse(&file).expect_err("a group").to_string();
    assert_eq!(err, "dial_timeout.g: not a network of the file");
}

/// The guest gets its RST at the smaller one of its own key and of the key of
/// the network. With no key, the dial goes on.
#[tokio::test]
async fn a_silent_way_costs_a_guest_its_dial_timeout() {
    // The key of the guest, of the network, and the seconds to the RST.
    let rows = [
        ("1s", "", Some(1)),
        ("", "a: 1s", Some(1)),
        ("1s", "a: 20s", Some(1)),
        ("20s", "a: 1s", Some(1)),
        ("", "b: 1s", None),
        ("", "", None),
    ];
    let row = |(guest, network, want): (&'static str, &'static str, Option<u64>)| async move {
        let (_dir, mut text) = rules_file();
        if !guest.is_empty() {
            text += &format!("    dial_timeout: {guest}\n");
        }
        text += &of_networks(network);
        let rig = Rig::new(&text, silent("A"), silent("B")).await;
        let start = std::time::Instant::now();
        let mut c = rig.guest.connect(at(DST, 443)).await.unwrap();
        let done = tokio::time::timeout(Duration::from_secs(4), c.established()).await;
        let what = format!("guest {guest:?}, network {network:?}");
        match (want, done) {
            (Some(secs), Ok(Err(e))) => {
                assert_eq!(e.kind(), std::io::ErrorKind::ConnectionRefused, "{what}");
                let took = start.elapsed();
                assert!(took >= Duration::from_secs(secs), "{what}: {took:?}");
            }
            (None, Err(_)) => {
                let status = rig.router.status();
                assert_eq!(status["guests"][0]["dial_timeout"], 30, "{what}");
            }
            (_, other) => panic!("{what}: {other:?}"),
        }
    };
    futures::future::join_all(rows.map(row)).await;
}

/// The dial of a door ends at the smaller one of its key, the key of the
/// network and the limit of the door. A member of a group keeps the key of
/// its network.
#[tokio::test(start_paused = true)]
async fn a_silent_way_costs_a_door_its_dial_timeout() {
    // The key of the door, of the networks, the way, the seconds of the dial,
    // and a word of the error.
    let rows = [
        ("8s", "", "a", 8, "doors[0]"),
        ("", "a: 8s", "a", 8, "the network a"),
        ("5s", "a: 8s", "a", 5, "doors[0]"),
        ("8s", "a: 5s", "a", 5, "the network a"),
        ("", "a: 5s", "g", 5, "the network a"),
    ];
    for (door, network, via, secs, word) in rows {
        let mut text = format!(
            "networks:\n  a: direct\ngroups:\n  g: a\n{}doors:\n  - listen: unix:/unused\n    via: {via}\n",
            of_networks(network)
        );
        if !door.is_empty() {
            text += &format!("    dial_timeout: {door}\n");
        }
        let ways = HashMap::from([("a".to_string(), silent("A").way())]);
        let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
        let start = Instant::now();
        let target = "example.com:443".parse().unwrap();
        let end = start + Duration::from_secs(30);
        let done = within(60, &text, router.doors[0].dial.dial(&target, end)).await;
        let Err(e) = done else {
            panic!("{text}: a connection")
        };
        assert_eq!(e.class, Class::Timeout, "{text}: {e}");
        assert!(e.text().contains(word), "{text}: {e}");
        assert_eq!(start.elapsed(), Duration::from_secs(secs), "{text}");
    }
}
