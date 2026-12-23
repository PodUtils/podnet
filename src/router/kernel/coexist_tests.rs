use super::*;
use crate::router::kernel::tests::{rerun_in_namespace, section, wan, INNER};
use crate::router::kernel::{
    apply, attr_u32, message, read_rules, remove, Plan, FR_ACT_TO_TBL, NLM_F_ACK, NLM_F_CREATE,
    NLM_F_EXCL, RTM_NEWRULE,
};

/// The body of a rule of tailscaled: `fwmark 0x80000/0xff0000 lookup TABLE`,
/// or `lookup 52` with no mark.
fn ts_rule_body(family: u8, priority: u32, table: u32, marked: bool) -> Vec<u8> {
    let mut b = vec![family, 0, 0, 0, 0, 0, 0, FR_ACT_TO_TBL, 0, 0, 0, 0];
    attr_u32(&mut b, FRA_PRIORITY, priority);
    attr_u32(&mut b, FRA_TABLE, table);
    if marked {
        attr_u32(&mut b, FRA_FWMARK, TAILSCALE_MARK);
        attr_u32(&mut b, FRA_FWMASK, TAILSCALE_MASK);
    }
    b
}

fn rule(priority: u32, mark: Option<u32>, mask: Option<u32>, table: u32) -> KernelRule {
    KernelRule {
        family: libc::AF_INET as u8,
        priority,
        mark,
        mask,
        table,
    }
}

#[test]
fn coexist_reads_the_rules_of_tailscale_by_mark_or_table() {
    let marked = parse_rule(&ts_rule_body(2, 5210, 254, true)).unwrap();
    assert_eq!(
        marked,
        rule(5210, Some(TAILSCALE_MARK), Some(TAILSCALE_MASK), 254)
    );
    assert!(marked.is_tailscale());
    let peers = parse_rule(&ts_rule_body(10, 5270, 52, false)).unwrap();
    assert_eq!(peers.family, 10);
    assert!(peers.is_tailscale(), "lookup 52");
    // podnet's own mark rule (mask 0xffffffff) and another mark are not Tailscale's.
    assert!(!rule(1001, Some(1), Some(u32::MAX), 100).is_tailscale());
    assert!(!rule(900, Some(TAILSCALE_MARK), Some(u32::MAX), 254).is_tailscale());
    assert_eq!(parse_rule(&[0; 8]), None, "a short body");
}

#[test]
fn coexist_default_priority_goes_after_tailscale() {
    let ts = |p: &[u32], installed: bool| Tailscale {
        priorities: p.to_vec(),
        installed,
    };
    // (Tailscale, WANs, the default priority)
    let cases = [
        (ts(&[], false), 1, DEFAULT_PRIORITY),
        (ts(&[], true), 1, AFTER_TAILSCALE),
        (ts(&[5210, 5230, 5250, 5270], false), 1, 6000),
        (ts(&[5210, 5270], true), 2, 6000),
        (ts(&[6000], false), 1, 7000),
        (ts(&[999], false), 1, 1000),
        // no room below `lookup main`: the old default
        (ts(&[32000], false), 1, DEFAULT_PRIORITY),
        (ts(&[31500], false), 64, 32000),
        (ts(&[32699], false), 1, DEFAULT_PRIORITY),
    ];
    for (t, wans, want) in cases {
        assert_eq!(default_priority(&t, wans), want, "{t:?} with {wans} WANs");
        // the default never fails the check of the plan
        let mut k = section(
            (0..wans)
                .map(|i| wan(&format!("w{i}"), &format!("t{i}")))
                .collect(),
        );
        k.priority = Some(default_priority(&t, wans));
        Plan::new(&k).unwrap();
    }
    // the rule of the carrier mark takes one place more
    let mut k = section(
        (0..763)
            .map(|i| wan(&format!("w{i}"), &format!("t{i}")))
            .collect(),
    );
    let t = ts(&[31500], false);
    assert_eq!(with_priority(&k, &t).0.priority, Some(32000));
    k.carrier_mark = Some(5151);
    assert_eq!(with_priority(&k, &t).0.priority, Some(DEFAULT_PRIORITY));
    let rules = [
        rule(5270, None, None, 52),
        rule(5210, Some(TAILSCALE_MARK), Some(TAILSCALE_MASK), 254),
        rule(5210, Some(TAILSCALE_MARK), Some(TAILSCALE_MASK), 254),
        rule(32766, None, None, 254),
    ];
    let found = Tailscale::of(&rules, false);
    assert_eq!(found.priorities, vec![5210, 5270], "sorted, no copy");
    assert_eq!(found.range().as_deref(), Some("5210-5270"));
    assert!(found.present());
    assert!(!Tailscale::default().present());
}

