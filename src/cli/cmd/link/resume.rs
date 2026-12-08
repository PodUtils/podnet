//! `--resume` of `link dial`, `link connect` and `link listen` (T-685,
//! T-686): the link over the resumable session of `pod-session`, over one
//! carrier or a list of carriers (`podnet::session::ladder`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use clap::Args;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use pod_identity::PublicKey;
use pod_link::Accepted;
use podnet::carriers;
use podnet::exit::{self, Fault};
use podnet::identity::{AllowList, Identity};
use podnet::link::Link;
use podnet::session::ladder::{self, Gate, Ladder, Rung, Say, Status};
use podnet::session::{self, SessionEnd};

use super::CarrierArgs;

/// How often a listener forgets the sessions whose window ended.
const EXPIRE_EVERY: Duration = Duration::from_secs(30);
/// How long a dialer waits for the end of its session after the link.
const FINISH_WAIT: Duration = Duration::from_secs(5);

#[derive(Args, Debug, Clone, Default)]
pub(crate) struct ResumeArgs {
    /// Run the link over a resumable session. After the loss of the
    /// carrier, the session waits up to WINDOW for a new carrier. The
    /// streams then go on with no byte lost and no new session. WINDOW is N,
    /// Ns, Nm or Nh (seconds, minutes, hours), from 10m to 72h; --resume
    /// with no value is 10m. A window out of the range exits 64. Give it
    /// at both ends: with --resume at one end only, the dialer exits 69.
    /// With a list in --carrier (tcp,ws,dns) the first
    /// carrier opens the session, and a resume takes the cheapest carrier
    /// that answers: the cost class of `link carriers`, then the order of
    /// the list. When the window ends, the dialer exits 69.
    #[arg(
        long,
        value_name = "WINDOW",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "10m",
        conflicts_with_all = ["up_carrier", "down_carrier"]
    )]
    pub(crate) resume: Option<String>,
    /// With --resume and a list in --carrier: the address of a carrier
    /// that is not the first, in the form of that carrier. Give it once
    /// for each of those carriers.
    #[arg(
        long = "address",
        id = "carrier_address",
        value_name = "CARRIER=ADDRESS",
        requires = "resume"
    )]
    pub(crate) addresses: Vec<String>,
}

/// The carriers and the window of a resumable link.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub(super) window: Duration,
    /// Each carrier and its address, in the order of the list.
    rungs: Vec<(String, String)>,
}

fn usage(why: String) -> anyhow::Error {
    exit::fault(Fault::Usage, anyhow!(why))
}

/// The carriers of a value of --carrier. A value with `:` is one carrier
/// with its address (`serial:PATH,BAUD`, `hf:PATH,BPS`): its comma is not a
/// list. Else a comma splits a list of names (T-686).
fn carrier_names(value: &str) -> Vec<String> {
    if value.contains(':') {
        return vec![value.trim().to_string()];
    }
    value.split(',').map(|n| n.trim().to_string()).collect()
}

/// Split the query off `address` (as `apply_query`) and, with --resume,
/// make the plan of the session: the window, and each carrier of the list
/// of --carrier with its address. A list without --resume, a carrier with
/// no address, an address of a carrier that is not in the list and a
/// window out of its range exit 64. No message shows an address.
pub(super) fn prepare(
    address: &str,
    carrier: &mut CarrierArgs,
    resume: &ResumeArgs,
) -> Result<(String, Option<Plan>)> {
    let names = carrier_names(&carrier.carrier);
    let Some(window) = &resume.resume else {
        if names.len() > 1 {
            return Err(usage(
                "--carrier: a list of carriers needs --resume".to_string(),
            ));
        }
        return Ok((super::apply_query(address, carrier)?, None));
    };
    let window = session::parse_window(window)?;
    if names.iter().any(String::is_empty) {
        return Err(usage("--carrier: the list has an empty name".to_string()));
    }
    for (i, name) in names.iter().enumerate() {
        if names[..i].contains(name) {
            return Err(usage(format!("--carrier: {name} is in the list twice")));
        }
    }
    carrier.carrier.clone_from(&names[0]);
    let base = super::apply_query(address, carrier)?;
    let first = carrier.spec_address.clone().unwrap_or_else(|| base.clone());
    let mut rungs = vec![(carrier.carrier.clone(), first)];
    let mut given = BTreeMap::new();
    for pair in &resume.addresses {
        let Some((name, at)) = pair.split_once('=') else {
            return Err(usage("--address: give CARRIER=ADDRESS".to_string()));
        };
        if !names[1..].iter().any(|n| n == name) {
            return Err(usage(format!(
                "--address {name}=: {name} is not a carrier after the first of --carrier"
            )));
        }
        if given.insert(name.to_string(), at.to_string()).is_some() {
            return Err(usage(format!("--address {name}=: given twice")));
        }
    }
    for name in &names[1..] {
        let Some(at) = given.remove(name) else {
            return Err(usage(format!(
                "--carrier {name}: give --address {name}=ADDRESS"
            )));
        };
        super::check_half(name, carrier)?;
        let at = carriers::unix_path(name, &at);
        carriers::check_address(name, &at)?;
        rungs.push((name.clone(), at));
    }
    Ok((base, Some(Plan { window, rungs })))
}

/// The lines of the session go to stderr.
fn say() -> Say {
    Arc::new(|line: &str| eprintln!("podnet: {line}"))
}

/// The carrier of each rung of `plan`. The `tcp` rungs dial through `via`
/// (the chain of --egress), when there is one.
fn rungs(
    plan: &Plan,
    args: &CarrierArgs,
    me: &Identity,
    allow: &AllowList,
    via: Option<Arc<dyn podnet::network::Dial>>,
) -> Result<Vec<Rung>> {
    let options = args.options();
    plan.rungs
        .iter()
        .map(|(name, at)| {
            let way = via.clone().filter(|_| name == "tcp");
            let carrier = podnet::link_split::half(name, &args.tune, me, allow, &options, way)?;
            Ok(Rung::new(name, at, carrier))
        })
        .collect()
}

