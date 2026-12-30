//! The calls of the ledger of JSON lines, and what it holds beside them that is of a call.
//!
//! ```text
//! names its call      call, asked, answered, made_in, made_in_skill, worked_on ─> a fact of it
//! names a tool call   a message to a subagent ─> of the call that asked for the tool call
//!                     made ─> the same, or else told without a call
//! names a prompt      a prompt that a notice began ─> of one call the session made in it
//! ```
//!
//! The last two can stand before the call they are of. A commit is held without it from the start;
//! what only leads from one call to another waits in the file until the call is there.
//! What a link says of where a tool call was made is what its call says too, and is left out.

use rusqlite::{Connection, Row};
use serde_json::value::RawValue;
use tokenprobe_core::domain::call::{
    Answers, CacheWriteSplit, How, Notice, Path, Ran, Run, Site, Source, Statement, Tokens, Unread,
    WorkPlace,
};
use tokenprobe_core::domain::words::{
    AgentId, AgentKey, AgentName, BranchName, CallId, CommitHash, Digest, Model, Moment, PromptId,
    Purpose, Reason, RepoName, ReportedCost, SessionId, SkillName, ToolCallId, ToolName,
    WorktreeName,
};

use super::dto::{
    AnswersDto, CallDto, HowDto, LinkDto, MadeDto, PathDto, SiteDto, SkillDto, UnreadDto, WorkedDto,
};
use super::{Follow, Old, PassedBy};
use crate::call::{
    answer, commit, keep_unread, made, made_unasked, notice, sent, site, skill, statement,
    tool_use, worked_on,
};
use crate::failed::Fault;
use crate::value::{Fact, absent, maybe, no, text, word};

pub(crate) const CALL: Old = Old {
    follow: Follow::InSteps,
    kinds: &[
        "call",
        "unread",
        "link",
        "made",
        "made_in",
        "made_in_skill",
        "worked_on",
    ],
    take,
};

fn take(db: &Connection, kind: &str, holds: &RawValue) -> Result<(), PassedBy> {
    let holds = holds.get();
    match kind {
        "call" => {
            let dto: CallDto = serde_json::from_str(holds)?;
            let of_a_record = matches!(dto.path, PathDto::Record);
            let is_beside = of_a_record && (dto.purpose.is_some() || dto.reported_cost.is_some());
            let (id, said) = said(dto)?;
            statement(&id, &said).keep(db)?;
            if is_beside {
                let why = "a purpose or a cost that a record says, and an event alone tells; the \
                           rest of the call is taken in";
                return Err(PassedBy::Entry(why.to_string()));
            }
        }
        "unread" => {
            let dto: UnreadDto = serde_json::from_str(holds)?;
            let unread = Unread {
                digest: word(dto.digest, Digest::kept)?,
                size: dto.size,
                path: path(&dto.path),
                why: word(dto.why, Reason::kept)?,
                at: Moment::at(dto.at_unix_nanos),
            };
            keep_unread(db, &unread)?;
        }
        "link" => link(db, serde_json::from_str(holds)?)?,
        "made" => {
            let dto: MadeDto = serde_json::from_str(holds)?;
            let tool_call = word(dto.tool_call, ToolCallId::kept)?;
            let hash = word(dto.commit, CommitHash::kept)?;
            let how = dto.how.map(|how| match how {
                HowDto::New => How::New,
                HowDto::Amended => How::Amended,
                HowDto::CherryPicked => How::CherryPicked,
            });
            made_unasked(&tool_call, &hash, how).keep(db)?;
        }
        "made_in" => {
            let dto: SiteDto = serde_json::from_str(holds)?;
            let of = Site {
                branch: maybe(dto.branch, BranchName::kept)?,
                worktree: maybe(dto.worktree, WorktreeName::kept)?,
                repo: maybe(dto.repo, RepoName::kept)?,
            };
            site(&word(dto.call, CallId::kept)?, &of).keep(db)?;
        }
        "made_in_skill" => {
            let dto: SkillDto = serde_json::from_str(holds)?;
            let ran = Ran {
                name: word(dto.skill, SkillName::kept)?,
                by: maybe(dto.loaded_by, ToolCallId::kept)?,
            };
            skill(&word(dto.call, CallId::kept)?, &ran).keep(db)?;
        }
        "worked_on" => {
            let dto: WorkedDto = serde_json::from_str(holds)?;
            let repo = maybe(dto.repo, RepoName::kept)?;
            let worktree = maybe(dto.worktree, WorktreeName::kept)?;
            let place = WorkPlace::of(repo, worktree);
            let place = place.ok_or_else(|| no("place")(&"it has no name"))?;
            let call = word(dto.call, CallId::kept)?;
            let tool_call = word(dto.tool_call, ToolCallId::kept)?;
            tool_use(&call, &tool_call, None).keep(db)?;
            worked_on(&call, &tool_call, &place).keep(db)?;
        }
        other => return Err(PassedBy::Entry(format!("an entry of the kind {other}"))),
    }
    Ok(())
}

