//! The names for which the way of one guest returned NXDOMAIN.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tokio::time::Instant;

use crate::network::{Balance, Class, Dial, Failure, Stage, Swap, Target, Way};
use crate::router::optional::Optionals;
use crate::router::rules_layers::Layers;

const LIMIT: usize = 4096;
const TTL: Duration = Duration::from_secs(60);

/// The generations of the ways that a dial can take.
#[derive(Default)]
pub(in crate::router) struct Routes {
    paths: Mutex<HashMap<usize, Arc<Path>>>,
}

#[derive(Default)]
struct Path {
    versions: Vec<Arc<AtomicU64>>,
    groups: Vec<Arc<Balance>>,
}

impl Path {
    fn version(&self) -> u64 {
        self.versions
            .iter()
            .fold(0u64, |sum, v| sum.wrapping_add(v.load(Ordering::Acquire)))
    }

    fn stable(&self) -> bool {
        self.groups
            .iter()
            .all(|g| g.members().len() == 1 || g.pinned().is_some())
    }
}

fn key(dial: &Arc<dyn Dial>) -> usize {
    Arc::as_ptr(dial) as *const () as usize
}

impl Routes {
    /// Read the paths again: the networks changed.
    pub(in crate::router) fn renew(&self, new: Routes) {
        let new = new.paths.into_inner().unwrap_or_else(|e| e.into_inner());
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = new;
    }

    pub(in crate::router) fn new(
        ways: &HashMap<String, Way>,
        groups: &[(String, Arc<Balance>)],
        swaps: &HashMap<String, Arc<Swap>>,
        optional: &Optionals,
    ) -> Self {
        let mut paths = HashMap::new();
        for (name, way) in ways {
            let mut path = Path::default();
            let mut seen = std::collections::HashSet::new();
            let mut pending = vec![name.clone()];
            while let Some(name) = pending.pop() {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let name = name.as_str();
                if let Some(swap) = swaps.get(name) {
                    path.versions.push(swap.generation());
                }
                if let Some(network) = optional.get(name) {
                    path.versions.push(network.out.generation());
                    pending.push(network.fallback());
                }
                if let Some((_, group)) = groups.iter().find(|(n, _)| n == name) {
                    path.groups.push(group.clone());
                    path.versions.push(group.selection_generation());
                    pending.extend(group.members().iter().map(|m| m.name.clone()));
                }
            }
            paths.insert(key(&way.dial), Arc::new(path));
        }
        Self {
            paths: Mutex::new(paths),
        }
    }

