//! The open flows of a guest to an address that a rule opened. A flow does not
//! end when its rule goes: the log and the status say how many go on.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::network::{Target, Way};
use crate::router::rules_layers::Standing;

/// The choice of the rules for one flow.
pub struct Went {
    /// The name that the guest called, if any.
    pub name: Option<Target>,
    /// The addresses that a rule opened for it.
    pub ips: Vec<Ipv4Addr>,
    pub port: u16,
    pub datagram: bool,
    pub way: Way,
}

struct Row {
    went: Went,
    /// The log has the line of this flow.
    said: AtomicBool,
    /// The rules of the last look, and whether they still open the flow.
    judged: Mutex<Option<(Standing, bool)>>,
}

#[derive(Default)]
struct List {
    rows: HashMap<u64, Arc<Row>>,
    next: u64,
}

/// The open flows of one guest.
#[derive(Default)]
pub struct Flows(Mutex<List>);

/// One flow in the list, until its drop.
pub struct Held {
    id: u64,
    flows: Arc<Flows>,
}

/// The place of a flow in the list, once a rule opened its address.
pub type Mark = Arc<OnceLock<Held>>;

impl Drop for Held {
    fn drop(&mut self) {
        self.flows.lock().rows.remove(&self.id);
    }
}

impl Flows {
    fn lock(&self) -> std::sync::MutexGuard<'_, List> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn hold(self: &Arc<Self>, went: Went) -> Held {
        let mut list = self.lock();
        list.next += 1;
        let id = list.next;
        let row = Row {
            went,
            said: AtomicBool::new(false),
            judged: Mutex::default(),
        };
        list.rows.insert(id, Arc::new(row));
        Held {
            id,
            flows: self.clone(),
        }
    }

    fn rows(&self) -> Vec<Arc<Row>> {
        self.lock().rows.values().cloned().collect()
    }

    /// The flows that are open now, and how many of them the rules `now` do not
    /// open. `goes_on` asks the rules `now` about a flow.
    pub fn count(&self, now: &Standing, goes_on: impl Fn(&Went) -> bool) -> (usize, usize) {
        let rows = self.rows();
        let outlived = rows.iter().filter(|row| {
            let mut judged = row.judged.lock().unwrap_or_else(PoisonError::into_inner);
            match judged.as_ref().filter(|(of, _)| of.same(now)) {
                Some((_, good)) => !good,
                None => {
                    let good = goes_on(&row.went);
                    *judged = Some((now.clone(), good));
                    !good
                }
            }
        });
        let outlived = outlived.count();
        (rows.len(), outlived)
    }

    /// The flows that the rules do not open now and that the log does not have.
    pub fn new_outlived(&self, goes_on: impl Fn(&Went) -> bool) -> usize {
        let new = |row: &&Arc<Row>| {
            let good = goes_on(&row.went);
            // A flow whose rule came back gets a line when it goes again.
            !row.said.swap(!good, Ordering::Relaxed) && !good
        };
        self.rows().iter().filter(new).count()
    }
}
