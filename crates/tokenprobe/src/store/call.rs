//! The calls, each a union of what was told of it: `call.db`.
//!
//! ```text
//! Call ─> its facts ─> a row for each, held once ─┐
//! Call ─> its facts ─> a row for each, held once ─┴─> all rows of an id ─> Call
//! ```
//!
//! To take a call in is to add the rows that are not held, so nothing is read before, and the order
//! and the number of times change nothing. What is told of a tool call beside the call that asked for
//! it (`unasked`) is a row of its own, whether that call is held or not.
//!
//! What is told of the calls of a client that is named is in tables of its own (`client_statement`),
//! and so is what is told with the run that asked for a tool call (`asked_in`, `asked_did`) or with the
//! go of a subagent (`in_turn`). `statement` alone says into which of the two a call goes. A question
//! that leads from a session, a prompt or a call to the others asks both.
//!
//! What is told by strands is in `strand`, `strand_step`, `made_on` and `asked_on`, as told. A
//! question that leads from a session asks them too: a strand ties the sessions it names.
//!
//! What was looked at of a place is in `seen` and, before a model call, in `called_at`.
//!
//! An input that could not be read stays in `unread`. That it was read since is a row of `read_since`,
//! and one that has it is told no more, in whatever order the two came.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Row};
use tokenprobe_core::domain::call::{
    Answers, AskedIn, AskedOn, Asker, CacheWriteSplit, Call, Client, How, Notice, OnStrand, Path,
    Ran, Run, Site, Source, Statement, Tokens, ToolUse, Unasked, Unread, WorkPlace,
};
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::scope::Family;
use tokenprobe_core::domain::seen::{Look, Say, Sighting, Stand, StepNumber};
use tokenprobe_core::domain::strand::Strand;
use tokenprobe_core::domain::words::{
    AgentId, AgentKey, AgentName, BranchName, CallId, ClientName, CommitHash, Digest, Model,
    Moment, NotAWord, PromptId, ProviderName, Purpose, Reason, RepoName, ReportedCost, SessionId,
    SkillName, StrandId, ToolCallId, ToolName, TurnId, WorktreeName,
};
use tokenprobe_core::ports::{CallRepository, RepositoryFailed};

use crate::store::db::File;
use crate::store::fact::Fact;
use crate::store::failed::Fault;
use crate::store::followed::{self, Marking};
use crate::store::value::{insert, list, maybe, no, text, word};

/// The calls of a store. With a mark, what is taken in is what a session record told as it stood so,
/// and the mark is kept in the same write.
pub struct CallStore(pub(crate) File, pub(crate) Option<Marking>);

impl CallRepository for CallStore {
    fn held(&self, ids: &BTreeSet<CallId>) -> Result<Vec<Call>, RepositoryFailed> {
        let held = self
            .0
            .read_on(|db| read(db, ids.iter().map(CallId::as_str)))?;
        Ok(held.unwrap_or_default())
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
        let tells_nothing =
            calls.is_empty() && unasked.is_empty() && strands.is_empty() && seen.is_empty();
        // That a record told nothing up to there is to be known, too.
        let is_marked = self.1.is_some();
        if tells_nothing && unread.is_empty() && read_since.is_empty() && !is_marked {
            return self.0.let_go();
        }
        self.0.write(|db| {
            each_fact(&calls, &unasked, &strands, &unread, &mut |fact| {
                fact.keep(db)
            })?;
            seen.iter()
                .try_for_each(|one| sighting_fact(one).keep(db))?;
            read_since
                .iter()
                .try_for_each(|digest| insert(db, "read_since", vec![("digest", text(digest))]))?;
            self.1.iter().try_for_each(|mark| followed::keep(db, mark))
        })
    }

    fn strands(&self, sessions: &BTreeSet<SessionId>) -> Result<Vec<Strand>, RepositoryFailed> {
        let strands = self
            .0
            .read_on(|db| read_strands_in(db, sessions.iter().map(SessionId::as_str)))?;
        Ok(strands.unwrap_or_default())
    }

    fn seen_in(
        &self,
        sessions: &BTreeSet<SessionId>,
    ) -> Result<BTreeSet<Sighting>, RepositoryFailed> {
        let seen = self
            .0
            .read_on(|db| read_seen(db, sessions.iter().map(SessionId::as_str)))?;
        Ok(seen.unwrap_or_default())
    }

    fn sessions(&self) -> Result<BTreeSet<SessionId>, RepositoryFailed> {
        let sessions = self.0.read_on(|db| {
            let mut read = db.prepare(
                "SELECT session FROM statement UNION SELECT session FROM client_statement
                 UNION SELECT session FROM asked_in
                 UNION SELECT root FROM strand WHERE root IS NOT NULL
                 UNION SELECT own FROM strand WHERE own IS NOT NULL",
            )?;
            let sessions = read.query_map([], |row| row.get::<_, String>(0))?;
            sessions
                .map(|session| word(session?, SessionId::kept))
                .collect()
        })?;
        Ok(sessions.unwrap_or_default())
    }

    fn prompts_since(
        &self,
        session: &SessionId,
        at: Moment,
    ) -> Result<Vec<PromptId>, RepositoryFailed> {
        let prompts = self.0.read_on(|db| {
            let mut read = db.prepare_cached(PROMPTS_SINCE)?;
            let prompts = read.query_map((session.as_str(), at.nanos()), |row| {
                row.get::<_, String>(0)
            })?;
            prompts
                .map(|prompt| word(prompt?, PromptId::kept))
                .collect()
        })?;
        Ok(prompts.unwrap_or_default())
    }

    fn made_in(
        &self,
        session: &SessionId,
        prompt: &PromptId,
    ) -> Result<(Vec<Call>, Unasked), RepositoryFailed> {
        let made = self.0.read_on(|db| {
            let mut read_ids = db.prepare_cached(MADE_IN)?;
            let of = (session.as_str(), prompt.as_str());
            let ids = read_ids.query_map(of, |row| row.get::<_, String>(0))?;
            let ids = ids.collect::<Result<Vec<_>, _>>()?;
            let calls = read(db, ids.iter().map(String::as_str))?;
            Ok((calls, read_asked_on_go(db, session, prompt)?))
        })?;
        Ok(made.unwrap_or_default())
    }

