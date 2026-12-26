use super::*;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

async fn secs(n: u64) {
    tokio::time::sleep(Duration::from_secs(n)).await;
}

/// The order of the victims: the half-closed flow with the longest
/// silence, then the flow with the longest silence, each after its own
/// time. A flow that carries bytes never goes.
#[tokio::test(start_paused = true)]
async fn the_silent_flow_goes_for_a_new_one() {
    let flows = Flows::new("the test");
    let open = |key: u32| {
        let flow = flows.open(key, key % 2);
        let (near, far) = tokio::io::duplex(64);
        (flow.watch(near, OnError::End), far, flow)
    };
    let (_a, _far_a, idle) = open(2);
    secs(5).await;
    let (mut b, far_b, half) = open(4);
    let (mut c, mut far_c, busy) = open(6);
    let (_d, _far_d, other) = open(7);
    drop(far_b);
    assert_eq!(b.read(&mut [0u8; 4]).await.unwrap(), 0);
    assert!(half.entry.half_closed() && !busy.entry.half_closed());
    assert!(flows.has_halves());
    secs(59).await;
    assert!(!flows.make_room(None), "none is silent for long");
    secs(1).await;
    far_c.write_all(b"x").await.unwrap();
    c.read_u8().await.unwrap();
    assert!(!flows.make_room(Some(1)), "the group has no such flow");
    assert!(flows.make_room(None));
    tokio::time::timeout(Duration::ZERO, half.cut())
        .await
        .expect("the half-closed flow goes first");
    assert!(!flows.make_room(None), "one flow goes one time");
    drop(half);
    assert!(!flows.has_halves());
    for _ in 0..14 {
        secs(60).await;
        far_c.write_all(b"x").await.unwrap();
        c.read_u8().await.unwrap();
    }
    assert!(flows.make_room(None));
    tokio::time::timeout(Duration::ZERO, idle.cut())
        .await
        .expect("the flow with the longest silence");
    assert_eq!((flows.len(), flows.full.ended()), (3, 2));
    drop((idle, busy, other));
    assert!(flows.is_empty());
}

/// The victim for a new flow of the group 1, by the silent flows (group,
/// half closed, seconds of silence) and the flows that each group holds.
#[tokio::test(start_paused = true)]
async fn a_group_takes_no_place_of_a_smaller_one() {
    type Case = (&'static [(u32, bool, u64)], [usize; 3], Option<usize>);
    const HOUR: u64 = 3600;
    let cases: [Case; 8] = [
        // Its own flow goes first, also when another one is more silent.
        (&[(2, true, HOUR), (1, false, 1000)], [0, 1, 9], Some(1)),
        (
            &[(1, false, HOUR), (1, true, 90), (1, true, 70)],
            [0, 3, 0],
            Some(1),
        ),
        // None of its own can go: one of a larger group, not of an equal
        // or a smaller one.
        (&[(2, true, HOUR), (1, true, 50)], [0, 1, 2], Some(0)),
        (&[(2, true, HOUR), (1, true, 50)], [0, 2, 2], None),
        (&[(2, true, HOUR)], [0, 5, 1], None),
        (&[(0, true, HOUR), (2, false, 1000)], [1, 1, 2], Some(1)),
        // A group with no flow gets a place from each group.
        (&[(2, false, HOUR)], [0, 0, 1], Some(0)),
        (&[(2, false, 800)], [0, 0, 9], None),
    ];
    for (n, (silent, held, want)) in cases.into_iter().enumerate() {
        let flows = Flows::new("the test");
        let start = Instant::now();
        let mut order: Vec<usize> = (0..silent.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(silent[*i].2));
        let mut open: Vec<_> = (0..silent.len()).map(|_| None).collect();
        for i in order {
            let (tag, half, secs) = silent[i];
            tokio::time::sleep_until(start + Duration::from_secs(HOUR - secs)).await;
            let flow = flows.open(i, tag);
            if half {
                flow.entry.close_half();
            }
            open[i] = Some(flow);
        }
        tokio::time::sleep_until(start + Duration::from_secs(HOUR)).await;
        assert_eq!(
            flows.make_fair_room(1, |tag| held[tag as usize]),
            want.is_some(),
            "case {n}"
        );
        for (i, flow) in open.iter().flatten().enumerate() {
            let ended = tokio::time::timeout(Duration::ZERO, flow.cut()).await;
            assert_eq!(ended.is_ok(), want == Some(i), "case {n}, flow {i}");
        }
    }
}

/// One line in a minute, with the counts since the last one.
#[tokio::test(start_paused = true)]
async fn a_full_owner_writes_one_line_in_a_minute() {
    let full = Full::new("the door");
    full.refuse();
    for _ in 0..5 {
        full.refuse();
        full.note(true);
    }
    assert_eq!(full.line(), None);
    secs(60).await;
    let line = full.line().unwrap();
    assert!(line.starts_with("the door: "), "{line}");
    assert!(line.contains("5 silent flows ended") && line.contains("5 new flows refused"));
    assert_eq!((full.ended(), full.refused()), (5, 6));
}

/// A half-close is not the end of a client: only a closed socket is.
#[test]
fn a_closed_client_is_not_a_half_closed_one() {
    use std::net::Shutdown;
    use std::os::fd::AsRawFd as _;
    let (near, far) = std::os::unix::net::UnixStream::pair().unwrap();
    assert!(!hung_up(near.as_raw_fd()));
    far.shutdown(Shutdown::Write).unwrap();
    assert!(!hung_up(near.as_raw_fd()), "a half-close");
    drop(far);
    assert!(hung_up(near.as_raw_fd()));
}

/// A look at a full table that found no silent flow is not done again for a
/// second: each SYN of a flood would read each flow. A look for one group does
/// not stop the look of another one.
#[tokio::test(start_paused = true)]
async fn a_look_that_found_nothing_waits_a_second() {
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    let flows = Flows::new("the test");
    let half = flows.open(1, 1);
    half.entry.close_half();
    ms(59_500).await;
    assert!(!flows.make_room(None));
    ms(700).await;
    assert!(!flows.make_room(None), "the look of before still counts");
    ms(300).await;
    assert!(!flows.make_room(Some(2)), "no flow of the group");
    assert!(flows.make_room(Some(1)));
}

/// The far side forgot the flow while bytes of it wait for a slow client: the
/// flow ends only after the client was given each byte.
#[tokio::test(start_paused = true)]
async fn a_forgotten_flow_ends_after_its_last_byte() {
    for forgets_first in [true, false] {
        let flows = Flows::new("the test");
        let flow = flows.open(1, 0);
        let ended = || async {
            tokio::time::timeout(Duration::ZERO, flow.cut())
                .await
                .is_ok()
        };
        let (near, _far) = tokio::io::duplex(8);
        let mut client = flow.watch(near, OnError::SendOn);
        if forgets_first {
            flow.entry.forget();
            assert!(!ended().await, "the client does not have each byte");
            client.shutdown().await.unwrap();
        } else {
            client.shutdown().await.unwrap();
            assert!(!ended().await, "the far side can still take bytes");
            flow.entry.forget();
        }
        assert!(ended().await, "forgets first: {forgets_first}");
        assert!(client.has_all());
    }
}
