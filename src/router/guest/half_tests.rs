//! T-1024. The end of an answer at a Linux guest on a TUN wire.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::os::fd::AsRawFd;
use std::time::Duration;

use pod_egress::standin::via::{self, Face, Mode, Plan};
use podnet_netns::dns;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::sleep;

use super::{kit, wire, Opened};
use crate::router::kernel::netkit::{addr, default_via, up};
use crate::router::kernel::tests::{rerun_in_namespace, INNER};
use crate::router::{parse, Router};

const CLOSE_WAIT: u8 = 8;
const CLOSED: u8 = 7;
const LARGE: usize = 12 * 1024 * 1024;
const SMALL: usize = 4096;

#[derive(Debug, Copy, Clone, PartialEq)]
enum Reader {
    Now,
    Late,
    AtEnd,
    Sends,
}

#[derive(Debug, Copy, Clone, PartialEq)]
enum End {
    Fin,
    Reset,
    EarlyReset,
}

fn state(s: &TcpStream) -> u8 {
    let mut value = 0u8;
    let mut len: libc::socklen_t = 1;
    // SAFETY: TCP_INFO starts with the state. The buffer has one byte.
    let rc = unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::IPPROTO_TCP,
            libc::TCP_INFO,
            (&raw mut value).cast(),
            &mut len,
        )
    };
    assert_eq!(rc, 0);
    value
}

fn waiting(s: &TcpStream) -> usize {
    let mut bytes: libc::c_int = 0;
    // SAFETY: FIONREAD writes one int to a live variable.
    assert_eq!(
        unsafe { libc::ioctl(s.as_raw_fd(), libc::FIONREAD, &mut bytes) },
        0
    );
    bytes as usize
}

async fn row(
    listener: &TcpListener,
    to: SocketAddr,
    proxy: bool,
    data: &[u8],
    reader: Reader,
    end: End,
) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(65536).unwrap();
    let (guest, far) = tokio::join!(socket.connect(to), listener.accept());
    let mut guest = guest.unwrap();
    let (mut far, _) = far.unwrap();
    let mut got = Vec::new();
    if reader == Reader::Sends && end != End::Fin {
        // A reset closes both sides. Send while the connection is open.
        guest.write_all(b"more").await.unwrap();
        let mut request = [0; 4];
        far.read_exact(&mut request).await.unwrap();
        assert_eq!(&request, b"more");
    }
    // A closed window stops the FIN too. For a large answer, leave the
    // last part in the kernel until the end comes.
    let keep = if reader == Reader::AtEnd {
        data.len().min(SMALL)
    } else {
        0
    };
    let (ready, queued) = tokio::sync::oneshot::channel();
    let send = async {
        far.write_all(data).await.unwrap();
        if end == End::Fin {
            far.shutdown().await.unwrap();
            let mut more = Vec::new();
            far.read_to_end(&mut more).await.unwrap();
            assert_eq!(
                more,
                if reader == Reader::Sends {
                    b"more".to_vec()
                } else {
                    vec![]
                }
            );
        } else {
            // T-1042 covers a reset that overtakes bytes. Test both orders.
            if end == End::Reset {
                queued.await.unwrap();
            }
            podnet_netns::flows::reset_after_the_last_byte(far.as_raw_fd(), Duration::from_secs(5))
                .await;
            drop(far);
        }
    };
    let receive = async {
        if reader == Reader::Late {
            sleep(Duration::from_millis(150)).await;
        }
        if end == End::Reset || reader == Reader::AtEnd {
            got.resize(data.len() - keep, 0);
            guest.read_exact(&mut got).await.unwrap();
            while waiting(&guest) < keep {
                sleep(Duration::from_millis(2)).await;
            }
            let _ = ready.send(());
        }
        if reader == Reader::AtEnd {
            // A proxy closes its tunnel when its origin resets.
            let want = if proxy || end == End::Fin {
                CLOSE_WAIT
            } else {
                CLOSED
            };
            while state(&guest) != want {
                sleep(Duration::from_millis(2)).await;
            }
        }
        let result = guest.read_to_end(&mut got).await.map_err(|e| e.kind());
        assert!(data.starts_with(&got), "wrong answer");
        if end == End::EarlyReset {
            eprintln!("{} of {} bytes before reset", got.len(), data.len());
        } else {
            assert_eq!(got.len(), data.len(), "{result:?}");
        }
        if end == End::Fin || proxy {
            result.unwrap();
            assert_eq!(state(&guest), CLOSE_WAIT);
            if reader == Reader::Sends && end == End::Fin {
                guest.write_all(b"more").await.unwrap();
            }
            guest.shutdown().await.unwrap();
        } else {
            assert_eq!(result, Err(ErrorKind::ConnectionReset));
            assert_eq!(state(&guest), CLOSED);
        }
    };
    tokio::join!(send, receive);
}