    fn only_named(&self) -> Result<BTreeSet<CallId>, RepositoryFailed> {
        let ids = self.0.read_on(|db| {
            let mut read = db.prepare(
                "SELECT DISTINCT call FROM tool_use
                 WHERE NOT EXISTS (SELECT 1 FROM statement WHERE statement.call = tool_use.call)
                 AND NOT EXISTS (
                     SELECT 1 FROM client_statement WHERE client_statement.call = tool_use.call)",
            )?;
            let ids = read.query_map([], |row| row.get::<_, String>(0))?;
            ids.map(|id| word(id?, CallId::kept)).collect()
        })?;
        Ok(ids.unwrap_or_default())
    }

    fn shared(&self) -> Result<Vec<Family>, RepositoryFailed> {
        let shared = self.0.read_on(|db| {
            // Many calls are told in the same sessions.
            let mut shared = BTreeSet::new();
            // What ties, and then a session or, of a call that is in none, the call.
            for query in [
                "WITH tied (call) AS (
                     SELECT call FROM statement GROUP BY call HAVING COUNT(DISTINCT session) > 1
                     UNION
                     SELECT call FROM client_statement GROUP BY call
                     HAVING COUNT(DISTINCT session) > 1
                     UNION
                     SELECT call FROM client_statement JOIN statement USING (call))
                 SELECT call, session, NULL FROM statement WHERE call IN (SELECT call FROM tied)
                 UNION
                 SELECT call, session, NULL FROM client_statement
                 WHERE call IN (SELECT call FROM tied)",
                // A session that is gone on with elsewhere is noticed there of what it began.
                "SELECT hex(notice.said), statement.session, NULL
                 FROM notice JOIN statement USING (call)
                 UNION
                 SELECT hex(notice.said), client_statement.session, NULL
                 FROM notice JOIN client_statement USING (call)
                 UNION
                 SELECT hex(notice.said), statement.session, NULL
                 FROM notice JOIN tool_use USING (tool_call)
                 JOIN statement ON statement.call = tool_use.call
                 UNION
                 SELECT hex(notice.said), client_statement.session, NULL
                 FROM notice JOIN tool_use USING (tool_call)
                 JOIN client_statement ON client_statement.call = tool_use.call
                 UNION
                 SELECT hex(notice.said), asked_in.session, NULL
                 FROM notice JOIN asked_in USING (tool_call)",
                // `asked` has the sessions of the runs that asked for a tool call by no call that
                // is said: those that are told, and those of the strand it was asked for on.
                "WITH asked (tool_call, session) AS (
                     SELECT tool_call, session FROM asked_in
                     UNION
                     SELECT asked_on.tool_call, strand.root
                     FROM asked_on JOIN strand ON strand.strand = asked_on.strand
                     WHERE strand.root IS NOT NULL
                     UNION
                     SELECT asked_on.tool_call, strand.own
                     FROM asked_on JOIN strand ON strand.strand = asked_on.strand
                     WHERE strand.own IS NOT NULL),
                 tied (tool_call) AS (
                     SELECT tool_call FROM tool_use GROUP BY tool_call
                     HAVING COUNT(DISTINCT call) > 1
                     UNION
                     SELECT tool_call FROM asked GROUP BY tool_call
                     HAVING COUNT(DISTINCT session) > 1
                     UNION
                     SELECT tool_call FROM asked JOIN tool_use USING (tool_call))
                 SELECT tool_use.tool_call, statement.session, NULL
                 FROM tool_use JOIN statement ON statement.call = tool_use.call
                 WHERE tool_use.tool_call IN (SELECT tool_call FROM tied)
                 UNION
                 SELECT tool_use.tool_call, client_statement.session, NULL
                 FROM tool_use JOIN client_statement ON client_statement.call = tool_use.call
                 WHERE tool_use.tool_call IN (SELECT tool_call FROM tied)
                 UNION
                 SELECT tool_call, NULL, call FROM tool_use
                 WHERE tool_call IN (SELECT tool_call FROM tied)
                 AND NOT EXISTS (SELECT 1 FROM statement WHERE statement.call = tool_use.call)
                 AND NOT EXISTS (
                     SELECT 1 FROM client_statement WHERE client_statement.call = tool_use.call)
                 UNION
                 SELECT tool_call, session, NULL FROM asked
                 WHERE tool_call IN (SELECT tool_call FROM tied)",
                // A strand ties the session all of it is of with the one it has alone.
                "SELECT strand, root, NULL FROM strand WHERE root IS NOT NULL
                 UNION
                 SELECT strand, own, NULL FROM strand WHERE own IS NOT NULL",
                // Two tool calls that are known by one id are looked at together.
                "SELECT asked_did.known_as, strand.root, NULL
                 FROM asked_did JOIN asked_on ON asked_on.tool_call = asked_did.tool_call
                 JOIN strand ON strand.strand = asked_on.strand
                 WHERE asked_did.known_as IS NOT NULL AND strand.root IS NOT NULL
                 UNION
                 SELECT asked_did.known_as, strand.own, NULL
                 FROM asked_did JOIN asked_on ON asked_on.tool_call = asked_did.tool_call
                 JOIN strand ON strand.strand = asked_on.strand
                 WHERE asked_did.known_as IS NOT NULL AND strand.own IS NOT NULL",
            ] {
                let mut read = db.prepare(query)?;
                let mut rows = read.query([])?;
                let mut each: BTreeMap<String, Family> = BTreeMap::new();
                while let Some(row) = rows.next()? {
                    let one = each.entry(row.get(0)?).or_default();
                    match maybe(row.get::<_, Option<String>>(1)?, SessionId::kept)? {
                        Some(session) => {
                            one.sessions.insert(session);
                        }
                        None => {
                            let call = word(row.get::<_, String>(2)?, CallId::kept)?;
                            one.only_named.insert(call);
                        }
                    }
                }
                let ties = |one: &Family| one.sessions.len() + one.only_named.len() > 1;
                shared.extend(each.into_values().filter(ties));
            }
            Ok(shared.into_iter().collect())
        })?;
        Ok(shared.unwrap_or_default())
    }

    fn of_sessions(&self, sessions: &BTreeSet<SessionId>) -> Result<Vec<Call>, RepositoryFailed> {
        let calls = self.0.read_on(|db| {
            let sessions = list(sessions.iter().map(SessionId::as_str))?;
            let mut read_ids = db.prepare_cached(
                "SELECT call FROM statement WHERE session IN (SELECT value FROM json_each(?1))
                 UNION
                 SELECT call FROM client_statement
                 WHERE session IN (SELECT value FROM json_each(?1))",
            )?;
            let ids = read_ids.query_map([sessions], |row| row.get::<_, String>(0))?;
            let ids = ids.collect::<Result<Vec<_>, _>>()?;
            read(db, ids.iter().map(String::as_str))
        })?;
        Ok(calls.unwrap_or_default())
    }

    fn asked_in(&self, sessions: &BTreeSet<SessionId>) -> Result<Unasked, RepositoryFailed> {
        let asked = self
            .0
            .read_on(|db| read_asked_in(db, sessions.iter().map(SessionId::as_str)))?;
        Ok(asked.unwrap_or_default())
    }

    fn unasked(&self) -> Result<Unasked, RepositoryFailed> {
        let unasked = self.0.read_on(read_unasked)?;
        Ok(unasked.unwrap_or_default())
    }

    fn unread(&self) -> Result<Vec<Unread>, RepositoryFailed> {
        let unread = self.0.read_on(read_unread)?;
        Ok(unread.unwrap_or_default())
    }
}

