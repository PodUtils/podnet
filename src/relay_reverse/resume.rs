//! The resumable layer on the reverse road (T-087): a session of
//! `relay connect --resume` outlives the limits of the relay (the bytes
//! that it publishes and 12 h for each relay session) and the loss of a leg.
//!
//! `pod-session` of PodUtils/podcrates does the work. This module is the
//! glue:
//!
//! * The node ([`run_node_resumable`]) runs the far end of the layer for
//!   each session: `pod_relay::reverse::Layered` over the handler of the
//!   target ([`layered`]). A resume goes on with the connection to the
//!   target that the session kept.
//! * The operator ([`connect_resumable`]) runs the client of the layer. Its
//!   first leg is one operator socket to `/v1/connect/NAME`. After the loss
//!   of a leg, and before a leg meets the limits of the relay ([`Resume`]),
//!   it opens `/v1/connect/NAME` again, and the layer moves the session to
//!   the new leg.
//! * A node with no layer greets with no `GREETING`: the session then runs
//!   in the plain mode on its first leg, with a warning.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::Result;
use pod_core::{Event, Level};
use pod_relay::relay::{is_unlimited, reverse_move_bytes, reverse_window};
use pod_relay::reverse::Layered;
use pod_session::budget::Tell;
use pod_session::client::{self, ClientError, Found, Outcome};
use pod_session::early::{ssh_line, Early};
use pod_session::resume::{self, Next, Note};
use pod_session::{Ask, End, Ended, GiveUp, OsEntropy, Settings};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::legs::{open_first, Farewell, Legs, LEAVES_AFTER, LEAVES_WITHIN, LEG_WAIT};
use super::reason::Reason;
use super::seal::{seal_on, Seal};
use super::{
    events, limits, local_handler, no_place_error, offline_error, outcome_error, outcome_offline,
    roomy, run_node_with, FlushEach, Handler, Hangup, Pair, Places, Published, Reach, Roomy,
    Target,
};
use crate::exit::{fault, Fault};
use crate::told::Told;
use crate::ws_relay::Relay;

/// The limits of one leg after which the operator moves the session to a
/// new leg.
#[derive(Debug, Clone, Copy)]
pub struct Resume {
    /// The bytes of one leg, both ways. `None`: the limit that the relay
    /// publishes says it (`reverse_move_bytes` of `pod-relay`: three quarters
    /// of it, and no move at a relay with no limit); at a relay that
    /// publishes nothing, 48 MiB.
    pub move_bytes: Option<u64>,
    /// The age of one leg: under the limit of the relay (12 h). Default
    /// 11 h.
    pub move_age: Duration,
    /// The most bytes of one relay session, in place of what the relay
    /// publishes. A move must reach the new leg under it, heads and window
    /// counted (`Settings::under_cap` of `pod-session`, COORD-126).
    pub cap: Option<u64>,
    /// The wait for a node that is offline and for a relay that does not
    /// answer, before the session starts.
    pub reach: Reach,
}

impl Default for Resume {
    fn default() -> Self {
        Resume {
            move_bytes: None,
            move_age: resume::MOVE_AGE,
            cap: None,
            reach: Reach::default(),
        }
    }
}

impl Resume {
    /// The settings of the client of the layer at a relay that `published`
    /// its limits. The client asks for the end of one direction (`end.v1`):
    /// after the end of its input, the answer of the target still comes.
    /// A move that cannot reach the new leg under the cap is a usage error
    /// that names the largest move under it.
    pub fn settings(&self, published: Published) -> Result<Settings> {
        let cap = self.cap.or(published.cap).filter(|cap| *cap > 0);
        let settings = Settings {
            move_bytes: self.move_bytes.unwrap_or_else(|| reverse_move_bytes(cap)),
            move_age: self.move_age,
            half_close: true,
            client_deadline: self.reach.resume,
            ..Settings::default()
        }
        .with_pair_window(reverse_window(published.queue, cap));
        match cap.filter(|cap| !is_unlimited(*cap)) {
            Some(cap) => settings
                .under_cap(cap)
                .map_err(|e| fault(Fault::Usage, anyhow::Error::new(e))),
            None => Ok(settings),
        }
    }
}

/// The settings of the far end of the layer on a node.
pub fn node_settings() -> Settings {
    Places::default().settings()
}

/// A handler whose sessions run the far end of the layer over the sessions
/// of `inner`, with the default places of a node.
pub fn layered<H: Handler>(inner: H) -> Layered<Roomy<H>> {
    layered_with(inner, Places::default())
}

