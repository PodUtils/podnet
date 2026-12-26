//! The tests of the WARP pool with stand-in lanes and paused time (E9 §2).

use crate::network::Session;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use pod_core::{Class, Dial, Stage};
use tokio::time::Instant;

use super::pool_fake::*;
use super::*;

#[test]
fn parse_lanes_checks_bounds() {
    assert_eq!(parse_lanes("1").unwrap(), 1);
    assert_eq!(parse_lanes(" 4 ").unwrap(), 4);
    assert_eq!(parse_lanes("16").unwrap(), 16);
    for bad in ["", "0", "17", "-1", "abc", "2.5"] {
        assert!(parse_lanes(bad).is_err(), "{bad}");
    }
    assert_eq!(DEFAULT_LANES, 1);
}

// E9 §2 test 1: equal loads spread, a cancel releases the reservation, and
// a lane with no RTT sample takes flows.
#[tokio::test(start_paused = true)]
async fn picks_spread_a_cancel_releases_and_unknown_rtt_is_neutral() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    let (a, b) = (
        pool.pick(None, false).unwrap(),
        pool.pick(None, false).unwrap(),
    );
    assert_ne!(
        a.lane.slot, b.lane.slot,
        "two picks at the same time take two lanes"
    );
    assert_eq!(pending(&pool), vec![1, 1]);
    drop((a, b));
    assert_eq!(pending(&pool), vec![0, 0]);

    Ctl::set(&ctl.dial, 0, Act::Hang);
    Ctl::set(&ctl.dial, 1, Act::Hang);
    let far = target();
    let dial = pool.dial(&far, Instant::now() + Duration::from_secs(9));
    let cut = tokio::time::timeout(Duration::from_millis(5), dial).await;
    assert!(cut.is_err(), "the dial hangs");
    assert_eq!(
        pending(&pool),
        vec![0, 0],
        "the cancel released the reservation"
    );

    pool.inner.slots[0].record().rtt_us = Some(4_000);
    pool.inner.slots[1].record().rtt_us = None;
    let mut seen = [0usize; 2];
    for _ in 0..10 {
        seen[pool.pick(None, false).unwrap().lane.slot] += 1;
    }
    assert!(seen[0] > 0 && seen[1] > 0, "{seen:?}");
    pool.close("the test ends").await;
}

// E9 §2 test 2: a failed check of lane A with a passing sibling makes A
// `Suspect`; a second miss closes it and a new generation comes. An origin
// refusal leaves both lanes ready, with no retry.
#[tokio::test(start_paused = true)]
async fn a_failed_lane_check_makes_only_that_lane_suspect() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    let first = gen_of(&pool, 1);
    Ctl::set(&ctl.check, 1, Act::Fail(Stage::Warp, Class::Unavailable));
    let lane = pool.inner.slots[1].record().stack.clone().unwrap();
    until("a suspect lane", || pool.states()[1] == LaneState::Suspect).await;
    // Its session is open: a network with only this lane is not down.
    pool.inner.slots[0].record().state = LaneState::Starting;
    assert_eq!(pool.session_state(), Session::Open);
    // With no open session, the first failure of a new one shows.
    pool.inner.slots[1].record().state = LaneState::Draining;
    assert_eq!(pool.session_state(), Session::Reopening);
    pool.inner.slots[0].record().failures = 1;
    assert_eq!(pool.session_state(), Session::Failed);
    pool.inner.slots[0].record().failures = 0;
    pool.inner.slots[0].record().state = LaneState::Ready;
    pool.inner.slots[1].record().state = LaneState::Suspect;
    assert_eq!(pool.states()[0], LaneState::Ready);
    until("a new generation", || gen_of(&pool, 1) > first).await;
    assert!(
        lane.is_closed(),
        "two misses drain the lane; with no flow it closes"
    );
    let stalled = ctl.stalled.lock().unwrap().clone();
    assert_eq!(stalled, [1], "only the drained lane takes back its sample");
    // T-869: each counted check tells its own session: lane 0 passed, the
    // misses of lane 1 hold its sample.
    let checked = ctl.checked.lock().unwrap().clone();
    assert!(checked.contains(&(0, true)), "{checked:?}");
    assert!(checked.contains(&(1, false)), "{checked:?}");
    assert!(!checked.contains(&(0, false)), "{checked:?}");
    Ctl::set(&ctl.check, 1, Act::Ok);
    until("lane 1 back", || pool.states()[1] == LaneState::Ready).await;

    ctl.dials.lock().unwrap().clear();
    Ctl::set(&ctl.dial, 0, Act::Fail(Stage::Connect, Class::Refused));
    Ctl::set(&ctl.dial, 1, Act::Fail(Stage::Connect, Class::Refused));
    let err = pool
        .dial(&target(), Instant::now() + Duration::from_secs(5))
        .await
        .err()
        .unwrap();
    assert_eq!(err.class, Class::Refused);
    assert_eq!(
        ctl.dialed().len(),
        1,
        "no retry after a refusal of the origin"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(pool.states(), vec![LaneState::Ready, LaneState::Ready]);
    pool.close("the test ends").await;
}

