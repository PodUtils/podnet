//! The fake-IP DNS of the pods, and of the guest wires of `podnet route`
//! (T-634): a name gets an address of 198.18.0.0/15, and a flow to that
//! address goes to the name.

#[allow(unused_imports)]
use crate::prelude::*;
use std::net::Ipv6Addr;
use std::time::Duration;

mod reuse;
use reuse::Reuse;
pub use reuse::IDLE;

// ── fake-IP DNS ─────────────────────────────────────────────────────────────

/// True when a flow to the fake address of `name` can go out as `name`: no reader
/// takes it as an address ([`crate::host`]). A name that is too long for the DNS keeps
/// its fake address, because the flow gives the error that says so: each label of it
/// is checked alone.
fn is_name(name: &str) -> bool {
    use crate::host::is_name;
    let name = crate::dns::normalize(name);
    if name.len() <= 253 {
        return is_name(&name);
    }
    let last = name.rsplit('.').next().unwrap_or_default();
    is_name(last) && name.split('.').all(|label| is_name(&format!("{label}.a")))
}

/// True when `ip` is an address of the pool of fake addresses.
pub fn in_pool(ip: Ipv4Addr) -> bool {
    u32::from(ip).wrapping_sub(FAKE_IP_BASE) < FAKE_IP_COUNT
}

/// The number of the addresses of the pool.
pub const POOL: u32 = FAKE_IP_COUNT;

/// The place of `ip` in the pool, from 0.
pub fn index_of(ip: Ipv4Addr) -> Option<u32> {
    in_pool(ip).then(|| u32::from(ip).wrapping_sub(FAKE_IP_BASE))
}

/// The address at the place `index` of the pool.
pub fn address_at(index: u32) -> Option<Ipv4Addr> {
    (index < FAKE_IP_COUNT).then(|| Ipv4Addr::from(FAKE_IP_BASE + index))
}

/// The owner of a table that outlives the process: it chooses the address
/// of each new name ([`FakeDns::kept`]).
pub trait Allot: Send {
    /// The address of the new name `name`. `used` is true for an address
    /// that has a name. `None`: no address is left.
    fn allot(&mut self, name: &str, used: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr>;

    /// When few new addresses are left: the end of the places whose idle
    /// addresses can go to another name.
    fn low(&self) -> Option<u32>;

    /// Some addresses lost their names. `names` is what is left, the name that
    /// was used last first.
    fn keep(&mut self, names: Vec<(Ipv4Addr, String)>);

    /// True when the owner has what [`Allot::keep`] gave: only then can an
    /// address go to another name.
    fn has_kept(&self) -> bool;

    /// The address `ip`, which lost its name, has the name `name` now.
    fn gave(&mut self, ip: Ipv4Addr, name: &str);
}

pub struct FakeDns {
    pub(crate) by_ip: HashMap<Ipv4Addr, String>,
    pub(crate) by_name: HashMap<String, Ipv4Addr>,
    pub(crate) next: u32,
    /// Answer AAAA with a fake IPv6 address (the seccomp backend only: the
    /// TUN of the netns backend has no IPv6).
    pub(crate) v6: bool,
    /// The table that the pods of a session share (T-110): one line
    /// `ADDRESS NAME` for each fake address, under `flock`.
    pub(crate) shared: Option<std::path::PathBuf>,
    /// The owner of the addresses of a kept table; `None` takes the next one.
    allot: Option<Box<dyn Allot>>,
    /// The use of each address, for a table that lives long ([`FakeDns::long`]).
    reuse: Option<Reuse>,
}

impl FakeDns {
    /// Answer a query from the pool. An A query gets the fake address of the
    /// name. Other types get an empty NOERROR answer, so the caller uses IPv4.
    /// A name that does not fit in the pool gets SERVFAIL (T-145).
    pub fn answer(&mut self, query: &crate::dns::ParsedQuery) -> Vec<u8> {
        let servfail = || crate::dns::build_response(query, &[], crate::dns::RCODE_SERVFAIL);
        // A flow goes out as its name: an address in any spelling is no name.
        if !is_name(&query.name) {
            return crate::dns::build_response(query, &[], crate::dns::RCODE_NXDOMAIN);
        }
        if query.qtype == crate::dns::TYPE_A {
            let Some(fake) = self.address_for(&query.name) else {
                return servfail();
            };
            crate::dns::build_response(query, &[IpAddr::V4(fake)], crate::dns::RCODE_NOERROR)
        } else if query.qtype == crate::dns::TYPE_AAAA && self.v6 {
            // A pinned name (--map) has no fake address: it gets no AAAA.
            let Some(v4) = self.address_for(&query.name) else {
                return servfail();
            };
            let answers = if self.by_ip.contains_key(&v4) {
                vec![IpAddr::V6(fake_v6(v4))]
            } else {
                Vec::new()
            };
            crate::dns::build_response(query, &answers, crate::dns::RCODE_NOERROR)
        } else {
            crate::dns::build_response(query, &[], crate::dns::RCODE_NOERROR)
        }
    }

