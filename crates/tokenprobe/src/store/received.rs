//! What `listen` received and is not yet taken into the calls and the subagents: an event log
//! (`eventsdb`), the database `events.db`.
//!
//! ```text
//! append   Told ─> its facts ─> one event ─> kept: the delivery can be answered
//! after    events, a bounded number ─> their facts ─> a database in memory ─> Told
//! took     how far they were taken in ─> the checkpoint
//! forget   the events before the checkpoint ─> removed, a bounded number, once there are enough
//! ```
//!
//! It holds no aggregate. Each delivery is one event of the kind `told`, and its facts are those the
//! databases of the calls and the subagents would hold of it ([`crate::store::fact`]): nothing of the
//! delivery is in it that they do not keep.
//!
//! - The connection of the one that appends stays open, and a delivery waits for no lock of the calls.
//!   Before each append it is looked whether the database at the path is still the one that is open:
//!   a store put in the place of another is the one that is written to.
//! - An event is kept when the process ends in any way. When the machine loses its power, the last
//!   few can be lost: the event log does not wait for the disk to have each.
//! - `events.db` is made by an append alone. Whoever else finds none has nothing to take in.
//! - What an event holds that this program does not know (another kind, table, column or word) is not
//!   taken in and counted. The checkpoint stays before the first such event, so none of it is removed
//!   before a program that knows it took it in. A word of by what an id is known is the exception in
//!   one thing: it is taken in, as an estimate, and counted as the others are.
//! - The form of `events.db` is the one the event log gives a new database, and it stays that one for
//!   as long as the name stays: an older program refuses a later form. A test holds it to its number.
//! - A connection is closed by [`Received::close`], and by an append that finds another database in
//!   its place or fails for another reason than a lock. Nothing is lost with one that is only dropped: see there.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eventsdb::sqlite::{Guard, OpenOptions, Plan, SqliteEventLog};
use eventsdb::{EventLog, EventStore, Filter, Recorded};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::words::SessionId;
use tokio::runtime::{Builder, Runtime};

use crate::store::db::{self, Kind};
use crate::store::fact::{Fact, Of};
use crate::store::failed::{Fault, Loss, StoreFailed};
use crate::store::value::word;
use crate::store::{CALL, SUBAGENT, call, subagent};

/// The database, in the directory of the store.
pub(crate) const FILE: &str = "events.db";
/// The one stream of it.
const STREAM: &str = "listen";
/// Who takes the events in, as the checkpoint names it.
const CONSUMER: &str = "ledger";

/// How many events are read at once.
const AT_ONCE: usize = 100;
/// How many events that were taken in are let gather before some are removed: each removal leaves a
/// record of itself behind.
const ENOUGH: u64 = 1000;
/// The most events that are removed at once. An append waits meanwhile.
const MOST: u64 = 2000;

/// How often an append can wait for a lock while the event log sets a connection up. It tries that
/// again until one wait is over, and the last try can still wait twice: to write how the database is
/// vacuumed, and to read it before it has a write-ahead log.
const SETTING_UP: u32 = 3;
/// How often it can wait while the form is looked at: the event log takes the lock for each step of
/// it, also for one that was done before.
const STEPS: u32 = 5;
/// How often the event log tries the append itself.
const TRIES: u32 = 5;
/// How often an append can wait for a lock, one that has to connect first.
const WAITS: u32 = SETTING_UP + STEPS + TRIES;
/// How long the event log pauses between its tries of an append, all together.
const PAUSES: Duration = Duration::from_millis(150);

const LOSS: Loss = Loss {
    holds: "what events told `listen` and is not taken into the calls and the subagents yet",
    back: "with it the two beside it whose names go on with `-wal` and `-shm`. What session \
           records tell of it comes with an `import`; a purpose and a reported cost, which events \
           alone tell, do not come again",
};

/// Where an event is in the order they were received in. Zero is before the first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position(u64);

impl Position {
    /// How many events there are after another position, up to this one.
    pub fn since(self, other: Position) -> u64 {
        self.0.saturating_sub(other.0)
    }
}

/// Which database is at a path: another one that takes its place has another identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity(u64, u64);

