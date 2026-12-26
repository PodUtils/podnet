//! `warp tun` against the stand-in edge of `tests/warp_edge`, whose far end
//! is one network for all sessions.
//!
//! The first test needs no right: a userspace stack is the host, and a pair
//! of datagram sockets is its TUN. The second one runs the command on a real
//! TUN in a network namespace:
//!
//! ```sh
//! sudo unshare --net --mount cargo test -p podnet --test warp_tun -- --ignored
//! ```
//!
//! It skips when the host does not allow it.

#[path = "warp_tun/closed.rs"]
mod closed;
#[path = "warp_tun/names.rs"]
mod names;
mod test_host;
#[allow(dead_code)]
mod warp_edge;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pod_netstack::NetStack;
use pod_testkit::stand;
use podnet::warp::tun::firewall::Firewall;
use podnet::warp::tun::{keep, outside, Tun};
use podnet::warp::{live, MasqueOptions, WarpClient};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::time::timeout;

use warp_edge::{one_address, Edge, Network};

/// The address of the device in each record of the stand-in API.
const DEVICE: Ipv4Addr = Ipv4Addr::new(172, 16, 0, 2);
const SERVER: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 9);
const ECHO: u16 = 9007;
/// The limit of each wait. It is less than the 30 s after which the probe
/// alone sends the first packet of a session. (`pod-warp` tests the time of
/// the first packet on a paused clock.)
const LIMIT: Duration = Duration::from_secs(20);

