//! The thread of `listen` that takes what was received into the calls and the subagents. No delivery
//! waits for it.
//!
//! ```text
//! at the start, and GATHER after something was received ─> all that waits is taken in
//!                                                             └─ some is left ─> again after AGAIN
//! now and then ─> one step of the way out of an older ledger ─> what was taken in is removed
//! no one receives any more ─> what waits is taken in, for LOCK_WAIT at most ─> the counts
//! ```
//!
//! - What gathered is taken in at once, so many deliveries cost the calls few writes.
//! - Before each batch it is looked whether someone still receives. So the end is not kept waiting by
//!   much that gathered: LOCK_WAIT counts from when it is seen, also while something is taken in.
//! - What cannot be taken in stays in the event log, and is taken in later: by this thread, by a
//!   command that reads the calls, or after the next start. Why is said once.
//! - An older ledger that cannot be read, or that has lines or entries that are passed over, stops
//!   nothing. Each of these is said once, however often the ledger is read.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use tokenprobe_core::ports::Aggregate;
use tokenprobe_store::{Migration, Step, Store};

use super::say;
use crate::system::LOCK_WAIT;
use crate::taking::{TakenIn, Taking};

/// How long what is received is left to gather.
const GATHER: Duration = Duration::from_secs(3);
/// How long after some could not be taken in it is tried again.
const AGAIN: Duration = Duration::from_secs(5);
/// How long the databases are left to others after a step. A process that waits for a lock asks again
/// within this time.
const PAUSE: Duration = Duration::from_millis(100);
/// How long after the last step it is looked whether an older program wrote more.
const LOOK: Duration = Duration::from_secs(10);

/// Takes in until `received`, which tells of each delivery that was kept, has no sender any more.
pub(super) fn run(store: Store, received: &Receiver<()>) -> Taker {
    let mut taker = Taker::of(store);
    let mut coming = Coming::of(received, LOCK_WAIT);
    // What an earlier one left.
    let mut next_take = Some(Instant::now());
    let mut next_step = Instant::now();
    loop {
        let next = next_take.map_or(next_step, |take| take.min(next_step));
        match received.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(()) => next_take = Some(next_take.unwrap_or_else(|| Instant::now() + GATHER)),
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                if next_take.is_some_and(|take| take <= now) {
                    let again = taker.take(|| coming.until());
                    let gathered = std::mem::take(&mut coming.has_come).then_some(GATHER);
                    next_take = again.or(gathered).map(|after| Instant::now() + after);
                }
                if next_step <= now {
                    next_step = Instant::now() + taker.step();
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                // Also what was received while something was taken in, in the time that is left.
                taker.take(|| coming.until());
                return taker;
            }
        }
    }
}

/// What the channel tells while something is taken in.
struct Coming<'a> {
    received: &'a Receiver<()>,
    /// How long is still taken in when no one receives any more.
    wait: Duration,
    /// Whether something was received meanwhile.
    has_come: bool,
    /// When that time is over, once no one receives any more.
    until: Option<Instant>,
}

impl Coming<'_> {
    fn of(received: &Receiver<()>, wait: Duration) -> Coming<'_> {
        Coming {
            received,
            wait,
            has_come: false,
            until: None,
        }
    }

    /// Until when can be taken in, as it stands now; none while someone still receives.
    fn until(&mut self) -> Option<Instant> {
        while self.until.is_none() {
            match self.received.try_recv() {
                Ok(()) => self.has_come = true,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.until = Some(Instant::now() + self.wait),
            }
        }
        self.until
    }
}

pub(super) struct Taker {
    store: Store,
    /// What came of what was received.
    pub(super) taking: Taking,
    /// How the last time ended.
    pub(super) ended: TakenIn,
    /// Whether something was taken in since it was last looked what can be removed.
    can_forget: bool,
    /// The way out of an older ledger, while there is more of it.
    migration: Option<Migration>,
    /// What was said.
    said: BTreeSet<String>,
}

impl Taker {
    fn of(store: Store) -> Taker {
        Taker {
            store,
            taking: Taking::default(),
            ended: TakenIn::All,
            can_forget: false,
            migration: None,
            said: BTreeSet::new(),
        }
    }

    /// Takes in what waits. How long after it that is to be tried again, if some is left.
    fn take(&mut self, until: impl FnMut() -> Option<Instant>) -> Option<Duration> {
        self.ended = self.taking.take_in(&self.store, until);
        self.can_forget = true;
        // The number of those that wait is another each time, and no reason to say it again.
        let (reason, again) = match &self.ended {
            TakenIn::All => return None,
            TakenIn::Unknown { .. } => ("not known".to_string(), None),
            TakenIn::Left { why, .. } => (why.clone(), Some(AGAIN)),
        };
        if let Some(text) = self.ended.said() {
            self.say_once_of(reason, &text);
        }
        again
    }

