//! `link --resume` (T-685) and the handover of a session to the next
//! carrier of a list, the cheapest first (T-686), GitHub #498.
//!
//! The window rows cut the carrier of a live session and move the clock
//! of the far end (`Far::expire_at`) to a gap of the window less 5 s and of
//! the window and 1 s. The handover rows run real unix sockets in a
//! temporary directory, under stand-in carriers with a cost class of their
//! own: one carrier is cut in the middle of a transfer of 1 MiB, and the
//! bytes go on over the next carrier, in the same session.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_link::{BoxIo, Carrier, CarrierError, CarrierErrorKind, Cost, Facts, Listener, Pending};
use podnet::exit::{code_of, UNAVAILABLE, USAGE};
use podnet::link::{self, Link, Settings};
use podnet::session::ladder::{self, Gate, Ladder, Rung, Say, Status};
use podnet::session::{self, Far, Next, ResumeExpired, Session, LONGEST_WINDOW, RESUME_WINDOW};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::{timeout, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const PIPE: usize = 256 * 1024;
const MIB: usize = 1 << 20;
const MINUTE: u64 = 60;
const HOUR: u64 = 3600;

fn sha256(bytes: &[u8]) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .to_vec()
}

fn pseudo_random(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

/// Echo each stream of `link` until the link ends.
fn echo(link: Arc<Link>) {
    tokio::spawn(async move {
        while let Ok(mut stream) = link.accept().await {
            tokio::spawn(async move {
                let (mut r, mut w) = tokio::io::split(&mut stream);
                let _ = tokio::io::copy(&mut r, &mut w).await;
                let _ = w.shutdown().await;
            });
        }
    });
}

/// Send `data` on a new stream of `link` and read the echo. `at` is
/// called once when `cut_after` bytes of the echo came back.
async fn round_trip<F: FnOnce()>(link: &Link, data: &[u8], cut_after: usize, at: F) -> Vec<u8> {
    let mut stream = link.open().unwrap();
    let (mut r, mut w) = tokio::io::split(&mut stream);
    let writer = async {
        w.write_all(data).await.unwrap();
        w.shutdown().await.unwrap();
    };
    let reader = async {
        let mut got = Vec::new();
        let mut buf = vec![0u8; 16 * 1024];
        let mut at = Some(at);
        loop {
            let n = r.read(&mut buf).await.unwrap();
            if n == 0 {
                return got;
            }
            got.extend_from_slice(&buf[..n]);
            if got.len() >= cut_after {
                if let Some(at) = at.take() {
                    at();
                }
            }
        }
    };
    let (_, got) = tokio::join!(writer, reader);
    got
}

#[test]
fn a_window_is_ten_minutes_to_seventy_two_hours_and_else_exit_64() {
    let rows: [(&str, Option<u64>); 12] = [
        ("10m", Some(10 * MINUTE)),
        ("600", Some(600)),
        ("600s", Some(600)),
        ("1h", Some(HOUR)),
        ("12h", Some(12 * HOUR)),
        ("72h", Some(72 * HOUR)),
        ("9m", None),
        ("599s", None),
        ("73h", None),
        ("12x", None),
        ("", None),
        ("h", None),
    ];
    for (text, want) in rows {
        let got = session::parse_window(text);
        match want {
            Some(secs) => assert_eq!(got.unwrap(), Duration::from_secs(secs), "{text:?}"),
            None => {
                let e = got.expect_err(text);
                assert_eq!(code_of(&e), USAGE, "{text:?}: {e:#}");
                assert_eq!(format!("{e:#}").lines().count(), 1, "{text:?}: {e:#}");
            }
        }
    }
    assert_eq!(LONGEST_WINDOW, Duration::from_secs(72 * HOUR));
    assert!(session::check_window(RESUME_WINDOW).is_ok());
    let link = session::link_settings(Settings::default(), LONGEST_WINDOW);
    assert_eq!(link.dead_after, LONGEST_WINDOW);
    link.check().unwrap();
}

/// T-707, GitHub #843: the line of a window out of the range names the
/// value with no rounding. The rows are the two ends of the range and one
/// second (or one unit) outside each.
#[test]
fn the_line_of_a_window_out_of_range_names_the_given_value() {
    let rows: [(&str, Option<&str>); 10] = [
        ("600", None),
        ("10m", None),
        ("259200", None),
        ("72h", None),
        ("599", Some("599 s")),
        ("599s", Some("599 s")),
        ("9m", Some("9 min")),
        ("259201", Some("259201 s")),
        ("4321m", Some("4321 min")),
        ("73h", Some("73 h")),
    ];
    for (text, words) in rows {
        let got = session::parse_window(text);
        let Some(words) = words else {
            assert!(got.is_ok(), "{text:?}: {:#}", got.unwrap_err());
            continue;
        };
        let e = got.expect_err(text);
        assert_eq!(code_of(&e), USAGE, "{text:?}: {e:#}");
        assert_eq!(
            format!("{e:#}"),
            format!("--resume: the window of {words} is out of the range 10 min to 72 h"),
            "{text:?}"
        );
    }
}

/// Copy until `left` bytes (both ways together) have passed.
async fn copy_until<R, W>(from: &mut R, to: &mut W, left: &AtomicI64)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match from.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let before = left.fetch_sub(n as i64, Ordering::SeqCst);
        if before <= n as i64 {
            let _ = to.write_all(&buf[..before.max(0) as usize]).await;
            return;
        }
        if to.write_all(&buf[..n]).await.is_err() {
            return;
        }
    }
}

