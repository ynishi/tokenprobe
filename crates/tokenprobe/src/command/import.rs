//! `import`: takes the session records in, one file after the other, so that no more than one is
//! held. What was taken in stays when a later file stops the command, and doing it again adds only
//! what is new.
//!
//! ```text
//! --repos, else the settings ─> which directory is which repository
//! path ─> files ─ each ─> read, as its first line says ─> what it tells ─> Counting ─> the store
//!                          │                          └─ what was not held before
//!                          └─ cannot be read: the path itself ─> stops   one below it ─> named
//! ```
//!
//! An input that an import before could not read, and that this one reads, is told as read since: the
//! report names it no more.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::adapters::record_files;
use crate::adapters::shared::read::{AsRead, Read, SourceError, Unopened, UnreadAt};
use crate::adapters::shared::repos;
use crate::adapters::shared::unread::UnreadBefore;
use crate::records::read_file;
use tokenprobe_core::app;
use tokenprobe_core::app::intake::Taken;
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::domain::call::{Call, Path as CameBy, ToolUse, Unasked, Unread};
use tokenprobe_core::domain::scope::Family;
use tokenprobe_core::domain::seen::Sighting;
use tokenprobe_core::domain::strand::Strand;
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{
    AgentKey, CallId, CommitHash, Digest, Moment, PromptId, Reason, SessionId,
};
use tokenprobe_core::ports::{CallRepository, Clock, RepositoryFailed, SubagentRepository};

use crate::system::{self, SystemClock};
use crate::{Outcome, taking};

pub fn run(ledger: &Path, path: &Path, named: Option<&Path>) -> Outcome<()> {
    // Before a record is read: with settings that cannot be used none is.
    let repos = match named {
        Some(file) => repos::read(file)?,
        None => system::repos()?,
    };
    let at = SystemClock::started()?.now();
    let listed = record_files(path)?;
    let store = system::store_of_import(ledger);
    store.migration().finish().map_err(Stopped::from)?;
    // What the events told is then held from them, and is counted so.
    taking::before_reading(&store);
    let (mut calls, mut subagents) = (store.calls(), store.subagents());
    let before = UnreadBefore::of(&app::rows::unread(&calls)?);
    let mut told = Told {
        unopened: listed.unopened,
        ..Told::default()
    };
    for file in listed.files {
        let read = match read_file(&file, at, &repos, &before) {
            Ok(read) => read,
            // Nothing else was asked for.
            Err(error) if file == path => return Err(error.into()),
            Err(error) => {
                told.unopened.push(Unopened {
                    path: file,
                    reason: why(&error),
                });
                continue;
            }
        };
        let read = told.read(file, read);
        let mut calls = Counting::of(&mut calls);
        let mut subagents = CountingSubagents::of(&mut subagents);
        let taken = app::intake::take(read, &mut calls, &mut subagents)?;
        told.taken(taken, calls.new, subagents.new);
    }
    told.say(&mut io::stdout().lock())?;
    if told.unopened.is_empty() {
        Ok(())
    } else {
        Err("some files or directories were not read; the rest was imported".into())
    }
}

/// Why a file was not read, without its path, which is said beside it.
fn why(error: &SourceError) -> String {
    match error {
        SourceError::Io { source, .. } => source.to_string(),
        SourceError::NotATranscript(why) => (*why).to_string(),
    }
}

/// What all files told, in counts.
#[derive(Default)]
struct Told {
    calls: Taken,
    new: New,
    unread: Vec<Reason>,
    unread_at: Vec<(PathBuf, UnreadAt)>,
    as_read: AsRead,
    gone: u64,
    unopened: Vec<Unopened>,
}

impl Told {
    /// Counts what was read of a file, and gives on what it tells.
    fn read(&mut self, file: PathBuf, read: Read) -> app::intake::Told {
        self.as_read.add(&AsRead::of(&read));
        let Read {
            told,
            unread_at,
            gone,
            unopened,
            ..
        } = read;
        self.unread
            .extend(told.unread.iter().map(|one| one.why.clone()));
        let at = unread_at.into_iter().map(|at| (file.clone(), at));
        self.unread_at.extend(at);
        self.gone += u64::from(gone);
        self.unopened.extend(unopened);
        told
    }

