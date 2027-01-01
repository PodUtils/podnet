//! The control socket of the router (T-097, T-180).
//!
//! One unix socket (mode 0600, the peer must be the user of the router or
//! root) answers a small HTTP/1.0 API with JSON:
//!
//! ```text
//! GET   /route/status                        the status document
//! GET   /route/metrics                       the rows of the metrics (text)
//! GET   /route/events                        the events, one JSON line for each
//! POST  /route/select      {"group":G,"member":M|null}   pin a member
//! POST  /route/rotate      {"member":M}      a new identity, make before break
//! POST  /route/reconnect   {"member":M}      a new link, same identity
//! PATCH /route/interval    {"seconds":N}     the seconds between two probes
//! POST  /route/add-door    {"listen":L,"via":V,...}  a door (the keys of the file)
//! POST  /route/remove-door {"listen":L}      stop a door
//! POST  /route/add-network {"name":N,"spec":S}  a network
//! POST  /route/remove-network {"name":N}     a network that nothing uses
//! GET   /route/guests                        the guest wires (T-633)
//! POST  /route/add-guest   {"wire":W,"net":N,"via":V,...}  a guest (the keys of the file)
//! POST  /route/remove-guest {"wire":W} or {"name":N}  stop one guest wire
//! POST  /route/set-guest   {"name":N,"set":{KEY:VALUE}}  change a guest that runs
//! POST  /route/reload      {"config":PATH}   the changes of the file
//! ```
//!
//! Each write answers with the status document of the new state. An error
//! answers `{"error":TEXT}` with 400, 403, 404, 405, 429 or 502.
//! A `member` is a network of the file.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::time::Instant;

pub use super::alive::{AlivePart, AliveReport};
use super::optional::{Optional, Optionals};
use super::Router;
use crate::network::{Ctx, Failure, Link, Network, Swap};

/// The time limit of the request and of the answer on the control socket, and
/// of a verb that still runs when the router stops.
pub(super) const CONTROL_LIMIT: Duration = Duration::from_secs(5);
/// The longest time that a verb gets for its answer: a new link of a network can
/// need it. The verb goes on when its caller leaves.
pub const VERB_LIMIT: Duration = Duration::from_secs(120);
/// The most bytes of a request body: a guest with its allow lists fits.
const BODY_LIMIT: usize = 64 * 1024;
/// The least time between two rotations of one network.
pub const ROTATE_GAP: Duration = Duration::from_secs(60);
/// The least time between two renewals of one network that the health of
/// the router asks for (T-097, items 3 and 10).
pub const RENEW_GAP: Duration = Duration::from_secs(30);
/// The time that the old link of a network lives after a swap, so that the
/// flows on it can end.
pub const DRAIN: Duration = Duration::from_secs(30);

/// The network of a spec. The default is the registry.
pub type Connector = Arc<dyn Fn(&str) -> Result<Arc<dyn Network>, Failure> + Send + Sync>;

/// The connector of the binary: the network of the registry.
pub fn registry() -> Connector {
    Arc::new(|spec| {
        let network = crate::networks::parse(spec)?;
        Ok(Arc::new(network) as Arc<dyn Network>)
    })
}

/// The context of the network `name` of a router with `state_dir`: the
/// directory `state_dir/NAME` (made when it is missing) holds its identity.
/// The start of the router and each renew give the same context, so a WARP
/// network reads the same `warp.json` each time (T-636).
pub fn ctx_in(state_dir: Option<&Path>, name: &str) -> Result<Ctx, String> {
    let ctx = Ctx {
        below: None,
        state_dir: state_dir.map(|d| d.join(name)),
        name: Some(name.to_string()),
    };
    if let Some(dir) = &ctx.state_dir {
        crate::state::make_dirs(dir).map_err(|e| format!("{name}: {}: {e}", dir.display()))?;
    }
    Ok(ctx)
}

/// A network of a spec, kept: the spec and the network that it made.
type Kept = (String, Arc<dyn Network>);

