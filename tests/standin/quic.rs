//! The QUIC leg of the stand-in edge: a QUIC server on UDP with the ALPN
//! `argotunnel` and the name `quic.cftunnel.com`, on the port of the HTTP/2
//! edge of pod-cloudflare's stand-in. The first stream of the client is the
//! control stream: the edge answers `registerConnection` on it. The edge
//! opens one stream for each visitor request. A front on the loopback maps
//! the `Host` of a visitor to the QUIC tunnel of that name.
//!
//! The code is written from the client of pod-cloudflare
//! (`src/cloudflare/rpc.rs`, `src/cloudflare/stream.rs`, `src/proxy.rs`)
//! and from its HTTP/2 stand-in (`src/standin/edge.rs`). It uses the codecs
//! of pod-cloudflare. pod-cloudflare's stand-in has no QUIC leg; this file
//! goes to podcrates when pod-cloudflare takes it.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_cloudflare::cloudflare::capnp::{Builder, Message, StructReader};
use pod_cloudflare::cloudflare::schema::{METHOD_UNREGISTER_CONNECTION, REGISTRATION_SERVER_ID};
use pod_cloudflare::cloudflare::stream::{
    self as cqstream, ConnectRequest, ConnectionType, HTTP_HEADER_KEY, HTTP_HOST_KEY,
    HTTP_METHOD_KEY, HTTP_STATUS_KEY,
};
use pod_cloudflare::standin::api::Api;
use pod_cloudflare::standin::ca::Ca;
use pod_cloudflare::standin::edge::Registration;
use pod_cloudflare::standin::{Reply, Standin};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};
use uuid::Uuid;

// rpc.capnp: the tags of the unions that the RPC uses.
const MSG_CALL: u16 = 2;
const MSG_RETURN: u16 = 3;
const MSG_BOOTSTRAP: u16 = 8;
const CAP_SENDER_HOSTED: u16 = 1;
/// The capability that the edge exports.
const EDGE_EXPORT: u32 = 42;
/// The longest wait for a visitor request through a tunnel.
const VISIT_TIMEOUT: Duration = Duration::from_secs(20);

/// What a visitor got through a tunnel: the status, the headers, the body.
pub type Visit = (u16, Vec<(String, String)>, Vec<u8>);

/// The QUIC edge of a stand-in.
pub struct QuicEdge {
    api: Arc<Api>,
    reply: Mutex<Reply>,
    /// The registered connections, by hostname: (connection id, connection).
    tunnels: Mutex<HashMap<String, Vec<(usize, noq::Connection)>>>,
    pub registrations: Mutex<Vec<Registration>>,
    pub unregistrations: AtomicUsize,
    next_conn: AtomicUsize,
    /// The address of the front of the QUIC edge.
    pub front_addr: SocketAddr,
    _endpoint: noq::Endpoint,
}

/// A stand-in of pod-cloudflare with a QUIC edge on the UDP port of its
/// edge. The port of the TCP edge can be taken on UDP: then a new stand-in
/// starts, up to 20 times.
pub fn start() -> (Standin, Arc<QuicEdge>) {
    let mut last = String::new();
    for _ in 0..20 {
        let standin = Standin::start();
        match standin.block_on(QuicEdge::start(&standin)) {
            Ok(edge) => return (standin, edge),
            Err(err) => last = err,
        }
    }
    panic!("no QUIC stand-in edge: {last}");
}

impl QuicEdge {
    /// Serve the QUIC edge on the UDP port of the edge of `standin`. Its CA
    /// goes into the CA file of `standin`. Run it on the runtime of the
    /// stand-in.
    pub async fn start(standin: &Standin) -> Result<Arc<QuicEdge>, String> {
        let ca = Ca::new();
        let mut roots = std::fs::read_to_string(&standin.ca_file).map_err(|e| e.to_string())?;
        roots.push_str(&ca.pem);
        std::fs::write(&standin.ca_file, roots).map_err(|e| e.to_string())?;
        let mut tls = (*ca.server_config(&[pod_cloudflare::cloudflare::quic_sni()])).clone();
        tls.alpn_protocols = vec![pod_cloudflare::cloudflare::quic_alpn().to_vec()];
        let crypto = noq::crypto::rustls::QuicServerConfig::try_from(tls)
            .map_err(|e| format!("the QUIC TLS of the stand-in edge: {e}"))?;
        let config =
            pod_quic::endpoint::server_config(Arc::new(crypto)).map_err(|e| e.to_string())?;
        let endpoint = pod_quic::endpoint::server(config, standin.edge_addr)
            .map_err(|e| format!("UDP {} of the stand-in edge: {e}", standin.edge_addr))?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let front_addr = listener.local_addr().map_err(|e| e.to_string())?;
        let edge = Arc::new(QuicEdge {
            api: standin.api.clone(),
            reply: Mutex::new(Reply::Accept),
            tunnels: Mutex::new(HashMap::new()),
            registrations: Mutex::new(Vec::new()),
            unregistrations: AtomicUsize::new(0),
            next_conn: AtomicUsize::new(0),
            front_addr,
            _endpoint: endpoint.clone(),
        });
        tokio::spawn(accept(edge.clone(), endpoint));
        tokio::spawn(front(edge.clone(), listener));
        Ok(edge)
    }

