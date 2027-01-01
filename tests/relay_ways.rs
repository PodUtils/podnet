//! T-1047. Check one sealed way at a time, then both ways of one host.
#[path = "relay_ways/again.rs"]
mod again;
#[path = "relay_ways/binary.rs"]
mod binary;
#[path = "relay_ways/both.rs"]
mod both;
#[path = "relay_ways/failures.rs"]
mod failures;
#[path = "relay_reverse/fake.rs"]
mod fake;
#[path = "relay_ways/hold.rs"]
mod hold;
#[path = "relay_ways/killed.rs"]
mod killed;
#[path = "relay_ways/owner.rs"]
mod owner;
#[path = "relay_ways/quiet.rs"]
mod quiet;
#[path = "relay_ways/reading.rs"]
mod reading;
#[path = "relay_ways/rig.rs"]
mod rig;
#[path = "relay_ways/schema.rs"]
mod schema;
#[path = "relay_ways/second.rs"]
mod second;
#[path = "relay_ways/status.rs"]
mod status;
mod test_host;

use rig::{Mode, Rig, State, Way, WAYS};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{timeout, Instant};

const NAME: &str = "testnode";
const NODE_TOKEN: &str = "testonly-node";
const CONNECT_TOKEN: &str = "testonly-connect";

async fn transfer(way: Way, bytes: usize, state: Option<State>) {
    let start = Instant::now();
    timeout(3 * rig::HANG, async {
        let rig = Rig::new(Mode::Echo).await;
        let (io, task) = rig.session(way).await;
        let cut = rig.cut(way);
        rig::stream(io, bytes, state.map(|s| (cut, s))).await;
        task.await.unwrap().unwrap();
        assert_eq!(rig.connections(), 1);
        assert!(cut.counts().1 >= 2 * bytes);
        eprintln!("{way:?} {state:?} {:?}", start.elapsed());
    })
    .await
    .unwrap_or_else(|_| panic!("{way:?} {state:?} timed out"));
}

#[tokio::test]
async fn sealed_echo() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    for way in WAYS {
        transfer(way, 2 << 20, None).await;
    }
}

#[tokio::test]
async fn echo_over_a_cut() {
    test_host::need_loopback!();
    let _alone = rig::alone().await;
    futures::future::join_all(WAYS.into_iter().flat_map(|way| {
        // The six streams share one thread, and their channel is slow in a debug build.
        [State::Refused, State::Silent].map(move |state| transfer(way, 512 << 10, Some(state)))
    }))
    .await;
}

#[tokio::test]
async fn lines_arrive_once_in_order() {
    test_host::need_loopback!();
    const N: usize = 60;
    timeout(Duration::from_secs(50), async {
        let rig = Rig::new(Mode::Lines(N)).await;
        let (io, task) = rig.session(Way::First).await;
        let mut reader = tokio::io::BufReader::new(io);
        let cut = rig.cut(Way::First);
        use tokio::io::AsyncBufReadExt;
        let mut line = String::new();
        for i in 1..=N {
            line.clear();
            reader.read_line(&mut line).await.unwrap();
            assert_eq!(line, format!("{i}\n"));
            if i == 5 {
                // Lines that passed before the cut can still come.
                cut.set(State::Refused);
                tokio::time::sleep(Duration::from_millis(200)).await;
                let passed = cut.counts().1;
                tokio::time::sleep(Duration::from_secs(3)).await;
                assert_eq!(cut.counts().1, passed, "a byte went over a cut way");
                cut.set(State::Up);
            }
        }
        assert_eq!(reader.read(&mut [0]).await.unwrap(), 0);
        reader.get_mut().shutdown().await.unwrap();
        task.await.unwrap().unwrap();
        assert_eq!(rig.connections(), 1);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unused_ways_have_no_dials() {
    test_host::need_loopback!();
    timeout(rig::HANG, async {
        let rig = Rig::new(Mode::Echo).await;
        let (io, task) = rig.session(Way::Second).await;
        rig::stream(io, 1024, None).await;
        task.await.unwrap().unwrap();
        assert!(rig.cut(Way::Second).counts().0 >= 2);
        for way in [Way::First, Way::Derp] {
            assert_eq!(rig.cut(way).counts(), (0, 0), "{way:?}");
        }
    })
    .await
    .unwrap();
}

// Use a one-byte echo in place of each protocol. Its wire count is exact.
async fn check_switch(way: Way) {
    use pod_derp::dial::{BoxIo, Dial};
    use pod_derp::standin::StandIn;
    use std::sync::Arc;
    use tokio::net::TcpStream;

    let addr = rig::target(Mode::Echo, Arc::default(), Arc::default()).await;
    let cut = rig::Cut::new();
    let tcp = |addr: std::net::SocketAddr| -> Dial {
        Arc::new(move |_| {
            Box::pin(async move { Ok(Box::new(TcpStream::connect(addr).await.unwrap()) as BoxIo) })
        })
    };
    let dial = match way {
        Way::Derp => cut.wrap(tcp(addr)),
        _ => tcp(cut.proxy(addr).await),
    };
    let open = || async {
        let mut socket = dial(&StandIn::server()).await.map_err(|_| ())?;
        socket.write_u8(1).await.map_err(|_| ())?;
        assert_eq!(socket.read_u8().await.map_err(|_| ())?, 1);
        Ok::<_, ()>(socket)
    };
    let mut first = open().await.unwrap();
    let mut second = open().await.unwrap();
    assert_eq!(cut.counts(), (2, 4));
    cut.set(State::Refused);
    timeout(Duration::from_secs(1), async {
        assert!(open().await.is_err());
        assert!(first.read_u8().await.is_err());
        assert!(second.read_u8().await.is_err());
    })
    .await
    .expect("the way did not refuse a connection");
    assert_eq!(cut.counts(), (3, 4));
    cut.set(State::Up);
    let mut live = open().await.unwrap();
    assert_eq!(cut.counts(), (4, 6));
    cut.set(State::Silent);
    live.write_u8(2).await.unwrap();
    let pending = open();
    tokio::pin!(pending);
    tokio::select! {
        _ = &mut pending => panic!("the silent way answered a new dial"),
        _ = live.read_u8() => panic!("the silent way sent a byte or closed"),
        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
    }
    assert_eq!(cut.counts(), (5, 6));
    cut.set(State::Up);
    assert_eq!(live.read_u8().await.unwrap(), 2);
    pending.await.unwrap();
    assert_eq!(cut.counts(), (5, 10));
}

#[tokio::test]
async fn switches_stop_and_restore_traffic() {
    test_host::need_loopback!();
    timeout(rig::HANG, futures::future::join_all(WAYS.map(check_switch)))
        .await
        .unwrap();
}

/// A leg that opens while no node is there gets a refusal at once, as at the real
/// relay. It does not wait for a node that is gone.
#[tokio::test]
async fn a_relay_forgets_a_node_that_is_gone() {
    test_host::need_loopback!();
    timeout(rig::HANG, async {
        let rig = Rig::new(Mode::Echo).await;
        let (mut io, _task) = rig.session(Way::First).await;
        io.write_u8(1).await.unwrap();
        assert_eq!(io.read_u8().await.unwrap(), 1);
        rig.cut(Way::First).set(State::Refused);
        rig.forgets(Way::First).await;
    })
    .await
    .unwrap();
}
