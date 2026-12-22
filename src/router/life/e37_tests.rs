//! The tests of the reviews E37 and E39: a stop during the start, each
//! event at the commit point, and the faults of the directory of the ready
//! file.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::fail::{reason, Stage};
use super::ready::Identity;
use super::start::{start, Options};
use super::start_tests::{free_port, text, with_ready, Stall};
use crate::network::Network;
use crate::router::control::{registry, Connector};
use crate::router::parse;

fn no_temp_files(dir: &Path) {
    let names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(names.is_empty(), "{names:?}");
}

/// The time of the digest of the test program, twice, and 2 s more: a
/// deadline that the start meets on a slow host.
fn digest_limit() -> Duration {
    let at = Instant::now();
    let _ = Identity::of_self(0);
    at.elapsed() * 2 + Duration::from_secs(2)
}

/// A stop request while a network comes up (it never does) ends the start
/// at once with exit 0 and no line: never 75, never a wait. The undo frees
/// the published port, and no ready file and no wire stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_during_the_network_stage_exits_0_at_once() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let config = parse(&text(dir.path(), &[port])).unwrap();
    let stall: Connector = Arc::new(|_| Ok(Arc::new(Stall) as Arc<dyn Network>));
    let (tx, rx) = tokio::sync::watch::channel(false);
    let opts = Options {
        cancel: Some(rx),
        start_timeout: Some(Duration::from_secs(60)),
        ..with_ready(dir.path())
    };
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        tx.send_replace(true);
        // The sender stays until the start ends.
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let at = Instant::now();
    let Err(err) = start(&config, opts, stall).await else {
        panic!("the start passed");
    };
    assert!(at.elapsed() < Duration::from_secs(5), "{:?}", at.elapsed());
    assert_eq!((err.code, err.reason), (0, reason::STOPPED), "{err}");
    assert_eq!(err.stage, Stage::Network, "{err}");
    std::net::TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
    assert!(!dir.path().join("ready.json").exists());
    assert!(!dir.path().join("net.sock").exists());
}

#[derive(Clone, Copy, Debug)]
enum Event {
    Stop,
    Deadline,
    Task,
}

