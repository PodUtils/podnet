//! The task of one optional network ([`super`]): the tries, the checks
//! while it is up, its loss, and its way back.
//!
//! * A try that fails is followed by the next one after a wait of 1 s to
//!   30 s with jitter ([`pod_core::backoff`]). A try ends at [`TRY_LIMIT`].
//!   Each try reads the same state directory, as a reconnect does.
//! * The first link takes new flows at once.
//! * A link that is up is lost when the network says for [`LOST_AFTER`] that
//!   it has no open session ([`crate::network::Link::alive`]), or when
//!   [`MISSES`] checks in a row fail. The check is the one of the operator
//!   (`health.egress`), else the one of the network itself (WARP: its exit
//!   trace, unless `PODNET_WARP_EXIT_CHECK` is off), else a TCP connect to
//!   `health.target`. With no `health` section, the connect goes to the
//!   target of the auto probe, and it counts only after it passed once: a
//!   network with no way to that target (a private one) is not lost by it.
//!   `probe: off` stops the connect.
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

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

use super::pace::{Pace, QUIET};
use super::{reason_of, Optional, State, Try, REJECT};
use crate::network::{
    probe, probe_egress, Addressing, BoxFuture, EgressCheck, ProbeResult, Target, Way,
};
use crate::router::control::ControlState;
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
    None,
}

/// The work of the task.
struct Job {
    optional: Arc<Optional>,
    control: Arc<ControlState>,
    changed: Arc<Notify>,
    check: Check,
    /// The way of the checks: the network, never the fallback.
    way: Way,
    /// A failed check counts.
    proved: bool,
    /// The way and the target of the control; `None`: there is none.
    control_way: Option<(Way, Target)>,
    /// The control passed before: its failure says that the host is out.
    control_proved: bool,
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

impl Router {
    /// Start the task of the optional network `name` with its first try.
    pub(in crate::router) fn start_optional(&self, name: &str, first: Try) {
        let Some(optional) = self.control.optional(name) else {
            return;
        };
        let (Some(own), Some(way)) = (optional.own.get(), self.ways.get(name)) else {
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
        let check = choose(echo, own_check, trace, target.clone());
        let other = match optional.fallback == REJECT {
            true => None,
            false => optional.other.get().cloned(),
        };
        // The auto probe of a group has no target of the operator.
        let by_operator = self.health.is_some() && self.probed.is_none();
        let job = Job {
            proved: by_operator || !matches!(check, Check::Connect(_)),
            optional,
            control: self.control.clone(),
            changed: self.live.changed(),
            check,
            way,
            control_way: other.map(Way::destination).zip(target),
            control_proved: false,
        };
        println!(
            "podnet: route  network {name}  optional, comes up in the background  fallback {}",
            job.optional.fallback
        );
        self.live.keep_job(name, tokio::spawn(job.run(first)));
    }
}

impl Job {
    async fn run(mut self, first: Try) {
        let mut first = Some(first);
        let mut failures = 0u32;
        let mut lost = false;
        loop {
            let work = first.take().unwrap_or_else(|| self.again());
            // The count of the tries alone writes no ready file.
            self.optional.trying();
            let link = match tokio::time::timeout(TRY_LIMIT, work).await {
                Ok(Ok(link)) => link,
                Ok(Err(e)) => {
                    self.failed(&reason_of(&e), &format!("{e:#}"), &mut failures)
                        .await;
                    continue;
                }
                Err(_) => {
                    let text = format!("no answer in {} s", TRY_LIMIT.as_secs());
                    self.failed(&format!("the start failed: {text}"), &text, &mut failures)
                        .await;
                    continue;
                }
            };
            let name = self.optional.name.clone();
            self.control
                .place(&name, link, |swap, dial, alive| {
                    self.optional.place(swap, dial, alive)
                })
                .await;
            if lost {
                let stable = self.optional.stable();
                self.optional.unstable();
                self.changed.notify_one();
                eprintln!(
                    "podnet: route  network {name}  up again; new flows go back to it after {} s with no break",
                    stable.as_secs()
                );
                if let Err(why) = self.watch(Some(stable)).await {
                    self.lose(why).await;
                    self.pause(&mut failures).await;
                    continue;
                }
            }
            failures = 0;
            let tries = self.optional.up();
            self.changed.notify_one();
            eprintln!("podnet: route  network {name}  up  tries {tries}");
            if let Err(why) = self.watch(None).await {
                self.lose(why).await;
            }
            lost = true;
        }
    }

    /// The next try, as the control socket makes a link for a reconnect.
    fn again(&self) -> Try {
        match self.control.try_of(&self.optional.name) {
            Ok(work) => work,
            Err(e) => Box::pin(std::future::ready(Err(e))),
        }
    }

    /// A try failed: keep the reason, log the first failure and each new
    /// reason, and wait for the next try.
    async fn failed(&self, reason: &str, detail: &str, failures: &mut u32) {
        let before = self.optional.reason();
        self.optional.down(reason);
        if before.as_deref() != Some(reason) {
            self.changed.notify_one();
        }
        let name = &self.optional.name;
        let detail = crate::router::life::fail::clean(detail, &self.control.spec_texts());
        if before.as_deref() == Some(reason) {
            tracing::debug!(network = %name, "the network did not come up: {detail}");
        } else {
            eprintln!(
                "podnet: route  network {name}  down, new flows take the fallback {}: {detail}",
                self.optional.fallback
            );
        }
        self.pause(failures).await;
    }

