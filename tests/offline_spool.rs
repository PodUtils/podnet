//! The spool of PodUtils/podnet#499: a real process takes an entry and is
//! killed before it consumes it. The entry is still in the spool, and a
//! later `podnet offline spool take` gives its body and removes it.
//!
//! The child is this test binary, run with `--exact` on one test that does
//! nothing unless `PODNET_SPOOL_CHILD` is set.

mod test_host;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn podnet(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    cmd.args(args)
        .env("PODNET_STATE_DIR", dir.join("state"))
        .env("PODNET_RUN_DIR", dir.join("run"))
        .env_remove("RUST_LOG");
    cmd
}

fn state(dir: &Path) -> podnet::identity::Identity {
    podnet::state::make_dirs(dir).expect("a state directory");
    podnet::identity::create(dir).expect("a key")
}

#[test]
fn a_taken_entry_survives_a_kill_before_its_consume() {
    let dir = test_host::private_dir().expect("a temporary directory");
    let spool = dir.path().join("spool");
    let body = dir.path().join("body");
    std::fs::write(&body, b"the bytes of the entry\n").expect("a body");
    let key = dir.path().join("key");
    let me = state(&key);

    let add = podnet(
        dir.path(),
        &[
            "offline",
            "spool",
            "add",
            spool.to_str().expect("a path"),
            "--key",
            key.to_str().expect("a path"),
            "--sequence",
            "0",
            "--file",
            body.to_str().expect("a path"),
        ],
    )
    .output()
    .expect("spool add");
    assert_eq!(add.status.code(), Some(0), "{add:?}");
    let listed = String::from_utf8_lossy(&add.stdout);
    assert!(listed.starts_with("0 "), "{listed:?}");
    assert!(
        listed.contains(&me.public().hex()),
        "the sender is in {listed:?}"
    );

    // The child receives the entry, writes a marker, and waits to be
    // killed. It never calls consume.
    let marker = dir.path().join("received");
    let mut child = Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", "child_receives_then_waits", "--nocapture"])
        .env("PODNET_SPOOL_CHILD", spool.to_str().expect("a path"))
        .env("PODNET_SPOOL_MARKER", marker.to_str().expect("a path"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the child");

    let deadline = Instant::now() + Duration::from_secs(30);
    while !marker.exists() {
        assert!(Instant::now() < deadline, "the child never received");
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().expect("a kill");
    let waited = child.wait().expect("the wait of the child");
    assert!(
        !waited.success(),
        "the child ended without the kill: {waited:?}"
    );

    let list = podnet(
        dir.path(),
        &["offline", "spool", "list", spool.to_str().expect("a path")],
    )
    .output()
    .expect("spool list");
    assert_eq!(list.status.code(), Some(0), "{list:?}");
    let lines = String::from_utf8_lossy(&list.stdout);
    assert_eq!(lines.lines().count(), 1, "the entry is gone: {lines:?}");

    let taken = dir.path().join("taken");
    let take = podnet(
        dir.path(),
        &[
            "offline",
            "spool",
            "take",
            spool.to_str().expect("a path"),
            "--out",
            taken.to_str().expect("a path"),
        ],
    )
    .output()
    .expect("spool take");
    assert_eq!(take.status.code(), Some(0), "{take:?}");
    assert_eq!(
        std::fs::read(&taken).expect("the body"),
        b"the bytes of the entry\n"
    );

    let again = dir.path().join("again");
    let second = podnet(
        dir.path(),
        &[
            "offline",
            "spool",
            "take",
            spool.to_str().expect("a path"),
            "--out",
            again.to_str().expect("a path"),
        ],
    )
    .output()
    .expect("the second take");
    assert_eq!(
        second.status.code(),
        Some(66),
        "an empty spool exits 66: {second:?}"
    );
    assert!(!again.exists(), "the second take wrote a file");
}

/// Run by the parent with `PODNET_SPOOL_CHILD`. It receives one entry,
/// writes the marker, and waits for a signal that only the parent gives.
#[test]
fn child_receives_then_waits() {
    let Ok(spool) = std::env::var("PODNET_SPOOL_CHILD") else {
        return;
    };
    let marker: PathBuf = std::env::var("PODNET_SPOOL_MARKER")
        .expect("a marker")
        .into();
    let spool = podnet::offline::spool::Spool::open(&spool).expect("the spool");
    let entry = spool.receive().expect("a read").expect("an entry");
    assert!(!entry.body.is_empty());
    std::fs::write(&marker, b"received").expect("the marker");
    loop {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// T-613: `take --out` writes a new file. A file that exists exits 64 and
/// keeps the entry; a directory that does not exist exits 71; a new path
/// takes the entry.
#[test]
fn take_out_refuses_a_file_that_exists_and_keeps_the_entry() {
    let dir = test_host::private_dir().expect("a temp dir");
    state(&dir.path().join("state"));
    let spool = dir.path().join("spool");
    let body = dir.path().join("body.txt");
    std::fs::write(&body, "the body of T-613\n").expect("a body");
    let s = spool.to_str().expect("a path");
    let add = podnet(
        dir.path(),
        &[
            "offline",
            "spool",
            "add",
            s,
            "--file",
            body.to_str().unwrap(),
        ],
    )
    .output()
    .expect("spool add");
    assert_eq!(add.status.code(), Some(0), "{add:?}");
    let missing = dir.path().join("no-such-dir/out.txt");
    // (the --out path, the exit code)
    let cases = [(&body, 64), (&missing, 71)];
    for (out, code) in cases {
        let take = podnet(
            dir.path(),
            &[
                "offline",
                "spool",
                "take",
                s,
                "--out",
                out.to_str().unwrap(),
            ],
        )
        .output()
        .expect("spool take");
        assert_eq!(take.status.code(), Some(code), "{take:?}");
    }
    assert_eq!(
        std::fs::read_to_string(&body).unwrap(),
        "the body of T-613\n"
    );
    let fresh = dir.path().join("taken.txt");
    let take = podnet(
        dir.path(),
        &[
            "offline",
            "spool",
            "take",
            s,
            "--out",
            fresh.to_str().unwrap(),
        ],
    )
    .output()
    .expect("spool take");
    assert_eq!(take.status.code(), Some(0), "the entry stayed: {take:?}");
    assert_eq!(
        std::fs::read_to_string(&fresh).unwrap(),
        "the body of T-613\n"
    );
}

/// T-737 (GitHub #877): each command that reads a spool takes a DIR that
/// does not exist, a file in place of DIR, or a directory that it cannot
/// read as a missing input: exit 66 with one line that names DIR, and the
/// missing DIR is not made. An existing empty directory stays a spool with
/// no entry.
#[test]
fn a_spool_directory_that_cannot_be_read_is_a_missing_input() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = test_host::private_dir().expect("a temporary directory");
    state(&dir.path().join("state"));
    let missing = dir.path().join("nonexist");
    let file = dir.path().join("a-file");
    std::fs::write(&file, "not a spool\n").expect("a file");
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).expect("an empty directory");
    let closed = dir.path().join("closed");
    std::fs::create_dir(&closed).expect("a directory");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).expect("mode 000");
    // root reads a directory with mode 000: that row is for another user.
    let root = unsafe { libc::geteuid() } == 0;
    let used = dir.path().join("used");
    let used = used.to_str().expect("a path");
    // (the command with DIR in its place, the words after the command)
    type Words = fn(&str, &str) -> Vec<String>;
    let commands: [(&str, Words); 4] = [
        ("spool check", |d, _| {
            vec!["spool".into(), "check".into(), d.into()]
        }),
        ("spool list", |d, _| {
            vec!["spool".into(), "list".into(), d.into()]
        }),
        ("spool take", |d, out| {
            vec![
                "spool".into(),
                "take".into(),
                d.into(),
                "--out".into(),
                out.into(),
            ]
        }),
        ("pair accept", |d, out| {
            vec![
                "pair".into(),
                "accept".into(),
                "--spool".into(),
                d.into(),
                "--out".into(),
                out.into(),
            ]
        }),
    ];
    // (the case, DIR, the exit code, the words of the line or of stdout)
    let cases: Vec<(&str, &Path, i32, &str)> = vec![
        ("missing", &missing, 66, "the directory does not exist"),
        ("a file", &file, 66, "not a directory"),
        ("closed", &closed, 66, "cannot be read (permission denied)"),
        ("empty", &empty, -1, ""),
    ];
    for (n, (name, words)) in commands.iter().enumerate() {
        for (case, path, code, said) in &cases {
            if *case == "closed" && root {
                continue;
            }
            let out = dir.path().join(format!("out-{n}-{case}"));
            let mut args = vec!["offline".to_string()];
            args.extend(words(path.to_str().unwrap(), out.to_str().unwrap()));
            if *name == "pair accept" {
                args.extend(["--used".to_string(), used.to_string()]);
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let run = podnet(dir.path(), &args)
                .stdin(Stdio::null())
                .output()
                .expect("podnet");
            let stdout = String::from_utf8_lossy(&run.stdout);
            let stderr = String::from_utf8_lossy(&run.stderr);
            let row = format!("{name} / {case}: {:?}\n{stdout}{stderr}", run.status);
            if *case == "empty" {
                // An empty spool: check and list exit 0, take 66. pair
                // accept reads the code before the entry (no code here).
                match *name {
                    "pair accept" => {}
                    "spool check" => {
                        assert_eq!(run.status.code(), Some(0), "{row}");
                        assert!(stdout.contains("ok: no fault"), "{row}");
                    }
                    "spool list" => {
                        assert_eq!(run.status.code(), Some(0), "{row}");
                        assert!(stdout.is_empty(), "{row}");
                    }
                    _ => {
                        assert_eq!(run.status.code(), Some(66), "{row}");
                        assert!(stderr.contains("the spool is empty"), "{row}");
                    }
                }
                continue;
            }
            assert_eq!(run.status.code(), Some(*code), "{row}");
            let line = format!("the spool {}: {said}", path.display());
            assert!(stderr.contains(&line), "no line {line:?}: {row}");
            assert_eq!(stderr.trim().lines().count(), 1, "one line: {row}");
            assert!(!stdout.contains("ok: no fault"), "{row}");
            assert!(!out.exists(), "no --out file: {row}");
        }
        assert!(!missing.exists(), "{name} made the missing spool");
    }
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).expect("mode 700");
}

/// T-782 (GitHub #937): `take` says "the spool is empty" (66) only for a
/// spool with no entry. A spool whose entries do not verify (a body longer
/// than its header says, a header cut short) exits 65 and names `spool
/// check`; a good entry beside a corrupt one is taken.
#[test]
fn take_tells_a_corrupt_spool_from_an_empty_one() {
    let dir = test_host::private_dir().expect("a temporary directory");
    state(&dir.path().join("state"));
    // (the name, the fault of the one entry, the entries that verify, the code)
    type Spoil = fn(&Path);
    let longer: Spoil = |file| {
        let mut bytes = std::fs::read(file).unwrap();
        bytes.extend_from_slice(b"garbage");
        std::fs::write(file, bytes).unwrap();
    };
    let cut: Spoil = |file| {
        let bytes = std::fs::read(file).unwrap();
        std::fs::write(file, &bytes[..20]).unwrap();
    };
    let rows: &[(&str, Option<Spoil>, usize, i32)] = &[
        ("empty", None, 0, 66),
        ("longer", Some(longer), 1, 65),
        ("cut", Some(cut), 1, 65),
        ("beside", Some(longer), 2, 0),
    ];
    for (name, spoil, entries, code) in rows {
        let spool = dir.path().join(name);
        std::fs::create_dir(&spool).unwrap();
        let s = spool.to_str().unwrap();
        for n in 0..*entries {
            let add = podnet(dir.path(), &["offline", "spool", "add", s])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    use std::io::Write as _;
                    child.stdin.take().unwrap().write_all(b"x\n")?;
                    child.wait_with_output()
                })
                .expect("spool add");
            assert_eq!(add.status.code(), Some(0), "{name} {n}: {add:?}");
        }
        if let Some(spoil) = spoil {
            let mut files: Vec<_> = std::fs::read_dir(&spool)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            files.sort();
            spoil(&files[0]);
        }
        let take = podnet(dir.path(), &["offline", "spool", "take", s])
            .output()
            .expect("spool take");
        let text = String::from_utf8_lossy(&take.stderr);
        assert_eq!(take.status.code(), Some(*code), "{name}: {text}");
        match code {
            66 => assert!(text.contains("the spool is empty"), "{name}: {text}"),
            65 => {
                assert!(!text.contains("empty"), "{name}: {text}");
                assert!(text.contains("1 entry does not verify"), "{name}: {text}");
                assert!(text.contains("spool check"), "{name}: {text}");
            }
            _ => assert!(text.contains("took sequence 1"), "{name}: {text}"),
        }
    }
}