/// The database at a path; none when there is none.
fn identity(path: &Path) -> Result<Option<Identity>, StoreFailed> {
    match std::fs::metadata(path) {
        #[cfg(unix)]
        Ok(found) => {
            use std::os::unix::fs::MetadataExt;
            Ok(Some(Identity(found.dev(), found.ino())))
        }
        // One that is open cannot be put away there.
        #[cfg(not(unix))]
        Ok(_) => Ok(Some(Identity(0, 0))),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StoreFailed::Io {
            doing: "reading",
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// What waits to be taken in, as it stood when it was asked for.
#[derive(Clone, Copy, Debug)]
pub struct Waiting {
    of: Identity,
    /// Up to where all was taken in, whoever did it.
    pub checkpoint: Position,
    /// The last event there was.
    pub last: Position,
}

impl Waiting {
    /// Whether one who read on from `before` can go on from where it is: it is the same database, and
    /// nobody else moved its checkpoint.
    pub fn follows(&self, before: &Waiting) -> bool {
        self.of == before.of && self.checkpoint == before.checkpoint && self.last >= before.last
    }
}

/// Some events, one after the other.
#[derive(Debug, Default)]
pub struct Batch {
    /// What they tell, as far as this program knows it.
    pub told: Told,
    /// The last of them.
    pub last: Position,
    /// The last one before the first that holds something this program does not know.
    pub known_to: Position,
    /// How many of them hold something this program does not know.
    pub unknown: u64,
}

/// An event as the log holds it: the one form it is written in and read by. What waits in a log was
/// written in it, so it stays as it is.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
enum Event {
    /// What one delivery told.
    #[serde(rename = "told")]
    Told(Delivery),
}

#[derive(Serialize, Deserialize)]
struct Delivery {
    /// Its facts, each a [`Fact`] as JSON. They are read one by one, so that one this program does
    /// not know costs none of the others.
    facts: Vec<Value>,
    /// What this program does not know beside them; it writes none.
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

impl Event {
    fn told(facts: Vec<Value>) -> Event {
        Event::Told(Delivery {
            facts,
            unknown: Map::new(),
        })
    }

    /// Its members, as the event log takes them.
    fn written(&self) -> Result<Map<String, Value>, Fault> {
        Ok(serde_json::from_value(serde_json::to_value(self)?)?)
    }
}

/// The events of one ledger. It is to be closed when it is not used any more ([`Received::close`]).
pub struct Received {
    path: PathBuf,
    wait: Duration,
    open: Option<Open>,
}

impl Received {
    /// Those in the store of this directory. An append waits no longer than `wait` for its lock.
    pub(crate) fn of(store: &Path, wait: Duration) -> Received {
        Received {
            path: store.join(FILE),
            wait,
            open: None,
        }
    }

    /// Keeps what a delivery tells. One that tells nothing leaves no event. While another process
    /// has the lock it is tried again, for as long as there is time for one more try.
    pub fn append(&mut self, told: &Told) -> Result<(), StoreFailed> {
        let facts = facts_of(told).map_err(|fault| self.fault(fault))?;
        if facts.is_empty() {
            return Ok(());
        }
        let event = Event::told(facts).written();
        let event = event.map_err(|fault| self.fault(fault))?;
        let since = Instant::now();
        loop {
            match self.try_to_append(event.clone()) {
                Err(StoreFailed::Locked(_))
                    if since.elapsed() + self.longest_try() <= self.wait => {}
                done => return done,
            }
        }
    }

    /// How long a lock is waited for at once.
    fn at_once(&self) -> Duration {
        self.wait.saturating_sub(PAUSES) / WAITS
    }

    /// The longest the next try of an append can take: more when it has to connect first.
    fn longest_try(&self) -> Duration {
        let waits = if self.open.is_some() { TRIES } else { WAITS };
        self.at_once() * waits + PAUSES
    }

    fn try_to_append(&mut self, event: Map<String, Value>) -> Result<(), StoreFailed> {
        if self.is_replaced()? {
            self.let_go();
        }
        let open = match self.open.take() {
            Some(open) => open,
            None => {
                db::make(&self.path)?;
                self.connect()?
            }
        };
        let mut stream = open.log.stream_handle(STREAM);
        match open.run(stream.append(event)) {
            Ok(_) => {
                self.open = Some(open);
                Ok(())
            }
            // The connection is as good as before.
            Err(locked @ StoreFailed::Locked(_)) => {
                self.open = Some(open);
                Err(locked)
            }
            Err(failed) => {
                // One that failed otherwise is not used again.
                open.close();
                Err(failed)
            }
        }
    }

    /// Closes the connection, and waits until it is closed.
    ///
    /// One that is dropped without this closes by itself a moment later, at a time nobody can tell:
    /// until then the database is still in use, and when the process ends first, what is in the
    /// write-ahead log stays there. The next one to connect reads it, so no event is lost by it.
    pub fn close(mut self) {
        self.let_go();
    }

    fn let_go(&mut self) {
        if let Some(open) = self.open.take() {
            open.close();
        }
    }

    /// What there is to take in; none when nothing was ever received here.
    pub fn waiting(&mut self) -> Result<Option<Waiting>, StoreFailed> {
        let Some(open) = self.there()? else {
            return Ok(None);
        };
        let last = Position(open.run(open.log.head_position())?.get());
        let checkpoint = Position(open.run(open.log.checkpoint_load(CONSUMER))?.get());
        if checkpoint == Position::default() && last > checkpoint {
            // The event log removes nothing that one who left a checkpoint did not get to.
            open.run(
                open.log
                    .checkpoint_save(CONSUMER, eventsdb::Position::BEGINNING),
            )?;
        }
        Ok(Some(Waiting {
            of: open.is,
            checkpoint,
            last,
        }))
    }

    /// Some of the events after a position; none when there are no more.
    pub fn after(&mut self, at: Position) -> Result<Option<Batch>, StoreFailed> {
        let Some(open) = self.there()? else {
            return Ok(None);
        };
        let from = eventsdb::Position::new(at.0);
        let events = open.run(open.log.read_all(from, &Filter::all(), AT_ONCE))?;
        if events.is_empty() {
            return Ok(None);
        }
        let batch = batch_of(at, events).map_err(|fault| self.fault(fault))?;
        Ok(Some(batch))
    }

    /// Says that every event up to a position was taken in.
    pub fn took(&mut self, to: Position) -> Result<(), StoreFailed> {
        if let Some(open) = self.there()? {
            let to = eventsdb::Position::new(to.0);
            open.run(open.log.checkpoint_save(CONSUMER, to))?;
        }
        Ok(())
    }

    /// Removes some of the events that were taken in, once there are enough of them. Whether it is
    /// worth to ask again at once.
    pub fn forget(&mut self) -> Result<bool, StoreFailed> {
        let Some(open) = self.there()? else {
            return Ok(false);
        };
        let first = open.run(open.log.read_all(
            eventsdb::Position::BEGINNING,
            &Filter::all(),
            1,
        ))?;
        let taken = open.run(open.log.checkpoint_load(CONSUMER))?.get();
        let Some(first) = first.first().map(|event| event.position.get()) else {
            return Ok(false);
        };
        if (taken + 1).saturating_sub(first) < ENOUGH {
            return Ok(false);
        }
        let to = taken.min(first + MOST - 1);
        let plan = Plan::Before(eventsdb::Position::new(to));
        let removed = open
            .runtime
            .block_on(open.log.retain(plan, Guard::RegisteredConsumers));
        match removed {
            Ok(_) => {}
            // Another process set the checkpoint back meanwhile, and moves it on again.
            Err(eventsdb::Error::ConsumerBehind { .. }) => return Ok(false),
            Err(error) => return Err(failed(&open.path, error)),
        }
        open.run(open.log.reclaim())?;
        Ok(taken - to >= ENOUGH)
    }

    /// Looks whether the events can be read, where there are any, and closes the connection.
    pub fn check(mut self) -> Result<(), StoreFailed> {
        let read = self.after(Position::default());
        self.close();
        read.map(drop)
    }

    /// The connection, where there is a database; none is made.
    fn there(&mut self) -> Result<Option<&Open>, StoreFailed> {
        if self.open.is_none() {
            if identity(&self.path)?.is_none() {
                return Ok(None);
            }
            self.open = Some(self.connect()?);
        }
        Ok(self.open.as_ref())
    }

    /// Whether another database is at the path of the one that is open, or none.
    fn is_replaced(&self) -> Result<bool, StoreFailed> {
        match &self.open {
            Some(open) => Ok(identity(&self.path)? != Some(open.is)),
            None => Ok(false),
        }
    }

    /// Connects to the database that is there.
    fn connect(&self) -> Result<Open, StoreFailed> {
        // Before it is opened: one that takes its place in between is then found to be another.
        let is = identity(&self.path)?.ok_or_else(|| StoreFailed::Io {
            doing: "reading",
            path: self.path.clone(),
            source: std::io::ErrorKind::NotFound.into(),
        })?;
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|source| StoreFailed::Io {
                doing: "opening",
                path: self.path.clone(),
                source,
            })?;
        let options = OpenOptions::default()
            .busy_timeout(self.at_once())
            // One, so that what is read keeps no append waiting.
            .readers(1);
        let log = runtime
            .block_on(SqliteEventLog::open_with(&self.path, options))
            .map_err(|error| failed(&self.path, error))?;
        Ok(Open {
            is,
            path: self.path.clone(),
            runtime,
            log,
        })
    }

    fn fault(&self, fault: Fault) -> StoreFailed {
        StoreFailed::of(self.path.clone(), LOSS, fault)
    }
}

/// A connection, and what runs it.
struct Open {
    is: Identity,
    path: PathBuf,
    runtime: Runtime,
    log: SqliteEventLog,
}

impl Open {
    fn run<T>(&self, what: impl Future<Output = eventsdb::Result<T>>) -> Result<T, StoreFailed> {
        let done = self.runtime.block_on(what);
        done.map_err(|error| failed(&self.path, error))
    }

    /// Waits until the connection is closed.
    fn close(self) {
        // What was appended is kept whether or not this goes well.
        let _ = self.runtime.block_on(self.log.close());
    }
}

/// What a failure of the event log means for the store.
fn failed(path: &Path, error: eventsdb::Error) -> StoreFailed {
    let path = path.to_path_buf();
    if error.is_busy() {
        StoreFailed::Locked(path)
    } else if error.is_corruption() {
        StoreFailed::Damaged {
            path,
            holds: LOSS.holds,
            back: LOSS.back,
            source: Box::new(error),
        }
    } else {
        StoreFailed::EventLog {
            path,
            source: Box::new(error),
        }
    }
}

/// Every fact of what is told, as an event holds it.
fn facts_of(told: &Told) -> Result<Vec<Value>, Fault> {
    let Told {
        calls,
        unasked,
        strands,
        subagents,
        unread,
        // An import alone looks at what could not be read before, and takes in what it finds itself.
        read_since: _,
        seen,
    } = told;
    let mut facts = Vec::new();
    let mut write = |fact: Fact| -> Result<(), Fault> {
        facts.push(fact.written()?);
        Ok(())
    };
    for subagent in subagents {
        subagent::each_fact(subagent, &mut write)?;
    }
    call::each_fact(calls, unasked, strands, unread, &mut write)?;
    for one in seen {
        write(call::sighting_fact(one))?;
    }
    Ok(facts)
}

/// What these events tell together. They come after the position `at`.
fn batch_of(at: Position, events: Vec<Recorded>) -> Result<Batch, Fault> {
    let memory = Memory::new()?;
    let mut batch = Batch {
        last: at,
        known_to: at,
        ..Batch::default()
    };
    for event in events {
        let position = Position(event.position.get());
        let (facts, all_read) = facts_in(event);
        let (told, all_known) = memory.known_of(facts)?;
        batch.told.calls.extend(told.calls);
        batch.told.unasked.join(told.unasked);
        batch.told.strands.extend(told.strands);
        batch.told.subagents.extend(told.subagents);
        batch.told.unread.extend(told.unread);
        batch.told.seen.extend(told.seen);
        batch.last = position;
        if !(all_read && all_known) {
            batch.unknown += 1;
        }
        if batch.unknown == 0 {
            batch.known_to = position;
        }
    }
    Ok(batch)
}

/// The facts of an event that have a form this program knows, and whether that is all of it.
fn facts_in(event: Recorded) -> (Vec<Fact>, bool) {
    if event.stream != STREAM {
        return (Vec::new(), false);
    }
    let event = serde_json::from_value(Value::Object(event.into_inner()));
    let Ok(Event::Told(Delivery {
        facts: written,
        unknown,
    })) = event
    else {
        return (Vec::new(), false);
    };
    let count = written.len();
    let facts: Vec<Fact> = written
        .into_iter()
        .filter_map(|fact| serde_json::from_value(fact).ok())
        .collect();
    let all_read = unknown.is_empty() && facts.len() == count;
    (facts, all_read)
}

/// The tables of the calls and of the subagents, with nothing in them and in no file. Facts are
/// read back out of them as they are out of the store, so there is one way to do that.
struct Memory {
    calls: Connection,
    subagents: Connection,
}

impl Memory {
    fn new() -> Result<Memory, Fault> {
        let tables = |kind: &Kind| -> Result<Connection, Fault> {
            let db = Connection::open_in_memory()?;
            for step in kind.steps {
                db.execute_batch(step)?;
            }
            Ok(db)
        };
        Ok(Memory {
            calls: tables(&CALL)?,
            subagents: tables(&SUBAGENT)?,
        })
    }

    /// What those of these facts tell that this program can read, and whether that is all of them.
    fn known_of(&self, facts: Vec<Fact>) -> Result<(Told, bool), Fault> {
        // Such a word keeps nothing out, and is counted all the same: the event then stays, and a
        // program that knows the word reads it again.
        let all_words = !facts.iter().any(subagent::has_a_word_that_is_not_known);
        if let Some(told) = self.told(&facts)? {
            return Ok((told, all_words));
        }
        // One of them has a word that is not known, such as a newer program's way to make a commit.
        let mut known = Vec::new();
        for fact in facts {
            if self.told(std::slice::from_ref(&fact))?.is_some() {
                known.push(fact);
            }
        }
        Ok((self.told(&known)?.unwrap_or_default(), false))
    }

    /// What facts tell; none when one of them has a value that is none of its kind.
    fn told(&self, facts: &[Fact]) -> Result<Option<Told>, Fault> {
        match self.read_back(facts) {
            Ok(told) => Ok(Some(told)),
            Err(Fault::Value { .. }) => Ok(None),
            Err(other) => Err(other),
        }
    }

    fn read_back(&self, facts: &[Fact]) -> Result<Told, Fault> {
        // Neither is committed, so the tables are empty again afterwards.
        let calls = Transaction::new_unchecked(&self.calls, TransactionBehavior::Deferred)?;
        let subagents = Transaction::new_unchecked(&self.subagents, TransactionBehavior::Deferred)?;
        let (mut ids, mut sessions) = (Vec::new(), Vec::new());
        // What was seen is of no call: it is read by its session.
        let mut looked_in = Vec::new();
        for fact in facts {
            match fact.of() {
                Of::Call => {
                    ids.extend(fact.text("call"));
                    if let Fact::Seen { session, .. } | Fact::CalledAt { session, .. } = fact {
                        looked_in.push(session.as_str());
                    }
                    fact.clone().keep(&calls)?;
                }
                Of::Subagent => {
                    sessions.extend(fact.text("session"));
                    fact.clone().keep(&subagents)?;
                }
            }
        }
        let sessions = sessions
            .iter()
            .map(|session| word(session, SessionId::kept))
            .collect::<Result<_, _>>()?;
        Ok(Told {
            calls: call::read(&calls, ids.iter().map(String::as_str))?,
            unasked: call::read_beside(&calls)?,
            strands: call::read_strands(&calls)?,
            subagents: subagent::read(&subagents, &sessions)?,
            unread: call::read_unread(&calls)?,
            seen: call::read_seen(&calls, looked_in.into_iter())?,
            ..Told::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokenprobe_core::domain::evidence::Strength;

    use super::*;
    use crate::store::fact::samples;

    /// What waits in a log was written so.
    #[test]
    fn the_form_of_an_event_stays_as_it_is() {
        let fact = json!({"sent": {"call": "c", "tool_call": "t", "agent": "b"}});
        let written = Event::told(vec![fact.clone()]).written().unwrap();
        let form = json!({"kind": "told", "data": {"facts": [fact]}});
        assert_eq!(Value::Object(written), form);
    }

    /// A newer program can know an id in another way. What it started is taken in as an estimate, and
    /// the event is counted, so that it stays.
    #[test]
    fn a_word_of_how_an_id_is_known_that_is_not_known_is_an_estimate_and_counted() {
        let memory = Memory::new().unwrap();
        let fact = |known_by: Option<&str>| Fact::SeemsStartedBy {
            session: "s".to_string(),
            agent: "a".to_string(),
            tool_call: "t".to_string(),
            known_by: known_by.map(str::to_string),
        };
        for (known_by, known) in [(Some("carried_by_hand"), false), (None, true)] {
            let (told, all_known) = memory.known_of(vec![fact(known_by)]).unwrap();
            assert_eq!(all_known, known, "{known_by:?}");
            let starter = told.subagents[0].starter();
            let starter = starter.map(|(tool_call, sure)| (tool_call.as_str(), sure));
            assert_eq!(starter, Ok(("t", Strength::Estimate)), "{known_by:?}");
        }
    }

    /// What reads the tables names their columns itself. A column that it leaves out would be lost
    /// here, and the checkpoint moved past it.
    #[test]
    fn every_column_of_every_fact_is_read_back() {
        let memory = Memory::new().unwrap();
        for (fact, _) in samples::every() {
            let written = fact.written().unwrap();
            let read: Fact = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(read, fact);
            let (told, all_known) = memory.known_of(vec![read]).unwrap();
            assert!(all_known, "{fact:?}");
            let again = facts_of(&told).unwrap();
            assert!(again.contains(&written), "{fact:?}: {again:?}");
        }
    }
}