/// A carrier that drops both ends, with no word, after `cut` bytes.
fn relayed(cut: Option<usize>) -> (DuplexStream, DuplexStream) {
    let (client, relay_client) = tokio::io::duplex(PIPE);
    let (relay_far, far) = tokio::io::duplex(PIPE);
    tokio::spawn(async move {
        let left = AtomicI64::new(cut.map_or(i64::MAX, |c| c as i64));
        let (mut cr, mut cw) = tokio::io::split(relay_client);
        let (mut fr, mut fw) = tokio::io::split(relay_far);
        tokio::select! {
            _ = copy_until(&mut cr, &mut fw, &left) => {}
            _ = copy_until(&mut fr, &mut cw, &left) => {}
        }
    });
    (client, far)
}

/// A session with the window `window` whose first carrier is cut after
/// 300000 bytes; a new carrier comes when the gate opens.
async fn cut_session(far: &Arc<Far>, window: Duration) -> (Session, Link, oneshot::Sender<()>) {
    let (carriers, mut incoming) = mpsc::unbounded_channel::<DuplexStream>();
    let (links, mut out) = mpsc::unbounded_channel();
    let taking = far.clone();
    tokio::spawn(async move {
        while let Some(io) = incoming.recv().await {
            let (far, links) = (taking.clone(), links.clone());
            tokio::spawn(async move {
                if let Ok(Some(link)) = far.accept(io, Settings::default()).await {
                    let _ = links.send(link);
                }
            });
        }
    });
    let (client, far_side) = relayed(Some(300_000));
    carriers.send(far_side).unwrap();
    let (gate, gate_rx) = oneshot::channel::<()>();
    let gate_rx = Arc::new(tokio::sync::Mutex::new(Some(gate_rx)));
    let connect = move |_: &session::Ended| {
        let (gate_rx, carriers) = (gate_rx.clone(), carriers.clone());
        async move {
            if let Some(rx) = gate_rx.lock().await.take() {
                let _ = rx.await;
            }
            let (client, far_side) = relayed(None);
            let _ = carriers.send(far_side);
            Next::Link(client)
        }
    };
    let session = Session::dial(client, connect, window, Settings::default(), |_| {})
        .await
        .unwrap();
    let listener = timeout(LIMIT, out.recv()).await.unwrap().unwrap();
    (session, listener, gate)
}

/// Wait until the far end saw the loss of a carrier.
async fn lost(far: &Far) {
    for _ in 0..400 {
        if far.lost() > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the far end never saw the loss of the carrier");
}

/// The rows of the gate of GitHub #498: a window of 10 minutes, 1 hour and
/// 12 hours; a gap of the window less 5 s carries 1 MiB with an equal
/// digest, and a gap of the window and 1 s ends with `ResumeExpired`
/// (exit 69).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_gap_inside_the_window_resumes_and_a_gap_past_it_expires() {
    let rows = [
        (10 * MINUTE, true),
        (10 * MINUTE, false),
        (HOUR, true),
        (HOUR, false),
        (12 * HOUR, true),
        (12 * HOUR, false),
    ];
    for (secs, inside) in rows {
        let window = Duration::from_secs(secs);
        let far = Arc::new(Far::new(window));
        let (session, listener, gate) = cut_session(&far, window).await;
        echo(Arc::new(listener));
        let data = pseudo_random(MIB, secs as u32);
        let mut stream = session.link().open().unwrap();
        let run = async {
            lost(&far).await;
            let gap = match inside {
                true => window - Duration::from_secs(5),
                false => window + Duration::from_secs(1),
            };
            let forgotten = far.expire_at(Instant::now() + gap).await;
            assert_eq!(forgotten, usize::from(!inside), "window {secs} s");
            gate.send(()).unwrap();
        };
        if inside {
            let (mut r, mut w) = tokio::io::split(&mut stream);
            let writer = async {
                w.write_all(&data).await.unwrap();
                w.shutdown().await.unwrap();
            };
            let reader = async {
                let mut got = Vec::new();
                r.read_to_end(&mut got).await.unwrap();
                got
            };
            let (_, got, _) = timeout(LIMIT, async { tokio::join!(writer, reader, run) })
                .await
                .expect("the bytes came through");
            assert_eq!(
                sha256(&got),
                sha256(&data),
                "window {secs} s: the digest differs"
            );
            assert!(session.link().ended().is_none(), "window {secs} s");
            continue;
        }
        tokio::spawn(async move {
            let (mut r, mut w) = tokio::io::split(stream);
            let write = async {
                let _ = w.write_all(&data).await;
            };
            let read = async {
                let mut sink = Vec::new();
                let _ = r.read_to_end(&mut sink).await;
            };
            tokio::join!(write, read);
        });
        run.await;
        let error = timeout(LIMIT, session.finish()).await.unwrap().unwrap_err();
        assert_eq!(code_of(&error), UNAVAILABLE, "{error:#}");
        let expired = error
            .chain()
            .find_map(|e| e.downcast_ref::<ResumeExpired>())
            .unwrap_or_else(|| panic!("not ResumeExpired: {error:#}"));
        assert_eq!(expired.window, window);
        assert!(
            format!("{error:#}").contains(&format!("{secs} s")),
            "{error:#}"
        );
    }
}

