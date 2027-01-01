//! The thread of `listen` that reads on in the session records of the sessions something came of, and
//! takes what they tell into the calls and the subagents (ADR-182). No delivery waits for it.
//!
//! ```text
//! something of a session was kept ─> Looks ─> its records of that agent are looked at: soon, and
//!                                                │        once more SOON after the last that came
//! at the start: each record that changed since ──┤
//! it was read, a file at a time                  v
//!                              as it stood when it was read? ─ yes ─> nothing
//!                                                │ no
//!                                                v
//!                                    the lines added ─> all it tells so far ─> intake::take
//!                                                                                 with its mark
//! no one receives any more ─> it stops at the next line ─> what was counted
//! ```
//!
//! - The mark of a record that has a name of its own is kept by that name: one thread can have
//!   several.
//! - Since when records are followed is kept at the start where an agent that is heard by its records
//!   alone has its directory, also when nothing was received yet. Else the first that is kept of a
//!   session does it.
//! - All that a record tells is taken in each time, with how it stood then, in one write. So it is
//!   never asked whether something of it is held already, and what another store lacks is in it with
//!   the first record of a session that is read again.
//! - Where the store cannot be written, or the settings cannot be used, all sessions wait for AGAIN:
//!   it is the same for each. What was read of a record by then is held, and is not read again.
//! - A record that cannot be read, or a subagent whose meta file is not there yet, waits for what
//!   comes next of its session, or for the next start.
//! - Of what had not changed since records were first followed for this ledger nothing is read, unless
//!   something comes of its session: it is for `import`.
//! - What is said names no path of a record, and each reason is said once.
//! - The end waits for the locks of others for LOCK_WAIT at most, all of them together: what a record
//!   tells is not begun to be taken in when no one receives any more, and what was begun waits for the
//!   subagents and for the calls half of it each.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use tokenprobe_core::app;
use tokenprobe_core::app::intake;
use tokenprobe_core::domain::call::{Call, Came, Unread};
use tokenprobe_core::domain::words::{AgentId, CallId, ClientName, Moment, SessionId};
use tokenprobe_core::ports::{CallRepository, Clock, RepositoryFailed};

use super::say;
use crate::adapters::shared::found::{Follow, RecordName};
use crate::adapters::shared::read::AsRead;
use crate::adapters::shared::repos::Repos;
use crate::adapters::{self, Agent, Recorded};
use crate::records::{Following, Found, Of, ReadOn, Records, Stamp, Why, is_to_read};
use crate::store::{FileMark, Mark, Marking, Store};
use crate::system::{self, LOCK_WAIT, SystemClock};

/// How long after a session was looked at it is looked at again, when something came of it.
const SOON: Duration = Duration::from_secs(5);
/// How long after the store or the settings could not be used it is tried again.
const AGAIN: Duration = Duration::from_secs(5);
/// How long what was read of a record is held after its session was looked at last.
const KEEP: Duration = Duration::from_secs(60 * 60);
/// How long one database is waited for: what a record tells goes into two, one after the other.
const WAIT: Duration = match LOCK_WAIT.checked_div(2) {
    Some(half) => half,
    None => Duration::ZERO,
};

/// A session something came of, and whose it is.
pub(super) type Signalled = (Recorded, SessionId);

/// Follows the records of the sessions that `came` names until it has no sender any more.
pub(super) fn run(
    store: Store,
    records: Result<Records, String>,
    came: &Receiver<BTreeSet<Signalled>>,
) -> Follower {
    let mut follower = Follower::of(store.waiting(WAIT), now, system::repos);
    let mut records = match records {
        Ok(records) => records,
        Err(why) => {
            follower.say_once(format!("the session records are not read: {why}"));
            while came.recv().is_ok() {}
            return follower;
        }
    };
    // Before anything can end it.
    if let Err(why) = follower.begin_unheard(&records) {
        follower.say_once(format!(
            "what the session records tell is not taken in yet: {why}"
        ));
    }
    let mut coming = Coming::of(came);
    let over = loop {
        // Also what came while a record was read.
        coming.go_on();
        if let Some(over) = coming.over {
            break over;
        }
        let until = follower.until(&coming.looks);
        coming.wait(until);
        if coming.over.is_none() {
            follower.step(&mut records, &mut coming);
        }
    };
    follower.leave(over);
    follower
}

fn now() -> Result<Moment, &'static str> {
    Ok(SystemClock::started()?.now())
}

