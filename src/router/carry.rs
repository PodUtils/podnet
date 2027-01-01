//! Which way carries each flow, and how much ([`Ledger`]).
//!
//! * A guest and a door have one ledger each. The dial of their flows runs in
//!   the scope of its ledger ([`Ledger::owned`]).
//! * The dial of each network of the router is a [`carrier`]: a flow that opens on
//!   it goes into the ledger of its scope, with the name of the network.
//! * An optional network that gives a flow to its fallback says so ([`fell`]):
//!   the path of the flow has the names of these networks.
//! * A dial with no scope (a check, a probe, the control of a loss) counts
//!   nowhere.
//!
//! A flow costs one atomic add for each read and each write. The status adds
//! the flows that are open to the sums of the flows that ended.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::io::{self, IoSlice, IoSliceMut};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};

use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

use crate::network::{
    BoxFuture, BoxedIo, Connected, Datagrams, Dial, Failure, RecvMeta, Target, Transmit,
};

tokio::task_local! {
    static OWNER: Owner;
}

/// The scope of the dial of one flow.
#[derive(Clone)]
struct Owner {
    ledger: Arc<Ledger>,
    fell: Vec<Arc<str>>,
}

/// The path of a flow through the router.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Path {
    /// The networks that gave the flow to their fallback, in this order.
    pub fell: Vec<Arc<str>>,
    /// The network that carries the flow.
    pub way: Arc<str>,
}

/// The flows and the bytes of one path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sum {
    pub tcp: u64,
    pub udp: u64,
    pub open: u64,
    pub up: u64,
    pub down: u64,
}

impl std::ops::AddAssign for Sum {
    fn add_assign(&mut self, other: Sum) {
        self.tcp += other.tcp;
        self.udp += other.udp;
        self.open += other.open;
        self.up += other.up;
        self.down += other.down;
    }
}

/// The sums by the name of the way, as the key `used` of the status.
pub type Used = BTreeMap<Arc<str>, Sum>;

/// The rows of the key `used`.
pub fn json(used: &Used) -> Value {
    used.iter()
        .map(|(way, sum)| {
            json!({
                "way": **way,
                "tcp": sum.tcp,
                "udp": sum.udp,
                "open": sum.open,
                "bytes_up": sum.up,
                "bytes_down": sum.down,
            })
        })
        .collect()
}

/// One flow that is open.
struct Entry {
    path: Path,
    up: AtomicU64,
    down: AtomicU64,
}

impl Entry {
    fn sum(&self) -> Sum {
        Sum {
            up: self.up.load(Ordering::Relaxed),
            down: self.down.load(Ordering::Relaxed),
            ..Sum::default()
        }
    }
}

#[derive(Default)]
struct Book {
    next: u64,
    open: HashMap<u64, Arc<Entry>>,
    /// The count of all flows, and the bytes of the flows that ended.
    sums: BTreeMap<Path, Sum>,
}

/// The flows of one guest or one door.
#[derive(Default)]
pub struct Ledger(Mutex<Book>);

impl Ledger {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `dial` for the flows of this ledger.
    pub fn owned(self: &Arc<Self>, dial: Arc<dyn Dial>) -> Arc<dyn Dial> {
        Arc::new(Owned {
            inner: dial,
            ledger: self.clone(),
        })
    }

    fn begin(self: &Arc<Self>, path: Path, datagram: bool) -> Flow {
        let entry = Arc::new(Entry {
            path,
            up: AtomicU64::new(0),
            down: AtomicU64::new(0),
        });
        let mut book = self.book();
        let sum = book.sums.entry(entry.path.clone()).or_default();
        match datagram {
            true => sum.udp += 1,
            false => sum.tcp += 1,
        }
        book.next += 1;
        let id = book.next;
        book.open.insert(id, entry.clone());
        drop(book);
        Flow {
            ledger: self.clone(),
            id,
            entry,
        }
    }

    /// The sums by path, with the flows that are open.
    pub fn sums(&self) -> BTreeMap<Path, Sum> {
        let book = self.book();
        let mut sums = book.sums.clone();
        for entry in book.open.values() {
            let sum = sums.entry(entry.path.clone()).or_default();
            *sum += entry.sum();
            sum.open += 1;
        }
        sums
    }

    /// The sums by the network that carried the flows.
    pub fn used(&self) -> Used {
        let mut used = Used::new();
        for (path, sum) in self.sums() {
            *used.entry(path.way).or_default() += sum;
        }
        used
    }
}

/// The ledgers of the guests and the doors that went: the counts of a network
/// never fall.
#[derive(Default)]
pub struct Gone(Mutex<Old>);

/// The sums of the ledgers that are folded in, and the ledgers with open flows.
type Old = (BTreeMap<Path, Sum>, Vec<Arc<Ledger>>);

impl Gone {
    pub fn keep(&self, ledger: Arc<Ledger>) {
        let mut gone = self.0.lock().unwrap_or_else(|e| e.into_inner());
        gone.1.push(ledger);
    }

    /// The sums of all of them, except the ones in `known`. A ledger with no open
    /// flow is folded in.
    pub fn sums(&self, known: &[Arc<Ledger>]) -> BTreeMap<Path, Sum> {
        let mut gone = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (ended, rest) = &mut *gone;
        let is_known = |ledger: &Arc<Ledger>| known.iter().any(|k| Arc::ptr_eq(k, ledger));
        rest.retain(|ledger| {
            let done = !is_known(ledger) && ledger.book().open.is_empty();
            if done {
                for (path, sum) in ledger.sums() {
                    *ended.entry(path).or_default() += sum;
                }
            }
            !done
        });
        let mut all = ended.clone();
        let rest = rest.iter().filter(|ledger| !is_known(ledger));
        for (path, sum) in rest.flat_map(|ledger| ledger.sums()) {
            *all.entry(path).or_default() += sum;
        }
        all
    }
}

