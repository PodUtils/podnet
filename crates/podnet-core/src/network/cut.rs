//! `Cut`: a dialer whose flows end together. A router gives each flow of a
//! network that can be lost to one [`Life`]. When the network is lost,
//! [`Life::end`] resets each open TCP flow and each datagram socket at
//! once, and each dial in progress fails: no flow hangs on a dead network.
//!
//! A flow costs one atomic read for each poll, and one add for each read and
//! each write.

use std::collections::HashMap;
use std::io::{self, IoSlice, IoSliceMut};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::task::AtomicWaker;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::{
    BoxFuture, BoxedIo, Class, Connected, Datagrams, Dial, Failure, RecvMeta, Stage, Target,
    Transmit,
};

/// The time with no answer to a dial after which the network is in doubt.
pub const STALL: Duration = Duration::from_millis(2500);

tokio::task_local! {
    static CHECK: ();
}

/// Run `work` as a check of the network: its dials end at their own limit,
/// and they put nothing in doubt.
pub async fn as_check<F: std::future::Future>(work: F) -> F::Output {
    CHECK.scope((), work).await
}

/// The wakers of one flow: its reader and its writer.
#[derive(Default)]
struct Wakers {
    read: AtomicWaker,
    write: AtomicWaker,
}

/// The common life of the flows of one network.
pub struct Life {
    name: String,
    ended: AtomicBool,
    over: Notify,
    /// Ends the dials that have no answer.
    divert: Notify,
    next: AtomicU64,
    heard: AtomicU64,
    spoke: AtomicU64,
    /// The dials that a proxy failed at once.
    unserved: AtomicU64,
    flows: Mutex<HashMap<u64, Arc<Wakers>>>,
    /// Woken by a dial that failed in a way that puts the network in doubt.
    doubt: Arc<Notify>,
}

impl Life {
    /// A life for the flows of the network `name`. `doubt` gets a wake for
    /// each dial that ended in a time-out or in a failure of WARP itself.
    pub fn new(name: &str, doubt: Arc<Notify>) -> Arc<Life> {
        Arc::new(Life {
            name: name.to_string(),
            ended: AtomicBool::new(false),
            over: Notify::new(),
            divert: Notify::new(),
            next: AtomicU64::new(0),
            heard: AtomicU64::new(0),
            spoke: AtomicU64::new(0),
            unserved: AtomicU64::new(0),
            flows: Mutex::default(),
            doubt,
        })
    }

    /// True after [`Life::end`].
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// The count of the reads that gave bytes, of each flow: a count that
    /// grows says that the network carries data. The reads of a check
    /// ([`as_check`]) do not count: a check with a DNS query reads bytes also
    /// when it fails.
    pub fn heard(&self) -> u64 {
        self.heard.load(Ordering::Relaxed)
    }

    /// The count of the dials and of the writes of each flow.
    pub fn spoke(&self) -> u64 {
        self.spoke.load(Ordering::Relaxed)
    }

    /// The count of the dials that failed because a proxy is down or cannot
    /// serve ([`Stage::Proxy`], [`Class::Unavailable`]). It wakes nobody: such
    /// a dial can also fail for its target alone, so the owner of the life
    /// chooses the pace of the checks.
    pub fn unserved(&self) -> u64 {
        self.unserved.load(Ordering::Relaxed)
    }

    /// The flows that are open now.
    pub fn open(&self) -> usize {
        self.flows().len()
    }

    /// `inner` as a flow of this life: the end resets it. The dial that
    /// opened it is not cut.
    pub fn socket(self: &Arc<Self>, inner: Arc<dyn Datagrams>) -> Arc<dyn Datagrams> {
        Arc::new(CutDatagrams {
            inner,
            flow: self.flow(),
        })
    }

    /// End each dial that has no answer yet; the open flows go on. A check
    /// ([`as_check`]) goes on too.
    pub fn divert(&self) {
        self.divert.notify_waiters();
    }

    /// Reset each flow. The count of the flows that were open.
    pub fn end(&self) -> usize {
        self.ended.store(true, Ordering::SeqCst);
        self.over.notify_waiters();
        let flows = std::mem::take(&mut *self.flows());
        for wakers in flows.values() {
            wakers.read.wake();
            wakers.write.wake();
        }
        flows.len()
    }