/// The state that the write side of the control socket needs.
pub struct ControlState {
    swaps: Mutex<HashMap<String, Arc<Swap>>>,
    specs: Mutex<BTreeMap<String, String>>,
    state_dir: Option<PathBuf>,
    checking: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    links: tokio::sync::Mutex<HashMap<String, Link>>,
    /// The state that the link of each network gave at its start (the
    /// login state of a tailnet daemon), for the status document.
    observed: Mutex<HashMap<String, String>>,
    /// The networks that can fail.
    optional: Mutex<Optionals>,
    busy: tokio::sync::Mutex<()>,
    last_rotate: Mutex<HashMap<String, Instant>>,
    last_renew: Mutex<HashMap<String, Instant>>,
    renew_gap: Mutex<Duration>,
    kinds: Mutex<HashMap<String, Kept>>,
    rotate_gap: Mutex<Duration>,
    drain: Mutex<Duration>,
    connector: Mutex<Connector>,
    interval: AtomicU64,
    wake: tokio::sync::Notify,
}

impl ControlState {
    /// The `state_dir` of the router file: the directory of the identity
    /// of each network, and of the usage file of the doors (GitHub #619).
    pub fn state_dir(&self) -> Option<&std::path::Path> {
        self.state_dir.as_deref()
    }

    pub fn new(
        swaps: HashMap<String, Arc<Swap>>,
        specs: &BTreeMap<String, String>,
        state_dir: Option<PathBuf>,
        interval: Option<Duration>,
    ) -> ControlState {
        ControlState {
            swaps: Mutex::new(swaps),
            specs: Mutex::new(specs.clone()),
            state_dir,
            checking: Default::default(),
            links: Default::default(),
            observed: Default::default(),
            optional: Default::default(),
            busy: Default::default(),
            last_rotate: Default::default(),
            last_renew: Default::default(),
            renew_gap: Mutex::new(RENEW_GAP),
            kinds: Default::default(),
            rotate_gap: Mutex::new(ROTATE_GAP),
            drain: Mutex::new(DRAIN),
            connector: Mutex::new(registry()),
            interval: AtomicU64::new(interval.map_or(0, |d| d.as_secs())),
            wake: Default::default(),
        }
    }

    /// The state with the optional networks of the file.
    pub(super) fn with_optional(self, optional: Optionals) -> ControlState {
        *lock(&self.optional) = optional;
        self
    }

    /// The optional network `name`; `None` for each other network.
    pub fn optional(&self, name: &str) -> Option<Arc<Optional>> {
        lock(&self.optional).get(name).cloned()
    }

    /// An optional network whose fallback is `name`.
    pub(super) fn falls_back_to(&self, name: &str) -> Option<String> {
        let optional = lock(&self.optional);
        let user = optional.values().find(|o| o.fallback() == name);
        user.map(|o| o.name.clone())
    }

    /// End `old` after the drain time.
    fn drain_link(&self, old: Option<Link>) {
        if let Some(old) = old {
            let drain = *lock(&self.drain);
            tokio::spawn(async move {
                tokio::time::sleep(drain).await;
                old.close().await;
            });
        }
    }

    /// The network of `spec`, made with the connector of the router.
    pub(super) fn connect(&self, spec: &str) -> Result<Arc<dyn Network>, Failure> {
        let connector = lock(&self.connector).clone();
        connector(spec)
    }

    /// The context of the network `name`: its state directory.
    pub(super) fn ctx_of(&self, name: &str) -> Result<Ctx, Answer> {
        ctx_in(self.state_dir.as_deref(), name).map_err(|e| Answer::new(502, e))
    }

    /// Add the network `name`: its swap, its spec and its link.
    pub(super) async fn add_network(&self, name: &str, spec: &str, swap: Arc<Swap>, link: Link) {
        lock(&self.swaps).insert(name.to_string(), swap);
        lock(&self.specs).insert(name.to_string(), spec.to_string());
        self.observe(name, &link);
        self.links.lock().await.insert(name.to_string(), link);
    }

