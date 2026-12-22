//! The data path of each WARP session goes to the host and the egress of
//! its own relay stream (T-869): streams that open together, a stream that
//! lost its race, a session with no note, and a session that stalls. The
//! egress of a note is the one that `pod-relay` proved at the open
//! (`pod-relay` tests/forward_plain.rs); the session reads the note of its
//! own stream (`pod-warp` tests/first_answer.rs). The events of a session
//! and the order of their file work (`ws_relay::sample`,
//! `ws_relay::writer`): a test reads the file after a flush of the writer.
//! A test that needs the order of the queue holds the writer of its own
//! lane until it starts it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use pod_relay::cache::Cache;
use pod_relay::rank_path::{pair, PathNote, PATH_SAMPLES};

use super::*;
use crate::ws_relay::sample::{hold_registry, register, stop_on, PROVEN};
use crate::ws_relay::writer::{self, Fault, Lane, Msg, FAILED_MOST, MOST};

/// Two proxies of the caller: one egress each.
const E1: &str = "1111111111111111";
const E2: &str = "2222222222222222";

fn stream() -> BoxedIo {
    Box::new(tokio::io::duplex(64).0)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn cache(tag: &str) -> (Cache, tempfile::TempDir) {
    let dir = tempfile::Builder::new().prefix(tag).tempdir().unwrap();
    (Cache::in_dirs(vec![dir.path().to_path_buf()]), dir)
}

fn note(cache: &Cache, host: &str, egress: &str) -> Option<PathNote> {
    PathNote::of_open(cache, host, Some(egress))
}

/// The data paths of the cache, by pair, in ms (held and counted).
fn paths(cache: &Cache) -> BTreeMap<String, Vec<f64>> {
    let rank = pod_relay::rank::load(cache).unwrap_or_default();
    rank.paths
        .iter()
        .map(|(k, s)| (k.clone(), s.iter().map(|s| s.ms).collect()))
        .collect()
}

/// What a reader counts for `host`: the next run orders its hosts by it.
fn counted(cache: &Cache, host: &str) -> Option<f64> {
    let rank = pod_relay::rank::load(cache)?;
    pod_relay::rank_path::median(&rank.paths, host, E1, now_ms())
}

/// The cache of `dir`, as the next process reads it.
fn next(dir: &tempfile::TempDir) -> Cache {
    Cache::in_dirs(vec![dir.path().to_path_buf()])
}

/// Wait until `lane` ran each message before; the failed withdrawals.
fn settle(lane: &Lane) -> usize {
    lane.flush(Instant::now() + Duration::from_secs(10))
        .expect("the writer answers")
}

/// The writer of the process.
fn process() -> &'static Arc<Lane> {
    writer::lane().expect("the writer starts")
}

/// The session that reads `io` takes its cell.
fn session_of(io: &BoxedIo) -> Option<Arc<Cell>> {
    cell_of(note_of(io).as_ref())
}

/// The first answer of the session of `cell` took `ms`; the pool admits it.
fn admitted(cell: &Cell, ms: u64) {
    cell.observe(Duration::from_millis(ms), now_ms());
    cell.admitted();
}

/// A session on `lane` with its first answer `ago` (20 ms), registered for
/// the stop: its cell and the monotonic time of the first answer.
fn session_on(lane: &Arc<Lane>, cache: &Cache, host: &str, ago: Duration) -> (Arc<Cell>, Instant) {
    let cell = Arc::new(Cell::on(note(cache, host, E1).unwrap(), Some(lane.clone())));
    register(&cell);
    let at = Instant::now().checked_sub(ago).unwrap();
    cell.observe_at(
        Duration::from_millis(20),
        now_ms() - ago.as_millis() as i64,
        at,
    );
    (cell, at)
}

/// The stop of the cells of `lane`, as the process stops.
fn stop(lane: &Arc<Lane>, budget: Duration) -> bool {
    stop_on(lane, Instant::now() + budget, |c| c.is_on(lane))
}

