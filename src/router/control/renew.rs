//! The links that the control socket and the task of an optional network
//! replace: a rotate, a reconnect, and the link of a new try.

use std::sync::Arc;

use anyhow::Result;
use tokio::time::Instant;

use super::{lock, Answer, ControlState, CONTROL_LIMIT, VERB_LIMIT};
use crate::network::{Alive, Cut, Dial, Link, Swap};
use crate::router::optional::{self, Optional};

tokio::task_local! {
    /// The end of the waits of a verb of the control socket for a network.
    pub(super) static END: Instant;
}

/// `work`, which waits for the network `name`, to the end of the time of its verb. The
/// error is the answer 504, and the verb takes back what it did.
pub(in crate::router) async fn in_time<T>(
    name: &str,
    work: impl std::future::Future<Output = T>,
) -> Result<T, Answer> {
    let end = END
        .try_with(|end| *end)
        .unwrap_or_else(|_| Instant::now() + VERB_LIMIT - CONTROL_LIMIT);
    tokio::time::timeout_at(end, work).await.map_err(|_| {
        let text = format!("{name}: the network did not come up in the time of the change");
        Answer::new(504, text)
    })
}

/// The refusal of a link for a network that a verb removed while the link started.
fn removed(name: &str) -> Answer {
    let text = format!("{name}: the network was removed while its new link started");
    Answer::new(409, text)
}

/// The refusal of a rotate of an optional network that is not up.
fn not_up(name: &str, optional: &Optional) -> Answer {
    let state = optional.state().word();
    let text =
        format!("{name}: the network is not up (its state is {state}): try again when it is up");
    Answer::new(409, text)
}

impl ControlState {
    /// The spec of each network: the words that a line hides.
    pub(in crate::router) fn spec_texts(&self) -> Vec<String> {
        lock(&self.specs).values().cloned().collect()
    }

    /// One more try of the optional network `name`, with its state
    /// directory.
    pub(in crate::router) fn try_of(&self, name: &str) -> Result<optional::Try> {
        let spec = lock(&self.specs).get(name).cloned().unwrap_or_default();
        let network = self.connect(&spec)?;
        let ctx = self.ctx_of(name)?;
        Ok(optional::again(network, ctx))
    }

    /// True while a try of the network `name` can make an identity that no
    /// file holds.
    pub(in crate::router) fn unsaved(&self, name: &str) -> bool {
        match (self.network_of(name), self.ctx_of(name)) {
            (Some(network), Ok(ctx)) => network.unsaved(&ctx),
            _ => false,
        }
    }

    /// Keep the new `link` of the optional network `name`; `put` puts its
    /// dialer behind the swap of the network.
    pub(in crate::router) async fn place(
        &self,
        name: &str,
        mut link: Link,
        put: impl FnOnce(&Swap, Arc<dyn Dial>, Option<Alive>),
    ) {
        let swap = lock(&self.swaps).get(name).cloned();
        if let (Some(swap), Some(way)) = (swap, link.way.take()) {
            put(&swap, way.dial, link.alive.take());
        }
        self.observe(name, &link);
        let old = self.links.lock().await.insert(name.to_string(), link);
        self.drain_link(old);
    }

    /// Take the link of the lost network `name`, to close it.
    pub(in crate::router) async fn take_link(&self, name: &str) -> Option<Link> {
        self.links.lock().await.remove(name)
    }

    /// Whether the network `name` is still the one that has `swap`.
    fn still(&self, name: &str, swap: &Arc<Swap>) -> bool {
        lock(&self.swaps)
            .get(name)
            .is_some_and(|now| Arc::ptr_eq(now, swap))
    }