// ---- when ----------------------------------------------------------------

/// When a session was looked at, and is to be.
struct Look {
    looked: Option<Instant>,
    /// When something came of it last.
    came: Instant,
    /// When it is to be looked at next.
    due: Option<Instant>,
}

/// Which session is looked at when.
#[derive(Default)]
struct Looks(HashMap<Signalled, Look>);

impl Looks {
    /// Something came of a session: it is looked at now, or SOON after the last time.
    fn came(&mut self, session: Signalled, now: Instant) {
        let look = self.0.entry(session).or_insert(Look {
            looked: None,
            came: now,
            due: None,
        });
        look.came = now;
        if look.due.is_none() {
            look.due = Some(look.looked.map_or(now, |looked| now.max(looked + SOON)));
        }
    }

    /// The session to look at now, if there is one: that which waits the longest. It is looked at once
    /// more when what came last came less than SOON ago.
    fn next(&mut self, now: Instant) -> Option<Signalled> {
        self.0.retain(|_, look| {
            look.due.is_some() || look.looked.is_some_and(|looked| now < looked + SOON)
        });
        let due = |(session, look): (&Signalled, &Look)| Some((look.due?, session.clone()));
        let (at, session) = self.0.iter().filter_map(due).min()?;
        if now < at {
            return None;
        }
        if let Some(look) = self.0.get_mut(&session) {
            look.looked = Some(now);
            look.due = (now < look.came + SOON).then(|| now + SOON);
        }
        Some(session)
    }

    /// When the next one is to be looked at.
    fn until(&self) -> Option<Instant> {
        self.0.values().filter_map(|look| look.due).min()
    }
}

/// What the channel tells, also while a record is read.
struct Coming<'a> {
    from: &'a Receiver<BTreeSet<Signalled>>,
    looks: Looks,
    /// When someone still received, as it was seen last.
    received: Instant,
    /// The same, once no one receives any more: it ended then or later.
    over: Option<Instant>,
}

impl Coming<'_> {
    fn of(from: &Receiver<BTreeSet<Signalled>>) -> Coming<'_> {
        Coming {
            from,
            looks: Looks::default(),
            received: Instant::now(),
            over: None,
        }
    }

    fn take(&mut self, sessions: BTreeSet<Signalled>) {
        let now = Instant::now();
        for session in sessions {
            self.looks.came(session, now);
        }
    }

    /// Waits until something comes, or until then.
    fn wait(&mut self, until: Option<Instant>) {
        let came = match until {
            None => self.from.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(until) => {
                let wait = until.saturating_duration_since(Instant::now());
                self.from.recv_timeout(wait)
            }
        };
        match came {
            Ok(sessions) => self.take(sessions),
            Err(RecvTimeoutError::Timeout) => {}
            // The end wakes who waits here.
            Err(RecvTimeoutError::Disconnected) => self.over = Some(Instant::now()),
        }
    }

    /// Whether someone still receives.
    fn go_on(&mut self) -> bool {
        while self.over.is_none() {
            match self.from.try_recv() {
                Ok(sessions) => self.take(sessions),
                Err(TryRecvError::Empty) => {
                    self.received = Instant::now();
                    return true;
                }
                Err(TryRecvError::Disconnected) => self.over = Some(self.received),
            }
        }
        false
    }
}

// ---- what ----------------------------------------------------------------

/// What came of the records since the start.
#[derive(Default)]
pub(super) struct Tally {
    /// The calls that were not held yet.
    pub(super) new: u64,
    /// The calls that were held from the events alone.
    pub(super) joined: u64,
    /// The calls something new was told of, and on which what was received differed then. A record
    /// tells more of one call at each look, and it is one call.
    differing: BTreeSet<CallId>,
    /// Each record that was read, as it was the last time: what is told again is not counted again.
    read: BTreeMap<Of, AsRead>,
    /// The records of subagents of a session that are named for an id that cannot be used, as it was
    /// looked at last.
    unusable: BTreeMap<SessionId, u64>,
    /// The files named as records whose first line does not say whose they are.
    without_owner: BTreeSet<RecordName>,
    /// The subagents whose meta file was not there when their record was looked at last.
    no_meta: BTreeSet<Of>,
    /// The sessions something came of and that had no record when they were looked at last.
    no_record: BTreeSet<Signalled>,
}

impl Tally {
    pub(super) fn records(&self) -> usize {
        self.read.len()
    }

