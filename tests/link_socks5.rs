//! The service `socks5` of a peer (T-291, GitHub #471 row E5-1): the server
//! side of SOCKS5 on a stream of a link. The link crosses a unix socket;
//! the origins of `CONNECT` are on the loopback and the tests skip without
//! one.

mod test_host;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};

use serde_json::Value;

/// One install: a state directory and a run directory of its own.
struct Host {
    dir: tempfile::TempDir,
}

impl Host {
    fn new() -> Host {
        Host {
            dir: test_host::private_dir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(args)
            .env("PODNET_STATE_DIR", self.path("state"))
            .env("PODNET_RUN_DIR", self.path("run"))
            .env_remove("PODNET_LINK_CONTROL")
            .env_remove("RUST_LOG");
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn fingerprint(&self) -> String {
        let out = self.run(&["link", "status", "--create", "--json"]);
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        doc["identity"]["fingerprint"].as_str().unwrap().to_string()
    }
}

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn start(cmd: &mut Command) -> (Proc, String) {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    if line.is_empty() {
        let mut err = String::new();
        let _ = child.stderr.take().unwrap().read_to_string(&mut err);
        let _ = child.kill();
        panic!("no first line: {err}");
    }
    (Proc(child), line)
}

/// A listener with the service `socks5` and a stranger-proof allow list.
struct Pair {
    server: Host,
    client: Host,
    server_fp: String,
    _listener: Proc,
}

fn pair() -> Pair {
    let (server, client) = (Host::new(), Host::new());
    let (sfp, cfp) = (server.fingerprint(), client.fingerprint());
    let allow = server.path("allow");
    test_host::write_private(&allow, &cfp).unwrap();
    let sock = server.path("l.sock");
    let (l, line) = start(&mut server.command(&[
        "link",
        "listen",
        sock.to_str().unwrap(),
        "--allow",
        allow.to_str().unwrap(),
        "--service",
        "socks5",
        "--json",
    ]));
    let ready: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ready["services"]["socks5"], "socks5", "{ready}");
    Pair {
        server,
        client,
        server_fp: sfp,
        _listener: l,
    }
}

impl Pair {
    /// `link dial --service socks5` of the client install, as the
    /// opener of the stream.
    fn dial(&self, host: &Host) -> Child {
        let sock = self.server.path("l.sock");
        host.command(&[
            "link",
            "dial",
            sock.to_str().unwrap(),
            "--peer",
            &self.server_fp,
            "--service",
            "socks5",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
    }
}

/// The greeting and a request of `command` to `atyp` with `addr`.
fn request(command: u8, atyp: u8, addr: &[u8], port: u16) -> Vec<u8> {
    let mut out = vec![5, 1, 0, 5, command, 0, atyp];
    out.extend_from_slice(addr);
    out.extend_from_slice(&port.to_be_bytes());
    out
}

fn by_name(command: u8, name: &str, port: u16) -> Vec<u8> {
    let mut addr = vec![name.len() as u8];
    addr.extend_from_slice(name.as_bytes());
    request(command, 3, &addr, port)
}

/// A TCP origin that echoes. It gives the port.
fn echo() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut conn = conn;
                let mut buf = [0u8; 4096];
                while let Ok(n) = conn.read(&mut buf) {
                    if n == 0 || conn.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    port
}

/// A TCP origin that reads its input to the end, then answers `seen:` and
/// the input. It gives the port.
fn answer_after_the_end() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut conn = conn;
                let mut all = Vec::new();
                if conn.read_to_end(&mut all).is_ok() {
                    let _ = conn.write_all(&[b"seen:", all.as_slice()].concat());
                }
            });
        }
    });
    port
}

/// Send `bytes`, read the method answer and the reply of the request.
fn handshake(dial: &mut Child, bytes: &[u8]) -> ([u8; 2], [u8; 10]) {
    dial.stdin.as_mut().unwrap().write_all(bytes).unwrap();
    let out = dial.stdout.as_mut().unwrap();
    let (mut method, mut reply) = ([0u8; 2], [0u8; 10]);
    out.read_exact(&mut method).unwrap();
    out.read_exact(&mut reply).unwrap();
    (method, reply)
}

fn through(pair: &Pair, request: &[u8]) -> Child {
    let mut dial = pair.dial(&pair.client);
    let (method, reply) = handshake(&mut dial, request);
    assert_eq!(method, [5, 0]);
    assert_eq!(&reply[..2], &[5, 0], "the CONNECT is not open: {reply:?}");
    dial
}

fn say(dial: &mut Child, text: &[u8]) {
    dial.stdin.as_mut().unwrap().write_all(text).unwrap();
    let mut got = vec![0u8; text.len()];
    dial.stdout.as_mut().unwrap().read_exact(&mut got).unwrap();
    assert_eq!(got, text);
}

