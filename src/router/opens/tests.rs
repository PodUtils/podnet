//! The tests of `rule_opens`. The key opens a private net on purpose, so most
//! rows are of what stays closed.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::effects::{lines, Does};
use super::*;
use crate::network::{Class, Target, Way};
use crate::router::guest::guard::Guard;
use crate::router::guest::icmp::{decide, Refusal};
use crate::router::guest::kit::*;
use crate::router::guest::pump::{screen, Verdict};
use crate::router::optional::lab::{until, Act, Lab};
use crate::router::user_rules::Keep;
use crate::router::{parse, Router};

/// The directory of the rules files of a guest, and the file of the router: the
/// networks `a` and `b`, `via: b`, and the policy keys `keys`.
pub(super) fn text(rules: &str, user: &str, keys: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let mut text = "networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:/unused\n    name: vm\n    net: 10.66.0.0/24\n    via: b\n".to_string();
    for (key, rules) in [("rules", rules), ("user_rules", user)] {
        if !rules.is_empty() {
            let path = dir.path().join(key);
            std::fs::write(&path, rules.replace("DIR", dir.path().to_str().unwrap())).unwrap();
            text += &format!("    {key}: {}\n", path.display());
        }
    }
    (dir, text + keys)
}

pub(super) fn ways() -> HashMap<String, Way> {
    let ways = [("a", Fake::new("A")), ("b", Fake::new("B"))];
    ways.map(|(name, fake)| (name.to_string(), fake.way()))
        .into()
}

pub(super) fn router(text: &str) -> Router {
    let router = Router::build(&parse(text).unwrap(), ways()).unwrap();
    // No address of the host that runs the test is in a row.
    router.live.guests.policy(0).set_host(&["127.0.0.1"]);
    router
}

fn effects(router: &Router) -> Vec<effects::Effect> {
    router.guests[0].layers().effects().unwrap().list.clone()
}

/// What a flow to `ip` gets, for TCP and UDP: the way, or the block.
pub(super) fn goes(router: &Router, ip: &str) -> [String; 2] {
    let target: Target = format!("{ip}:443").parse().unwrap();
    let guest = &router.guests[0];
    let policy = router.live.guests.policy(0);
    [false, true].map(|datagram| {
        let dry = policy.verdict(&target, &guest.layers(), datagram);
        let Target::Addr(SocketAddr::V4(at)) = &target else {
            panic!("{ip}")
        };
        let real = match datagram {
            false => {
                let pass = policy.tcp_over(*at.ip(), 443, Some(&guest.layers()));
                pass.map(|_| ())
            }
            true => {
                let pass = decide(guest, &policy, (*at).into());
                assert!(!matches!(pass, Err((_, Refusal::NoUdp))), "{ip}");
                pass.map(|_| ()).map_err(|(e, _)| e)
            }
        };
        assert_eq!(dry.is_ok(), real.is_ok(), "{ip}: --check and the flow");
        match dry {
            Ok(_) => guest.flow(&target, datagram).unwrap().way.label(),
            Err(rule) => rule,
        }
    })
}

/// The addresses that no key and no rule opens.
const CLOSED: &[(&str, &str)] = &[
    ("10.66.0.1", "guest:gateway"),
    ("10.66.0.9", "guest:guest-net"),
    ("127.0.0.1", "fixed:loopback"),
    ("127.8.8.8", "fixed:loopback"),
    ("169.254.169.254", "fixed:metadata"),
    ("169.254.170.2", "fixed:metadata"),
    ("100.100.100.200", "fixed:metadata"),
    ("168.63.129.16", "fixed:metadata"),
    ("169.254.1.1", "fixed:link-local"),
    ("0.0.0.1", "fixed:unspecified"),
    ("192.0.0.8", "fixed:special"),
    ("224.0.0.1", "fixed:multicast"),
    ("255.255.255.255", "fixed:reserved"),
];

