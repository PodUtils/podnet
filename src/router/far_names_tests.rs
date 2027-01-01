use super::super::*;

/// A router of `networks` with one door and one guest, and the networks of each
/// whose far end resolves.
fn far(networks: &str, rules: &str, door: &str, guest: &str) -> [Vec<String>; 2] {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rules");
    std::fs::write(&path, rules).unwrap();
    let text = format!(
        "{networks}doors:\n  - listen: unix:/unused\n    rules: {path}\n{door}guests:\n  - wire: unix:/g\n    net: 10.66.0.0/24\n{guest}",
        path = path.display()
    );
    let text = text.replace("RULES", &path.display().to_string());
    let router = Router::plan(&parse(&text).unwrap()).unwrap();
    let status = router.status();
    let found = [
        router.far_names_of_door(&router.doors[0]),
        router.far_names_of_guest(&router.guests[0]),
    ];
    // The status has the same.
    for (row, found) in [&status["doors"][0], &status["guests"][0]]
        .iter()
        .zip(&found)
    {
        assert_eq!(row["far_names"], serde_json::json!(found), "{text}");
    }
    found
}

type Ways = &'static [&'static str];

#[test]
fn each_way_that_resolves_at_its_far_end_is_named() {
    const NETS: &str = "networks:\n  out: http://192.0.2.1:8080\n  near: direct\n  five: socks5://192.0.2.1:1080\n  fiveh: socks5h://192.0.2.1:1080\n  other: http://192.0.2.2:8080\nresolvers:\n  other: 192.0.2.53:53\noptional:\n  five: fiveh\ngroups:\n  g: near, out\n";
    const REJECT: &str = "cidr:10.0.0.0/8=reject\n";
    // The rules, the keys of the door and of the guest, and the networks of each.
    let rows: [(&str, &str, &str, Ways, Ways); 11] = [
        (
            REJECT,
            "via: out",
            "via: out\n    dns: fake",
            &["out"],
            &["out"],
        ),
        (REJECT, "via: near", "via: near\n    dns: fake", &[], &[]),
        // The fallback of an optional network, and the members of a group.
        (
            REJECT,
            "via: five",
            "via: five\n    dns: fake",
            &["fiveh"],
            &["fiveh"],
        ),
        (
            REJECT,
            "via: g",
            "via: g\n    dns: fake",
            &["out"],
            &["out"],
        ),
        // podnet asks the resolver of the entry itself.
        (REJECT, "via: other", "via: other\n    dns: fake", &[], &[]),
        // The way of a rule.
        (
            "cidr:10.0.0.0/8=reject\ndomain:x.test=fiveh\n",
            "via: near",
            "via: near\n    dns: fake\n    rules: RULES",
            &["fiveh"],
            &["fiveh"],
        ),
        (
            "tcp:10.1.2.3:22=reject\n",
            "via: out",
            "via: out\n    dns: fake",
            &["out"],
            &["out"],
        ),
        // A door with no refusal of an address has nothing that could fail to hold.
        (
            "cidr:10.0.0.0/8=near\ndomain:x.test=reject\n",
            "via: out",
            "via: out\n    dns: fake",
            &[],
            &["out"],
        ),
        // The guest gives no name, or only the names of its list.
        (REJECT, "via: out", "via: out\n    dns: off", &["out"], &[]),
        (
            REJECT,
            "via: out",
            "via: out\n    allow_domains:\n      - a.test:443",
            &["out"],
            &[],
        ),
        (
            REJECT,
            "via: out",
            "via: near\n    dns: fake\n    tailscale: out",
            &["out"],
            &["out"],
        ),
    ];
    for (rules, door, guest, door_far, guest_far) in rows {
        let found = far(
            NETS,
            rules,
            &format!("    {door}\n"),
            &format!("    {guest}\n"),
        );
        assert_eq!(found[0], door_far, "{rules:?} {door}");
        assert_eq!(found[1], guest_far, "{rules:?} {guest}");
    }
}
