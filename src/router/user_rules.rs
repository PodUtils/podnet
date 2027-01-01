//! The rules file of a user (the key `user_rules` of a door or a guest). It
//! belongs to the user of the guest, not to the operator, so no content of it
//! ends the start or costs the guest its network:
//!
//! * A file that cannot be read or parsed changes nothing: the last good
//!   content stays in force as a whole. No part of a bad file is used,
//!   because a `reject` line that is left out opens what the user closed.
//! * The last good content is also in a private file under `state_dir`
//!   ([`Keep`]), with its checksum: it is in force after a restart too. The
//!   prefixes of a `cidr:@FILE` rule are in that copy.
//! * With no good content yet, the file adds no rule. The file can appear
//!   later.
//! * A file that is gone is a file that cannot be read, and so is a file of 0
//!   bytes while rules are in force: a full disk leaves such a file. A file with
//!   only a comment has no rule: this is the way to remove the rules.
//! * A line of the copy whose network the router does not have is left out, and
//!   the fault names it. It counts again when the network is there
//!   ([`UserRules::set_ways`]).
//!
//! A writer can empty the file before it writes it. So a change counts only
//! after the file stood still for [`SETTLE`]. The router looks at the file at
//! most one time in each [`LOOK`], when a flow comes or the status is read, and
//! each 3 s with no flow. A
//! thread of its own looks and reads: a flow takes the rules in force, and a
//! disk that stands still stops no flow ([`Looks`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{bail, Context as _, Result};
use podnet_core::report::say;
use podnet_core::saver::Saver;
use podnet_netns::rules::{Net, RuleMatch};
use podnet_vnet::dialer::PodRule;
pub use podnet_vnet::routes::SETTLE;
use podnet_vnet::routes::{read_lines, rules_of, Line, Looks, OnChange, Pending, Stamp, LOOK};
use sha2::{Digest as _, Sha256};

use crate::network::{Rules, Way};

/// The most bytes of the file. A larger one is a bad file.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// The most bytes of the files of the `cidr:@FILE` rules together.
pub const MAX_NETS_BYTES: u64 = 4 * 1024 * 1024;
/// The most bytes of the copy of the last good content.
const MAX_COPY: u64 = 64 * 1024 * 1024;
/// The time between two reads of a bad file that does not change: a file
/// that it names can appear.
const RETRY: Duration = Duration::from_secs(5);

/// The first line of a copy; the checksum of the rest follows.
const COPY_HEAD: &str = "# podnet user rules 1 ";

/// Where a router keeps what a guest needs after a restart. It is under
/// `state_dir`, in directories whose names hold a dot: no network has such a
/// name, and `state_dir/NETWORK` belongs to the network.
#[derive(Clone, Debug, Default)]
pub struct Keep {
    dir: Option<PathBuf>,
    /// A dry run: read, and write nothing.
    dry: bool,
}

impl Keep {
    /// The place of a router that runs.
    pub fn new(state_dir: Option<&Path>) -> Keep {
        Keep {
            dir: state_dir.map(Path::to_path_buf),
            dry: false,
        }
    }

    /// The place of a dry run (`route --check`).
    pub fn dry(state_dir: Option<&Path>) -> Keep {
        Keep {
            dry: true,
            ..Keep::new(state_dir)
        }
    }

    pub(super) fn is_dry(&self) -> bool {
        self.dry
    }

    /// The directory `name` under `state_dir`.
    pub(super) fn dir(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(name))
    }
}

/// Why a rules file is not in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The line of the file, when the fault has one.
    pub line: Option<usize>,
    pub reason: String,
}

impl Fault {
    /// The fault of the text of an error; `line N` in it gives the line.
    pub fn of(reason: String) -> Fault {
        let line = reason.split("line ").skip(1).find_map(|rest| {
            let end = rest.find(|c: char| !c.is_ascii_digit());
            rest[..end.unwrap_or(rest.len())].parse().ok()
        });
        Fault { line, reason }
    }
}

/// Where the rules in force come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The file as it is now.
    File,
    /// The last good content: the file is bad or gone, or it changes now.
    LastGood,
    /// No good content yet: no rule.
    None,
}

impl Source {
    pub fn word(self) -> &'static str {
        match self {
            Source::File => "file",
            Source::LastGood => "last_good",
            Source::None => "none",
        }
    }
}

/// One look at the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    File(Stamp),
    Not(ErrorKind),
}

/// The rules in force, and what the status shows of them.
#[derive(Clone)]
pub struct InForce {
    pub rules: Arc<Rules>,
    pub source: Source,
    /// The number of the rules in force.
    pub count: usize,
    pub fault: Option<Fault>,
    /// The ways that the rules name.
    pub ways: Arc<[String]>,
}

