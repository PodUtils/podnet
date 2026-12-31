//! The reverse mode of the WebSocket relay (issue 88): inbound access to a
//! host that has outbound HTTPS only, over the reverse road of `pod-relay`
//! (PodUtils/podcrates). A pair states whether its sessions run the resumable
//! layer or the plain mode, and its two ends follow it (the module `mode`).
//!
//! * `podnet relay pair` asks the relay for a pair (`POST /v1/pair`): a name,
//!   a node token, a connect token and a stop token. podnet keeps the pair in
//!   a file of mode 0600 and prints the connect token for the operator. The
//!   part of the operator can also go to a file.
//! * `podnet relay node` holds the WebSocket `/v1/node/NAME`. For each
//!   `open {id}`, it connects to the local target and answers `ready {id}`
//!   or `reject {id, reason}`. A lost socket is opened again with a backoff.
//!   A close for cause (the pair expired, the operator stopped it, a refused
//!   token) stops the node: a new pair is necessary. After the target shuts
//!   down its write side, the session waits [`HALF_CLOSE_IDLE`] for the last
//!   bytes of the operator (T-196).
//! * `podnet relay connect NAME` opens `/v1/connect/NAME` for the operator,
//!   waits for `ready`, and then copies raw bytes: stdin and stdout (for an
//!   SSH `ProxyCommand`), or each connection of a local listener. After the
//!   end of the input, the answer of the target still comes for
//!   [`EOF_IDLE`] (issue 109).
//!
//! The relay authenticates tokens, not persons: give the connect token only
//! over a channel that you trust.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use pod_relay::pair::PairContext;
use pod_relay::reverse::{self as road, OperatorConfig, OperatorLimits, Outcome};
use pod_ws::ConnectError;
use tokio::io::{AsyncRead, AsyncWrite};

mod flush_each;
pub use flush_each::{FlushEach, LayerGuard};
mod resume;
pub(crate) use resume::{carried, failed, say, tell, Watched};
pub use resume::{
    carry, connect_resumable, connect_sealed, connect_until, layered, layered_with, node_settings,
    run_node_resumable, run_node_sealed, CarryError, Resume,
};
mod seal;
pub(crate) use seal::{seal_above, DOOR, PAIR_ENDED};
mod stdout;
pub use seal::{carry_sealed, e2e_fault, layered_sealed, sealed, Seal};
pub use stdout::{let_go_of_ssh, stdout, ClosesAtEnd};

use crate::exit::{fault, Fault};
use crate::ws_relay::Relay;

mod door;
pub(crate) use door::{PairDoor, Said};
mod expiry;
mod hangup;
pub use hangup::{Hangup, Live};
mod legs;
pub(crate) use legs::{LEAVES_AFTER, LEAVES_WITHIN};
mod life;
pub(crate) use life::{alone as alone_here, lock as lock_pair};
pub(crate) mod limits;
pub use expiry::{expiry_line, left_words, WARN_BEFORE};
pub use limits::Published;
mod mode;
mod node;
pub use mode::{operator_layer, run_node_by_sign};
pub(crate) use mode::{warn_forced, BySign};
pub use node::serve_pair;
pub(crate) use node::{node, run_pairs, NodeEnd};
mod operator_part;
pub use operator_part::{
    check_operator_file, hide_token, read_operator_file, read_token, write_operator_file, Operator,
};
mod pairfile;
mod places;
mod presence;
pub use presence::{presence, Presence, Unasked, RELAY_SESSIONS};
mod stop;
pub use stop::{instances_of_pair, nodes_ended, stop};
mod reach;
pub mod reason;
pub mod ways_file;
pub(crate) use pairfile::plain_names;
pub use pairfile::{file_in, file_of, load, load_to_stop, remove, save};
pub use places::{Places, LONGEST_KEEP, MOST_SESSIONS};
pub use pod_relay::reverse::local::{channel, ChannelHandler, Target};
pub use pod_relay::reverse::{Handler, SessionId, EOF_IDLE, HALF_CLOSE_IDLE};
pub use reach::{Reach, DEFAULT_WAIT, SAYS_WITHIN};

