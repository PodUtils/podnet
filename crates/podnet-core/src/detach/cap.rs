//! The limit of the log of an instance (`--log-max`).

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The log is cut at this size; the part before goes to `.log.1`.
pub const LOG_CAP: u64 = 1 << 20;
/// How often the size is read.
const LOOK: Duration = Duration::from_secs(5);

static MAX: AtomicU64 = AtomicU64::new(LOG_CAP);

/// Cut the log of this instance at `bytes`, in place of [`LOG_CAP`].
pub fn set_log_max(bytes: u64) {
    MAX.store(bytes, Ordering::Relaxed);
}

/// Copy the log to `.log.1` when it passed its limit, and cut it. The two files
/// have the limit each, and what comes between two looks.
pub(super) fn cap(path: PathBuf, file: std::fs::File) {
    let _ = std::thread::Builder::new()
        .name("detach-log".into())
        .spawn(move || loop {
            std::thread::sleep(LOOK);
            let Ok(meta) = file.metadata() else { return };
            let max = MAX.load(Ordering::Relaxed);
            if meta.len() > max {
                let mut aside = path.clone().into_os_string();
                aside.push(".1");
                let _ = std::fs::copy(&path, &aside);
                if file.set_len(0).is_ok() {
                    let words = match max {
                        LOG_CAP => "1 MiB".to_string(),
                        max => format!("{max} bytes (--log-max)"),
                    };
                    let line =
                        format!("podnet: the log passed {words}; its part before is in .log.1\n");
                    let _ = (&file).write_all(line.as_bytes());
                }
            }
        });
}
