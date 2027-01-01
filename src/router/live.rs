//! The doors and the networks of a router that run (T-327). The registry
//! holds each door with its counters and its tasks, and the networks that
//! the control socket added or removed. The verbs that change it are in
//! [`super::change`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use futures::FutureExt as _;
use podnet_netns::listen::ProxyListen;
use podnet_vnet::door::Door;
use tokio::task::JoinHandle;

use super::carry::{Ledger, Path, Sum};
use super::door_stats::DoorStats;
use super::{Router, RouterDoor};
use crate::network::{Target, Way};

/// One door of the registry.
pub struct Entry {
    id: u64,
    /// The address that the door listens on (the bound port, for port 0).
    pub listen: String,
    /// The label of the dial of the door.
    pub label: String,
    /// The network or the group of `via`.
    pub via: String,
    /// The layers of the rules of the door.
    pub layers: Arc<super::rules_layers::Layers>,
    /// The door itself: the counts of a full cap.
    door: Arc<Door>,
    pub stats: Arc<DoorStats>,
    ledger: Arc<Ledger>,
    dns_address: Option<std::net::SocketAddr>,
    socket_id: Option<(u64, u64)>,
    pub(super) tasks: Vec<JoinHandle<()>>,
    /// The UDP socket of its DNS door: its flows hold it too.
    pub(super) dns: Option<std::sync::Weak<tokio::net::UdpSocket>>,
}

/// The phase of the verbs that change the router: refused while it starts
/// and while it stops (`podnet route`), allowed in between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Open,
    Closing,
}

#[derive(Debug)]
struct Gate {
    phase: Phase,
    /// The verbs that run now.
    inflight: usize,
}

/// One verb that runs: it ends when this value drops.
pub struct Ticket(Arc<GateCell>);

struct GateCell {
    gate: Mutex<Gate>,
    wake: tokio::sync::Notify,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        lock(&self.0.gate).inflight -= 1;
        self.0.wake.notify_waiters();
    }
}

/// The first failure of a door of the file: it ends the router.
#[derive(Default)]
struct Failed {
    wake: tokio::sync::Notify,
    text: Mutex<Option<String>>,
}

/// The commit point of a start: one state, changed only from
/// [`Commit::PENDING`] by one compare-and-swap. `COMMITTED`: the start
/// passed it, and the router is ready. `ABANDONED`: the start fails, and no
/// ready file is renamed.
#[derive(Default)]
pub struct Commit(AtomicU8, AtomicU8);

/// The cause that abandoned a start: the first one (the one that made the
/// swap to ABANDONED).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// A stop request.
    Stop,
    /// The deadline of `--start-timeout`.
    Deadline,
    /// A door or a pump of the file failed.
    Task,
    /// A fault of the start itself (the writer of the ready file, a drop).
    Fault,
}

impl Cause {
    const ALL: [Cause; 4] = [Cause::Stop, Cause::Deadline, Cause::Task, Cause::Fault];
}

impl Commit {
    pub const PENDING: u8 = 0;
    pub const COMMITTED: u8 = 1;
    pub const ABANDONED: u8 = 2;

    pub fn state(&self) -> u8 {
        self.0.load(Ordering::SeqCst)
    }

