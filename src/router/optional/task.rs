//! The task of one optional network ([`super`]): the tries, the checks
//! while it is up, its loss, and its way back.
//!
//! * The tries, their waits and their lines in the log are in
//!   `super::tries`. A try ends at [`TRY_LIMIT`]. Each try reads the same
//!   state directory, as a reconnect does.
//! * The first link takes new flows at once.
//! * A network that gives no answer to a check for some seconds, or that has
//!   no open session, keeps its open flows, and new flows take the fallback
//!   until a check passes.
//! * A link that is up is lost when its session is closed and a new one
//!   failed ([`crate::network::Link::alive`]), when it has no open session for
//!   [`LOST_AFTER`], or when
//!   [`MISSES`] checks in a row fail. The check is the one of the operator
//!   (`health.egress`), else the one of the network itself (WARP: its exit
//!   trace, unless `PODNET_WARP_EXIT_CHECK` is off), else a TCP connect to
//!   `health.target`. With no `health` section, the connect goes to the
//!   target of the auto probe, and it counts only after it passed once (for a
//!   proxy, also as its first answer): a network with no way to that target (a
//!   private one) is not lost by it.
//!   `probe: off` stops the connect.
//! * A proxy (`http://`, `https://`, `socks5h://`, `socks5://`) that answers
//!   the connect with a refusal of the target lives: its rules can let only
//!   some nets go. So this check passes, and it counts from then on. A proxy
//!   has no session: a try is good only when it gave some answer. Nobody at its
//!   address, silence, a close with no answer, an answer that says that it is
//!   no proxy (405, 501, 3xx), a 503 and a refused login (407) fail the try, and
//!   they are misses that count also when no check passed before. A proxy with a
//!   `health.egress` gives its first answer to a connect to the echo endpoint.
//!   The network `process` is a proxy too when the process has one for the
//!   target of the check (`--proxy`, `HTTPS_PROXY`, `NO_PROXY`).
//! * A failed check does not count while a flow of the network gets bytes (a
//!   loaded uplink). A loss also needs the control: the same connect over the
//!   fallback. When it fails too, the host is out, and nothing is lost. A
//!   control that never passed says nothing, and `reject` has none.
//! * After a time in which the process did not run (a frozen host), each
//!   wait starts again.
//! * A loss sends new flows to the fallback, ends the flows of the network
//!   with a reset, and closes the link. The next try starts at once.
//! * After a loss, a new link must be up with no failed check and no break
//!   for [`STABLE`], and pass one more check then, before new flows take it.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_proxy::DialError;
use tokio::sync::Notify;
use tokio::time::Instant;

use super::pace::{Pace, QUIET};
use super::tries::Outage;
use super::{Optional, State, Try, REJECT};
use crate::network::{
    as_check, failed, probe, probe_egress, Addressing, BoxFuture, Class, EgressCheck, Failure,
    Link, ProbeResult, Session, Stage, Target, Way,
};
use crate::router::board::Board;
use crate::router::control::ControlState;
use crate::router::resolving::{in_lookup, Resolving};
use crate::router::{auto, Router};

/// The time that a network must be up again with no break, after a loss,
/// before new flows go back to it.
pub const STABLE: Duration = Duration::from_secs(30);
/// The longest time of one try. The registration of a WARP device has its
/// own, shorter limits: a try that ends here loses no device.
pub const TRY_LIMIT: Duration = Duration::from_secs(120);
/// The least time between two checks that pass; `super::pace` says when a
/// check runs. A network that must be stable first gets them at this pace.
pub const CHECK_EVERY: Duration = Duration::from_secs(10);
/// The checks in a row that fail before the network is lost.
pub const MISSES: u32 = 3;
/// The time that a network can have no open session before it is lost: a
/// new session through a proxy and a relay takes some seconds.
pub const LOST_AFTER: Duration = Duration::from_secs(12);
/// A longer time between two looks of the task: the process did not run.
const FROZEN: Duration = Duration::from_secs(5);
/// The limit of one check.
const CHECK_LIMIT: Duration = Duration::from_secs(5);
/// The time between a check that failed and the next one.
const RECHECK: Duration = Duration::from_secs(1);
/// The least time between two checks that failed dials ask for.
const DOUBT_GAP: Duration = Duration::from_secs(5);
/// How often the task asks the network for its own state.
const LOOK: Duration = Duration::from_secs(1);
/// The same while a session is closed or a check runs.
const LOOK_CLOSE: Duration = Duration::from_millis(200);
/// The time that new flows wait for a new session.
const REOPEN: Duration = Duration::from_secs(3);
/// The time that a check can have no answer before new flows take the
/// fallback; the check itself goes on to its limit.
const PATIENCE: Duration = Duration::from_secs(2);
/// The same for a proxy. `pod-proxy` waits up to 2 s for the text of a refusal
/// that has no length on a connection that stays open: that proxy lives. A proxy
/// that needed more time for its last good answer gets that time and
/// [`SLOWER`].
const PROXY_PATIENCE: Duration = Duration::from_secs(4);
const SLOWER: Duration = Duration::from_secs(1);
/// The longest time of the close of a lost link.
const CLOSE_LIMIT: Duration = Duration::from_secs(10);

