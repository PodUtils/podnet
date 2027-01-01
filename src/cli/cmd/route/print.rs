//! The text of `podnet route --status`.

/// Print the status document of a router: the JSON, or the lines.
pub(super) fn print_state(status: &serde_json::Value, json: bool) {
    if json {
        println!("{status:#}");
        return;
    }
    if let Some(note) = status["note"].as_str() {
        println!("note: {note}");
    }
    if let Some(seconds) = status["interval"].as_u64() {
        println!("probe every {seconds} s");
    }
    for door in status["doors"].as_array().into_iter().flatten() {
        println!(
            "door {}  via {}  flows {}  open {}  bytes {}",
            door["listen"].as_str().unwrap_or("?"),
            door["via"].as_str().unwrap_or("?"),
            door["flows"],
            door["open"],
            door["bytes"]
        );
        print_status_layers(&door["layers"]);
        super::check::print_far_names(door, true);
    }
    if let Some(addrs) = status["host_addresses"].as_array() {
        let words: Vec<_> = addrs.iter().filter_map(|a| a.as_str()).collect();
        println!("host_addresses {}", words.join(" "));
    }
    for guest in status["guests"].as_array().into_iter().flatten() {
        let name = guest["name"]
            .as_str()
            .map(|n| format!("  name {n}"))
            .unwrap_or_default();
        println!(
            "guest {}{name}  net {}  via {}  tcp_open {}  udp_open {}  udp_flows {} since the start",
            guest["wire"].as_str().unwrap_or("?"),
            guest["net"].as_str().unwrap_or("?"),
            guest["via"].as_str().unwrap_or("?"),
            guest["counters"]["tcp_open"],
            guest["counters"]["udp_open"],
            guest["counters"]["udp_flows"]
        );
        if let Some(n @ 1..) = guest["counters"]["tcp_reset_unavailable"].as_u64() {
            println!("  tcp_reset_unavailable {n}: the way carries no reset, so the target got a clean end after a part");
        }
        if let Some(on) = guest["policy"]["block_host"].as_bool() {
            println!("  block_host {on}");
        }
        if let Some(line) = half_closed_line(&guest["flows"]) {
            println!("{line}");
        }
        print_status_layers(&guest["layers"]);
        super::check::print_effects(guest);
        super::check::print_far_names(guest, false);
        if guest["fallback"] == "reject" {
            println!("  fallback reject: no flow takes a fallback");
        }
        for (what, key) in [("way", "way"), ("way of tailscale", "tailscale_way")] {
            if let Some(line) = way_line(&guest[key]) {
                println!("  {what}  {line}");
            }
        }
        print_used(&guest["used"]);
    }
    for network in status["networks"].as_array().into_iter().flatten() {
        let name = network["name"].as_str().unwrap_or("?");
        let way = way_line(&network["way"]).unwrap_or_default();
        // Only an optional network has a state.
        let Some(state) = network["state"].as_str() else {
            println!("network {name}  {way}");
            print_used(&network["used"]);
            continue;
        };
        let fallback = network["fallback"].as_str().unwrap_or("?");
        let carrier = match network["fallback_in_use"].as_bool() {
            Some(true) => fallback,
            _ => name,
        };
        println!(
            "network {name}  state {state}  since {}  tries {}  fallback {fallback}  new flows take {carrier}  reason {}",
            network["since"],
            network["tries"],
            network["reason"].as_str().unwrap_or("-")
        );
        println!("  way  {way}");
        print_used(&network["used"]);
    }
    for group in status["groups"].as_array().into_iter().flatten() {
        println!(
            "group {}  policy {}  pinned {}  split {}  head {}  refused {}",
            group["group"].as_str().unwrap_or("?"),
            group["policy"].as_str().unwrap_or("weighted"),
            group["pinned"].as_str().unwrap_or("-"),
            split_text(&group["split"]),
            group["head"].as_str().unwrap_or("-"),
            group["refused"]
        );
        for m in group["members"].as_array().into_iter().flatten() {
            let rtt = m["rtt_ms"]
                .as_f64()
                .map_or("-".to_string(), |ms| format!("{ms:.1} ms"));
            let floor = m["rtt_floor_ms"]
                .as_f64()
                .map_or("-".to_string(), |ms| format!("{ms:.1} ms"));
            let reason = m["reason"]
                .as_str()
                .map_or(String::new(), |why| format!("  reason {why}"));
            println!(
                "  {}  {}  rtt {rtt}  floor {floor}  flows {}  bytes {}  weight {}{reason}",
                m["name"].as_str().unwrap_or("?"),
                m["health"].as_str().unwrap_or("?"),
                m["flows"],
                m["bytes"],
                m["weight"]
            );
        }
    }
}

