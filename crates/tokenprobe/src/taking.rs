//! Taking what `listen` received into the calls and the subagents. There is this one way, for
//! `listen` itself and for each command that reads them.
//!
//! ```text
//! events after the checkpoint ─ some at once ─> what they tell ─> intake::take ─> the checkpoint
//!        └─ up to the last one there was at the start                  │
//!                                                                      └─ cannot be kept: they wait
//! ```
//!
//! - The calls and the subagents are connected to for each batch and let go after it. So a store put
//!   in the place of another is the one that is written to, also when it is one database of it alone.
//! - The checkpoint is moved after what the events tell is kept. When the process ends in between,
//!   the same is taken in again, and changes nothing: what is told is a set (ADR-172).
//! - An event with something this program does not know stops none that come after it. What is known
//!   of it is taken in, and the checkpoint stays before it.
//! - That something cannot be taken in now is no reason for a command to stop: it says so, and goes
//!   on with what is held. `label` takes in only when a call it is to name was told of by nothing
//!   yet, and says nothing of what is left.
//! - Whether there is still time is asked before each batch, so one who takes in much can be told to
//!   stop meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io::{self, Write};
use std::time::Instant;

use crate::store::{Position, Received, Store, Waiting};
use tokenprobe_core::app::intake::{self, Taken};
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::domain::call::Call;
use tokenprobe_core::domain::words::{CallId, ToolCallId};
use tokenprobe_core::ports::{CallRepository, RepositoryFailed};

/// How taking in ended.
#[derive(Debug, Default)]
pub enum TakenIn {
    /// Everything that was received is in.
    #[default]
    All,
    /// All but what this program does not know.
    Unknown {
        /// The deliveries that hold some of it.
        deliveries: u64,
    },
    /// Some could not be taken in now, and wait.
    Left {
        /// How many deliveries, where that can be told; those with something not known among them.
        deliveries: Option<u64>,
        /// Why they were not.
        why: String,
    },
}

impl TakenIn {
    /// What is to be said of it, if anything.
    pub fn said(&self) -> Option<String> {
        match self {
            TakenIn::All => None,
            TakenIn::Unknown { deliveries } => Some(format!(
                "deliveries of events with something in them that a newer tokenprobe wrote and this \
                 one cannot take in: {deliveries}. They are kept for one that can; \
                 `cargo install --locked tokenprobe` installs the latest"
            )),
            TakenIn::Left { deliveries, why } => {
                let count = deliveries.map_or("not known".to_string(), |count| count.to_string());
                Some(format!(
                    "deliveries of events that were received and are not taken in yet: {count}. \
                     They wait: {why}"
                ))
            }
        }
    }

    /// The number of the deliveries that wait; none where it cannot be told.
    pub fn waiting(&self) -> Option<u64> {
        match self {
            TakenIn::All => Some(0),
            TakenIn::Unknown { deliveries } => Some(*deliveries),
            TakenIn::Left { deliveries, .. } => *deliveries,
        }
    }
}

/// How far one that takes in again and again got.
#[derive(Clone, Copy, Debug)]
struct Seen {
    waiting: Waiting,
    at: Position,
    /// The deliveries up to there with something that is not known.
    unknown: u64,
}

/// One that takes in, and what came of it so far.
#[derive(Debug, Default)]
pub struct Taking {
    seen: Option<Seen>,
    /// What came of the calls. What another process took in is not among them.
    pub calls: Taken,
    /// The tool calls that were not known to be of the call that asked for them.
    pub tied: u64,
}

impl Taking {
    /// Takes in what was received up to now. `until` is asked before each batch, and none is begun
    /// after the time it gives.
    pub fn take_in(&mut self, store: &Store, until: impl FnMut() -> Option<Instant>) -> TakenIn {
        let mut received = store.received();
        let ended = self.take_out_of(&mut received, store, until);
        received.close();
        ended
    }

