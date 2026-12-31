use super::*;
use crate::router::kernel::tests::{
    bridge, can_make_links, link_request, rerun_in_namespace, section, wan, INNER,
};
use crate::router::kernel::{
    apply, del_route_request, del_rule_request, guard, read_default, read_rules, remove, Rule,
    Select,
};

fn plan_at(priority: u32) -> Plan {
    let mut k = section(vec![wan("a", "t119a")]);
    k.priority = Some(priority);
    Plan::new(&k).unwrap()
}

#[test]
fn keep_reads_the_deletions_that_touch_the_plan() {
    let plan = plan_at(6000);
    let rule = |priority, table| Rule {
        priority,
        select: Select::Any,
        table,
    };
    // (the batch, the changes)
    let cases: Vec<(Vec<u8>, Vec<Change>)> = vec![
        (del_rule_request(&rule(6000, 254)), vec![Change::Rule(6000)]),
        (del_rule_request(&rule(6002, 200)), vec![Change::Rule(6002)]),
        // Tailscale's rule, and a rule after the plan: not the plan's
        (del_rule_request(&rule(5270, 52)), vec![]),
        (del_rule_request(&rule(6003, 200)), vec![]),
        (del_route_request(200), vec![Change::Route(200)]),
        (del_route_request(100), vec![Change::Route(100)]),
        (del_route_request(52), vec![]),
        // a new rule is no loss
        (
            crate::router::kernel::new_rule_request(&rule(6000, 254)),
            vec![],
        ),
    ];
    for (batch, want) in cases {
        assert_eq!(changes(&plan, &batch), want);
    }
    // Two messages in one batch.
    let mut two = del_rule_request(&rule(6001, 100));
    two.extend(del_route_request(200));
    assert_eq!(
        changes(&plan, &two),
        vec![Change::Rule(6001), Change::Route(200)]
    );
    // An IPv6 rule of the same priority is not the plan's (the plan is IPv4).
    let mut v6 = del_rule_request(&rule(6000, 254));
    v6[16] = libc::AF_INET6 as u8;
    assert_eq!(changes(&plan, &v6), vec![]);
    // A WAN device that comes or goes (finding 4); another device is not the plan's.
    assert_eq!(
        changes(&plan, &link_request("t119a")),
        vec![Change::Link("t119a".into())]
    );
    assert_eq!(
        changes(&plan, &del_link_request(7, "t119a")),
        vec![Change::Link("t119a".into())]
    );
    assert_eq!(changes(&plan, &link_request("eth0")), vec![]);
    let words = reason(&[
        Change::Rule(6002),
        Change::Rule(6000),
        Change::Route(200),
        Change::Link("warp0".into()),
        Change::Lost,
    ]);
    assert_eq!(
        words,
        "rules 6000 6002 deleted, routes of tables 200 deleted, the WAN device warp0 changed, netlink messages lost"
    );
}

/// `RTM_DELLINK` of the device `index` (and its name, as the kernel's
/// message has it).
fn del_link_request(index: u32, name: &str) -> Vec<u8> {
    let mut b = vec![0u8; 16];
    b[4..8].copy_from_slice(&index.to_ne_bytes());
    crate::router::kernel::attr(&mut b, 3, format!("{name}\0").as_bytes());
    crate::router::kernel::message(RTM_DELLINK, crate::router::kernel::NLM_F_ACK, b)
}