/// A link that a dialer opened: over a carrier, or over a resumable
/// session, with its status and the task of its layer. Keep the task
/// while the link is in use.
pub(super) struct Dialed {
    pub(super) link: Link,
    pub(super) peer: PublicKey,
    pub(super) session: Option<(Arc<Status>, SessionEnd)>,
}

/// Dial the listener: as `dial_peer` with no plan; else open a session
/// over the first carrier of the plan, run the link over it, and prove the
/// keys with the hello above it.
pub(super) async fn dial(
    plan: Option<&Plan>,
    args: &CarrierArgs,
    address: &str,
    me: &Identity,
    allow: AllowList,
    via: Option<Arc<dyn podnet::network::Dial>>,
) -> Result<Dialed> {
    let Some(plan) = plan else {
        let carrier = super::open_carrier(args)?;
        let settings = args.link_settings();
        let (link, peer) = super::dial_peer(carrier, address, me, allow, via, settings).await?;
        return Ok(Dialed {
            link,
            peer,
            session: None,
        });
    };
    let ladder = Ladder::new(rungs(plan, args, me, &allow, via)?, plan.window, say())?;
    let status = ladder.status();
    let under = (plan.window, args.link_profile);
    let opened = ladder::dial_under(ladder, under, args.link_settings()).await?;
    let (link, end) = opened.into_parts();
    match podnet::hello::dial(&link, me, allow).await {
        Ok(peer) => Ok(Dialed {
            link,
            peer,
            session: Some((status, end)),
        }),
        Err(e) => {
            link.close().await;
            Err(e)
        }
    }
}

/// After the link closed: the end of its session. The window that ended
/// exits 69; a session that does not end in 5 s is not an error.
pub(super) async fn finish(end: Option<SessionEnd>) -> Result<()> {
    let Some(end) = end else {
        return Ok(());
    };
    match tokio::time::timeout(FINISH_WAIT, end.finish()).await {
        Ok(result) => result,
        Err(_) => Ok(()),
    }
}

/// The doors of a listener with --resume: one for each carrier of the
/// plan, and the gate that takes their carriers into sessions.
pub(super) struct Doors {
    pub(super) gate: Arc<Gate>,
    /// Each carrier and the address of its door, in the order of the list.
    pub(super) addresses: Vec<(String, String)>,
    taken: mpsc::Receiver<(String, Accepted)>,
    tasks: Vec<JoinHandle<()>>,
}

impl Doors {
    /// The next carrier that a door took, with the name of its carrier.
    pub(super) async fn next(&mut self) -> Option<(String, Accepted)> {
        self.taken.recv().await
    }

    /// The address of the door of the carrier `name`.
    pub(super) fn address_of(&self, name: &str) -> String {
        self.addresses
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, a)| a.clone())
            .unwrap_or_default()
    }
}

impl Drop for Doors {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Listen at the address of each carrier of `plan`. A door that cannot
/// open exits as its carrier (64, 69 or 77).
pub(super) async fn listen(
    plan: &Plan,
    args: &CarrierArgs,
    me: &Identity,
    allow: &AllowList,
) -> Result<Doors> {
    let mut opened = Vec::new();
    for (name, at) in &plan.rungs {
        let carrier = podnet::link_split::half(name, &args.tune, me, allow, &args.options(), None)?;
        let door = podnet::link::listen(&*carrier, at)
            .await
            .map_err(|err| super::bind_words(name, err, at))?;
        opened.push((name.clone(), carrier, door));
    }
    let (sent, taken) = mpsc::channel(64);
    let (mut addresses, mut tasks) = (Vec::new(), Vec::new());
    for (name, carrier, mut door) in opened {
        addresses.push((name.clone(), door.address()));
        let sent = sent.clone();
        tasks.push(tokio::spawn(async move {
            // The door lives while its carrier lives: the drop of the
            // `memory` carrier closes its door (T-720).
            let _carrier = carrier;
            loop {
                match door.accept_io().await {
                    Ok(accepted) => {
                        if sent.send((name.clone(), accepted)).await.is_err() {
                            return;
                        }
                    }
                    Err(err) => {
                        tracing::warn!(carrier = %name, error = %format!("{err:#}"), "a peer could not connect");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }));
    }
    let gate = Gate::under(plan.window, args.link_profile, say());
    let expiring = gate.clone();
    tasks.push(tokio::spawn(async move {
        loop {
            tokio::time::sleep(EXPIRE_EVERY).await;
            expiring.far().expire().await;
        }
    }));
    Ok(Doors {
        gate,
        addresses,
        taken,
        tasks,
    })
}

#[cfg(test)]
mod tests {
    /// T-686: a carrier with its address keeps its comma; a list of names
    /// splits on each comma.
    #[test]
    fn a_carrier_with_an_address_is_not_a_list() {
        let cases: [(&str, &[&str]); 6] = [
            ("tcp", &["tcp"]),
            ("tcp,ws", &["tcp", "ws"]),
            ("quic, tcp ,serial", &["quic", "tcp", "serial"]),
            ("serial:/dev/pts/3,1200", &["serial:/dev/pts/3,1200"]),
            ("hf:/dev/ttyUSB1,300", &["hf:/dev/ttyUSB1,300"]),
            ("tcp,", &["tcp", ""]),
        ];
        for (value, want) in cases {
            assert_eq!(super::carrier_names(value), want, "{value}");
        }
    }
}
