//! The rules of the router (T-098): each rule sends a target to a named
//! way (a network or a group) or refuses it. The first rule that matches
//! wins; a target that no rule matches takes the default way of the door.
//! The rules come from a file that is read again when it changes, with no
//! restart. A rule is `domain:NAME=WAY`, `domain:.NAME=WAY`,
//! `cidr:NET=WAY`, `cidr:@FILE=WAY`, `port:N=WAY`, `port:N-M=WAY` or
//! `tcp:HOST:PORT=WAY`, with WAY a name of the router or `reject` (or
//! `block`); `#` starts a comment.

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use podnet_core::network::{
    BoxFuture, Connected, Datagrams, Dial, Failure, Rule, Rules, Target, Way,
};
use podnet_core::saver::Saver;

use crate::dialer::PodRule;

/// Parse the rules of `text` over the named `ways`, with the way of a
/// target that no rule matches (`None`: refuse it).
pub fn parse(text: &str, ways: &HashMap<String, Way>, default: Option<Way>) -> Result<Rules> {
    parse_with(text, ways, default, false)
}

/// As [`parse`]. A rule that an earlier rule shadows gives a warning. A
/// shadowed `reject` is an error, unless `allow_shadowed` is set (T-242).
pub fn parse_with(
    text: &str,
    ways: &HashMap<String, Way>,
    default: Option<Way>,
    allow_shadowed: bool,
) -> Result<Rules> {
    rules_of(
        read_lines(text, ways, allow_shadowed, &PodRule::read)?,
        default,
    )
}

/// One rule of a rules file.
pub struct Line {
    pub rule: PodRule,
    /// The way as the file writes it: a name, `reject` or `block`.
    pub action: String,
    /// The way of the router; `None` refuses the target.
    pub way: Option<Way>,
}

/// The rules of `lines`, with the way `default` of a target that no rule
/// matches.
pub fn rules_of(lines: Vec<Line>, default: Option<Way>) -> Result<Rules> {
    let rules = lines
        .into_iter()
        .map(|line| Rule {
            matcher: Arc::new(line.rule),
            way: line.way,
        })
        .collect();
    Ok(Rules::new(rules, default)?)
}

/// Read each rule of `text`, with the lint of the shadowed rules
/// ([`parse_with`]). A byte order mark at the start is no part of the first
/// rule. `matcher` reads the part before `=`. An error starts
/// with the line (`line 3: ...`).
pub fn read_lines(
    text: &str,
    ways: &HashMap<String, Way>,
    allow_shadowed: bool,
    matcher: &dyn Fn(&str) -> Result<PodRule>,
) -> Result<Vec<Line>> {
    // Editors of Windows write a byte order mark at the start of a file.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = Vec::new();
    let mut places = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (rule, way) = line
            .rsplit_once('=')
            .with_context(|| format!("line {}: give MATCH=WAY", n + 1))?;
        let rule = matcher(rule.trim()).with_context(|| format!("line {}", n + 1))?;
        let action = way.trim();
        let way = match action {
            "reject" | "block" => None,
            name => match ways.get(name) {
                Some(way) => Some(way.clone()),
                None => bail!(
                    "line {}: the way {name:?} is not a network or a group of the router",
                    n + 1
                ),
            },
        };
        let rule = rule.at(Some(n + 1), action);
        places.push((n + 1, line));
        lines.push(Line {
            rule,
            action: action.to_string(),
            way,
        });
    }
    use podnet_netns::rules::shadow;
    let items: Vec<_> = lines
        .iter()
        .zip(&places)
        .map(|(line, (n, spec))| shadow::LintItem {
            matcher: line.rule.matcher(),
            action: shadow::action_key(&line.action),
            place: format!("line {n}"),
            spec: spec.to_string(),
        })
        .collect();
    for warning in shadow::check(&items, allow_shadowed, shadow::KEY)? {
        tracing::warn!("{warning}");
    }
    drop(items);
    Ok(lines)
}