/// [`layered`] with `places` in place of the default. The log says when the
/// node has no place for a session, one time in a minute at most.
pub fn layered_with<H: Handler>(inner: H, places: Places) -> Layered<Roomy<H>> {
    roomy(inner, places).0
}

/// Where a node says that it has no place, and the flags that change it.
pub(crate) fn tell() -> Tell {
    Tell::new(Arc::new(log), "--sessions and --keep of relay node")
}

/// The lines of the layer on a node: its places with their level, and each
/// resume with `-v`.
pub(crate) fn log(event: Event) {
    match event.level {
        Level::Info => tracing::debug!(kind = event.kind, "{event}"),
        Level::Warn => tracing::warn!(kind = event.kind, "{event}"),
    }
}

/// [`super::run_node`] with the far end of the layer for each session
/// (`relay node --resume`).
pub async fn run_node_resumable(
    follow: Option<&std::path::Path>,
    pair: Pair,
    target: &Target,
) -> Result<()> {
    let handler = Arc::new(layered(local_handler(target)));
    run_node_with(follow, pair, handler, &target.to_string()).await
}

/// [`run_node_resumable`] with the end-to-end channel above the layer
/// (`relay node --resume --seal`): the node dials the target only for an
/// operator whose key is in the allow list of `seal`.
pub async fn run_node_sealed(
    follow: Option<&std::path::Path>,
    pair: Pair,
    target: &Target,
    seal: &Seal,
    places: Places,
) -> Result<()> {
    tracing::info!(
        key = %seal.public().display_fingerprint(),
        "the sessions of the node are sealed end to end"
    );
    let sealed = super::seal::sealed(local_handler(target), seal);
    let (handler, counts) = roomy(sealed, places);
    let handler = Arc::new(handler);
    let shown = target.to_string();
    super::run_pairs(follow, pair, |pair| {
        super::mode::warn_forced(&pair, Some(true));
        Box::pin(super::node(
            pair,
            handler.clone(),
            &shown,
            Some(follow),
            Some(counts.clone()),
        ))
    })
    .await
}

/// Why [`carry`] failed.
#[derive(Debug)]
pub enum CarryError {
    /// The handshake of the layer on the first leg failed.
    Start(ClientError),
    /// The session ended with this end, after its start.
    Ended(String),
    /// `next` stopped the session with these words.
    Stopped(String),
    /// The node ended the session and gave this reason: its target was not
    /// reached or failed, or the node has no place for a session.
    Refused(String),
    /// The end-to-end channel above the layer failed (T-087, `--seal`).
    Channel(pod_e2e::Error),
}

impl std::fmt::Display for CarryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CarryError::Start(e) => write!(f, "{e}"),
            CarryError::Ended(why) | CarryError::Stopped(why) => f.write_str(why),
            CarryError::Refused(why) => write!(f, "the node ended the session: {why}"),
            CarryError::Channel(e) => write!(f, "the end-to-end channel: {e}"),
        }
    }
}

impl std::error::Error for CarryError {}

/// Carry `app` in a session of the layer. `first` is the first leg. After
/// the loss of a leg, `next(false)` gives a new leg; before a leg meets the
/// limits of `settings`, `next(true)` gives the leg of the move. A far end
/// with no layer gets the bytes as they are, on the first leg alone.
pub async fn carry<L, A, N, F>(
    first: L,
    app: A,
    settings: Settings,
    next: N,
) -> Result<(), CarryError>
where
    L: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    A: AsyncRead + AsyncWrite + Unpin + Send,
    N: FnMut(bool) -> F,
    F: Future<Output = Next<L>>,
{
    let client = client::start(first, Ask::New, settings, &mut OsEntropy)
        .await
        .map_err(CarryError::Start)?;
    carry_on(client, app, (next, say), &AtomicBool::new(false)).await
}

/// [`carry`] of a session whose layer started on its first leg. `note` gets
/// each step of the session. `unsure` is set when `app` took no more bytes: the
/// session then ends here with no answer of the node.
pub(super) async fn carry_on<L, A, N, F>(
    client: client::Client<L>,
    app: A,
    (mut next, note): (N, impl FnMut(Note)),
    unsure: &AtomicBool,
) -> Result<(), CarryError>
where
    L: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    A: AsyncRead + AsyncWrite + Unpin + Send,
    N: FnMut(bool) -> F,
    F: Future<Output = Next<L>>,
{
    match client.found() {
        found @ Found::Plain { .. } => tracing::warn!(
            "{found}: the session runs in the plain mode, and it ends at the limits of the relay (the node does not run the layer)"
        ),
        found => tracing::debug!("{found}"),
    }
    let connect = move |ended: &Ended| next(matches!(ended.end, End::Moving));
    let app = Watched { app, unsure };
    // On the heap: the future of the layer is large for the stack of a
    // debug build.
    let outcome = Box::pin(resume::run(client, app, connect, note, &mut OsEntropy)).await;
    carried(outcome)
}