/// The reason of a loss that the network itself knows.
const NO_SESSION: &str = "it has no open session";

/// How the task checks a network.
pub(super) enum Check {
    /// `health.egress`: the echo endpoint and the address that it names.
    Echo(Target, IpAddr),
    /// The check of the network itself.
    Own(EgressCheck),
    /// A TCP connect.
    Connect(Target),
    /// The same through a proxy: a refusal of the target passes.
    Proxy(Target),
    None,
}

/// The work of the task.
pub(super) struct Job {
    pub(super) optional: Arc<Optional>,
    pub(super) control: Arc<ControlState>,
    changed: Arc<Notify>,
    board: Arc<Board>,
    check: Check,
    /// The way of the checks: the network, never the fallback.
    way: Way,
    /// A failed check counts.
    proved: bool,
    /// The time of the first connect to a proxy, when that connect passed.
    first: Arc<Mutex<Option<Duration>>>,
    /// The time that the proxy needed for its last good answer.
    usual: Duration,
    /// The network is a proxy URL, or `process` with a proxy.
    proxy: bool,
    /// The name of the proxy of `process`: the label of that way has more words.
    of_process: Option<String>,
    /// The check of this round said that the proxy is down: it counts also
    /// when no check passed before.
    proxy_down: Arc<AtomicBool>,
    /// The target of the control; `None`: there is none.
    control_target: Option<Target>,
    /// The fallback over which the control passed before: its failure says that the
    /// host is out.
    control_proved: Option<String>,
    /// The time in which the network is not up.
    pub(super) outage: Option<Outage>,
}

/// What one round of the checks gave.
enum Seen {
    /// The check, whether the control passed (if it ran), and the count of
    /// the reads at the begin of the check.
    Check(ProbeResult, Option<bool>, u64),
    /// The control alone.
    Host(bool),
}

/// The check of a network: `own` is the check of the network itself, `trace`
/// is false when the user turned the exit check of WARP off.
pub(super) fn choose(
    echo: Option<(Target, IpAddr)>,
    own: Option<EgressCheck>,
    trace: bool,
    connect: Option<Target>,
) -> Check {
    match (echo, own.filter(|_| trace), connect) {
        (Some((echo, expect)), ..) => Check::Echo(echo, expect),
        (None, Some(own), _) => Check::Own(own),
        (None, None, Some(target)) => Check::Connect(target),
        (None, None, None) => Check::None,
    }
}

/// What a failed connect to a target through a proxy says of the proxy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    /// It refuses this target by its rules, so it lives.
    Lives,
    /// Each flow through it fails: nobody answers at its address, it does
    /// not speak its protocol, it takes no CONNECT (405, 501, 3xx), it cannot
    /// serve (503), or it does not take the login (407).
    Down,
    /// It answered, and the cause can be the target or the moment.
    Nothing,
}

/// True when `asked`, the target of a refusal, is `want`, or an address of the
/// name `want`: with `resolvers`, a proxy that takes no names gets an address.
fn is_target(asked: &str, want: &Target) -> bool {
    let address = || asked.parse::<SocketAddr>().ok();
    match want {
        _ if asked == want.to_string() => true,
        Target::Name { port, .. } => address().is_some_and(|a| a.port() == *port),
        Target::Addr(_) => false,
    }
}