struct State {
    now: InForce,
    /// The look whose file was judged, and when.
    judged: Option<(Seen, Instant)>,
    /// The looks that differ from it.
    pending: Pending<Seen>,
    /// The bad file and the fault that the log has.
    told: Option<(Seen, Fault)>,
    /// The checksum of the content in force.
    content: Option<String>,
    /// The rules of the copy that name a network that is not there.
    left_out: Vec<String>,
    ways: HashMap<String, Way>,
}

/// The copy on the disk.
#[derive(Default)]
struct Copy {
    /// The checksum of its content; `None` when it is not known.
    has: Option<String>,
    there: bool,
}

/// The rules file of a user.
pub struct UserRules {
    file: Arc<UserFile>,
    looks: Looks<Option<HashMap<String, Way>>>,
}

/// The file of [`UserRules`], for the thread that looks at it.
struct UserFile {
    path: PathBuf,
    allow_shadowed: bool,
    /// The file of the last good content.
    copy: Option<PathBuf>,
    on_disk: Arc<Mutex<Copy>>,
    saver: Option<Saver<Option<Vec<u8>>>>,
    quiet: bool,
    settle: Duration,
    /// Only a look holds this lock, also while it reads the disk.
    state: Mutex<State>,
    /// What the state had after the last look.
    now: Mutex<InForce>,
    changed: OnceLock<OnChange>,
}

impl UserRules {
    /// The rules of `path` over the ways of the router. It gives no error.
    pub fn open(
        path: &Path,
        ways: HashMap<String, Way>,
        allow_shadowed: bool,
        keep: &Keep,
    ) -> UserRules {
        let copy = keep
            .dir("rules.d")
            .map(|dir| dir.join(copy_name(path, allow_shadowed)));
        let on_disk = Arc::new(Mutex::new(Copy::default()));
        let saver = copy.clone().filter(|_| !keep.is_dry()).map(|copy| {
            let on_disk = on_disk.clone();
            let left = Mutex::new((None::<Vec<u8>>, false));
            Saver::new(move |bytes: Option<Vec<u8>>| {
                let mut left = left.lock().unwrap_or_else(PoisonError::into_inner);
                left.0 = bytes.or(left.0.take());
                let Some(bytes) = left.0.take() else {
                    return true;
                };
                let dir = copy.parent().unwrap_or(Path::new("."));
                let done = podnet_core::state::make_dirs(dir)
                    .map_err(anyhow::Error::from)
                    .and_then(|()| podnet_core::state::replace_file(&copy, &bytes, 0o600));
                let mut on_disk = on_disk.lock().unwrap_or_else(PoisonError::into_inner);
                match done {
                    Ok(()) => {
                        *on_disk = Copy {
                            has: Some(checksum(&bytes)),
                            there: true,
                        };
                        left.1 = false;
                        true
                    }
                    Err(e) => {
                        if !std::mem::replace(&mut left.1, true) {
                            let has = match on_disk.there {
                                true => "an older content",
                                false => "no last good content",
                            };
                            say(&format!("route  user_rules: the copy of the last good content is not written ({e:#}); podnet tries again. Until then, a restart with a bad file has {has}"));
                        }
                        left.0 = Some(bytes);
                        false
                    }
                }
            })
        });
        let none = Rules::new(Vec::new(), None).expect("no rule and no way");
        let none = InForce {
            rules: Arc::new(none),
            source: Source::None,
            count: 0,
            fault: None,
            ways: Arc::new([]),
        };
        let mine = UserFile {
            path: path.to_path_buf(),
            allow_shadowed,
            copy,
            on_disk,
            saver,
            quiet: keep.is_dry(),
            changed: OnceLock::new(),
            settle: SETTLE,
            now: Mutex::new(none.clone()),
            state: Mutex::new(State {
                now: none,
                judged: None,
                pending: Pending::default(),
                told: None,
                content: None,
                left_out: Vec::new(),
                ways,
            }),
        };
        let mut state = mine.lock();
        mine.take_copy(&mut state);
        // A file that changes at this moment waits when there is a last good
        // content. A dry run reads it as it is.
        let wait = state.now.source == Source::LastGood && !mine.quiet;
        mine.look(&mut state, wait);
        drop(state);
        let file = Arc::new(mine);
        let seen = file.clone();
        let looks = Looks::new(move |ways| seen.again(ways));
        if !file.quiet {
            looks.begin();
        }
        UserRules { file, looks }
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }

    /// Run `tell` at each change. Only the first call counts.
    pub fn on_change(&self, tell: OnChange) {
        let _ = self.file.changed.set(tell);
    }

