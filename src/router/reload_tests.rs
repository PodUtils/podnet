//! `set-guest` and `reload` over the networks of [`crate::router::optional::lab`].

use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::Instant;

use super::*;
use crate::network::{recv_from, send_to, BoxedIo, Failure, Target};
use crate::router::optional::lab::*;

const HEAD: &str = "networks:\n  out: direct\n  spare: socks5h://127.0.0.1:9\n";
const VM: &str = "guests:\n  - wire: unix:/unused\n    name: vm\n    net: 10.66.0.0/24\n    via: out\n    dns: fake\n";
/// The file after the guest joined a tailnet.
const JOINED: &str = "networks:\n  out: direct\n  spare: socks5h://127.0.0.1:9\n  warp: warp\noptional:\n  warp: out\nguests:\n  - wire: unix:/unused\n    name: vm\n    net: 10.66.0.0/24\n    via: out\n    dns: fake\n    tailscale: warp\n";

/// The dial of a new flow of the first guest.
fn of_guest(router: &Router, target: &Target, datagram: bool) -> Result<Arc<dyn Dial>, Failure> {
    let guest = &router.guests[0];
    Ok(guest.dial_of(&guest.flow(target, datagram)?, target))
}

/// A flow of the first guest to `target`, and its way.
async fn flow(router: &Router, target: &str) -> Result<(BoxedIo, String), Failure> {
    let target: Target = target.parse().unwrap();
    let dial = of_guest(router, &target, false)?;
    let end = Instant::now() + Duration::from_secs(5);
    let mut io = dial.dial(&target, end).await?.io;
    let mut label = String::new();
    loop {
        match io.read_u8().await.unwrap() {
            b'|' => return Ok((io, label)),
            byte => label.push(char::from(byte)),
        }
    }
}

async fn way(router: &Router, target: &str) -> String {
    match flow(router, target).await {
        Ok((_, way)) => way,
        Err(e) => format!("{:?}", e.class),
    }
}

/// The flow ended with an error. One that goes on says nothing.
async fn ended(io: &mut BoxedIo) -> bool {
    let read = tokio::time::timeout(Duration::from_secs(5), io.read_u8());
    matches!(read.await, Ok(Err(_)))
}

async fn set(router: &Router, words: &[&str]) -> Result<Value, Answer> {
    let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    let body = set_body("vm", &words).unwrap().to_string();
    router
        .handle("POST", "/route/set-guest", body.as_bytes())
        .await
}

/// A router of a file on the disk, and a reload of its new text.
struct Bed {
    router: Router,
    lab: Arc<Lab>,
    dir: tempfile::TempDir,
}

impl Bed {
    async fn new(text: &str, script: impl IntoIterator<Item = Act>) -> Bed {
        let (lab, dir) = (Lab::new(script), tempfile::tempdir().unwrap());
        let router = lab.router(text).await;
        router.set_file(Some(dir.path().join("route.yml")));
        Bed { router, lab, dir }
    }

    async fn reload(&self, text: &str) -> Result<String, Answer> {
        std::fs::write(self.dir.path().join("route.yml"), text).unwrap();
        let answer = self.router.handle("POST", "/route/reload", b"{}").await;
        answer.map(|status| status["note"].as_str().unwrap().to_string())
    }

    /// The parts of the status that a refused change must not touch.
    fn state(&self) -> Value {
        let status = self.router.status();
        json!([status["guests"], status["networks"], status["doors"]])
    }
}

/// `set-guest` changes the way of the new flows of each layer. The open flows stay, TCP and
/// UDP, and the status names the new ways.
#[tokio::test(start_paused = true)]
async fn set_guest_changes_new_flows_only() {
    let bed = Bed::new(&format!("{HEAD}{VM}"), []).await;
    bed.lab.others_udp.store(true, Ordering::SeqCst);
    let router = &bed.router;
    let (mut old, first) = flow(router, TARGET).await.unwrap();
    assert_eq!(first, "out");
    let to = "192.0.2.7:53".parse().unwrap();
    let udp = of_guest(router, &Target::Addr(to), true).unwrap();
    let udp = udp.datagrams().await;

    let status = set(router, &["via=spare"]).await.unwrap();
    assert_eq!(status["guests"][0]["way"]["asked"], "spare");
    assert_eq!(way(router, TARGET).await, "proxy");
    set(router, &["tailscale=out"]).await.unwrap();
    assert_eq!(way(router, "tailscale.com:443").await, "out");
    assert_eq!(way(router, "93.184.216.34:443").await, "out");
    assert_eq!(way(router, TARGET).await, "proxy");
    let rules = bed.dir.path().join("rules");
    std::fs::write(&rules, "domain:shut.test=reject\n").unwrap();
    let word = format!("rules={}", rules.display());
    set(router, &[&word, "tailscale="]).await.unwrap();
    assert_eq!(way(router, "shut.test:1").await, "Policy");
    assert_eq!(way(router, "tailscale.com:443").await, "proxy");
    set(router, &["rules=", "via=out"]).await.unwrap();
    assert_eq!(way(router, "shut.test:1").await, "out");

    old.write_all(b"ping").await.unwrap();
    let mut back = [0u8; 4];
    old.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"ping", "the flow of before each change");
    if let Ok(udp) = udp {
        send_to(&*udp, b"dns", to).await.unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(recv_from(&*udp, &mut buf).await.unwrap(), (3, to));
    }
}