/// A rule opens its net over its way, for TCP and UDP. Each other private net,
/// and each address of [`CLOSED`], stays closed.
#[test]
fn a_rule_opens_its_net_and_nothing_else() {
    let (_dir, text) = text("cidr:100.64.0.0/10=a\n", "", "    rule_opens: rules\n");
    let router = router(&text);
    for ip in ["100.64.0.0", "100.64.0.9", "100.127.255.255"] {
        assert_eq!(goes(&router, ip), ["A", "A"], "{ip}");
    }
    assert_eq!(goes(&router, "93.184.216.34"), ["B", "B"]);
    let private = ["10.0.0.1", "10.66.1.1", "172.16.0.1", "192.168.1.1"];
    let private = private.map(|ip| (ip, "fixed:private"));
    for (ip, rule) in private.iter().chain(CLOSED) {
        assert_eq!(goes(&router, ip), [*rule, *rule], "{ip}");
    }
}

/// The wide rules do not open, and no rule opens an address of [`CLOSED`], also
/// when it names the address.
#[test]
fn no_rule_opens_what_always_stays_closed() {
    let mut rules = String::new();
    for (ip, _) in CLOSED {
        rules += &format!("cidr:{ip}/32=a\ntcp:{ip}:443=a\n");
    }
    rules += "cidr:127.0.0.0/8=a\ncidr:169.254.0.0/16=a\ncidr:100.100.100.200/30=a\n";
    let keys = "    rule_opens: all\n";
    let (_dir, some) = text(&rules, "", keys);
    let some = router(&some);
    for (ip, rule) in CLOSED {
        assert_eq!(goes(&some, ip), [*rule, *rule], "{ip}");
    }
    // The other addresses of the net of a metadata address are open.
    assert_eq!(goes(&some, "100.100.100.201"), ["A", "A"]);
    for wide in ["0.0.0.0/0", "10.0.0.0/7", "100.0.0.0/8", "192.0.0.0/8"] {
        let (_dir, wide) = text(&format!("cidr:{wide}=a\n"), "", keys);
        let wide = router(&wide);
        for (ip, rule) in [("10.0.0.1", "private"), ("100.64.0.9", "cgnat")] {
            let rule = format!("fixed:{rule}");
            assert_eq!(goes(&wide, ip), [rule.clone(), rule], "{ip}");
        }
    }
}

