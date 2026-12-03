//! The hosts of a [`super::Relay`] (T-680): the hosts that the user named,
//! or the default host and the alternates of its pool. `pod-relay` writes
//! the pool file again after a mint (`spawn_pool_refresh`). A long run (one
//! relay for the process, as the relay leg of WARP) reads the file again at
//! the next connect, only when its time of change, its size or its inode
//! changed (a write of `pod-relay` is a new file and a rename).
//! `pod_relay::open` puts the hosts in the order of its record of failures
//! (`pod_relay::failures`) at each open: this list gives only the members.

use std::os::unix::fs::MetadataExt as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use pod_relay::cache::Cache;
use pod_relay::relay::RelayList;

/// The hosts of a relay.
#[derive(Clone, Debug)]
pub(super) enum Hosts {
    /// The hosts that the user named, or one host: they stay as they are.
    Named(RelayList),
    /// The default host and the alternates of its pool.
    Pool {
        /// The default host: always the first host of the list.
        first: pod_relay::Relay,
        live: Arc<Mutex<Read>>,
    },
}

/// The last read of the pool file.
#[derive(Debug)]
pub(super) struct Read {
    stamp: Stamp,
    list: RelayList,
}

/// The time of change, the size and the inode of the pool file in each
/// directory of the cache: `None` for a directory with no file.
type Stamp = Vec<Option<(SystemTime, u64, u64)>>;

impl Hosts {
    /// The hosts of the default host and its pool in `cache`, as the cache
    /// holds them now.
    pub(super) fn pool(cache: &Cache) -> Result<Hosts, String> {
        let first = pod_relay::Relay {
            host: pod_relay::default_relay_host().to_string(),
            port: 443,
        };
        let stamp = stamp(cache);
        let list = read(cache)?;
        Ok(Hosts::Pool {
            first,
            live: Arc::new(Mutex::new(Read { stamp, list })),
        })
    }

    /// The first host. The first host of a pool never changes.
    pub(super) fn first(&self) -> &pod_relay::Relay {
        match self {
            Hosts::Named(list) => list.primary(),
            Hosts::Pool { first, .. } => first,
        }
    }

    /// The hosts to try now. A pool file that changed since the last read
    /// is read again; a file that cannot be read keeps the last list.
    pub(super) fn current(&self, cache: &Cache) -> RelayList {
        let (first, live) = match self {
            Hosts::Named(list) => return list.clone(),
            Hosts::Pool { first, live } => (first, live),
        };
        let mut last = live.lock().unwrap_or_else(PoisonError::into_inner);
        let now = stamp(cache);
        if now != last.stamp {
            match read(cache) {
                Ok(list) if list.primary() == first => {
                    if list != last.list {
                        tracing::info!(
                            relay = %first.name(),
                            hosts = list.hosts.len(),
                            "the relay pool changed; the next connect uses it"
                        );
                    }
                    last.list = list;
                }
                Ok(_) => {
                    tracing::warn!("the relay pool has another first host; the last list stays")
                }
                Err(err) => tracing::warn!(error = %err, "the relay pool: the last list stays"),
            }
            last.stamp = now;
        }
        last.list.clone()
    }
}

/// The default host and up to `pod_relay::relay::MAX_ALTERNATES` hosts of
/// its pool in `cache` (the seed of `pod-relay` when no pool is cached).
fn read(cache: &Cache) -> Result<RelayList, String> {
    let pool = pod_relay::pool::alternates(cache, pod_relay::default_relay_host());
    pod_relay::relay::select_relays(None, None, &pool)
}

/// The [`Stamp`] of the pool file of the default host in `cache`.
fn stamp(cache: &Cache) -> Stamp {
    let name = pod_relay::pool::file_name(pod_relay::default_relay_host());
    cache
        .read_dirs()
        .iter()
        .map(|dir: &PathBuf| {
            let meta = std::fs::metadata(dir.join(&name)).ok()?;
            Some((meta.modified().ok()?, meta.len(), meta.ino()))
        })
        .collect()
}