/// A reload with no file reads the file of the start, also after a reload of another one.
#[tokio::test(start_paused = true)]
async fn a_reload_with_no_file_reads_the_file_of_the_start() {
    let text = format!("{HEAD}{VM}");
    let bed = Bed::new(&text, []).await;
    std::fs::write(bed.dir.path().join("route.yml"), &text).unwrap();
    let other = bed.dir.path().join("other.yml");
    std::fs::write(
        &other,
        text.replace("  spare:", "  extra: direct\n  spare:"),
    )
    .unwrap();
    let ask = async |body: Value| {
        let body = body.to_string();
        let answer = bed.router.handle("POST", "/route/reload", body.as_bytes());
        answer.await.unwrap()["note"].as_str().unwrap().to_string()
    };
    assert_eq!(
        ask(json!({ "config": other })).await,
        "networks added: extra"
    );
    std::fs::remove_file(&other).unwrap();
    assert_eq!(ask(json!({})).await, "networks removed: extra");
}

/// A key that is wrong or that cannot change live is refused with its name, and the
/// good keys beside it do not change.
#[tokio::test(start_paused = true)]
async fn a_refused_set_changes_nothing() {
    crate::test_host::need_loopback!();
    let bed = Bed::new(&format!("{HEAD}{VM}"), []).await;
    let before = bed.state();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy = format!("publish={}=10.66.0.4:22", taken.local_addr().unwrap());
    let rules = bed.dir.path().join("rules");
    std::fs::write(&rules, "cidr:0x7f.1/32=reject\n").unwrap();
    let rules = format!("rules={}", rules.display());
    for (word, want) in [
        ("mtu=9000", "mtu: it is no key that can change"),
        ("wire=unix:/x", "wire: it is no key"),
        ("bogus=1", "bogus: it is no key"),
        ("via=nowhere", "vm.via: \"nowhere\" is not a network"),
        ("tailscale=nowhere", "vm.tailscale: \"nowhere\""),
        ("fallback=none", "fallback: unknown variant `none`"),
        ("rules=/absent", "vm.rules"),
        (rules.as_str(), "another spelling of the address 127.0.0.1"),
        ("rule_opens=all", "rule_opens: it is no key"),
        ("publish=127.0.0.1:1=10.9.9.9:22", "vm.publish[0]"),
        (busy.as_str(), "vm.publish"),
    ] {
        // `via=spare` alone is good.
        let good = if word.starts_with("via") {
            "tailscale=spare"
        } else {
            "via=spare"
        };
        let e = set(&bed.router, &[good, word]).await.unwrap_err();
        assert!(e.text.contains(want) && e.code < 500, "{word}: {e}");
        assert_eq!(bed.state(), before, "{word}");
    }
    let body = br#"{"name":"other","set":{"via":"out"}}"#;
    let e = bed.router.handle("POST", "/route/set-guest", body).await;
    assert_eq!(e.unwrap_err().code, 404);
    assert!(set_body("vm", &["via=a".into(), "via=b".into()]).is_err());
    assert!(set_body("vm", &["via".into()]).is_err());
}

