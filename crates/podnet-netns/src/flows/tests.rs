use super::*;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};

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

/// A half-closed flow that its peer forgot goes on while the other side takes bytes, and
/// ends after the limit with none. Before the last bytes, the silence of the peer does
/// not end it. A new flow with the same key changes nothing (T-1013).
#[tokio::test(start_paused = true)]
async fn a_forgotten_flow_ends_after_the_last_progress() {
    for again in [false, true] {
        let flows = Flows::new("the test");
        let old = flows.open(1, 0);
        let (near, _far) = tokio::io::duplex(64);
        let mut far = old.far(near);
        // The number of its FIN, as an owner that sees packets gives it.
        old.entry.peer_ended(7);
        assert!(!old.entry.acknowledges(7));
        let silent = flows.open(2, 0);
        assert_eq!(old.entry.reset(7), Reset::Forgot);
        secs(901).await;
        flows.end_silent(PEER_GONE);
        for (flow, ends) in [(&old, false), (&silent, true)] {
            let cut = tokio::time::timeout(Duration::ZERO, flow.cut()).await;
            assert_eq!(cut.is_ok(), ends, "again {again}");
        }
        drop(silent);
        old.entry.close_half();
        old.entry.lose();
        let new = again.then(|| flows.open(1, 0));
        assert_eq!(flows.len(), 1 + usize::from(again));
        let ended = async |flow: &Flow<u32>| {
            flows.end_unheard_halves(PEER_GONE);
            let cut = tokio::time::timeout(Duration::ZERO, flow.cut());
            cut.await.is_ok()
        };
        for _ in 0..3 {
            secs(600).await;
            assert!(!ended(&old).await, "again {again}");
            far.write_all(b"x").await.unwrap();
        }
        secs(901).await;
        assert!(ended(&old).await, "again {again}");
        if let Some(new) = &new {
            assert!(!ended(new).await, "the new flow is no half-closed one");
        }
        drop(old);
        assert_eq!(flows.len(), usize::from(again));
        assert_eq!(flows.contains(&1), again);
        drop(new);
        assert!(flows.is_empty() && !flows.has_halves());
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

/// A socket whose peer failed: a write takes the error, and a read gives the bytes
/// that are there, then the end, as a kernel does it.
struct Failed(Option<io::ErrorKind>, &'static [u8]);

impl AsyncRead for Failed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        buf.put_slice(std::mem::take(&mut self.1));
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Failed {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: &[u8],
    ) -> Poll<io::Result<usize>> {
        let kind = self.0.take().unwrap_or(io::ErrorKind::BrokenPipe);
        Poll::Ready(Err(kind.into()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// A write that took a reset does not hide it: after the last byte, the flow is
/// broken, or the read fails for an owner that wants it. `BrokenPipe` is no reset.
#[tokio::test]
async fn a_reset_that_a_write_took_comes_at_the_end_of_the_bytes() {
    use io::ErrorKind::{BrokenPipe, ConnectionReset};
    for (kind, resets) in [(ConnectionReset, true), (BrokenPipe, false)] {
        for on_error in [None, Some(OnError::Reset), Some(OnError::SendOn)] {
            let flows = Flows::new("the test");
            let flow = flows.open(1, 0);
            let side = Failed(Some(kind), b"the last bytes");
            let mut got = Vec::new();
            let read = match on_error {
                // The far side of a door or of a published port.
                None => {
                    let mut far = flow.far(side).finishes();
                    far.write_all(b"more").await.unwrap();
                    far.write_all(b"more").await.unwrap();
                    far.read_to_end(&mut got).await
                }
                Some(on_error) => {
                    let mut client = flow.watch(side, on_error);
                    client.write_all(b"more").await.unwrap();
                    client.write_all(b"more").await.unwrap();
                    client.read_to_end(&mut got).await
                }
            };
            let case = format!("{kind:?}, {on_error:?}");
            assert_eq!(got, b"the last bytes", "{case}");
            let fails = resets && on_error == Some(OnError::SendOn);
            assert_eq!(read.is_err(), fails, "{case}");
            assert_eq!(flow.entry.broken(), resets && !fails, "{case}");
        }
    }
}

/// A carrier (TLS) that gives these errors: at a write, a flush, a shutdown, and
/// at the end of its bytes.
#[derive(Default)]
struct Carrier {
    write: Option<io::ErrorKind>,
    flush: Option<io::ErrorKind>,
    shutdown: Option<io::ErrorKind>,
    end: Option<io::ErrorKind>,
    bytes: usize,
}

fn gives<T>(kind: Option<io::ErrorKind>, ok: T) -> Poll<io::Result<T>> {
    Poll::Ready(kind.map_or(Ok(ok), |kind| Err(kind.into())))
}

impl AsyncRead for Carrier {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.bytes == 0 {
            return gives(self.end, ());
        }
        let n = buf.remaining().min(self.bytes);
        buf.put_slice(&vec![1; n]);
        self.bytes -= n;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Carrier {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        gives(self.write, data.len())
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        gives(self.flush, ())
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        gives(self.shutdown, ())
    }
}

/// An error of each part of a carrier: the slow client gets each byte that came. The
/// flow is broken when a reset was in it, also when the read of TLS says only that
/// the session has no end of its own.
#[tokio::test]
async fn a_carrier_that_fails_gives_each_byte_first() {
    use io::ErrorKind::{BrokenPipe, ConnectionReset, UnexpectedEof};
    let row = |write, flush, shutdown, end| Carrier {
        write,
        flush,
        shutdown,
        end,
        bytes: 40_000,
    };
    let reset = Some(ConnectionReset);
    let rows = [
        // (the case, the carrier, the client ends its side, broken)
        (
            "a write",
            row(reset, None, None, Some(UnexpectedEof)),
            false,
            true,
        ),
        (
            "a flush",
            row(None, reset, None, Some(UnexpectedEof)),
            false,
            true,
        ),
        (
            "a shutdown",
            row(None, None, Some(BrokenPipe), None),
            true,
            false,
        ),
        (
            "no reset",
            row(None, None, None, Some(UnexpectedEof)),
            false,
            false,
        ),
    ];
    for (case, carrier, ends, broken) in rows {
        let flows = Flows::new("the test");
        let flow = flows.open(1, 0);
        let (near, mut client) = tokio::io::duplex(4096);
        let mut far = flow.far(carrier).finishes();
        let mut near = flow.watch(near, OnError::Reset);
        client.write_all(b"more").await.unwrap();
        if ends {
            client.shutdown().await.unwrap();
        }
        let reads = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let mut got = Vec::new();
            client.read_to_end(&mut got).await.unwrap();
            got.len()
        });
        let copy = tokio::io::copy_bidirectional(&mut near, &mut far);
        tokio::select! {
            _ = tokio::time::timeout(Duration::from_secs(1), copy) => {}
            () = flow.cut() => {}
        }
        assert_eq!(flow.entry.broken(), broken, "{case}");
        drop(near);
        assert_eq!(reads.await.unwrap(), 40_000, "{case}");
    }
}

/// The halves have their count and the age of the oldest end, and a flow that is
/// gone is not one.
#[tokio::test]
async fn the_halves_have_a_count_and_an_age() {
    let flows = Flows::<u32>::new("the test");
    assert_eq!(flows.halves(), None);
    let (old, new, _whole) = (flows.open(1, 1), flows.open(2, 1), flows.open(3, 1));
    old.entry.close_half();
    tokio::time::sleep(Duration::from_millis(60)).await;
    new.entry.close_half();
    // A second end of the same flow is not a new time.
    old.entry.close_half();
    let (count, age) = flows.halves().unwrap();
    assert_eq!(count, 2);
    assert!(age >= Duration::from_millis(60), "{age:?}");
    drop(old);
    let (count, age) = flows.halves().unwrap();
    assert!(
        count == 1 && age < Duration::from_millis(60),
        "{count} {age:?}"
    );
}