/// The environment variable with the connect token of the operator.
pub const CONNECT_TOKEN_VARIABLE: &str = crate::instances::CONNECT_TOKEN_VARIABLE;
/// The time for a WebSocket handshake and for a call of the relay.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(20);
/// The time for a local connect (the relay reaps a session with no `ready`
/// after 15 s).
const LOCAL_CONNECT: Duration = Duration::from_secs(10);

/// A pair of the relay: the pair of `pod-relay`, with the URL of its relay
/// (its scheme too: a plain relay of a test is `http://`).
pub struct Pair {
    pub name: String,
    /// Milliseconds since the epoch.
    pub expires: u64,
    /// The base URL of the relay.
    pub relay: String,
    /// The pair file, for a pair that came from one: a renewal writes the new
    /// end into it.
    file: Option<PathBuf>,
    inner: pod_relay::pair::Pair,
}

impl std::fmt::Debug for Pair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pair")
            .field("name", &self.name)
            .field("expires", &self.expires)
            .field("relay", &self.relay)
            .field("tokens", &"<redacted>")
            .finish()
    }
}

impl Pair {
    fn of(inner: pod_relay::pair::Pair, relay: String, file: Option<PathBuf>) -> Self {
        Self {
            name: inner.name.clone(),
            expires: u64::try_from(inner.expires_ms).unwrap_or(0),
            relay,
            file,
            inner,
        }
    }

    /// For the node's socket, `/v1/node/NAME`.
    pub fn node_token(&self) -> &str {
        self.inner.node_token()
    }

    /// For the operator's socket, `/v1/connect/NAME`.
    pub fn connect_token(&self) -> &str {
        self.inner.connect_token()
    }

    /// For `/v1/stop/NAME`; empty in a pair file with none.
    pub fn stop_token(&self) -> &str {
        self.inner.stop_token()
    }

    /// The connect token as a person copies it: with the mark of the layer
    /// when the pair states the layer, else bare. It is a credential.
    pub fn connect_token_text(&self) -> String {
        pod_relay::pair::OperatorPart::of(&self.inner)
            .token_text()
            .to_string()
    }

    /// What the pair states about its node: `Some(true)`, the node runs the
    /// resumable layer; `Some(false)`, it does not; `None`, not stated (a
    /// pair of an older podnet).
    pub fn layer(&self) -> Option<bool> {
        self.inner.layered
    }

    /// State whether the node of this pair runs the resumable layer. Do it
    /// before [`save`] and before the part of the operator goes out.
    pub fn state_layer(&mut self, layer: bool) {
        self.inner.layered = Some(layer);
    }

    /// The part of the node for a pair with several ways, from the file beside
    /// the pair file.
    pub fn ways(&self) -> Result<Option<ways_file::NodeWays>> {
        match &self.file {
            Some(file) => ways_file::NodeWays::of(file),
            None => Ok(None),
        }
    }

    /// The file of [`Pair::ways`].
    pub(crate) fn ways_file(&self) -> Option<PathBuf> {
        self.file.as_deref().map(ways_file::beside)
    }

    /// The pair file.
    pub(crate) fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// The lock of the pair file, when no other program of this host has it.
    pub(crate) fn lock(&self) -> Option<crate::instances::Held> {
        self.file.as_deref().and_then(life::lock)
    }

    /// The same pair again.
    pub(crate) fn copy(&self) -> Pair {
        let inner = self.inner.with_expiry(self.inner.expires_ms);
        Pair::of(inner, self.relay.clone(), self.file.clone())
    }

    /// The time that is left; zero when the pair expired.
    pub fn left(&self) -> Duration {
        left_of(self.expires)
    }
}

/// The time that is left before `expires` (milliseconds since the epoch).
fn left_of(expires: u64) -> Duration {
    let end = UNIX_EPOCH + Duration::from_millis(expires);
    end.duration_since(SystemTime::now()).unwrap_or_default()
}

/// The calls of the relay of `relay` about a pair.
fn pair_context(relay: &Relay) -> PairContext<'_> {
    static TRUST: std::sync::OnceLock<pod_ws::Trust> = std::sync::OnceLock::new();
    PairContext {
        ctx: relay.ctx(),
        relay: relay.primary(),
        trust: TRUST.get_or_init(crate::trust::ws_trust),
        timeout: TIMEOUT,
    }
}

