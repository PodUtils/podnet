//! The fake relay of the tests of the reverse mode: the reverse protocol of
//! the relay on loopback.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{CONNECT_TOKEN, NAME, NODE_TOKEN};

use futures::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
pub(crate) struct State {
    /// The messages to the node socket of now.
    pub(crate) node: Option<mpsc::UnboundedSender<Message>>,
    /// The messages to each operator socket, by session id.
    pub(crate) operators: HashMap<String, mpsc::UnboundedSender<Message>>,
    /// How many node sockets came.
    pub(crate) node_sockets: usize,
    /// Drop the first node socket after this many ms.
    pub(crate) drop_first_after: Option<u64>,
    /// How many operator sockets came (each one a relay session).
    pub(crate) operator_sockets: usize,
    /// The cap of the bytes of one relay session, both ways (the relay has
    /// 64 MiB): at the cap, the relay closes the operator socket with 1009.
    pub(crate) cap: Option<usize>,
    /// The bytes of each relay session, both ways, by session id.
    pub(crate) carried: HashMap<String, usize>,
    /// How many relay sessions met the cap.
    pub(crate) capped: usize,
    /// With `Some`, each byte of a binary message that the relay carries,
    /// both ways (the payload of a node frame without its id): what the
    /// relay sees.
    pub(crate) tap: Option<Vec<u8>>,
    /// The end of a pair in ms since the epoch, by its name: the relay then
    /// closes its node socket with `1001 pair expired` and refuses its tokens.
    /// A pair that is not here has no end.
    pub(crate) ends: HashMap<String, u64>,
    /// The pairs that their owner stopped: as an end, with the words of a stop.
    pub(crate) stopped: std::collections::HashSet<String>,
    /// The 403 of each node socket from now on, with this body.
    pub(crate) refuses: Option<&'static str>,
    /// With `true`, a renewal gets no answer yet.
    pub(crate) holds_renewals: bool,
    /// The life in ms that a renewal gives; `None`: this relay renews no pair
    /// (404).
    pub(crate) life: Option<u64>,
    /// How many renewals were asked.
    pub(crate) renewals: usize,
    /// With `true`, the relay takes the upgrade of an operator whose node is
    /// offline and closes it with 1011, in place of a 503.
    pub(crate) late_offline: bool,
    /// The query of each node socket that the relay took.
    pub(crate) queries: Vec<String>,
    /// With `true`, a node socket keeps its name also after its link ended, as
    /// at a relay that did not see the end: a second one gets 409, or with
    /// `replace=1` the name, and the older one `1001 node replaced`.
    pub(crate) holds: bool,
    /// How many node sockets got the 409.
    pub(crate) conflicts: usize,
    /// What the relay says for a node with no socket; none: `node offline`.
    pub(crate) offline_words: Option<&'static str>,
    /// `maxSessions` of the hello: the node refuses one more.
    pub(crate) max_sessions: Option<u32>,
    /// The legs that the node has, as its limit counts them: from the `open` to
    /// a close of either side.
    pub(crate) at_node: std::collections::HashSet<String>,
    /// The operator sockets, by session id, from which the relay reads no more:
    /// the way of the operator is full.
    pub(crate) stuck: std::collections::HashSet<String>,
    /// With `true`, no `open` reaches the node: its host is gone, and the
    /// relay does not know it yet.
    pub(crate) mute: bool,
    /// The count that the status address gives, in place of the true one.
    #[allow(dead_code)]
    pub(crate) says_sessions: Option<usize>,
    /// The status address says that the node is online, also with no socket of it.
    #[allow(dead_code)]
    pub(crate) says_online: bool,
}

impl State {
    fn offline(&self) -> &'static str {
        self.offline_words.unwrap_or("node offline")
    }

    /// End each operator socket, as the relay does when the socket of their node
    /// ended or another one took its place.
    fn node_went(&mut self) {
        for (_, operator) in self.operators.drain() {
            let _ = operator.send(Message::Close(Some(CloseFrame {
                code: CloseCode::from(1011),
                reason: "node disconnected".into(),
            })));
        }
    }
}

fn now_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap().as_millis() as u64
}

/// Whether the pair `name` ended.
fn over(state: &Mutex<State>, name: &str) -> bool {
    let state = state.lock().unwrap();
    state.stopped.contains(name) || state.ends.get(name).is_some_and(|end| *end <= now_ms())
}

