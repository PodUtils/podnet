use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use super::*;

fn config(name: Option<&str>, wire: &str) -> GuestConfig {
    serde_json::from_value(serde_json::json!({
        "wire": wire,
        "name": name,
        "net": "10.66.0.0/24",
        "via": "a",
        "dns": "fake",
    }))
    .unwrap()
}

fn vm() -> GuestConfig {
    config(Some("vm"), "unix:/run/g.sock")
}

/// A table that is open, as the policy of a guest holds it.
struct Open {
    dns: FakeDns,
    closer: Closer,
}

impl Open {
    fn at(state: &Path, config: &GuestConfig) -> Open {
        let (dns, closer) = open("guests[0]", config, &Keep::new(Some(state)));
        Open {
            dns,
            closer: closer.expect("a table of a state_dir"),
        }
    }

    fn give(&mut self, names: impl IntoIterator<Item = String>) -> HashMap<Ipv4Addr, String> {
        names
            .into_iter()
            .map(|name| (self.dns.address_for(&name).expect("an address"), name))
            .collect()
    }

    /// [`Open::give`], at the speed of the disk.
    fn give_slowly(
        &mut self,
        names: impl IntoIterator<Item = String>,
    ) -> HashMap<Ipv4Addr, String> {
        let names: Vec<_> = names.into_iter().collect();
        let mut all = HashMap::new();
        for some in names.chunks(BLOCK as usize / 4) {
            all.extend(self.give(some.iter().cloned()));
            self.wait();
        }
        all
    }

    /// The place of the first new name that gets an address before the mark.
    /// Both parts of the pool are right for a new name: when the disk needs
    /// longer than [`FIRST_MARK`], the name gets an address of the last part
    /// and keeps it. So a test must not expect an exact place for the first
    /// name of a run.
    fn next_kept(&mut self, name: &str) -> u32 {
        for n in 0..10 {
            let ip = self.dns.address_for(&format!("{n}.{name}")).unwrap();
            let index = index_of(ip).unwrap();
            if index < KEPT {
                return index;
            }
            self.wait();
        }
        panic!("each name got an address of the last part");
    }