/// A lane whose writer has not started: messages wait in their order.
fn held_lane() -> (Arc<Lane>, std::sync::mpsc::Receiver<Msg>) {
    Lane::new(MOST)
}

/// A lane with its writer.
fn started_lane(failed_most: usize) -> Arc<Lane> {
    let (lane, rx) = Lane::new(MOST);
    assert!(lane.spawn(rx, failed_most));
    lane
}

/// Make the directory `dir` read-only, run `f` with whether it is
/// read-only in fact (not for root), and make it writable again. Whether
/// it was read-only.
fn read_only(dir: &std::path::Path, f: impl FnOnce(bool)) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let read_only = std::fs::write(dir.join("probe"), b"").is_err();
    f(read_only);
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    read_only
}

/// Lane A opens through one egress, then lane B through another, and a
/// stream of A that lost its race ends. B's session starts first, then A's,
/// and the pool admits A before B. Each pair of a host and the egress of its
/// own stream gets the time of its own session, once; the loser and a
/// stream that lingers with no session get nothing.
#[test]
fn interleaved_lanes_credit_the_winning_stream() {
    let (cache, _dir) = cache("observe-lanes");
    let a = hold(stream(), note(&cache, "a.relay.test", E1));
    let lost = hold(stream(), note(&cache, "lost.relay.test", E1));
    let b = hold(stream(), note(&cache, "b.relay.test", E2));
    let lingers = hold(stream(), note(&cache, "lingers.relay.test", E2));
    drop(lost);
    let b_session = session_of(&b).expect("B's session reads B's stream");
    let a_session = session_of(&a).expect("A's session reads A's stream");
    assert!(session_of(&a).is_none(), "a stream gives its note once");
    assert!(
        session_of(&stream()).is_none(),
        "a stream of another dial has none"
    );
    admitted(&a_session, 180);
    admitted(&b_session, 25);
    admitted(&a_session, 1);
    settle(process());
    let want: BTreeMap<String, Vec<f64>> = [
        (pair("a.relay.test", E1), vec![180.0]),
        (pair("b.relay.test", E2), vec![25.0]),
    ]
    .into();
    assert_eq!(paths(&cache), want, "a second credit keeps the first");
    drop((a, b, lingers));
}

/// No sample: a stream with no note (no proxy, an egress that changed in
/// the open), a session condemned before its admission, a session that the
/// pool did not admit, and an admitted session with no time of its first
/// answer.
#[test]
fn first_response_timing_needs_its_own_relay_stream() {
    let (cache, _dir) = cache("observe-timing");
    let direct = hold(
        stream(),
        PathNote::of_open(&cache, "a.relay.test", Some("direct")),
    );
    assert!(session_of(&direct).is_none(), "no proxy");
    let unproved = hold(stream(), PathNote::of_open(&cache, "a.relay.test", None));
    assert!(
        session_of(&unproved).is_none(),
        "an egress that the open did not prove"
    );
    let early = hold(stream(), note(&cache, "a.relay.test", E1));
    let session = session_of(&early).unwrap();
    session.condemn();
    admitted(&session, 25);
    let seen = hold(stream(), note(&cache, "b.relay.test", E1));
    session_of(&seen)
        .unwrap()
        .observe(Duration::from_millis(25), now_ms());
    let unseen = hold(stream(), note(&cache, "c.relay.test", E1));
    session_of(&unseen).unwrap().admitted();
    settle(process());
    assert!(paths(&cache).is_empty(), "no sample");
}