/// The file of ToolKit when its guest joins a tailnet and leaves it: a new optional
/// network and the key `tailscale`, then neither. An open flow of the guest goes on.
#[tokio::test(start_paused = true)]
async fn a_reload_adds_and_removes_an_optional_network() {
    let bed = Bed::new(&format!("{HEAD}{VM}"), [Act::After(Duration::from_secs(5))]).await;
    let router = &bed.router;
    let (mut old, _) = flow(router, TARGET).await.unwrap();
    assert_eq!(bed.lab.starts(), 0);
    let note = bed.reload(JOINED).await.unwrap();
    assert!(
        note.contains("networks added: warp") && note.contains("guests changed"),
        "{note}"
    );
    assert_eq!(
        way(router, "tailscale.com:443").await,
        "out",
        "the fallback"
    );
    let row = || row(router, "warp");
    assert_eq!(row()["way"]["now"], "out");
    until(router, "up").await;
    assert_eq!(way(router, "tailscale.com:443").await, "warp");
    assert_eq!(way(router, TARGET).await, "out");
    // The same file again changes nothing.
    assert_eq!(bed.reload(JOINED).await.unwrap(), "nothing changed");
    // Also as JSON.
    let keys = crate::router::config_value(JOINED).unwrap();
    let json = bed.reload(&keys.to_string()).await;
    assert_eq!(json.unwrap(), "nothing changed");
    assert_eq!(bed.lab.starts(), 1);

    let note = bed.reload(&format!("{HEAD}{VM}")).await.unwrap();
    assert!(note.contains("networks removed: warp"), "{note}");
    assert!(!router.status()["networks"].to_string().contains("warp"));
    assert_eq!(way(router, "tailscale.com:443").await, "out");
    echoes(&mut old).await;
    // And again: the name can come back.
    bed.reload(JOINED).await.unwrap();
    until(router, "up").await;
    assert_eq!(way(router, "tailscale.com:443").await, "warp");
}

/// A new network with `start: on-demand` registers nothing before the first flow to it.
#[tokio::test(start_paused = true)]
async fn a_reload_adds_a_network_that_waits() {
    let bed = Bed::new(&format!("{HEAD}{VM}"), []).await;
    let text = JOINED.replace("guests:\n", "start:\n  warp: on-demand\nguests:\n");
    bed.reload(&text).await.unwrap();
    sleep(60).await;
    assert_eq!(bed.lab.starts(), 0);
    assert_eq!(way(&bed.router, TARGET).await, "out");
    assert_eq!(bed.lab.starts(), 0);
    assert_eq!(way(&bed.router, "tailscale.com:443").await, "warp");
    assert_eq!(bed.lab.starts(), 1);
}

/// Each reload that is refused names its key and leaves the router as it was, also
/// when a step after the new network fails.
#[tokio::test(start_paused = true)]
async fn a_refused_reload_changes_nothing() {
    crate::test_host::need_loopback!();
    let door = "doors:\n  - listen: unix:/tmp/r.sock\n    via: out\n";
    let start = format!("{JOINED}{door}");
    let bed = Bed::new(&start, []).await;
    until(&bed.router, "up").await;
    let before = bed.state();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let publish = format!(
        "    tailscale: spare\n    publish:\n      - {}=10.66.0.4:22\n",
        taken.local_addr().unwrap()
    );
    let new_network = start.replace("  warp: warp\n", "  warp: warp\n  extra: direct\n");
    let absent =
        "  - wire: unix:/absent/dir/g.sock\n    name: two\n    net: 10.67.0.0/24\n    via: extra\n";
    for (what, text, want) in [
        (
            "a door",
            start.replace("sock\n    via: out", "sock\n    via: spare"),
            "doors[0].via",
        ),
        (
            "a spec",
            start.replace("  out: direct", "  out: process"),
            "networks.out",
        ),
        (
            "no optional",
            start.replace("optional:\n  warp: out\n", ""),
            "optional",
        ),
        (
            "optional now",
            start.replace("  warp: out\n", "  warp: out\n  spare: out\n"),
            "optional.spare",
        ),
        (
            "the mtu",
            start.replace("    dns: fake\n", "    dns: fake\n    mtu: 9000\n"),
            "guests[0].mtu",
        ),
        (
            "what a rule opens",
            start.replace("    dns: fake\n", "    dns: fake\n    rule_opens: all\n"),
            "guests[0].rule_opens",
        ),
        (
            "the wire",
            start.replace("unix:/unused", "unix:/other"),
            "guests[0].wire",
        ),
        (
            "the name",
            start.replace("name: vm", "name: other"),
            "guests[0].name",
        ),
        (
            "a bad key",
            start.replace("via: out\n    dns", "via: none\n    dns"),
            "guests[0].via",
        ),
        ("no YAML", "networks: [".into(), "route.yml"),
        (
            "a busy port",
            new_network.replace("    tailscale: warp\n", &publish),
            "guests[0].publish",
        ),
        (
            "a wire",
            new_network.replace(door, &format!("{absent}{door}")),
            "/absent/dir",
        ),
        (
            "a limit",
            format!("{start}dial_timeout:\n  out: 3s\n"),
            "dial_timeout.out",
        ),
        (
            "health",
            format!("{start}health:\n  target: 192.0.2.1:1\n"),
            "health",
        ),
    ] {
        assert_ne!(text, start, "{what}");
        let e = bed.reload(&text).await.unwrap_err();
        assert!(e.text.contains(want), "{what}: {e}");
        assert_eq!(bed.state(), before, "{what}");
    }
    assert_eq!(bed.reload(&start).await.unwrap(), "nothing changed");
}

