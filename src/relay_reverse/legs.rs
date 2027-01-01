//! The legs of a session of an operator: each one an operator socket to
//! `/v1/connect/NAME`. The first leg starts the session. A later one takes it
//! after a loss or before the limits of the relay, or ends it at the node when
//! its last words cannot go another way.

use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::task::{ready, Context, Poll};
use std::time::Duration;

use pod_relay::reverse::{self as road, operator, OperatorConfig, OperatorLimits};
use pod_session::client::{self, ClientError, Outcome};
use pod_session::resume::Next;
use pod_session::{
    Ask, Established, HandshakeError, OsEntropy, RefuseCode, Secret, SessionId, Settings,
};
use pod_ws::ConnectError;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::reach::Speaks;
use super::reason::Reason;
use super::{limits, Hangup, Reach, EOF_IDLE, TIMEOUT};
use crate::told::WayTold;
use crate::ws_relay::Relay;
/// The bytes between the layer and a leg, in each direction.
const PIPE: usize = 256 * 1024;
/// A leg on the side of the layer.
pub(super) type Leg = Speaks<DuplexStream>;
/// How long a later leg waits, after the end of its input, for the node to
/// end the relay session (podssh: the far end ends it within 30 s).
const NODE_ENDS: Duration = Duration::from_secs(35);
/// How long the end of a lost leg is awaited, for the log.
pub(super) const LEG_WAIT: Duration = Duration::from_secs(5);
/// How long a leg may take to send the last bytes of a session that ended: the
/// process can end after it, and the `CLOSE` of this end is one of them.
const LAST_BYTES: Duration = Duration::from_secs(2);
/// How long the last words of a stopped operator have on the leg of the session,
/// before a leg of its own says them ([`Legs::leave`]). Its tries have the same
/// pause.
pub(crate) const LEAVES_AFTER: Duration = Duration::from_millis(700);
/// The most time for that leg when no signal gives the limit.
pub(crate) const LEAVES_WITHIN: Duration = Duration::from_secs(8);
/// How long the end of a leg is awaited after its last byte was taken.
const LAST_FRAME: Duration = Duration::from_millis(100);

/// The legs of one session of an operator: each one an operator socket to
/// `/v1/connect/NAME`.
pub(super) struct Legs {
    relay: Relay,
    trust: pod_ws::Trust,
    name: String,
    token: String,
    /// The legs that did not end, the newest last. During a move, the session
    /// can end on the older one.
    open: Mutex<Vec<Carried>>,
    /// The relay refused the connect token on a later leg.
    refused: AtomicBool,
    /// Why the last later leg did not open.
    missed: Mutex<Option<Reason>>,
    reach: Reach,
}

/// What names a session at its node, for its end on a leg of its own.
pub(super) struct Farewell {
    id: SessionId,
    secret: Secret,
}

impl Farewell {
    pub(super) fn of(session: &Established) -> Farewell {
        Farewell {
            id: session.id,
            secret: Secret::from_bytes(*session.secret.bytes()),
        }
    }
}

/// A leg that carries the session.
struct Carried {
    ends: JoinHandle<road::Outcome>,
    /// Ready when the leg took the last byte of this end.
    taken: oneshot::Receiver<()>,
}

/// The side of a leg that the relay session has: it tells the end of the
/// bytes of this end. The bytes that come after the layer left the leg are
/// for nobody. An error for them would end the leg before the last bytes of
/// this end went out.
struct Tells {
    leg: DuplexStream,
    end: Option<oneshot::Sender<()>>,
}

impl AsyncRead for Tells {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.leg).poll_read(cx, buf))?;
        if buf.filled().len() == before && buf.remaining() > 0 {
            if let Some(end) = self.end.take() {
                let _ = end.send(());
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Tells {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.leg).poll_write(cx, buf));
        Poll::Ready(Ok(written.unwrap_or(buf.len())))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        // A pipe in memory holds nothing back.
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.leg).poll_shutdown(cx)
    }
}

