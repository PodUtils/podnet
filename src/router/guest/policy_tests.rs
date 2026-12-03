//! The tests of the policy of a guest wire (T-634, GitHub #805): the
//! default blocks, the fake-IP DNS with `allow_domains`, the refusal of an
//! IP literal, the fake addresses of another guest, and the pinhole of
//! `host_gateway`.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use podnet_netns::dns;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::kit::*;
use super::policy::{block_rule, GuestNets, Keys, Pass, Policy};
use super::GuestConfig;
use crate::network::Target;

/// The config of a guest of the net `net` with the policy keys `extra`
/// (YAML lines of the guest).
fn config(net: &str, extra: &str) -> GuestConfig {
    let text = format!(
        "networks:\n  a: direct\nguests:\n  - wire: unix:/unused\n    net: {net}\n    via: a\n{extra}"
    );
    crate::router::parse(&text)
        .unwrap()
        .guests
        .into_iter()
        .next()
        .unwrap()
}

fn policy(net: &str, extra: &str, nets: &Arc<GuestNets>) -> Policy {
    let config = config(net, extra);
    let keys = Keys::parse("guests[0]", &config).unwrap();
    Policy::new(keys, config.net.parse().unwrap(), nets.clone())
}

/// The fake address that the DNS of `policy` gives `name`; `None` for an
/// answer with no address (NXDOMAIN).
fn resolve(policy: &Policy, name: &str) -> Option<Ipv4Addr> {
    let query = dns::build_query(7, name, dns::TYPE_A).unwrap();
    let answer = policy.answer(&query).expect("an answer");
    match dns::parse_answers(&answer).unwrap_or_default().first() {
        Some(IpAddr::V4(ip)) => Some(*ip),
        _ => None,
    }
}

fn rule_of(result: Result<Pass, crate::network::Failure>) -> String {
    let e = result.expect_err("a refusal");
    let text = e.text().to_string();
    text.rsplit_once('(')
        .map(|(_, r)| r.trim_end_matches(')').to_string())
        .unwrap_or(text)
}

/// The default blocks of GitHub #805, requirement 3: each net of the list,
/// in one table, with the rule that holds it, and addresses next to the
/// nets that pass.
#[test]
fn guest_policy_default_blocks_hold_each_net_of_the_list() {
    let cases: &[(&str, Option<&str>)] = &[
        ("10.0.0.1", Some("fixed:private")),
        ("10.255.255.255", Some("fixed:private")),
        ("172.16.0.1", Some("fixed:private")),
        ("172.31.255.254", Some("fixed:private")),
        ("192.168.1.1", Some("fixed:private")),
        ("127.0.0.1", Some("fixed:loopback")),
        ("127.255.0.9", Some("fixed:loopback")),
        ("::1", Some("fixed:loopback")),
        ("169.254.169.254", Some("fixed:metadata")),
        ("169.254.1.1", Some("fixed:link-local")),
        ("fe80::1", Some("fixed:link-local")),
        ("100.64.0.1", Some("fixed:cgnat")),
        ("100.127.255.254", Some("fixed:cgnat")),
        ("fc00::1", Some("fixed:private")),
        ("fdff::1", Some("fixed:private")),
        ("::ffff:127.0.0.1", Some("fixed:loopback")),
        ("::ffff:8.8.8.8", Some("guest:ipv4-mapped")),
        ("64:ff9b::a9fe:a9fe", Some("fixed:metadata")),
        ("64:ff9b::808:808", Some("guest:nat64")),
        ("64:ff9b:1::1", Some("guest:nat64")),
        ("64:ff9b:1:ffff::1", Some("guest:nat64")),
        ("8.8.8.8", None),
        ("11.0.0.1", None),
        ("172.32.0.1", None),
        ("192.169.0.1", None),
        ("100.128.0.1", None),
        ("169.255.0.1", None),
        ("2606:4700::1111", None),
        ("64:ff9b:2::1", None),
    ];
    for (ip, want) in cases {
        let got = block_rule(ip.parse().unwrap());
        assert_eq!(got.as_deref(), *want, "{ip}");
    }
    // The policy applies them to an IPv4 address before the rules; with
    // `default_blocks: false` only the loopback and the link-local nets stay.
    let nets = Arc::default();
    let on = policy("10.66.0.0/24", "", &nets);
    let off = policy("10.66.0.0/24", "    default_blocks: false\n", &nets);
    for (ip, want) in cases {
        let Ok(IpAddr::V4(v4)) = ip.parse::<IpAddr>() else {
            continue;
        };
        match want {
            Some(rule) => assert_eq!(rule_of(on.tcp(v4, 443)), *rule, "{ip}"),
            None => assert!(on.tcp(v4, 443).is_ok(), "{ip}"),
        }
        let always = matches!(
            want,
            Some("fixed:loopback" | "fixed:link-local" | "fixed:metadata")
        );
        assert_eq!(
            off.tcp(v4, 443).is_err(),
            always,
            "{ip} with no default blocks"
        );
        assert_eq!(on.udp(v4, 53).is_err(), want.is_some(), "udp {ip}");
    }
}

