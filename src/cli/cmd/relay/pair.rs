//! `podnet relay pair`: a new pair, with its ways by default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use podnet::derp::{self, Road, Ticket};
use podnet::exit::{Fault, ResultExt};
use podnet::relay_reverse::{self as reverse, ways_file, Pair};
use podnet::ways::{self, Off};

/// The options of `relay pair`.
pub(super) struct PairOptions {
    pub(super) json: bool,
    pub(super) plain: bool,
    pub(super) operator_file: Option<PathBuf>,
    pub(super) replace: bool,
    pub(super) off: Off,
    pub(super) derp_server: Option<String>,
}

/// What the user gets of a new host.
struct New {
    name: String,
    /// The pair at the relay, if the host has one.
    pair: Option<Pair>,
    ticket: Option<Ticket>,
    /// What the operator gets as text.
    text: String,
    /// The file of the node.
    file: PathBuf,
}

/// Make the pair, and print it.
pub(super) async fn make(
    relay: &podnet::ws_relay::Relay,
    dir: &Path,
    options: PairOptions,
) -> Result<()> {
    // A bad value must not cost a pair of the relay.
    if let Some(file) = &options.operator_file {
        reverse::check_operator_file(file, options.replace)?;
    }
    let new = new_host(relay, dir, &options).await?;
    if options.json {
        println!("{}", podnet::status::stamped(document(&new, &options)));
    } else {
        print(&new, options.operator_file.as_deref());
    }
    Ok(())
}

async fn new_host(
    relay: &podnet::ws_relay::Relay,
    dir: &Path,
    options: &PairOptions,
) -> Result<New> {
    let off = options.off;
    let servers = derp::servers_of(options.derp_server.as_deref(), None)?;
    let me = match options.plain || off.derp {
        true => None,
        false => Some(super::install_key()?),
    };
    let pair = async {
        match off.relay {
            true => Ok(None),
            false => reverse::pair(relay).await.map(Some),
        }
    };
    let named = options.derp_server.is_some();
    let home = async {
        match &me {
            Some(me) => Ok(Some(ways::home(me.key(), &Road::out(servers), named).await)),
            None => Ok(None),
        }
    };
    let (pair, home) = tokio::try_join!(pair, home)?;
    let ticket = match home {
        Some(Err(e)) if off.relay => return Err(e),
        Some(Err(e)) => {
            tracing::warn!("{e:#}: the pair has the relay alone");
            None
        }
        Some(Ok(ticket)) => Some(ticket),
        None => None,
    };
    let parts = match (&me, &ticket) {
        (Some(me), Some(ticket)) => {
            let name = match &pair {
                Some(pair) => pair.name.clone(),
                None => ways::new_name()?,
            };
            let parts = ways::make(&name, pair.as_ref(), Some(ticket), me.key())?;
            Some((name, parts))
        }
        _ => None,
    };
    let mut pair = pair;
    let mut file = None;
    if let Some(pair) = &mut pair {
        podnet::report::hide(pair.node_token());
        podnet::report::hide(pair.stop_token());
        reverse::hide_token(&pair.connect_token_text());
        pair.state_layer(!options.plain);
        file = Some(reverse::save(pair, dir)?);
    }
    match (parts, pair, file) {
        (Some((name, (host, node))), pair, file) => {
            let file = match file {
                Some(file) => file,
                None => {
                    podnet::state::make_dirs(dir).fault(Fault::OsError)?;
                    ways_file::beside(&reverse::file_of(dir, &name)?)
                }
            };
            let list = match pair {
                Some(_) => ways_file::beside(&file),
                None => file.clone(),
            };
            node.write(&list, false)?;
            if let Some(path) = &options.operator_file {
                let write = host.write(path, options.replace);
                write.with_context(|| kept(&name, &file))?;
            }
            Ok(New {
                name,
                text: host.text()?,
                pair,
                ticket,
                file,
            })
        }
        (None, Some(pair), Some(file)) => {
            if let Some(path) = &options.operator_file {
                let write = reverse::write_operator_file(&pair, path, options.replace);
                write.with_context(|| kept(&pair.name, &file))?;
            }
            Ok(New {
                name: pair.name.clone(),
                text: pair.connect_token_text(),
                pair: Some(pair),
                ticket: None,
                file,
            })
        }
        (None, _, _) => Err(ways::no_way("the switches of relay pair")),
    }
}

