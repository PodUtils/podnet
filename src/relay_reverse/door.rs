//! The pair of a node with several ways: what its door at the relay needs, with
//! the lock, the warnings and the renewal of the node of one pair. The
//! module of the ways makes the door.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use pod_core::Event;
use pod_relay::pair::given::UNKNOWN_EXPIRY;
use pod_relay::reverse::{self as road, state::NodeState};
use pod_ways::{Cause, Miss};

use super::node::{says_stopped, token_refused};
use super::{left_of, life, limits, pairfile, Pair};
use crate::exit::{fault, Fault};
use crate::instances::Held;
use crate::ws_relay::Relay;

/// What the failure of the door of a pair says of the pair.
pub(crate) enum Said {
    /// The owner stopped it.
    Stopped,
    /// It is over at the relay.
    Over(String),
    /// Another node of the pair took its name, as on a new host.
    Taken,
    /// The relay refuses it before its end.
    Refused(String),
    /// Nothing: the relay is away.
    Nothing,
}

impl Said {
    pub(crate) fn of(miss: &Miss) -> Said {
        let why = miss.to_string();
        match miss {
            _ if miss.cause() == Cause::Stopped || says_stopped(&why) => Said::Stopped,
            Miss::Over(Cause::Refused, _) => Said::Taken,
            Miss::Over(..) => Said::Over(why),
            Miss::Again(Cause::Refused, _) if token_refused(&why) => Said::Refused(why),
            Miss::Again(Cause::Refused, _) if why == PASSED => Said::Over(why),
            Miss::Again(..) | Miss::Busy(..) => Said::Nothing,
        }
    }
}

/// The words of `RelayDoor` for a refusal after the end of the pair.
const PASSED: &str = "The pair expired.";

/// The parts of the door of a pair, for one run of the node.
pub(crate) struct PairDoor {
    relay: Relay,
    pair: pod_relay::pair::Pair,
    settings: road::Settings,
    life: Arc<life::Life>,
    _lock: Option<Held>,
}

impl PairDoor {
    /// The door of `pair`. The node takes the name from an older socket when no
    /// other program of this host runs the pair.
    pub(crate) async fn new(pair: &Pair) -> Result<PairDoor> {
        let relay = Relay::single(&pair.relay, None).map_err(|e| fault(Fault::Config, e))?;
        let life = Arc::new(life::Life::new(pair));
        let lock = pair.file.as_deref().and_then(life::lock);
        limits::learn(&relay, limits::NODE_READS).await;
        let settings = road::Settings {
            // Each session has the layer, which says its end itself. A wait
            // here would hold each operator that ends.
            half_close: None,
            pair_file: pair.file.clone(),
            replace: lock.is_some(),
            node: Arc::new(NodeState::new(Arc::new(lines(pair, life.clone())))),
            ..road::Settings::default()
        };
        // An end that passed says nothing: another program can have renewed the
        // pair (`node.rs`).
        let ends = match left_of(life.ends()).is_zero() {
            true => UNKNOWN_EXPIRY,
            false => pair.inner.expires_ms,
        };
        Ok(PairDoor {
            pair: pair.inner.with_expiry(ends),
            relay,
            settings,
            life,
            _lock: lock,
        })
    }

    pub(crate) fn relay(&self) -> &Relay {
        &self.relay
    }

    pub(crate) fn pair(&self) -> pod_relay::pair::Pair {
        self.pair.with_expiry(self.pair.expires_ms)
    }

    pub(crate) fn settings(&self) -> road::Settings {
        self.settings.clone()
    }

    /// The end of the pair, in milliseconds since the epoch.
    pub(crate) fn ends(&self) -> u64 {
        self.life.ends()
    }

    /// Warn before the end of a pair that is not renewed. Does not end.
    pub(crate) async fn warn(&self, follow: bool) {
        self.life.warn(follow).await;
    }

    /// Ends when the end of `pair` passed, the relay is away and `dir` has a
    /// next pair.
    pub(crate) async fn over(&self, dir: Option<&Path>, pair: &Pair) {
        self.life.over(dir, &pair.inner).await;
    }

    /// Whether `dir` has a stored pair that ends later than `pair`.
    pub(crate) fn has_next(&self, dir: Option<&Path>, pair: &Pair) -> bool {
        dir.is_some_and(|dir| pairfile::next(dir, &pair.inner).is_some())
    }
}

/// The lines of the node of the relay: to its life and to the log.
fn lines(pair: &Pair, life: Arc<life::Life>) -> impl Fn(Event) + Send + Sync + 'static {
    let (name, url) = (pair.name.clone(), pair.relay.clone());
    // The door says each loss with its cause (`way.down`).
    let tries = life::Tries::new(true);
    move |event: Event| {
        let line = event.text.as_str();
        life.heard(line);
        let says = tries.says(line, Instant::now());
        if line.starts_with("online") {
            tracing::info!(name = %name, "the node is connected to the relay");
        } else if says {
            tracing::warn!(name = %name, relay = %url, "{line}");
        } else {
            tracing::debug!(name = %name, relay = %url, "{line}");
        }
    }
}
