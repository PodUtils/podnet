//! `podnet link listen`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use clap::Args;
use tokio::sync::Semaphore;

use pod_identity::PublicKey;
use podnet::hello;
use podnet::identity::{self, AllowList, Grant, Identity};
use podnet::link::{Link, Settings};
use podnet::link_announce::{self as announce, Guard, Mesh};
use podnet::link_ctl::{Hub, Slot};
use podnet::mesh_announce::INTERVAL_MS;
use podnet::session::ladder::Gate;

use super::services::{services_of, Seal, ServiceArgs, Services, Streams};
use super::CarrierArgs;
use crate::cli::opts::DetachArgs;
use crate::cli::signals::shutdown_signal;

/// The most links that a listener serves at one time.
const MAX_LINKS: usize = 64;

/// The first pause after a failed accept, and the longest (GitHub #944).
const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(5);

/// The pause after a failed accept: [`FIRST_PAUSE`] after a good accept
/// (`None`), two times the last pause after a failure, at most
/// [`LONGEST_PAUSE`]. A door that fails each time does not spin.
fn pause_after(last: Option<Duration>) -> Duration {
    last.map_or(FIRST_PAUSE, |p| (p * 2).min(LONGEST_PAUSE))
}

#[derive(Args, Debug)]
pub(crate) struct ListenArgs {
    /// The address, in the form of the carrier: a path or `unix:PATH` for `unix`, a name for
    /// `memory`, `IP:PORT` for `tcp`. A query can follow the address:
    /// `ADDRESS?key=value&key=value` (keys: carrier, tls, retry, lb, compress,
    /// pad, profile, firstflight, mtu, maxhops, poll, window, name). `pad`,
    /// `compress`, `profile` and `firstflight` need --seal; a key with no
    /// effect, a repeated key, an unknown key or a secret key (password, key,
    /// token, identity) exits 64. No message shows a value.
    #[arg(value_name = "ADDRESS")]
    pub(crate) address: String,
    #[command(flatten)]
    pub(crate) carrier: CarrierArgs,
    #[command(flatten)]
    pub(crate) resume: super::resume::ResumeArgs,
    /// The allow list: a file with one peer on each line, 4096 lines at most. A
    /// peer is the fingerprint that `podnet link status` shows, a `SHA256:`
    /// fingerprint, or a key in hex. The list is default deny: a peer that it
    /// does not hold gets exit 77. The file must not be writable by others
    /// (else exit 71); a missing file exits 66. A line can end in a grant:
    /// `services=NAME,NAME` (64 names at most, or `*`) and `forward=yes`. A
    /// bare key has every service and forwarding. With an option, what it does
    /// not name is denied; a refused stream is counted in `link status` and the
    /// link stays up.
    #[arg(long, value_name = "FILE", required = true)]
    pub(crate) allow: PathBuf,
    /// Where the streams of the service `raw` go: `host:port` or
    /// `unix:/path`. It is the same as `--service raw=TARGET`. The bytes
    /// pass with no framing, and half-close goes both ways. Without a
    /// service, the listener refuses each stream (the opener exits 69).
    #[arg(long, value_name = "TARGET")]
    pub(crate) to: Option<String>,
    #[command(flatten)]
    pub(crate) services: ServiceArgs,
    /// The control socket (mode 0600, with the token file PATH.token). The
    /// default is `link-PID-NONCE.ctl` in the run directory of podnet. The ready
    /// document names it. `podnet link status` reads it.
    #[arg(long, value_name = "PATH")]
    pub(crate) control: Option<PathBuf>,
    /// Print the ready document as one line of JSON in place of the text.
    #[arg(long)]
    pub(crate) json: bool,
    /// Send and take signed route announcements on each link (the service
    /// `announce`, each 10 s): this end tells its peer its neighbours and its
    /// services, and learns the routes of the peer. The control socket shows
    /// the routes with the verb `routes`. The name `announce` cannot be a
    /// --service with this flag. The peer must run it too. A node forwards the
    /// announcements of others. A stream that a peer sends for another node
    /// goes to the next hop of the best route (`link dial --node`). The name
    /// `fwd` cannot be a --service with this flag.
    #[arg(long)]
    pub(crate) announce: bool,
    /// With --announce: the cost of each link, 1 to 4294967295. Without it,
    /// the cost is the RTT of the link in ms (10 until it is known).
    #[arg(long, value_name = "COST", requires = "announce", value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) announce_weight: Option<u32>,
    #[command(flatten)]
    pub(crate) detach: DetachArgs,
}