/// Ask the relay for a new pair. A name collision (409) is asked again
/// once: names are random. A relay that limits new pairs is 75, and each other
/// failure is 69 (68 for a name that does not resolve).
pub async fn pair(relay: &Relay) -> Result<Pair> {
    if relay.wire() != road::Wire::Tls {
        let plain = anyhow::anyhow!("a pair is made over TLS: {} is a plain relay", relay.url());
        return Err(fault(Fault::Unavailable, plain));
    }
    let inner = pod_relay::pair::create(&pair_context(relay))
        .await
        .map_err(|e| pair_fault(&relay.url(), e))?;
    Ok(Pair::of(inner, relay.url(), None))
}

/// [`pair_error`] with its class: the same command can work soon after a 429.
fn pair_fault(url: &str, error: pod_relay::pair::PairError) -> anyhow::Error {
    let class = match &error {
        pod_relay::pair::PairError::RateLimited { .. } => Fault::TempFail,
        _ => Fault::Unavailable,
    };
    fault(class, pair_error(url, error))
}

/// The error of a request for a pair (T-771). A failure before an answer of
/// the relay (the dial, the proxy, DNS, TLS, a time limit) says that the
/// relay was not reached, with the stage and the class of the failure (68
/// for a name that does not resolve) and the step. An answer of the relay
/// keeps its words.
fn pair_error(url: &str, error: pod_relay::pair::PairError) -> anyhow::Error {
    use pod_relay::pair::PairError;
    match error {
        // T-799: the line of the roots file and its source, config (78).
        PairError::Connect(e @ ConnectError::Roots(_)) => {
            crate::trust::config_fault(&format!("the relay {url} was not reached for a pair"), &e)
        }
        PairError::Connect(
            e @ (ConnectError::Config(_)
            | ConnectError::Dial(_)
            | ConnectError::Tls(_)
            | ConnectError::Timeout { .. }),
        ) => {
            let (stage, class) = e.stage_and_class();
            let text = format!(
                "the relay {url} was not reached for a pair: {e}; check the URL of --relay and the way out of this host (--proxy, DNS)"
            );
            anyhow::Error::new(pod_core::Failure::said(stage, class, text, e))
        }
        other => {
            let text = other.to_string();
            if text.starts_with("the relay") {
                anyhow::anyhow!("{text}")
            } else {
                anyhow::anyhow!("the request for a pair failed: {text}")
            }
        }
    }
}

/// The directory of the pairs: `relay` in the state directory.
pub fn pairs_dir() -> Result<PathBuf> {
    let dir = crate::state::state_dir()?
        .context("no state directory (set XDG_STATE_HOME or HOME)")?
        .join("relay");
    Ok(dir)
}

/// The dial of a TCP target of a node: direct, with podnet's resolver of no
/// DoH, as a local service is on this host or its network.
fn direct_dialer() -> pod_proxy::Dialer {
    let mut settings = pod_proxy::Settings::new("podnet", pod_proxy::ProxyChoice::Direct);
    settings.lowat = None;
    pod_proxy::Dialer::new(settings, crate::resolve::plain())
}

/// Run the node of `pair` until the relay ends the pair. The node renews the
/// pair at half of its life, and warns before the end only when the renewal
/// failed. A lost socket is opened again with a backoff. With `follow` (the
/// pair directory, when no pair name was given), the node takes the next
/// stored pair at the end of the pair, with no new start.
pub async fn run_node(follow: Option<&Path>, pair: Pair, target: &Target) -> Result<()> {
    let handler = Arc::new(local_handler(target));
    run_node_with(follow, pair, handler, &target.to_string()).await
}

/// The handler of a node that connects each session to `target`.
pub(crate) fn local_handler(target: &Target) -> road::LocalHandler {
    road::LocalHandler {
        target: target.clone(),
        timeout: LOCAL_CONNECT,
        dialer: Arc::new(direct_dialer()),
    }
}

