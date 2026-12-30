//! The one thread of `listen` that has the store and the counts. What answers the requests hands it
//! each delivery and each refusal over a channel, so nothing of either is shared.
//!
//! ```text
//! a delivery ─> waited too long? ─> read ─> intake::take ─> counted ─> whether it is kept
//! a refusal ──> counted, and said when it is the first of its reason
//! nothing to do ─> one step of the way out of an older ledger; when none is left, a look now and then
//! every sender is gone ─> what was handed over is finished ─> the counts
//! ```
//!
//! - The files are opened for each delivery. So a store that is put in the place of another while this
//!   runs is the one that is written to, and none is written to that was taken away.
//! - While the clock of this machine cannot be read, no delivery is kept: each is sent again.
//! - An older ledger that cannot be read, or that has lines or entries that are passed over, stops
//!   nothing. Each of these is said once, however often the ledger is read.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io::ErrorKind;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use tokenprobe_claude::event::{Decoded, decode};
use tokenprobe_claude::facts::Unused;
use tokenprobe_core::app::intake::{self, Taken, Told};
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::domain::call::Call;
use tokenprobe_core::domain::words::{CallId, Moment};
use tokenprobe_core::ports::{Aggregate, CallRepository, Clock, RepositoryFailed};
use tokenprobe_store::{Migration, Step, Store};

use super::{Refusal, say};
use crate::system::{LOCK_WAIT, SystemClock};

/// How long the files are left to others after a step. A process that waits for a lock asks again
/// within this time.
const PAUSE: Duration = Duration::from_millis(100);
/// How long after the last step it is looked whether an older program wrote more.
const LOOK: Duration = Duration::from_secs(10);

/// What is handed to the thread.
pub(super) enum Message {
    /// The body of a request that passed the guard.
    Delivery {
        body: Bytes,
        /// When it was handed over.
        since: Instant,
        /// Where to say whether it is kept.
        kept: Sender<bool>,
    },
    /// A request that was refused.
    Refused(Refusal),
}

/// What was received since the start.
#[derive(Default)]
pub(super) struct Tally {
    pub(super) calls: Taken,
    /// The tool calls that were not known to be of the call that asked for them.
    pub(super) tied: u64,
    pub(super) unreadable: u64,
    pub(super) without_id: u64,
    /// The tool results that did not say which call asked for their tool call.
    pub(super) untied: u64,
    pub(super) failed: u64,
    /// The values of the calls kept that could not be used.
    pub(super) unused: Unused,
    /// The requests refused, by reason.
    pub(super) refused: [u64; Refusal::ALL.len()],
}

/// Keeps what is handed over until no one can hand over more, and gives what was counted.
pub(super) fn run(store: Store, from: &Receiver<Message>) -> Tally {
    let mut keeper = Keeper::of(store, now);
    let mut next_step = Instant::now();
    loop {
        match from.recv_timeout(next_step.saturating_duration_since(Instant::now())) {
            Ok(Message::Delivery { body, since, kept }) => {
                let is_kept = keeper.take(&body, since);
                // The request can be gone; what was kept of it stays.
                let _ = kept.send(is_kept);
            }
            Ok(Message::Refused(why)) => keeper.refuse(why),
            Err(RecvTimeoutError::Timeout) => next_step = Instant::now() + keeper.step(),
            Err(RecvTimeoutError::Disconnected) => return keeper.tally,
        }
    }
}

/// The time now, or why it cannot be told.
type Now = fn() -> Result<Moment, &'static str>;

fn now() -> Result<Moment, &'static str> {
    Ok(SystemClock::started()?.now())
}

struct Keeper {
    store: Store,
    clock: Now,
    /// The way out of an older ledger, while there is more of it.
    migration: Option<Migration>,
    tally: Tally,
    /// What was said of an older ledger.
    said: BTreeSet<String>,
}

impl Keeper {
    /// One that has received nothing yet.
    fn of(store: Store, clock: Now) -> Keeper {
        Keeper {
            store,
            clock,
            migration: None,
            tally: Tally::default(),
            said: BTreeSet::new(),
        }
    }