// E9 §2 test 2: with one lane, a failed check that no sibling confirms
// does not condemn the lane (one slow origin or resolver).
#[tokio::test(start_paused = true)]
async fn one_lane_with_a_failed_check_and_no_sibling_stays_ready() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(1));
    Ctl::set(&ctl.check, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    Ctl::set(&ctl.dial, 0, Act::Hang);
    let err = pool
        .dial(&target(), Instant::now() + Duration::from_secs(2))
        .await
        .err()
        .unwrap();
    assert_eq!(err.class, Class::Timeout);
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(pool.states(), vec![LaneState::Ready]);
    assert_eq!(gen_of(&pool, 0), 1);
    assert!(ctl.stalled.lock().unwrap().is_empty(), "no stall confirmed");
    pool.close("the test ends").await;
}

// A single lane gets the periodic check too: its traffic keeps the session
// of an idle client open at the front door of the relay (E15). A failed
// check with no sibling does not condemn the lane; after a session failure
// (the lane is `Suspect`), two failed checks drain it, and a new generation
// takes its place. With the check off, no check starts.
#[tokio::test(start_paused = true)]
async fn one_lane_gets_the_periodic_check() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(1));
    until("one ready lane", || pool.ready_lanes() == 1).await;
    Ctl::set(&ctl.check, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    let before = ctl.checks.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(95)).await;
    let checks = ctl.checks.load(Ordering::SeqCst) - before;
    assert!((3..=4).contains(&checks), "{checks} checks in 95 s");
    assert_eq!(pool.states(), vec![LaneState::Ready]);
    assert_eq!(gen_of(&pool, 0), 1);
    assert!(ctl.stalled.lock().unwrap().is_empty(), "no stall confirmed");
    assert_eq!(ctl.opens_of(0).len(), 0, "no reconnect");

    Ctl::set(&ctl.dial, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    let err = pool.dial(&target(), soon(2)).await.err().unwrap();
    assert_eq!(err.class, Class::Unavailable);
    Ctl::set(&ctl.dial, 0, Act::Ok);
    until("a new generation", || gen_of(&pool, 0) == 2).await;
    pool.close("the test ends").await;

    let ctl = Arc::new(Ctl::default());
    ctl.no_check.store(true, Ordering::SeqCst);
    let pool = pool_with(&ctl, settings(1));
    until("one ready lane", || pool.ready_lanes() == 1).await;
    tokio::time::sleep(Duration::from_secs(95)).await;
    assert_eq!(ctl.checks.load(Ordering::SeqCst), 0, "the check is off");
    pool.close("the test ends").await;
}
// E9 §2 test 3: both dial APIs retry once, on another lane, in the original
// deadline; `dial_addrs` keeps its addresses.
#[tokio::test(start_paused = true)]
async fn dial_and_dial_addrs_retry_once_on_another_lane() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    let addrs: Vec<SocketAddr> = vec![
        "192.0.2.7:80".parse().unwrap(),
        "192.0.2.8:80".parse().unwrap(),
    ];
    for use_addrs in [false, true] {
        ctl.dials.lock().unwrap().clear();
        Ctl::set(&ctl.dial, 0, Act::Hang);
        Ctl::set(&ctl.dial, 1, Act::Ok);
        let busy = pool.pick(Some((0, gen_of(&pool, 0))), false).unwrap();
        assert_eq!(
            busy.lane.slot, 1,
            "lane 1 is busy, the first try goes to lane 0"
        );
        let start = Instant::now();
        let deadline = start + Duration::from_secs(9);
        let done = if use_addrs {
            pool.dial_addrs("example", &addrs, deadline).await
        } else {
            pool.dial(&target(), deadline).await
        };
        drop(busy);
        let took = start.elapsed();
        assert!(done.is_ok(), "the retry on lane 1 connects");
        assert!(
            took >= Duration::from_secs(5) && took <= Duration::from_secs(9),
            "{took:?}"
        );
        let sent = if use_addrs { addrs.clone() } else { Vec::new() };
        assert_eq!(ctl.dialed(), vec![(0, sent.clone()), (1, sent)]);
    }
    ctl.dials.lock().unwrap().clear();
    Ctl::set(&ctl.dial, 0, Act::Fail(Stage::Warp, Class::Unavailable));
    Ctl::set(&ctl.dial, 1, Act::Fail(Stage::Warp, Class::Unavailable));
    let start = Instant::now();
    let err = pool
        .dial(&target(), start + Duration::from_secs(9))
        .await
        .err()
        .unwrap();
    assert_eq!(err.class, Class::Unavailable);
    let dialed = ctl.dialed();
    assert_eq!(dialed.len(), 2, "one retry at most: {dialed:?}");
    assert_ne!(dialed[0].0, dialed[1].0, "the retry takes the other lane");
    assert!(start.elapsed() < Duration::from_secs(9));
    pool.close("the test ends").await;
}

