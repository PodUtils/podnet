//! The output of `podnet route --check` and `--check --to`: the layers of the
//! rules of each door and each guest, and the choice for one target.

use anyhow::Result;
use podnet::exit::{Fault, ResultExt};
use podnet::router::far_names;
use podnet::router::opens::effects;

/// Each door and each guest of the file, with the layers of its rules.
fn layers_of(
    router: &podnet::router::Router,
) -> Vec<(String, std::sync::Arc<podnet::router::rules_layers::Layers>)> {
    let doors = router.doors.iter().enumerate();
    let guests = router.guests.iter().enumerate();
    doors
        .map(|(i, d)| (format!("door {i}"), d.layers.clone()))
        .chain(guests.map(|(i, g)| (format!("guest {i}"), g.layers())))
        .collect()
}

/// `route --check`: the layers of each door and guest that has user rules or
/// the rules of Tailscale, in the order in which they decide.
pub(super) fn print_layers(router: &podnet::router::Router) {
    for (what, layers) in layers_of(router) {
        for (n, line) in podnet::router::rules_layers::status_lines(&layers.json())
            .iter()
            .enumerate()
        {
            println!("podnet: route  {what}: layer {}: {line}", n + 1);
        }
        for line in effects::lines(&layers.json()) {
            println!("podnet: route  {what}: {line}");
        }
    }
    let doors = router.doors.iter().enumerate();
    let doors = doors.map(|(i, d)| (format!("door {i}"), router.far_names_of_door(d), true));
    let guests = router.guests.iter().enumerate();
    let guests = guests.map(|(i, g)| (format!("guest {i}"), router.far_names_of_guest(g), false));
    for (what, ways, door) in doors.chain(guests) {
        for way in ways {
            println!("podnet: route  {what}: {}", far_names::line(&way, door));
        }
    }
}

/// `route --check --to`: a warning for each file of user rules that is not in
/// force. The start does not fail for it.
pub(super) fn print_faults(router: &podnet::router::Router) {
    for (what, layers) in layers_of(router) {
        if let Some((path, user)) = layers.user() {
            if let Some(fault) = &user.fault {
                eprintln!(
                    "podnet: route  {what}: warning: user_rules {}: {} (in force: {})",
                    path.display(),
                    fault.reason,
                    user.source.word()
                );
            }
        }
    }
}

/// `route --check --json`: the doors, the guests with their policy, the networks
/// and the groups of the file `path`, in one document. The keys are those of the
/// status of a router that runs.
pub(super) fn print_json(
    router: &podnet::router::Router,
    config: &podnet::router::Config,
    path: &std::path::Path,
) {
    use serde_json::json;
    let doors = router.doors.iter().map(|door| {
        json!({
            "listen": door.listen.to_string(),
            "via": door.via,
            "layers": door.layers.json(),
            "far_names": router.far_names_of_door(door),
        })
    });
    let guests = router
        .guests
        .iter()
        .zip(&config.guests)
        .map(|(guest, keys)| {
            json!({
                "wire": guest.wire.to_string(),
                "name": keys.name,
                "net": format!("{}/{}", guest.net.network, guest.net.prefix),
                "via": guest.layers().via_name(),
                "policy": router.live.guest_policy(guest),
                "layers": guest.layers().json(),
                "far_names": router.far_names_of_guest(guest),
            })
        });
    let networks = config
        .networks
        .keys()
        .map(|name| json!({"name": name, "fallback": config.optional.get(name)}));
    let document = json!({
        "file": path.display().to_string(),
        "doors": doors.collect::<Vec<_>>(),
        "guests": guests.collect::<Vec<_>>(),
        "networks": networks.collect::<Vec<_>>(),
        "groups": config.groups.keys().collect::<Vec<_>>(),
    });
    println!("{document:#}");
}

/// The lines of the status of a guest about its rules that open a private net.
pub(super) fn print_effects(guest: &serde_json::Value) {
    let flows = &guest["flows"];
    if let Some(open) = flows["rule_opened"].as_u64().filter(|n| *n > 0) {
        let outlived = flows["rule_outlived"].as_u64().unwrap_or(0);
        println!("  open flows to an address that a rule opened {open}, with no such rule now {outlived}");
    }
    for line in effects::lines(&guest["layers"]) {
        println!("  {line}");
    }
}

