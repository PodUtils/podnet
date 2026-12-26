//! The health of the members of a group (T-097): a TCP probe through each
//! member, and the steps of its state. The probe dials through the way of
//! its own member, never through the group. The tests give the time.
//!
//! The steps, with K misses to go down and R successes to come back:
//!
//! * `Up`: a miss gives `Cooldown` (the member still takes flows).
//! * `Cooldown`: R successes in a row, and the cooldown time since the
//!   first miss, give `Up`. K misses in a row give `Down`, when each is a
//!   clean failure and the control probe of the group passed. A probe
//!   that flaps keeps the member in `Cooldown`.
//! * `Down`: a success gives `Probation`.
//! * `Probation`: R successes in a row give `Up`; a clean miss with a
//!   passed control gives `Down`.
//!
//! A failure of the control probe is an outage of each member (the host,
//! not the member): no member goes down for it.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::balance::Health;
use super::{Class, Failure, Stage, Target, Way};

/// The thresholds of the steps. K > R > 1 and R > K/2, so that a probe
/// that flaps does not take a member back at once (GitHub #373).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    /// K: the misses in a row that take a member down.
    pub down_after: u32,
    /// R: the successes in a row that take a member up.
    pub up_after: u32,
    /// The least time in `Cooldown` before `Up`.
    pub cooldown: Duration,
    /// The time between two probes.
    pub interval: Duration,
    /// The limit of one probe.
    pub timeout: Duration,
    /// How many passing probe times `Tracker` keeps for `rtt_floor` (0: none).
    pub rtt_window: usize,
}

/// The most passing probe times that a window keeps.
pub const MAX_RTT_WINDOW: usize = 64;

impl Default for Thresholds {
    fn default() -> Thresholds {
        Thresholds {
            down_after: 4,
            up_after: 3,
            cooldown: Duration::from_secs(30),
            interval: Duration::from_secs(10),
            timeout: Duration::from_secs(5),
            rtt_window: 8,
        }
    }
}

impl Thresholds {
    /// The probe that `podnet route` runs with no `health` section for a
    /// group of two members or more: a probe each second, 800 ms each,
    /// three misses in a row to go down, two passes to come back, and two
    /// seconds of cooldown. Under `protect`, the first miss stops new
    /// flows to the member while another member is `Up`.
    pub fn auto() -> Thresholds {
        Thresholds {
            down_after: 3,
            up_after: 2,
            cooldown: Duration::from_secs(2),
            interval: Duration::from_secs(1),
            timeout: Duration::from_millis(800),
            rtt_window: 8,
        }
    }

    /// Refuse thresholds that break K > R > 1 and R > K/2. The line names
    /// the keys `down_after` (K) and `up_after` (R) with their values.
    pub fn check(&self) -> Result<(), Failure> {
        self.check_given(true, true)
    }

    /// [`Thresholds::check`] for the keys of a file: `down_given` and
    /// `up_given` say whether the file gives `down_after` and `up_after`.
    /// A value that the file does not give is marked `(the default)`
    /// (GitHub #991).
    pub fn check_given(&self, down_given: bool, up_given: bool) -> Result<(), Failure> {
        let (k, r) = (self.down_after, self.up_after);
        if self.rtt_window > MAX_RTT_WINDOW {
            return Err(Failure::new(
                Stage::Connect,
                Class::Config,
                format!("the window of round-trip times is 0 to {MAX_RTT_WINDOW}"),
            ));
        }
        if k > r && r > 1 && 2 * r > k {
            return Ok(());
        }
        let shown = |key: &str, value: u32, given: bool| match given {
            true => format!("{key} {value}"),
            false => format!("{key} {value} (the default)"),
        };
        Err(Failure::new(
            Stage::Connect,
            Class::Config,
            format!(
                "{} and {} need down_after > up_after > 1 and up_after > down_after / 2",
                shown("down_after", k, down_given),
                shown("up_after", r, up_given)
            ),
        ))
    }
}

