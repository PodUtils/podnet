//! The shared parts of the tests against a stand-in tailnet (T-114): the
//! tailnet of `pod-testkit` (feature `headscale`), with the plant of
//! `TS_HS_PLANT`, a service on the loopback of the host of the target, and
//! a wait until the peer reaches it.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{SocketAddrV4, TcpListener};
use std::time::{Duration, Instant};

use pod_testkit::headscale::{Headscale, Tailnet, Tools};

/// The body of the reply of the service.
pub const BODY: &str = "podnet-ts-headscale\n";

/// The bound of the first connection through the tailnet: the peer learns
/// the target from its map some time after its `up`.
pub const REACH: Duration = Duration::from_secs(90);

/// The tailnet of the test. With `TS_HS_PLANT=unknown-key`, the nodes join
/// with a key that headscale does not know: the start must fail, and the
/// test with it (the plant of the workflow ts-headscale.yml).
pub fn tailnet(tools: &Tools) -> Tailnet {
    match std::env::var("TS_HS_PLANT").unwrap_or_default().as_str() {
        "" => {
            Tailnet::start(tools).unwrap_or_else(|why| panic!("the tailnet did not start: {why}"))
        }
        "unknown-key" => {
            let hs = Headscale::start(tools)
                .unwrap_or_else(|why| panic!("headscale did not start: {why}"));
            // A key of the form of headscale 0.29.7 (pod-testkit v0.91.0,
            // T-3320): tailscale up parses it, and headscale refuses it.
            let key = hs.unknown_key().unwrap();
            let why = match hs.join("target", &key, true) {
                Ok(_) => panic!("TS_HS_PLANT=unknown-key: a node joined with an unknown key"),
                Err(why) => why,
            };
            let seen = format!("{why}\n{}", hs.log()).to_lowercase();
            // headscale answers "invalid pre auth key"; its log can say
            // "not found". Another failure proves no refusal of headscale.
            let refused =
                seen.contains("invalid pre auth key") || seen.contains("auth-key not found");
            if !refused || why.contains("too short") {
                panic!("TS_HS_PLANT=unknown-key: the join failed before headscale refused the key: {why}");
            }
            panic!("TS_HS_PLANT=unknown-key: headscale refused the unknown key: {why}")
        }
        other => panic!("TS_HS_PLANT={other}: the plants are: unknown-key"),
    }
}

/// An HTTP service on 127.0.0.1 of this host, the host of the target: a
/// node in userspace networking sends a connection to its tailnet address
/// to the loopback. Each request gets 200 with [`BODY`].
pub fn service() -> u16 {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in server.incoming() {
            let Ok(mut conn) = conn else { continue };
            std::thread::spawn(move || {
                let _ = conn.set_read_timeout(Some(Duration::from_secs(30)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match conn.read(&mut byte) {
                        Ok(1) => head.push(byte[0]),
                        _ => return,
                    }
                }
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{BODY}",
                    BODY.len()
                );
                let _ = conn.write_all(reply.as_bytes());
            });
        }
    });
    port
}

/// The address of the service through the tailnet: the target's tailnet
/// address and the port of [`service`]. It returns when the peer reaches
/// it through its own SOCKS5 server, so that the commands of the test do
/// not wait for the map.
pub fn reach(net: &Tailnet, port: u16) -> SocketAddrV4 {
    let to = SocketAddrV4::new(net.target.ipv4(), port);
    let deadline = Instant::now() + pod_testkit::host::scaled(REACH);
    loop {
        match net.peer.connect(to) {
            Ok(_) => return to,
            Err(why) if Instant::now() >= deadline => {
                panic!(
                    "{why}\npeer:\n{}\ntarget:\n{}",
                    net.peer.log(),
                    net.target.log()
                )
            }
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// The body of an HTTP reply, after a 200 status line.
pub fn body_of(reply: &[u8]) -> &str {
    let text = std::str::from_utf8(reply).expect("the reply is UTF-8");
    assert!(
        text.starts_with("HTTP/1.1 200 "),
        "the reply is not 200: {text:?}"
    );
    text.split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or_default()
}