/// What tells one state of a file from another one. The time of change alone
/// does not: a copy can keep it (`cp -p`), and two writes can have one tick
/// of the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    file: (u64, u64),
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    pub fn of(meta: &std::fs::Metadata) -> Stamp {
        Stamp {
            file: (meta.dev(), meta.ino()),
            size: meta.size(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// True when the last change of the file is `age` or more ago. A change
    /// in the future (the clock went back) is not.
    pub fn older_than(&self, age: Duration) -> bool {
        let at = Duration::new(
            u64::try_from(self.changed.0).unwrap_or(0),
            u32::try_from(self.changed.1).unwrap_or(0),
        );
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()
            .and_then(|now| now.checked_sub(at))
            .is_some_and(|gone| gone >= age)
    }
}

/// The time between two looks at a rules file.
pub const LOOK: Duration = Duration::from_millis(250);
/// The longest time that a flow waits for a look. A disk that stands still, or a
/// busy host, costs it one time: the next flows do not wait for a look that runs.
pub const LOOK_LIMIT: Duration = Duration::from_millis(20);

/// The time that a changed file stands still before it counts. A writer can
/// empty the file and write it in parts: each part can be a good file with fewer
/// rules. The time is longer than one tick of the clock of a file system, so a
/// second change gives another [`Stamp`].
pub const SETTLE: Duration = Duration::from_millis(500);

/// The looks in a row that saw the same new state `S` of a file.
#[derive(Debug)]
pub struct Pending<S>(Option<(S, Instant)>);

impl<S> Default for Pending<S> {
    fn default() -> Self {
        Pending(None)
    }
}

impl<S: PartialEq> Pending<S> {
    /// A look saw `seen`: the time since the first look in this row that saw it.
    pub fn saw(&mut self, seen: S) -> Duration {
        match &self.0 {
            Some((before, since)) if *before == seen => since.elapsed(),
            _ => {
                self.0 = Some((seen, Instant::now()));
                Duration::ZERO
            }
        }
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }
}

/// Looks at a file on a thread of their own, for a flow, and with no flow
/// each [`podnet_core::saver::AGAIN`]. `T` is what a look has to do besides the look.
pub struct Looks<T> {
    saver: Saver<T>,
    last: Mutex<Instant>,
}

impl<T: Default + Send + 'static> Looks<T> {
    pub fn new(look: impl Fn(T) + Send + Sync + 'static) -> Looks<T> {
        Looks {
            // False: the thread rests, and looks again after `AGAIN`.
            saver: Saver::new(move |ask| {
                look(ask);
                false
            }),
            last: Mutex::new(Instant::now()),
        }
    }

    /// Start the looks with no flow.
    pub fn begin(&self) {
        self.saver.push(|_| ());
    }

    /// For a flow: start a look when the last one is [`LOOK`] ago, and wait
    /// at most [`LOOK_LIMIT`] for it.
    pub fn flow(&self) {
        {
            let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if last.elapsed() < LOOK {
                return;
            }
            *last = Instant::now();
        }
        if self.saver.idle() {
            self.saver.push(|_| ());
            self.saver.wait(LOOK_LIMIT);
        }
    }

    /// Start a look with `add`, and wait at most `limit` for it.
    pub fn now(&self, limit: Duration, add: impl FnOnce(&mut T)) {
        self.saver.push(add);
        self.saver.wait(limit);
    }
}

/// What the last read of a [`RulesFile`] saw.
struct Current {
    /// What a rule can name.
    ways: HashMap<String, Way>,
    stamp: Option<Stamp>,
    /// The file stood still before this read. The read of the start takes also a
    /// file that did not: it is read again.
    settled: bool,
    pending: Pending<Stamp>,
}

/// The rules in force of a [`RulesFile`], and why the file is not.
#[derive(Clone)]
struct InForce {
    rules: Arc<Rules>,
    fault: Option<String>,
}

/// The file of a [`RulesFile`], for the thread that looks at it.
struct Source {
    path: PathBuf,
    default: Option<Way>,
    allow_shadowed: bool,
    settle: Duration,
    /// Only a look holds this lock, also while it reads the disk.
    current: Mutex<Current>,
    now: Mutex<InForce>,
    changed: Changed,
}

/// What runs each time that other rules of a file are in force. It runs on the
/// thread that looks at the file, so it must not wait for a look.
pub type OnChange = Box<dyn Fn() + Send + Sync>;

/// The [`OnChange`] of a file. A guest whose ways change gives its file a new one.
#[derive(Default)]
pub struct Changed(Mutex<Option<Arc<OnChange>>>);

impl Changed {
    pub fn set(&self, tell: OnChange) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(tell));
    }

    pub fn tell(&self) {
        let now = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(tell) = now {
            tell();
        }
    }
}

/// A rules file that is read again when it changes ([`Stamp`]). A file
/// that cannot be read or parsed keeps the rules before it, with a warning, and
/// so does a file that changes now ([`SETTLE`]). A file of 0 bytes is an error. No flow waits
/// for the disk ([`Looks`]).
pub struct RulesFile {
    source: Arc<Source>,
    looks: Looks<()>,
}