// E9 §2 test 4: the loss of lane 0 keeps the flows of lane 1, and makes
// the UDP association on lane 0 fail; a new association works.
#[tokio::test(start_paused = true)]
async fn losing_a_lane_keeps_the_other_and_fails_its_udp() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.open, 0, Act::Hang);
    let busy = pool.pick(Some((1, gen_of(&pool, 1))), false).unwrap();
    assert_eq!(busy.lane.slot, 0);
    let flow = pool
        .dial(&target(), Instant::now() + Duration::from_secs(5))
        .await
        .unwrap();
    drop(busy);
    assert_eq!(ctl.dialed().last().unwrap().0, 1);
    let lane1 = pool.inner.slots[1].record().stack.clone().unwrap();
    assert_eq!(lane1.open_flows(), 1);

    pool.inner.slots[0].record().rtt_us = Some(50_000);
    pool.inner.slots[1].record().rtt_us = Some(1_000);
    let on_b = pool.datagrams().await.unwrap();
    pool.inner.slots[0].record().rtt_us = Some(1_000);
    pool.inner.slots[1].record().rtt_us = Some(50_000);
    let on_a = pool.datagrams().await.unwrap();
    assert!(recv_now(&*on_a).is_none() && recv_now(&*on_b).is_none());

    let lane0 = pool.inner.slots[0].record().stack.clone().unwrap();
    lane0.close("the test kills lane 0");
    until("lane 0 closed", || pool.states()[0] == LaneState::Closed).await;
    let lost = recv_now(&*on_a).expect("the association of lane 0 fails");
    assert_eq!(lost.unwrap_err().kind(), io::ErrorKind::ConnectionReset);
    assert!(
        recv_now(&*on_b).is_none(),
        "the association of lane 1 stays"
    );
    assert_eq!(lane1.open_flows(), 1, "the flow of lane 1 stays");
    assert!(!lane1.is_closed());
    let fresh = pool.datagrams().await.unwrap();
    assert!(recv_now(&*fresh).is_none(), "a new association works");
    drop(flow);
    pool.close("the test ends").await;
}

