use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use podnet_netns::dns;
use serde_json::json;

use super::super::guest::icmp;
use super::super::guest::kit::{at, within, Fake, Rig};
use super::super::guest::policy::{Pass, Policy};
use super::*;
use crate::router::{parse, Router};

/// A router with the networks `out` and `warp` (fake ways that dial nothing)
/// and one guest with the keys `extra`.
struct Bed {
    router: Arc<Router>,
    out: Arc<Fake>,
    warp: Arc<Fake>,
    dir: tempfile::TempDir,
}

fn file(dir: &Path, extra: &str) -> String {
    let state = dir.join("state");
    format!(
        "networks:\n  out: direct\n  warp: direct\nstate_dir: {}\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: out\n    dns: fake\n{}",
        state.display(),
        extra.replace("DIR", &dir.display().to_string())
    )
}

fn bed(files: &[(&str, &str)], extra: &str) -> Bed {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let (out, warp) = (Fake::new("out"), Fake::new("warp"));
    let ways = HashMap::from([
        ("out".to_string(), out.way()),
        ("warp".to_string(), warp.way()),
    ]);
    let config = parse(&file(dir.path(), extra)).unwrap();
    let router = Arc::new(Router::build(&config, ways).unwrap());
    Bed {
        router,
        out,
        warp,
        dir,
    }
}

/// The address that the guest calls for `host`: an address as it is, a name
/// by its fake address.
fn called(policy: &Policy, host: &str) -> SocketAddr {
    let ip = host.parse::<IpAddr>().unwrap_or_else(|_| {
        let query = dns::build_query(5, host, dns::TYPE_A).unwrap();
        let answer = policy.answer(&query).unwrap();
        dns::parse_answers(&answer).unwrap()[0]
    });
    SocketAddr::new(ip, 443)
}

const USER: &str = "cidr:162.159.192.0/20=out\ndomain:blocked.tailscale.com=reject\ndomain:both.example=warp\nport:22=out\n";
const OPERATOR: &str = "domain:both.example=reject\ncidr:9.9.9.0/24=out\n";

