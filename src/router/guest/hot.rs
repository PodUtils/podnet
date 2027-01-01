//! The guest wires of a router that runs (T-633): the registry of the
//! guests, and the verbs `add-guest` and `remove-guest` of the control
//! socket. Each guest has its own wire (a `unix:` wire is its own
//! `SOCK_SEQPACKET` socket) and its own pump. A verb starts or stops one
//! pump; the pumps and the flows of the other guests go on.

use std::sync::{Arc, Mutex};

use anyhow::Result;
use futures::FutureExt as _;
use serde_json::Value;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::policy::{GuestNets, Keys, Policy};
use super::{names, GuestConfig, Opened, RouterGuest, WireSpec};
use crate::router::board::Asks;
use crate::router::carry::Fallback;
use crate::router::control::Answer;
use crate::router::user_rules::Keep;
use crate::router::Router;

/// What the registry keeps of the keys of a guest: its name and its policy
/// (T-634).
#[derive(Clone)]
pub struct Spec {
    pub name: Option<String>,
    pub policy: Arc<Policy>,
}

impl Spec {
    /// The spec of `config` in the registry `guests`. `what` names the
    /// guest in an error. `keep` is the place of its fake addresses.
    pub fn new(what: &str, config: &GuestConfig, guests: &Guests, keep: &Keep) -> Result<Spec> {
        let (_, net) = config.check(what)?;
        let keys = Keys::parse(what, config)?;
        Ok(Spec {
            name: config.name.clone(),
            policy: Arc::new(Policy::with(keys, net, guests.nets.clone(), || {
                names::open(what, config, keep)
            })),
        })
    }
}

/// One guest of the registry.
struct Entry {
    id: u64,
    guest: Arc<RouterGuest>,
    spec: Spec,
    /// The task of the pump; `None` until the wire is open.
    task: Option<JoinHandle<()>>,
}