/// The prompts the session itself made a call in at a moment or later, the last one first. The index of
/// each table is named, so that no way through the calls of other sessions is ever taken.
const PROMPTS_SINCE: &str = "SELECT prompt FROM (
         SELECT prompt, at_unix_nanos FROM statement INDEXED BY statement_in
         WHERE session = ?1 AND agent IS NULL AND prompt IS NOT NULL AND at_unix_nanos >= ?2
         UNION ALL
         SELECT prompt, at_unix_nanos FROM client_statement INDEXED BY client_statement_in
         WHERE session = ?1 AND agent IS NULL AND prompt IS NOT NULL AND at_unix_nanos >= ?2
         UNION ALL
         SELECT made_on.turn, at_unix_nanos FROM client_statement INDEXED BY client_statement_in
         JOIN made_on ON made_on.call = client_statement.call
         WHERE session = ?1 AND agent IS NULL AND prompt IS NULL AND at_unix_nanos >= ?2
         AND made_on.turn IS NOT NULL)
     GROUP BY prompt ORDER BY MAX(at_unix_nanos) DESC, prompt";

/// The calls the session itself made in a prompt, and in a go of a strand that can be one, by the same
/// indexes.
const MADE_IN: &str = "SELECT call FROM statement INDEXED BY statement_in
     WHERE session = ?1 AND prompt = ?2 AND agent IS NULL
     UNION
     SELECT call FROM client_statement INDEXED BY client_statement_in
     WHERE session = ?1 AND prompt = ?2 AND agent IS NULL
     UNION
     SELECT client_statement.call FROM client_statement INDEXED BY client_statement_in
     JOIN made_on ON made_on.call = client_statement.call
     WHERE session = ?1 AND prompt IS NULL AND agent IS NULL AND made_on.turn = ?2";

/// What is told of the tool calls asked for on a strand of the session, in a go of it.
fn read_asked_on_go(db: &Connection, session: &SessionId, go: &PromptId) -> Result<Unasked, Fault> {
    let mut all = Unasked::default();
    let mut read = db.prepare_cached(&format!(
        "{ASKED_ON} WHERE strand IN (SELECT strand FROM strand WHERE own = ?1) AND turn = ?2"
    ))?;
    let mut rows = read.query((session.as_str(), go.as_str()))?;
    while let Some(row) = rows.next()? {
        tell_asked_on(&mut all, row)?;
    }
    tell_all_did(db, &mut all)?;
    Ok(all)
}

/// Takes in what is told of the tool calls that are told of here.
fn tell_all_did(db: &Connection, all: &mut Unasked) -> Result<(), Fault> {
    let ids = list(all.tool_calls().keys().map(ToolCallId::as_str))?;
    let mut read = db.prepare_cached(&format!(
        "{ASKED_DID} WHERE tool_call IN (SELECT value FROM json_each(?1))"
    ))?;
    let mut rows = read.query([&ids])?;
    while let Some(row) = rows.next()? {
        tell_did(all, row)?;
    }
    Ok(())
}

/// Where tool calls were asked for by a run, by no call that is said. [`tell_asked`] reads a row.
const ASKED_IN: &str = "SELECT tool_call, session, client, agent, turn FROM asked_in";
/// What is told of such tool calls. [`tell_did`] reads a row.
const ASKED_DID: &str = "SELECT tool_call, tool, worktree, repo, sent_to, known_as FROM asked_did";
/// Where tool calls were asked for on a strand. [`tell_asked_on`] reads a row.
const ASKED_ON: &str = "SELECT tool_call, strand, turn, client FROM asked_on";
/// What is told of strands. [`read_strands`] reads a row.
const STRANDS: &str = "SELECT strand, root, own FROM strand";
/// What is told of the steps of strands. [`strands_of`] reads a row.
const STEPS: &str = "SELECT strand, step, turn FROM strand_step";

/// The strands that are said to be of one of these sessions, or to have it alone, each with all that
/// is told of it.
fn read_strands_in<'a>(
    db: &Connection,
    sessions: impl Iterator<Item = &'a str>,
) -> Result<Vec<Strand>, Fault> {
    let sessions = list(sessions)?;
    let of_them = "WHERE strand IN (
             SELECT strand FROM strand WHERE root IN (SELECT value FROM json_each(?1))
             UNION
             SELECT strand FROM strand WHERE own IN (SELECT value FROM json_each(?1)))";
    strands_of(db, of_them, &[sessions])
}

/// Every strand, for one who holds little.
pub(crate) fn read_strands(db: &Connection) -> Result<Vec<Strand>, Fault> {
    strands_of(db, "", &[])
}

/// The strands `wanted` picks, by what is told of them and of their steps.
fn strands_of(db: &Connection, wanted: &str, with: &[String]) -> Result<Vec<Strand>, Fault> {
    let mut read = db.prepare_cached(&format!("{STRANDS} {wanted}"))?;
    let mut rows = read.query(rusqlite::params_from_iter(with))?;
    let mut strands: BTreeMap<StrandId, Strand> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let id = word(row.get::<_, String>(0)?, StrandId::kept)?;
        let strand = strands
            .entry(id.clone())
            .or_insert_with(|| Strand::named(id));
        if let Some(root) = maybe(row.get::<_, Option<String>>(1)?, SessionId::kept)? {
            strand.is_of(root);
        }
        if let Some(own) = maybe(row.get::<_, Option<String>>(2)?, SessionId::kept)? {
            strand.is_known_as(own);
        }
    }
    let mut read = db.prepare_cached(&format!("{STEPS} {wanted}"))?;
    let mut rows = read.query(rusqlite::params_from_iter(with))?;
    while let Some(row) = rows.next()? {
        let id = word(row.get::<_, String>(0)?, StrandId::kept)?;
        let step = row.get::<_, i64>(1)?.cast_unsigned();
        let turn = word(row.get::<_, String>(2)?, TurnId::kept)?;
        let strand = strands
            .entry(id.clone())
            .or_insert_with(|| Strand::named(id));
        strand.has_step(StepNumber::counted_from_zero(step), turn);
    }
    Ok(strands.into_values().collect())
}

