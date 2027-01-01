//! Local questions for the published listeners. A probe never opens a guest flow.
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::os::fd::AsRawFd;
use std::time::Duration;

use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::{mpsc, watch};

use super::life::Held;
use super::publish::Accepted;
use super::publish_live::{target, To};
use crate::router::alive::{local, Questions, Reply, NOT_PERMITTED};

/// Keep the source socket until the accept. A late connection stays local.
struct Pending {
    source: SocketAddr,
    reply: Option<Reply>,
    connect: futures::future::BoxFuture<'static, std::io::Error>,
}

fn connect(addr: SocketAddr, reply: Reply) -> Option<Pending> {
    let open = || -> std::io::Result<_> {
        // egress-exempt: a socket for this published listener.
        let socket = if addr.is_ipv4() {
            TcpSocket::new_v4()?
        } else {
            TcpSocket::new_v6()?
        };
        let mut source = addr;
        source.set_port(0);
        socket.bind(source)?;
        Ok((socket.local_addr()?, socket))
    };
    match open() {
        Ok((source, socket)) => {
            if crate::policy::permit_io(&addr.ip().to_string(), addr.port()).is_err() {
                let _ = reply.send(Ok(NOT_PERMITTED.into()));
                return None;
            }
            let connect = Box::pin(async move {
                match socket.connect(addr).await {
                    Ok(_client) => std::future::pending().await,
                    Err(e) => e,
                }
            });
            Some(Pending {
                source,
                reply: Some(reply),
                connect,
            })
        }
        Err(e) => {
            let _ = reply.send(Err(e.into()));
            None
        }
    }
}

/// A completed handshake already waits for accept. Keep that client in
/// the kernel queue when no guest can take it.
fn queued(listener: &TcpListener) -> bool {
    let mut fd = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: fd describes the live listener. poll gets one valid entry.
    let n = unsafe { libc::poll(&mut fd, 1, 0) };
    n == 1 && fd.revents == libc::POLLIN
}

pub(super) async fn tcp(
    listener: Held<TcpListener>,
    mut attached: watch::Receiver<bool>,
    mut session: watch::Receiver<u64>,
    tx: mpsc::Sender<Accepted>,
    to: To,
    questions: Questions,
) {
    let Ok(addr) = listener.local_addr().map(local) else {
        return;
    };
    #[cfg(debug_assertions)]
    crate::router::alive::stall_for_test("tcp").await;
    let mut pending: Option<Pending> = None;
    // Real clients ahead of a probe keep their place until a peer arrives.
    let mut waiting = VecDeque::<TcpStream>::new();
    loop {
        let on = *attached.borrow_and_update();
        let gen = *session.borrow_and_update();
        if on {
            if let Some(stream) = waiting.pop_front() {
                if tx.send((stream, target(&to), gen)).await.is_err() {
                    return;
                }
                continue;
            }
        }
        let full = !on && waiting.len() == super::publish::ACCEPT_QUEUE;
        tokio::select! {
            error = async { pending.as_mut().unwrap().connect.as_mut().await }, if pending.is_some() => {
                if let Some(reply) = pending.take().and_then(|p| p.reply) { let _ = reply.send(Err(error.into())); }
            }
            reply = questions.next(), if pending.is_none() || full => {
                if reply.is_closed() { continue; }
                if !on && queued(&listener) {
                    let _ = reply.send(Ok("a connection waits for a peer".into()));
                    continue;
                }
                if full {
                    let _ = reply.send(Ok("accepted clients wait for a peer".into()));
                    continue;
                }
                pending = connect(addr,reply);
            }
            changed = attached.changed() => { if changed.is_err() { return; } }
            changed = session.changed() => { if changed.is_err() { return; } }
            got = listener.accept(), if on || (pending.is_some() && !full) => {
                match got {
                    Ok((_,from)) if pending.as_ref().is_some_and(|p| p.source == from) => {
                        if let Some(reply) = pending.take().and_then(|p| p.reply) { let _ = reply.send(Ok("accepted".into())); }
                    }
                    Ok((stream,_)) if on => {
                        if tx.send((stream, target(&to), gen)).await.is_err() {return;}
                    }
                    Ok((stream,_)) => {
                        waiting.push_back(stream);
                        // A real connection ahead of ours proves the accept.
                        if let Some(reply) = pending.as_mut().and_then(|p| p.reply.take()) {
                            let _ = reply.send(Ok("accepted a client for the next peer".into()));
                        }
                    }
                    Err(e) => {
                        tracing::debug!("publish {addr}: {e}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }
    }
}

/// The reserved source identifies probe datagrams even after a timeout.
#[derive(Default)]
pub(super) struct Datagram {
    source: Option<(std::net::UdpSocket, SocketAddr)>,
    serial: u64,
    replies: std::collections::HashMap<u64, Reply>,
}

impl Datagram {
    pub(super) fn send(&mut self, addr: SocketAddr, reply: Reply) {
        let mut send = || -> std::io::Result<()> {
            if self.source.is_none() {
                let mut ephemeral = addr;
                ephemeral.set_port(0);
                // egress-exempt: the source of the datagrams to this listener.
                let source = std::net::UdpSocket::bind(ephemeral)?;
                source.set_nonblocking(true)?;
                let addr = source.local_addr()?;
                self.source = Some((source, addr));
            }
            self.serial = self.serial.wrapping_add(1);
            let (socket, _) = self.source.as_ref().unwrap();
            // egress-exempt: one datagram to this published listener.
            socket.send_to(&self.serial.to_be_bytes(), addr)?;
            Ok(())
        };
        match send() {
            Ok(()) => {
                self.replies.retain(|_, r| !r.is_closed());
                self.replies.insert(self.serial, reply);
            }
            Err(e) => {
                let _ = reply.send(Err(e.into()));
            }
        }
    }

    pub(super) fn received(&mut self, addr: SocketAddr, data: &[u8]) -> bool {
        if self
            .source
            .as_ref()
            .is_none_or(|(_, source)| *source != addr)
        {
            return false;
        }
        if let Ok(bytes) = data.try_into() {
            if let Some(reply) = self.replies.remove(&u64::from_be_bytes(bytes)) {
                let _ = reply.send(Ok("received".into()));
            }
        }
        true
    }
}
