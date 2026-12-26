//! Whether an instance runs another program than this one (T-987): after an
//! update of the file, `--detach --replace` with the same arguments starts the
//! new program.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use crate::instances::Record;

/// The other program that the instance of `record` runs, in words, or `None`
/// for this program. The version is in the ready document. Two builds of one
/// version differ in the bytes of their files. What cannot be read is no
/// difference.
pub(super) fn other(record: &Record) -> Option<String> {
    let version = record.ready.as_ref().map(|doc| doc["podnet"].as_str());
    if let Some(version) = version {
        if version != Some(crate::build::version()) {
            return Some(format!("podnet {}", version.unwrap_or("of an old version")));
        }
    }
    let theirs = format!("/proc/{}/exe", record.pid);
    (record.pid != 0 && differ(Path::new(&theirs), Path::new("/proc/self/exe")) == Some(true))
        .then(|| format!("another build of podnet {}", crate::build::version()))
}

/// Whether two files have other bytes; `None` when one cannot be read.
fn differ(a: &Path, b: &Path) -> Option<bool> {
    let (mut a, mut b) = (File::open(a).ok()?, File::open(b).ok()?);
    let (one, two) = (a.metadata().ok()?, b.metadata().ok()?);
    if (one.dev(), one.ino()) == (two.dev(), two.ino()) {
        return Some(false);
    }
    if one.len() != two.len() {
        return Some(true);
    }
    let (mut left, mut right) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let n = a.read(&mut left).ok()?;
        if n == 0 {
            return Some(false);
        }
        b.read_exact(&mut right[..n]).ok()?;
        if left[..n] != right[..n] {
            return Some(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_files_differ_by_their_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let long = vec![7u8; 200_000];
        let mut last = long.clone();
        last[199_999] = 8;
        let (a, b) = (file("a", &long), file("b", &long));
        assert_eq!(differ(&a, &a), Some(false));
        assert_eq!(differ(&a, &b), Some(false));
        assert_eq!(differ(&a, &file("c", &last)), Some(true));
        assert_eq!(differ(&a, &file("d", b"x")), Some(true));
        assert_eq!(differ(&a, &dir.path().join("none")), None);
    }

    #[test]
    fn a_record_of_this_program_is_no_other_one() {
        let mut record = Record {
            pid: std::process::id(),
            ..Record::default()
        };
        assert_eq!(other(&record), None);
        record.ready = Some(serde_json::json!({"podnet": crate::build::version()}));
        assert_eq!(other(&record), None);
        record.ready = Some(serde_json::json!({"podnet": "0.0.1 (old)"}));
        assert_eq!(other(&record).as_deref(), Some("podnet 0.0.1 (old)"));
        record.ready = Some(serde_json::json!({"url": null}));
        assert_eq!(other(&record).as_deref(), Some("podnet of an old version"));
    }
}
