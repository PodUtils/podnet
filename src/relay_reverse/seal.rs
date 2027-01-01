//! The end-to-end channel on the reverse road (T-087): `relay node --resume
//! --seal` and `relay connect --resume --seal`.
//!
//! `pod-e2e` and `pod-relay` of PodUtils/podcrates do the work. This module
//! is the glue:
//!
//! * The node runs `pod_relay::reverse::E2e` under the far end of the
//!   resumable layer: each session answers the handshake of the channel
//!   (Noise XX with the Ed25519 key of each end), and the node dials the
//!   target only after the key of the operator is in the allow list of the
//!   node. A refused operator costs no connection to the target and no
//!   replay memory of the layer.
//! * The operator runs `pod_e2e::ends::operator` over the client of the
//!   layer. It checks the key of the node against its own allow list before
//!   it proves its key.
//! * The channel is above the layer: a move and a resume carry the same
//!   channel on. The relay sees the records of the layer, and in them the
//!   messages of the channel only.
//!
//! The CLI gives the key of the install (`podnet::identity`, the key of the
//! link) and its allow list.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use pod_core::{Event, Level};
use pod_e2e::ends::{self, Node, Operator};
use pod_identity::PublicKey;
use pod_relay::reverse::{E2e, Layered, LocalHandler};
use pod_session::client::{self, Client};
use pod_session::pipe::Pipe;
use pod_session::resume::{Next, Note};
use pod_session::{Door, OsEntropy, Settings};
use tokio::io::{AsyncRead, AsyncWrite};

use super::resume::{carry_on, layered, CarryError};
use crate::exit::{self, Fault};
use crate::stdio::Verdict;

/// The door of this process: each node with a channel has it.
pub(crate) static DOOR: LazyLock<Arc<Door>> = LazyLock::new(Door::new);

/// Why a node gives no target while it leaves its pair.
pub(crate) const PAIR_ENDED: &str = "the pair of this node ended";
/// How long the end of the channel is awaited after the end of the layer.
const CHANNEL_WAIT: Duration = Duration::from_secs(5);
/// How long the end of the layer is awaited after a failure of the channel:
/// less than [`super::hangup::LAST_WORDS`].
const LAYER_WAIT: Duration = Duration::from_secs(3);

/// Whether a key of the other end is allowed.
type Allows = dyn Fn(&PublicKey) -> bool + Send + Sync;

/// The end-to-end channel of one end: the key of this end, and the keys of
/// the other ends that it trusts.
#[derive(Clone)]
pub struct Seal {
    identity: Arc<pod_identity::Identity>,
    allows: Arc<Allows>,
}

impl Seal {
    /// The channel with the key `me`. `allows` says whether a key of the
    /// other end is allowed: a node lets in the operators that it allows,
    /// and an operator goes on only to a node that it allows.
    pub fn new(
        me: &pod_identity::Identity,
        allows: impl Fn(&PublicKey) -> bool + Send + Sync + 'static,
    ) -> Seal {
        Seal {
            identity: Arc::new(pod_identity::Identity::from_seed(&me.seed())),
            allows: Arc::new(allows),
        }
    }

    /// Give the DERP channel the same identity and allow list.
    pub(crate) fn into_parts(self) -> (Arc<pod_identity::Identity>, Arc<Allows>) {
        (self.identity, self.allows)
    }

    /// The public key of this end.
    pub fn public(&self) -> PublicKey {
        self.identity.public()
    }

    /// The operator's end of one session, with its first message: it goes with the
    /// opening of the layer, and that saves a round trip.
    pub(crate) fn begin(&self) -> Result<Begun, CarryError> {
        let begun = Operator::new(self.identity.clone()).begin();
        Ok(Begun {
            channel: begun.map_err(CarryError::Channel)?,
            allows: self.allows.clone(),
        })
    }
}

/// The channel of an operator before its session.
pub(crate) struct Begun {
    channel: ends::Begun,
    allows: Arc<Allows>,
}

impl Begun {
    /// The bytes for `client::start_early`, the same for each try. They say
    /// nothing of the operator, and a copy of them opens nothing.
    pub(crate) fn first(&self) -> &[u8] {
        self.channel.first()
    }
}

