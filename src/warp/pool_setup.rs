//! The settings of a [`super::Pool`]: the lane count and its precedence, the
//! check of the exit of each new session, and the one handshake permit of
//! each device.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use pod_core::{BoxFuture, Class, Failure, Stage};
use pod_warp::live::LiveSettings;
use tokio::sync::Semaphore;

use super::{lock, LaneStack};

/// Default parallel MASQUE lanes per WARP pool. It stays 1 until the
/// measurement of two lanes passes (E9, "Two-lane flip").
pub const DEFAULT_LANES: usize = 1;
/// Upper bound on parallel MASQUE lanes per WARP pool.
pub const MAX_LANES: usize = 16;
/// Environment variable overriding the default lane count (`1`..=`16`).
pub const LANES_VARIABLE: &str = "PODNET_WARP_LANES";
/// The most time of the trace of [`exit_check`].
pub const EXIT_LIMIT: Duration = Duration::from_secs(8);

/// The variable of the exit check of new sessions: `on` (the default) or
/// `off`. With `off`, a new session takes flows with no trace of its exit:
/// for a host where the trace of 1.1.1.1 cannot pass the exit.
pub const EXIT_CHECK_VARIABLE: &str = "PODNET_WARP_EXIT_CHECK";

/// True when each new session must pass [`exit_check`]. A value that is not
/// `on` or `off` is a `Config` failure (exit 78).
pub fn exit_check_on() -> Result<bool, Failure> {
    exit_check_value(std::env::var(EXIT_CHECK_VARIABLE).ok().as_deref())
}

/// [`exit_check_on`] for the value `raw` of [`EXIT_CHECK_VARIABLE`].
pub fn exit_check_value(raw: Option<&str>) -> Result<bool, Failure> {
    match raw.map(str::trim) {
        None | Some("" | "on") => Ok(true),
        Some("off") => {
            tracing::warn!(
                "{EXIT_CHECK_VARIABLE}=off: each new WARP session takes flows with no check of its exit"
            );
            Ok(false)
        }
        Some(other) => Err(Failure::new(
            Stage::Warp,
            Class::Config,
            format!("{EXIT_CHECK_VARIABLE}: {other:?} is not on or off"),
        )),
    }
}

/// Parse a lane count (`1`..=`MAX_LANES`).
pub fn parse_lanes(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    let n: usize = trimmed
        .parse()
        .map_err(|_| format!("lanes {trimmed:?}: give a number from 1 to {MAX_LANES}"))?;
    if !(1..=MAX_LANES).contains(&n) {
        return Err(format!("lanes {n}: give a number from 1 to {MAX_LANES}"));
    }
    Ok(n)
}

/// When a pool keeps one lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneLane {
    /// The usual rules: [`DEFAULT_LANES`] when the user set no count.
    No,
    /// One lane when the user set no count (a carrier, `--carry`, WireGuard).
    UnlessSet,
    /// One lane unless the spec gives a count (`warp:tor=`): `--lanes` and
    /// the variable do not apply.
    Always,
}

/// The lane count: the spec `lanes=N`, else `--lanes` (`flag`), else the
/// variable [`LANES_VARIABLE`] (`env`), else the default of `one`. A bad
/// value of the variable is an error also when the default applies; it is
/// not used when the spec or `--lanes` gives the count.
pub fn resolve_lanes(
    spec: Option<usize>,
    flag: Option<usize>,
    env: Option<&str>,
    one: OneLane,
) -> Result<usize, String> {
    let checked = |n: usize| parse_lanes(&n.to_string());
    if let Some(n) = spec {
        return checked(n);
    }
    if one == OneLane::Always {
        return Ok(1);
    }
    if let Some(n) = flag {
        return checked(n);
    }
    match env.map(str::trim).filter(|v| !v.is_empty()) {
        Some(raw) => parse_lanes(raw).map_err(|why| format!("{LANES_VARIABLE}: {why}")),
        None if one == OneLane::UnlessSet => Ok(1),
        None => Ok(DEFAULT_LANES),
    }
}

/// [`resolve_lanes`] with `--lanes` and the variable of this process. A bad
/// value is a `Config` failure (exit 78).
pub fn lanes_for(spec: Option<usize>, one: OneLane) -> Result<usize, Failure> {
    let env = std::env::var(LANES_VARIABLE).ok();
    resolve_lanes(spec, super::super::ip::lanes_flag(), env.as_deref(), one)
        .map_err(|why| Failure::new(Stage::Warp, Class::Config, why))
}