// T-887: a UDP flow to a name takes a lane, and the lane resolves the name
// in its tunnel: the pool gives the socket of that lane and the address. A
// name that the lane cannot resolve fails at the stage `Dns`, and the lane
// stays ready.
#[tokio::test(start_paused = true)]
async fn a_udp_flow_to_a_name_resolves_on_its_lane() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(1));
    until("a ready lane", || pool.ready_lanes() == 1).await;
    let named = Target::Name {
        host: NAME.0.into(),
        port: 3478,
    };
    let (socket, addrs) = pool.datagrams_to(&named).await.unwrap();
    assert_eq!(addrs, [SocketAddr::from((NAME.1, 3478))]);
    assert!(recv_now(&*socket).is_none(), "an open socket");
    let unknown = Target::Name {
        host: "none.test".into(),
        port: 3478,
    };
    let e = pool.datagrams_to(&unknown).await.err().unwrap();
    assert_eq!((e.stage, e.class), (Stage::Dns, Class::NotFound));
    let asked = ctl.names.lock().unwrap().clone();
    let asked: Vec<(usize, &str)> = asked.iter().map(|(l, n)| (*l, n.as_str())).collect();
    assert_eq!(asked, [(0, NAME.0), (0, "none.test")]);
    assert_eq!(pool.states()[0], LaneState::Ready, "a name that fails");
    pool.close("the test ends").await;
}

// E9 §2 test 5: one extra handshake at a time, each in 10 s, with a backoff
// of 1 s to 30 s; a failing warm-up leaves lane 0 serving.
#[tokio::test(start_paused = true)]
async fn the_warm_up_keeps_the_cap_and_the_backoff() {
    for act in [Act::Fail(Stage::Warp, Class::Unavailable), Act::Hang] {
        let ctl = Arc::new(Ctl::default());
        for slot in 1..4 {
            Ctl::set(&ctl.open, slot, act);
        }
        let pool = pool_with(&ctl, settings(4));
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert_eq!(ctl.most_opening.load(Ordering::SeqCst), 1, "{act:?}");
        let opens = ctl.opens_of(1);
        assert!(opens.len() >= 2, "{act:?}: {opens:?}");
        assert!(
            ctl.opens_of(2).is_empty(),
            "the lanes open one after the other"
        );
        let least = if matches!(act, Act::Hang) {
            ATTEMPT + BACKOFF_MIN
        } else {
            BACKOFF_MIN
        };
        for pair in opens.windows(2) {
            let gap = pair[1] - pair[0];
            assert!(
                gap >= least && gap <= ATTEMPT + BACKOFF_MAX,
                "{act:?}: {gap:?}"
            );
        }
        assert_eq!(pool.states()[0], LaneState::Ready);
        assert!(pool
            .dial(&target(), Instant::now() + Duration::from_secs(5))
            .await
            .is_ok());
        pool.close("the test ends").await;
        assert_eq!(ctl.opening.load(Ordering::SeqCst), 0);
    }
    let ctl = Arc::new(Ctl::default());
    Ctl::set(&ctl.open, 1, Act::Fail(Stage::Warp, Class::Refused));
    let pool = pool_with(&ctl, settings(3));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(ctl.opens_of(1).len(), 1, "a refusal stops the warm-up");
    assert!(pool
        .dial(&target(), Instant::now() + Duration::from_secs(5))
        .await
        .is_ok());
    pool.close("the test ends").await;
}