/// What is told of the tool calls that a run of these sessions asked for, or that were asked for on a
/// strand of these sessions, but for their commits.
fn read_asked_in<'a>(
    db: &Connection,
    sessions: impl Iterator<Item = &'a str>,
) -> Result<Unasked, Fault> {
    let sessions = list(sessions)?;
    let mut all = Unasked::default();
    let mut read = db.prepare_cached(&format!(
        "{ASKED_IN} WHERE session IN (SELECT value FROM json_each(?1))"
    ))?;
    let mut rows = read.query([&sessions])?;
    while let Some(row) = rows.next()? {
        tell_asked(&mut all, row)?;
    }
    let mut read = db.prepare_cached(&format!(
        "{ASKED_ON} WHERE strand IN (
             SELECT strand FROM strand WHERE root IN (SELECT value FROM json_each(?1))
             UNION
             SELECT strand FROM strand WHERE own IN (SELECT value FROM json_each(?1)))"
    ))?;
    let mut rows = read.query([&sessions])?;
    while let Some(row) = rows.next()? {
        tell_asked_on(&mut all, row)?;
    }
    tell_all_did(db, &mut all)?;
    Ok(all)
}

/// How one row is told of a tool call without the call that asked for it.
type TellBeside = fn(&mut Unasked, &Row) -> Result<(), Fault>;

/// Everything there is of tool calls without the call that asked for them, for one who holds little.
pub(crate) fn read_beside(db: &Connection) -> Result<Unasked, Fault> {
    let mut all = read_unasked(db)?;
    let each: [(&str, TellBeside); 3] = [
        (ASKED_IN, tell_asked),
        (ASKED_ON, tell_asked_on),
        (ASKED_DID, tell_did),
    ];
    for (query, tell) in each {
        let mut read = db.prepare_cached(query)?;
        let mut rows = read.query([])?;
        while let Some(row) = rows.next()? {
            tell(&mut all, row)?;
        }
    }
    Ok(all)
}

fn tell_asked(all: &mut Unasked, row: &Row) -> Result<(), Fault> {
    let turn: String = row.get(4)?;
    let by = match maybe(row.get::<_, Option<String>>(3)?, AgentId::kept)? {
        None => Asker::Main(word(turn, PromptId::kept)?),
        Some(id) => Asker::Agent {
            id,
            turn: word(turn, TurnId::kept)?,
        },
    };
    let asked = AskedIn {
        session: word(row.get::<_, String>(1)?, SessionId::kept)?,
        client: maybe(row.get::<_, Option<String>>(2)?, ClientName::kept)?,
        by,
    };
    all.asked_in(word(row.get::<_, String>(0)?, ToolCallId::kept)?, asked);
    Ok(())
}

fn tell_asked_on(all: &mut Unasked, row: &Row) -> Result<(), Fault> {
    let on = OnStrand {
        strand: word(row.get::<_, String>(1)?, StrandId::kept)?,
        turn: word(row.get::<_, String>(2)?, TurnId::kept)?,
    };
    let client = maybe(row.get::<_, Option<String>>(3)?, ClientName::kept)?;
    let id = word(row.get::<_, String>(0)?, ToolCallId::kept)?;
    all.asked_on(id, AskedOn { on, client });
    Ok(())
}

/// A row that tells none of the four things, or two of them, is a value that is none of its kind.
fn tell_did(all: &mut Unasked, row: &Row) -> Result<(), Fault> {
    let tool = maybe(row.get::<_, Option<String>>(1)?, ToolName::kept)?;
    let worktree = maybe(row.get::<_, Option<String>>(2)?, WorktreeName::kept)?;
    let repo = maybe(row.get::<_, Option<String>>(3)?, RepoName::kept)?;
    let to = maybe(row.get::<_, Option<String>>(4)?, AgentId::kept)?;
    let name = maybe(row.get::<_, Option<String>>(5)?, ToolCallId::kept)?;
    let of = all.tells_of(word(row.get::<_, String>(0)?, ToolCallId::kept)?);
    match (tool, WorkPlace::of(repo, worktree), to, name) {
        (Some(tool), None, None, None) => of.is_of(tool),
        (None, Some(place), None, None) => of.worked_on(place),
        (None, None, Some(to), None) => of.sent(to),
        (None, None, None, Some(name)) => of.known_as(name),
        (..) => return Err(no("fact of a tool call")(&"it does not tell one thing")),
    }
    Ok(())
}

/// The commits that are told of tool calls without the call that asked for them.
fn read_unasked(db: &Connection) -> Result<Unasked, Fault> {
    let mut read = db.prepare_cached("SELECT tool_call, hash, how FROM unasked")?;
    let mut rows = read.query([])?;
    let mut all = Unasked::default();
    while let Some(row) = rows.next()? {
        let (tool_call, hash, how) = commit(row, 0)?;
        all.made(tool_call, hash, how);
    }
    Ok(all)
}

/// The inputs that could not be read and were not read since, in the order of their digests.
pub(crate) fn read_unread(db: &Connection) -> Result<Vec<Unread>, Fault> {
    let mut read = db.prepare_cached(
        "SELECT digest, size, path, why, at_unix_nanos FROM unread
         WHERE NOT EXISTS (SELECT 1 FROM read_since WHERE read_since.digest = unread.digest)
         ORDER BY digest",
    )?;
    let mut rows = read.query([])?;
    let mut each = Vec::new();
    while let Some(row) = rows.next()? {
        each.push(Unread {
            digest: word(row.get::<_, String>(0)?, Digest::kept)?,
            size: row.get::<_, i64>(1)?.cast_unsigned(),
            path: path(&row.get::<_, String>(2)?)?,
            why: word(row.get::<_, String>(3)?, Reason::kept)?,
            at: Moment::at(row.get(4)?),
        });
    }
    Ok(each)
}

/// Keeps an input that could not be read; the same one again is held already.
pub(crate) fn keep_unread(db: &Connection, unread: &Unread) -> Result<(), Fault> {
    not_read(unread).keep(db)
}

