//! An operator whose target ended, and whose input is still open (T-1059).

use std::time::Duration;

use podnet::relay_reverse::{ways_file, Hangup};
use podnet::ways::Off;
use tokio::io::AsyncReadExt as _;
use tokio::time::timeout;

use crate::both::Host;
use crate::rig::{self, Mode};
use crate::{test_host, NAME};

/// The owner stops the pair. The operator hears it soon: `--keep` is 600 s.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_operator_with_a_quiet_target_hears_the_stop() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    let no_relay = Off {
        relay: true,
        derp: false,
    };
    for off in [Off::default(), no_relay] {
        let host = Host::new(Mode::Lines(3), None, Off::default()).await;
        host.stands().await;
        let (mut io, task) = host.session(off, &Hangup::default());
        let mut lines = String::new();
        let all = timeout(rig::HANG, io.read_to_string(&mut lines)).await;
        all.unwrap().unwrap();
        assert_eq!(lines, "1\n2\n3\n");
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!task.is_finished(), "the input is open");
        let part = host.dir.path().join(format!("pair-{NAME}.ways.json"));
        ways_file::mark_stopped(&part).unwrap();
        let ended = timeout(Duration::from_secs(20), task).await;
        let error = ended.expect("the operator hears no stop").unwrap();
        let line = podnet::exit::text(&error.unwrap_err());
        assert!(line.contains("the node ended the session"), "{line}");
        assert!(line.contains("its pair was stopped"), "{line}");
        drop(io);
    }
}