    /// Counts what came of taking it in.
    fn taken(&mut self, taken: Taken, calls: New, subagents: u64) {
        let Taken {
            new,
            joined,
            again,
            same,
            differing,
        } = taken;
        self.calls.new += new;
        self.calls.joined += joined;
        self.calls.again += again + calls.more_records;
        self.calls.same += same;
        self.calls.differing += differing;
        self.new.add(calls);
        self.new.links += subagents;
    }

    fn say(&self, out: &mut impl Write) -> io::Result<()> {
        let (calls, new) = (&self.calls, &self.new);
        writeln!(
            out,
            "calls: {} new, {} held from the events, {} held already, {} held from another record",
            calls.new, calls.joined, calls.same, calls.again
        )?;
        writeln!(
            out,
            "of the calls added, those on which what was received differs: {}",
            calls.differing
        )?;
        for (what, count) in [
            ("links between calls", new.links),
            ("commits that tool calls made", new.commits),
            ("places calls were made in", new.sites),
            ("skills calls were made in", new.skills),
            ("places that tool calls worked on", new.worked),
        ] {
            writeln!(out, "{what}: {count} new")?;
        }
        writeln!(
            out,
            "lines still being written, left for the next import: {}",
            self.as_read.unfinished
        )?;
        writeln!(out, "records that could not be read: {}", self.unread.len())?;
        for why in &self.unread {
            writeln!(out, "  {why}")?;
        }
        for (file, UnreadAt { line, why }) in &self.unread_at {
            eprintln!(
                "tokenprobe: {}, line {line}, could not be read: {why}",
                file.display()
            );
        }
        let no_calls = self.as_read.no_calls().into_iter();
        let gone = [("files gone before they were read", self.gone)];
        let left_out = self.as_read.left_out().into_iter();
        let all = no_calls.chain(gone).chain(left_out);
        for (what, count) in all.chain(self.as_read.beside.each()) {
            writeln!(out, "{what}: {count}")?;
        }
        writeln!(
            out,
            "files and directories not read: {}",
            self.unopened.len()
        )?;
        for failed in &self.unopened {
            eprintln!(
                "tokenprobe: {} was not read: {}",
                failed.path.display(),
                failed.reason
            );
        }
        Ok(())
    }
}

/// How many facts were not held before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct New {
    /// What ties calls to one another: a tool call and the call that asked for it, a message to a
    /// subagent, the instruction a call answers, a notice, and what started a subagent.
    pub links: u64,
    /// The commits tool calls made. One that is told without its call, and is held as told with it, is
    /// new the first time: which call that is, the source does not say.
    pub commits: u64,
    /// The places calls were made in.
    pub sites: u64,
    /// The skills calls were made in.
    pub skills: u64,
    /// The places tool calls worked on.
    pub worked: u64,
    /// Records of a call that say something else than the first one its source has of it. The use
    /// case counts the call once.
    pub more_records: u64,
}

impl New {
    fn add(&mut self, other: New) {
        let New {
            links,
            commits,
            sites,
            skills,
            worked,
            more_records,
        } = other;
        self.links += links;
        self.commits += commits;
        self.sites += sites;
        self.skills += skills;
        self.worked += worked;
        self.more_records += more_records;
    }

