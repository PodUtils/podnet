use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::super::guest::kit::{within, Fake, Names};
use super::super::*;
use crate::network::{BoxFuture, Connected, Datagrams, Failure};
use std::net::SocketAddr;

const RULES: &str = "domain:named.test=b\ndomain:.corp.test=b\ncidr:10.9.0.0/16=b\ncidr:10.0.0.0/8=reject\ncidr:127.0.0.0/8=reject\ncidr:::1/128=reject\ntcp:93.184.216.34:22=reject\nport:25=reject\ndomain:late.test=b\n";

/// The addresses of the names.
const NAMES: &[(&str, &str)] = &[
    ("localhost", "127.0.0.1"),
    ("loop.test", "127.0.0.1"),
    ("loop6.test", "::1"),
    ("lan.test", "10.1.2.3"),
    ("named.test", "10.1.2.3"),
    ("git.corp.test", "10.1.2.3"),
    ("late.test", "10.1.2.3"),
    ("mapped.test", "::ffff:10.1.2.3"),
    ("nat64.test", "64:ff9b::a01:203"),
    ("mixed.test", "10.1.2.3"),
    ("mixed.test", "93.184.216.34"),
    ("open.test", "10.9.0.1"),
    ("web.test", "93.184.216.34"),
];

struct Bed {
    router: Router,
    a: Arc<Fake>,
    b: Arc<Fake>,
    _dir: tempfile::TempDir,
}

/// A door over `a`, the network of `spec`, with the rules `rules` and the key `more`.
fn bed(spec: &str, rules: &str, more: &str) -> Bed {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rules");
    std::fs::write(&path, rules).unwrap();
    let text = format!(
        "networks:\n  a: {spec}\n  b: {spec}\ndoors:\n  - listen: unix:/unused\n    via: a\n    rules: {}\n{more}",
        path.display()
    );
    let (a, b) = (Fake::new("A"), Fake::new("B"));
    let ways = HashMap::from([("a".to_string(), a.way()), ("b".to_string(), b.way())]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    let names = NAMES.iter().map(|(n, ip)| (*n, ip.parse().unwrap()));
    let names: Arc<dyn pod_core::Resolve> = Arc::new(Names(names.collect()));
    assert!(router.doors[0].resolve.set(names).is_ok());
    Bed {
        router,
        a,
        b,
        _dir: dir,
    }
}

/// The first bytes of the answer of the door to `request`.
async fn ask(bed: &Bed, request: String) -> String {
    let (mut client, far) = tokio::io::duplex(4096);
    let door = bed.router.doors[0].door.clone();
    let served = tokio::spawn(async move {
        let _ = door.handle(far).await;
    });
    client.write_all(request.as_bytes()).await.unwrap();
    let mut answer = vec![0; 256];
    let n = within(5, "the answer", client.read(&mut answer)).await;
    served.abort();
    String::from_utf8_lossy(&answer[..n.unwrap()]).into_owned()
}

/// A name whose addresses a rule refuses gets the refusal of these addresses. The
/// dial goes to a checked address, and the way is the one of the name.
#[tokio::test]
async fn the_rules_see_the_addresses_of_a_name() {
    // The target, and the dials of `a` and of `b`. Neither: a refusal.
    let rows: [(&str, &[&str], &[&str]); 14] = [
        ("localhost:80", &[], &[]),
        ("loop.test:80", &[], &[]),
        ("loop6.test:80", &[], &[]),
        ("lan.test:80", &[], &[]),
        ("mapped.test:80", &[], &[]),
        ("nat64.test:80", &[], &[]),
        // The rule of the name stands before the `reject`, and decides.
        ("named.test:80", &[], &["10.1.2.3:80"]),
        ("git.corp.test:80", &[], &["10.1.2.3:80"]),
        // It stands after the `reject`.
        ("late.test:80", &[], &[]),
        ("mixed.test:80", &["93.184.216.34:80"], &[]),
        // The first rule of the address decides, and the way stays the one of the name.
        ("open.test:80", &["10.9.0.1:80"], &[]),
        ("web.test:80", &["93.184.216.34:80"], &[]),
        ("web.test:22", &[], &[]),
        ("web.test:25", &[], &[]),
    ];
    for spec in ["direct", "socks5://192.0.2.1:1080"] {
        for (to, a, b) in rows {
            for request in [
                format!("CONNECT {to} HTTP/1.1\r\n\r\n"),
                format!("GET http://{to}/ HTTP/1.1\r\n\r\n"),
            ] {
                let bed = bed(spec, RULES, "");
                let answer = ask(&bed, request).await;
                assert_eq!(bed.a.dialed(), a, "{spec} {to}: {answer}");
                assert_eq!(bed.b.dialed(), b, "{spec} {to}: {answer}");
                let refused = answer.starts_with("HTTP/1.1 403");
                assert_eq!(refused, a.is_empty() && b.is_empty(), "{to}: {answer}");
            }
        }
    }
}

/// A way whose far end resolves gets the name, and so does each way of a door whose
/// rules refuse no address.
#[tokio::test]
async fn a_name_goes_on_where_no_rule_can_see_its_address() {
    for (spec, rules) in [
        ("http://192.0.2.1:8080", RULES),
        ("socks5h://192.0.2.1:1080", RULES),
        (
            "direct",
            "domain:x.test=reject\ncidr:10.0.0.0/8=b\nport:25=reject\n",
        ),
    ] {
        let bed = bed(spec, rules, "");
        let answer = ask(&bed, "CONNECT lan.test:80 HTTP/1.1\r\n\r\n".into()).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{spec}: {answer}");
        assert_eq!(bed.a.dialed(), ["lan.test:80"], "{spec}");
    }
}

/// A way that resolves a name in its tunnel for UDP.
struct Tunnel(Arc<Fake>);

impl Dial for Tunnel {
    fn label(&self) -> String {
        "tunnel".into()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.0.dial(target, deadline)
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.0.datagrams()
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let found = NAMES.iter().filter(|(name, _)| *name == target.host());
            let found = found.map(|(_, ip)| SocketAddr::new(ip.parse().unwrap(), target.port()));
            Ok((self.0.datagrams().await?, found.collect()))
        })
    }
}

