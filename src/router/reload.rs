//! The changes of a router that runs: `--set-guest` for the keys of one guest, and
//! `--reload` for a new version of the file.
//!
//! Each change has two parts. The first one does all that can fail: it reads and checks
//! the keys, brings up the new networks, opens the rules files, binds the new
//! published ports and opens the wires of new guests. A failure takes its steps back, and the
//! router is as it was. The second part only puts the change in force.
//!
//! * A new flow takes the new ways. An open flow stays where it is, except a flow of a
//!   guest or a door with `fallback: reject` that the new rules send another way, and a
//!   flow on the fallback of a network that has none now.
//! * A reload changes the guests and the networks of the file. The doors, the networks
//!   and the guests that a verb of the control socket added stay.
//! * A key that cannot change while the router runs refuses the whole change, with its
//!   name (400, exit 64).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use serde_json::{json, Map, Value};

use super::control::{in_time, string_of, Answer};
use super::door_names::{Closed, Ends};
use super::guest::choice::{Plan, LIVE};
use super::guest::GuestConfig;
use super::optional::{self, Optional};
use super::user_rules::Keep;
use super::{carry, Config, Router};
use crate::network::{Balance, Dial, Link};

/// The file as the router has it.
pub(super) struct File {
    path: Option<PathBuf>,
    /// The keys, as [`Config`] reads them.
    keys: Value,
}

impl File {
    pub fn of(config: &Config) -> Result<File> {
        Ok(File {
            path: None,
            keys: serde_json::to_value(config)?,
        })
    }
}

/// The sections that a reload can change. The others must be the same.
const SECTIONS: [&str; 7] = [
    "networks",
    "optional",
    "start",
    "idle",
    "resolvers",
    "dial_timeout",
    "guests",
];

fn refused(text: impl std::fmt::Display) -> Answer {
    Answer::new(400, format!("{text:#}"))
}

/// The path of the first difference of two documents, in the words of the file:
/// `doors[0].via`.
fn difference(old: &Value, new: &Value, at: &str) -> Option<String> {
    let dot = if at.is_empty() { "" } else { "." };
    match (old, new) {
        _ if old == new => None,
        (Value::Object(o), Value::Object(n)) => o.keys().chain(n.keys()).find_map(|key| {
            let (o, n) = (o.get(key), n.get(key));
            let at = format!("{at}{dot}{key}");
            difference(o.unwrap_or(&Value::Null), n.unwrap_or(&Value::Null), &at)
        }),
        (Value::Array(o), Value::Array(n)) => {
            (0..o.len().max(n.len())).find_map(|i| match (o.get(i), n.get(i)) {
                (Some(o), Some(n)) => difference(o, n, &format!("{at}[{i}]")),
                _ => Some(format!("{at}[{i}]")),
            })
        }
        _ => Some(at.to_string()),
    }
}

/// What a reload does with the networks.
#[derive(Default)]
struct Networks {
    /// Name and spec.
    added: Vec<(String, String)>,
    removed: Vec<String>,
    /// The optional networks with another fallback.
    turned: Vec<(Arc<Optional>, String)>,
}

/// The steps of a change that can go back.
#[derive(Default)]
struct Done {
    networks: Vec<String>,
    guests: Vec<Value>,
}

impl Router {
    /// The path of the file, for a reload that names none.
    pub(super) fn set_file(&self, path: Option<PathBuf>) {
        self.file.lock().unwrap_or_else(|e| e.into_inner()).path = path;
    }

    /// `set-guest`: `{"name": N, "set": {KEY: VALUE}}`. Null takes the default.
    pub(super) async fn set_guest(&self, body: &Value) -> Result<String, Answer> {
        let name = string_of(body, "name")?;
        let set = body["set"].as_object().filter(|set| !set.is_empty());
        let set = set.ok_or_else(|| Answer::new(400, "give set (an object of keys)".into()))?;
        let _one = self.live.ops.lock().await;
        let guest =
            self.live.guests.named(&name).ok_or_else(|| {
                Answer::new(404, format!("{name}: no guest has this wire or name"))
            })?;
        let config = guest.choice().config.clone();
        let mut keys = serde_json::to_value(config).map_err(refused)?;
        for (key, value) in set {
            if !LIVE.contains(&key.as_str()) {
                let text = format!("{key}: it is no key that can change while the guest runs");
                return Err(Answer::new(400, format!("{text} ({})", LIVE.join(", "))));
            }
            if key == "via" && value.is_null() {
                let text = "via: give a network or a group: this key has no default";
                return Err(Answer::new(400, text.into()));
            }
            keys[key] = value.clone();
        }
        // A key with its default is a key that is not there.
        if let Some(keys) = keys.as_object_mut() {
            keys.retain(|_, value| !value.is_null());
        }
        let config: GuestConfig = super::keys::read(keys).map_err(refused)?;
        let keep = Keep::new(self.control.state_dir());
        let plan = guest.plan(&name, config, &self.ways_now(), &keep);
        let plan = plan.map_err(refused)?;
        let far = self.far_now();
        self.commit_guests(vec![plan]);
        self.say_new_far(&far);
        let set: Vec<&str> = set.keys().map(String::as_str).collect();
        eprintln!("podnet: route  set-guest {name}  {}", set.join(" "));
        Ok(format!("{name}: {}", set.join(", ")))
    }