/// Sessions A and B of one host and egress, and C of another host: A
/// stalls after its first answer, B and C stay healthy. Only A's sample
/// goes; a second confirmed failure does nothing.
#[test]
fn stall_withdraws_only_its_session() {
    let (cache, _dir) = cache("observe-stall");
    let open = |host: &str| hold(stream(), note(&cache, host, E1));
    let (a, b, c) = (
        open("near.relay.test"),
        open("near.relay.test"),
        open("idle.relay.test"),
    );
    let (sa, sb, sc) = (
        session_of(&a).unwrap(),
        session_of(&b).unwrap(),
        session_of(&c).unwrap(),
    );
    admitted(&sa, 15);
    admitted(&sb, 20);
    admitted(&sc, 30);
    settle(process());
    assert_eq!(paths(&cache).len(), 2);
    sa.condemn();
    sa.condemn();
    settle(process());
    let want: BTreeMap<String, Vec<f64>> = [
        (pair("near.relay.test", E1), vec![20.0]),
        (pair("idle.relay.test", E1), vec![30.0]),
    ]
    .into();
    assert_eq!(paths(&cache), want);
    drop((a, b, c));
}

/// A session that ends with no failure confirms its sample. A failed one
/// never does: its sample is gone, or, when its withdrawal could not be
/// written (a read-only cache), held, and no reader counts it.
#[test]
fn only_a_session_that_ends_well_counts() {
    let (cache, dir) = cache("observe-ends");
    let healthy = hold(stream(), note(&cache, "healthy.relay.test", E1));
    let cell = session_of(&healthy).unwrap();
    admitted(&cell, 20);
    settle(process());
    assert_eq!(
        counted(&cache, "healthy.relay.test"),
        None,
        "held while the session lives"
    );
    drop((healthy, cell));
    settle(process());
    assert_eq!(
        counted(&cache, "healthy.relay.test"),
        Some(20.0),
        "confirmed at its end"
    );
    let failed = hold(stream(), note(&cache, "failed.relay.test", E1));
    let cell = session_of(&failed).unwrap();
    admitted(&cell, 15);
    settle(process());
    read_only(dir.path(), |_| {
        cell.condemn();
        settle(process());
    });
    assert_eq!(
        counted(&next(&dir), "failed.relay.test"),
        None,
        "a failed session counts for no reader"
    );
    assert_eq!(counted(&next(&dir), "healthy.relay.test"), Some(20.0));
    drop((failed, cell));
    settle(process());
    assert_eq!(counted(&next(&dir), "failed.relay.test"), None);
}

/// A session that runs for hours with no reconnect: a check that passes
/// before [`PROVEN`] (monotonic time) keeps its sample held; the first
/// check from [`PROVEN`] after its first answer confirms it, while the
/// session still runs. A later confirmed failure takes the confirmed
/// sample back, on disk, and no check confirms it after that.
#[test]
fn a_long_lived_healthy_session_confirms_without_a_reconnect() {
    let (cache, dir) = cache("observe-proven");
    let lane = started_lane(FAILED_MOST);
    let (cell, at) = session_on(&lane, &cache, "long.relay.test", Duration::from_secs(120));
    cell.admitted();
    cell.passed_at(at + Duration::from_secs(30));
    settle(&lane);
    assert_eq!(counted(&cache, "long.relay.test"), None, "too early");
    cell.missed();
    cell.passed_at(at + PROVEN - Duration::from_millis(1));
    settle(&lane);
    assert_eq!(counted(&cache, "long.relay.test"), None, "still too early");
    cell.passed_at(at + PROVEN);
    settle(&lane);
    assert_eq!(
        counted(&cache, "long.relay.test"),
        Some(20.0),
        "proven, the session still runs"
    );
    cell.condemn();
    cell.passed_at(at + Duration::from_secs(150));
    settle(&lane);
    assert_eq!(
        counted(&next(&dir), "long.relay.test"),
        None,
        "gone on disk"
    );
    assert!(paths(&next(&dir)).is_empty());
}

