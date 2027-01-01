//! The status document of a router (`GET /route/status`, P7).
//!
//! The keys of before stay with their types (`guests[].publish` is a list
//! of strings). New keys: `pid`, `podnet` (the version), `networks` (each
//! network: its name, the kind of its spec, its health and whether it is
//! up), and for
//! each guest `peer`, `peer_changes`, `last_peer_change` and
//! `publish_listeners`. Each guest and each network has `way` ([`crate::router::board`])
//! and `used` ([`crate::router::carry`]). A network of the key `optional` also has the keys of
//! [`crate::router::optional::KEYS`].

use serde_json::{json, Value};

use crate::router::board::Who;
use crate::router::{carry, Router};

impl Router {
    /// The status document: each door, each group, each guest and each
    /// network.
    pub fn status(&self) -> Value {
        let groups: Vec<Value> = self
            .groups
            .iter()
            .map(|(name, g)| {
                let mut status = g.status();
                if let Some((_, tcp)) = self.tcp_splits.iter().find(|(n, _)| n == name) {
                    tcp.merge(&mut status["split"]);
                }
                status
            })
            .collect();
        let mut networks = networks(&self.control.specs(), &groups, &self.control.observed());
        self.board.turn();
        let used = self.board.used();
        for row in &mut networks {
            let name = row["name"].as_str().unwrap_or_default().to_string();
            if let Some(optional) = self.control.optional(&name) {
                optional.merge(row);
            }
            let flows = used.get(name.as_str()).cloned().unwrap_or_default();
            row["used"] = carry::json(&flows);
            row["way"] = self.board.json(&Who::Network(name));
        }
        let mut doors = self.live.doors_json();
        for (row, (_, layers)) in doors.iter_mut().zip(self.live.door_layers()) {
            row["far_names"] = self.far_of_door(&layers).into();
        }
        let mut guests = self.guest_rows();
        for (row, guest) in guests.iter_mut().zip(self.live.guests.list()) {
            row["far_names"] = self.far_of_guest(&guest).into();
        }
        json!({
            "doors": doors,
            "groups": groups,
            "guests": guests,
            "host_addresses": self.live.guests.host_addresses(),
            "interval": self.control.interval().map(|d| d.as_secs()),
            "pid": std::process::id(),
            "podnet": podnet_core::build::version(),
            "networks": networks,
        })
    }

    /// The status document of each guest, with its ways.
    pub(in crate::router) fn guest_rows(&self) -> Vec<Value> {
        let rows = self.live.guests.rows();
        rows.into_iter()
            .map(|(id, mut row)| {
                row["way"] = self.board.json(&Who::Via(id));
                row["tailscale_way"] = self.board.json(&Who::Tailscale(id));
                row
            })
            .collect()
    }
}

/// Each network: its name, the kind of its spec (a word of a fixed list,
/// never the spec), `health` and `up`. `health` is the health that a group
/// of the router observes for it (`up`, `cooldown`, `probation`, `down`;
/// the worst one when two groups have it). With no group, a link that
/// gave a state at its start other than `Running` (a tailnet daemon that
/// is not logged in) is `down`; else `unknown`: no probe observes it. `up`
/// is true for `up`, false for each other observed health, and null for
/// `unknown`.
fn networks(
    specs: &[(String, String)],
    groups: &[Value],
    observed: &std::collections::HashMap<String, String>,
) -> Vec<Value> {
    let rank = |h: &str| match h {
        "up" => 0,
        "probation" => 1,
        "cooldown" => 2,
        _ => 3,
    };
    specs
        .iter()
        .map(|(name, spec)| {
            let kind = kind_of(spec);
            let health = groups
                .iter()
                .flat_map(|g| g["members"].as_array().into_iter().flatten())
                .filter(|m| m["name"] == name.as_str())
                .filter_map(|m| m["health"].as_str())
                .max_by_key(|h| rank(h))
                .unwrap_or_else(|| match observed.get(name).map(String::as_str) {
                    Some(state) if state != "Running" => "down",
                    _ => "unknown",
                });
            let up = match health {
                "unknown" => Value::Null,
                h => (h == "up").into(),
            };
            json!({"name": name, "kind": kind, "health": health, "up": up})
        })
        .collect()
}

/// The kind of `spec`, read once for each spec (a parse can read a file).
/// The cache keeps a hash of the spec, not the spec.
fn kind_of(spec: &str) -> &'static str {
    use std::collections::HashMap;
    use std::hash::{Hash as _, Hasher as _};
    use std::sync::{Mutex, OnceLock};
    static KINDS: OnceLock<Mutex<HashMap<u64, &'static str>>> = OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    spec.hash(&mut h);
    let key = h.finish();
    let mut kinds = KINDS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(kind) = kinds.get(&key).copied() {
        return kind;
    }
    let kind = crate::networks::kind_word(spec);
    kinds.insert(key, kind);
    kind
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind is a word of the list and the spec does not show; a
    /// member that a group took down is not up.
    #[test]
    fn each_network_has_a_kind_and_a_state() {
        let specs = vec![
            (
                "a".to_string(),
                "socks5h://bob:secret@127.0.0.1:1080".to_string(),
            ),
            ("b".to_string(), "direct".to_string()),
            ("c".to_string(), "process".to_string()),
        ];
        let groups = vec![
            json!({"members": [{"name": "b", "health": "down"}, {"name": "a", "health": "up"}]}),
        ];
        let observed = [("d".to_string(), "NeedsLogin".to_string())].into();
        let specs = [specs, vec![("d".to_string(), "direct".to_string())]].concat();
        let rows = networks(&specs, &groups, &observed);
        let text = serde_json::to_string(&rows).unwrap();
        assert!(!text.contains("secret") && !text.contains("bob"), "{text}");
        assert_eq!(rows[0]["kind"], "proxy");
        assert_eq!(rows[0]["up"], true);
        assert_eq!(rows[1]["kind"], "direct");
        assert_eq!(rows[1]["up"], false);
        assert_eq!(rows[1]["health"], "down");
        assert_eq!(rows[2]["kind"], "process");
        // No group observes it: unknown, not up.
        assert_eq!(rows[2]["health"], "unknown");
        assert!(rows[2]["up"].is_null());
        // E28 finding 12: a tailnet daemon that is not logged in is down.
        assert_eq!(rows[3]["health"], "down");
        assert_eq!(rows[3]["up"], false);
    }
}
