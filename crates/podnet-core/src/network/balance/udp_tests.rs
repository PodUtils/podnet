//! A UDP flow of a group takes only a member that carries UDP, and never
//! leaves the members that the policy of the group lets take a flow.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::super::failover::Failover;
use super::super::fakes::{carrier, log, soon, Fake, Pipe};
use super::super::policy::Policy;
use super::super::send_to;
use super::*;

/// A way that carries UDP or not, and counts the datagram sockets that a
/// caller opens on it.
struct Way1 {
    tcp: Fake,
    udp: bool,
    opens: AtomicUsize,
    pipe: Arc<Pipe>,
}

impl Dial for Way1 {
    fn label(&self) -> String {
        self.tcp.label.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.tcp.dial(target, deadline)
    }

    fn carries_udp(&self) -> bool {
        self.udp
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            self.opens.fetch_add(1, Ordering::Relaxed);
            match self.udp {
                true => Ok(self.pipe.clone() as Arc<dyn Datagrams>),
                false => Err(Failure::new(
                    Stage::Connect,
                    Class::Unsupported,
                    format!("the proxy {} carries no UDP", self.tcp.label),
                )),
            }
        })
    }
}

fn way1(label: &'static str, udp: bool) -> Arc<Way1> {
    Arc::new(Way1 {
        tcp: Fake::up(label, &log()),
        udp,
        opens: AtomicUsize::new(0),
        pipe: Arc::new(Pipe::default()),
    })
}

fn member(name: &str, way: &Arc<Way1>, weight: u32) -> Member {
    Member::new(name, Way::destination(way.clone()), weight)
}

const FAR: SocketAddr = SocketAddr::new(
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(93, 184, 216, 34)),
    443,
);

/// The member that carried the datagram of a new socket of `dial`.
async fn carried(dial: &dyn Dial, ways: &[&Arc<Way1>]) -> Option<&'static str> {
    let before: Vec<usize> = ways
        .iter()
        .map(|w| w.pipe.sent.lock().unwrap().len())
        .collect();
    let socket = dial.datagrams().await.ok()?;
    send_to(&*socket, b"q", FAR).await.unwrap();
    let after = ways.iter().map(|w| w.pipe.sent.lock().unwrap().len());
    let moved: Vec<&'static str> = (after.zip(before).zip(ways))
        .filter(|((a, b), _)| a > b)
        .map(|(_, w)| w.tcp.label)
        .collect();
    assert_eq!(moved.len(), 1, "one member carries a datagram: {moved:?}");
    Some(moved[0])
}

/// E16 C4: a group that prefers a proxy for TCP gives each UDP flow to the
/// member that carries UDP (WARP), opens no socket on the proxy, and keeps
/// its pick of TCP. A failover sends TCP to the proxy and UDP to WARP. A
/// way that carries UDP (the process with no proxy) still carries it.
#[tokio::test]
async fn only_warp_carries_udp() {
    let (proxy, warp) = (way1("proxy", false), way1("warp", true));
    for policy in [
        Policy::Protect,
        Policy::Weighted,
        Policy::Rr,
        Policy::LeastLoad,
    ] {
        let group = Balance::new(
            "g",
            vec![member("proxy", &proxy, 9), member("warp", &warp, 1)],
        )
        .unwrap()
        .with_seed(11)
        .with_policy(policy);
        for _ in 0..200 {
            assert_eq!(
                carried(&group, &[&proxy, &warp]).await,
                Some("warp"),
                "{policy:?}"
            );
        }
        assert!(group.carries_udp());
        // The pick of TCP is that of the policy: by weight, the proxy gets
        // most flows; `rr` and `leastload` take turns.
        let tcp: usize = (0..100)
            .filter(|_| matches!(group.pick(), Selection::One(m) if m.name == "proxy"))
            .count();
        let weighted = matches!(policy, Policy::Protect | Policy::Weighted);
        let want = if weighted { 70..=100 } else { 40..=60 };
        assert!(
            want.contains(&tcp),
            "{policy:?}: {tcp} of 100 TCP flows to the proxy"
        );
        assert_eq!(
            group.members()[1].flows(),
            200 + (100 - tcp) as u64,
            "{policy:?}"
        );
    }
    assert_eq!(
        proxy.opens.load(Ordering::Relaxed),
        0,
        "no UDP socket on the proxy"
    );
    let failover = Failover::new(vec![
        Way::destination(proxy.clone()),
        Way::destination(warp.clone()),
    ])
    .unwrap();
    let conn = failover
        .dial(&Target::new("example.test", 443), soon())
        .await
        .unwrap();
    assert_eq!(carrier(conn).await, "proxy", "TCP takes the first way");
    for _ in 0..200 {
        assert_eq!(carried(&failover, &[&proxy, &warp]).await, Some("warp"));
    }
    assert_eq!(proxy.opens.load(Ordering::Relaxed), 0);
    // The process with no proxy carries UDP: a group of it alone gives it.
    let direct = way1("process", true);
    let alone = Balance::new("one", vec![member("process", &direct, 1)]).unwrap();
    assert_eq!(carried(&alone, &[&direct]).await, Some("process"));
    // A group with no member that carries UDP says so, with no open.
    let none = Balance::new("tcp", vec![member("proxy", &proxy, 1)]).unwrap();
    assert!(!none.carries_udp());
    let Err(err) = none.datagrams().await else {
        panic!("no member carries UDP");
    };
    assert_eq!(
        (err.class, err.text()),
        (
            Class::Unsupported,
            "the group tcp has no member that carries UDP"
        )
    );
    assert_eq!(proxy.opens.load(Ordering::Relaxed), 0);
}

