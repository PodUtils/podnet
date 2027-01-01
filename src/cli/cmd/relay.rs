//! `podnet relay`: the reverse relay.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use tokio::sync::watch;

use pod_session::early::Early;
use podnet::exit::{Fault, ResultExt};
use podnet::relay_reverse::board::{self, Change};
use podnet::relay_reverse::events;
use podnet::ways::{self, NodeSetup, Off};

use crate::cli::opts::DetachArgs;
use crate::cli::owner::{Owner, OwnerArgs};
use crate::cli::signals::{before_the_signal, deadline_of, shutdown_signal, sleep_or_signal};

mod pair;
mod status;
mod stop;
mod to;
use to::{given_file, given_name, Given, To};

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
    /// Make a pair: the name of a host and the connect token for its operator.
    /// The host then has two ways: the relay and a DERP server. A session goes
    /// to the other way when its own is away. The part of the node stays in
    /// files of mode 0600 in the state directory. The pair at the relay lasts
    /// 72 h, and a node that runs renews it.
    Pair {
        /// Print the pair as JSON (with no node token). `connect_token_text`
        /// is the token to give to the operator: it has each way of the host.
        /// `relay_token` is the bare token of the relay, `ways` names the
        /// ways, and `layered` says whether the pair states the resumable
        /// layer.
        #[arg(long)]
        json: bool,
        /// Make a pair with the relay alone, whose node does not run the
        /// resumable layer: for an operator with a very old podnet or with
        /// another client. A session then ends at the limits of the relay.
        #[arg(long, conflicts_with_all = ["no_relay", "derp_server"])]
        plain: bool,
        /// Make a pair with the relay alone. The sessions are resumable and not
        /// sealed: for an operator with podnet v0.4.0-beta.31 or older.
        #[arg(long, conflicts_with_all = ["no_relay", "derp_server"])]
        no_derp: bool,
        /// Make a host with DERP alone. The relay is not asked.
        #[arg(long)]
        no_relay: bool,
        /// The DERP servers, in order: HOST[:PORT][,HOST[:PORT]...], for a
        /// derper of your own. The first one that answers is the home of the
        /// node. Default: the public servers of `podnet derp node`.
        #[arg(long, value_name = "LIST")]
        derp_server: Option<String>,
        /// Write the part of the operator to this new file, for relay connect
        /// --pair-file. The file has the name, each way and its token, and
        /// mode 0600.
        #[arg(long, value_name = "PATH")]
        operator_file: Option<PathBuf>,
        /// With --operator-file: take the place of a file of this user that
        /// exists.
        #[arg(long, requires = "operator_file")]
        replace: bool,
    },
    /// Stand at each way of a pair, the relay and the DERP server, and connect
    /// each session of an operator to a local service. A lost way is opened
    /// again. The end of the pair at the relay closes that way only.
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
        /// Do not stand at the DERP server of the pair.
        #[arg(long, conflicts_with = "no_relay")]
        no_derp: bool,
        /// Do not stand at the relay of the pair.
        #[arg(long, conflicts_with = "plain")]
        no_relay: bool,
        /// The most sessions of the resumable layer at one time, also the ones
        /// that wait for a lost operator. One more exits 75 at the operator. Each
        /// takes 4 MiB of memory at most. The relay has its own limit for the
        /// sessions with a leg, usually 64. Default: 64.
        #[arg(long, value_name = "COUNT", conflicts_with = "plain", value_parser = clap::value_parser!(u16).range(1..=podnet::relay_reverse::MOST_SESSIONS as i64))]
        sessions: Option<u16>,
        /// Keep a session with no leg for this many seconds: the time that an
        /// operator whose link is lost has to resume it. The session of an
        /// operator that ends by SIGKILL, or whose host is gone, stays for that
        /// time and 40 s more at most. When the node is full, it gives its place
        /// to a new session after 15 s. Default: 600.
        #[arg(long, value_name = "SECONDS", conflicts_with = "plain", value_parser = clap::value_parser!(u64).range(1..=podnet::relay_reverse::LONGEST_KEEP.as_secs()))]
        keep: Option<u64>,
        /// Print the ready document as one JSON line on stdout when the
        /// node stands at its first way: pair, relay, target, expires,
        /// expires_in, renewed_at and, with more ways than one, ways. The node stays in the foreground, and
        /// prints one line more at each renewal of the pair (event renewed). A failure is one JSON line on
        /// stderr (docs/schema/relay-failure.schema.json). --detach prints
        /// the ready document, with or without --json.
        #[arg(long)]
        json: bool,
        /// Stop this many seconds after the start (a planned end); a start not done exits 124.
        #[arg(long, value_name = "SECONDS")]
        run_for: Option<u64>,
        #[command(flatten)]
        owner: OwnerArgs,
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Open a session to a node and copy stdin and stdout (an SSH
    /// ProxyCommand), or each connection of --listen. The first way of the
    /// host that answers takes the session, the relay first. When that way is
    /// lost, the session goes on over another one.
    Connect {
        /// The pair name. --pair-file has it too.
        #[arg(value_name = "NAME", required_unless_present = "pair_file")]
        pair: Option<String>,
        /// Read the name, the ways and their tokens from this file (relay pair
        /// --operator-file). It must be a file of this user with mode 0600.
        /// A missing file gives exit 66.
        #[arg(long, value_name = "PATH")]
        pair_file: Option<PathBuf>,
        /// The connect token, as relay pair prints it: with each way of the
        /// host, with the mark of the resumable layer, or bare. Prefer --pair-file, the variable or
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
        /// Do not use DERP.
        #[arg(long, conflicts_with = "no_relay")]
        no_derp: bool,
        /// Do not use the relay.
        #[arg(long)]
        no_relay: bool,
        /// Wait this many seconds for a node that is offline, before the
        /// session starts; then exit 75. Also the time for a relay that does
        /// not answer (2 s at least); then exit 69. A node that the relay
        /// holds has 5 s at least to answer; then exit 75. 0: do not wait.
        /// Default: 5 s for the node, and the usual limits for a slow relay.
        #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(0..=3600))]
        wait: Option<u64>,
        /// Try a session that lost its way again for this many seconds at most;
        /// then the command ends (exit 74 when a byte of the session moved). 0: a lost session ends at once. Default: the time that
        /// the node keeps the session (relay node --keep, 600 s).
        #[arg(long, value_name = "SECONDS", conflicts_with = "plain", value_parser = clap::value_parser!(u64).range(0..=podnet::relay_reverse::LONGEST_KEEP.as_secs()))]
        resume_wait: Option<u64>,
        /// Read nothing of stdin before the node let the session in. It costs one
        /// round trip more. A failure then has the exit code of its cause with each
        /// kind of input, and the caller can take another way. Without it, this
        /// holds for a pipe and a socket, whose bytes podnet sees and leaves there,
        /// and not for a terminal or a file.
        #[arg(long, conflicts_with = "listen")]
        hold_stdin: bool,
        /// Give one JSON object on each line of stderr for a program: why the
        /// command failed, with a word of a closed list, the exit code and each
        /// way (docs/schema/relay-failure.schema.json). With --listen, the
        /// ready document comes as one JSON line on stdout.
        #[arg(long)]
        json: bool,
        /// Write one JSON line for each change of a session: the way that it
        /// took, its loss, its return, a move and its end
        /// (docs/schema/relay-event.schema.json). PLACE is the number of an
        /// open descriptor, or a file, to which the lines are added. Without
        /// --listen, the session has the descriptors 0 and 1.
        #[arg(long, value_name = "PLACE", conflicts_with = "detach")]
        events: Option<String>,
        /// --ready-file, --exit-with-parent and --exit-on-eof need --listen.
        #[command(flatten)]
        owner: OwnerArgs,
        /// With --listen: --detach, --name, --replace, --no-restart and
        /// --ready-timeout, as `connect -L`. They have no effect without
        /// --listen.
        #[command(flatten)]
        detach: DetachArgs,
    },
    /// Say whether the node of a pair stands at each of its ways now, with one
    /// word and one exit code for the state. It opens no session. Exit codes: 0
    /// the node stands, 73 it has no free place, 75 it is absent, 78 the pair
    /// is over or stopped, 69 no way answers.
    Status(status::StatusArgs),
    /// Take the access away. Each node of the pair on this host ends, at the
    /// relay and at DERP, with its sessions. Then the pair stops at the relay
    /// (POST /v1/stop), and its files go. When the relay is away, the nodes end
    /// too, and the pair file stays for a second try (exit 69).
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
            no_derp,
            no_relay,
            derp_server,
            operator_file,
            replace,
        } => {
            let options = pair::PairOptions {
                json,
                plain,
                operator_file,
                replace,
                off: Off::of(no_relay, no_derp)?,
                derp_server,
            };
            pair::make(&relay, &dir, options).await
        }
        RelayCommand::Node {
            pair,
            to,
            resume,
            plain,
            seal,
            allow,
            no_derp,
            no_relay,
            sessions,
            keep,
            json,
            run_for,
            owner,
            ..
        } => {
            let off = Off::of(no_relay, no_derp)?;
            let set = sessions.is_some() || keep.is_some();
            let mut places = reverse::Places::default();
            if let Some(sessions) = sessions {
                places.sessions = sessions.into();
            }
            if let Some(keep) = keep {
                places.keep = Duration::from_secs(keep);
            }
            let owner = owner.start()?;
            {
                let owner = owner.clone();
                board::on_change(move |change, doc| {
                    owner.show(doc);
                    if json {
                        say_change(change, doc);
                    }
                });
            }
            let target = reverse::Target::parse(&to)
                .map_err(|e| anyhow::anyhow!("--to {e}"))
                .fault(Fault::Usage)?;
            // With no pair name, the node takes the next stored pair at
            // the expiry.
            let follow = pair.is_none().then_some(dir.as_path());
            let force = forced(resume || seal, plain);
            let mut setup = NodeSetup {
                places,
                force,
                off,
                ..NodeSetup::new(target.clone())
            };
            let read = |allow: Option<PathBuf>| {
                podnet::identity::AllowList::read(
                    allow.as_deref().context("--seal needs --allow FILE")?,
                )
            };
            let pair = match reverse::load(&dir, pair.as_deref()) {
                Ok(pair) => pair,
                Err(e) => {
                    let alone = reverse::ways_file::alone(&dir, pair.as_deref())?;
                    let Some((name, ways)) = alone else {
                        return Err(e);
                    };
                    if seal {
                        let allow = read(allow)?;
                        setup.more = Some(Arc::new(move |k| allow.admits(k)));
                    }
                    let leave = leave_of(&mut setup);
                    let node = ways::run_derp_node(&dir, &name, &ways, setup);
                    return owner.run(until_stop(node, leave, run_for)).await;
                }
            };
            podnet::report::hide(pair.node_token());
            podnet::ws_relay::Relay::single(&pair.relay, None).fault(Fault::Config)?;
            if set && force.or(pair.layer()) != Some(true) {
                return Err(anyhow::anyhow!(
                    "--sessions and --keep are for the resumable layer, and the pair {} does not state it: a plain session ends with its leg; use --resume here and at each operator, or make a new pair",
                    pair.name
                ))
                .fault(Fault::Usage);
            }
            if seal {
                let allow = read(allow)?;
                setup.more = Some(Arc::new(move |k| allow.admits(k)));
            }
            let leave = leave_of(&mut setup);
            let node = ways::run_node(follow, pair, setup);
            owner.run(until_stop(node, leave, run_for)).await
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
            no_derp,
            no_relay,
            wait,
            resume_wait,
            hold_stdin,
            json,
            events: place,
            owner,
            detach,
            ..
        } => {
            let off = Off::of(no_relay, no_derp)?;
            if listen.is_none() && owner.any() {
                return Err(anyhow::anyhow!(
                    "--ready-file, --exit-with-parent and --exit-on-eof need --listen: a session on stdin and stdout ends with its input"
                ))
                .fault(Fault::Usage);
            }
            if let Some(place) = &place {
                if listen.is_none() {
                    events::refuse_own(place, json)?;
                }
                events::open(place)?;
            }
            let owner = owner.start()?;
            let reach = reverse::Reach {
                wait: wait.map(Duration::from_secs),
                resume: resume_wait.map(Duration::from_secs),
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
            let name = given.name().to_string();
            let to = match given {
                Given::Ways(_) if plain || seal => {
                    return Err(anyhow::anyhow!(
                        "the host {name} has several ways: each session is resumable and sealed with the key of its token, so --plain and --seal have no use"
                    ))
                    .fault(Fault::Usage)
                }
                Given::Ways(host) => {
                    ways::check(&host, off)?;
                    To::Ways(host, off)
                }
                Given::One(_) if no_relay => {
                    return Err(ways::no_way("--no-relay: the pair has the relay alone"))
                }
                Given::One(one) => {
                    // T-087: the layer or the plain mode, as the flags or the
                    // pair say. The channel of --seal is above the layer.
                    let force = forced(resume || seal, plain);
                    let layer = reverse::operator_layer(&name, force, one.states).then(|| {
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
                            let key = install_key()?;
                            Some(reverse::Seal::new(key.key(), move |k| nodes.admits(k)))
                        }
                    };
                    To::One(one, layer, seal)
                }
            };
            // Each session of the layer says its end before a signal ends the
            // command. A plain session has no words for it, and no place: it
            // ends with its socket. A session that ended by itself first gives
            // its line and its exit code.
            let hangup = reverse::Hangup::default();
            let layered = to.layered();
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
                    let over = hangup.clone();
                    before_the_signal(Box::new(move || {
                        // A session that ended by itself still has its line to say.
                        let ended = over.is_over();
                        let words = last_words();
                        Box::pin(async move {
                            tokio::select! {
                                () = words => {}
                                () = reverse::let_go_of_ssh(), if !ended => {}
                            }
                            if !ended {
                                events::ended_by_a_signal();
                            }
                        })
                    }));
                    // The first read runs beside the dial: the first line of ssh goes
                    // with the opening of the session. No byte is taken from the
                    // caller before the node answers, and with --hold-stdin none is
                    // looked at before the node said yes.
                    let (input, output) = podnet::stdio::held(reverse::stdout(), hold_stdin);
                    let mut input = Early::new(input);
                    input.beside(std::future::ready(())).await;
                    let (live, input) = hangup.session(input);
                    let io = (input, hangup.output(output));
                    let result = events::session(to.session(io, reach, &hangup)).await;
                    hangup.ended(live).await;
                    if let Err(err) = result {
                        return Err(to.explain(err, reach).await);
                    }
                    podnet::stdio::finish();
                    events::ended(None);
                    // A read of stdin can wait for ever.
                    std::process::exit(0);
                }
                Some(listen) => {
                    let listen =
                        podnet::vnet::proxy::ProxyListen::parse(&listen).fault(Fault::Usage)?;
                    let to = Arc::new(to);
                    let serve = |io: Box<dyn RelayIo>| {
                        let (to, hangup) = (to.clone(), hangup.clone());
                        tokio::spawn(events::session(async move {
                            let (read, write) = tokio::io::split(io);
                            let (_live, read) = hangup.session(read);
                            let ended = to.session((read, write), reach, &hangup).await;
                            let Err(err) = ended else {
                                return events::one_ended(None);
                            };
                            let err = to.explain(err, reach).await;
                            // Nobody counts the bytes of the client here.
                            let err = match podnet::told::Told::of(&err).started {
                                true => podnet::stdio::moved(err, Vec::new()),
                                false => err,
                            };
                            let line = podnet::report::error_line_in(&err, Some("relay connect"));
                            let doc = events::failure(&err, &line);
                            events::one_ended(Some(doc.clone()));
                            events::say("session_failed", doc);
                            tracing::warn!(error = %format!("{err:#}"), "a relay session failed");
                        }));
                    };
                    // An accept error ends the command with exit 69: a
                    // supervisor (--detach) starts it again.
                    let accepted = |err: std::io::Error| {
                        tracing::warn!(error = %err, "accept failed");
                        Err(anyhow::anyhow!("accept failed: {err}")).fault(Fault::Unavailable)
                    };
                    let shown = &owner;
                    let serving = async {
                        match listen {
                            podnet::vnet::proxy::ProxyListen::Tcp(addr) => {
                                let listener = podnet::net::bind_tcp(addr).await?;
                                let local = format!("tcp://{}", listener.local_addr()?);
                                listens(&name, &local, json, shown);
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
                                listens(&name, &local, json, shown);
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
                    };
                    owner.run(serving).await
                }
            }
        }
        RelayCommand::Status(args) => status::status(&dir, relay, args).await,
        RelayCommand::Stop { name } => stop::stop(&dir, &name).await,
    }
}

