//! One host with both ways: the node on one keeper, and sessions that go from
//! one way to the other.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

use pod_identity::Identity;
use podnet::derp::{self, Road};
use podnet::relay_reverse::ways_file::{self, beside, HostWays, NodeWays};
use podnet::relay_reverse::{load, Hangup, Places, Reach};
use podnet::ways::{self, NodeSetup, Off};
use tokio::io::{duplex, split, AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::task::JoinHandle;
use tokio::time::{timeout, Instant};

use crate::rig::{self, Mode, Rig, State, Way};
use crate::{test_host, NAME};

const NO_DERP: Off = Off {
    relay: false,
    derp: true,
};
const NO_RELAY: Off = Off {
    relay: true,
    derp: false,
};

pub type Session = JoinHandle<anyhow::Result<()>>;

/// The node of both ways and the parts of its host.
pub struct Host {
    pub rig: Rig,
    pub ways: HostWays,
    pub node: JoinHandle<anyhow::Result<()>>,
    pub dir: tempfile::TempDir,
    pub me: Arc<Identity>,
    /// The dials to DERP of the node, and of the operators.
    derp_dials: [Arc<AtomicUsize>; 2],
    /// The way to DERP of the operators.
    road: Road,
}

impl Host {
    pub async fn new(mode: Mode, keep: Option<u64>, off: Off) -> Host {
        Host::with(mode, keep, off, Duration::from_secs(3600)).await
    }

    /// [`Host::new`] whose pair has the time `left`.
    pub async fn with(mode: Mode, keep: Option<u64>, off: Off, left: Duration) -> Host {
        let rig = Rig::new(mode).await;
        let me = Arc::new(Identity::from_seed(&[7; 32]));
        let dir = test_host::private_dir().unwrap();
        rig::write_pair_for(rig.url(Way::First), dir.path(), NAME, left);
        let pair = load(dir.path(), Some(NAME)).unwrap();
        // The home of a new pair, which the node then takes.
        let ticket = derp::online(&me, &rig.road).await.unwrap().ticket;
        let (ways, part) = ways::make(NAME, Some(&pair), Some(&ticket), &me).unwrap();
        part.write(&beside(&pair_file(&dir)), false).unwrap();
        let ((at_node, node_dials), (road, dials)) =
            (rig::counted(&rig.road), rig::counted(&rig.road));
        let mut places = Places::default();
        if let Some(keep) = keep {
            places.keep = Duration::from_secs(keep);
        }
        let setup = NodeSetup {
            places,
            off,
            road: Some(at_node),
            me: Some(me.clone()),
            ..NodeSetup::new(rig.target.clone())
        };
        let node = {
            let stored = dir.path().to_path_buf();
            tokio::spawn(async move { ways::run_node(Some(&stored), pair, setup).await })
        };
        Host {
            rig,
            ways,
            node,
            dir,
            me,
            derp_dials: [node_dials, dials],
            road,
        }
    }

    /// Wait until the node stands at the relay and at the DERP server.
    pub async fn stands(&self) {
        rig::wait_for(rig::HANG, || {
            self.rig.has_node(Way::First) && self.rig.at_derp() > 0
        })
        .await;
    }

    /// The part of the node, as its file has it now.
    fn part(&self) -> anyhow::Result<NodeWays> {
        NodeWays::read(&beside(&pair_file(&self.dir)))
    }

    /// The error of the node, which ends soon.
    async fn ends(&mut self) -> anyhow::Error {
        let ended = timeout(LIMIT, &mut self.node).await;
        ended.expect("the node ends").unwrap().unwrap_err()
    }

    /// The node ended for a stop, with its sessions, and the pair is marked. Its file
    /// stays for a second stop.
    async fn stopped(&mut self) {
        let error = self.ends().await;
        assert_eq!(code(&error), 78, "{error:#}");
        let line = podnet::exit::text(&error);
        assert!(line.contains("the operator stopped the pair"), "{line}");
        rig::wait_for(LIMIT, || self.rig.open() == 0).await;
        assert!(self.part().unwrap().is_stopped());
        assert!(pair_file(&self.dir).exists());
        let error = load(self.dir.path(), Some(NAME)).unwrap_err();
        assert_eq!(code(&error), 78, "{error:#}");
    }

    /// A session of the operator of this host.
    pub fn session(&self, off: Off, hangup: &Hangup) -> (DuplexStream, Session) {
        self.session_of(copy(&self.ways), off, hangup)
    }

    pub fn session_of(&self, ways: HostWays, off: Off, hangup: &Hangup) -> (DuplexStream, Session) {
        let (user, app) = duplex(64 << 10);
        let (road, hangup) = (self.road.clone(), hangup.clone());
        let task = tokio::spawn(async move {
            let (read, write) = split(app);
            let io = (read, write);
            ways::connect_over(&ways, off, &road, io, Reach::default(), &hangup).await
        });
        (user, task)
    }
}

fn pair_file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join(format!("pair-{NAME}.json"))
}

