//! The tests of the policy of a guest wire (T-634, GitHub #805): the
//! default blocks, the fake-IP DNS with `allow_domains`, the refusal of an
//! IP literal, the fake addresses of another guest, and the pinhole of
//! `host_gateway`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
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

/// E38 #1, E39 #1: an address that the router resolved for a name is
/// checked as IPv4 also when it is an IPv6 address that carries an IPv4
/// address (mapped, compatible, NAT64 `64:ff9b::/96`, each layout of the
/// local-use net `64:ff9b:1::/48`, 6to4). The net of a guest stays refused
/// with the default blocks and with none.
#[test]
fn guest_policy_checks_the_ipv4_inside_a_resolved_address() {
    let nets: Arc<GuestNets> = Arc::default();
    nets.add(1, "10.66.0.0/24".parse().unwrap());
    nets.add(2, "203.0.113.0/24".parse().unwrap());
    let on = policy("10.66.0.0/24", "", &nets);
    let off = policy(
        "10.66.0.0/24",
        "    default_blocks: false
",
        &nets,
    );
    let guest = Some("guest:guest-net");
    let (lo, meta) = (Some("fixed:loopback"), Some("fixed:metadata"));
    // The address, its rule with the default blocks, and with none.
    let cases: &[(&str, Option<&str>, Option<&str>)] = &[
        ("10.66.0.9", guest, guest),
        ("::ffff:10.66.0.9", guest, guest),
        ("::a42:9", guest, guest),
        ("64:ff9b::a42:9", guest, guest),
        // The local-use net of NAT64: 10.66.0.9 in each layout of RFC 6052
        // (a prefix of 48, 56, 64 and 96 bits).
        ("64:ff9b:1:a42:0:900::", guest, guest),
        ("64:ff9b:1:a:42:9::", guest, guest),
        ("64:ff9b:1:0:a:4200:900:0", guest, guest),
        ("64:ff9b:1::a42:9", guest, guest),
        ("2002:a42:9::1", guest, guest),
        ("::ffff:203.0.113.9", guest, guest),
        ("::ffff:127.0.0.1", lo, lo),
        ("64:ff9b::7f00:1", lo, lo),
        ("::ffff:169.254.169.254", meta, meta),
        ("::ffff:10.1.2.3", Some("fixed:private"), None),
        ("::ffff:93.184.216.34", Some("fixed:mapped"), None),
        ("64:ff9b::5db8:d822", Some("fixed:nat64"), None),
        ("93.184.216.34", None, None),
        ("2606:4700::1111", None, None),
    ];
    for (ip, with, without) in cases {
        let addr = SocketAddr::new(ip.parse().unwrap(), 443);
        for (policy, want, what) in [(&on, with, "blocks"), (&off, without, "no blocks")] {
            let got = policy
                .resolved("n.test", addr)
                .err()
                .map(|e| rule_of(Err(e)));
            assert_eq!(got.as_deref(), *want, "{ip} with {what}");
        }
    }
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
        ("0.0.0.1", Some("fixed:unspecified")),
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
        ("::ffff:8.8.8.8", Some("fixed:mapped")),
        ("64:ff9b::a9fe:a9fe", Some("fixed:metadata")),
        ("64:ff9b::808:808", Some("fixed:nat64")),
        ("64:ff9b:1::1", Some("fixed:nat64")),
        ("64:ff9b:1:ffff::1", Some("fixed:nat64")),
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
    // `default_blocks: false` the loopback, the link-local nets and 0.0.0.0/8 stay.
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
            Some(
                "fixed:loopback" | "fixed:link-local" | "fixed:metadata" | "fixed:unspecified"
            )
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
    // A datagram to a fake address goes out as its name, with the checks
    // of TCP (T-887); the fake address of another guest is refused.
    let name = |host: &str, port| Target::Name {
        host: host.into(),
        port,
    };
    assert_eq!(two.udp(sibling, 443).unwrap(), name("e.example", 443));
    assert_eq!(one.udp(github, 443).unwrap(), name("api.github.com", 443));
    for (refused, rule) in [
        (one.udp(sibling, 443), "guest:fake-ip"),
        (one.udp(github, 80), "guest:allow_domains"),
    ] {
        assert_eq!(rule_of(refused.map(Pass::Out)), rule);
    }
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
/// port of the router gets a RST (E16 C1).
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
    let err = within(5, "a closed port of the router", closed.established())
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
    assert!(a.dialed().is_empty(), "a flow of the pinhole went out");
}

