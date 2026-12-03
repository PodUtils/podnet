#![cfg(test)]
//! The parts of the tests of the roads that the stand-ins of `pod-egress`
//! (feature `standin`, T-639) do not give: their TLS, and a Shadowsocks
//! server for many connections.
//!
//! * The stand-ins take the caller's `rustls::ServerConfig`: here, the
//!   certificate of the CA of the TURN stand (`turn_mock.rs`), for
//!   `localhost` and `127.0.0.1`. A test gives the CA to `--ca-file`.
//! * `pod_egress::standin::shadowsocks::aead` serves one connection, answers
//!   with a banner, and echoes the bytes itself. A network of podnet opens one
//!   connection for the probe of `up` and one for each stream, the target of
//!   the stream is an echo of the test, and a stream of another key must end
//!   at once (the stand-in of the crate stays silent until the client goes).
//!   So this file keeps a Shadowsocks server of the AEAD form that takes
//!   many connections, dials the target of each, and closes a stream of
//!   another key with no answer.
//!
//! The file is used by the unit tests (`networks::via_tests`,
//! `networks::servers`) and by the test of the command
//! (`tests/road_network.rs`, by `#[path]`), each beside `turn_mock.rs`. No
//! public server and no account: the password is a made-up value.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use pod_egress::shadowsocks::{self, codec, Method};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::turn_mock;

/// The method of the Shadowsocks server.
pub const SS_METHOD: &str = "aes-256-gcm";
/// The password of the Shadowsocks server (a made-up value).
pub const SS_PASSWORD: &str = "ss-secret-for-tests";

/// The CA of the stand-ins as PEM: a test gives it to `--ca-file`.
pub fn ca_pem() -> &'static str {
    &turn_mock::certificates().ca
}

/// The TLS of a stand-in of `pod-egress`: the leaf of the CA of
/// [`ca_pem`], with no ALPN (a stand-in sets its own).
pub fn server_config() -> Arc<rustls::ServerConfig> {
    let made = turn_mock::certificates();
    pod_tls::server::server_config(
        turn_mock::provider(),
        made.leaf.as_bytes(),
        made.key.as_bytes(),
        &[],
    )
    .expect("the certificate of the stand-ins")
}

/// What the Shadowsocks server saw: the target of each stream that it
/// took, and the count of the streams of another key.
#[derive(Default, Debug)]
pub struct Seen {
    pub targets: Vec<String>,
    pub refused: u32,
}

/// A Shadowsocks server on the loopback.
pub struct Shadowsocks {
    pub addr: SocketAddr,
    pub seen: Arc<Mutex<Seen>>,
}

/// A Shadowsocks server of the AEAD form ([`SS_METHOD`], [`SS_PASSWORD`])
/// on TCP: the salt, the address in the first chunk, then the bytes in
/// chunks each way. A stream of another key is closed with no answer.
pub async fn shadowsocks() -> Shadowsocks {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let record = seen.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            tokio::spawn(ss_session(client, record.clone()));
        }
    });
    Shadowsocks { addr, seen }
}

async fn ss_session(client: TcpStream, record: Arc<Mutex<Seen>>) {
    let method = Method::parse(SS_METHOD).unwrap();
    let master = shadowsocks::master_key(SS_PASSWORD.as_bytes(), method.key_len());
    let mut decoder = codec::Decoder::new(method, &master);
    let (mut read, mut write) = client.into_split();
    let mut chunk = vec![0u8; 16 * 1024];
    let first = loop {
        match decoder.chunk() {
            Ok(Some(plain)) => break plain,
            Ok(None) => {}
            Err(_) => {
                record.lock().unwrap().refused += 1;
                return;
            }
        }
        match read.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => decoder.feed(&chunk[..n]),
        }
    };
    let Some((host, port, used)) = codec::parse_address(&first) else {
        return;
    };
    let Ok(far) = TcpStream::connect((host.as_str(), port)).await else {
        return;
    };
    record
        .lock()
        .unwrap()
        .targets
        .push(format!("{host}:{port}"));
    let (mut far_read, mut far_write) = far.into_split();
    if far_write.write_all(&first[used..]).await.is_err() {
        return;
    }
    let up = tokio::spawn(async move {
        let mut chunk = vec![0u8; 16 * 1024];
        loop {
            while let Ok(Some(plain)) = decoder.chunk() {
                if far_write.write_all(&plain).await.is_err() {
                    return;
                }
            }
            match read.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => decoder.feed(&chunk[..n]),
            }
        }
        let _ = far_write.shutdown().await;
    });
    let mut encoder = codec::Encoder::new(method, &master).unwrap();
    loop {
        let n = far_read.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        let mut sealed = Vec::new();
        encoder.seal(&chunk[..n], &mut sealed).unwrap();
        if write.write_all(&sealed).await.is_err() {
            break;
        }
    }
    let _ = write.shutdown().await;
    let _ = up.await;
}