/// Say that the listener `local` of `name` is ready.
fn listens(name: &str, local: &str, json: bool, owner: &Owner) {
    if json {
        ready_line();
    } else {
        println!("podnet: relay    {name} -> {local}");
    }
    let doc = serde_json::json!({ "pair": name, "listen": local });
    podnet::detach::arm_stop();
    owner.show(&doc);
    podnet::detach::ready(doc);
}

/// The ready document in the foreground goes to stdout as one JSON line (#631).
fn ready_line() {
    podnet::detach::foreground::on_ready(|doc| {
        let mut doc = doc.clone();
        doc["event"] = "ready".into();
        println!("{}", podnet::status::stamped(doc));
    });
}

/// Print the ready document of a node, and each renewal of its pair, as one JSON
/// line on stdout. A detached child has its stdout for its parent.
fn say_change(change: Change, doc: &serde_json::Value) {
    if podnet::detach::is_child() {
        return;
    }
    let (event, mut doc) = match change {
        Change::Ready => ("ready", podnet::instances::envelope(doc.clone())),
        Change::Renewed => ("renewed", board::renewal(doc)),
        Change::Other => return,
    };
    doc["event"] = event.into();
    println!("{}", podnet::status::stamped(doc));
}

/// How long a node that is stopped can take for the end of its sessions.
const LEAVES: Duration = Duration::from_secs(5);

