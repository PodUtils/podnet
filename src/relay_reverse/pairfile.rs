//! The pair file: `pair-NAME.json` of the store of `pod-relay` in the
//! `relay` directory of the state directory, or `NAME.json`, which a user
//! wrote ([`file_in`]). It holds the three tokens of a
//! pair, so it is a private file: mode 0600, a regular file of this user,
//! no symlink, in a directory that other users cannot write.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context as _, Result};
use pod_relay::cache::Cache;

use super::reason::Reason;
use super::Pair;
use crate::exit::{fault, Fault};
use crate::ws_relay::Relay;

/// The store of the pairs in `dir`.
fn store(dir: &Path) -> Cache {
    Cache::in_dirs(vec![dir.to_path_buf()])
}

/// A refusal of the directory of the pairs that other users can write.
fn check_dir(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        crate::state::check_private_dir(dir)
            .with_context(|| format!("{}", dir.display()))
            .map_err(|e| fault(Fault::Config, e))?;
    }
    Ok(())
}

/// The pair file of the pair `name` in `dir`. A name that the relay
/// refuses (`pod_core::names::check_named`: 1 to 128 lower-case ASCII
/// letters, digits, `.`, `-` and `_`, not starting with `-` or `.`) exits 64
/// with one line that names the name and the cause.
pub fn file_of(dir: &Path, name: &str) -> Result<PathBuf> {
    pod_core::names::check_named(name, "a pair name")
        .map_err(|e| fault(Fault::Usage, anyhow::anyhow!("{e}")))?;
    let file = pod_relay::pair::file_name(name)
        .map_err(|e| fault(Fault::Usage, anyhow::anyhow!("{e}")))?;
    Ok(dir.join(file))
}

/// The file `NAME.json` of `dir`, when there is one: a user can write a pair with no
/// prefix. `pair-X.json` is always the pair X, and `X.ways.json` the ways of X.
fn plain_of(dir: &Path, name: &str) -> Option<PathBuf> {
    let file = dir.join(format!("{name}.json"));
    let own = !name.starts_with("pair-") && !name.ends_with(".ways");
    (own && file.symlink_metadata().is_ok()).then_some(file)
}

/// The file of the pair `name` in `dir` that podnet reads: `pair-NAME.json`, then
/// `NAME.json`. A renewal and a stop use the same file. The first one also counts
/// when only its ways are there: a host with DERP alone, or the mark of a stop. Two
/// files give one line that names both. With no file, the first name.
pub fn file_in(dir: &Path, name: &str) -> Result<PathBuf> {
    static SAID: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let first = file_of(dir, name)?;
    let Some(plain) = plain_of(dir, name) else {
        return Ok(first);
    };
    let is = |path: &Path| path.symlink_metadata().is_ok();
    if !is(&first) && !is(&super::ways_file::beside(&first)) {
        return Ok(plain);
    }
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if said.insert(first.clone()) {
        tracing::warn!(
            "two files for the pair {name}: podnet uses {} and not {}; remove the one that you do not need",
            first.display(),
            plain.display()
        );
    }
    Ok(first)
}

/// The names of the pairs of `dir` that are in a file `NAME.json` only. The file must
/// read as the pair of its name: another file of the user is no pair.
pub(crate) fn plain_names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let name = file.strip_suffix(".json")?;
            let path = plain_of(dir, name)?;
            let pair = pod_relay::pair::read_file(&path).ok()?;
            let used = pair.name == name && file_in(dir, name).is_ok_and(|file| file == path);
            used.then(|| name.to_string())
        })
        .collect();
    names.sort();
    names
}

/// Write `pair` to `dir/pair-NAME.json` with mode 0600 (the directory
/// 0700). The data goes to a new file and a rename puts it in place. A
/// directory that other users can write is refused.
pub fn save(pair: &Pair, dir: &Path) -> Result<PathBuf> {
    check_dir(dir)?;
    pod_relay::pair::store(&store(dir), &pair.name, &pair.inner)
        .map_err(|e| fault(Fault::Config, anyhow::anyhow!("{e}")))
}

