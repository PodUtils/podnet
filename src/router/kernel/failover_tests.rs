use super::*;
use crate::router::kernel::guard::read_nft;
use crate::router::kernel::tests::{bridge, can_make_links, rerun_in_namespace, INNER};
use crate::router::kernel::{apply, keep, new_route_request, remove, Socket};

#[test]
fn failover_takes_the_first_wan_that_takes_flows() {
    use Mode::{Failover, Weighted};
    let (t, f) = (true, false);
    // (mode, routed, present, the WANs of the aggregate route)
    type Case<'a> = (Mode, &'a [bool], &'a [bool], &'a [usize]);
    let cases: &[Case] = &[
        (Weighted, &[t, t, t], &[t, t, t], &[0, 1, 2]),
        (Failover, &[t, t, t], &[t, t, t], &[0]),
        // the primary is down: the next one
        (Failover, &[f, t, t], &[t, t, t], &[1]),
        (Weighted, &[f, t, t], &[t, t, t], &[1, 2]),
        // the primary's device is absent (warp tun restarting)
        (Failover, &[t, t], &[f, t], &[1]),
        // none takes flows: the first that exists (the link state and the
        // kill switch decide), never a split
        (Failover, &[f, f], &[t, t], &[0]),
        (Weighted, &[f, f], &[t, t], &[0, 1]),
        (Failover, &[f, f], &[f, t], &[1]),
        // no device: no route (the kill switch holds the table)
        (Failover, &[t], &[f], &[]),
    ];
    for (mode, routed, present, want) in cases {
        assert_eq!(
            aggregate_wans(*mode, routed, present),
            want.to_vec(),
            "{mode:?} routed {routed:?} present {present:?}"
        );
    }
}

/// The kernel mode does not use the policy `protect` of the groups (T-866):
/// a WAN takes flows when its probe is not `down`. A primary in `probation`
/// or `cooldown` gets the aggregate route back, also while the second WAN
/// is `up` (GitHub #1005, T-876).
#[test]
fn failover_follows_the_health_steps_not_protect() {
    use crate::network::Health::{Cooldown, Down, Probation, Up};
    // (the health of the primary, the WAN of the aggregate route)
    let cases = [(Up, 0), (Probation, 0), (Cooldown, 0), (Down, 1)];
    for (primary, want) in cases {
        let routed = [primary.takes_flows(), Up.takes_flows()];
        assert_eq!(
            aggregate_wans(Mode::Failover, &routed, &[true, true]),
            vec![want],
            "primary {primary:?}"
        );
    }
}

/// With no `health` section the kernel mode has no probe: the auto probe of
/// a group (T-866) does not cover the WANs. Failover then moves only when
/// the device of a WAN goes (T-876).
#[test]
fn failover_with_no_health_section_gets_no_auto_probe() {
    let text = "kernel:\n  mode: failover\n  wans:\n    - name: a\n      dev: tun0\n    - name: b\n      dev: tun1\n";
    let config = crate::router::parse(text).unwrap();
    assert!(config.health.is_none());
    let (probe, covered) = crate::router::auto::health(&config, &[]);
    assert!(probe.is_none() && covered.is_none());
}