/// The guests of a router: the guests of the file, and the guests that
/// `add-guest` added.
#[derive(Default)]
pub struct Guests {
    pub(in crate::router) routes: std::sync::OnceLock<Arc<super::absent::Routes>>,
    list: Mutex<Vec<Entry>>,
    next: Mutex<u64>,
    /// The net of each guest: a flow of a guest to one of them is refused.
    nets: Arc<GuestNets>,
    /// The flows of the guests and the doors that went.
    pub(in crate::router) gone: crate::router::carry::Gone,
    /// The events of the router.
    pub(in crate::router) events: Arc<crate::router::events::Events>,
    /// Woken at each change of a guest ([`crate::router::live::Live::changed`]).
    pub(in crate::router) changed: Arc<tokio::sync::Notify>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Guests {
    /// Put `guest` in the registry; the id of the entry.
    pub(in crate::router) fn insert(&self, guest: Arc<RouterGuest>, spec: Spec) -> u64 {
        let id = {
            let mut next = lock(&self.next);
            *next += 1;
            *next
        };
        if let Some(routes) = self.routes.get() {
            let _ = spec.policy.absent.routes.set(routes.clone());
        }
        self.nets.add(id, guest.net);
        guest.life.set_changed(self.changed.clone());
        let names = serde_json::json!({ "name": spec.name, "wire": guest.wire.to_string() });
        guest.life.set_events(self.events.clone(), names);
        lock(&self.list).push(Entry {
            id,
            guest,
            spec,
            task: None,
        });
        id
    }

    fn started(&self, id: u64, task: JoinHandle<()>) {
        match lock(&self.list).iter_mut().find(|e| e.id == id) {
            Some(entry) => entry.task = Some(task),
            // The guest went while its wire opened.
            None => task.abort(),
        }
    }

    /// Remove the entry `id` and stop its pump; the task, to join.
    fn drop_id(&self, id: u64) -> Option<(Arc<RouterGuest>, Option<JoinHandle<()>>)> {
        let mut list = lock(&self.list);
        let at = list.iter().position(|e| e.id == id)?;
        let entry = list.remove(at);
        self.nets.remove(id);
        self.gone.keep(entry.guest.ledger.clone());
        if let Some(task) = &entry.task {
            task.abort();
        }
        Some((entry.guest, entry.task))
    }

    /// The listeners of the guests now: each unix wire and each bound
    /// published listener.
    pub(in crate::router) fn listeners(&self) -> usize {
        lock(&self.list)
            .iter()
            .map(|e| {
                let wire = matches!(e.guest.wire, WireSpec::Unix(_) | WireSpec::UnixEth(_));
                usize::from(wire && e.task.is_some()) + e.guest.life.bound()
            })
            .sum()
    }

    pub(in crate::router) fn for_probe(&self) -> Vec<(String, Arc<RouterGuest>, bool)> {
        lock(&self.list)
            .iter()
            .map(|e| {
                (
                    e.spec
                        .name
                        .clone()
                        .unwrap_or_else(|| e.guest.wire.to_string()),
                    e.guest.clone(),
                    e.spec.policy.fake_dns(),
                )
            })
            .collect()
    }

    /// Each guest now.
    pub(in crate::router) fn all(&self) -> Vec<Arc<RouterGuest>> {
        lock(&self.list).iter().map(|e| e.guest.clone()).collect()
    }

    /// Stop the pump of each guest; the tasks.
    pub(in crate::router) fn halt(&self) -> Vec<JoinHandle<()>> {
        lock(&self.list)
            .iter_mut()
            .filter_map(|e| e.task.take())
            .collect()
    }

    /// The id of the guest with the wire or the name `key`.
    fn find(&self, key: &Key) -> Option<u64> {
        lock(&self.list)
            .iter()
            .find(|e| match key {
                Key::Wire(wire) => e.guest.wire == *wire,
                Key::Name(name) => e.spec.name.as_deref() == Some(name.as_str()),
            })
            .map(|e| e.id)
    }

    /// The policy of `guest`; `None` when it is not in the registry now.
    pub fn policy_of(&self, guest: &Arc<RouterGuest>) -> Option<Arc<Policy>> {
        let list = lock(&self.list);
        let entry = list.iter().find(|e| Arc::ptr_eq(&e.guest, guest))?;
        Some(entry.spec.policy.clone())
    }

    /// The policy of the guest at `index` of the registry (the tests).
    #[cfg(test)]
    pub fn policy(&self, index: usize) -> Arc<Policy> {
        lock(&self.list)[index].spec.policy.clone()
    }

    pub(in crate::router) fn watch_host(&self) {
        self.nets.host.watch();
    }

    pub(in crate::router) fn host_addresses(&self) -> Vec<std::net::IpAddr> {
        self.nets.host.addresses()
    }

    /// The guests that run, in the order of their start.
    pub fn list(&self) -> Vec<Arc<RouterGuest>> {
        lock(&self.list).iter().map(|e| e.guest.clone()).collect()
    }

    /// The wire of the first guest with a layer that names the way `name`.
    pub(in crate::router) fn user_of(&self, name: &str) -> Option<String> {
        let guests = self.list();
        let user = guests.iter().find(|g| g.layers().uses(name))?;
        Some(user.wire.to_string())
    }

    /// The guest with the name `key`, else with this wire.
    pub(in crate::router) fn named(&self, key: &str) -> Option<Arc<RouterGuest>> {
        let list = lock(&self.list);
        let named = list.iter().find(|e| e.spec.name.as_deref() == Some(key));
        let one = named.or_else(|| list.iter().find(|e| e.guest.wire.to_string() == key))?;
        Some(one.guest.clone())
    }

    /// The first guest that is not in `known` and that has a layer with the way `name`.
    pub(in crate::router) fn user_beside(
        &self,
        name: &str,
        known: &std::collections::HashSet<&str>,
    ) -> Option<String> {
        let list = lock(&self.list);
        let keys = list.iter().map(|e| {
            let wire = || e.guest.wire.to_string();
            (e, e.spec.name.clone().unwrap_or_else(wire))
        });
        let mut others = keys.filter(|(_, key)| !known.contains(key.as_str()));
        others
            .find(|(e, _)| e.guest.layers().uses(name))
            .map(|(_, key)| key)
    }

    /// Write what is left of the files of each guest (its fake addresses, the
    /// copy of its user rules), at most until `until`.
    pub(in crate::router) async fn save(&self, until: tokio::time::Instant) {
        let guests: Vec<_> = lock(&self.list)
            .iter()
            .map(|e| (e.guest.clone(), e.spec.policy.clone()))
            .collect();
        for (guest, policy) in guests {
            while !(policy.close() & guest.layers().saved()) && tokio::time::Instant::now() < until
            {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }
    }

    /// The id and the status document of each guest, with its name.
    pub(in crate::router) fn rows(&self) -> Vec<(u64, Value)> {
        lock(&self.list)
            .iter()
            .map(|e| {
                let mut status = e.guest.status();
                status["name"] = e.spec.name.clone().into();
                status["policy"] = e.spec.policy.json();
                (e.id, status)
            })
            .collect()
    }

    /// The names of the ways of each guest.
    pub(in crate::router) fn asks(&self) -> Vec<Asks> {
        lock(&self.list)
            .iter()
            .map(|e| (e, e.guest.layers()))
            .map(|(e, layers)| Asks {
                id: e.id,
                names: serde_json::json!({
                    "name": e.spec.name,
                    "wire": e.guest.wire.to_string(),
                }),
                online: *e.guest.life.attached().borrow(),
                strict: e.guest.ledger.fallback() == Fallback::Reject,
                via: layers.via_name().to_string(),
                tailscale: layers.tailscale().map(str::to_string),
            })
            .collect()
    }
}

/// The wire of a guest, and the receiver that gets `()` when its pump
/// serves.
pub type Served = (String, oneshot::Receiver<()>);

/// The guest that `remove-guest` names.
enum Key {
    Wire(WireSpec),
    Name(String),
}

impl Router {
    /// Open the wire of each guest of the file and serve it on a task. A
    /// wire that does not open is the error of the call. A pump of the file
    /// that stops ends the router. Print a line for each guest.
    pub fn open_guests(&self, replace: bool) -> Result<()> {
        self.open_guests_at(replace).map(|_| ()).map_err(|(_, e)| e)
    }

    /// [`Router::open_guests`]; an error comes with the wire of its guest.
    /// For each guest, a receiver that gets `()` when its pump serves: its
    /// published listeners and its wire are in the reactor.
    pub fn open_guests_at(&self, replace: bool) -> Result<Vec<Served>, (String, anyhow::Error)> {
        let guests: Vec<(u64, Arc<RouterGuest>, Spec)> = lock(&self.live.guests.list)
            .iter()
            .map(|e| (e.id, e.guest.clone(), e.spec.clone()))
            .collect();
        let mut acks = Vec::new();
        for (id, guest, spec) in guests {
            let opened = guest
                .open(replace)
                .map_err(|e| crate::net::bind_fault_of(crate::net::Listener::Other, e))
                .map_err(|e| (guest.wire.to_string(), e))?;
            println!("podnet: route  {}", line(&guest, &spec));
            let (tx, rx) = oneshot::channel();
            acks.push((guest.wire.to_string(), rx));
            self.serve_guest(id, guest, spec.policy, opened, true, Some(tx));
        }
        Ok(acks)
    }

    /// Serve `guest` on the wire `opened` as a task of the entry `id`. When
    /// the pump stops, a guest of the file ends the router; a guest that
    /// was added leaves the registry.
    fn serve_guest(
        &self,
        id: u64,
        guest: Arc<RouterGuest>,
        policy: Arc<Policy>,
        opened: Opened,
        file: bool,
        ack: Option<oneshot::Sender<()>>,
    ) {
        let live = self.live.clone();
        let wire = guest.wire.to_string();
        let task = tokio::spawn(async move {
            let serve = guest.clone().serve_acked(opened, policy, ack);
            // A panic of the pump is a failure of the guest too.
            let text = match std::panic::AssertUnwindSafe(serve).catch_unwind().await {
                Ok(Ok(())) => return,
                Ok(Err(e)) => format!("{e:#}"),
                Err(_) => "the pump panicked".to_string(),
            };
            if file {
                live.fail(format!("the guest {wire}: {text}"));
            } else {
                eprintln!("podnet: route  guest {wire} stopped: {text}");
                // The guest goes, and the socket file of its wire with it.
                if live.guests.drop_id(id).is_some() {
                    if let WireSpec::Unix(path) | WireSpec::UnixEth(path) = &guest.wire {
                        crate::router::life::remove_socket_file(path);
                    }
                }
            }
        });
        self.live.guests.started(id, task);
    }

    /// Add a guest: the keys of a guest of the file. Its wire opens at once.
    pub(in crate::router) async fn add_guest(&self, body: Value) -> Result<(), Answer> {
        let config: GuestConfig = crate::router::keys::read(body)
            .map_err(|e| Answer::new(400, format!("the guest: {e}")))?;
        let _one = self.live.ops.lock().await;
        self.insert_guest(config).await
    }

    /// [`Router::add_guest`] in one turn of the changes.
    pub(in crate::router) async fn insert_guest(&self, config: GuestConfig) -> Result<(), Answer> {
        let (wire, _) = config
            .check("guest")
            .map_err(|e| Answer::new(400, format!("{e:#}")))?;
        if self.way_named(&config.via).is_none() {
            return Err(Answer::new(
                404,
                format!("via: {:?} is not a network or a group", config.via),
            ));
        }
        if self.live.guests.find(&Key::Wire(wire.clone())).is_some() {
            return Err(Answer::new(409, format!("{wire}: a guest has this wire")));
        }
        if let Some(name) = &config.name {
            if self.live.guests.find(&Key::Name(name.clone())).is_some() {
                return Err(Answer::new(409, format!("{name}: a guest has this name")));
            }
        }
        let keep = Keep::new(self.control.state_dir());
        let guest = RouterGuest::build("guest", &config, &self.ways_now(), &keep)
            .map(Arc::new)
            .map_err(|e| Answer::new(400, format!("{e:#}")))?;
        let spec = Spec::new("guest", &config, &self.live.guests, &keep)
            .map_err(|e| Answer::new(400, format!("{e:#}")))?;
        // The published listeners first, then the wire (P2): a port that
        // another process holds refuses the guest.
        let bound = super::life::bind_all(&guest.choice().publish).map_err(|(entry, e)| {
            Answer::new(502, format!("publish {}: {e}", super::life::shown(&entry)))
        })?;
        guest.life.hand(bound);
        let path = match &guest.wire {
            WireSpec::Unix(p) | WireSpec::UnixEth(p) => Some(p.clone()),
            _ => None,
        };
        let opened = guest
            .open(false)
            .map_err(|e| Answer::new(502, format!("{e:#}")))?;
        eprintln!("podnet: route  add-{}", line(&guest, &spec));
        let policy = spec.policy.clone();
        let id = self.live.guests.insert(guest.clone(), spec);
        self.say_far(&guest.who, self.far_of_guest(&guest), false);
        let (tx, rx) = oneshot::channel();
        self.serve_guest(id, guest.clone(), policy, opened, false, Some(tx));
        // The answer comes when the pump serves.
        let served = tokio::time::timeout(std::time::Duration::from_secs(5), rx).await;
        if !matches!(served, Ok(Ok(()))) {
            if let Some((_, Some(task))) = self.live.guests.drop_id(id) {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), task).await;
            }
            // The socket file that this call made goes.
            if let Some(path) = &path {
                crate::router::life::remove_socket_file(path);
            }
            return Err(Answer::new(
                502,
                format!("{}: the pump did not start", guest.wire),
            ));
        }
        Ok(())
    }