impl RulesFile {
    /// Read `path` now: an error here is the error of the start.
    pub fn open(
        path: &Path,
        ways: HashMap<String, Way>,
        default: Option<Way>,
    ) -> Result<RulesFile> {
        RulesFile::open_with(path, ways, default, false)
    }

    /// As [`RulesFile::open`]. With `allow_shadowed`, a shadowed `reject`
    /// rule is a warning, not an error (T-242).
    pub fn open_with(
        path: &Path,
        ways: HashMap<String, Way>,
        default: Option<Way>,
        allow_shadowed: bool,
    ) -> Result<RulesFile> {
        let source = Arc::new(Source::open(path, ways, default, allow_shadowed)?);
        let seen = source.clone();
        let looks = Looks::new(move |()| seen.look());
        looks.begin();
        Ok(RulesFile { source, looks })
    }

    pub fn path(&self) -> &Path {
        &self.source.path
    }

    /// Run `tell` at each change, in place of the one before.
    pub fn on_change(&self, tell: OnChange) {
        self.source.changed.set(tell);
    }

    /// Take the ways that the router has now: a network was added or removed. The file
    /// is judged again.
    pub fn set_ways(&self, ways: &HashMap<String, Way>) {
        {
            let mut current = self.source.current.lock();
            let current = current.as_mut().unwrap_or_else(|e| e.get_mut());
            let same = |(name, way): (&String, &Way)| {
                let old = current.ways.get(name);
                old.is_some_and(|old| Arc::ptr_eq(&old.dial, &way.dial))
            };
            if ways.len() == current.ways.len() && ways.iter().all(same) {
                return;
            }
            current.ways = ways.clone();
            current.stamp = None;
        }
        self.looks.now(LOOK, |_| ());
    }

    /// The rules in force, with no look at the file.
    pub fn standing(&self) -> Arc<Rules> {
        self.source.now().rules.clone()
    }

    /// Why the file as it is now is not in force, if it is not.
    pub fn fault(&self) -> Option<String> {
        self.looks.now(LOOK, |_| ());
        self.source.now().fault.clone()
    }

    /// The rules now. A change of the file counts after [`SETTLE`], [`LOOK`] and the
    /// time of the look: a flow that waited for [`LOOK_LIMIT`] takes the rules in
    /// force.
    pub fn rules(&self) -> Arc<Rules> {
        self.looks.flow();
        self.source.now().rules.clone()
    }
}

impl Source {
    fn open(
        path: &Path,
        ways: HashMap<String, Way>,
        default: Option<Way>,
        allow_shadowed: bool,
    ) -> Result<Source> {
        let (stamp, text) = read(path)?;
        let rules = parse_with(&text, &ways, default.clone(), allow_shadowed)
            .with_context(|| path.display().to_string())?;
        Ok(Source {
            path: path.to_path_buf(),
            default,
            allow_shadowed,
            settle: SETTLE,
            current: Mutex::new(Current {
                ways,
                stamp,
                settled: stamp.is_some_and(|s| s.older_than(SETTLE)),
                pending: Pending::default(),
            }),
            now: Mutex::new(InForce {
                rules: Arc::new(rules),
                fault: None,
            }),
            changed: Changed::default(),
        })
    }

    fn now(&self) -> std::sync::MutexGuard<'_, InForce> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn look(&self) {
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        let stamp = match std::fs::metadata(&self.path) {
            Ok(meta) => Stamp::of(&meta),
            Err(e) => {
                // The file is read again when it comes back.
                current.stamp = None;
                current.pending.clear();
                self.refuse(format!("the file is not there: {e}"));
                return;
            }
        };
        let changed = Some(stamp) != current.stamp;
        if !changed && current.settled {
            current.pending.clear();
            return;
        }
        let stood = current.pending.saw(stamp);
        let still = stood >= self.settle || stamp.older_than(self.settle);
        if !still {
            return;
        }
        let read = match read(&self.path) {
            // The file changed after the look.
            Ok((seen, _)) if seen != Some(stamp) => {
                current.pending.clear();
                return;
            }
            Ok((_, text)) => parse_with(
                &text,
                &current.ways,
                self.default.clone(),
                self.allow_shadowed,
            ),
            Err(e) => Err(e),
        };
        current.stamp = Some(stamp);
        current.settled = still;
        match read {
            Ok(rules) => {
                if changed {
                    tracing::info!(path = %self.path.display(), "the rules of the router changed");
                }
                *self.now() = InForce {
                    rules: Arc::new(rules),
                    fault: None,
                };
                self.changed.tell();
            }
            Err(e) => self.refuse(format!("{e:#}")),
        }
    }

    /// The rules stay, with one line for each other `fault`.
    fn refuse(&self, fault: String) {
        let mut now = self.now();
        if now.fault.as_ref() != Some(&fault) {
            tracing::warn!(path = %self.path.display(), "the rules keep their last form: {fault}");
            now.fault = Some(fault);
        }
    }
}