    /// Add the optional network `name`, with no link yet.
    pub(super) fn add_optional(&self, name: &str, spec: &str, swap: Arc<Swap>, one: Arc<Optional>) {
        lock(&self.swaps).insert(name.to_string(), swap);
        lock(&self.specs).insert(name.to_string(), spec.to_string());
        lock(&self.optional).insert(name.to_string(), one);
    }

    pub(super) fn optionals(&self) -> Optionals {
        lock(&self.optional).clone()
    }

    pub(super) fn swaps(&self) -> HashMap<String, Arc<Swap>> {
        lock(&self.swaps).clone()
    }

    /// Keep the state that `link` of the network `name` gives, if any.
    fn observe(&self, name: &str, link: &Link) {
        let mut observed = lock(&self.observed);
        match link.status["state"].as_str() {
            Some(state) => observed.insert(name.to_string(), state.to_string()),
            None => observed.remove(name),
        };
    }

    /// The state that the link of each network gave at its start (`state`
    /// of the link status: the login state of a tailnet daemon).
    pub fn observed(&self) -> HashMap<String, String> {
        lock(&self.observed).clone()
    }

    /// Remove the network `name`; its link ends after the drain time, so
    /// that the flows on it can end.
    pub(super) async fn remove_network(&self, name: &str) {
        lock(&self.swaps).remove(name);
        lock(&self.checking).remove(name);
        lock(&self.specs).remove(name);
        lock(&self.last_rotate).remove(name);
        lock(&self.last_renew).remove(name);
        lock(&self.kinds).remove(name);
        lock(&self.observed).remove(name);
        lock(&self.optional).remove(name);
        let old = self.links.lock().await.remove(name);
        self.drain_link(old);
    }

