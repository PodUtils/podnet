//! The regressions of the review of the WARP pool (E13): admission by the
//! production exit check, drain, retry and auth, side-effect free session,
//! UDP deadlines and loss, check cadence, the cap of each device, close,
//! the health log, and the precedence of the lane count.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_core::{Class, Dial, Failure, Stage};
use pod_warp::live::WAIT_FOR_NEW;
use tokio::io::AsyncWriteExt as _;
use tokio::time::Instant;

use super::pool_fake::*;
use super::*;

/// What the stand-in trace of a test says.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Trace {
    Body(&'static str),
    Error(Class),
    Hang,
}

const ON: &str = "fl=1\nip=104.28.0.9\ncolo=AMS\nwarp=on\n";
const PLUS: &str = "fl=1\nip=104.28.0.9\ncolo=AMS\nwarp=plus\n";
const OFF: &str = "fl=1\nip=104.28.0.9\ncolo=AMS\nwarp=off\n";
const NO_FIELD: &str = "fl=1\nip=104.28.0.9\ncolo=AMS\n";

/// The production exit check over a stand-in trace; `seen` keeps each
/// session that it checked, and `busy` counts the traces in progress.
struct Tracer {
    mode: Arc<Mutex<Trace>>,
    seen: Arc<Mutex<Vec<Arc<Fake>>>>,
    busy: Arc<AtomicUsize>,
}

impl Tracer {
    fn new(mode: Trace) -> Tracer {
        Tracer {
            mode: Arc::new(Mutex::new(mode)),
            seen: Arc::default(),
            busy: Arc::default(),
        }
    }

    fn verify(&self) -> Verify<Fake> {
        let (mode, seen, busy) = (self.mode.clone(), self.seen.clone(), self.busy.clone());
        exit_check(move |stack: Arc<Fake>| {
            let (mode, busy) = (*mode.lock().unwrap(), busy.clone());
            seen.lock().unwrap().push(stack);
            async move {
                busy.fetch_add(1, Ordering::SeqCst);
                let _done = Busy(busy);
                match mode {
                    Trace::Body(body) => {
                        Ok(pod_warp::exit::parse(body, Duration::from_millis(5)).unwrap())
                    }
                    Trace::Error(class) => Err(Failure::new(Stage::Tls, class, "no trace")),
                    Trace::Hang => futures::future::pending().await,
                }
            }
        })
    }

    fn set(&self, mode: Trace) {
        *self.mode.lock().unwrap() = mode;
    }
}