/// The writer runs the events of a session in their order and reads the
/// flags when it runs each: a pass then a miss ends unhealthy (the queued
/// confirm does nothing), and a miss before the queued credit holds (the
/// stop does not confirm).
#[test]
fn a_pass_then_a_miss_ends_unhealthy() {
    let (cache, _dir) = cache("observe-order");
    let (lane, rx) = held_lane();
    let (cell, at) = session_on(&lane, &cache, "order.relay.test", Duration::from_secs(120));
    cell.admitted();
    cell.passed_at(at + PROVEN);
    cell.missed();
    let (early, _) = session_on(&lane, &cache, "miss.relay.test", Duration::ZERO);
    early.admitted();
    early.missed();
    assert!(lane.spawn(rx, FAILED_MOST));
    settle(&lane);
    assert_eq!(paths(&cache).len(), 2, "both held");
    assert_eq!(
        counted(&cache, "order.relay.test"),
        None,
        "a pass then a miss"
    );
    assert!(!cell.counted());
    assert!(stop(&lane, Duration::from_secs(5)));
    assert_eq!(
        counted(&cache, "order.relay.test"),
        None,
        "not healthy at the stop"
    );
    assert_eq!(
        counted(&cache, "miss.relay.test"),
        None,
        "the miss before the credit holds"
    );
}

/// A session proven and then condemned, while the writer waits: the queued
/// confirm finds it condemned, the stop sends no confirm, and the
/// withdrawal runs after the credit.
#[test]
fn condemned_then_stop_does_not_confirm() {
    let (cache, _dir) = cache("observe-condemned");
    let (lane, rx) = held_lane();
    let (cell, at) = session_on(
        &lane,
        &cache,
        "condemned.relay.test",
        Duration::from_secs(120),
    );
    cell.admitted();
    cell.passed_at(at + PROVEN);
    cell.condemn();
    assert!(lane.spawn(rx, FAILED_MOST));
    assert!(stop(&lane, Duration::from_secs(5)));
    assert!(!cell.counted(), "never confirmed");
    assert!(paths(&cache).is_empty(), "taken back");
}

/// A withdrawal that failed (a read-only cache) stays with the writer and
/// is never dropped before it expires: with the list full, the writer
/// credits nothing new, and the next flush, with the cache writable again,
/// takes the confirmed sample back.
#[test]
fn a_failed_withdrawal_is_retried_at_flush_and_kept() {
    let (other, other_dir) = cache("observe-pending-b");
    let (cache, dir) = cache("observe-pending");
    let lane = started_lane(1);
    let (a, at) = session_on(&lane, &cache, "a.relay.test", Duration::from_secs(120));
    a.admitted();
    a.passed_at(at + PROVEN);
    settle(&lane);
    assert_eq!(counted(&cache, "a.relay.test"), Some(20.0));
    let (b, _) = session_on(&lane, &other, "b.relay.test", Duration::ZERO);
    let mut failed = 0;
    let effective = read_only(dir.path(), |effective| {
        a.condemn();
        failed = settle(&lane);
        if effective {
            assert!(
                !stop(&lane, Duration::from_secs(5)),
                "a failed withdrawal: the stop is no success"
            );
        }
        b.admitted();
        settle(&lane);
    });
    if effective {
        assert_eq!(failed, 1, "the withdrawal failed");
        assert_eq!(
            counted(&next(&dir), "a.relay.test"),
            Some(20.0),
            "the confirmed sample stays until the retry"
        );
        assert!(
            paths(&next(&other_dir)).is_empty(),
            "a full list: no new credit, and no receipt dropped"
        );
    }
    drop(a);
    assert_eq!(settle(&lane), 0, "the flush tried it again");
    assert_eq!(counted(&next(&dir), "a.relay.test"), None);
    let (c, _) = session_on(&lane, &other, "c.relay.test", Duration::ZERO);
    c.admitted();
    settle(&lane);
    assert!(
        paths(&next(&other_dir)).contains_key(&pair("c.relay.test", E1)),
        "credits again"
    );
}