/// How a session of the layer ended.
pub(crate) fn carried(outcome: Outcome) -> Result<(), CarryError> {
    match outcome {
        Outcome::Plain(None) => Ok(()),
        Outcome::Plain(Some(e)) => Err(CarryError::Ended(format!("the session failed: {e}"))),
        Outcome::Layer(ended) => match ended.end {
            // A clean end has no reason (`pod_session::cause`).
            End::Closed(why) if !why.is_empty() => Err(CarryError::Refused(why)),
            End::LocalEnd | End::Closed(_) => Ok(()),
            End::GaveUp(gave_up) if gave_up.cause == GiveUp::Stopped => {
                Err(CarryError::Stopped(gave_up.reason))
            }
            End::GaveUp(gave_up) => Err(CarryError::Ended(forgotten(format!(
                "no new leg carried the session on: {gave_up}"
            )))),
            end => Err(CarryError::Ended(format!(
                "the session ended: {}",
                end.loss()
            ))),
        },
    }
}

/// `why` with a true cause for a session that the node does not know any more.
/// `pod-session` names a restart alone (`deadline::forgotten`), but a node also drops
/// its sessions when it takes its next pair.
fn forgotten(why: String) -> String {
    why.replace(
        "it was likely restarted",
        "the node was started again, or it has another pair now; connect again, and when that is refused, get the connect token or the operator file of the new pair",
    )
}

/// The application of a session: it notes a write that failed.
pub(crate) struct Watched<'a, A> {
    pub(crate) app: A,
    pub(crate) unsure: &'a AtomicBool,
}

impl<A> Watched<'_, A> {
    fn noted<T>(&self, done: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if matches!(done, Poll::Ready(Err(_))) {
            self.unsure.store(true, Ordering::SeqCst);
        }
        done
    }
}

impl<A: AsyncRead + Unpin> AsyncRead for Watched<'_, A> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.app).poll_read(cx, buf)
    }
}

impl<A: AsyncWrite + Unpin> AsyncWrite for Watched<'_, A> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.app).poll_write(cx, buf);
        self.noted(written)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let flushed = Pin::new(&mut self.app).poll_flush(cx);
        self.noted(flushed)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.app).poll_shutdown(cx)
    }
}

/// Say a step of the session: a loss and a resume always, a move and an
/// attempt with `-v`.
pub(crate) fn say(note: Note) {
    match note {
        Note::Moved { bytes, age, resent } => tracing::debug!(
            bytes,
            age_s = age.as_secs(),
            resent,
            "the session moved to a new leg before the limits of the relay"
        ),
        Note::Lost { why } => {
            tracing::info!("the session lost its leg ({why}); it waits for a new leg")
        }
        Note::Resumed { resent, after } => tracing::info!(
            resent,
            after_ms = after.as_millis() as u64,
            "the session resumed on a new leg"
        ),
        Note::MoveFailed { why } => {
            tracing::warn!("the move to a new leg failed ({why}); the old leg goes on")
        }
        Note::Retry { why, wait } => tracing::debug!(
            wait_ms = wait.as_millis() as u64,
            "a new leg did not open: {why}"
        ),
        other => tracing::debug!("{other:?}"),
    }
}

/// The operator side with the layer (`relay connect --resume`): as
/// [`super::connect`], and the session moves to a new leg before the limits
/// of the relay, and resumes after the loss of a leg.
pub async fn connect_resumable<R, W>(
    relay: &Relay,
    name: &str,
    token: &str,
    input: R,
    output: W,
    resume: Resume,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let never = Hangup::default();
    connect_until(relay, name, token, (input, output), (resume, None), &never).await
}

/// [`connect_resumable`] with the end-to-end channel above the layer
/// (`relay connect --resume --seal`): the key of the node must be in the
/// allow list of `seal` (else exit 77), and the node must let in the key
/// of this end (else exit 77).
pub async fn connect_sealed<R, W>(
    relay: &Relay,
    name: &str,
    token: &str,
    input: R,
    output: W,
    resume: Resume,
    seal: &Seal,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (app, never) = ((input, output), Hangup::default());
    connect_until(relay, name, token, app, (resume, Some(seal)), &never).await
}

