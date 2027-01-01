//! The copy of a flow of a door, and its end.
//!
//! A side that resets its connection did not send all. The other side gets each
//! byte that came, and then a reset, not a clean end (T-1021): the upstream when its
//! way carries a reset to the target ([`Cutoff`]), the client when it is on TCP.

use std::net::SocketAddr;
use std::os::fd::RawFd;
use std::sync::atomic::Ordering;
use std::time::Duration;

use pod_core::{BoxedIo, Connected, Failure, Target};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::time::Instant;

use super::{tail, Door, RELAY_BUFFER};
use crate::flows::{self, Cutoff, OnError};

/// The longest time that a client on a broken flow has for its last bytes. It
/// keeps its place until then.
const CLIENT_LIMIT: Duration = Duration::from_secs(60);

/// The far side of a flow, with the word that resets it.
pub(super) struct Upstream {
    pub(super) io: BoxedIo,
    pub(super) local: Option<SocketAddr>,
    cutoff: Cutoff,
}

impl Upstream {
    fn new(conn: Connected, cutoff: Cutoff) -> Upstream {
        cutoff.takes(conn.reset);
        Upstream {
            io: conn.io,
            local: conn.local,
            cutoff,
        }
    }
}

impl Door {
    pub(super) async fn dial_to(
        &self,
        target: &Target,
        deadline: Instant,
    ) -> Result<Upstream, Failure> {
        let cutoff = Cutoff::default();
        let conn = cutoff.scope(self.dial.dial(target, deadline)).await?;
        Ok(Upstream::new(conn, cutoff))
    }

    /// The same for a plain HTTP request ([`pod_core::Dial::dial_http`]).
    pub(super) async fn dial_http_to(
        &self,
        target: &Target,
        deadline: Instant,
    ) -> Result<Upstream, Failure> {
        let cutoff = Cutoff::default();
        let conn = cutoff.scope(self.dial.dial_http(target, deadline)).await?;
        Ok(Upstream::new(conn, cutoff))
    }