/// Answer `POST /v1/renew/NAME`: a new end, 404 with no renewal, or 403 for
/// a pair that ended or a wrong token.
async fn renew(mut socket: tokio::net::TcpStream, state: &Mutex<State>) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut head = vec![0u8; 8192];
    let n = socket.read(&mut head).await.unwrap_or(0);
    let head = String::from_utf8_lossy(&head[..n]).into_owned();
    let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
    let name = path.trim_start_matches("/v1/renew/").to_string();
    let over = over(state, &name);
    state.lock().unwrap().renewals += 1;
    while state.lock().unwrap().holds_renewals {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (status, body) = {
        let mut state = state.lock().unwrap();
        match state.life {
            None => ("404 Not Found", "not found".to_string()),
            Some(_) if over || !head.contains(NODE_TOKEN) => {
                ("403 Forbidden", "reverse: forbidden".to_string())
            }
            Some(life) => {
                let end = now_ms() + life;
                state.ends.insert(name.clone(), end);
                let doc = serde_json::json!({ "name": name, "expires": end });
                ("200 OK", doc.to_string())
            }
        }
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(answer.as_bytes()).await;
    let _ = socket.shutdown().await;
}

/// Keep `bytes` in the tap, when there is one.
fn tap(state: &Mutex<State>, bytes: &[u8]) {
    if let Some(tap) = state.lock().unwrap().tap.as_mut() {
        tap.extend_from_slice(bytes);
    }
}

/// Count `bytes` of the session `id`. At the cap, the relay closes the
/// operator socket with 1009 and forgets the session; then false.
fn count(state: &Mutex<State>, id: &str, bytes: usize) -> bool {
    let mut state = state.lock().unwrap();
    let Some(cap) = state.cap else {
        return true;
    };
    let carried = state.carried.entry(id.to_string()).or_default();
    *carried += bytes;
    if *carried <= cap {
        return true;
    }
    if let Some(operator) = state.operators.remove(id) {
        state.capped += 1;
        let _ = operator.send(Message::Close(Some(CloseFrame {
            code: CloseCode::from(1009),
            reason: "session byte limit".into(),
        })));
    }
    false
}

/// A relay on loopback with the reverse protocol of tcp.ssh.relay.ajam.dev:
/// `/v1/node/NAME` (token NODE_TOKEN) and `/v1/connect/NAME` (token
/// CONNECT_TOKEN). It renews a pair only with [`State::life`].
pub(crate) async fn fake_relay(drop_first_after: Option<u64>) -> (String, Arc<Mutex<State>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(State {
        drop_first_after,
        ..State::default()
    }));
    let shared = state.clone();
    tokio::spawn(async move {
        let mut next_id = 0u32;
        while let Ok((socket, _)) = listener.accept().await {
            next_id += 1;
            let state = shared.clone();
            let id = format!("{next_id:032x}");
            tokio::spawn(serve(socket, state, id));
        }
    });
    (url, state)
}

