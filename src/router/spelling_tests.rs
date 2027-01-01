//! A client of a door gives an address in each spelling that a proxy, a resolver or
//! a URL reader takes. The `cidr:` rules hold for each one, over SOCKS5, CONNECT, an
//! `http://` URL and UDP.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::guest::kit::{within, Fake};
use super::*;

/// The host as the client writes it, and what its door does: the target of the dial,
/// or `None` for a refusal.
const ROWS: &[(&str, Option<&str>)] = &[
    ("10.1.2.3", None),
    ("10.1.2.3.", None),
    ("10.1", None),
    ("0x0a010203", None),
    ("0X0A.1.2.3", None),
    ("167838211", None),
    ("012.1.2.3", None),
    ("0177.0.0.1", None),
    ("[10.1.2.3]", None),
    ("010.1.2.3", None),
    ("10.1.515", None),
    ("127.0.0.1", None),
    ("127.1", None),
    ("0x7f.1", None),
    ("2130706433", None),
    ("10.1.2.%33", None),
    ("10.1.2.3,", None),
    ("10.1.2.3\u{200b}", None),
    ("\u{ff11}0.1.2.3", None),
    ("10.1.2.3\0", None),
    ("fe80::1%eth0", None),
    ("::ffff:10.1.2.3", None),
    ("::10.1.2.3", None),
    ("64:ff9b::10.1.2.3", None),
    ("2002:a01:203::1", None),
    ("192.0.2.7", None),
    ("198.51.100.9", Some("198.51.100.9:80")),
    ("2001:db8::9", Some("[2001:db8::9]:80")),
    ("64:ff9b::198.51.100.9", Some("[64:ff9b::c633:6409]:80")),
    ("example.com", Some("example.com:80")),
    ("Example.com.", Some("Example.com.:80")),
    ("my_db", Some("my_db:80")),
    ("xn--bcher-kva.example", Some("xn--bcher-kva.example:80")),
];

/// A door over a proxy: a name goes on as it is.
struct Bed {
    router: Router,
    a: Arc<Fake>,
    _dir: tempfile::TempDir,
}

fn bed(key: &str) -> Bed {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    // The second rule names an address as a domain: it is the address.
    std::fs::write(
        &rules,
        "cidr:10.0.0.0/8=reject\ncidr:127.0.0.0/8=reject\ndomain:192.0.2.7=reject\n",
    )
    .unwrap();
    let text = format!(
        "networks:\n  a: http://192.0.2.1:8080\ndoors:\n  - listen: unix:/unused\n    via: a\n    {key}: {}\n",
        rules.display()
    );
    let a = Fake::new("A");
    let ways = HashMap::from([("a".to_string(), a.way())]);
    let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
    Bed {
        router,
        a,
        _dir: dir,
    }
}

/// What a client of the door of `bed` reads after `request`.
async fn ask(bed: &Bed, request: &[u8], greeting: bool) -> Vec<u8> {
    let (mut client, far) = tokio::io::duplex(4096);
    let door = bed.router.doors[0].door.clone();
    let served = tokio::spawn(async move {
        let _ = door.handle(far).await;
    });
    if greeting {
        client.write_all(&[5, 1, 0]).await.unwrap();
        let mut method = [0; 2];
        client.read_exact(&mut method).await.unwrap();
    }
    client.write_all(request).await.unwrap();
    let mut answer = vec![0; 64];
    let n = within(5, "the answer", client.read(&mut answer))
        .await
        .unwrap();
    answer.truncate(n);
    served.abort();
    answer
}

fn socks(command: u8, host: &str, port: u16) -> Vec<u8> {
    let mut request = vec![5, command, 0, 3, host.len() as u8];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&port.to_be_bytes());
    request
}