struct Busy(Arc<AtomicUsize>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn open_with(
    ctl: &Arc<Ctl>,
    mut settings: PoolSettings<Fake>,
    tracer: &Tracer,
) -> Result<Pool<Fake>, Failure> {
    settings.verify = Some(tracer.verify());
    let factory = ctl.clone();
    Pool::open(Fake::new(ctl, 0), settings, move |slot| {
        opener(&factory, slot)
    })
    .await
}

// E13 item 1 and E15: the production exit check admits `on` and `plus` only;
// `off`, no field, a refused trace, an error of the TLS setup, a timeout in
// the trace and no answer close the candidate, at the first admission
// (bounded tries) and at a repair. A data path that answers (or no check of
// it) does not admit a candidate with no proof of its exit.
#[tokio::test(start_paused = true)]
async fn only_a_positive_trace_admits_a_session() {
    for mode in [Trace::Body(ON), Trace::Body(PLUS)] {
        let ctl = Arc::new(Ctl::default());
        let tracer = Tracer::new(mode);
        let pool = open_with(&ctl, settings(1), &tracer)
            .await
            .expect("admitted");
        assert_eq!(pool.states(), vec![LaneState::Ready], "{mode:?}");
        let admitted = ctl.admitted.lock().unwrap().clone();
        assert_eq!(admitted, [0], "{mode:?}: the lane is admitted once (T-869)");
        pool.close("the test ends").await;
    }
    for no_check in [false, true] {
        for mode in [
            Trace::Body(OFF),
            Trace::Body(NO_FIELD),
            Trace::Error(Class::Refused),
            Trace::Error(Class::Config),
            Trace::Error(Class::Timeout),
            Trace::Error(Class::Protocol),
            Trace::Hang,
        ] {
            let ctl = Arc::new(Ctl::default());
            ctl.no_check.store(no_check, Ordering::SeqCst);
            let tracer = Tracer::new(mode);
            let start = Instant::now();
            let err = open_with(&ctl, settings(1), &tracer)
                .await
                .err()
                .expect("refused");
            assert!(
                err.chain().contains("exit check"),
                "{mode:?}: {}",
                err.chain()
            );
            let want = if mode == Trace::Hang {
                Class::Timeout
            } else {
                Class::Unavailable
            };
            assert_eq!(err.class, want, "{mode:?}");
            assert_eq!(
                ctl.opens_of(0).len() as u32,
                START_TRIES - 1,
                "{mode:?}: bounded tries"
            );
            let seen = tracer.seen.lock().unwrap().clone();
            assert_eq!(seen.len() as u32, START_TRIES);
            assert!(
                seen.iter().all(|s| s.is_closed()),
                "{mode:?}: each candidate is closed"
            );
            assert!(
                ctl.admitted.lock().unwrap().is_empty(),
                "{mode:?}: a refused candidate keeps no sample"
            );
            let most = (EXIT_LIMIT + BACKOFF_MAX) * START_TRIES;
            assert!(start.elapsed() <= most, "{mode:?}: {:?}", start.elapsed());
        }
    }
    let ctl = Arc::new(Ctl::default());
    let tracer = Tracer::new(Trace::Body(ON));
    let pool = open_with(&ctl, settings(1), &tracer).await.unwrap();
    tracer.set(Trace::Body(OFF));
    stack_of(&pool, 0).close("the edge ends the session");
    until("a refused repair", || ctl.opens_of(0).len() >= 2).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(pool.states(), vec![LaneState::Closed]);
    let err = pool.dial(&target(), soon(2)).await.err().unwrap();
    assert!(
        err.chain().contains("warp=off"),
        "the cause is given: {}",
        err.chain()
    );
    tracer.set(Trace::Body(ON));
    until("a verified repair", || pool.ready_lanes() == 1).await;
    pool.close("the test ends").await;
}

// E13 item 1 (drain): a lane that fails two checks takes no new flow, keeps
// its working stream for at most DRAIN_MAX, then closes.
#[tokio::test(start_paused = true)]
async fn a_draining_lane_keeps_its_stream_for_a_bounded_time() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.open, 1, Act::Hang);
    let busy = pool.pick(Some((1, gen_of(&pool, 1))), false).unwrap();
    let mut stream = pool.dial(&target(), soon(5)).await.unwrap();
    drop(busy);
    let lane1 = stack_of(&pool, 1);
    assert_eq!(lane1.open_flows(), 1);
    Ctl::set(&ctl.check, 1, Act::Fail(Stage::Warp, Class::Unavailable));
    until("a draining lane", || {
        pool.states()[1] == LaneState::Draining
    })
    .await;
    let drained = Instant::now();
    ctl.dials.lock().unwrap().clear();
    for _ in 0..4 {
        drop(pool.dial(&target(), soon(5)).await.unwrap());
    }
    assert!(
        ctl.dialed().iter().all(|d| d.0 == 0),
        "no new flow on lane 1"
    );
    tokio::time::sleep(DRAIN_MAX / 2).await;
    assert!(
        !lane1.is_closed(),
        "the stream keeps working while it drains"
    );
    stream.io.write_all(b"still").await.unwrap();
    until("the end of the drain", || lane1.is_closed()).await;
    assert!(
        drained.elapsed() <= DRAIN_MAX + Duration::from_secs(1),
        "{:?}",
        drained.elapsed()
    );
    pool.close("the test ends").await;
}

// E13 item 2: at one lane, a failure with a session that stays open gives
// its error at once; a dead session whose repair is revoked gives Revoked.
#[tokio::test(start_paused = true)]
async fn one_lane_fails_fast_and_keeps_the_auth_cause() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(1));
    Ctl::set(&ctl.dial, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    let start = Instant::now();
    let err = pool.dial(&target(), soon(9)).await.err().unwrap();
    assert_eq!(err.class, Class::Unavailable);
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    until("the check readmits lane 0", || pool.ready_lanes() == 1).await;
    pool.close("the test ends").await;

    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(1));
    Ctl::set(&ctl.open, 0, Act::Fail(Stage::Warp, Class::Revoked));
    Ctl::set(&ctl.dial, 0, Act::Die);
    let start = Instant::now();
    let err = pool.dial(&target(), soon(9)).await.err().unwrap();
    assert_eq!(err.class, Class::Revoked, "{}", err.chain());
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    pool.close("the test ends").await;
}