/// Gives every fact of what is told of calls.
pub(crate) fn each_fact(
    calls: &[Call],
    unasked: &Unasked,
    strands: &[Strand],
    unread: &[Unread],
    give: &mut impl FnMut(Fact) -> Result<(), Fault>,
) -> Result<(), Fault> {
    for call in calls {
        each_of(call, give)?;
    }
    for one in strands {
        for root in one.every_root().each() {
            give(strand(one.id(), Some(root), None))?;
        }
        for own in one.every_own().each() {
            give(strand(one.id(), None, Some(own)))?;
        }
        for (step, turns) in one.every_step() {
            for turn in turns.each() {
                give(Fact::StrandStep {
                    strand: one.id().to_string(),
                    step: step.number(),
                    turn: turn.to_string(),
                })?;
            }
        }
    }
    for (tool_call, of) in unasked.tool_calls() {
        for (hash, how) in each_made(of) {
            give(made_unasked(tool_call, hash, how))?;
        }
        for one in of.everywhere_asked().each() {
            give(asked_in(tool_call, one))?;
        }
        for one in of.every_strand().each() {
            give(asked_on(tool_call, one))?;
        }
        for name in of.every_name().each() {
            give(did(tool_call, Did::KnownAs(name)))?;
        }
        for tool in of.every_tool().each() {
            give(did(tool_call, Did::IsOf(tool)))?;
        }
        for place in of.places() {
            give(did(tool_call, Did::WorkedOn(place)))?;
        }
        for to in of.messaged() {
            give(did(tool_call, Did::Sent(to)))?;
        }
    }
    unread.iter().try_for_each(|unread| give(not_read(unread)))
}

/// Gives every fact of a call.
fn each_of(call: &Call, give: &mut impl FnMut(Fact) -> Result<(), Fault>) -> Result<(), Fault> {
    let id = call.id();
    for one in call.statements() {
        give(statement(id, one))?;
    }
    for one in call.every_strand().each() {
        give(made_on(id, one.as_ref()))?;
    }
    for (of, answers) in call.every_answer() {
        for one in answers.each() {
            give(answer(id, of, one))?;
        }
    }
    for one in call.sites() {
        give(site(id, one))?;
    }
    for ran in call.runs_of_skills() {
        give(skill(id, ran))?;
    }
    for one in call.notices() {
        give(notice(id, one))?;
    }
    for (tool_call, of) in call.tool_calls() {
        give(tool_use(id, tool_call, None))?;
        for tool in of.every_tool().each() {
            give(tool_use(id, tool_call, Some(tool)))?;
        }
        for (hash, how) in each_made(of) {
            give(made(id, tool_call, hash, how))?;
        }
        for place in of.places() {
            give(worked_on(id, tool_call, place))?;
        }
        for to in of.messaged() {
            give(sent(id, tool_call, to))?;
        }
    }
    Ok(())
}

/// Every commit a tool call made, without the way it is said to have come about and with each.
fn each_made(of: &ToolUse) -> impl Iterator<Item = (&CommitHash, Option<How>)> {
    of.everything_made().iter().flat_map(|(hash, how)| {
        let ways = how.each().map(|how| Some(*how));
        std::iter::once(None)
            .chain(ways)
            .map(move |how| (hash, how))
    })
}

fn path(text: &str) -> Result<Path, Fault> {
    Path::of_word(text).ok_or_else(|| no("path")(&text))
}

/// A word that may be absent, as a fact holds it.
fn maybe_text(word: Option<impl ToString>) -> Option<String> {
    word.map(|word| word.to_string())
}

/// What is said of a call, as a fact. It is of one table or of the other, by whether a client is named,
/// and this is the one place that says so.
pub(crate) fn statement(call: &CallId, said: &Statement) -> Fact {
    let (agent, name) = match &said.run {
        Run::Main => (None, None),
        Run::Agent { id, name } => (Some(id), name.as_ref()),
    };
    let split = said.tokens.cache_write_split;
    let call = call.to_string();
    let path = said.path().word().to_string();
    let session = said.session.to_string();
    let (agent, agent_name) = (maybe_text(agent), maybe_text(name));
    let prompt = maybe_text(said.prompt.as_ref());
    let model = maybe_text(said.model.as_ref());
    let purpose = maybe_text(said.purpose());
    let at_unix_nanos = said.at.map(|at| at.nanos());
    let reported_cost = maybe_text(said.cost());
    let Tokens {
        input,
        output,
        cache_read,
        cache_write,
        cache_write_split: _,
    } = said.tokens;
    let five_minutes = split.map(|split| split.five_minutes);
    let one_hour = split.map(|split| split.one_hour);
    match &said.client {
        None => Fact::Statement {
            call,
            path,
            session,
            agent,
            agent_name,
            prompt,
            model,
            purpose,
            at_unix_nanos,
            reported_cost,
            input,
            output,
            cache_read,
            cache_write,
            five_minutes,
            one_hour,
        },
        Some(client) => Fact::ClientStatement {
            call,
            path,
            session,
            agent,
            agent_name,
            prompt,
            model,
            purpose,
            at_unix_nanos,
            reported_cost,
            input,
            output,
            cache_read,
            cache_write,
            five_minutes,
            one_hour,
            client: client.name.to_string(),
            provider: maybe_text(client.provider.as_ref()),
        },
    }
}

/// Where a tool call was asked for, by no call that is said.
fn asked_in(id: &ToolCallId, asked: &AskedIn) -> Fact {
    let (agent, turn) = match &asked.by {
        Asker::Main(prompt) => (None, prompt.to_string()),
        Asker::Agent { id, turn } => (Some(id), turn.to_string()),
    };
    Fact::AskedIn {
        session: asked.session.to_string(),
        tool_call: id.to_string(),
        client: maybe_text(asked.client.as_ref()),
        agent: maybe_text(agent),
        turn,
    }
}

/// One thing that is told of a strand.
fn strand(id: &StrandId, root: Option<&SessionId>, own: Option<&SessionId>) -> Fact {
    Fact::Strand {
        strand: id.to_string(),
        root: maybe_text(root),
        own: maybe_text(own),
    }
}

/// The strand and the go of it a call was made on, or that none was named.
fn made_on(call: &CallId, on: Option<&OnStrand>) -> Fact {
    Fact::MadeOn {
        call: call.to_string(),
        strand: maybe_text(on.map(|on| &on.strand)),
        turn: maybe_text(on.map(|on| &on.turn)),
    }
}