/// The fingerprint of the install in `dir`, made when there is none.
fn fingerprint(dir: &Path) -> String {
    let out = podnet(dir, &["link", "status", "--create", "--json"])
        .output()
        .expect("link status");
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).expect("a document");
    doc["identity"]["fingerprint"]
        .as_str()
        .expect("a fingerprint")
        .to_string()
}

/// A listener that runs until its drop.
struct Held(std::process::Child);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// One row of the queue: the program and its arguments, the names of its
/// variables, a part of its stdout, the bytes cut of its stdout, and its
/// outcome.
type Row<'a> = (&'a [&'a str], &'a [&'a str], &'a str, u64, &'a str);

/// The queue of jobs of T-688 (GitHub #498 SHELL-1, SHELL-2): each job is
/// submitted while no peer listens, runs one time when a peer opens a
/// stream to the link service `jobs`, and is collected by its id. An output
/// of 1 GiB stops at the limit (1 MiB) and the result keeps the count of
/// the bytes cut. A second collect of the same id exits 66 with "no such
/// job".
#[test]
fn a_queued_job_runs_at_the_next_connection_and_is_collected_by_id() {
    use std::io::{BufRead, BufReader};
    let dir = test_host::private_dir().expect("a temporary directory");
    let (server, client) = (dir.path().join("server"), dir.path().join("client"));
    let queue = dir.path().join("queue");
    let q = queue.to_str().expect("a path");
    let gib = (1u64 << 30).to_string();
    let rows: [Row; 4] = [
        (
            &["/bin/echo", "a b", "$HOME"],
            &[],
            "a b $HOME\n",
            0,
            "exited 0",
        ),
        (
            &["/usr/bin/env"],
            &["JOB_VAR"],
            "JOB_VAR=of the runner\n",
            0,
            "exited 0",
        ),
        (
            &["/usr/bin/head", "-c", &gib, "/dev/zero"],
            &[],
            "",
            (1 << 30) - (1 << 20),
            "exited 0",
        ),
        (&["/usr/bin/env"], &["HOME"], "", 0, "refused"),
    ];
    let mut ids = Vec::new();
    for (argv, env, ..) in rows {
        let mut args = vec!["offline", "job", "submit", q];
        for name in env {
            args.extend(["--env", name]);
        }
        args.push("--");
        args.extend(argv);
        let out = podnet(&client, &args).output().expect("job submit");
        assert_eq!(out.status.code(), Some(0), "{argv:?}: {out:?}");
        ids.push(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let relative = podnet(&client, &["offline", "job", "submit", q, "--", "env"])
        .output()
        .expect("job submit");
    assert_eq!(relative.status.code(), Some(64), "{relative:?}");
    let early = podnet(&client, &["offline", "job", "collect", q, &ids[0]])
        .output()
        .expect("job collect");
    assert_eq!(early.status.code(), Some(75), "a queued job: {early:?}");
    let line = String::from_utf8_lossy(&early.stderr);
    assert!(
        line.contains("collect again") && !line.contains("service refuses"),
        "{line}"
    );

    // The next connection: the runner runs each job of the queue.
    let allow = dir.path().join("allow");
    test_host::write_private(&allow, fingerprint(&client)).expect("an allow list");
    let sock = dir.path().join("l.sock");
    let service = format!("jobs=jobs:{q}");
    let mut listen = podnet(
        &server,
        &[
            "link",
            "listen",
            sock.to_str().expect("a path"),
            "--allow",
            allow.to_str().expect("a path"),
            "--json",
            "--service",
            &service,
            "--exec-env",
            "jobs=JOB_VAR",
        ],
    );
    listen
        .env("JOB_VAR", "of the runner")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut held = Held(listen.spawn().expect("link listen"));
    let mut ready = String::new();
    BufReader::new(held.0.stdout.as_mut().expect("a stdout"))
        .read_line(&mut ready)
        .expect("the ready line");
    assert!(ready.contains("jobs:"), "{ready}");
    let ran = podnet(
        &client,
        &[
            "link",
            "dial",
            sock.to_str().expect("a path"),
            "--peer",
            &fingerprint(&server),
            "--service",
            "jobs",
        ],
    )
    .stdin(Stdio::null())
    .output()
    .expect("link dial");
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    let lines = String::from_utf8_lossy(&ran.stdout);
    assert_eq!(lines.lines().count(), rows.len(), "{lines}");
    drop(held);

    for ((argv, _, stdout, cut, outcome), id) in rows.iter().zip(&ids) {
        let out = podnet(&client, &["offline", "job", "collect", q, id])
            .output()
            .expect("job collect");
        assert_eq!(out.status.code(), Some(0), "{argv:?}: {out:?}");
        let summary = String::from_utf8_lossy(&out.stderr);
        assert!(summary.contains(outcome), "{argv:?}: {summary}");
        let counted = format!("{cut} cut; stderr");
        assert!(summary.contains(&counted), "{argv:?}: {summary}");
        if *cut > 0 {
            assert_eq!(out.stdout.len(), 1 << 20, "{argv:?}: the limit");
        } else {
            let got = String::from_utf8_lossy(&out.stdout);
            assert!(got.contains(stdout), "{argv:?}: {got}");
        }
        let again = podnet(&client, &["offline", "job", "collect", q, id])
            .output()
            .expect("job collect");
        assert_eq!(again.status.code(), Some(66), "{argv:?}: {again:?}");
        let text = String::from_utf8_lossy(&again.stderr);
        assert!(text.contains("no such job"), "{text}");
    }
    let bad = podnet(&client, &["offline", "job", "collect", q, "7"])
        .output()
        .expect("job collect");
    assert_eq!(bad.status.code(), Some(64), "{bad:?}");
}