// E9 §2 test 6: a stale success cannot admit a failed generation again;
// a close during the warm-up leaves no task, and later work fails.
#[tokio::test(start_paused = true)]
async fn a_stale_generation_cannot_return_and_a_close_stops_all() {
    let ctl = Arc::new(Ctl::default());
    let pool = pool_with(&ctl, settings(2));
    until("two ready lanes", || pool.ready_lanes() == 2).await;
    Ctl::set(&ctl.open, 1, Act::Hang);
    let gen = gen_of(&pool, 1);
    pool.inner.slots[1]
        .record()
        .stack
        .clone()
        .unwrap()
        .close("the test kills lane 1");
    until("lane 1 closed", || pool.states()[1] == LaneState::Closed).await;
    pool.inner
        .checked(1, gen, Ok(Some(Duration::from_millis(1))), true, true);
    pool.inner
        .checked(1, gen - 1, Ok(Some(Duration::from_millis(1))), true, true);
    assert_eq!(
        pool.states()[1],
        LaneState::Closed,
        "a stale success has no effect"
    );
    pool.close("the test ends").await;

    let ctl = Arc::new(Ctl::default());
    Ctl::set(&ctl.open, 1, Act::Hang);
    let pool = pool_with(&ctl, settings(3));
    until("a warm-up in progress", || {
        ctl.opening.load(Ordering::SeqCst) == 1
    })
    .await;
    let live = Arc::downgrade(lock(&pool.inner.slots[0].live).as_ref().unwrap());
    pool.close("the test closes").await;
    assert_eq!(ctl.opening.load(Ordering::SeqCst), 0, "the open stopped");
    assert!(lock(&pool.inner.tasks).is_empty());
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        live.upgrade().is_none(),
        "the reconnect owner of lane 0 ended"
    );
    assert!(pool.is_closed());
    assert_eq!(pool.states(), vec![LaneState::Closed; 3]);
    let err = pool
        .dial(&target(), Instant::now() + Duration::from_secs(5))
        .await
        .err()
        .unwrap();
    assert_eq!(err.class, Class::Unavailable);
    assert!(pool.session().await.is_err());
    assert!(pool.datagrams().await.is_err());
}

// `Tunnel::session` fails when no lane is usable in its wait.
#[tokio::test(start_paused = true)]
async fn the_session_fails_with_no_usable_lane() {
    let ctl = Arc::new(Ctl::default());
    Ctl::set(&ctl.open, 0, Act::Fail(Stage::Warp, Class::Revoked));
    let pool = pool_with(&ctl, settings(1));
    assert!(pool.session().await.is_ok());
    pool.inner.slots[0]
        .record()
        .stack
        .clone()
        .unwrap()
        .close("the edge ends it");
    until("lane 0 closed", || pool.states()[0] == LaneState::Closed).await;
    until("a failed repair", || !ctl.opens_of(0).is_empty()).await;
    let err = pool.session().await.err().expect("no usable lane");
    assert_eq!(
        err.class,
        Class::Revoked,
        "a revoked credential reaches the client"
    );
    pool.close("the test ends").await;
}

// T-869: the pool admits a lane once its open is done; the TCP probe of
// its `Live` that finds the data path dead takes the sample of that session
// back, and a session that the probe finds alive keeps it.
#[tokio::test(start_paused = true)]
async fn a_dead_probe_withdraws_the_sample_of_its_lane() {
    let ctl = Arc::new(Ctl::default());
    let mut settings = settings(1);
    settings.live.probe = Some(pod_warp::live::Probe {
        target: "192.0.2.1:80".parse().unwrap(),
        every: Duration::from_millis(200),
        limit: Duration::from_millis(50),
        misses: 2,
    });
    let pool = pool_with(&ctl, settings);
    until("one ready lane", || pool.ready_lanes() == 1).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(*ctl.admitted.lock().unwrap(), [0]);
    assert!(
        ctl.stalled.lock().unwrap().is_empty(),
        "a live path keeps its sample"
    );
    ctl.probe_dead.store(true, Ordering::SeqCst);
    until("the probe finds the path dead", || {
        !ctl.stalled.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(ctl.stalled.lock().unwrap()[0], 0);
    pool.close("the test ends").await;
}