    pub(super) fn differing(&self) -> usize {
        self.differing.len()
    }

    pub(super) fn unusable(&self) -> u64 {
        self.unusable.values().sum()
    }

    /// Of all records together.
    pub(super) fn as_read(&self) -> AsRead {
        let mut all = AsRead::default();
        for one in self.read.values() {
            all.add(one);
        }
        // Those are not read, so none of them is among the records read.
        if !self.without_owner.is_empty() {
            let count = self.without_owner.len() as u64;
            all.beside.add(&adapters::without_owner(count));
        }
        all
    }

    pub(super) fn without_meta(&self) -> usize {
        self.no_meta.len()
    }

    pub(super) fn without_record(&self) -> usize {
        self.no_record.len()
    }
}

/// The records that changed while no `listen` ran.
enum CatchUp {
    /// They were not looked for yet.
    ToFind,
    /// Those that are left, each with what was read of it.
    Left(VecDeque<(Found, Following)>),
}

/// What a record is read with.
struct With {
    at: Moment,
    repos: Repos,
    unread: Vec<Unread>,
}

/// What is read of a record of a session that something came of, and when it was looked at last.
type Held = (Following, Instant);

pub(super) struct Follower {
    store: Store,
    clock: fn() -> Result<Moment, &'static str>,
    repos: fn() -> Result<Repos, String>,
    /// When it began, once the clock could be read.
    start: Option<Moment>,
    held: HashMap<Of, Held>,
    catch_up: CatchUp,
    /// Until when all sessions wait.
    waits: Option<Instant>,
    pub(super) tally: Tally,
    /// What was said.
    said: BTreeSet<String>,
}

fn why(failed: &RepositoryFailed) -> String {
    failed.why.to_string()
}

/// What the mark of a record is found by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Marked {
    /// By the session and the run: the mark names no agent.
    Run(SessionId, Option<AgentId>),
    /// By the client and the name of its file.
    File(ClientName, String),
}

fn client_of(agent: Recorded) -> Result<ClientName, String> {
    ClientName::new(agent.agent().name()).map_err(|why| why.to_string())
}

/// The mark of a record as it was found. Here alone is it told by how its record is followed where
/// the mark is kept and what it is found by.
fn marking(found: &Found) -> Result<Marking, String> {
    let (session, agent) = (found.of.session.clone(), found.of.run.clone());
    let (size, modified) = (found.stamp.size, found.stamp.modified);
    Ok(match &found.follow {
        Follow::Run(rests) => Marking::Run(Mark {
            session,
            agent,
            size,
            modified,
            beside: rests.number,
        }),
        Follow::File(name) => Marking::File(FileMark {
            client: client_of(found.of.agent)?,
            name: name.as_str().to_owned(),
            session,
            agent,
            size,
            modified,
        }),
    })
}

/// What a mark is found by, and how its record stood.
fn stood(mark: Marking) -> (Marked, Stamp) {
    let (at, size, modified, beside) = match mark {
        Marking::Run(mark) => {
            let at = Marked::Run(mark.session, mark.agent);
            (at, mark.size, mark.modified, Some(mark.beside))
        }
        Marking::File(mark) => {
            let at = Marked::File(mark.client, mark.name);
            (at, mark.size, mark.modified, None)
        }
    };
    let stamp = Stamp {
        size,
        modified,
        beside,
    };
    (at, stamp)
}

/// How the records of these marks stood, by what each mark is found by.
fn stamps(marks: Vec<Mark>, of_files: Vec<FileMark>) -> HashMap<Marked, Stamp> {
    let of_runs = marks.into_iter().map(Marking::Run);
    let of_files = of_files.into_iter().map(Marking::File);
    of_runs.chain(of_files).map(stood).collect()
}

/// How the record that was found stood when all it told was taken in, if it was.
fn mark_held(marks: &HashMap<Marked, Stamp>, found: &Found) -> Result<Option<Stamp>, String> {
    let (at, _) = stood(marking(found)?);
    Ok(marks.get(&at).copied())
}