    pub(super) async fn check_network(&self, name: String) -> Result<String> {
        let swap = lock(&self.swaps).get(&name).cloned();
        let (alive, state) = {
            let links = self.links.lock().await;
            let link = links
                .get(&name)
                .ok_or_else(|| anyhow::anyhow!("no active link"))?;
            (
                link.alive.clone(),
                link.status["state"].as_str().map(str::to_owned),
            )
        };
        // A stalled adapter can hold only one blocking thread for this network.
        let checking = lock(&self.checking).entry(name).or_default().clone();
        let permit = checking.lock_owned().await;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let dial = swap
                .ok_or_else(|| anyhow::anyhow!("no active dialer"))?
                .current();
            let udp = dial.carries_udp();
            Ok(alive
                .map(|f| format!("{:?}", f()))
                .or(state)
                .unwrap_or_else(|| if udp { "UDP supported" } else { "TCP only" }.into()))
        })
        .await?
    }

    /// The name and the spec of each network now.
    pub fn specs(&self) -> Vec<(String, String)> {
        lock(&self.specs)
            .iter()
            .map(|(n, s)| (n.clone(), s.clone()))
            .collect()
    }

    /// Keep the links that `Router::up` brought up.
    pub async fn keep(&self, links: HashMap<String, Link>) {
        for (name, link) in &links {
            self.observe(name, link);
        }
        *self.links.lock().await = links;
    }

    /// The seconds between two probes now; `None` with no probe.
    pub fn interval(&self) -> Option<Duration> {
        match self.interval.load(Ordering::Relaxed) {
            0 => None,
            n => Some(Duration::from_secs(n)),
        }
    }

    /// Wait for the end of an interval, or for a change of it.
    pub async fn pause(&self) {
        let wake = self.wake.notified();
        let Some(interval) = self.interval() else {
            return wake.await;
        };
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = wake => {}
        }
    }

    /// Replace the function that makes a network of a spec (the tests).
    pub fn set_connector(&self, connector: Connector) {
        *self.connector.lock().unwrap_or_else(|e| e.into_inner()) = connector;
    }

    /// Set the least time between two renewals that the health asks for.
    pub fn set_renew_gap(&self, gap: Duration) {
        *lock(&self.renew_gap) = gap;
    }

    /// The network `name`, made from its spec (kept while the spec is the
    /// same): the router asks it for its egress check and whether the health
    /// renews it.
    pub(super) fn network_of(&self, name: &str) -> Option<Arc<dyn Network>> {
        let spec = lock(&self.specs).get(name).cloned()?;
        let kinds = lock(&self.kinds);
        if let Some((kept, network)) = kinds.get(name) {
            if *kept == spec {
                return Some(network.clone());
            }
        }
        drop(kinds);
        let network = self.connect(&spec).ok()?;
        lock(&self.kinds).insert(name.to_string(), (spec, network.clone()));
        Some(network)
    }

    /// Renew the network `name` because its health asks for it: a new link,
    /// with the same state directory (make before break). The false answer:
    /// the network was renewed less than the gap ago, so nothing was done.
    ///
    /// The task of an optional network does its own checks and makes its own
    /// links: nothing is done for it here.
    pub(super) async fn renew_for_health(&self, name: &str) -> Result<bool, Answer> {
        if self.optional(name).is_some() {
            return Ok(false);
        }
        {
            let gap = *lock(&self.renew_gap);
            let mut last = lock(&self.last_renew);
            if last.get(name).is_some_and(|at| at.elapsed() < gap) {
                return Ok(false);
            }
            last.insert(name.to_string(), Instant::now());
        }
        eprintln!("podnet: route  renew {name} (its probe asks for it)");
        self.renew(name, false).await?;
        Ok(true)
    }

    /// Set the least time between two rotations of one network.
    pub fn set_rotate_gap(&self, gap: Duration) {
        *self.rotate_gap.lock().unwrap_or_else(|e| e.into_inner()) = gap;
    }

    /// Set the time that an old link lives after a swap.
    pub fn set_drain(&self, drain: Duration) {
        *self.drain.lock().unwrap_or_else(|e| e.into_inner()) = drain;
    }

    /// Set the seconds between two probes.
    fn set_interval(&self, seconds: u64) -> Result<(), Answer> {
        if self.interval().is_none() {
            return Err(Answer::new(
                409,
                "give a health section or use the auto probe of a group".into(),
            ));
        }
        if seconds == 0 || seconds > 86_400 {
            return Err(Answer::new(400, "seconds: give 1 to 86400".into()));
        }
        self.interval.store(seconds, Ordering::Relaxed);
        self.wake.notify_waiters();
        Ok(())
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The body of a good answer.
enum Reply {
    Json(Value),
    Text(String),
}

/// An error answer: the HTTP code and the text.
#[derive(Debug)]
pub struct Answer {
    pub code: u16,
    pub text: String,
}

impl Answer {
    pub(super) fn new(code: u16, text: String) -> Answer {
        Answer { code, text }
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the control socket answered {}: {}",
            self.code, self.text
        )
    }
}

impl std::error::Error for Answer {}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => "Bad Gateway",
    }
}

/// True when a peer of the socket may use it: the user of the router, or
/// root. The mode of the socket (0600) is the first gate; this is the second.
pub fn peer_allowed(peer: u32, own: u32) -> bool {
    peer == own || peer == 0
}

pub(super) fn string_of(body: &Value, key: &str) -> Result<String, Answer> {
    body[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Answer::new(400, format!("give {key} (a string)")))
}

impl Router {
    /// Answer on the control socket until the listener fails.
    pub async fn serve_control(self: Arc<Self>, listener: tokio::net::UnixListener) -> Result<()> {
        // SAFETY: geteuid has no precondition.
        let own = unsafe { libc::geteuid() };
        self.serve_control_gated(listener, Arc::new(move |peer| peer_allowed(peer, own)))
            .await
    }

