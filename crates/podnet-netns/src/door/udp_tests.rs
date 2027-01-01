use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_core::{
    BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, SystemDatagrams, Target,
};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UdpSocket;
use tokio::time::Instant;

use super::super::Door;

/// A dialer with datagrams over a socket of this host (no TCP).
struct Udp {
    refuse: Option<Class>,
    /// The address of the socket that `datagrams` made last.
    local: Mutex<Option<SocketAddr>>,
    /// The names that the way was asked for.
    asked: AtomicUsize,
    /// The way has no resolver for UDP.
    nameless: std::sync::atomic::AtomicBool,
}

impl Udp {
    fn new(refuse: Option<Class>) -> Arc<Udp> {
        Arc::new(Udp {
            refuse,
            local: Mutex::new(None),
            asked: AtomicUsize::new(0),
            nameless: Default::default(),
        })
    }
}

impl Dial for Udp {
    fn label(&self) -> String {
        "udp".into()
    }

    fn dial<'a>(
        &'a self,
        _target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { Err(Failure::new(Stage::Connect, Class::Usage, "no TCP")) })
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            if let Some(class) = self.refuse {
                return Err(Failure::new(Stage::Connect, class, "no datagrams"));
            }
            let socket = SystemDatagrams::bind("127.0.0.1:0".parse().unwrap())
                .await
                .map_err(|e| Failure::new(Stage::Connect, Class::Unavailable, e.to_string()))?;
            *self.local.lock().unwrap() = socket.socket().local_addr().ok();
            Ok(Arc::new(socket) as Arc<dyn Datagrams>)
        })
    }

    /// The far end knows one name, which no other resolver has.
    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let asked = self.asked.fetch_add(1, Ordering::Relaxed);
            let Target::Name { host, port } = target else {
                panic!("{target}")
            };
            if self.nameless.load(Ordering::Relaxed) {
                return Err(Failure::new(Stage::Connect, Class::Unsupported, "no names"));
            }
            if host == "silent.test" {
                std::future::pending::<()>().await;
            }
            if host != "far.invalid" && (host != "later.test" || asked == 0) {
                return Err(Failure::new(Stage::Dns, Class::NotFound, "no name"));
            }
            let addr = SocketAddr::from(([127, 0, 0, 1], *port));
            Ok((self.datagrams().await?, vec![addr]))
        })
    }
}

/// A UDP echo server: it answers `re:` and the payload, and counts the
/// datagrams that it got.
async fn echo() -> (SocketAddr, Arc<AtomicUsize>) {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = socket.recv_from(&mut buf).await {
            seen.fetch_add(1, Ordering::Relaxed);
            let mut out = b"re:".to_vec();
            out.extend_from_slice(&buf[..n]);
            let _ = socket.send_to(&out, from).await;
        }
    });
    (addr, count)
}

/// The SOCKS5 header of a datagram to `to`.
fn wrap(to: SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 1];
    let SocketAddr::V4(v4) = to else {
        unreachable!("the tests use IPv4")
    };
    out.extend_from_slice(&v4.ip().octets());
    out.extend_from_slice(&to.port().to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// The greeting and the UDP ASSOCIATE request; the reply.
async fn associate<S>(client: &mut S) -> Vec<u8>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut method = [0u8; 2];
    client.read_exact(&mut method).await.unwrap();
    client
        .write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .unwrap();
    let mut reply = [0u8; 10];
    client.read_exact(&mut reply).await.unwrap();
    reply.to_vec()
}

fn bound_of(reply: &[u8]) -> SocketAddr {
    assert_eq!(&reply[..4], &[5, 0, 0, 1], "{reply:?}");
    SocketAddr::from((
        [reply[4], reply[5], reply[6], reply[7]],
        u16::from_be_bytes([reply[8], reply[9]]),
    ))
}

async fn answer(client: &UdpSocket, wait: Duration) -> Option<Vec<u8>> {
    let mut buf = [0u8; 2048];
    match tokio::time::timeout(wait, client.recv_from(&mut buf)).await {
        Ok(Ok((n, _))) => Some(buf[..n].to_vec()),
        _ => None,
    }
}