/// Remove the pair file of `name` from `dir` ([`file_in`]), then its ways and its lock
/// file. A pair file with no ways would be a pair with one way. A second file with the
/// same pair goes too.
pub fn remove(dir: &Path, name: &str) -> Result<()> {
    let file = file_in(dir, name)?;
    let tokens = |path: &Path| {
        let pair = pod_relay::pair::read_file(path).ok()?;
        Some((pair.node_token().to_string(), pair.stop_token().to_string()))
    };
    let second = plain_of(dir, name).filter(|plain| *plain != file);
    let (same, other): (Vec<_>, Vec<_>) = second
        .into_iter()
        .partition(|plain| tokens(plain).is_some_and(|has| Some(has) == tokens(&file)));
    if file == file_of(dir, name)? {
        pod_relay::pair::remove(&store(dir), name).map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    for file in std::iter::once(&file).chain(&same) {
        let _ = std::fs::remove_file(file);
        if file.exists() {
            anyhow::bail!("{} is still there", file.display());
        }
        let _ = std::fs::remove_file(super::ways_file::beside(file));
        let _ = std::fs::remove_file(file.with_extension("lock"));
    }
    for other in other {
        tracing::warn!(
            "{} stays: it is not the pair that is removed; podnet relay stop {name} stops it",
            other.display()
        );
    }
    Ok(())
}

/// The words of a file of a pair in its errors.
pub(super) struct Words {
    pub(super) missing: Fault,
    /// The command that makes a file that is missing.
    pub(super) make: &'static str,
    /// The step for a private file with a bad content.
    pub(super) again: &'static str,
}

const PAIR: Words = Words {
    missing: Fault::Unavailable,
    make: "podnet relay pair",
    again: "remove it and make a new pair (podnet relay pair)",
};

/// The error of the private file `path` whose content is not usable.
pub(super) fn bad_content(path: &Path, why: &str, words: &Words) -> anyhow::Error {
    // `pod-relay` says "it does not parse as a pair" (v0.91.0, T-3057).
    let why = why
        .strip_prefix("it ")
        .unwrap_or("does not parse as a pair");
    fault(
        Fault::Config,
        anyhow::anyhow!("{}: the file {why}; {}", path.display(), words.again),
    )
}

/// The text of the private file `path`, for a file of a pair and for the
/// part of an operator. Use the code in `words` for a missing path.
/// An unsafe file or a file that is too large gives 78.
pub(super) fn private_text(path: &Path, words: &Words) -> Result<String> {
    let shown = path.display();
    match std::fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let none = anyhow::anyhow!("no pair at {shown} ({})", words.make);
            return Err(match words.missing {
                Fault::Unavailable => Reason::NoPair.fault(words.missing, none),
                missing => fault(missing, none),
            });
        }
        Err(err) => {
            return Err(fault(
                Fault::Config,
                anyhow::anyhow!("reading {shown}: {err}"),
            ))
        }
        Ok(meta) if !meta.file_type().is_file() => {
            return Err(fault(
                Fault::Config,
                anyhow::anyhow!("{shown} is not used: it is not a regular file"),
            ))
        }
        Ok(_) => {}
    }
    pod_relay::cache::read_private(path)
        .map_err(|why| fault(Fault::Config, anyhow::anyhow!("{why}")))
}

/// The URL of the relay that `text` names. The store keeps the relay with no
/// scheme; a file of a test names a plain relay as `http://` (pod-relay call
/// C103).
pub(super) fn relay_url(path: &Path, text: &str, words: &Words) -> Result<String> {
    let doc: serde_json::Value =
        serde_json::from_str(text).map_err(|_| bad_content(path, "", words))?;
    let relay = doc
        .get("relay")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    Relay::single(relay, None)
        .map(|relay| relay.url())
        .map_err(|e| {
            bad_content(
                path,
                &format!("it names a relay that cannot be used: {e:#}"),
                words,
            )
        })
}

/// The cause of `error` in words that do not name the file.
pub(super) fn why_of(error: pod_relay::pair::PairError) -> String {
    match error {
        pod_relay::pair::PairError::File { why, .. } => why,
        other => other.to_string(),
    }
}

/// Read the pair file `path` ([`private_text`]). A file that does not parse
/// is 78.
fn read(path: &Path) -> Result<Pair> {
    let text = private_text(path, &PAIR)?;
    let inner =
        pod_relay::pair::read_file(path).map_err(|e| bad_content(path, &why_of(e), &PAIR))?;
    let url = relay_url(path, &text, &PAIR)?;
    Ok(Pair::of(inner, url, Some(path.to_path_buf())))
}

/// Read the file of the pair `name` in `dir`.
fn read_in(dir: &Path, name: &str) -> Result<Pair> {
    let file = file_in(dir, name)?;
    match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(missing(dir, &format!("at {}", file.display()), Some(name)))
        }
        _ => read(&file),
    }
}

