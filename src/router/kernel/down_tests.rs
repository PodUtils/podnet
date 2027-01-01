//! A WAN device that is down, and the rules that a killed router left
//! (T-919, T-920), in `unshare -rn`.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use super::keep::restore;
use super::tests::{bridge, can_make_links, rerun_in_namespace, INNER};
use super::watch::Watch;
use super::*;
use crate::network::{Health, Thresholds};

/// Two WANs in failover, from the first priority `priority`.
fn plan_at(priority: u32) -> Plan {
    let text = format!(
        "kernel:\n  priority: {priority}\n  mode: failover\n  carrier_mark: 51\n  wans:\n    - name: a\n      dev: t119a\n      gateway: 192.0.2.1\n    - name: b\n      dev: t119b\n      gateway: 198.51.100.1\n"
    );
    let config = crate::router::parse(&text).unwrap();
    Plan::new(config.kernel.as_ref().unwrap()).unwrap()
}

fn device_down() {
    let sock = Socket::open().unwrap();
    let ia = bridge(&sock, "t119a", [192, 0, 2, 2]);
    let ib = bridge(&sock, "t119b", [198, 51, 100, 2]);
    netkit::up("lo");
    let (ga, gb) = (Ipv4Addr::new(192, 0, 2, 1), Ipv4Addr::new(198, 51, 100, 1));
    let (a, b) = (Some(vec![(ia, Some(ga), 1)]), Some(vec![(ib, Some(gb), 1)]));
    let plan = plan_at(6000);
    apply(&plan, None).unwrap();
    let both = [true, true];

    // The first WAN goes down: failover takes the second at once, also with
    // no probe.
    netkit::down("t119a");
    let err = failover::wan_hop(&plan.wans[0]).unwrap().unwrap_err();
    assert!(format!("{err:#}").contains("t119a is down"), "{err:#}");
    assert!(restore(&plan, &both)
        .unwrap()
        .contains(&"table 200".to_string()));
    assert_eq!(read_default(200).unwrap(), b, "the second WAN");
    assert_eq!(read_default(100).unwrap(), None, "its table waits");

    // The probe of a device that is down fails, also when the target
    // answers by another way (here: an address of this host).
    let (health, routed) = probe_rounds(&plan);
    assert_eq!(health, [Health::Down, Health::Up]);
    assert_eq!(routed, ["b"], "the line names the holder");
    assert_eq!(read_default(200).unwrap(), b);

    // The device is up again: the first WAN has its routes back.
    netkit::up("t119a");
    restore(&plan, &both).unwrap();
    assert_eq!(read_default(100).unwrap(), a);
    assert_eq!(read_default(200).unwrap(), a);

    // The kill switch comes back while another device is down.
    netkit::down("t119b");
    assert_eq!(
        sock.ack(&guard::del_unreachable_request(200)).unwrap(),
        0,
        "delete the kill switch"
    );
    assert_eq!(restore(&plan, &both).unwrap(), ["kill switch"]);
    assert!(guard::read_unreachable(200).unwrap());

    // A route that the kernel refuses (an up device with a gateway that it
    // cannot reach) is an error, and the kill switch is written first.
    netkit::up("t119b");
    netkit::del_addr("t119b", Ipv4Addr::new(198, 51, 100, 2), 24);
    assert_eq!(
        sock.ack(&guard::del_unreachable_request(200)).unwrap(),
        0,
        "delete the kill switch"
    );
    let err = restore(&plan, &both).unwrap_err();
    assert!(format!("{err:#}").contains("table 101"), "{err:#}");
    assert!(guard::read_unreachable(200).unwrap(), "the kill switch");
    remove(&plan).unwrap();
}