#[test]
fn coexist_warns_when_the_rules_come_before_tailscale() {
    let ts = Tailscale {
        priorities: vec![5210, 5270],
        installed: true,
    };
    let warn = order_warning(1000, &ts).expect("1000 is before 5210");
    assert!(
        warn.contains("5210-5270") && warn.contains("6000"),
        "{warn}"
    );
    assert!(
        order_warning(5270, &ts).is_some(),
        "the same priority as a rule of Tailscale"
    );
    assert_eq!(order_warning(6000, &ts), None);
    assert_eq!(order_warning(1000, &Tailscale::default()), None);
}

#[test]
fn coexist_gives_a_section_its_priority_and_the_line_of_the_start() {
    let ts = |p: &[u32], installed: bool| Tailscale {
        priorities: p.to_vec(),
        installed,
    };
    // (the priority of the file, Tailscale, the priority, the line holds)
    let cases = [
        (Some(1000), ts(&[5210, 5270], true), 1000, None),
        (None, ts(&[], false), 1000, None),
        (
            None,
            ts(&[], true),
            6000,
            Some("host: the kernel rules start at 6000, after"),
        ),
        (
            None,
            ts(&[5210, 5270], false),
            6000,
            Some("(rules 5210-5270): the kernel rules start at 6000, after"),
        ),
        (None, ts(&[32000], false), 1000, Some("no room")),
    ];
    for (given, t, want, line) in cases {
        let mut k = section(vec![wan("a", "t0")]);
        k.priority = given;
        let (placed, said) = with_priority(&k, &t);
        assert_eq!(placed.priority, Some(want), "{given:?} {t:?}");
        match line {
            None => assert_eq!(said, None, "{given:?} {t:?}"),
            Some(words) => assert!(said.as_deref().unwrap_or("").contains(words), "{said:?}"),
        }
    }
}

/// In a namespace: the rules of tailscaled in both families, then the plan
/// with no `kernel.priority` goes after them.
fn in_namespace() {
    let sock = Socket::open().unwrap();
    for family in [libc::AF_INET as u8, libc::AF_INET6 as u8] {
        for (p, table, marked) in [(5210, 254, true), (5230, 253, true), (5270, 52, false)] {
            let msg = message(
                RTM_NEWRULE,
                NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL,
                ts_rule_body(family, p, table, marked),
            );
            assert_eq!(sock.ack(&msg).unwrap(), 0, "rule {p} of family {family}");
        }
    }
    let rules = read_all_rules().unwrap();
    assert!(rules
        .iter()
        .any(|r| r.family == libc::AF_INET6 as u8 && r.is_tailscale()));
    let ts = Tailscale::of(&rules, false);
    assert_eq!(ts.priorities, vec![5210, 5230, 5270]);
    crate::router::kernel::tests::bridge(&sock, "t119a", [192, 0, 2, 2]);
    let mut k = section(vec![wan("a", "t119a")]);
    k.priority = Some(default_priority(&ts, 1));
    let plan = Plan::new(&k).unwrap();
    apply(&plan, None).unwrap();
    let ours = read_rules(1, 32765).unwrap();
    let ours: Vec<u32> = ours
        .iter()
        .filter(|r| r.table == 100 || r.table == 200 || r.priority == 6000)
        .map(|r| r.priority)
        .collect();
    assert_eq!(ours, vec![6000, 6001, 6002], "after 5270");
    assert_eq!(order_warning(plan.priority, &ts), None);
    remove(&plan).unwrap();
}

/// GitHub #1005 ask 2, the Prove: the default priority of the kernel mode
/// beside the rules of tailscaled, in `unshare -rn`.
#[test]
fn route_kernel_goes_after_tailscale_in_a_namespace() {
    if std::env::var_os(INNER).is_some() {
        if !crate::router::kernel::tests::can_make_links() {
            eprintln!("skip: the namespace has no CAP_NET_ADMIN or no bridge link");
            return;
        }
        in_namespace();
        return;
    }
    rerun_in_namespace(
        module_path!(),
        "route_kernel_goes_after_tailscale_in_a_namespace",
    );
}