fn kept(name: &str, file: &Path) -> String {
    format!(
        "the pair {name} is made and kept in {}, but not its operator file",
        file.display()
    )
}

fn document(new: &New, options: &PairOptions) -> serde_json::Value {
    let relay_token = new.pair.as_ref().map(Pair::connect_token);
    // A pair with one way has the bare token here, as before.
    let connect_token = match (&new.ticket, relay_token) {
        (None, Some(token)) => token,
        _ => &new.text,
    };
    let mut ways = Vec::new();
    if let Some(pair) = &new.pair {
        ways.push(serde_json::json!({ "kind": "relay", "relay": pair.relay }));
    }
    if let Some(ticket) = &new.ticket {
        ways.push(serde_json::json!({ "kind": "derp", "server": ticket.server.to_string() }));
    }
    serde_json::json!({
        "name": new.name,
        "connect_token": connect_token,
        "connect_token_text": new.text,
        "relay_token": relay_token,
        "layered": !options.plain,
        "expires": new.pair.as_ref().map(|pair| pair.expires),
        "relay": new.pair.as_ref().map(|pair| &pair.relay),
        "ways": ways,
        "file": new.file,
        "operator_file": options.operator_file,
    })
}

/// The lines of `relay pair` for a person.
fn print(new: &New, operator_file: Option<&Path>) {
    let name = &new.name;
    let sessions = match (&new.ticket, new.pair.as_ref().and_then(Pair::layer)) {
        (Some(_), _) => {
            "sealed and resumable, over each way (an older podnet needs a pair with --no-derp)"
        }
        (None, Some(true)) => {
            "resumable (past the limits of the relay; an older podnet needs a pair with --plain)"
        }
        _ => "plain (each session ends at the limits of the relay)",
    };
    println!("name        {name}");
    if let Some(pair) = &new.pair {
        let left = pair.left().as_secs();
        println!("expires     in {} h {} min", left / 3600, left % 3600 / 60);
        println!("relay       {}", pair.relay);
    }
    if let Some(ticket) = &new.ticket {
        println!("derp        {}", ticket.server);
    }
    println!("sessions    {sessions}");
    println!(
        "file        {} (of the node, mode 0600)",
        new.file.display()
    );
    if let Some(path) = operator_file {
        println!("operator    {} (connect token, mode 0600)", path.display());
    }
    let on_host = format!("On this host: podnet relay node {name} --to 127.0.0.1:22 --detach");
    let by_file = || {
        println!("  ssh -o ProxyCommand='podnet relay connect --pair-file FILE' USER@{name}");
    };
    let by_token = |token: &str| {
        println!(
            "  {}={token} ssh -o ProxyCommand='podnet relay connect {name}' USER@{name}",
            reverse::CONNECT_TOKEN_VARIABLE,
        );
    };
    if new.ticket.is_none() {
        println!("connect     {}", new.text);
        println!();
        println!("{on_host}");
        println!(
            "Give the connect token to the operator over a channel that you trust. The operator:"
        );
        by_token("<connect token>");
        if operator_file.is_some() {
            println!("Or give the operator file (mode 0600 there too). The operator:");
            by_file();
        }
        return;
    }
    println!();
    println!("{on_host}");
    match operator_file {
        Some(_) => println!(
            "Give the operator file to the operator over a channel that you trust (mode 0600 there too). The operator:"
        ),
        None => println!(
            "The best way to the operator is a file (podnet relay pair --operator-file FILE makes one). The operator:"
        ),
    }
    by_file();
    println!("Or give the connect token. It has two lines: put it in quotes. The operator:");
    by_token("'<connect token>'");
    println!("The connect token:");
    println!("{}", new.text);
}
