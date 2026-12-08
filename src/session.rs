//! The resume of a link after the loss of its carrier (T-263).
//!
//! `pod-session` of PodUtils/podcrates does the work (podcrates call C119):
//! each side numbers the bytes that it sends with offsets that never reset,
//! the first carrier sets a session id and a 256-bit secret, and after a
//! loss the dialer proves the secret on a new carrier and both sides send
//! again from the offset of the other. This module is the glue. The link of
//! [`crate::link`] runs over the application side of a session, so the
//! stream table of the link survives the loss of a carrier:
//!
//! * [`Session::dial`] is the dialer. It starts the session on a first
//!   carrier and asks `connect` for a new carrier after each loss.
//! * [`Far::accept`] is the listener. It takes each carrier: a new session
//!   gives a [`Link`]; a resume joins the session that it names.
//! * The window is a value of the caller from [`RESUME_WINDOW`] (10
//!   minutes) to [`LONGEST_WINDOW`] (72 hours, the ceiling of
//!   `pod-session`): the setting `resume_deadline`, at both sides
//!   ([`check_window`], [`parse_window`], T-685). After it, the far end has
//!   forgotten the session, and the resume fails with [`ResumeExpired`]
//!   (exit 69). [`link_settings`] sets `dead_after` of the link to the
//!   window, so that the link does not end as dead before the window ends.
//! * [`ladder`] gives the dialer a list of carriers, the cheapest first,
//!   and the listener a [`ladder::Gate`] over many doors (T-686).

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::anyhow;
pub use pod_core::Profile;
use pod_session::client::{self, ClientError, Found, Outcome};
use pod_session::keep::Keeper;
use pod_session::record::RefuseCode;
use pod_session::resume;
pub use pod_session::resume::{Next, Note};
use pod_session::{far, Ask, End, GiveUp, LinkError, OsEntropy, Role as SessionRole};
pub use pod_session::{Ended, SessionId, Settings};
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::exit::{self, Fault};
use crate::link::{self, Link, Role};

pub mod ladder;

/// How long a session waits for a new carrier after a loss: 10 minutes.
/// It is also the shortest window that a caller can set.
pub const RESUME_WINDOW: Duration = resume::RESUME_DEADLINE;

/// The longest window: 72 hours, the ceiling of the deadline that
/// `pod-session` names in its `GREETING`.
pub const LONGEST_WINDOW: Duration = pod_session::deadline::LONGEST;

/// The features of the layer of a link: the replay buffer and the
/// heartbeat. No `move.v1`: no relay with a cap is between the two ends,
/// so the session has no reason to move while its carrier lives.
const FEATURES: &[&str] = &["replay.v1", pod_session::HEARTBEAT];

fn usage(why: String) -> anyhow::Error {
    exit::fault(Fault::Usage, anyhow!(why))
}

/// The words of `window` with no rounding: `N h` or `N min` when it is a
/// whole number of hours or minutes, else `N s` (T-707). The `span` of
/// `pod-session` rounds down to whole minutes, so a window of 599 s and
/// one of 600 s have the same words.
pub fn window_words(window: Duration) -> String {
    let seconds = window.as_secs();
    match seconds {
        0 => "0 s".to_string(),
        _ if seconds.is_multiple_of(3600) => format!("{} h", seconds / 3600),
        _ if seconds.is_multiple_of(60) => format!("{} min", seconds / 60),
        _ => format!("{seconds} s"),
    }
}

/// `window` when it is in the range [`RESUME_WINDOW`] to
/// [`LONGEST_WINDOW`]; else exit 64 with one line.
pub fn check_window(window: Duration) -> anyhow::Result<Duration> {
    if window < RESUME_WINDOW || window > LONGEST_WINDOW {
        return Err(usage(format!(
            "--resume: the window of {} is out of the range {} to {}",
            window_words(window),
            window_words(RESUME_WINDOW),
            window_words(LONGEST_WINDOW)
        )));
    }
    Ok(window)
}