/// Where a tool call was asked for, by a strand.
fn asked_on(id: &ToolCallId, asked: &AskedOn) -> Fact {
    Fact::AskedOn {
        tool_call: id.to_string(),
        strand: asked.on.strand.to_string(),
        turn: asked.on.turn.to_string(),
        client: maybe_text(asked.client.as_ref()),
    }
}

/// One thing that is told of a tool call.
enum Did<'a> {
    IsOf(&'a ToolName),
    WorkedOn(&'a WorkPlace),
    Sent(&'a AgentId),
    KnownAs(&'a ToolCallId),
}

fn did(id: &ToolCallId, did: Did) -> Fact {
    let (tool, place, to, name) = match did {
        Did::IsOf(tool) => (Some(tool), None, None, None),
        Did::WorkedOn(place) => (None, Some(place), None, None),
        Did::Sent(to) => (None, None, Some(to), None),
        Did::KnownAs(name) => (None, None, None, Some(name)),
    };
    Fact::AskedDid {
        tool_call: id.to_string(),
        tool: maybe_text(tool),
        worktree: maybe_text(place.and_then(worktree_of)),
        repo: maybe_text(place.and_then(WorkPlace::repo)),
        sent_to: maybe_text(to),
        known_as: maybe_text(name),
    }
}

/// The worktree a place is, when it is one.
fn worktree_of(place: &WorkPlace) -> Option<&WorktreeName> {
    match place {
        WorkPlace::Worktree(named) => Some(&named.name),
        WorkPlace::Repo(_) => None,
    }
}

pub(crate) fn answer(call: &CallId, of: &AgentKey, answers: &Answers) -> Fact {
    let (kind, prompt, other) = match answers {
        Answers::OfTurn(turn) => {
            return Fact::InTurn {
                call: call.to_string(),
                session: of.session.to_string(),
                agent: of.agent.to_string(),
                turn: turn.to_string(),
            };
        }
        Answers::Opening => ("opening", None, None),
        Answers::Later(prompt) => ("later", prompt.as_ref(), None),
        Answers::OtherAgent(id) => ("other_agent", None, Some(id)),
        Answers::Copied => ("copied", None, None),
        Answers::Untold => ("untold", None, None),
    };
    Fact::Answer {
        call: call.to_string(),
        session: of.session.to_string(),
        agent: of.agent.to_string(),
        answers: kind.to_string(),
        prompt: maybe_text(prompt),
        other: maybe_text(other),
    }
}

pub(crate) fn site(call: &CallId, site: &Site) -> Fact {
    Fact::Site {
        call: call.to_string(),
        branch: maybe_text(site.branch.as_ref()),
        worktree: maybe_text(site.worktree.as_ref()),
        repo: maybe_text(site.repo.as_ref()),
    }
}

pub(crate) fn skill(call: &CallId, ran: &Ran) -> Fact {
    Fact::Skill {
        call: call.to_string(),
        skill: ran.name.to_string(),
        loaded_by: maybe_text(ran.by.as_ref()),
    }
}

pub(crate) fn notice(call: &CallId, notice: &Notice) -> Fact {
    Fact::Notice {
        call: call.to_string(),
        session: notice.session.to_string(),
        prompt: notice.prompt.to_string(),
        tool_call: notice.of.to_string(),
    }
}

pub(crate) fn tool_use(call: &CallId, id: &ToolCallId, tool: Option<&ToolName>) -> Fact {
    Fact::ToolUse {
        call: call.to_string(),
        tool_call: id.to_string(),
        tool: maybe_text(tool),
    }
}

fn not_read(unread: &Unread) -> Fact {
    Fact::Unread {
        digest: unread.digest.to_string(),
        size: unread.size,
        path: unread.path.word().to_string(),
        why: unread.why.to_string(),
        at_unix_nanos: unread.at.nanos(),
    }
}

/// The tool call, the hash and how the commit came about, which stand in a row from `column` on.
pub(crate) fn commit(
    row: &Row,
    column: usize,
) -> Result<(ToolCallId, CommitHash, Option<How>), Fault> {
    let how = |text: String| How::of_word(&text).ok_or_else(|| no("way a commit is made")(&text));
    Ok((
        word(row.get::<_, String>(column)?, ToolCallId::kept)?,
        word(row.get::<_, String>(column + 1)?, CommitHash::kept)?,
        row.get::<_, Option<String>>(column + 2)?
            .map(how)
            .transpose()?,
    ))
}

pub(crate) fn made(call: &CallId, id: &ToolCallId, hash: &CommitHash, how: Option<How>) -> Fact {
    Fact::Made {
        call: call.to_string(),
        tool_call: id.to_string(),
        hash: hash.to_string(),
        how: maybe_text(how.map(How::word)),
    }
}

/// A commit of a tool call of which it is not said which call asked for it.
pub(crate) fn made_unasked(id: &ToolCallId, hash: &CommitHash, how: Option<How>) -> Fact {
    Fact::Unasked {
        tool_call: id.to_string(),
        hash: hash.to_string(),
        how: maybe_text(how.map(How::word)),
    }
}

pub(crate) fn worked_on(call: &CallId, id: &ToolCallId, place: &WorkPlace) -> Fact {
    Fact::WorkedOn {
        call: call.to_string(),
        tool_call: id.to_string(),
        worktree: maybe_text(worktree_of(place)),
        repo: maybe_text(place.repo()),
    }
}

pub(crate) fn sent(call: &CallId, id: &ToolCallId, to: &AgentId) -> Fact {
    Fact::Sent {
        call: call.to_string(),
        tool_call: id.to_string(),
        agent: to.to_string(),
    }
}

/// The word of the column `look` for a tool call before it ran.
const ASKED: &str = "asked";
/// The word of the column `look` for a run at its end.
const ENDED: &str = "ended";

/// What was looked at, as a fact.
pub(crate) fn sighting_fact(one: &Sighting) -> Fact {
    let (head, branch) = columns_of(&one.stand.branch);
    let (tree, worktree) = columns_of(&one.stand.worktree);
    let (look, tool_call, within) = match &one.look {
        Look::Asked { tool_call, within } => (ASKED, Some(tool_call), within.as_ref()),
        Look::Ended(within) => (ENDED, None, Some(within)),
        // The run is not kept: the strands say it when the rows are made.
        Look::Called { own, step, .. } => {
            return Fact::CalledAt {
                session: one.session.to_string(),
                own: own.to_string(),
                step: step.number(),
                head,
                branch,
                tree,
                worktree,
                repo: maybe_text(one.stand.repo.as_ref()),
            };
        }
    };
    let (agent, prompt) = match within {
        Some(Placed::InAgent(id)) => (Some(id), None),
        Some(Placed::InPrompt(id)) => (None, Some(id)),
        None => (None, None),
    };
    Fact::Seen {
        session: one.session.to_string(),
        tool_call: maybe_text(tool_call),
        agent: maybe_text(agent),
        prompt: maybe_text(prompt),
        look: look.to_string(),
        head,
        branch,
        tree,
        worktree,
        repo: maybe_text(one.stand.repo.as_ref()),
    }
}

/// What is said of one thing of a place, as two columns hold it: that there is none, and the name.
fn columns_of(say: &Say<impl ToString>) -> (Option<String>, Option<String>) {
    match say {
        Say::Is(name) => (None, Some(name.to_string())),
        Say::Isnt => (Some(NONE.to_string()), None),
        Say::Unsaid => (None, None),
    }
}

/// The word of the column that says there is none.
const NONE: &str = "none";

/// What was looked at in these sessions.
pub(crate) fn read_seen<'a>(
    db: &Connection,
    sessions: impl Iterator<Item = &'a str>,
) -> Result<BTreeSet<Sighting>, Fault> {
    let sessions = list(sessions)?;
    let mut read = db.prepare_cached(
        "SELECT session, tool_call, agent, prompt, look, head, branch, tree, worktree, repo
         FROM seen WHERE session IN (SELECT value FROM json_each(?1))",
    )?;
    let mut rows = read.query([&sessions])?;
    let mut all = BTreeSet::new();
    while let Some(row) = rows.next()? {
        all.insert(sighting(row)?);
    }
    let mut read = db.prepare_cached(
        "SELECT session, own, step, head, branch, tree, worktree, repo
         FROM called_at WHERE session IN (SELECT value FROM json_each(?1))",
    )?;
    let mut rows = read.query([&sessions])?;
    while let Some(row) = rows.next()? {
        all.insert(called(row)?);
    }
    Ok(all)
}

/// One row of `called_at`.
fn called(row: &Row) -> Result<Sighting, Fault> {
    let look = Look::Called {
        own: word(row.get::<_, String>(1)?, SessionId::kept)?,
        step: StepNumber::counted_from_zero(row.get::<_, i64>(2)?.cast_unsigned()),
        within: None,
    };
    Ok(Sighting {
        session: word(row.get::<_, String>(0)?, SessionId::kept)?,
        look,
        stand: Stand {
            branch: said(row, 3, BranchName::kept)?,
            worktree: said(row, 5, WorktreeName::kept)?,
            repo: maybe(row.get::<_, Option<String>>(7)?, RepoName::kept)?,
        },
    })
}

/// One row of `seen`. Columns that do not go together are a value that is none of its kind.
fn sighting(row: &Row) -> Result<Sighting, Fault> {
    let tool_call = maybe(row.get::<_, Option<String>>(1)?, ToolCallId::kept)?;
    let agent = maybe(row.get::<_, Option<String>>(2)?, AgentId::kept)?;
    let prompt = maybe(row.get::<_, Option<String>>(3)?, PromptId::kept)?;
    let within = match (agent, prompt) {
        (Some(agent), None) => Some(Placed::InAgent(agent)),
        (None, Some(prompt)) => Some(Placed::InPrompt(prompt)),
        (None, None) => None,
        (Some(_), Some(_)) => return Err(no("sighting")(&"it has a prompt and a subagent")),
    };
    let look = match (row.get::<_, String>(4)?.as_str(), tool_call, within) {
        (ASKED, Some(tool_call), within) => Look::Asked { tool_call, within },
        (ENDED, None, Some(within)) => Look::Ended(within),
        (..) => return Err(no("sighting")(&"its look and its ids do not go together")),
    };
    Ok(Sighting {
        session: word(row.get::<_, String>(0)?, SessionId::kept)?,
        look,
        stand: Stand {
            branch: said(row, 5, BranchName::kept)?,
            worktree: said(row, 7, WorktreeName::kept)?,
            repo: maybe(row.get::<_, Option<String>>(9)?, RepoName::kept)?,
        },
    })
}

/// What two columns from `column` on say of one thing of a place.
fn said<T>(
    row: &Row,
    column: usize,
    made: impl Fn(&str) -> Result<T, NotAWord>,
) -> Result<Say<T>, Fault> {
    let none = row.get::<_, Option<String>>(column)?;
    let name = maybe(row.get::<_, Option<String>>(column + 1)?, made)?;
    match (none.as_deref(), name) {
        (None, Some(name)) => Ok(Say::Is(name)),
        (Some(NONE), None) => Ok(Say::Isnt),
        (None, None) => Ok(Say::Unsaid),
        (Some(other), _) => Err(no("sighting")(&other)),
    }
}

/// How one row of a table is told to the call it is of.
type Tell = fn(&mut Call, &Row) -> Result<(), Fault>;

/// Each table with the columns that are read of it.
const TABLES: [(&str, Tell); 12] = [
    (
        "path, session, agent, agent_name, prompt, model, purpose, at_unix_nanos, reported_cost, \
         input, output, cache_read, cache_write, five_minutes, one_hour FROM statement",
        |call, row| says(call, row, None),
    ),
    (
        "path, session, agent, agent_name, prompt, model, purpose, at_unix_nanos, reported_cost, \
         input, output, cache_read, cache_write, five_minutes, one_hour, client, provider \
         FROM client_statement",
        |call, row| {
            let client = Client {
                name: word(row.get::<_, String>(16)?, ClientName::kept)?,
                provider: maybe(row.get::<_, Option<String>>(17)?, ProviderName::kept)?,
            };
            says(call, row, Some(client))
        },
    ),
    ("strand, turn FROM made_on", |call, row| {
        let strand = maybe(row.get::<_, Option<String>>(1)?, StrandId::kept)?;
        let turn = maybe(row.get::<_, Option<String>>(2)?, TurnId::kept)?;
        call.made_on(match (strand, turn) {
            (Some(strand), Some(turn)) => Some(OnStrand { strand, turn }),
            (None, None) => None,
            (..) => return Err(no("strand of a call")(&"it has a strand or a go, not both")),
        });
        Ok(())
    }),
    ("session, agent, turn FROM in_turn", |call, row| {
        let of = AgentKey {
            session: word(row.get::<_, String>(1)?, SessionId::kept)?,
            agent: word(row.get::<_, String>(2)?, AgentId::kept)?,
        };
        let turn = word(row.get::<_, String>(3)?, TurnId::kept)?;
        call.answered(of, Answers::OfTurn(turn));
        Ok(())
    }),
    (
        "session, agent, answers, prompt, other FROM answer",
        |call, row| {
            let of = AgentKey {
                session: word(row.get::<_, String>(1)?, SessionId::kept)?,
                agent: word(row.get::<_, String>(2)?, AgentId::kept)?,
            };
            let answers = match row.get::<_, String>(3)?.as_str() {
                "opening" => Answers::Opening,
                "later" => Answers::Later(maybe(row.get::<_, Option<String>>(4)?, PromptId::kept)?),
                "other_agent" => {
                    Answers::OtherAgent(word(row.get::<_, String>(5)?, AgentId::kept)?)
                }
                "copied" => Answers::Copied,
                "untold" => Answers::Untold,
                other => return Err(no("answer")(&other)),
            };
            call.answered(of, answers);
            Ok(())
        },
    ),
    ("branch, worktree, repo FROM site", |call, row| {
        call.made_at(Site {
            branch: maybe(row.get::<_, Option<String>>(1)?, BranchName::kept)?,
            worktree: maybe(row.get::<_, Option<String>>(2)?, WorktreeName::kept)?,
            repo: maybe(row.get::<_, Option<String>>(3)?, RepoName::kept)?,
        });
        Ok(())
    }),
    ("skill, loaded_by FROM skill", |call, row| {
        call.ran_in(Ran {
            name: word(row.get::<_, String>(1)?, SkillName::kept)?,
            by: maybe(row.get::<_, Option<String>>(2)?, ToolCallId::kept)?,
        });
        Ok(())
    }),
    ("session, prompt, tool_call FROM notice", |call, row| {
        call.noticed(Notice {
            session: word(row.get::<_, String>(1)?, SessionId::kept)?,
            prompt: word(row.get::<_, String>(2)?, PromptId::kept)?,
            of: word(row.get::<_, String>(3)?, ToolCallId::kept)?,
        });
        Ok(())
    }),
    ("tool_call, tool FROM tool_use", |call, row| {
        let tool = maybe(row.get::<_, Option<String>>(2)?, ToolName::kept)?;
        let of = of_tool(call, row)?;
        if let Some(tool) = tool {
            of.is_of(tool);
        }
        Ok(())
    }),
    ("tool_call, hash, how FROM made", |call, row| {
        let (tool_call, hash, how) = commit(row, 1)?;
        call.asked_for(tool_call).made(hash, how);
        Ok(())
    }),
    ("tool_call, worktree, repo FROM worked_on", |call, row| {
        let worktree = maybe(row.get::<_, Option<String>>(2)?, WorktreeName::kept)?;
        let repo = maybe(row.get::<_, Option<String>>(3)?, RepoName::kept)?;
        let place = WorkPlace::of(repo, worktree).ok_or_else(|| no("place")(&"it has no name"))?;
        of_tool(call, row)?.worked_on(place);
        Ok(())
    }),
    ("tool_call, agent FROM sent", |call, row| {
        let to = word(row.get::<_, String>(2)?, AgentId::kept)?;
        of_tool(call, row)?.sent(to);
        Ok(())
    }),
];

fn of_tool<'a>(call: &'a mut Call, row: &Row) -> Result<&'a mut ToolUse, Fault> {
    Ok(call.asked_for(word(row.get::<_, String>(1)?, ToolCallId::kept)?))
}

