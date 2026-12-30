//! `podnet relay`: the reverse relay.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Args, Subcommand};

use podnet::exit::{Fault, ResultExt};

use crate::cli::opts::DetachArgs;
use crate::cli::signals::{before_the_signal, shutdown_signal, sleep_or_signal};

#[derive(Args, Debug)]
#[command(subcommand_required = true, arg_required_else_help = false)]
pub(crate) struct RelayArgs {
    /// The relay for a new pair. A pair keeps the relay that made it.
    #[arg(long, value_name = "URL", global = true, env = "PODNET_RELAY", hide_env_values = true, default_value = podnet::ws_relay::default_relay())]
    relay: String,
    #[command(subcommand)]
    pub(crate) command: RelayCommand,
}

#[derive(Subcommand, Debug)]
pub(crate) enum RelayCommand {
    /// Ask the relay for a pair: a name, a node token (kept in a file of
    /// mode 0600 in the state directory) and a connect token for the
    /// operator. A pair lasts 72 h, and a node that runs renews it.
    Pair {
        /// Print the pair as JSON (with the connect token, not the node
        /// token): `layered` says whether the pair states the resumable
        /// layer, `connect_token` is the bare token, and
        /// `connect_token_text` is the token to give to the operator.
        #[arg(long)]
        json: bool,
        /// State that the node of the pair does not run the resumable
        /// layer: for an operator with an older podnet or with another
        /// client. By default the pair states the layer, relay node and
        /// relay connect follow it, and a session continues past the limits
        /// of the relay.
        #[arg(long)]
        plain: bool,
        /// Write the part of the operator to this new file, for relay connect
        /// --pair-file. The file has the name, the relay, the connect token,
        /// the end and the layer, and mode 0600.
        #[arg(long, value_name = "PATH")]
        operator_file: Option<PathBuf>,
        /// With --operator-file: take the place of a file of this user that
        /// exists.
        #[arg(long, requires = "operator_file")]
        replace: bool,
    },
    /// Hold the node socket of a pair, and connect each session of an
    /// operator to a local service. A lost socket is opened again.
    Node {
        /// The pair name. Default: the pair with the most time left.
        pair: Option<String>,
        /// The local service: host:port or unix:/path.
        #[arg(long, value_name = "TARGET")]
        to: String,
        /// Run the resumable layer for each session: a session continues
        /// past the limits of the relay and after a lost leg. By default the
        /// node follows its pair, and a new pair states the layer. An
        /// operator in the plain mode gets an error.
        #[arg(long)]
        resume: bool,
        /// Run each session in the plain mode, also for a pair that states
        /// the resumable layer.
        #[arg(long, conflicts_with_all = ["resume", "seal"])]
        plain: bool,
        /// Seal each session end to end (runs --resume, needs --allow): the
        /// operator and the node run the handshake of `pod-e2e` with the key of
        /// each install (the key of `podnet link`). The relay sees sealed
        /// messages only. The node dials the target only for an operator whose
        /// key is in --allow (else the operator exits 77). The operator must
        /// use --seal too.
        #[arg(long, requires = "allow")]
        seal: bool,
        /// With --seal: the allow list file of the operator keys (the form
        /// of `link listen --allow`).
        #[arg(long, value_name = "FILE", requires = "seal")]
        allow: Option<PathBuf>,
        /// The most sessions of the resumable layer at one time, also the ones
        /// that wait for a lost operator. One more exits 75 at the operator. Each
        /// takes 4 MiB of memory at most. The relay has its own limit for the
        /// sessions with a leg, usually 64. Default: 64.
        #[arg(long, value_name = "COUNT", conflicts_with = "plain", value_parser = clap::value_parser!(u16).range(1..=podnet::relay_reverse::MOST_SESSIONS as i64))]
        sessions: Option<u16>,
        /// Keep a session with no leg for this many seconds: the time that an
        /// operator whose link is lost has to resume it. An operator that ends
        /// by SIGKILL, or whose host is gone, holds its place for that time and
        /// 10 s at most. Default: 600.
        #[arg(long, value_name = "SECONDS", conflicts_with = "plain", value_parser = clap::value_parser!(u64).range(1..=podnet::relay_reverse::LONGEST_KEEP.as_secs()))]
        keep: Option<u64>,
        /// Print the ready document as one JSON line on stdout when the
        /// node is connected to the relay: pair, relay, target, expires and
        /// expires_in. The node stays in the foreground. --detach prints
        /// the same document, with or without --json.
        #[arg(long)]
        json: bool,
        /// Stop this many seconds after the start (a planned end); a start not done exits 124.
        #[arg(long, value_name = "SECONDS")]
        run_for: Option<u64>,
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Open a session to a node and copy stdin and stdout (an SSH
    /// ProxyCommand), or each connection of --listen.
    Connect {
        /// The pair name. --pair-file has it too.
        #[arg(value_name = "NAME", required_unless_present = "pair_file")]
        pair: Option<String>,
        /// Read the name, the relay, the connect token, the end and the
        /// layer of the pair from this file (relay pair --operator-file). It
        /// must be a file of this user with mode 0600. A missing file gives exit 66.
        #[arg(long, value_name = "PATH")]
        pair_file: Option<PathBuf>,
        /// The connect token, as relay pair prints it: with the mark of the
        /// resumable layer, or bare. Prefer --pair-file, the variable or
        /// --token-file: other users of the host can read a command line.
        /// Default: the local pair file.
        #[arg(long, env = "PODNET_RELAY_CONNECT_TOKEN", hide_env_values = true)]
        token: Option<String>,
        /// Read the connect token from this file.
        #[arg(long, value_name = "PATH")]
        token_file: Option<PathBuf>,
        /// Accept local connections here (tcp://[bind:]port or unix:/path),
        /// one session for each, in place of stdin and stdout.
        #[arg(long, value_name = "LISTEN")]
        listen: Option<String>,
        /// Run the resumable layer: the session moves to a new leg before
        /// the limits that the relay publishes (-v prints each move),
        /// and resumes after a lost leg. By default the pair or the mark of
        /// the token says it. With a node in the plain mode, the session
        /// runs in the plain mode.
        #[arg(long)]
        resume: bool,
        /// Run the session in the plain mode, also when the pair states the
        /// resumable layer.
        #[arg(long, conflicts_with_all = ["resume", "seal"])]
        plain: bool,
        /// Seal the session end to end (runs --resume, needs --peer or
        /// --allow): the node must prove a key of the list (else exit 77),
        /// and it must let in the key of this install (else exit 77). The
        /// relay sees sealed messages only. The node must use --seal too.
        #[arg(long)]
        seal: bool,
        /// With --seal: the fingerprint that the node must prove (`podnet
        /// link status` on the node prints it). Repeat it for more than one.
        #[arg(
            long,
            value_name = "FINGERPRINT",
            requires = "seal",
            conflicts_with = "allow"
        )]
        peer: Vec<String>,
        /// With --seal: an allow list file of the node keys that this
        /// install trusts (the form of `link listen --allow`).
        #[arg(long, value_name = "FILE", requires = "seal")]
        allow: Option<PathBuf>,
        /// Wait this many seconds for a node that is offline, before the
        /// session starts; then exit 75. Also the time for a relay that does
        /// not answer (2 s at least); then exit 69. A node that the relay
        /// holds has 5 s at least to answer; then exit 75. 0: do not wait.
        /// Default: 5 s for the node, and the usual limits for a slow relay.
        #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(0..=3600))]
        wait: Option<u64>,
        /// With --listen: --detach, --name, --replace, --no-restart and
        /// --ready-timeout, as `connect -L`. They have no effect without
        /// --listen.
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Stop a node and its sessions at the relay (POST /v1/stop), and
    /// remove the local pair file.
    Stop {
        /// The pair name.
        name: String,
    },
}

/// `podnet relay` (issue 88).
pub(crate) async fn relay(args: RelayArgs) -> Result<()> {
    use podnet::relay_reverse as reverse;
    let relay = podnet::ws_relay::Relay::new(&args.relay, None).fault(Fault::Usage)?;
    let dir = reverse::pairs_dir()?;
    match args.command {
        RelayCommand::Pair {
            json,
            plain,
            operator_file,
            replace,
        } => {
            // A bad place for the file must not cost a pair of the relay.
            if let Some(file) = &operator_file {
                reverse::check_operator_file(file, replace)?;
            }
            let mut pair = reverse::pair(&relay).await?;
            podnet::report::hide(pair.node_token());
            podnet::report::hide(pair.stop_token());
            pair.state_layer(!plain);
            let text = pair.connect_token_text();
            reverse::hide_token(&text);
            let path = reverse::save(&pair, &dir)?;
            if let Some(file) = &operator_file {
                reverse::write_operator_file(&pair, file, replace).with_context(|| {
                    format!(
                        "the pair {} is made and kept in {}, but not its operator file",
                        pair.name,
                        path.display()
                    )
                })?;
            }
            if json {
                println!(
                    "{}",
                    podnet::status::stamped(serde_json::json!({
                        "name": pair.name,
                        "connect_token": pair.connect_token(),
                        "connect_token_text": text,
                        "layered": !plain,
                        "expires": pair.expires,
                        "relay": pair.relay,
                        "file": path,
                        "operator_file": operator_file,
                    }))
                );
            } else {
                print_pair(&pair, &path, operator_file.as_deref(), &text);
            }
            Ok(())
        }
        RelayCommand::Node {
            pair,
            to,
            resume,
            plain,
            seal,
            allow,
            sessions,
            keep,
            json,
            run_for,
            ..
        } => {
            let set = sessions.is_some() || keep.is_some();
            let mut places = reverse::Places::default();
            if let Some(sessions) = sessions {
                places.sessions = sessions.into();
            }
            if let Some(keep) = keep {
                places.keep = Duration::from_secs(keep);
            }
            if json {
                // #631: the ready document in the foreground.
                podnet::detach::foreground::on_ready(|doc| {
                    let mut doc = doc.clone();
                    doc["event"] = "ready".into();
                    println!("{}", podnet::status::stamped(doc));
                });
            }
            let target = reverse::Target::parse(&to)
                .map_err(|e| anyhow::anyhow!("--to {e}"))
                .fault(Fault::Usage)?;
            // With no pair name, the node takes the next stored pair at
            // the expiry.
            let follow = pair.is_none().then_some(dir.as_path());
            let pair = reverse::load(&dir, pair.as_deref())?;
            podnet::report::hide(pair.node_token());
            podnet::ws_relay::Relay::single(&pair.relay, None).fault(Fault::Config)?;
            let force = forced(resume || seal, plain);
            if set && force.or(pair.layer()) != Some(true) {
                return Err(anyhow::anyhow!(
                    "--sessions and --keep are for the resumable layer, and the pair {} does not state it: a plain session ends with its leg; use --resume here and at each operator, or make a new pair",
                    pair.name
                ))
                .fault(Fault::Usage);
            }
            if seal {
                let allow = podnet::identity::AllowList::read(
                    allow.as_deref().context("--seal needs --allow FILE")?,
                )?;
                let seal = reverse::Seal::new(install_key()?.key(), move |k| allow.admits(k));
                tokio::select! {
                    result = reverse::run_node_sealed(follow, pair, &target, &seal, places) => result,
                    _ = sleep_or_signal(run_for) => Ok(()),
                }
            } else {
                tokio::select! {
                    result = reverse::run_node_by_sign(follow, pair, &target, force, places) => result,
                    _ = sleep_or_signal(run_for) => Ok(()),
                }
            }
        }
        RelayCommand::Connect {
            pair: name,
            pair_file,
            token,
            listen,
            resume,
            plain,
            seal,
            peer,
            allow,
            wait,
            detach,
            ..
        } => {
            let reach = reverse::Reach {
                wait: wait.map(Duration::from_secs),
            };
            if let Some(token) = &token {
                reverse::hide_token(token);
            }
            if let Some(name) = &name {
                reverse::file_of(&dir, name)?;
            }
            let given = match (pair_file, name) {
                (Some(path), name) => given_file(&path, name.as_deref())?,
                (None, Some(name)) => given_name(&dir, name, token, relay)?,
                // clap needs one of the two.
                (None, None) => {
                    return Err(anyhow::anyhow!("give NAME or --pair-file")).fault(Fault::Usage)
                }
            };
            let Given {
                name,
                token,
                relay,
                states,
            } = given;
            reverse::hide_token(&token);
            // T-087: the layer or the plain mode, as the flags or the pair
            // say. The channel of --seal is above the layer.
            let layer =
                reverse::operator_layer(&name, forced(resume || seal, plain), states).then(|| {
                    reverse::Resume {
                        reach,
                        ..reverse::Resume::default()
                    }
                });
            let seal = match seal {
                false => None,
                true => {
                    // The usage check comes before the key file.
                    let nodes = trusted_nodes(allow.as_deref(), &peer)?;
                    Some(Arc::new(reverse::Seal::new(
                        install_key()?.key(),
                        move |k| nodes.admits(k),
                    )))
                }
            };
            // Each session of the layer says its end before a signal ends the
            // command. A plain session has no words for it, and no place: it
            // ends with its socket. A session that ended by itself first gives
            // its line and its exit code.
            let hangup = reverse::Hangup::default();
            let layered = layer.is_some();
            let last_words = {
                let hangup = hangup.clone();
                move || {
                    let hangup = hangup.clone();
                    async move {
                        if layered || hangup.is_over() {
                            hangup.close().await;
                        }
                    }
                }
            };
            match listen {
                None => {
                    before_the_signal(Box::new(move || Box::pin(last_words())));
                    let (live, input) = hangup.session(tokio::io::stdin());
                    let result = session(
                        &relay,
                        &name,
                        &token,
                        input,
                        hangup.output(reverse::stdout()),
                        (layer, reach),
                        seal.as_deref(),
                        &hangup,
                    )
                    .await;
                    hangup.ended(live).await;
                    result?;
                    // stdin of tokio blocks the shutdown of the runtime.
                    std::process::exit(0);
                }
                Some(listen) => {
                    let listen =
                        podnet::vnet::proxy::ProxyListen::parse(&listen).fault(Fault::Usage)?;
                    let relay = Arc::new(relay);
                    let (name, token) = (Arc::new(name), Arc::new(token));
                    let serve = |io: Box<dyn RelayIo>| {
                        let (relay, name, token) = (relay.clone(), name.clone(), token.clone());
                        let seal = seal.clone();
                        let hangup = hangup.clone();
                        tokio::spawn(async move {
                            let (read, write) = tokio::io::split(io);
                            let (_live, read) = hangup.session(read);
                            if let Err(err) = session(
                                &relay,
                                &name,
                                &token,
                                read,
                                write,
                                (layer, reach),
                                seal.as_deref(),
                                &hangup,
                            )
                            .await
                            {
                                tracing::warn!(error = %format!("{err:#}"), "a relay session failed");
                            }
                        });
                    };
                    // An accept error ends the command with exit 69: a
                    // supervisor (--detach) starts it again.
                    let accepted = |err: std::io::Error| {
                        tracing::warn!(error = %err, "accept failed");
                        Err(anyhow::anyhow!("accept failed: {err}")).fault(Fault::Unavailable)
                    };
                    match listen {
                        podnet::vnet::proxy::ProxyListen::Tcp(addr) => {
                            let listener = podnet::net::bind_tcp(addr).await?;
                            let local = format!("tcp://{}", listener.local_addr()?);
                            println!("podnet: relay    {name} -> {local}");
                            podnet::detach::ready(
                                serde_json::json!({ "pair": *name, "listen": local }),
                            );
                            podnet::detach::arm_stop();
                            loop {
                                tokio::select! {
                                    got = listener.accept() => match got {
                                        Ok((socket, _)) => serve(Box::new(socket)),
                                        Err(err) => return accepted(err),
                                    },
                                    _ = shutdown_signal() => {
                                        last_words().await;
                                        return Ok(());
                                    }
                                }
                            }
                        }
                        podnet::vnet::proxy::ProxyListen::Unix(path) => {
                            // The file of this run goes at the end.
                            let (listener, _file) =
                                super::connect::unix_listener(&path, detach.replace)?;
                            let local = format!("unix:{}", path.display());
                            println!("podnet: relay    {name} -> {local}");
                            podnet::detach::ready(
                                serde_json::json!({ "pair": *name, "listen": local }),
                            );
                            podnet::detach::arm_stop();
                            loop {
                                tokio::select! {
                                    got = listener.accept() => match got {
                                        Ok((socket, _)) => serve(Box::new(socket)),
                                        Err(err) => return accepted(err),
                                    },
                                    _ = shutdown_signal() => {
                                        last_words().await;
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        RelayCommand::Stop { name } => {
            let pair = reverse::load(&dir, Some(&name))?;
            // Check the pair before the first local stop: a stop that the
            // relay cannot get must not leave a node that is stopped.
            podnet::ws_relay::Relay::single(&pair.relay, None).fault(Fault::Config)?;
            if pair.stop_token().is_empty() {
                return Err(anyhow::anyhow!("the pair {name} has no stop token"))
                    .fault(Fault::Unavailable);
            }
            // Issue 119: the local node of the pair stops first, so that it
            // does not connect again.
            if let Ok(run) = podnet::instances::run_dir() {
                let records: Vec<_> = podnet::instances::list(&run)
                    .into_iter()
                    .filter(|e| e.alive)
                    .map(|e| e.record)
                    .collect();
                for instance in reverse::instances_of_pair(&records, &name) {
                    podnet::detach::stop(&run, &instance, Duration::from_secs(10))?;
                    println!("podnet: relay    stopped the node instance {instance}");
                }
            }
            let file = reverse::file_of(&dir, &name)?;
            reverse::stop(&pair)
                .await
                .with_context(|| {
                    format!(
                        "the relay side of {name} is live for {} more; the pair file {} stays",
                        reverse::left_words(pair.left()),
                        file.display()
                    )
                })
                .fault(Fault::Unavailable)?;
            let _ = reverse::remove(&dir, &name);
            println!("podnet: relay    {name} stopped");
            Ok(())
        }
    }
}

/// The mode that the flags force; none: the pair says it.
fn forced(resume: bool, plain: bool) -> Option<bool> {
    match (resume, plain) {
        (true, _) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    }
}

/// The lines of `relay pair`: `text` is the connect token to give away.
fn print_pair(
    pair: &podnet::relay_reverse::Pair,
    file: &std::path::Path,
    operator_file: Option<&std::path::Path>,
    text: &str,
) {
    let left = pair.left().as_secs();
    let name = &pair.name;
    let sessions = match pair.layer() {
        Some(true) => {
            "resumable (past the limits of the relay; an older podnet needs a pair with --plain)"
        }
        _ => "plain (each session ends at the limits of the relay)",
    };
    println!("name        {name}");
    println!("expires     in {} h {} min", left / 3600, left % 3600 / 60);
    println!("sessions    {sessions}");
    println!("file        {} (node token, mode 0600)", file.display());
    if let Some(path) = operator_file {
        println!("operator    {} (connect token, mode 0600)", path.display());
    }
    println!("connect     {text}");
    println!();
    println!("On this host: podnet relay node {name} --to 127.0.0.1:22 --detach");
    println!("Give the connect token to the operator over a channel that you trust. The operator:");
    println!(
        "  {}=<connect token> ssh -o ProxyCommand='podnet relay connect {name}' USER@{name}",
        podnet::relay_reverse::CONNECT_TOKEN_VARIABLE,
    );
    if operator_file.is_some() {
        println!("Or give the operator file (mode 0600 there too). The operator:");
        println!("  ssh -o ProxyCommand='podnet relay connect --pair-file FILE' USER@{name}");
    }
}

/// What an operator knows of a pair.
struct Given {
    name: String,
    /// The bare token.
    token: String,
    relay: podnet::ws_relay::Relay,
    /// What the pair or the token states about the layer.
    states: Option<bool>,
}

/// The pair of `--pair-file`. A NAME beside it must be the name in the file.
fn given_file(path: &std::path::Path, name: Option<&str>) -> Result<Given> {
    let part = podnet::relay_reverse::read_operator_file(path)?;
    if let Some(name) = name.filter(|name| *name != part.name) {
        return Err(anyhow::anyhow!(
            "--pair-file {} is of the pair {}, not of {name}",
            path.display(),
            part.name
        ))
        .fault(Fault::Usage);
    }
    Ok(Given {
        token: part.connect_token().to_string(),
        relay: podnet::ws_relay::Relay::new(&part.relay, None).fault(Fault::Config)?,
        states: part.layer,
        name: part.name,
    })
}

/// The pair `name` with the token of the user at `relay`, else the local
/// pair file, which has its own relay.
fn given_name(
    dir: &std::path::Path,
    name: String,
    token: Option<String>,
    relay: podnet::ws_relay::Relay,
) -> Result<Given> {
    use podnet::relay_reverse as reverse;
    if let Some(token) = token {
        let (token, states) = reverse::read_token(&token)?;
        return Ok(Given {
            name,
            token,
            relay,
            states,
        });
    }
    let pair =
        reverse::load(dir, Some(&name)).context("no --token, and the local pair cannot be used")?;
    Ok(Given {
        name,
        token: pair.connect_token().to_string(),
        relay: podnet::ws_relay::Relay::new(&pair.relay, None).fault(Fault::Config)?,
        states: pair.layer(),
    })
}

/// The key of this install: the key of `podnet link`, made when there is
/// none.
fn install_key() -> Result<podnet::identity::Identity> {
    podnet::identity::create(&podnet::identity::default_dir()?)
}

/// The node keys of `relay connect --seal`: --allow FILE or --peer. Exit 64
/// when there is none.
fn trusted_nodes(
    allow: Option<&std::path::Path>,
    peer: &[String],
) -> Result<podnet::identity::AllowList> {
    match allow {
        Some(path) => podnet::identity::AllowList::read(path),
        None if peer.is_empty() => Err(anyhow::anyhow!(
            "--seal needs --peer FINGERPRINT or --allow FILE: this end trusts no node by default"
        ))
        .fault(Fault::Usage),
        None => podnet::identity::AllowList::of_peers(peer),
    }
}

/// One session of an operator: with the layer when `layer` is set (and the
/// end-to-end channel above it with `seal`), else in the plain mode.
#[allow(clippy::too_many_arguments)]
async fn session<R, W>(
    relay: &podnet::ws_relay::Relay,
    name: &str,
    token: &str,
    input: R,
    output: W,
    (layer, reach): (
        Option<podnet::relay_reverse::Resume>,
        podnet::relay_reverse::Reach,
    ),
    seal: Option<&podnet::relay_reverse::Seal>,
    hangup: &podnet::relay_reverse::Hangup,
) -> Result<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use podnet::relay_reverse as reverse;
    let io = (input, output);
    match layer {
        Some(layer) => reverse::connect_until(relay, name, token, io, (layer, seal), hangup).await,
        None => reverse::connect_within(relay, name, token, io, reach).await,
    }
}

trait RelayIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> RelayIo for T {}