/// The rules for Tailscale one by one, the user rules before them, and the
/// rules file between: what the guest calls, the way of its TCP flow and of
/// its datagrams (`-`: refused), and the layer that decides.
#[tokio::test]
async fn each_flow_takes_the_way_of_its_first_layer() {
    let tailscale = "    tailscale: warp\n";
    let all = "    user_rules: DIR/user\n    rules: DIR/rules\n    tailscale: warp\n";
    let rows: &[(&str, &str, &str, &str)] = &[
        (tailscale, "tailscale.com", "warp", TAILSCALE),
        (tailscale, "controlplane.tailscale.com", "warp", TAILSCALE),
        (tailscale, "a.b.tailscale.com", "warp", TAILSCALE),
        (tailscale, "nottailscale.com", "out", VIA),
        (tailscale, "example.com", "out", VIA),
        (tailscale, "93.184.216.34", "warp", TAILSCALE),
        (tailscale, "162.159.193.5", "warp", TAILSCALE),
        (all, "controlplane.tailscale.com", "warp", TAILSCALE),
        (all, "93.184.216.34", "warp", TAILSCALE),
        (all, "162.159.193.5", "out", USER_RULES),
        (all, "blocked.tailscale.com", "-", USER_RULES),
        (all, "both.example", "warp", USER_RULES),
        (all, "9.9.9.9", "out", RULES),
        (all, "example.com", "out", VIA),
        ("", "93.184.216.34", "out", VIA),
        ("", "tailscale.com", "out", VIA),
    ];
    for (keys, host, way, layer) in rows {
        let what = format!("{host} with {keys:?}");
        let bed = bed(&[("user", USER), ("rules", OPERATOR)], keys);
        let guest = &bed.router.guests[0];
        let policy = bed.router.live.guests.policy(0);
        let to = called(&policy, host);
        let IpAddr::V4(ip) = to.ip() else {
            unreachable!()
        };

        let Pass::Out(target) = policy.tcp(ip, 443).unwrap() else {
            panic!("{what}: a pinhole")
        };
        let end = Instant::now() + Duration::from_secs(5);
        let dialed = guest.dial().dial(&target, end).await;
        let got = match (&bed.out.dialed()[..], &bed.warp.dialed()[..]) {
            ([_], []) => "out",
            ([], [_]) => "warp",
            ([], []) => "-",
            other => panic!("{what}: {other:?}"),
        };
        assert_eq!(got, *way, "{what}: TCP");
        assert_eq!(dialed.is_err(), *way == "-", "{what}: TCP");

        let udp = match icmp::decide(guest, &policy, to) {
            Ok((way, _)) => way.label(),
            Err((e, _)) => {
                assert_eq!(e.class, Class::Policy, "{what}: {e}");
                "-".to_string()
            }
        };
        assert_eq!(udp, *way, "{what}: UDP");

        let decision = bed.router.decide_guest(0, &target);
        assert_eq!(decision.layer, *layer, "{what}");
        assert_eq!(decision.way.as_deref().unwrap_or("-"), *way, "{what}");
        let plan = Router::plan(&parse(&file(bed.dir.path(), keys)).unwrap()).unwrap();
        assert_eq!(plan.decide_guest(0, &target), decision, "{what}: --check");
    }
    // The third rule: the policy gives the name of a fake address, so only
    // the dry run meets it. A rule of a port matches no datagram.
    let bed = bed(&[("user", USER), ("rules", OPERATOR)], all);
    let fake = bed
        .router
        .decide_guest(0, &"198.18.0.9:443".parse().unwrap());
    assert_eq!(
        (fake.layer, fake.way.as_deref()),
        (TAILSCALE, Some("out")),
        "a fake address"
    );
    let ssh: Target = "93.184.216.34:22".parse().unwrap();
    let layers = &bed.router.guests[0].layers();
    assert_eq!(layers.pick(&ssh, false).layer, USER_RULES);
    assert_eq!(layers.pick(&ssh, true).layer, TAILSCALE);
}

/// The flows to a blocked name and to a blocked address that go out: of the guest,
/// and of a client of the door.
async fn goes_out(bed: &Bed) -> Vec<String> {
    let guest = &bed.router.guests[0];
    let policy = bed.router.live.guests.policy(0);
    let mut out = Vec::new();
    for host in ["blocked.example", "9.9.9.9"] {
        let to = called(&policy, host);
        let IpAddr::V4(ip) = to.ip() else {
            unreachable!()
        };
        let Pass::Out(target) = policy.tcp(ip, 443).unwrap() else {
            panic!("{host}: a pinhole")
        };
        let end = Instant::now() + Duration::from_secs(5);
        if guest.dial().dial(&target, end).await.is_ok() {
            out.push(format!("a guest, TCP to {host}"));
        }
        if icmp::decide(guest, &policy, to).is_ok() {
            out.push(format!("a guest, UDP to {host}"));
        }
        let target = Target::new(host, 443);
        if bed.router.doors[0].dial.dial(&target, end).await.is_ok() {
            out.push(format!("a door, TCP to {host}"));
        }
    }
    out
}