    fn take_out_of(
        &mut self,
        received: &mut Received,
        store: &Store,
        mut until: impl FnMut() -> Option<Instant>,
    ) -> TakenIn {
        let waiting = match received.waiting() {
            Ok(Some(waiting)) => waiting,
            Ok(None) => {
                self.seen = None;
                return TakenIn::All;
            }
            Err(failed) => {
                return TakenIn::Left {
                    deliveries: None,
                    why: failed.to_string(),
                };
            }
        };
        let before = self.seen.filter(|seen| waiting.follows(&seen.waiting));
        let mut seen = Seen {
            waiting,
            at: before.map_or(waiting.checkpoint, |seen| seen.at),
            unknown: before.map_or(0, |seen| seen.unknown),
        };
        let mut stopped = None;
        while seen.at < waiting.last {
            if until().is_some_and(|until| Instant::now() >= until) {
                stopped = Some("there was no time left".to_string());
                break;
            }
            if let Err(why) = self.batch(store, received, &mut seen) {
                stopped = Some(why.to_string());
                break;
            }
        }
        self.seen = Some(seen);
        match stopped {
            Some(why) => TakenIn::Left {
                deliveries: Some(waiting.last.since(seen.at) + seen.unknown),
                why,
            },
            None if seen.unknown > 0 => TakenIn::Unknown {
                deliveries: seen.unknown,
            },
            None => TakenIn::All,
        }
    }

    /// Takes in the next events, and says how far that is.
    fn batch(
        &mut self,
        store: &Store,
        received: &mut Received,
        seen: &mut Seen,
    ) -> Result<(), Box<dyn Error>> {
        let Some(batch) = received.after(seen.at)? else {
            // Another process took the rest in and removed it.
            seen.at = seen.waiting.last;
            return Ok(());
        };
        if !batch.told.is_empty() {
            let mut calls = store.calls();
            let tied = newly_tied(&batch.told.calls, &calls).map_err(Stopped::from)?;
            let came = intake::take(batch.told, &mut calls, &mut store.subagents())?;
            self.count(came);
            self.tied += tied;
        }
        if seen.unknown == 0 && batch.known_to > seen.waiting.checkpoint {
            received.took(batch.known_to)?;
            seen.waiting.checkpoint = batch.known_to;
        }
        seen.at = batch.last;
        seen.unknown += batch.unknown;
        Ok(())
    }

    fn count(&mut self, came: Taken) {
        let Taken {
            new,
            joined,
            again,
            same,
            differing,
        } = came;
        self.calls.new += new;
        self.calls.joined += joined;
        self.calls.again += again;
        self.calls.same += same;
        self.calls.differing += differing;
    }
}

