//! The ends of a flow between Linux peers that is reset (T-1041, T-1042): the guest and its
//! target have sockets of the kernel, in a network namespace with a TUN device for
//! each of them. The host can refuse the namespace: the test then says so.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::os::fd::AsRawFd as _;
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::{NetStack, StackConfig};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpSocket, TcpStream};

use super::alive::Limits;
use super::alive_tests::{ms, Wire};
use super::kit::*;
use super::{Opened, RouterGuest};
use crate::network::{BoxFuture, Connected, Dial, Failure, Target, Way};
use crate::router::kernel::netkit::{addr, default_via, up};
use crate::router::kernel::tests::{rerun_in_namespace, INNER};
use crate::router::{parse, Router};

type End = Result<(), io::ErrorKind>;
const RESET: End = Err(io::ErrorKind::ConnectionReset);
/// An address outside the namespace: the packets go to the router.
const FAR: &str = "93.184.216.34";
/// The target behind the tunnel.
const TARGET: &str = "10.9.0.1";

/// Run the test `name` with the kernel of this host as the guest at `guest0`.
fn linux<F: Future<Output = ()>>(name: &str, run: impl FnOnce(Opened) -> F) {
    if std::env::var_os(INNER).is_none() {
        rerun_in_namespace(module_path!(), name);
        return;
    }
    let fd = match super::wire::open_tun("guest0") {
        Ok(fd) => fd,
        Err(e) => {
            println!("skip: no TUN device ({e})");
            return;
        }
    };
    up("lo");
    addr("guest0", GUEST.parse().unwrap(), 24);
    up("guest0");
    default_via("10.66.0.1".parse().unwrap(), "guest0");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(Opened::Packets(fd)));
}

/// A router with the guest at `opened`, over `way`.
fn route(way: Arc<dyn Dial>, opened: Opened, keys: &str, limits: Limits) -> Arc<RouterGuest> {
    let file = format!(
        "networks:\n  a: direct\nguests:\n  - wire: tun:guest0\n    net: 10.66.0.0/24\n    via: a\n{keys}"
    );
    let ways = [("a".to_string(), Way::destination(way))].into();
    let router = Router::build(&parse(&file).unwrap(), ways).unwrap();
    let guest = router.guests[0].clone();
    guest.alive.set(limits).unwrap();
    tokio::spawn(guest.clone().serve(opened));
    guest
}

/// A way through a stack of its own, as WARP and `wg:` have it. The port 443 gives the
/// reset of the stream; each other port has none, as a proxy.
struct Tunnel(NetStack, SocketAddr);

impl Dial for Tunnel {
    fn label(&self) -> String {
        "tunnel".into()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let mut stream = self.0.connect(self.1).await.unwrap();
            stream.established().await.unwrap();
            let handle = stream.reset_handle();
            let mut conn = Connected::new(Box::new(stream));
            if target.port() == 443 {
                conn.reset = Some(Arc::new(move || handle.reset_when_sent()));
            }
            Ok(conn)
        })
    }
}

fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

/// Send `data`, wait until the router has it, and abort or close.
async fn sends(mut from: TcpStream, data: Vec<u8>, aborts: bool) {
    from.write_all(&data).await.unwrap();
    if aborts {
        let limit = Duration::from_secs(30);
        podnet_netns::flows::reset_after_the_last_byte(from.as_raw_fd(), limit).await;
    }
}