#[test]
fn a_resume_tries_the_cheapest_class_first_and_the_list_for_a_tie() {
    use Cost::{High, Highest, Low, Medium};
    let rows: [(&[Cost], &[usize]); 4] = [
        (&[Low, High], &[0, 1]),
        (&[High, Low, Medium], &[1, 2, 0]),
        (&[Medium, Low, Medium, Low], &[1, 3, 0, 2]),
        (&[Highest, High, Medium, Low], &[3, 2, 1, 0]),
    ];
    for (costs, want) in rows {
        assert_eq!(ladder::order(costs), want, "{costs:?}");
    }
}

/// A unix carrier with a cost class of its own. `down` refuses each dial;
/// `cut` drops each carrier that it dialed, with no word.
struct Stand {
    name: &'static str,
    cost: Cost,
    inner: Box<dyn Carrier>,
    down: AtomicBool,
    cut: broadcast::Sender<()>,
    dials: AtomicUsize,
}

impl Stand {
    fn new(name: &'static str, cost: Cost) -> Arc<Stand> {
        let options = podnet::carriers::Options::default();
        Arc::new(Stand {
            name,
            cost,
            inner: podnet::carriers::open("unix", &options).unwrap(),
            down: AtomicBool::new(false),
            cut: broadcast::channel(4).0,
            dials: AtomicUsize::new(0),
        })
    }
}

impl Carrier for Stand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn facts(&self) -> Facts {
        Facts::with_cost(self.cost)
    }

    fn available(&self) -> Result<(), CarrierError> {
        self.inner.available()
    }

    fn dial<'a>(&'a self, address: &'a str) -> Pending<'a, BoxIo> {
        Box::pin(async move {
            if self.down.load(Ordering::SeqCst) {
                return Err(CarrierError::new(
                    self.name,
                    CarrierErrorKind::NotFound,
                    "the stand-in is down",
                ));
            }
            let mut far = self.inner.dial(address).await?;
            self.dials.fetch_add(1, Ordering::SeqCst);
            let (near, mut relay) = tokio::io::duplex(PIPE);
            let mut cut = self.cut.subscribe();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut relay, &mut far) => {}
                    _ = cut.recv() => {}
                }
            });
            Ok(Box::new(near) as BoxIo)
        })
    }

    fn listen<'a>(&'a self, address: &'a str) -> Pending<'a, Box<dyn Listener>> {
        self.inner.listen(address)
    }
}

/// One row: the carriers of the list with their cost class, which of them
/// are down after the cut of the first, and the carrier that must take the
/// session.
struct Row {
    list: &'static [(&'static str, Cost)],
    down: &'static [&'static str],
    takes: &'static str,
}

fn lines() -> (Say, Arc<Mutex<Vec<String>>>) {
    let kept: Arc<Mutex<Vec<String>>> = Arc::default();
    let into = kept.clone();
    let say: Say = Arc::new(move |line: &str| into.lock().unwrap().push(line.to_string()));
    (say, kept)
}