/// The mode of the socket file of the unix carrier, as `0600`.
fn mode_of(carrier: &str, address: &str) -> Option<String> {
    use std::os::unix::fs::PermissionsExt as _;
    if carrier != "unix" {
        return None;
    }
    let meta = std::fs::symlink_metadata(address).ok()?;
    Some(format!("{:04o}", meta.permissions().mode() & 0o7777))
}

pub(crate) async fn listen(mut args: ListenArgs) -> Result<()> {
    let (address, plan) = super::resume::prepare(&args.address, &mut args.carrier, &args.resume)?;
    args.address = address;
    let carrier = super::open_carrier(&args.carrier)?;
    let services: Services = Arc::new(services_of(
        args.to.as_deref(),
        &args.services,
        args.announce,
    )?);
    let allow = AllowList::read(&args.allow)?;
    let me = Arc::new(identity::create(&identity::default_dir()?)?);
    let mut entry = match &plan {
        None => Entry::One(super::listen_door(carrier, &args.address, &me, &allow).await?),
        Some(plan) => Entry::Many(super::resume::listen(plan, &args.carrier, &me, &allow).await?),
    };
    let address = match &entry {
        Entry::One(door) => door.address(),
        Entry::Many(doors) => doors.address_of(&args.carrier.carrier),
    };
    let mode = mode_of(&args.carrier.carrier, &address);
    let hub = Hub::new(&me.fingerprint());
    hub.reserve(services.keys());
    let mesh = args.announce.then(|| {
        let names = services.keys().cloned().collect();
        let mesh = Mesh::new(me.clone(), names, announce::now_ms());
        hub.attach_mesh(mesh.clone());
        mesh
    });
    let control = super::start_control(&hub, args.control.as_deref())?;
    let carriers = match &entry {
        Entry::One(_) => Vec::new(),
        Entry::Many(doors) => doors.addresses.clone(),
    };
    // T-720: each door is a local listener, in the order of the list.
    let listens: Vec<&str> = match carriers.is_empty() {
        true => vec![address.as_str()],
        false => carriers.iter().map(|(_, a)| a.as_str()).collect(),
    };
    let doc = serde_json::json!({
        "carrier": args.carrier.carrier,
        "resume_s": plan.as_ref().map(|p| p.window.as_secs()),
        "carriers": carriers.iter().map(|(c, a)| serde_json::json!({"carrier": c, "address": a})).collect::<Vec<_>>(),
        "address": address,
        "listen": address,
        "listens": listens,
        "mode": mode,
        "fingerprint": me.fingerprint(),
        "allow": allow.len(),
        "to": args.to,
        "services": services.iter().map(|(n, t)| (n.clone(), t.to_string())).collect::<BTreeMap<_, _>>(),
        "control": control.as_ref().map(|c| c.path().display().to_string()),
    });
    // A stop signal after the ready line starts the clean shutdown.
    podnet::detach::arm_stop();
    if args.json {
        // T-451: the ready document in the foreground is a `ready` event.
        let mut line = doc.clone();
        line["event"] = "ready".into();
        println!("{}", podnet::status::stamped(line));
    } else {
        let shown = match &mode {
            Some(mode) => format!("{address} (mode {mode})"),
            None => address.clone(),
        };
        println!("podnet: link listening  {} {shown}", args.carrier.carrier);
        for (carrier, at) in carriers.iter().skip(1) {
            println!("podnet: link listening  {carrier} {at}");
        }
        if let Some(plan) = &plan {
            println!("podnet: resume window   {} s", plan.window.as_secs());
        }
        println!("podnet: fingerprint     {}", me.fingerprint());
        println!("podnet: allow list      {} entries", allow.len());
        if let Some(control) = &control {
            println!(
                "podnet: control socket  {} (mode 0600)",
                control.path().display()
            );
        }
    }
    podnet::detach::ready(doc);
    let slots = Arc::new(Semaphore::new(MAX_LINKS));
    let settings = args.carrier.link_settings();
    let mut pause = None;
    loop {
        let Ok(slot) = slots.clone().acquire_owned().await else {
            return Ok(());
        };
        let held = |carrier: String, address: String| Held {
            me: me.clone(),
            allow: allow.clone(),
            services: services.clone(),
            hub: hub.clone(),
            carrier,
            address,
            mesh: mesh.clone(),
            weight: args.announce_weight,
            seal: args.carrier.record.clone(),
            session: None,
        };
        let door = match &mut entry {
            Entry::One(door) => door,
            Entry::Many(doors) => {
                let taken = tokio::select! {
                    _ = shutdown_signal() => return Ok(()),
                    taken = doors.next() => taken,
                };
                let Some((name, accepted)) = taken else {
                    return Ok(());
                };
                let held = held(name.clone(), doors.address_of(&name));
                let gate = doors.gate.clone();
                tokio::spawn(async move {
                    resumed(&gate, &name, accepted, held, settings).await;
                    drop(slot);
                });
                continue;
            }
        };
        let accepted = tokio::select! {
            _ = shutdown_signal() => return Ok(()),
            accepted = door.accept_peer(settings) => accepted,
        };
        match accepted {
            Ok((link, proved)) => {
                pause = None;
                let held = held(args.carrier.carrier.clone(), address.clone());
                tokio::spawn(async move {
                    serve(link, proved, held).await;
                    drop(slot);
                });
            }
            Err(err) => {
                tracing::warn!(error = %podnet::exit::text(&err), "a peer could not connect");
                let wait = pause_after(pause);
                pause = Some(wait);
                tokio::select! {
                    _ = shutdown_signal() => return Ok(()),
                    _ = tokio::time::sleep(wait) => {}
                }
            }
        }
    }
}

