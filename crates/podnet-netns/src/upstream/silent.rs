//! The TCP upstreams that did not answer the probe at the start (T-699).
//!
//! A connect to an upstream that times out waits [`super::UPSTREAM_TIMEOUT`]
//! (30 s). When the probe at the start found the upstream silent, each dial
//! of it fails at once with `ECONNREFUSED`, and the warning of the start
//! names the cause. A dial of a silent upstream starts a new probe in the
//! background, at most one at a time and at most one in [`INTERVAL`]. When a
//! probe sees the upstream answer, the dials go to it again: a late upstream
//! still works.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The shortest time between two probes of one silent upstream.
pub const INTERVAL: Duration = Duration::from_secs(3);

/// The time limit of one probe.
pub const PROBE_LIMIT: Duration = Duration::from_secs(2);

/// One silent upstream.
struct Gate {
    /// `host:port` ([`super::Proxy::endpoint`]).
    endpoint: String,
    /// The connect context of the upstream, for [`crate::notice`].
    context: String,
    /// The earliest time of the next probe.
    next: Instant,
    /// A probe runs now.
    probing: bool,
}

static SILENT: Mutex<Vec<Gate>> = Mutex::new(Vec::new());

fn gates() -> std::sync::MutexGuard<'static, Vec<Gate>> {
    SILENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Record that the TCP upstream `proxy` did not answer the probe at the
/// start. The next probe comes after [`INTERVAL`].
pub(crate) fn mark(proxy: &super::Proxy) {
    mark_until(proxy, Instant::now() + INTERVAL);
}

fn mark_until(proxy: &super::Proxy, next: Instant) {
    let endpoint = proxy.endpoint();
    let mut gates = gates();
    gates.retain(|g| g.endpoint != endpoint);
    gates.push(Gate {
        endpoint,
        context: proxy.connect_context(),
        next,
        probing: false,
    });
}

/// `Err` (`ConnectionRefused`) when `endpoint` is silent. The call starts a
/// probe in the background when the time of the next probe has come.
pub(crate) fn check(endpoint: &str) -> std::io::Result<()> {
    let mut gates = gates();
    let Some(gate) = gates.iter_mut().find(|g| g.endpoint == endpoint) else {
        return Ok(());
    };
    if !gate.probing && Instant::now() >= gate.next {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            gate.probing = true;
            runtime.spawn(probe(endpoint.to_string()));
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::ConnectionRefused,
        format!(
            "the upstream did not answer the probe at the start; a probe every {}s at most tries it again",
            INTERVAL.as_secs()
        ),
    ))
}

/// Connect to `endpoint` in [`PROBE_LIMIT`]. An answer removes the gate;
/// no answer sets the time of the next probe.
async fn probe(endpoint: String) {
    let dial = tokio::net::TcpStream::connect(endpoint.as_str());
    let answered = matches!(tokio::time::timeout(PROBE_LIMIT, dial).await, Ok(Ok(_)));
    let mut gates = gates();
    let Some(at) = gates.iter().position(|g| g.endpoint == endpoint) else {
        return;
    };
    if answered {
        let gate = gates.remove(at);
        drop(gates);
        crate::notice::upstream_alive(&gate.context);
        return;
    }
    let gate = &mut gates[at];
    gate.probing = false;
    gate.next = Instant::now() + INTERVAL;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-699: a silent upstream refuses each dial at once; when a probe sees
    /// it answer, the dials go through again.
    #[tokio::test]
    async fn a_silent_upstream_refuses_at_once_until_a_probe_sees_it() {
        pod_testkit::need_loopback!();
        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
            eprintln!("skip: no bind of AF_INET on this host");
            return;
        };
        let addr = listener.local_addr().unwrap();
        let proxy = super::super::Proxy::parse(&format!("socks5://{addr}")).unwrap();
        let endpoint = proxy.endpoint();
        // The time of the next probe is far: no probe starts.
        mark_until(&proxy, Instant::now() + Duration::from_secs(3600));
        let start = Instant::now();
        let err = check(&endpoint).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(!gates().iter().any(|g| g.endpoint == endpoint && g.probing));
        // The time has come: the dial still fails, and starts the probe.
        mark_until(&proxy, Instant::now());
        assert!(check(&endpoint).is_err());
        let limit = Instant::now() + Duration::from_secs(5);
        while check(&endpoint).is_err() {
            assert!(Instant::now() < limit, "the probe did not open the gate");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            check("127.0.0.1:1").is_ok(),
            "no gate for an other upstream"
        );
    }
}
