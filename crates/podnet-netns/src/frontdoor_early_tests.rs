//! The tests of `--early-reply` through the door of `pod --serve` and a
//! SOCKS5 upstream on loopback (T-237).

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

/// What the fake upstream does with a flow.
#[derive(Clone, Copy)]
struct Behaviour {
    /// The reply code of the request (0 is success).
    code: u8,
    /// Ask for the user and password method (the client offers it).
    auth: bool,
}

/// A SOCKS5 upstream that echoes the bytes of each flow.
async fn upstream(behaviour: Behaviour) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = serve(&mut stream, behaviour).await;
            });
        }
    });
    port
}

async fn serve(stream: &mut tokio::net::TcpStream, b: Behaviour) -> std::io::Result<()> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await?;
    let mut methods = vec![0u8; head[1] as usize];
    stream.read_exact(&mut methods).await?;
    if b.auth {
        assert!(methods.contains(&2), "the client offers the user method");
        stream.write_all(&[5, 2]).await?;
        // The frame of RFC 1929. A client that sent its request before the
        // method reply would break this frame.
        let mut ver = [0u8; 2];
        stream.read_exact(&mut ver).await?;
        let mut user = vec![0u8; ver[1] as usize];
        stream.read_exact(&mut user).await?;
        let plen = stream.read_u8().await? as usize;
        let mut pass = vec![0u8; plen];
        stream.read_exact(&mut pass).await?;
        stream.write_all(&[1, 0]).await?;
    } else {
        stream.write_all(&[5, 0]).await?;
    }
    let mut request = [0u8; 4];
    stream.read_exact(&mut request).await?;
    match request[3] {
        1 => {
            let mut rest = [0u8; 6];
            stream.read_exact(&mut rest).await?;
        }
        _ => {
            let len = stream.read_u8().await? as usize;
            let mut rest = vec![0u8; len + 2];
            stream.read_exact(&mut rest).await?;
        }
    }
    stream
        .write_all(&[5, b.code, 0, 1, 0, 0, 0, 0, 0, 0])
        .await?;
    if b.code != 0 {
        return Ok(());
    }
    let (mut read, mut write) = stream.split();
    tokio::io::copy(&mut read, &mut write).await?;
    Ok(())
}

fn door(port: u16, early: bool, user: Option<&str>) -> Arc<Door> {
    let spec = match user {
        Some(user) => format!("socks5://{user}:pw@127.0.0.1:{port}"),
        None => format!("socks5://127.0.0.1:{port}"),
    };
    let chain = vec![Proxy::parse(&spec).unwrap()];
    Arc::new(front_door_with(chain, Vec::new(), false, early))
}

/// The client has done the greeting; the request is sent at once.
async fn connect(door: &Arc<Door>) -> (tokio::io::DuplexStream, Vec<u8>) {
    let (mut client, server) = tokio::io::duplex(1 << 16);
    door.clone().spawn(server);
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut method = [0u8; 2];
    client.read_exact(&mut method).await.unwrap();
    let host = "echo.example";
    let mut request = vec![5, 1, 0, 3, host.len() as u8];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&80u16.to_be_bytes());
    client.write_all(&request).await.unwrap();
    let mut reply = vec![0u8; 10];
    client.read_exact(&mut reply).await.unwrap();
    (client, reply)
}

/// The parts that an upstream reads: the greeting, the request and the first
/// bytes of the client.
const PARTS: [usize; 3] = [3, 4 + 1 + "echo.example".len() + 2, 4];

/// An upstream that answers in `turns.len()` round trips: it reads the parts of
/// one turn, sees that no more byte comes, and answers them all. The task gives
/// the turn in which a byte came too early.
async fn in_turns(turns: &'static [usize]) -> (u16, tokio::task::JoinHandle<Option<usize>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let answers: [&[u8]; 3] = [&[5, 0], &[5, 0, 0, 1, 0, 0, 0, 0, 0, 0], b"ping"];
        let (mut part, mut early) = (0, None);
        for (turn, count) in turns.iter().enumerate() {
            let range = part..part + count;
            let mut got = vec![0u8; PARTS[range.clone()].iter().sum()];
            stream.read_exact(&mut got).await.unwrap();
            if part + count < PARTS.len() {
                let mut next = [0u8];
                let more = stream.peek(&mut next);
                if tokio::time::timeout(Duration::from_millis(100), more)
                    .await
                    .is_ok()
                {
                    early = early.or(Some(turn));
                }
            }
            for answer in &answers[range] {
                stream.write_all(answer).await.unwrap();
            }
            part += count;
        }
        early
    });
    (port, task)
}

