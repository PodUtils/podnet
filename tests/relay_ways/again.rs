//! The operators of one host after each other, as `ssh` starts them.

use std::time::Duration;

use podnet::relay_reverse::{Hangup, Reach};
use podnet::ways::{self, Off};
use tokio::io::{duplex, split};
use tokio::time::Instant;

use crate::both::{answers, copy, ends, Host, LIMIT};
use crate::rig::{self, Mode, State, Way};
use crate::test_host;
/// The relay is silent. The first operator waits for it before it asks DERP, and
/// the next one does not. Once the relay answers, nothing is left of the note.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_next_operator_does_not_wait_for_a_silent_way() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    let host = Host::new(Mode::Echo, None, Off::default()).await;
    host.stands().await;
    let state = test_host::private_dir().unwrap();
    let files = || std::fs::read_dir(state.path()).unwrap().count();
    let login = || async {
        let (mut io, app) = duplex(64 << 10);
        let (ways, road) = (copy(&host.ways), host.road.clone());
        let cache = pod_relay::cache::Cache::in_dirs(vec![state.path().to_path_buf()]);
        let start = Instant::now();
        let task = tokio::spawn(async move {
            let (io, reach) = (split(app), Reach::default());
            let hangup = Hangup::default();
            ways::connect_noting(&ways, Off::default(), (&road, cache), io, reach, &hangup).await
        });
        answers(&mut io, LIMIT).await;
        let time = start.elapsed();
        ends(io, task).await;
        time
    };
    host.rig.cut(Way::First).set(State::Silent);
    let first = login().await;
    assert_eq!(files(), 1);
    let second = login().await;
    // The head start is 2 s.
    assert!(
        second + Duration::from_secs(1) < first,
        "{first:?} {second:?}"
    );
    host.rig.cut(Way::First).set(State::Up);
    // On the loopback, DERP can win each race.
    host.rig.cut(Way::Derp).set(State::Silent);
    login().await;
    assert_eq!(files(), 0);
}

/// The flights of a login over the relay, each between an end and the relay: 4 for
/// the upgrade and the greeting of the node, 4 for the opening of the session with
/// the first message of the channel, and 4 for the proof with the first bytes and
/// their answer. One more wait of an end for the other adds 4.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_login_takes_three_round_trips_after_the_dial() {
    const FLIGHT: Duration = Duration::from_millis(150);
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    let host = Host::new(Mode::Echo, None, Off::default()).await;
    host.rig.cut(Way::First).slow(FLIGHT);
    // The socket of the node opens again with the flight.
    host.rig.cut(Way::First).set(State::Refused);
    host.rig.forgets(Way::First).await;
    host.rig.cut(Way::First).set(State::Up);
    host.stands().await;
    tokio::time::sleep(4 * FLIGHT).await;
    let mut best = f64::MAX;
    // A busy host makes a try longer, and never shorter.
    for _ in 0..3 {
        let start = Instant::now();
        let (mut io, task) = host.session(Off::default(), &Hangup::default());
        answers(&mut io, LIMIT).await;
        best = best.min(start.elapsed().as_secs_f64() / FLIGHT.as_secs_f64());
        ends(io, task).await;
    }
    assert!((12.0..14.0).contains(&best), "{best:.1} flights");
}