/// A name that got no address in time holds the other datagrams one time, not at each
/// of its datagrams.
#[tokio::test]
async fn a_dead_name_holds_the_association_one_time() {
    pod_testkit::need_loopback!();
    let (server, _) = echo().await;
    let way = Udp::new(None);
    let door = Arc::new(Door::new(way.clone()).with_names(way.clone()));
    let (mut control, stream) = tokio::io::duplex(4096);
    door.spawn(stream);
    let bound = bound_of(&associate(&mut control).await);
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut dead = vec![0, 0, 0, 3, 11];
    dead.extend_from_slice(b"silent.test\0\x07x");
    let start = Instant::now();
    for _ in 0..4 {
        client.send_to(&dead, bound).await.unwrap();
    }
    client.send_to(&wrap(server, b"one"), bound).await.unwrap();
    let got = answer(&client, Duration::from_secs(60)).await;
    assert_eq!(got, Some(wrap(server, b"re:one")));
    assert_eq!(way.asked.load(Ordering::Relaxed), 1);
    assert!(start.elapsed() < Duration::from_secs(9));
}

/// A name that fails one time and then has an address gets its datagrams through after
/// about a second, with one more question.
#[tokio::test]
async fn a_name_that_comes_back_is_asked_again_soon() {
    pod_testkit::need_loopback!();
    let (server, _) = echo().await;
    let way = Udp::new(None);
    let door = Arc::new(Door::new(way.clone()).with_names(way.clone()));
    let (mut control, stream) = tokio::io::duplex(4096);
    door.spawn(stream);
    let bound = bound_of(&associate(&mut control).await);
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut later = vec![0, 0, 0, 3, 10];
    later.extend_from_slice(b"later.test");
    later.extend_from_slice(&server.port().to_be_bytes());
    later.push(b'x');
    let start = Instant::now();
    let got = loop {
        client.send_to(&later, bound).await.unwrap();
        if let Some(got) = answer(&client, Duration::from_millis(100)).await {
            break got;
        }
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "the name stays dead"
        );
    };
    assert_eq!(got, wrap(server, b"re:x"));
    assert_eq!(way.asked.load(Ordering::Relaxed), 2);
}

/// A door whose way resolves asks no resolver of this host: a name that only this
/// host knows gets no datagram, and the way is asked one time for its own name. With no
/// such way, and with one that has no resolver, this host gives the address.
#[tokio::test]
async fn a_name_in_a_datagram_resolves_on_the_way() {
    pod_testkit::need_loopback!();
    for (row, answers, asks) in [
        ("resolves", ["far.invalid"; 2], 2),
        ("has no resolver", ["localhost"; 2], 2),
        ("no way", ["localhost"; 2], 0),
    ] {
        let (server, count) = echo().await;
        let on_way = row == "resolves";
        let way = Udp::new(None);
        way.nameless.store(!on_way, Ordering::Relaxed);
        let door = Door::new(way.clone());
        let door = Arc::new(match row {
            "no way" => door,
            _ => door.with_names(way.clone()),
        });
        let (mut control, stream) = tokio::io::duplex(4096);
        door.spawn(stream);
        let bound = bound_of(&associate(&mut control).await);
        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let named = |name: &str| {
            let mut out = vec![0, 0, 0, 3, name.len() as u8];
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&server.port().to_be_bytes());
            out.push(b'x');
            out
        };
        let other = if on_way { "localhost" } else { "far.invalid" };
        let sent = match on_way {
            true => &[other, answers[0], answers[1]][..],
            false => &answers,
        };
        for name in sent {
            client.send_to(&named(name), bound).await.unwrap();
        }
        for name in answers {
            let got = answer(&client, Duration::from_secs(20)).await;
            assert_eq!(got, Some(wrap(server, b"re:x")), "{name}");
        }
        assert_eq!(count.load(Ordering::Relaxed), 2, "{row}");
        assert_eq!(way.asked.load(Ordering::Relaxed), asks, "{row}");
    }
}