#[tokio::test]
async fn a_rule_of_a_net_holds_for_each_spelling() {
    for key in ["rules", "user_rules"] {
        for (host, want) in ROWS {
            let authority = match host.contains(':') && !host.starts_with('[') {
                true => format!("[{host}]"),
                false => host.to_string(),
            };
            let connect = format!("CONNECT {authority}:80 HTTP/1.1\r\n\r\n");
            let get = format!("GET http://{authority}/x HTTP/1.1\r\nHost: h\r\n\r\n");
            let forms: [(&str, Vec<u8>, bool); 3] = [
                ("socks5", socks(1, host, 80), true),
                ("connect", connect.into_bytes(), false),
                ("http", get.into_bytes(), false),
            ];
            for (form, request, greeting) in forms {
                let bed = bed(key);
                let answer = ask(&bed, &request, greeting).await;
                let what = format!("{key} {form} {host:?}: {answer:?}");
                let dialed: Vec<&str> = want.iter().copied().collect();
                assert_eq!(bed.a.dialed(), dialed, "{what}");
                match (want, form) {
                    (None, "socks5") => assert_eq!(answer[1], 2, "{what}"),
                    (None, _) => assert!(answer.starts_with(b"HTTP/1.1 403"), "{what}"),
                    (Some(_), "socks5") => assert_eq!(answer[1], 0, "{what}"),
                    (Some(_), "connect") => assert!(answer.starts_with(b"HTTP/1.1 200"), "{what}"),
                    (Some(_), _) => assert!(answer.starts_with(b"A|"), "{what}"),
                }
            }
        }
    }
}

/// The header of a datagram to `host`: an address as an address, or as a name.
fn datagram(host: &str, as_name: bool) -> Vec<u8> {
    let mut out = vec![0, 0, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) if !as_name => {
            out.push(1);
            out.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) if !as_name => {
            out.push(4);
            out.extend_from_slice(&ip.octets());
        }
        _ => {
            out.extend_from_slice(&[3, host.len() as u8]);
            out.extend_from_slice(host.as_bytes());
        }
    }
    out.extend_from_slice(&[0, 80, b'q']);
    out
}

#[tokio::test]
async fn a_rule_of_a_net_holds_for_each_datagram() {
    crate::test_host::need_loopback!();
    let bed = bed("rules");
    let (mut client, far) = tokio::io::duplex(4096);
    let door = bed.router.doors[0].door.clone();
    let served = tokio::spawn(async move {
        let _ = door.handle(far).await;
    });
    client.write_all(&[5, 1, 0]).await.unwrap();
    client
        .write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .unwrap();
    let mut reply = [0u8; 12];
    within(5, "the reply", client.read_exact(&mut reply))
        .await
        .unwrap();
    let relay = SocketAddr::from(([127, 0, 0, 1], u16::from_be_bytes([reply[10], reply[11]])));
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut want = Vec::new();
    for (host, to) in ROWS {
        // The names of the table would ask a resolver.
        let Ok(to) = to.unwrap_or("10.0.0.0:0").parse::<SocketAddr>() else {
            continue;
        };
        for as_name in [false, true] {
            socket
                .send_to(&datagram(host, as_name), relay)
                .await
                .unwrap();
            if to.port() == 80 {
                want.push((to, b"q".to_vec()));
            }
        }
    }
    let sent = || bed.a.udp.sent();
    let end = Instant::now() + Duration::from_secs(5);
    while sent().len() < want.len() && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(sent(), want);
    served.abort();
}

/// A dry run gives the answer of the router.
#[test]
fn a_dry_run_has_the_refusal_of_an_inner_address() {
    let bed = bed("rules");
    for (to, way) in [
        ("10.1.2.3:80", None),
        ("[64:ff9b::a01:203]:80", None),
        ("[::ffff:10.1.2.3]:80", None),
        ("192.0.2.7:80", None),
        ("[64:ff9b::c633:6409]:80", Some("a")),
    ] {
        let decision = bed.router.decide(0, &to.parse().unwrap());
        assert_eq!(decision.way.as_deref(), way, "{to}");
    }
}

/// A rules file that changes to a rule with another spelling of an address keeps its
/// rules, and the status has the line and the right spelling. Rules of a user do the
/// same.
#[tokio::test]
async fn a_rule_with_another_spelling_is_not_in_force() {
    for key in ["rules", "user_rules"] {
        let bed = bed(key);
        let path = bed._dir.path().join("rules");
        let text = "# a comment\ncidr:10.0.0.0/8=a\ndomain:127.1=reject\n";
        std::fs::write(&path, text).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        let error = loop {
            let status = bed.router.status();
            if let Some(error) = status["doors"][0]["layers"][0]["error"].as_str() {
                break error.to_string();
            }
            assert!(Instant::now() < end, "{key}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        assert!(error.contains("line 3: domain:127.1: 127.1 is"), "{error}");
        assert!(error.contains("write cidr:127.0.0.1/32"), "{error}");
        let decision = bed.router.decide(0, &"10.1.2.3:80".parse().unwrap());
        assert_eq!(decision.way, None, "{key}");
    }
}