#[test]
fn failover_and_auto_gateway_in_the_file() {
    let text = "kernel:\n  priority: 6000\n  mode: failover\n  wans:\n    - name: warp\n      dev: warp0\n    - name: eth0\n      dev: eth0\n      gateway: auto\n";
    let config = crate::router::parse(text).unwrap();
    let plan = Plan::new(config.kernel.as_ref().unwrap()).unwrap();
    assert_eq!(plan.mode, Mode::Failover);
    assert!(plan.wans[1].auto_gateway && plan.wans[1].gateway.is_none());
    assert!(!plan.wans[0].auto_gateway);
    assert!(plan.nft(), "the chains of the flows need the table");
    let routes = plan.routes();
    assert_eq!(routes[2].0, 200);
    assert_eq!(
        routes[2].1.len(),
        1,
        "failover starts on the first WAN alone"
    );
    assert_eq!(routes[2].1[0].dev, "warp0");
    // the default stays weighted
    let plain =
        "kernel:\n  wans:\n    - name: a\n      dev: tun0\n    - name: b\n      dev: tun1\n";
    let plan = Plan::new(
        crate::router::parse(plain)
            .unwrap()
            .kernel
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(plan.mode, Mode::Weighted);
    assert_eq!(plan.routes()[2].1.len(), 2);
    let err =
        crate::router::parse("kernel:\n  mode: random\n  wans:\n    - name: a\n      dev: tun0\n")
            .unwrap_err();
    let text = format!("{err:#}");
    assert!(text.contains("mode") || text.contains("random"), "{text}");
    let err = crate::router::parse(
        "kernel:\n  wans:\n    - name: a\n      dev: tun0\n      gateway: autox\n",
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("gateway"), "{err:#}");
}

#[test]
fn carrier_mark_rule_comes_before_the_aggregate() {
    use crate::router::kernel::{Rule, Select};
    let text = "kernel:\n  priority: 6000\n  carrier_mark: 51\n  wans:\n    - name: warp\n      dev: warp0\n";
    let plan = Plan::new(crate::router::parse(text).unwrap().kernel.as_ref().unwrap()).unwrap();
    assert_eq!(plan.carrier_mark, Some(51));
    let rules = plan.rules();
    assert_eq!(
        rules[2..],
        [
            Rule {
                priority: 6002,
                select: Select::Mark(51),
                table: MAIN
            },
            Rule {
                priority: 6003,
                select: Select::Any,
                table: 200
            },
        ]
    );
    assert_eq!(plan.last_priority(), 6003);
    // the mark of a WAN, and 0, are refused
    for bad in ["carrier_mark: 1", "carrier_mark: 0"] {
        let text = format!("kernel:\n  {bad}\n  wans:\n    - name: warp\n      dev: warp0\n");
        let config = crate::router::parse(&text);
        let err = match config {
            Ok(c) => Plan::new(c.kernel.as_ref().unwrap()).unwrap_err(),
            Err(e) => e,
        };
        assert!(
            format!("{err:#}").contains("carrier_mark"),
            "{bad}: {err:#}"
        );
    }
    // with no carrier mark, the plan is as before
    let text = "kernel:\n  priority: 6000\n  wans:\n    - name: warp\n      dev: warp0\n";
    let plan = Plan::new(crate::router::parse(text).unwrap().kernel.as_ref().unwrap()).unwrap();
    assert_eq!(plan.last_priority(), 6002);
}

const SAVE: &[&str] = &[
    "meta",
    "cmp",
    "meta",
    "cmp",
    "ct",
    "bitwise",
    "cmp",
    "immediate",
    "ct",
];
const RESTORE: &[&str] = &["meta", "cmp", "ct", "cmp", "immediate", "meta"];

fn in_namespace() {
    let sock = Socket::open().unwrap();
    let ia = bridge(&sock, "t119a", [192, 0, 2, 2]);
    let ib = bridge(&sock, "t119b", [198, 51, 100, 2]);
    let (ga, gb) = (Ipv4Addr::new(192, 0, 2, 1), Ipv4Addr::new(198, 51, 100, 1));
    // the lease of t119b: the default route of the main table
    assert_eq!(
        sock.ack(&new_route_request(MAIN, &[(ib, Some(gb), 1)]))
            .unwrap(),
        0
    );
    let text = "kernel:\n  priority: 6000\n  mode: failover\n  wans:\n    - name: a\n      dev: t119a\n      gateway: 192.0.2.1\n    - name: b\n      dev: t119b\n      gateway: auto\n";
    let config = crate::router::parse(text).unwrap();
    let plan = Plan::new(config.kernel.as_ref().unwrap()).unwrap();
    apply(&plan, None).unwrap();
    assert_eq!(
        read_default(101).unwrap(),
        Some(vec![(ib, Some(gb), 1)]),
        "gateway auto"
    );
    assert_eq!(
        read_default(200).unwrap(),
        Some(vec![(ia, Some(ga), 1)]),
        "the primary alone"
    );
    // the probe takes the primary out: the aggregate holds the second WAN alone
    keep::restore(&plan, &[false, true]).unwrap();
    assert_eq!(read_default(200).unwrap(), Some(vec![(ib, Some(gb), 1)]));
    // and back
    keep::restore(&plan, &[true, true]).unwrap();
    assert_eq!(read_default(200).unwrap(), Some(vec![(ia, Some(ga), 1)]));
    // the chains of the flows, after the masquerade and the MSS clamp
    let rules = read_nft().unwrap();
    let chain = |name: &str| -> Vec<(Vec<String>, Option<String>)> {
        rules
            .iter()
            .filter(|r| r.chain == name)
            .map(|r| (r.exprs.clone(), r.dev.clone()))
            .collect()
    };
    let owned = |e: &[&str]| e.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        chain("sticky_save"),
        vec![
            (owned(SAVE), Some("t119a".to_string())),
            (owned(SAVE), Some("t119b".to_string()))
        ]
    );
    for name in ["sticky_in", "sticky_out"] {
        assert_eq!(
            chain(name),
            vec![(owned(RESTORE), None), (owned(RESTORE), None)],
            "{name}"
        );
    }
    assert_eq!(chain("nat").len(), 2);
    // gateway auto with no such route: the error names it
    assert_eq!(
        sock.ack(&crate::router::kernel::del_route_request(MAIN))
            .unwrap(),
        0
    );
    let err = wan_hop(&plan.wans[1]).unwrap().unwrap_err();
    assert!(format!("{err:#}").contains("gateway auto"), "{err:#}");
    remove(&plan).unwrap();
    assert_eq!(read_nft().unwrap(), vec![], "remove deletes the chains");
}

/// GitHub #1005 ask 4, the Prove: failover routes, `gateway: auto` and the
/// chains of the flows, in `unshare -rn`.
#[test]
fn route_kernel_failover_in_a_namespace() {
    if std::env::var_os(INNER).is_some() {
        if !can_make_links() {
            eprintln!("skip: the namespace has no CAP_NET_ADMIN or no bridge link");
            return;
        }
        in_namespace();
        return;
    }
    rerun_in_namespace(module_path!(), "route_kernel_failover_in_a_namespace");
}