/// Which files open: the value of the key, by layer. The rule that decides
/// opens, so an earlier rule of another net keeps its part closed. A `tcp:` rule
/// opens one TCP port. A `reject` and the nets of a FILE open nothing.
#[test]
fn the_key_says_which_file_opens() {
    const NET: &str = "cidr:100.64.0.0/10=a\n";
    let shut = ["fixed:cgnat"; 2];
    // The rules, the user rules, the key, and what 100.64.0.9 gets.
    let rows = [
        (NET, "", "", shut),
        (NET, "", "none", shut),
        (NET, "", "rules", ["A"; 2]),
        (NET, "", "all", ["A"; 2]),
        ("", NET, "", shut),
        ("", NET, "rules", shut),
        ("", NET, "all", ["A"; 2]),
        // The first rule decides.
        (NET, "cidr:100.64.0.0/16=b\n", "rules", shut),
        (NET, "cidr:100.64.0.0/16=b\n", "all", ["B"; 2]),
        (NET, "cidr:0.0.0.0/0=b\n", "all", shut),
        (NET, "cidr:100.64.0.9/32=reject\n", "all", shut),
        ("cidr:100.64.0.0/10=reject\n", "", "all", shut),
        ("cidr:@DIR/user_rules=a\n", "# 1.0.0.0/8\n", "all", shut),
        ("tcp:100.64.0.9:443=a\n", "", "all", ["A", "fixed:cgnat"]),
        ("tcp:100.64.0.9:80=a\n", "", "all", shut),
        ("port:443=a\n", "", "all", shut),
        ("domain:tail.test=a\n", "", "all", shut),
        // A `reject` of the operator holds against each rule of the user.
        ("cidr:100.64.0.9/32=reject\n", NET, "all", shut),
        ("cidr:100.64.0.0/16=reject\n", NET, "all", shut),
        (
            "cidr:100.64.0.9/32=block\ncidr:100.64.0.0/10=a\n",
            "cidr:100.64.0.9/32=b\n",
            "all",
            shut,
        ),
        ("cidr:100.64.0.8/32=reject\n", NET, "all", ["A"; 2]),
        (
            "tcp:100.64.0.9:443=reject\n",
            NET,
            "all",
            ["fixed:cgnat", "A"],
        ),
        ("port:1-1023=reject\n", NET, "all", ["fixed:cgnat", "A"]),
        ("port:22=reject\n", NET, "all", ["A"; 2]),
    ];
    for (rules, user, key, want) in rows {
        let mut keys = String::new();
        if !key.is_empty() {
            keys = format!("    rule_opens: {key}\n");
        }
        let (dir, text) = text(rules, "", &keys);
        let mut text = text;
        if rules.contains('@') {
            // A file of nets, with the net of the target in it.
            std::fs::write(dir.path().join("user_rules"), "100.64.0.0/10\n").unwrap();
        } else if !user.is_empty() {
            let path = dir.path().join("user_rules");
            std::fs::write(&path, user).unwrap();
            text += &format!("    user_rules: {}\n", path.display());
        }
        let got = goes(&router(&text), "100.64.0.9");
        assert_eq!(got, want, "{rules:?} {user:?} {key:?}");
    }
    // A restricted guest needs the net in its list too.
    let (_dir, text) = text(
        NET,
        "",
        "    rule_opens: all\n    allow_cidrs:\n      - 100.64.0.0/16\n",
    );
    let router = router(&text);
    assert_eq!(goes(&router, "100.64.0.9"), ["A"; 2]);
    assert_eq!(goes(&router, "100.65.0.9"), ["guest:allow_cidrs"; 2]);
}

/// Another word is a fault of the file.
#[test]
fn another_value_names_its_key() {
    let (_dir, text) = text("", "", "    rule_opens: yes\n");
    let err = parse(&text).expect_err("yes").to_string();
    assert!(err.starts_with("guests[0].rule_opens: "), "{err}");
    assert!(err.ends_with("give all, rules or none"), "{err}");
}