    /// Counts a refused request, and says the reason when it first comes.
    fn refuse(&mut self, why: Refusal) {
        let count = &mut self.tally.refused[why as usize];
        *count += 1;
        if *count == 1 {
            say(&format!("a request was refused: {}", why.why()));
        }
    }

    /// Keeps what a delivery that came at `since` tells. Whether the store took it.
    fn take(&mut self, body: &[u8], since: Instant) -> bool {
        // Without the time, what cannot be read would be kept as received at a time that is not so.
        let at = match (self.clock)() {
            Ok(at) => at,
            Err(why) => return self.not_kept(why),
        };
        let Decoded {
            told,
            unused,
            without_id,
            untied,
        } = decode(body, at);
        for input in &told.unread {
            say(&format!("a record could not be read: {}", input.why));
        }
        self.tally.unreadable += told.unread.len() as u64;
        self.tally.without_id += without_id;
        self.tally.untied += untied;
        match self.keep(told, since) {
            Ok((came, tied)) => {
                let calls = &mut self.tally.calls;
                calls.new += came.new;
                calls.joined += came.joined;
                calls.same += came.same;
                calls.again += came.again;
                calls.differing += came.differing;
                self.tally.tied += tied;
                self.tally.unused.add(unused);
                true
            }
            Err(error) => self.not_kept(&error.to_string()),
        }
    }

    /// Says and counts a delivery that is not kept. The one who sent it is answered so, and sends it
    /// again.
    fn not_kept(&mut self, why: &str) -> bool {
        say(&format!("a delivery was not kept: {why}"));
        self.tally.failed += 1;
        false
    }

    /// What came of the calls, and how many tool calls are newly tied to theirs.
    fn keep(&self, told: Told, since: Instant) -> Result<(Taken, u64), Box<dyn Error>> {
        if told.is_empty() {
            return Ok((Taken::default(), 0));
        }
        // Else each one in line would wait for the lock in its turn, and the stop with them.
        if since.elapsed() >= LOCK_WAIT {
            return Err("it waited too long behind other deliveries".into());
        }
        let mut calls = self.store.calls();
        let tied = newly_tied(&told.calls, &calls).map_err(Stopped::from)?;
        let came = intake::take(told, &mut calls, &mut self.store.subagents())?;
        Ok((came, tied))
    }

    /// Goes on with the way out of an older ledger. How long to wait before the next step.
    fn step(&mut self) -> Duration {
        let store = &self.store;
        let migration = self.migration.get_or_insert_with(|| store.migration());
        match migration.step() {
            Ok(Step::More) => return PAUSE,
            Ok(Step::Done) => self.say_passed_over(),
            Err(failed) => self.say_once(format!(
                "not all of the older ledger is taken in: {}",
                failed.why
            )),
        }
        self.migration = None;
        LOOK
    }

    /// Says what was passed over of an older ledger.
    fn say_passed_over(&mut self) {
        let ledger = self.store.old();
        let looked_at = std::fs::metadata(ledger);
        let ledger = ledger.display().to_string();
        match looked_at {
            Ok(_) => {}
            Err(why) if why.kind() == ErrorKind::NotFound => return,
            Err(why) => self.say_once(format!("reading the ledger {ledger} failed: {why}")),
        }
        for of in [Aggregate::Subagent, Aggregate::Call] {
            let passed_over = match self.store.passed_over(of) {
                Ok(passed_over) => passed_over,
                Err(failed) => {
                    self.say_once(failed.why.to_string());
                    continue;
                }
            };
            for damaged in passed_over.damaged {
                self.say_once(format!(
                    "line {} of the ledger {ledger} cannot be read and is passed over: {}",
                    damaged.line, damaged.why
                ));
            }
            if passed_over.unknown > 0 {
                self.say_once(format!(
                    "the ledger {ledger} holds entries of a kind this tokenprobe does not know, \
                     and they are passed over"
                ));
            }
        }
    }

    fn say_once(&mut self, text: String) {
        if !self.said.contains(&text) {
            say(&text);
            self.said.insert(text);
        }
    }
}