fn copy(ways: &HostWays) -> HostWays {
    HostWays::from_text(&ways.text().unwrap()).unwrap()
}

/// Echo `n` bytes through `io`, and call `half` when half of them came back. At that
/// moment 256 KiB more are on their way, and the rest goes after it: a quick machine
/// would else have all of them over before the cut.
async fn whole(io: DuplexStream, n: usize, half: impl FnOnce()) {
    use ring::digest::{digest, SHA256};
    let data: Vec<u8> = (0..n as u64 / 8).flat_map(|i| i.to_le_bytes()).collect();
    let want = digest(&SHA256, &data);
    let (mut read, mut write) = split(io);
    let (cut, was_cut) = tokio::sync::oneshot::channel();
    let writing = async {
        let (first, rest) = data.split_at(n / 2 + (256 << 10));
        write.write_all(first).await.unwrap();
        was_cut.await.unwrap();
        write.write_all(rest).await.unwrap();
        write.shutdown().await.unwrap();
    };
    let reading = async {
        let mut got = vec![0; n];
        read.read_exact(&mut got[..n / 2]).await.unwrap();
        half();
        cut.send(()).unwrap();
        read.read_exact(&mut got[n / 2..]).await.unwrap();
        assert_eq!(
            read.read(&mut [0]).await.unwrap(),
            0,
            "nothing after the end"
        );
        assert_eq!(digest(&SHA256, &got).as_ref(), want.as_ref());
    };
    tokio::join!(writing, reading);
}

/// Each way is cut in the middle of 8 MiB and does not come back: the session
/// goes on over the other one, and the target saw one connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_goes_on_over_the_other_way() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    const N: usize = 2 << 20;
    for (first, state) in [
        (Way::First, State::Refused),
        (Way::First, State::Silent),
        (Way::Derp, State::Refused),
        (Way::Derp, State::Silent),
    ] {
        let start = Instant::now();
        timeout(2 * rig::HANG, async {
            let host = Host::new(Mode::Echo, None, Off::default()).await;
            host.stands().await;
            let other = if first == Way::First {
                Way::Derp
            } else {
                Way::First
            };
            // The session starts on the way that is there.
            host.rig.cut(other).set(State::Refused);
            let hangup = Hangup::default();
            let (mut io, task) = host.session(Off::default(), &hangup);
            io.write_u8(1).await.unwrap();
            assert_eq!(io.read_u8().await.unwrap(), 1);
            host.rig.cut(other).set(State::Up);
            host.stands().await;
            let before = host.rig.cut(other).counts().1;
            whole(io, N, || host.rig.cut(first).set(state)).await;
            task.await.unwrap().unwrap();
            assert_eq!(host.rig.connections(), 1, "one connection to the target");
            let carried = host.rig.cut(other).counts().1 - before;
            assert!(carried >= N / 2, "{carried} bytes went over {other:?}");
        })
        .await
        .unwrap_or_else(|_| panic!("{first:?} {state:?}: no end in time"));
        eprintln!("{first:?} {state:?}: {:?}", start.elapsed());
    }
}