/// The check of a new session before the pool admits it (the exit of the
/// session: WARP `on` or `plus`).
pub type Verify<T> = Arc<dyn Fn(Arc<T>) -> BoxFuture<'static, Result<(), Failure>> + Send + Sync>;

/// The check of the exit of each new WARP session: the trace of 1.1.1.1
/// through that session must say WARP `on` or `plus`. Another value, no
/// value, a failed trace and no answer in [`EXIT_LIMIT`] block the session.
/// [`EXIT_CHECK_VARIABLE`] `off` removes this check ([`exit_check_on`]).
pub fn exit_check<T, F, Fut>(trace: F) -> Verify<T>
where
    T: LaneStack,
    F: Fn(Arc<T>) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<pod_warp::exit::Exit, Failure>> + Send + 'static,
{
    let trace = Arc::new(trace);
    Arc::new(
        move |stack: Arc<T>| -> BoxFuture<'static, Result<(), Failure>> {
            let trace = trace.clone();
            Box::pin(async move {
                let blocked = |class, why: String| {
                    let text = format!("the exit check of the new WARP session failed: {why}");
                    Err(Failure::new(Stage::Warp, class, text))
                };
                match tokio::time::timeout(EXIT_LIMIT, trace(stack)).await {
                    Ok(Ok(exit)) => match exit.warp.as_deref() {
                        Some("on" | "plus") => Ok(()),
                        Some(other) => blocked(Class::Unavailable, format!("warp={other}")),
                        None => blocked(Class::Unavailable, "the trace has no warp=".into()),
                    },
                    Ok(Err(f)) => blocked(Class::Unavailable, f.chain()),
                    Err(_) => blocked(
                        Class::Timeout,
                        format!("no trace in {} s", EXIT_LIMIT.as_secs()),
                    ),
                }
            })
        },
    )
}

/// [`exit_check`] with the trace of podnet's TLS client (`warp proxy`,
/// `warp run`).
pub fn trace_check() -> Verify<super::WarpStack> {
    exit_check(|stack: Arc<super::WarpStack>| async move {
        let tls = super::super::tls_client()
            .map_err(|e| Failure::new(Stage::Warp, Class::Config, format!("{e:#}")))?;
        pod_warp::exit::trace(&*stack, &tls).await
    })
}

/// The handshake permits of the devices of this process: one for each key.
static HANDSHAKES: LazyLock<Mutex<HashMap<String, Weak<Semaphore>>>> =
    LazyLock::new(Default::default);

/// The one permit of extra handshakes of the device `key`: each pool of the
/// same device shares it. With no key, the pool has its own permit.
pub(super) fn handshake_for(key: Option<&str>) -> Arc<Semaphore> {
    let Some(key) = key else {
        return Arc::new(Semaphore::new(1));
    };
    let mut all = lock(&HANDSHAKES);
    all.retain(|_, weak| weak.strong_count() > 0);
    if let Some(permit) = all.get(key).and_then(Weak::upgrade) {
        return permit;
    }
    let permit = Arc::new(Semaphore::new(1));
    all.insert(key.to_string(), Arc::downgrade(&permit));
    permit
}

/// The settings of a [`super::Pool`].
pub struct PoolSettings<T: LaneStack> {
    /// The lane count (`1..=MAX_LANES`).
    pub lanes: usize,
    /// The settings of the [`pod_warp::live::Live`] of each lane.
    pub live: LiveSettings,
    /// Lane 0 writes its report in the record of the instance.
    pub publish_instance: bool,
    /// The check of each new session, the first included.
    pub verify: Option<Verify<T>>,
    /// The key of the device (its identity file or its id): the pools of
    /// one device share one permit of extra handshakes.
    pub device: Option<String>,
}

impl<T: LaneStack> PoolSettings<T> {
    /// `lanes` lanes with the settings `live`, no record, no check and no
    /// device key.
    pub fn new(lanes: usize, live: LiveSettings) -> Self {
        PoolSettings {
            lanes,
            live,
            publish_instance: false,
            verify: None,
            device: None,
        }
    }
}