/// E16 C4 and E19 #2: with WARP down, a UDP flow is refused at once (the
/// kill switch, for now: `TempFail`). It takes no member that carries no
/// UDP, and no standby that `protect` keeps out while another member is
/// up. The same holds through a nested group. A split with a leg that
/// carries no UDP fails closed in both directions. Two members that carry
/// UDP keep the order of the policy, and a socket keeps its member, also
/// after a change of health.
#[tokio::test]
async fn udp_group_exhaustion_stays_in_policy() {
    let (warp, standby, proxy) = (
        way1("warp", true),
        way1("standby", true),
        way1("proxy", false),
    );
    let group = Arc::new(
        Balance::new(
            "g",
            vec![
                member("warp", &warp, 1),
                member("standby", &standby, 1),
                member("proxy", &proxy, 1),
            ],
        )
        .unwrap()
        .with_policy(Policy::Protect),
    );
    group.set_health(1, Health::Cooldown);
    assert_eq!(
        carried(&*group, &[&warp, &standby, &proxy]).await,
        Some("warp")
    );
    group.set_health(0, Health::Down);
    let nested = Balance::new("outer", vec![Member::new("g", group.way(), 1)]).unwrap();
    for dial in [&*group as &dyn Dial, &nested] {
        let Err(err) = dial.datagrams().await else {
            panic!("no member takes the flow");
        };
        assert_eq!(err.class, Class::TempFail, "{err}");
        assert!(
            err.text()
                .contains("has no healthy member that carries UDP"),
            "{err}"
        );
    }
    let opens = |w: &Arc<Way1>| w.opens.load(Ordering::Relaxed);
    assert_eq!((opens(&standby), opens(&proxy)), (0, 0));
    // WARP is back: a new flow takes it.
    group.set_health(0, Health::Up);
    assert_eq!(
        carried(&nested, &[&warp, &standby, &proxy]).await,
        Some("warp")
    );

    // A split whose leg carries no UDP fails closed: no socket, no open.
    let split = |up: &str, down: &str| {
        Balance::new(
            "s",
            vec![member("warp", &warp, 1), member("proxy", &proxy, 1)],
        )
        .unwrap()
        .with_split(up, down)
        .unwrap()
    };
    let warp_opens = opens(&warp);
    for (up, down) in [("proxy", "warp"), ("warp", "proxy")] {
        let s = split(up, down);
        assert!(!s.carries_udp(), "up={up} down={down}");
        let Err(err) = s.datagrams().await else {
            panic!("up={up} down={down}: a split leg carries no UDP");
        };
        assert_eq!(err.class, Class::Unsupported, "{err}");
        assert!(err.text().contains("proxy carries no UDP"), "{err}");
        // A leg that is down does not open the split either.
        s.set_health(0, Health::Down);
        assert!(s.datagrams().await.is_err());
    }
    assert_eq!((opens(&proxy), opens(&warp)), (0, warp_opens));

    // Two members that carry UDP: the order of `rr`, and a socket keeps
    // its member for each datagram, also when the health changes.
    let (one, two) = (way1("one", true), way1("two", true));
    let rr = Balance::new("rr", vec![member("one", &one, 1), member("two", &two, 1)])
        .unwrap()
        .with_policy(Policy::Rr);
    let mut order = Vec::new();
    for _ in 0..4 {
        order.push(carried(&rr, &[&one, &two]).await.unwrap());
    }
    assert_eq!(order, ["one", "two", "one", "two"]);
    let socket = rr.datagrams().await.unwrap();
    rr.set_health(0, Health::Down);
    for _ in 0..5 {
        send_to(&*socket, b"again", FAR).await.unwrap();
    }
    assert_eq!(
        (
            one.pipe.sent.lock().unwrap().len(),
            two.pipe.sent.lock().unwrap().len()
        ),
        (7, 2)
    );
}