/// Echo a byte, within `limit`.
async fn answers(io: &mut DuplexStream, limit: Duration) {
    let echo = async {
        io.write_u8(7).await.unwrap();
        assert_eq!(io.read_u8().await.unwrap(), 7);
    };
    timeout(limit, echo).await.expect("no answer in time");
}

async fn ends(mut io: DuplexStream, task: Session) {
    io.shutdown().await.unwrap();
    assert_eq!(io.read(&mut [0]).await.unwrap(), 0);
    timeout(LIMIT, task).await.unwrap().unwrap().unwrap();
}

const LIMIT: Duration = rig::HANG;

fn code(error: &anyhow::Error) -> i32 {
    podnet::exit::code_of(error)
}

/// The first way is dead before the start: a new session needs no other command.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_session_takes_the_way_that_answers() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    for state in [State::Refused, State::Silent] {
        let host = Host::new(Mode::Echo, None, Off::default()).await;
        host.stands().await;
        host.rig.cut(Way::First).set(state);
        let (mut io, task) = host.session(Off::default(), &Hangup::default());
        answers(&mut io, LIMIT).await;
        ends(io, task).await;
        assert_eq!(host.rig.connections(), 1, "{state:?}");
    }
}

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
    assert!(second + Duration::from_secs(1) < first, "{first:?} {second:?}");
    host.rig.cut(Way::First).set(State::Up);
    // DERP can win one race against a relay that is just back.
    for _ in 0..5 {
        login().await;
    }
    assert_eq!(files(), 0);
}

/// No way for 8 s, then DERP alone: each line comes one time, in its order.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lines_go_on_after_a_time_with_no_way() {
    use tokio::io::AsyncBufReadExt as _;
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    const N: usize = 60;
    let host = Host::new(Mode::Lines(N), None, Off::default()).await;
    host.stands().await;
    let (io, task) = host.session(Off::default(), &Hangup::default());
    let mut lines = tokio::io::BufReader::new(io).lines();
    let all = async {
        for i in 1..=N {
            let line = lines.next_line().await.unwrap();
            assert_eq!(line, Some(i.to_string()));
            if i == 5 {
                for way in [Way::First, Way::Derp] {
                    host.rig.cut(way).set(State::Refused);
                }
                tokio::time::sleep(Duration::from_secs(8)).await;
                host.rig.cut(Way::Derp).set(State::Up);
            }
        }
        assert_eq!(lines.next_line().await.unwrap(), None);
    };
    timeout(LIMIT, all).await.unwrap();
    lines.get_mut().get_mut().shutdown().await.unwrap();
    timeout(LIMIT, task).await.unwrap().unwrap().unwrap();
    assert_eq!(host.rig.connections(), 1);
}

/// No way for longer than the node keeps a session: exit 69, and each way has its
/// cause.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_ends_when_no_way_comes_back() {
    test_host::need_loopback!();
    let host = Host::new(Mode::Echo, Some(4), Off::default()).await;
    host.stands().await;
    let (mut io, task) = host.session(Off::default(), &Hangup::default());
    answers(&mut io, LIMIT).await;
    for way in [Way::First, Way::Derp] {
        host.rig.cut(way).set(State::Refused);
    }
    let error = timeout(LIMIT, task).await.unwrap();
    let error = error.unwrap().unwrap_err();
    let line = podnet::exit::text(&error);
    assert_eq!(code(&error), 69, "{line}");
    let relay = format!("the relay {}: ", host.rig.url(Way::First));
    for name in [relay.as_str(), "DERP at derp.test: "] {
        assert_eq!(line.matches(name).count(), 1, "{name}: {line}");
    }
    assert!(!line.contains('\n'), "{line}");

    // And a new session: 69 too, with the same names.
    let (_io, task) = host.session(Off::default(), &Hangup::default());
    let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
    let line = podnet::exit::text(&error);
    assert_eq!(code(&error), 69, "{line}");
    assert!(
        line.contains(&relay) && line.contains("DERP at derp.test: "),
        "{line}"
    );
}