    /// Put each plan in force, and end the flows that it does not let go on.
    fn commit_guests(&self, plans: Vec<Plan>) {
        let ways = self.ways_now();
        for plan in plans {
            let guest = plan.commit();
            if let Some(policy) = self.live.guests.policy_of(&guest) {
                policy.forget_absent();
            }
            if guest.ledger.fallback() != carry::Fallback::Reject {
                continue;
            }
            let layers = guest.layers();
            let ended = guest.ledger.end_unless(|path, asked| {
                let Some((target, datagram)) = asked else {
                    return false;
                };
                let way = layers.pick(target, *datagram).way;
                let name = way.map(|way| {
                    let same = |w: &crate::network::Way| Arc::ptr_eq(&w.dial, &way.dial);
                    ways.iter().find(|(_, w)| same(w)).map(|(name, _)| name)
                });
                let Some(Some(name)) = name else { return false };
                path.fell.is_empty() && carries(&self.groups, name, &path.way)
            });
            if ended > 0 {
                let wire = &guest.wire;
                eprintln!("podnet: route  guest {wire}: {ended} open flows end: the new ways do not carry them");
            }
        }
    }

    /// `reload`: `{"config": PATH}`, or `{}` for the file of the start.
    pub(super) async fn reload(&self, body: &Value) -> Result<String, Answer> {
        let _one = self.live.ops.lock().await;
        let (path, old) = {
            let file = self.file.lock().unwrap_or_else(|e| e.into_inner());
            (file.path.clone(), file.keys.clone())
        };
        let path = body["config"].as_str().map(PathBuf::from).or(path);
        let path = path.ok_or_else(|| Answer::new(400, "give config (a path)".into()))?;
        let config = super::load(&path).map_err(refused)?;
        // The dry run of a start: each group, door, rules file and guest.
        let dry = Router::plan(&config).map_err(refused)?;
        drop(dry);
        let new = serde_json::to_value(&config).map_err(refused)?;
        for key in new.as_object().into_iter().flat_map(Map::keys) {
            if let Some(at) = difference(&old[key], &new[key], key) {
                if !SECTIONS.contains(&key.as_str()) {
                    let text = "it cannot change while the router runs";
                    return Err(Answer::new(400, format!("{at}: {text}")));
                }
            }
        }
        let networks = self.plan_networks(&old, &new, &config)?;
        let mut done = Done::default();
        let resolvers = |file: &Value| {
            let names = file["resolvers"].as_object().into_iter();
            names.flat_map(Map::keys).cloned().collect::<HashSet<_>>()
        };
        self.set_resolvers(&resolvers(&old) | &resolvers(&new));
        let result = self.reload_steps(&config, &old, &networks, &mut done).await;
        let plans = match result {
            Ok(plans) => plans,
            Err(e) => {
                self.take_back(done).await;
                self.set_resolvers(resolvers(&old));
                return Err(e);
            }
        };

        let mut said: Vec<String> = Vec::new();
        let mut say = |what: &str, names: Vec<String>| {
            if !names.is_empty() {
                said.push(format!("{what} {}", names.join(" ")));
            }
        };
        say("networks added:", done.networks);
        let added = done.guests.iter().map(|g| key_of(g).to_string());
        say("guests added:", added.collect());
        let changed = plans.iter().map(|p| p.guest.wire.to_string());
        say("guests changed:", changed.collect());
        let turned = networks.turned.iter().map(|(o, _)| o.name.clone());
        say("fallbacks changed:", turned.collect());
        let far = self.far_now();
        self.turn_fallbacks(&networks.turned);
        self.commit_guests(plans);
        // A rules file can name the new networks from here on, also one of a door.
        self.live.set_rule_ways(&self.ways_now());
        self.say_new_far(&far);
        let mut gone = Vec::new();
        for guest in guests_of(&old) {
            if !guests_of(&new).any(|new| key_of(new) == key_of(guest)) {
                let removed = self.remove_guest_now(key_of(guest)).await;
                gone.extend(removed.is_ok().then(|| key_of(guest).to_string()));
            }
        }
        say("guests removed:", gone);
        for name in &networks.removed {
            self.remove_network_now(name).await;
        }
        say("networks removed:", networks.removed);
        self.set_resolvers(resolvers(&new));
        self.live.set_rule_ways(&self.ways_now());
        self.renew_routes();
        // The path stays the one of the start: a reload with no file reads that file.
        self.file.lock().unwrap_or_else(|e| e.into_inner()).keys = new;
        let said = match said.is_empty() {
            true => "nothing changed".to_string(),
            false => said.join("; "),
        };
        eprintln!("podnet: route  reload  {said}");
        Ok(said)
    }

