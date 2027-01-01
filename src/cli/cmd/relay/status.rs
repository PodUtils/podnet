//! `podnet relay status`: whether the node of a pair stands at each way now.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use clap::Args;
use serde_json::{json, Value};

use podnet::relay_reverse as reverse;
use podnet::relay_reverse::board;
use podnet::relay_reverse::reason::Reason;
use podnet::relay_reverse::ways_file::{self, NodeWays};
use podnet::ways::state::{self, Stands, WayState};
use podnet::ways::Off;
use podnet::ws_relay::Relay;

use super::to::{given_file, given_name, Given};

#[derive(Args, Debug)]
pub(crate) struct StatusArgs {
    /// The pair name. --pair-file has it too. Default, on the host of the
    /// node: the pair with the most time left.
    #[arg(value_name = "NAME")]
    pair: Option<String>,
    /// Read the name, the ways and their tokens from this file (relay pair
    /// --operator-file). A missing file gives exit 66.
    #[arg(long, value_name = "PATH")]
    pair_file: Option<PathBuf>,
    /// The connect token, as relay connect takes it. Default: the local pair
    /// file.
    #[arg(
        long,
        requires = "pair",
        env = "PODNET_RELAY_CONNECT_TOKEN",
        hide_env_values = true
    )]
    token: Option<String>,
    /// Read the connect token from this file.
    #[arg(long, value_name = "PATH", requires = "pair")]
    token_file: Option<PathBuf>,
    /// Print one JSON document: the state, each way, the end of the pair and
    /// the node of this host (docs/schema/relay-status.schema.json).
    #[arg(long)]
    pub(super) json: bool,
    /// Do not ask the DERP server.
    #[arg(long, conflicts_with = "no_relay")]
    no_derp: bool,
    /// Do not ask the relay.
    #[arg(long)]
    no_relay: bool,
}

/// The pair of the question, and what its files say of it.
struct Asked {
    name: String,
    /// The end that the file names, in milliseconds since the epoch.
    expires: Option<u64>,
    /// `None`: the owner stopped the pair on this host.
    given: Option<Given>,
    /// The state of the node that runs the pair on this host.
    node: Option<Value>,
    /// The file that names the end: a node writes each renewal into `node_file`, and
    /// `operator_file` has the end of the day when the pair was made.
    source: &'static str,
}

/// The pair `name` of this host, or the one with the most time left.
fn of_this_host(dir: &Path, name: Option<String>, relay: Relay) -> Result<Asked> {
    let name = match name {
        Some(name) => name,
        None => match reverse::load(dir, None) {
            Ok(pair) => pair.name,
            Err(e) => match ways_file::alone(dir, None)? {
                Some((name, _)) => name,
                None => return Err(e),
            },
        },
    };
    let file = reverse::file_of(dir, &name)?;
    let stopped = NodeWays::of(&file).is_ok_and(|ways| ways.is_some_and(|w| w.is_stopped()));
    let expires = reverse::load_to_stop(dir, &name)
        .ok()
        .map(|pair| pair.expires);
    let given = match stopped {
        true => None,
        false => Some(given_name(dir, name.clone(), None, relay)?),
    };
    Ok(Asked {
        name,
        expires,
        given,
        node: board::running(&file),
        source: "node_file",
    })
}

fn asked(dir: &Path, relay: Relay, args: StatusArgs) -> Result<Asked> {
    if let Some(token) = &args.token {
        reverse::hide_token(token);
    }
    let (given, expires) = match (args.pair_file, args.pair, args.token) {
        (Some(path), name, _) => {
            let given = given_file(&path, name.as_deref())?;
            // A file with several ways has no end: the relay says it.
            let end = match &given {
                Given::One(_) => reverse::read_operator_file(&path).map(|part| part.expires),
                Given::Ways(_) => Ok(0),
            };
            (given, end?)
        }
        (None, Some(name), Some(token)) => {
            reverse::file_of(dir, &name)?;
            (given_name(dir, name, Some(token), relay)?, 0)
        }
        (None, name, _) => return of_this_host(dir, name, relay),
    };
    Ok(Asked {
        name: given.name().to_string(),
        expires: Some(expires).filter(|end| *end > 0),
        given: Some(given),
        node: None,
        source: "operator_file",
    })
}