    /// The name of a fake address of either family.
    pub(crate) fn name_for_ip(&self, ip: IpAddr) -> Option<&str> {
        match ip {
            IpAddr::V4(v4) => self.name_for(v4),
            IpAddr::V6(v6) => unfake_v6(v6).and_then(|v4| self.name_for(v4)),
        }
    }

    /// Pin a name to a real address, so it resolves locally with no fake IP.
    /// A name that has a pool address keeps it: a program can use it.
    pub(crate) fn pin(&mut self, name: &str, ip: IpAddr) {
        let name = crate::dns::normalize(name);
        let live = self
            .by_name
            .get(&name)
            .is_some_and(|v4| self.by_ip.contains_key(v4));
        if let (IpAddr::V4(v4), false) = (ip, live) {
            self.by_name.insert(name, v4);
        }
    }

    pub fn new() -> Self {
        Self {
            by_ip: HashMap::new(),
            by_name: HashMap::new(),
            next: 0,
            v6: false,
            shared: None,
            allot: None,
            reuse: None,
        }
    }

    /// A table for a guest that can run for weeks: at the end of the pool, an
    /// address that was idle for [`IDLE`] goes to a new name (T-973).
    pub fn long() -> Self {
        Self {
            reuse: Some(Reuse::new()),
            ..Self::new()
        }
    }

    /// A query or a flow uses `ip` now.
    pub fn touch(&mut self, ip: Ipv4Addr) {
        if let Some(reuse) = self.reuse.as_mut().filter(|_| in_pool(ip)) {
            reuse.touch(ip);
        }
    }

    /// The number of the names that have an address.
    pub fn names(&self) -> usize {
        self.by_ip.len()
    }

    /// Let `time` pass for the use of the addresses: for a test.
    #[doc(hidden)]
    pub fn pass(&mut self, time: Duration) {
        if let Some(reuse) = &mut self.reuse {
            reuse.pass(time);
        }
    }

    /// An idle address for the new name `name`, when few new ones are left.
    fn reused(&mut self, name: &str) -> Option<Ipv4Addr> {
        let reuse = self.reuse.as_mut()?;
        let end = match &self.allot {
            Some(allot) => allot.low()?,
            None => (self.next >= FAKE_IP_COUNT).then_some(FAKE_IP_COUNT)?,
        };
        let found = reuse.search(end);
        if !found.is_empty() {
            for ip in found {
                if let Some(old) = self.by_ip.remove(ip) {
                    self.by_name.remove(&old);
                }
            }
            if let Some(allot) = &mut self.allot {
                let mut names: Vec<_> = self.by_ip.iter().map(|(ip, n)| (*ip, n.clone())).collect();
                reuse.newest_first(&mut names);
                allot.keep(names);
            }
        }
        if self.allot.as_ref().is_some_and(|allot| !allot.has_kept()) {
            return None;
        }
        let ip = reuse.take()?;
        if let Some(allot) = &mut self.allot {
            allot.gave(ip, name);
        }
        Some(ip)
    }

    /// A table with `names`, whose new addresses come from `allot`. The
    /// first name of an address and the first address of a name stay.
    pub fn kept(
        names: impl IntoIterator<Item = (Ipv4Addr, String)>,
        allot: Box<dyn Allot>,
    ) -> Self {
        let mut dns = Self::long();
        for (ip, name) in names {
            let name = crate::dns::normalize(&name);
            let free = !dns.by_ip.contains_key(&ip) && !dns.by_name.contains_key(&name);
            if in_pool(ip) && free && is_name(&name) {
                dns.by_name.insert(name.clone(), ip);
                dns.by_ip.insert(ip, name);
            }
        }
        dns.allot = Some(allot);
        dns
    }