/// The pair ends under a session that has the relay alone: 78 soon, as for a new
/// session. A way that is only away has the time of `--keep`, and gives 69.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_whose_ways_are_over_needs_a_new_pair() {
    test_host::need_loopback!();
    for (ends, keep, want) in [(true, 600, 78), (false, 4, 69)] {
        let host = Host::new(Mode::Echo, Some(keep), Off::default()).await;
        host.stands().await;
        let (mut io, task) = host.session(NO_DERP, &Hangup::default());
        answers(&mut io, LIMIT).await;
        match ends {
            true => host.rig.end_pair(Way::First),
            false => host.rig.cut(Way::First).set(State::Refused),
        }
        let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
        assert_eq!(code(&error), want, "{error:#}");
    }
}

/// The end of the pair closes its door only.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pair_that_ended_leaves_the_other_way() {
    test_host::need_loopback!();
    let host = Host::new(Mode::Echo, None, Off::default()).await;
    host.stands().await;
    let no_relay = Off {
        relay: true,
        ..Off::default()
    };
    let (mut old, old_task) = host.session(no_relay, &Hangup::default());
    answers(&mut old, LIMIT).await;
    host.rig.end_pair(Way::First);
    rig::wait_for(LIMIT, || !host.rig.has_node(Way::First)).await;
    answers(&mut old, LIMIT).await;
    let (mut new, new_task) = host.session(Off::default(), &Hangup::default());
    answers(&mut new, LIMIT).await;
    ends(new, new_task).await;
    ends(old, old_task).await;
    assert_eq!(host.rig.connections(), 2);
    let dials = host.rig.cut(Way::First).counts().0;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(host.rig.cut(Way::First).counts().0, dials, "the door rests");
    assert!(!host.node.is_finished(), "the node goes on");

    // The relay alone is over for the operator: a new pair is necessary.
    let no_derp = Off {
        derp: true,
        ..Off::default()
    };
    let (_io, task) = host.session(no_derp, &Hangup::default());
    let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
    assert_eq!(code(&error), 78, "{error:#}");
}

/// A node with the relay alone ends with its pair, as before. That is no stop.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pair_that_ended_ends_a_node_with_the_relay_alone() {
    test_host::need_loopback!();
    let mut host = Host::new(Mode::Echo, None, NO_DERP).await;
    rig::wait_for(LIMIT, || host.rig.has_node(Way::First)).await;
    host.rig.end_pair(Way::First);
    let error = host.ends().await;
    assert_eq!(code(&error), 78, "{error:#}");
    assert!(!host.part().unwrap().is_stopped());
}