/// The names of datagrams: the way of the door resolves them, or this host.
#[tokio::test]
async fn the_rules_see_the_addresses_of_the_name_of_a_datagram() {
    crate::test_host::need_loopback!();
    for (tunnel, names) in [
        // The resolver of the system knows one name everywhere.
        (false, &[("localhost", None)][..]),
        (
            true,
            &[
                ("localhost", None),
                ("lan.test", None),
                ("late.test", None),
                ("mapped.test", None),
                ("named.test", Some("10.1.2.3:80")),
                ("git.corp.test", Some("10.1.2.3:80")),
                ("mixed.test", Some("93.184.216.34:80")),
                ("open.test", Some("10.9.0.1:80")),
            ],
        ),
    ] {
        let mut bed = bed("direct", RULES, "");
        if tunnel {
            let text = format!(
                "networks:\n  a: warp\n  b: warp\ndoors:\n  - listen: unix:/unused\n    via: a\n    rules: {}\n",
                bed._dir.path().join("rules").display()
            );
            let way = |fake: &Arc<Fake>| Way::destination(Arc::new(Tunnel(fake.clone())));
            let ways = HashMap::from([("a".into(), way(&bed.a)), ("b".into(), way(&bed.b))]);
            bed.router = Router::build(&parse(&text).unwrap(), ways).unwrap();
        }
        let (mut client, far) = tokio::io::duplex(4096);
        let door = bed.router.doors[0].door.clone();
        let served = tokio::spawn(async move {
            let _ = door.handle(far).await;
        });
        let hello = [5, 1, 0, 5, 3, 0, 1, 0, 0, 0, 0, 0, 0];
        client.write_all(&hello).await.unwrap();
        let mut reply = [0u8; 12];
        let read = client.read_exact(&mut reply);
        within(5, "the reply", read).await.unwrap();
        let port = u16::from_be_bytes([reply[10], reply[11]]);
        let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mut want = Vec::new();
        for (n, (name, to)) in names.iter().enumerate() {
            let mut datagram = vec![0, 0, 0, 3, name.len() as u8];
            datagram.extend_from_slice(name.as_bytes());
            datagram.extend_from_slice(&[0, 80, n as u8]);
            // The second one takes the address that the door knows.
            for _ in 0..2 {
                socket
                    .send_to(&datagram, ("127.0.0.1", port))
                    .await
                    .unwrap();
                want.extend(to.map(|to| (to.parse().unwrap(), vec![n as u8])));
            }
        }
        // The last datagram shows that the door read the others.
        let last = [0, 0, 0, 1, 192, 0, 2, 9, 0, 80, 99];
        socket.send_to(&last, ("127.0.0.1", port)).await.unwrap();
        want.push(("192.0.2.9:80".parse().unwrap(), vec![99]));
        let end = Instant::now() + Duration::from_secs(10);
        while bed.a.udp.sent().len() < want.len() && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(bed.a.udp.sent(), want, "{tunnel}");
        served.abort();
    }
}