    /// Read the shared table under its lock, and give the open file (still
    /// locked) for an append. `None` with no shared table, or when the file
    /// cannot be opened (a warning; the pod goes on with its own table).
    fn sync(&mut self) -> Option<std::fs::File> {
        use std::io::Read as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let path = self.shared.as_ref()?;
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path);
        let mut file = match opened {
            Ok(file) => file,
            Err(e) => {
                crate::warn(&format!(
                    "warning: the fake DNS table {} cannot be opened ({e}); the pod uses its own",
                    path.display()
                ));
                self.shared = None;
                return None;
            }
        };
        // SAFETY: flock() on a descriptor that `file` holds open.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return None;
        }
        let mut text = String::new();
        let _ = file.read_to_string(&mut text);
        for line in text.lines() {
            let Some((ip, name)) = line.split_once(' ') else {
                continue;
            };
            let Ok(ip) = ip.parse::<Ipv4Addr>() else {
                continue;
            };
            let index = u32::from(ip).wrapping_sub(FAKE_IP_BASE);
            if index >= FAKE_IP_COUNT {
                continue;
            }
            self.next = self.next.max(index + 1);
            if !is_name(name) {
                continue;
            }
            // A pin of this pod stays.
            self.by_name.entry(name.to_string()).or_insert(ip);
            self.by_ip.insert(ip, name.to_string());
        }
        Some(file)
    }

    /// The name of a fake address of either family. A fake address that
    /// this pod does not know is read from the shared table (T-110).
    pub(crate) fn name_for_ip_synced(&mut self, ip: IpAddr) -> Option<&str> {
        let v4 = match ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(v6) => unfake_v6(v6),
        };
        let unknown = v4.is_some_and(|v4| {
            u32::from(v4).wrapping_sub(FAKE_IP_BASE) < FAKE_IP_COUNT
                && !self.by_ip.contains_key(&v4)
        });
        if unknown && self.shared.is_some() {
            // The lock ends when the file closes.
            drop(self.sync());
        }
        self.name_for_ip(ip)
    }

    /// The address of `name` (no case): its pin, its pool address, else the
    /// next pool address. `None` at the end of the pool: the pool does not
    /// wrap, because a reused address would send the flows of an older name
    /// to the newer name (T-145). A table that lives long gives an address
    /// again that was idle for [`IDLE`].
    pub fn address_for(&mut self, name: &str) -> Option<Ipv4Addr> {
        let ip = self.find_or_give(name)?;
        self.touch(ip);
        Some(ip)
    }

    fn find_or_give(&mut self, name: &str) -> Option<Ipv4Addr> {
        let name = crate::dns::normalize(name);
        if let Some(ip) = self.by_name.get(&name) {
            return Some(*ip);
        }
        // T-110: another pod of the session can have given the name an
        // address; the file stays locked until the append.
        let mut shared = self.sync();
        if let Some(ip) = self.by_name.get(&name) {
            return Some(*ip);
        }
        if let Some(ip) = self.reused(&name) {
            self.by_name.insert(name.clone(), ip);
            self.by_ip.insert(ip, name);
            return Some(ip);
        }
        if let Some(allot) = self.allot.as_mut() {
            let by_ip = &self.by_ip;
            let ip = allot.allot(&name, &|ip| by_ip.contains_key(&ip))?;
            self.by_name.insert(name.clone(), ip);
            self.by_ip.insert(ip, name);
            return Some(ip);
        }
        if self.next >= FAKE_IP_COUNT {
            return None;
        }
        let ip = Ipv4Addr::from((FAKE_IP_BASE + self.next).to_be_bytes());
        self.next += 1;
        if let Some(file) = shared.as_mut() {
            let _ = writeln!(file, "{ip} {name}");
        }
        self.by_name.insert(name.clone(), ip);
        self.by_ip.insert(ip, name);
        Some(ip)
    }

    pub fn name_for(&self, ip: Ipv4Addr) -> Option<&str> {
        self.by_ip.get(&ip).map(String::as_str)
    }
}

impl Default for FakeDns {
    fn default() -> Self {
        Self::new()
    }
}

/// The fake IPv6 address of a fake IPv4 address: `FAKE_IP6_PREFIX` (a ULA)
/// and the 32 bits of the IPv4 address.
pub(crate) fn fake_v6(v4: Ipv4Addr) -> Ipv6Addr {
    let mut octets = FAKE_IP6_PREFIX;
    octets[12..].copy_from_slice(&v4.octets());
    Ipv6Addr::from(octets)
}

