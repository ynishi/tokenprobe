//! The starts of subagents in the ledger of JSON lines.

use rusqlite::Connection;
use serde_json::value::RawValue;
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{AgentId, AgentKey, PromptId, SessionId, ToolCallId};

use super::dto::LinkDto;
use super::{Follow, Old, PassedBy};
use crate::store::failed::Fault;
use crate::store::subagent::{began_in, is_under, named, started_by};
use crate::store::value::{maybe, word};

pub(crate) const SUBAGENT: Old = Old {
    follow: Follow::InSteps,
    kinds: &["link"],
    take,
};

fn take(db: &Connection, _: &str, holds: &RawValue) -> Result<(), PassedBy> {
    match serde_json::from_str(holds.get())? {
        LinkDto::Started { session, agent, by } => {
            let key = AgentKey {
                session: word(session, SessionId::kept)?,
                agent: word(agent, AgentId::kept)?,
            };
            named(&key).keep(db)?;
            if let Some(by) = by {
                let parent = maybe(by.agent, AgentId::kept)?;
                started_by(&key, &word(by.tool_call, ToolCallId::kept)?).keep(db)?;
                is_under(&key, &parent.map_or(Parent::Main, Parent::Agent)).keep(db)?;
            }
        }
        LinkDto::UsedInMain {
            session,
            tool_call,
            prompt: Some(prompt),
            ..
        } => {
            db.execute(
                "INSERT OR IGNORE INTO old_used (session, tool_call, prompt) VALUES (?1, ?2, ?3)",
                (session, tool_call, prompt),
            )?;
        }
        LinkDto::UsedInMain { prompt: None, .. }
        | LinkDto::UsedInAgent {}
        | LinkDto::Continues { .. }
        | LinkDto::Asked { .. }
        | LinkDto::Answered { .. } => {}
    }
    Ok(())
}

/// Says of each subagent the session itself started in which prompt it began: the one the tool call
/// that started it was made in.
pub(crate) fn settle(db: &Connection) -> Result<(), Fault> {
    let mut read = db.prepare_cached(
        "SELECT started.session, started.agent, used.prompt
         FROM started_by started JOIN old_used used USING (session, tool_call)
         WHERE NOT EXISTS (
             SELECT 1 FROM began_in began WHERE began.session = started.session
             AND began.agent = started.agent AND began.prompt = used.prompt)",
    )?;
    let mut rows = read.query([])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let key = AgentKey {
            session: word(row.get::<_, String>(0)?, SessionId::kept)?,
            agent: word(row.get::<_, String>(1)?, AgentId::kept)?,
        };
        found.push((key, word(row.get::<_, String>(2)?, PromptId::kept)?));
    }
    found
        .iter()
        .try_for_each(|(key, prompt)| began_in(key, prompt).keep(db))
}