/// The calls something new is told of, beside what is held, and on which what was received differs
/// then.
fn differing(
    told: &[Call],
    held: &impl CallRepository,
) -> Result<BTreeSet<CallId>, RepositoryFailed> {
    let ids = told.iter().map(|call| call.id().clone()).collect();
    let held = held.held(&ids)?.into_iter();
    let mut held: BTreeMap<CallId, Call> = held.map(|call| (call.id().clone(), call)).collect();
    let mut differing = BTreeSet::new();
    for call in told.iter().filter(|call| call.is_told()) {
        let id = call.id();
        let mut call_now = held.remove(id).unwrap_or_else(|| Call::named(id.clone()));
        let is_new = call_now.join(call.clone()) != Came::Same;
        let whole = call_now.whole();
        if is_new && whole.is_some_and(|whole| !whole.differences.is_empty()) {
            differing.insert(id.clone());
        }
    }
    Ok(differing)
}

impl Follower {
    fn of(
        store: Store,
        clock: fn() -> Result<Moment, &'static str>,
        repos: fn() -> Result<Repos, String>,
    ) -> Follower {
        Follower {
            store,
            clock,
            repos,
            start: clock().ok(),
            held: HashMap::new(),
            catch_up: CatchUp::ToFind,
            waits: None,
            tally: Tally::default(),
            said: BTreeSet::new(),
        }
    }

    /// When there is something to do, if nothing comes before.
    fn until(&self, looks: &Looks) -> Option<Instant> {
        if self.waits.is_some() {
            return self.waits;
        }
        let is_caught_up = matches!(&self.catch_up, CatchUp::Left(left) if left.is_empty());
        if !is_caught_up {
            return Some(Instant::now());
        }
        let let_go = self.held.values().map(|(_, touched)| *touched + KEEP).min();
        looks.until().into_iter().chain(let_go).min()
    }

    /// Looks at the session that is due, else reads one of the records that changed before the start.
    fn step(&mut self, records: &mut Records, coming: &mut Coming) {
        let now = Instant::now();
        if self.waits.is_some_and(|until| now < until) {
            return;
        }
        self.waits = None;
        self.held.retain(|_, (_, touched)| now < *touched + KEEP);
        let done = match coming.looks.next(now) {
            Some(session) => {
                let done = self.look(records, &session, coming);
                if done.is_err() {
                    coming.looks.came(session, now);
                }
                done
            }
            None => self.catch_up(records, coming),
        };
        if let Err(why) = done {
            self.say_once(format!(
                "what the session records tell is not taken in yet: {why}"
            ));
            self.waits = Some(Instant::now() + AGAIN);
        }
    }

    /// Takes in what changed of the records of a session. It is an error when it would be the same for
    /// each session: then all wait.
    fn look(
        &mut self,
        records: &mut Records,
        signalled: &Signalled,
        coming: &mut Coming,
    ) -> Result<(), String> {
        let (agent, session) = signalled;
        let looked = records.of(*agent, session);
        if looked.found.is_empty() && looked.refused.is_empty() {
            self.tally.no_record.insert(signalled.clone());
        } else {
            self.tally.no_record.remove(signalled);
        }
        self.tally.unusable.remove(session);
        self.tally.unusable.extend(looked.unusable);
        self.tally.without_owner.extend(looked.without_owner);
        looked
            .refused
            .into_iter()
            .for_each(|why| self.say_once(why));
        // They are looked at here.
        if let CatchUp::Left(left) = &mut self.catch_up {
            left.retain(|(found, _)| (found.of.agent, &found.of.session) != (*agent, session));
        }
        let followed = self.store.followed();
        let marks = followed.of(session).map_err(|failed| why(&failed))?;
        let of_files = followed.files(&client_of(*agent)?);
        let marks = stamps(marks, of_files.map_err(|failed| why(&failed))?);
        let mut with = None;
        for found in looked.found {
            let now = Instant::now();
            if let Some((_, touched)) = self.held.get_mut(&found.of) {
                *touched = now;
            }
            let mark = mark_held(&marks, &found)?;
            if !is_to_read(mark, found.stamp, Why::Came) {
                continue;
            }
            if with.is_none() {
                with = Some(self.with()?);
            }
            let Some(with) = &with else { continue };
            let held = self.held.remove(&found.of);
            let mut following = held.map_or_else(Following::begun, |(following, _)| following);
            let taken = self.take_in(&found, &mut following, with, coming);
            self.held.insert(found.of, (following, now));
            if !taken? {
                return Ok(());
            }
        }
        if !coming.go_on() {
            return Ok(());
        }
        // Also when nothing was to be read: the store can be another than before.
        self.begin()
    }