/// T-098: UDP ASSOCIATE over the datagrams of the dialer. The client sends
/// SOCKS5 datagrams to the BND address and gets the answers wrapped; a
/// stranger and a fragment are dropped; the end of the control stream ends
/// the association.
#[tokio::test]
async fn front_door_udp_associate_carries_datagrams() {
    pod_testkit::need_loopback!();
    let (server, count) = echo().await;
    let door = Arc::new(Door::new(Udp::new(None)));
    let (mut control, stream) = tokio::io::duplex(4096);
    door.clone().spawn(stream);
    let bound = bound_of(&associate(&mut control).await);
    assert!(bound.ip().is_loopback(), "{bound}");
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client.send_to(&wrap(server, b"one"), bound).await.unwrap();
    let got = answer(&client, Duration::from_secs(5))
        .await
        .expect("an answer");
    assert_eq!(got, wrap(server, b"re:one"));
    // A fragment (FRAG not zero) is dropped.
    let mut fragment = wrap(server, b"frag");
    fragment[2] = 1;
    client.send_to(&fragment, bound).await.unwrap();
    // Another source than the client is not relayed.
    let stranger = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    stranger
        .send_to(&wrap(server, b"stranger"), bound)
        .await
        .unwrap();
    assert!(answer(&stranger, Duration::from_millis(300))
        .await
        .is_none());
    assert!(answer(&client, Duration::from_millis(100)).await.is_none());
    assert_eq!(count.load(Ordering::Relaxed), 1, "only the first datagram");
    // The client still works after the dropped ones.
    client.send_to(&wrap(server, b"two"), bound).await.unwrap();
    let got = answer(&client, Duration::from_secs(5))
        .await
        .expect("an answer");
    assert_eq!(got, wrap(server, b"re:two"));
    // The end of the control stream ends the association.
    drop(control);
    tokio::time::sleep(Duration::from_millis(200)).await;
    client
        .send_to(&wrap(server, b"three"), bound)
        .await
        .unwrap();
    assert!(answer(&client, Duration::from_millis(300)).await.is_none());
    assert_eq!(count.load(Ordering::Relaxed), 2);
}

/// T-098: an answer from an address that the client sent nothing to is not
/// relayed back.
#[tokio::test]
async fn front_door_udp_associate_relays_answers_from_known_peers_only() {
    pod_testkit::need_loopback!();
    let (server, _) = echo().await;
    let udp = Udp::new(None);
    let door = Arc::new(Door::new(udp.clone()));
    let (mut control, stream) = tokio::io::duplex(4096);
    door.clone().spawn(stream);
    let bound = bound_of(&associate(&mut control).await);
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client.send_to(&wrap(server, b"hi"), bound).await.unwrap();
    assert!(answer(&client, Duration::from_secs(5)).await.is_some());
    // A host that the client sent nothing to writes to the socket of the
    // way: the relay drops it.
    let local = udp.local.lock().unwrap().expect("the socket of the way");
    let other = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    other.send_to(b"unasked", local).await.unwrap();
    assert!(answer(&client, Duration::from_millis(300)).await.is_none());
    // The known peer still gets through.
    client
        .send_to(&wrap(server, b"again"), bound)
        .await
        .unwrap();
    assert_eq!(
        answer(&client, Duration::from_secs(5)).await,
        Some(wrap(server, b"re:again"))
    );
}

/// T-098: a dialer with no datagrams gives "command not supported"; a
/// dialer that the kill switch refuses gives "not allowed".
#[tokio::test]
async fn front_door_udp_associate_replies_for_a_way_with_no_datagrams() {
    for (class, code) in [(Class::Unavailable, 0x07), (Class::Policy, 0x02)] {
        let door = Arc::new(Door::new(Udp::new(Some(class))));
        let (mut client, server) = tokio::io::duplex(4096);
        door.clone().spawn(server);
        client.write_all(&[5, 1, 0]).await.unwrap();
        let mut method = [0u8; 2];
        client.read_exact(&mut method).await.unwrap();
        client
            .write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap();
        let mut out = Vec::new();
        client.read_to_end(&mut out).await.unwrap();
        assert_eq!(out[1], code, "{class:?}: {out:?}");
    }
}

