//! The pair file: `pair-NAME.json` of the store of `pod-relay` in the
//! `relay` directory of the state directory. It holds the three tokens of a
//! pair, so it is a private file: mode 0600, a regular file of this user,
//! no symlink, in a directory that other users cannot write.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use pod_relay::cache::Cache;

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

/// Write `pair` to `dir/pair-NAME.json` with mode 0600 (the directory
/// 0700). The data goes to a new file and a rename puts it in place. A
/// directory that other users can write is refused.
pub fn save(pair: &Pair, dir: &Path) -> Result<PathBuf> {
    check_dir(dir)?;
    pod_relay::pair::store(&store(dir), &pair.name, &pair.inner)
        .map_err(|e| fault(Fault::Config, anyhow::anyhow!("{e}")))
}

/// Remove the pair file of `name` from `dir`, then its ways and its lock file. A
/// pair file with no ways would be a pair with one way.
pub fn remove(dir: &Path, name: &str) -> Result<()> {
    pod_relay::pair::remove(&store(dir), name).map_err(|e| anyhow::anyhow!("{e}"))?;
    let file = file_of(dir, name)?;
    if file.exists() {
        anyhow::bail!("{} is still there", file.display());
    }
    let _ = std::fs::remove_file(super::ways_file::beside(&file));
    let _ = std::fs::remove_file(file.with_extension("lock"));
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
            return Err(fault(
                words.missing,
                anyhow::anyhow!("no pair at {shown} ({})", words.make),
            ))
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
            None => {
                return Err(fault(
                    Fault::Unavailable,
                    anyhow::anyhow!("no pair in {} (podnet relay pair)", dir.display()),
                ))
            }
        },
    };
    let pair = read(&file_of(dir, &label)?)?;
    match pair.ways() {
        Ok(Some(ways)) if ways.is_stopped() => Err(super::ways_file::stopped_error(&label)),
        _ => Ok(pair),
    }
}

/// [`load`] of the pair `name` for its stop: also one that is marked as stopped.
pub fn load_to_stop(dir: &Path, name: &str) -> Result<Pair> {
    check_dir(dir)?;
    read(&file_of(dir, name)?)
}

/// The label of the pair of `dir` with the most time left; with `after`, one that
/// ends later and has time left. A pair that the owner stopped comes only when
/// there is no other one, and never after another pair.
fn newest(dir: &Path, after: Option<&pod_relay::pair::Pair>) -> Option<String> {
    let store = store(dir);
    let (last, _) = pod_relay::pair::newest(&store, after)?;
    let stopped = |label: &str| {
        let ways = file_of(dir, label).and_then(|file| super::ways_file::NodeWays::of(&file));
        ways.is_ok_and(|ways| ways.is_some_and(|ways| ways.is_stopped()))
    };
    if !stopped(&last) {
        return Some(last);
    }
    let floor = after.map_or(i64::MIN, |ending| {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        ending.expires_ms.max(now.as_millis() as i64)
    });
    let others = pod_relay::pair::labels(&store)
        .into_iter()
        .filter_map(|label| {
            let pair = pod_relay::pair::load(&store, &label).ok().flatten()?;
            (pair.expires_ms > floor && !stopped(&label)).then_some((pair.expires_ms, label))
        });
    let other = others.max().map(|(_, label)| label);
    other.or_else(|| after.is_none().then_some(last))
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