/// The end of a pair with a next one in the store: the node takes it. The sessions
/// and the operators of the old pair are out, on DERP too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_next_stored_pair_takes_nothing_of_the_old_one() {
    test_host::need_loopback!();
    let host = Host::new(Mode::Echo, None, Off::default()).await;
    host.stands().await;
    let mut old = Vec::new();
    for off in [NO_DERP, NO_RELAY] {
        let (mut io, task) = host.session(off, &Hangup::default());
        answers(&mut io, LIMIT).await;
        old.push((io, task));
    }
    let ticket = host.part().unwrap().ticket(&host.me).unwrap();
    rig::write_pair_of(host.rig.url(Way::First), host.dir.path(), "next", 2);
    let pair = load(host.dir.path(), Some("next")).unwrap();
    let (next, part) = ways::make("next", Some(&pair), Some(&ticket), &host.me).unwrap();
    part.write(&beside(&host.dir.path().join("pair-next.json")), false)
        .unwrap();
    host.rig.end_pair(Way::First);
    rig::wait_for(LIMIT, || host.rig.open() == 0).await;
    // A session can meet the node while it goes to the next pair: it ends, and never
    // with a false 77.
    let start = Instant::now();
    loop {
        let ways = copy(&next);
        let (mut io, task) = host.session_of(ways, NO_RELAY, &Hangup::default());
        let _ = io.write_u8(7).await;
        if io.read_u8().await.is_ok() {
            break ends(io, task).await;
        }
        let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
        assert!([69, 75].contains(&code(&error)), "{error:#}");
        assert!(start.elapsed() < LIMIT, "{error:#}");
    }
    // The sessions of the old pair end at once, and say why. `--keep` is 600 s.
    // The one with the relay alone finds its pair refused there.
    for ((_io, task), want) in old.into_iter().zip([78, 69]) {
        let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
        assert_eq!(code(&error), want, "{error:#}");
    }
    let (mut io, task) = host.session(NO_RELAY, &Hangup::default());
    let _ = io.write_all(b"hello").await;
    let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
    assert_eq!(code(&error), 77, "{error:#}");
    assert_eq!(host.rig.connections(), 3);
}

/// The relay says the stop on the socket of the node: the node ends on each way with
/// its sessions, also with a next pair in the store, and marks the pair.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_that_the_relay_says_ends_the_node_on_each_way() {
    test_host::need_loopback!();
    // A node with both ways, and one that uses the relay alone now.
    for node in [Off::default(), NO_DERP] {
        let mut host = Host::new(Mode::Echo, None, node).await;
        rig::wait_for(LIMIT, || host.rig.has_node(Way::First)).await;
        rig::write_pair_of(host.rig.url(Way::First), host.dir.path(), "next", 2);
        let mut sessions = Vec::new();
        for off in [NO_DERP, NO_RELAY] {
            if off == NO_DERP || node == Off::default() {
                let (mut io, task) = host.session(off, &Hangup::default());
                answers(&mut io, LIMIT).await;
                sessions.push((io, task));
            }
        }
        host.rig.stop_pair(Way::First);
        host.stopped().await;
        let before = host.rig.connections();
        let (_io, task) = host.session(Off::default(), &Hangup::default());
        let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
        assert!([75, 78].contains(&code(&error)), "{error:#}");
        assert_eq!(host.rig.connections(), before);
    }
}