/// [`connect_resumable`], or [`connect_sealed`] with a seal, until `hangup`
/// stops the operator. `input` is the one of [`Hangup::session`].
pub async fn connect_until<R, W>(
    relay: &Relay,
    name: &str,
    token: &str,
    (input, output): (R, W),
    (resume, seal): (Resume, Option<&Seal>),
    hangup: &Hangup,
) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let legs = Arc::new(Legs::new(relay, name, token, resume.reach));
    // A bad move of the caller is an error before the first dial.
    resume.settings(Published::default())?;
    let mut tries = resume.reach.tries(relay, name);
    let begun = seal.map(Seal::begin).transpose();
    let begun = begun.map_err(|e| failed(name, e))?;
    let mut input = Early::new(input);
    // The layer starts before the first byte of the input is read, so a node
    // that is offline costs a try and no byte.
    let (client, settings) = loop {
        let first = tries.open(|| open_first(&legs)).await?;
        let settings = resume.settings(limits::published(relay))?;
        let early = match &begun {
            Some(begun) => begun.first().to_vec(),
            None => {
                input.beside(std::future::ready(())).await;
                ssh_line(input.held()).to_vec()
            }
        };
        let e = match client::start_early(first, settings, &mut OsEntropy, &early).await {
            Ok(client) => {
                if begun.is_none() {
                    input.went(early.len());
                    crate::stdio::said_layer();
                }
                break (client, settings);
            }
            Err(e) => e,
        };
        // The leg ended before the handshake: its outcome says why (a node
        // that is offline, a refusal of the node, a close of the relay).
        let outcome = legs.ended(LEG_WAIT).await;
        if let Some(words) = outcome.as_ref().and_then(outcome_offline) {
            if tries.again(words).await {
                continue;
            }
            return Err(offline_error(name, words));
        }
        return Err(match outcome.and_then(|o| outcome_error(name, o)) {
            Some(err) => err,
            None => Reason::RelayUnreachable.fault(
                Fault::Unavailable,
                anyhow::Error::new(e).context(format!("the session to {name}")),
            ),
        });
    };
    let plain = matches!(client.found(), Found::Plain { .. });
    // Each frame of the node reaches the reader at once (T-315).
    let app = tokio::io::join(input, FlushEach::new(output));
    let next = {
        let legs = legs.clone();
        move |moving: bool| {
            let legs = legs.clone();
            async move { legs.next(moving).await }
        }
    };
    let at = || ("relay", relay.url());
    let steps = events::Steps::of(name, client.established(), &settings, at());
    let note = |note: Note| {
        steps.step(&note, at);
        if matches!(note, Note::Moved { .. } | Note::Resumed { .. }) {
            legs.leave_the_older();
        }
        say(note);
    };
    let farewell = client.established().map(Farewell::of);
    let unsure = AtomicBool::new(false);
    let session = async {
        match begun {
            None => carry_on(client, app, (next, note), &unsure).await,
            Some(begun) => seal_on(client, app, (next, note), begun, &unsure).await,
        }
    };
    let late = async {
        hangup.stopped().await;
        tokio::time::sleep(LEAVES_AFTER).await;
        match &farewell {
            Some(farewell) => farewell,
            None => std::future::pending().await,
        }
    };
    let result = tokio::select! {
        result = session => result,
        () = steps.watch(|| legs.told()) => unreachable!("the watch does not end"),
        farewell = late => {
            hangup.left();
            legs.leave(farewell, settings, hangup).await;
            return Ok(());
        }
    };
    if let Some(farewell) = farewell.filter(|_| unsure.load(Ordering::SeqCst)) {
        let leave = legs.leave(&farewell, settings, hangup);
        let _ = tokio::time::timeout(LEAVES_WITHIN, leave).await;
    }
    let last = legs.last_bytes().await;
    match result {
        // With no layer, only the relay session says whether the output is
        // complete.
        Ok(()) if plain => match last.and_then(|last| outcome_error(name, last)) {
            Some(err) => Err(err),
            None => Ok(()),
        },
        Ok(()) => Ok(()),
        Err(CarryError::Stopped(why)) if legs.refused() => {
            let over = fault(Fault::Config, anyhow::anyhow!(why));
            Err(crate::exit::tell(over, Reason::PairOver.told_started()))
        }
        Err(e) => {
            let cut = matches!(&e, CarryError::Ended(_) | CarryError::Stopped(_));
            let error = failed(name, e);
            Err(match cut {
                true => {
                    let told = Told {
                        ways: legs.told(),
                        ..Reason::Cut.told()
                    };
                    crate::exit::tell(error, told)
                }
                false => error,
            })
        }
    }
}