fn left_rules() {
    let sock = Socket::open().unwrap();
    bridge(&sock, "t119a", [192, 0, 2, 2]);
    bridge(&sock, "t119b", [198, 51, 100, 2]);
    // The first rule of the plan alone, of another program (wg-quick).
    let other = Rule {
        priority: 900,
        select: Select::SuppressDefault,
        table: MAIN,
    };
    assert_eq!(sock.ack(&new_rule_request(&other)).unwrap(), 0);
    let plan = plan_at(6000);
    let last = |first: u32| (first..first + 5).collect::<Vec<u32>>();
    // Apart, and with priorities of the plan.
    for first in [1000, 5998, 6003] {
        let earlier = plan_at(first);
        apply(&earlier, None).unwrap();
        apply(&plan, None).unwrap();
        let both = read_rules(1, 32765).unwrap();

        // The earlier router lives (this process has its lock): no rule goes.
        let left = coexist::remove_left_rules(&plan).unwrap();
        assert_eq!((left.live, left.removed), (vec![first], vec![]));
        assert_eq!(read_rules(1, 32765).unwrap(), both, "{first}");

        // It is killed: the kernel frees the lock.
        coexist::release(&earlier);
        let left = coexist::remove_left_rules(&plan).unwrap();
        assert!(left.failed.is_none() && left.live.is_empty(), "{left:?}");
        assert_eq!(left.removed, last(first));
        let mut want = vec![other];
        want.extend(plan.rules());
        assert_eq!(read_rules(1, 32765).unwrap(), want, "{first}");
        let left = coexist::remove_left_rules(&plan).unwrap();
        assert!(left.removed.is_empty() && left.live.is_empty(), "{left:?}");
    }

    // Another router has the same rules: the start names them, and no rule
    // goes. The keeper takes the lock when that router ended.
    coexist::release(&plan);
    let other = coexist::lock(&coexist::lock_name(6000, plan.aggregate)).unwrap();
    let left = coexist::remove_left_rules(&plan).unwrap();
    assert_eq!((left.live, left.removed), (vec![6000], vec![]));
    assert!(!coexist::hold_now(&plan));
    drop(other);
    assert!(coexist::hold_now(&plan));
    remove(&plan).unwrap();
}

/// What a WAN has for `gateway`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Via {
    Address,
    Auto,
    None,
}

/// How the first WAN fails.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fault {
    /// Admin down.
    Down,
    /// Up with no address: the kernel dropped its routes.
    NoAddress,
}