/// What the failure `e` of a connect to `want` through the proxy with the
/// label `own` says. A proxy before this one can refuse the address of this
/// one: then this one is out of reach. The refusal of the DNS server of
/// `resolvers` is no refusal of the target.
fn says(e: &Failure, want: &Target, own: &str) -> Says {
    match DialError::of_failure(e) {
        Some(DialError::ProxyRefused {
            proxy,
            target,
            status,
            ..
        }) => match status {
            _ if proxy != own => Says::Down,
            300..=399 | 405 | 407 | 501 | 503 => Says::Down,
            408 | 429 => Says::Nothing,
            400..=499 if !in_lookup(e) && is_target(target, want) => Says::Lives,
            _ => Says::Nothing,
        },
        Some(dial) if dial.at_proxy() => Says::Down,
        // The way of an `https://` proxy: only the proxy gets a connection.
        Some(DialError::Connect { .. }) => Says::Down,
        // Its own name, not the one of the target.
        Some(DialError::Resolve { host, .. }) if !matches!(want, Target::Name { host: h, .. } if h == host) => {
            Says::Down
        }
        // The whole dial had no end in its time (an `https://` proxy).
        None if (e.stage, e.class) == (Stage::Connect, Class::Timeout) => Says::Down,
        _ => Says::Nothing,
    }
}

/// True when the failure `e` of the first connect to `want` holds an answer
/// of the proxy `own` that lets it serve. A time limit holds none, also the
/// one of a DNS query (`resolvers`).
fn answered(e: &Failure, want: &Target, own: &str) -> bool {
    let refused = matches!(
        DialError::of_failure(e),
        Some(DialError::ProxyRefused { .. })
    );
    says(e, want, own) != Says::Down && (refused || e.class != Class::Timeout)
}

/// The result of a check that failed with `e`: only a 407 is about a
/// credential.
fn missed(e: &Failure) -> ProbeResult {
    let login = matches!(
        DialError::of_failure(e),
        Some(DialError::ProxyRefused { status: 407, .. })
    );
    match failed(e) {
        ProbeResult::AuthExpired if !login => ProbeResult::ConnectFailed { clean: true },
        result => result,
    }
}

/// A connect to `target` through the proxy `own` of `way`. `down` is set when
/// the proxy itself is down.
async fn probe_proxy(
    way: &Way,
    own: &str,
    target: &Target,
    limit: Duration,
    down: &AtomicBool,
) -> ProbeResult {
    let start = Instant::now();
    match tokio::time::timeout(limit, way.dial.dial(target, start + limit)).await {
        Ok(Ok(_)) => ProbeResult::Ok(start.elapsed()),
        Ok(Err(e)) => match says(&e, target, own) {
            Says::Lives => ProbeResult::Ok(start.elapsed()),
            Says::Down => {
                down.store(true, Ordering::SeqCst);
                missed(&e)
            }
            Says::Nothing => missed(&e),
        },
        Err(_) => {
            down.store(true, Ordering::SeqCst);
            ProbeResult::ConnectFailed { clean: false }
        }
    }
}

/// The first link of a proxy network: a proxy has no session that opens, so
/// it is up when it gave an answer to a connect. No answer within the limit
/// of a check is a failure of the try. With `upstream`, a name of the target
/// resolves as that of a flow does (`resolvers`), never on this host. `own` is
/// the name of the proxy, else the label of the way names it. `first` gets the
/// time of a connect that a check would pass.
async fn answers(
    link: Link,
    target: Target,
    upstream: Option<Target>,
    own: Option<String>,
    first: Arc<Mutex<Option<Duration>>>,
) -> anyhow::Result<Link> {
    let Some(mut way) = link.way.clone() else {
        return Ok(link);
    };
    let own = own.unwrap_or_else(|| way.dial.label());
    if let Some(upstream) = upstream {
        way.dial = Arc::new(Resolving::new(way.dial, upstream));
    }
    let start = Instant::now();
    let passed = || *first.lock().unwrap_or_else(|e| e.into_inner()) = Some(start.elapsed());
    let dial = way.dial.dial(&target, start + CHECK_LIMIT);
    let failed = match tokio::time::timeout(CHECK_LIMIT, dial).await {
        Ok(Ok(_)) => {
            passed();
            None
        }
        Ok(Err(e)) if answered(&e, &target, &own) => {
            if says(&e, &target, &own) == Says::Lives {
                passed();
            }
            None
        }
        Ok(Err(e)) => Some(e),
        Err(_) => {
            let text = format!("the proxy gave no answer in {} s", CHECK_LIMIT.as_secs());
            Some(Failure::new(Stage::Proxy, Class::Timeout, text))
        }
    };
    let Some(e) = failed else { return Ok(link) };
    link.close().await;
    Err(e.into())
}