    fn wait(&self) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.closer.done() {
            assert!(Instant::now() < end, "the disk has not all");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn close(self) {
        self.closer.close();
        self.wait();
    }
}

fn names(from: usize, to: usize) -> impl Iterator<Item = String> {
    (from..to).map(|n| format!("n{n}.example"))
}

fn files(state: &Path) -> (PathBuf, PathBuf) {
    let (key, _) = key_of(&vm());
    let dir = state.join("names.d");
    (
        dir.join(format!("{key}.names")),
        dir.join(format!("{key}.mark")),
    )
}

/// The files as they are now, in a new state directory: what a start after a
/// SIGKILL finds.
fn killed(state: &Path) -> tempfile::TempDir {
    let copy = tempfile::tempdir().unwrap();
    std::fs::create_dir(copy.path().join("names.d")).unwrap();
    let ((n, m), (to_n, to_m)) = (files(state), files(copy.path()));
    std::fs::copy(n, to_n).unwrap();
    std::fs::copy(m, to_m).unwrap();
    copy
}

/// Each address of `old` has its name of before, or no name. The new run
/// gives 600 new names, more than two blocks.
fn no_address_changes_its_name(what: &str, old: &HashMap<Ipv4Addr, String>, now: &mut Open) {
    let mut given = now.give_slowly(names(5000, 5600));
    given.extend(now.give_slowly(old.values().cloned()));
    for (ip, name) in &given {
        let before = old.get(ip).unwrap_or(name);
        assert_eq!(before, name, "{what}: {ip} changed its name");
    }
    for (ip, name) in old {
        let now = now.dns.name_for(*ip).unwrap_or(name);
        assert_eq!(now, name, "{what}: {ip}");
    }
}

/// A name keeps its address over a restart, with no gap after a clean end. A
/// renamed guest, a guest of another wire and a dry run do not see the table.
#[test]
fn a_name_keeps_its_address_over_a_restart() {
    let state = tempfile::tempdir().unwrap();
    let mut one = Open::at(state.path(), &vm());
    let old = one.give_slowly(names(0, 1000));
    one.close();
    for _ in 0..3 {
        let mut next = Open::at(state.path(), &vm());
        for (ip, name) in &old {
            assert_eq!(next.dns.name_for(*ip), Some(name.as_str()));
        }
        assert_eq!(next.give(names(0, 1000)), old);
        next.close();
    }
    let mut next = Open::at(state.path(), &vm());
    let kept = old.keys().filter_map(|ip| index_of(*ip));
    let end = kept.filter(|index| *index < KEPT).max().unwrap() + 1;
    assert_eq!(
        next.next_kept("new.example"),
        end,
        "no gap after a clean end"
    );
    // Names that come faster than the disk keep their addresses too.
    let fast = next.give(names(1000, 4000));
    next.close();
    let mut next = Open::at(state.path(), &vm());
    assert_eq!(next.give(names(1000, 4000)), fast);

    for other in [
        config(Some("vm2"), "unix:/run/g.sock"),
        config(None, "unix:/run/g.sock"),
        config(Some("vm"), "unix:/run/h.sock"),
    ] {
        let other = Open::at(state.path(), &other);
        for ip in old.keys() {
            assert_eq!(other.dns.name_for(*ip), None);
        }
    }
    let (dry, closer) = open("guests[0]", &vm(), &Keep::dry(Some(state.path())));
    assert!(closer.is_none() && old.keys().all(|ip| dry.name_for(*ip).is_none()));
}

/// Each damage of the files costs a warning. The table starts, and no address
/// that was given goes to another name. `keeps`: each name keeps its address.
#[test]
fn a_damaged_table_moves_no_address() {
    type Damage = fn(&Path, &Path);
    fn edit(path: &Path, f: impl FnOnce(&mut Vec<u8>)) {
        let mut bytes = std::fs::read(path).unwrap();
        f(&mut bytes);
        std::fs::write(path, bytes).unwrap();
    }
    let rows: [(&str, bool, Damage); 11] = [
        ("a kill", true, |_, _| {}),
        ("the last 100 lines are lost", false, |names, _| {
            edit(names, |b| {
                let lines: Vec<_> = b.split_inclusive(|c| *c == b'\n').collect();
                *b = lines[..lines.len() - 100].concat();
            })
        }),
        ("a torn last line", false, |names, _| {
            edit(names, |b| b.truncate(b.len() - 9))
        }),
        ("a part of a new line", true, |names, _| {
            edit(names, |b| b.extend(b"198.18.9.9 exam"))
        }),
        ("a changed name", false, |names, _| {
            edit(names, |b| b[60] = b'z')
        }),
        ("zeros in the middle", false, |names, _| {
            edit(names, |b| b[4000..8000].fill(0))
        }),
        ("another version", false, |names, _| {
            edit(names, |b| b[18] = b'2')
        }),
        ("no names", false, |names, _| {
            std::fs::remove_file(names).unwrap()
        }),
        ("no mark", true, |_, mark| {
            std::fs::remove_file(mark).unwrap()
        }),
        ("an old mark", true, |_, mark| {
            std::fs::write(mark, mark_line(BLOCK)).unwrap()
        }),
        ("no mark and other names", false, |names, mark| {
            std::fs::write(mark, "x").unwrap();
            std::fs::write(names, "x").unwrap();
        }),
    ];
    let state = tempfile::tempdir().unwrap();
    let mut one = Open::at(state.path(), &vm());
    let old = one.give_slowly(names(0, 1000));
    for (what, keeps, damage) in rows {
        let state = killed(state.path());
        let (names_path, mark) = files(state.path());
        damage(&names_path, &mark);
        let mut next = Open::at(state.path(), &vm());
        no_address_changes_its_name(what, &old, &mut next);
        if keeps {
            assert_eq!(next.give(names(0, 1000)), old, "{what}");
        }
        // The file is good again: the next start keeps the table of this one.
        let now = next.give(names(0, 1000));
        next.close();
        let mut last = Open::at(state.path(), &vm());
        assert_eq!(last.give(names(0, 1000)), now, "{what}: the next start");
    }
}

/// A disk that stands still holds no query. The addresses up to the mark go,
/// then the addresses that no file keeps, and each run gives these the same
/// way. When the disk goes on, the kept addresses go on.
#[test]
fn a_disk_that_stands_still_holds_no_query() {
    let disk = Arc::new(Disk::default());
    disk.mark.store(BLOCK, Ordering::Release);
    let stuck = Arc::new(AtomicBool::new(true));
    let (hold, said) = (stuck.clone(), disk.clone());
    let saver = Saver::new(move |work: Work| {
        while hold.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        if let Some(mark) = work.mark {
            said.mark.store(mark, Ordering::Release);
        }
        true
    });
    let mut table = Table {
        next: 0,
        asked: BLOCK,
        round: 0,
        begun: true,
        full: false,
        disk,
        saver: Some(saver),
        closed: false,
        waits: None,
    };
    let start = Instant::now();
    let mut given = HashMap::new();
    for name in names(0, 2000) {
        let ip = table
            .allot(&name, &|ip| given.contains_key(&ip))
            .expect("an address");
        assert_eq!(given.insert(ip, name), None, "{ip} has two names");
    }
    assert!(start.elapsed() < Duration::from_secs(2));
    let kept = |ip: &&Ipv4Addr| index_of(**ip).unwrap() < KEPT;
    assert_eq!(given.keys().filter(kept).count(), BLOCK as usize);
    let (ip, name) = given.iter().find(|(ip, _)| !kept(ip)).unwrap();
    assert!(index_of(*ip).unwrap() >= KEPT, "{name}");
    stuck.store(false, Ordering::Release);
    while !table.saver.as_ref().unwrap().idle() {
        std::thread::yield_now();
    }
    let next = table.allot("late.example", &|ip| given.contains_key(&ip));
    assert_eq!(next.and_then(index_of), Some(BLOCK));
}

/// A state directory that cannot be written, and a table that another router
/// has: the guest gets its addresses, and the names that the file has keep
/// theirs. A new name has the same address in each run.
#[test]
fn a_table_that_cannot_be_kept_costs_no_start() {
    let state = tempfile::tempdir().unwrap();
    let file = state.path().join("file");
    std::fs::write(&file, "").unwrap();
    let runs: Vec<_> = (0..2)
        .map(|_| Open::at(&file, &vm()).give(names(0, 5)))
        .collect();
    assert_eq!(runs[0], runs[1]);
    assert!(runs[0].keys().all(|ip| index_of(*ip).unwrap() >= KEPT));

    let mut one = Open::at(state.path(), &vm());
    let old = one.give(names(0, 10));
    one.wait();
    let mut two = Open::at(state.path(), &vm());
    assert_eq!(two.give(names(0, 10)), old);
    let new = two.dns.address_for("new.example").unwrap();
    assert!(index_of(new).unwrap() >= KEPT);

    // The other router ends: a later try opens the table, and the names of
    // both stay over the next start.
    let last = one.give(names(10, 11));
    one.close();
    let end = Instant::now() + Duration::from_secs(60);
    let mut n = 0;
    while index_of(two.dns.address_for(&format!("w{n}.example")).unwrap()).unwrap() >= KEPT {
        assert!(Instant::now() < end, "the table does not open");
        n += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
    two.close();
    let next = Open::at(state.path(), &vm());
    assert_eq!(next.dns.name_for(new), Some("new.example"));
    for (ip, name) in old.iter().chain(&last) {
        assert_eq!(next.dns.name_for(*ip), Some(name.as_str()));
    }
}

/// With no table on the disk and none that opens, a guest has the pool after
/// the first addresses of a router with no table. A table that another run made limits it to the
/// addresses after its mark.
#[test]
fn a_guest_with_no_table_has_the_pool() {
    let state = tempfile::tempdir().unwrap();
    let file = state.path().join("file");
    std::fs::write(&file, "").unwrap();
    let place = |state: &Path| {
        let (key, guest) = key_of(&vm());
        Place {
            dir: state.join("names.d"),
            key,
            guest,
            who: Default::default(),
            text: "the test".into(),
        }
    };
    let none = place(&file).wait().waits.unwrap();
    assert_eq!((none.floor, none.top), (FIRST, KEPT));

    let one = Open::at(state.path(), &vm());
    one.wait();
    let (_, mark) = files(state.path());
    std::fs::write(&mark, mark_line(KEPT - 2)).unwrap();
    let mut waits = place(state.path()).wait().waits.unwrap();
    let first = address_at(KEPT - 1).unwrap();
    assert_eq!(waits.last(&|ip| ip == first), address_at(KEPT - 2));
    assert_eq!(waits.last(&|_| false), None);
}

/// A copy of the descriptor in a child does not hold the lock of a table that
/// is closed.
#[test]
fn a_child_does_not_hold_the_lock() {
    let state = tempfile::tempdir().unwrap();
    let one = Open::at(state.path(), &vm());
    one.wait();
    let (_, mark) = files(state.path());
    let copies: Vec<i32> = std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .flatten()
        .filter(|fd| std::fs::read_link(fd.path()).is_ok_and(|to| to == mark))
        .map(|fd| fd.file_name().to_str().unwrap().parse().unwrap())
        // SAFETY: dup() of a descriptor of this process.
        .map(|fd: i32| unsafe { libc::dup(fd) })
        .collect();
    assert!(!copies.is_empty());
    one.close();
    let end = Instant::now() + Duration::from_secs(10);
    while open_mark(&state.path().join("names.d"), &key_of(&vm()).0).is_err() {
        assert!(Instant::now() < end, "the lock stays");
    }
    for fd in copies {
        // SAFETY: a descriptor that this test made.
        unsafe { libc::close(fd) };
    }
}

/// A guest that gets a new table, because one part of its key changed, gives
/// one warning. A first table and another guest give none.
#[test]
fn a_changed_guest_is_told() {
    let state = tempfile::tempdir().unwrap();
    let notes = |config: &GuestConfig| {
        let (key, guest) = key_of(config);
        let name = config.name.clone().unwrap_or_default();
        let place = Place {
            dir: state.path().join("names.d"),
            key,
            guest,
            who: [name, config.wire.clone(), config.net.clone()],
            text: "the test".into(),
        };
        let mut notes = Vec::new();
        drop(Loaded::open(&place, &mut Vec::new(), &mut notes).unwrap());
        notes.join(" ")
    };
    assert_eq!(notes(&vm()), "");
    let one = Open::at(state.path(), &vm());
    one.wait();
    one.close();
    assert_eq!(notes(&vm()), "", "the same guest");
    for (config, told) in [
        (config(Some("vm2"), "unix:/run/g.sock"), true),
        (config(Some("vm"), "unix:/run/h.sock"), true),
        (config(Some("b"), "unix:/run/b.sock"), false),
        (config(None, "unix:/run/c.sock"), false),
    ] {
        let text = notes(&config);
        assert_eq!(
            text.contains("a new table starts"),
            told,
            "{config:?}: {text}"
        );
        assert_eq!(text.contains("unix:/run/g.sock"), told, "{text}");
    }
}

/// The file has a limit, also on the disk: the older half of the names goes,
/// and its addresses go to no other name. A pool that is almost at its end
/// starts again.
#[test]
fn the_table_has_a_limit() {
    let state = tempfile::tempdir().unwrap();
    Open::at(state.path(), &vm()).close();
    let (names_path, mark) = files(state.path());
    let guest = key_of(&vm()).1;
    let long = "x".repeat(60);
    let mut text = format!("{NAMES_HEAD}\n");
    let mut old = HashMap::new();
    let mut n = 0;
    while (text.len() as u64) < MAX_BYTES - 1000 {
        let name = format!("n{n}.{long}.{long}.{long}");
        let ip = address_at(n).unwrap();
        text += &line_of(&guest, ip, &name);
        old.insert(ip, name);
        n += 1;
    }
    std::fs::write(&names_path, text).unwrap();
    std::fs::write(&mark, mark_line(n)).unwrap();
    let mut open = Open::at(state.path(), &vm());
    let has = |open: &Open, index| open.dns.name_for(address_at(index).unwrap()).is_some();
    assert!(!has(&open, 0) && has(&open, n - 1));
    no_address_changes_its_name("a large file", &old, &mut open);
    open.close();
    let size = std::fs::metadata(&names_path).unwrap().len();
    assert!(size < MAX_BYTES, "{size}");

    // The end of the pool: a new name gets no address, and no address of
    // before goes to it. The names with an address keep it.
    std::fs::write(&mark, mark_line(KEPT - 10)).unwrap();
    let mut open = Open::at(state.path(), &vm());
    let held = |i: &u32| open.dns.name_for(address_at(*i).unwrap()).is_some();
    let free = 10 + SPARE as usize - (KEPT..POOL).filter(held).count();
    let mut given = HashMap::new();
    let mut n = 0;
    while let Some(ip) = open.dns.address_for(&format!("end{n}.example")) {
        assert!(index_of(ip).unwrap() >= KEPT - 10, "{ip}");
        assert_eq!(given.insert(ip, n), None, "{ip} has two names");
        n += 1;
    }
    assert_eq!(n, free, "each free address has one name");
    assert!(open.dns.address_for("end0.example").is_some());
}

/// T-973: at the end of the pool, an address that was idle for a day goes to a
/// new name, when the disk forgot its old name. A kill at each moment gives no
/// address an older name.
#[test]
fn an_idle_address_goes_to_a_new_name() {
    let state = tempfile::tempdir().unwrap();
    Open::at(state.path(), &vm()).close();
    let (names_path, mark) = files(state.path());
    let guest = key_of(&vm()).1;
    let mut text = format!("{NAMES_HEAD}\n");
    for n in FIRST..KEPT {
        text += &line_of(&guest, address_at(n).unwrap(), &format!("o{n}.example"));
    }
    assert!((text.len() as u64) < MAX_BYTES, "each name is in the file");
    std::fs::write(&names_path, text).unwrap();
    std::fs::write(&mark, mark_line(KEPT)).unwrap();
    let mut open = Open::at(state.path(), &vm());
    let place = |ip: Option<Ipv4Addr>| index_of(ip.unwrap()).unwrap();
    assert!(place(open.dns.address_for("early.example")) >= KEPT);
    open.dns.pass(podnet_netns::fakedns::IDLE);
    let used: Vec<_> = (KEPT - 50..KEPT).filter_map(address_at).collect();
    used.iter().for_each(|ip| open.dns.touch(*ip));

    // The disk refuses: no address goes to another name.
    open.wait();
    let aside = state.path().join("aside");
    std::fs::rename(&names_path, &aside).unwrap();
    std::fs::create_dir(&names_path).unwrap();
    std::fs::write(names_path.join("x"), "").unwrap();
    for n in 0..20 {
        assert!(place(open.dns.address_for(&format!("a{n}.example"))) >= KEPT);
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_dir_all(&names_path).unwrap();
    std::fs::rename(&aside, &names_path).unwrap();
    open.wait();

    let mut given = HashMap::new();
    for n in 0..6_000 {
        let name = format!("new{n}.example");
        let ip = open.dns.address_for(&name).unwrap();
        assert!(!used.contains(&ip), "{ip} was in use");
        match place(Some(ip)) < KEPT {
            true => drop(given.insert(ip, name)),
            // The disk writes the names that are left.
            false => open.wait(),
        }
        if n % 1_500 == 0 {
            let next = killed(state.path());
            let next = Open::at(next.path(), &vm());
            for (ip, name) in &given {
                let now = next.dns.name_for(*ip).unwrap_or(name);
                assert_eq!(now, name, "{ip} has an older name after a kill");
            }
        }
    }
    assert!(given.len() > 5_000, "{} idle addresses", given.len());
    open.close();
    let next = Open::at(state.path(), &vm());
    for (ip, name) in &given {
        assert_eq!(next.dns.name_for(*ip), Some(name.as_str()));
    }
    for ip in used {
        assert!(next.dns.name_for(ip).is_some(), "{ip} was in use");
    }
}

/// The update from a router with no table (`v0.4.0-beta.29`): a program of the
/// guest still holds the addresses of before. No new name gets one of them, so
/// a flow to it is refused, and the guest asks its DNS again.
#[test]
fn a_new_table_leaves_the_addresses_of_a_router_with_none() {
    let mut before = FakeDns::new();
    let old: Vec<_> = names(0, 3000)
        .map(|name| before.address_for(&name).unwrap())
        .collect();
    let state = tempfile::tempdir().unwrap();
    let mut open = Open::at(state.path(), &vm());
    let given = open.give_slowly(names(5000, 8000));
    for ip in old {
        assert_eq!(given.get(&ip), None, "{ip} has another name");
        assert_eq!(open.dns.name_for(ip), None);
    }
}

/// A start takes no address, so each number of kills with no new name leaves
/// the pool as it is. A kill after a new name skips at most one block.
#[test]
fn a_kill_takes_at_most_one_block() {
    let mut state = tempfile::tempdir().unwrap();
    let mut open = Open::at(state.path(), &vm());
    assert_eq!(open.next_kept("first.example"), FIRST);
    open.wait();
    let new = |state: &Path, name: &str| {
        let mut open = Open::at(state, &vm());
        let index = open.next_kept(name);
        open.wait();
        index
    };
    for _ in 0..30 {
        let next = killed(state.path());
        let open = Open::at(next.path(), &vm());
        assert!(open.dns.name_for(address_at(FIRST).unwrap()).is_some());
        open.wait();
        state = killed(next.path());
    }
    assert_eq!(new(state.path(), "one.example"), FIRST + BLOCK);
}

/// T-989: the table of a guest that did not come back goes after a month. The
/// table of a guest that runs, or that ran since then, stays.
#[test]
fn the_table_of_a_guest_that_is_gone_goes() {
    let state = tempfile::tempdir().unwrap();
    let dir = state.path().join("names.d");
    let guest = |name: &str| config(Some(name), &format!("unix:/run/{name}.sock"));
    let count = |name: &str| {
        let files = std::fs::read_dir(&dir).unwrap().flatten();
        let names = files.map(|f| f.file_name().into_string().unwrap());
        names.filter(|f| f.starts_with(&format!("{name}-"))).count()
    };
    let old = |name: &str| {
        let path = dir.join(format!("{}.mark", key_of(&guest(name)).0));
        let mark = File::options().write(true).open(path).unwrap();
        let time = std::time::SystemTime::now() - sweep::AGE;
        mark.set_modified(time).unwrap();
    };
    for name in ["gone", "back", "late"] {
        let mut open = Open::at(state.path(), &guest(name));
        open.give(names(0, 3));
        open.wait();
        open.close();
    }
    let runs = Open::at(state.path(), &guest("runs"));
    runs.wait();
    for name in ["gone", "back", "late", "runs"] {
        old(name);
    }
    let late = Open::at(state.path(), &guest("late"));
    assert_eq!(late.dns.names(), 3, "its own table stays");
    late.close();
    // That start was a sign of life: the start of another guest leaves the table.
    // A child of another test can hold a copy of a lock until its `exec`.
    for _ in 0..250 {
        Open::at(state.path(), &guest("next")).close();
        if count("gone") + count("back") == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((count("gone"), count("back")), (0, 0), "removed");
    assert_eq!((count("runs"), count("late")), (3, 3));
}
/// Names that the disk refused are tried again, with no new name.
#[test]
fn a_name_that_was_not_written_is_tried_again() {
    let state = tempfile::tempdir().unwrap();
    Open::at(state.path(), &vm()).close();
    let (names_path, _) = files(state.path());
    let aside = state.path().join("aside");
    let mut open = Open::at(state.path(), &vm());
    std::fs::rename(&names_path, &aside).unwrap();
    std::fs::create_dir(&names_path).unwrap();
    let given = open.give(names(0, 3));
    open.wait();
    std::fs::remove_dir(&names_path).unwrap();
    std::fs::rename(&aside, &names_path).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    let has_all = || {
        let text = std::fs::read_to_string(&names_path).unwrap();
        given.values().all(|name| text.contains(name.as_str()))
    };
    while !has_all() {
        assert!(Instant::now() < end, "no new try");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A name with a space or a new line makes no line of its own in the file.
#[test]
fn a_strange_name_does_not_reach_the_file() {
    let state = tempfile::tempdir().unwrap();
    let mut one = Open::at(state.path(), &vm());
    let strange = one
        .dns
        .address_for("a.example 1\n198.18.0.9 b.example")
        .unwrap();
    let good = one.dns.address_for("good.example").unwrap();
    one.close();
    let text = std::fs::read_to_string(files(state.path()).0).unwrap();
    assert!(!text.contains("b.example"), "{text}");
    let next = Open::at(state.path(), &vm());
    assert_eq!(next.dns.name_for(good), Some("good.example"));
    assert_eq!(next.dns.name_for(strange), None);
}