    /// What the next registrations get.
    pub fn answer(&self, reply: Reply) {
        *self.reply.lock().unwrap() = reply;
    }

    /// The number of registered connections of `hostname`.
    pub fn connected(&self, hostname: &str) -> usize {
        self.tunnels
            .lock()
            .unwrap()
            .get(hostname)
            .map_or(0, Vec::len)
    }

    /// Wait until `hostname` has `count` registered connections or more.
    pub fn wait_connected(&self, hostname: &str, count: usize, within: Duration) -> bool {
        let end = std::time::Instant::now() + within;
        while std::time::Instant::now() < end {
            if self.connected(hostname) >= count {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Send a visitor request down a new stream of the tunnel `hostname`.
    pub async fn visit(
        &self,
        hostname: &str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Visit, String> {
        let conn = {
            let tunnels = self.tunnels.lock().unwrap();
            tunnels
                .get(hostname)
                .and_then(|list| list.first())
                .map(|(_, conn)| conn.clone())
        }
        .ok_or_else(|| format!("no tunnel for {hostname}"))?;
        let mut metadata = vec![
            (HTTP_METHOD_KEY.to_string(), method.to_string()),
            (HTTP_HOST_KEY.to_string(), hostname.to_string()),
        ];
        for (name, value) in headers {
            metadata.push((format!("{HTTP_HEADER_KEY}:{name}"), value.clone()));
        }
        let request = ConnectRequest {
            dest: format!("https://{hostname}{path}"),
            conn_type: ConnectionType::Http,
            metadata,
        };
        let exchange = async {
            let (send, recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
            let mut writer = send.compat_write();
            let mut reader = recv.compat();
            cqstream::write_connect_request(&mut writer, &request)
                .await
                .map_err(|e| e.to_string())?;
            futures::io::AsyncWriteExt::write_all(&mut writer, body)
                .await
                .map_err(|e| e.to_string())?;
            futures::io::AsyncWriteExt::close(&mut writer)
                .await
                .map_err(|e| e.to_string())?;
            let (error, meta) = cqstream::read_connect_response(&mut reader)
                .await
                .map_err(|e| e.to_string())?;
            if !error.is_empty() {
                return Err(format!("the client refused the stream: {error}"));
            }
            let status = meta
                .iter()
                .find(|(k, _)| k == HTTP_STATUS_KEY)
                .and_then(|(_, v)| v.parse().ok())
                .ok_or_else(|| format!("no {HTTP_STATUS_KEY} in {meta:?}"))?;
            let prefix = format!("{HTTP_HEADER_KEY}:");
            let headers = meta
                .iter()
                .filter_map(|(k, v)| Some((k.strip_prefix(&prefix)?.to_string(), v.clone())))
                .collect();
            let mut answer = Vec::new();
            futures::io::AsyncReadExt::read_to_end(&mut reader, &mut answer)
                .await
                .map_err(|e| e.to_string())?;
            Ok((status, headers, answer))
        };
        tokio::time::timeout(VISIT_TIMEOUT, exchange)
            .await
            .map_err(|_| format!("no answer through {hostname} in {VISIT_TIMEOUT:?}"))?
    }
}

/// Accept the connections of the clients.
async fn accept(edge: Arc<QuicEdge>, endpoint: noq::Endpoint) {
    while let Some(incoming) = endpoint.accept().await {
        let edge = edge.clone();
        tokio::spawn(async move {
            if let Ok(conn) = incoming.await {
                connection(edge, conn).await;
            }
        });
    }
}

/// One connection: its first stream is the control stream.
async fn connection(edge: Arc<QuicEdge>, conn: noq::Connection) {
    let Ok((send, recv)) = conn.accept_bi().await else {
        return;
    };
    let conn_id = edge.next_conn.fetch_add(1, Ordering::SeqCst);
    let mut hostname = None;
    let _ = rpc(&edge, recv, send, &conn, conn_id, &mut hostname).await;
    if let Some(hostname) = hostname {
        let mut tunnels = edge.tunnels.lock().unwrap();
        if let Some(list) = tunnels.get_mut(&hostname) {
            list.retain(|(id, _)| *id != conn_id);
            if list.is_empty() {
                tunnels.remove(&hostname);
            }
        }
    }
}

/// The RPC of the control stream, on the side of the edge.
async fn rpc(
    edge: &QuicEdge,
    mut read: noq::RecvStream,
    mut write: noq::SendStream,
    conn: &noq::Connection,
    conn_id: usize,
    hostname: &mut Option<String>,
) -> Result<(), String> {
    // The edge asks for the bootstrap of the client (question 7).
    let mut b = Builder::new();
    let root = b.init_root(1, 1);
    b.set_u16(root, 0, MSG_BOOTSTRAP);
    let boot = b.init_struct(root, 0, 1, 1);
    b.set_u32(boot, 0, 7);
    send(&mut write, &b.to_bytes()).await?;
    while let Some(message) = Message::read(&mut read).await.map_err(|e| e.to_string())? {
        let root = message.root().map_err(|e| e.to_string())?;
        match root.get_u16(0) {
            MSG_BOOTSTRAP => {
                let question = child(&root, 0)?.get_u32(0);
                let mut b = Builder::new();
                let r = b.init_root(1, 1);
                b.set_u16(r, 0, MSG_RETURN);
                let ret = b.init_struct(r, 0, 2, 1);
                b.set_u32(ret, 0, question);
                let payload = b.init_struct(ret, 0, 0, 2);
                b.set_capability(payload, 0, 0);
                let table = b.init_struct_list(payload, 1, 1, 1, 1);
                b.set_u16(table[0], 0, CAP_SENDER_HOSTED);
                b.set_u32(table[0], 1, EDGE_EXPORT);
                send(&mut write, &b.to_bytes()).await?;
            }
            MSG_CALL => {
                let call = child(&root, 0)?;
                let question = call.get_u32(0);
                if call.get_u64(1) != REGISTRATION_SERVER_ID {
                    continue;
                }
                let reply = if call.get_u16(2) == METHOD_UNREGISTER_CONNECTION {
                    edge.unregistrations.fetch_add(1, Ordering::SeqCst);
                    ReplyBody::Empty
                } else {
                    let params = child(&child(&call, 1)?, 0)?;
                    register(edge, &params, conn, conn_id, hostname)?
                };
                send(&mut write, &return_message(question, &reply)).await?;
            }
            // Return (the answer to the bootstrap), Finish and Release.
            _ => {}
        }
    }
    Ok(())
}

async fn send(write: &mut noq::SendStream, bytes: &[u8]) -> Result<(), String> {
    write.write_all(bytes).await.map_err(|e| e.to_string())?;
    write.flush().await.map_err(|e| e.to_string())
}

/// The struct in the pointer `index` of `parent`; an error when it is null.
fn child<'a>(parent: &StructReader<'a>, index: u16) -> Result<StructReader<'a>, String> {
    parent
        .get_struct(index)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("the pointer {index} of an RPC message is null"))
}

enum ReplyBody {
    Empty,
    Details(String),
    /// The cause and, with a retry, its wait.
    Refused(String, Option<Duration>),
}

fn register(
    edge: &QuicEdge,
    params: &StructReader<'_>,
    conn: &noq::Connection,
    conn_id: usize,
    hostname: &mut Option<String>,
) -> Result<ReplyBody, String> {
    let text = |e: pod_core::Failure| e.to_string();
    let auth = child(params, 0)?;
    let client = child(&child(params, 2)?, 0)?;
    let account_tag = auth.get_text(0).map_err(text)?;
    let secret = auth.get_data(1).map_err(text)?;
    let tunnel_id = params.get_data(1).map_err(text)?;
    let issued = edge.api.issued_by_id(&tunnel_id);
    let valid = issued
        .as_ref()
        .is_some_and(|t| t.account_tag == account_tag && t.secret == secret);
    let reply = edge.reply.lock().unwrap().clone();
    let accepted = valid && reply == Reply::Accept;
    edge.registrations.lock().unwrap().push(Registration {
        conn_index: params.get_u8(0),
        account_tag,
        secret,
        tunnel_id: Uuid::from_slice(&tunnel_id).unwrap_or_default(),
        features: client.get_text_list(1).map_err(text)?,
        accepted,
        leg: "quic",
    });
    if let (true, Some(issued)) = (accepted, issued) {
        edge.tunnels
            .lock()
            .unwrap()
            .entry(issued.hostname.clone())
            .or_default()
            .push((conn_id, conn.clone()));
        *hostname = Some(issued.hostname);
        return Ok(ReplyBody::Details("standin-quic1".into()));
    }
    Ok(match reply {
        Reply::Refuse(cause) => ReplyBody::Refused(cause, None),
        Reply::RefuseRetry { cause, after } => ReplyBody::Refused(cause, Some(after)),
        _ => ReplyBody::Refused("the tunnel or its secret is not known".into(), None),
    })
}

/// A `Return` for `question`: `ConnectionResponse` or an empty result.
fn return_message(question: u32, body: &ReplyBody) -> Vec<u8> {
    let mut b = Builder::new();
    let r = b.init_root(1, 1);
    b.set_u16(r, 0, MSG_RETURN);
    let ret = b.init_struct(r, 0, 2, 1);
    b.set_u32(ret, 0, question);
    let payload = b.init_struct(ret, 0, 0, 2);
    match body {
        ReplyBody::Empty => {
            b.init_struct(payload, 0, 0, 0);
        }
        ReplyBody::Details(location) => {
            let results = b.init_struct(payload, 0, 0, 1);
            let response = b.init_struct(results, 0, 1, 1);
            b.set_u16(response, 0, 1);
            let details = b.init_struct(response, 0, 1, 2);
            b.set_data(details, 0, Uuid::new_v4().as_bytes());
            b.set_text(details, 1, location);
        }
        ReplyBody::Refused(cause, retry) => {
            let results = b.init_struct(payload, 0, 0, 1);
            let response = b.init_struct(results, 0, 1, 1);
            b.set_u16(response, 0, 0);
            // ConnectionError: cause, retryAfter (ns), shouldRetry.
            let error = b.init_struct(response, 0, 2, 1);
            b.set_text(error, 0, cause);
            if let Some(after) = retry {
                b.set_u64(
                    error,
                    0,
                    u64::try_from(after.as_nanos()).unwrap_or(u64::MAX),
                );
                b.set_bool(error, 64, true);
            }
        }
    }
    b.to_bytes()
}

/// The front of the QUIC edge: HTTP/1.1 on the loopback, one request for
/// each connection.
async fn front(edge: Arc<QuicEdge>, listener: tokio::net::TcpListener) {
    while let Ok((stream, _)) = listener.accept().await {
        let edge = edge.clone();
        tokio::spawn(async move {
            let _ = front_request(edge, stream).await;
        });
    }
}

async fn front_request(
    edge: Arc<QuicEdge>,
    mut stream: tokio::net::TcpStream,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let (head_len, method, path, headers) = loop {
        let mut slots = [httparse::EMPTY_HEADER; 64];
        let mut request = httparse::Request::new(&mut slots);
        if let Ok(httparse::Status::Complete(len)) = request.parse(&buf) {
            let headers: Vec<(String, String)> = request
                .headers
                .iter()
                .map(|h| {
                    (
                        h.name.to_string(),
                        String::from_utf8_lossy(h.value).to_string(),
                    )
                })
                .collect();
            let method = request.method.unwrap_or("GET").to_string();
            break (
                len,
                method,
                request.path.unwrap_or("/").to_string(),
                headers,
            );
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 || buf.len() > 64 * 1024 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let value = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    let length: usize = value("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while buf.len() < head_len + length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let host = value("host").unwrap_or_default();
    let hostname = host.split(':').next().unwrap_or("").to_string();
    let hop = ["host", "connection", "content-length", "transfer-encoding"];
    let forwarded: Vec<(String, String)> = headers
        .into_iter()
        .filter(|(n, _)| !hop.iter().any(|skip| n.eq_ignore_ascii_case(skip)))
        .collect();
    let body = &buf[head_len..];
    let (status, answer_headers, answer) = edge
        .visit(&hostname, &method, &path, &forwarded, body)
        .await
        // The real edge answers 530 with error 1033 for a tunnel that is
        // not connected.
        .unwrap_or_else(|err| {
            (
                530,
                Vec::new(),
                format!("error code: 1033 ({err})").into_bytes(),
            )
        });
    let mut head = format!("HTTP/1.1 {status} Stand-in\r\n");
    for (name, value) in &answer_headers {
        if hop[1..].iter().any(|skip| name.eq_ignore_ascii_case(skip)) {
            continue;
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        answer.len()
    ));
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&answer).await?;
    stream.shutdown().await
}

/// A request from a visitor to the front at `front`, with `host` as the
/// `Host`. Gives the status, the headers and the body.
pub fn visit_at(
    front: SocketAddr,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, Vec<(String, String)>, String) {
    use std::io::{Read as _, Write as _};
    let mut stream = std::net::TcpStream::connect(front).expect("the front");
    stream.set_read_timeout(Some(VISIT_TIMEOUT)).unwrap();
    let mut request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_string(), v.trim().to_string()))
        .collect();
    (status, headers, body.to_string())
}