/// One open flow of a ledger; its drop is the end of the flow.
struct Flow {
    ledger: Arc<Ledger>,
    id: u64,
    entry: Arc<Entry>,
}

impl Flow {
    fn up(&self, bytes: usize) {
        self.entry.up.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    fn down(&self, bytes: usize) {
        self.entry.down.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

impl Drop for Flow {
    fn drop(&mut self) {
        let mut book = self.ledger.book();
        book.open.remove(&self.id);
        *book.sums.entry(self.entry.path.clone()).or_default() += self.entry.sum();
    }
}

/// The flow that the scope of now opens on the way `name`; `None` with no
/// scope.
fn begin(name: &Arc<str>, datagram: bool) -> Option<Flow> {
    OWNER
        .try_with(|owner| {
            let path = Path {
                fell: owner.fell.clone(),
                way: name.clone(),
            };
            owner.ledger.begin(path, datagram)
        })
        .ok()
}

/// Run `work`, the dial over the fallback of the network `name`.
pub async fn fell<F: Future>(name: &str, work: F) -> F::Output {
    match OWNER.try_with(Owner::clone) {
        Ok(mut owner) => {
            owner.fell.push(name.into());
            OWNER.scope(owner, work).await
        }
        Err(_) => work.await,
    }
}

/// `io` of a flow that the way `name` carries.
pub fn stream(name: &Arc<str>, io: BoxedIo) -> BoxedIo {
    match begin(name, false) {
        Some(flow) => Box::new(CarriedIo { inner: io, flow }),
        None => io,
    }
}

/// The dial of the network `name`: it counts the flows that open on it.
pub fn carrier(name: &str, inner: Arc<dyn Dial>) -> Arc<dyn Dial> {
    Arc::new(Carrier {
        name: name.into(),
        inner,
    })
}

struct Carrier {
    name: Arc<str>,
    inner: Arc<dyn Dial>,
}

impl Carrier {
    async fn carry(
        &self,
        work: BoxFuture<'_, Result<Connected, Failure>>,
    ) -> Result<Connected, Failure> {
        let mut conn = work.await?;
        conn.io = stream(&self.name, conn.io);
        Ok(conn)
    }

    fn socket(&self, inner: Arc<dyn Datagrams>) -> Arc<dyn Datagrams> {
        match begin(&self.name, true) {
            Some(flow) => Arc::new(CarriedDatagrams { inner, flow }),
            None => inner,
        }
    }
}

impl Dial for Carrier {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        self.inner.proxy_label(target)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.carry(self.inner.dial(target, deadline)))
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.carry(self.inner.dial_http(target, deadline)))
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.carry(self.inner.dial_addrs(host, addrs, deadline)))
    }

    fn names_inside(&self) -> bool {
        self.inner.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.inner.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move { Ok(self.socket(self.inner.datagrams().await?)) })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let (socket, addrs) = self.inner.datagrams_to(target).await?;
            Ok((self.socket(socket), addrs))
        })
    }
}

/// A dial whose flows go into one ledger.
struct Owned {
    inner: Arc<dyn Dial>,
    ledger: Arc<Ledger>,
}

impl Owned {
    fn scope<'a, F: Future + Send + 'a>(&self, work: F) -> BoxFuture<'a, F::Output> {
        let owner = Owner {
            ledger: self.ledger.clone(),
            fell: Vec::new(),
        };
        Box::pin(OWNER.scope(owner, work))
    }
}

impl Dial for Owned {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        self.inner.proxy_label(target)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.scope(async move { self.inner.dial(target, deadline).await })
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.scope(async move { self.inner.dial_http(target, deadline).await })
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        self.scope(async move { self.inner.dial_addrs(host, addrs, deadline).await })
    }

    fn names_inside(&self) -> bool {
        self.inner.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.inner.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        self.scope(async move { self.inner.datagrams().await })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        self.scope(async move { self.inner.datagrams_to(target).await })
    }
}

/// The stream of a flow.
struct CarriedIo {
    inner: BoxedIo,
    flow: Flow,
}

impl AsyncRead for CarriedIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let polled = Pin::new(&mut this.inner).poll_read(cx, buf);
        this.flow.down(buf.filled().len() - before);
        polled
    }
}

impl AsyncWrite for CarriedIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_write(cx, data);
        if let Poll::Ready(Ok(n)) = polled {
            this.flow.up(n);
        }
        polled
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_write_vectored(cx, bufs);
        if let Poll::Ready(Ok(n)) = polled {
            this.flow.up(n);
        }
        polled
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// The datagram socket of a flow.
struct CarriedDatagrams {
    inner: Arc<dyn Datagrams>,
    flow: Flow,
}

impl std::fmt::Debug for CarriedDatagrams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CarriedDatagrams")
            .field("inner", &self.inner)
            .field("path", &self.flow.entry.path)
            .finish()
    }
}

impl Datagrams for CarriedDatagrams {
    fn poll_writable(&self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.inner.poll_writable(cx)
    }

    fn try_send(&self, transmit: &Transmit<'_>) -> io::Result<()> {
        self.inner.try_send(transmit)?;
        self.flow.up(transmit.contents.len());
        Ok(())
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let polled = self.inner.poll_recv(cx, bufs, meta);
        if let Poll::Ready(Ok(n)) = &polled {
            self.flow.down(meta.iter().take(*n).map(|m| m.len).sum());
        }
        polled
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        self.inner.max_transmit_segments()
    }

    fn max_receive_segments(&self) -> usize {
        self.inner.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}