/// [`run_node`] with a `handler` of the process in place of a target: each
/// session that the relay opens goes to the handler, with no socket file
/// (T-083). [`channel`] gives a handler whose sessions a service of the
/// process takes. `shown` names the handler in the log and in the ready
/// document.
pub async fn run_node_with<H: Handler>(
    follow: Option<&Path>,
    pair: Pair,
    handler: Arc<H>,
    shown: &str,
) -> Result<()> {
    run_pairs(follow, pair, |pair| {
        Box::pin(node(pair, handler.clone(), shown, Some(follow)))
    })
    .await
}

/// The ready document of a node (issue 119): the key `name` is the name of
/// the instance (`detach::ready` sets it), so the pair is `pair`, with its
/// end.
pub fn node_ready(pair: &Pair, target: &Target) -> serde_json::Value {
    ready_document(&pair.name, &pair.relay, pair.expires, &target.to_string())
}

pub(crate) fn ready_document(
    name: &str,
    relay: &str,
    expires: u64,
    target: &str,
) -> serde_json::Value {
    serde_json::json!({
        "pair": name,
        "relay": relay,
        "target": target,
        "expires": expires,
        "expires_in": left_of(expires).as_secs(),
    })
}

/// The operator side: open a session to the node `name`, wait for `ready`,
/// then copy `input` to the node and the node to `output`. The end of the
/// input does not close the session (issue 109): it ends when the relay
/// closes it, or after [`EOF_IDLE`] with no data of the node. A close other
/// than 1000 is an error (podssh #84): the output can be cut.
pub async fn connect<R, W>(
    relay: &Relay,
    name: &str,
    token: &str,
    input: R,
    output: W,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    connect_within(relay, name, token, (input, output), Reach::default()).await
}

/// [`connect`] with the wait `reach` for a node that is offline and for a
/// relay that does not answer.
pub async fn connect_within<R, W>(
    relay: &Relay,
    name: &str,
    token: &str,
    (input, output): (R, W),
    reach: Reach,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let trust = crate::trust::ws_trust();
    let config = OperatorConfig {
        relay: relay.primary(),
        name,
        connect_token: token,
        trust: &trust,
        ctx: relay.ctx(),
        timeout: TIMEOUT,
        limits: OperatorLimits {
            eof_idle: Some(EOF_IDLE),
            ready_limit: reach.answers(),
            ..OperatorLimits::default()
        },
        wire: relay.wire(),
    };
    let seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Each frame of the node reaches the reader at once (T-315). A node of
    // the resumable layer greets first: the guard stops the session.
    let output = FlushEach::new(LayerGuard::new(output, seen.clone()));
    let io = reach::Again::new(tokio::io::join(input, output));
    let task = reach
        .tries(relay, name)
        .open(|| road::operator::start(&config, io.clone()))
        .await?;
    // A drop of this future stops the session.
    let _stop = reach::Stop(task.abort_handle());
    let outcome = task.await;
    if seen.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(fault(
            Fault::Config,
            anyhow::anyhow!("the node {name} runs the resumable layer (relay node --resume): use relay connect --resume"),
        ));
    }
    match outcome {
        Ok(outcome) => match outcome_error(name, outcome) {
            Some(err) => Err(err),
            None => Ok(()),
        },
        Err(err) => Err(anyhow::Error::new(err).context(format!("the session to {name}"))),
    }
}