/// Tells the call what a row says of it. The columns up to those of the client are the same in both
/// tables.
fn says(call: &mut Call, row: &Row, client: Option<Client>) -> Result<(), Fault> {
    let count = |column: usize| Ok::<_, Fault>(row.get::<_, i64>(column)?.cast_unsigned());
    let maybe_count = |column: usize| {
        let count = row.get::<_, Option<i64>>(column)?;
        Ok::<_, Fault>(count.map(i64::cast_unsigned))
    };
    let run = match maybe(row.get::<_, Option<String>>(3)?, AgentId::kept)? {
        None => Run::Main,
        Some(id) => Run::Agent {
            id,
            name: maybe(row.get::<_, Option<String>>(4)?, AgentName::kept)?,
        },
    };
    let split = maybe_count(14)?.zip(maybe_count(15)?);
    let purpose = maybe(row.get::<_, Option<String>>(7)?, Purpose::kept)?;
    let cost = maybe(row.get::<_, Option<String>>(9)?, ReportedCost::kept)?;
    call.says(Statement {
        from: match (path(&row.get::<_, String>(1)?)?, purpose, cost) {
            (Path::Event, purpose, cost) => Source::Event { purpose, cost },
            (Path::Record, None, None) => Source::Record,
            (Path::Record, ..) => {
                let why = "it has a purpose or a cost, which an event alone tells";
                return Err(no("statement of a record")(&why));
            }
        },
        session: word(row.get::<_, String>(2)?, SessionId::kept)?,
        run,
        prompt: maybe(row.get::<_, Option<String>>(5)?, PromptId::kept)?,
        model: maybe(row.get::<_, Option<String>>(6)?, Model::kept)?,
        at: row.get::<_, Option<i64>>(8)?.map(Moment::at),
        tokens: Tokens {
            input: count(10)?,
            output: count(11)?,
            cache_read: count(12)?,
            cache_write: count(13)?,
            cache_write_split: split.map(|(five_minutes, one_hour)| CacheWriteSplit {
                five_minutes,
                one_hour,
            }),
        },
        client,
    });
    Ok(())
}

/// The calls of these ids that anything is told of, in the order of the ids.
pub(crate) fn read<'a>(
    db: &Connection,
    ids: impl Iterator<Item = &'a str>,
) -> Result<Vec<Call>, Fault> {
    let ids = list(ids)?;
    let mut calls: BTreeMap<String, Call> = BTreeMap::new();
    for (table, tell) in TABLES {
        let mut read = db.prepare_cached(&format!(
            "SELECT call, {table} WHERE call IN (SELECT value FROM json_each(?1))"
        ))?;
        let mut rows = read.query([&ids])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if !calls.contains_key(&id) {
                calls.insert(id.clone(), Call::named(word(&id, CallId::kept)?));
            }
            if let Some(call) = calls.get_mut(&id) {
                tell(call, row)?;
            }
        }
    }
    Ok(calls.into_values().collect())
}