/// The part of the node ends it with no word of the relay, which is away: the mark, no
/// file, and a file that cannot be read. The last two leave no mark.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_part_of_the_node_ends_it_while_the_relay_is_away() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum How {
        Mark,
        Gone,
        Broken,
    }
    let rows = [Off::default(), NO_DERP, NO_RELAY]
        .into_iter()
        .flat_map(|off| [How::Mark, How::Gone, How::Broken].map(|how| (off, how)));
    let each = rows.map(|(off, how)| async move {
        let mut host = Host::new(Mode::Echo, None, off).await;
        let way = if off == NO_DERP { NO_DERP } else { NO_RELAY };
        rig::wait_for(LIMIT, || off.relay || host.rig.has_node(Way::First)).await;
        let (mut io, task) = host.session(way, &Hangup::default());
        answers(&mut io, LIMIT).await;
        host.rig.cut(Way::First).set(State::Silent);
        let part = beside(&pair_file(&host.dir));
        match how {
            How::Mark => ways_file::mark_stopped(&part).unwrap(),
            How::Gone => std::fs::remove_file(&part).unwrap(),
            How::Broken => std::fs::write(&part, "{").unwrap(),
        }
        let start = Instant::now();
        let error = host.ends().await;
        let took = start.elapsed();
        let row = format!("{off:?} {how:?} after {took:?}: {error:#}");
        assert_eq!(code(&error), 78, "{row}");
        assert!(row.contains("stop"), "{row}");
        // `--keep` is 600 s, and the relay is away for good.
        // Over DERP, which stands, the operator hears it at once.
        if way == NO_RELAY {
            let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
            let line = podnet::exit::text(&error);
            assert!(line.contains("the node ended the session"), "{row}: {line}");
        }
        let end = Instant::now() + LIMIT;
        while host.rig.open() > 0 {
            assert!(Instant::now() < end, "the session stays: {row}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    futures::future::join_all(each).await;
}

/// The mark ends a node that runs the pair with `--plain` too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mark_ends_a_plain_node() {
    test_host::need_loopback!();
    let host = Host::new(Mode::Echo, None, NO_RELAY).await;
    let pair = load(host.dir.path(), Some(NAME)).unwrap();
    let setup = NodeSetup {
        force: Some(false),
        ..NodeSetup::new(host.rig.target.clone())
    };
    let node = tokio::spawn(async move { ways::run_node(None, pair, setup).await });
    rig::wait_for(LIMIT, || host.rig.has_node(Way::First)).await;
    ways_file::mark_stopped(&beside(&pair_file(&host.dir))).unwrap();
    let error = timeout(LIMIT, node).await.expect("the node ends");
    let error = error.unwrap().unwrap_err();
    assert_eq!(code(&error), 78, "{error:#}");
}

/// A node that starts with a marked pair dials no way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_marked_pair_starts_no_node() {
    test_host::need_loopback!();
    let mut host = Host::new(Mode::Echo, None, Off::default()).await;
    host.stands().await;
    // The pairs are read before the mark: the node looks again.
    let pairs = [(); 3].map(|()| load(host.dir.path(), Some(NAME)).unwrap());
    ways_file::mark_stopped(&beside(&pair_file(&host.dir))).unwrap();
    host.stopped().await;
    let dials = rig::WAYS.map(|way| host.rig.cut(way).counts().0);
    for (pair, off) in pairs.into_iter().zip([Off::default(), NO_DERP, NO_RELAY]) {
        let setup = NodeSetup {
            off,
            road: Some(host.rig.road.clone()),
            me: Some(host.me.clone()),
            ..NodeSetup::new(host.rig.target.clone())
        };
        let error = ways::run_node(None, pair, setup).await.unwrap_err();
        assert_eq!(code(&error), 78, "{off:?}: {error:#}");
    }
    assert_eq!(rig::WAYS.map(|way| host.rig.cut(way).counts().0), dials);
    // With no name, another pair is taken.
    rig::write_pair_of(host.rig.url(Way::First), host.dir.path(), "other", 1);
    assert_eq!(load(host.dir.path(), None).unwrap().name, "other");
}

/// The 403 of a relay before the end of the pair. Only its own words for a stop are
/// one. The others leave the node at DERP, with its sessions.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_words_of_a_stop_are_a_stop() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    let rows = [
        ("reverse: pair stopped", true),
        (" reverse: pair stopped\r\n", true),
        ("reverse: forbidden", false),
        ("<html><title>x</title>reverse: pair stopped</html>", false),
        ("reverse: pair stopped by a filter", false),
        ("blocked: reverse: pair stopped", false),
    ];
    let each = rows.map(|(body, stop)| async move {
        let mut host = Host::new(Mode::Echo, None, Off::default()).await;
        host.stands().await;
        let (mut io, _task) = host.session(NO_RELAY, &Hangup::default());
        answers(&mut io, LIMIT).await;
        host.rig.relay(Way::First).refuses = Some(body);
        host.rig.cut(Way::First).set(State::Refused);
        host.rig.cut(Way::First).set(State::Up);
        if stop {
            return host.stopped().await;
        }
        let dials = host.rig.cut(Way::First).counts().0;
        rig::wait_for(LIMIT, || host.rig.cut(Way::First).counts().0 > dials + 1).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!host.node.is_finished(), "{body:?}");
        assert!(!host.part().unwrap().is_stopped(), "{body:?}");
        answers(&mut io, LIMIT).await;
    });
    futures::future::join_all(each).await;
}

