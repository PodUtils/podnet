//! The licenses that a release may ship: `deny.toml` (`cargo deny`, on each
//! push) and `about.toml` (the job `notes` of `release.yml`) accept the same
//! list. A license that only one of them accepts passes `deny` and stops the
//! release at the notes (T-745).

use std::path::Path;

/// The quoted items of the list that starts at the line `KEY = [`.
fn list(file: &str, key: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    let start = format!("{key} = [");
    let mut lines = text.lines().skip_while(|line| line.trim() != start);
    assert!(lines.next().is_some(), "{file}: no line `{start}`");
    let mut items: Vec<String> = lines
        .take_while(|line| line.trim() != "]")
        .filter_map(|line| {
            line.trim()
                .strip_prefix('"')?
                .split('"')
                .next()
                .map(str::to_owned)
        })
        .collect();
    items.sort();
    items
}

#[test]
fn deny_and_about_accept_the_same_licenses() {
    let deny = list("deny.toml", "allow");
    let about = list("about.toml", "accepted");
    assert!(!deny.is_empty(), "deny.toml: the list `allow` is empty");
    assert_eq!(
        deny, about,
        "deny.toml `allow` and about.toml `accepted` differ"
    );
}
