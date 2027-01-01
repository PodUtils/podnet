//! The networks of the file come up ([`Router::up_with`]).
//!
//! 1. The spec, the state directory and the network of each entry, in the
//!    order of the names: a fault of the file is the first thing to show.
//! 2. The first try of each optional network starts and goes on in the
//!    background ([`super::optional`]). The start does not wait for it.
//! 3. Each other network comes up, all at the same time. The start reads the
//!    results in the order of the names, so that the network of a failure
//!    does not depend on which one failed first. After a failure, the links
//!    close, and a start that registers a WARP device saves it first.
//! 4. A network whose WARP front door showed another key than the pinned one
//!    comes up again after a pause, until the limit of [`KeyWait`]: WARP's
//!    side shows another key at times. No try takes that key.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::time::Instant;

use super::life::fail::NetworkAt;
use super::{control, optional, Config, Router};
use crate::hop::{door_cert, door_issuer, DoorCert};
use crate::network::{Ctx, Link, Network, Way};

/// The longest close of the links of a start that failed.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);
/// The limit of the tries after another key, for a start with no
/// `--start-timeout`.
pub(super) const KEY_LIMIT: Duration = Duration::from_secs(60);
/// The least time before the limit in which one more try starts.
const LAST_TRY: Duration = Duration::from_secs(1);

/// The tries of the networks whose WARP front door showed another key than
/// the pinned one.
#[derive(Default)]
pub(super) struct KeyWait {
    /// The end of the tries. `None`: the first failure is the end.
    pub until: Option<Instant>,
    /// The failure of the last round, for a caller that ends the start in a
    /// pause or in a try.
    last: Mutex<Option<anyhow::Error>>,
}

impl KeyWait {
    pub fn until(end: Instant) -> KeyWait {
        KeyWait {
            until: Some(end),
            last: Mutex::default(),
        }
    }

    /// The failure of a network that waits for the right key.
    pub fn take(&self) -> Option<anyhow::Error> {
        self.set(None)
    }

    fn set(&self, err: Option<anyhow::Error>) -> Option<anyhow::Error> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *last, err)
    }

    /// The pause after `failures` rounds that began `since`; `None` at the
    /// limit. The last pauses get shorter, so that a try runs near the limit.
    fn pause(&self, failures: u32, since: Instant) -> Option<Duration> {
        let left = self.until?.saturating_duration_since(Instant::now());
        let pause = optional::wait(failures, since.elapsed()).min(left / 2);
        (left >= LAST_TRY).then_some(pause)
    }
}

/// True when a later try can pass: WARP's side showed another key than the
/// pinned one. A certificate of a middlebox stays, so it is false for that
/// one. A network that waits for its key (`waits`) also stays with a failure of
/// the moment: the API of WARP fails in the same minutes.
fn passes(err: &anyhow::Error, waits: bool) -> bool {
    use pod_warp::tls::{PIN_MISMATCH, SHOWN};
    let text = format!("{err:#}");
    if !text.contains(PIN_MISMATCH) {
        use crate::exit::{CONFIG, NO_PERM, USAGE};
        return waits && !matches!(crate::exit::code_of(err), CONFIG | NO_PERM | USAGE);
    }
    // Each leg (the direct one, the relay) can name an issuer.
    text.split(SHOWN).skip(1).any(|rest| {
        // WARP's own certificates name no issuer.
        rest.starts_with("an unnamed issuer")
            || door_issuer(&format!("{SHOWN}{rest}"))
                .is_some_and(|issuer| door_cert(issuer) != DoorCert::Middlebox)
    })
}

/// An optional network: its name, its spec, and what its first try needs. A network
/// that opens on demand has no try at the start.
type FirstTry<'a> = (&'a String, &'a String, Option<(Arc<dyn Network>, Ctx)>);

/// The networks after the start.
struct Started {
    ways: HashMap<String, Way>,
    links: HashMap<String, Link>,
    firsts: Vec<(String, Option<optional::Try>)>,
}

impl Router {
    /// [`Router::up`] with the networks of `connect`. A renew of the control
    /// uses the same connector.
    pub async fn up_with(config: &Config, connect: control::Connector) -> Result<Router> {
        Router::up_waiting(config, connect, &KeyWait::default()).await
    }

    /// [`Router::up_with`] with more tries after another key of WARP.
    pub(super) async fn up_waiting(
        config: &Config,
        connect: control::Connector,
        keys: &KeyWait,
    ) -> Result<Router> {
        let mut needed = Vec::new();
        let mut tries = Vec::new();
        for (name, spec) in &config.networks {
            let at = || NetworkAt(name.clone());
            let network =
                connect(spec).map_err(|e| anyhow::anyhow!("{}", e.text()).context(at()))?;
            // The context that a renew gives: the name of the network (its
            // settings with the suffix of the name: TURN, the roads of
            // T-126) and its directory `state_dir/NAME` (its identity, so
            // that a restart of the router registers no new WARP device,
            // T-636).
            let ctx = control::ctx_in(config.state_dir.as_deref(), name)
                .map_err(|e| anyhow::anyhow!("state_dir: {e}").context(at()))?;
            match config.optional.contains_key(name) {
                true => {
                    let now = config.start.get(name) != Some(&optional::Start::OnDemand);
                    tries.push((name, spec, now.then_some((network, ctx))));
                }
                false => needed.push((name, network, ctx)),
            }
        }
        let started = Router::start_networks(needed, tries, keys).await;
        let Started {
            ways,
            links,
            firsts,
        } = match started {
            Ok(started) => started,
            Err(e) => {
                // A WARP device that is being registered beside the network
                // that failed is saved first.
                optional::settled().await;
                return Err(e);
            }
        };
        let router = Router::build(config, ways)?;
        router.live.guests.watch_host();
        router.control.set_connector(connect);
        router.control.keep(links).await;
        if !router.tcp_splits.is_empty() {
            // The key of this install proves the router to the far host.
            let dir = crate::identity::default_dir()?;
            let me = Arc::new(crate::identity::create(&dir).context("splits")?);
            for (_, split) in &router.tcp_splits {
                split.check()?;
                split.start(me.clone());
            }
        }
        router.say_far_names();
        for (name, first) in firsts {
            router.start_optional(&name, first);
        }
        Ok(router)
    }