/// A flow without the option needs the method reply and the reply of the
/// request before the client sends its first byte: 3 round trips to the first
/// echo. With the option, the client sends at once behind the request, and the
/// upstream has each part before its first answer: 1 round trip.
#[tokio::test]
async fn early_reply_cuts_the_round_trips() {
    pod_testkit::need_loopback!();
    for (early, turns) in [(false, &[1usize, 1, 1][..]), (true, &[3])] {
        let (port, upstream) = in_turns(turns).await;
        let flow = async {
            let (mut client, reply) = connect(&door(port, early, None)).await;
            assert_eq!(reply[1], 0);
            client.write_all(b"ping").await.unwrap();
            let mut echo = [0u8; 4];
            client.read_exact(&mut echo).await.unwrap();
            assert_eq!(&echo, b"ping");
            upstream.await.unwrap()
        };
        let too_early = tokio::time::timeout(Duration::from_secs(20), flow).await;
        assert_eq!(too_early, Ok(None), "early {early}");
    }
}

/// An upstream that refuses with code 5: with the option off, the client
/// gets a failure reply; with it on, the client gets the success reply and
/// then a closed connection.
#[tokio::test]
async fn early_reply_shows_a_refusal_as_a_closed_connection() {
    pod_testkit::need_loopback!();
    let port = upstream(Behaviour {
        code: 5,
        auth: false,
    })
    .await;
    let (_, reply) = connect(&door(port, false, None)).await;
    assert_eq!(reply[0], 5);
    assert_ne!(reply[1], 0, "no early reply: the client gets an error code");

    let (mut client, reply) = connect(&door(port, true, None)).await;
    assert_eq!(reply[1], 0, "the early reply says yes");
    client.write_all(b"data").await.unwrap();
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), client.read_to_end(&mut rest))
        .await
        .expect("the connection ends")
        .unwrap();
    assert!(rest.is_empty(), "no byte comes back: {rest:?}");
}

/// A rule that rejects a target keeps its real answer with the option on.
#[tokio::test]
async fn early_reply_keeps_the_pod_rule_refusal() {
    pod_testkit::need_loopback!();
    let port = upstream(Behaviour {
        code: 0,
        auth: false,
    })
    .await;
    let chain = vec![Proxy::parse(&format!("socks5://127.0.0.1:{port}")).unwrap()];
    let rules = vec![Rule::parse("domain:.ads.example=reject").unwrap()];
    let door = Arc::new(front_door_with(chain, rules, false, true));
    let (mut client, server) = tokio::io::duplex(4096);
    door.clone().spawn(server);
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut method = [0u8; 2];
    client.read_exact(&mut method).await.unwrap();
    let host = "x.ads.example";
    let mut request = vec![5, 1, 0, 3, host.len() as u8];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&443u16.to_be_bytes());
    client.write_all(&request).await.unwrap();
    let mut reply = [0u8; 10];
    client.read_exact(&mut reply).await.unwrap();
    assert_eq!(reply[1], 0x02, "{reply:?}");
}

/// An upstream with a user and a password runs the serial handshake, and
/// the option changes nothing for it.
#[tokio::test]
async fn early_reply_runs_the_serial_path_for_a_user_hop() {
    pod_testkit::need_loopback!();
    let port = upstream(Behaviour {
        code: 0,
        auth: true,
    })
    .await;
    let (mut client, reply) = connect(&door(port, true, Some("user"))).await;
    assert_eq!(reply[1], 0);
    client.write_all(b"ping").await.unwrap();
    let mut echo = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(5), client.read_exact(&mut echo))
        .await
        .expect("the echo comes")
        .unwrap();
    assert_eq!(&echo, b"ping");
}