/// Whether the operator left with no end of the channel. `ssh` ends its
/// `ProxyCommand` with a signal at each logout, so this is no fault.
fn left(event: &Event) -> bool {
    event.kind == ends::EVENT_ENDED
        && event
            .to_string()
            .ends_with(&pod_e2e::Error::Cut.to_string())
}

/// The lines of the channel on a node go to the log.
fn log(event: Event) {
    match event.level {
        Level::Warn if !left(&event) => tracing::warn!(kind = event.kind, "{event}"),
        _ => tracing::info!(kind = event.kind, "{event}"),
    }
}

/// The node end of the channel over `inner`: an operator whose key is not
/// in the allow list gets a refusal, and the target is not dialed.
pub fn sealed<H: pod_relay::reverse::Handler>(inner: H, seal: &Seal) -> E2e<H> {
    let mut node = Node::open_to_all(seal.identity.clone(), Arc::new(log));
    node.door = DOOR.clone();
    let allows = seal.allows.clone();
    node.admit = Arc::new(move |key: &PublicKey, _ask: &pod_e2e::Ask| {
        if allows(key) {
            Ok(())
        } else {
            Err(format!(
                "the key {} is not in the allow list",
                key.display_fingerprint()
            ))
        }
    });
    E2e::new(inner, node)
}

/// The handler of `relay node --resume --seal`: the far end of the layer
/// over the channel over the dial of the target.
pub fn layered_sealed(
    inner: LocalHandler,
    seal: &Seal,
) -> Layered<super::Roomy<E2e<LocalHandler>>> {
    layered(sealed(inner, seal))
}

/// `carry` with the channel above the layer: `app` carries the plain
/// bytes, and the layer carries the messages of the channel. A refusal of
/// the channel, at either end, is [`CarryError::Channel`].
pub async fn carry_sealed<L, A, N, F>(
    first: L,
    app: A,
    settings: Settings,
    next: N,
    seal: &Seal,
) -> Result<(), CarryError>
where
    L: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    A: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    N: FnMut(bool) -> F,
    F: Future<Output = Next<L>>,
{
    let begun = seal.begin()?;
    let client = client::start_early(first, settings, &mut OsEntropy, begun.first())
        .await
        .map_err(CarryError::Start)?;
    let unsure = AtomicBool::new(false);
    seal_on(client, app, (next, super::resume::say), begun, &unsure).await
}

/// [`carry_sealed`] of a session whose layer started on its first leg, with the first
/// message of `begun`. `unsure` is the one of [`carry_on`].
pub(super) async fn seal_on<L, A, N, F>(
    client: Client<L>,
    app: A,
    steps: (N, impl FnMut(Note)),
    begun: Begun,
    unsure: &AtomicBool,
) -> Result<(), CarryError>
where
    L: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    A: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    N: FnMut(bool) -> F,
    F: Future<Output = Next<L>>,
{
    let layer = |records| carry_on(client, records, steps, unsure);
    seal_above(app, begun, unsure, layer).await
}

/// The channel of `begun` between `app` and the session that `layer` runs with
/// the records of the channel. The session started with [`Begun::first`]. `unsure` is the one of [`carry_on`].
pub(crate) async fn seal_above<A, S, R>(
    app: A,
    begun: Begun,
    unsure: &AtomicBool,
    layer: S,
) -> Result<(), CarryError>
where
    A: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: FnOnce(Verdict<Pipe>) -> R,
    R: Future<Output = Result<(), CarryError>>,
{
    let Begun { channel, allows } = begun;
    let check = move |node: &PublicKey| {
        if allows(node) {
            Ok(())
        } else {
            Err(format!(
                "the node key {} is not in the allow list of this end",
                node.display_fingerprint()
            ))
        }
    };
    let no_grant = |_, _| std::future::ready(None);
    let (records, channel) = channel.bound(app, check, no_grant, |_| {});
    let mut channel = Box::pin(channel);
    let mut layer = Box::pin(layer(Verdict::new(records)));
    tokio::select! {
        ended = &mut channel => match ended {
            // The bytes of the channel ended with it, so the layer ends the
            // session at the node. With no end there, the node keeps the
            // session for 10 minutes.
            Err(e) => match tokio::time::timeout(LAYER_WAIT, layer).await {
                Ok(ended) => Err(cause(e, ended)),
                Err(_) => {
                    unsure.store(true, Ordering::SeqCst);
                    Err(CarryError::Channel(e))
                }
            },
            // Both directions of the channel ended: the layer ends next.
            Ok(node) => {
                tracing::debug!(node = %node.display_fingerprint(), "the channel ended");
                layer.await
            }
        },
        ended = &mut layer => {
            // A refusal of the node can come just before the end of the
            // layer: the channel says why.
            match tokio::time::timeout(CHANNEL_WAIT, channel).await {
                Ok(Err(e)) => Err(cause(e, ended)),
                _ => ended,
            }
        }
    }
}