/// The gate of GitHub #498, row "Carrier handover without a new session":
/// the first carrier dies in the middle of a write of 1 MiB, the session
/// goes on over the next carrier with an equal digest, the far end started
/// one session, and the status and the log name the handover.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cut_carrier_hands_the_session_over_to_the_next_cheapest() {
    use Cost::{High, Low, Medium};
    let rows = [
        // The cheap first carrier is cut and stays down: the dear one.
        Row {
            list: &[("tcp", Low), ("dns", High)],
            down: &["tcp"],
            takes: "dns",
        },
        // The lost carrier rests: the next of the list takes the session.
        Row {
            list: &[("tcp", Low), ("dns", High)],
            down: &[],
            takes: "dns",
        },
        // The cost class, not the order of the list.
        Row {
            list: &[("dns", High), ("tcp", Low), ("poll", Medium)],
            down: &[],
            takes: "tcp",
        },
        // A cheaper carrier that is down: the next one.
        Row {
            list: &[("dns", High), ("tcp", Low), ("poll", Medium)],
            down: &["tcp"],
            takes: "poll",
        },
    ];
    for (n, row) in rows.iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let window = RESUME_WINDOW;
        let stands: Vec<Arc<Stand>> = row
            .list
            .iter()
            .map(|(name, cost)| Stand::new(name, *cost))
            .collect();
        let path = |name: &str| {
            dir.path()
                .join(format!("{name}.sock"))
                .display()
                .to_string()
        };
        let (far_say, far_lines) = lines();
        let gate = Gate::new(window, far_say);
        let (links, mut new_links) = mpsc::unbounded_channel::<(Link, Arc<Status>)>();
        for stand in &stands {
            let mut door = link::listen(&**stand, &path(stand.name)).await.unwrap();
            let (gate, links, name) = (gate.clone(), links.clone(), stand.name);
            tokio::spawn(async move {
                while let Ok(accepted) = door.accept_io().await {
                    let (gate, links) = (gate.clone(), links.clone());
                    tokio::spawn(async move {
                        let taken = gate.accept(name, accepted.io, Settings::default()).await;
                        if let Ok(Some(new)) = taken {
                            let _ = links.send(new);
                        }
                    });
                }
            });
        }
        let rungs = stands
            .iter()
            .map(|s| Rung::new(s.name, &path(s.name), s.clone() as Arc<dyn Carrier>))
            .collect();
        let (say, said) = lines();
        let ladder = Ladder::new(rungs, window, say).unwrap();
        let status = ladder.status();
        let session = ladder::dial(ladder, window, Settings::default())
            .await
            .unwrap();
        let (listener, far_status) = timeout(LIMIT, new_links.recv()).await.unwrap().unwrap();
        echo(Arc::new(listener));
        let first = &stands[0];
        let data = pseudo_random(MIB, 99 + n as u32);
        let cut = || {
            for stand in &stands {
                if row.down.contains(&stand.name) {
                    stand.down.store(true, Ordering::SeqCst);
                }
            }
            let _ = first.cut.send(());
        };
        let got = timeout(LIMIT, round_trip(session.link(), &data, MIB / 4, cut))
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "row {n}: the bytes did not come through: {:?}",
                    said.lock().unwrap()
                )
            });
        let said = said.lock().unwrap().clone();
        assert_eq!(got.len(), MIB, "row {n}");
        assert_eq!(sha256(&got), sha256(&data), "row {n}: the digest differs");
        assert!(session.link().ended().is_none(), "row {n}: the link ended");
        // No new session: the far end started one, and the link goes on.
        assert_eq!(gate.started(), 1, "row {n}");
        assert!(new_links.try_recv().is_err(), "row {n}: a second session");
        assert!(gate.far().lost() > 0, "row {n}: the carrier was not cut");
        // The status and the log name the handover, at each end.
        let from = first.name;
        assert_eq!(status.carrier(), row.takes, "row {n}: {said:?}");
        assert_eq!(status.handovers(), 1, "row {n}: {said:?}");
        let json = status.json();
        assert_eq!(json["carrier"], row.takes, "row {n}");
        assert_eq!(json["window_s"], 600, "row {n}");
        let handover = format!("link: handover from {from} to {} after ", row.takes);
        let line = said.iter().find(|l| l.starts_with(&handover));
        let line = line.unwrap_or_else(|| panic!("row {n}: no handover line: {said:?}"));
        assert!(line.ends_with("bytes sent again"), "row {n}: {line}");
        assert_eq!(json["last_handover"], line.as_str(), "row {n}");
        assert_eq!(
            far_status.carrier(),
            row.takes,
            "row {n}: {:?}",
            far_lines.lock().unwrap()
        );
        assert_eq!(far_status.handovers(), 1, "row {n}");
        // A carrier that was down was never dialed again.
        for stand in &stands[1..] {
            if row.down.contains(&stand.name) {
                assert_eq!(
                    stand.dials.load(Ordering::SeqCst),
                    0,
                    "row {n}: {}",
                    stand.name
                );
            }
        }
        let finished = timeout(LIMIT, async {
            session.link().close().await;
            session.finish().await
        });
        finished.await.unwrap().unwrap();
    }
}
