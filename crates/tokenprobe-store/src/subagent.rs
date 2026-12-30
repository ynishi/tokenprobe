//! The subagents, each a union of what was told of its start: `subagent.db`.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Row};
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::words::{AgentId, AgentKey, PromptId, SessionId, ToolCallId};
use tokenprobe_core::ports::{RepositoryFailed, SubagentRepository};

use crate::db::File;
use crate::failed::Fault;
use crate::value::{Fact, absent, list, maybe, text, word};

/// The subagents of a store.
pub struct SubagentStore(pub(crate) File);

impl SubagentRepository for SubagentStore {
    fn take(&mut self, subagents: Vec<Subagent>) -> Result<(), RepositoryFailed> {
        if subagents.is_empty() {
            return self.0.let_go();
        }
        self.0
            .write(|db| subagents.iter().try_for_each(|subagent| keep(db, subagent)))
    }

    fn of_sessions(
        &self,
        sessions: &BTreeSet<SessionId>,
    ) -> Result<Vec<Subagent>, RepositoryFailed> {
        let subagents = self.0.read_on(|db| read(db, sessions))?;
        Ok(subagents.unwrap_or_default())
    }
}

/// Keeps every fact of a subagent, also two that differ.
fn keep(db: &Connection, subagent: &Subagent) -> Result<(), Fault> {
    let key = subagent.key();
    named(key).keep(db)?;
    for tool_call in subagent.every_starter().each() {
        started_by(key, tool_call).keep(db)?;
    }
    for parent in subagent.every_parent().each() {
        is_under(key, parent).keep(db)?;
    }
    for prompt in subagent.every_beginning().each() {
        began_in(key, prompt).keep(db)?;
    }
    Ok(())
}

pub(crate) fn named(key: &AgentKey) -> Fact<2> {
    Fact {
        add: "INSERT OR IGNORE INTO subagent (said, session, agent) VALUES (?1, ?2, ?3)",
        columns: [("session", text(&key.session)), ("agent", text(&key.agent))],
    }
}

pub(crate) fn started_by(key: &AgentKey, tool_call: &ToolCallId) -> Fact<3> {
    Fact {
        add: "INSERT OR IGNORE INTO started_by (said, session, agent, tool_call) \
              VALUES (?1, ?2, ?3, ?4)",
        columns: [
            ("session", text(&key.session)),
            ("agent", text(&key.agent)),
            ("tool_call", text(tool_call)),
        ],
    }
}

pub(crate) fn is_under(key: &AgentKey, parent: &Parent) -> Fact<3> {
    let parent = match parent {
        Parent::Main => None,
        Parent::Agent(id) => Some(id),
    };
    Fact {
        add: "INSERT OR IGNORE INTO is_under (said, session, agent, parent) \
              VALUES (?1, ?2, ?3, ?4)",
        columns: [
            ("session", text(&key.session)),
            ("agent", text(&key.agent)),
            ("parent", absent(parent)),
        ],
    }
}

pub(crate) fn began_in(key: &AgentKey, prompt: &PromptId) -> Fact<3> {
    Fact {
        add: "INSERT OR IGNORE INTO began_in (said, session, agent, prompt) \
              VALUES (?1, ?2, ?3, ?4)",
        columns: [
            ("session", text(&key.session)),
            ("agent", text(&key.agent)),
            ("prompt", text(prompt)),
        ],
    }
}

/// How one row of a table is told to the subagent it is of.
type Tell = fn(&mut Subagent, &Row) -> Result<(), Fault>;

/// Each table with the column that is read of it.
const TABLES: [(&str, Tell); 4] = [
    ("agent FROM subagent", |_, _| Ok(())),
    ("tool_call FROM started_by", |subagent, row| {
        subagent.started_by(word(row.get::<_, String>(2)?, ToolCallId::kept)?);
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
];

fn read(db: &Connection, sessions: &BTreeSet<SessionId>) -> Result<Vec<Subagent>, Fault> {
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
