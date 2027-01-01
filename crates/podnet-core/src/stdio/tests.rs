use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::timeout;

use super::*;

const LIMIT: Duration = Duration::from_secs(20);

/// The two ends of an input: the one of the caller, and the one of podnet.
fn ends(socket: bool) -> (std::fs::File, std::fs::File) {
    match socket {
        true => {
            let (a, b) = UnixStream::pair().unwrap();
            (OwnedFd::from(a).into(), OwnedFd::from(b).into())
        }
        false => {
            let (read, write) = std::io::pipe().unwrap();
            (OwnedFd::from(write).into(), OwnedFd::from(read).into())
        }
    }
}

/// The bytes that the next program would read from `input`.
fn left(mut input: &std::fs::File, n: usize) -> Vec<u8> {
    let mut got = vec![0; n];
    input.read_exact(&mut got).unwrap();
    got
}

async fn read(input: &mut Input, n: usize) -> Vec<u8> {
    let mut got = vec![0; n];
    let read = timeout(LIMIT, input.read_exact(&mut got)).await;
    read.expect("no byte").unwrap();
    got
}

/// The session has the bytes before the far side answers, and the caller has them
/// too. After the first byte of the answer, they are taken, and each byte comes one
/// time and in order.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bytes_are_taken_only_after_the_far_side_answers() {
    for socket in [false, true] {
        for answers in [false, true] {
            let row = format!("socket {socket}, answers {answers}");
            let moved: &'static Moved = Box::leak(Box::default());
            let (mut caller, own) = ends(socket);
            let (mut input, mut output) = held_on(own.as_raw_fd(), tokio::io::sink(), moved);
            caller.write_all(b"SSH-2.0-x\r\n").unwrap();
            assert_eq!(read(&mut input, 11).await, b"SSH-2.0-x\r\n", "{row}");
            caller.write_all(b"more").unwrap();
            assert_eq!(read(&mut input, 4).await, b"more", "{row}");
            assert!(!moved.taken.load(SeqCst), "{row}");
            assert!(moved.seen.load(SeqCst), "{row}");
            if !answers {
                drop(input);
                assert_eq!(left(&own, 15), b"SSH-2.0-x\r\nmore", "{row}");
                assert!(!moved.taken.load(SeqCst), "{row}");
                continue;
            }
            output.write_all(b"SSH-2.0-y\r\n").await.unwrap();
            let long: Vec<u8> = (0..300_000u32).map(|n| n as u8).collect();
            let sent = long.clone();
            let writer = std::thread::spawn(move || caller.write_all(&sent));
            assert!(read(&mut input, long.len()).await == long, "{row}");
            assert!(moved.taken.load(SeqCst), "{row}");
            writer.join().unwrap().unwrap();
            // The caller is gone: the end.
            let end = timeout(LIMIT, input.read(&mut [0; 8])).await;
            assert_eq!(end.expect("no end").unwrap(), 0, "{row}");
        }
    }
}

/// A caller that sends much does not wait for the answer, and the end of an input
/// comes after its bytes, also when nothing was taken.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_input_is_taken_and_a_short_one_ends() {
    for socket in [false, true] {
        let moved: &'static Moved = Box::leak(Box::default());
        let (mut caller, own) = ends(socket);
        let (mut input, _output) = held_on(own.as_raw_fd(), tokio::io::sink(), moved);
        let sent = vec![7u8; 1 << 20];
        let writer = std::thread::spawn(move || {
            // Small writes, as a program with no buffer does them.
            sent.chunks(1000)
                .try_for_each(|part| caller.write_all(part))
        });
        let mut got = Vec::new();
        let all = timeout(LIMIT, input.read_to_end(&mut got)).await;
        all.expect("no end").unwrap();
        writer.join().unwrap().unwrap();
        assert_eq!(got.len(), 1 << 20, "socket {socket}");
        assert!(moved.taken.load(SeqCst), "socket {socket}");

        let moved: &'static Moved = Box::leak(Box::default());
        let (mut caller, own) = ends(socket);
        let (mut input, _output) = held_on(own.as_raw_fd(), tokio::io::sink(), moved);
        caller.write_all(b"abc").unwrap();
        drop(caller);
        let mut got = Vec::new();
        let all = timeout(LIMIT, input.read_to_end(&mut got)).await;
        all.expect("no end").unwrap();
        assert_eq!(got, b"abc", "socket {socket}");
        assert!(!moved.taken.load(SeqCst), "socket {socket}");
        assert_eq!(left(&own, 3), b"abc", "socket {socket}");
    }
}

/// The exit code of a cause holds while nothing moved. After it, 74, with the word of
/// the cause.
#[test]
fn a_failure_after_a_byte_has_its_own_code() {
    let of = |reason, started, class, text| {
        let told = Told {
            started,
            ..Told::new(reason)
        };
        exit::tell(exit::fault(class, anyhow::anyhow!("{text}")), told)
    };
    let absent = || of("node_absent", false, Fault::TempFail, "absent");
    let cut = || of("cut", true, Fault::Unavailable, "cut");
    let plain = || exit::fault(Fault::Config, anyhow::anyhow!("no word"));
    // What was taken, seen and written, and whether each error is one after a byte.
    for (taken, seen, written, want) in [
        (false, false, false, [false, false, false]),
        (false, true, false, [false, true, true]),
        (true, true, false, [true; 3]),
        (false, false, true, [true; 3]),
    ] {
        let moved = Moved {
            taken: taken.into(),
            seen: seen.into(),
            written: written.into(),
        };
        let got = [absent(), cut(), plain()].map(|err| moved.after(&err));
        assert_eq!(got, want, "taken {taken}, seen {seen}, written {written}");
    }
    let err = super::moved(absent());
    assert_eq!(exit::code_of(&err), exit::IO_ERROR);
    let told = exit::told_of(&err).unwrap();
    assert_eq!((told.reason, told.started), ("node_absent", true));
    assert!(exit::text(&err).contains("absent"), "{err:#}");
}