    /// Counts what is told of a call beyond what is held of it, and of its tool calls without it.
    fn count(&mut self, told: &Call, held: &Call, unasked: &Unasked) {
        let records = told.statements().filter(|one| one.path() == CameBy::Record);
        let held_says: BTreeSet<_> = held.statements().collect();
        self.more_records +=
            count(records.filter(|one| !held_says.contains(one))).saturating_sub(1);
        self.sites += count(told.sites().difference(held.sites()));
        self.skills += count(told.runs_of_skills().difference(held.runs_of_skills()));
        self.links += count(told.notices().difference(held.notices()));
        for (of, answers) in told.every_answer() {
            let held = held.every_answer().get(of);
            let is_new = |one: &&_| held.is_none_or(|held| held.each().all(|held| held != *one));
            self.links += count(answers.each().filter(is_new));
        }
        let none = ToolUse::default();
        for (id, tool) in told.tool_calls() {
            let before = held.tool_calls().get(id);
            let held = before.unwrap_or(&none);
            let is_named = |tool: &ToolUse| tool.every_tool().each().next().is_some();
            // One the events told of is told more fully by the record, which names the tool.
            let tied = before.is_none() || (is_named(tool) && !is_named(held));
            self.links += u64::from(tied) + count(tool.messaged().difference(held.messaged()));
            self.worked += count(tool.places().difference(held.places()));
            let alone = unasked.tool_calls().get(id).unwrap_or(&none);
            self.commits += new_commits(tool, &[held, alone]);
        }
    }

    /// Counts what is told of tool calls that a run asked for beyond what is held so: a tool call
    /// it is first told of, a message to a subagent, and a place it worked on.
    fn count_asked(&mut self, told: &Unasked, held: &Unasked) {
        let none = ToolUse::default();
        for (id, tool) in told.tool_calls() {
            if tool.everywhere_asked().each().next().is_none() {
                continue;
            }
            let held = held.tool_calls().get(id).unwrap_or(&none);
            let is_new = held.everywhere_asked().each().next().is_none();
            self.links += u64::from(is_new) + count(tool.messaged().difference(held.messaged()));
            self.worked += count(tool.places().difference(held.places()));
        }
    }

    /// Counts what is told of tool calls without their call beyond what is held so.
    fn count_unasked(&mut self, told: &Unasked, held: &Unasked) {
        let none = ToolUse::default();
        for (id, tool) in told.tool_calls() {
            let held = held.tool_calls().get(id).unwrap_or(&none);
            self.commits += new_commits(tool, &[held]);
        }
    }
}

/// The sessions in which tool calls are told to have been asked for by a run.
fn asked_sessions(told: &Unasked) -> BTreeSet<SessionId> {
    let asked = told.tool_calls().values();
    let asked = asked.flat_map(|tool| tool.everywhere_asked().each());
    asked.map(|one| one.session.clone()).collect()
}

/// How many commits of a tool call are in none of what is held of it.
fn new_commits(told: &ToolUse, held: &[&ToolUse]) -> u64 {
    let is_held = |hash: &CommitHash| {
        held.iter()
            .any(|held| held.everything_made().contains_key(hash))
    };
    count(told.everything_made().keys().filter(|hash| !is_held(hash)))
}

fn count<T>(each: impl Iterator<Item = T>) -> u64 {
    each.map(|_| 1).sum()
}

/// The calls of a store, counting what is new of the facts one source tells. It stands between the
/// use case and the store, so no call is read again to count.
pub struct Counting<'a, C> {
    calls: &'a mut C,
    held: RefCell<BTreeMap<CallId, Call>>,
    /// What was new.
    pub new: New,
}

impl<C> Counting<'_, C> {
    pub fn of(calls: &mut C) -> Counting<'_, C> {
        Counting {
            calls,
            held: RefCell::default(),
            new: New::default(),
        }
    }
}