fn path(dto: &PathDto) -> Path {
    match dto {
        PathDto::Event => Path::Event,
        PathDto::Record => Path::Record,
    }
}

fn said(dto: CallDto) -> Result<(CallId, Statement), Fault> {
    let run = match dto.agent {
        None => Run::Main,
        Some(agent) => Run::Agent {
            id: word(agent.id, AgentId::kept)?,
            name: maybe(agent.name, AgentName::kept)?,
        },
    };
    let split = dto.cache_write_split;
    let said = Statement {
        from: match path(&dto.path) {
            Path::Event => Source::Event {
                purpose: maybe(dto.purpose, Purpose::kept)?,
                cost: maybe(dto.reported_cost, ReportedCost::kept)?,
            },
            Path::Record => Source::Record,
        },
        session: word(dto.session, SessionId::kept)?,
        run,
        prompt: maybe(dto.prompt, PromptId::kept)?,
        model: maybe(dto.model, Model::kept)?,
        at: dto.at_unix_nanos.map(Moment::at),
        tokens: Tokens {
            input: dto.input,
            output: dto.output,
            cache_read: dto.cache_read,
            cache_write: dto.cache_write,
            cache_write_split: split.map(|(five_minutes, one_hour)| CacheWriteSplit {
                five_minutes,
                one_hour,
            }),
        },
    };
    Ok((word(dto.id, CallId::kept)?, said))
}

fn link(db: &Connection, link: LinkDto) -> Result<(), PassedBy> {
    match link {
        LinkDto::Asked {
            tool_call,
            call,
            tool,
        } => {
            let tool = maybe(tool, ToolName::kept)?;
            let call = word(call, CallId::kept)?;
            let tool_call = word(tool_call, ToolCallId::kept)?;
            tool_use(&call, &tool_call, tool.as_ref()).keep(db)?;
        }
        LinkDto::Answered {
            session,
            agent,
            call,
            answers,
        } => {
            let of = AgentKey {
                session: word(session, SessionId::kept)?,
                agent: word(agent, AgentId::kept)?,
            };
            let answers = match answers {
                AnswersDto::Opening => Answers::Opening,
                AnswersDto::Later { prompt } => Answers::Later(maybe(prompt, PromptId::kept)?),
                AnswersDto::OtherAgent(id) => Answers::OtherAgent(word(id, AgentId::kept)?),
                AnswersDto::Copied => Answers::Copied,
                AnswersDto::Untold => Answers::Untold,
            };
            answer(&word(call, CallId::kept)?, &of, &answers).keep(db)?;
        }
        LinkDto::UsedInMain {
            tool_call,
            to: Some(to),
            ..
        } => {
            let to = word(to, AgentId::kept)?;
            wait(db, &Waits::Message(to), &word(tool_call, ToolCallId::kept)?)?;
        }
        LinkDto::Continues {
            session,
            prompt,
            tool_call,
        } => {
            let session = word(session, SessionId::kept)?;
            let prompt = word(prompt, PromptId::kept)?;
            let of = word(tool_call, ToolCallId::kept)?;
            wait(db, &Waits::Notice(session, prompt), &of)?;
        }
        // The starts are of the subagents, and the rest says what the call says.
        LinkDto::Started { .. }
        | LinkDto::UsedInAgent {}
        | LinkDto::UsedInMain { to: None, .. } => {}
    }
    Ok(())
}

/// What waits for its call.
enum Waits {
    Message(AgentId),
    Notice(SessionId, PromptId),
}

