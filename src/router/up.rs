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

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};

use super::life::fail::NetworkAt;
use super::{control, optional, Config, Router};
use crate::network::{Ctx, Link, Network, Way};

/// The longest close of the links of a start that failed.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);

/// The networks after the start.
struct Started {
    ways: HashMap<String, Way>,
    links: HashMap<String, Link>,
    firsts: Vec<(String, optional::Try)>,
}

impl Router {
    /// [`Router::up`] with the networks of `connect`. A renew of the control
    /// uses the same connector.
    pub async fn up_with(config: &Config, connect: control::Connector) -> Result<Router> {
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
                true => tries.push((name, spec, network, ctx)),
                false => needed.push((name, network, ctx)),
            }
        }
        let started = Router::start_networks(needed, tries).await;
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
        for (name, first) in firsts {
            router.start_optional(&name, first);
        }
        Ok(router)
    }

    async fn start_networks(
        needed: Vec<(&String, Arc<dyn Network>, Ctx)>,
        tries: Vec<(&String, &String, Arc<dyn Network>, Ctx)>,
    ) -> Result<Started> {
        let mut ways = HashMap::new();
        let mut firsts = Vec::new();
        for (name, spec, network, ctx) in tries {
            let first = optional::first(network, ctx).context(NetworkAt(name.clone()))?;
            firsts.push((name.clone(), first));
            ways.insert(name.clone(), optional::not_up(name, spec));
        }
        let starts: Vec<_> = needed
            .into_iter()
            .map(|(name, network, ctx)| (name, optional::start(network, ctx, false)))
            .collect();
        let mut links: HashMap<String, Link> = HashMap::new();
        let mut failed = None;
        for (name, start) in starts {
            // After a failure, a drop gives up each start that is left.
            if failed.is_some() {
                break;
            }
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
                Err(e) => failed = Some(e),
            }
        }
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