/// A writer with no place for a new session: the new session gives no
/// sample, and a withdrawal of a session with a place is never lost.
#[test]
fn a_full_queue_never_loses_a_withdrawal() {
    let (cache, _dir) = cache("observe-full");
    let (lane, rx) = Lane::new(2);
    let (a, _) = session_on(&lane, &cache, "a.relay.test", Duration::ZERO);
    let (b, _) = session_on(&lane, &cache, "b.relay.test", Duration::ZERO);
    let (c, _) = session_on(&lane, &cache, "c.relay.test", Duration::ZERO);
    a.admitted();
    b.admitted();
    c.admitted();
    a.condemn();
    assert!(lane.spawn(rx, FAILED_MOST));
    settle(&lane);
    let want: BTreeMap<String, Vec<f64>> = [(pair("b.relay.test", E1), vec![20.0])].into();
    assert_eq!(
        paths(&cache),
        want,
        "C's credit dropped, A's sample taken back"
    );
}

/// The stop ends at its deadline while the store is stuck (another process
/// holds its lock), and while another holder keeps the list of the live
/// cells. With no work, it does not wait.
#[test]
fn the_stop_is_bounded() {
    let (cache, dir) = cache("observe-stuck");
    let lane = started_lane(FAILED_MOST);
    let started = Instant::now();
    assert!(stop(&lane, Duration::from_secs(1)), "no work");
    assert!(started.elapsed() < Duration::from_millis(200), "no wait");
    let (cell, _) = session_on(&lane, &cache, "stuck.relay.test", Duration::ZERO);
    cell.admitted();
    settle(&lane);
    // The confirm of the stop waits for the lock of the store.
    let lock = dir.path().join(pod_relay::rank_store::LOCK);
    let held = pod_core::lock::FileLock::try_lock(&lock, pod_core::lock::Mode::Exclusive)
        .unwrap()
        .unwrap();
    let started = Instant::now();
    assert!(!stop(&lane, Duration::from_millis(300)), "a stuck store");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    drop(held);
    let registry = hold_registry();
    let started = Instant::now();
    assert!(!stop(&lane, Duration::from_millis(200)), "a busy registry");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    drop(registry);
}

/// A step that panics does not stop the writer: the next message runs.
#[test]
fn a_panicking_step_does_not_stop_the_writer() {
    let (cache, _dir) = cache("observe-panic");
    let lane = started_lane(FAILED_MOST);
    assert!(lane.send(Msg::Panic(Fault::Now)));
    let (cell, _) = session_on(&lane, &cache, "after.relay.test", Duration::ZERO);
    cell.admitted();
    settle(&lane);
    assert_eq!(paths(&cache).len(), 1, "the writer runs after the panic");
}

/// An orderly stop confirms each healthy session; a kill (no stop, no
/// drop) leaves the sample held for the next process.
#[test]
fn an_orderly_stop_confirms_a_healthy_session_and_a_kill_does_not() {
    let (cache, dir) = cache("observe-stop");
    let lane = started_lane(FAILED_MOST);
    let (healthy, _) = session_on(&lane, &cache, "healthy.relay.test", Duration::ZERO);
    healthy.admitted();
    assert!(stop(&lane, Duration::from_secs(5)));
    assert_eq!(
        counted(&cache, "healthy.relay.test"),
        Some(20.0),
        "an orderly stop"
    );
    let (killed, _) = session_on(&lane, &cache, "killed.relay.test", Duration::ZERO);
    killed.admitted();
    settle(&lane);
    // A kill runs no stop and no drop.
    std::mem::forget(killed);
    assert_eq!(
        counted(&next(&dir), "killed.relay.test"),
        None,
        "a kill leaves it held"
    );
    assert_eq!(paths(&next(&dir)).len(), 2);
}

