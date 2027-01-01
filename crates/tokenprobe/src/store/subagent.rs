//! The subagents, each a union of what was told of its start: `subagent.db`.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Row};
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::words::{AgentId, AgentKey, PromptId, SessionId, ToolCallId, TurnId};
use tokenprobe_core::ports::{RepositoryFailed, SubagentRepository};

use crate::store::db::File;
use crate::store::fact::Fact;
use crate::store::failed::Fault;
use crate::store::value::{list, maybe, word};

/// The subagents of a store.
pub struct SubagentStore(pub(crate) File);

impl SubagentRepository for SubagentStore {
    fn take(&mut self, subagents: Vec<Subagent>) -> Result<(), RepositoryFailed> {
        if subagents.is_empty() {
            return self.0.let_go();
        }
        self.0.write(|db| {
            let mut keep = |fact: Fact| fact.keep(db);
            subagents
                .iter()
                .try_for_each(|subagent| each_fact(subagent, &mut keep))
        })
    }

    fn of_sessions(
        &self,
        sessions: &BTreeSet<SessionId>,
    ) -> Result<Vec<Subagent>, RepositoryFailed> {
        let subagents = self.0.read_on(|db| read(db, sessions))?;
        Ok(subagents.unwrap_or_default())
    }
}

/// Gives every fact of a subagent, also two that differ.
pub(crate) fn each_fact(
    subagent: &Subagent,
    give: &mut impl FnMut(Fact) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let key = subagent.key();
    give(named(key))?;
    for (tool_call, known) in subagent.every_starter() {
        // An older program takes `started_by` for a record, so what is none is kept apart from it.
        give(match known {
            KnownBy::SameId => started_by(key, tool_call),
            KnownBy::PutTogether | KnownBy::OutOfText => seems_started_by(key, tool_call, known),
        })?;
    }
    for parent in subagent.every_parent().each() {
        give(is_under(key, parent))?;
    }
    for prompt in subagent.every_beginning().each() {
        give(began_in(key, prompt))?;
    }
    for (turn, given) in subagent.every_instruction() {
        for in_turn in given.each() {
            give(given_in(key, turn, in_turn))?;
        }
    }
    for tool_call in subagent.every_message() {
        give(sent_to(key, tool_call))?;
    }
    Ok(())
}

fn seems_started_by(key: &AgentKey, tool_call: &ToolCallId, known: KnownBy) -> Fact {
    Fact::SeemsStartedBy {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
        tool_call: tool_call.to_string(),
        known_by: Some(known.word().to_string()),
    }
}

/// By what the id of a tool call that is kept apart from the records is known. One that says
/// nothing, as an older program kept it, or says it in a word that is not known, as a newer one can,
/// is taken to be out of a text: an estimate, and no reason to stop.
fn known_by(word: Option<&str>) -> KnownBy {
    word.and_then(KnownBy::of_word)
        .unwrap_or(KnownBy::OutOfText)
}

/// Whether the fact says by what an id is known in a word this program does not know. It is read all
/// the same, as the less sure thing it can be.
pub(crate) fn has_a_word_that_is_not_known(fact: &Fact) -> bool {
    matches!(
        fact,
        Fact::SeemsStartedBy { known_by: Some(word), .. } if KnownBy::of_word(word).is_none()
    )
}

fn sent_to(key: &AgentKey, tool_call: &ToolCallId) -> Fact {
    Fact::SentTo {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
        tool_call: tool_call.to_string(),
    }
}

pub(crate) fn named(key: &AgentKey) -> Fact {
    Fact::Subagent {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
    }
}

pub(crate) fn started_by(key: &AgentKey, tool_call: &ToolCallId) -> Fact {
    Fact::StartedBy {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
        tool_call: tool_call.to_string(),
    }
}

pub(crate) fn is_under(key: &AgentKey, parent: &Parent) -> Fact {
    Fact::IsUnder {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
        parent: match parent {
            Parent::Main => None,
            Parent::Agent(id) => Some(id.to_string()),
        },
    }
}

pub(crate) fn began_in(key: &AgentKey, prompt: &PromptId) -> Fact {
    Fact::BeganIn {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
        prompt: prompt.to_string(),
    }
}

fn given_in(key: &AgentKey, turn: &TurnId, in_turn: &TurnId) -> Fact {
    Fact::GivenIn {
        session: key.session.to_string(),
        agent: key.agent.to_string(),
        turn: turn.to_string(),
        in_turn: in_turn.to_string(),
    }
}

/// How one row of a table is told to the subagent it is of.
type Tell = fn(&mut Subagent, &Row) -> Result<(), Fault>;

/// Each table with the columns that are read of it.
const TABLES: [(&str, Tell); 7] = [
    ("agent FROM subagent", |_, _| Ok(())),
    ("tool_call FROM started_by", |subagent, row| {
        let tool_call = word(row.get::<_, String>(2)?, ToolCallId::kept)?;
        subagent.started_by(tool_call, KnownBy::SameId);
        Ok(())
    }),
    ("parent FROM is_under", |subagent, row| {
        let parent = maybe(row.get::<_, Option<String>>(2)?, AgentId::kept)?;
        subagent.is_under(parent.map_or(Parent::Main, Parent::Agent));
        Ok(())
    }),
    ("prompt FROM began_in", |subagent, row| {
        subagent.began_in(word(row.get::<_, String>(2)?, PromptId::kept)?);
        Ok(())
    }),
    ("turn, in_turn FROM given_in", |subagent, row| {
        let turn = word(row.get::<_, String>(2)?, TurnId::kept)?;
        subagent.was_given(turn, word(row.get::<_, String>(3)?, TurnId::kept)?);
        Ok(())
    }),
    (
        "tool_call, known_by FROM seems_started_by",
        |subagent, row| {
            let tool_call = word(row.get::<_, String>(2)?, ToolCallId::kept)?;
            let known = row.get::<_, Option<String>>(3)?;
            subagent.started_by(tool_call, known_by(known.as_deref()));
            Ok(())
        },
    ),
    ("tool_call FROM sent_to", |subagent, row| {
        subagent.was_sent(word(row.get::<_, String>(2)?, ToolCallId::kept)?);
        Ok(())
    }),
];

/// The subagents of these sessions, in the order of their keys.
pub(crate) fn read(
    db: &Connection,
    sessions: &BTreeSet<SessionId>,
) -> Result<Vec<Subagent>, Fault> {
    let sessions = list(sessions.iter().map(SessionId::as_str))?;
    let mut subagents: BTreeMap<AgentKey, Subagent> = BTreeMap::new();
    for (table, tell) in TABLES {
        let mut read = db.prepare_cached(&format!(
            "SELECT session, agent, {table} WHERE session IN (SELECT value FROM json_each(?1))"
        ))?;
        let mut rows = read.query([&sessions])?;
        while let Some(row) = rows.next()? {
            let key = AgentKey {
                session: word(row.get::<_, String>(0)?, SessionId::kept)?,
                agent: word(row.get::<_, String>(1)?, AgentId::kept)?,
            };
            let subagent = subagents.entry(key.clone());
            tell(subagent.or_insert_with(|| Subagent::named(key)), row)?;
        }
    }
    Ok(subagents.into_values().collect())
}
