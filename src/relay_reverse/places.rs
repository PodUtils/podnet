//! The places of a node: how many sessions of the resumable layer it keeps,
//! and how long it keeps one that has no leg. A session whose operator went
//! with no word (SIGKILL, a host that is gone) holds its place for that time.

use std::time::Duration;

use pod_session::deadline::LONGEST;
use pod_session::replay::DEFAULT_CAPACITY;
use pod_session::resume::RESUME_DEADLINE;
use pod_session::Settings;

/// The most sessions that [`Places::sessions`] can name: 4 GiB of replay
/// memory, when each buffer is full.
pub const MOST_SESSIONS: usize = 1024;
/// The longest [`Places::keep`]: the life of a pair that nobody renews.
pub const LONGEST_KEEP: Duration = LONGEST;

/// The places of a node (`relay node --sessions` and `--keep`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Places {
    /// The most sessions at one time, with a leg or waiting for one. Each
    /// counts with its whole replay buffer (4 MiB). A buffer takes memory only
    /// for the bytes that the operator did not acknowledge.
    pub sessions: usize,
    /// How long a session with no leg waits for its operator. The operator
    /// learns it from the node, and tries for the same time.
    pub keep: Duration,
}

impl Default for Places {
    /// A place for each of the 64 sessions that a relay lets a node carry, and
    /// 10 minutes.
    fn default() -> Self {
        Places {
            sessions: 64,
            keep: RESUME_DEADLINE,
        }
    }
}

impl Places {
    /// The most replay memory of the node.
    pub(super) fn budget(&self) -> usize {
        self.sessions.saturating_mul(DEFAULT_CAPACITY)
    }

    /// The settings of the far end of the layer on the node.
    pub(super) fn settings(&self) -> Settings {
        Settings {
            resume_deadline: self.keep,
            ..Settings::default()
        }
        .on_the_pair()
    }
}
