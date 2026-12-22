//! The data path of each WARP session that a relay stream carries, for the
//! order of the relay hosts (T-869). The relay leg of WARP holds each relay
//! stream with the note of its open ([`hold`]): the host and the egress
//! that its connection took (`pod_relay::rank_path::PathNote`). pod-warp
//! reads the note from the stream that carries a session ([`note_of`],
//! `pod_warp::session::Note`), and the session keeps it
//! (`pod_warp::WarpNet::note`). So the note of a session is the note of
//! its own stream: not of another lane, of a renewal or of a stream that
//! lost a race.
//!
//! The cell of each session ([`Cell`], `ws_relay::sample`) keeps the
//! sample of its data path and its steps. The observation is passive: no
//! probe and no extra connection.

use std::any::Any;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context as TaskContext, Poll};

use pod_relay::rank_path::PathNote;

pub(crate) use super::sample::Cell;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use pod_core::BoxedIo;

/// A relay stream that holds the cell of its open.
struct Held {
    io: BoxedIo,
    _cell: Arc<Cell>,
}

impl AsyncRead for Held {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Held {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// The streams of [`hold`] that pod-warp did not read yet: the address of
/// each, and its cell while the stream lives.
static HELD: Mutex<Vec<(usize, Weak<Cell>)>> = Mutex::new(Vec::new());

fn held() -> MutexGuard<'static, Vec<(usize, Weak<Cell>)>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The address of the value of a stream: one live stream has it at a time.
fn address(io: &BoxedIo) -> usize {
    std::ptr::from_ref::<dyn pod_core::Io>(&**io).cast::<()>() as usize
}

/// The relay stream `io` of a dial of the relay leg, with the note of its
/// open: the stream that pod-warp gets, which [`note_of`] knows. With no
/// note, the stream as it is.
pub(crate) fn hold(io: BoxedIo, note: Option<PathNote>) -> BoxedIo {
    let Some(note) = note else {
        return io;
    };
    let cell = Arc::new(Cell::new(note));
    super::sample::register(&cell);
    let stream: BoxedIo = Box::new(Held {
        io,
        _cell: cell.clone(),
    });
    let mut all = held();
    all.retain(|(_, cell)| cell.strong_count() > 0);
    all.push((address(&stream), Arc::downgrade(&cell)));
    stream
}

/// The note of `io`, a stream of a dial (`pod_warp::session::Note`): the
/// cell of a stream of [`hold`] that lives, once; none for another stream.
pub(crate) fn note_of(io: &BoxedIo) -> Option<Arc<dyn Any + Send + Sync>> {
    let at = address(io);
    let mut all = held();
    let i = all
        .iter()
        .position(|(a, cell)| *a == at && cell.strong_count() > 0)?;
    let (_, cell) = all.swap_remove(i);
    cell.upgrade()
        .map(|cell| cell as Arc<dyn Any + Send + Sync>)
}

/// The cell of a session from its note (`pod_warp::WarpNet::note`).
pub(crate) fn cell_of(note: Option<&Arc<dyn Any + Send + Sync>>) -> Option<Arc<Cell>> {
    note?.clone().downcast::<Cell>().ok()
}

// The data paths are of Unix alone (`pod_relay::rank_path`).
#[cfg(all(test, unix))]
#[path = "observe_tests.rs"]
mod tests;

/// Off Unix an open gives no note, and a relay stream is as it is.
#[cfg(all(test, not(unix)))]
mod tests {
    use super::*;

    #[test]
    fn off_unix_a_stream_has_no_note() {
        let cache = pod_relay::cache::Cache::none();
        let note = PathNote::of_open(&cache, "a.relay.test", Some("0123456789abcdef"));
        assert!(note.is_none());
        let io: BoxedIo = Box::new(tokio::io::duplex(8).0);
        let held = hold(io, note);
        assert!(note_of(&held).is_none());
    }
}
