//! What a node that runs says to other programs, while it runs: its ready
//! document, again when it changes. The end of the pair is in it, and changes at
//! each renewal. Three places have it:
//!
//! * the hook of the command ([`on_change`]): the ready file and the lines of
//!   `relay node --json`;
//! * the record of the instance (`podnet ps --json`);
//! * the file `node-NAME.state` beside the pair file, with the count of the
//!   sessions, for `podnet relay status` on this host.
//!
//! The node looks at its own state each second. No request goes to a relay.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};

/// How often a node looks at its state.
const LOOK: Duration = Duration::from_secs(1);

/// The sessions of a node now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    /// The sessions that have a leg.
    pub sessions: usize,
    /// The ones that wait for their operator.
    pub waiting: usize,
    /// The most sessions of the node.
    pub places: usize,
    /// How long one waits, in seconds.
    pub keep_s: u64,
}

/// The sessions of a node.
pub(crate) trait Sessions: Send + Sync {
    /// The count of now.
    fn count(&self) -> Count;
    /// The operators cannot come back now: their sessions do not lose time.
    fn still(&self);
}

pub(crate) type Counts = Arc<dyn Sessions>;

/// How long the loss of one way of several holds the time of the sessions: their
/// operators go to another way, or come back to this one.
pub(crate) const ONE_WAY_LOST: Duration = Duration::from_secs(60);

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The node stands for a pair: at the start, and for each next pair.
    Ready,
    /// The end of the pair moved.
    Renewed,
    /// Another key.
    Other,
}

type Hook = Box<dyn Fn(Change, &Value) + Send + Sync>;

static HOOK: OnceLock<Hook> = OnceLock::new();

/// Give each ready document of this process and each change of it to `hook`. A
/// second hook is ignored.
pub fn on_change(hook: impl Fn(Change, &Value) + Send + Sync + 'static) {
    let _ = HOOK.set(Box::new(hook));
}

/// The file with the state of the node of the pair file `pair`.
pub fn file_beside(pair: &Path) -> Option<PathBuf> {
    let name = pair
        .file_name()?
        .to_str()?
        .strip_prefix("pair-")?
        .strip_suffix(".json")?;
    Some(pair.with_file_name(format!("node-{name}.state")))
}

/// The state of the node that runs the pair file `pair` on this host. `None`: no
/// node runs it. The file of a node that was killed says nothing.
pub fn running(pair: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(file_beside(pair)?).ok()?;
    // A node holds the lock of its pair file while it runs.
    super::life::taken(pair).then(|| serde_json::from_str(&text).ok())?
}

/// The state of one node, which goes with this value.
struct Board {
    file: Option<PathBuf>,
    shown: Option<Value>,
    count: Option<Count>,
    /// The end of the pair moved at this time, in milliseconds since the epoch.
    renewed: Option<u64>,
}