/// The stamp and the text of `path`; no stamp when it changed during the read.
fn read(path: &Path) -> Result<(Option<Stamp>, String)> {
    let stamp = || std::fs::metadata(path).ok().map(|m| Stamp::of(&m));
    let before = stamp();
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    anyhow::ensure!(
        !text.is_empty(),
        "{} has 0 bytes. Write a comment to remove the rules.",
        path.display()
    );
    Ok((before.filter(|_| before == stamp()), text))
}

impl Dial for RulesFile {
    fn label(&self) -> String {
        format!("rules of {}", self.path().display())
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.rules().dial(target, deadline).await })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.rules().dial_http(target, deadline).await })
    }

    fn names_inside(&self) -> bool {
        true
    }

    fn carries_udp(&self) -> bool {
        self.rules().carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { self.rules().datagrams().await })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure>> {
        Box::pin(async move { self.rules().datagrams_to(target).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use podnet_core::network::Choice;

    const DAY: Duration = Duration::from_secs(24 * 3600);
    const RULES: &str = "domain:a.test=reject\ndomain:b.test=reject\n";

    /// The hosts of `a.test` and `b.test` that a rule refuses now. With no rule and
    /// no default way, the refusal has no rule.
    fn refused(source: &Source) -> Vec<&'static str> {
        let rules = source.now().rules.clone();
        let hosts = ["a.test", "b.test"].into_iter();
        hosts
            .filter(|host| {
                matches!(
                    rules.choose(&Target::new(host, 1)),
                    Choice::Refuse { rule: Some(_) }
                )
            })
            .collect()
    }

    fn open(path: &Path, text: &str) -> Source {
        std::fs::write(path, text).unwrap();
        Source::open(path, HashMap::new(), None, false).unwrap()
    }

    /// Each state that a writer can leave for a moment keeps the rules, however
    /// often the router looks: an empty file, a file with the first rule only, a cut
    /// line. The same file written again changes nothing (T-1044).
    #[test]
    fn a_file_that_a_writer_changes_keeps_its_rules() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules");
        let mut source = open(&path, RULES);
        source.settle = Duration::ZERO;
        source.look();
        source.settle = DAY;
        for text in [
            "",
            "domain:a.test=reject\n",
            "domain:a.test=rej",
            "# rules\n",
            RULES,
        ] {
            std::fs::write(&path, text).unwrap();
            for _ in 0..3 {
                source.look();
                assert_eq!(refused(&source), ["a.test", "b.test"], "{text:?}");
                assert_eq!(source.now().fault, None, "{text:?}");
            }
        }
    }

    /// A file that stood still counts at the first look. Only a comment clears the rules.
    #[test]
    fn a_file_that_stands_still_counts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules");
        let mut source = open(&path, RULES);
        source.settle = Duration::from_millis(50);
        let looks = |text: &str| {
            std::fs::write(&path, text).unwrap();
            [(); 2].map(|()| {
                std::thread::sleep(Duration::from_millis(100));
                source.look();
                refused(&source)
            })
        };
        let none: [&str; 0] = [];
        assert_eq!(looks("domain:b.test=reject\n"), [["b.test"], ["b.test"]]);
        let [first, second] = looks("");
        assert_eq!(
            (&first[..], &second[..]),
            (&["b.test"][..], &["b.test"][..])
        );
        assert_eq!(looks("# clear"), [none, none]);
        assert_eq!(looks(RULES), [["a.test", "b.test"], ["a.test", "b.test"]]);
    }

    #[test]
    fn a_start_requires_a_nonempty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules");
        std::fs::write(&path, "").unwrap();
        assert!(Source::open(&path, HashMap::new(), None, false).is_err());
    }
}

// More tests are with the fake SOCKS5 upstreams of `dialer::tests`.
