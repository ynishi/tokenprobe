//! The clock and the ids of this machine.

use std::time::{SystemTime, UNIX_EPOCH};

use tokenprobe_core::app::{Clock, Ids, Stopped};
use tokenprobe_core::domain::words::Moment;

/// How often a command is tried again when others write to the ledger at the same time: agents
/// that label, and the receiver of the events.
const TRIES: usize = 20;

/// Does a command, and does it again from what the others wrote when they wrote meanwhile.
pub fn tried<T>(mut command: impl FnMut() -> Result<T, Stopped>) -> Result<T, Stopped> {
    for _ in 1..TRIES {
        match command() {
            Err(Stopped::Moved) => {}
            done => return done,
        }
    }
    command()
}

/// The time a command was started at, read once before it runs, so that a clock that cannot be
/// read stops the command and never a write half way.
pub struct StartedAt(Moment);

impl StartedAt {
    /// Reads the clock; none when it stands before 1970 or past what a moment holds.
    pub fn read() -> Option<StartedAt> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        i64::try_from(since.as_nanos())
            .ok()
            .map(Moment)
            .map(StartedAt)
    }
}

impl Clock for StartedAt {
    fn now(&self) -> Moment {
        self.0
    }
}

/// UUIDs of version 7.
pub struct NewIds;

impl Ids for NewIds {
    fn next(&mut self) -> u128 {
        uuid::Uuid::now_v7().as_u128()
    }
}