/// The result of one probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeResult {
    /// The connect worked, in this time.
    Ok(Duration),
    /// The connect failed; `clean` is true for a refusal, an unreachable
    /// host or a reset (a failure that the member gives, not a time out).
    ConnectFailed { clean: bool },
    /// The probe left by another egress than the one of the member.
    WrongEgress,
    /// The member's credential is gone (a WARP session to renew).
    AuthExpired,
}

impl ProbeResult {
    fn ok(self) -> bool {
        matches!(self, ProbeResult::Ok(_))
    }

    fn clean(self) -> bool {
        matches!(
            self,
            ProbeResult::ConnectFailed { clean: true }
                | ProbeResult::WrongEgress
                | ProbeResult::AuthExpired
        )
    }
}

/// A TCP connect to `target` through `way` (the member's own way), closed
/// at once, with its time.
pub async fn probe(way: &Way, target: &Target, timeout: Duration) -> ProbeResult {
    let start = Instant::now();
    match tokio::time::timeout(timeout, way.dial.dial(target, start + timeout)).await {
        Ok(Ok(conn)) => {
            drop(conn);
            ProbeResult::Ok(start.elapsed())
        }
        Ok(Err(e)) => failed(&e),
        Err(_) => ProbeResult::ConnectFailed { clean: false },
    }
}

/// The probe result of a failure of a dial. A refusal of the credential
/// (`Refused`) or its loss (`Revoked`) is `AuthExpired`: a WARP member renews
/// its link for it (T-097, item 10). A time out or a temporary failure is a
/// miss that is not clean; each other class is a clean miss.
pub fn failed(failure: &Failure) -> ProbeResult {
    match failure.class {
        Class::Refused | Class::Revoked => ProbeResult::AuthExpired,
        Class::Timeout | Class::TempFail => ProbeResult::ConnectFailed { clean: false },
        _ => ProbeResult::ConnectFailed { clean: true },
    }
}

/// The most bytes that an echo endpoint may answer.
const ECHO_LIMIT: u64 = 128;

/// The egress check of a member (T-097): connect through `way` to `echo`,
/// a TCP service of the operator that writes the address it sees as the peer
/// (an IP address, with an optional port, then a new line or the end) and
/// closes. The address must be `expect`, else the result is `WrongEgress`.
/// An answer that is no address is a miss that is not clean. The time is the
/// time of the whole check.
pub async fn probe_egress(
    way: &Way,
    echo: &Target,
    expect: std::net::IpAddr,
    timeout: Duration,
) -> ProbeResult {
    use tokio::io::AsyncReadExt as _;
    let start = Instant::now();
    let deadline = start + timeout;
    let mut conn = match tokio::time::timeout_at(deadline, way.dial.dial(echo, deadline)).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => return failed(&e),
        Err(_) => return ProbeResult::ConnectFailed { clean: false },
    };
    let mut answer = Vec::new();
    let read = tokio::time::timeout_at(
        deadline,
        (&mut conn.io).take(ECHO_LIMIT).read_to_end(&mut answer),
    )
    .await;
    if !matches!(read, Ok(Ok(_))) {
        return ProbeResult::ConnectFailed { clean: false };
    }
    match echoed_address(&String::from_utf8_lossy(&answer)) {
        Some(seen) if seen == expect => ProbeResult::Ok(start.elapsed()),
        Some(_) => ProbeResult::WrongEgress,
        None => ProbeResult::ConnectFailed { clean: false },
    }
}

/// The address in the answer of an echo endpoint: `IP`, `IP:PORT`,
/// `[IP]:PORT`, on the first line.
fn echoed_address(text: &str) -> Option<std::net::IpAddr> {
    let word = text.split_whitespace().next()?;
    if let Ok(ip) = word.parse::<std::net::IpAddr>() {
        return Some(ip);
    }
    word.parse::<std::net::SocketAddr>().ok().map(|a| a.ip())
}

/// The state of one member, between the probes.
#[derive(Clone, Debug)]
pub struct Tracker {
    health: Health,
    misses: u32,
    hits: u32,
    since: Option<Instant>,
    rtt: Option<Duration>,
    /// The last passing probe times, the oldest first (`Thresholds::rtt_window`).
    window: VecDeque<Duration>,
    /// The last probe, when it did not pass.
    miss: Option<ProbeResult>,
}

