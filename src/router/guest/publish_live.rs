//! The listeners of the published ports of a guest that runs ([`Desk`]): the start
//! gives them, and a change of the guest adds, removes and turns them. A listener that
//! stays keeps its queue and its flows.

use std::collections::HashMap;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Result;
use tokio::sync::{mpsc, watch};

use super::life::{Bound, GuestLife, Held, Socket};
use super::publish::{Accepted, Proto, Publish, Queued, UdpDrops, UdpFlow, UdpKey, UdpPacket};
use super::pump::Abort;
use super::GuestStats;
use crate::router::alive::Questions;

/// The guest address of a listener now.
pub(super) type To = Arc<Mutex<SocketAddrV4>>;

pub(super) fn target(to: &To) -> SocketAddrV4 {
    *to.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) struct Listener {
    entry: Publish,
    to: To,
    _task: Abort,
}

/// The listeners of one pump, and the queues that they fill.
pub(super) struct Desk {
    pub tx: mpsc::Sender<Accepted>,
    pub udp_tx: mpsc::Sender<UdpPacket>,
    pub session: watch::Sender<u64>,
    pub udp_queued: Arc<AtomicUsize>,
    pub udp_drops: Arc<UdpDrops>,
    pub udp_flows: Arc<Mutex<HashMap<UdpKey, UdpFlow>>>,
    pub listeners: Mutex<Vec<Listener>>,
    /// The guest has or had a listener: flows of it can be open.
    pub used: AtomicBool,
}

impl Desk {
    fn listeners(&self) -> MutexGuard<'_, Vec<Listener>> {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn used(&self) -> bool {
        self.used.load(Ordering::Relaxed)
    }

    /// Close each listener.
    pub fn close(&self) {
        self.listeners().clear();
    }

    /// Serve `one` for the guest of `life`.
    pub fn open(
        &self,
        life: &GuestLife,
        stats: &Arc<GuestStats>,
        one: Bound,
        questions: Questions,
    ) -> Result<()> {
        let entry = one.entry;
        let to: To = Arc::new(Mutex::new(entry.to));
        let (attached, session) = (life.attached(), self.session.subscribe());
        let task = match one.socket {
            Socket::Tcp(listener) => {
                listener.set_nonblocking(true)?;
                let listener = life.held(tokio::net::TcpListener::from_std(listener)?);
                let (tx, to) = (self.tx.clone(), to.clone());
                tokio::spawn(super::publish_check::tcp(
                    listener, attached, session, tx, to, questions,
                ))
            }
            Socket::Udp(socket) => {
                socket.set_nonblocking(true)?;
                let socket = life.held(Arc::new(tokio::net::UdpSocket::from_std(socket)?));
                tokio::spawn(udp(Udp {
                    socket,
                    attached,
                    session,
                    questions,
                    listen: entry.listen,
                    to: to.clone(),
                    tx: self.udp_tx.clone(),
                    queued: self.udp_queued.clone(),
                    drops: self.udp_drops.clone(),
                    stats: stats.clone(),
                }))
            }
        };
        self.used.store(true, Ordering::Relaxed);
        self.listeners().push(Listener {
            entry,
            to,
            _task: Abort(task),
        });
        Ok(())
    }

    /// Keep the listeners of `wanted`, with its guest addresses, and close the
    /// others. A TCP flow of a closed listener goes on; its UDP mappings end, because
    /// they hold the port. The entries that closed.
    pub fn keep(&self, wanted: &[Publish]) -> Vec<Publish> {
        let mut closed = Vec::new();
        self.listeners().retain_mut(|listener| {
            let new = wanted.iter().find(|new| new.same_port(&listener.entry));
            match new {
                Some(new) => {
                    listener.entry = *new;
                    *listener.to.lock().unwrap_or_else(PoisonError::into_inner) = new.to;
                }
                None => closed.push(listener.entry),
            }
            new.is_some()
        });
        let goes = |listen: &SocketAddr| {
            let udp = closed.iter().filter(|entry| entry.proto == Proto::Udp);
            udp.into_iter().any(|entry| entry.listen == *listen)
        };
        // Out of the lock: each mapping takes it at its end.
        let ended: Vec<UdpFlow> = {
            let mut flows = self
                .udp_flows
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            flows
                .extract_if(|(listen, ..), _| goes(listen))
                .map(|(_, flow)| flow)
                .collect()
        };
        drop(ended);
        closed
    }
}

/// One UDP listener.
struct Udp {
    socket: Held<Arc<tokio::net::UdpSocket>>,
    attached: watch::Receiver<bool>,
    session: watch::Receiver<u64>,
    questions: Questions,
    listen: SocketAddr,
    to: To,
    tx: mpsc::Sender<UdpPacket>,
    queued: Arc<AtomicUsize>,
    drops: Arc<UdpDrops>,
    stats: Arc<GuestStats>,
}

async fn udp(one: Udp) {
    let Udp {
        socket,
        mut attached,
        mut session,
        questions,
        listen,
        to,
        tx,
        queued,
        drops,
        stats,
    } = one;
    let mut buf = vec![0u8; 65536];
    let mut on = *attached.borrow_and_update();
    #[cfg(debug_assertions)]
    crate::router::alive::stall_for_test("udp").await;
    let mut probe = super::publish_check::Datagram::default();
    let drain = |buf: &mut [u8], probe: &mut super::publish_check::Datagram| {
        while let Ok((n, from)) = socket.try_recv_from(buf) {
            if probe.received(from, &buf[..n]) {
                continue;
            }
            stats.add(&stats.publish_udp_no_peer);
        }
    };
    let mut seen = *session.borrow_and_update();
    loop {
        // The session before the receive. A new session
        // drains the socket before the receive takes its
        // number: no datagram of the old peer gets it.
        let gen = *session.borrow_and_update();
        if gen != seen {
            drain(&mut buf, &mut probe);
            seen = gen;
        }
        let got = tokio::select! {
            reply = questions.next() => {
                probe.send(listen, reply);
                continue;
            }
            changed = attached.changed() => {
                if changed.is_err() {
                    return;
                }
                let now = *attached.borrow_and_update();
                if now && !on {
                    // The datagrams that came with no
                    // peer go: none reaches the new one.
                    drain(&mut buf, &mut probe);
                }
                on = now;
                continue;
            }
            changed = session.changed() => {
                if changed.is_err() {
                    return;
                }
                // A new peer session (also a peer that
                // takes the place of another): the top
                // of the loop drains the old datagrams.
                continue;
            }
            got = socket.recv_from(&mut buf) => got,
        };
        match got {
            Ok((n, from)) if probe.received(from, &buf[..n]) => {}
            Ok(_) if !on => {
                stats.add(&stats.publish_udp_no_peer);
            }
            Ok((n, client)) => {
                // The budget first: a full budget copies nothing.
                let Some(data) = Queued::take(&buf[..n], &queued) else {
                    drops.budget.fetch_add(1, Ordering::Relaxed);
                    continue;
                };
                let pkt = UdpPacket {
                    host: Arc::clone(&socket),
                    listen,
                    client,
                    to: target(&to),
                    data,
                    gen,
                };
                if tx.try_send(pkt).is_err() {
                    drops.queue.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(e) => {
                tracing::debug!("publish udp:{}: {e}", listen);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}
