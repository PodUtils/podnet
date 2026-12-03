//! The tests of the run of the doctor: the time limit of `--quick` (T-651).

use super::*;
use std::sync::Condvar;

/// The latch of the parts that block: each waits until the test opens it,
/// so no thread of a part outlives the test.
static OPEN: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Block until the test opens [`OPEN`], at most 30 s.
fn block() {
    let (lock, signal) = &OPEN;
    let until = Instant::now() + Duration::from_secs(30);
    let mut open = lock.lock().unwrap_or_else(|e| e.into_inner());
    while !*open && Instant::now() < until {
        open = signal
            .wait_timeout(open, Duration::from_millis(100))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}

fn open_latch() {
    let (lock, signal) = &OPEN;
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
    signal.notify_all();
}

fn git_now() -> Git {
    Git {
        verdict: Verdict::Ok,
        version: Some("git version 2.0".into()),
        detail: "git version 2.0".into(),
    }
}

fn git_blocks() -> Git {
    block();
    git_now()
}

fn carriers_now() -> Carriers {
    Carriers(Vec::new())
}

fn carriers_block() -> Carriers {
    block();
    carriers_now()
}

fn local_now() -> Local {
    Local::default()
}

fn local_blocks() -> Local {
    block();
    local_now()
}

// T-651: a part that blocks past the end of `--quick` gets `unknown` with
// the reason of the time limit, the other parts keep their rows, and the
// run ends in time. The run is `--offline`: no packet goes out.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_part_that_blocks_past_the_end_is_unknown_and_the_run_ends_in_time() {
    let deadline = Duration::from_millis(400);
    let table: [(&str, Locals, [bool; 3]); 5] = [
        (
            "no part blocks",
            Locals {
                git: git_now,
                carriers: carriers_now,
                local: local_now,
            },
            [false, false, false],
        ),
        (
            "git blocks",
            Locals {
                git: git_blocks,
                carriers: carriers_now,
                local: local_now,
            },
            [true, false, false],
        ),
        (
            "the carriers block",
            Locals {
                git: git_now,
                carriers: carriers_block,
                local: local_now,
            },
            [false, true, false],
        ),
        (
            "the census blocks",
            Locals {
                git: git_now,
                carriers: carriers_now,
                local: local_blocks,
            },
            [false, false, true],
        ),
        (
            "each part blocks",
            Locals {
                git: git_blocks,
                carriers: carriers_block,
                local: local_blocks,
            },
            [true, true, true],
        ),
    ];
    for (name, locals, late) in table {
        let options = Options {
            samples: 1,
            timeout: Duration::from_secs(1),
            deadline: Some(deadline),
            scope: Scope::Offline,
            ..Options::default()
        };
        let begin = Instant::now();
        let report = run_with(options, Gate::new(Scope::Offline), locals).await;
        let took = begin.elapsed();
        assert!(
            took < deadline + Duration::from_millis(1_500),
            "{name}: the run took {took:?}"
        );
        assert_eq!(
            (report.git.verdict, report.git.detail == LATE),
            match late[0] {
                true => (Verdict::Unknown, true),
                false => (Verdict::Ok, false),
            },
            "{name}: {:?}",
            report.git
        );
        let carriers_late = !report.carriers.0.is_empty()
            && report
                .carriers
                .0
                .iter()
                .all(|c| c.verdict == Verdict::Unknown && c.detail == LATE);
        assert_eq!(carriers_late, late[1], "{name}: {:?}", report.carriers);
        assert_eq!(
            report.local.unknown.as_deref() == Some(LATE),
            late[2],
            "{name}: {:?}",
            report.local
        );
        if late[2] {
            assert!(report.local.line().contains(LATE), "{name}");
        }
    }
    open_latch();
}

// T-651: the run of `--quick` gets what the launch and the reserve of the
// exit leave of the 15 s; a launch past that leaves no time.
#[test]
fn the_limit_of_quick_counts_from_the_launch() {
    let table = [
        (Duration::ZERO, Duration::from_millis(14_250)),
        (Duration::from_secs(1), Duration::from_millis(13_250)),
        (Duration::from_millis(4_800), Duration::from_millis(9_450)),
        (Duration::from_secs(15), Duration::ZERO),
        (Duration::from_secs(60), Duration::ZERO),
    ];
    for (launch, want) in table {
        assert_eq!(quick_deadline(launch), want, "{launch:?}");
    }
    // Only `main` marks the launch: a caller of the library gets the guess.
    assert_eq!(since_launch(), LAUNCH_GUESS);
}

// T-651: a part that ended before the end keeps its row, also when the run
// looks at it after the end. A select with no order gave `unknown` in about
// one run of two (by hand, 2026-12-03: `udp`, `masque_udp443`, `local` and
// `carriers` late). The rows `udp` and the two lanes wait through
// `bounded` too.
#[tokio::test]
async fn a_part_that_ended_before_the_end_keeps_its_row() {
    let past = tokio::time::Instant::now();
    for _ in 0..64 {
        let done = tokio::task::spawn_blocking(git_now);
        while !done.is_finished() {
            tokio::task::yield_now().await;
        }
        let git = bounded(done, Some(past), Git::late).await;
        assert_eq!(git.verdict, Verdict::Ok, "{git:?}");
    }
}

// T-709: a loopback `http://` relay has no TLS. Its path, its leg
// `http2+relay` and the road `relay` follow TCP only, and the verdict of the
// run follows the leg. The stand-in relay is a TCP listener; the closed
// port is a socket that is bound and does not listen.
#[tokio::test]
async fn an_http_relay_gives_a_tcp_verdict_for_its_leg() {
    crate::test_host::need_loopback!();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let table = [
        (
            "a relay that listens",
            listener.local_addr().unwrap(),
            Verdict::Ok,
        ),
        (
            "a closed port",
            held.local_addr().unwrap(),
            Verdict::Refused,
        ),
    ];
    let options = Options {
        samples: 1,
        timeout: Duration::from_secs(2),
        ..Options::default()
    };
    for (name, addr, want) in table {
        let target = targets::relay_target(Some(&format!("http://{addr}"))).unwrap();
        assert_eq!(target.tls, Tls::Plain, "{name}");
        let gate = Gate::new(Scope::Full);
        let path = path(target, &options, Instant::now(), &gate).await;
        assert_eq!(path.verdict, want, "{name}: {}", path.detail);
        let udp = Egress::Refused("off".into());
        let mut report = run_with(
            Options {
                scope: Scope::Offline,
                ..Options::default()
            },
            Gate::new(Scope::Offline),
            Locals {
                git: git_now,
                carriers: carriers_now,
                local: local_now,
            },
        )
        .await;
        // Only the relay has a path here: the run judges its leg alone.
        report.legs = legs(std::slice::from_ref(&path), &udp)
            .into_iter()
            .filter(|l| l.name == "http2+relay")
            .collect();
        report.scope = Scope::Full;
        let leg = report
            .legs
            .iter()
            .find(|l| l.name == "http2+relay")
            .unwrap();
        assert_eq!(leg.verdict, want, "{name}: {}", leg.reason);
        if want == Verdict::Ok {
            assert!(
                leg.reason.contains("no TLS (http:// relay)"),
                "{}",
                leg.reason
            );
        }
        let road = report.roads().into_iter().find(|r| r.0 == "relay").unwrap();
        assert_eq!(road.1, want, "{name}: {}", road.2);
        assert_eq!(report.passed(), want == Verdict::Ok, "{name}");
    }
}