    fn flows(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Arc<Wakers>>> {
        self.flows.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ends when the life ends.
    async fn over(&self) {
        let over = self.over.notified();
        tokio::pin!(over);
        // The waiter is in the list before the look at the flag.
        over.as_mut().enable();
        if !self.ended() {
            over.await;
        }
    }

    fn reset(&self) -> io::Error {
        let text = format!("the network {} is down; its flows end", self.name);
        io::Error::new(io::ErrorKind::ConnectionReset, text)
    }

    fn flow(self: &Arc<Self>) -> Flow {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let wakers = Arc::new(Wakers::default());
        self.flows().insert(id, wakers.clone());
        Flow {
            life: self.clone(),
            id,
            wakers,
        }
    }

    /// `work` (a dial), cut at the end of the life.
    async fn within<R>(
        &self,
        work: impl std::future::Future<Output = Result<R, Failure>>,
    ) -> Result<R, Failure> {
        let is_check = CHECK.try_with(|()| ()).is_ok();
        self.spoke.fetch_add(1, Ordering::Relaxed);
        let ended = |what: &str| {
            let text = format!("the network {} {what}", self.name);
            Err(Failure::new(Stage::Connect, Class::Unavailable, text))
        };
        let late = tokio::time::sleep(STALL);
        tokio::pin!(work, late);
        let mut told = is_check;
        let done = loop {
            tokio::select! {
                biased;
                () = self.over() => return ended("is down"),
                () = self.divert.notified(), if !is_check => {
                    return ended("gives no answer; new flows take its fallback");
                }
                done = &mut work => break done,
                () = &mut late, if !told => {
                    told = true;
                    self.doubt.notify_one();
                }
            }
        };
        if let Err(e) = &done {
            if !is_check && (e.class == Class::Timeout || e.stage == Stage::Warp) {
                self.doubt.notify_one();
            }
            if !is_check && e.stage == Stage::Proxy && e.class == Class::Unavailable {
                self.unserved.fetch_add(1, Ordering::Relaxed);
            }
        }
        done
    }
}

/// One flow of a life; its drop removes it.
struct Flow {
    life: Arc<Life>,
    id: u64,
    wakers: Arc<Wakers>,
}

impl Flow {
    /// `poll` of the read or the write side, with the end of the life.
    fn poll<R>(
        &self,
        waker: &AtomicWaker,
        cx: &mut Context<'_>,
        poll: impl FnOnce(&mut Context<'_>) -> Poll<io::Result<R>>,
    ) -> Poll<io::Result<R>> {
        if self.life.ended() {
            return Poll::Ready(Err(self.life.reset()));
        }
        let polled = poll(cx);
        if polled.is_pending() {
            waker.register(cx.waker());
            // An end between the poll and the register woke nobody.
            if self.life.ended() {
                return Poll::Ready(Err(self.life.reset()));
            }
        }
        polled
    }
}

impl Drop for Flow {
    fn drop(&mut self) {
        self.life.flows().remove(&self.id);
    }
}

/// A dialer whose flows belong to a [`Life`].
pub struct Cut {
    inner: Arc<dyn Dial>,
    life: Arc<Life>,
}

impl Cut {
    pub fn new(inner: Arc<dyn Dial>, life: Arc<Life>) -> Cut {
        Cut { inner, life }
    }

    async fn stream(
        &self,
        work: BoxFuture<'_, Result<Connected, Failure>>,
    ) -> Result<Connected, Failure> {
        let mut conn = self.life.within(work).await?;
        conn.io = Box::new(CutIo {
            inner: conn.io,
            flow: self.life.flow(),
            is_check: CHECK.try_with(|()| ()).is_ok(),
        });
        Ok(conn)
    }
}

impl Dial for Cut {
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
        Box::pin(self.stream(self.inner.dial(target, deadline)))
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.stream(self.inner.dial_http(target, deadline)))
    }

    fn dial_addrs<'a>(
        &'a self,
        host: &'a str,
        addrs: &'a [SocketAddr],
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(self.stream(self.inner.dial_addrs(host, addrs, deadline)))
    }

    fn names_inside(&self) -> bool {
        self.inner.names_inside()
    }

    fn carries_udp(&self) -> bool {
        self.inner.carries_udp()
    }

    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(async move {
            let socket = self.life.within(self.inner.datagrams()).await?;
            Ok(self.life.socket(socket))
        })
    }

    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
        Box::pin(async move {
            let (socket, addrs) = self.life.within(self.inner.datagrams_to(target)).await?;
            Ok((self.life.socket(socket), addrs))
        })
    }
}

/// A stream of a [`Cut`].
struct CutIo {
    inner: BoxedIo,
    flow: Flow,
    /// A check opened it.
    is_check: bool,
}

impl AsyncRead for CutIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let CutIo {
            inner,
            flow,
            is_check,
        } = self.get_mut();
        let before = buf.filled().len();
        let polled = flow.poll(&flow.wakers.read, cx, |cx| {
            Pin::new(inner).poll_read(cx, buf)
        });
        if !*is_check && buf.filled().len() > before {
            flow.life.heard.fetch_add(1, Ordering::Relaxed);
        }
        polled
    }
}

impl AsyncWrite for CutIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let CutIo { inner, flow, .. } = self.get_mut();
        flow.life.spoke.fetch_add(1, Ordering::Relaxed);
        flow.poll(&flow.wakers.write, cx, |cx| {
            Pin::new(inner).poll_write(cx, data)
        })
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let CutIo { inner, flow, .. } = self.get_mut();
        flow.life.spoke.fetch_add(1, Ordering::Relaxed);
        flow.poll(&flow.wakers.write, cx, |cx| {
            Pin::new(inner).poll_write_vectored(cx, bufs)
        })
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let CutIo { inner, flow, .. } = self.get_mut();
        flow.poll(&flow.wakers.write, cx, |cx| Pin::new(inner).poll_flush(cx))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let CutIo { inner, flow, .. } = self.get_mut();
        flow.poll(&flow.wakers.write, cx, |cx| {
            Pin::new(inner).poll_shutdown(cx)
        })
    }
}

