//! The networks of a door or a guest whose far end resolves a name. podnet sends the
//! name there and never sees its address, so no block and no rule of addresses holds
//! for it. The start, `--check` and the status say it, with one line for each such
//! network.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::sync::{Arc, PoisonError};

use super::guest::guard::{resolves, Resolves};
use super::guest::RouterGuest;
use super::rules_layers::Layers;
use super::{Config, Router, RouterDoor};

/// The line about the network `way`.
pub fn line(way: &str, door: bool) -> String {
    let (what, list) = match door {
        true => ("the `reject` rules of addresses do", ""),
        false => ("the blocks of addresses do", "allow_domains or "),
    };
    format!("{what} not hold for a name that {way} resolves; let the proxy refuse private addresses, or use {list}socks5://")
}

/// True when the far end of the network of `spec` resolves a name, and podnet does
/// not see the address. `door`: the relay takes the name of a door only.
fn far(spec: &str, door: bool) -> bool {
    let top = spec.split(" over ").next().unwrap_or(spec).trim();
    // These networks ask their own resolver through podnet, or take no name.
    let asked = ["warp", "wg", "netbird"];
    if asked.contains(&top.split(':').next().unwrap_or(top)) {
        return false;
    }
    match resolves(spec) {
        Resolves::Far => true,
        Resolves::Here => door && top.starts_with("relay"),
        Resolves::Process => crate::egress::names_go_far(),
    }
}

/// The specs of the networks `names`, and of each network that carries a flow of them
/// while they are away. `None` when one of them has an entry of `resolvers`: it asks a
/// resolver at its far end.
pub(super) fn specs_of<'a>(
    config: &Config,
    names: impl Iterator<Item = &'a str>,
) -> Option<Vec<String>> {
    let mut next: VecDeque<String> = names.map(str::to_string).collect();
    let (mut seen, mut specs) = (BTreeSet::new(), Vec::new());
    while let Some(name) = next.pop_front() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if config.resolvers.contains_key(&name) {
            return None;
        }
        specs.extend(config.networks.get(&name).cloned());
        next.extend(config.optional.get(&name).cloned());
        if let Some(list) = config.groups.get(&name) {
            let (_, members) = crate::network::parse_group(&format!("{name}={list}")).ok()?;
            next.extend(members.into_iter().map(|(member, _)| member));
        }
    }
    Some(specs)
}

/// The networks of `config` with an entry of `resolvers`.
pub(super) fn with_resolver(config: &Config) -> HashSet<String> {
    config.resolvers.keys().cloned().collect()
}

/// The lines of each door and each guest ([`Router::far_now`]).
pub(super) type Said = Vec<(String, String)>;

impl Router {
    /// The networks with an entry of `resolvers` are `names` from now.
    pub(super) fn set_resolvers(&self, names: HashSet<String>) {
        *self
            .resolvers
            .write()
            .unwrap_or_else(PoisonError::into_inner) = names;
    }

    /// The networks that `layers` can send a flow to, also through a group and a
    /// fallback, and whose far end resolves a name.
    fn far_of(&self, layers: &Layers, door: bool) -> Vec<String> {
        let specs = self.control.specs();
        let resolvers = self
            .resolvers
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let mut next: VecDeque<String> = layers.ways_named().into();
        let (mut seen, mut found) = (BTreeSet::new(), BTreeSet::new());
        while let Some(name) = next.pop_front() {
            if !seen.insert(name.clone()) {
                continue;
            }
            if let Some((_, group)) = self.groups.iter().find(|(g, _)| *g == name) {
                next.extend(group.members().iter().map(|m| m.name.clone()));
                if self.far_splits.contains(&name) {
                    found.insert(name.clone());
                }
            }
            if let Some(optional) = self.control.optional(&name) {
                next.push_back(optional.fallback());
            }
            let spec = specs.iter().find(|(n, _)| *n == name);
            let asks_far = spec.is_some_and(|(_, spec)| far(spec, door));
            if asks_far && !resolvers.contains(&name) {
                found.insert(name);
            }
        }
        found.into_iter().collect()
    }

    /// [`Router::far_of`] of a door, when its rules refuse addresses.
    pub(super) fn far_of_door(&self, layers: &Layers) -> Vec<String> {
        match layers.refuses_addresses() {
            true => self.far_of(layers, true),
            false => Vec::new(),
        }
    }

    /// [`Router::far_of`] of a guest that can give each name.
    pub(super) fn far_of_guest(&self, guest: &Arc<RouterGuest>) -> Vec<String> {
        let policy = self.live.guests.policy_of(guest);
        match policy.is_some_and(|policy| policy.takes_each_name()) {
            true => self.far_of(&guest.layers(), false),
            false => Vec::new(),
        }
    }

    pub fn far_names_of_door(&self, door: &RouterDoor) -> Vec<String> {
        self.far_of_door(&door.layers)
    }

    pub fn far_names_of_guest(&self, guest: &Arc<RouterGuest>) -> Vec<String> {
        self.far_of_guest(guest)
    }

    /// Say the lines of each door and each guest at the start.
    pub(super) fn say_far_names(&self) {
        for door in &self.doors {
            self.say_far(
                &format!("door {}", door.listen),
                self.far_of_door(&door.layers),
                true,
            );
        }
        for guest in &self.guests {
            self.say_far(&guest.who, self.far_of_guest(guest), false);
        }
    }

    /// The lines of each door and each guest that runs now.
    pub(super) fn far_now(&self) -> Said {
        let doors = self.live.door_layers().into_iter();
        let doors = doors.map(|(listen, layers)| (format!("door {listen}"), layers));
        let doors = doors.map(|(who, layers)| (who, self.far_of_door(&layers), true));
        let guests = self.live.guests.list().into_iter();
        let guests = guests.map(|guest| (guest.who.clone(), self.far_of_guest(&guest), false));
        let all = doors.chain(guests);
        all.flat_map(|(who, ways, door)| {
            let lines = ways.into_iter().map(move |way| line(&way, door));
            lines.map(move |line| (who.clone(), line))
        })
        .collect()
    }

    /// Say each line that `before` does not have.
    pub(super) fn say_new_far(&self, before: &Said) {
        for (who, line) in self.far_now().iter().filter(|said| !before.contains(said)) {
            podnet_core::report::say(&format!("route  {who}: {line}"));
        }
    }

    /// Say the lines of `who`.
    pub(super) fn say_far(&self, who: &str, ways: Vec<String>, door: bool) {
        for way in ways {
            podnet_core::report::say(&format!("route  {who}: {}", line(&way, door)));
        }
    }
}

#[cfg(test)]
#[path = "far_names_tests.rs"]
mod tests;