/// A guest that gets `fallback: reject` keeps the flows that its rules still send where they
/// are. The flows on the fallback, and on a way that no rule names for them, end.
#[tokio::test(start_paused = true)]
async fn a_strict_change_ends_the_flows_on_another_way() {
    let text = JOINED
        .replace("via: out", "via: warp")
        .replace("    tailscale: warp\n", "");
    let bed = Bed::new(&text, [Act::After(Duration::from_secs(5))]).await;
    let router = &bed.router;
    let (mut fell, way_of) = flow(router, TARGET).await.unwrap();
    assert_eq!(way_of, "out");
    until(router, "up").await;
    let (mut whole, _) = flow(router, TARGET).await.unwrap();
    echoes(&mut fell).await;
    set(router, &["fallback=reject"]).await.unwrap();
    assert!(ended(&mut fell).await, "a flow on the fallback");
    echoes(&mut whole).await;
    set(router, &["via=spare"]).await.unwrap();
    assert!(ended(&mut whole).await, "a flow on the way of before");
    assert_eq!(way(router, TARGET).await, "proxy");
    // Without the key, the same change keeps the flow.
    set(router, &["fallback=allow"]).await.unwrap();
    let (mut kept, _) = flow(router, TARGET).await.unwrap();
    set(router, &["via=out"]).await.unwrap();
    echoes(&mut kept).await;
}

/// A dial that began before a strict change does not open a flow after it.
#[tokio::test(start_paused = true)]
async fn a_dial_of_before_a_strict_change_opens_nothing() {
    let bed = Bed::new(&format!("{HEAD}{VM}"), []).await;
    let router = &bed.router;
    let target: Target = TARGET.parse().unwrap();
    let late = of_guest(router, &target, false).unwrap();
    // The pump has the rules of before, a rule of them opened the address, and the dial
    // begins after the change.
    let turn = router.guests[0].turn();
    let old = turn.layers.via_way().clone();
    set(router, &["via=spare", "fallback=reject"])
        .await
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let guest = &router.guests[0];
    let opened = guest.dial_of(&turn.opened(old, false), &target);
    for dial in [late, opened] {
        let e = dial.dial(&target, end).await.unwrap_err();
        assert!(e.text().contains("changed while it opened"), "{e}");
    }
    assert_eq!(way(router, TARGET).await, "proxy");
}

/// The networks whose far end resolves a name follow each change, also with a new entry
/// of `resolvers`.
#[tokio::test(start_paused = true)]
async fn the_far_names_follow_a_change() {
    let bed = Bed::new(&format!("{HEAD}{VM}"), []).await;
    let router = &bed.router;
    let far = || router.status()["guests"][0]["far_names"].clone();
    assert_eq!((far(), router.far_now().len()), (json!([]), 0));
    set(router, &["via=spare"]).await.unwrap();
    assert_eq!(far(), json!(["spare"]));
    let (who, line) = &router.far_now()[0];
    assert!(
        who == "guest vm" && line.contains("a name that spare resolves"),
        "{who}: {line}"
    );
    let extra =
        format!("{HEAD}  extra: socks5h://127.0.0.1:9\n{VM}").replace("via: out", "via: extra");
    let asks = format!("{extra}resolvers:\n  extra: 10.0.0.53:53\n");
    bed.reload(&asks).await.unwrap();
    assert_eq!(far(), json!([]));
    bed.reload(&format!("{HEAD}{VM}")).await.unwrap();
    bed.reload(&extra).await.unwrap();
    assert_eq!(far(), json!(["extra"]));
}

