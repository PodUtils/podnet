//! The keys of a JSON input of the egress policy (T-714, GitHub #850).
//!
//! A misspelled key (`defualt`, `famly`, `upd`) must not change the input
//! with no word. serde drops a key that it does not know, so the check
//! reads the document as a [`serde_json::Value`] first. An unknown key at
//! any level is an error that names the path of the key and the known keys
//! of its object. The caller maps the error to exit 78.

use serde_json::Value;

/// The known keys of a policy document.
pub(crate) const POLICY_KEYS: &[&str] = &["default", "rules"];
/// The known keys of one rule of a policy.
pub(crate) const RULE_KEYS: &[&str] = &["name", "host", "port", "family", "action"];

/// The path of `key` in the object at `at`: `rules[0].famly`.
fn path_of(at: &str, key: &str) -> String {
    if at.is_empty() {
        key.to_string()
    } else {
        format!("{at}.{key}")
    }
}

/// Refuse a key of the object `value` that is not in `known`. A value that
/// is not an object passes: the typed parse names that fault.
pub(crate) fn known_keys(value: &Value, at: &str, known: &[&str]) -> anyhow::Result<()> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    if let Some(key) = object.keys().find(|k| !known.contains(&k.as_str())) {
        anyhow::bail!(
            "{}: the key is not known; the known keys are {}",
            path_of(at, key),
            known.join(", ")
        );
    }
    Ok(())
}

/// Refuse an unknown key of each object of the array `value[list]`, with
/// the path `at.list[N]`.
pub(crate) fn known_keys_of_each(
    value: &Value,
    at: &str,
    list: &str,
    known: &[&str],
) -> anyhow::Result<()> {
    let Some(items) = value.get(list).and_then(Value::as_array) else {
        return Ok(());
    };
    for (index, item) in items.iter().enumerate() {
        known_keys(item, &format!("{}[{index}]", path_of(at, list)), known)?;
    }
    Ok(())
}

/// Refuse an unknown key of a policy document and of each of its rules.
/// `at` is the path of the policy in its file: empty for a policy file,
/// `egress` for a node configuration.
pub(crate) fn policy_keys(value: &Value, at: &str) -> anyhow::Result<()> {
    known_keys(value, at, POLICY_KEYS)?;
    known_keys_of_each(value, at, "rules", RULE_KEYS)
}

#[cfg(test)]
mod tests {
    use crate::policy::Policy;

    /// T-714: a misspelled key at each level of a policy and of a CI
    /// declaration is refused with its path and the known keys.
    #[test]
    fn a_misspelled_key_names_its_path_and_the_known_keys() {
        let policy = Policy::parse(r#"{"default":"direct","rules":[]}"#).unwrap();
        // The input, the path that the error names, and a known key that
        // the error lists.
        let policies = [
            (r#"{"defualt":"direct","rules":[]}"#, "defualt", "default"),
            (
                r#"{"rules":[{"name":"a","host":"x","famly":"ipv6","action":"direct"}]}"#,
                "rules[0].famly",
                "family",
            ),
            (
                r#"{"rules":[{"name":"a","host":"x","action":"direct"},{"name":"b","host":"y","prt":1,"action":"direct"}]}"#,
                "rules[1].prt",
                "port",
            ),
        ];
        let declarations = [
            (
                r#"{"schema":1,"kind":"podnet.ci-egress/1","hostz":[]}"#,
                "hostz",
                "hosts",
            ),
            (
                r#"{"schema":1,"kind":"podnet.ci-egress/1","hosts":[{"host":"api.example.net","port":443,"upd":true}]}"#,
                "hosts[0].upd",
                "udp",
            ),
        ];
        let mut errors = Vec::new();
        for (text, path, known) in policies {
            errors.push((Policy::parse(text).map(drop), path, known, text));
        }
        for (text, path, known) in declarations {
            errors.push((
                crate::ci::check_text(text, &policy).map(drop),
                path,
                known,
                text,
            ));
        }
        for (result, path, known, text) in errors {
            let line = format!("{:#}", result.expect_err(text));
            assert!(
                line.contains(&format!("{path}: the key is not known")),
                "{line}"
            );
            assert!(line.contains(known), "{line}");
        }
    }
}