/// A `socks5h://` proxy that takes no name (reply 8) gets an address of this host. The
/// rules see it first.
#[tokio::test]
async fn the_rules_see_the_address_that_a_proxy_asks_for() {
    crate::test_host::need_loopback!();
    for (rules, goes) in [
        ("cidr:127.0.0.0/8=reject\ncidr:::1/128=reject\n", false),
        ("cidr:10.0.0.0/8=reject\n", true),
        ("domain:localhost=a\ncidr:127.0.0.0/8=reject\n", true),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let spec = format!("socks5h://{}", listener.local_addr().unwrap());
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
        let proxy = tokio::spawn(async move {
            while let Ok((mut io, _)) = listener.accept().await {
                let mut head = [0u8; 4];
                io.read_exact(&mut head[..2]).await.unwrap();
                let mut methods = vec![0; head[1].into()];
                io.read_exact(&mut methods).await.unwrap();
                io.write_all(&[5, 0]).await.unwrap();
                io.read_exact(&mut head).await.unwrap();
                let _ = tell.send(head[3]);
                let code = if head[3] == 3 { 8 } else { 0 };
                let _ = io.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                let mut rest = Vec::new();
                let _ = io.read_to_end(&mut rest).await;
            }
        });
        let mut bed = bed(&spec, rules, "");
        let text = format!(
            "networks:\n  a: {spec}\ndoors:\n  - listen: unix:/unused\n    via: a\n    rules: {}\n",
            bed._dir.path().join("rules").display()
        );
        let out = crate::egress::egress(Some(crate::egress::parse(&spec).unwrap()));
        let ways = HashMap::from([("a".to_string(), Way::destination(out))]);
        bed.router = Router::build(&parse(&text).unwrap(), ways).unwrap();
        let answer = ask(&bed, "CONNECT localhost:80 HTTP/1.1\r\n\r\n".into()).await;
        let status = if goes { "HTTP/1.1 200" } else { "HTTP/1.1 403" };
        assert!(answer.starts_with(status), "{rules:?}: {answer}");
        // The types of the addresses: a name, and then perhaps an address.
        let mut types = Vec::new();
        while let Ok(kind) = told.try_recv() {
            types.push(kind);
        }
        assert_eq!(types.first(), Some(&3), "{rules:?}");
        assert_eq!(types.len() > 1, goes, "{rules:?}: {types:?}");
        proxy.abort();
    }
}

/// The session of a TCP split gives its target to a far host. When the members resolve
/// on this host, the far host gets a checked address, for a door and for a guest. With
/// a member that resolves at its far end, it gets the name, and the group is named.
#[tokio::test]
async fn the_session_of_a_split_gets_a_checked_address() {
    use super::super::guest::guard::Guard;
    let me = tempfile::tempdir().unwrap();
    let key = crate::identity::create(me.path()).unwrap().fingerprint();
    let path = me.path().join("rules");
    std::fs::write(&path, RULES.replace("=b\n", "=g\n")).unwrap();
    for (b, near) in [
        ("direct", true),
        ("socks5://192.0.2.1:1080", true),
        ("http://192.0.2.1:8080", false),
    ] {
        let text = format!(
            "networks:\n  a: direct\n  b: {b}\ngroups:\n  g: a, b\nsplits:\n  g: up=a down=b tcp={key}@127.0.0.1:7001|127.0.0.1:7002\ndoors:\n  - listen: unix:/unused\n    via: g\n    rules: {}\nguests:\n  - wire: unix:/g\n    net: 10.66.0.0/24\n    via: g\n    dns: fake\n",
            path.display()
        );
        let ways = ["a", "b"].map(|name| (name.to_string(), Fake::new("M").way()));
        let router = Router::build(&parse(&text).unwrap(), ways.into()).unwrap();
        let session = Fake::new("S");
        let stand_in: Arc<dyn Dial> = session.clone();
        assert!(router.tcp_splits[0].1.stand_in.set(stand_in).is_ok());
        let names = || {
            let names = NAMES.iter().map(|(n, ip)| (*n, ip.parse().unwrap()));
            Arc::new(Names(names.collect())) as Arc<dyn pod_core::Resolve>
        };
        assert!(router.doors[0].resolve.set(names()).is_ok());
        let guest = &router.guests[0];
        guest.set_resolver(names());
        let end = Instant::now() + Duration::from_secs(5);
        // The name, and what the far host gets for the door and for the guest.
        for (name, door, of_guest) in [
            ("loop.test", None, None),
            ("lan.test", None, None),
            ("git.corp.test", Some("10.1.2.3:80"), None),
            (
                "mixed.test",
                Some("93.184.216.34:80"),
                Some("93.184.216.34:80"),
            ),
        ] {
            let target = Target::new(name, 80);
            let flow = guest.flow(&target, false).unwrap();
            let dial = guest.dial_of(&flow.way, &target, false);
            let guard = Guard {
                policy: router.live.guests.policy(0),
                resolve: guest.resolver(),
                flow,
            };
            for (who, want) in [("door", door), ("guest", of_guest)] {
                session.dialed.lock().unwrap().clear();
                let done = match who {
                    "door" => router.doors[0].dial.dial(&target, end).await,
                    _ => guard.clone().scope(dial.dial(&target, end)).await,
                };
                let far = format!("{name}:80");
                let want = if near { want } else { Some(&*far) };
                assert_eq!(done.is_ok(), want.is_some(), "{b} {who} {name}");
                let want: Vec<&str> = want.into_iter().collect();
                assert_eq!(session.dialed(), want, "{b} {who} {name}");
            }
        }
        let far: &[&str] = if near { &[] } else { &["b", "g"] };
        assert_eq!(router.far_names_of_door(&router.doors[0]), far, "{b}");
        assert_eq!(router.far_names_of_guest(guest), far, "{b}");
    }
}