/// The error of a pair that is not `place`. It names each file of `dir` that a user can
/// take for the pair, with why podnet does not read it: for the pair `name`, a file
/// that holds it under another file name; with no name, each file.
fn missing(dir: &Path, place: &str, name: Option<&str>) -> anyhow::Error {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let file = path.file_name().and_then(|file| file.to_str());
            file.is_some_and(|file| file.ends_with(".json") && !file.ends_with(".ways.json"))
        })
        .collect();
    files.sort();
    let mut line = format!("no pair {place} (podnet relay pair)");
    for file in files {
        let why = match (pod_relay::pair::read_file(&file), name) {
            (Ok(pair), name) if name.is_none_or(|name| name == pair.name) => {
                format!(
                    "it holds the pair {0}: rename it to pair-{0}.json",
                    pair.name
                )
            }
            (Err(e), None) => why_of(e),
            _ => continue,
        };
        line.push_str(&format!(
            "; {} is there and is not read: {why}",
            file.display()
        ));
    }
    Reason::NoPair.fault(Fault::Unavailable, anyhow::anyhow!("{line}"))
}

/// Read the pair `name` from `dir`; with no name, the pair that has the
/// most time left. A pair that the owner stopped is 78, and it is passed over with
/// no name while there is another one.
/// The class of each error (issue 249): a bad name is 64, no pair is 69, a
/// pair file that cannot be read, is not safe or does not parse is 78.
pub fn load(dir: &Path, name: Option<&str>) -> Result<Pair> {
    check_dir(dir)?;
    let label = match name {
        Some(name) => name.to_string(),
        None => match newest(dir, None) {
            Some(label) => label,
            None => return Err(missing(dir, &format!("in {}", dir.display()), None)),
        },
    };
    let pair = read_in(dir, &label)?;
    match pair.ways() {
        Ok(Some(ways)) if ways.is_stopped() => Err(super::ways_file::stopped_error(&label)),
        _ => Ok(pair),
    }
}

/// [`load`] of the pair `name` for its stop: also one that is marked as stopped.
pub fn load_to_stop(dir: &Path, name: &str) -> Result<Pair> {
    check_dir(dir)?;
    read_in(dir, name)
}

/// The label of the pair of `dir` with the most time left; with `after`, one that
/// ends later and has time left. A pair that the owner stopped comes only when
/// there is no other one, and never after another pair.
fn newest(dir: &Path, after: Option<&pod_relay::pair::Pair>) -> Option<String> {
    let floor = after.map_or(i64::MIN, |ending| {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        ending.expires_ms.max(now.as_millis() as i64)
    });
    let labels = pod_relay::pair::labels(&store(dir));
    let pairs = labels
        .into_iter()
        .chain(plain_names(dir))
        .filter_map(|label| {
            let file = file_in(dir, &label).ok()?;
            let pair = pod_relay::pair::read_file(&file).ok()?;
            let ways = super::ways_file::NodeWays::of(&file);
            let stopped = ways.is_ok_and(|ways| ways.is_some_and(|ways| ways.is_stopped()));
            Some((!stopped, pair.expires_ms, label))
        });
    let (runs, _, label) = pairs.filter(|(_, ends, _)| *ends > floor).max()?;
    (runs || after.is_none()).then_some(label)
}