/// E39 item 1: a stop request, the deadline and a failure of a task, each
/// just before the commit point (the swap) and just after it. Before: the
/// start fails (0, 75, 69), no ready file, no `READY=1`. After: the router
/// is ready (the file and `READY=1`); a stop or a failure then ends the
/// router that runs, and its stop removes the file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_event_at_the_commit_point_has_one_outcome() {
    crate::test_host::need_loopback!();
    let limit = digest_limit();
    for event in [Event::Stop, Event::Deadline, Event::Task] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let row = format!("{event:?} after={after}");
            let config = parse(&text(dir.path(), &[free_port()])).unwrap();
            let notify_at = dir.path().join("notify.sock");
            let notify = std::os::unix::net::UnixDatagram::bind(&notify_at).unwrap();
            notify.set_nonblocking(true).unwrap();
            let (tx, rx) = tokio::sync::watch::channel(false);
            let tx = Arc::new(tx);
            // Each row must reach the commit point before the deadline on a
            // slow host (a loaded lease): 10 s more than the digest needs.
            let limit = limit + Duration::from_secs(10);
            let deadline = tokio::time::Instant::now() + limit;
            let past = deadline.into_std() + Duration::from_millis(300);
            let hook: Arc<dyn Fn(&crate::router::Router) + Send + Sync> = match event {
                Event::Stop => {
                    let tx = tx.clone();
                    Arc::new(move |_| {
                        tx.send_replace(true);
                    })
                }
                Event::Deadline => Arc::new(move |_| {
                    std::thread::sleep(past.saturating_duration_since(Instant::now()))
                }),
                Event::Task => Arc::new(|router: &crate::router::Router| {
                    router
                        .live
                        .fail("the guest unix-eth:/x: a test failure".into())
                }),
            };
            let mut opts = Options {
                cancel: Some(rx),
                start_timeout: Some(limit),
                deadline: Some(deadline),
                notify: Some(super::notify::Notify::Path(notify_at.clone())),
                ..with_ready(dir.path())
            };
            match after {
                false => opts.before_commit = Some(hook),
                true => opts.after_commit = Some(hook),
            }
            let started = start(&config, opts, registry()).await;
            let ready = dir.path().join("ready.json");
            let mut buf = [0u8; 256];
            let said_ready = notify
                .recv(&mut buf)
                .is_ok_and(|n| buf[..n].starts_with(b"READY=1"));
            if !after {
                let err = started.err().unwrap_or_else(|| panic!("{row}: started"));
                let want = match event {
                    Event::Stop => (0, reason::STOPPED),
                    Event::Deadline => (75, reason::DEADLINE),
                    Event::Task => (69, reason::REFUSED),
                };
                assert_eq!((err.code, err.reason), want, "{row}: {err}");
                assert!(!said_ready, "{row}: READY=1");
                // The writer ends later: it never renames.
                tokio::time::sleep(past.saturating_duration_since(Instant::now())).await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                assert!(!ready.exists(), "{row}: a ready file");
                no_temp_files(dir.path());
                continue;
            }
            let Ok(mut running) = started else {
                panic!("{row}: the start failed after the commit point");
            };
            assert!(ready.exists(), "{row}: no ready file");
            assert!(said_ready, "{row}: no READY=1");
            if let Event::Task = event {
                // A failure of the router that runs.
                let ended = tokio::time::timeout(
                    Duration::from_secs(5),
                    running.wait(std::future::pending()),
                )
                .await;
                assert!(matches!(ended, Ok(Err(_))), "{row}: {ended:?}");
            }
            running.stop().await;
            assert!(!ready.exists(), "{row}: the stop left the ready file");
        }
    }
}

/// The directory of the ready file: no directory, or a file in its place,
/// is a fault of the command (78); a directory that the router cannot read
/// (a permission fault) is a fault of the host (69), with the kind of the
/// error. The router starts nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_fault_of_the_ready_directory_has_its_code() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    std::fs::write(dir.path().join("plain"), "x").unwrap();
    let locked = dir.path().join("locked");
    std::fs::create_dir_all(locked.join("sub")).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    // SAFETY: geteuid() has no arguments and cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    let mut rows = vec![
        (dir.path().join("missing/ready.json"), 78, reason::INVALID),
        (dir.path().join("plain/ready.json"), 78, reason::INVALID),
    ];
    if !root {
        // The canonical path of the directory cannot be read.
        rows.push((locked.join("sub/ready.json"), 69, reason::UNWRITABLE));
        // The directory is there, but the path in it cannot be read.
        rows.push((locked.join("ready.json"), 69, reason::UNWRITABLE));
    }
    for (path, code, why) in rows {
        let opts = Options {
            ready_file: Some(path.clone()),
            ..Options::default()
        };
        let err = start(&config, opts, registry()).await.err().unwrap();
        assert_eq!(
            (err.stage, err.code, err.reason),
            (Stage::Ready, code, why),
            "{}: {err}",
            path.display()
        );
        if code == 69 {
            assert!(err.detail.contains("PermissionDenied"), "{err}");
        }
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// E42 item 1: a drop of the start after the commit point and before the
/// rename (the task of the start ends) leaves no ready file: the rename
/// ends, then the file goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drop_after_the_commit_point_leaves_no_ready_file() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    let committed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = committed.clone();
    let opts = Options {
        after_commit: Some(Arc::new(move |_: &crate::router::Router| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(1500));
        })),
        ..with_ready(dir.path())
    };
    // A box: the drop below ends the future itself.
    let mut started = Box::pin(start(&config, opts, registry()));
    let end = Instant::now() + Duration::from_secs(60);
    while !committed.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(Instant::now() < end, "no commit point");
        tokio::select! {
            _ = &mut started => panic!("the start ended before the drop"),
            () = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }
    drop(started);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!dir.path().join("ready.json").exists());
    no_temp_files(dir.path());
}