/// Read slowly until `sender` is done, stand still for `stall`, and read to the end.
async fn reads_late(
    to: &mut TcpStream,
    sender: tokio::task::JoinHandle<()>,
    stall: u64,
) -> (Vec<u8>, End) {
    let (mut got, mut buf) = (Vec::new(), vec![0u8; 16 * 1024]);
    while !sender.is_finished() {
        ms(5).await;
        match to.try_read(&mut buf) {
            Ok(n) => got.extend(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return (got, Err(e.kind())),
        }
    }
    sender.await.unwrap();
    ms(stall).await;
    let end = within(30, "the end", to.read_to_end(&mut got)).await;
    (got, end.map(|_| ()).map_err(|e| e.kind()))
}

fn small() -> TcpSocket {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(16 * 1024).unwrap();
    socket
}

/// A guest that aborts gives the target behind a tunnel each byte and then a reset. A
/// way with no reset gives a clean end, and the guest counts it. A close is a clean
/// end, and no count.
#[test]
fn a_reset_of_the_guest_crosses_a_tunnel_and_else_it_counts() {
    linux(
        "a_reset_of_the_guest_crosses_a_tunnel_and_else_it_counts",
        |opened| async {
            let fd = super::wire::open_tun("target0").unwrap();
            addr("target0", TARGET.parse().unwrap(), 24);
            up("target0");
            let stack = NetStack::over_link(StackConfig {
                local_v4: "10.9.0.2".parse().unwrap(),
                ..guest_config()
            });
            let _wire = Wire(join(&stack, fd));
            let socket = small();
            socket.bind(at(TARGET, 0)).unwrap();
            let target = socket.listen(8).unwrap();
            let way = Tunnel(stack, target.local_addr().unwrap());
            let guest = route(Arc::new(way), opened, "", Limits::default());
            let (mut counted, mut faults) = (0, Vec::new());
            for (port, aborts, want) in [
                (443, true, RESET),
                (443, false, Ok(())),
                (80, true, Ok(())),
                (80, false, Ok(())),
            ] {
                for size in [0, 10, 1_000_000] {
                    let connects = TcpStream::connect(at(FAR, port));
                    let (upload, far) = within(5, "the flow", async {
                        tokio::join!(connects, target.accept())
                    })
                    .await;
                    let mut far = far.unwrap().0;
                    let sender = tokio::spawn(sends(upload.unwrap(), bytes(size), aborts));
                    let (got, end) = reads_late(&mut far, sender, 300).await;
                    counted += u64::from(aborts && want.is_ok());
                    let count = || {
                        let stats = &guest.stats.tcp_reset_unavailable;
                        stats.load(std::sync::atomic::Ordering::Relaxed)
                    };
                    // The flow counts after the end that the target got.
                    for _ in 0..200 {
                        if count() != counted {
                            ms(10).await;
                        }
                    }
                    if got != bytes(size) || end != want || count() != counted {
                        let got = got.len();
                        faults.push(format!(
                            "port {port}, aborts {aborts}: {got} of {size} bytes, {end:?}, count {} of {counted}",
                            count()
                        ));
                    }
                }
            }
            assert!(faults.is_empty(), "{}", faults.join("\n"));
        },
    );
}

/// A way to `0`, a socket of this host.
struct To(SocketAddr);

impl Dial for To {
    fn label(&self) -> String {
        "to".into()
    }

    fn dial<'a>(
        &'a self,
        _: &'a Target,
        late: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let to = Target::Addr(self.0);
            crate::dialers::Direct.dial(&to, late).await
        })
    }
}

/// A target that aborts, and a client of a published port that does: the program of the
/// guest stands still for longer than the linger of the router, and then gets each byte
/// and a reset. A close gives a clean end.
#[test]
fn a_guest_gets_each_byte_of_a_side_that_aborts_and_then_a_reset() {
    linux(
        "a_guest_gets_each_byte_of_a_side_that_aborts_and_then_a_reset",
        |opened| async {
            let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let socket = small();
            socket.bind(at(GUEST, 8080)).unwrap();
            let service = socket.listen(8).unwrap();
            let port = crate::test_host::own_port();
            let keys = format!("    publish:\n      - 127.0.0.1:{port}={GUEST}:8080\n");
            let limits = Limits {
                every: Duration::from_millis(200),
                gone: Duration::from_secs(20),
                linger: Duration::from_millis(500),
            };
            let way = Arc::new(To(target.local_addr().unwrap()));
            let guest = route(way, opened, &keys, limits);
            ms(100).await;
            let mut faults = Vec::new();
            for published in [false, true] {
                for aborts in [true, false] {
                    for size in [0, 10, 300_000, 3_000_000] {
                        let (mut reader, sender) = within(5, "the flow", async {
                            match published {
                                true => {
                                    let connects = TcpStream::connect(at("127.0.0.1", port));
                                    let (client, served) = tokio::join!(connects, service.accept());
                                    (served.unwrap().0, client.unwrap())
                                }
                                false => {
                                    let connects = small().connect(at(FAR, 443));
                                    let (near, far) = tokio::join!(connects, target.accept());
                                    (near.unwrap(), far.unwrap().0)
                                }
                            }
                        })
                        .await;
                        let sender = tokio::spawn(sends(sender, bytes(size), aborts));
                        let (got, end) = reads_late(&mut reader, sender, 2000).await;
                        let want = if aborts { RESET } else { Ok(()) };
                        if got != bytes(size) || end != want {
                            let got = got.len();
                            faults.push(format!(
                                "published {published}, aborts {aborts}: {got} of {size} bytes, {end:?}"
                            ));
                        }
                    }
                }
            }
            assert!(faults.is_empty(), "{}", faults.join("\n"));
            let stats = &guest.stats.tcp_reset_unavailable;
            assert_eq!(stats.load(std::sync::atomic::Ordering::Relaxed), 0);
        },
    );
}
