//! The events of a router ([`Events`]): one JSON line for each change of a way, a
//! network or the peer of a guest. `GET /route/events` of the control socket gives
//! them, and `podnet route --control unix:/PATH --events` prints them.
//!
//! * With no reader, an event costs the lock of a number.
//! * A reader gets the numbers in order, with no gap: `state` and `lost` have the
//!   number of the event before the next line.
//! * Nothing waits for a reader. A reader that is [`QUEUE`] lines behind loses the
//!   oldest ones and gets a line `lost` with their count.
//! * The first line is the event `state`: each guest and each network at that
//!   moment. The changes after it follow with no gap.

use std::os::fd::AsRawFd as _;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context as _, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixStream;
use tokio::sync::broadcast;

use super::control::{Answer, CONTROL_LIMIT};
use super::Router;

/// The version of the lines.
pub const SCHEMA: u64 = 1;
/// The lines that wait for one reader.
pub const QUEUE: usize = 256;
/// The most readers at one time.
pub const READERS: usize = 32;

/// How often the router looks whether a reader that sends no more is there.
const LOOK: Duration = Duration::from_secs(2);

/// The line of one event.
pub type Line = Arc<str>;

/// The events of one router.
pub struct Events {
    tx: broadcast::Sender<Line>,
    /// The number of the last event. An event goes out under this lock.
    seq: Mutex<u64>,
}

impl Default for Events {
    fn default() -> Events {
        Events {
            tx: broadcast::Sender::new(QUEUE),
            seq: Mutex::new(0),
        }
    }
}

/// True when the peer of the socket `fd` closed it for good.
fn hung_up(fd: std::os::fd::RawFd) -> bool {
    let mut poll = libc::pollfd {
        fd,
        events: 0,
        revents: 0,
    };
    // SAFETY: one valid entry; the caller holds the stream of `fd`.
    let n = unsafe { libc::poll(&mut poll, 1, 0) };
    n == 1 && poll.revents & (libc::POLLHUP | libc::POLLERR) != 0
}

fn line(event: &str, seq: u64, mut fields: Value) -> Line {
    let now = std::time::SystemTime::now();
    let since = now.duration_since(std::time::UNIX_EPOCH);
    fields["event"] = event.into();
    fields["schema"] = SCHEMA.into();
    fields["seq"] = seq.into();
    fields["time_ms"] = json!(since.map_or(0, |t| t.as_millis() as u64));
    format!("{fields}\n").into()
}

impl Events {
    /// Send `event` with the keys that `fields` gives. Only a reader makes them.
    pub fn send(&self, event: &str, fields: impl FnOnce() -> Value) {
        let mut seq = self.seq();
        *seq += 1;
        if self.tx.receiver_count() > 0 {
            let _ = self.tx.send(line(event, *seq, fields()));
        }
    }

    fn seq(&self) -> MutexGuard<'_, u64> {
        self.seq.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new reader, and its first line with the keys `state`.
    pub(super) fn reader(&self, state: Value) -> (Line, broadcast::Receiver<Line>) {
        let seq = self.seq();
        (line("state", *seq, state), self.tx.subscribe())
    }
}

impl Router {
    /// A reader of the events with its first line; an [`Answer`] when each place
    /// is taken.
    pub fn events(&self) -> Result<(Line, broadcast::Receiver<Line>), Answer> {
        let reader = self.board.reader();
        let reader = reader.ok_or_else(|| Answer::new(503, "the router stops".into()))?;
        // With this one: two that come at the same moment see each other.
        if self.live.guests.events.tx.receiver_count() > READERS {
            let text = format!("{READERS} readers of the events are there");
            return Err(Answer::new(503, text));
        }
        Ok(reader)
    }

    /// Give the events to `stream` until its peer goes or the router stops.
    pub(super) async fn stream_events(
        &self,
        stream: &mut UnixStream,
        (first, mut rx): (Line, broadcast::Receiver<Line>),
    ) {
        let fd = stream.as_raw_fd();
        let (mut read, mut write) = stream.split();
        let gone = async {
            let mut buf = [0u8; 64];
            while matches!(read.read(&mut buf).await, Ok(n) if n > 0) {}
            // The peer sends no more. It can still read.
            while !hung_up(fd) {
                tokio::time::sleep(LOOK).await;
            }
        };
        let work = async {
            let head = "HTTP/1.0 200 OK\r\ncontent-type: application/x-ndjson\r\n\r\n";
            write.write_all(head.as_bytes()).await?;
            write.write_all(first.as_bytes()).await?;
            let first: Value = serde_json::from_str(&first).unwrap_or_default();
            // Each event since the first line is one line of `rx`.
            let mut seq = first["seq"].as_u64().unwrap_or_default();
            loop {
                let line = match rx.recv().await {
                    Ok(line) => {
                        seq += 1;
                        line
                    }
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        seq += count;
                        line("lost", seq, json!({ "count": count }))
                    }
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                };
                write.write_all(line.as_bytes()).await?;
            }
        };
        let _: std::io::Result<()> = tokio::select! {
            done = work => done,
            () = gone => Ok(()),
            () = self.live.closing() => Ok(()),
        };
    }
}

/// Give each line of the events of the router of the control socket `path` to
/// `each`, until `each` says false. The end of the router is an error.
pub async fn follow(path: &std::path::Path, mut each: impl FnMut(&str) -> bool) -> Result<()> {
    let shown = format!("the control socket unix:{}", path.display());
    let mut stream = UnixStream::connect(path)
        .await
        .with_context(|| shown.clone())?;
    stream
        .write_all(b"GET /route/events HTTP/1.0\r\n\r\n")
        .await?;
    let mut lines = tokio::io::BufReader::new(stream);
    let mut head = Vec::new();
    let begin = async {
        loop {
            let mut line = String::new();
            let n = lines.read_line(&mut line).await?;
            if n == 0 || line.trim_end().is_empty() {
                return Ok::<_, std::io::Error>(());
            }
            head.push(line.trim_end().to_string());
        }
    };
    tokio::time::timeout(CONTROL_LIMIT, begin)
        .await
        .map_err(|_| anyhow::anyhow!("{shown} gave no answer"))??;
    let status = head.first().and_then(|line| line.split(' ').nth(1));
    let code: u16 = status.and_then(|code| code.parse().ok()).unwrap_or(502);
    let mut line = String::new();
    if code != 200 {
        let _ = lines.take(64 * 1024).read_to_string(&mut line).await;
        let said: Value = serde_json::from_str(&line).unwrap_or_default();
        let text = said["error"].as_str().unwrap_or("no events").to_string();
        return Err(Answer::new(code, text).into());
    }
    while lines.read_line(&mut line).await? > 0 {
        if !each(line.trim_end()) {
            return Ok(());
        }
        line.clear();
    }
    anyhow::bail!("{shown} closed: the router stopped")
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