/// The words of the way of a guest or a network.
fn way_line(way: &serde_json::Value) -> Option<String> {
    let asked = way["asked"].as_str()?;
    let mut line = match (way["now"].as_str(), way["fallback_in_use"].as_bool()) {
        (None, _) => format!("asked {asked}  now none: new flows are refused"),
        (Some(now), Some(true)) => format!("asked {asked}  now {now}, a fallback"),
        (Some(now), _) => format!("asked {asked}  now {now}"),
    };
    line += &format!("  since {}", way["since"]);
    if let Some(reason) = way["reason"].as_str() {
        line += &format!("  reason {reason}");
    }
    let by = way["tls_opened_by"].as_str();
    match way["tls_opened"].as_bool() {
        Some(true) => {
            line += "  TLS is opened by a proxy on the path";
            line += &by.map(|by| format!(" ({by})")).unwrap_or_default();
        }
        Some(false) => line += "  TLS stays whole",
        None => {}
    }
    Some(line)
}

/// One line for each way that carried flows.
fn print_used(used: &serde_json::Value) {
    for row in used.as_array().into_iter().flatten() {
        println!(
            "  over {}  tcp {}  udp {}  open {}  bytes up {}  down {}",
            row["way"].as_str().unwrap_or("?"),
            row["tcp"],
            row["udp"],
            row["open"],
            row["bytes_up"],
            row["bytes_down"]
        );
    }
}

/// The line of the half-closed flows of a guest, when it has some: a program
/// that waits for an end shows here.
fn half_closed_line(flows: &serde_json::Value) -> Option<String> {
    let count = flows["half_closed"].as_u64().filter(|n| *n > 0)?;
    let oldest = flows["half_closed_oldest"].as_u64().unwrap_or(0);
    Some(format!(
        "  half-closed flows {count}, the oldest for {oldest} s: one end closed, the other one did not"
    ))
}

/// The layers of a door or a guest under its line.
fn print_status_layers(layers: &serde_json::Value) {
    for line in podnet::router::rules_layers::status_lines(layers) {
        println!("  {line}");
    }
}

/// The state of the split of a group: `off`, or `udp(up A, down B)` with
/// the count of its sockets and of its fallbacks (T-179).
fn split_text(split: &serde_json::Value) -> String {
    match split["mode"].as_str() {
        Some("udp") => format!(
            "udp(up {}, down {}; sockets {}, fallbacks {})",
            split["up"].as_str().unwrap_or("?"),
            split["down"].as_str().unwrap_or("?"),
            split["sockets"],
            split["fallbacks"]
        ),
        _ => "off".to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// T-1024: the text of the status names the half-closed flows and their age.
    #[test]
    fn the_status_names_half_closed_flows() {
        let line = |flows| super::half_closed_line(&flows);
        let none = serde_json::json!({"half_closed": 0, "half_closed_oldest": null});
        assert_eq!(line(none), None);
        assert_eq!(line(serde_json::json!({})), None);
        let some = line(serde_json::json!({"half_closed": 2, "half_closed_oldest": 660}));
        let some = some.unwrap();
        assert!(
            some.contains("half-closed flows 2, the oldest for 660 s"),
            "{some}"
        );
    }
}