/// A way that refuses each flow by its policy (a rule `reject`), and
/// counts the asks.
struct Refuser {
    asks: AtomicUsize,
}

impl Dial for Refuser {
    fn label(&self) -> String {
        "refuser".into()
    }

    fn dial<'a>(
        &'a self,
        _target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { Err(self.refusal()) })
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Err(self.refusal()) })
    }
}

impl Refuser {
    fn refusal(&self) -> Failure {
        self.asks.fetch_add(1, Ordering::Relaxed);
        Failure::new(Stage::Connect, Class::Policy, "a rule refuses the flow")
    }
}

/// E19 #2: a refusal of a policy by one way ends a failover, a race, a
/// split (each direction) and a group: no other way opens a socket, dials
/// or sends, and a socket that a split opened closes.
#[tokio::test]
async fn a_policy_refusal_ends_each_composite() {
    let refuser = Arc::new(Refuser {
        asks: AtomicUsize::new(0),
    });
    let warp = way1("warp", true);
    let ways = || {
        vec![
            Way::destination(refuser.clone()),
            Way::destination(warp.clone()),
        ]
    };
    let race = super::super::race::Race::new(ways(), std::time::Duration::from_millis(50)).unwrap();
    let failover = Failover::new(ways()).unwrap();
    for (dial, what) in [(&race as &dyn Dial, "race"), (&failover, "failover")] {
        let Err(err) = dial.datagrams().await else {
            panic!("{what}: the refusal ends it");
        };
        assert_eq!(err.class, Class::Policy, "{what}: {err}");
        let Err(err) = dial.dial(&Target::new("example.test", 443), soon()).await else {
            panic!("{what}: TCP: the refusal ends it");
        };
        assert_eq!(err.class, Class::Policy, "{what}: {err}");
    }
    assert_eq!(
        warp.opens.load(Ordering::Relaxed),
        0,
        "no UDP on the next way"
    );
    assert!(
        warp.tcp.log.lock().unwrap().is_empty(),
        "no TCP on the next way"
    );
    // A split: the refusal of either leg ends the socket.
    for (up, down) in [("refuser", "warp"), ("warp", "refuser")] {
        let s = Balance::new(
            "s",
            vec![
                Member::new("refuser", Way::destination(refuser.clone()), 1),
                member("warp", &warp, 1),
            ],
        )
        .unwrap()
        .with_split(up, down)
        .unwrap();
        let Err(err) = s.datagrams().await else {
            panic!("up={up}: the refusal ends the split");
        };
        assert_eq!(err.class, Class::Policy, "up={up}: {err}");
    }
    assert!(
        warp.pipe.sent.lock().unwrap().is_empty(),
        "no datagram went"
    );
    // A group: the member of the pick refuses; no other member is asked.
    let g = Balance::new(
        "g",
        vec![
            Member::new("refuser", Way::destination(refuser.clone()), 1),
            member("warp", &warp, 1),
        ],
    )
    .unwrap();
    g.pin(Some("refuser")).unwrap();
    assert_eq!(
        g.datagrams().await.err().map(|e| e.class),
        Some(Class::Policy)
    );
    assert_eq!(
        warp.opens.load(Ordering::Relaxed),
        1,
        "the split up leg only"
    );
    assert!(refuser.asks.load(Ordering::Relaxed) >= 7);
}

