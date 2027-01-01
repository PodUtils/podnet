//! `podnet components`: the inventory of the carriers and services of this
//! build (T-310).

use anyhow::{anyhow, Result};
use clap::Args;

use podnet::capabilities;
use podnet::carriers::Options;
use podnet::components;

#[derive(Args, Debug)]
pub(crate) struct ComponentsArgs {
    /// Print one JSON document: {"components": [...], "features": [...],
    /// "excluded": [...], "capabilities": [...], "schemas": [...],
    /// "relay_reasons": [...], "commands": {...}}. A program reads there what
    /// this version can do, and the flags of each command. Each row of components has the fields name,
    /// kind, framing, duplex, needs_privilege, available, reason, cost,
    /// feature, built, about and address.
    #[arg(long)]
    pub(crate) json: bool,
}

/// `podnet components`.
pub(crate) fn components(args: ComponentsArgs) -> Result<()> {
    let rows = components::rows(&Options::default());
    components::check_limits(&rows).map_err(|e| anyhow!(e))?;
    if args.json {
        let doc = capabilities::document(components::document(&rows), commands());
        println!("{}", podnet::status::stamped(doc));
        return Ok(());
    }
    for row in &rows {
        println!("{}", row.line());
    }
    for (name, reason) in components::excluded() {
        println!("feature {name}: {reason}");
    }
    Ok(())
}

/// The long flags of each command with no subcommand, by its path. They come from
/// the parser.
fn commands() -> serde_json::Value {
    fn add(cmd: &clap::Command, path: &str, out: &mut serde_json::Map<String, serde_json::Value>) {
        let mut leaf = true;
        for sub in cmd.get_subcommands().filter(|sub| sub.get_name() != "help") {
            leaf = false;
            let name = sub.get_name();
            let path = match path.is_empty() {
                true => name.to_string(),
                false => format!("{path} {name}"),
            };
            add(sub, &path, out);
        }
        if leaf {
            let mut flags: Vec<String> = cmd
                .get_arguments()
                .filter(|arg| !arg.is_hide_set())
                .filter_map(|arg| Some(format!("--{}", arg.get_long()?)))
                .collect();
            flags.sort();
            out.insert(path.to_string(), flags.into());
        }
    }
    use clap::CommandFactory as _;
    let mut out = serde_json::Map::new();
    let mut root = crate::cli::Cli::command();
    // The flags of a parent that each subcommand takes.
    root.build();
    add(&root, "", &mut out);
    out.into()
}

/// Each capability names a command, and a flag that its parser has.
#[cfg(test)]
#[test]
fn each_capability_is_in_the_parser() {
    let commands = commands();
    let mut names: Vec<&str> = Vec::new();
    for one in &capabilities::CAPABILITIES {
        let flags = commands[one.command].as_array();
        let flags = flags.unwrap_or_else(|| panic!("no command {}", one.command));
        if let Some(flag) = one.flag {
            assert!(
                flags.iter().any(|f| f == flag),
                "{} has no {flag}",
                one.command
            );
        }
        assert!(
            !names.contains(&one.name),
            "{} is there two times",
            one.name
        );
        names.push(one.name);
    }
}