/// The deletions of systemd-networkd at its start, as one batch: each rule
/// and each route of the plan, then the keeper.
fn in_namespace() {
    let sock = Socket::open().unwrap();
    let ia = bridge(&sock, "t119a", [192, 0, 2, 2]);
    let plan = plan_at(6000);
    apply(&plan, None).unwrap();
    assert_eq!(
        restore(&plan, &[true]).unwrap(),
        Vec::<String>::new(),
        "nothing to do"
    );

    let monitor = Monitor::open().unwrap();
    for rule in plan.rules() {
        assert_eq!(sock.ack(&del_rule_request(&rule)).unwrap(), 0);
    }
    assert_eq!(sock.ack(&del_route_request(100)).unwrap(), 0);
    assert_eq!(sock.ack(&del_route_request(200)).unwrap(), 0);
    assert_eq!(sock.ack(&guard::del_unreachable_request(200)).unwrap(), 0);
    let mut seen = Vec::new();
    while seen.len() < 5 {
        seen.extend(monitor.next(&plan));
    }
    assert!(
        seen.contains(&Change::Rule(6000)) && seen.contains(&Change::Route(200)),
        "{seen:?}"
    );
    assert_eq!(read_rules(6000, 6002).unwrap(), vec![]);

    let done = restore(&plan, &[true]).unwrap();
    assert_eq!(
        done,
        vec![
            "kill switch",
            "rule 6000",
            "rule 6001",
            "rule 6002",
            "table 100",
            "table 200"
        ]
    );
    assert_eq!(read_rules(6000, 6002).unwrap(), plan.rules());
    assert_eq!(read_default(100).unwrap(), Some(vec![(ia, None, 1)]));
    assert_eq!(read_default(200).unwrap(), Some(vec![(ia, None, 1)]));
    assert!(guard::read_unreachable(200).unwrap());
    assert_eq!(
        restore(&plan, &[true]).unwrap(),
        Vec::<String>::new(),
        "a no-op"
    );

    // The keeper's loop does it alone: a rule goes, and comes back.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let keeper = tokio::spawn(run(plan.clone(), None));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let rule = plan.rules()[2];
        assert_eq!(sock.ack(&del_rule_request(&rule)).unwrap(), 0);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while read_rules(6000, 6002).unwrap() != plan.rules() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the rule did not come back"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        // Finding 4: the WAN device is made again (a restart of `warp tun`):
        // the kernel drops the routes of the old one, and the keeper writes
        // them for the new ifindex. While it is absent, nothing fails.
        assert_eq!(sock.ack(&del_link_request(ia, "t119a")).unwrap(), 0);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(read_default(100).unwrap(), None, "the kernel dropped it");
        assert!(!keeper.is_finished(), "an absent device is no fault");
        let ib = bridge(&sock, "t119a", [192, 0, 2, 2]);
        assert_ne!(ib, ia, "a new ifindex");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while read_default(100).unwrap() != Some(vec![(ib, None, 1)])
            || read_default(200).unwrap() != Some(vec![(ib, None, 1)])
        {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the routes of the new device did not come"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        keeper.abort();
    });
    remove(&plan).unwrap();
}

/// GitHub #1005 findings 3 and 4, the Prove: the keeper writes the plan
/// again after a deletion of each rule and route, and after the WAN device
/// is made again, in `unshare -rn`.
#[test]
fn route_kernel_keeper_restores_deleted_rules_in_a_namespace() {
    if std::env::var_os(INNER).is_some() {
        if !can_make_links() {
            eprintln!("skip: the namespace has no CAP_NET_ADMIN or no bridge link");
            return;
        }
        in_namespace();
        return;
    }
    rerun_in_namespace(
        module_path!(),
        "route_kernel_keeper_restores_deleted_rules_in_a_namespace",
    );
}

#[test]
fn keeper_reads_wan_address_changes() {
    let mut plan = plan_at(6000);
    plan.wans[0].dev = "lo".into();
    let index = crate::router::kernel::ifindex("lo").unwrap();
    for (kind, family, dev, matches) in [
        (libc::RTM_NEWADDR, AF_INET, index, true),
        (libc::RTM_DELADDR, AF_INET, index, true),
        (libc::RTM_DELADDR, AF_INET, 0, false),
        (libc::RTM_NEWADDR, libc::AF_INET6 as u8, index, false),
    ] {
        let mut body = vec![family, 24, 0, 0];
        body.extend(dev.to_ne_bytes());
        let batch = crate::router::kernel::message(kind, 0, body);
        let want: Vec<_> = matches
            .then(|| Change::Link("lo".into()))
            .into_iter()
            .collect();
        assert_eq!(changes(&plan, &batch), want);
    }
}