/// The stored pair that a node takes at the expiry of `ending`: one that
/// expires later and has time left.
pub(super) fn next(dir: &Path, ending: &pod_relay::pair::Pair) -> Option<Pair> {
    let label = newest(dir, Some(ending))?;
    load(dir, Some(&label)).ok()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    /// Write the pair `name` to `dir` as the store writes it, and read it.
    pub(in crate::relay_reverse) fn written(dir: &Path, name: &str, expires: u64) -> Pair {
        write(dir, name, expires);
        load(dir, Some(name)).unwrap()
    }

    fn write(dir: &Path, name: &str, expires: u64) -> PathBuf {
        pod_relay::cache::private_dir(dir).unwrap();
        let doc = serde_json::json!({
            "relay": "relay.example", "name": name, "node_token": "testonly-n",
            "connect_token": "testonly-c", "stop_token": "testonly-s", "expires": expires,
        });
        let path = file_of(dir, name).unwrap();
        std::fs::write(&path, doc.to_string()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        path
    }

    #[test]
    fn load_refuses_a_file_that_is_open_a_symlink_or_large() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "a", 5);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = load(dir.path(), Some("a")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
        assert!(format!("{err:#}").contains("others can read it"), "{err:#}");
        // A symlink to a good file.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&path, dir.path().join("pair-b.json")).unwrap();
        let err = load(dir.path(), Some("b")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
        assert!(format!("{err:#}").contains("not a regular file"), "{err:#}");
        // A file over the limit.
        let big = dir.path().join("pair-c.json");
        std::fs::write(&big, vec![b' '; 70 * 1024]).unwrap();
        std::fs::set_permissions(&big, std::fs::Permissions::from_mode(0o600)).unwrap();
        let err = load(dir.path(), Some("c")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
        assert!(format!("{err:#}").contains("larger"), "{err:#}");
        // No name: the bad files do not hide the good one.
        assert_eq!(load(dir.path(), None).unwrap().name, "a");
        // No pair of the name, and a name that is no name.
        let err = load(dir.path(), Some("d")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 69, "{err:#}");
        let err = load(dir.path(), Some("../x")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 64, "{err:#}");
    }

    /// T-772: a pair file that is not private keeps the advice of the
    /// mode; a private file whose content is no pair names the file once,
    /// with its pair name, and says to remove it. Each exits 78.
    #[test]
    fn a_bad_pair_file_names_its_cause_and_the_step() {
        const NAME: &str = "p-f573a944a7c776e384f236583585d18d";
        let dir = tempfile::tempdir().unwrap();
        let cases: [(&str, u32, &str, &str); 4] = [
            (
                "{broken",
                0o600,
                "does not parse as a pair; remove it",
                "chmod",
            ),
            (
                "{\"connect_token\":\"testonly-c\"}",
                0o600,
                "remove it",
                "chmod",
            ),
            ("{}", 0o644, "chmod 600", "remove it"),
            ("", 0o600, "remove it", "chmod"),
        ];
        for (body, mode, words, not) in cases {
            let path = write(dir.path(), NAME, 5);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let err = load(dir.path(), Some(NAME)).unwrap_err();
            let text = crate::report::mask(&crate::exit::text(&err));
            assert_eq!(crate::exit::code_of(&err), 78, "{body:?}: {text}");
            assert!(text.contains(words), "{body:?}: {text}");
            assert!(!text.contains(not), "{body:?}: {text}");
            assert!(
                text.contains(&format!("pair-{NAME}.json")),
                "{body:?}: {text}"
            );
            assert_eq!(text.matches(NAME).count(), 1, "{body:?}: {text}");
        }
    }

    #[test]
    fn a_directory_that_others_can_write_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let relay = dir.path().join("relay");
        write(&relay, "a", 5);
        std::fs::set_permissions(&relay, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = load(&relay, Some("a")).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
        let err = load(&relay, None).unwrap_err();
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
    }

    #[test]
    fn the_newest_pair_with_no_name_and_its_relay_url() {
        let dir = tempfile::tempdir().unwrap();
        written(dir.path(), "old", 1);
        let new = written(dir.path(), "new", 2);
        assert_eq!(
            (new.relay.as_str(), new.node_token()),
            ("https://relay.example", "testonly-n")
        );
        assert_eq!(load(dir.path(), None).unwrap().name, "new");
        assert!(!format!("{new:?}").contains("testonly"));
    }

    /// Each case: the files of the pair `box` with the end of each, the file that is
    /// read, and the files that stay after its removal. The tokens differ by the end.
    #[test]
    fn a_pair_file_with_no_prefix_is_the_second_name() {
        const FIRST: &str = "pair-box.json";
        const PLAIN: &str = "box.json";
        type Files = &'static [(&'static str, u64)];
        let cases: [(Files, &str, &[&str]); 5] = [
            (&[(FIRST, 7)], FIRST, &[]),
            (&[(PLAIN, 7)], PLAIN, &[]),
            // The same pair two times, and two pairs.
            (&[(FIRST, 7), (PLAIN, 7)], FIRST, &[]),
            (&[(FIRST, 7), (PLAIN, 9)], FIRST, &[PLAIN]),
            (
                &[(PLAIN, 9), ("box.lock", 0), ("box.ways.json", 0)],
                PLAIN,
                &[],
            ),
        ];
        for (files, want, stay) in cases {
            let dir = tempfile::tempdir().unwrap();
            for (file, ends) in files {
                let path = dir.path().join(file);
                let doc = serde_json::json!({
                    "relay": "relay.example", "name": "box", "expires": ends,
                    "node_token": format!("testonly-n{ends}"), "connect_token": "testonly-c",
                    "stop_token": format!("testonly-s{ends}"),
                });
                std::fs::write(&path, doc.to_string()).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            let want = dir.path().join(want);
            let ends = files
                .iter()
                .find(|(file, _)| want.ends_with(file))
                .unwrap()
                .1;
            for name in [Some("box"), None] {
                let pair = load(dir.path(), name).unwrap();
                assert_eq!(
                    (pair.file(), pair.expires),
                    (Some(&*want), ends),
                    "{files:?}"
                );
            }
            remove(dir.path(), "box").unwrap();
            let left = std::fs::read_dir(dir.path()).unwrap().flatten();
            let left: Vec<_> = left.map(|e| e.file_name().into_string().unwrap()).collect();
            assert_eq!(left, stay, "{files:?}");
        }
        // Files that are no pair of their name.
        let dir = tempfile::tempdir().unwrap();
        let first = write(dir.path(), "x", 5);
        std::fs::copy(&first, dir.path().join("notes.json")).unwrap();
        std::fs::write(dir.path().join("host.json"), "{}").unwrap();
        assert!(plain_names(dir.path()).is_empty());
        assert_eq!(load(dir.path(), None).unwrap().name, "x");
        // The error of a pair that is not found names a file that is not read, and why.
        let dir = tempfile::tempdir().unwrap();
        let first = write(dir.path(), "y", 5);
        std::fs::rename(&first, dir.path().join("mine.json")).unwrap();
        for name in [Some("y"), None] {
            let err = load(dir.path(), name).unwrap_err();
            assert_eq!(crate::exit::code_of(&err), 69, "{err:#}");
            let line = format!("{err:#}");
            assert!(
                line.contains("mine.json is there and is not read"),
                "{line}"
            );
            assert!(line.contains("rename it to pair-y.json"), "{line}");
        }
        let line = format!("{:#}", load(dir.path(), Some("z")).unwrap_err());
        assert!(!line.contains("mine.json"), "{line}");
        let open = std::fs::Permissions::from_mode(0o644);
        std::fs::rename(dir.path().join("mine.json"), dir.path().join("y.json")).unwrap();
        std::fs::set_permissions(dir.path().join("y.json"), open).unwrap();
        let line = format!("{:#}", load(dir.path(), None).unwrap_err());
        assert!(line.contains("y.json is there and is not read"), "{line}");
        assert!(line.contains("chmod 600"), "{line}");
        // The mark of a stop holds: a copy with no prefix does not go round it.
        let dir = tempfile::tempdir().unwrap();
        let first = write(dir.path(), "x", 5);
        std::fs::rename(&first, dir.path().join("x.json")).unwrap();
        super::super::ways_file::mark_stopped(&dir.path().join("pair-x.ways.json")).unwrap();
        assert!(load(dir.path(), Some("x")).is_err());
        assert!(load(dir.path(), None).is_err());
    }

    #[test]
    fn a_pair_name_with_an_upper_case_letter_exits_64() {
        // The words of `pod_core::names::check_named` (v0.90.0, T-2344;
        // PodUtils/podnet#800 ask 3).
        const UPPER: &str = "is not a pair name: 'U' is upper case";
        let dir = tempfile::tempdir().unwrap();
        let cases: &[(&str, Option<&str>)] = &[
            ("UPPER", Some(UPPER)),
            ("Upper", Some(UPPER)),
            ("aBc-1", Some("is not a pair name: 'B' is upper case")),
            ("box_A.1", Some("is not a pair name: 'A' is upper case")),
            ("x/y", Some("is not a pair name")),
            ("A B", Some("is not a pair name")),
            ("", Some("is not a pair name: it is empty")),
            ("-a", Some("is not a pair name")),
            (".a", Some("is not a pair name")),
            ("upper", None),
            ("a-b_c.1", None),
            ("podnet-01", None),
        ];
        for &(name, want_err) in cases {
            let res = file_of(dir.path(), name);
            match want_err {
                Some(needle) => {
                    let err = res.expect_err(&format!("{name:?} must fail"));
                    assert_eq!(
                        crate::exit::code_of(&err),
                        crate::exit::USAGE,
                        "{name:?}: {err:#}"
                    );
                    let text = format!("{err:#}");
                    assert!(
                        text.contains(needle),
                        "{name:?}: expected {needle:?} in {text:?}"
                    );
                }
                None => {
                    assert!(res.is_ok(), "{name:?} must succeed: {:?}", res.err());
                }
            }
        }
    }
}