/// The word that tells the node of `setup` to leave.
fn leave_of(setup: &mut NodeSetup) -> watch::Sender<bool> {
    let (say, leave) = watch::channel(false);
    setup.leave = Some(leave);
    say
}

/// Run `node` until it ends, or until a stop signal or `--run-for`. The node then
/// ends its sessions, so that no operator waits for it. A node that was at no way
/// before the end of `--run-for` gives 124.
async fn until_stop(
    node: impl std::future::Future<Output = Result<()>>,
    leave: watch::Sender<bool>,
    run_for: Option<u64>,
) -> Result<()> {
    let mut node = Box::pin(node);
    tokio::select! {
        result = &mut node => return result,
        () = sleep_or_signal(run_for) => {}
    }
    let over = deadline_of(run_for).is_some_and(|at| tokio::time::Instant::now() >= at);
    if over && !podnet::detach::was_ready() {
        return Err(crate::cli::start::never_up("relay node", run_for));
    }
    leave.send_replace(true);
    let _ = tokio::time::timeout(LEAVES, node).await;
    Ok(())
}

/// The mode that the flags force; none: the pair says it.
fn forced(resume: bool, plain: bool) -> Option<bool> {
    match (resume, plain) {
        (true, _) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    }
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

trait RelayIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> RelayIo for T {}