#[test]
fn a_connect_through_the_peer_reaches_an_origin_at_the_peer() {
    test_host::need_loopback!();
    let pair = pair();
    let port = echo();
    let mut dial = through(&pair, &request(1, 1, &[127, 0, 0, 1], port));
    say(&mut dial, b"through socks5");
    say(&mut dial, b"and again");
}

/// A `CONNECT` through the peer, then the opener shuts its write side and
/// waits for an answer that the origin sends only after the end of its
/// input (T-690, GitHub #498 SOCKS-3). Each row: the bytes of the request.
#[test]
fn a_half_closed_connect_gets_the_whole_answer_after_the_end_of_its_input() {
    test_host::need_loopback!();
    let pair = pair();
    let port = answer_after_the_end();
    for len in [7usize, 1 << 20] {
        let request: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(31)).collect();
        let mut dial = through(&pair, &request_of(port));
        let mut stdin = dial.stdin.take().unwrap();
        let copy = request.clone();
        // The write ends with the drop of stdin: the half-close.
        let writer = std::thread::spawn(move || stdin.write_all(&copy).unwrap());
        let mut got = Vec::new();
        dial.stdout.as_mut().unwrap().read_to_end(&mut got).unwrap();
        writer.join().unwrap();
        assert_eq!(dial.wait().unwrap().code(), Some(0), "{len} bytes");
        assert_eq!(got.len(), len + 5);
        assert!(
            got == [b"seen:", request.as_slice()].concat(),
            "the answer to {len} bytes changed on the way"
        );
    }
}

/// A `CONNECT` to `127.0.0.1:port`.
fn request_of(port: u16) -> Vec<u8> {
    request(1, 1, &[127, 0, 0, 1], port)
}

#[test]
fn a_name_resolves_at_the_peer() {
    test_host::need_loopback!();
    test_host::need_localhost!();
    let pair = pair();
    let port = echo();
    let mut dial = through(&pair, &by_name(1, "localhost", port));
    say(&mut dial, b"by name");
}

#[test]
fn a_connect_to_a_closed_port_gets_a_failure_reply_and_the_stream_ends() {
    test_host::need_loopback!();
    let pair = pair();
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut dial = pair.dial(&pair.client);
    let (method, reply) = handshake(&mut dial, &request(1, 1, &[127, 0, 0, 1], closed));
    assert_eq!(method, [5, 0]);
    assert_eq!(reply[0], 5);
    assert_ne!(reply[1], 0, "a failed CONNECT must not say success");
    drop(dial.stdin.take());
    assert_eq!(dial.wait().unwrap().code(), Some(0));
}

#[test]
fn udp_associate_says_command_not_supported() {
    // Command 3 would open a UDP socket at the peer that the opener cannot
    // reach: it gets 7.
    let pair = pair();
    let mut dial = pair.dial(&pair.client);
    let (_, reply) = handshake(&mut dial, &request(3, 1, &[0, 0, 0, 0], 0));
    assert_eq!(&reply[..2], &[5, 7], "UDP ASSOCIATE: {reply:?}");
    drop(dial.stdin.take());
    assert_eq!(dial.wait().unwrap().code(), Some(0));
}

fn address(reply: &[u8; 10]) -> std::net::SocketAddr {
    let ip = std::net::Ipv4Addr::new(reply[4], reply[5], reply[6], reply[7]);
    std::net::SocketAddr::from((ip, u16::from_be_bytes([reply[8], reply[9]])))
}

#[test]
fn a_bind_through_the_peer_listens_at_the_peer_and_relays_an_incoming_connection() {
    test_host::need_loopback!();
    let pair = pair();
    let mut dial = pair.dial(&pair.client);
    let (method, first) = handshake(&mut dial, &request(2, 1, &[127, 0, 0, 1], 0));
    assert_eq!(method, [5, 0]);
    assert_eq!(&first[..2], &[5, 0], "reply 1: {first:?}");
    let listening = address(&first);
    assert!(
        listening.ip().is_loopback() && listening.port() != 0,
        "{listening}"
    );
    // The remote server of the protocol connects to the address of reply 1.
    let mut incoming = std::net::TcpStream::connect(listening).unwrap();
    let mut second = [0u8; 10];
    dial.stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut second)
        .unwrap();
    assert_eq!(&second[..2], &[5, 0], "reply 2: {second:?}");
    assert_eq!(address(&second), incoming.local_addr().unwrap());
    // Bytes pass both ways on the one stream.
    incoming.write_all(b"from the server").unwrap();
    let mut got = [0u8; 15];
    dial.stdout.as_mut().unwrap().read_exact(&mut got).unwrap();
    assert_eq!(&got, b"from the server");
    dial.stdin
        .as_mut()
        .unwrap()
        .write_all(b"from the client")
        .unwrap();
    let mut back = [0u8; 15];
    incoming.read_exact(&mut back).unwrap();
    assert_eq!(&back, b"from the client");
    // One connection only: the listener is gone.
    assert!(std::net::TcpStream::connect(listening).is_err());
    drop(dial.stdin.take());
    drop(incoming);
    assert_eq!(dial.wait().unwrap().code(), Some(0));
}