    /// Copy both ways until both sides end, until the flow limit, until the
    /// client (its socket is `fd`) is gone and `upstream` has each of its
    /// bytes, or until the flow goes for a new client. An upstream that is
    /// still open then becomes a [`tail`].
    pub(super) async fn splice<A>(&self, client: &mut A, fd: Option<RawFd>, upstream: Upstream)
    where
        A: AsyncRead + AsyncWrite + Unpin + ?Sized,
    {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let flow = self.flows.open(id, 0);
        let Upstream { io, cutoff, .. } = upstream;
        let tcp = fd.filter(|fd| flows::is_tcp(*fd));
        let mut client = flow
            .watch(client, OnError::Reset)
            .takes_reset(tcp.is_some());
        let mut upstream = flow.far(io).finishes().takes_reset(cutoff.holds());
        let copy = async {
            match self.client_eof_limit {
                Some(drain) => splice_with_drain(&mut client, &mut upstream, drain).await,
                None => {
                    let _ = tokio::io::copy_bidirectional_with_sizes(
                        &mut client,
                        &mut upstream,
                        RELAY_BUFFER,
                        RELAY_BUFFER,
                    )
                    .await;
                }
            }
        };
        let limit = async {
            match self.flow_limit {
                Some(limit) => tokio::time::sleep(limit).await,
                None => std::future::pending().await,
            }
        };
        // `cut`: a new client takes the place of a silent flow, or the client was given
        // each byte of an upstream that is gone.
        let (whole, cut) = tokio::select! {
            () = copy => (true, false),
            () = limit => (false, false),
            () = flow.client_gone(fd) => (true, false),
            () = flow.cut() => (false, true),
        };
        let broken = flow.entry.broken();
        if (broken || cut && !upstream.has_all()) && cutoff.holds() {
            cutoff.reset();
            tail::reset(&self.tails, upstream.into_inner());
        } else if let Some(upstream) = upstream.still_open().filter(|_| whole || cut) {
            tail::keep(&self.tails, upstream);
        }
        // The upstream is gone, and a close now loses the bytes that wait for the
        // client when it sends something.
        if let Some(fd) = tcp.filter(|_| flow.entry.forgot() && client.has_all() && !broken) {
            let mut buf = vec![0u8; 4096];
            let takes = async {
                while matches!(client.read(&mut buf).await, Ok(1..)) {}
                std::future::pending::<()>().await
            };
            tokio::select! {
                () = flows::after_the_last_byte(fd, CLIENT_LIMIT) => {}
                () = takes => {}
            }
        }
        // A close of a unix socket with bytes in it is a reset for a client that was
        // given a clean end: end its writes, and take what it sent.
        if let Some(fd) = fd.filter(|_| tcp.is_none() && client.has_all() && !broken) {
            // SAFETY: a call on a descriptor that is open as long as `client`.
            unsafe { libc::shutdown(fd, libc::SHUT_RD) };
            let mut buf = vec![0u8; 4096];
            while matches!(client.read(&mut buf).await, Ok(1..)) {}
        }
        // The new client waits for the place.
        let short = cut && !client.has_all();
        if let Some(fd) = tcp.filter(|_| broken || short) {
            let limit = if short { Duration::ZERO } else { CLIENT_LIMIT };
            flows::reset_after_the_last_byte(fd, limit).await;
        }
    }
}
/// Copy both ways; after the client reaches EOF, shut the write side of
/// `upstream` and stop if `upstream` sends no byte for `drain`.
async fn splice_with_drain<A, B>(client: &mut A, upstream: &mut B, drain: Duration)
where
    A: AsyncRead + AsyncWrite + Unpin + ?Sized,
    B: AsyncRead + AsyncWrite + Unpin + ?Sized,
{
    let (mut cr, mut cw) = tokio::io::split(client);
    let (mut ur, mut uw) = tokio::io::split(upstream);
    let (eof_tx, mut eof_rx) = tokio::sync::oneshot::channel::<()>();

    let c_to_u = async {
        let mut buf = vec![0u8; RELAY_BUFFER];
        loop {
            match cr.read(&mut buf).await {
                Ok(0) => {
                    let _ = uw.flush().await;
                    let _ = uw.shutdown().await;
                    let _ = eof_tx.send(());
                    return;
                }
                Ok(n) => {
                    if uw.write_all(&buf[..n]).await.is_err() {
                        let _ = eof_tx.send(());
                        return;
                    }
                }
                Err(_) => {
                    let _ = eof_tx.send(());
                    return;
                }
            }
        }
    };

    let u_to_c = async {
        let mut buf = vec![0u8; RELAY_BUFFER];
        let mut draining = false;
        let mut timed_out = false;
        loop {
            let read = if draining {
                match tokio::time::timeout(drain, ur.read(&mut buf)).await {
                    Ok(res) => res,
                    Err(_) => {
                        timed_out = true;
                        break;
                    }
                }
            } else {
                tokio::select! {
                    res = ur.read(&mut buf) => res,
                    _ = &mut eof_rx => {
                        draining = true;
                        continue;
                    }
                }
            };
            let n = match read {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut written = 0;
            while written < n {
                let step = if draining {
                    match tokio::time::timeout(drain, cw.write(&buf[written..n])).await {
                        Ok(res) => res,
                        Err(_) => {
                            timed_out = true;
                            break;
                        }
                    }
                } else {
                    tokio::select! {
                        res = cw.write(&buf[written..n]) => res,
                        _ = &mut eof_rx => {
                            draining = true;
                            continue;
                        }
                    }
                };
                match step {
                    Ok(0) | Err(_) => {
                        break;
                    }
                    Ok(k) => written += k,
                }
            }
            if timed_out || written < n {
                break;
            }
        }
        if !timed_out {
            let _ = tokio::time::timeout(drain, cw.flush()).await;
            let _ = tokio::time::timeout(drain, cw.shutdown()).await;
        }
    };

    tokio::join!(c_to_u, u_to_c);
}