/// The lines about the rules: what each one opens, and why one has no effect.
#[test]
fn a_rule_that_a_block_hides_is_named() {
    // The rules, the policy keys, and the words of the line (`None`: no line).
    let rows = [
        (
            "cidr:100.64.0.0/10=a",
            "    rule_opens: rules\n",
            Some("rules line 2 opens 100.64.0.0/10 over a"),
        ),
        (
            "tcp:10.1.2.3:22=a",
            "    rule_opens: rules\n",
            Some("rules line 2 opens 10.1.2.3:22 (TCP) over a"),
        ),
        (
            "cidr:100.64.0.0/10=a",
            "",
            Some("rules line 2: cidr:100.64.0.0/10=a has no effect for a guest: the default block fixed:cgnat refuses it; rule_opens: rules opens it"),
        ),
        (
            "cidr:127.0.0.0/8=a",
            "    rule_opens: rules\n",
            Some("the block fixed:loopback always refuses it"),
        ),
        (
            "cidr:127.0.0.0/8=a",
            "    default_blocks: false\n",
            Some("the block fixed:loopback always refuses it"),
        ),
        (
            "tcp:100.100.100.200:80=a",
            "    rule_opens: rules\n",
            Some("the block fixed:metadata always refuses it"),
        ),
        (
            "cidr:224.0.0.0/8=a",
            "    rule_opens: rules\n",
            Some("the default block fixed:multicast refuses it"),
        ),
        (
            "cidr:100.64.0.0/9=b\ncidr:100.64.0.0/10=a",
            "    rule_opens: rules\n",
            Some("the rule cidr:100.64.0.0/9 of rules is before it, so it opens nothing"),
        ),
        (
            "domain:a.test=b\ncidr:100.64.0.0/16=reject\ncidr:100.64.0.0/10=a",
            "    rule_opens: rules\n",
            Some("rules line 4 opens 100.64.0.0/10 over a"),
        ),
        (
            "cidr:10.66.0.0/25=a",
            "    rule_opens: rules\n",
            Some("the net of the guest stays closed"),
        ),
        ("cidr:100.64.0.0/10=a", "    default_blocks: false\n", None),
        ("cidr:100.64.0.0/10=reject", "", None),
        ("cidr:0.0.0.0/0=a", "", None),
        ("cidr:0.0.0.0/0=a", "    rule_opens: rules\n    default_blocks: false\n", None),
        (
            "cidr:0.0.0.0/0=a",
            "    rule_opens: rules\n",
            Some("rules line 2: cidr:0.0.0.0/0=a opens no private net: it is wider than each net that a rule can open"),
        ),
        (
            "cidr:10.0.0.0/7=a",
            "    rule_opens: all\n",
            Some("cidr:10.0.0.0/7=a opens no private net: it is wider than each net that a rule can open"),
        ),
        ("cidr:93.184.216.0/24=a", "    rule_opens: rules\n", None),
        (
            "cidr:fc00::/7=a",
            "",
            Some("rules line 2: cidr:fc00::/7=a has no effect for a guest: the wire of a guest carries IPv4 only"),
        ),
        (
            "tcp:[2001:db8::1]:443=a",
            "    default_blocks: false\n",
            Some("the wire of a guest carries IPv4 only"),
        ),
        (
            "tcp:[::ffff:10.1.2.3]:443=a",
            "    rule_opens: rules\n",
            Some("the default block fixed:private refuses it"),
        ),
        (
            "domain:.localhost=a",
            "",
            Some("the block fixed:loopback always refuses it"),
        ),
        (
            "tcp:metadata.google.internal:80=a",
            "    default_blocks: false\n",
            Some("the block fixed:metadata always refuses it"),
        ),
        // The names under it are no names of the block.
        ("domain:.metadata.google.internal=a", "", None),
        (
            "cidr:100.64.0.0/10=a",
            "    rule_opens: rules\n    allow_cidrs:\n      - 10.0.0.0/8\n",
            Some("the guest is restricted, and allow_cidrs has no address of it"),
        ),
        (
            "cidr:100.64.0.0/10=a",
            "    rule_opens: rules\n    allow_cidrs:\n      - 100.64.0.9\n",
            Some("rules line 2 opens 100.64.0.0/10 over a"),
        ),
        // A rule of a port, and a rule of one address of the net, hide a part only.
        (
            "port:443=b\ncidr:100.64.0.0/10=a",
            "    rule_opens: rules\n",
            Some("rules line 3 opens 100.64.0.0/10 over a"),
        ),
        (
            "port:1-65535=reject\ncidr:100.64.0.0/10=a",
            "    rule_opens: rules\n",
            Some("rules line 3 opens 100.64.0.0/10 over a"),
        ),
        (
            "tcp:10.1.2.3:443=reject\ncidr:10.1.2.3/32=a",
            "    rule_opens: rules\n",
            Some("rules line 3 opens 10.1.2.3/32 over a"),
        ),
        (
            "port:1-1023=b\ntcp:10.1.2.3:22=a",
            "    rule_opens: rules\n",
            Some("the rule port:1-1023 of rules is before it, so it opens nothing"),
        ),
        ("domain:a.test=a", "", None),
        ("port:22=a", "", None),
    ];
    for (rules, keys, want) in rows {
        let (_dir, text) = text(&format!("# a comment\n{rules}  # why\n"), "", keys);
        let router = router(&text);
        let effects = effects(&router);
        let said: Vec<_> = effects.iter().map(Effect::text).collect();
        match want {
            None => assert!(said.is_empty(), "{rules}: {said:?}"),
            Some(want) => {
                // The line is of the last rule.
                let last = said.last().expect(rules);
                assert!(last.ends_with(want), "{rules}: {said:?}");
            }
        }
        // The status has the same, also in its text.
        let layers = router.status()["guests"][0]["layers"].clone();
        assert_eq!(lines(&layers), said, "{rules}: {layers}");
        for (row, effect) in layers[0]["effects"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&effects)
        {
            let keys: Vec<_> = row
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            let want = [
                "block", "effect", "line", "net", "port", "reason", "rule", "way",
            ];
            assert_eq!(keys.len(), want.len(), "{rules}: {row}");
            assert!(want.iter().all(|key| keys.contains(key)), "{rules}: {row}");
            assert_eq!(row["effect"], effect.does.word(), "{rules}");
            assert_eq!(
                row["net"].is_string(),
                effect.does == Does::Opens,
                "{rules}"
            );
            assert_eq!(
                row["reason"].is_null(),
                effect.does == Does::Opens,
                "{rules}"
            );
        }
    }
}