/// The fake IPv4 address of a fake IPv6 address, or `None` for any other.
/// A fake address is the prefix `FAKE_IP6_PREFIX` and the IPv4 address, or
/// the IPv4-mapped form `::ffff:198.18.x.y` of an address of the pool: a
/// dual-stack socket (.NET, Java) connects to that form (T-233).
pub(crate) fn unfake_v6(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let o = v6.octets();
    if o[..12] == FAKE_IP6_PREFIX[..12] {
        return Some(Ipv4Addr::new(o[12], o[13], o[14], o[15]));
    }
    v6.to_ipv4_mapped()
        .filter(|v4| u32::from(*v4).wrapping_sub(FAKE_IP_BASE) < FAKE_IP_COUNT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue 99: a fake IPv6 address carries the fake IPv4 address, and
    /// only an address of the prefix maps back.
    #[test]
    fn a_fake_ipv6_address_maps_back() {
        let v4 = Ipv4Addr::new(198, 18, 0, 7);
        let v6 = fake_v6(v4);
        assert_eq!(v6.to_string(), "fd63:6672:7300::c612:7");
        assert_eq!(unfake_v6(v6), Some(v4));
        assert_eq!(unfake_v6("2606:4700:4700::1111".parse().unwrap()), None);
        let mut dns = FakeDns::new();
        let fake = dns.address_for("example.com").unwrap();
        assert_eq!(
            dns.name_for_ip(IpAddr::V6(fake_v6(fake))),
            Some("example.com")
        );
    }

    /// T-233: a dual-stack socket (.NET, Java) connects to the IPv4-mapped
    /// form `::ffff:198.18.x.y` of a fake address. It maps back to the name;
    /// a mapped address out of the pool does not.
    #[test]
    fn a_v4_mapped_fake_address_maps_back() {
        let mut dns = FakeDns::new();
        let fake = dns.address_for("api.github.com").unwrap();
        let mapped = IpAddr::V6(fake.to_ipv6_mapped());
        assert_eq!(dns.name_for_ip(mapped), Some("api.github.com"));
        assert_eq!(dns.name_for_ip_synced(mapped), Some("api.github.com"));
        assert_eq!(unfake_v6(fake.to_ipv6_mapped()), Some(fake));
        let real: Ipv6Addr = "::ffff:140.82.114.6".parse().unwrap();
        assert_eq!(unfake_v6(real), None);
        assert_eq!(dns.name_for_ip(IpAddr::V6(real)), None);
    }

    fn query(name: &str) -> crate::dns::ParsedQuery {
        let message = crate::dns::build_query(7, name, crate::dns::TYPE_A).unwrap();
        crate::dns::ParsedQuery::parse(&message).unwrap()
    }

    /// The pool gives each address once: the name after the last address
    /// gets `None`, and the first name keeps its address.
    #[test]
    fn fake_pool_refuses_past_its_end() {
        let mut dns = FakeDns::new();
        let first = dns.address_for("n0.example").unwrap();
        for n in 1..FAKE_IP_COUNT {
            assert!(dns.address_for(&format!("n{n}.example")).is_some());
        }
        assert_eq!(dns.address_for("over.example"), None);
        assert_eq!(dns.name_for(first), Some("n0.example"));
        assert_eq!(dns.address_for("n0.example"), Some(first));
        assert_eq!(dns.by_ip.len(), FAKE_IP_COUNT as usize);
    }

    /// T-973: at the end of the pool of a long-lived table, a new name gets the
    /// address that was idle for the longest time, a day at least. A query of
    /// the name and a flow to the address are a use.
    #[test]
    fn a_long_lived_table_gives_an_idle_address_again() {
        let hours = |n: u64| Duration::from_secs(n * 60 * 60);
        let mut dns = FakeDns::long();
        let ips: Vec<_> = (0..FAKE_IP_COUNT)
            .map(|n| dns.address_for(&format!("n{n}.example")).unwrap())
            .collect();
        dns.pass(hours(12));
        dns.touch(ips[0]);
        assert_eq!(dns.address_for("n1.example"), Some(ips[1]));
        dns.pass(hours(11));
        assert_eq!(dns.address_for("early.example"), None);
        dns.pass(hours(2));
        // More than one search.
        for n in 2..10_000 {
            let name = format!("new{n}.example");
            let ip = dns.address_for(&name).unwrap();
            assert_eq!(dns.name_for(ip), Some(name.as_str()));
            assert!(ip != ips[0] && ip != ips[1], "{ip} was in use");
        }
        for n in [0, 1] {
            let name = format!("n{n}.example");
            assert_eq!(dns.address_for(&name), Some(ips[n]));
        }
        assert!(dns.names() <= FAKE_IP_COUNT as usize);
        // A flow to an address that lost its name: the guest holds it still.
        let lost = ips.iter().rev().find(|ip| dns.name_for(**ip).is_none());
        let lost = *lost.expect("an address of the last search");
        dns.touch(lost);
        for n in 0..5_000 {
            assert_ne!(dns.address_for(&format!("last{n}.example")), Some(lost));
        }
    }

    /// T-110: two pods of one session give a name the same address, and
    /// each finds the name of an address that the other gave.
    #[test]
    fn two_pods_of_a_session_share_the_fake_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let table = dir.path().join("dns");
        let mut one = FakeDns::new();
        let mut two = FakeDns::new();
        one.shared = Some(table.clone());
        two.shared = Some(table);
        let a = one.address_for("a.example").unwrap();
        let b = two.address_for("b.example").unwrap();
        assert_ne!(a, b);
        assert_eq!(two.address_for("A.example"), Some(a));
        assert_eq!(one.name_for_ip_synced(IpAddr::V4(b)), Some("b.example"));
        assert_eq!(
            one.name_for_ip_synced(IpAddr::V6(fake_v6(b))),
            Some("b.example")
        );
        // A pod with no session has its own table.
        let mut own = FakeDns::new();
        assert_eq!(own.address_for("b.example"), Some(a));
    }

    #[test]
    fn fake_names_ignore_case() {
        let mut dns = FakeDns::new();
        let a = dns.address_for("Example.COM").unwrap();
        assert_eq!(dns.address_for("example.com."), Some(a));
        assert_eq!(dns.name_for(a), Some("example.com"));
        assert_eq!(query("WWW.Example.Com").name, "www.example.com");
        assert_eq!(dns.next, 1);
        dns.pin("Pinned.Example", "10.0.0.5".parse().unwrap());
        assert_eq!(
            dns.address_for("pinned.example"),
            Some(Ipv4Addr::new(10, 0, 0, 5))
        );
    }

    #[test]
    fn fake_pin_does_not_evict_a_live_name() {
        let mut dns = FakeDns::new();
        let fake = dns.address_for("live.example").unwrap();
        dns.pin("LIVE.example", "10.0.0.5".parse().unwrap());
        assert_eq!(dns.address_for("live.example"), Some(fake));
        assert_eq!(dns.name_for(fake), Some("live.example"));
    }

    #[test]
    fn servfail_answers_a_name_that_does_not_fit() {
        let mut dns = FakeDns::new();
        dns.v6 = true;
        dns.next = FAKE_IP_COUNT;
        for qtype in [crate::dns::TYPE_A, crate::dns::TYPE_AAAA] {
            let mut parsed = query("late.example");
            parsed.qtype = qtype;
            let answer = dns.answer(&parsed);
            assert_eq!(answer[3] & 0x0f, crate::dns::RCODE_SERVFAIL);
            assert_eq!(&answer[6..8], &[0, 0], "no answer record");
        }
        let full = dns.answer(&query("other.example"));
        assert_eq!(full[3] & 0x0f, crate::dns::RCODE_SERVFAIL);
        dns.next = 0;
        let fits = dns.answer(&query("other.example"));
        assert_eq!(fits[3] & 0x0f, crate::dns::RCODE_NOERROR);
    }

    /// T-1022: no spelling of an address gets a fake address, also from a table of an
    /// older version. A name that is too long gets one: its flow gives the error.
    #[test]
    fn fake_dns_gives_no_address_for_an_address() {
        let long = vec!["a".repeat(60); 5].join(".");
        let long_address = format!("{}177.0.0.1", "0".repeat(260));
        let long_mixed = format!("{long}.1");
        let rows = [
            ("db.example", true),
            ("my_db", true),
            (&*long, true),
            ("10.1.2.3", false),
            ("10.1", false),
            ("0x7f.1", false),
            ("[10.1.2.3]", false),
            ("10.1.2.%33", false),
            (&*long_address, false),
            (&*long_mixed, false),
        ];
        struct Full;
        impl Allot for Full {
            fn allot(&mut self, _: &str, _: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr> {
                None
            }
            fn low(&self) -> Option<u32> {
                None
            }
            fn keep(&mut self, _: Vec<(Ipv4Addr, String)>) {}
            fn has_kept(&self) -> bool {
                true
            }
            fn gave(&mut self, _: Ipv4Addr, _: &str) {}
        }
        for (name, goes) in rows {
            let query = crate::dns::ParsedQuery {
                id: 1,
                flags: 0,
                name: name.to_string(),
                qtype: crate::dns::TYPE_A,
                qclass: 1,
                question: vec![0, 0, 1, 0, 1],
            };
            let code = FakeDns::new().answer(&query)[3] & 15;
            let want = match goes {
                true => crate::dns::RCODE_NOERROR,
                false => crate::dns::RCODE_NXDOMAIN,
            };
            assert_eq!(code, want, "{name}");
            let ip = address_at(7).unwrap();
            let kept = FakeDns::kept([(ip, name.to_string())], Box::new(Full));
            assert_eq!(kept.name_for(ip).is_some(), goes, "{name}");
        }
    }
}
