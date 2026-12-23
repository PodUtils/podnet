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
    let err = failover::wan_hop(&plan.wans[0]).unwrap_err();
    assert!(format!("{err:#}").contains("t119a is down"), "{err:#}");
    assert!(restore(&plan, &both)
        .unwrap()
        .contains(&"table 200".to_string()));
    assert_eq!(read_default(200).unwrap(), b, "the second WAN");
    assert_eq!(read_default(100).unwrap(), None, "its table waits");

    // The probe of a device that is down fails, also when the target
    // answers by another way (here: an address of this host).
    let listener = std::net::TcpListener::bind("198.51.100.2:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let target = SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 2), port);
    let thresholds = Thresholds {
        interval: Duration::from_millis(10),
        timeout: Duration::from_millis(500),
        down_after: 2,
        ..Thresholds::default()
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let mut watch = Watch::new(plan.clone(), target, thresholds).unwrap();
        for _ in 0..5 {
            watch.round(tokio::time::Instant::now()).await.unwrap();
        }
        let health = watch.health();
        assert_eq!(health[0].1, Health::Down, "{health:?}");
        assert_eq!(health[1].1, Health::Up, "{health:?}");
        assert_eq!(watch.routed(), ["b"], "the line names the holder");
    });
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
    let killed = plan_at(1000);
    apply(&killed, None).unwrap();
    let plan = plan_at(6000);
    apply(&plan, None).unwrap();
    let left = coexist::remove_left_rules(&plan).unwrap();
    assert_eq!(left, [1000, 1001, 1002, 1003, 1004]);
    let mut want = vec![other];
    want.extend(plan.rules());
    assert_eq!(read_rules(1, 32765).unwrap(), want);
    assert!(coexist::remove_left_rules(&plan).unwrap().is_empty());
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
