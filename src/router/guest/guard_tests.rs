//! The tests of the guard of a guest flow (T-654): a name whose network
//! resolves on this host is checked address by address with the policy of
//! the guest; a network whose far end resolves names gets the name.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use podnet_netns::dns;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::guard::{resolves, Guard, Resolves};
use super::kit::*;
use super::policy::{GuestNets, Keys, Policy};

/// Where each form of a network resolves a name.
#[test]
fn guest_guard_knows_where_each_network_resolves() {
    let rows: &[(&str, Resolves)] = &[
        ("direct", Resolves::Here),
        ("relay", Resolves::Here),
        ("relay:relay.example", Resolves::Here),
        ("turn://turn.example", Resolves::Here),
        ("socks5://127.0.0.1:1080", Resolves::Here),
        ("process", Resolves::Process),
        ("socks5h://127.0.0.1:1080", Resolves::Far),
        ("http://127.0.0.1:3128", Resolves::Far),
        ("https://proxy.example", Resolves::Far),
        ("warp", Resolves::Far),
        ("netbird", Resolves::Far),
        ("peer:SHA256:x/ssh", Resolves::Far),
    ];
    for (spec, want) in rows {
        assert_eq!(resolves(spec), *want, "{spec}");
    }
}

fn guard(extra: &str) -> Guard {
    let text = format!(
        "networks:\n  a: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    dns: fake\n{extra}"
    );
    let config = crate::router::parse(&text).unwrap().guests.remove(0);
    let keys = Keys::parse("guests[0]", &config).unwrap();
    let nets = Arc::new(GuestNets::default());
    nets.add(1, "10.77.0.0/24".parse().unwrap());
    Guard {
        policy: Arc::new(Policy::new(keys, config.net.parse().unwrap(), nets)),
        resolve: names(),
    }
}

/// Each address that a name can resolve to, with the rule that refuses it,
/// with and without the default blocks.
#[test]
fn guest_guard_checks_each_resolved_address() {
    let on = guard("");
    let off = guard("    default_blocks: false\n");
    // The address, the rule with the default blocks, the rule without them.
    let rows: &[(&str, Option<&str>, Option<&str>)] = &[
        ("127.0.0.1", Some("fixed:loopback"), Some("fixed:loopback")),
        (
            "169.254.169.254",
            Some("fixed:metadata"),
            Some("fixed:metadata"),
        ),
        ("::1", Some("fixed:loopback"), Some("fixed:loopback")),
        (
            "fe80::1",
            Some("fixed:link-local"),
            Some("fixed:link-local"),
        ),
        ("10.1.2.3", Some("fixed:private"), None),
        ("fd00::1", Some("fixed:private"), None),
        ("::ffff:10.1.2.3", Some("fixed:private"), None),
        (
            "10.77.0.9",
            Some("guest:guest-net"),
            Some("guest:guest-net"),
        ),
        ("93.184.216.34", None, None),
    ];
    for (ip, with, without) in rows {
        let addr = SocketAddr::new(ip.parse().unwrap(), 443);
        for (guard, want) in [(&on, with), (&off, without)] {
            match (guard.checked("x.test", vec![addr]), want) {
                (Ok(passed), None) => assert_eq!(passed, [addr], "{ip}"),
                (Err(e), Some(rule)) => {
                    let text = e.text();
                    assert!(text.starts_with("x.test:443 at "), "{ip}: {text}");
                    assert!(text.ends_with(&format!("({rule})")), "{ip}: {text}");
                }
                (got, want) => panic!("{ip}: {got:?}, want {want:?}"),
            }
        }
    }
    // A name with a blocked and an allowed address dials the allowed one.
    let mixed = ["127.0.0.1:443", "93.184.216.34:443"].map(|a| a.parse().unwrap());
    assert_eq!(
        on.checked("mixed.test", mixed.to_vec()).unwrap(),
        [mixed[1]]
    );
}

/// GitHub #805 and T-654 on a wire: the guest asks the fake-IP DNS for a name
/// whose address the policy refuses; the flow gets a RST and no way dials.
/// An allowed address is dialed as an IP literal on the `direct` network
/// `a`; the network `b` (`socks5h://`) gets the name as it is.
#[tokio::test]
async fn guest_guard_on_the_wire_dials_only_a_checked_address() {
    let text = "networks:\n  a: direct\n  b: socks5h://127.0.0.1:1\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    dns: fake\n    rules: RULES\n";
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("g.rules");
    std::fs::write(&rules, "domain:far.test=b\n").unwrap();
    let text = text.replace("RULES", &rules.display().to_string());
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    let policy = rig.router.live.guests.policy(0);
    // The name, the target that a way dials (`None`: refused), the way.
    let rows: &[(&str, Option<&str>, &str)] = &[
        ("loop.test", None, "A"),
        ("meta.test", None, "A"),
        ("v6loop.test", None, "A"),
        ("private.test", None, "A"),
        ("public.test", Some("93.184.216.34:443"), "A"),
        ("mixed.test", Some("93.184.216.34:443"), "A"),
        ("far.test", Some("far.test:443"), "B"),
    ];
    let mut refused = 0;
    for (name, want, way) in rows {
        let query = dns::build_query(5, name, dns::TYPE_A).unwrap();
        let answer = policy.answer(&query).unwrap();
        let Some(IpAddr::V4(fake)) = dns::parse_answers(&answer).unwrap().first().copied() else {
            panic!("{name}: no fake address");
        };
        let (before_a, before_b) = (rig.a.dialed().len(), rig.b.dialed().len());
        let mut c = rig.guest.connect(at(&fake.to_string(), 443)).await.unwrap();
        let up = within(5, name, c.established()).await;
        match want {
            None => {
                refused += 1;
                let e = up.expect_err(name);
                assert_eq!(e.kind(), std::io::ErrorKind::ConnectionRefused, "{name}");
                assert_eq!(rig.a.dialed().len(), before_a, "{name}: a dial");
            }
            Some(target) => {
                up.expect(name);
                c.write_all(b"x").await.unwrap();
                let mut got = [0u8; 3];
                within(5, name, c.read_exact(&mut got)).await.unwrap();
                assert_eq!(&got, format!("{way}|x").as_bytes(), "{name}");
                let fake = if *way == "A" { &rig.a } else { &rig.b };
                let before = if *way == "A" { before_a } else { before_b };
                assert_eq!(fake.dialed()[before..], [target.to_string()], "{name}");
            }
        }
    }
    let stats = rig.stats();
    assert_eq!(stats.tcp_refused.load(Ordering::Relaxed), refused);
}