/// `podnet relay status`. The state gives the exit code.
pub(super) async fn status(dir: &Path, relay: Relay, args: StatusArgs) -> Result<()> {
    let off = Off::of(args.no_relay, args.no_derp)?;
    let json = args.json;
    let Asked {
        name,
        expires,
        given,
        node,
        source,
    } = asked(dir, relay, args)?;
    let (ways, reason) = match &given {
        None => (Vec::new(), Some(Reason::PairOver)),
        Some(Given::One(_)) if off.relay => {
            return Err(podnet::ways::no_way(
                "--no-relay: the pair has the relay alone",
            ))
        }
        Some(Given::One(one)) => {
            let way = state::ask_relay(&one.relay, &name, &one.token).await;
            (vec![way], None)
        }
        Some(Given::Ways(host)) => {
            podnet::ways::check(host, off)?;
            (state::ask(host, off).await, None)
        }
    };
    let state = match given {
        None => Stands::Over,
        Some(_) => Stands::of_ways(&ways),
    };
    let (expires, from) = match (ways.iter().find_map(|way| way.expires), expires) {
        (Some(end), _) => (Some(end), Some("relay")),
        (None, Some(end)) => (Some(end), Some(source)),
        (None, None) => (None, None),
    };
    let reason = reason.or_else(|| {
        let of_state = ways.iter().find(|way| way.state == state);
        of_state.and_then(|way| way.reason)
    });
    if json {
        let doc = json!({
            "name": name,
            "state": state.word(),
            "exit": state.code(),
            "reason": reason.map(Reason::word),
            "expires": expires,
            "expires_from": from,
            "expires_in": expires.map(|end| left(end).as_secs()),
            "renewed_at": node.as_ref().map(|node| &node["renewed_at"]),
            "ways": ways.iter().map(WayState::json).collect::<Vec<Value>>(),
            "node": node.as_ref().map(of_node),
        });
        println!("{}", podnet::status::stamped(doc));
    } else {
        for line in lines(&name, state, reason, expires, &ways)
            .into_iter()
            .chain(node.as_ref().map(node_line))
        {
            println!("{line}");
        }
    }
    match state {
        Stands::Stands => Ok(()),
        state => std::process::exit(state.code()),
    }
}

/// The node of this host for a program.
fn of_node(node: &Value) -> Value {
    let mut doc = json!({});
    for key in ["pid", "sessions", "waiting", "places", "keep_s", "target"] {
        doc[key] = node[key].clone();
    }
    doc
}

/// The node of this host for a person.
fn node_line(node: &Value) -> String {
    let mut line = format!("  node  pid {}, target {}", node["pid"], node["target"]);
    if let (Some(live), Some(waiting)) = (node["sessions"].as_u64(), node["waiting"].as_u64()) {
        let (taken, places) = (live + waiting, &node["places"]);
        line.push_str(&format!(
            ", {taken} of {places} places taken, {waiting} by sessions that wait for their operator"
        ));
    }
    line
}

/// The time before `end`, in milliseconds since the epoch.
fn left(end: u64) -> Duration {
    let end = UNIX_EPOCH + Duration::from_millis(end);
    end.duration_since(SystemTime::now()).unwrap_or_default()
}

/// The state for a person: one line for the host, one for each way.
fn lines(
    name: &str,
    state: Stands,
    reason: Option<Reason>,
    expires: Option<u64>,
    ways: &[WayState],
) -> Vec<String> {
    let mut lines = vec![format!("{name}: {}", state.word())];
    if ways.is_empty() && reason == Some(Reason::PairOver) {
        lines.push("  the owner stopped the pair on this host".into());
    }
    for way in ways {
        let mut line = format!("  {:<6}{}: {}", way.way, way.server, way.state.word());
        if let (Some(sessions), Some(limit)) = (way.sessions, way.limit) {
            line.push_str(&format!(", {sessions} of {limit} sessions"));
        }
        if let Some(why) = &way.why {
            line.push_str(&format!(" ({why})"));
        }
        lines.push(line);
    }
    if let Some(end) = expires {
        let at = pod_core::clock::utc_minutes(end / 1000);
        lines.push(match left(end) {
            left if left.is_zero() => format!("  the pair ended at {at}"),
            left => format!("  the pair ends at {at} (in {} min)", left.as_secs() / 60),
        });
    }
    lines
}

/// The exit code of a state and the class of an error do not share a meaning
/// that a program reads in two ways.
#[cfg(test)]
#[test]
fn the_codes_of_the_states_are_the_ones_of_relay_connect() {
    use podnet::exit::Fault;
    for (state, class) in [
        (Stands::Absent, Fault::TempFail),
        (Stands::Over, Fault::Config),
        (Stands::Unreachable, Fault::Unavailable),
    ] {
        assert_eq!(state.code(), class.code(), "{}", state.word());
    }
}
