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
    // DERP can win one race against a relay that is just back.
    for _ in 0..5 {
        login().await;
    }
    assert_eq!(files(), 0);
}