impl Router {
    /// True when the network `name` is a proxy URL. `HOST:PORT`, `unix:/PATH`
    /// and a chain are not: their failures do not say what the proxy answered.
    fn is_proxy(&self, name: &str) -> bool {
        let specs = self.control.specs();
        let spec = specs.iter().find(|(n, _)| n == name);
        spec.is_some_and(|(_, spec)| matches!(crate::networks::kind_word(spec), "proxy" | "via"))
    }

    /// The proxy of the network `process` for `target`, when the network `name`
    /// is of that kind.
    fn process_proxy(&self, name: &str, target: &Target) -> Option<String> {
        let specs = self.control.specs();
        let (_, spec) = specs.iter().find(|(n, _)| n == name)?;
        if crate::networks::kind_word(spec) != "process" {
            return None;
        }
        crate::egress::proxy_for(&target.host(), target.port()).map(|proxy| proxy.label())
    }

    /// Start the task of the optional network `name` with its first try.
    pub(in crate::router) fn start_optional(&self, name: &str, first: Try) {
        let Some(optional) = self.control.optional(name) else {
            return;
        };
        let (Some(own), Some(way)) = (optional.own.get(), self.way_named(name)) else {
            return;
        };
        let way = Way {
            dial: own.clone(),
            addressing: way.addressing,
        };
        let peer = way.addressing == Addressing::Peer;
        let target = match &self.health {
            Some((target, _)) => Some(target.clone()),
            None => auto::AUTO_TARGET.parse().ok(),
        };
        let target = target.filter(|_| self.connects && !peer);
        let own_check = self
            .control
            .network_of(name)
            .and_then(|network| network.egress_check());
        let trace = crate::warp::pool::exit_check_on().unwrap_or(true);
        let echo = self.egress.get(name).cloned();
        let asked = echo.as_ref().map(|(echo, _)| echo).or(target.as_ref());
        let of_process = asked.and_then(|asked| self.process_proxy(name, asked));
        let proxy = of_process.is_some() || self.is_proxy(name);
        let check = match choose(echo, own_check, trace, target.clone()) {
            Check::Connect(target) if proxy => Check::Proxy(target),
            other => other,
        };
        // The auto probe of a group has no target of the operator.
        let by_operator = self.health.is_some() && self.probed.is_none();
        optional.record().has_check = !matches!(check, Check::None);
        let job = Job {
            proved: by_operator || !matches!(check, Check::Connect(_) | Check::Proxy(_)),
            proxy,
            of_process,
            first: Arc::default(),
            usual: Duration::ZERO,
            proxy_down: Arc::default(),
            optional,
            control: self.control.clone(),
            changed: self.live.changed(),
            board: self.board.clone(),
            check,
            way,
            control_target: target,
            control_proved: None,
            outage: None,
        };
        println!(
            "podnet: route  network {name}  optional, comes up in the background  fallback {}",
            job.optional.fallback()
        );
        self.live.keep_job(name, tokio::spawn(job.run(first)));
    }
}

impl Job {
    /// New flows can take another way now: the events, the log, the ready file.
    pub(super) fn turned(&self) {
        self.board.turn();
        self.changed.notify_one();
    }

    /// What to add to the `reason` of a failed try: a proxy that reaches private
    /// targets only can say 503 for the target of the check, close with no
    /// answer, or be silent.
    pub(super) fn hint(&self, reason: &str) -> String {
        const ENDS: [&str; 3] = [" 503", " proxy protocol", " time limit"];
        match &self.check {
            Check::Proxy(target) if ENDS.iter().any(|end| reason.ends_with(end)) => format!(
                " for {target}; if it reaches private targets only, set health.target or probe: off"
            ),
            _ => String::new(),
        }
    }