    pub(in crate::router) fn remove(&self, way: &Way) {
        let path = self
            .paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key(&way.dial));
        if let Some(path) = path {
            for generation in &path.versions {
                generation.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

pub(super) struct Route {
    path: Arc<Path>,
    version: u64,
    layers: Arc<Layers>,
    target: Target,
    way: Arc<dyn Dial>,
}

impl Route {
    fn current(&self) -> bool {
        self.layers.same_name_way(&self.target, &self.way)
    }
}

#[derive(Default)]
pub(super) struct Absent {
    pub(super) routes: OnceLock<Arc<Routes>>,
    table: Mutex<Table>,
}

#[derive(Default)]
struct Table {
    paths: Vec<(Arc<Path>, u64)>,
    entries: HashMap<String, (Instant, Route)>,
    order: VecDeque<String>,
}

impl Absent {
    pub(super) fn route(
        &self,
        layers: &Arc<Layers>,
        target: &Target,
        way: &Arc<dyn Dial>,
    ) -> Option<Route> {
        if !matches!(target, Target::Name { .. }) {
            return None;
        }
        let path = self
            .routes
            .get()?
            .paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key(way))?
            .clone();
        let version = path.version();
        if !path.stable() {
            return None;
        }
        Some(Route {
            path,
            version,
            layers: layers.clone(),
            target: target.clone(),
            way: way.clone(),
        })
    }

    /// Forget each name: the guest has other ways.
    pub(super) fn clear(&self) {
        *self.table.lock().unwrap_or_else(|e| e.into_inner()) = Table::default();
    }

    fn table(&self) -> std::sync::MutexGuard<'_, Table> {
        let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
        if table.paths.iter().any(|(p, v)| p.version() != *v) {
            table.entries.clear();
            table.order.clear();
            table.paths.clear();
        }
        table
    }

    pub(super) fn failed(&self, route: Option<Route>, e: &Failure) {
        let Some(route) = route else { return };
        let Target::Name { host, .. } = &route.target else {
            return;
        };
        if !no_name(host, e) || !route.current() {
            return;
        }
        let mut table = self.table();
        if route.path.version() != route.version {
            return;
        }
        if table.entries.contains_key(host) {
            table.order.retain(|n| n != host);
        } else if table.order.len() == LIMIT {
            if let Some(old) = table.order.pop_front() {
                table.entries.remove(&old);
            }
        }
        if !table.paths.iter().any(|(p, _)| Arc::ptr_eq(p, &route.path)) {
            table.paths.push((route.path.clone(), route.version));
        }
        table.order.push_back(host.clone());
        table
            .entries
            .insert(host.clone(), (Instant::now() + TTL, route));
    }

    pub(super) fn has(&self, name: &str) -> bool {
        let mut table = self.table();
        let Some((until, r)) = table.entries.get(name) else {
            return false;
        };
        if Instant::now() < *until && r.current() {
            return true;
        }
        table.entries.remove(name);
        table.order.retain(|n| n != name);
        false
    }
}

fn no_name(host: &str, e: &Failure) -> bool {
    if e.stage != Stage::Dns || e.class != Class::NotFound || crate::router::resolving::in_lookup(e)
    {
        return false;
    }
    let Some(reason) = e.text().strip_prefix(host) else {
        return false;
    };
    let Some(place) = reason.strip_suffix(pod_dns::NXDOMAIN) else {
        return false;
    };
    place == ": "
        || place == " through WARP: "
        || place
            .strip_prefix(": ")
            .and_then(|p| p.strip_suffix(&format!(": {host}: ")))
            .is_some_and(|p| p.parse::<std::net::IpAddr>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{parse, Router};
    use podnet_netns::dns::{build_query, TYPE_A, TYPE_AAAA};

    fn router() -> Router {
        Router::plan(
            &parse(
                "networks:
  a: direct
  b: direct
groups:
  g: a*1,b*1
guests:
  - wire: unix:/one
    net: 10.1.0.0/24
    via: g
    dns: fake
  - wire: unix:/two
    net: 10.2.0.0/24
    via: b
    dns: fake",
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn fail(r: &Router, name: &str) {
        let p = r.live.guests.policy(0);
        let target = Target::Name {
            host: name.into(),
            port: 80,
        };
        let layers = &r.guests[0].layers();
        let route = p.absent.route(
            layers,
            &target,
            &layers.pick(&target, false).way.unwrap().dial,
        );
        p.absent.failed(
            route,
            &Failure::new(
                Stage::Dns,
                Class::NotFound,
                format!("{name}: {}", pod_dns::NXDOMAIN),
            ),
        );
    }

    #[test]
    fn target_failure_must_identify_nxdomain() {
        let nx = pod_dns::NXDOMAIN;
        for (stage, class, reason, want) in [
            (Stage::Dns, Class::NotFound, format!("n: {nx}"), true),
            (
                Stage::Dns,
                Class::NotFound,
                format!("n: 192.0.2.1: n: {nx}"),
                true,
            ),
            (Stage::Dns, Class::NotFound, format!("proxy: {nx}"), false),
            (Stage::Dns, Class::NotFound, "n: no address".into(), false),
            (Stage::Dns, Class::Timeout, "n: timeout".into(), false),
            (
                Stage::Dns,
                Class::Unavailable,
                "n: resolver unavailable".into(),
                false,
            ),
            (
                Stage::Connect,
                Class::Refused,
                "connection refused".into(),
                false,
            ),
            (
                Stage::Connect,
                Class::NotFound,
                "host unreachable".into(),
                false,
            ),
        ] {
            assert_eq!(
                no_name("n", &Failure::new(stage, class, &reason)),
                want,
                "{reason}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn guest_answers_until_sixty_seconds_and_keeps_the_mapping() {
        let r = router();
        r.groups[0].1.pin(Some("a")).unwrap();
        let answer = |i, kind| {
            r.live
                .guests
                .policy(i)
                .answer(&build_query(1, "N.test", kind).unwrap())
                .unwrap()
        };
        let original = answer(0, TYPE_A);
        fail(&r, "n.test");
        tokio::time::advance(Duration::from_secs(59)).await;
        for kind in [TYPE_A, TYPE_AAAA] {
            assert_eq!(answer(0, kind)[3] & 15, 3);
            assert_eq!(answer(1, kind)[3] & 15, 0);
        }
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(answer(0, TYPE_A), original);
    }

    #[test]
    fn selection_clears_the_guest_and_discards_a_late_failure() {
        let r = router();
        let group = &r.groups[0].1;
        group.pin(Some("a")).unwrap();
        let p = r.live.guests.policy(0);
        let target = "n.test:80".parse().unwrap();
        let layers = &r.guests[0].layers();
        let old = p.absent.route(
            layers,
            &target,
            &layers.pick(&target, true).way.unwrap().dial,
        );
        fail(&r, "n.test");
        assert!(p.absent.has("n.test"));
        group.pin(Some("b")).unwrap();
        group.pin(Some("a")).unwrap();
        p.absent.failed(
            old,
            &Failure::new(
                Stage::Dns,
                Class::NotFound,
                format!("n.test: {}", pod_dns::NXDOMAIN),
            ),
        );
        assert!(!p.absent.has("n.test"));
    }

    #[test]
    fn a_port_on_another_network_keeps_the_name_open() {
        let dir = tempfile::tempdir().unwrap();
        let rules = dir.path().join("guest.rules");
        std::fs::write(&rules, "tcp:n.test:443=b\n").unwrap();
        let config = parse(&format!("networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:/one\n    net: 10.1.0.0/24\n    via: a\n    dns: fake\n    rules: {}",rules.display())).unwrap();
        let r = Router::plan(&config).unwrap();
        fail(&r, "other.test");
        assert!(r.live.guests.policy(0).absent.has("other.test"));
        fail(&r, "n.test");
        assert!(!r.live.guests.policy(0).absent.has("n.test"));
    }

    #[test]
    fn full_table_replaces_the_oldest_name() {
        let r = router();
        r.groups[0].1.pin(Some("a")).unwrap();
        for i in 0..=LIMIT {
            fail(&r, &format!("n{i}.test"));
        }
        let p = r.live.guests.policy(0);
        assert!(!p.absent.has("n0.test"));
        assert!(p.absent.has("n1.test"));
        assert!(p.absent.has(&format!("n{LIMIT}.test")));
    }
}
