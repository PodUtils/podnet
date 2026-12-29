//! The far side of a flow whose client is gone. It got each byte of the
//! client from the copy, but a slow reader can leave some of them in the
//! buffers of this side. A close at that time can lose them:
//!
//! * A TCP socket: the kernel sends the bytes after the close, but it resets
//!   the connection when the far side sends data, and it gives up after some
//!   minutes with a full window.
//! * A stream of `pod-netstack`: the stack resets it after 60 s with no
//!   progress.
//! * A unix socket: the bytes are at the far side already.
//!
//! So the door keeps the far side open and drops what it sends, and so does a
//! router for a flow of a guest that is gone. This does not
//! take a place of a client. It ends when the far side ends, and after
//! [`LIMIT`] at the latest: a far side can hold its end open for ever, and a
//! stream does not say whether its bytes arrived. The close then starts, with
//! the limits above.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::Semaphore;

/// The longest time that a far side stays open after its client is gone.
pub const LIMIT: Duration = crate::flows::PEER_GONE;
/// The far sides of one door or one guest with no client at one time. One more
/// is closed at once.
pub const MOST: usize = 256;
/// The bytes that a far side can send to a client that is gone: an answer,
/// not a stream with no end.
pub const ANSWER_MOST: usize = 1024 * 1024;

/// Keep `upstream` open for its last bytes.
pub fn keep<S>(places: &Arc<Semaphore>, mut upstream: S)
where
    S: AsyncRead + Unpin + Send + 'static,
{
    let Ok(place) = places.clone().try_acquire_owned() else {
        return;
    };
    tokio::spawn(async move {
        let _ = tokio::time::timeout(LIMIT, answer(&mut upstream)).await;
        drop(upstream);
        drop(place);
    });
}

/// The same for the far side of a broken flow, a [`crate::flows::Held`] whose end is a
/// reset: it gets each byte, and then the reset. With no place it gets the reset
/// at once: it can lose bytes, and it sees that.
pub fn reset<S>(places: &Arc<Semaphore>, far: S)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let Ok(place) = places.clone().try_acquire_owned() else {
        return;
    };
    tokio::spawn(async move {
        let (mut read, mut write) = tokio::io::split(far);
        let answers = async {
            // A far side that ended its own side still waits for the bytes.
            if answer(&mut read).await {
                std::future::pending::<()>().await;
            }
        };
        let _ = tokio::time::timeout(LIMIT, async {
            tokio::select! {
                _ = write.shutdown() => {}
                () = answers => {}
            }
        })
        .await;
        drop((read, write));
        drop(place);
    });
}

/// Read and drop what `far` sends, [`ANSWER_MOST`] at most. True: it ended its
/// side.
async fn answer<S: AsyncRead + Unpin>(far: &mut S) -> bool {
    let mut buf = vec![0u8; 4096];
    let mut left = ANSWER_MOST;
    loop {
        match far.read(&mut buf).await {
            Ok(0) => return true,
            Ok(n) if n < left => left -= n,
            Ok(_) | Err(_) => return false,
        }
    }
}