    /// The rules in force, with no look at the file.
    pub fn standing(&self) -> Arc<Rules> {
        self.file.now().rules.clone()
    }

    /// The rules for a new flow.
    pub fn rules(&self) -> Arc<Rules> {
        if !self.file.quiet {
            self.looks.flow();
        }
        self.file.now().rules.clone()
    }

    /// The rules in force and their fault, after a look at the file. A look
    /// that takes longer than [`LOOK`] counts at the next call.
    pub fn in_force(&self) -> InForce {
        if !self.file.quiet {
            self.looks.now(LOOK, |_| ());
        }
        self.file.now().clone()
    }

    /// Take the ways that the router has now: a network was added or removed.
    /// The file is judged again, and the lines that were left out count again.
    pub fn set_ways(&self, ways: &HashMap<String, Way>) {
        self.looks.now(LOOK, |ask| *ask = Some(ways.clone()));
    }

    /// True when no copy waits for the disk.
    pub fn saved(&self) -> bool {
        self.file.saver.as_ref().is_none_or(Saver::idle)
    }
}

impl UserFile {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> MutexGuard<'_, InForce> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A look while the router runs, first with the new `ways`.
    fn again(&self, ways: Option<HashMap<String, Way>>) {
        let mut state = self.lock();
        if let Some(ways) = ways {
            state.ways = ways;
            if !state.left_out.is_empty() {
                self.take_copy(&mut state);
            }
            state.judged = None;
        }
        self.look(&mut state, true);
    }

    /// Look at the file, and put the result in force. With `wait`, a file
    /// that did not stand still for `settle` waits for a later look.
    fn look(&self, state: &mut State, wait: bool) {
        self.judge(state, wait);
        let before = std::mem::replace(&mut *self.now(), state.now.clone());
        if !Arc::ptr_eq(&before.rules, &state.now.rules) {
            if let Some(tell) = self.changed.get() {
                tell();
            }
        }
    }

    fn judge(&self, state: &mut State, wait: bool) {
        let looked = Instant::now();
        let seen = match std::fs::metadata(&self.path) {
            Ok(meta) => Seen::File(Stamp::of(&meta)),
            Err(e) => Seen::Not(e.kind()),
        };
        let same = state.judged.is_some_and(|(judged, at)| {
            judged == seen && (state.now.fault.is_none() || at.elapsed() < RETRY)
        });
        if same {
            state.pending.clear();
            return;
        }
        let known = state.judged.is_some_and(|(judged, _)| judged == seen);
        let stood = state.pending.saw(seen);
        // A file that is gone changes no rule, so it does not wait.
        let still = known
            || stood >= self.settle
            || match seen {
                Seen::File(stamp) => stamp.older_than(self.settle),
                Seen::Not(_) => true,
            };
        if wait && !still {
            return;
        }
        let read = match self.read(seen, state) {
            Ok(Some(lines)) => Ok(lines),
            // The file changed during the read.
            Ok(None) if wait => {
                state.pending.clear();
                return;
            }
            Ok(None) => Err(anyhow::anyhow!("the file changes now")),
            Err(e) => Err(e),
        };
        // A file that was read too early is read again.
        state.judged = still.then_some((seen, looked));
        state.pending.clear();
        match read {
            Ok(lines) => self.accept(state, lines),
            Err(e) => self.refuse(state, seen, Fault::of(format!("{e:#}"))),
        }
    }