    /// Reads one of the records that changed since they were read.
    fn catch_up(&mut self, records: &mut Records, coming: &mut Coming) -> Result<(), String> {
        let left = match &mut self.catch_up {
            CatchUp::ToFind => {
                let left = self.changed(records)?;
                self.catch_up = CatchUp::Left(left);
                return Ok(());
            }
            CatchUp::Left(left) => left,
        };
        let Some((found, mut following)) = left.pop_front() else {
            return Ok(());
        };
        let taken = match self.with() {
            Ok(with) => self.take_in(&found, &mut following, &with, coming),
            Err(why) => Err(why),
        };
        if taken.is_err()
            && let CatchUp::Left(left) = &mut self.catch_up
        {
            left.push_front((found, following));
        }
        taken.map(|_| ())
    }

    /// Has the store say since when records are followed where nothing else would: an agent that is
    /// heard by its records alone sends nothing that makes the ledger, and what it writes from now on
    /// would be taken for what was before.
    fn begin_unheard(&mut self, records: &Records) -> Result<(), String> {
        if records.has_one_heard_by_records_alone() {
            self.begin()
        } else {
            Ok(())
        }
    }

    /// The records that changed since they were read, or since records are followed; none where nothing
    /// was ever kept and no agent is heard by its records alone.
    fn changed(&mut self, records: &mut Records) -> Result<VecDeque<(Found, Following)>, String> {
        self.begin_unheard(records)?;
        let start = self.started()?;
        let followed = self.store.followed();
        let since = followed.since(start).map_err(|failed| why(&failed))?;
        let Some(since) = since else {
            return Ok(VecDeque::new());
        };
        let marks = followed.all().map_err(|failed| why(&failed))?;
        let mut of_files = Vec::new();
        for agent in Agent::ALL.into_iter().filter_map(Agent::recorded) {
            let of_agent = followed.files(&client_of(agent)?);
            of_files.extend(of_agent.map_err(|failed| why(&failed))?);
        }
        let marks = stamps(marks, of_files);
        let looked = records.all();
        self.tally.unusable.extend(looked.unusable);
        self.tally.without_owner.extend(looked.without_owner);
        looked
            .refused
            .into_iter()
            .for_each(|why| self.say_once(why));
        let mut changed = VecDeque::new();
        for found in looked.found {
            let mark = mark_held(&marks, &found)?;
            if is_to_read(mark, found.stamp, Why::Started { since }) {
                changed.push_back((found, Following::begun()));
            }
        }
        Ok(changed)
    }

    /// Reads on in a record, and takes in all it tells. False when it was to stop meanwhile.
    fn take_in(
        &mut self,
        found: &Found,
        following: &mut Following,
        with: &With,
        coming: &mut Coming,
    ) -> Result<bool, String> {
        let With { at, repos, unread } = with;
        let read = match following.read_on(found, *at, repos, unread, &mut || coming.go_on()) {
            Ok(ReadOn::Told(read)) => *read,
            Ok(ReadOn::NotReady) => {
                self.tally.no_meta.insert(found.of.clone());
                return Ok(true);
            }
            Ok(ReadOn::Gone) => return Ok(true),
            Ok(ReadOn::Stopped) => return Ok(false),
            Err(error) => {
                self.say_once(format!("a session record cannot be read: {error}"));
                return Ok(true);
            }
        };
        self.tally.no_meta.remove(&found.of);
        for one in &read.unread_at {
            self.say_once(format!(
                "a line of a session record could not be read: {}",
                one.why
            ));
        }
        for one in &read.unopened {
            self.say_once(format!(
                "a directory of session records cannot be listed: {}",
                one.reason
            ));
        }
        // Before each time it can wait for a lock: the end waits for what was begun alone.
        if !coming.go_on() {
            return Ok(false);
        }
        self.begin()?;
        if !coming.go_on() {
            return Ok(false);
        }
        let as_read = AsRead::of(&read);
        // What a directory that could not be listed holds is to be asked for again.
        let mut calls = if read.unopened.is_empty() {
            self.store.calls_marking(marking(found)?)
        } else {
            self.store.calls()
        };
        let differing = differing(&read.told.calls, &calls).map_err(|failed| why(&failed))?;
        let taken = intake::take(read.told, &mut calls, &mut self.store.subagents())
            .map_err(|stopped| stopped.to_string())?;
        self.tally.new += taken.new;
        self.tally.joined += taken.joined;
        self.tally.differing.extend(differing);
        self.tally.read.insert(found.of.clone(), as_read);
        Ok(true)
    }

