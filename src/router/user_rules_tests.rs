use std::os::unix::fs::PermissionsExt as _;

use super::*;
use crate::network::{Choice, Target};
use crate::router::guest::kit::Fake;

/// The directory of a test: the file of the user, and the `state_dir`.
struct Place {
    dir: tempfile::TempDir,
    path: PathBuf,
}

impl Place {
    fn new() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("net.rules");
        Place { dir, path }
    }

    fn keep(&self) -> Keep {
        Keep::new(Some(&self.dir.path().join("state")))
    }

    fn write(&self, text: &str) {
        std::fs::write(&self.path, text).unwrap();
    }

    fn open(&self) -> UserRules {
        self.open_with(&self.keep())
    }

    fn open_with(&self, keep: &Keep) -> UserRules {
        UserRules::open(&self.path, ways(&["out", "warp"]), false, keep)
    }

    fn copies(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.dir.path().join("state/rules.d"))
            .map(|dir| dir.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default()
    }
}

fn ways(names: &[&'static str]) -> HashMap<String, Way> {
    let way = |name: &&'static str| (name.to_string(), Fake::new(name).way());
    names.iter().map(way).collect()
}

/// The way that the rules give `target`; `-` with no rule.
fn way(rules: &Rules, target: &str) -> String {
    match rules.choose(&target.parse::<Target>().unwrap()) {
        Choice::Way { way, .. } => way.label(),
        Choice::Refuse { rule: Some(_) } => "reject".into(),
        Choice::Refuse { rule: None } => "-".into(),
    }
}

/// The time after which a change counts.
fn settle() {
    std::thread::sleep(SETTLE + Duration::from_millis(50));
}

/// [`settle`], and one whole look, on a slow host too.
fn look(rules: &UserRules) {
    settle();
    rules.looks.now(Duration::from_secs(60), |_| ());
}

fn flush(rules: &UserRules) {
    while !rules.saved() {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The bad files of the tests: the content, the line and a part of the
/// reason. Each has a good rule that must not count.
fn bad_files() -> Vec<(&'static str, Vec<u8>, Option<usize>, &'static str)> {
    let mut large = b"cidr:1.1.1.1/32=warp\n".to_vec();
    large.resize(MAX_BYTES as usize + 1, b'#');
    vec![
        (
            "an unknown way",
            b"cidr:1.1.1.1/32=warp\ndomain:a.test=nowhere\n".to_vec(),
            Some(2),
            "nowhere",
        ),
        (
            "no way",
            b"cidr:1.1.1.1/32=warp\n\n# x\ndomain:a.test\n".to_vec(),
            Some(4),
            "MATCH=WAY",
        ),
        (
            "a shadowed reject",
            b"cidr:1.0.0.0/8=warp\ncidr:1.1.1.1/32=reject\n".to_vec(),
            Some(2),
            "shadowed",
        ),
        (
            "not text",
            b"cidr:1.1.1.1/32=warp\n\xff\xfe=out\n".to_vec(),
            Some(2),
            "UTF-8",
        ),
        (
            "a prefix file that is not there",
            b"cidr:1.1.1.1/32=warp\ncidr:@/no/such/file=out\n".to_vec(),
            Some(2),
            "/no/such/file",
        ),
        ("a large file", large, None, "more than"),
    ]
}

/// A bad file ends no start, and no part of it is used. With no good content
/// before it there is no rule; else the last good content stays, as a whole.
/// This is the same while the router runs and after a restart.
#[test]
fn a_bad_file_never_counts() {
    for (what, bytes, line, reason) in bad_files() {
        let place = Place::new();
        std::fs::write(&place.path, &bytes).unwrap();
        let rules = place.open();
        let now = rules.in_force();
        let fault = now.fault.expect(what);
        assert_eq!((now.source, now.count), (Source::None, 0), "{what}");
        assert_eq!(fault.line, line, "{what}: {}", fault.reason);
        assert!(fault.reason.contains(reason), "{what}: {}", fault.reason);
        assert_eq!(way(&rules.rules(), "1.1.1.1:443"), "-", "{what}");

        // Good, then bad again: the good content stays.
        place.write("cidr:1.1.1.1/32=reject\ncidr:1.0.0.0/8=out\n");
        look(&rules);
        assert_eq!(way(&rules.rules(), "1.1.1.1:443"), "reject", "{what}");
        assert_eq!(rules.in_force().source, Source::File, "{what}");
        assert_eq!(rules.in_force().fault, None, "{what}");
        std::fs::write(&place.path, &bytes).unwrap();
        look(&rules);
        assert_eq!(way(&rules.rules(), "1.1.1.1:443"), "reject", "{what}");
        assert_eq!(rules.in_force().source, Source::LastGood, "{what}");
        assert_eq!(rules.in_force().fault.unwrap().line, line, "{what}");

        // The next run of the router.
        flush(&rules);
        drop(rules);
        let rules = place.open();
        let now = rules.in_force();
        assert_eq!((now.source, now.count), (Source::LastGood, 2), "{what}");
        assert_eq!(now.fault.expect(what).line, line, "{what}");
        assert_eq!(way(&rules.rules(), "1.1.1.1:443"), "reject", "{what}");
        assert_eq!(way(&rules.rules(), "1.2.3.4:443"), "out", "{what}");
    }
}

/// A file that is not there, a directory and a FIFO: no error, no wait, and a
/// file that appears later counts with no restart. A file that goes away
/// keeps its rules, and so does a file of 0 bytes. A file with only a comment
/// removes them, also over a restart.
#[test]
fn a_file_can_come_and_go() {
    for what in ["missing", "directory", "fifo", "byte order mark"] {
        let place = Place::new();
        match what {
            "directory" => std::fs::create_dir(&place.path).unwrap(),
            "fifo" => {
                let path = std::ffi::CString::new(place.path.to_str().unwrap()).unwrap();
                // SAFETY: mkfifo() with a valid path.
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            _ => {}
        }
        let rules = place.open();
        assert_eq!(rules.in_force().source, Source::None, "{what}");
        assert!(rules.in_force().fault.is_some(), "{what}");
        match what {
            "directory" => std::fs::remove_dir(&place.path).unwrap(),
            "fifo" => std::fs::remove_file(&place.path).unwrap(),
            _ => {}
        }
        let mark = if what == "byte order mark" {
            "\u{feff}"
        } else {
            ""
        };
        place.write(&format!("{mark}domain:a.test=reject\n"));
        look(&rules);
        assert_eq!(way(&rules.rules(), "a.test:1"), "reject", "{what}");
        assert_eq!(rules.in_force().fault, None, "{what}");

        std::fs::remove_file(&place.path).unwrap();
        look(&rules);
        assert_eq!(way(&rules.rules(), "a.test:1"), "reject", "{what}");
        let fault = rules.in_force().fault.unwrap();
        assert!(fault.reason.contains("missing"), "{what}: {fault:?}");
        flush(&rules);
        let next = place.open();
        assert_eq!(way(&next.rules(), "a.test:1"), "reject", "{what}");

        place.write("");
        look(&rules);
        assert_eq!(way(&rules.rules(), "a.test:1"), "reject", "{what}");
        let fault = rules.in_force().fault.unwrap();
        assert!(fault.reason.contains("0 bytes"), "{what}: {fault:?}");
        flush(&rules);
        assert_eq!(way(&place.open().rules(), "a.test:1"), "reject", "{what}");

        place.write("# no rule\n");
        look(&rules);
        assert_eq!(way(&rules.rules(), "a.test:1"), "-", "{what}");
        assert_eq!(rules.in_force().source, Source::File, "{what}");
        flush(&rules);
        std::fs::remove_file(&place.path).unwrap();
        assert_eq!(way(&place.open().rules(), "a.test:1"), "-", "{what}");
    }
}

/// A writer that empties the file and then writes it: the moment between the
/// two opens nothing. A look in this moment keeps the rules, for each length
/// of the moment that is shorter than `settle`.
#[test]
fn a_half_written_file_waits() {
    let place = Place::new();
    place.write("domain:a.test=reject\n");
    let UserRules { mut file, looks } = place.open();
    drop(looks);
    // The thread of the looks ends.
    let mut file = loop {
        match Arc::try_unwrap(file) {
            Ok(file) => break file,
            Err(back) => file = back,
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    file.settle = Duration::ZERO;
    file.again(None);
    file.settle = Duration::from_secs(24 * 3600);
    for text in ["", "# a comment\n", "domain:a.test=out\n"] {
        place.write(text);
        for _ in 0..3 {
            file.again(None);
            assert_eq!(way(&file.now().rules, "a.test:1"), "reject", "{text:?}");
            assert_eq!(file.now().fault, None, "{text:?}");
        }
    }
    file.settle = Duration::ZERO;
    file.again(None);
    assert_eq!(way(&file.now().rules, "a.test:1"), "out");
}

/// A look that hangs (a disk that stands still) stops no flow: one flow waits
/// for a short time, and each flow gets the rules in force.
#[test]
fn a_look_that_hangs_stops_no_flow() {
    let place = Place::new();
    place.write("domain:a.test=reject\n");
    let rules = place.open();
    look(&rules);
    let disk = rules.file.lock();
    let start = Instant::now();
    for _ in 0..1000 {
        assert_eq!(way(&rules.rules(), "a.test:1"), "reject");
        let took = start.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}");
    }
    drop(disk);
}

/// A change that keeps the time and the size of the file counts.
#[test]
fn a_change_with_the_same_time_counts() {
    let place = Place::new();
    place.write("domain:a.test=warp\n");
    settle();
    let rules = place.open();
    assert_eq!(way(&rules.rules(), "a.test:1"), "warp");
    let time = std::fs::metadata(&place.path).unwrap().modified().unwrap();
    place.write("domain:b.test=warp\n");
    let file = std::fs::File::options()
        .write(true)
        .open(&place.path)
        .unwrap();
    file.set_modified(time).unwrap();
    look(&rules);
    assert_eq!(way(&rules.rules(), "a.test:1"), "-");
    assert_eq!(way(&rules.rules(), "b.test:1"), "warp");
}

/// The copy holds the prefixes of a `cidr:@FILE`, is private, and counts only
/// when it is whole. The copy of one file is not the copy of another file.
#[test]
fn the_copy_is_whole_or_it_does_not_count() {
    let mut place = Place::new();
    let nets = place.dir.path().join("nets");
    std::fs::write(&nets, "10.0.0.0/8\n1.1.1.1\n").unwrap();
    place.write(&format!(
        "cidr:@{}=reject # closed\ndomain:a.test=out\n",
        nets.display()
    ));
    let rules = place.open();
    flush(&rules);
    drop(rules);
    std::fs::remove_file(&nets).unwrap();
    let rules = place.open();
    assert_eq!(rules.in_force().source, Source::LastGood);
    assert_eq!(way(&rules.rules(), "10.9.9.9:1"), "reject");
    assert_eq!(way(&rules.rules(), "1.1.1.1:1"), "reject");
    assert_eq!(way(&rules.rules(), "1.1.1.2:1"), "-");
    flush(&rules);
    drop(rules);

    let copies = place.copies();
    assert_eq!(copies.len(), 1, "{copies:?}");
    let mode = std::fs::metadata(&copies[0]).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let whole = std::fs::read(&copies[0]).unwrap();
    for (what, bytes) in [
        ("cut", whole[..whole.len() - 18].to_vec()),
        ("empty", Vec::new()),
        ("another version", b"# podnet user rules 9 x\n".to_vec()),
    ] {
        std::fs::write(&copies[0], bytes).unwrap();
        let now = place.open().in_force();
        assert_eq!((now.source, now.count), (Source::None, 0), "{what}");
    }

    std::fs::write(&copies[0], &whole).unwrap();
    place.path = place.dir.path().join("other.rules");
    assert_eq!(place.open().in_force().source, Source::None, "another path");
}

/// A rule of the copy whose network is gone is left out, and the fault names
/// it. The other rules stay, first each `reject`. The rule counts again when
/// the router has the network, with a good file and with no file.
#[test]
fn a_network_that_is_gone_costs_one_rule() {
    for there in [true, false] {
        let place = Place::new();
        let text = "domain:b.test=late\ndomain:a.test=reject\ncidr:1.0.0.0/8=out\n";
        place.write(text);
        let all = ways(&["out", "warp", "late"]);
        let rules = UserRules::open(&place.path, all.clone(), false, &place.keep());
        flush(&rules);
        drop(rules);
        if !there {
            std::fs::remove_file(&place.path).unwrap();
        }
        settle();
        let rules = place.open();
        let now = rules.in_force();
        assert_eq!((now.source, now.count), (Source::LastGood, 2), "{there}");
        let reason = now.fault.unwrap().reason;
        assert!(reason.contains("domain:b.test=late"), "{reason}");
        for (target, want) in [
            ("a.test:1", "reject"),
            ("1.1.1.1:1", "out"),
            ("b.test:1", "-"),
        ] {
            assert_eq!(way(&rules.rules(), target), want, "{there}: {target}");
        }
        rules.set_ways(&all);
        assert_eq!(way(&rules.rules(), "b.test:1"), "late", "{there}");
        assert_eq!(way(&rules.rules(), "a.test:1"), "reject", "{there}");
        let now = rules.in_force();
        assert_eq!((now.count, now.fault.is_none()), (3, there));
    }
}

/// A copy that the disk refused is tried again, with no change of the file.
#[test]
fn a_copy_that_was_not_written_is_tried_again() {
    let place = Place::new();
    let state = place.dir.path().join("state");
    std::fs::write(&state, "").unwrap();
    place.write("domain:a.test=reject\n");
    let rules = place.open();
    flush(&rules);
    std::fs::remove_file(&state).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while place.copies().is_empty() || !rules.saved() {
        assert!(Instant::now() < end, "no new try");
        std::thread::sleep(Duration::from_millis(50));
    }
    place.write("bad\n");
    assert_eq!(way(&place.open().rules(), "a.test:1"), "reject");
}

/// A fault of the file of a `cidr:@FILE` gives its line, not its content.
#[test]
fn a_fault_shows_no_content_of_a_prefix_file() {
    let place = Place::new();
    let nets = place.dir.path().join("nets");
    std::fs::write(&nets, "10.0.0.0/8\nsecret-word\n").unwrap();
    place.write(&format!("cidr:@{}=out\n", nets.display()));
    let fault = place.open().in_force().fault.unwrap();
    assert_eq!(fault.line, Some(1));
    let want = format!("{}: line 2 is not", nets.display());
    assert!(fault.reason.contains(&want), "{fault:?}");
    assert!(!fault.reason.contains("secret"), "{fault:?}");
}

/// A dry run reads the copy, and writes nothing.
#[test]
fn a_dry_run_writes_nothing() {
    let place = Place::new();
    let state = place.dir.path().join("state");
    place.write("domain:a.test=reject\n");
    let rules = place.open_with(&Keep::dry(Some(&state)));
    assert_eq!(way(&rules.rules(), "a.test:1"), "reject");
    assert!(rules.saved() && !state.exists());
}
