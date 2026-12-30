//! The local checks of a running router.
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures::future::{join_all, BoxFuture};
use futures::FutureExt;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::time::{timeout_at, Instant};

use super::control::Answer;
use super::Router;

/// Stop the selected worker in a debug build for the binary tests.
#[cfg(debug_assertions)]
pub(super) async fn stall_for_test(kind: &str) {
    if std::env::var("PODNET_TEST_ROUTE_STALL")
        .is_ok_and(|value| value.split(',').any(|part| part == kind))
    {
        std::future::pending::<()>().await;
    }
}

pub(super) type Reply = oneshot::Sender<Result<String>>;

/// The egress policy refuses the own port of the router. This is no fault of
/// the part, so a supervisor must not restart the router for it.
pub(super) const NOT_PERMITTED: &str = "no local connection: the egress policy refuses it";

/// The task that does the work takes each question from this queue.
#[derive(Clone)]
pub(super) struct Questions {
    tx: mpsc::Sender<Reply>,
    rx: Arc<Mutex<mpsc::Receiver<Reply>>>,
}

impl Default for Questions {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel(16);
        Self {
            tx,
            rx: Arc::new(Mutex::new(rx)),
        }
    }
}

impl Questions {
    pub(super) async fn next(&self) -> Reply {
        self.rx
            .lock()
            .await
            .recv()
            .await
            .expect("the queue holds its sender")
    }

    async fn ask(self) -> Result<String> {
        let (tx, rx) = oneshot::channel();
        self.tx.send(tx).await?;
        rx.await?
    }
}

pub(super) fn local(mut addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            IpAddr::V6(Ipv6Addr::LOCALHOST)
        });
    }
    addr
}

pub(super) struct DoorCheck {
    pub name: String,
    pub door: Arc<podnet_netns::door::Door>,
    pub dns: Option<SocketAddr>,
    pub socket_id: Option<(u64, u64)>,
}

impl DoorCheck {
    async fn ask(self) -> Result<String> {
        if let Some(path) = self.name.strip_prefix("unix:") {
            use std::os::unix::fs::MetadataExt;
            let meta = tokio::fs::symlink_metadata(path).await?;
            anyhow::ensure!(
                self.socket_id == Some((meta.dev(), meta.ino())),
                "the door socket changed"
            );
        }
        self.door.local_check().await?;
        Ok("answered".into())
    }
}

/// Close the write side before sending a query. The TCP DNS handler reads
/// the end of the stream and closes its side without contacting its upstream.
async fn dns_door(addr: SocketAddr) -> Result<String> {
    let addr = local(addr);
    if crate::policy::permit_io(&addr.ip().to_string(), addr.port()).is_err() {
        return Ok(NOT_PERMITTED.into());
    }
    let mut stream = tokio::net::TcpStream::connect(addr).await?;
    stream.shutdown().await?;
    anyhow::ensure!(stream.read(&mut [0]).await? == 0, "unexpected DNS data");
    Ok("accepted".into())
}

/// The result of the supervisor check.
#[derive(Serialize, Deserialize)]
pub struct AliveReport {
    pub alive: bool,
    pub parts: Vec<AlivePart>,
}

/// The answer of one local part, with its elapsed time in milliseconds.
#[derive(Serialize, Deserialize)]
pub struct AlivePart {
    pub kind: String,
    pub name: String,
    pub ok: bool,
    pub ms: u64,
    pub why: String,
}

struct Checks<'a> {
    start: Instant,
    parts: Vec<BoxFuture<'a, AlivePart>>,
}

impl<'a> Checks<'a> {
    fn add(
        &mut self,
        kind: &'static str,
        name: String,
        work: impl Future<Output = Result<String>> + Send + 'a,
    ) {
        let start = self.start;
        let check = async move {
            let limit = start + Duration::from_secs(1);
            let result = timeout_at(limit, work).await;
            let (ok, why) = match result {
                Ok(Ok(why)) => (true, why),
                Ok(Err(e)) => (false, e.to_string()),
                Err(_) => (false, "no answer in 1 s".into()),
            };
            AlivePart {
                kind: kind.into(),
                name,
                ok,
                ms: start.elapsed().as_millis() as u64,
                why,
            }
        };
        self.parts.push(check.boxed());
    }
}

impl Router {
    pub(super) async fn check_alive(&self, guest: Option<&str>) -> Result<AliveReport, Answer> {
        let mut checks = Checks {
            start: Instant::now(),
            parts: Vec::new(),
        };
        for (name, g, dns) in self.live.guests.for_probe() {
            if guest.is_some_and(|want| want != name) {
                continue;
            }
            checks.add("pump", name.clone(), g.life.pump.clone().ask());
            if dns {
                checks.add("dns", name.clone(), g.life.dns.clone().ask());
            }
            for (listen, q) in g.life.published_checks() {
                checks.add("publish", format!("{name} {listen}"), q.ask());
            }
        }
        if let Some(name) = guest {
            if checks.parts.is_empty() {
                return Err(Answer::new(
                    404,
                    format!("{name}: no guest has this wire or name"),
                ));
            }
        } else {
            for door in self.live.door_checks() {
                if let Some(addr) = door.dns {
                    checks.add("door", format!("dns:{addr}"), dns_door(addr));
                }
                checks.add("door", door.name.clone(), door.ask());
            }
            for (name, _) in self.control.specs() {
                if let Some(network) = self.control.optional(&name) {
                    checks.add("network", name, network.questions.clone().ask());
                } else {
                    checks.add("network", name.clone(), self.control.check_network(name));
                }
            }
        }
        let parts = join_all(checks.parts).await;
        Ok(AliveReport {
            alive: parts.iter().all(|part| part.ok),
            parts,
        })
    }
}