/// The doors of a listener: one carrier, or the carriers of --resume.
enum Entry {
    One(podnet::link::Door),
    Many(super::resume::Doors),
}

/// A carrier of a door of --resume: a new session gets its link, served
/// as each link; a resume joins its session.
async fn resumed(
    gate: &Gate,
    name: &str,
    accepted: pod_link::Accepted,
    mut held: Held,
    settings: Settings,
) {
    match gate.accept(name, accepted.io, settings).await {
        Ok(Some((link, status))) => {
            held.session = Some(status);
            serve(link, None, held).await;
        }
        Ok(None) => {}
        Err(err) => {
            tracing::warn!(error = %format!("{err:#}"), "a carrier could not join a session");
            held.hub
                .note_error(&format!("a carrier could not join a session: {err:#}"));
        }
    }
}

/// What the task of one link needs.
struct Held {
    me: Arc<Identity>,
    allow: AllowList,
    services: Services,
    hub: Arc<Hub>,
    carrier: String,
    address: String,
    mesh: Option<Arc<Mesh>>,
    weight: Option<u32>,
    seal: Option<podnet::link_record::Options>,
    /// The status of the resumable session of the link (--resume).
    session: Option<Arc<podnet::session::ladder::Status>>,
}

/// One link: the hello, then the streams. A carrier that proved the key of
/// the peer in its own handshake (`tcp`) needs no hello.
async fn serve(link: Link, proved: Option<PublicKey>, held: Held) {
    let link = Arc::new(link);
    let admitted = match proved {
        Some(key) => held.allow.check(&key).map(|()| key),
        None => hello::accept(&link, &held.me, held.allow.clone()).await,
    };
    let peer = match admitted {
        Ok(peer) => peer,
        Err(err) => {
            eprintln!("podnet: peer refused: {err:#}");
            held.hub.note_error(&format!("peer refused: {err:#}"));
            // The close sends what waits (the verdict of the hello) first.
            link.close().await;
            return;
        }
    };
    let shown = peer.display_fingerprint();
    println!("podnet: peer admitted   {shown}");
    let slot: Slot = held
        .hub
        .hold(link.clone(), peer, &held.carrier, &held.address, "listener");
    if let Some(status) = held.session.clone() {
        slot.attach_session(status);
    }
    // The guard stops the announcements and ends the route of the peer.
    let grant = held.allow.grant(&peer).unwrap_or_else(Grant::closed);
    let _guard = held
        .mesh
        .as_ref()
        .map(|mesh| Guard::start(mesh, &link, peer, held.weight, INTERVAL_MS));
    let streams = Streams {
        hub: held.hub.clone(),
        services: held.services.clone(),
        grant,
        peer,
        shown: shown.clone(),
        mesh: held
            .mesh
            .clone()
            .map(|mesh| (mesh, link.clone(), held.weight)),
        seal: held.seal.clone().map(|options| Seal {
            me: held.me.clone(),
            allow: held.allow.clone(),
            options,
        }),
    };
    while let Ok(stream) = link.accept().await {
        streams.spawn(stream, &slot);
    }
    // A split session names the half whose loss ended it (T-302).
    match podnet::link_split::lost(&link) {
        Some(why) => eprintln!("podnet: peer gone       {shown}: {why}"),
        None => println!("podnet: peer gone       {shown}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GitHub #944: the pause after each failed accept in a row, and after a
    /// good accept.
    #[test]
    fn the_pause_after_a_failed_accept_grows_and_has_a_limit() {
        let ms = Duration::from_millis;
        let cases = [
            (None, ms(100)),
            (Some(ms(100)), ms(200)),
            (Some(ms(1600)), ms(3200)),
            (Some(ms(3200)), ms(5000)),
            (Some(ms(5000)), ms(5000)),
        ];
        for (last, want) in cases {
            assert_eq!(pause_after(last), want, "{last:?}");
        }
    }
}