    /// [`Router::serve_control`] with the test `allow` for the user id of a peer.
    pub async fn serve_control_gated(
        self: Arc<Self>,
        listener: tokio::net::UnixListener,
        allow: Arc<dyn Fn(u32) -> bool + Send + Sync>,
    ) -> Result<()> {
        loop {
            let (mut stream, _) = listener.accept().await.context("the control socket")?;
            let router = self.clone();
            let allow = allow.clone();
            tokio::spawn(async move {
                let permitted = stream.peer_cred().map(|c| allow(c.uid())).unwrap_or(false);
                // The request is read in each case: a close with unread bytes
                // resets the connection and the peer loses the answer.
                let request = read_request(&mut stream);
                let Ok(request) = tokio::time::timeout(CONTROL_LIMIT, request).await else {
                    return;
                };
                let events = matches!(&request, Ok((method, route, _))
                    if permitted && method == "GET" && route == "/route/events");
                let request = match events.then(|| router.events()) {
                    Some(Ok(reader)) => return router.stream_events(&mut stream, reader).await,
                    Some(Err(answer)) => Err(answer),
                    None => request,
                };
                let reply = router.answer(request, permitted).await;
                let send = async {
                    use tokio::io::AsyncWriteExt as _;
                    stream.write_all(reply.as_bytes()).await?;
                    stream.shutdown().await
                };
                let _ = tokio::time::timeout(CONTROL_LIMIT, send).await;
            });
        }
    }

    /// [`Router::handle`] on a task of its own, so that no time limit cuts a change
    /// in the middle. The caller waits [`VERB_LIMIT`]; the waits of the change for a
    /// network end before ([`in_time`]). After the router began to stop, the task
    /// ends in [`CONTROL_LIMIT`]: the stop waits for the verb.
    async fn within(
        self: &Arc<Self>,
        method: &str,
        route: &str,
        body: &[u8],
    ) -> Result<Value, Answer> {
        let stops = async {
            self.live.closing().await;
            tokio::time::sleep(CONTROL_LIMIT / 2).await;
        };
        let late = |code, text: &str| Err(Answer::new(code, format!("{route}: {text}")));
        let end = Instant::now() + VERB_LIMIT - CONTROL_LIMIT;
        let (router, method, path) = (self.clone(), method.to_string(), route.to_string());
        let body = body.to_vec();
        let work = async move { router.handle(&method, &path, &body).await };
        let mut verb = tokio::spawn(renew::END.scope(end, work));
        tokio::select! {
            biased;
            done = &mut verb => done.unwrap_or_else(|_| late(502, "the change failed")),
            () = stops => {
                verb.abort();
                let _ = verb.await;
                late(503, "the router stops")
            }
            () = tokio::time::sleep(VERB_LIMIT) => {
                late(504, "no result in 120 s: the change goes on, and --status says the state")
            }
        }
    }

    /// The HTTP answer to `request`.
    async fn answer(
        self: &Arc<Self>,
        request: Result<(String, String, Vec<u8>), Answer>,
        permitted: bool,
    ) -> String {
        let result = match request {
            Ok(_) if !permitted => Err(Answer::new(
                403,
                "this user may not use the control socket".into(),
            )),
            Ok((method, route, _)) if route == "/route/metrics" => {
                if method == "GET" {
                    Ok(Reply::Text(self.metrics()))
                } else {
                    Err(Answer::new(405, "/route/metrics: use GET".into()))
                }
            }
            Ok((method, route, body)) => self.within(&method, &route, &body).await.map(Reply::Json),
            Err(e) => Err(e),
        };
        let (code, kind, body) = match result {
            Ok(Reply::Json(body)) => (200, "application/json", body.to_string()),
            Ok(Reply::Text(text)) => (200, "text/plain; version=0.0.4", text),
            Err(a) => (
                a.code,
                "application/json",
                serde_json::json!({"error": a.text}).to_string(),
            ),
        };
        format!(
            "HTTP/1.0 {code} {}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\r\n{body}",
            reason(code),
            body.len()
        )
    }