/// A datagram socket of a [`Cut`].
struct CutDatagrams {
    inner: Arc<dyn Datagrams>,
    flow: Flow,
}

impl std::fmt::Debug for CutDatagrams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CutDatagrams")
            .field("inner", &self.inner)
            .field("ended", &self.flow.life.ended())
            .finish()
    }
}

impl Datagrams for CutDatagrams {
    fn poll_writable(&self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.flow.poll(&self.flow.wakers.write, cx, |cx| {
            self.inner.poll_writable(cx)
        })
    }

    fn try_send(&self, transmit: &Transmit<'_>) -> io::Result<()> {
        match self.flow.life.ended() {
            true => Err(self.flow.life.reset()),
            false => {
                self.flow.life.spoke.fetch_add(1, Ordering::Relaxed);
                self.inner.try_send(transmit)
            }
        }
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let polled = self.flow.poll(&self.flow.wakers.read, cx, |cx| {
            self.inner.poll_recv(cx, bufs, meta)
        });
        if matches!(polled, Poll::Ready(Ok(n)) if n > 0) {
            self.flow.life.heard.fetch_add(1, Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::super::fakes::{carrier, log, soon, Fake};
    use super::*;

    /// A way whose dials fail at once with one failure.
    struct Fails(Stage, Class);

    impl Dial for Fails {
        fn label(&self) -> String {
            "fails".into()
        }

        fn dial<'a>(
            &'a self,
            _: &'a Target,
            _: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async move { Err(Failure::new(self.0, self.1, "scripted")) })
        }
    }

    /// A dial that fails at once asks for a check when the network can be the
    /// cause: a time limit, a WARP session. A proxy that is down or that cannot
    /// serve is counted. A refusal of the target does neither, and a check
    /// never does.
    #[tokio::test(start_paused = true)]
    async fn a_failed_dial_can_put_the_network_in_doubt() {
        let target: Target = "example.com:443".parse().unwrap();
        for (stage, class, want, counts) in [
            (Stage::Proxy, Class::Unavailable, false, 1),
            (Stage::Proxy, Class::Refused, false, 0),
            (Stage::Proxy, Class::Timeout, true, 0),
            (Stage::Connect, Class::Unavailable, false, 0),
            (Stage::Connect, Class::Timeout, true, 0),
            (Stage::Warp, Class::Unavailable, true, 0),
        ] {
            for check in [false, true] {
                let doubt = Arc::new(Notify::new());
                let life = Life::new("road", doubt.clone());
                let cut = Cut::new(Arc::new(Fails(stage, class)), life.clone());
                let failed = match check {
                    true => as_check(cut.dial(&target, soon())).await,
                    false => cut.dial(&target, soon()).await,
                };
                assert!(failed.is_err());
                let told = tokio::time::timeout(Duration::from_secs(1), doubt.notified());
                let told = told.await.is_ok();
                assert_eq!(told, want && !check, "{stage:?} {class:?} check {check}");
                let counted = if check { 0 } else { counts };
                assert_eq!(
                    life.unserved(),
                    counted,
                    "{stage:?} {class:?} check {check}"
                );
            }
        }
    }

    /// The bytes that a check reads do not say that the network carries data.
    #[tokio::test(start_paused = true)]
    async fn the_bytes_of_a_check_do_not_count() {
        let life = Life::new("road", Arc::default());
        let cut = Cut::new(Arc::new(Fake::up("road", &log())), life.clone());
        let target: Target = "example.com:443".parse().unwrap();
        for check in [true, false] {
            let before = life.heard();
            let read = async { carrier(cut.dial(&target, soon()).await.unwrap()).await };
            let text = match check {
                true => as_check(read).await,
                false => read.await,
            };
            assert_eq!(text, "road");
            assert_eq!(life.heard() > before, !check, "check {check}");
        }
    }

    /// A dial with no answer puts the network in doubt after [`STALL`], and
    /// [`Life::divert`] ends it. A check does neither: it has its own limit.
    #[tokio::test(start_paused = true)]
    async fn a_check_is_not_cut_with_the_dials_that_wait() {
        let doubt = Arc::new(Notify::new());
        let life = Life::new("warp", doubt.clone());
        let slow = Fake::up("slow", &log()).after(Duration::from_secs(4));
        let cut = Cut::new(Arc::new(slow), life.clone());
        let target: Target = "example.com:443".parse().unwrap();
        let in_doubt = || tokio::time::timeout(Duration::from_secs(3), doubt.notified());
        for check in [false, true] {
            let dial = async {
                match check {
                    true => as_check(cut.dial(&target, soon())).await,
                    false => cut.dial(&target, soon()).await,
                }
            };
            let divert = async {
                let told = in_doubt().await.is_ok();
                life.divert();
                told
            };
            let (dialed, told) = tokio::join!(dial, divert);
            assert_eq!((dialed.is_ok(), told), (check, !check));
        }
    }
}