impl<C: CallRepository> CallRepository for Counting<'_, C> {
    fn held(&self, ids: &BTreeSet<CallId>) -> Result<Vec<Call>, RepositoryFailed> {
        let held = self.calls.held(ids)?;
        let each = held.iter().map(|call| (call.id().clone(), call.clone()));
        self.held.borrow_mut().extend(each);
        Ok(held)
    }

    fn take(
        &mut self,
        calls: Vec<Call>,
        unasked: Unasked,
        strands: Vec<Strand>,
        unread: Vec<Unread>,
        read_since: BTreeSet<Digest>,
        seen: BTreeSet<Sighting>,
    ) -> Result<(), RepositoryFailed> {
        let mut new = New::default();
        let mut tools = calls.iter().flat_map(|call| call.tool_calls().values());
        let tells_commits =
            !unasked.is_empty() || tools.any(|tool| !tool.everything_made().is_empty());
        let alone = if tells_commits {
            self.calls.unasked()?
        } else {
            Unasked::default()
        };
        let held = self.held.borrow();
        for call in &calls {
            match held.get(call.id()) {
                Some(held) => new.count(call, held, &alone),
                None => new.count(call, &Call::named(call.id().clone()), &alone),
            }
        }
        drop(held);
        new.count_unasked(&unasked, &alone);
        let sessions = asked_sessions(&unasked);
        if !sessions.is_empty() {
            new.count_asked(&unasked, &self.calls.asked_in(&sessions)?);
        }
        self.calls
            .take(calls, unasked, strands, unread, read_since, seen)?;
        self.new.add(new);
        Ok(())
    }

    fn seen_in(
        &self,
        sessions: &BTreeSet<SessionId>,
    ) -> Result<BTreeSet<Sighting>, RepositoryFailed> {
        self.calls.seen_in(sessions)
    }

    fn sessions(&self) -> Result<BTreeSet<SessionId>, RepositoryFailed> {
        self.calls.sessions()
    }

    fn strands(&self, sessions: &BTreeSet<SessionId>) -> Result<Vec<Strand>, RepositoryFailed> {
        self.calls.strands(sessions)
    }

    fn prompts_since(
        &self,
        session: &SessionId,
        at: Moment,
    ) -> Result<Vec<PromptId>, RepositoryFailed> {
        self.calls.prompts_since(session, at)
    }

    fn made_in(
        &self,
        session: &SessionId,
        prompt: &PromptId,
    ) -> Result<(Vec<Call>, Unasked), RepositoryFailed> {
        self.calls.made_in(session, prompt)
    }

    fn shared(&self) -> Result<Vec<Family>, RepositoryFailed> {
        self.calls.shared()
    }

    fn of_sessions(&self, sessions: &BTreeSet<SessionId>) -> Result<Vec<Call>, RepositoryFailed> {
        self.calls.of_sessions(sessions)
    }

    fn only_named(&self) -> Result<BTreeSet<CallId>, RepositoryFailed> {
        self.calls.only_named()
    }

    fn asked_in(&self, sessions: &BTreeSet<SessionId>) -> Result<Unasked, RepositoryFailed> {
        self.calls.asked_in(sessions)
    }

    fn unasked(&self) -> Result<Unasked, RepositoryFailed> {
        self.calls.unasked()
    }

    fn unread(&self) -> Result<Vec<Unread>, RepositoryFailed> {
        self.calls.unread()
    }
}

/// The subagents of a store, counting those that something new is told of.
pub struct CountingSubagents<'a, S> {
    subagents: &'a mut S,
    /// How many there were.
    pub new: u64,
}

impl<S> CountingSubagents<'_, S> {
    pub fn of(subagents: &mut S) -> CountingSubagents<'_, S> {
        CountingSubagents { subagents, new: 0 }
    }
}

impl<S: SubagentRepository> SubagentRepository for CountingSubagents<'_, S> {
    fn take(&mut self, subagents: Vec<Subagent>) -> Result<(), RepositoryFailed> {
        let sessions = subagents
            .iter()
            .map(|one| one.key().session.clone())
            .collect();
        let held = self.subagents.of_sessions(&sessions)?;
        let held: BTreeMap<&AgentKey, &Subagent> =
            held.iter().map(|one| (one.key(), one)).collect();
        let is_new = |told: &&Subagent| {
            held.get(told.key()).is_none_or(|held| {
                let mut whole = (*held).clone();
                whole.join((*told).clone());
                whole != **held
            })
        };
        let new = count(subagents.iter().filter(is_new));
        self.subagents.take(subagents)?;
        self.new += new;
        Ok(())
    }

    fn of_sessions(
        &self,
        sessions: &BTreeSet<SessionId>,
    ) -> Result<Vec<Subagent>, RepositoryFailed> {
        self.subagents.of_sessions(sessions)
    }
}