/// On the wire: a TCP and a UDP flow to the open net go over the way of the
/// rule. The other private net gets a RST and no datagram goes out. ICMP to the
/// open net goes nowhere, as to each other address.
#[tokio::test]
async fn the_wire_reaches_the_open_net_only() {
    let (_dir, text) = text("cidr:100.64.0.0/10=a\n", "", "    rule_opens: rules\n");
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    let mut c = rig.guest.connect(at("100.64.0.9", 443)).await.unwrap();
    within(5, "the handshake", c.established()).await.unwrap();
    c.write_all(b"x").await.unwrap();
    let mut got = [0u8; 3];
    within(5, "the echo", c.read_exact(&mut got)).await.unwrap();
    assert_eq!(&got, b"A|x");
    let mut udp = rig.guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let mut buf = [0u8; 64];
    for ip in ["10.1.2.3", "192.168.1.1", "100.100.100.200"] {
        let mut c = rig.guest.connect(at(ip, 443)).await.unwrap();
        let e = within(5, ip, c.established()).await.expect_err(ip);
        assert_eq!(e.kind(), std::io::ErrorKind::ConnectionRefused, "{ip}");
        udp.send_to(b"closed", at(ip, 53)).await.unwrap();
    }
    udp.send_to(b"open", at("100.64.0.9", 53)).await.unwrap();
    let (n, from) = within(5, "the UDP echo", udp.recv_from(&mut buf))
        .await
        .unwrap();
    assert_eq!((&buf[..n], from), (&b"open"[..], at("100.64.0.9", 53)));
    assert_eq!(rig.a.dialed(), ["100.64.0.9:443"]);
    assert_eq!(rig.a.udp.sent(), [(at("100.64.0.9", 53), b"open".to_vec())]);
    assert!(rig.b.dialed().is_empty() && rig.b.udp.sent().is_empty());
    let mut ping = vec![0u8; 28];
    ping[0] = 0x45;
    ping[2..4].copy_from_slice(&28u16.to_be_bytes());
    ping[9] = 1;
    ping[12..16].copy_from_slice(&[10, 66, 0, 4]);
    ping[16..20].copy_from_slice(&[100, 64, 0, 9]);
    ping[20] = 8;
    let policy = rig.router.live.guests.policy(0);
    assert_eq!(screen(&rig.router.guests[0], &policy, &ping), Verdict::Drop);
}

/// A name whose address is in the open net passes the check of names when a
/// rule names it with the way of the net. A name that no rule has, a rule with
/// another way, and an address that is not open are refused: a name server that
/// answers with a private address opens nothing, also when `via` is the way of the
/// net.
#[tokio::test]
async fn a_name_reaches_the_open_net_by_its_own_rule_only() {
    names_with("b").await;
    names_with("a").await;
}