/// The error of an operator session that ended as `outcome`; none for a
/// success.
pub(crate) fn outcome_error(name: &str, outcome: Outcome) -> Option<anyhow::Error> {
    let unavailable = |why: String| Some(fault(Fault::Unavailable, anyhow::anyhow!(why)));
    match outcome {
        // The `close` of a node comes as 1000, also when the node ends a
        // session that is not complete (it stops, or its target does not
        // read): then it gives a reason.
        Outcome::Ended { code: 1000, reason } if reason.starts_with("the node") => {
            unavailable(format!("the session to {name} ended: {reason}"))
        }
        Outcome::Interrupted { reason, .. } => {
            unavailable(format!("the session to {name} ended: {reason}"))
        }
        outcome if outcome.is_success() => None,
        Outcome::NeverReady { reason, .. } if reach::says_offline(&reason) => {
            Some(offline_error(name, &reason))
        }
        Outcome::NeverReady { reason, .. } if no_place(&reason) => Some(no_place_error(
            anyhow::anyhow!("the node {name} refused the session: {reason}"),
        )),
        Outcome::NeverReady { code, reason } => match (reason.is_empty(), code) {
            (false, _) => unavailable(format!("the node {name} refused the session: {reason}")),
            (true, Some(code)) => unavailable(format!(
                "the relay closed the session to {name}: {code}{}",
                close_hint(code)
            )),
            (true, None) => unavailable(format!("the relay closed the session to {name}")),
        },
        Outcome::Ended { code, reason } => unavailable(format!(
            "the session to {name} ended: {code} {reason}{}",
            close_hint(code)
        )),
        Outcome::LocalEnd => None,
    }
}

/// The text of a WebSocket upgrade that a hop on the way refused, not the
/// relay: a proxy that does not pass an upgrade answers with its own page
/// (`pod_relay::way_refusal`). The token is not the cause.
pub(crate) fn way_refused(name: &str, err: &ConnectError) -> String {
    let status = match err {
        ConnectError::Refused { status, .. } => status.to_string(),
        _ => "?".into(),
    };
    format!(
        "the session to {name}: a proxy or another hop on the way refused the WebSocket upgrade to the relay \
         (HTTP {status}, not an answer of the relay): use a way out that passes a WebSocket, or the relay \
         from another network"
    )
}

/// The words of a relay that ended a session, before its first byte, because
/// the node takes no session now.
pub(crate) fn outcome_offline(outcome: &Outcome) -> Option<&str> {
    match outcome {
        Outcome::NeverReady { reason, .. } | Outcome::Ended { reason, .. }
            if reach::says_offline(reason) =>
        {
            Some(reason)
        }
        _ => None,
    }
}

/// The node takes no session now, in the `words` of the relay: a later try can
/// reach it.
fn offline_error(name: &str, words: &str) -> anyhow::Error {
    let words = pod_core::text::one_line(words);
    let why = if words.contains("node offline") {
        format!("the node {name} is offline: the relay has no socket of it")
    } else if words.contains("node unavailable") {
        format!("the node {name} is offline, or it has all the sessions that the relay lets it carry ({words})")
    } else {
        format!("the node {name} is offline or does not answer ({words})")
    };
    fault(
        Fault::TempFail,
        crate::hop::with_step(
            "try again soon, or start the node (podnet relay node); --wait SECONDS waits for it (exit 75)",
            anyhow::anyhow!(why),
        ),
    )
}

/// Whether a node ended or refused a session because it has no place for it:
/// the words of its socket (`pod_relay::reverse::serve`), of the layer
/// (`pod_session::budget`) and of the channel. In a burst, the last place can go
/// while the session opens: the layer then says it as a failure of the target.
pub(crate) fn no_place(why: &str) -> bool {
    let why = why
        .strip_prefix("the node could not reach its target: ")
        .unwrap_or(why);
    why == road::node::NO_ROOM
        || (why.starts_with("the node has its ") && why.ends_with(" sessions"))
        || (why.starts_with("this node keeps ") && why.contains("replay buffers"))
}

/// The error of a node with no place: a later try can get in.
pub(crate) fn no_place_error(err: anyhow::Error) -> anyhow::Error {
    let step = "try again when another session of the node ended (exit 75)";
    fault(Fault::TempFail, crate::hop::with_step(step, err))
}