fn wait(db: &Connection, what: &Waits, tool_call: &ToolCallId) -> Result<(), Fault> {
    let (kind, agent, at) = match what {
        Waits::Message(to) => ("message", Some(to), None),
        Waits::Notice(session, prompt) => ("notice", None, Some((session, prompt))),
    };
    let waits = Fact {
        add: "INSERT OR IGNORE INTO old_waiting (said, kind, tool_call, agent, session, prompt) \
              VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        columns: [
            ("kind", text(kind)),
            ("tool_call", text(tool_call)),
            ("agent", absent(agent)),
            ("session", absent(at.map(|(session, _)| session))),
            ("prompt", absent(at.map(|(_, prompt)| prompt))),
        ],
    };
    waits.keep(db)
}

/// Gives what waits to the calls that came. The tool calls have no index of their ids, which would
/// be of use here alone and make every import longer, so they are gone through once for each.
pub(crate) fn settle(db: &Connection) -> Result<(), Fault> {
    settle_commits(db)?;
    settle_with(
        db,
        "SELECT DISTINCT waiting.*, tool_use.call AS call
         FROM tool_use JOIN old_waiting waiting USING (tool_call)
         WHERE waiting.kind = 'message'",
    )?;
    settle_with(
        db,
        "SELECT waiting.*, (
             SELECT MIN(call) FROM statement
             WHERE statement.session = waiting.session AND statement.prompt = waiting.prompt
             AND statement.agent IS NULL) AS call
         FROM old_waiting waiting WHERE waiting.kind = 'notice'",
    )
}

/// Gives the commits to the calls that asked for their tool calls. The rows are the same without
/// it; but every commit of the ledger was told without its call, and those are read all at once.
fn settle_commits(db: &Connection) -> Result<(), Fault> {
    let mut found = db.prepare_cached(
        "SELECT DISTINCT unasked.tool_call, unasked.hash, unasked.how, unasked.said, tool_use.call
         FROM tool_use JOIN unasked USING (tool_call)",
    )?;
    let mut rows = found.query([])?;
    let mut came = Vec::new();
    while let Some(row) = rows.next()? {
        let call = word(row.get::<_, String>(4)?, CallId::kept)?;
        came.push((row.get::<_, Vec<u8>>(3)?, call, commit(row, 0)?));
    }
    let mut leave = db.prepare_cached("DELETE FROM unasked WHERE tool_call = ?1 AND said = ?2")?;
    for (said, call, (tool_call, hash, how)) in came {
        made(&call, &tool_call, &hash, how).keep(db)?;
        leave.execute((tool_call.as_str(), said))?;
    }
    Ok(())
}

/// Gives each row that waits to the call the query finds for it.
fn settle_with(db: &Connection, found: &str) -> Result<(), Fault> {
    let mut found = db.prepare_cached(found)?;
    let mut rows = found.query([])?;
    let mut came = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(call) = maybe(row.get::<_, Option<String>>("call")?, CallId::kept)? else {
            continue;
        };
        came.push((row.get::<_, Vec<u8>>("said")?, call, waits(row)?));
    }
    let mut leave = db.prepare_cached("DELETE FROM old_waiting WHERE said = ?1")?;
    for (said, call, (tool_call, what)) in came {
        match what {
            Waits::Message(to) => sent(&call, &tool_call, &to).keep(db)?,
            Waits::Notice(session, prompt) => {
                let of = Notice {
                    session,
                    prompt,
                    of: tool_call,
                };
                notice(&call, &of).keep(db)?;
            }
        }
        leave.execute([said])?;
    }
    Ok(())
}

/// What a row holds, and the tool call it is about.
fn waits(row: &Row) -> Result<(ToolCallId, Waits), Fault> {
    let text = |column: &str| row.get::<_, String>(column);
    let what = match text("kind")?.as_str() {
        "message" => Waits::Message(word(text("agent")?, AgentId::kept)?),
        "notice" => Waits::Notice(
            word(text("session")?, SessionId::kept)?,
            word(text("prompt")?, PromptId::kept)?,
        ),
        other => return Err(no("fact that waits")(&other)),
    };
    Ok((word(text("tool_call")?, ToolCallId::kept)?, what))
}