    /// Remove the guest that `body` names by its `wire` or its `name`. Its
    /// pump stops, its flows end, and the socket file of a `unix:` wire
    /// goes. The other guests are not cut.
    pub(in crate::router) async fn remove_guest(&self, body: &Value) -> Result<(), Answer> {
        let key = match (body["wire"].as_str(), body["name"].as_str()) {
            (Some(wire), None) => Key::Wire(
                wire.parse()
                    .map_err(|e| Answer::new(400, format!("wire: {e:#}")))?,
            ),
            (None, Some(name)) => Key::Name(name.to_string()),
            _ => {
                return Err(Answer::new(
                    400,
                    "give wire or name (a string), not both".into(),
                ))
            }
        };
        let _one = self.live.ops.lock().await;
        self.remove_key(&key).await
    }

    /// Remove the guest with the name `key`, else with this wire, in one turn of the
    /// changes.
    pub(in crate::router) async fn remove_guest_now(&self, key: &str) -> Result<(), Answer> {
        let named = Key::Name(key.to_string());
        let key = match (self.live.guests.find(&named), key.parse()) {
            (None, Ok(wire)) => Key::Wire(wire),
            _ => named,
        };
        self.remove_key(&key).await
    }

    async fn remove_key(&self, key: &Key) -> Result<(), Answer> {
        let shown = match key {
            Key::Wire(wire) => wire.to_string(),
            Key::Name(name) => name.clone(),
        };
        let (guest, task) = self
            .live
            .guests
            .find(key)
            .and_then(|id| self.live.guests.drop_id(id))
            .ok_or_else(|| Answer::new(404, format!("{shown}: no guest has this wire or name")))?;
        // The pump and its listeners end before the socket file goes.
        if let Some(task) = task {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), task).await;
        }
        guest
            .life
            .quiet(tokio::time::Instant::now() + std::time::Duration::from_secs(2))
            .await;
        if let WireSpec::Unix(path) | WireSpec::UnixEth(path) = &guest.wire {
            crate::router::life::remove_socket_file(path);
        }
        eprintln!(
            "podnet: route  remove-guest {}  tcp_dialed {}",
            guest.wire,
            guest
                .stats
                .tcp_dialed
                .load(std::sync::atomic::Ordering::Relaxed)
        );
        Ok(())
    }
}

/// The line of a guest that starts: `guest WIRE  net NET  via WAY`.
fn line(guest: &RouterGuest, spec: &Spec) -> String {
    let name = spec
        .name
        .as_ref()
        .map(|n| format!("  name {n}"))
        .unwrap_or_default();
    format!(
        "guest {}{name}  net {}/{}  via {}",
        guest.wire,
        guest.net.network,
        guest.net.prefix,
        guest.label()
    )
}