    /// `work` with the first answer of a proxy.
    pub(super) fn tested(&self, work: Try) -> Try {
        let target = match &self.check {
            Check::Proxy(target) => target,
            Check::Echo(echo, _) if self.proxy => echo,
            _ => return work,
        };
        let (target, upstream) = (target.clone(), self.optional.upstream.get().cloned());
        let (own, first) = (self.of_process.clone(), self.first.clone());
        Box::pin(async move { answers(work.await?, target, upstream, own, first).await })
    }

    /// The first connect counts as a check that passed.
    fn learn(&mut self) {
        let first = self.first.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(took) = first {
            self.proved = true;
            self.usual = took;
        }
    }

    async fn run(mut self, first: Try) {
        #[cfg(debug_assertions)]
        crate::router::alive::stall_for_test("network").await;
        let mut first = Some(first);
        let mut failures = 0u32;
        let mut lost = false;
        loop {
            let link = self.next_link(first.take(), &mut failures).await;
            self.learn();
            let name = self.optional.name.clone();
            self.control
                .place(&name, link, |swap, dial, alive| {
                    self.optional.place(swap, dial, alive)
                })
                .await;
            if lost {
                let stable = self.optional.stable();
                self.optional.unstable();
                self.turned();
                tracing::debug!(network = %name, "the network is up again; it must be stable for {stable:?}");
                if let Err(why) = self.watch(Some(stable)).await {
                    self.lose(why).await;
                    self.pause(&mut failures).await;
                    continue;
                }
            }
            failures = 0;
            self.outage = None;
            let tries = self.optional.up();
            self.turned();
            eprintln!("podnet: route  network {name}  up  tries {tries}");
            if let Err(why) = self.watch(None).await {
                self.lose(why).await;
            }
            lost = true;
        }
    }

    /// The network is lost: the fallback for new flows, a reset for its own
    /// flows, and the end of its link.
    async fn lose(&mut self, why: &str) {
        let was_up = self.optional.state() == State::Up;
        if was_up {
            self.outage = Some(Outage::new());
        }
        let ended = self.optional.down(why);
        self.turned();
        let name = &self.optional.name;
        if was_up {
            eprintln!(
                "podnet: route  network {name}  lost ({why}): new flows take the fallback {}, {ended} open flows end",
                self.optional.fallback()
            );
        } else {
            tracing::debug!(network = %name, "the network is not stable: {why}");
        }
        if let Some(link) = self.control.take_link(name).await {
            tokio::spawn(async move {
                let _ = tokio::time::timeout(CLOSE_LIMIT, link.close()).await;
            });
        }
    }