/// The error of an operator socket that did not open.
pub(crate) fn connect_error(name: &str, err: ConnectError) -> anyhow::Error {
    if pod_relay::way_refusal::upgrade_refused(&err) {
        return fault(Fault::Unavailable, anyhow::anyhow!(way_refused(name, &err)));
    }
    if let Some(words) = reach::node_offline(&err) {
        return offline_error(name, words);
    }
    match err {
        ConnectError::Config(why) => fault(Fault::Usage, anyhow::anyhow!(why)),
        err @ ConnectError::Roots(_) => crate::trust::config_fault("", &err),
        ConnectError::Refused {
            status: status @ (401 | 403),
            ..
        } => fault(
            Fault::Config,
            anyhow::anyhow!("the relay refused the connect token for {name} ({status})"),
        ),
        ConnectError::Refused { status, body, .. } => fault(
            // 429: the relay asks for a later try.
            if status == 429 {
                Fault::TempFail
            } else {
                Fault::Unavailable
            },
            anyhow::anyhow!(
                "the relay refused the session to {name}: HTTP {status}: {}",
                body.chars().take(200).collect::<String>()
            ),
        ),
        ConnectError::Dial(pod_proxy::DialError::ProxyRefused {
            proxy,
            target,
            status,
            reason,
        }) => fault(
            Fault::Unavailable,
            crate::egress::proxy_refusal_error(&proxy, &target, status, &reason)
                .context(format!("the session to {name}")),
        ),
        ConnectError::Tls(ref failure) if failure.cut == Some(pod_proxy::Cut::TimedOut) => fault(
            Fault::Unavailable,
            crate::hop::at(
                crate::hop::Hop::TlsTimeout,
                anyhow::Error::new(pod_core::Failure::from(err)),
            )
            .context(format!("the session to {name}")),
        ),
        // The failure keeps the stage of the dial (a proxy, a name) and a
        // TLS handshake timeout maps to Hop::TlsTimeout: the error line gives
        // the hint of its hop (GitHub #697, #698, T-625).
        err => fault(
            Fault::Unavailable,
            anyhow::Error::new(pod_core::Failure::from(err))
                .context(format!("the session to {name}")),
        ),
    }
}

/// What a close code of the relay means, for the error line.
pub use pod_ws::close_hint;

#[cfg(test)]
mod tests {
    use super::*;

    /// T-1019: the words of a node with no place, from its socket, its layer and
    /// its channel, and the ones of a target that failed.
    #[test]
    fn a_node_with_no_place_is_known_by_its_words() {
        let full = road::node::NO_ROOM;
        for (why, want) in [
            (full.to_string(), true),
            (format!("the node could not reach its target: {full}"), true),
            ("the node has its 64 sessions".into(), true),
            (
                "this node keeps 8 resumable sessions (32 MiB of replay buffers)".into(),
                true,
            ),
            (
                "the node could not reach its target: Connection refused".into(),
                false,
            ),
        ] {
            assert_eq!(no_place(&why), want, "{why}");
        }
    }

    /// A clean close with a reason of the node is no whole session: its target
    /// stopped to read, or the node stopped.
    #[test]
    fn a_clean_close_with_a_reason_of_the_node_is_an_error() {
        for (reason, want) in [
            ("", None),
            ("the node's local side does not read", Some(69)),
            ("the node is stopping", Some(69)),
            ("the node is upgrading", Some(69)),
        ] {
            let ended = Outcome::Ended {
                code: 1000,
                reason: reason.into(),
            };
            let got = outcome_error("n1", ended).map(|e| crate::exit::code_of(&e));
            assert_eq!(got, want, "{reason}");
        }
    }