// E13 item 2 (finding 5): `session()` selects no lane, so serial short
// connections after it still take both equal lanes.
#[tokio::test(start_paused = true)]
async fn serial_sessions_and_dials_take_both_lanes() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    ctl.dials.lock().unwrap().clear();
    for _ in 0..8 {
        let dial = pool.session().await.unwrap();
        drop(dial.dial(&target(), soon(5)).await.unwrap());
    }
    let dialed = ctl.dialed();
    let on0 = dialed.iter().filter(|d| d.0 == 0).count();
    assert!((3..=5).contains(&on0), "{dialed:?}");
    assert_eq!(pending(&pool), vec![0, 0]);
    pool.close("the test ends").await;
}

// E13 item 2 (finding 9): a UDP socket that never comes is bounded: the
// retry takes the other lane in the deadline, and one lane fails in time.
#[tokio::test(start_paused = true)]
async fn a_hanging_udp_open_is_bounded() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.udp, 0, Act::Hang);
    let start = Instant::now();
    assert!(pool.datagrams().await.is_ok(), "lane 1 gives the socket");
    assert!(start.elapsed() < WAIT_FOR_NEW, "{:?}", start.elapsed());
    pool.close("the test ends").await;

    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(1));
    Ctl::set(&ctl.udp, 0, Act::Hang);
    let start = Instant::now();
    let err = pool.datagrams().await.err().unwrap();
    assert_eq!(err.class, Class::Timeout);
    assert!(start.elapsed() <= WAIT_FOR_NEW, "{:?}", start.elapsed());
    pool.close("the test ends").await;
}

// E13 item 3: with the check target down for both lanes, the checks keep
// their cadence and no lane is condemned; with the check off there is no
// check and no `Suspect` lane.
#[tokio::test(start_paused = true)]
async fn a_common_outage_keeps_the_check_cadence() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.check, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    Ctl::set(&ctl.check, 1, Act::Fail(Stage::Warp, Class::Unavailable));
    ctl.checks.store(0, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(60)).await;
    let checks = ctl.checks.load(Ordering::SeqCst);
    assert!(checks <= 12, "{checks} checks in one minute");
    assert_eq!(pool.states(), vec![LaneState::Ready, LaneState::Ready]);
    pool.close("the test ends").await;

    let ctl = Arc::new(Ctl::default());
    ctl.no_check.store(true, Ordering::SeqCst);
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.dial, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    Ctl::set(&ctl.dial, 1, Act::Fail(Stage::Warp, Class::Unavailable));
    for _ in 0..5 {
        assert!(pool.dial(&target(), soon(5)).await.is_err());
    }
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(ctl.checks.load(Ordering::SeqCst), 0);
    assert_eq!(pool.states(), vec![LaneState::Ready, LaneState::Ready]);
    pool.close("the test ends").await;
}

// E13 item 3: a receive that waits on a lost generation wakes with
// ConnectionReset; a late reply of the old session cannot enter a new
// association.
#[tokio::test(start_paused = true)]
async fn a_parked_receive_wakes_and_a_late_reply_stays_out() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.open, 0, Act::Hang);
    let old = stack_of(&pool, 0);
    let on_a = pool.datagrams().await.unwrap();
    let parked = tokio::spawn(async move { recv(&*on_a).await });
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!parked.is_finished(), "the receive waits");
    old.close("the test kills lane 0");
    let woke = tokio::time::timeout(Duration::from_secs(2), parked).await;
    let err = woke.expect("the receive wakes").unwrap().unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::ConnectionReset);
    let fresh = pool.datagrams().await.unwrap();
    old.reply(b"late");
    assert!(
        recv_now(&*fresh).is_none(),
        "the late reply of lane 0 stays out"
    );
    stack_of(&pool, 1).reply(b"new");
    assert!(matches!(recv_now(&*fresh), Some(Ok(1))));
    pool.close("the test ends").await;
}

// E13 item 4: two pools of one device share one permit of extra
// handshakes; two devices have one each.
#[tokio::test(start_paused = true)]
async fn the_pools_of_one_device_share_the_handshake_cap() {
    for (keys, most) in [(["dev-a", "dev-a"], 1), (["dev-b", "dev-c"], 2)] {
        let ctl = Arc::new(Ctl::default());
        for slot in 1..4 {
            Ctl::set(&ctl.open, slot, Act::Hang);
        }
        let pools: Vec<_> = keys
            .iter()
            .map(|key| {
                let mut settings = settings(4);
                settings.device = Some(key.to_string());
                pool_with(&ctl, settings)
            })
            .collect();
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!(ctl.most_opening.load(Ordering::SeqCst), most, "{keys:?}");
        for pool in pools {
            pool.close("the test ends").await;
        }
    }
}