    fn check(&self) -> Option<BoxFuture<'static, ProbeResult>> {
        let way = self.way.clone();
        let work: BoxFuture<'static, ProbeResult> = match &self.check {
            Check::Echo(echo, expect) => {
                let (echo, expect) = (echo.clone(), *expect);
                Box::pin(async move { probe_egress(&way, &echo, expect, CHECK_LIMIT).await })
            }
            Check::Own(check) => {
                let work = check(way, CHECK_LIMIT);
                Box::pin(async move {
                    let late = ProbeResult::ConnectFailed { clean: false };
                    let done = tokio::time::timeout(CHECK_LIMIT, work).await;
                    done.unwrap_or(late)
                })
            }
            Check::Connect(target) => {
                let target = target.clone();
                Box::pin(async move { probe(&way, &target, CHECK_LIMIT).await })
            }
            Check::Proxy(target) => {
                let target = target.clone();
                let down = self.proxy_down.clone();
                let own = self.of_process.clone();
                let own = own.unwrap_or_else(|| way.dial.label());
                Box::pin(async move { probe_proxy(&way, &own, &target, CHECK_LIMIT, &down).await })
            }
            Check::None => return None,
        };
        Some(Box::pin(as_check(work)))
    }

    /// The control: the connect over the fallback.
    fn host(&self) -> Option<BoxFuture<'static, bool>> {
        let target = self.control_target.clone()?;
        if self.optional.fallback() == REJECT {
            return None;
        }
        let way = Way::destination(self.optional.other_dial());
        Some(Box::pin(async move {
            matches!(probe(&way, &target, CHECK_LIMIT).await, ProbeResult::Ok(_))
        }))
    }

    /// The control passed over the fallback of now.
    fn control_passed(&self) -> bool {
        self.control_proved.as_ref() == Some(&self.optional.fallback())
    }

    /// The check with the control beside it. A check that passes does not
    /// wait for a control that passed before; `host` is set when the control
    /// passes, also while the check still waits.
    fn round(&self, host: &Arc<AtomicBool>) -> Option<BoxFuture<'static, Seen>> {
        // A round that was dropped can have left its word.
        self.proxy_down.store(false, Ordering::SeqCst);
        let mut check = self.check()?;
        let heard = self.optional.flows().heard();
        let proved = self.control_passed();
        let (control, passed) = (self.host(), host.clone());
        Some(Box::pin(async move {
            let Some(mut control) = control else {
                return Seen::Check(check.await, None, heard);
            };
            let mut host = None;
            let result = loop {
                tokio::select! {
                    biased;
                    result = &mut check => break result,
                    ok = &mut control, if host.is_none() => {
                        host = Some(ok);
                        passed.store(ok, Ordering::SeqCst);
                    }
                }
            };
            let failed = matches!(result, ProbeResult::ConnectFailed { .. });
            if host.is_none() && (failed || !proved) {
                host = Some(control.await);
            }
            Seen::Check(result, host, heard)
        }))
    }

    /// The network that is up gives no answer: new flows take the fallback
    /// until a check passes.
    fn suspect(&self, why: &str) {
        if self.optional.suspect(why) {
            self.turned();
            tracing::debug!(network = %self.optional.name, "new flows take the fallback: {why}");
        }
    }

    fn trust(&self) {
        if self.optional.trust() {
            self.turned();
            tracing::debug!(network = %self.optional.name, "new flows take the network again");
        }
    }

    /// Watch the link in place. `Err`: the network is lost, with the reason.
    /// `Ok`: it was up for `goal` with no failed check and no break, and a
    /// check that began after that time passed.
    async fn watch(&mut self, goal: Option<Duration>) -> Result<(), &'static str> {
        let start = Instant::now();
        let mut good_since = start;
        let mut dead_since: Option<Instant> = None;
        // The next control for a closed session, and the time to which a new
        // session that fails is no loss: the host was out just before.
        let (mut ask_host, mut spared) = (start, start);
        let mut misses = 0;
        let mut next = start;
        let mut began = start;
        let mut ended = start;
        let mut passed: Option<Instant> = None;
        let mut looked = start;
        let mut running: Option<BoxFuture<'static, Seen>> = None;
        let host_ok = Arc::new(AtomicBool::new(false));
        let every = goal.map_or(QUIET, |_| CHECK_EVERY);
        let flows = self.optional.flows();
        let mut pace = Pace::new(flows.heard(), flows.spoke());
        let mut heard = flows.heard();
        let mut unserved = flows.unserved();
        let mut over: Option<Instant> = None;
        loop {
            // After what the check changed: a dial that waits looks at that.
            if let Some(began) = over.take() {
                self.optional.checked(began);
            }
            let now = Instant::now();
            if now - looked >= FROZEN {
                // The process did not run: what it knew is old.
                good_since = now;
                dead_since = None;
                misses = 0;
                running = None;
                next = now;
            }
            looked = now;
            let evidence = self.proved && !matches!(self.check, Check::None);
            let session = self.optional.session();
            if session == Session::Open {
                if dead_since.take().is_some() {
                    next = now;
                }
                // Only an answer gives a proxy in doubt its flows back.
                if !evidence && !self.proxy {
                    self.trust();
                }
            } else {
                good_since = now;
                let dead = now - *dead_since.get_or_insert(now);
                let failed = session == Session::Failed;
                if failed || dead >= REOPEN {
                    self.suspect(NO_SESSION);
                }
                if dead >= LOST_AFTER || failed || now < spared {
                    let host = self.host().filter(|_| self.control_passed());
                    let Some(host) = host else {
                        return Err(NO_SESSION);
                    };
                    // The host first: a check waits for a session. While the
                    // host is out, the time after its return starts again
                    // with each control.
                    if now >= ask_host {
                        ask_host = now + DOUBT_GAP;
                        running = Some(Box::pin(async move { Seen::Host(host.await) }));
                    }
                }
            }
            let patience = match self.check {
                Check::Proxy(_) => PROXY_PATIENCE.max(self.usual + SLOWER),
                _ => PATIENCE,
            };
            let waits = running.is_some() && now - began >= patience && dead_since.is_none();
            if waits && evidence && host_ok.load(Ordering::SeqCst) && flows.heard() == heard {
                self.suspect("it gives no answer");
            }
            if let Some(end) = goal.map(|goal| good_since + goal).filter(|end| now >= *end) {
                if misses == 0 && (!evidence || passed.is_some_and(|at| at >= end)) {
                    return Ok(());
                }
                if began < end {
                    next = now;
                }
            }
            if pace.look(now, flows.heard(), flows.spoke(), flows.open()) && misses == 0 {
                next = next.min(ended + CHECK_EVERY);
            }
            // A proxy that fails a dial at once can be down. It can also serve
            // each other target, so these dials ask at the pace of silence.
            if self.proxy && running.is_none() && flows.unserved() != unserved {
                unserved = flows.unserved();
                next = next.min(ended + CHECK_EVERY);
            }
            if running.is_none() && now >= next {
                host_ok.store(false, Ordering::SeqCst);
                heard = flows.heard();
                running = self.round(&host_ok);
                began = now;
                next = now + every;
            }
            let look = match (session, &running) {
                (Session::Open, None) => LOOK.min(next.saturating_duration_since(now)),
                _ => LOOK_CLOSE,
            };
            let seen = async {
                match running.as_mut() {
                    Some(work) => work.await,
                    None => std::future::pending().await,
                }
            };
            let seen = tokio::select! {
                () = self.optional.answer_question() => continue,
                () = tokio::time::sleep(look) => continue,
                () = self.optional.doubt.notified() => {
                    next = next.min(ended + DOUBT_GAP);
                    continue;
                }
                seen = seen => seen,
            };
            running = None;
            ended = Instant::now();
            // A connect and a control count only after they passed: until
            // then, they run at the short pace for some time.
            let learns = !self.proved || (self.host().is_some() && !self.control_passed());
            next = ended
                + match learns && ended - start < QUIET {
                    true => CHECK_EVERY,
                    false => every,
                };
            // The bytes of the check itself ask for nothing.
            pace = Pace::new(flows.heard(), flows.spoke());
            over = Some(began);
            let (result, control, before) = match seen {
                Seen::Host(true) if dead_since.is_some() && ended >= spared => {
                    return Err(NO_SESSION);
                }
                Seen::Host(ok) => {
                    if !ok {
                        // The host is out: the wait for a session starts
                        // again.
                        dead_since = Some(ended);
                        spared = ended + LOST_AFTER;
                    }
                    next = ended + DOUBT_GAP;
                    continue;
                }
                Seen::Check(result, control, before) => (result, control, before),
            };
            let host_out = control == Some(false) && self.control_passed();
            if control == Some(true) {
                self.control_proved = Some(self.optional.fallback());
            }
            if let ProbeResult::Ok(took) = result {
                self.proved = true;
                self.usual = took;
                misses = 0;
                passed = Some(began);
                self.trust();
                continue;
            }
            if !self.proxy_down.swap(false, Ordering::SeqCst) && !self.proved {
                misses = 0;
                if self.proxy {
                    self.trust();
                }
                continue;
            }
            good_since = ended;
            let failed = matches!(result, ProbeResult::ConnectFailed { .. });
            if failed && (host_out || self.optional.flows().heard() != before) {
                misses = 0;
                next = ended + DOUBT_GAP;
                continue;
            }
            self.suspect("its checks fail");
            misses += 1;
            next = ended + RECHECK;
            if misses >= MISSES {
                return Err(match result {
                    ProbeResult::WrongEgress => "its checks left by another egress",
                    ProbeResult::AuthExpired => "its credential was refused",
                    _ => "its checks failed",
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "task_tests.rs"]
mod tests;