    /// Compare the networks of the file with the ones that run.
    fn plan_networks(&self, old: &Value, new: &Value, config: &Config) -> Result<Networks, Answer> {
        let running: BTreeMap<String, String> = self.control.specs().into_iter().collect();
        let fixed = |at: String| {
            Answer::new(
                400,
                format!("{at}: it cannot change while the network runs"),
            )
        };
        let mut plan = Networks::default();
        for (name, spec) in &config.networks {
            let Some(now) = running.get(name) else {
                plan.added.push((name.clone(), spec.clone()));
                continue;
            };
            if now != spec {
                return Err(fixed(format!("networks.{name}")));
            }
            for section in ["resolvers", "dial_timeout", "start", "idle"] {
                if old[section][name] != new[section][name] {
                    return Err(fixed(format!("{section}.{name}")));
                }
            }
            match (self.control.optional(name), config.optional.get(name)) {
                (None, None) => {}
                (Some(optional), Some(fallback)) => {
                    if optional.fallback() != *fallback {
                        if let Some(group) = self.split_over(name) {
                            let text = "it cannot change while the TCP split of the group";
                            let text = format!("optional.{name}: {text} {group} uses the network");
                            return Err(Answer::new(400, text));
                        }
                        plan.turned.push((optional, fallback.clone()));
                    }
                }
                _ => return Err(fixed(format!("optional.{name}"))),
            }
        }
        let names = old["networks"].as_object().into_iter().flat_map(Map::keys);
        for name in names.filter(|name| !config.networks.contains_key(*name)) {
            if !running.contains_key(name) {
                continue;
            }
            // The file has no user of it any more. A verb can have added one.
            let of_file: HashSet<&str> = guests_of(old).map(key_of).collect();
            if let Some(user) = self.live.user_beside(name, &of_file) {
                let text = format!("networks.{name}: {user} uses it");
                return Err(Answer::new(409, text));
            }
            plan.removed.push(name.clone());
        }
        Ok(plan)
    }

    /// The group with a TCP split that can send a flow over the network `name`. The split
    /// knows from the start whether its networks and their fallbacks resolve a name here.
    fn split_over(&self, name: &str) -> Option<&str> {
        let reaches = |group: &str| {
            let (mut next, mut seen) = (vec![group.to_string()], HashSet::new());
            while let Some(one) = next.pop() {
                if seen.contains(&one) {
                    continue;
                }
                if let Some((_, group)) = self.groups.iter().find(|(g, _)| *g == one) {
                    next.extend(group.members().iter().map(|m| m.name.clone()));
                }
                next.extend(self.control.optional(&one).map(|o| o.fallback()));
                seen.insert(one);
            }
            seen.contains(name)
        };
        let mut splits = self.tcp_splits.iter().map(|(group, _)| group.as_str());
        splits.find(|group| reaches(group))
    }