async fn names_with(via: &str) {
    let rules = "domain:.tail.test=a\ndomain:other.test=b\ncidr:100.64.0.0/10=a\n";
    let keys = "    rule_opens: rules\n    dns: fake\n";
    let (_dir, text) = text(rules, "", keys);
    let config = parse(&text.replace("via: b", &format!("via: {via}"))).unwrap();
    // The name, its address, and whether the flow goes.
    let rows = [
        ("in.tail.test", "100.64.0.9", true),
        ("web.tail.test", "93.184.216.34", true),
        ("lan.tail.test", "10.1.2.3", false),
        ("meta.tail.test", "169.254.169.254", false),
        ("cloud.tail.test", "100.100.100.200", false),
        ("lo.tail.test", "127.0.0.1", false),
        ("vm.tail.test", "10.66.0.9", false),
        ("v6.tail.test", "::ffff:100.64.0.9", false),
        ("nat64.tail.test", "64:ff9b::100.64.0.9", false),
        ("nat64local.tail.test", "64:ff9b:1::100.64.0.9", false),
        ("sixtofour.tail.test", "2002:6440:9::1", false),
        ("ula.tail.test", "fd7a:115c:a1e0::9", false),
        ("other.test", "100.64.0.9", false),
        ("free.test", "100.64.0.9", false),
    ];
    let (a, b) = (Fake::new("A"), Fake::new("B"));
    let ways = [("a", a.way()), ("b", b.way())].map(|(name, way)| (name.to_string(), way));
    let router = Router::build(&config, HashMap::from(ways)).unwrap();
    let guest = &router.guests[0];
    let table = rows.map(|(name, ip, _)| (name, ip.parse().unwrap()));
    guest.set_resolver(Arc::new(Names(table.to_vec())));
    for (name, ip, open) in rows {
        let target: Target = format!("{name}:443").parse().unwrap();
        for datagram in [false, true] {
            let flow = guest.flow(&target, datagram).unwrap();
            let way = flow.way.clone();
            let guard = Guard {
                policy: router.live.guests.policy(0),
                resolve: guest.resolver(),
                flow,
            };
            let before = a.dialed().len();
            let end = Instant::now() + Duration::from_secs(5);
            let done = match datagram {
                false => guard.scope(way.dial.dial(&target, end)).await.map(|_| ()),
                true => {
                    let work = way.dial.datagrams_to(&target);
                    guard.scope(work).await.map(|(_, addrs)| {
                        assert_eq!(addrs, [at(ip, 443)], "{name}");
                    })
                }
            };
            let what = format!("{name} at {ip}, UDP {datagram}");
            match done {
                Ok(()) => assert!(open, "{what}: it goes"),
                Err(e) => {
                    assert!(!open, "{what}: {e}");
                    assert_eq!(e.class, Class::Policy, "{what}: {e}");
                }
            }
            let dials = usize::from(open && !datagram);
            assert_eq!(a.dialed().len() - before, dials, "{what}");
            assert!(b.dialed().is_empty(), "{what}");
        }
    }
}