/// A writer empties `rules` and writes the same rules again. The flows between the
/// two, of a guest and of a client of a door, stay refused (T-1044).
#[tokio::test]
async fn a_rules_file_that_a_writer_empties_refuses_still() {
    use podnet_vnet::routes::{LOOK, SETTLE};
    const REJECT: &str = "domain:blocked.example=reject\ncidr:9.9.9.0/24=reject\n";
    let bed = bed(
        &[("rules", REJECT)],
        "    rules: DIR/rules\ndoors:\n  - listen: unix:/unused-door\n    via: out\n    rules: DIR/rules\n",
    );
    let path = bed.dir.path().join("rules");
    let mut shown = 0;
    for _ in 0..50 {
        std::fs::File::create(&path).unwrap();
        let emptied = Instant::now();
        // The flow starts a look.
        tokio::time::sleep(LOOK + Duration::from_millis(20)).await;
        let out = goes_out(&bed).await;
        // On a busy host, the file was empty for as long as a file that is meant so.
        let short = emptied.elapsed() < SETTLE;
        std::fs::write(&path, REJECT).unwrap();
        if short {
            assert_eq!(out, Vec::<String>::new());
            shown += 1;
            if shown == 3 {
                return;
            }
        }
        within(60, "the rules", async {
            while !goes_out(&bed).await.is_empty() {
                tokio::time::sleep(LOOK).await;
            }
        })
        .await;
    }
    panic!("the host is too busy for this test");
}

/// A real guest stack over the wire: a name keeps `via`, and an address and a
/// name of Tailscale go over the network of `tailscale`.
#[tokio::test]
async fn a_guest_with_tailscale_over_its_wire() {
    use tokio::io::AsyncReadExt as _;
    // The proxies of the file give the names as they are to the fake ways.
    let text = "networks:\n  a: socks5h://127.0.0.1:1\n  b: socks5h://127.0.0.1:1\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: a\n    dns: fake\n    tailscale: b\n";
    let rig = Rig::new(text, Fake::new("A"), Fake::new("B")).await;
    let policy = rig.router.live.guests.policy(0);
    for (host, want) in [
        ("example.com", *b"A|"),
        ("derp1.tailscale.com", *b"B|"),
        ("93.184.216.34", *b"B|"),
    ] {
        let to = called(&policy, host);
        let to = at(&to.ip().to_string(), to.port());
        let mut conn = rig.guest.connect(to).await.unwrap();
        within(5, host, conn.established()).await.unwrap();
        let mut got = [0u8; 2];
        within(5, host, conn.read_exact(&mut got)).await.unwrap();
        assert_eq!(got, want, "{host}");
    }
}

/// The keys that the file refuses, with the name of the key. A bad `rules`
/// file ends the start as before; a bad `user_rules` file does not.
#[test]
fn the_file_refuses_a_wrong_key() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bad"), "domain:a.test=nowhere\n").unwrap();
    let door = "doors:\n  - listen: unix:/tmp/x.sock\n    via: out\n";
    let rows = [
        (
            "    tailscale: nowhere\n".to_string(),
            "guests[0].tailscale",
        ),
        (
            format!("    tailscale: warp\n{door}    tailscale: warp\n"),
            "tailscale",
        ),
        ("    rules: DIR/bad\n".into(), "guests[0].rules"),
        ("    rules: DIR/none\n".into(), "guests[0].rules"),
        (format!("{door}    rules: DIR/bad\n"), "doors[0].rules"),
        ("    user_rules: DIR/bad\n".into(), ""),
        ("    user_rules: DIR/none\n".into(), ""),
        (format!("{door}    user_rules: DIR/bad\n"), ""),
    ];
    for (extra, want) in rows {
        let done = parse(&file(dir.path(), &extra)).and_then(|c| Router::plan(&c));
        match done {
            Ok(_) => assert_eq!(want, "", "{extra}"),
            Err(e) => {
                let text = format!("{e:#}");
                assert!(!want.is_empty() && text.contains(want), "{extra}: {text}");
            }
        }
    }
    for dns in ["", "    dns: off\n"] {
        let text = file(dir.path(), "    tailscale: warp\n").replace("    dns: fake\n", dns);
        let e = format!("{:#}", parse(&text).unwrap_err());
        assert!(
            e.contains("guests[0].tailscale") && e.contains("dns: fake"),
            "{e}"
        );
    }
}

async fn post(router: &Router, route: &str, body: Value) -> Result<Value, (u16, String)> {
    router
        .handle("POST", route, body.to_string().as_bytes())
        .await
        .map_err(|a| (a.code, a.text))
}