/// The window of the text `N`, `Ns`, `Nm` or `Nh` (seconds, minutes,
/// hours), checked by [`check_window`]. A text of another form exits 64.
pub fn parse_window(text: &str) -> anyhow::Result<Duration> {
    let (digits, unit) = match text.find(|c: char| !c.is_ascii_digit()) {
        Some(at) => text.split_at(at),
        None => (text, "s"),
    };
    let scale = match unit {
        "s" => Some(1),
        "m" => Some(60),
        "h" => Some(3600),
        _ => None,
    };
    let seconds = match (digits.parse::<u64>(), scale) {
        (Ok(n), Some(scale)) => n.saturating_mul(scale),
        _ => {
            return Err(usage(format!(
                "--resume: {text:?} is not a window: give a number and a unit (s, m or h), for example 30m or 12h"
            )))
        }
    };
    check_window(Duration::from_secs(seconds))
}

/// The bytes between the layer and the link, in each direction.
const PIPE: usize = 256 * 1024;

/// The settings of the layer for a window of `window`, under the default
/// profile.
pub fn settings(window: Duration) -> Settings {
    settings_under(window, &Profile::DEFAULT)
}

/// The settings of the layer for a window of `window` under `profile`
/// (T-687, `--link-profile`): the chunk, the ping and the dead time come
/// from the profile (`pod_session::Settings::for_profile`). The window
/// stays the window of the caller (`--resume`). Under
/// [`Profile::DEFAULT`] each value is the value of [`settings`] before the
/// profile. Both ends select the same profile.
pub fn settings_under(window: Duration, profile: &Profile) -> Settings {
    let derived = Settings {
        features: FEATURES,
        ..Settings::default()
    }
    .for_profile(profile);
    Settings {
        resume_deadline: window,
        ..derived
    }
}

/// `base`, with a dead time of the link at the window or more. A link ends
/// as dead when its peer is silent for `dead_after`; while the carrier is
/// lost the peer is silent for the window.
pub fn link_settings(base: link::Settings, window: Duration) -> link::Settings {
    link::Settings {
        dead_after: base.dead_after.max(window),
        ..base
    }
}

/// The session ended because the window ended: no new carrier came in
/// `window`, or the far end had forgotten the session when one came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeExpired {
    /// The window of the session.
    pub window: Duration,
    /// What `pod-session` said.
    pub reason: String,
}

impl std::fmt::Display for ResumeExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the resume window of {} s ended: {}",
            self.window.as_secs(),
            self.reason
        )
    }
}

impl std::error::Error for ResumeExpired {}

/// The expiry that `end` means, when it means one: the far end does not
/// know the session, or no new link came in the window (the typed cause of
/// `End::GaveUp`, podcrates A12), or a `REFUSE` with the code
/// `UNKNOWN_SESSION`.
pub fn expired(end: &End, window: Duration) -> Option<ResumeExpired> {
    let reason = match end {
        End::GaveUp(gave_up)
            if matches!(gave_up.cause, GiveUp::UnknownSession | GiveUp::WindowEnded) =>
        {
            gave_up.reason.clone()
        }
        End::Broken(LinkError::Refused { code, reason })
            if *code == RefuseCode::UNKNOWN_SESSION =>
        {
            format!("the far end refused the resume: {reason}")
        }
        _ => return None,
    };
    Some(ResumeExpired { window, reason })
}

/// The far end opened no resumable session: `pod-session` gives
/// `ClientError::NoLayer` for it (T-701, GitHub #837). `first` is the
/// first byte of the far end; `None` when it sent nothing in
/// `client::FIRST_BYTE_WAIT` or closed the carrier. Exit 69.
fn no_layer(first: Option<u8>) -> anyhow::Error {
    let why = match first {
        Some(_) => "the listener has no --resume: it did not open a resumable session",
        None => "the listener opened no resumable session: it sent nothing",
    };
    failure(format!("{why}; give --resume at both ends"))
}

