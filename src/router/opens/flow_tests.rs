//! The tests of the flows of `rule_opens`: the addresses of the host, the names, a
//! restricted guest, and a flow that outlives its rule.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::tests::{goes, router, text, ways};
use super::*;
use crate::network::{Class, Target, Way};
use crate::router::guest::guard::Guard;
use crate::router::guest::kit::*;
use crate::router::guest::wire;
use crate::router::user_rules::Keep;
use crate::router::{parse, Router};

/// An address of the host stays closed, also when a rule names it and with
/// `block_host: false`: the listeners of the host, the doors of the router and the
/// published ports of other guests are there. The rest of the net is open.
#[tokio::test]
async fn an_open_net_opens_no_address_of_the_host() {
    for key in ["", "    block_host: true\n", "    block_host: false\n"] {
        for way in ["direct", "process", "http://192.0.2.1:8080"] {
            let keys = format!("    rule_opens: rules\n    dns: fake\n{key}");
            let rules = "cidr:192.168.1.5/32=a\ncidr:192.168.0.0/16=a\ntcp:10.1.2.3:443=a\ndomain:.lan.test=a\n";
            let (_dir, text) = text(rules, "", &keys);
            let text = text.replace("  a: direct", &format!("  a: {way}"));
            let router = router(&text);
            let policy = router.live.guests.policy(0);
            assert_eq!(goes(&router, "192.168.1.5"), ["A"; 2], "{key} {way}");
            policy.set_host(&["127.0.0.1", "192.168.1.5", "10.1.2.3", "fd00::5"]);
            assert_eq!(
                goes(&router, "192.168.1.5"),
                ["host:address"; 2],
                "{key} {way}"
            );
            assert_eq!(goes(&router, "10.1.2.3")[0], "host:address", "{key} {way}");
            assert_eq!(goes(&router, "192.168.1.6"), ["A"; 2], "{key} {way}");
            let names = [
                ("nas.lan.test", [192, 168, 1, 5]),
                ("pc.lan.test", [192, 168, 1, 6]),
            ];
            router.guests[0]
                .set_resolver(Arc::new(Names(names.map(|(n, ip)| (n, ip.into())).into())));
            // `process` can have a proxy, which resolves the name at its far end.
            if way != "direct" {
                continue;
            }
            for datagram in [false, true] {
                let what = format!("{key} {way} {datagram}");
                assert_eq!(
                    calls(&router, "pc.lan.test", datagram).await,
                    Ok(()),
                    "{what}"
                );
                let host = calls(&router, "nas.lan.test", datagram).await;
                assert!(host.expect_err(&what).contains("host:address"), "{what}");
            }
        }
    }
}

/// The open of a flow of the guest to `name`:443, with its guard: the refusal.
async fn calls(router: &Router, name: &str, datagram: bool) -> Result<(), String> {
    let guest = &router.guests[0];
    let target: Target = format!("{name}:443").parse().unwrap();
    let flow = guest.flow(&target, datagram).unwrap();
    let way = flow.way.clone();
    let guard = Guard {
        policy: router.live.guests.policy(0),
        resolve: guest.resolver(),
        flow,
    };
    let end = Instant::now() + Duration::from_secs(5);
    let done = match datagram {
        false => guard.scope(way.dial.dial(&target, end)).await.map(|_| ()),
        true => guard
            .scope(way.dial.datagrams_to(&target))
            .await
            .map(|_| ()),
    };
    done.map_err(|e| {
        assert_eq!(e.class, Class::Policy, "{name}: {e}");
        e.text().to_string()
    })
}