/// E19 #9: a pin keeps its own rule for UDP. A pinned member that carries
/// UDP takes the flow while it takes flows (also in probation, with
/// another member up under `protect`); a pinned member that carries no UDP
/// refuses the flow, and no other member takes its place. `minrtt` with a
/// head that carries no UDP takes the best member that carries it.
#[tokio::test]
async fn a_pin_keeps_its_rule_for_udp() {
    let (warp, standby, proxy) = (
        way1("warp", true),
        way1("standby", true),
        way1("proxy", false),
    );
    let all = [&warp, &standby, &proxy];
    let group = Balance::new(
        "g",
        vec![
            member("warp", &warp, 1),
            member("standby", &standby, 1),
            member("proxy", &proxy, 1),
        ],
    )
    .unwrap()
    .with_policy(Policy::Protect);
    group.set_health(1, Health::Probation);
    group.pin(Some("standby")).unwrap();
    assert_eq!(carried(&group, &all).await, Some("standby"));
    group.pin(Some("proxy")).unwrap();
    assert!(!group.carries_udp());
    let Err(err) = group.datagrams().await else {
        panic!("a pin that carries no UDP");
    };
    assert_eq!(
        (err.class, err.text()),
        (
            Class::Unsupported,
            "the group g is pinned to proxy, which carries no UDP"
        )
    );
    group.pin(Some("standby")).unwrap();
    group.set_health(1, Health::Down);
    let Err(err) = group.datagrams().await else {
        panic!("a pin that is down");
    };
    assert_eq!(err.class, Class::TempFail);
    assert_eq!(
        (
            warp.opens.load(Ordering::Relaxed),
            proxy.opens.load(Ordering::Relaxed)
        ),
        (0, 0),
        "no member took the place of the pin"
    );
    // Back to the policy: protect among the members that are up.
    group.pin(None).unwrap();
    group.set_health(1, Health::Up);
    let picked: Vec<_> = picks(&group, &all, 20).await;
    assert!(picked.iter().all(|m| *m != "proxy"), "{picked:?}");

    // minrtt: the head (the proxy, the least floor) carries no UDP.
    let minrtt = Balance::new(
        "m",
        vec![member("proxy", &proxy, 1), member("warp", &warp, 1)],
    )
    .unwrap()
    .with_policy(Policy::MinRtt);
    let feed = |i: usize, ms: u64| {
        minrtt.observe(
            i,
            super::super::ProbeResult::Ok(std::time::Duration::from_millis(ms)),
            true,
            Instant::now(),
            &super::super::Thresholds::default(),
        );
    };
    feed(0, 5);
    feed(1, 40);
    minrtt.end_round();
    assert!(
        matches!(minrtt.pick(), Selection::One(m) if m.name == "proxy"),
        "TCP takes the head"
    );
    for _ in 0..10 {
        assert_eq!(carried(&minrtt, &[&proxy, &warp]).await, Some("warp"));
    }
    assert_eq!(proxy.opens.load(Ordering::Relaxed), 0);
}

/// The members that carried `n` new sockets of `group`.
async fn picks(group: &Balance, ways: &[&Arc<Way1>], n: usize) -> Vec<&'static str> {
    let mut picked = Vec::new();
    for _ in 0..n {
        picked.push(carried(group, ways).await.unwrap());
    }
    picked
}

/// A way that carries no UDP and, when the group asks it, unpins the group
/// (a change of the control while the group picks).
struct Unpins {
    tcp: Fake,
    group: std::sync::OnceLock<Arc<Balance>>,
}

impl Dial for Unpins {
    fn label(&self) -> String {
        self.tcp.label.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.tcp.dial(target, deadline)
    }

    fn carries_udp(&self) -> bool {
        if let Some(group) = self.group.get() {
            group.pin(None).unwrap();
        }
        false
    }
}

