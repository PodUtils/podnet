//! What a connect through a proxy says of the proxy itself (see `super::task`).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pod_proxy::DialError;
use tokio::time::Instant;

use super::task::CHECK_LIMIT;
use crate::network::{failed, Class, Failure, Link, ProbeResult, Stage, Target, Way};
use crate::router::resolving::{in_lookup, Resolving};

/// What a failed connect to a target through a proxy says of the proxy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Says {
    /// It refuses this target by its rules, so it lives.
    Lives,
    /// Each flow through it fails: nobody answers at its address, it does
    /// not speak its protocol, it takes no CONNECT (405, 501, 3xx), it cannot
    /// serve (503), or it does not take the login (407).
    Down,
    /// It answered, and the cause can be the target or the moment.
    Nothing,
}

/// True when `asked`, the target of a refusal, is `want`, or an address of the
/// name `want`: with `resolvers`, a proxy that takes no names gets an address.
pub(super) fn is_target(asked: &str, want: &Target) -> bool {
    let address = || asked.parse::<SocketAddr>().ok();
    match want {
        _ if asked == want.to_string() => true,
        Target::Name { port, .. } => address().is_some_and(|a| a.port() == *port),
        Target::Addr(_) => false,
    }
}

/// What the failure `e` of a connect to `want` through the proxy with the
/// label `own` says. A proxy before this one can refuse the address of this
/// one: then this one is out of reach. The refusal of the DNS server of
/// `resolvers` is no refusal of the target.
pub(super) fn says(e: &Failure, want: &Target, own: &str) -> Says {
    match DialError::of_failure(e) {
        Some(DialError::ProxyRefused {
            proxy,
            target,
            status,
            ..
        }) => match status {
            _ if proxy != own => Says::Down,
            300..=399 | 405 | 407 | 501 | 503 => Says::Down,
            408 | 429 => Says::Nothing,
            400..=499 if !in_lookup(e) && is_target(target, want) => Says::Lives,
            _ => Says::Nothing,
        },
        Some(dial) if dial.at_proxy() => Says::Down,
        // The way of an `https://` proxy: only the proxy gets a connection.
        Some(DialError::Connect { .. }) => Says::Down,
        // Its own name, not the one of the target.
        Some(DialError::Resolve { host, .. }) if !matches!(want, Target::Name { host: h, .. } if h == host) => {
            Says::Down
        }
        // The whole dial had no end in its time (an `https://` proxy).
        None if (e.stage, e.class) == (Stage::Connect, Class::Timeout) => Says::Down,
        _ => Says::Nothing,
    }
}

/// True when the failure `e` of the first connect to `want` holds an answer
/// of the proxy `own` that lets it serve. A time limit holds none, also the
/// one of a DNS query (`resolvers`).
pub(super) fn answered(e: &Failure, want: &Target, own: &str) -> bool {
    let refused = matches!(
        DialError::of_failure(e),
        Some(DialError::ProxyRefused { .. })
    );
    says(e, want, own) != Says::Down && (refused || e.class != Class::Timeout)
}

/// The result of a check that failed with `e`: only a 407 is about a
/// credential.
pub(super) fn missed(e: &Failure) -> ProbeResult {
    let login = matches!(
        DialError::of_failure(e),
        Some(DialError::ProxyRefused { status: 407, .. })
    );
    match failed(e) {
        ProbeResult::AuthExpired if !login => ProbeResult::ConnectFailed { clean: true },
        result => result,
    }
}

/// A connect to `target` through the proxy `own` of `way`. `down` is set when
/// the proxy itself is down.
pub(super) async fn probe_proxy(
    way: &Way,
    own: &str,
    target: &Target,
    limit: Duration,
    down: &AtomicBool,
) -> ProbeResult {
    let start = Instant::now();
    match tokio::time::timeout(limit, way.dial.dial(target, start + limit)).await {
        Ok(Ok(_)) => ProbeResult::Ok(start.elapsed()),
        Ok(Err(e)) => match says(&e, target, own) {
            Says::Lives => ProbeResult::Ok(start.elapsed()),
            Says::Down => {
                down.store(true, Ordering::SeqCst);
                missed(&e)
            }
            Says::Nothing => missed(&e),
        },
        Err(_) => {
            down.store(true, Ordering::SeqCst);
            ProbeResult::ConnectFailed { clean: false }
        }
    }
}

/// The first link of a proxy network: a proxy has no session that opens, so
/// it is up when it gave an answer to a connect. No answer within the limit
/// of a check is a failure of the try. With `upstream`, a name of the target
/// resolves as that of a flow does (`resolvers`), never on this host. `own` is
/// the name of the proxy, else the label of the way names it. `first` gets the
/// time of a connect that a check would pass.
pub(super) async fn answers(
    link: Link,
    target: Target,
    upstream: Option<Target>,
    own: Option<String>,
    first: Arc<Mutex<Option<Duration>>>,
) -> anyhow::Result<Link> {
    let Some(mut way) = link.way.clone() else {
        return Ok(link);
    };
    let own = own.unwrap_or_else(|| way.dial.label());
    if let Some(upstream) = upstream {
        way.dial = Arc::new(Resolving::new(way.dial, upstream));
    }
    let start = Instant::now();
    let passed = || *first.lock().unwrap_or_else(|e| e.into_inner()) = Some(start.elapsed());
    let dial = way.dial.dial(&target, start + CHECK_LIMIT);
    let failed = match tokio::time::timeout(CHECK_LIMIT, dial).await {
        Ok(Ok(_)) => {
            passed();
            None
        }
        Ok(Err(e)) if answered(&e, &target, &own) => {
            if says(&e, &target, &own) == Says::Lives {
                passed();
            }
            None
        }
        Ok(Err(e)) => Some(e),
        Err(_) => {
            let text = format!("the proxy gave no answer in {} s", CHECK_LIMIT.as_secs());
            Some(Failure::new(Stage::Proxy, Class::Timeout, text))
        }
    };
    let Some(e) = failed else { return Ok(link) };
    link.close().await;
    Err(e.into())
}

#[cfg(test)]
#[path = "task_tests.rs"]
mod tests;