impl Drop for Board {
    fn drop(&mut self) {
        if let Some(file) = &self.file {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// `doc` with no key that changes by itself.
fn still(doc: &Value) -> Value {
    let mut doc = doc.clone();
    if let Some(keys) = doc.as_object_mut() {
        keys.remove("expires_in");
    }
    doc
}

impl Board {
    fn new(pair: Option<&Path>) -> Board {
        Board {
            file: pair.and_then(file_beside),
            shown: None,
            count: None,
            renewed: None,
        }
    }

    /// Take the document of now. What changed, and the whole document.
    fn take(&mut self, mut doc: Value, now_ms: u64) -> Option<(Change, Value)> {
        let end = |doc: &Value| doc["expires"].as_u64();
        let before = self.shown.as_ref().and_then(end);
        let moved = end(&doc) > before && before.is_some();
        if moved {
            self.renewed = Some(now_ms);
        }
        if end(&doc).is_some() {
            doc["renewed_at"] = self.renewed.into();
        }
        let change = match &self.shown {
            None => Change::Ready,
            Some(_) if moved => Change::Renewed,
            Some(shown) if still(shown) != still(&doc) => Change::Other,
            Some(_) => return None,
        };
        self.shown = Some(doc.clone());
        Some((change, doc))
    }

    /// Say `doc` where a program looks for it.
    fn say(&self, change: Change, doc: &Value) {
        // A program that reads the document can stop the node at once.
        crate::detach::arm_stop();
        if let Some(hook) = HOOK.get() {
            hook(change, doc);
        }
        if change == Change::Ready {
            crate::detach::ready(doc.clone());
        }
        crate::detach::update_record(|record| {
            let Some(ready) = record.ready.as_mut().filter(|ready| ready.is_object()) else {
                return;
            };
            for key in [
                "pair",
                "relay",
                "expires",
                "expires_in",
                "renewed_at",
                "ways",
            ] {
                if let Some(value) = doc.get(key) {
                    ready[key] = value.clone();
                }
            }
        });
    }

    /// Write the file of the state.
    fn write(&self) {
        let (Some(file), Some(shown)) = (&self.file, &self.shown) else {
            return;
        };
        let mut doc = shown.clone();
        doc["pid"] = std::process::id().into();
        doc["sessions"] = self.count.map(|count| count.sessions).into();
        doc["waiting"] = self.count.map(|count| count.waiting).into();
        doc["places"] = self.count.map(|count| count.places).into();
        doc["keep_s"] = self.count.map(|count| count.keep_s).into();
        if let Err(e) = replace(file, &format!("{doc}\n")) {
            tracing::debug!("the state of the node is not written: {e}");
        }
    }
}

/// Put `text` in the place of `file` in one step. The file is of this run alone, so
/// it does not wait for the disk.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let new = podnet_core::state::temp::beside(file);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)
        .and_then(|mut to| to.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&new, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

fn now_ms() -> u64 {
    let now = UNIX_EPOCH.elapsed().unwrap_or_default();
    now.as_millis() as u64
}

/// Show the document that `make` gives while the node of the pair file `pair`
/// stands. `cut` says whether its operators cannot come back now. It does not end. The
/// file goes when this future is dropped.
pub(crate) async fn keep(
    pair: Option<&Path>,
    make: impl Fn() -> Value,
    cut: impl Fn() -> bool,
    counts: Option<Counts>,
) {
    let mut board = Board::new(pair);
    loop {
        let changed = board.take(make(), now_ms());
        if let Some(sessions) = counts.as_ref().filter(|_| cut()) {
            sessions.still();
        }
        let count = counts.as_ref().map(|sessions| sessions.count());
        let more = count.map_or(0, |count| count.waiting);
        if more > board.count.map_or(0, |count| count.waiting) {
            let keep = count.map_or(0, |count| count.keep_s);
            tracing::info!(
                waiting = more,
                "a session lost its operator with no goodbye (the operator was killed, or its link was cut): it waits {keep} s at most (--keep), and gives its place when the node is full"
            );
        }
        let counted = count != board.count;
        board.count = count;
        if let Some((change, doc)) = &changed {
            board.say(*change, doc);
        }
        if changed.is_some() || counted {
            board.write();
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// The document of a renewal for `relay node --json`.
pub fn renewal(doc: &Value) -> Value {
    json!({
        "pair": doc["pair"],
        "expires": doc["expires"],
        "expires_in": doc["expires_in"],
        "renewed_at": doc["renewed_at"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The end of the pair makes a renewal, the time that is left makes nothing, and
    /// a host with no end has no key for it.
    #[test]
    fn a_board_says_each_change_one_time() {
        let mut board = Board::new(None);
        let doc = |end: u64, left: u64, up: bool| json!({ "pair": "a", "expires": end, "expires_in": left, "ways": [{ "up": up }] });
        for (at, (doc, want, renewed)) in [
            (doc(5, 9, true), Some(Change::Ready), None),
            (doc(5, 8, true), None, None),
            (doc(5, 7, false), Some(Change::Other), None),
            (doc(9, 7, false), Some(Change::Renewed), Some(3)),
            (doc(9, 6, false), None, Some(3)),
            (doc(9, 6, true), Some(Change::Other), Some(3)),
            (doc(12, 6, true), Some(Change::Renewed), Some(6)),
        ]
        .into_iter()
        .enumerate()
        {
            let got = board.take(doc, at as u64);
            assert_eq!(got.as_ref().map(|(change, _)| *change), want, "{at}");
            if let Some((_, doc)) = got {
                assert_eq!(doc["renewed_at"], json!(renewed), "{at}");
            }
        }
        let mut board = Board::new(None);
        let (_, doc) = board.take(json!({ "pair": "a" }), 1).unwrap();
        assert!(doc.get("renewed_at").is_none(), "{doc}");
    }

    #[test]
    fn the_state_of_a_node_is_beside_its_pair_file() {
        let file = file_beside(Path::new("/x/pair-a.json"));
        assert_eq!(file.as_deref(), Some(Path::new("/x/node-a.state")));
        assert_eq!(file_beside(Path::new("/x/a.json")), None);
    }
}