    /// The part of a reload that can fail. `done` gets each step that must go back.
    async fn reload_steps(
        &self,
        config: &Config,
        old: &Value,
        networks: &Networks,
        done: &mut Done,
    ) -> Result<Vec<Plan>, Answer> {
        for (name, spec) in &networks.added {
            if !config.optional.contains_key(name) {
                let upstream = super::resolver_of(config, name).map_err(refused)?;
                let limit = config.dial_timeout.get(name);
                self.bring_up(name, spec, upstream, limit).await?;
                done.networks.push(name.clone());
            }
        }
        let mut optional = Vec::new();
        for (name, spec) in &networks.added {
            if let Some(fallback) = config.optional.get(name) {
                let upstream = super::resolver_of(config, name).map_err(refused)?;
                let limit = config.dial_timeout.get(name);
                let demand = optional::demand_of(config, name);
                let one = Optional::new(name, fallback, demand);
                self.put_optional(spec, &one, upstream, limit);
                done.networks.push(name.clone());
                optional.push(one);
            }
        }
        let (ways, all) = (self.ways_now(), self.control.optionals());
        for one in &optional {
            one.set_fallback(&one.fallback(), &ways, &all);
        }
        self.renew_routes();
        let keep = Keep::new(self.control.state_dir());
        let mut plans = Vec::new();
        let mut added = Vec::new();
        for (i, guest) in config.guests.iter().enumerate() {
            let keys = serde_json::to_value(guest).map_err(refused)?;
            let what = format!("guests[{i}]");
            let Some(runs) = self.live.guests.named(key_of(&keys)) else {
                added.push(guest.clone());
                continue;
            };
            let now = runs.choice().config.clone();
            if serde_json::to_value(now).map_err(refused)? != keys {
                let plan = runs.plan(&what, guest.clone(), &ways, &keep);
                plans.push(plan.map_err(refused)?);
            }
        }
        // Each guest of the file that the reload removes has its wire until the end,
        // so a new guest cannot take it.
        for guest in guests_of(old) {
            let wire = guest["wire"].as_str().unwrap_or_default();
            if let Some(i) = config.guests.iter().position(|g| g.wire == wire) {
                let new = serde_json::to_value(&config.guests[i]).map_err(refused)?;
                if key_of(&new) != key_of(guest) && self.live.guests.named(wire).is_some() {
                    let text = "a guest that runs has this wire: it cannot get another name";
                    return Err(Answer::new(400, format!("guests[{i}].name: {text}")));
                }
            }
        }
        let mut firsts = Vec::new();
        for one in &optional {
            if one.state() == optional::State::Idle {
                firsts.push((one.name.clone(), None));
                continue;
            }
            let network = self.control.network_of(&one.name);
            let network = network.ok_or_else(|| Answer::new(502, one.name.clone()))?;
            let ctx = self.control.ctx_of(&one.name)?;
            let first = optional::first(network, ctx);
            let first = first.map_err(|e| refused(format!("networks.{}: {e:#}", one.name)))?;
            firsts.push((one.name.clone(), Some(first)));
        }
        for guest in added {
            let keys = serde_json::to_value(&guest).map_err(refused)?;
            self.insert_guest(guest).await?;
            done.guests.push(keys);
        }
        for (name, first) in firsts {
            self.start_optional(&name, first);
        }
        Ok(plans)
    }

    /// Undo the steps of a reload that failed.
    async fn take_back(&self, done: Done) {
        for guest in &done.guests {
            let _ = self.remove_guest_now(key_of(guest)).await;
        }
        for name in done.networks.iter().rev() {
            self.remove_network_now(name).await;
        }
        self.renew_routes();
    }

    /// Give each network its new fallback. The flows on the old one end when there is
    /// none now.
    fn turn_fallbacks(&self, turned: &[(Arc<Optional>, String)]) {
        let (ways, all) = (self.ways_now(), self.control.optionals());
        // A way that can refuse a flow before or after the change is closed during it.
        let new = |name: &str| {
            let new = turned.iter().find(|(optional, _)| optional.name == name);
            new.map(|(_, fallback)| fallback.clone())
        };
        let mut closed = self.closed_ways(&|_| None);
        closed.extend(self.closed_ways(&new));
        self.closed.set(closed);
        for (optional, fallback) in turned {
            optional.set_fallback(fallback, &ways, &all);
            if fallback != optional::REJECT {
                continue;
            }
            let ledgers = self.live.ledgers();
            ledgers.iter().for_each(|ledger| ledger.recount());
            let on_it = |path: &carry::Path| path.fell.iter().any(|name| **name == *optional.name);
            let ended = ledgers.iter().map(|l| l.end_unless(|path, _| !on_it(path)));
            let ended: usize = ended.sum();
            eprintln!(
                "podnet: route  network {} has no fallback now: {ended} open flows end",
                optional.name
            );
        }
        self.closed.set(self.closed_ways(&|_| None));
        self.live.relabel();
    }

