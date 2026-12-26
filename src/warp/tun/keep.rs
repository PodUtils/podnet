//! The TUN of `warp tun` stays, and a session that ends gets a new one
//! (issue 75).

use std::future::Future;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use pod_core::backoff::backoff;

use super::firewall::Firewall;
use super::renew::Plan;
use super::{outside, MasqueSession, Tun};
use crate::warp::route::Routes;

/// Move the packets of `tun` through `first`, and through a new session of
/// `connect` after each end. It does not return.
///
/// A renewal that is planned opens the new session first, then the old one
/// closes: the routes stay, and no packet waits. With default routes, a door
/// that has no way outside the TUN is reached through the old session. Such a
/// new session would carry itself, so the old session ends first, and the
/// routes go down before the next connect.
pub async fn keep<C, F>(
    tun: &Tun,
    first: MasqueSession,
    connect: C,
    routes: Option<&Mutex<Routes>>,
    firewall: &Arc<Firewall>,
) -> std::convert::Infallible
where
    C: Fn() -> F,
    F: Future<Output = Result<MasqueSession>>,
{
    let mut session = Some(first);
    let tunnel = routes.map(|_| firewall.own());
    // The waits of pod_core::backoff (1 s to 30 s, with jitter; T-473).
    let mut retry = 0u32;
    loop {
        let current = match session.take() {
            Some(s) => s,
            None => match connect().await {
                Ok(s) => {
                    tracing::info!("a new WARP session is open");
                    retry = 0;
                    s
                }
                Err(err) => {
                    retry += 1;
                    let delay = backoff(retry);
                    tracing::warn!(error = %format!("{err:#}"), next_try_ms = delay.as_millis() as u64, "a new WARP session failed");
                    tokio::time::sleep(delay).await;
                    continue;
                }
            },
        };
        // The default routes only while a session is up.
        if let Some(routes) = routes {
            let up = routes.lock().unwrap_or_else(|e| e.into_inner()).up();
            if let Err(err) = up {
                // #278: no session with half of the default routes; up()
                // removed the half that was in.
                retry += 1;
                let delay = backoff(retry);
                tracing::error!(error = %format!("{err:#}"), next_try_ms = delay.as_millis() as u64, "no default routes on the TUN; podnet tries again");
                drop(current);
                tokio::time::sleep(delay).await;
                continue;
            }
        }
        let plan = Plan::of(&current, crate::warp::live::max_age());
        session = tokio::select! {
            end = super::run_behind(tun, current, firewall) => {
                if let Err(err) = end {
                    tracing::warn!(error = %format!("{err:#}"), "the WARP session ended; opening a new one");
                }
                None
            }
            next = renewed(
                || plan.wait(firewall),
                &connect,
                || tunnel.and_then(outside::inside),
                |s, before| tunnel.is_none_or(|own| outside::is_outside(s, own, before)),
            ) => next,
        };
        if let (None, Some(routes)) = (&session, routes) {
            routes.lock().unwrap_or_else(|e| e.into_inner()).down();
        }
    }
}

/// The session that takes the place of the old one, when it is `due`. The old
/// session goes on while this one opens, and after a failure. `None`: the new
/// session goes through the TUN itself, so the old one must end first.
/// `before` gives what `is_outside` compares.
async fn renewed<S, B, D, C, F>(
    due: impl Fn() -> D,
    connect: &C,
    before: impl Fn() -> B,
    is_outside: impl Fn(&S, B) -> bool,
) -> Option<S>
where
    D: Future<Output = &'static str>,
    C: Fn() -> F,
    F: Future<Output = Result<S>>,
{
    let mut retry = 0u32;
    loop {
        let reason = due().await;
        let sockets = before();
        match connect().await {
            Ok(session) if is_outside(&session, sockets) => {
                tracing::info!(reason, "a new WARP session takes the place of the old one");
                return Some(session);
            }
            Ok(_) => {
                tracing::info!(
                    reason,
                    "the new WARP session goes into its own tunnel; the old one ends first"
                );
                return None;
            }
            Err(err) => {
                retry += 1;
                let delay = backoff(retry);
                tracing::warn!(error = %format!("{err:#}"), reason, next_try_ms = delay.as_millis() as u64, "the renewal of the WARP session failed; the old one goes on");
                tokio::time::sleep(delay).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// The old session goes on until a new one is open outside the tunnel.
    #[tokio::test(start_paused = true)]
    async fn a_renewal_tries_again_and_refuses_a_session_in_its_own_tunnel() {
        for outside in [true, false] {
            let (looks, tries) = (Cell::new(0), Cell::new(0));
            let next = renewed(
                || async {
                    looks.set(looks.get() + 1);
                    "test"
                },
                &|| async {
                    tries.set(tries.get() + 1);
                    match tries.get() {
                        3 => Ok(7),
                        n => Err(anyhow::anyhow!("try {n}")),
                    }
                },
                || tries.get(),
                |session, before| {
                    assert_eq!((*session, before), (7, 2), "the look before the connect");
                    outside
                },
            )
            .await;
            assert_eq!(next, outside.then_some(7));
            assert_eq!((looks.get(), tries.get()), (3, 3));
        }
    }
}