/// `add-guest` and `add-door` take the keys. The status names the layers and
/// the fault of the user rules with its line. A network that a layer uses is
/// not removed, also when only the rules in force name it.
#[tokio::test]
async fn the_control_socket_takes_the_keys() {
    let bed = bed(&[("user", "domain:a.test=late\n")], "");
    let dir = bed.dir.path();
    let user = dir.join("user");
    for name in ["late", "ts"] {
        let body = json!({"name": name, "spec": "direct"});
        post(&bed.router, "/route/add-network", body).await.unwrap();
    }
    let guest = json!({
        "wire": format!("unix:{}", dir.join("g2.sock").display()),
        "name": "g2", "net": "10.67.0.0/24", "via": "out", "dns": "fake",
        "tailscale": "ts", "user_rules": user,
    });
    let mut wrong = guest.clone();
    wrong["tailscale"] = "nowhere".into();
    let (code, text) = post(&bed.router, "/route/add-guest", wrong)
        .await
        .unwrap_err();
    assert!(code == 400 && text.contains("guest.tailscale"), "{text}");
    let status = post(&bed.router, "/route/add-guest", guest).await.unwrap();
    let layers = &status["guests"][1]["layers"];
    let words: Vec<_> = layers
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["layer"].as_str().unwrap())
        .collect();
    assert_eq!(words, [USER_RULES, TAILSCALE, VIA]);
    assert_eq!(layers[0]["state"], "file");
    assert_eq!(layers[0]["error"], Value::Null);

    std::fs::write(&user, "domain:b.test=out\ndomain:a.test\n").unwrap();
    tokio::time::sleep(crate::router::user_rules::SETTLE + Duration::from_millis(50)).await;
    let door = json!({
        "listen": format!("unix:{}", dir.join("d.sock").display()),
        "via": "out", "user_rules": user,
    });
    let status = post(&bed.router, "/route/add-door", door).await.unwrap();
    let layer = &status["guests"][1]["layers"][0];
    assert_eq!(
        (&layer["state"], &layer["rules"]),
        (&json!("last_good"), &json!(1))
    );
    assert_eq!(layer["line"], 2);
    let line = &status_lines(&status["guests"][1]["layers"])[0];
    assert!(line.contains("last_good  rules 1  error: line 2"), "{line}");
    // The door has the copy of the same file.
    assert_eq!(status["doors"][0]["layers"][0]["state"], "last_good");
    assert!(status_lines(&status["guests"][0]["layers"]).is_empty());
    // A network that comes while the router runs: the rules see it.
    std::fs::write(&user, "domain:a.test=late\ndomain:c.test=later\n").unwrap();
    tokio::time::sleep(crate::router::user_rules::SETTLE + Duration::from_millis(50)).await;
    let status = bed.router.status();
    assert_eq!(status["guests"][1]["layers"][0]["state"], "last_good");
    let body = json!({"name": "later", "spec": "direct"});
    let status = post(&bed.router, "/route/add-network", body).await.unwrap();
    for layer in [
        &status["guests"][1]["layers"][0],
        &status["doors"][0]["layers"][0],
    ] {
        assert_eq!(
            (&layer["state"], &layer["rules"]),
            (&json!("file"), &json!(2))
        );
    }
    for name in ["late", "later", "ts"] {
        let (code, text) = post(&bed.router, "/route/remove-network", json!({"name": name}))
            .await
            .unwrap_err();
        assert!(code == 409 && text.contains("uses it"), "{name}: {text}");
    }
}