    /// Make a new link of the network `name` and give it to the new flows
    /// (make before break). The old link ends after the drain time. With
    /// `rotate`, the network makes a new identity; it keeps its state
    /// directory either way. Rotations of one network keep a gap, and each
    /// attempt is logged.
    ///
    /// An optional network that is not up has no link to replace: a
    /// reconnect ends the wait for its next try and says what goes on (the
    /// note), and a rotate is refused (409).
    pub(super) async fn renew(&self, name: &str, rotate: bool) -> Result<Option<String>, Answer> {
        let swap = lock(&self.swaps)
            .get(name)
            .cloned()
            .ok_or_else(|| Answer::new(404, format!("{name:?} is not a network of the file")))?;
        let optional = self.optional(name);
        let life = match optional.as_ref().map(|o| (o, o.life())) {
            None => None,
            Some((_, Some(life))) => Some(life),
            Some((o, None)) if !rotate && o.ask() => {
                eprintln!("podnet: route  reconnect {name}: it opens now");
                return Ok(Some(format!("{name}: it was idle and opens now")));
            }
            Some((o, None)) if !rotate => {
                let note = format!("{name}: {}", o.try_now());
                eprintln!("podnet: route  reconnect {note}");
                return Ok(Some(note));
            }
            Some((o, None)) => return Err(not_up(name, o)),
        };
        let _one_at_a_time = self.busy.lock().await;
        if !self.still(name, &swap) {
            return Err(removed(name));
        }
        // The wait can be long: the network can be lost since.
        if let Some(o) = optional
            .as_ref()
            .filter(|_| life.as_ref().is_some_and(|l| l.ended()))
        {
            return Err(not_up(name, o));
        }
        if rotate {
            let gap = *self.rotate_gap.lock().unwrap_or_else(|e| e.into_inner());
            let mut last = self.last_rotate.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(wait) = last
                .get(name)
                .and_then(|at| gap.checked_sub(at.elapsed()))
                .filter(|w| !w.is_zero())
            {
                return Err(Answer::new(
                    429,
                    format!(
                        "{name}: rotated lately; try again in {} s",
                        wait.as_secs() + 1
                    ),
                ));
            }
            last.insert(name.to_string(), Instant::now());
        }
        let ctx = self.ctx_of(name)?;
        let connector = self
            .connector
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let spec = lock(&self.specs).get(name).cloned().unwrap_or_default();
        let network =
            connector(&spec).map_err(|e| Answer::new(502, format!("{name}: {}", e.text())))?;
        let work = if rotate {
            network.rotate(&ctx)
        } else {
            network.up(&ctx)
        };
        let up = in_time(name, work).await?;
        let mut link = up.map_err(|e| Answer::new(502, format!("{name}: {e:#}")))?;
        let Some(way) = link.way.take() else {
            link.close().await;
            return Err(Answer::new(
                502,
                format!("{name}: the network gives no way out"),
            ));
        };
        let went_down = || Answer::new(502, format!("{name}: the network went down first"));
        // A removal takes the lock of the links last. Under it, the network is still the
        // same one, or the new link ends.
        let mut links = self.links.lock().await;
        let refused = if !self.still(name, &swap) {
            Some(removed(name))
        } else {
            match (&optional, &life) {
                // The flows of the new link end with those of the old one when
                // the network is lost.
                (Some(optional), Some(life)) => {
                    let dial = Arc::new(Cut::new(way.dial, life.clone()));
                    let put = || drop(swap.replace(dial));
                    // A loss after the swap takes the old link: this one goes too.
                    let up = optional.renewed(life, link.alive.take(), put) && !life.ended();
                    (!up).then(went_down)
                }
                _ => {
                    swap.replace(way.dial);
                    None
                }
            }
        };
        if let Some(refused) = refused {
            drop(links);
            link.close().await;
            return Err(refused);
        }
        self.observe(name, &link);
        let old = links.insert(name.to_string(), link);
        drop(links);
        let what = if rotate { "rotate" } else { "reconnect" };
        eprintln!("podnet: route  {what} {name}");
        self.drain_link(old);
        Ok(None)
    }
}
