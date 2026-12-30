//! The half-closed flows of a guest, for its status: one end closed its side,
//! and the other one did not. A program that waits for ever shows here (T-1024).

use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use podnet_netns::flows::Flows;

type Table = Box<dyn Fn() -> Option<(usize, Duration)> + Send + Sync>;

/// The tables of flows of the peer that is on the wire now.
#[derive(Default)]
pub struct Halves(Mutex<Vec<Table>>);

impl Halves {
    fn tables(&self) -> MutexGuard<'_, Vec<Table>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The tables of a new pump: the flows of the guest, and the published ones.
    pub(super) fn watch<A, B>(&self, own: &Arc<Flows<A>>, published: &Arc<Flows<B>>)
    where
        A: Eq + Hash + Clone + Send + Sync + 'static,
        B: Eq + Hash + Clone + Send + Sync + 'static,
    {
        let (own, published) = (Arc::downgrade(own), Arc::downgrade(published));
        *self.tables() = vec![
            Box::new(move || own.upgrade()?.halves()),
            Box::new(move || published.upgrade()?.halves()),
        ];
    }

    /// Their count, and the age of the oldest one in seconds.
    pub fn get(&self) -> (usize, Option<u64>) {
        let found: Vec<_> = self.tables().iter().filter_map(|table| table()).collect();
        let count = found.iter().map(|(count, _)| count).sum();
        let oldest = found.iter().map(|(_, age)| age.as_secs()).max();
        (count, oldest)
    }
}