/// The policy keys that are wrong name their key and exit 78 at the start.
#[test]
fn guest_policy_keys_name_the_key_that_is_wrong() {
    let cases = [
        ("    egress: closed\n", "guests[0].egress"),
        (
            "    egress: open\n    allow_cidrs:\n      - 1.2.3.0/24\n",
            "guests[0].egress",
        ),
        ("    dns: real\n", "guests[0].dns"),
        (
            "    dns: off\n    allow_domains:\n      - a.example:443\n",
            "guests[0].dns",
        ),
        (
            "    allow_domains:\n      - a.example\n",
            "guests[0].allow_domains[0]",
        ),
        (
            "    allow_domains:\n      - a.example:0\n",
            "guests[0].allow_domains[0]",
        ),
        (
            "    allow_cidrs:\n      - 1.2.3.0/40\n",
            "guests[0].allow_cidrs[0]",
        ),
        (
            "    allow_cidrs:\n      - 2001:db8::/32\n",
            "guests[0].allow_cidrs[0]",
        ),
        (
            "    host_gateway:\n      - gw.internal:4000\n",
            "guests[0].host_gateway[0]",
        ),
        (
            "    host_gateway:\n      - gw.internal=unix:/run/g.sock\n",
            "guests[0].host_gateway[0]",
        ),
        (
            "    host_gateway:\n      - gw.internal:4000=tcp:/run/g.sock\n",
            "guests[0].host_gateway[0]",
        ),
        (
            "    host_gateway:\n      - 10.0.0.1:4000=unix:/run/g.sock\n",
            "guests[0].host_gateway[0]",
        ),
    ];
    for (extra, key) in cases {
        let text = format!(
            "networks:\n  a: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n{extra}"
        );
        let err = format!("{:#}", crate::router::parse(&text).expect_err(key));
        assert!(err.contains(key), "{key}: {err}");
    }
}

/// GitHub #805, acceptance criterion 2, in the policy: a name of
/// `allow_domains` gets a fake address and goes out by its name; a name
/// that the list does not have gets NXDOMAIN; an IP literal, a port that
/// the list does not have, a block and a fake address of another guest are
/// refused. Each guest has its own table, and a flow to the net of another
/// guest is refused.
#[test]
fn guest_policy_restricted_names_and_sibling_guests() {
    let nets: Arc<GuestNets> = Arc::default();
    nets.add(1, "10.66.0.0/24".parse().unwrap());
    nets.add(2, "203.0.113.0/24".parse().unwrap());
    let one = policy(
        "10.66.0.0/24",
        "    allow_domains:\n      - api.github.com:443\n      - .npmjs.org:443\n    allow_cidrs:\n      - 93.184.216.0/24:443\n",
        &nets,
    );
    let two = policy(
        "203.0.113.0/24",
        "    dns: fake\n    default_blocks: false\n",
        &nets,
    );
    assert_eq!(resolve(&one, "evil.example"), None);
    assert_eq!(resolve(&one, "localhost"), None);
    let github = resolve(&one, "api.github.com").unwrap();
    let npm = resolve(&one, "registry.npmjs.org").unwrap();
    assert_eq!(resolve(&one, "API.GitHub.com."), Some(github));
    assert_eq!(
        one.tcp(github, 443).unwrap(),
        Pass::Out(Target::Name {
            host: "api.github.com".into(),
            port: 443
        })
    );
    assert!(one.tcp(npm, 443).is_ok());
    assert_eq!(rule_of(one.tcp(github, 80)), "guest:allow_domains");
    assert_eq!(
        rule_of(one.tcp("1.1.1.1".parse().unwrap(), 443)),
        "guest:allow_cidrs"
    );
    assert!(one.tcp("93.184.216.34".parse().unwrap(), 443).is_ok());
    assert_eq!(
        rule_of(one.tcp("93.184.216.34".parse().unwrap(), 80)),
        "guest:allow_cidrs"
    );
    assert_eq!(
        rule_of(one.tcp("169.254.169.254".parse().unwrap(), 80)),
        "fixed:metadata"
    );
    assert_eq!(
        rule_of(one.tcp("127.0.0.1".parse().unwrap(), 443)),
        "fixed:loopback"
    );
    // The guest two has its own table: its first names take addresses that
    // the guest one did not give, and the guest one cannot use them.
    for name in ["b.example", "c.example", "d.example"] {
        resolve(&two, name).unwrap();
    }
    let sibling = resolve(&two, "e.example").unwrap();
    assert_eq!(rule_of(one.tcp(sibling, 443)), "guest:fake-ip");
    assert_eq!(
        rule_of(two.tcp("10.66.0.4".parse().unwrap(), 443)),
        "guest:guest-net"
    );
    assert_eq!(
        rule_of(one.tcp("203.0.113.9".parse().unwrap(), 443)),
        "guest:guest-net"
    );
    assert!(two.tcp("198.51.100.7".parse().unwrap(), 22).is_ok());
    assert!(
        two.udp(sibling, 443).is_err(),
        "a datagram to a fake address"
    );
}