/// The check uses the last list that the router read. Each guest has its own key.
#[test]
fn host_addresses_apply_to_new_flows() {
    let nets: Arc<GuestNets> = Arc::default();
    let on = policy("10.66.0.0/24", "", &nets);
    let off = policy("10.66.0.0/24", "    block_host: false\n", &nets);
    let by_name = policy(
        "10.66.0.0/24",
        "    allow_domains:\n      - svc.test:443\n      - .wide.test:443\n",
        &nets,
    );
    let config = crate::router::parse(
        "networks:\n  a: direct\nguests:\n  - wire: unix:/one\n    net: 10.66.0.0/24\n    via: a",
    )
    .unwrap();
    let router = crate::router::Router::plan(&config).unwrap();
    let public = "198.51.100.90".parse::<IpAddr>().unwrap();
    let v6 = "2001:db8::90".parse::<IpAddr>().unwrap();
    let link = "169.254.2.8".parse::<IpAddr>().unwrap();
    for (addresses, present) in [
        (vec![link], false),
        (vec![link, public, v6], true),
        (vec![link], false),
    ] {
        nets.host.replace(Ok(addresses));
        nets.host.replace(Err(std::io::Error::other("read failed")));
        for (p, block) in [(&on, present), (&off, false)] {
            for (ip, denied) in [(public, block), (v6, block), (link, true)] {
                assert_eq!(
                    p.resolved("x.test", (ip, 443).into()).is_err(),
                    denied,
                    "{ip}"
                );
                if let IpAddr::V4(ip) = ip {
                    let echo = super::icmp_tests::ping([10, 66, 0, 7], ip.octets(), 1, 1, b"ping");
                    assert_eq!(
                        super::pump::screen(&router.guests[0], p, &echo),
                        super::pump::Verdict::Drop,
                        "ICMP {ip}"
                    );
                    assert_eq!(p.tcp(ip, 443).is_err(), denied, "TCP {ip}");
                    assert_eq!(p.udp(ip, 53).is_err(), denied, "UDP {ip}");
                }
            }
        }
        assert!(by_name.resolved("svc.test", (public, 443).into()).is_ok());
        assert_eq!(
            by_name.resolved("svc.test", (public, 80).into()).is_err(),
            present
        );
        assert!(by_name.resolved("svc.test", (link, 443).into()).is_err());
        // Who controls the DNS of a domain does not open the host.
        assert_eq!(
            by_name
                .resolved("a.wide.test", (public, 443).into())
                .is_err(),
            present
        );
    }
}

#[test]
fn host_list_includes_the_loopback_interface() {
    let nets = GuestNets::default();
    let addresses = nets.host.addresses();
    // A namespace can have no loopback that is up. It has no such address then. A
    // socket cannot say it: a host can refuse each bind.
    let Ok(table) = std::fs::read_to_string("/proc/net/fib_trie") else {
        return;
    };
    let up = table.contains("127.0.0.1");
    assert_eq!(
        addresses.contains(&IpAddr::V4(Ipv4Addr::LOCALHOST)),
        up,
        "{addresses:?}"
    );
}

/// A question for `name`, whose dots end a label, with the type `kind`.
fn question(name: &str, kind: u16) -> Vec<u8> {
    let labels: Vec<&[u8]> = name.split('.').map(str::as_bytes).collect();
    raw_question(&labels, kind)
}

fn raw_question(labels: &[&[u8]], kind: u16) -> Vec<u8> {
    let mut query = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in labels.iter().filter(|label| !label.is_empty()) {
        query.push(label.len() as u8);
        query.extend_from_slice(label);
    }
    query.push(0);
    query.extend_from_slice(&kind.to_be_bytes());
    query.extend_from_slice(&[0, 1]);
    query
}