// E13 item 4: a close during a repair, a backoff or an exit check returns
// with no open and no trace in progress.
#[tokio::test(start_paused = true)]
async fn a_close_waits_for_each_open_in_progress() {
    let ctl = Arc::new(Ctl::default());
    let tracer = Tracer::new(Trace::Body(ON));
    let pool = open_with(&ctl, settings(3), &tracer).await.unwrap();
    until("three ready lanes", || pool.ready_lanes() == 3).await;
    Ctl::set(&ctl.open, 0, Act::Hang);
    Ctl::set(&ctl.open, 1, Act::Fail(Stage::Warp, Class::Unavailable));
    tracer.set(Trace::Hang);
    for slot in 0..3 {
        stack_of(&pool, slot).close("the test kills the lane");
    }
    until("a repair, a backoff and a check", || {
        ctl.opening.load(Ordering::SeqCst) >= 1 && tracer.busy.load(Ordering::SeqCst) >= 1
    })
    .await;
    pool.close("the test closes").await;
    assert_eq!(ctl.opening.load(Ordering::SeqCst), 0, "no open");
    assert_eq!(tracer.busy.load(Ordering::SeqCst), 0, "no exit check");
    assert_eq!(pool.inner.opening.count(), 0);
}

// E13 item 4: the health log does not keep the pool, and it ends with it;
// a second pool of the process gets its own log.
#[tokio::test(start_paused = true)]
async fn the_health_log_ends_with_its_pool() {
    for _ in 0..2 {
        let ctl = Arc::new(Ctl::default());
        let pool = pool_with(&ctl, settings(1));
        let every = Duration::from_secs(1);
        let log = tokio::spawn(crate::warp::proxy::health_loop(pool.downgrade(), every));
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!log.is_finished(), "the log runs while the pool is open");
        let weak = pool.downgrade();
        drop(pool);
        assert!(
            weak.upgrade().is_none(),
            "the log keeps no handle on the pool"
        );
        tokio::time::timeout(Duration::from_secs(3), log)
            .await
            .unwrap()
            .unwrap();
    }
}

// E13 item 5: the precedence of the lane count: the spec, then `--lanes`,
// then the variable, then the default; a bad variable is an error only
// when it is used; Tor needs the spec.
#[test]
fn the_lane_count_has_one_precedence() {
    use OneLane::{Always, No, UnlessSet};
    for (spec, flag, env, one, want) in [
        (None, None, None, No, Ok(1)),
        (None, None, Some("4"), No, Ok(4)),
        (None, None, Some(" "), No, Ok(1)),
        (None, Some(3), Some("bad"), No, Ok(3)),
        (Some(2), Some(3), Some("bad"), No, Ok(2)),
        (Some(5), None, None, Always, Ok(5)),
        (None, Some(3), Some("4"), Always, Ok(1)),
        (None, None, None, UnlessSet, Ok(1)),
        (None, None, Some("4"), UnlessSet, Ok(4)),
        (None, Some(2), None, UnlessSet, Ok(2)),
        (None, None, Some("bad"), No, Err(())),
        (None, None, Some("17"), UnlessSet, Err(())),
        (Some(17), None, None, No, Err(())),
    ] {
        let got = resolve_lanes(spec, flag, env, one);
        let case = format!("{spec:?} {flag:?} {env:?} {one:?}: {got:?}");
        assert_eq!(got.clone().ok(), want.ok(), "{case}");
        if let (Err(why), Some("bad")) = (&got, env) {
            assert!(why.contains(LANES_VARIABLE), "{why}");
        }
    }
}

// E15: `PODNET_WARP_EXIT_CHECK` is `on` (also unset or empty) or `off`;
// another value is a `Config` failure.
#[test]
fn the_exit_check_variable_takes_on_or_off() {
    for (raw, want) in [
        (None, true),
        (Some(""), true),
        (Some("on"), true),
        (Some(" off "), false),
    ] {
        assert_eq!(exit_check_value(raw).unwrap(), want, "{raw:?}");
    }
    for raw in ["no", "0", "OFF"] {
        let err = exit_check_value(Some(raw)).unwrap_err();
        assert_eq!(err.class, Class::Config, "{raw}");
        assert!(err.chain().contains(EXIT_CHECK_VARIABLE), "{}", err.chain());
    }
}