impl Legs {
    pub(super) fn new(relay: &Relay, name: &str, token: &str, reach: Reach) -> Legs {
        Legs {
            relay: relay.clone(),
            trust: crate::trust::ws_trust(),
            name: name.to_string(),
            token: token.to_string(),
            open: Mutex::default(),
            refused: AtomicBool::new(false),
            missed: Mutex::default(),
            reach,
        }
    }

    /// The way of the session with why it did not come back, for a program.
    pub(super) fn told(&self) -> Vec<WayTold> {
        let missed = *self.missed.lock().unwrap_or_else(|e| e.into_inner());
        vec![WayTold {
            way: "relay",
            server: self.relay.url(),
            reason: missed.unwrap_or(Reason::RelayUnreachable).word(),
        }]
    }

    /// Whether the relay refused the connect token on a later leg.
    pub(super) fn refused(&self) -> bool {
        self.refused.load(Ordering::SeqCst)
    }

    /// Open a leg. The first leg cannot know the far end: it keeps the wait
    /// of the plain mode after the end of its input. A later leg is a leg
    /// of the layer: the node ends it.
    async fn open(&self, later: bool) -> Result<Leg, ConnectError> {
        let limits = if later {
            OperatorLimits {
                node_ends: Some(NODE_ENDS),
                ..OperatorLimits::default()
            }
        } else {
            OperatorLimits {
                eof_idle: Some(EOF_IDLE),
                ready_limit: self.reach.answers(),
                ..OperatorLimits::default()
            }
        };
        let config = OperatorConfig {
            relay: self.relay.primary(),
            name: &self.name,
            connect_token: &self.token,
            trust: &self.trust,
            ctx: self.relay.ctx(),
            timeout: TIMEOUT,
            limits,
            wire: self.relay.wire(),
        };
        let (link, leg) = tokio::io::duplex(PIPE);
        let (end, taken) = oneshot::channel();
        let end = Some(end);
        let ends = operator::start(&config, Tells { leg, end }).await?;
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|leg| !leg.ends.is_finished());
        open.push(Carried { ends, taken });
        Ok(Speaks::new(link))
    }

    /// End the session of `farewell` at the node. The operator stopped, and the
    /// session did not end soon by itself: its last words wait behind a long
    /// upload, its target reads no more, or it has no leg. Or it ended with no
    /// answer of the node, because nobody reads its output.
    pub(super) async fn leave(&self, farewell: &Farewell, settings: Settings, hangup: &Hangup) {
        // The bytes that still wait are for nobody, and they hold the way.
        for leg in std::mem::take(&mut *self.open.lock().unwrap_or_else(|e| e.into_inner())) {
            leg.ends.abort();
        }
        loop {
            match self.said(farewell, settings, hangup).await {
                Ok(()) => return tracing::debug!("a leg of its own ended the session at the node"),
                Err(why) => tracing::debug!("the session did not end at the node yet: {why}"),
            }
            tokio::time::sleep(LEAVES_AFTER).await;
        }
    }

    /// Say `farewell` on a new leg. After it, the node does not have the
    /// session.
    async fn said(
        &self,
        farewell: &Farewell,
        settings: Settings,
        hangup: &Hangup,
    ) -> Result<(), String> {
        let leg = self.open(true).await.map_err(|e| e.to_string())?;
        tracing::debug!("the last words of the session go on a leg of their own");
        hangup.leaves();
        // No node has this offset. A resume from it stops the older leg and
        // ends the session (`Keeper::run_resumed` of `pod-session`).
        let ask = Ask::Resume {
            id: farewell.id,
            secret: Secret::from_bytes(*farewell.secret.bytes()),
            received: u64::MAX,
        };
        match client::start(leg, ask, settings, &mut OsEntropy).await {
            Ok(client) => {
                let nothing = tokio::io::join(tokio::io::empty(), tokio::io::sink());
                match Box::pin(client.run(nothing)).await {
                    Outcome::Layer(ended) if !ended.end.resumable() => Ok(()),
                    outcome => Err(format!("{outcome:?}")),
                }
            }
            Err(ClientError::Handshake(HandshakeError::Refused {
                code: RefuseCode::UNKNOWN_SESSION,
                ..
            })) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The session goes on over the newest leg: the others carry no bytes of
    /// it, and end by themselves.
    pub(super) fn leave_the_older(&self) {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let older = open.len().saturating_sub(1);
        open.drain(..older);
    }

    /// The session ended: wait until its last bytes went out. How the newest
    /// leg ended, when it did.
    pub(super) async fn last_bytes(&self) -> Option<road::Outcome> {
        let open = std::mem::take(&mut *self.open.lock().unwrap_or_else(|e| e.into_inner()));
        let last = open.into_iter().map(|Carried { mut ends, taken }| async {
            tokio::select! {
                ended = &mut ends => return ended.ok(),
                _ = tokio::time::timeout(LAST_BYTES, taken) => {}
            }
            let ended = tokio::time::timeout(LAST_FRAME, ends).await;
            ended.ok()?.ok()
        });
        futures::future::join_all(last).await.pop().flatten()
    }

    /// The leg of now, when it ended within `wait`: how it ended.
    pub(super) async fn ended(&self, wait: Duration) -> Option<road::Outcome> {
        let newest = self.open.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let Carried { ends, .. } = newest?;
        match tokio::time::timeout(wait, ends).await {
            Ok(Ok(outcome)) => Some(outcome),
            _ => None,
        }
    }

    /// A new leg after a loss, or for a move.
    pub(super) async fn next(&self, moving: bool) -> Next<Leg> {
        if !moving {
            if let Some(outcome) = self.ended(LEG_WAIT).await {
                tracing::debug!("the lost leg ended: {outcome:?}");
                if matches!(outcome, road::Outcome::Ended { code: 1009, .. }) {
                    limits::forget(&self.relay);
                }
            }
        }
        let opened = self.open(true).await;
        *self.missed.lock().unwrap_or_else(|e| e.into_inner()) =
            opened.as_ref().err().map(Reason::of_connect);
        match opened {
            // The new leg goes over the same relay: it keeps the pace.
            Ok(link) if moving => Next::SameRelay(link),
            Ok(link) => Next::Link(link),
            Err(err) if pod_relay::way_refusal::upgrade_refused(&err) => {
                Next::Stop(super::way_refused(&self.name, &err))
            }
            Err(ConnectError::Refused {
                status: status @ (401 | 403),
                ..
            }) => {
                self.refused.store(true, Ordering::SeqCst);
                Next::Stop(format!(
                    "the relay refused the connect token for {} ({status}): the pair expired or was stopped",
                    self.name
                ))
            }
            Err(ConnectError::Config(why)) => Next::Stop(why),
            // T-799: the line of the roots file and its source.
            Err(err @ ConnectError::Roots(_)) => Next::Stop(
                crate::trust::roots_failure()
                    .map(|failure| failure.to_string())
                    .unwrap_or_else(|| err.to_string()),
            ),
            Err(err) => Next::Retry(err.to_string()),
        }
    }
}

/// The first leg, and beside its dial the limits of the relay when they are
/// not known ([`limits::learn`]): the leg waits for them for a short time
/// only.
pub(super) async fn open_first(legs: &Legs) -> Result<Leg, ConnectError> {
    let mut learn = std::pin::pin!(limits::learn(&legs.relay, TIMEOUT));
    let mut open = std::pin::pin!(legs.open(false));
    let (link, learnt) = tokio::select! {
        link = &mut open => (link, false),
        () = &mut learn => (open.await, true),
    };
    let link = link?;
    if !learnt {
        let _ = tokio::time::timeout(limits::SESSION_WAITS, learn).await;
    }
    Ok(link)
}