/// A UDP origin that echoes each datagram. It gives the port.
fn udp_echo() -> u16 {
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut buf = [0u8; 65535];
        while let Ok((n, from)) = socket.recv_from(&mut buf) {
            let _ = socket.send_to(&buf[..n], from);
        }
    });
    port
}

/// One frame: the length, then a SOCKS5 UDP datagram to `atyp` and `addr`.
fn frame(atyp: u8, addr: &[u8], port: u16, payload: &[u8]) -> Vec<u8> {
    let mut datagram = vec![0, 0, 0, atyp];
    datagram.extend_from_slice(addr);
    datagram.extend_from_slice(&port.to_be_bytes());
    datagram.extend_from_slice(payload);
    let mut out = (datagram.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(&datagram);
    out
}

/// Read one frame of the stream: the source port and the payload after the
/// 10-byte IPv4 header.
fn read_frame(dial: &mut Child) -> (u16, Vec<u8>) {
    let out = dial.stdout.as_mut().unwrap();
    let mut len = [0u8; 2];
    out.read_exact(&mut len).unwrap();
    let mut datagram = vec![0u8; usize::from(u16::from_be_bytes(len))];
    out.read_exact(&mut datagram).unwrap();
    assert_eq!(&datagram[..4], &[0, 0, 0, 1], "{datagram:?}");
    assert_eq!(&datagram[4..8], &[127, 0, 0, 1]);
    (
        u16::from_be_bytes([datagram[8], datagram[9]]),
        datagram[10..].to_vec(),
    )
}

#[test]
fn a_udp_datagram_goes_through_the_peer_to_an_echo_and_back() {
    test_host::need_loopback!();
    let pair = pair();
    let port = udp_echo();
    let mut dial = pair.dial(&pair.client);
    let (method, reply) = handshake(&mut dial, &request(0x83, 1, &[0, 0, 0, 0], 0));
    assert_eq!(method, [5, 0]);
    assert_eq!(reply, [5, 0, 0, 1, 0, 0, 0, 0, 0, 0], "{reply:?}");
    // Two datagrams in one write: the reader counts bytes.
    let mut both = frame(1, &[127, 0, 0, 1], port, b"one");
    both.extend(frame(1, &[127, 0, 0, 1], port, b"two"));
    dial.stdin.as_mut().unwrap().write_all(&both).unwrap();
    let mut got = vec![read_frame(&mut dial), read_frame(&mut dial)];
    got.sort();
    assert_eq!(got, vec![(port, b"one".to_vec()), (port, b"two".to_vec())]);
    // A name resolves at the peer (the frame has the name).
    let v4 = std::net::ToSocketAddrs::to_socket_addrs(&("localhost", 0))
        .is_ok_and(|mut a| a.any(|a| a.ip().is_loopback() && a.is_ipv4()));
    if v4 {
        let named = frame(3, b"\x09localhost", port, b"named");
        dial.stdin.as_mut().unwrap().write_all(&named).unwrap();
        assert_eq!(read_frame(&mut dial), (port, b"named".to_vec()));
    }
    drop(dial.stdin.take());
    assert_eq!(dial.wait().unwrap().code(), Some(0));
}

#[test]
fn a_stream_that_does_not_speak_socks5_ends_with_no_answer() {
    let pair = pair();
    let mut dial = pair.dial(&pair.client);
    dial.stdin
        .as_mut()
        .unwrap()
        .write_all(b"CONNECT 127.0.0.1:9 HTTP/1.1\r\n\r\n")
        .unwrap();
    let mut got = Vec::new();
    dial.stdout.as_mut().unwrap().read_to_end(&mut got).unwrap();
    assert!(got.is_empty(), "{:?}", String::from_utf8_lossy(&got));
    // The dial ends with stdin still open.
    assert_eq!(dial.wait().unwrap().code(), Some(0));
}

#[test]
fn a_peer_that_is_not_on_the_allow_list_gets_77_before_the_service() {
    let pair = pair();
    let stranger = Host::new();
    let sock = pair.server.path("l.sock");
    let out = stranger
        .command(&[
            "link",
            "dial",
            sock.to_str().unwrap(),
            "--peer",
            &pair.server_fp,
            "--service",
            "socks5",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(77), "{}", text(&out.stderr));
}

#[test]
fn the_service_socks5_takes_no_target() {
    let host = Host::new();
    let allow = host.path("allow");
    test_host::write_private(&allow, "").unwrap();
    let out = host.run(&[
        "link",
        "listen",
        host.path("l.sock").to_str().unwrap(),
        "--allow",
        allow.to_str().unwrap(),
        "--service",
        "socks5=127.0.0.1:1080",
    ]);
    assert_eq!(out.status.code(), Some(64), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("socks5"),
        "{}",
        text(&out.stderr)
    );
}