/// The error of the session to `name` that failed with `error`, with its exit
/// class.
pub(crate) fn failed(name: &str, error: CarryError) -> anyhow::Error {
    match error {
        CarryError::Refused(ref why) => {
            let reason = Reason::of_refusal(why);
            let e = anyhow::Error::new(error).context(format!("the session to {name}"));
            match reason {
                Reason::NodeFull => no_place_error(e),
                reason => reason.fault(Fault::Unavailable, e),
            }
        }
        // 77 for a key that is refused at either end, 78 for no shared
        // suite.
        CarryError::Channel(e) => {
            let reason = Reason::of_channel(&e);
            let e = super::seal::e2e_fault(e).context(format!("the sealed session to {name}"));
            reason.tell(e)
        }
        // No byte went before the layer started.
        e @ CarryError::Start(_) => Reason::RelayUnreachable.fault(
            Fault::Unavailable,
            anyhow::Error::new(e).context(format!("the session to {name}")),
        ),
        e => Reason::Cut.fault(
            Fault::Unavailable,
            anyhow::Error::new(e).context(format!("the session to {name}")),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-1059: the words of `pod-session` for a session that the far end lost early
    /// name a restart alone. The words for one that waited too long stay.
    #[test]
    fn a_session_that_the_node_dropped_names_both_causes() {
        use pod_session::deadline;
        let kept = Duration::from_secs(600);
        for (away, both) in [(3, true), (900, false)] {
            let away = (Duration::from_secs(away), "a time".to_string());
            let said = deadline::forgotten("unknown session", kept, &away);
            let line = forgotten(said.clone());
            assert!(!line.contains("likely restarted"), "{line}");
            assert_eq!(line.contains("it has another pair now"), both, "{line}");
            assert_eq!(line == said, !both, "{line}");
        }
    }

    /// The moves and the window follow what the relay publishes, and a move
    /// of the caller that cannot reach the new leg under the cap is refused
    /// with the largest one (T-476, `Settings::under_cap`).
    #[test]
    fn the_moves_follow_the_limits_that_the_relay_publishes() {
        const MIB: u64 = 1 << 20;
        const NO_CAP: u64 = 9_007_199_254_740_991;
        // The published cap and queue, the move of the caller; the move and
        // the window that result, or none for a refusal.
        type Row = (Option<u64>, Option<u64>, Option<u64>, Option<(u64, usize)>);
        let rows: [Row; 9] = [
            (None, None, None, Some((48 * MIB, 768 << 10))),
            (Some(0), None, None, Some((48 * MIB, 768 << 10))),
            (Some(64 * MIB), None, None, Some((48 * MIB, 768 << 10))),
            (
                Some(256 * MIB),
                Some(8 * MIB),
                None,
                Some((192 * MIB, 6 << 20)),
            ),
            (Some(8 * MIB), Some(8 * MIB), None, Some((6 * MIB, 1 << 20))),
            (Some(NO_CAP), Some(8 * MIB), None, Some((0, 6 << 20))),
            (Some(u64::MAX), None, None, Some((0, 768 << 10))),
            (
                Some(64 * MIB),
                None,
                Some(63 * MIB),
                Some((63 * MIB, 768 << 10)),
            ),
            (Some(64 * MIB), None, Some(64 * MIB), None),
        ];
        for (cap, queue, move_bytes, want) in rows {
            let resume = Resume {
                move_bytes,
                ..Resume::default()
            };
            let row = format!("cap {cap:?}, queue {queue:?}, move {move_bytes:?}");
            match (resume.settings(Published { cap, queue }), want) {
                (Ok(settings), Some((moves, window))) => {
                    assert_eq!(settings.move_bytes, moves, "{row}");
                    assert_eq!(settings.window, Some(window), "{row}");
                    assert!(settings.replay_capacity >= window, "{row}");
                    assert_eq!(settings.move_age, Duration::from_secs(11 * 3600));
                    assert!(settings.half_close);
                }
                (Err(e), None) => {
                    assert_eq!(crate::exit::code_of(&e), crate::exit::USAGE);
                    let cap = cap.unwrap().to_string();
                    assert!(format!("{e:#}").contains(&cap), "{e:#}");
                }
                (got, want) => panic!("{row}: {got:?}, not {want:?}"),
            }
        }
    }
}