/// GitHub #805, acceptance criterion 2, on a guest wire: the guest asks the
/// fake-IP DNS of the router, connects to the fake address, and the way
/// dials the name. Each refusal is a RST at once, and no way dials.
#[tokio::test]
async fn guest_policy_on_the_wire_reaches_an_allowed_name_and_refuses_at_once() {
    let text = "networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    allow_domains:\n      - api.github.com:443\n";
    let a = Fake::new("A");
    let rig = Rig::new(text, a.clone(), Fake::new("B")).await;
    let mut dns_socket = rig.guest.bind_udp(at(GUEST, 40053)).await.unwrap();
    let mut ask = async |name: &str| {
        let query = dns::build_query(9, name, dns::TYPE_A).unwrap();
        dns_socket
            .send_to(&query, at("10.66.0.1", 53))
            .await
            .unwrap();
        let mut buf = vec![0u8; 512];
        let (n, from) = within(5, "the DNS answer", dns_socket.recv_from(&mut buf))
            .await
            .unwrap();
        assert_eq!(from, at("10.66.0.1", 53));
        dns::parse_answers(&buf[..n]).unwrap_or_default()
    };
    let IpAddr::V4(fake) = ask("api.github.com").await[0] else {
        panic!("no IPv4 answer");
    };
    assert!(ask("example.com").await.is_empty(), "a name off the list");
    let mut c = rig.guest.connect(at(&fake.to_string(), 443)).await.unwrap();
    within(5, "handshake", c.established()).await.unwrap();
    c.write_all(b"hi").await.unwrap();
    let mut got = [0u8; 4];
    within(5, "echo", c.read_exact(&mut got)).await.unwrap();
    assert_eq!(&got, b"A|hi");
    // `direct` resolves on this host: the router dials the checked address
    // of the name (T-654).
    assert_eq!(a.dialed(), ["140.82.112.5:443".to_string()]);
    for (ip, port) in [
        ("169.254.169.254", 80),
        ("127.0.0.1", 443),
        ("93.184.216.34", 443),
        ("198.18.0.200", 443),
        (&fake.to_string()[..], 80),
    ] {
        let started = std::time::Instant::now();
        let mut refused = rig.guest.connect(at(ip, port)).await.unwrap();
        let err = within(5, ip, refused.established()).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused, "{ip}");
        assert!(started.elapsed() < Duration::from_millis(900), "{ip}");
    }
    assert_eq!(a.dialed().len(), 1, "a refused flow was dialed");
    assert_eq!(rig.stats().policy_refused.load(Ordering::Relaxed), 5);
    let status = rig.router.status();
    assert_eq!(status["guests"][0]["policy"]["egress"], "restricted");
    assert_eq!(status["guests"][0]["policy"]["dns"], "fake");
}

/// GitHub #805, acceptance criterion 3: with `host_gateway`, the name and
/// the port of the pinhole (and the address of the router at that port) go
/// to the unix socket; another port of that name is refused, and another
/// port of the router is dropped.
#[tokio::test]
async fn guest_policy_host_gateway_reaches_only_its_socket() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gateway.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = s.write_all(b"GW|").await;
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    let text = format!(
        "networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    host_gateway:\n      - gateway.pod.internal:4000=unix:{}\n",
        path.display()
    );
    let a = Fake::new("A");
    let rig = Rig::new(&text, a.clone(), Fake::new("B")).await;
    let policy = rig.router.live.guests.policy(0);
    let fake = resolve(&policy, "gateway.pod.internal").unwrap();
    for (ip, what) in [
        (fake.to_string(), "the name"),
        ("10.66.0.1".into(), "the router"),
    ] {
        let mut c = rig.guest.connect(at(&ip, 4000)).await.unwrap();
        within(5, what, c.established()).await.expect(what);
        c.write_all(b"ok").await.unwrap();
        let mut got = [0u8; 5];
        within(5, what, c.read_exact(&mut got)).await.unwrap();
        assert_eq!(&got, b"GW|ok", "{what}");
    }
    let mut other = rig
        .guest
        .connect(at(&fake.to_string(), 4001))
        .await
        .unwrap();
    let err = within(5, "another port", other.established())
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
    let mut closed = rig.guest.connect(at("10.66.0.1", 22)).await.unwrap();
    let none = tokio::time::timeout(Duration::from_millis(1500), closed.established()).await;
    assert!(
        !matches!(none, Ok(Ok(()))),
        "the router answered on port 22"
    );
    assert!(a.dialed().is_empty(), "a flow of the pinhole went out");
}