    /// The rules of the file, when it is still the one of `seen`; `None`
    /// when it changed.
    fn read(&self, seen: Seen, state: &State) -> Result<Option<Vec<Line>>> {
        use pod_core::files::{open_public, read_up_to};
        let (file, meta) = match open_public(&self.path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                bail!("the file is missing (a file with only a comment removes the rules)")
            }
            other => other.context("the file cannot be read")?,
        };
        let bytes = read_up_to(&file, &meta, MAX_BYTES).context("the file cannot be read")?;
        let after = file.metadata().context("the file cannot be read")?;
        if seen != Seen::File(Stamp::of(&meta)) || Stamp::of(&after) != Stamp::of(&meta) {
            return Ok(None);
        }
        if bytes.is_empty() && (state.now.count > 0 || !state.left_out.is_empty()) {
            bail!("the file has 0 bytes (a file with only a comment removes the rules)");
        }
        let text = String::from_utf8(bytes).map_err(|e| {
            let good = &e.as_bytes()[..e.utf8_error().valid_up_to()];
            let line = good.iter().filter(|b| **b == b'\n').count() + 1;
            anyhow::anyhow!("line {line}: not text (UTF-8)")
        })?;
        let left = Cell::new(MAX_NETS_BYTES);
        let matcher = |spec: &str| matcher(spec, &left);
        let lines = read_lines(&text, &state.ways, self.allow_shadowed, &matcher)?;
        rules_of(lines.iter().map(copy_of).collect(), None)?;
        Ok(Some(lines))
    }

    fn accept(&self, state: &mut State, lines: Vec<Line>) {
        let bytes = copy_text(&self.path, &lines);
        let sum = checksum(&bytes);
        let same = state.content.as_ref() == Some(&sum) && state.now.source == Source::File;
        self.take(state, lines, Source::File);
        state.told = None;
        state.left_out = Vec::new();
        if !self.quiet && !same {
            say(&format!(
                "route  user_rules {}: in force, {} rules",
                self.path.display(),
                state.now.count
            ));
        }
        state.content = Some(sum.clone());
        let on_disk = self.on_disk.lock().unwrap_or_else(PoisonError::into_inner);
        // A first file with no rule needs no copy.
        let needed = on_disk.has.as_ref() != Some(&sum) && (on_disk.there || state.now.count > 0);
        drop(on_disk);
        if let Some(saver) = self.saver.as_ref().filter(|_| needed) {
            saver.push(|waiting| *waiting = Some(bytes));
        }
    }

    fn refuse(&self, state: &mut State, seen: Seen, mut fault: Fault) {
        if let Some(text) = left_out(&state.left_out) {
            fault.reason = format!("{}; {text}", fault.reason);
        }
        if state.now.source == Source::File {
            state.now.source = Source::LastGood;
        }
        // One line for each change of the file or of the reason.
        let told = Some((seen, fault.clone()));
        if !self.quiet && state.told != told {
            let what = match state.now.source {
                Source::None => "it adds no rule".to_string(),
                _ => format!(
                    "the last good content stays in force, {} rules",
                    state.now.count
                ),
            };
            say(&format!(
                "route  user_rules {}: {}; {what}",
                self.path.display(),
                fault.reason
            ));
        }
        state.told = told;
        state.now.fault = Some(fault);
    }

    fn take(&self, state: &mut State, lines: Vec<Line>, source: Source) {
        let mut ways: Vec<String> = lines
            .iter()
            .filter(|line| line.way.is_some())
            .map(|line| line.action.clone())
            .collect();
        ways.sort();
        ways.dedup();
        let count = lines.len();
        if let Ok(rules) = rules_of(lines, None) {
            state.now = InForce {
                rules: Arc::new(rules),
                source,
                count,
                fault: None,
                ways: ways.into(),
            };
        }
    }

    /// Put the rules of the copy in force, when it is whole.
    fn take_copy(&self, state: &mut State) {
        let Some(path) = &self.copy else { return };
        let body = match read_copy(path) {
            Ok(Some(body)) => Ok(body),
            Ok(None) => return,
            Err(e) => Err(e),
        };
        let mut on_disk = self.on_disk.lock().unwrap_or_else(PoisonError::into_inner);
        on_disk.there = true;
        let read = body.and_then(|(whole, body)| {
            let (body, left_out) = known_ways(&body, &state.ways);
            let lines = read_lines(&body, &state.ways, self.allow_shadowed, &copy_matcher)?;
            rules_of(lines.iter().map(copy_of).collect(), None)?;
            Ok((whole, lines, left_out))
        });
        match read {
            Ok((whole, mut lines, out)) => {
                on_disk.has = Some(whole);
                // The copy has no comments: its lines are not those of the file.
                for line in &mut lines {
                    line.rule = copy_of(line).rule.at(None, &line.action);
                }
                self.take(state, lines, Source::LastGood);
                state.now.fault = left_out(&out).map(Fault::of);
                state.left_out = out;
            }
            Err(e) if !self.quiet => {
                say(&format!(
                    "route  user_rules: the last good content in {} is not used: {e:#}",
                    path.display()
                ));
            }
            Err(_) => {}
        }
    }
}

/// The checksum of the copy at `path`, and its rules as text; `None` with no
/// copy.
fn read_copy(path: &Path) -> Result<Option<(String, String)>> {
    let bytes = match pod_core::files::read_public(path, MAX_COPY) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let whole = checksum(&bytes);
    let text = String::from_utf8(bytes).context("not text (UTF-8)")?;
    let (sum, body) = text
        .strip_prefix(COPY_HEAD)
        .and_then(|rest| rest.split_once('\n'))
        .context("not a copy of this version")?;
    if sum != checksum(body.as_bytes()) {
        bail!("the checksum does not fit");
    }
    Ok(Some((whole, body.to_string())))
}

