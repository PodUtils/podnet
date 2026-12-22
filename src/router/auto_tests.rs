use super::*;

fn file(groups: &str, extra: &str) -> String {
    format!(
        "networks:\n  a: direct\n  b: direct\n{groups}{extra}doors:\n  - listen: unix:/tmp/r.sock\n    via: a\n"
    )
}

fn group_policy(router: &Router, name: &str) -> Policy {
    router
        .groups
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, g)| g.policy())
        .unwrap()
}

/// T-866: a group of two destination members or more takes `protect` and
/// the auto probe when the file names no policy and no `health`; a policy
/// or a `health` section of the file goes first; one member keeps the
/// default; `probe: off` turns the auto probe off.
#[test]
fn a_group_of_two_members_balances_and_probes_by_default() {
    let two = "groups:\n  both: a*1, b*1\n  one: a*1\n";
    let router = Router::plan(&parse(&file(two, "")).unwrap()).unwrap();
    assert_eq!(group_policy(&router, "both"), Policy::Protect);
    assert_eq!(group_policy(&router, "one"), Policy::default());
    let (target, thresholds) = router.health.clone().expect("the auto probe");
    assert_eq!(target.to_string(), auto::AUTO_TARGET);
    assert_eq!(thresholds, Thresholds::auto());
    thresholds.check().unwrap();
    // The auto probe covers the group of two members only.
    let covered = router.probed.clone().expect("the groups of the auto probe");
    assert_eq!(covered.into_iter().collect::<Vec<_>>(), ["both"]);

    let named = Router::plan(&parse(&file(two, "policies:\n  both: rr\n")).unwrap()).unwrap();
    assert_eq!(group_policy(&named, "both"), Policy::parse("rr").unwrap());
    let given = file(two, "health:\n  target: 192.0.2.1:443\n  interval: 7\n");
    let given = Router::plan(&parse(&given).unwrap()).unwrap();
    assert_eq!(
        given.health.as_ref().unwrap().1.interval,
        std::time::Duration::from_secs(7)
    );
    assert!(given.probed.is_none(), "a health section probes each group");
    let off = Router::plan(&parse(&file(two, "probe: off\n")).unwrap()).unwrap();
    assert!(off.health.is_none());
    let single = Router::plan(&parse(&file("groups:\n  one: a*1\n", "")).unwrap()).unwrap();
    assert!(single.health.is_none(), "no group of two members: no probe");
    let err = format!("{:#}", parse(&file(two, "probe: sometimes\n")).unwrap_err());
    assert!(err.contains("probe"), "{err}");
}