    /// What the next records are read with. With settings that cannot be used none is read, as by an
    /// import.
    fn with(&self) -> Result<With, String> {
        let at = (self.clock)()?;
        let repos = (self.repos)()?;
        let unread = app::rows::unread(&self.store.calls()).map_err(|why| why.to_string())?;
        Ok(With { at, repos, unread })
    }

    /// When it began, or when the clock could first be read.
    fn started(&mut self) -> Result<Moment, String> {
        match self.start {
            Some(start) => Ok(start),
            None => Ok(*self.start.insert((self.clock)()?)),
        }
    }

    /// Has the store say since when records are followed, if it does not.
    fn begin(&mut self) -> Result<(), String> {
        let start = self.started()?;
        let begun = self.store.followed().begin(start);
        begun.map(|_| ()).map_err(|failed| why(&failed))
    }

    /// At the end: a store that something else made meanwhile has the next one begin where this did.
    /// Someone still received at `over`, and what waited for a lock since then counts.
    fn leave(&mut self, over: Instant) {
        let wait = (over + LOCK_WAIT).saturating_duration_since(Instant::now());
        let store = self.store.waiting(wait);
        let left = self.started().and_then(|start| {
            let since = store.followed().since(start);
            since.map_err(|failed| why(&failed))
        });
        if let Err(why) = left {
            self.say_once(why);
        }
    }