    fn leave_pending(&self, to: u8) -> bool {
        self.0
            .compare_exchange(Self::PENDING, to, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    /// PENDING to ABANDONED with `cause`: the winner of the swap records
    /// its cause, so the first cause stays.
    fn abandon(&self, cause: Cause) -> bool {
        let won = self.leave_pending(Self::ABANDONED);
        if won {
            let n = Cause::ALL.iter().position(|c| *c == cause).unwrap_or(3) as u8 + 1;
            self.1.store(n, Ordering::SeqCst);
        }
        won
    }

    /// The cause that abandoned the start, if any.
    pub fn cause(&self) -> Option<Cause> {
        match self.1.load(Ordering::SeqCst) {
            0 => None,
            n => Cause::ALL.get(usize::from(n) - 1).copied(),
        }
    }
}

/// The registry of a router.
pub struct Live {
    /// One change at a time.
    pub(super) ops: tokio::sync::Mutex<()>,
    doors: Mutex<Vec<Entry>>,
    next: Mutex<u64>,
    /// The networks that the control socket added.
    nets: Mutex<HashMap<String, Way>>,
    /// The networks of the file that the control socket removed.
    gone: Mutex<HashSet<String>>,
    /// The guest wires that run (T-633).
    pub(super) guests: super::guest::hot::Guests,
    /// The tasks of the optional networks, by name.
    jobs: Mutex<HashMap<String, JoinHandle<()>>>,
    failed: Arc<Failed>,
    gate: Arc<GateCell>,
    commit: Commit,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Live {
    pub(super) fn new(doors: &[RouterDoor]) -> Live {
        let live = Live {
            ops: Default::default(),
            doors: Default::default(),
            next: Default::default(),
            nets: Default::default(),
            gone: Default::default(),
            guests: Default::default(),
            jobs: Default::default(),
            failed: Default::default(),
            commit: Commit::default(),
            gate: Arc::new(GateCell {
                gate: Mutex::new(Gate {
                    phase: Phase::Open,
                    inflight: 0,
                }),
                wake: Default::default(),
            }),
        };
        for d in doors {
            live.insert(d);
        }
        live
    }

    /// Put `door` in the registry; the id of the entry.
    pub(super) fn insert(&self, d: &RouterDoor) -> u64 {
        let id = {
            let mut next = lock(&self.next);
            *next += 1;
            *next
        };
        lock(&self.doors).push(Entry {
            id,
            listen: d.listen.to_string(),
            label: d.label.clone(),
            via: d.via.clone(),
            layers: d.layers.clone(),
            door: d.door.clone(),
            stats: d.stats.clone(),
            ledger: d.ledger.clone(),
            socket_id: None,
            dns_address: d.dns.as_ref().map(|(addr, _)| *addr),
            tasks: Vec::new(),
            dns: None,
        });
        id
    }

    /// Set the phase of the verbs that change the router.
    pub fn set_phase(&self, phase: Phase) {
        lock(&self.gate.gate).phase = phase;
        self.gate.wake.notify_waiters();
    }

    /// A verb that changes the router may run now: its ticket, or the
    /// answer 503 while the router starts or stops.
    pub(super) fn enter(&self) -> Result<Ticket, super::control::Answer> {
        let mut gate = lock(&self.gate.gate);
        match gate.phase {
            Phase::Open => {
                gate.inflight += 1;
                Ok(Ticket(self.gate.clone()))
            }
            Phase::Starting => Err(super::control::Answer::new(
                503,
                "the router is not ready yet".into(),
            )),
            Phase::Closing => Err(super::control::Answer::new(503, "the router stops".into())),
        }
    }

    /// Ends when the router begins to stop.
    pub(super) async fn closing(&self) {
        loop {
            let wait = self.gate.wake.notified();
            tokio::pin!(wait);
            // The waiter is in the list before the look at the phase.
            wait.as_mut().enable();
            if matches!(lock(&self.gate.gate).phase, Phase::Closing) {
                return;
            }
            wait.await;
        }
    }

    /// Wait until no verb runs, at most until `until`. True when none runs.
    pub async fn drained(&self, until: tokio::time::Instant) -> bool {
        loop {
            let wait = self.gate.wake.notified();
            if lock(&self.gate.gate).inflight == 0 {
                return true;
            }
            if tokio::time::timeout_at(until, wait).await.is_err() {
                return lock(&self.gate.gate).inflight == 0;
            }
        }
    }

    /// The first failure of a door or a guest of the file, if any.
    pub fn failure(&self) -> Option<String> {
        lock(&self.failed.text).clone()
    }

    /// The commit point: PENDING to COMMITTED, only while no task reported
    /// a failure and `go` (the stop request, the deadline) agrees, in one
    /// turn of the lock of the failures: each abandon takes the same lock.
    /// Else PENDING to ABANDONED. True when the start passed it.
    pub fn try_commit(&self, go: impl FnOnce() -> Option<Cause>) -> bool {
        let failed = lock(&self.failed.text);
        if failed.is_some() {
            self.commit.abandon(Cause::Task);
            return false;
        }
        if let Some(cause) = go() {
            self.commit.abandon(cause);
            return false;
        }
        self.commit.leave_pending(Commit::COMMITTED)
    }

    /// PENDING to ABANDONED (a stop, a deadline, a failure of the start),
    /// under the lock of the failures. False when the start passed its
    /// commit point first.
    pub fn abandon(&self, cause: Cause) -> bool {
        let _turn = lock(&self.failed.text);
        self.commit.abandon(cause)
    }

    /// The first cause that abandoned the start, if any.
    pub fn abandon_cause(&self) -> Option<Cause> {
        self.commit.cause()
    }

    /// The state of the commit point ([`Commit`]).
    pub fn commit_state(&self) -> u8 {
        self.commit.state()
    }

    /// Wake the waiter of a failure again: the start took the wake of a
    /// failure that came after the commit point, and the router that runs
    /// must see it.
    pub fn rewake(&self) {
        if lock(&self.failed.text).is_some() {
            self.failed.wake.notify_one();
        }
    }

    /// The listeners of each door now: the door and its DNS door (UDP and
    /// TCP).
    pub(super) fn door_listeners(&self) -> usize {
        lock(&self.doors)
            .iter()
            .map(|e| 1 + 2 * usize::from(e.dns.is_some()))
            .sum()
    }

    /// Woken at each change of the router: a peer, a verb of the control
    /// socket.
    pub fn changed(&self) -> Arc<tokio::sync::Notify> {
        self.guests.changed.clone()
    }

    /// Stop each door and each guest: the tasks that serve them, to join,
    /// and the DNS sockets that their flows can still hold.
    pub(super) fn halt(&self) -> Halted {
        let doors = std::mem::take(&mut *lock(&self.doors));
        let mut halted = Halted::default();
        for e in doors {
            halted.dns.extend(e.dns);
            halted.tasks.extend(e.tasks);
        }
        halted.tasks.extend(self.guests.halt());
        halted
            .tasks
            .extend(lock(&self.jobs).drain().map(|(_, job)| job));
        for task in &halted.tasks {
            task.abort();
        }
        halted
    }

    /// The door `id` listens on `listen` and runs `tasks`.
    pub(super) fn opened(
        &self,
        id: u64,
        listen: String,
        tasks: Vec<JoinHandle<()>>,
        dns: Option<std::sync::Weak<tokio::net::UdpSocket>>,
    ) {
        let socket_id = listen.strip_prefix("unix:").and_then(|p| {
            use std::os::unix::fs::MetadataExt;
            let meta = std::fs::symlink_metadata(p).ok()?;
            Some((meta.dev(), meta.ino()))
        });
        if let Some(e) = lock(&self.doors).iter_mut().find(|e| e.id == id) {
            e.listen = listen;
            e.socket_id = socket_id;
            e.tasks = tasks;
            if let Some(addr) = dns
                .as_ref()
                .and_then(|weak| weak.upgrade())
                .and_then(|udp| udp.local_addr().ok())
            {
                e.dns_address = Some(addr);
            }
            e.dns = dns;
        }
    }

    /// The door that listens on `listen`: remove it and stop its tasks.
    pub(super) fn take(&self, listen: &str) -> Option<Entry> {
        let mut doors = lock(&self.doors);
        let at = doors.iter().position(|e| e.listen == listen)?;
        let entry = doors.remove(at);
        self.guests.gone.keep(entry.ledger.clone());
        for task in &entry.tasks {
            task.abort();
        }
        Some(entry)
    }

    /// The flows of each door and each guest, also of the ones that went.
    pub(super) fn flow_sums(&self) -> BTreeMap<Path, Sum> {
        // The doors and the guests first: one that goes meanwhile counts.
        let ledgers = self.ledgers();
        let gone = self.guests.gone.sums(&ledgers);
        super::board::add_up(ledgers, gone)
    }

    pub(super) fn has_door(&self, listen: &str) -> bool {
        lock(&self.doors).iter().any(|e| e.listen == listen)
    }

    pub(super) fn drop_id(&self, id: u64) -> Option<Entry> {
        let mut doors = lock(&self.doors);
        let at = doors.iter().position(|e| e.id == id)?;
        let entry = doors.remove(at);
        self.guests.gone.keep(entry.ledger.clone());
        for task in &entry.tasks {
            task.abort();
        }
        Some(entry)
    }

    /// The keys of the policy of `guest`, as in its status.
    pub fn guest_policy(&self, guest: &Arc<super::guest::RouterGuest>) -> serde_json::Value {
        let policy = self.guests.policy_of(guest);
        policy.map_or(serde_json::Value::Null, |policy| policy.json())
    }

    pub(super) fn door_checks(&self) -> Vec<super::alive::DoorCheck> {
        lock(&self.doors)
            .iter()
            .map(|e| super::alive::DoorCheck {
                name: e.listen.clone(),
                door: e.door.clone(),
                dns: e.dns_address,
                socket_id: e.socket_id,
            })
            .collect()
    }

    /// The address and the layers of each door, in the order of [`Live::doors_json`].
    pub(super) fn door_layers(&self) -> Vec<(String, Arc<super::rules_layers::Layers>)> {
        let doors = lock(&self.doors);
        let rows = doors.iter().map(|e| (e.listen.clone(), e.layers.clone()));
        rows.collect()
    }

    /// The doors with their counters, for the status document.
    pub(super) fn doors_json(&self) -> Vec<serde_json::Value> {
        lock(&self.doors)
            .iter()
            .map(|e| {
                let mut v = e.stats.json();
                v["listen"] = e.listen.clone().into();
                v["via"] = e.label.clone().into();
                v["ended_for_new"] = e.door.ended_for_new().into();
                v["turned_away"] = e.door.turned_away().into();
                v["layers"] = e.layers.json();
                let strict = e.ledger.fallback() == super::carry::Fallback::Reject;
                v["fallback"] = super::carry::word(strict).into();
                v
            })
            .collect()
    }

    /// What uses the network `name`: a door or a guest, as text.
    pub(super) fn user_of(&self, name: &str) -> Option<String> {
        let door = lock(&self.doors)
            .iter()
            .find(|e| e.layers.uses(name))
            .map(|e| format!("the door {}", e.listen));
        door.or_else(|| {
            let wire = self.guests.user_of(name)?;
            Some(format!("the guest {wire}"))
        })
    }

    /// The door or the guest that uses the network `name`, except the guests of
    /// `known` (their names, else their wires).
    pub(super) fn user_beside(&self, name: &str, known: &HashSet<&str>) -> Option<String> {
        let doors = lock(&self.doors);
        let door = doors.iter().find(|e| e.layers.uses(name));
        let door = door.map(|e| format!("the door {}", e.listen));
        drop(doors);
        door.or_else(|| {
            let user = self.guests.user_beside(name, known)?;
            Some(format!("the guest {user}"))
        })
    }

    /// Read the labels of the doors again: a network has another fallback.
    pub(super) fn relabel(&self) {
        for e in lock(&self.doors).iter_mut() {
            e.label = e.layers.dial().label();
        }
    }

    /// The ledger of each door and each guest now.
    pub(super) fn ledgers(&self) -> Vec<Arc<Ledger>> {
        let mut all: Vec<_> = lock(&self.doors).iter().map(|e| e.ledger.clone()).collect();
        all.extend(self.guests.list().iter().map(|g| g.ledger.clone()));
        all
    }

    /// Keep the task of the optional network `name`: it ends at the halt.
    pub(super) fn keep_job(&self, name: &str, job: JoinHandle<()>) {
        lock(&self.jobs).insert(name.to_string(), job);
    }

    /// End the task of the optional network `name`.
    pub(super) async fn end_job(&self, name: &str) {
        let job = lock(&self.jobs).remove(name);
        if let Some(job) = job {
            job.abort();
            let _ = job.await;
        }
    }

    /// The layers of each door and each guest now.
    fn layers(&self) -> Vec<Arc<super::rules_layers::Layers>> {
        let doors = self.door_layers().into_iter().map(|(_, layers)| layers);
        let guests = self.guests.list();
        doors.chain(guests.iter().map(|g| g.layers())).collect()
    }

    /// Give the user rules of each door and guest the ways of now.
    pub(super) fn set_ways(&self, ways: &HashMap<String, Way>) {
        self.layers().iter().for_each(|one| one.set_ways(ways));
    }

    /// The same for the rules files of the operator.
    pub(super) fn set_rule_ways(&self, ways: &HashMap<String, Way>) {
        self.layers().iter().for_each(|one| one.set_rule_ways(ways));
    }

    pub(super) fn add_net(&self, name: &str, way: Way) {
        // A network of the file that went can come back.
        lock(&self.nets).insert(name.to_string(), way);
    }

    /// Forget the network `name` (added or of the file).
    pub(super) fn drop_net(&self, name: &str) {
        if lock(&self.nets).remove(name).is_none() {
            lock(&self.gone).insert(name.to_string());
        }
    }

    pub(super) fn live_names(&self) -> Vec<String> {
        lock(&self.nets).keys().cloned().collect()
    }

    pub(super) fn live_way(&self, name: &str) -> Option<Way> {
        lock(&self.nets).get(name).cloned()
    }

    pub(super) fn is_gone(&self, name: &str) -> bool {
        lock(&self.gone).contains(name)
    }

    /// End the router with `text`: a door or a guest of the file stopped.
    pub(super) fn fail(&self, text: String) {
        {
            let mut failed = lock(&self.failed.text);
            // The first failure stays.
            failed.get_or_insert(text);
            // Before the commit point, the failure ends the start; after
            // it, the failure ends the router that runs.
            self.commit.abandon(Cause::Task);
        }
        self.failed.wake.notify_one();
    }

    /// Run `serve` as a task of door `id`. A door of the file that fails
    /// ends the router; a door that was added only leaves the registry.
    pub(super) fn spawn(
        self: &Arc<Self>,
        id: u64,
        file: bool,
        kind: &'static str,
        serve: impl std::future::Future<Output = Result<()>> + Send + 'static,
    ) -> JoinHandle<()> {
        let live = self.clone();
        tokio::spawn(async move {
            #[cfg(debug_assertions)]
            super::alive::stall_for_test(kind).await;
            // A panic of the task is a failure of the door too.
            let text = match std::panic::AssertUnwindSafe(serve).catch_unwind().await {
                Ok(Ok(())) => return,
                Ok(Err(e)) => format!("{e:#}"),
                Err(_) => format!("the task of the {kind} panicked"),
            };
            if file {
                live.fail(text);
            } else {
                eprintln!("podnet: route  door stopped: {text}");
                // The door goes from the registry, and its socket file
                // with it.
                if let Some(entry) = live.drop_id(id) {
                    if let Some(path) = entry.listen.strip_prefix("unix:") {
                        super::life::remove_socket_file(std::path::Path::new(path));
                    }
                }
            }
        })
    }
}

impl Drop for Live {
    /// A router that is dropped with no halt leaves no try behind.
    fn drop(&mut self) {
        for job in lock(&self.jobs).values() {
            job.abort();
        }
    }
}

/// What [`Live::halt`] stopped.
#[derive(Default)]
pub(super) struct Halted {
    pub(super) tasks: Vec<JoinHandle<()>>,
    pub(super) dns: Vec<std::sync::Weak<tokio::net::UdpSocket>>,
}

impl Halted {
    /// Wait for each task and each DNS socket to end, at most until
    /// `until`. True when each one ended.
    pub(super) async fn join(self, until: tokio::time::Instant) -> bool {
        let mut all = true;
        for task in self.tasks {
            all &= tokio::time::timeout_at(until, task).await.is_ok();
        }
        for socket in self.dns {
            while socket.strong_count() > 0 {
                if tokio::time::Instant::now() >= until {
                    all = false;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
        all
    }
}

pub(super) type Serving = std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>>;

/// The UDP and the TCP listener of a DNS door.
pub(super) type DnsListeners = (Arc<tokio::net::UdpSocket>, tokio::net::TcpListener);

/// Bind `listen` and give back what serves it: the bound address and the
/// future of the accept loop.
pub(super) async fn bind(
    listen: &ProxyListen,
    door: Arc<Door>,
    replace: bool,
) -> Result<(ProxyListen, Serving)> {
    match listen {
        ProxyListen::Tcp(addr) => {
            let listener = tokio::net::TcpListener::bind(addr)
                .await
                .with_context(|| format!("door {addr}"))
                .map_err(crate::net::bind_fault)?;
            crate::net::loopback::check_listener(&listener, &format!("door {addr}"))?;
            let bound = ProxyListen::Tcp(listener.local_addr()?);
            Ok((bound, Box::pin(door.serve_tcp(listener))))
        }
        ProxyListen::Unix(path) => {
            crate::net::claim_socket_path(path, replace)?;
            let listener = podnet_netns::listen::bind_private(path)
                .with_context(|| format!("door unix:{}", path.display()))
                .map_err(crate::net::bind_fault)?;
            Ok((listen_clone(listen), Box::pin(door.serve_unix(listener))))
        }
    }
}

fn listen_clone(l: &ProxyListen) -> ProxyListen {
    match l {
        ProxyListen::Tcp(a) => ProxyListen::Tcp(*a),
        ProxyListen::Unix(p) => ProxyListen::Unix(p.clone()),
    }
}

impl Router {
    /// Bind each door of the file and
    /// serve each door, and its DNS door, on tasks. A bind error is the error
    /// of the call. Print a line for each door.
    pub async fn open_doors(&self, replace: bool) -> Result<()> {
        self.open_doors_at(replace).await.map_err(|(_, e)| e)
    }

    /// [`Router::open_doors`]; a bind error comes with the address of its
    /// door.
    pub async fn open_doors_at(&self, replace: bool) -> Result<(), (String, anyhow::Error)> {
        let ids: Vec<u64> = {
            let doors = lock(&self.live.doors);
            doors.iter().map(|e| e.id).collect()
        };
        for (d, id) in self.doors.iter().zip(ids) {
            let (bound, serve) = bind(&d.listen, d.door.clone(), replace)
                .await
                .map_err(|e| (d.listen.to_string(), e))?;
            // The DNS door binds before the door serves (P2).
            let dns = self.bind_dns(d).await.map_err(|e| {
                let at = d
                    .dns
                    .as_ref()
                    .map_or_else(|| d.listen.to_string(), |(addr, _)| format!("dns:{addr}"));
                (at, e)
            })?;
            println!("podnet: route  door {bound}  via {}", d.label);
            let mut tasks = vec![self.live.spawn(id, true, "door", serve)];
            let weak = dns.as_ref().map(|(udp, _)| Arc::downgrade(udp));
            tasks.extend(self.start_dns(id, true, d, dns));
            self.live.opened(id, bound.to_string(), tasks, weak);
        }
        Ok(())
    }

    /// Bind the UDP and the TCP listener of the DNS door of `d`, if it has
    /// one.
    pub(super) async fn bind_dns(&self, d: &RouterDoor) -> Result<Option<DnsListeners>> {
        match &d.dns {
            Some((addr, _)) => Ok(Some(crate::forwards::bind_dns_named(*addr, "dns").await?)),
            None => Ok(None),
        }
    }

    /// Serve the DNS door of `d` on the listeners that [`Router::bind_dns`]
    /// gave.
    pub(super) fn start_dns(
        &self,
        id: u64,
        file: bool,
        d: &RouterDoor,
        listeners: Option<DnsListeners>,
    ) -> Option<JoinHandle<()>> {
        let (addr, upstream): &(std::net::SocketAddr, Target) = d.dns.as_ref()?;
        let (udp, tcp) = listeners?;
        println!("podnet: route  dns {addr}  via {}  to {upstream}", d.label);
        let serve = crate::forwards::serve_dns_on(udp, tcp, d.dial.clone(), upstream.clone(), None);
        Some(self.live.spawn(id, file, "DNS door", serve))
    }

    /// Resolve when a door or a guest of the file stops: the error that ends
    /// the router.
    pub async fn door_failure(&self) -> anyhow::Error {
        loop {
            self.live.failed.wake.notified().await;
            if let Some(text) = lock(&self.live.failed.text).clone() {
                return anyhow::anyhow!(text).context("a door or a guest stopped");
            }
        }
    }
}