/// The dry run of a guest gives what the router does: the policy refuses a
/// target before a rule can choose its way, also when a rule names it.
#[tokio::test]
async fn the_dry_run_of_a_guest_has_its_policy() {
    let keys = "    user_rules: DIR/user\n    rules: DIR/rules\n    tailscale: warp\n    host_gateway:\n      - gw.test:4000=unix:/run/gw.sock\n";
    let user = "cidr:100.64.0.0/10=out\ncidr:10.0.0.0/8=out\ndomain:localhost=out\n";
    let bed = bed(&[("user", user), ("rules", OPERATOR)], keys);
    let guest = &bed.router.guests[0];
    let policy = bed.router.live.guests.policy(0);
    let rows = [
        ("100.100.7.7:443", POLICY, "fixed:cgnat", "-"),
        ("10.1.2.3:443", POLICY, "fixed:private", "-"),
        ("127.0.0.1:443", POLICY, "fixed:loopback", "-"),
        ("169.254.169.254:80", POLICY, "fixed:metadata", "-"),
        ("100.100.100.200:80", POLICY, "fixed:metadata", "-"),
        ("10.66.0.9:22", POLICY, "guest:guest-net", "-"),
        ("10.66.0.1:22", POLICY, "guest:gateway", "-"),
        (
            "10.66.0.1:4000",
            POLICY,
            "host_gateway",
            "unix:/run/gw.sock",
        ),
        ("gw.test:4000", POLICY, "host_gateway", "unix:/run/gw.sock"),
        ("gw.test:4001", POLICY, "guest:gateway", "-"),
        ("localhost:80", POLICY, "fixed:loopback", "-"),
        // T-1004: the wire of a guest carries IPv4 only.
        ("[2606:4700::1111]:443", POLICY, "guest:ipv4-only", "-"),
        ("93.184.216.34:443", TAILSCALE, "cidr:0.0.0.0/0", "warp"),
        ("9.9.9.9:443", RULES, "cidr:9.9.9.0/24", "out"),
        ("example.com:443", VIA, "-", "out"),
    ];
    for (to, layer, rule, way) in rows {
        let target: Target = to.parse().unwrap();
        let got = bed.router.decide_guest(0, &target);
        let shown = (
            got.layer,
            got.rule.as_deref().unwrap_or("-"),
            got.way.as_deref().unwrap_or("-"),
        );
        assert_eq!(shown, (layer, rule, way), "{to}");
        // The router itself, for a target that the guest calls by address.
        if let Target::Addr(SocketAddr::V4(v4)) = target {
            let goes = policy.tcp(*v4.ip(), v4.port()).is_ok();
            assert_eq!(goes, way != "-", "{to}");
            let udp = icmp::decide(guest, &policy, v4.into()).is_ok();
            assert_eq!(udp, way != "-" && !way.starts_with("unix:"), "udp {to}");
        }
    }
    // A pinhole is for TCP only, and the note about UDP says it.
    let hole = "gw.test:4000".parse().unwrap();
    let udp = bed.router.udp_differs(0, &hole).unwrap();
    assert_eq!(
        (udp.layer, udp.rule.as_deref()),
        (POLICY, Some("guest:gateway"))
    );
    let blocked = "10.1.2.3:443".parse().unwrap();
    assert_eq!(bed.router.udp_differs(0, &blocked), None);
}

/// The look at the way of the datagrams takes no turn of a group: the dry run
/// of the next target has the member that the router takes next.
#[test]
fn the_note_about_udp_takes_no_turn_of_a_group() {
    let text = "networks:\n  a: direct\n  b: direct\ngroups:\n  both: a*1, b*1\npolicies:\n  both: rr\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: both\n";
    let router = Router::plan(&parse(text).unwrap()).unwrap();
    let target: Target = "93.184.216.34:443".parse().unwrap();
    let members: Vec<String> = (0..4)
        .map(|_| {
            let decision = router.decide_guest(0, &target);
            assert_eq!(router.udp_differs(0, &target), None);
            decision.member.unwrap().0
        })
        .collect();
    assert_eq!(members[0], members[2]);
    assert_eq!(members[1], members[3]);
    assert_ne!(members[0], members[1], "{members:?}");
}