fn failure(why: impl std::fmt::Display) -> anyhow::Error {
    exit::fault(Fault::Unavailable, anyhow!("{why}"))
}

/// The dialer side of a session: a [`Link`] that survives the loss of its
/// carrier.
pub struct Session {
    link: Link,
    end: SessionEnd,
}

/// The task of the layer of a [`Session`]. Its drop stops the layer, and
/// the link above it ends: keep it while the link is in use.
pub struct SessionEnd {
    window: Duration,
    task: Option<JoinHandle<Outcome>>,
}

impl Session {
    /// Start a session on `first`, a carrier that is connected, and run a
    /// link over it as the dialer. After a loss, `connect` gives a new
    /// carrier (or `Next::Retry`, or `Next::Stop`); `note` hears of each
    /// loss and resume. The session ends when the link ends, the peer
    /// closes it, or the window ends ([`Session::finish`]).
    pub async fn dial<C, F, Fut, N>(
        first: C,
        connect: F,
        window: Duration,
        link_settings_of: link::Settings,
        note: N,
    ) -> anyhow::Result<Session>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
        F: FnMut(&Ended) -> Fut + Send + 'static,
        Fut: Future<Output = Next<C>> + Send + 'static,
        N: FnMut(Note) + Send + 'static,
    {
        let under = (window, Profile::DEFAULT);
        Session::dial_under(first, connect, under, link_settings_of, note).await
    }

    /// [`Session::dial`] with the window and the [`Profile`] of `under`
    /// (T-687): the layer has [`settings_under`].
    pub async fn dial_under<C, F, Fut, N>(
        first: C,
        connect: F,
        under: (Duration, Profile),
        link_settings_of: link::Settings,
        note: N,
    ) -> anyhow::Result<Session>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
        F: FnMut(&Ended) -> Fut + Send + 'static,
        Fut: Future<Output = Next<C>> + Send + 'static,
        N: FnMut(Note) + Send + 'static,
    {
        let (window, profile) = under;
        // The dialer needs the layer: a far end with none is
        // `ClientError::NoLayer` (PodUtils/podcrates@T-2055), not a link with
        // no resume (T-701).
        let layer = Settings {
            require_layer: true,
            ..settings_under(window, &profile)
        };
        let client = match client::start(first, Ask::New, layer, &mut OsEntropy).await {
            Ok(client) => client,
            Err(ClientError::NoLayer(Found::Plain { first })) => return Err(no_layer(first)),
            Err(e) => return Err(failure(e)),
        };
        let (app, app_end) = tokio::io::duplex(PIPE);
        let task = tokio::spawn(async move {
            resume::run(client, app_end, connect, note, &mut OsEntropy).await
        });
        let link = link::from_io(app, Role::Dialer, link_settings(link_settings_of, window))?;
        Ok(Session {
            link,
            end: SessionEnd {
                window,
                task: Some(task),
            },
        })
    }

    /// The link. It stays open over the loss of a carrier.
    pub fn link(&self) -> &Link {
        &self.link
    }

    /// The link, and the task of the layer under it.
    pub fn into_parts(self) -> (Link, SessionEnd) {
        (self.link, self.end)
    }

    /// Wait for the end of the session. `Ok` when it ended with the link;
    /// else the reason: [`ResumeExpired`] when the window ended.
    pub async fn finish(self) -> anyhow::Result<()> {
        self.end.finish().await
    }
}