    /// Goes on with the way out of an older ledger, and removes what was taken in when there is no
    /// more of it. How long to wait before the next step.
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
        if self.can_forget {
            self.forget();
        }
        LOOK
    }

    /// Removes events that were taken in.
    fn forget(&mut self) {
        let mut received = self.store.received();
        let forgot = received.forget();
        received.close();
        match forgot {
            Ok(more) => self.can_forget = more,
            Err(failed) => self.say_once(format!(
                "the events that were taken in are not removed: {failed}"
            )),
        }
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
        self.say_once_of(text.clone(), &text);
    }

    /// Says it when nothing was said for this reason yet.
    fn say_once_of(&mut self, reason: String, text: &str) {
        if self.said.insert(reason) {
            say(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;

    use tokenprobe_core::app::intake::Told;
    use tokenprobe_core::domain::call::Call;
    use tokenprobe_core::domain::words::{CallId, ToolCallId};

    use super::*;

    /// A taker of a store of this test, and the older ledger beside it, which is not there yet.
    fn taker(test: &str) -> (Taker, PathBuf) {
        let name = format!("tokenprobe_taker_{test}_{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let ledger = directory.join("ledger.jsonl");
        (Taker::of(Store::of(&ledger, LOCK_WAIT)), ledger)
    }

    fn done(ledger: &std::path::Path) {
        let directory = ledger.parent().expect("a directory");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn what_is_passed_over_is_said_once_however_often_the_ledger_is_read() {
        let (mut taker, ledger) = taker("once");
        let newer = "{\"v\":1,\"entries\":[{\"later_kind\":{}}]}\n";
        std::fs::write(&ledger, newer).expect("written");
        while taker.step() == PAUSE {}
        assert_eq!(taker.said.len(), 1, "{:?}", taker.said);
        // More of the same, and then another ledger in its place.
        for text in [newer.repeat(2), newer.to_string()] {
            std::fs::write(&ledger, text).expect("written");
            while taker.step() == PAUSE {}
            assert_eq!(taker.said.len(), 1, "{:?}", taker.said);
        }
        std::fs::write(&ledger, "no entry\n").expect("written");
        while taker.step() == PAUSE {}
        assert_eq!(taker.said.len(), 2, "{:?}", taker.said);
        done(&ledger);
    }

    /// Only a ledger that is gone is passed over in silence.
    #[test]
    fn an_older_ledger_that_is_no_file_is_said() {
        let (mut taker, ledger) = taker("no_file");
        while taker.step() == PAUSE {}
        assert!(taker.said.is_empty(), "{:?}", taker.said);
        std::fs::create_dir(&ledger).expect("a directory");
        while taker.step() == PAUSE {}
        let said: Vec<&String> = taker.said.iter().collect();
        assert_eq!(said.len(), 1, "{said:?}");
        let at = ledger.display().to_string();
        assert!(
            said[0].contains(&at) && said[0].contains("no file"),
            "{said:?}"
        );
        done(&ledger);
    }

    #[test]
    fn one_with_nothing_to_do_makes_nothing() {
        let (mut taker, ledger) = taker("idle");
        assert_eq!(taker.take(|| None), None);
        assert_eq!(taker.step(), LOOK);
        assert!(!taker.store.path().exists());
        done(&ledger);
    }

    /// The end comes after the first batch, and no time is given after it.
    #[test]
    fn an_end_that_comes_while_much_is_taken_in_does_not_wait_for_all_of_it() {
        const DELIVERIES: u64 = 250;
        let (mut taker, ledger) = taker("end");
        let mut call = Call::named(CallId::new("c").expect("an id"));
        call.asked_for(ToolCallId::new("t").expect("an id"));
        let told = Told {
            calls: vec![call],
            ..Told::default()
        };
        let mut events = taker.store.received();
        for _ in 0..DELIVERIES {
            events.append(&told).expect("kept");
        }
        events.close();

        let (to, received) = mpsc::channel();
        to.send(()).expect("sent");
        let mut to = Some(to);
        let mut coming = Coming::of(&received, Duration::ZERO);
        let mut batches = 0;
        taker.take(|| {
            if batches == 1 {
                drop(to.take());
            }
            batches += 1;
            coming.until()
        });
        assert!(coming.has_come);
        assert_eq!(batches, 2);
        let left = taker.ended.waiting().expect("a number");
        assert!(0 < left && left < DELIVERIES, "{left}");

        // The rest is there for the next one.
        assert_eq!(taker.take(|| None), None);
        assert_eq!(taker.ended.waiting(), Some(0));
        done(&ledger);
    }
}