/// The answer of a renewal comes after the stop: the mark stays, the end in the pair
/// file does not move, and a file that the stop removed does not come back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_renewal_beside_a_stop_changes_nothing() {
    test_host::need_loopback!();
    for removes in [false, true] {
        // The node renews at once: the half of the life of a pair is over.
        let left = Duration::from_secs(120);
        let mut host = Host::with(Mode::Echo, None, Off::default(), left).await;
        {
            let mut relay = host.rig.relay(Way::First);
            (relay.holds_renewals, relay.life) = (true, Some(3_600_000));
        }
        rig::wait_for(LIMIT, || host.rig.relay(Way::First).renewals > 0).await;
        let (file, before) = (
            pair_file(&host.dir),
            std::fs::read(pair_file(&host.dir)).unwrap(),
        );
        ways_file::mark_stopped(&beside(&file)).unwrap();
        assert!(podnet::relay_reverse::nodes_ended(&file).await);
        if removes {
            podnet::relay_reverse::remove(host.dir.path(), NAME).unwrap();
        }
        host.rig.relay(Way::First).holds_renewals = false;
        let error = host.ends().await;
        assert_eq!(code(&error), 78, "{error:#}");
        tokio::time::sleep(Duration::from_secs(2)).await;
        match removes {
            true => assert!(!file.exists() && !beside(&file).exists()),
            false => {
                assert!(host.part().unwrap().is_stopped());
                assert_eq!(std::fs::read(&file).unwrap(), before);
            }
        }
    }
}

/// A key that the node does not let in: 77 on each way, and no dial of the target.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_strange_key_is_refused_on_each_way() {
    test_host::need_loopback!();
    let host = Host::new(Mode::Echo, None, Off::default()).await;
    host.stands().await;
    for (relay, derp) in [(false, false), (false, true), (true, false)] {
        // Each call makes a new operator key.
        let pair = load(host.dir.path(), Some(NAME)).unwrap();
        let ticket = pair.ways().unwrap().unwrap().ticket(&host.me).unwrap();
        let (stranger, _) = ways::make(NAME, Some(&pair), Some(&ticket), &host.me).unwrap();
        let off = Off { relay, derp };
        let (mut io, task) = host.session_of(stranger, off, &Hangup::default());
        io.write_all(b"hello").await.unwrap();
        let error = timeout(LIMIT, task).await.unwrap().unwrap().unwrap_err();
        assert_eq!(code(&error), 77, "{off:?}: {error:#}");
    }
    assert_eq!(host.rig.connections(), 0);
}

/// A way that is off gets no dial from the end that has it off. The other end can dial
/// it at any time, so each end has its own count.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_way_that_is_off_has_no_dials() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    for off in [NO_DERP, NO_RELAY] {
        // Each end with the switch, beside an end with both ways.
        for (node, operator) in [(off, off), (Off::default(), off), (off, Off::default())] {
            let host = Host::new(Mode::Echo, None, node).await;
            if node == Off::default() {
                host.stands().await;
            }
            let (mut io, task) = host.session(operator, &Hangup::default());
            answers(&mut io, LIMIT).await;
            ends(io, task).await;
            // A node that stands at its other way had the time for this one.
            tokio::time::sleep(Duration::from_secs(1)).await;
            let (at_node, at_operator) = {
                let relay = host.rig.relay(Way::First);
                (
                    [relay.node_sockets, host.derp_dials[0].load(SeqCst)],
                    [relay.operator_sockets, host.derp_dials[1].load(SeqCst)],
                )
            };
            for (end, off, dials) in [("node", node, at_node), ("operator", operator, at_operator)]
            {
                let row = format!("{end} {off:?}: {dials:?}");
                assert!(!off.relay || dials[0] == 0, "{row}");
                assert!(!off.derp || dials[1] == 0, "{row}");
                assert!(dials[0] + dials[1] > 0, "{row}");
            }
        }
    }
}