/// The lines of a copy whose way the router has, and the rules of the other
/// lines.
fn known_ways(body: &str, ways: &HashMap<String, Way>) -> (String, Vec<String>) {
    let (mut known, mut out) = (String::new(), Vec::new());
    for line in body.lines() {
        match line.rsplit_once('=') {
            Some((_, way))
                if !line.starts_with('#')
                    && way != "reject"
                    && way != "block"
                    && !ways.contains_key(way) =>
            {
                let nets = line.strip_prefix("nets:").and_then(|l| l.split_once(' '));
                out.push(nets.map_or(line, |(_, rule)| rule).to_string());
            }
            _ => {
                known.push_str(line);
                known.push('\n');
            }
        }
    }
    (known, out)
}

/// The text for the lines that are left out: the first ones, and the count.
fn left_out(lines: &[String]) -> Option<String> {
    let first = lines.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    let more = match lines.len().saturating_sub(5) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    (!lines.is_empty()).then(|| {
        format!("not in force of the last good content, because the router does not have the network: {first}{more}")
    })
}

fn copy_of(line: &Line) -> Line {
    Line {
        rule: PodRule::of(line.rule.spec(), line.rule.matcher().clone()),
        action: line.action.clone(),
        way: line.way.clone(),
    }
}

/// The matcher of a line of the file. The files of the `cidr:@FILE` rules
/// have `left` bytes together.
fn matcher(spec: &str, left: &Cell<u64>) -> Result<PodRule> {
    if let Some(path) = spec.strip_prefix("cidr:@") {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        let Some(rest) = left.get().checked_sub(size) else {
            bail!("{path}: the prefix files have more than {MAX_NETS_BYTES} bytes");
        };
        left.set(rest);
        // The user names FILE, but its content can be of another user: a fault
        // gives its line number, and no part of it.
        return PodRule::parse(spec).map_err(|e| {
            let text = format!("{e:#}");
            let line = text.split_once(&format!("{path}:")).and_then(|(_, rest)| {
                let end = rest.find(|c: char| !c.is_ascii_digit())?;
                rest[..end].parse::<usize>().ok()
            });
            match line {
                Some(line) => anyhow::anyhow!("{path}: line {line} is not ADDR/PREFIX"),
                None => e,
            }
        });
    }
    PodRule::read(spec)
}

/// The matcher of a line of the copy: `nets:NET,NET cidr:@FILE` holds the
/// prefixes that FILE had. A copy of an older version can have a rule that
/// [`PodRule::read`] refuses: the other rules of it stay in force.
fn copy_matcher(spec: &str) -> Result<PodRule> {
    let Some((nets, spec)) = spec
        .strip_prefix("nets:")
        .and_then(|rest| rest.split_once(' '))
    else {
        return PodRule::parse(spec);
    };
    let nets = nets
        .split(',')
        .map(|net| Net::parse(net).map_err(|e| anyhow::anyhow!("{e}")))
        .collect::<Result<Vec<_>>>()?;
    Ok(PodRule::of(spec, RuleMatch::Cidr(nets.into())))
}

fn copy_text(path: &Path, lines: &[Line]) -> Vec<u8> {
    use std::fmt::Write as _;
    let mut body = format!(
        "# The last good content of {:?}. podnet writes this file.\n",
        path
    );
    for line in lines {
        let spec = line.rule.spec();
        if let (true, RuleMatch::Cidr(nets)) = (spec.starts_with("cidr:@"), line.rule.matcher()) {
            body.push_str("nets:");
            for (i, net) in nets.iter().enumerate() {
                let _ = write!(body, "{}{net}", if i == 0 { "" } else { "," });
            }
            body.push(' ');
        }
        let _ = writeln!(body, "{spec}={}", line.action);
    }
    format!("{COPY_HEAD}{}\n{body}", checksum(body.as_bytes())).into_bytes()
}

/// The first `n` bytes of the SHA-256 of `parts`, as hex digits. Each part
/// has its length before it.
pub(super) fn short_hash(parts: &[&[u8]], n: usize) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    hash.finalize()[..n]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn checksum(body: &[u8]) -> String {
    short_hash(&[body], 16)
}

/// The name of the copy: one for each path, so a renamed guest keeps the
/// rules of its file, and another file never gets them.
fn copy_name(path: &Path, allow_shadowed: bool) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let hash = short_hash(
        &[full.as_os_str().as_bytes(), &[u8::from(allow_shadowed)]],
        8,
    );
    format!("{hash}.last")
}

#[cfg(test)]
#[path = "user_rules_tests.rs"]
mod tests;