    /// Bring up the network `name` and wait for it.
    pub(super) async fn bring_up(
        &self,
        name: &str,
        spec: &str,
        upstream: Option<crate::network::Target>,
        limit: Option<&super::dial_limit::DialTimeout>,
    ) -> Result<(), Answer> {
        // A network that keeps a state (WARP) writes it under the lock
        // of its own state file (`warp.json.lock`, see `route-lifecycle.md`).
        let network = self
            .control
            .connect(spec)
            .map_err(|e| Answer::new(400, format!("{name}: {}", e.text())))?;
        let ctx = self.control.ctx_of(name)?;
        let up = in_time(name, network.up(&ctx)).await?;
        let mut link: Link = up.map_err(|e| Answer::new(502, format!("{name}: {e:#}")))?;
        let Some(mut way) = link.way.take() else {
            link.close().await;
            let text = format!("{name}: the network gives no way out");
            return Err(Answer::new(502, text));
        };
        let keys = super::wiring::Keys {
            name,
            spec: Some(spec),
            upstream,
            limit,
        };
        let swap = super::wiring::wire(keys, &mut way, &Default::default());
        self.live.add_net(name, way);
        self.control.add_network(name, spec, swap, link).await;
        self.live.set_ways(&self.ways_now());
        Ok(())
    }

    /// Put an optional network in place with no link and no try.
    fn put_optional(
        &self,
        spec: &str,
        optional: &Arc<Optional>,
        upstream: Option<crate::network::Target>,
        limit: Option<&super::dial_limit::DialTimeout>,
    ) {
        let name = &optional.name;
        let all = [(name.to_string(), optional.clone())].into();
        let mut way = optional::not_up(name, spec);
        let keys = super::wiring::Keys {
            name,
            spec: Some(spec),
            upstream,
            limit,
        };
        let swap = super::wiring::wire(keys, &mut way, &all);
        self.live.add_net(name, way);
        self.control
            .add_optional(name, spec, swap, optional.clone());
        self.live.set_ways(&self.ways_now());
    }

    /// The ways that can end in `reject`, with the fallbacks `new` in place of those of now.
    fn closed_ways(&self, new: &dyn Fn(&str) -> Option<String>) -> Vec<Arc<dyn Dial>> {
        let now = |name: &str| self.control.optional(name).map(|o| o.fallback());
        let ends = Ends {
            fallback: &|name| new(name).or_else(|| now(name)),
            groups: &self.groups,
        };
        Closed::of(&self.ways_now(), &ends)
    }

    /// Read the paths of the ways again: for the names that a guest gets no address for,
    /// and for the names of the datagrams of a door.
    pub(super) fn renew_routes(&self) {
        self.closed.set(self.closed_ways(&|_| None));
        if let Some(routes) = self.live.guests.routes.get() {
            let new = super::guest::absent::Routes::new(
                &self.ways_now(),
                &self.groups,
                &self.control.swaps(),
                &self.control.optionals(),
            );
            routes.renew(new);
        }
    }
}

/// Whether the network `carrier` is the way `name`, or a member of the group `name`.
fn carries(groups: &[(String, Arc<Balance>)], name: &str, carrier: &str) -> bool {
    match groups.iter().find(|(group, _)| group == name) {
        Some((_, group)) => group.members().iter().any(|m| m.name == carrier),
        None => name == carrier,
    }
}

fn guests_of(file: &Value) -> impl Iterator<Item = &Value> {
    file["guests"].as_array().into_iter().flatten()
}

/// The name of a guest, else its wire.
fn key_of(guest: &Value) -> &str {
    let name = guest["name"].as_str().or(guest["wire"].as_str());
    name.unwrap_or_default()
}

/// The body of `set-guest` for `KEY=VALUE` words: an empty value takes the default,
/// `publish` is a list with commas.
pub fn set_body(name: &str, words: &[String]) -> Result<Value> {
    let mut set = Map::new();
    for word in words {
        let (key, value) = word
            .split_once('=')
            .filter(|(key, _)| !key.is_empty())
            .ok_or_else(|| anyhow::anyhow!("--set-guest {word:?}: give KEY=VALUE"))?;
        let value = match (key, value) {
            ("publish", list) => {
                let items = list
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty());
                items.collect::<Vec<_>>().into()
            }
            (_, "") => Value::Null,
            ("allow_shadowed_rules", word @ ("true" | "false")) => (word == "true").into(),
            (_, text) => text.into(),
        };
        anyhow::ensure!(
            set.insert(key.to_string(), value).is_none(),
            "--set-guest: {key} is there two times"
        );
    }
    Ok(json!({ "name": name, "set": set }))
}

/// The body of `reload` for the path `file`: the router has another working
/// directory.
pub fn reload_body(file: Option<&Path>) -> Result<Value> {
    Ok(match file {
        Some(file) => json!({ "config": std::path::absolute(file)?.display().to_string() }),
        None => json!({}),
    })
}

#[cfg(test)]
#[path = "reload_tests.rs"]
mod tests;