/// A node that is gone: 75 where a way says it. A DERP server that says nothing
/// can need a second race, which `--wait 0` does not make: its limit and the one of
/// the race are the same 6 s, and either can be the first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_node_that_is_gone_is_a_later_try() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    // (the relay is off, the server says NOT_HERE, --wait, the codes)
    let rows: [(bool, bool, Option<u64>, &[i32]); 5] = [
        (true, true, Some(0), &[75]),
        (true, false, Some(0), &[69, 75]),
        (true, false, None, &[75]),
        (false, true, Some(0), &[75]),
        (false, false, Some(0), &[75]),
    ];
    for (relay, says, wait, want) in rows {
        let host = Host::new(Mode::Echo, None, Off::default()).await;
        host.stands().await;
        host.rig.not_here(says);
        host.node.abort();
        rig::wait_for(LIMIT, || !host.rig.has_node(Way::First)).await;
        let off = Off { relay, derp: false };
        let reach = Reach {
            wait: wait.map(Duration::from_secs),
        };
        let (_user, app) = duplex(64);
        let (road, never) = (&host.rig.road, Hangup::default());
        let start = Instant::now();
        let session = ways::connect_over(&host.ways, off, road, split(app), reach, &never);
        let error = timeout(LIMIT, session).await.unwrap().unwrap_err();
        let took = start.elapsed();
        let row =
            format!("relay off {relay}, NOT_HERE {says}, --wait {wait:?}: {error:#}, {took:?}");
        assert!(want.contains(&code(&error)), "{row}");
    }
}

/// The answer of a relay that is there, for a host with DERP and without: a limit of
/// the requests is a later try, and a page of a proxy is not the pair, so no new pair
/// helps.
#[tokio::test]
async fn an_answer_of_the_way_is_not_the_pair() {
    test_host::need_loopback!();
    const LIMITS: &str =
        "HTTP/1.1 429 Too Many Requests\r\ncontent-length: 18\r\n\r\nreverse: slow down";
    const PAGE: &str = "HTTP/1.1 403 Forbidden\r\ncontent-length: 7\r\n\r\nblocked";
    for (answer, derp, want, words) in [
        (LIMITS, false, 75, "the relay limits the requests"),
        (LIMITS, true, 75, "the relay limits the requests"),
        (PAGE, false, 69, "no way to testnode answers"),
        (PAGE, true, 69, "no way to testnode answers"),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket.read(&mut [0; 4096]).await;
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        let rig = Rig::new(Mode::Echo).await;
        let dir = test_host::private_dir().unwrap();
        rig::write_pair_of(&url, dir.path(), NAME, 1);
        let pair = load(dir.path(), Some(NAME)).unwrap();
        let me = Identity::from_seed(&[7; 32]);
        let ticket = derp::online(&me, &rig.road).await.unwrap().ticket;
        // The DERP server is away.
        rig.cut(Way::Derp).set(State::Refused);
        let (ways, _) = ways::make(NAME, Some(&pair), derp.then_some(&ticket), &me).unwrap();
        let (_user, app) = duplex(64);
        let reach = Reach {
            wait: Some(Duration::ZERO),
        };
        let (off, never) = (Off::default(), Hangup::default());
        let session = ways::connect_over(&ways, off, &rig.road, split(app), reach, &never);
        let error = timeout(LIMIT, session).await.unwrap().unwrap_err();
        let line = podnet::exit::text(&error);
        assert_eq!(code(&error), want, "DERP {derp}: {line}");
        assert!(
            line.contains(words) && line.contains(&format!("the relay {url}: ")),
            "{line}"
        );
    }
}