/// The real `direct`: a listener of this host on its own private address gets no
/// connection of the guest.
#[tokio::test]
async fn a_service_of_this_host_is_not_in_the_open_net() {
    crate::test_host::need_loopback!();
    let own = crate::transfer::connect::addresses().into_iter();
    let mut own = own.filter_map(|ip| match ip {
        IpAddr::V4(ip) if can_open(ip) && ip.octets()[..3] != [10, 66, 0] => Some(ip),
        _ => None,
    });
    let Some(ip) = own.next_back() else {
        eprintln!("this host has no private IPv4 address: the test needs one");
        return;
    };
    let listener = tokio::net::TcpListener::bind((ip, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for key in ["", "    block_host: false\n"] {
        let keys = format!("    rule_opens: rules\n{key}");
        let (_dir, text) = text(&format!("cidr:{ip}/32=a\n"), "", &keys);
        let direct = Way::destination(Arc::new(crate::dialers::Direct));
        let ways = HashMap::from([("a".into(), direct), ("b".into(), Fake::new("B").way())]);
        let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
        let (near, far) = wire::seqpacket_pair().unwrap();
        let policy = router.live.guests.policy(0);
        let served = router.guests[0]
            .clone()
            .serve_with(wire::Opened::Packets(near), policy);
        let served = tokio::spawn(served);
        let guest = pod_netstack::NetStack::over_link(guest_config());
        let tasks = join(&guest, far);
        let mut c = guest.connect(SocketAddr::from((ip, port))).await.unwrap();
        let e = within(5, "the RST", c.established())
            .await
            .expect_err("open");
        assert_eq!(e.kind(), ErrorKind::ConnectionRefused, "{key}");
        let none = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
        assert!(none.is_err(), "{key}: the listener got a connection");
        served.abort();
        tasks.iter().for_each(|task| task.abort());
    }
}

/// A restricted guest needs the net of a name in `allow_cidrs` too, at the port.
/// `allow_domains` names the name only.
#[tokio::test]
async fn a_restricted_guest_needs_the_net_of_a_name() {
    let names = "    rule_opens: rules\n    dns: fake\n    allow_domains:\n      - \"*.tail.test:443\"\n      - in.tail.test:443\n";
    // The nets, and whether the name goes.
    let rows = [
        ("", false),
        ("    allow_cidrs:\n      - 93.184.216.0/24\n", false),
        ("    allow_cidrs:\n      - 100.64.0.0/16:80\n", false),
        ("    allow_cidrs:\n      - 100.64.0.0/16:443\n", true),
        ("    allow_cidrs:\n      - 100.64.0.9\n", true),
    ];
    for (nets, open) in rows {
        let keys = format!("{names}{nets}");
        let (_dir, text) = text("domain:.tail.test=a\ncidr:100.64.0.0/10=a\n", "", &keys);
        let router = router(&text);
        let table = vec![
            ("in.tail.test", [100, 64, 0, 9].into()),
            ("web.tail.test", [93, 184, 216, 34].into()),
        ];
        router.guests[0].set_resolver(Arc::new(Names(table)));
        for datagram in [false, true] {
            let what = format!("{nets:?} {datagram}");
            assert_eq!(
                calls(&router, "web.tail.test", datagram).await,
                Ok(()),
                "{what}"
            );
            match calls(&router, "in.tail.test", datagram).await {
                Ok(()) => assert!(open, "{what}: it goes"),
                Err(e) => assert!(!open && e.contains("guest:allow_cidrs"), "{what}: {e}"),
            }
        }
    }
}

/// A `reject` of the operator for a name closes the way of the user to the open
/// net by this name. The operator's own rules are not closed by it.
#[tokio::test]
async fn a_reject_of_a_name_holds_against_the_user() {
    let user = "domain:nas.test=a\ndomain:pc.test=a\ncidr:192.168.0.0/16=a\n";
    let keys = "    rule_opens: all\n    dns: fake\n";
    let (_dir, text) = text("domain:nas.test=reject\n", user, keys);
    let router = router(&text);
    let ip: IpAddr = [192, 168, 1, 5].into();
    router.guests[0].set_resolver(Arc::new(Names(vec![("nas.test", ip), ("pc.test", ip)])));
    for datagram in [false, true] {
        assert_eq!(calls(&router, "pc.test", datagram).await, Ok(()));
        let refused = calls(&router, "nas.test", datagram).await;
        assert!(refused.expect_err("nas").contains("fixed:private"));
    }
}

/// Wait until `done` says so.
async fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A flow that is open when its rule goes goes on, and the status says it. A new
/// flow is refused. The flow leaves the count at its end.
#[tokio::test]
async fn the_status_counts_the_flows_that_outlive_their_rule() {
    let (dir, text) = text("", "cidr:100.64.0.0/10=a\n", "    rule_opens: all\n");
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    let flows = || {
        let flows = rig.router.status()["guests"][0]["flows"].clone();
        [&flows["rule_opened"], &flows["rule_outlived"]].map(|n| n.as_u64().unwrap())
    };
    assert_eq!(flows(), [0, 0]);
    let mut c = rig.guest.connect(at("100.64.0.9", 443)).await.unwrap();
    within(5, "the handshake", c.established()).await.unwrap();
    let mut other = rig.guest.connect(at("93.184.216.34", 443)).await.unwrap();
    within(5, "the other one", other.established())
        .await
        .unwrap();
    let mut udp = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let mut buf = [0u8; 64];
    udp.send_to(b"1", at("100.64.0.9", 53)).await.unwrap();
    within(5, "udp", udp.recv_from(&mut buf)).await.unwrap();
    wait("two flows", || flows() == [2, 0]).await;
    // The ledger of the ways has each of them.
    let used = rig.router.guests[0].ledger.used();
    let count = |way: &str| (used[way].tcp, used[way].udp, used[way].open);
    assert_eq!((count("a"), count("b")), ((1, 1, 2), (1, 0, 1)));

    let file = dir.path().join("user_rules");
    std::fs::write(&file, "cidr:100.64.0.0/10=b\n").unwrap();
    wait("another way", || flows() == [2, 2]).await;
    std::fs::write(&file, "cidr:100.64.0.0/10=a\n").unwrap();
    wait("the way is back", || flows() == [2, 0]).await;
    std::fs::write(&file, "# none\n").unwrap();
    wait("the rule went", || flows() == [2, 2]).await;

    let mut n = rig.guest.connect(at("100.64.0.10", 443)).await.unwrap();
    within(5, "a new flow", n.established())
        .await
        .expect_err("it goes");
    c.write_all(b"x").await.unwrap();
    let mut got = [0u8; 3];
    within(5, "the open flow", c.read_exact(&mut got))
        .await
        .unwrap();
    assert_eq!(&got, b"A|x");
    c.abort();
    wait("the flow ended", || flows() == [1, 1]).await;
}

/// The log says each change one time: what opens, what does not open any more, and
/// the flows that go on.
#[tokio::test]
async fn the_log_says_a_flow_that_outlives_its_rule() {
    let rules = "domain:in.test=a\ncidr:100.64.0.0/10=a\ncidr:10.0.0.0/7=b\n";
    let (dir, text) = text(rules, "", "    rule_opens: rules\n    dns: fake\n");
    let keep = Keep::dry(None);
    let router = Router::build_in(&parse(&text).unwrap(), ways(), None, &keep).unwrap();
    let guest = &router.guests[0];
    let layers = &guest.layers();
    let news = || layers.opens().unwrap().news(layers);
    let wide = "rules line 3: cidr:10.0.0.0/7=b opens no private net: it is wider than each net that a rule can open";
    assert_eq!(news(), ["rules line 2 opens 100.64.0.0/10 over a", wide]);
    assert_eq!(news(), [""; 0]);

    // One flow by address, and one by name.
    let target: Target = "100.64.0.9:443".parse().unwrap();
    let way = layers.opening([100, 64, 0, 9].into(), 443, false).unwrap();
    let by_address = guest.opened(way, false);
    by_address.begins(&target);
    guest.set_resolver(Arc::new(Names(vec![("in.test", [100, 64, 0, 9].into())])));
    let target: Target = "in.test:443".parse().unwrap();
    let by_name = guest.flow(&target, false).unwrap();
    let guard = Guard {
        policy: router.live.guests.policy(0),
        resolve: guest.resolver(),
        flow: by_name.clone(),
    };
    let end = Instant::now() + Duration::from_secs(5);
    guard
        .scope(by_name.way.dial.dial(&target, end))
        .await
        .unwrap();
    assert_eq!(layers.opened_flows(), Some((2, 0)));

    let file = dir.path().join("rules");
    let put = async |text: &str| {
        let before = layers.standing();
        std::fs::write(&file, text).unwrap();
        wait(text, || {
            layers.pick(&target, false);
            !layers.standing().same(&before)
        })
        .await;
        news()
    };
    // The name of one flow goes, and the net stays.
    let rest = "cidr:100.64.0.0/10=a\ncidr:10.0.0.0/7=b\n";
    let goes_on =
        "open flows go on to an address that no rule opens for them now; each one ends by itself";
    assert_eq!(put(rest).await, [format!("1 {goes_on}")]);
    assert_eq!(
        put("cidr:10.0.0.0/7=b\n").await,
        [
            "rules does not open 100.64.0.0/10 over a now".to_string(),
            format!("1 {goes_on}")
        ]
    );
    assert_eq!(layers.opened_flows(), Some((2, 2)));
    drop((by_address, by_name));
    assert_eq!(layers.opened_flows(), Some((0, 0)));
}

/// A guest that gets another way keeps the count of its opened flows. The log gets each
/// change of its rules file after that, also when nothing has the rules of before.
#[tokio::test]
async fn a_change_of_the_guest_keeps_the_opened_flows_and_the_log() {
    let (dir, text) = text("cidr:100.64.0.0/10=a\n", "", "    rule_opens: rules\n");
    let router = router(&text);
    let guest = &router.guests[0];
    let target: Target = "100.64.0.9:443".parse().unwrap();
    let before = guest.turn();
    let way = before
        .layers
        .opening([100, 64, 0, 9].into(), 443, false)
        .unwrap();
    let flow = before.opened(way, false);
    flow.begins(&target);
    let body = br#"{"name":"vm","set":{"via":"a"}}"#;
    router
        .handle("POST", "/route/set-guest", body)
        .await
        .unwrap();
    let layers = guest.layers();
    assert!(!Arc::ptr_eq(&layers, &before.layers));
    assert_eq!(layers.opened_flows(), Some((1, 0)));
    drop((flow, before));
    assert_eq!(layers.opened_flows(), Some((0, 0)));

    let opens = layers.opens().unwrap();
    assert_eq!(lock(&opens.told).list.len(), 1);
    std::fs::write(dir.path().join("rules"), "cidr:8.8.8.0/24=a\n").unwrap();
    wait("the log has the change", || {
        layers.pick(&target, false);
        lock(&opens.told).list.is_empty()
    })
    .await;
}

/// On the wire: with `fallback: reject` of the guest, no flow reaches the fallback of
/// a network that is away, to an open net or to another address. With `allow`, only
/// the flow to the other address does.
#[tokio::test]
async fn the_wire_takes_no_fallback_to_an_open_net() {
    for (key, want) in [("reject", &[][..]), ("allow", &["93.184.216.34:443"])] {
        let keys = format!("    rule_opens: rules\n    fallback: {key}\n");
        let (_dir, text) = text("cidr:100.64.0.0/10=a\ncidr:0.0.0.0/0=a\n", "", &keys);
        let text = format!("optional:\n  a: b\n{text}");
        let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
        let udp = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
        for ip in ["100.64.0.9", "93.184.216.34"] {
            let mut c = rig.guest.connect(at(ip, 443)).await.unwrap();
            let open = within(5, ip, c.established()).await.is_ok();
            let goes = want.iter().any(|to| to.starts_with(ip));
            assert_eq!(open, goes, "{key} {ip}");
            udp.send_to(b"q", at(ip, 53)).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(rig.a.dialed().is_empty(), "{key}");
        assert_eq!(rig.b.dialed(), want, "{key}");
        let sent: Vec<_> = rig.b.udp.sent().iter().map(|(to, _)| *to).collect();
        let udp: Vec<_> = want.iter().map(|_| at("93.184.216.34", 53)).collect();
        assert_eq!(sent, udp, "{key}");
    }
}

/// A `reject` rule of addresses holds for the address that a name of a guest gives,
/// when no rule of the name stands before it. The blocks hold in each case.
#[tokio::test]
async fn a_reject_of_a_net_holds_for_a_name_of_a_guest() {
    let rules = "domain:named.test=a\ndomain:.corp.test=a\ncidr:93.184.216.128/25=a\ncidr:93.184.216.0/24=reject\ndomain:late.test=a\n";
    let (_dir, text) = text(rules, "", "    dns: fake\n");
    let router = router(&text);
    let table = vec![
        ("named.test", [93, 184, 216, 34].into()),
        ("git.corp.test", [93, 184, 216, 34].into()),
        ("lan.corp.test", [10, 1, 2, 3].into()),
        ("loop.corp.test", [127, 0, 0, 1].into()),
        ("late.test", [93, 184, 216, 34].into()),
        ("web.test", [93, 184, 216, 34].into()),
        ("mixed.test", [93, 184, 216, 34].into()),
        ("mixed.test", [198, 51, 100, 9].into()),
        ("high.test", [93, 184, 216, 200].into()),
        ("other.test", [198, 51, 100, 9].into()),
    ];
    router.guests[0].set_resolver(Arc::new(Names(table)));
    for datagram in [false, true] {
        for name in ["late.test", "web.test"] {
            let e = calls(&router, name, datagram).await.expect_err(name);
            assert!(
                e.contains("the rule cidr:93.184.216.0/24 refuses it"),
                "{e}"
            );
        }
        for (name, block) in [
            ("lan.corp.test", "fixed:private"),
            ("loop.corp.test", "fixed:loopback"),
        ] {
            let e = calls(&router, name, datagram).await.expect_err(name);
            assert!(e.contains(block), "{e}");
        }
        for name in [
            "named.test",
            "git.corp.test",
            "mixed.test",
            "high.test",
            "other.test",
        ] {
            assert_eq!(calls(&router, name, datagram).await, Ok(()), "{name}");
        }
    }
}