/// Why a sealed session failed, when its channel failed with `channel` and its
/// layer ended with `layer`. A channel that only lost the stream under it does
/// not know the cause, and the layer does: the node has no place, or the relay
/// refused the token.
fn cause(channel: pod_e2e::Error, layer: Result<(), CarryError>) -> CarryError {
    match (channel, layer) {
        (pod_e2e::Error::Io(_) | pod_e2e::Error::Cut, Err(layer)) => layer,
        (channel, _) => CarryError::Channel(channel),
    }
}

/// The exit class of a failure of `pod-e2e`: 78 for a suite that does not
/// match, 77 for a refused key, 75 for a node at its limit of sessions, 124
/// for a timeout, 69 for the others. The sealed streams of the link use it
/// too.
pub fn e2e_fault(error: pod_e2e::Error) -> anyhow::Error {
    use pod_core::Class;
    // T-967: a node at its limit of sessions refuses no key; a later try can
    // get in.
    use pod_e2e::Refusal;
    let ends = matches!(
        &error,
        pod_e2e::Error::Refused(Refusal::NoTarget(why)) if why.contains(PAIR_ENDED)
    );
    if ends {
        let step = "try again soon: the node can take its next pair (exit 75)";
        let ends = crate::hop::with_step(step, anyhow::anyhow!("{error}"));
        return exit::fault(Fault::TempFail, ends);
    }
    let full = matches!(
        &error,
        pod_e2e::Error::Refused(Refusal::Other(why)) if why == pod_relay::reverse::node::NO_ROOM
    );
    if full {
        let step = "try again when another session of the node ended (exit 75)";
        let full = crate::hop::with_step(step, anyhow::anyhow!("{error}"));
        return exit::fault(Fault::TempFail, full);
    }
    let failure: pod_core::Failure = error.into();
    let how = match failure.class {
        Class::Config => Fault::Config,
        Class::Refused => Fault::NoPermission,
        Class::Timeout => Fault::Timeout,
        _ => Fault::Unavailable,
    };
    exit::fault(how, anyhow::anyhow!("{failure}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A logout of `ssh` is no warning, and each other end of a session is one.
    #[test]
    fn only_an_operator_that_left_is_no_warning() {
        let ended =
            |why: String| Event::warn(ends::EVENT_ENDED, format!("the session of K ended: {why}"));
        assert!(left(&ended(pod_e2e::Error::Cut.to_string())));
        assert!(!left(&ended("the node lets the key in no more".into())));
        assert!(!left(&Event::warn(
            ends::EVENT_IN,
            pod_e2e::Error::Cut.to_string()
        )));
    }
    use pod_e2e::{Error, Refusal};

    /// T-967: a refusal for the limit of the node is not one for the key.
    #[test]
    fn a_full_node_is_a_later_try_and_a_refused_key_is_not() {
        let full = pod_relay::reverse::node::NO_ROOM;
        for (error, code) in [
            (Error::Refused(Refusal::Other(full.into())), 75),
            (Error::Refused(Refusal::NoTarget(PAIR_ENDED.into())), 75),
            (Error::Refused(Refusal::NotAllowed), 77),
            (Error::Refused(Refusal::Other("another cause".into())), 77),
        ] {
            let words = error.to_string();
            let err = e2e_fault(error);
            assert_eq!(exit::code_of(&err), code, "{words}");
            assert!(format!("{err:#}").contains(&words), "{err:#}");
        }
    }
}