/// An address that a rule opened takes no fallback of an optional network,
/// also a fallback behind a group, and so does a name with such an address. A
/// flow to another address does, but not with `fallback: reject` of the guest. Each
/// flow is in the ledger of the guest. It is the same for a network that opens at its
/// first flow.
#[tokio::test(start_paused = true)]
async fn an_open_net_takes_no_fallback() {
    let rows = [("warp", "allow"), ("g", "allow"), ("warp", "reject")];
    let starts = ["now", "on-demand"].into_iter();
    for (start, (way, key)) in starts.flat_map(|start| rows.map(|row| (start, row))) {
        let dir = tempfile::tempdir().unwrap();
        let rules = dir.path().join("rules");
        std::fs::write(
            &rules,
            format!("cidr:100.64.0.0/10={way}\ndomain:in.test={way}\n"),
        )
        .unwrap();
        let text = format!(
            "networks:\n  out: direct\n  warp: warp\noptional:\n  warp: out\nstart:\n  warp: {start}\ngroups:\n  g: warp\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: {way}\n    fallback: {key}\n    rule_opens: rules\n    rules: {}\n",
            rules.display()
        );
        let lab = Lab::new([Act::After(Duration::from_secs(5))]);
        let router = lab.router(&text).await;
        let guest = router.guests[0].clone();
        let dial = async |ip: &str, datagram: bool| {
            let target: Target = format!("{ip}:443").parse().unwrap();
            let opened = ip.parse().ok();
            let opened = opened.and_then(|ip| guest.layers().opening(ip, 443, datagram));
            let flow = match opened {
                Some(way) => guest.opened(way, datagram),
                None => guest.flow(&target, datagram).unwrap(),
            };
            let carrier = guest.dial_of(&flow, &target);
            let guard = Guard {
                policy: router.live.guests.policy(0),
                resolve: Arc::new(Names(vec![("in.test", [100, 64, 0, 9].into())])),
                flow,
            };
            let end = Instant::now() + Duration::from_secs(5);
            match datagram {
                true => guard.scope(carrier.datagrams()).await.map(|_| ()),
                false => guard.scope(carrier.dial(&target, end)).await.map(|_| ()),
            }
        };
        if key == "reject" {
            for (to, datagram) in [
                ("100.64.0.9", false),
                ("100.64.0.9", true),
                ("93.184.216.34", false),
                ("93.184.216.34", true),
                ("in.test", false),
            ] {
                let refused = dial(to, datagram).await.expect_err(to);
                assert_eq!(refused.class, Class::Policy, "{to}: {refused}");
                let text = refused.text();
                assert!(text.contains("no fallback is allowed"), "{to}: {text}");
            }
            assert!(guest.ledger.used().is_empty());
            until(&router, "up").await;
            dial("100.64.0.9", false).await.unwrap();
            dial("100.64.0.9", true).await.unwrap();
            dial("in.test", false).await.unwrap();
            let used = guest.ledger.used();
            assert_eq!(used.len(), 1, "{used:?}");
            assert_eq!((used["warp"].tcp, used["warp"].udp), (2, 1));
            continue;
        }
        let refused = dial("100.64.0.9", false).await.expect_err("the fallback");
        assert_eq!(refused.class, Class::Policy, "{way}: {refused}");
        assert!(refused.text().contains("no fallback"), "{way}: {refused}");
        // The fallback resolves the name on this host, and the address is closed.
        let refused = dial("in.test", false).await.expect_err("the name");
        assert_eq!(refused.class, Class::Policy, "{way}: {refused}");
        assert!(refused.text().contains("fixed:cgnat"), "{way}: {refused}");
        dial("93.184.216.34", false).await.unwrap();
        until(&router, "up").await;
        dial("100.64.0.9", false).await.unwrap();
        dial("100.64.0.9", true).await.unwrap();
    }
}

