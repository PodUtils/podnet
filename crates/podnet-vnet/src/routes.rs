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
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};
use podnet_core::network::{
    BoxFuture, Connected, Datagrams, Dial, Failure, Rule, Rules, Target, Way,
};
use tokio::time::Instant;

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
        read_lines(text, ways, allow_shadowed, &PodRule::parse)?,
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
/// ([`parse_with`]). `matcher` reads the part before `=`. An error starts
/// with the line (`line 3: ...`).
pub fn read_lines(
    text: &str,
    ways: &HashMap<String, Way>,
    allow_shadowed: bool,
    matcher: &dyn Fn(&str) -> Result<PodRule>,
) -> Result<Vec<Line>> {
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
        places.push((n + 1, line));
        lines.push(Line {
            rule,
            action: action.to_string(),
            way,
        });
    }
    let items: Vec<_> = lines
        .iter()
        .zip(&places)
        .map(|(line, (n, spec))| podnet_netns::rules::shadow::LintItem {
            matcher: line.rule.matcher(),
            action: podnet_netns::rules::shadow::action_key(&line.action),
            place: format!("line {n}"),
            spec: spec.to_string(),
        })
        .collect();
    for warning in podnet_netns::rules::shadow::check(&items, allow_shadowed)? {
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
    /// Longer than one tick of the clock of a file system.
    const TICK: Duration = Duration::from_millis(50);

    pub fn of(meta: &std::fs::Metadata) -> Stamp {
        Stamp {
            file: (meta.dev(), meta.ino()),
            size: meta.size(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        }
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

/// The rules in force of a [`RulesFile`].
struct Current {
    stamp: Option<Stamp>,
    /// The file was read less than a tick after its change: a second change
    /// can have the same stamp, so the file is read one time more.
    again: Option<std::time::Instant>,
    rules: Arc<Rules>,
    fault: Option<String>,
}

/// A rules file that is read again when it changes ([`Stamp`]). A file
/// that cannot be read or parsed keeps the rules before it, with a warning.
pub struct RulesFile {
    path: PathBuf,
    ways: HashMap<String, Way>,
    default: Option<Way>,
    allow_shadowed: bool,
    current: Mutex<Current>,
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
        let (stamp, text) = read(path)?;
        let rules = parse_with(&text, &ways, default.clone(), allow_shadowed)
            .with_context(|| path.display().to_string())?;
        Ok(RulesFile {
            path: path.to_path_buf(),
            ways,
            default,
            allow_shadowed,
            current: Mutex::new(Current {
                stamp,
                again: racy(stamp),
                rules: Arc::new(rules),
                fault: None,
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Why the file as it is now is not in force, if it is not.
    pub fn fault(&self) -> Option<String> {
        self.rules();
        self.lock().fault.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The rules now: the file is read again when it changed.
    pub fn rules(&self) -> Arc<Rules> {
        let mut current = self.lock();
        let stamp = std::fs::metadata(&self.path).ok().map(|m| Stamp::of(&m));
        let again = current.again.is_some_and(|at| at.elapsed() >= Stamp::TICK);
        if stamp.is_some() && (stamp != current.stamp || again) {
            let changed = stamp != current.stamp;
            match read(&self.path).and_then(|(stamp, text)| {
                Ok((
                    stamp,
                    parse_with(&text, &self.ways, self.default.clone(), self.allow_shadowed)?,
                ))
            }) {
                Ok((stamp, rules)) => {
                    if changed {
                        tracing::info!(path = %self.path.display(), "the rules of the router changed");
                    }
                    *current = Current {
                        stamp,
                        again: if changed { racy(stamp) } else { None },
                        rules: Arc::new(rules),
                        fault: None,
                    };
                }
                Err(e) => {
                    let fault = format!("{e:#}");
                    if changed || current.fault.as_ref() != Some(&fault) {
                        tracing::warn!(path = %self.path.display(), "the rules keep their last form: {fault}");
                    }
                    current.stamp = stamp;
                    current.again = if changed { racy(stamp) } else { None };
                    current.fault = Some(fault);
                }
            }
        }
        current.rules.clone()
    }
}

/// Now, when the change of `stamp` is less than a tick ago.
fn racy(stamp: Option<Stamp>) -> Option<std::time::Instant> {
    stamp
        .filter(|s| !s.older_than(Stamp::TICK))
        .map(|_| std::time::Instant::now())
}

/// The stamp and the text of `path`. The stamp is of the time before the
/// read: a change during the read gives another stamp at the next look.
fn read(path: &Path) -> Result<(Option<Stamp>, String)> {
    let stamp = std::fs::metadata(path).ok().map(|m| Stamp::of(&m));
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    Ok((stamp, text))
}

impl Dial for RulesFile {
    fn label(&self) -> String {
        format!("rules of {}", self.path.display())
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { self.rules().dial(target, deadline).await })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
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

// The tests are with the fake SOCKS5 upstreams of `dialer::tests`.
