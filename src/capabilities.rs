//! What this version can do, for a program that must not guess it from a help text:
//! the words of `podnet components --json` ([`document`]).
//!
//! A word stays in each later version, or the version of its schema changes. The
//! flags of each command come from the parser itself, so they are always true.

use serde_json::{json, Value};

/// A thing that a program can rely on.
pub struct Capability {
    pub name: &'static str,
    /// The command, and the flag that gives it. No flag: the command does it by
    /// itself.
    pub command: &'static str,
    pub flag: Option<&'static str>,
}

const fn can(name: &'static str, command: &'static str, flag: &'static str) -> Capability {
    Capability {
        name,
        command,
        flag: Some(flag),
    }
}

const fn does(name: &'static str, command: &'static str) -> Capability {
    Capability {
        name,
        command,
        flag: None,
    }
}

/// Each capability, by name.
pub const CAPABILITIES: [Capability; 22] = [
    does("derp.connect.code-74-after-a-byte", "derp connect"),
    can("derp.connect.hold-stdin", "derp connect", "--hold-stdin"),
    does("derp.connect.node-absent-75", "derp connect"),
    can("detach.log-max", "relay node", "--log-max"),
    can("relay.connect.failure-json", "relay connect", "--json"),
    can("relay.connect.hold-stdin", "relay connect", "--hold-stdin"),
    can(
        "relay.connect.listen.exit-on-eof",
        "relay connect",
        "--exit-on-eof",
    ),
    can(
        "relay.connect.listen.exit-with-parent",
        "relay connect",
        "--exit-with-parent",
    ),
    can(
        "relay.connect.listen.ready-file",
        "relay connect",
        "--ready-file",
    ),
    can(
        "relay.connect.resume-wait",
        "relay connect",
        "--resume-wait",
    ),
    can("relay.connect.wait", "relay connect", "--wait"),
    does("relay.connect.code-74-after-a-byte", "relay connect"),
    // The default looks at the bytes of a pipe and a socket, and leaves them there.
    does(
        "relay.connect.code-of-cause.pipe-and-socket",
        "relay connect",
    ),
    can("relay.connect.events", "relay connect", "--events"),
    can("relay.node.exit-on-eof", "relay node", "--exit-on-eof"),
    can(
        "relay.node.exit-with-parent",
        "relay node",
        "--exit-with-parent",
    ),
    can("relay.node.failure-json", "relay node", "--json"),
    does("relay.node.lost-session-gives-place", "relay node"),
    can("relay.node.ready-file", "relay node", "--ready-file"),
    can("relay.node.renewal-event", "relay node", "--json"),
    can("relay.pair.failure-json", "relay pair", "--json"),
    can("relay.status", "relay status", "--json"),
];

/// Each JSON document with a published schema: its name, its version and its file
/// in the repository.
pub const SCHEMAS: [(&str, u64, &str); 9] = [
    ("pod-report", 1, "docs/schema/pod-report.schema.json"),
    ("relay-event", 1, "docs/schema/relay-event.schema.json"),
    ("relay-failure", 1, "docs/schema/relay-failure.schema.json"),
    ("relay-pair", 1, "docs/schema/relay-pair.schema.json"),
    ("relay-ready", 1, "docs/schema/relay-ready.schema.json"),
    ("relay-status", 1, "docs/schema/relay-status.schema.json"),
    ("route-alive", 1, "docs/schema/route-alive.schema.json"),
    ("route-event", 1, "docs/schema/route-event.schema.json"),
    ("route-status", 1, "docs/schema/route-status.schema.json"),
];

/// Add the capabilities to `doc`, with the flags of each command in `commands`.
pub fn document(mut doc: Value, commands: Value) -> Value {
    let names: Vec<&str> = CAPABILITIES.iter().map(|one| one.name).collect();
    let schemas: Vec<Value> = SCHEMAS
        .iter()
        .map(|(name, version, file)| json!({ "name": name, "version": version, "file": file }))
        .collect();
    let reasons: Vec<Value> = crate::relay_reverse::reason::REASONS
        .iter()
        .map(|(_, word, exits, _)| json!({ "reason": word, "exits": exits }))
        .collect();
    doc["capabilities"] = names.into();
    doc["schemas"] = schemas.into();
    doc["relay_reasons"] = reasons.into();
    doc["commands"] = commands;
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_published_schema_is_a_file_and_each_file_is_published() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<String> = std::fs::read_dir(root.join("docs/schema"))
            .unwrap()
            .map(|e| format!("docs/schema/{}", e.unwrap().file_name().to_string_lossy()))
            .filter(|name| name.ends_with(".schema.json"))
            .collect();
        files.sort();
        let named: Vec<&str> = SCHEMAS.iter().map(|(.., file)| *file).collect();
        assert_eq!(files, named);
        for (name, version, file) in SCHEMAS {
            assert_eq!(file, format!("docs/schema/{name}.schema.json"));
            let text = std::fs::read_to_string(root.join(file)).unwrap();
            let schema: Value = serde_json::from_str(&text).unwrap();
            let own = &schema["properties"]["schema"]["const"];
            assert!(own.is_null() || *own == version, "{name}: {own}");
        }
    }
}