/// The first WAN fails: its table has no route, the second WAN has the
/// aggregate route alone, the probe takes the first WAN down, and the kill
/// switch comes back. Then the first WAN works again.
fn first_wan_fails() {
    use failover::Mode::{Failover, Weighted};
    let sock = Socket::open().unwrap();
    let ia = bridge(&sock, "t119a", [192, 0, 2, 2]);
    let ib = bridge(&sock, "t119b", [198, 51, 100, 2]);
    netkit::up("lo");
    let (own, ga) = (Ipv4Addr::new(192, 0, 2, 2), Ipv4Addr::new(192, 0, 2, 1));
    let gb = Ipv4Addr::new(198, 51, 100, 1);
    for (mode, via, fault) in [
        (Failover, Via::Address, Fault::Down),
        (Failover, Via::Address, Fault::NoAddress),
        (Failover, Via::Auto, Fault::Down),
        (Failover, Via::Auto, Fault::NoAddress),
        (Failover, Via::None, Fault::Down),
        (Weighted, Via::Address, Fault::Down),
        (Weighted, Via::Address, Fault::NoAddress),
        (Weighted, Via::Auto, Fault::NoAddress),
        (Weighted, Via::None, Fault::Down),
    ] {
        let case = format!("{mode:?} {via:?} {fault:?}");
        if via == Via::Auto {
            netkit::default_via(ga, "t119a");
        }
        let mut plan = plan_at(6000);
        plan.mode = mode;
        plan.wans[0].auto_gateway = via == Via::Auto;
        plan.wans[0].gateway = (via == Via::Address).then_some(ga);
        let gateway = (via != Via::None).then_some(ga);
        let a = (ia, gateway, 1);
        let b = (ib, Some(gb), 1);
        let whole = match mode {
            Weighted => vec![a, b],
            Failover => vec![a],
        };
        apply(&plan, None).unwrap();
        assert_eq!(read_default(200).unwrap(), Some(whole.clone()), "{case}");

        match fault {
            Fault::Down => netkit::down("t119a"),
            Fault::NoAddress => netkit::del_addr("t119a", own, 24),
        }
        assert_eq!(sock.ack(&guard::del_unreachable_request(200)).unwrap(), 0);
        let result = restore(&plan, &[true, true]);
        // A gateway that the kernel cannot reach is the one refused write.
        let refused = fault == Fault::NoAddress && via == Via::Address;
        assert_eq!(result.is_err(), refused, "{case}: {result:?}");
        assert!(guard::read_unreachable(200).unwrap(), "{case}");
        assert_eq!(read_default(100).unwrap(), None, "{case}");
        assert_eq!(read_default(200).unwrap(), Some(vec![b]), "{case}");
        let (health, routed) = probe_rounds(&plan);
        assert_eq!(health, [Health::Down, Health::Up], "{case}");
        assert_eq!(routed, ["b"], "{case}");

        match fault {
            Fault::Down => netkit::up("t119a"),
            Fault::NoAddress => netkit::addr("t119a", own, 24),
        }
        if via == Via::Auto {
            netkit::default_via(ga, "t119a");
        }
        restore(&plan, &[true, true]).unwrap();
        assert_eq!(read_default(100).unwrap(), Some(vec![a]), "{case}");
        assert_eq!(read_default(200).unwrap(), Some(whole), "{case}");
        remove(&plan).unwrap();
        if via == Via::Auto {
            assert_eq!(sock.ack(&del_route_request(MAIN)).unwrap(), 0);
        }
    }
}

/// `gateway: auto` and a new lease: until the keeper writes the new gateway,
/// the WAN keeps its route, and it is not absent.
fn new_gateway() {
    let sock = Socket::open().unwrap();
    let ia = bridge(&sock, "t119a", [192, 0, 2, 2]);
    bridge(&sock, "t119b", [198, 51, 100, 2]);
    let (old, new) = (Ipv4Addr::new(192, 0, 2, 1), Ipv4Addr::new(192, 0, 2, 9));
    let mut plan = plan_at(6000);
    plan.wans[0].auto_gateway = true;
    plan.wans[0].gateway = None;
    netkit::default_via(old, "t119a");
    apply(&plan, None).unwrap();
    netkit::default_via(new, "t119a");
    let hop = |gateway| Some((ia, Some(gateway), 1));
    assert_eq!(failover::present(&plan).unwrap()[0], hop(old));
    ROUTE_DUMPS.set(0);
    let done = restore(&plan, &[true, true]).unwrap();
    assert!(ROUTE_DUMPS.get() <= 3, "{} route dumps", ROUTE_DUMPS.get());
    assert_eq!(done, ["table 100", "table 200"]);
    assert_eq!(failover::present(&plan).unwrap()[0], hop(new));
    assert_eq!(read_default(200).unwrap(), Some(vec![hop(new).unwrap()]));
    remove(&plan).unwrap();
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// A probe of `plan` to a listener on an address of this host.
fn watch(plan: &Plan) -> (std::net::TcpListener, Watch) {
    let listener = std::net::TcpListener::bind("198.51.100.2:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let target = SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 2), port);
    let thresholds = Thresholds {
        interval: Duration::from_millis(50),
        timeout: Duration::from_millis(500),
        down_after: 2,
        ..Thresholds::default()
    };
    let watch = Watch::new(plan.clone(), target, thresholds).unwrap();
    (listener, watch)
}

/// Five rounds: the health of each WAN, and the holders of the route.
fn probe_rounds(plan: &Plan) -> (Vec<Health>, Vec<String>) {
    runtime().block_on(async {
        let (_listener, mut watch) = watch(plan);
        for _ in 0..5 {
            watch.round(tokio::time::Instant::now()).await.unwrap();
        }
        let health = watch.health().into_iter().map(|(_, h)| h).collect();
        (health, watch.routed())
    })
}

/// The most descriptors of this process (the soft limit); the limit before.
fn descriptors(soft: libc::rlim_t) -> libc::rlim_t {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit and setrlimit with a valid rlimit.
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0);
        let before = std::mem::replace(&mut limit.rlim_cur, soft);
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0);
        before
    }
}