/// E25 #2: one read of the pin for the whole open. Under `protect`, with
/// the pinned member down, a standby in cooldown that carries UDP, and an
/// `Up` member with TCP alone that unpins the group while the group picks:
/// the flow keeps the decision of its pin (refused for now), and the
/// standby opens no socket.
#[tokio::test]
async fn one_pin_decision_for_the_whole_open() {
    let (pinned, standby) = (way1("pinned", true), way1("standby", true));
    let unpins = Arc::new(Unpins {
        tcp: Fake::up("tcp-only", &log()),
        group: std::sync::OnceLock::new(),
    });
    let group = Arc::new(
        Balance::new(
            "g",
            vec![
                member("pinned", &pinned, 1),
                member("standby", &standby, 1),
                Member::new("tcp-only", Way::destination(unpins.clone()), 1),
            ],
        )
        .unwrap()
        .with_policy(Policy::Protect),
    );
    let _ = unpins.group.set(group.clone());
    group.set_health(0, Health::Down);
    group.set_health(1, Health::Cooldown);
    group.pin(Some("pinned")).unwrap();
    let Err(err) = group.datagrams().await else {
        panic!("the pinned member is down");
    };
    assert_eq!(err.class, Class::TempFail, "{err}");
    assert_eq!(group.pinned(), None, "the control changed during the pick");
    assert_eq!(
        (
            pinned.opens.load(Ordering::Relaxed),
            standby.opens.load(Ordering::Relaxed)
        ),
        (0, 0),
        "no member took the place of the pin"
    );
}

/// A way that opens its datagrams after a gate, and counts the opens.
struct Gated {
    tcp: Fake,
    gate: tokio::sync::Notify,
    opens: AtomicUsize,
    pipe: Arc<Pipe>,
}

impl Dial for Gated {
    fn label(&self) -> String {
        self.tcp.label.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.tcp.dial(target, deadline)
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            self.opens.fetch_add(1, Ordering::Relaxed);
            self.gate.notified().await;
            Ok(self.pipe.clone() as Arc<dyn Datagrams>)
        })
    }
}

/// E25 #3: the network of the down leg of a split is replaced by one with
/// no UDP while the sender opens. The open of the leg reports that
/// (`Unsupported`, from the same dialer that it asks), so the split
/// refuses and gives no socket; only a failure for now keeps the sender
/// (`group_split_keeps_up_when_down_has_no_datagrams`).
#[tokio::test]
async fn a_split_leg_replaced_while_the_sender_opens_fails_closed() {
    let up = Arc::new(Gated {
        tcp: Fake::up("up", &log()),
        gate: tokio::sync::Notify::new(),
        opens: AtomicUsize::new(0),
        pipe: Arc::new(Pipe::default()),
    });
    let warp = way1("warp", true);
    let swap = Arc::new(super::super::Swap::new(warp.clone()));
    let group = Balance::new(
        "s",
        vec![
            Member::new("up", Way::destination(up.clone()), 1),
            Member::new("down", Way::destination(swap.clone()), 1),
        ],
    )
    .unwrap()
    .with_split("up", "down")
    .unwrap();
    let proxy = way1("proxy", false);
    let replace = async {
        while up.opens.load(Ordering::Relaxed) == 0 {
            tokio::task::yield_now().await;
        }
        swap.replace(proxy.clone());
        up.gate.notify_one();
    };
    let (opened, ()) = tokio::join!(group.datagrams(), replace);
    let Err(err) = opened else {
        panic!("the split refuses a leg with no UDP");
    };
    assert_eq!(err.class, Class::Unsupported, "{err}");
    assert_eq!(group.split_status()["sockets"], 0);
    assert_eq!(group.split_status()["fallbacks"], 0);
    assert_eq!(
        (
            warp.opens.load(Ordering::Relaxed),
            proxy.opens.load(Ordering::Relaxed)
        ),
        (0, 0)
    );
    assert!(up.pipe.sent.lock().unwrap().is_empty());
}

/// A way with TCP alone that keeps the default of the trait for UDP: it
/// learns that it carries no UDP only at the open.
struct Bare(Fake);

impl Dial for Bare {
    fn label(&self) -> String {
        self.0.label.to_string()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.0.dial(target, deadline)
    }
}

