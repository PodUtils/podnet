//! The end of the tables of guests that did not come back (T-989).

use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::take_lock;

/// The time after the last start of a guest at which its table goes. A guest
/// that comes back later starts a new table, as a new guest does.
pub(super) const AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Remove the files of each table in `dir` that no router has open, and that
/// no router opened for [`AGE`]. `own` is the key of the table that stays.
pub(super) fn sweep(dir: &Path, own: &str) {
    let marks = std::fs::read_dir(dir).into_iter().flatten().flatten();
    for path in marks.map(|entry| entry.path()) {
        let key = path.file_stem().and_then(|key| key.to_str());
        let Some(key) = key.filter(|_| path.extension().is_some_and(|e| e == "mark")) else {
            continue;
        };
        let open = || {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).custom_flags(libc::O_NOFOLLOW);
            options.open(&path).ok()
        };
        let old = |file: &std::fs::File| {
            let time = file.metadata().and_then(|m| m.modified()).ok()?;
            Some(SystemTime::now().duration_since(time).ok()? >= AGE)
        };
        let Some(mark) = open().filter(|mark| key != own && old(mark) == Some(true)) else {
            continue;
        };
        // The lock says that no router has the table. It stays until the files
        // are gone.
        if take_lock(&mark, Duration::ZERO).is_ok() && old(&mark) == Some(true) {
            for end in ["names", "names.old", "guest", "mark"] {
                let _ = std::fs::remove_file(dir.join(format!("{key}.{end}")));
            }
        }
    }
}
