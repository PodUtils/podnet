//! The published ports of a guest (`publish`): a TCP listener of the host
//! whose connections the router opens into the guest, from its own address
//! (the gateway of the guest net). This is the `-t` forward of passt and
//! the `hostfwd` of QEMU's user network: the way from the host to the sshd of
//! a VM that has the router as its only network.
//!
//! ```yaml
//! guests:
//!   - wire: unix-eth:/run/g.sock
//!     net: 192.168.127.0/24
//!     via: proxy
//!     publish:
//!       - 127.0.0.1:2022=192.168.127.2:22
//! ```
//!
//! * The listener binds when the guest is served. A connection waits for no
//!   guest: the router opens its flow on the stack of the wire, and a guest
//!   that is not there yet does not answer, so the flow ends at the timeout
//!   of the stack.
//! * The packets of the guest for such a flow (from the published address
//!   and port to the gateway, at the port that the stack took) go to the
//!   stack. The screen drops each other packet to the gateway as before.
//! * A flow keeps its tuple open for 60 s after it ends, so that the
//!   last FIN and ACK of the guest reach the stack.

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Result};
use tokio::sync::mpsc;

use super::pump::{Abort, Pump};
use super::GuestNet;

/// The time that the tuple of an ended flow stays open.
const LINGER: Duration = Duration::from_secs(60);

/// One entry of `publish`: `HOST:PORT=A.B.C.D:PORT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Publish {
    /// The TCP address that the router listens on, on the host.
    pub listen: SocketAddr,
    /// The address and the port in the guest.
    pub to: SocketAddrV4,
}

impl FromStr for Publish {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let bad = || anyhow::anyhow!("{text:?}: give HOST:PORT=A.B.C.D:PORT");
        let (listen, to) = text.split_once('=').ok_or_else(bad)?;
        let listen: SocketAddr = listen.parse().map_err(|_| bad())?;
        let to: SocketAddrV4 = to.parse().map_err(|_| bad())?;
        if to.port() == 0 {
            return Err(bad());
        }
        Ok(Publish { listen, to })
    }
}

/// Check the `publish` entries of a guest of the net `net`.
pub fn parse(what: &str, entries: &[String], net: GuestNet) -> Result<Vec<Publish>> {
    let mut out: Vec<Publish> = Vec::new();
    for (i, text) in entries.iter().enumerate() {
        let entry: Publish = text
            .parse()
            .map_err(|e| anyhow::anyhow!("{what}.publish[{i}]: {e}"))?;
        let ip = *entry.to.ip();
        if !net.contains(ip) || ip == net.gateway() {
            bail!("{what}.publish[{i}]: {ip} is not a guest address of the net");
        }
        if out.iter().any(|p| p.listen == entry.listen) {
            bail!("{what}.publish[{i}]: {} is published twice", entry.listen);
        }
        out.push(entry);
    }
    Ok(out)
}

/// The tuple of a published flow: the guest address, the guest port and
/// the port of the gateway.
type Tuple = (Ipv4Addr, u16, u16);

/// The published flows of a pump.
pub struct State {
    pub(super) rx: mpsc::UnboundedReceiver<(tokio::net::TcpStream, SocketAddrV4)>,
    tx: mpsc::UnboundedSender<(tokio::net::TcpStream, SocketAddrV4)>,
    tuples: Arc<Mutex<HashSet<Tuple>>>,
    listeners: Vec<Abort>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> State {
        let (tx, rx) = mpsc::unbounded_channel();
        State {
            rx,
            tx,
            tuples: Arc::new(Mutex::new(HashSet::new())),
            listeners: Vec::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<Tuple>> {
        self.tuples.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Pump {
    /// Bind the listeners of `publish`. Once for each pump.
    pub(super) async fn bind_published(&mut self) -> Result<()> {
        if !self.publish.listeners.is_empty() {
            return Ok(());
        }
        for entry in self.guest.publish.clone() {
            let listener = tokio::net::TcpListener::bind(entry.listen)
                .await
                .map_err(|e| anyhow::anyhow!("publish {}: {e}", entry.listen))?;
            let tx = self.publish.tx.clone();
            let task = tokio::spawn(async move {
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => {
                            if tx.send((stream, entry.to)).is_err() {
                                return;
                            }
                        }
                        Err(e) => {
                            tracing::debug!("publish {}: {e}", entry.listen);
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                }
            });
            self.publish.listeners.push(Abort(task));
        }
        Ok(())
    }

    /// A connection to a published port: open its flow into the guest.
    pub(super) async fn published(&mut self, host: tokio::net::TcpStream, to: SocketAddrV4) {
        let mut stream = match self.stack.connect(SocketAddr::V4(to)).await {
            Ok(stream) => stream,
            Err(e) => {
                tracing::debug!("publish to {to}: {e}");
                return;
            }
        };
        let tuple = (*to.ip(), to.port(), stream.local_addr().port());
        self.publish.lock().insert(tuple);
        let tuples = self.publish.tuples.clone();
        tokio::spawn(async move {
            let mut host = host;
            if stream.established().await.is_ok() {
                let _ = host.set_nodelay(true);
                if tokio::io::copy_bidirectional_with_sizes(
                    &mut host,
                    &mut stream,
                    super::tcp::COPY_BUFFER,
                    super::tcp::COPY_BUFFER,
                )
                .await
                .is_err()
                {
                    stream.abort();
                }
            }
            drop(stream);
            drop(host);
            tokio::time::sleep(LINGER).await;
            tuples
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&tuple);
        });
    }

    /// True when `packet` of the guest belongs to a published flow: TCP from
    /// the published address and port to the gateway, at a port that the
    /// stack took for it.
    pub(super) fn carries_published(&self, packet: &[u8]) -> bool {
        if self.publish.listeners.is_empty() || packet.len() < 20 || packet[0] >> 4 != 4 {
            return false;
        }
        let ihl = usize::from(packet[0] & 0x0f) * 4;
        let offset = u16::from_be_bytes([packet[6], packet[7]]) & 0x1fff;
        if packet[9] != 6 || ihl < 20 || packet.len() < ihl + 4 || offset != 0 {
            return false;
        }
        let src = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
        let dst = Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]);
        if dst != self.guest.net.gateway() {
            return false;
        }
        let sport = u16::from_be_bytes([packet[ihl], packet[ihl + 1]]);
        let dport = u16::from_be_bytes([packet[ihl + 2], packet[ihl + 3]]);
        self.publish.lock().contains(&(src, sport, dport))
    }
}