/// How many of the tool calls these calls asked for are not held as theirs.
fn newly_tied(told: &[Call], held: &dyn CallRepository) -> Result<u64, RepositoryFailed> {
    let asking = told.iter().filter(|call| !call.tool_calls().is_empty());
    let ids: BTreeSet<CallId> = asking.clone().map(|call| call.id().clone()).collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let held = held.held(&ids)?;
    let held: BTreeMap<&CallId, &Call> = held.iter().map(|call| (call.id(), call)).collect();
    let is_new = |call: &Call, tool_call| {
        let held = held.get(call.id());
        !held.is_some_and(|held| held.tool_calls().contains_key(tool_call))
    };
    let new = asking.flat_map(|call| call.tool_calls().keys().map(move |id| (call, id)));
    Ok(new.filter(|(call, id)| is_new(call, id)).count() as u64)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A keeper of a store of this test, and the older ledger beside it, which is not there yet.
    fn keeper(test: &str) -> (Keeper, PathBuf) {
        let name = format!("tokenprobe_keeper_{test}_{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let ledger = directory.join("ledger.jsonl");
        (Keeper::of(Store::of(&ledger, LOCK_WAIT), now), ledger)
    }

    fn done(ledger: &std::path::Path) {
        let directory = ledger.parent().expect("a directory");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn what_is_passed_over_is_said_once_however_often_the_ledger_is_read() {
        let (mut keeper, ledger) = keeper("once");
        let newer = "{\"v\":1,\"entries\":[{\"later_kind\":{}}]}\n";
        std::fs::write(&ledger, newer).expect("written");
        while keeper.step() == PAUSE {}
        assert_eq!(keeper.said.len(), 1, "{:?}", keeper.said);
        // More of the same, and then another ledger in its place.
        for text in [newer.repeat(2), newer.to_string()] {
            std::fs::write(&ledger, text).expect("written");
            while keeper.step() == PAUSE {}
            assert_eq!(keeper.said.len(), 1, "{:?}", keeper.said);
        }
        std::fs::write(&ledger, "no entry\n").expect("written");
        while keeper.step() == PAUSE {}
        assert_eq!(keeper.said.len(), 2, "{:?}", keeper.said);
        done(&ledger);
    }

    #[test]
    fn a_delivery_that_waited_too_long_is_not_kept() {
        let (mut keeper, ledger) = keeper("late");
        let Some(since) = Instant::now().checked_sub(LOCK_WAIT) else {
            return;
        };
        assert!(!keeper.take(b"no json", since));
        assert_eq!(keeper.tally.failed, 1);
        assert!(!keeper.store.path().exists());
        assert!(keeper.take(b"no json", Instant::now()));
        assert_eq!((keeper.tally.failed, keeper.tally.unreadable), (1, 2));
        done(&ledger);
    }

    /// Nothing is kept as received at a time that is not so.
    #[test]
    fn a_delivery_is_not_kept_while_the_clock_cannot_be_read() {
        let (mut keeper, ledger) = keeper("clock");
        keeper.clock = || Err("the clock cannot be read");
        assert!(!keeper.take(b"no json", Instant::now()));
        assert_eq!((keeper.tally.failed, keeper.tally.unreadable), (1, 0));
        assert!(!keeper.store.path().exists());
        keeper.clock = now;
        assert!(keeper.take(b"no json", Instant::now()));
        assert_eq!((keeper.tally.failed, keeper.tally.unreadable), (1, 1));
        done(&ledger);
    }

    /// Only a ledger that is gone is passed over in silence.
    #[test]
    fn an_older_ledger_that_is_no_file_is_said() {
        let (mut keeper, ledger) = keeper("no_file");
        while keeper.step() == PAUSE {}
        assert!(keeper.said.is_empty(), "{:?}", keeper.said);
        std::fs::create_dir(&ledger).expect("a directory");
        while keeper.step() == PAUSE {}
        let said: Vec<&String> = keeper.said.iter().collect();
        assert_eq!(said.len(), 1, "{said:?}");
        let at = ledger.display().to_string();
        assert!(
            said[0].contains(&at) && said[0].contains("no file"),
            "{said:?}"
        );
        done(&ledger);
    }
}