/// E26 #3: a receiver that carries no UDP ends the split, also when it
/// learns that only at the open: a nested group that is pinned to a member
/// with no UDP while the sender opens, and a way that keeps the default open
/// of the trait. Both give `Unsupported` and no socket; only a failure for
/// now keeps the sender (`group_split_keeps_up_when_down_has_no_datagrams`,
/// and the replaced network of
/// `a_split_leg_replaced_while_the_sender_opens_fails_closed`).
#[tokio::test]
async fn a_receiver_with_no_udp_at_its_open_fails_the_split_closed() {
    let gated = || {
        Arc::new(Gated {
            tcp: Fake::up("up", &log()),
            gate: tokio::sync::Notify::new(),
            opens: AtomicUsize::new(0),
            pipe: Arc::new(Pipe::default()),
        })
    };
    // A nested group, pinned to its member with no UDP during the open.
    let (warp, proxy) = (way1("warp", true), way1("proxy", false));
    let inner = Arc::new(
        Balance::new(
            "inner",
            vec![member("warp", &warp, 1), member("proxy", &proxy, 1)],
        )
        .unwrap(),
    );
    let up = gated();
    let outer = Balance::new(
        "outer",
        vec![
            Member::new("up", Way::destination(up.clone()), 1),
            Member::new("down", inner.way(), 1),
        ],
    )
    .unwrap()
    .with_split("up", "down")
    .unwrap();
    let pin = async {
        while up.opens.load(Ordering::Relaxed) == 0 {
            tokio::task::yield_now().await;
        }
        inner.pin(Some("proxy")).unwrap();
        up.gate.notify_one();
    };
    let (opened, ()) = tokio::join!(outer.datagrams(), pin);
    let Err(err) = opened else {
        panic!("a nested group pinned to a member with no UDP");
    };
    assert_eq!(err.class, Class::Unsupported, "{err}");
    assert!(err.text().contains("pinned to proxy"), "{err}");
    assert_eq!(outer.split_status()["fallbacks"], 0);
    assert_eq!(
        (
            warp.opens.load(Ordering::Relaxed),
            proxy.opens.load(Ordering::Relaxed)
        ),
        (0, 0)
    );
    // A way that keeps the default open of the trait.
    let up = gated();
    let bare = Balance::new(
        "bare",
        vec![
            Member::new("up", Way::destination(up.clone()), 1),
            Member::new(
                "down",
                Way::destination(Arc::new(Bare(Fake::up("tcp", &log())))),
                1,
            ),
        ],
    )
    .unwrap()
    .with_split("up", "down")
    .unwrap();
    up.gate.notify_one();
    let Err(err) = bare.datagrams().await else {
        panic!("a receiver with the default open of the trait");
    };
    assert_eq!(
        (err.class, err.text()),
        (Class::Unsupported, "tcp carries no UDP")
    );
    assert_eq!(bare.split_status()["fallbacks"], 0);
    assert!(up.pipe.sent.lock().unwrap().is_empty());
}

/// A member that is not open takes no UDP flow, and it takes the flows again
/// when it is open. With each member closed, the group refuses.
#[tokio::test]
async fn a_closed_member_takes_no_udp_flow() {
    let (first, second) = (way1("first", true), way1("second", true));
    let open = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gate: super::super::Alive = {
        let open = open.clone();
        Arc::new(move || open.load(Ordering::Relaxed))
    };
    let heavy = Member::new("first", Way::destination(first.clone()), 1000);
    let light = Member::new("second", Way::destination(second.clone()), 1);
    let group = Balance::new("g", vec![heavy.open_while(Some(gate.clone())), light]).unwrap();
    for _ in 0..20 {
        group.datagrams().await.unwrap();
    }
    let opens = |way: &Way1| way.opens.load(Ordering::Relaxed);
    assert_eq!((opens(&first), opens(&second)), (0, 20));
    open.store(true, Ordering::Relaxed);
    for _ in 0..20 {
        group.datagrams().await.unwrap();
    }
    assert!(opens(&first) > 0);
    open.store(false, Ordering::Relaxed);
    let alone = Member::new("first", Way::destination(first), 1).open_while(Some(gate));
    let group = Balance::new("g", vec![alone]).unwrap();
    assert!(group.datagrams().await.is_err());
}