    /// T-771: a request for a pair that did not reach the relay says so,
    /// with the step and the exit code of its cause; an answer of the relay
    /// keeps its words.
    #[test]
    fn a_pair_that_did_not_reach_the_relay_does_not_say_refused() {
        use pod_proxy::DialError;
        use pod_relay::pair::PairError;
        let url = "https://relay.example";
        let connect = |e: ConnectError| PairError::Connect(e);
        let cases: [(PairError, &str, i32); 6] = [
            (
                connect(ConnectError::Dial(DialError::Connect {
                    target: "127.0.0.1:1".into(),
                    detail: "could not connect to 127.0.0.1:1: Connection refused".into(),
                    cut: None,
                    kind: Some(std::io::ErrorKind::ConnectionRefused),
                })),
                "the relay https://relay.example was not reached for a pair: could not connect",
                69,
            ),
            (
                connect(ConnectError::Dial(DialError::Resolve {
                    host: "x.invalid".into(),
                    detail: "could not resolve x.invalid: Name does not resolve".into(),
                    cause: None,
                })),
                "was not reached for a pair: could not resolve x.invalid",
                68,
            ),
            (
                connect(ConnectError::Timeout {
                    step: "the TCP connect",
                    after: Duration::from_secs(10),
                }),
                "was not reached for a pair: the TCP connect timed out",
                69,
            ),
            (
                PairError::NotMade {
                    detail: String::new(),
                },
                "the relay refused to make a pair",
                69,
            ),
            (
                PairError::RateLimited {
                    retry_after: None,
                    detail: String::new(),
                },
                "the relay is limiting new pairs",
                75,
            ),
            (
                connect(ConnectError::Upgrade("no 101".into())),
                "the request for a pair failed: the WebSocket upgrade failed",
                69,
            ),
        ];
        for (error, words, code) in cases {
            let err = pair_fault(url, error);
            let text = crate::exit::text(&err);
            assert!(text.contains(words), "{text}");
            assert!(!text.contains("refused a pair"), "{text}");
            assert_eq!(crate::exit::code_of(&err), code, "{text}");
            if text.contains("not reached") {
                assert!(text.contains("check the URL of --relay"), "{text}");
            }
        }
    }

    // A proxy that refuses the WebSocket upgrade answers with its own page:
    // podnet says so (exit 69), and does not blame the token. The relay's
    // own refusal (`reverse: forbidden`) is still the token (exit 78).
    #[test]
    fn a_refusal_on_the_way_is_not_the_token() {
        let refused = |status, body: &str| ConnectError::Refused {
            status,
            body: body.into(),
            relay: false,
        };
        let err = connect_error("n1", refused(403, ""));
        assert_eq!(crate::exit::code_of(&err), 69, "{err:#}");
        assert!(
            format!("{err:#}").contains("on the way refused the WebSocket upgrade"),
            "{err:#}"
        );
        let err = connect_error("n1", refused(403, "reverse: forbidden\n"));
        assert_eq!(crate::exit::code_of(&err), 78, "{err:#}");
        assert!(format!("{err:#}").contains("connect token"), "{err:#}");
        let err = connect_error("n1", refused(426, "reverse: WebSocket upgrade required"));
        assert_eq!(crate::exit::code_of(&err), 69, "{err:#}");
    }

    fn record(
        name: &str,
        command: &str,
        args: &[&str],
        pair: Option<&str>,
    ) -> crate::instances::Record {
        crate::instances::Record {
            name: name.into(),
            pid: 1,
            supervisor: None,
            started: 0,
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            hash: String::new(),
            cwd: "/".into(),
            state: "ready".into(),
            ready: pair.map(|p| serde_json::json!({ "pair": p })),
            log: String::new(),
            restarts: 0,
            retry_after_s: None,
        }
    }

    // Issue 119: relay stop finds the node instances of its pair.
    #[test]
    fn the_instances_of_a_pair() {
        let records = [
            record("relay-node-a1", "relay node", &[], Some("ssh-box")),
            record(
                "relay-node-b2",
                "relay node",
                &["relay", "node", "ssh-box"],
                None,
            ),
            record("relay-node-c3", "relay node", &[], Some("other")),
            record("ssh-box", "tunnel", &["ssh-box"], None),
        ];
        assert_eq!(
            instances_of_pair(&records, "ssh-box"),
            ["relay-node-a1", "relay-node-b2"]
        );
    }

    // Issue 119: the ready document names the pair and its end.
    #[test]
    fn the_node_ready_document_names_the_pair() {
        let dir = tempfile::tempdir().unwrap();
        let expires = (SystemTime::now() + Duration::from_secs(600))
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let pair = pairfile::tests::written(dir.path(), "ssh-box", expires);
        assert_eq!(pair.relay, "https://relay.example");
        let doc = node_ready(&pair, &Target::parse("127.0.0.1:22").unwrap());
        assert_eq!(doc["pair"], "ssh-box");
        assert!(doc.get("name").is_none());
        assert_eq!(doc["expires"], pair.expires);
        assert_eq!(doc["target"], "127.0.0.1:22");
        assert!(doc["expires_in"].as_u64().unwrap() > 590);
    }
}