    async fn start_networks(
        needed: Vec<(&String, Arc<dyn Network>, Ctx)>,
        tries: Vec<FirstTry<'_>>,
        keys: &KeyWait,
    ) -> Result<Started> {
        let mut ways = HashMap::new();
        let mut firsts = Vec::new();
        for (name, spec, first) in tries {
            let first = first.map(|(network, ctx)| optional::first(network, ctx));
            let first = first.transpose().context(NetworkAt(name.clone()))?;
            firsts.push((name.clone(), first));
            ways.insert(name.clone(), optional::not_up(name, spec));
        }
        let mut links: HashMap<String, Link> = HashMap::new();
        let since = Instant::now();
        let mut rounds = 0;
        let mut round = needed;
        let failed = loop {
            let starts: Vec<_> = round
                .iter()
                .map(|(_, network, ctx)| match rounds {
                    0 => optional::start(network.clone(), ctx.clone(), false),
                    _ => optional::quiet(network.clone(), ctx.clone(), false),
                })
                .collect();
            let mut failed = None;
            let mut wrong_key = None;
            let mut next = Vec::new();
            for ((name, network, ctx), start) in round.into_iter().zip(starts) {
                let at = || NetworkAt(name.clone());
                match start.await.context(at()) {
                    Ok(link) => match link.way.clone() {
                        Some(way) => {
                            ways.insert(name.clone(), way);
                            links.insert(name.clone(), link);
                        }
                        None => {
                            let e = anyhow::anyhow!("the network gives no way out");
                            failed = Some(e.context(at()));
                        }
                    },
                    Err(e) if keys.until.is_some() && passes(&e, rounds > 0) => {
                        wrong_key.get_or_insert(e);
                        next.push((name, network, ctx));
                    }
                    Err(e) => failed = Some(e),
                }
                // After a failure, a drop gives up each start that is left.
                if failed.is_some() {
                    break;
                }
            }
            if failed.is_some() || next.is_empty() {
                keys.take();
                break failed;
            }
            if rounds == 0 {
                for (name, ..) in &next {
                    eprintln!(
                        "podnet: route  network {name}  WARP shows another key than the pinned one; the start tries again"
                    );
                }
            }
            rounds += 1;
            keys.set(wrong_key);
            match keys.pause(rounds, since) {
                Some(pause) => tokio::time::sleep(pause).await,
                None => break keys.take(),
            }
            round = next;
        };
        let Some(e) = failed else {
            return Ok(Started {
                ways,
                links,
                firsts,
            });
        };
        let closes = links.into_values().map(Link::close);
        let _ = tokio::time::timeout(CLOSE_LIMIT, futures::future::join_all(closes)).await;
        Err(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Class, Failure, Stage};

    /// Which failures of WARP get one more try, at the first one and for a
    /// network that waits for its key.
    #[test]
    fn a_later_try_passes_only_after_another_key_of_warp() {
        let shown = |issuer: &str| {
            format!("MASQUE peer key does not match the pinned key; the door showed a certificate of {issuer}")
        };
        let (warp, outage, middlebox) = (
            shown("an unnamed issuer"),
            shown("CN=YE1, O=Let's Encrypt"),
            shown("CN=Corp Proxy Root"),
        );
        let rows = [
            (Class::Protocol, warp.clone(), true, true),
            (Class::Protocol, outage.clone(), true, true),
            (Class::Protocol, shown("O=Cloudflare, Inc."), true, true),
            (Class::Protocol, middlebox.clone(), false, false),
            (
                Class::Protocol,
                format!("{middlebox}; and through the relay r: {outage}"),
                true,
                true,
            ),
            (
                Class::Unavailable,
                "the API gives HTTP 500".into(),
                false,
                true,
            ),
            (Class::Config, "a bad identity file".into(), false, false),
        ];
        for (class, text, first, waits) in rows {
            let err = anyhow::Error::new(Failure::new(Stage::Warp, class, text.clone()))
                .context(NetworkAt("w".into()));
            assert_eq!(
                (passes(&err, false), passes(&err, true)),
                (first, waits),
                "{text}"
            );
        }
    }

    /// The pauses end at the limit, and the last try starts near it.
    #[tokio::test(start_paused = true)]
    async fn the_pauses_after_another_key_end_at_the_limit() {
        for secs in [3, 60, 600] {
            let (since, limit) = (Instant::now(), Duration::from_secs(secs));
            let keys = KeyWait::until(since + limit);
            let mut rounds = 1;
            while let Some(pause) = keys.pause(rounds, since) {
                tokio::time::sleep(pause).await;
                rounds += 1;
            }
            let took = since.elapsed();
            assert!(
                took <= limit && took + LAST_TRY > limit,
                "{secs} s: {took:?}"
            );
            assert!(rounds < 80, "{secs} s: {rounds} rounds");
        }
        assert!(KeyWait::default().pause(1, Instant::now()).is_none());
    }
}
