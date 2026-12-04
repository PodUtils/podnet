//! The link of podnet (T-262): many streams over one carrier.
//!
//! `pod-link` of PodUtils/podcrates does the work: the frames, the credit
//! window of each stream and of the link, the keepalive, and the carriers
//! (podcrates calls C120 to C124). This module is the glue. It opens a
//! link over a [`Carrier`] ([`dial`], [`listen`] and [`Door::accept`]),
//! and it gives each failure the exit code of podnet ([`fault`]).
//! [`crate::carriers`] is the registry of the carriers.
//!
//! The resume of a link after the loss of its carrier is `pod-session`
//! (T-263): run the link over the application side of a session with
//! [`from_io`].

use pod_core::Class;
use pod_identity::PublicKey;
pub use pod_link::{
    BoxIo, Carrier, CarrierError, CarrierErrorKind, Error, Facts, Link, Listener, ResetCode, Role,
    Settings, Stream,
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::exit::{self, Fault};

/// The exit class of a failure of pod-link, when podnet has one. A bad
/// value is 64, a missing or held or refused path is 69.
fn fault_of(class: Class) -> Option<Fault> {
    match class {
        Class::Usage => Some(Fault::Usage),
        Class::Config => Some(Fault::Config),
        Class::TempFail => Some(Fault::TempFail),
        Class::Timeout => Some(Fault::Timeout),
        Class::Unavailable | Class::NotFound | Class::Refused => Some(Fault::Unavailable),
        _ => None,
    }
}

/// A failure of a link with the exit class of podnet.
pub fn fault(error: Error) -> anyhow::Error {
    let class = error.class();
    let error = anyhow::Error::new(error);
    match fault_of(class) {
        Some(f) => exit::fault(f, error),
        None => error,
    }
}

mod words;

pub use words::{Side, Step, Stepped};

/// A failure of a carrier with the exit class of podnet: 64 for an
/// address that cannot be used, 77 for a key that a handshake refused,
/// 69 for the others. The side is the dial: a door gives its failures
/// with [`accept_fault`].
pub fn carrier_fault(error: CarrierError) -> anyhow::Error {
    fault_at(error, Side::Dial)
}

/// [`carrier_fault`] for the accept of a door.
pub fn accept_fault(error: CarrierError) -> anyhow::Error {
    fault_at(error, Side::Accept)
}

/// [`carrier_fault`] for the bind of a door: the step of a dial does not
/// apply (GitHub #947); `link listen` adds the step of a bind (#948).
pub fn listen_fault(error: CarrierError) -> anyhow::Error {
    fault_at(error, Side::Bind)
}

/// [`carrier_fault`] on `side`. With a next step of podnet
/// (`words::step`), the line is the line of `pod-link` and the step
/// (`words::Stepped`): a refused key (T-719) exits 77, a peer that cannot
/// be reached (T-718) exits 69. The whole chain of `pod-link` goes to the
/// debug log. A name that does not resolve keeps the stage `dns` of
/// `pod-link` (exit 68, T-717).
pub fn fault_at(error: CarrierError, side: Side) -> anyhow::Error {
    let class = error.class();
    let (fault, error) = match words::step(&error, side) {
        Some(step) => {
            tracing::debug!(error = %exit::text_of(&error), "a carrier failed");
            let (fault, step) = match step {
                Step::Key(step) => (Some(Fault::NoPermission), step),
                Step::Reach(step) => (Some(Fault::Unavailable), step),
            };
            (fault, anyhow::Error::new(Stepped::new(error, step)))
        }
        None => (fault_of(class), anyhow::Error::new(error)),
    };
    match fault {
        Some(f) => exit::fault(f, error),
        None => error,
    }
}

/// Start a link over a byte stream that already exists (a socket pair, the
/// application side of a session) as `role`.
pub fn from_io<C>(io: C, role: Role, settings: Settings) -> anyhow::Result<Link>
where
    C: AsyncRead + AsyncWrite + Send + 'static,
{
    Link::new(io, role, settings).map_err(fault)
}

/// Connect to `address` through `carrier` and run a link as the dialer.
/// The carrier says first whether the host can use it.
pub async fn dial(
    carrier: &dyn Carrier,
    address: &str,
    settings: Settings,
) -> anyhow::Result<Link> {
    carrier.available().map_err(carrier_fault)?;
    let io = carrier.dial(address).await.map_err(carrier_fault)?;
    from_io(io, Role::Dialer, settings)
}

/// Listen at `address` through `carrier`. The carrier says first whether
/// the host can use it.
pub async fn listen(carrier: &dyn Carrier, address: &str) -> anyhow::Result<Door> {
    carrier.available().map_err(carrier_fault)?;
    let listener = carrier.listen(address).await.map_err(listen_fault)?;
    Ok(Door::from_listener(listener))
}

/// A listening carrier address. Its drop frees the address.
pub struct Door {
    listener: Box<dyn Listener>,
    /// The carrier of the door, when the door must keep it: the drop of
    /// the `memory` carrier closes its doors (GitHub #944). It drops after
    /// the listener.
    _carrier: Option<Box<dyn Carrier>>,
}

impl Door {
    /// A door over a listener that a carrier made.
    pub fn from_listener(listener: Box<dyn Listener>) -> Door {
        Door {
            listener,
            _carrier: None,
        }
    }

    /// This door, which keeps `carrier` while it lives (GitHub #944).
    pub fn keeping(mut self, carrier: Box<dyn Carrier>) -> Door {
        self._carrier = Some(carrier);
        self
    }

    /// The address where peers dial, in the form of the carrier.
    pub fn address(&self) -> String {
        self.listener.address()
    }

    /// Wait for the next peer and run a link with it as the listener.
    pub async fn accept(&mut self, settings: Settings) -> anyhow::Result<Link> {
        Ok(self.accept_peer(settings).await?.0)
    }

    /// The next peer as a byte stream, with no link over it yet: the
    /// carrier of a resumable session ([`crate::session`]).
    pub async fn accept_io(&mut self) -> anyhow::Result<pod_link::Accepted> {
        self.listener.accept_peer().await.map_err(accept_fault)
    }

    /// Like [`Door::accept`], with the key that the carrier proved for the
    /// peer. The `tcp` carrier proves one in its TLS handshake; the unix
    /// and memory carriers prove none (`None`), and the hello does it.
    pub async fn accept_peer(
        &mut self,
        settings: Settings,
    ) -> anyhow::Result<(Link, Option<PublicKey>)> {
        let accepted = self.listener.accept_peer().await.map_err(accept_fault)?;
        Ok((
            from_io(accepted.io, Role::Listener, settings)?,
            accepted.peer,
        ))
    }
}

/// Two links in one process over a unix socket pair: (dialer, listener).
/// It needs `AF_UNIX`, and no path.
pub fn unix_pair(settings: Settings) -> anyhow::Result<(Link, Link)> {
    let (a, b) = pod_link::unix::pair()
        .map_err(|e| carrier_fault(CarrierError::io("unix", "a socket pair", e)))?;
    Ok((
        from_io(a, Role::Dialer, settings)?,
        from_io(b, Role::Listener, settings)?,
    ))
}

/// Two links in one process over a memory pair with a ring of `ring`
/// bytes for each direction: (dialer, listener). The ring is 64 KiB to
/// 64 MiB.
pub fn memory_pair(ring: usize, settings: Settings) -> anyhow::Result<(Link, Link)> {
    let ring = pod_link::memory::Memory::new(ring)
        .map_err(carrier_fault)?
        .ring();
    let (a, b) = pod_link::memory::pair(ring);
    Ok((
        from_io(a, Role::Dialer, settings)?,
        from_io(b, Role::Listener, settings)?,
    ))
}