    /// One request: the new status document, or the error answer.
    pub async fn handle(&self, method: &str, route: &str, body: &[u8]) -> Result<Value, Answer> {
        let allowed = match route {
            "/route/status" | "/route/guests" | "/route/events" => "GET",
            "/route/select" | "/route/rotate" | "/route/reconnect" | "/route/add-door"
            | "/route/remove-door" | "/route/add-network" | "/route/remove-network"
            | "/route/add-guest" | "/route/remove-guest" | "/route/set-guest" | "/route/reload"
            | "/route/alive" => "POST",
            "/route/interval" => "PATCH",
            _ => return Err(Answer::new(
                404,
                "the control socket answers /route/status, alive, metrics, events, guests, select, rotate, reconnect, interval, add-door, remove-door, add-network, remove-network, add-guest, remove-guest, set-guest and reload"
                    .into(),
            )),
        };
        if method != allowed {
            return Err(Answer::new(405, format!("{route}: use {allowed}")));
        }
        if route == "/route/status" {
            return Ok(self.status());
        }
        if route == "/route/guests" {
            self.board.turn();
            return Ok(serde_json::json!({ "guests": self.guest_rows() }));
        }
        let body: Value = serde_json::from_slice(body)
            .map_err(|e| Answer::new(400, format!("the body is not JSON: {e}")))?;
        // A verb that changes the router runs only between the commit of
        // its start and its stop; its stop waits for it (E21).
        let _ticket = self.live.enter()?;
        if route == "/route/alive" {
            if !body
                .as_object()
                .is_some_and(|fields| fields.keys().all(|key| key == "guest"))
            {
                return Err(Answer::new(
                    400,
                    "give an object with an optional guest name".into(),
                ));
            }
            let guest = body
                .get("guest")
                .map(|_| string_of(&body, "guest"))
                .transpose()?;
            return Ok(serde_json::json!(self.check_alive(guest.as_deref()).await?));
        }
        let mut note = None;
        match route {
            "/route/select" => {
                let group = string_of(&body, "group")?;
                let member = match &body["member"] {
                    Value::Null => None,
                    Value::String(m) if m == "auto" => None,
                    Value::String(m) => Some(m.as_str()),
                    _ => return Err(Answer::new(400, "member: a name, \"auto\" or null".into())),
                };
                let (_, g) = self
                    .groups
                    .iter()
                    .find(|(n, _)| *n == group)
                    .ok_or_else(|| {
                        Answer::new(404, format!("{group:?} is not a group of the file"))
                    })?;
                g.pin(member)
                    .map_err(|e| Answer::new(404, e.text().to_string()))?;
                eprintln!("podnet: route  select {group} {}", member.unwrap_or("auto"));
            }
            "/route/rotate" | "/route/reconnect" => {
                let member = string_of(&body, "member")?;
                let rotate = route == "/route/rotate";
                note = self.control.renew(&member, rotate).await?;
            }
            "/route/add-door" => self.add_door(body).await?,
            "/route/remove-door" => self.remove_door(&string_of(&body, "listen")?).await?,
            "/route/add-network" => {
                self.add_network(&string_of(&body, "name")?, &string_of(&body, "spec")?)
                    .await?
            }
            "/route/remove-network" => self.remove_network(&string_of(&body, "name")?).await?,
            "/route/add-guest" => self.add_guest(body).await?,
            "/route/remove-guest" => self.remove_guest(&body).await?,
            "/route/set-guest" => note = Some(self.set_guest(&body).await?),
            "/route/reload" => note = Some(self.reload(&body).await?),
            _ => {
                let seconds = body["seconds"]
                    .as_u64()
                    .ok_or_else(|| Answer::new(400, "give seconds (a whole number)".into()))?;
                self.control.set_interval(seconds)?;
            }
        }
        self.board.turn();
        // The ready file follows each change.
        self.live.changed().notify_one();
        let mut status = self.status();
        if let Some(note) = note {
            status["note"] = note.into();
        }
        Ok(status)
    }
}