    /// The wait before the next try; `--reconnect` ends it.
    async fn pause(&self, failures: &mut u32) {
        *failures = failures.saturating_add(1);
        let time = pod_core::backoff::backoff(*failures);
        self.optional.pause(time).await;
    }

    /// The network is lost: the fallback for new flows, a reset for its own
    /// flows, and the end of its link.
    async fn lose(&self, why: &str) {
        let was_up = self.optional.state() == State::Up;
        let ended = self.optional.down(why);
        self.changed.notify_one();
        let name = &self.optional.name;
        if was_up {
            eprintln!(
                "podnet: route  network {name}  lost ({why}): new flows take the fallback {}, {ended} open flows end",
                self.optional.fallback
            );
        } else {
            eprintln!("podnet: route  network {name}  not stable ({why})");
        }
        if let Some(link) = self.control.take_link(name).await {
            tokio::spawn(async move {
                let _ = tokio::time::timeout(CLOSE_LIMIT, link.close()).await;
            });
        }
    }

    fn check(&self) -> Option<BoxFuture<'static, ProbeResult>> {
        let way = self.way.clone();
        Some(match &self.check {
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
            Check::None => return None,
        })
    }

    /// The control: the connect over the fallback.
    fn host(&self) -> Option<BoxFuture<'static, bool>> {
        let (way, target) = self.control_way.clone()?;
        Some(Box::pin(async move {
            matches!(probe(&way, &target, CHECK_LIMIT).await, ProbeResult::Ok(_))
        }))
    }

    /// The check, and the control after a failure of the connect. A control
    /// that never passed runs beside each check until it does.
    fn round(&self) -> Option<BoxFuture<'static, Seen>> {
        let check = self.check()?;
        let heard = self.optional.flows().heard();
        let (host, proved) = (self.host(), self.control_proved);
        Some(Box::pin(async move {
            let Some(host) = host else {
                return Seen::Check(check.await, None, heard);
            };
            if !proved {
                let (result, host) = tokio::join!(check, host);
                return Seen::Check(result, Some(host), heard);
            }
            let result = check.await;
            let control = match result {
                ProbeResult::ConnectFailed { .. } => Some(host.await),
                _ => None,
            };
            Seen::Check(result, control, heard)
        }))
    }

    /// Watch the link in place. `Err`: the network is lost, with the reason.
    /// `Ok`: it was up for `goal` with no failed check and no break, and a
    /// check that began after that time passed.
    async fn watch(&mut self, goal: Option<Duration>) -> Result<(), &'static str> {
        let start = Instant::now();
        let mut good_since = start;
        let mut dead_since: Option<Instant> = None;
        let mut misses = 0;
        let mut next = start;
        let mut began = start;
        let mut ended = start;
        let mut passed: Option<Instant> = None;
        let mut looked = start;
        let mut running: Option<BoxFuture<'static, Seen>> = None;
        let every = goal.map_or(QUIET, |_| CHECK_EVERY);
        let flows = self.optional.flows();
        let mut pace = Pace::new(flows.heard(), flows.spoke());
        loop {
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
            if self.optional.alive() {
                dead_since = None;
            } else {
                good_since = now;
                if now - *dead_since.get_or_insert(now) >= LOST_AFTER {
                    let host = self.host().filter(|_| self.control_proved);
                    let Some(host) = host else {
                        return Err(NO_SESSION);
                    };
                    // The host first: a check waits for a session.
                    dead_since = Some(now);
                    running = Some(Box::pin(async move { Seen::Host(host.await) }));
                }
            }
            if let Some(end) = goal.map(|goal| good_since + goal).filter(|end| now >= *end) {
                let evidence = self.proved && !matches!(self.check, Check::None);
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
            if running.is_none() && now >= next {
                running = self.round();
                began = now;
                next = now + every;
            }
            let look = tokio::time::sleep(LOOK.min(match running {
                Some(_) => LOOK,
                None => next.saturating_duration_since(now),
            }));
            let seen = async {
                match running.as_mut() {
                    Some(work) => work.await,
                    None => std::future::pending().await,
                }
            };
            let seen = tokio::select! {
                () = look => continue,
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
            let learns = !self.proved || (self.control_way.is_some() && !self.control_proved);
            next = ended
                + match learns && ended - start < QUIET {
                    true => CHECK_EVERY,
                    false => every,
                };
            // The bytes of the check itself ask for nothing.
            pace = Pace::new(flows.heard(), flows.spoke());
            let (result, control, heard) = match seen {
                Seen::Host(true) if dead_since.is_some() => return Err(NO_SESSION),
                // The host is out: the wait for a session starts again.
                Seen::Host(_) => {
                    next = ended + DOUBT_GAP;
                    continue;
                }
                Seen::Check(result, control, heard) => (result, control, heard),
            };
            let host_out = control == Some(false) && self.control_proved;
            self.control_proved |= control == Some(true);
            if let ProbeResult::Ok(_) = result {
                self.proved = true;
                misses = 0;
                passed = Some(began);
                continue;
            }
            if !self.proved {
                continue;
            }
            good_since = ended;
            let failed = matches!(result, ProbeResult::ConnectFailed { .. });
            if failed && (host_out || self.optional.flows().heard() != heard) {
                misses = 0;
                next = ended + DOUBT_GAP;
                continue;
            }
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