/// A sample that left the file of its home in another way is withdrawn:
/// newer samples pushed it out, or a forget removed the file. No reader
/// counts it, and the list of the failed withdrawals stays empty.
#[test]
fn a_sample_out_of_its_file_is_withdrawn() {
    let (cache, _dir) = cache("observe-out");
    let lane = started_lane(FAILED_MOST);
    let (old, _) = session_on(&lane, &cache, "out.relay.test", Duration::from_secs(120));
    old.admitted();
    let newer: Vec<Arc<Cell>> = (0..PATH_SAMPLES)
        .map(|_| {
            let (cell, _) = session_on(&lane, &cache, "out.relay.test", Duration::ZERO);
            cell.admitted();
            cell
        })
        .collect();
    assert_eq!(settle(&lane), 0);
    assert_eq!(
        paths(&cache)[&pair("out.relay.test", E1)].len(),
        PATH_SAMPLES,
        "the newer samples pushed the old one out"
    );
    old.condemn();
    assert_eq!(settle(&lane), 0, "withdrawn: not a failure");
    let (forgot, _) = session_on(&lane, &cache, "forgot.relay.test", Duration::ZERO);
    forgot.admitted();
    settle(&lane);
    pod_relay::rank::forget(&cache).unwrap();
    forgot.condemn();
    assert_eq!(settle(&lane), 0, "the file is gone: not a failure");
    drop(newer);
}

/// A writer that stalls holds bounded work: callers of a flush share one
/// message, a session with no place sends nothing (no credit, no end), and
/// at most the bound of confirms waits. Then the writer runs it all, and a
/// session that ends gives its place to a new one.
#[test]
fn a_stalled_writer_holds_bounded_work() {
    let (cache, _dir) = cache("observe-bounded");
    let (lane, rx) = Lane::new(2);
    for _ in 0..100 {
        assert_eq!(lane.flush(Instant::now() + Duration::from_millis(1)), None);
    }
    assert_eq!(lane.queued(), 1, "one flush message");
    let (a, at) = session_on(&lane, &cache, "a.relay.test", Duration::from_secs(120));
    let (b, _) = session_on(&lane, &cache, "b.relay.test", Duration::ZERO);
    let (c, _) = session_on(&lane, &cache, "c.relay.test", Duration::ZERO);
    a.admitted();
    b.admitted();
    c.admitted();
    for _ in 0..10 {
        a.passed_at(at + PROVEN);
    }
    drop(c);
    assert_eq!(
        lane.queued(),
        1 + 2 + 2,
        "a flush, two credits, two confirms"
    );
    assert!(lane.spawn(rx, FAILED_MOST));
    assert_eq!(settle(&lane), 0);
    assert_eq!(counted(&cache, "a.relay.test"), Some(20.0));
    assert_eq!(paths(&cache).len(), 2, "no sample of C");
    drop(b);
    settle(&lane);
    let (d, _) = session_on(&lane, &cache, "d.relay.test", Duration::ZERO);
    d.admitted();
    settle(&lane);
    assert!(
        paths(&cache).contains_key(&pair("d.relay.test", E1)),
        "B's place"
    );
}

/// A panic in the file work of a withdrawal keeps the receipt: the end of
/// the session puts it in the list, and the flush takes the sample back. A
/// panic in the retry before a message does not take that message.
#[test]
fn a_panic_keeps_the_receipt_and_the_message() {
    let (cache, dir) = cache("observe-panic-io");
    let lane = started_lane(FAILED_MOST);
    let (a, at) = session_on(&lane, &cache, "a.relay.test", Duration::from_secs(120));
    a.admitted();
    a.passed_at(at + PROVEN);
    settle(&lane);
    assert_eq!(counted(&cache, "a.relay.test"), Some(20.0));
    assert!(lane.send(Msg::Panic(Fault::NextIo)));
    a.condemn();
    settle(&lane);
    assert_eq!(
        counted(&cache, "a.relay.test"),
        Some(20.0),
        "the withdrawal panicked"
    );
    drop(a);
    assert_eq!(
        settle(&lane),
        0,
        "the receipt was kept, and the flush took it back"
    );
    assert_eq!(counted(&next(&dir), "a.relay.test"), None);
    assert!(lane.send(Msg::Panic(Fault::NextRetry)));
    let (b, _) = session_on(&lane, &cache, "b.relay.test", Duration::ZERO);
    b.admitted();
    settle(&lane);
    assert!(
        paths(&cache).contains_key(&pair("b.relay.test", E1)),
        "the credit ran"
    );
}