/// Read one request: the method, the route and the body. The head is read
/// by the request reader of `pod_proxy::http` (16 KiB at most); a head that
/// it refuses gets its status (400, 431 or 505).
async fn read_request(
    stream: &mut tokio::net::UnixStream,
) -> Result<(String, String, Vec<u8>), Answer> {
    use tokio::io::AsyncReadExt as _;
    let bad = |text: &str| Answer::new(400, text.to_string());
    let (head, mut body) = pod_proxy::http::read_request(stream, Vec::new())
        .await
        .map_err(|e| Answer::new(e.status().unwrap_or(400), e.to_string()))?;
    let length = head
        .header("content-length")
        .map(str::parse::<usize>)
        .transpose()
        .map_err(|_| bad("content-length is not a number"))?
        .unwrap_or(0);
    if length > BODY_LIMIT {
        return Err(bad("the body is too long"));
    }
    let mut buf = [0u8; 512];
    while body.len() < length {
        let n = stream
            .read(&mut buf)
            .await
            .map_err(|e| bad(&e.to_string()))?;
        if n == 0 {
            return Err(bad("the request ends in the body"));
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(length);
    Ok((head.method, head.target, body))
}

/// The status document of the router of the control socket `path`
/// (`podnet route --status`).
pub async fn read_status(path: &Path) -> Result<Value> {
    request(path, "GET", "/route/status", None).await
}

/// The metrics rows of the router of the control socket `path`
/// (`podnet route --status --metrics`).
pub async fn read_metrics(path: &Path) -> Result<String> {
    let (code, line, body) = exchange(path, "GET", "/route/metrics", None).await?;
    if code != 200 {
        return Err(refusal(code, &line, &body));
    }
    String::from_utf8(body).context("the metrics of the control socket")
}

/// One request to the control socket `path`; the answer is the JSON of a 200.
/// An error answer is an [`Answer`] in the error.
pub async fn request(
    path: &Path,
    method: &str,
    route: &str,
    body: Option<&Value>,
) -> Result<Value> {
    let (code, line, answer) = exchange(path, method, route, body).await?;
    if code != 200 {
        return Err(refusal(code, &line, &answer));
    }
    serde_json::from_slice(&answer).context("the answer of the control socket")
}

/// The error of an answer that is not a 200: an [`Answer`] with the text of
/// its JSON `error`, else the status and the reason.
fn refusal(code: u16, line: &str, body: &[u8]) -> anyhow::Error {
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let text = value["error"].as_str().unwrap_or(line).to_string();
    Answer::new(code, text).into()
}

/// The longest body of an answer of the control socket.
const ANSWER_LIMIT: usize = 16 << 20;

/// One exchange: the code, the status and the reason, and the body of the
/// answer. The answer is read by the response reader of `pod_proxy::http`.
async fn exchange(
    path: &Path,
    method: &str,
    route: &str,
    body: Option<&Value>,
) -> Result<(u16, String, Vec<u8>)> {
    use tokio::io::AsyncWriteExt as _;
    let exchange = async {
        let mut stream = tokio::net::UnixStream::connect(path)
            .await
            .with_context(|| format!("the control socket unix:{}", path.display()))?;
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let head = format!(
            "{method} {route} HTTP/1.0\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
            body.len()
        );
        // A router that refuses the peer answers and closes before it reads.
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body.as_bytes()).await;
        pod_proxy::http::read_response(&mut stream, Vec::new(), ANSWER_LIMIT)
            .await
            .context("the control socket gave no HTTP answer")
    };
    // A read answers at once; a verb can wait for a network.
    let limit = match method {
        "GET" => CONTROL_LIMIT,
        _ => VERB_LIMIT + 2 * CONTROL_LIMIT,
    };
    let answer = tokio::time::timeout(limit, exchange).await.map_err(|_| {
        anyhow::anyhow!(
            "the control socket unix:{} gave no answer in {} s",
            path.display(),
            limit.as_secs()
        )
    })??;
    let line = format!("{} {}", answer.status, answer.reason);
    Ok((answer.status, line, answer.body))
}

mod renew;
pub(super) use renew::in_time;

#[cfg(test)]
mod limit_tests;
#[cfg(test)]
mod tests;