/// A rules file can name a network that comes with the reload, also the file of a guest
/// and of a door that the reload does not change. A network that went and came back
/// is the new one in each rule.
#[tokio::test(start_paused = true)]
async fn a_rules_file_knows_the_networks_of_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    let put = |text: &str| std::fs::write(&rules, text).unwrap();
    put("# none\n");
    let key = format!("    rules: {}\n", rules.display());
    let door = format!("doors:\n  - listen: unix:/tmp/r.sock\n    via: out\n{key}");
    let text = format!("{HEAD}{VM}{key}{door}");
    let more = text.replace("guests:", "  extra: socks5h://127.0.0.1:9\nguests:");
    let bed = Bed::new(&text, []).await;
    let router = &bed.router;
    for round in 0..2 {
        assert_eq!(way(router, TARGET).await, "out", "{round}");
        let host = TARGET.rsplit_once(':').unwrap().0;
        put(&format!("domain:{host}=extra\n"));
        // The router takes a file that stood still for a time of the real clock.
        std::thread::sleep(crate::router::user_rules::SETTLE * 2);
        bed.reload(&more).await.unwrap();
        assert_eq!(way(router, TARGET).await, "proxy", "{round}: a guest");
        assert_eq!(open(router).await.unwrap().1, "proxy", "{round}: a door");
        let file = router.guests[0].layers().rules().unwrap().standing();
        let named = file.rules().iter().find_map(|rule| rule.way.clone());
        let now = router.way_named("extra").unwrap();
        assert!(Arc::ptr_eq(&named.unwrap().dial, &now.dial), "{round}");
        put("# none\n");
        std::thread::sleep(crate::router::user_rules::SETTLE * 2);
        bed.reload(&text).await.unwrap();
    }
}

/// The far end of a TCP split knows the fallbacks of the start, so they stay.
#[cfg(feature = "tcp")]
#[tokio::test(start_paused = true)]
async fn the_fallback_under_a_tcp_split_stays() {
    let me = tempfile::tempdir().unwrap();
    let key = crate::identity::create(me.path()).unwrap().fingerprint();
    let text = format!("{HEAD}  warp: warp\n  top: warp\noptional:\n  warp: out\n  top: out\ngroups:\n  g: warp, out\nsplits:\n  g: up=warp down=out tcp={key}@127.0.0.1:7001|127.0.0.1:7002\n{VM}");
    let bed = Bed::new(&text, vec![Act::Hang; 9]).await;
    let other = text.replace("  warp: out\n", "  warp: spare\n");
    let e = bed.reload(&other).await.unwrap_err();
    assert!(e.code == 400 && e.text.contains("optional.warp"), "{e}");
    assert_eq!(row(&bed.router, "warp")["fallback"], "out");
    let other = text.replace("  top: out\n", "  top: spare\n");
    bed.reload(&other).await.unwrap();
    assert_eq!(row(&bed.router, "top")["fallback"], "spare");
}

/// A reload turns the fallback of a network: another one for new flows, and with
/// `reject` the flows on it end too, at a guest and at a door.
#[tokio::test(start_paused = true)]
async fn a_reload_turns_the_fallback() {
    let door = "doors:\n  - listen: unix:/tmp/r.sock\n    via: warp\n";
    let text = format!("{JOINED}{door}");
    let bed = Bed::new(&text, vec![Act::Hang; 9]).await;
    let router = &bed.router;
    let (mut door_flow, label) = open(router).await.unwrap();
    let (mut guest_flow, _) = flow(router, "tailscale.com:443").await.unwrap();
    let (mut other, _) = flow(router, TARGET).await.unwrap();
    assert_eq!(label, "out");
    bed.reload(&text.replace("  warp: out\n", "  warp: spare\n"))
        .await
        .unwrap();
    assert_eq!(open(router).await.unwrap().1, "proxy");
    echoes(&mut door_flow).await;
    let shown = router.status()["doors"][0]["via"].to_string();
    assert!(shown.contains("else spare"), "{shown}");
    let note = bed
        .reload(&text.replace("  warp: out\n", "  warp: reject\n"))
        .await
        .unwrap();
    assert!(note.contains("fallbacks changed: warp"), "{note}");
    assert!(ended(&mut door_flow).await);
    assert!(ended(&mut guest_flow).await);
    echoes(&mut other).await;
    assert_eq!(way(router, "tailscale.com:443").await, "Policy");
    assert_eq!(row(router, "warp")["way"]["refused"], true);
}