/// The lines of the status of a door or a guest about the networks that resolve its
/// names at their far end.
pub(super) fn print_far_names(row: &serde_json::Value, door: bool) {
    for way in row["far_names"].as_array().into_iter().flatten() {
        println!("  {}", far_names::line(way.as_str().unwrap_or("?"), door));
    }
}

/// The positions of the doors or the guests to print: `only`, or each one.
fn positions(flag: &str, count: usize, only: Option<usize>) -> Result<Vec<usize>> {
    match only {
        Some(i) if i >= count => Err(anyhow::anyhow!(
            "--{flag} {i}: the file has {count} {flag}s (counted from 0)"
        ))
        .fault(Fault::Usage),
        Some(i) => Ok(vec![i]),
        None => Ok((0..count).collect()),
    }
}

/// `route --check --to HOST:PORT` (T-177): the choice of each door and each
/// guest, with the same function as the router and no dial.
pub(super) fn check_target(
    router: &podnet::router::Router,
    to: &str,
    door: Option<usize>,
    guest: Option<usize>,
) -> Result<()> {
    let target: podnet::network::Target = to
        .parse()
        .map_err(|_| anyhow::anyhow!("--to {to:?}: give HOST:PORT"))
        .fault(Fault::Usage)?;
    // A door and the DNS of a guest read the host in the same way.
    let target = match target {
        podnet::network::Target::Name { host, port } => podnet_netns::host::target(&host, port)
            .map_err(|e| anyhow::anyhow!("each door and each guest refuses {to}: {e}"))?,
        target => target,
    };
    let doors = match guest {
        Some(_) => Vec::new(),
        None => positions("door", router.doors.len(), door)?,
    };
    let guests = match door {
        Some(_) => Vec::new(),
        None => positions("guest", router.guests.len(), guest)?,
    };
    let row = |i: usize, listen: &dyn std::fmt::Display, d: &podnet::router::Decision| {
        let (member, health) = d
            .member
            .clone()
            .unwrap_or_else(|| ("-".to_string(), "-".to_string()));
        println!(
            "{i}\t{listen}\t{}\t{}\t{member}\t{health}\t{}",
            d.rule.as_deref().unwrap_or("default"),
            d.way.as_deref().unwrap_or("reject"),
            d.layer
        );
        // A note on stderr: the table on stdout keeps its columns.
        let carrier = d.member.as_ref().map(|(m, _)| m.as_str());
        let carrier = carrier.or(d.way.as_deref()).unwrap_or_default();
        if let Some(optional) = router.control.optional(carrier) {
            eprintln!(
                "podnet: route  {listen}: the network {carrier} is optional; its fallback is {}",
                optional.fallback()
            );
        }
    };
    let mut refused = Vec::new();
    if guest.is_none() {
        println!("door\tlisten\trule\tway\tmember\thealth\tlayer");
    }
    for i in doors {
        let decision = router.decide(i, &target);
        row(i, &router.doors[i].listen, &decision);
        if !decision.passes(&router.groups) {
            refused.push(i.to_string());
        }
    }
    if !guests.is_empty() {
        println!("guest\twire\trule\tway\tmember\thealth\tlayer");
    }
    for i in guests {
        let decision = router.decide_guest(i, &target);
        row(i, &router.guests[i].wire, &decision);
        if let Some(udp) = router.udp_differs(i, &target) {
            eprintln!(
                "podnet: route  guest {i}: the table is for TCP; UDP goes by rule {} to {} (layer {})",
                udp.rule.as_deref().unwrap_or("default"),
                udp.way.as_deref().unwrap_or("reject"),
                udp.layer
            );
        }
        // The exit code is of the doors, and of the guest of --guest.
        if guest.is_some() && !decision.passes(&router.groups) {
            return Err(anyhow::anyhow!("the guest {i} refuses {target}"));
        }
    }
    match refused.as_slice() {
        [] => Ok(()),
        [one] => Err(anyhow::anyhow!("the door {one} refuses {target}")),
        many => Err(anyhow::anyhow!(
            "the doors {} refuse {target}",
            many.join(", ")
        )),
    }
}