/// The greeting and the command 0x83 (UDP in the stream); the reply.
async fn in_stream_open<S>(client: &mut S) -> Vec<u8>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut method = [0u8; 2];
    client.read_exact(&mut method).await.unwrap();
    client
        .write_all(&[5, 0x83, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .unwrap();
    let mut reply = [0u8; 10];
    client.read_exact(&mut reply).await.unwrap();
    reply.to_vec()
}

async fn put_frame<S: tokio::io::AsyncWrite + Unpin>(client: &mut S, datagram: &[u8]) {
    let len = u16::try_from(datagram.len()).unwrap();
    client.write_all(&len.to_be_bytes()).await.unwrap();
    client.write_all(datagram).await.unwrap();
}

async fn get_frame<S: tokio::io::AsyncRead + Unpin>(client: &mut S) -> Option<Vec<u8>> {
    let read = async {
        let mut len = [0u8; 2];
        client.read_exact(&mut len).await.ok()?;
        let mut datagram = vec![0u8; usize::from(u16::from_be_bytes(len))];
        client.read_exact(&mut datagram).await.ok()?;
        Some(datagram)
    };
    tokio::time::timeout(Duration::from_secs(5), read)
        .await
        .ok()
        .flatten()
}

/// T-329: UDP in the stream carries the datagrams as frames on the control
/// stream; a fragment is dropped; an unasked answer is not relayed; two
/// frames in one write are both served; the end of the stream ends it.
#[tokio::test]
async fn front_door_udp_in_stream_carries_frames() {
    pod_testkit::need_loopback!();
    let (server, count) = echo().await;
    let udp = Udp::new(None);
    let door = Arc::new(Door::new(udp.clone()).with_udp_in_stream());
    let (mut client, stream) = tokio::io::duplex(8192);
    door.clone().spawn(stream);
    assert_eq!(
        in_stream_open(&mut client).await,
        [5, 0, 0, 1, 0, 0, 0, 0, 0, 0]
    );
    put_frame(&mut client, &wrap(server, b"one")).await;
    assert_eq!(get_frame(&mut client).await, Some(wrap(server, b"re:one")));
    // A fragment is dropped, and a frame in two writes is joined.
    let mut fragment = wrap(server, b"frag");
    fragment[2] = 1;
    put_frame(&mut client, &fragment).await;
    let whole = wrap(server, b"split");
    let len = u16::try_from(whole.len()).unwrap().to_be_bytes();
    client.write_all(&len[..1]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    client.write_all(&len[1..]).await.unwrap();
    client.write_all(&whole[..3]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    client.write_all(&whole[3..]).await.unwrap();
    assert_eq!(
        get_frame(&mut client).await,
        Some(wrap(server, b"re:split"))
    );
    // An answer of a host that the client sent nothing to is dropped.
    let local = udp.local.lock().unwrap().expect("the socket of the way");
    let other = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    other.send_to(b"unasked", local).await.unwrap();
    put_frame(&mut client, &wrap(server, b"two")).await;
    assert_eq!(get_frame(&mut client).await, Some(wrap(server, b"re:two")));
    assert_eq!(count.load(Ordering::Relaxed), 3, "the fragment never left");
    drop(client);
}

/// T-329: a door with no switch refuses 0x83; a way with no datagrams gives
/// 0x07.
#[tokio::test]
async fn front_door_udp_in_stream_replies_for_a_door_that_refuses() {
    let plain = Arc::new(Door::new(Udp::new(None)));
    let none = Arc::new(Door::new(Udp::new(Some(Class::Unavailable))).with_udp_in_stream());
    for door in [plain, none] {
        let (mut client, server) = tokio::io::duplex(4096);
        door.clone().spawn(server);
        client.write_all(&[5, 1, 0]).await.unwrap();
        let mut method = [0u8; 2];
        client.read_exact(&mut method).await.unwrap();
        client
            .write_all(&[5, 0x83, 0, 1, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap();
        let mut out = Vec::new();
        client.read_to_end(&mut out).await.unwrap();
        assert_eq!(out[1], 0x07, "{out:?}");
    }
}

#[test]
fn door_udp_name_takes_the_family_of_the_socket() {
    let v6: SocketAddr = "[::1]:53".parse().unwrap();
    let v4: SocketAddr = "127.0.0.1:53".parse().unwrap();
    let found = [v6, v4];
    let any4: SocketAddr = "0.0.0.0:0".parse().unwrap();
    let any6: SocketAddr = "[::]:0".parse().unwrap();
    let one6: SocketAddr = "[fd00::1]:0".parse().unwrap();
    assert_eq!(super::pick(&found, Some(any4)), Some(v4));
    assert_eq!(super::pick(&found, Some(any6)), Some(v6));
    assert_eq!(super::pick(&[v4, v6], Some(one6)), Some(v6));
    assert_eq!(super::pick(&[v6], Some(any4)), Some(v6));
    assert_eq!(super::pick(&found, None), Some(v6));
    assert_eq!(super::pick(&[], Some(any4)), None);
}
