//! The ready file (P1, E21 findings 3 and 10): whole documents of mode
//! 0600, the checks of its path, its removal, and the identity of a
//! process.

use std::os::unix::fs::PermissionsExt as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::*;

fn private(dir: &Path) {
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// A reader that reads while the router writes sees only whole documents
/// of mode 0600, with a number that never goes back. No temporary file
/// stays, and the stop removes the file.
#[test]
fn readers_see_only_whole_private_documents() {
    let dir = tempfile::tempdir().unwrap();
    private(dir.path());
    let path = dir.path().join("ready.json");
    let file = Arc::new(ReadyFile::new(&path));
    let doc =
        |seq| json!({"seq": seq, "state": "ready", "schema": 1, "pid": 1, "pad": "x".repeat(4096)});
    file.write(doc, || true).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..2)
        .map(|_| {
            let (path, done) = (path.clone(), done.clone());
            std::thread::spawn(move || {
                let mut last = 0;
                while !done.load(Ordering::SeqCst) {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let doc: Value = serde_json::from_str(&text).expect("a whole document");
                    let seq = doc["seq"].as_u64().unwrap();
                    assert!(seq >= last, "{seq} after {last}");
                    last = seq;
                    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
                    assert_eq!(mode & 0o777, 0o600);
                }
            })
        })
        .collect();
    let writers: Vec<_> = (0..2)
        .map(|_| {
            let file = file.clone();
            std::thread::spawn(move || {
                for _ in 0..100 {
                    file.write(doc, || true).unwrap();
                }
            })
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    done.store(true, Ordering::SeqCst);
    for r in readers {
        r.join().unwrap();
    }
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(names.len(), 1, "no temporary file stays");
    assert!(file.remove_if_ours());
    assert!(!path.exists());
}

/// The path before the start and at the first write: a link (its target
/// stays), a directory, a socket and a file with two names are refused
/// with 78, and each byte stays. A regular file of this user with one name
/// is replaced. A path in a directory that is not there is refused.
#[test]
fn a_bad_path_is_refused_before_the_start() {
    let dir = tempfile::tempdir().unwrap();
    private(dir.path());
    let doc = |seq| json!({"seq": seq, "state": "ready", "schema": 1, "pid": 1});
    let target = dir.path().join("target");
    std::fs::write(&target, "keep").unwrap();
    let link = dir.path().join("link.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let sock = dir.path().join("s.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let two = dir.path().join("two.json");
    std::fs::hard_link(&target, &two).unwrap();
    for bad in [&link, &sub, &sock, &two] {
        let file = ReadyFile::new(bad);
        let err = file.check().unwrap_err();
        assert_eq!((err.stage, err.code), (Stage::Ready, 78), "{bad:?}: {err}");
        let err = file.write(doc, || true).unwrap_err();
        assert_eq!(err.code, 78, "{bad:?}: {err}");
    }
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(sub.is_dir());
    let old = dir.path().join("old.json");
    std::fs::write(&old, "old").unwrap();
    let file = ReadyFile::new(&old);
    assert!(file.check().is_ok(), "a regular file of this user");
    file.write(doc, || true).unwrap();
    assert!(std::fs::read_to_string(&old).unwrap().contains("\"ready\""));
    let err = ReadyFile::new(&dir.path().join("none/r.json"))
        .check()
        .unwrap_err();
    assert_eq!(err.code, 78, "{err}");
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(names.is_empty(), "{names:?}");
}

/// A file that another process put at the path after the last write
/// stays: the next write refuses it, byte for byte, the writer writes no
/// more, and the stop leaves it. A commit that says no leaves the path as
/// it was.
#[test]
fn a_write_never_replaces_a_foreign_file() {
    let dir = tempfile::tempdir().unwrap();
    private(dir.path());
    let path = dir.path().join("ready.json");
    let file = ReadyFile::new(&path);
    let doc = |seq| json!({"seq": seq, "state": "ready", "schema": 1, "pid": 1});
    file.write(doc, || true).unwrap();
    let decoy = dir.path().join("decoy");
    std::fs::write(&decoy, "foreign").unwrap();
    std::fs::rename(&decoy, &path).unwrap();
    assert!(file.write(doc, || true).is_err());
    assert!(file.lost());
    assert!(!file.remove_if_ours(), "the stop leaves another file");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "foreign");
    std::fs::remove_file(&path).unwrap();
    let fresh = ReadyFile::new(&path);
    let err = fresh.write(doc, || false).unwrap_err();
    assert_eq!(err.reason, reason::DEADLINE);
    assert!(!path.exists(), "no rename after a no");
    assert!(!fresh.remove_if_ours(), "no file was written");
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert!(names.is_empty(), "{names:?}");
}

/// The identity of this process matches; a document with another start,
/// with the pid of a process that ended, or of a zombie (a child that ended
/// and that no one waited for) does not. An identity with a part missing
/// is not whole.
#[test]
fn the_identity_names_one_live_process() {
    let id = Identity::of_self(5);
    assert_eq!((id.pid, id.started), (std::process::id(), 5));
    let doc = id.json();
    // T-902: the check before the first bind knows each part, with no digest.
    assert_eq!(Identity::quick(5).complete(), id.complete());
    if !id.complete() {
        return; // a host with no /proc
    }
    assert!(matches(&doc));
    let mut other = doc.clone();
    other["start_ticks"] = json!(id.start_ticks.unwrap() + 1);
    assert!(!matches(&other), "the same pid, another start");
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let pid = child.id();
    let mut zombie = doc.clone();
    zombie["pid"] = json!(pid);
    zombie["start_ticks"] = json!(start_ticks(pid).unwrap());
    assert!(matches(&zombie), "a live child");
    // SAFETY: a signal to a child of this test.
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while matches(&zombie) && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!matches(&zombie), "a killed child that no one waited for");
    child.wait().unwrap();
    assert!(!matches(&zombie), "a process that ended");
    assert_eq!(
        id.exe_sha256,
        sha256_of(&std::env::current_exe().unwrap()),
        "the digest of the program"
    );
    let mut part = id.clone();
    part.exe_sha256 = None;
    assert!(!part.complete());
    assert!(!Identity::default().complete());
}

/// The document holds the keys of the list only.
#[test]
fn the_document_holds_only_its_keys() {
    let status = json!({
        "guests": [{"name": "vm", "wire": "unix-eth:/r/net.sock", "peer": "none",
                    "peer_changes": 0, "last_peer_change": null,
                    "publish": ["127.0.0.1:2022=192.168.127.2:22"],
                    "publish_listeners": [{"proto": "tcp", "listen": "127.0.0.1:2022", "bound": true}],
                    "policy": {"allow_domains": ["secret.example"]}}],
        "networks": [{"name": "w", "kind": "warp", "up": true, "health": "up", "spec": "warp:token=x"}],
        "doors": [],
    });
    let ctx = Context {
        state_dirs: vec![PathBuf::from("/s")],
        ..Context::default()
    };
    let doc = document(&status, &Identity::default(), &ctx, 3);
    let text = doc.to_string();
    assert!(
        !text.contains("secret.example") && !text.contains("token"),
        "{text}"
    );
    assert_eq!(doc["seq"], 3);
    assert_eq!(doc["state_dir"], "/s");
    assert_eq!(doc["guests"][0]["publish_listeners"][0]["bound"], true);
    assert_eq!(doc["networks"][0]["kind"], "warp");
}