impl SessionEnd {
    /// True when the layer has ended: the link above it ends too.
    pub fn is_finished(&self) -> bool {
        self.task.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Wait for the end of the layer. `Ok` when it ended with the link;
    /// else the reason: [`ResumeExpired`] when the window ended.
    pub async fn finish(mut self) -> anyhow::Result<()> {
        let Some(task) = self.task.take() else {
            return Ok(());
        };
        match task.await {
            Ok(Outcome::Layer(ended)) => match &ended.end {
                End::LocalEnd | End::Closed(_) => Ok(()),
                end => match expired(end, self.window) {
                    Some(e) => Err(exit::fault(
                        Fault::Unavailable,
                        anyhow::Error::new(e).context("the session of the link ended"),
                    )),
                    None => Err(failure(format!("the session ended: {}", end.loss()))),
                },
            },
            Ok(Outcome::Plain(None)) => Ok(()),
            Ok(Outcome::Plain(Some(e))) => Err(failure(e)),
            Err(e) => Err(failure(e)),
        }
    }
}

impl Drop for SessionEnd {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// The listener side: it keeps the sessions of its dialers across carriers.
pub struct Far {
    keeper: Arc<Keeper<DuplexStream>>,
    window: Duration,
    profile: Profile,
    lost: Arc<AtomicUsize>,
    notes: Arc<Mutex<Vec<String>>>,
}

impl Far {
    /// A far end that keeps a lost session for `window`.
    pub fn new(window: Duration) -> Far {
        Far::under(window, Profile::DEFAULT)
    }

    /// [`Far::new`] under `profile` (T-687): each session has
    /// [`settings_under`].
    pub fn under(window: Duration, profile: Profile) -> Far {
        Far {
            keeper: Arc::new(Keeper::new(window)),
            window,
            profile,
            lost: Arc::default(),
            notes: Arc::default(),
        }
    }

    /// Take one carrier. A new session gives its [`Link`] as the listener;
    /// a resume joins the session that it names and gives `None` (the link
    /// of the session goes on). A refused resume (the session is
    /// forgotten, or the proof is wrong) is an error.
    pub async fn accept<C>(
        &self,
        carrier: C,
        link_settings_of: link::Settings,
    ) -> anyhow::Result<Option<Link>>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        Ok(self.take(carrier, link_settings_of).await?.1)
    }

    /// [`Far::accept`], with the id of the session that the carrier
    /// started or resumed.
    pub async fn take<C>(
        &self,
        carrier: C,
        link_settings_of: link::Settings,
    ) -> anyhow::Result<(SessionId, Option<Link>)>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let accepted = far::accept(
            carrier,
            SessionRole::NODE,
            settings_under(self.window, &self.profile),
            &self.keeper.sessions,
            &mut OsEntropy,
        )
        .await
        .map_err(failure)?;
        let (keeper, lost) = (self.keeper.clone(), self.lost.clone());
        let id = accepted.established().id;
        if accepted.established().resumed {
            let notes = self.notes.clone();
            tokio::spawn(async move {
                match keeper.run_resumed(accepted).await {
                    Ok(ended) if ended.end.resumable() => {
                        lost.fetch_add(1, Ordering::SeqCst);
                    }
                    Ok(_) => {}
                    Err(why) => notes.lock().unwrap_or_else(|e| e.into_inner()).push(why),
                }
            });
            return Ok((id, None));
        }
        let (target, app) = tokio::io::duplex(PIPE);
        let link = link::from_io(
            app,
            Role::Listener,
            link_settings(link_settings_of, self.window),
        )?;
        tokio::spawn(async move {
            let ended = keeper.run_new(accepted, target).await;
            if ended.end.resumable() {
                lost.fetch_add(1, Ordering::SeqCst);
            }
        });
        Ok((id, Some(link)))
    }

    /// How many times a carrier was lost while its session stayed.
    pub fn lost(&self) -> usize {
        self.lost.load(Ordering::SeqCst)
    }

    /// Forget each session that has been without a carrier for the window.
    /// The count forgotten.
    pub async fn expire(&self) -> usize {
        self.keeper.expire().await
    }

    /// [`Far::expire`] as at `now`. A test gives a later `now`: a clock
    /// that ran on.
    pub async fn expire_at(&self, now: Instant) -> usize {
        self.keeper.expire_at(now).await
    }

    /// The refusals of resumes that the far end heard.
    pub fn refusals(&self) -> Vec<String> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