/// T-1022: a guest that asks its DNS for an address as a name gets no fake address:
/// a proxy at the far end of a way would connect to that address, which no rule and
/// no block saw. A name with digits in it is a name.
#[test]
fn an_address_is_no_name() {
    let policy = policy("10.66.0.0/24", "    dns: fake\n", &Arc::default());
    let layers = crate::router::rules_layers::Layers::via("a", Fake::new("A").way());
    let rows = [
        ("10.1.2.3", false),
        ("169.254.169.254", false),
        ("93.184.216.34", false),
        ("127.1", false),
        ("0x7f.1", false),
        ("0X7F000001", false),
        ("167838211", false),
        ("10.1.0x203", false),
        ("a.0x", false),
        ("\u{ff11}\u{ff10}.1.2.3", false),
        ("10\u{3002}1\u{3002}2\u{3002}3", false),
        ("10.1.2.3 ", false),
        ("10.1.2.3\0", false),
        ("fe80::1%eth0", false),
        ("[10.1.2.3]", false),
        ("010.1.2.3", false),
        ("10.1.515", false),
        ("\u{661}\u{660}.1.2.3", false),
        ("10.1.2.\u{b3}", false),
        ("10\u{ff0e}1\u{ff0e}2\u{ff0e}3", false),
        ("10\u{ff61}1\u{ff61}2\u{ff61}3", false),
        ("10.1.2.%33", false),
        ("10%2e1%2e2%2e3", false),
        ("10.1.2.3%0", false),
        ("10.1.2.3%eth0", false),
        ("10.1.2.3,", false),
        ("10.1.2.+3", false),
        ("10.1.2.3\u{ad}", false),
        ("10.1.2.3\u{200b}", false),
        ("::1", false),
        ("0x7f.example", true),
        ("10.1.2.3.example", true),
        ("4.3.2.1.in-addr.arpa", true),
        ("1e100.net", true),
        ("a1", true),
        ("x0x1", true),
        ("my_service", true),
        ("_acme-challenge.example.com", true),
        ("_dmarc.example.com", true),
        ("xn--bcher-kva.example", true),
        ("printer.local", true),
        ("git.corp.internal", true),
    ];
    for (name, goes) in rows {
        let answer = policy.answer(&question(name, dns::TYPE_A)).unwrap();
        let found = dns::parse_answers(&answer).unwrap_or_default();
        assert_eq!(found.len(), usize::from(goes), "{name:?}");
        let code = if goes {
            dns::RCODE_NOERROR
        } else {
            dns::RCODE_NXDOMAIN
        };
        assert_eq!(answer[3] & 15, code, "{name:?}");
        let target = Target::Name {
            host: name.into(),
            port: 443,
        };
        for datagram in [false, true] {
            let want = match goes {
                true => Ok(None),
                false => Err("guest:bad-name".to_string()),
            };
            assert_eq!(policy.verdict(&target, &layers, datagram), want, "{name:?}");
        }
    }
    // One label can hold dots: the name is the same text.
    for label in [
        &b"10.1.2.3"[..],
        b"10.1.2.3.",
        b"10.1\xff.2.3",
        b"10.1.2.3\xff",
    ] {
        let answer = policy.answer(&raw_question(&[label], dns::TYPE_A)).unwrap();
        assert_eq!(answer[3] & 15, dns::RCODE_NXDOMAIN, "{label:?}");
    }
}

/// The DNS of a guest gives no address but the fake ones: a question for the name of
/// a fake address, and one for the service records of a name (with their hints of an
/// address), get no record.
#[test]
fn the_other_questions_get_no_record() {
    let policy = policy("10.66.0.0/24", "    dns: fake\n", &Arc::default());
    let fake = resolve(&policy, "web.example").unwrap();
    let [a, b, c, d] = fake.octets();
    let (ptr, srv, svcb, https, any, txt) = (12, 33, 64, 65, 255, 16);
    let reverse = format!("{d}.{c}.{b}.{a}.in-addr.arpa");
    for (name, kind) in [
        (&*reverse, ptr),
        ("web.example", https),
        ("web.example", svcb),
        ("_443._https.web.example", svcb),
        ("web.example", dns::TYPE_AAAA),
        ("web.example", srv),
        ("web.example", txt),
        ("web.example", any),
    ] {
        let answer = policy.answer(&question(name, kind)).unwrap();
        assert_eq!(answer[3] & 15, dns::RCODE_NOERROR, "{name} {kind}");
        // The counts of the records of the three parts.
        assert_eq!(answer[6..12], [0; 6], "{name} {kind}");
    }
}