#[allow(clippy::result_large_err)] // the callback type of tungstenite
async fn serve(socket: tokio::net::TcpStream, state: Arc<Mutex<State>>, id: String) {
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
    let mut first = [0u8; 4];
    if socket.peek(&mut first).await.is_ok() && first == *b"POST" {
        return renew(socket, &state).await;
    }
    let path = Arc::new(Mutex::new(String::new()));
    let seen = path.clone();
    let ends = state.clone();
    let check = move |request: &Request, response: Response| {
        let token = request
            .headers()
            .get("x-relay-token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let path = request.uri().path().to_string();
        let good = (path.starts_with("/v1/node/") && token == NODE_TOKEN)
            || (path == format!("/v1/connect/{NAME}") && token == CONNECT_TOKEN);
        let name = path.rsplit('/').next().unwrap_or("").to_string();
        let refuses = ends.lock().unwrap().refuses;
        if let Some(body) = refuses.filter(|_| path.starts_with("/v1/node/")) {
            let mut refused = ErrorResponse::new(Some(body.into()));
            *refused.status_mut() = http::StatusCode::FORBIDDEN;
            return Err(refused);
        }
        if good && path.starts_with("/v1/node/") {
            let query = request.uri().query().unwrap_or("").to_string();
            let mut state = ends.lock().unwrap();
            if state.holds && state.node.is_some() && !query.contains("replace=1") {
                state.conflicts += 1;
                let mut refused =
                    ErrorResponse::new(Some("reverse: node already connected".into()));
                *refused.status_mut() = http::StatusCode::CONFLICT;
                return Err(refused);
            }
            state.queries.push(query);
        }
        let connects = path.starts_with("/v1/connect/");
        *seen.lock().unwrap() = path;
        // The relay does not know a pair that ended: 403, not offline.
        let offline = good && connects && !over(&ends, &name) && {
            let state = ends.lock().unwrap();
            state.node.is_none() && !state.late_offline
        };
        if offline {
            let words = format!("reverse: {}", ends.lock().unwrap().offline());
            let mut refused = ErrorResponse::new(Some(words));
            *refused.status_mut() = http::StatusCode::SERVICE_UNAVAILABLE;
            return Err(refused);
        }
        if good && !over(&ends, &name) {
            Ok(response)
        } else {
            let mut refused = ErrorResponse::new(Some("reverse: forbidden".into()));
            *refused.status_mut() = http::StatusCode::FORBIDDEN;
            Err(refused)
        }
    };
    let Ok(ws) = tokio_tungstenite::accept_hdr_async(socket, check).await else {
        return;
    };
    let path = path.lock().unwrap().clone();
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    let writer = tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            let close = matches!(message, Message::Close(_));
            if sink.send(message).await.is_err() || close {
                break;
            }
        }
    });
    if path.starts_with("/v1/node/") {
        let drop_after = {
            let mut state = state.lock().unwrap();
            let older = state.node.replace(tx.clone());
            if older.is_some() {
                state.node_went();
            }
            if let Some(older) = older.filter(|_| state.holds) {
                let _ = older.send(Message::Close(Some(CloseFrame {
                    code: CloseCode::from(1001),
                    reason: "node replaced".into(),
                })));
            }
            state.node_sockets += 1;
            if state.node_sockets == 1 {
                state.drop_first_after
            } else {
                None
            }
        };
        let most = state.lock().unwrap().max_sessions;
        let hello = match most {
            Some(most) => format!(r#"{{"type":"hello","version":1,"maxSessions":{most}}}"#),
            None => r#"{"type":"hello"}"#.to_string(),
        };
        let _ = tx.send(Message::text(hello));
        let name = path.trim_start_matches("/v1/node/").to_string();
        let (ending, relay) = (tx.clone(), state.clone());
        tokio::spawn(async move {
            while !ending.is_closed() {
                if over(&relay, &name) {
                    let stopped = relay.lock().unwrap().stopped.contains(&name);
                    let reason = match stopped {
                        true => "operator stopped reverse relay",
                        false => "pair expired",
                    };
                    let _ = ending.send(Message::Close(Some(CloseFrame {
                        code: CloseCode::from(1001),
                        reason: reason.into(),
                    })));
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        if let Some(ms) = drop_after {
            let tx = tx.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                let _ = tx.send(Message::Close(Some(CloseFrame {
                    code: CloseCode::from(1011),
                    reason: "socket error".into(),
                })));
            });
        }
        while let Some(Ok(message)) = stream.next().await {
            match message {
                Message::Text(text) => {
                    let doc: serde_json::Value = serde_json::from_str(text.as_str()).unwrap();
                    let id = doc["id"].as_str().unwrap_or("").to_string();
                    if matches!(doc["type"].as_str(), Some("close" | "reject")) {
                        state.lock().unwrap().at_node.remove(&id);
                    }
                    let operator = state.lock().unwrap().operators.get(&id).cloned();
                    let Some(operator) = operator else { continue };
                    match doc["type"].as_str() {
                        Some("ready") => {
                            // The relay gives the operator the ready of the node
                            // with its id, as `pod-relay` reads it.
                            let _ = operator.send(Message::text(text.to_string()));
                        }
                        Some("reject") => {
                            let _ = operator.send(Message::text(text.to_string()));
                            let _ = operator.send(Message::Close(Some(CloseFrame {
                                code: CloseCode::from(1011),
                                reason: "reject".into(),
                            })));
                        }
                        Some("close") => {
                            let _ = operator.send(Message::Close(Some(CloseFrame {
                                code: CloseCode::Normal,
                                reason: "close".into(),
                            })));
                        }
                        _ => {}
                    }
                }
                Message::Binary(data) => {
                    assert!(data.len() > 32, "a node frame has the id first");
                    let id = std::str::from_utf8(&data[..32]).unwrap().to_string();
                    let operator = state.lock().unwrap().operators.get(&id).cloned();
                    if !count(&state, &id, data.len() - 32) {
                        continue;
                    }
                    tap(&state, &data[32..]);
                    if let Some(operator) = operator {
                        let _ = operator.send(Message::binary(data[32..].to_vec()));
                    }
                }
                _ => {}
            }
        }
        let mut state = state.lock().unwrap();
        let mine = state.node.as_ref().is_some_and(|n| n.same_channel(&tx));
        if mine && !state.holds {
            state.node = None;
            state.node_went();
        }
    } else {
        {
            let mut state = state.lock().unwrap();
            state.operators.insert(id.clone(), tx.clone());
            state.operator_sockets += 1;
        }
        let node = state.lock().unwrap().node.clone();
        let Some(node) = node else {
            let _ = tx.send(Message::Close(Some(CloseFrame {
                code: CloseCode::from(1011),
                reason: state.lock().unwrap().offline().into(),
            })));
            return;
        };
        if !state.lock().unwrap().mute {
            state.lock().unwrap().at_node.insert(id.clone());
            let _ = node.send(Message::text(format!(r#"{{"type":"open","id":"{id}"}}"#)));
        }
        // After a Close, the next read sends the answer to it, and ends.
        while let Some(Ok(message)) = stream.next().await {
            while state.lock().unwrap().stuck.contains(&id) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            if let Message::Binary(data) = message {
                if !count(&state, &id, data.len()) {
                    continue;
                }
                tap(&state, &data);
                let mut frame = id.as_bytes().to_vec();
                frame.extend_from_slice(&data);
                let _ = node.send(Message::binary(frame));
            }
        }
        let _ = node.send(Message::text(format!(r#"{{"type":"close","id":"{id}"}}"#)));
        state.lock().unwrap().at_node.remove(&id);
        let _ = tx.send(Message::Close(None));
    }
    let _ = writer.await;
}