/// The words are true for each mix of rules: a rule that opens an address and a
/// port for a flow has a row `opens`, and a rule with such a row opens one. The
/// first and the last address of each net, and their neighbours, show each part
/// that an earlier rule leaves.
#[test]
fn the_words_say_what_is_open() {
    const SPECS: [&str; 18] = [
        "cidr:10.0.0.0/8",
        "cidr:10.0.0.0/9",
        "cidr:10.128.0.0/9",
        "cidr:10.66.0.0/23",
        "cidr:10.66.0.0/24",
        "cidr:10.1.2.0/24",
        "cidr:10.1.2.3/32",
        "cidr:100.64.0.0/10",
        "cidr:100.64.0.0/11",
        "cidr:100.96.0.0/11",
        "cidr:100.100.100.200/31",
        "cidr:0.0.0.0/0",
        "tcp:10.1.2.3:443",
        "tcp:10.1.2.3:22",
        "port:443",
        "port:1-1023",
        "port:1-65535",
        "domain:a.test",
    ];
    let mut seed = 0x2545_f491u32;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    let mut ips = vec![Ipv4Addr::new(10, 1, 2, 4)];
    for spec in SPECS {
        if let Some(opening) = Opening::of(spec) {
            let first = u32::from(opening.net);
            let last = first | u32::MAX.checked_shr(opening.prefix.into()).unwrap_or(0);
            let near = [first - 1, first, last, last + 1];
            ips.extend(near.map(Ipv4Addr::from));
        }
    }
    let (mut opened, mut shut) = (0, 0);
    for round in 0..400 {
        let mut files = [String::new(), String::new()];
        for file in &mut files {
            for _ in 0..random(5) {
                let way = ["a", "a", "b", "reject"][random(4)];
                *file += &format!("{}={way}\n", SPECS[random(SPECS.len())]);
            }
        }
        let keys = [
            "    rule_opens: all\n    allow_shadowed_rules: true\n",
            "    rule_opens: rules\n    allow_shadowed_rules: true\n",
        ][round % 2];
        let (_dir, text) = text(&files[0], &files[1], keys);
        let router = router(&text);
        let layers = &router.guests[0].layers();
        let policy = router.live.guests.policy(0);
        // The rule that opens each flow, as the policy lets it go.
        let mut open = HashSet::new();
        for (ip, port) in ips
            .iter()
            .flat_map(|ip| [443, 22, 5000].map(|port| (*ip, port)))
        {
            for datagram in [false, true] {
                let goes = match datagram {
                    false => policy.tcp_over(ip, port, Some(layers)).is_ok(),
                    true => policy.udp_over(ip, port, Some(layers)).is_ok(),
                };
                if goes && can_open(ip) {
                    let pick = layers.pick(&Target::Addr((ip, port).into()), datagram);
                    open.insert((pick.layer, pick.rule.unwrap()));
                }
            }
        }
        let rows = effects(&router);
        let said = rows.iter().filter(|e| e.does == Does::Opens);
        let said: HashSet<_> = said
            .map(|e| (e.layer, e.rule.rsplit_once('=').unwrap().0.to_string()))
            .collect();
        assert_eq!(said, open, "{files:?} {keys}: {rows:#?}");
        opened += open.len();
        shut += rows.iter().filter(|e| e.does == Does::NoEffect).count();
    }
    assert!(opened > 100 && shut > 100, "{opened} {shut}");
}

/// Many rules that open nothing give few lines, and a count. Each rule that opens
/// a net has its row.
#[test]
fn many_rules_give_few_lines() {
    let mut rules = String::new();
    for n in 0..200 {
        rules += &format!("cidr:127.0.0.{n}/32=a\ncidr:10.3.0.{n}/32=a\n");
    }
    let (_dir, text) = text(&rules, "", "    rule_opens: rules\n");
    let router = router(&text);
    let rows = effects(&router);
    let count = |does| rows.iter().filter(|e| e.does == does).count();
    assert_eq!((count(Does::Opens), count(Does::NoEffect)), (200, 64));
    let layers = router.status()["guests"][0]["layers"].clone();
    assert_eq!(layers[0]["effects_left_out"], 136);
    let shown = lines(&layers);
    assert_eq!(shown.len(), 265);
    assert_eq!(shown[264], "rules: 136 more rules open nothing for a guest");
    // The log of a start has fewer.
    let keep = Keep::dry(None);
    let dry = Router::build_in(&parse(&text).unwrap(), ways(), None, &keep).unwrap();
    let layers = &dry.guests[0].layers();
    let news = layers.opens().unwrap().news(layers);
    assert_eq!(news.len(), 66, "{news:#?}");
    assert_eq!(news[64], "200 more lines of this change: see --status");
}