/// Takes in what was received, for a command that is about to read it, and says on standard error
/// what could not be.
pub fn before_reading(store: &Store) {
    if let Some(said) = Taking::default().take_in(store, || None).said() {
        // That no one reads it is no reason to stop.
        let _ = writeln!(io::stderr(), "tokenprobe: {said}");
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
    // Two deliveries of one batch can tell of the same.
    let told: BTreeSet<(&CallId, &ToolCallId)> = asking
        .flat_map(|call| call.tool_calls().keys().map(move |id| (call.id(), id)))
        .collect();
    let is_held = |call: &CallId, tool_call: &ToolCallId| {
        let held = held.get(call);
        held.is_some_and(|held| held.tool_calls().contains_key(tool_call))
    };
    let new = told.iter().filter(|(call, id)| !is_held(call, id));
    Ok(new.count() as u64)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use crate::adapters::decode_logs;
    use rusqlite::Connection;
    use tokenprobe_core::app::intake::Told;
    use tokenprobe_core::domain::words::Moment;
    use tokenprobe_core::ports::SubagentRepository;

    use super::*;

    /// A store of this test, where nothing is yet.
    fn store(test: &str) -> Store {
        let name = format!("tokenprobe_taking_{test}_{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&directory);
        Store::of(&directory.join("ledger.jsonl"), Duration::from_secs(1))
    }

    fn done(store: &Store) {
        if let Some(directory) = store.path().parent() {
            let _ = std::fs::remove_dir_all(directory);
        }
    }

    fn database(store: &Store, name: &str) -> PathBuf {
        store.path().join(name)
    }

    fn connected(path: &Path) -> Connection {
        Connection::open(path).unwrap()
    }

    /// What a delivery tells, with `call` in the names of its calls.
    fn told(call: &str) -> Told {
        let events = include_str!("../tests/fixtures/claude_code_events/two_prompts_events.json");
        let events = events.replace("req_", &format!("req_{call}_"));
        let mut told = Told::default();
        for (_, part) in decode_logs(events.as_bytes(), Moment::at(7)) {
            told.join(part.told);
        }
        told
    }

    fn receive(store: &Store, call: &str) {
        let mut received = store.received();
        received.append(&told(call)).unwrap();
        received.close();
    }

    /// Everything that is held of the calls and the subagents.
    fn held(store: &Store) -> String {
        let calls = store.calls();
        let sessions = calls.sessions().unwrap();
        let subagents = store.subagents().of_sessions(&sessions).unwrap();
        let of_calls = (
            calls.of_sessions(&sessions).unwrap(),
            calls.unasked().unwrap(),
            calls.unread().unwrap(),
        );
        format!("{of_calls:#?}\n{subagents:#?}")
    }

    #[test]
    fn what_was_received_is_held_as_if_it_had_been_taken_in_at_once() {
        let (received, direct) = (store("received"), store("direct"));
        let mut taking = Taking::default();
        assert!(matches!(taking.take_in(&received, || None), TakenIn::All));
        assert!(!received.path().exists());
        for call in ["a", "b"] {
            receive(&received, call);
            let (mut calls, mut subagents) = (direct.calls(), direct.subagents());
            intake::take(told(call), &mut calls, &mut subagents).unwrap();
        }
        assert!(matches!(taking.take_in(&received, || None), TakenIn::All));
        assert_eq!(held(&received), held(&direct));
        assert_eq!(taking.calls.new, 10);
        done(&received);
        done(&direct);
    }

    #[test]
    fn what_cannot_be_taken_in_waits_and_is_taken_in_later() {
        let store = store("locked");
        receive(&store, "a");
        let mut taking = Taking::default();
        assert!(matches!(taking.take_in(&store, || None), TakenIn::All));
        let before = held(&store);

        let other = connected(&database(&store, "call.db"));
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        receive(&store, "b");
        let left = taking.take_in(&store, || None);
        assert_eq!(left.waiting(), Some(1), "{left:?}");
        assert!(left.said().unwrap().contains("call.db is locked"));
        assert_eq!(held(&store), before);

        other.execute_batch("ROLLBACK").unwrap();
        assert!(matches!(taking.take_in(&store, || None), TakenIn::All));
        assert_eq!(taking.calls.new, 10);
        done(&store);
    }

    #[test]
    fn what_was_taken_in_before_the_checkpoint_was_moved_changes_nothing_again() {
        let store = store("again");
        receive(&store, "a");
        assert!(matches!(
            Taking::default().take_in(&store, || None),
            TakenIn::All
        ));
        let before = held(&store);
        let events = connected(&database(&store, "events.db"));
        let back = "UPDATE checkpoints SET position = 0";
        assert_eq!(events.execute(back, []).unwrap(), 1);
        drop(events);

        let mut taking = Taking::default();
        assert!(matches!(taking.take_in(&store, || None), TakenIn::All));
        assert_eq!((taking.calls.new, taking.calls.same), (0, 5));
        assert_eq!(held(&store), before);
        done(&store);
    }

    #[test]
    fn what_is_not_known_stays_and_is_gone_past_once() {
        let store = store("not_known");
        receive(&store, "a");
        let events = connected(&database(&store, "events.db"));
        events
            .execute_batch(
                "INSERT INTO events (stream, seq, epoch_ms, kind, schema_version, meta, data)
                 SELECT stream, next_seq, 0, 'later', 1, '{}', '{}' FROM stream_seq;
                 UPDATE stream_seq SET next_seq = next_seq + 1;",
            )
            .unwrap();
        receive(&store, "b");
        let mut taking = Taking::default();
        for _ in 0..2 {
            let ended = taking.take_in(&store, || None);
            assert!(
                matches!(ended, TakenIn::Unknown { deliveries: 1 }),
                "{ended:?}"
            );
            // What comes after it is not taken in a second time.
            assert_eq!((taking.calls.new, taking.calls.same), (10, 0));
        }
        let checkpoint = "SELECT position FROM checkpoints";
        let checkpoint: i64 = events.query_row(checkpoint, [], |row| row.get(0)).unwrap();
        assert_eq!(checkpoint, 1);
        done(&store);
    }

    /// The connections are let go after each batch, so what one left beside the database is not
    /// taken for a part of the other.
    #[test]
    fn a_database_put_in_the_place_of_another_is_the_one_that_is_taken_into() {
        let (store, other) = (store("replaced"), store("replacing"));
        receive(&store, "a");
        receive(&other, "b");
        let mut taking = Taking::default();
        for store in [&store, &other] {
            assert!(matches!(taking.take_in(store, || None), TakenIn::All));
        }
        let name = "call.db";
        std::fs::rename(database(&other, name), database(&store, name)).unwrap();
        receive(&store, "c");
        assert!(matches!(taking.take_in(&store, || None), TakenIn::All));
        let held = held(&store);
        assert!(!held.contains("req_a_"), "{held}");
        assert!(held.contains("req_b_") && held.contains("req_c_"), "{held}");
        done(&store);
        done(&other);
    }
}