/// T-920: only a rule of the exact shape counts as podnet's. Each row
/// changes the message of one rule.
#[test]
fn a_rule_of_another_shape_is_not_podnets() {
    use crate::router::kernel::{attr, read::found, rule_body, Rule, Select};
    let mark = Rule {
        priority: 1001,
        select: Select::Mark(1),
        table: 100,
    };
    let any = Rule {
        select: Select::Any,
        ..mark
    };
    let suppress = Rule {
        select: Select::SuppressDefault,
        ..mark
    };
    for rule in [mark, any, suppress] {
        let mut body = rule_body(&rule);
        // What the kernel adds to its answer.
        if rule.select != Select::SuppressDefault {
            attr_u32(&mut body, 14, u32::MAX);
        }
        attr(&mut body, 21, &[0]);
        assert_eq!(found(&body).unwrap().own, Some(rule));
    }
    type Change = fn(&mut Vec<u8>);
    let changes: [(&str, Change); 13] = [
        ("a mask", |b| {
            let last = b.len() - 4;
            b[last..].copy_from_slice(&0xffu32.to_ne_bytes());
        }),
        ("a destination", |b| b[1] = 24),
        ("a source", |b| b[2] = 24),
        ("a tos", |b| b[3] = 16),
        ("the action unreachable", |b| b[7] = 7),
        ("an inversion", |b| {
            b[8..12].copy_from_slice(&2u32.to_ne_bytes())
        }),
        ("an input device", |b| attr(b, 3, b"eth0\0")),
        ("an output device", |b| attr(b, 17, b"eth0\0")),
        ("a user range", |b| attr(b, 20, &[0; 8])),
        ("a port", |b| attr(b, 24, &[0; 4])),
        ("the protocol boot", |b| attr(b, 21, &[3])),
        ("a suppressed length", |b| attr_u32(b, 14, 5)),
        ("a suppressed length 0 and a mark", |b| attr_u32(b, 14, 0)),
    ];
    for (name, change) in changes {
        let mut body = rule_body(&mark);
        change(&mut body);
        let rule = found(&body).unwrap();
        assert_eq!((rule.priority, rule.table), (1001, 100), "{name}");
        assert_eq!(rule.own, None, "{name}");
    }
}

/// T-920: the blocks that a start can delete.
#[test]
fn a_left_block_is_whole_and_exact() {
    use crate::router::kernel::Found;
    let at = |first: u32| {
        let text = format!(
            "kernel:\n  priority: {first}\n  carrier_mark: 51\n  wans:\n    - name: a\n      dev: tun0\n    - name: b\n      dev: tun1\n"
        );
        let config = crate::router::parse(&text).unwrap();
        Plan::new(config.kernel.as_ref().unwrap()).unwrap()
    };
    let rules = |first: u32| -> Vec<Found> {
        let own = |rule: crate::router::kernel::Rule| Found {
            priority: rule.priority,
            table: rule.table,
            own: Some(rule),
        };
        at(first).rules().into_iter().map(own).collect()
    };
    let other = |priority, table| Found {
        priority,
        table,
        own: None,
    };
    let plan = at(6000);
    let firsts = |have: &[Found]| -> Vec<u32> {
        let blocks = blocks(&plan, have);
        assert!(blocks.iter().all(|b| b.len() == plan.rules().len()));
        blocks.iter().map(|b| b[0].priority).collect()
    };
    let join = |parts: &[Vec<Found>]| parts.concat();
    for (name, have, want) in [
        ("the plan alone", rules(6000), vec![]),
        ("one", join(&[rules(1000), rules(6000)]), vec![1000]),
        (
            "two",
            join(&[rules(1000), rules(2000), rules(6000)]),
            vec![1000, 2000],
        ),
        ("overlap", join(&[rules(5998), rules(6000)]), vec![5998]),
        (
            "overlap of the end",
            join(&[rules(6000), rules(6003)]),
            vec![6003],
        ),
        (
            "a rule of another table beside it",
            join(&[rules(1000), vec![other(1004, 52)]]),
            vec![1000],
        ),
        (
            "a rule that a delete could take",
            join(&[rules(1000), vec![other(1004, 200)]]),
            vec![],
        ),
    ] {
        assert_eq!(firsts(&have), want, "{name}");
    }
    // Four of the five rules, and a rule with another shape in its place.
    for i in 0..5 {
        let mut have = rules(1000);
        let gone = have.remove(i);
        assert_eq!(firsts(&have), [0u32; 0], "no rule {}", gone.priority);
        have.push(other(gone.priority, gone.table));
        assert_eq!(firsts(&have), [0u32; 0], "another rule {}", gone.priority);
    }
}