/// The result of one step: the new health, and whether to renew the
/// member (a WARP member: `AuthExpired`, or the step to `Down`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub health: Health,
    pub renew: bool,
}

impl Default for Tracker {
    fn default() -> Tracker {
        Tracker {
            health: Health::Up,
            misses: 0,
            hits: 0,
            since: None,
            rtt: None,
            window: VecDeque::new(),
            miss: None,
        }
    }
}

impl Tracker {
    pub fn health(&self) -> Health {
        self.health
    }

    /// The time of the last probe that passed.
    pub fn rtt(&self) -> Option<Duration> {
        self.rtt
    }

    /// Why the last probe did not pass, in words; `None` when it passed.
    pub fn reason(&self) -> Option<&'static str> {
        Some(match self.miss? {
            ProbeResult::Ok(_) => return None,
            ProbeResult::ConnectFailed { clean: true } => "the probe failed",
            ProbeResult::ConnectFailed { clean: false } => "the probe had no answer in time",
            ProbeResult::WrongEgress => "the probe left by another egress",
            ProbeResult::AuthExpired => "the credential was refused",
        })
    }

    /// The least of the window of passing probe times; the last passing
    /// time when the window is off. A probe that shares a loaded member
    /// reads long when the member is busy, so the least is the input of
    /// `minrtt`. The window changes no health step.
    pub fn rtt_floor(&self) -> Option<Duration> {
        self.window.iter().min().copied().or(self.rtt)
    }

    /// Put the member `Down` at once (a failed control probe of a link
    /// member, T-288). The next passing probe gives `Probation`.
    pub fn drop_now(&mut self) -> Step {
        let before = self.health;
        self.health = Health::Down;
        self.hits = 0;
        self.since = None;
        Step {
            health: Health::Down,
            renew: before != Health::Down,
        }
    }

    /// Take the probe `result` at `now`. `control` is the result of the
    /// control probe of the group in this interval.
    pub fn observe(
        &mut self,
        result: ProbeResult,
        control: bool,
        now: Instant,
        t: &Thresholds,
    ) -> Step {
        self.miss = (!result.ok()).then_some(result);
        if let ProbeResult::Ok(rtt) = result {
            self.rtt = Some(rtt);
            if t.rtt_window == 0 {
                self.window.clear();
            } else {
                while self.window.len() >= t.rtt_window {
                    self.window.pop_front();
                }
                self.window.push_back(rtt);
            }
            self.hits += 1;
            self.misses = 0;
        } else {
            self.misses += 1;
            self.hits = 0;
        }
        // A miss counts for the step down only when it is clean and the
        // control passed: an outage of each member keeps each one.
        let may_go_down = !result.ok() && result.clean() && control;
        let before = self.health;
        self.health = match self.health {
            // A flow through a member of the wrong egress would leave by
            // another address: the member leaves the pick at once, whatever
            // the control says (the control is about the reach, not this).
            _ if result == ProbeResult::WrongEgress => Health::Down,
            Health::Up if !result.ok() => {
                self.since = Some(now);
                Health::Cooldown
            }
            Health::Up => Health::Up,
            Health::Cooldown if may_go_down && self.misses >= t.down_after => Health::Down,
            Health::Cooldown
                if self.hits >= t.up_after
                    && self
                        .since
                        .is_none_or(|s| now.saturating_duration_since(s) >= t.cooldown) =>
            {
                Health::Up
            }
            Health::Cooldown => Health::Cooldown,
            Health::Down if result.ok() => Health::Probation,
            Health::Down => Health::Down,
            Health::Probation if may_go_down => Health::Down,
            Health::Probation if self.hits >= t.up_after => Health::Up,
            Health::Probation => Health::Probation,
        };
        if self.health == Health::Up {
            self.since = None;
        }
        Step {
            health: self.health,
            renew: result == ProbeResult::AuthExpired
                || (self.health == Health::Down && before != Health::Down),
        }
    }
}

#[cfg(test)]
mod egress_tests;
#[cfg(test)]
mod tests;