/// A look at a WAN that fails (no free descriptor) is an error of podnet, not a
/// WAN that is down: no WAN takes a step, and the keeper goes on.
fn no_descriptor() {
    let sock = Socket::open().unwrap();
    bridge(&sock, "t119a", [192, 0, 2, 2]);
    bridge(&sock, "t119b", [198, 51, 100, 2]);
    netkit::up("lo");
    let plan = plan_at(6000);
    apply(&plan, None).unwrap();
    runtime().block_on(async {
        let (_listener, mut probe) = watch(&plan);
        let before = descriptors(0);
        let look = failover::wan_hop(&plan.wans[0]);
        let mut rounds = Vec::new();
        for _ in 0..5 {
            rounds.push(probe.round(tokio::time::Instant::now()).await);
        }
        descriptors(before);
        assert!(look.is_err(), "{look:?}");
        assert!(rounds.iter().all(Result::is_err), "{rounds:?}");
        assert_eq!(probe.health()[0].1, Health::Up);
        assert_eq!(probe.routed_flags(), [true, true]);

        let keeper = tokio::spawn(keep::run(plan.clone(), Some(probe)));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let before = descriptors(0);
        tokio::time::sleep(Duration::from_millis(300)).await;
        descriptors(before);
        assert!(!keeper.is_finished(), "a probe that fails ends no keeper");
        let rule = plan.rules()[2];
        assert_eq!(sock.ack(&del_rule_request(&rule)).unwrap(), 0);
        let until = tokio::time::Instant::now() + Duration::from_secs(3);
        while read_rules(6000, 6004).unwrap() != plan.rules() {
            assert!(tokio::time::Instant::now() < until, "no rule came back");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        keeper.abort();
    });
    remove(&plan).unwrap();
}

/// CAP_NET_ADMIN in the effective set of this thread.
fn net_admin(on: bool) {
    #[repr(C)]
    struct Header {
        version: u32,
        pid: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Data {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }
    let mut header = Header {
        version: 0x2008_0522,
        pid: 0,
    };
    let mut data = [Data::default(); 2];
    // SAFETY: capget and capset of version 3 take a header and two data.
    unsafe {
        let (h, d) = (std::ptr::from_mut(&mut header), data.as_mut_ptr());
        assert_eq!(libc::syscall(libc::SYS_capget, h, d), 0);
        data[0].effective = match on {
            true => data[0].effective | 1 << 12,
            false => data[0].effective & !(1 << 12),
        };
        assert_eq!(libc::syscall(libc::SYS_capset, h, data.as_ptr()), 0);
    }
}

/// The write of the aggregate route fails: the probe keeps the new set of
/// WANs, and the next round writes it.
fn write_fails() {
    let sock = Socket::open().unwrap();
    bridge(&sock, "t119a", [192, 0, 2, 2]);
    let ib = bridge(&sock, "t119b", [198, 51, 100, 2]);
    netkit::up("lo");
    let plan = plan_at(6000);
    apply(&plan, None).unwrap();
    let b = Some(vec![(ib, Some(Ipv4Addr::new(198, 51, 100, 1)), 1)]);
    runtime().block_on(async {
        let (_listener, mut probe) = watch(&plan);
        net_admin(false);
        let failed = probe.settle(vec![false, true]);
        net_admin(true);
        assert!(failed.is_err(), "{failed:?}");
        assert_eq!(probe.routed_flags(), [false, true]);
        assert_ne!(read_default(200).unwrap(), b);
        assert!(probe.settle(vec![false, true]).unwrap(), "written now");
        assert_eq!(read_default(200).unwrap(), b);
        assert!(!probe.settle(vec![false, true]).unwrap(), "nothing to do");
    });
    remove(&plan).unwrap();
}

/// Run `body` in a namespace of its own, or skip.
fn namespaced(name: &str, body: fn()) {
    if std::env::var_os(INNER).is_none() {
        rerun_in_namespace(module_path!(), name);
    } else if can_make_links() {
        body();
    } else {
        eprintln!("skip: the namespace has no CAP_NET_ADMIN or no bridge link");
    }
}

#[test]
fn route_kernel_device_down_in_a_namespace() {
    namespaced("route_kernel_device_down_in_a_namespace", device_down);
}

#[test]
fn route_kernel_left_rules_in_a_namespace() {
    namespaced("route_kernel_left_rules_in_a_namespace", left_rules);
}

#[test]
fn route_kernel_first_wan_fails_in_a_namespace() {
    namespaced(
        "route_kernel_first_wan_fails_in_a_namespace",
        first_wan_fails,
    );
}

#[test]
fn route_kernel_new_gateway_in_a_namespace() {
    namespaced("route_kernel_new_gateway_in_a_namespace", new_gateway);
}

#[test]
fn route_kernel_no_descriptor_in_a_namespace() {
    namespaced("route_kernel_no_descriptor_in_a_namespace", no_descriptor);
}

#[test]
fn route_kernel_write_fails_in_a_namespace() {
    namespaced("route_kernel_write_fails_in_a_namespace", write_fails);
}

#[test]
fn kernel_target_check() {
    for (target, valid) in [
        ("[::1]:443", false),
        ("[fe80::1%1]:443", false),
        ("127.0.0.1:443", true),
        ("health.invalid:443", true),
    ] {
        let file = format!(
            "kernel:\n  wans:\n    - name: a\n      dev: lo\nhealth:\n  target: '{target}'\n"
        );
        let result = crate::router::parse(&file);
        assert_eq!(result.is_ok(), valid, "{target}");
        if let Err(e) = result {
            assert!(e.to_string().contains(target), "{e}");
        }
    }
}

fn failed_start(file: &str) -> crate::router::life::fail::StartFailure {
    use crate::router::life::start::{start, Options};
    let config = crate::router::parse(file).unwrap();
    runtime()
        .block_on(start(
            &config,
            Options::default(),
            crate::router::control::registry(),
        ))
        .err()
        .expect("the start must fail")
}

#[test]
fn route_kernel_target_lookup() {
    namespaced("route_kernel_target_lookup", || {
        // No DNS server in this namespace. The device does not exist either.
        let e = failed_start("kernel:\n  wans:\n    - name: a\n      dev: absent\nhealth:\n  target: health.invalid:443\n");
        assert_eq!(e.code, 69, "{e}");
        assert!(
            e.detail.contains("health.invalid:443") && e.detail.contains("IPv4"),
            "{e}"
        );
    });
}

#[test]
fn route_kernel_requires_net_admin() {
    namespaced("route_kernel_requires_net_admin", || {
        netkit::up("lo");
        net_admin(false);
        let e = failed_start("kernel:\n  wans:\n    - name: a\n      dev: lo\n");
        assert_eq!(e.code, 69, "{e}");
        assert!(e.detail.contains("CAP_NET_ADMIN"), "{e}");
    });
}

#[test]
fn route_kernel_prefers_a_carrier() {
    namespaced("route_kernel_prefers_a_carrier", || {
        let peer = netkit::Ns::new();
        netkit::veth("t119a", "other", &peer);
        netkit::up("t119a");
        netkit::addr("t119a", Ipv4Addr::new(192, 0, 2, 2), 24);
        netkit::veth("t119b", "backup", &peer);
        netkit::up("t119b");
        peer.run(|| netkit::up("backup"));
        netkit::addr("t119b", Ipv4Addr::new(198, 51, 100, 2), 24);
        let b = ifindex("t119b").unwrap();
        let plan = plan_at(6000);
        apply(&plan, None).unwrap();
        let a = ifindex("t119a").unwrap();
        assert_eq!(read_default(200).unwrap().unwrap()[0].0, b);
        for (carrier, expected) in [(true, a), (false, b)] {
            peer.run(|| {
                if carrier {
                    netkit::up("other")
                } else {
                    netkit::down("other")
                }
            });
            // The kernel gives the new carrier some time later. The keeper looks again too.
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                restore(&plan, &[true, true]).unwrap();
                let now = read_default(200).unwrap().unwrap()[0].0;
                if now == expected || std::time::Instant::now() > end {
                    assert_eq!(now, expected);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(read_default(100).unwrap().is_some());
        }
        remove(&plan).unwrap();
    });
}

#[test]
fn route_kernel_one_owner() {
    namespaced("route_kernel_one_owner", || {
        netkit::up("lo");
        runtime().block_on(async {
            use crate::router::life::start::{start, Options};
            let config = |priority, aggregate| crate::router::parse(&format!(
                "kernel:\n  priority: {priority}\n  table: {aggregate}\n  wans:\n    - name: a\n      dev: lo\n      mark: {aggregate}\n      table: {priority}\n"
            )).unwrap();
            let first = config(6000, 200);
            let next = config(7000, 201);
            let start_one = |file| start(file, Options::default(), crate::router::control::registry());
            let running = start_one(&first).await.unwrap();
            let before = read_rules(6000, 6002).unwrap();
            let e = start_one(&next).await.err().expect("second start passed");
            assert_eq!((e.code, e.reason), (69, "in-use"), "{e}");
            assert_eq!(read_rules(6000, 6002).unwrap(), before);
            assert!(read_default(201).unwrap().is_none());
            running.stop().await;
            start_one(&next).await.unwrap().stop().await;
        });
    });
}

#[test]
fn route_kernel_repairs_during_probe() {
    namespaced("route_kernel_repairs_during_probe", || {
        let sock = Socket::open().unwrap();
        bridge(&sock, "t119a", [192, 0, 2, 2]);
        bridge(&sock, "t119b", [198, 51, 100, 2]);
        let plan = plan_at(6000);
        apply(&plan, None).unwrap();
        runtime().block_on(async {
            let target = "192.0.2.99:80".parse().unwrap();
            let watch = Watch::new(
                plan.clone(),
                target,
                Thresholds {
                    timeout: Duration::from_secs(5),
                    ..Thresholds::default()
                },
            )
            .unwrap();
            let keeper = tokio::spawn(keep::run(plan.clone(), Some(watch)));
            let pause = Duration::from_millis(20);
            tokio::time::timeout(Duration::from_secs(2), async {
                while !std::fs::read_to_string("/proc/net/arp")
                    .unwrap()
                    .contains("192.0.2.99")
                {
                    tokio::time::sleep(pause).await;
                }
            })
            .await
            .expect("the probe did not start");
            let rule = plan.rules()[2];
            assert_eq!(sock.ack(&del_rule_request(&rule)).unwrap(), 0);
            tokio::time::timeout(Duration::from_secs(1), async {
                while !read_rules(rule.priority, rule.priority)
                    .unwrap()
                    .contains(&rule)
                {
                    tokio::time::sleep(pause).await;
                }
            })
            .await
            .expect("the rule did not return during the probe");
            keeper.abort();
        });
        remove(&plan).unwrap();
    });
}