/// E42 item 5: a committer that comes back after the deadline loses, also
/// with no ready file: exit 75, no ready file, the router does not run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_committer_loses() {
    crate::test_host::need_loopback!();
    let limit = digest_limit();
    for with_file in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let config = parse(&text(dir.path(), &[free_port()])).unwrap();
        let deadline = tokio::time::Instant::now() + limit;
        let past = deadline.into_std() + Duration::from_millis(300);
        let opts = Options {
            start_timeout: Some(limit),
            deadline: Some(deadline),
            ready_file: with_file.then(|| dir.path().join("ready.json")),
            before_commit: Some(Arc::new(move |_: &crate::router::Router| {
                std::thread::sleep(past.saturating_duration_since(Instant::now()))
            })),
            ..Options::default()
        };
        let err = start(&config, opts, registry()).await.err().unwrap();
        assert_eq!(
            (err.stage, err.code, err.reason),
            (Stage::Ready, 75, reason::DEADLINE),
            "file={with_file}: {err}"
        );
        tokio::time::sleep(past.saturating_duration_since(Instant::now())).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!dir.path().join("ready.json").exists());
    }
}

/// E42 item 7: a `--start-timeout` that overflows the clock gives no
/// limit, never a panic: the start passes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_overflowing_timeout_gives_no_limit() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    let opts = Options {
        start_timeout: Some(Duration::MAX),
        ..with_ready(dir.path())
    };
    let running = start(&config, opts, registry()).await.unwrap();
    assert!(dir.path().join("ready.json").exists());
    running.stop().await;
}

/// E44 item 3: the first cause wins. A stop request abandons the start,
/// then a task fails: the start ends as stopped (exit 0), not 69.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_cause_wins() {
    crate::test_host::need_loopback!();
    let dir = tempfile::tempdir().unwrap();
    let config = parse(&text(dir.path(), &[free_port()])).unwrap();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let tx = Arc::new(tx);
    let signal = tx.clone();
    let opts = Options {
        cancel: Some(rx),
        before_commit: Some(Arc::new(move |router: &crate::router::Router| {
            signal.send_replace(true);
            // The start sees the stop and abandons first.
            std::thread::sleep(Duration::from_millis(500));
            router
                .live
                .fail("the guest unix-eth:/x: a late failure".into());
        })),
        ..with_ready(dir.path())
    };
    let err = start(&config, opts, registry()).await.err().unwrap();
    assert_eq!((err.code, err.reason), (0, reason::STOPPED), "{err}");
    assert!(!dir.path().join("ready.json").exists());
    drop(tx);
}

/// E46 item 1: a writer thread that does not start is a fault of the
/// start (69), but the first cause wins: a deadline that abandoned the
/// start first gives 75. No ready file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_writer_that_does_not_start_keeps_the_first_cause() {
    crate::test_host::need_loopback!();
    for deadline_first in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let config = parse(&text(dir.path(), &[free_port()])).unwrap();
        let hook: super::start::RouterHook = deadline_first.then(|| {
            Arc::new(|router: &crate::router::Router| {
                router.live.abandon(crate::router::live::Cause::Deadline);
            }) as Arc<dyn Fn(&crate::router::Router) + Send + Sync>
        });
        let opts = Options {
            no_writer: true,
            before_commit: hook,
            ..with_ready(dir.path())
        };
        let err = start(&config, opts, registry()).await.err().unwrap();
        let want = match deadline_first {
            false => (69, reason::UNWRITABLE),
            true => (75, reason::DEADLINE),
        };
        assert_eq!((err.code, err.reason), want, "{err}");
        assert!(!dir.path().join("ready.json").exists());
    }
}