    /// Says it when it was not said yet.
    fn say_once(&mut self, text: String) {
        if !self.said.contains(&text) {
            say(&text);
            self.said.insert(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    use tokenprobe_core::ports::CallRepository;

    use super::*;

    const SESSION: &str = "c5000000-0000-4000-8000-000000000000";

    fn session(id: &str) -> SessionId {
        SessionId::new(id).expect("an id")
    }

    fn of_claude(id: &str) -> Signalled {
        (Recorded::ClaudeCode, session(id))
    }

    #[test]
    fn a_session_that_much_comes_of_is_looked_at_again_and_again_and_once_after_the_last() {
        let begin = Instant::now();
        let mut looks = Looks::default();
        let mut looked = Vec::new();
        let last = 12;
        for second in 0..60 {
            let now = begin + Duration::from_secs(second);
            if second <= last {
                looks.came(of_claude("a"), now);
            }
            while looks.next(now).is_some() {
                looked.push(second);
            }
        }
        assert_eq!(looked[0], 0);
        for two in looked.windows(2) {
            assert_eq!(two[1] - two[0], SOON.as_secs(), "{looked:?}");
        }
        // One look, and no more, is long enough after the last that came.
        let after = looked.iter().filter(|at| **at >= last + SOON.as_secs());
        assert_eq!(after.count(), 1, "{looked:?}");
        assert_eq!(looks.until(), None);
    }

    #[test]
    fn the_session_that_waits_the_longest_is_looked_at_first() {
        let begin = Instant::now();
        let mut looks = Looks::default();
        looks.came(of_claude("b"), begin);
        looks.came(of_claude("a"), begin + Duration::from_secs(1));
        assert_eq!(looks.until(), Some(begin));
        let now = begin + Duration::from_secs(2);
        assert_eq!(looks.next(now), Some(of_claude("b")));
        assert_eq!(looks.next(now), Some(of_claude("a")));
        assert_eq!(looks.next(now), None);
        assert_eq!(looks.until(), Some(now + SOON));
    }

    /// A place of a test: a follower of a store, and the records of one session.
    struct Place {
        root: PathBuf,
        follower: Follower,
        records: Records,
    }

    fn no_repos() -> Result<Repos, String> {
        Ok(Repos::default())
    }

    impl Place {
        fn of(test: &str) -> Place {
            let name = format!("tokenprobe_follower_{test}_{}", std::process::id());
            let root = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("projects/p")).expect("a directory");
            let store = Store::of(&root.join("ledger.jsonl"), Duration::from_millis(50));
            Place {
                follower: Follower::of(store, now, no_repos),
                records: Records::below(Recorded::ClaudeCode, root.clone()),
                root,
            }
        }

        fn file(&self) -> PathBuf {
            self.root.join(format!("projects/p/{SESSION}.jsonl"))
        }

        /// Looks at the session, with someone who still receives.
        fn look(&mut self) -> Result<(), String> {
            let (_to, from) = mpsc::channel();
            let mut coming = Coming::of(&from);
            self.follower
                .look(&mut self.records, &of_claude(SESSION), &mut coming)
        }

        fn calls(&self) -> usize {
            let calls = self.follower.store.calls();
            let sessions = BTreeSet::from([session(SESSION)]);
            calls.of_sessions(&sessions).expect("read").len()
        }

        fn marks(&self) -> Vec<Mark> {
            self.follower.store.followed().all().expect("read")
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn add(file: &Path, request: &str) {
        add_with(file, request, 1);
    }

    /// A line of a response with so many tokens of input.
    fn add_with(file: &Path, request: &str, input: u64) {
        let line = format!(
            r#"{{"type":"assistant","uuid":"{request}","parentUuid":null,"sessionId":"{SESSION}","requestId":"{request}","message":{{"id":"m-{request}","model":"x","usage":{{"input_tokens":{input},"output_tokens":1,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}}}}"#
        );
        let before = fs::read_to_string(file).unwrap_or_default();
        fs::write(file, format!("{before}{line}\n")).expect("written");
    }

    #[test]
    fn what_was_read_of_a_record_is_taken_in_later_without_reading_it_again() {
        let mut place = Place::of("locked");
        add(&place.file(), "r1");
        place.look().expect("taken in");
        assert_eq!((place.calls(), place.marks().len()), (1, 1));
        let before = place.marks();

        add(&place.file(), "r2");
        let calls = place.follower.store.path().join("call.db");
        let other = rusqlite::Connection::open(calls).expect("opened");
        other.execute_batch("BEGIN IMMEDIATE").expect("locked");
        assert!(place.look().is_err_and(|why| why.contains("locked")));
        assert_eq!((place.calls(), place.marks()), (1, before));
        other.execute_batch("ROLLBACK").expect("let go");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let none = fs::Permissions::from_mode(0o000);
            fs::set_permissions(place.file(), none).expect("closed");
        }
        place.look().expect("taken in");
        assert_eq!(place.calls(), 2);
        assert_eq!(place.follower.tally.new, 2);
        assert!(place.follower.said.is_empty(), "{:?}", place.follower.said);
    }

    #[test]
    fn nothing_is_read_while_the_settings_cannot_be_used() {
        let mut place = Place::of("settings");
        add(&place.file(), "r1");
        place.follower.repos = || Err("the settings cannot be used".to_string());
        assert!(place.look().is_err());
        assert_eq!((place.calls(), place.marks().len()), (0, 0));
        place.follower.repos = no_repos;
        place.look().expect("taken in");
        assert_eq!((place.calls(), place.marks().len()), (1, 1));
    }

    /// Another store has none of what was read before, and the reading that is held tells all of it.
    #[test]
    fn a_store_put_in_the_place_of_another_gets_all_of_a_session() {
        let mut place = Place::of("replaced");
        add(&place.file(), "r1");
        place.look().expect("taken in");
        fs::remove_dir_all(place.follower.store.path()).expect("removed");
        place.look().expect("taken in");
        assert_eq!((place.calls(), place.marks().len()), (1, 1));
    }

    #[test]
    fn a_stop_ends_the_reading_and_leaves_the_mark() {
        let mut place = Place::of("stopped");
        add(&place.file(), "r1");
        let (to, from) = mpsc::channel();
        drop(to);
        let mut coming = Coming::of(&from);
        let Place {
            follower, records, ..
        } = &mut place;
        follower
            .look(records, &of_claude(SESSION), &mut coming)
            .expect("no error");
        assert!(coming.over.is_some());
        assert_eq!((place.calls(), place.marks().len()), (0, 0));
    }

    /// What is received goes on to be handed over, and the end comes as with records.
    #[test]
    fn where_it_cannot_be_told_where_the_records_are_that_is_said_and_no_more() {
        let place = Place::of("nowhere");
        let store = place.follower.store.clone();
        let (to, from) = mpsc::channel();
        for _ in 0..2 {
            to.send(BTreeSet::from([of_claude(SESSION)])).expect("sent");
        }
        drop(to);
        let follower = run(store, Err("no directory".to_string()), &from);
        assert_eq!(follower.tally.records(), 0);
        let said: Vec<&String> = follower.said.iter().collect();
        assert_eq!(said, ["the session records are not read: no directory"]);
        assert!(!follower.store.path().exists());
    }

    #[test]
    fn a_record_told_twice_is_counted_as_it_was_the_last_time() {
        let mut place = Place::of("counted");
        fs::write(place.file(), "no json\n").expect("written");
        place.look().expect("taken in");
        add(&place.file(), "r1");
        place.look().expect("taken in");
        let tally = &place.follower.tally;
        assert_eq!((tally.records(), tally.as_read().unread), (1, 1));
        assert_eq!(place.follower.said.len(), 1);
    }

    #[test]
    fn a_call_that_differs_at_each_look_is_one_call_that_differs() {
        let mut place = Place::of("differing");
        for (input, differing) in [(1, 0), (2, 1), (3, 1)] {
            add_with(&place.file(), "r1", input);
            place.look().expect("taken in");
            let tally = &place.follower.tally;
            assert_eq!((tally.new, tally.differing()), (1, differing), "{input}");
        }
    }

    #[test]
    fn a_record_of_no_usable_id_is_counted_once_however_often_it_is_looked_at() {
        let mut place = Place::of("unusable");
        add(&place.file(), "r1");
        let subagents = place.file().with_extension("").join("subagents");
        fs::create_dir_all(&subagents).expect("a directory");
        let nameless = subagents.join("agent-.jsonl");
        fs::write(&nameless, "").expect("written");
        for _ in 0..2 {
            place.look().expect("taken in");
            assert_eq!(place.follower.tally.unusable(), 1);
        }
        place
            .follower
            .changed(&mut place.records)
            .expect("looked at");
        assert_eq!(place.follower.tally.unusable(), 1);
        fs::remove_file(nameless).expect("removed");
        place.look().expect("taken in");
        assert_eq!(place.follower.tally.unusable(), 0);
        assert!(place.follower.said.is_empty(), "{:?}", place.follower.said);
    }

    /// What a record stood like is the same after the store held it, or it would be read at each look.
    #[test]
    fn how_a_record_stood_comes_back_from_its_mark() {
        let mut place = Place::of("marks");
        add(&place.file(), "r1");
        let run = place
            .file()
            .with_extension("")
            .join("subagents/workflows/wf_1");
        fs::create_dir_all(&run).expect("a directory");
        for name in ["agent-a1.jsonl", "agent-a2.jsonl", "agent-a2.meta.json"] {
            fs::write(run.join(name), "{}").expect("written");
        }
        let found = place
            .records
            .of(Recorded::ClaudeCode, &session(SESSION))
            .found;
        let rests_on: Vec<Option<i64>> = found.iter().map(|one| one.stamp.beside).collect();
        // The session has two records of a workflow; one of these has no meta file, and one has one.
        assert!(
            matches!(rests_on[..], [Some(2), Some(i64::MIN), Some(written)] if written != i64::MIN),
            "{rests_on:?}"
        );
        for one in &found {
            let (_, how) = stood(marking(one).expect("a mark"));
            assert_eq!(how, one.stamp);
        }
    }

    /// Nothing is to be taken in, so nothing waits and nothing is said.
    #[test]
    fn a_look_at_what_did_not_change_waits_for_no_other_process() {
        let mut place = Place::of("unchanged");
        add(&place.file(), "r1");
        place.look().expect("taken in");
        let calls = place.follower.store.path().join("call.db");
        let other = rusqlite::Connection::open(calls).expect("opened");
        other.execute_batch("BEGIN IMMEDIATE").expect("locked");
        place.look().expect("nothing to take in");
        place.follower.leave(Instant::now());
        assert!(place.follower.said.is_empty(), "{:?}", place.follower.said);
    }

    /// The end came while something waited for a lock, and what that took is not waited for again.
    #[test]
    fn the_end_waits_for_a_lock_no_longer_than_once() {
        let mut place = Place::of("end");
        add(&place.file(), "r1");
        place.look().expect("taken in");
        let calls = place.follower.store.path().join("call.db");
        let other = rusqlite::Connection::open(calls).expect("opened");
        // Since when records are followed is to be written then.
        other
            .execute_batch("DELETE FROM followed_since; BEGIN IMMEDIATE")
            .expect("locked");
        let begin = Instant::now();
        let Some(over) = begin.checked_sub(LOCK_WAIT) else {
            return;
        };
        place.follower.leave(over);
        assert!(begin.elapsed() < LOCK_WAIT / 2, "{:?}", begin.elapsed());
        let said: Vec<&String> = place.follower.said.iter().collect();
        assert!(said.len() == 1 && said[0].contains("locked"), "{said:?}");
    }
}