/// The stand-in API and an edge with one network, whose port [`ECHO`] echoes.
async fn world() -> (stand::warp::Api, stand::Stand, Edge, Network) {
    let api = stand::warp::Api::new("", "192.0.2.1", "2001:db8::1");
    let served = stand::http(api.handler()).unwrap();
    let network = Network::new();
    let edge = Edge::start_network(api.clone(), network.clone()).await;
    api.serve_key(&edge.pem());
    let mut echo = network.stack.listen_any(ECHO).await.unwrap();
    tokio::spawn(async move {
        while let Ok(stream) = echo.accept().await {
            tokio::spawn(async move {
                let (mut read, mut write) = tokio::io::split(stream);
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    (api, served, edge, network)
}

async fn until(what: &str, limit: Duration, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "{what}: not in {limit:?}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// The session `n` is open, and sent its first packet.
async fn first_packet(edge: &Edge, n: usize) {
    until("a session", LIMIT, || edge.tunnels() == n).await;
    let before = edge.watch.first_packets.load(Ordering::SeqCst);
    assert!(before <= n);
    until("the first packet", LIMIT, || {
        edge.watch.first_packets.load(Ordering::SeqCst) == n
    })
    .await;
}

/// `text` there and back on an open connection.
async fn echo<S>(stream: &mut S, text: &[u8]) -> std::io::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut back = vec![0u8; text.len()];
    timeout(LIMIT, async {
        stream.write_all(text).await?;
        stream.read_exact(&mut back).await
    })
    .await??;
    assert_eq!(back, text);
    Ok(())
}

/// Whether the other device of the network gets the greeting of the server on
/// `port` of this device.
async fn reaches(network: &Network, port: u16) -> bool {
    let mut stream = network.member.connect((DEVICE, port)).await.unwrap();
    let greeting = timeout(Duration::from_secs(2), stream.read_u8()).await;
    matches!(greeting, Ok(Ok(b'k')))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_is_reachable_at_once_and_its_connections_outlive_a_session() {
    test_host::need_loopback!();
    let (_api, served, edge, network) = world().await;
    let dir = test_host::private_dir().unwrap();
    std::env::set_var("PODNET_WARP_API", format!("http://{}", served.addr()));
    std::env::set_var("PODNET_STATE_DIR", dir.path());
    let client = WarpClient::register_or_load(&dir.path().join("warp.json"))
        .await
        .unwrap()
        .with_masque(MasqueOptions {
            no_relay: true,
            endpoint: Some(edge.addr),
            ..MasqueOptions::default()
        });

    // The host: a stack with the address of the device, behind the TUN.
    let host = NetStack::over_link(one_address(DEVICE));
    let (ours, wire) = std::os::unix::net::UnixDatagram::pair().unwrap();
    wire.set_nonblocking(true).unwrap();
    let wire = Arc::new(tokio::net::UnixDatagram::from_std(wire).unwrap());
    let (link_in, link_out, to_tun) = (host.link_in(), host.link_out(), wire.clone());
    tokio::spawn(async move {
        loop {
            let _ = to_tun.send(&link_out.recv().await).await;
        }
    });
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        while let Ok(n) = wire.recv(&mut buf).await {
            link_in.push(buf[..n].to_vec());
        }
    });
    let mut tun = Tun::from_fd(ours.into(), "test0").unwrap();
    tun.address = Some(DEVICE);

    // With default routes, each door of the record stays outside the TUN.
    let (now, later) = outside::addresses(&client, None, false).await;
    assert_eq!(now, [edge.addr.ip()]);
    let doors: [IpAddr; 2] = ["192.0.2.1".parse().unwrap(), "2001:db8::1".parse().unwrap()];
    assert_eq!(later, doors);

    let firewall = Arc::new(Firewall::new(
        vec!["tcp:22".parse().unwrap()],
        vec![DEVICE.into()],
    ));
    let guard = firewall.clone();
    let session = client.connect_raw().await.unwrap();
    let running = tokio::spawn(async move {
        keep::keep(&tun, session, || client.connect_raw(), None, &guard).await;
    });
    first_packet(&edge, 1).await;

    // Another device reaches the open port, and no other one.
    for port in [22, 80] {
        let mut listener = host.listen_any(port).await.unwrap();
        tokio::spawn(async move {
            while let Ok(mut stream) = listener.accept().await {
                let _ = stream.write_all(b"k").await;
            }
        });
    }
    assert!(reaches(&network, 22).await, "port 22 is open");
    assert!(!reaches(&network, 80).await, "port 80 is closed");
    assert!(firewall.refused().closed > 0);

    // A session that is lost: the connection goes on in the next one.
    let mut open = host.connect((SERVER, ECHO)).await.unwrap();
    echo(&mut open, b"before").await.unwrap();
    edge.end_sessions();
    first_packet(&edge, 2).await;
    echo(&mut open, b"after").await.unwrap();
    assert_eq!(edge.watch.overlaps.load(Ordering::SeqCst), 0);

    // A renewal that is planned opens the new session before the old one ends,
    // with an open connection and with none. (`renew` tests the times.)
    live::set_max_age(Some(Duration::from_secs(20)));
    edge.end_sessions();
    first_packet(&edge, 3).await;
    first_packet(&edge, 4).await;
    assert_eq!(edge.watch.overlaps.load(Ordering::SeqCst), 1);
    echo(&mut open, b"fourth").await.unwrap();
    drop(open);
    first_packet(&edge, 5).await;
    assert_eq!(edge.watch.overlaps.load(Ordering::SeqCst), 2);
    running.abort();
}

/// The run of a shell command that must work, or `None`.
fn sh(script: &str) -> Option<String> {
    let out = Command::new("sh").arg("-c").arg(script).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    out.status.success().then_some(text)
}

struct Killed(Child);
impl Drop for Killed {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return;
        }
        let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        std::thread::sleep(Duration::from_millis(300));
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `podnet warp` in this network namespace, with the world of one test.
struct Host {
    api: String,
    dir: tempfile::TempDir,
}

impl Host {
    /// `None`: this host has no mount namespace of its own.
    fn new(served: &stand::Stand) -> Option<Host> {
        let host = Host::at(served);
        // The default routes change the resolver file, and a test the names.
        for (name, text) in [
            ("resolv.conf", "nameserver 192.0.2.53\n"),
            ("hosts", "127.0.0.1 localhost door.test\n"),
        ] {
            let path = host.dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            sh(&format!("mount --bind {} /etc/{name}", path.display()))?;
        }
        Some(host)
    }

    /// The host with the files of its namespace.
    fn at(served: &stand::Stand) -> Host {
        let dir = test_host::private_dir().unwrap();
        for name in ["state", "run"] {
            podnet::state::make_dirs(&dir.path().join(name)).unwrap();
        }
        let api = format!("http://{}", served.addr());
        Host { api, dir }
    }

    fn podnet(&self, door: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_podnet"));
        command
            .args(["warp", "--no-proxy", "--no-relay", "--identity"])
            .arg(self.dir.path().join("warp.json"))
            .args(["--masque-endpoint", door])
            .args(args)
            .env("PODNET_WARP_API", &self.api)
            .env("PODNET_STATE_DIR", self.dir.path().join("state"))
            .env("PODNET_RUN_DIR", self.dir.path().join("run"))
            .stdin(Stdio::null());
        command
    }

    fn start(&self, door: &str, args: &[&str]) -> Killed {
        let log = std::fs::File::create(self.dir.path().join("log")).unwrap();
        let mut command = self.podnet(door, args);
        command.stdout(log.try_clone().unwrap()).stderr(log);
        Killed(command.spawn().unwrap())
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("log")).unwrap()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        sh("umount /etc/resolv.conf; umount /etc/hosts");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs CAP_NET_ADMIN, /dev/net/tun and ip in an own network namespace (sudo unshare --net --mount)"]
async fn a_real_tun() {
    let ready = sh("command -v ip >/dev/null && test -c /dev/net/tun \
        && test -z \"$(ip -o link show | grep -v ' lo:')\" && ip link set lo up \
        && ip link add uplink type dummy && ip link set uplink up \
        && ip addr add 192.0.2.2/24 dev uplink \
        && ip route add default via 192.0.2.1 dev uplink");
    if ready.is_none() {
        eprintln!("skip: no ip, no CAP_NET_ADMIN, no /dev/net/tun or no own network namespace");
        return;
    }
    for default_route in [false, true] {
        if !is_closed_and_keeps_its_connections(default_route).await {
            eprintln!("skip: no mount namespace");
            return;
        }
    }
    a_renewal_does_not_go_into_its_own_tunnel().await;
}

/// Each mode of the routes: a TCP connection of the kernel goes on after the
/// session is lost, a port is closed until `--allow-in` opens it, and the
/// record of the instance says so.
async fn is_closed_and_keeps_its_connections(default_route: bool) -> bool {
    let (_api, served, edge, network) = world().await;
    let Some(host) = Host::new(&served) else {
        return false;
    };
    let door = edge.addr.to_string();
    let mut args = vec!["tun", "--name", "warp-tun"];
    args.extend(closed::RULES.iter().flat_map(|rule| ["--allow-in", rule]));
    args.extend(default_route.then_some("--default-route"));
    let child = host.start(&door, &args);
    first_packet(&edge, 1).await;
    if !default_route {
        sh(&format!("ip route add {SERVER}/32 dev podnet0")).unwrap();
    }
    let told = host.log();
    let line = format!(
        "podnet: inbound  open for {}; closed for each other new flow",
        closed::RULES.join(", ")
    );
    assert!(told.contains(&line), "{told}");

    // The servers of the host on each address, as Docker publishes them.
    let servers = [7022, 7023].map(|port| {
        tokio::spawn(async move {
            let server = tokio::net::TcpListener::bind(("0.0.0.0", port))
                .await
                .unwrap();
            while let Ok((mut stream, _)) = server.accept().await {
                let _ = stream.write_all(b"k").await;
            }
        })
    });
    // The answers go back into the TUN in each mode.
    let _ = sh("ip route add 100.96.0.0/12 dev podnet0");
    assert!(reaches(&network, 7022).await, "the open port");
    assert!(!reaches(&network, 7023).await, "the closed port");
    for server in servers {
        server.abort();
        let _ = server.await;
    }
    closed::each_flow_meets_its_rule(&network).await;

    let server: SocketAddr = (SERVER, ECHO).into();
    let mut stream = tokio::net::TcpStream::connect(server).await.unwrap();
    echo(&mut stream, b"before").await.unwrap();
    for n in 2..4 {
        edge.end_sessions();
        // Data in flight while no session is open.
        echo(&mut stream, b"x").await.unwrap();
        assert!(edge.tunnels() >= n);
        echo(&mut stream, b"after").await.unwrap();
    }

    // The count comes to the record in 5 s.
    let status = || {
        let out = host.podnet(&door, &["status", "--json"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let is_told = |line: &str| line.contains("tcp:7022") && !line.contains("\"refused\":0");
    until("the count of the refused packets", LIMIT, || {
        is_told(&status())
    })
    .await;
    drop(child);
    true
}

/// With default routes, a door that has no way outside the TUN is reached
/// through the old session. A planned renewal does not take such a session: it
/// would carry itself.
async fn a_renewal_does_not_go_into_its_own_tunnel() {
    let (_api, served, edge, network) = world().await;
    let host = Host::new(&served).unwrap();
    let hosts = host.dir.path().join("hosts");
    // A door of the network inside the tunnel. When a carrier comes, the name
    // of the door has its first address again.
    let inside = Arc::new(AtomicUsize::new(0));
    let mut listener = network.stack.listen_any(edge.addr.port()).await.unwrap();
    let (count, door, names) = (inside.clone(), edge.addr, hosts.clone());
    tokio::spawn(async move {
        while let Ok(mut carrier) = listener.accept().await {
            std::fs::write(&names, "127.0.0.1 localhost door.test\n").unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let mut outside = tokio::net::TcpStream::connect(door).await.unwrap();
            tokio::spawn(async move {
                let _ = tokio::io::copy_bidirectional(&mut carrier, &mut outside).await;
            });
        }
    });
    let door = format!("door.test:{}", edge.addr.port());
    let args = ["--session-max-age", "10", "tun", "--default-route"];
    let _child = host.start(&door, &args);
    // The door is outside: the new session opens before the old one ends.
    first_packet(&edge, 2).await;
    let taken = "a new WARP session takes the place of the old one";
    assert_eq!(host.log().matches(taken).count(), 1, "{}", host.log());
    assert_eq!(edge.watch.overlaps.load(Ordering::SeqCst), 1);

    std::fs::write(&hosts, "127.0.0.1 localhost\n203.0.113.77 door.test\n").unwrap();
    until("a carrier in the tunnel", LIMIT, || {
        inside.load(Ordering::SeqCst) == 1
    })
    .await;
    let refused = "goes into its own tunnel; the old one ends first";
    until("the look at the carrier", LIMIT, || {
        host.log().contains(refused) || host.log().matches(taken).count() > 1
    })
    .await;
    assert!(host.log().contains(refused), "{}", host.log());
    // The next session goes outside, and the host has its network.
    let server: SocketAddr = (SERVER, ECHO).into();
    let stream = timeout(LIMIT, tokio::net::TcpStream::connect(server)).await;
    let mut stream = stream.expect("a network").unwrap();
    echo(&mut stream, b"again").await.unwrap();
    assert_eq!(inside.load(Ordering::SeqCst), 1);
}