async fn table(opened: Opened) {
    // The direct address belongs to lo in this namespace. Both names
    // get fake addresses on the wire.
    let listener = TcpListener::bind("93.184.216.34:0").await.unwrap();
    let origin = listener.local_addr().unwrap();
    let proxy = via::serve(
        Face::Plain,
        Plan {
            mode: Mode::NamesOnly,
            names: vec![("via.test".into(), origin)],
            ..Plan::new()
        },
    )
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    std::fs::write(&rules, "domain:via.test=p\n").unwrap();
    let file = format!("networks:\n  a: direct\n  p: http://127.0.0.1:{}\nguests:\n  - wire: tun:t1024\n    net: 10.66.0.0/24\n    via: a\n    block_host: false\n    dns: fake\n    rules: {}\n", proxy.port, rules.display());
    let router = Router::up(&parse(&file).unwrap()).await.unwrap();
    let guest = router.guests[0].clone();
    guest.set_resolver(kit::names());
    let policy = router.live.guests.policy(0);
    let task = tokio::spawn(guest.serve_with(opened, policy.clone()));
    let bytes: Vec<_> = (0..LARGE).map(|n| (n % 251) as u8).collect();
    for (name, via) in [("public.test", false), ("via.test", true)] {
        let q = dns::build_query(1, name, dns::TYPE_A).unwrap();
        let fake = dns::parse_answers(&policy.answer(&q).unwrap()).unwrap()[0];
        let to = SocketAddr::new(fake, origin.port());
        for end in [End::Fin, End::Reset, End::EarlyReset] {
            for n in [0, 1, SMALL, LARGE] {
                for reader in [Reader::Now, Reader::Late, Reader::AtEnd, Reader::Sends] {
                    // Also check the direct reset with bytes still in transit.
                    // A full receive window can stop the origin before the reset.
                    if end == End::EarlyReset && (via || reader != Reader::Late) {
                        continue;
                    }
                    let case = format!("{name} {end:?} {n} {reader:?}");
                    eprintln!("{case}");
                    // Allow 1 MiB/s on a debug build and 8 s for the
                    // handshake, delayed ACKs, the pause and the end.
                    kit::within(20, &case, row(&listener, to, via, &bytes[..n], reader, end)).await;
                }
            }
        }
    }
    assert_eq!(proxy.seen.connects().len(), 32);
    let q = dns::build_query(1, "public.test", dns::TYPE_A).unwrap();
    let fake = dns::parse_answers(&policy.answer(&q).unwrap()).unwrap()[0];
    let to = SocketAddr::new(fake, origin.port());
    kit::within(20, "the status", status(&router, &listener, to)).await;
    task.abort();
}

/// The status counts a flow whose far side ended while the program of the guest
/// goes on, with its age, until the program ends too.
async fn status(router: &Router, listener: &TcpListener, to: SocketAddr) {
    let flows = || router.status()["guests"][0]["flows"].clone();
    let count = |want: u64| async move {
        while router.status()["guests"][0]["flows"]["half_closed"] != want {
            sleep(Duration::from_millis(20)).await;
        }
    };
    count(0).await;
    assert!(flows()["half_closed_oldest"].is_null(), "{}", flows());
    let (guest, far) = tokio::join!(TcpStream::connect(to), listener.accept());
    let (mut guest, mut far) = (guest.unwrap(), far.unwrap().0);
    far.write_all(b"x").await.unwrap();
    far.shutdown().await.unwrap();
    let mut got = Vec::new();
    guest.read_to_end(&mut got).await.unwrap();
    assert_eq!((got.as_slice(), state(&guest)), (&b"x"[..], CLOSE_WAIT));
    count(1).await;
    sleep(Duration::from_millis(1200)).await;
    assert!(
        flows()["half_closed_oldest"].as_u64() >= Some(1),
        "{}",
        flows()
    );
    guest.shutdown().await.unwrap();
    far.read_to_end(&mut got).await.unwrap();
    count(0).await;
}

#[test]
fn guest_wire_half_close() {
    if std::env::var_os(INNER).is_none() {
        rerun_in_namespace(module_path!(), "guest_wire_half_close");
        return;
    }
    let fd = match wire::open_tun("t1024") {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("skip: cannot open the TUN device ({e})");
            return;
        }
    };
    up("lo");
    addr("lo", "93.184.216.34".parse().unwrap(), 32);
    addr("t1024", kit::GUEST.parse().unwrap(), 24);
    up("t1024");
    default_via("10.66.0.1".parse().unwrap(), "t1024");
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(table(Opened::Packets(fd)));
}
