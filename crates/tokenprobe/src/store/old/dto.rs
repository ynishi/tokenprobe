//! The forms the entries of the ledger of JSON lines have. They are read and never written, and none
//! of them changes any more.

use std::collections::BTreeSet;

use serde::Deserialize;
use uuid::Uuid;

use crate::store::chart::form::{CopiedFromDto, VersionDto, WholeDto};

#[derive(Deserialize)]
pub struct CallDto {
    pub path: PathDto,
    pub id: String,
    pub session: String,
    pub agent: Option<AgentDto>,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub purpose: Option<String>,
    pub at_unix_nanos: Option<i64>,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Five minutes, one hour.
    pub cache_write_split: Option<(u64, u64)>,
    pub reported_cost: Option<String>,
}

/// The path a call was received by.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathDto {
    Event,
    Record,
}

#[derive(Deserialize)]
pub struct AgentDto {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct UnreadDto {
    pub digest: String,
    pub size: u64,
    pub path: PathDto,
    pub why: String,
    pub at_unix_nanos: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkDto {
    Started {
        session: String,
        agent: String,
        by: Option<StarterDto>,
    },
    UsedInMain {
        session: String,
        tool_call: String,
        prompt: Option<String>,
        to: Option<String>,
    },
    /// What the call that asked for the tool call says too: nothing of it is taken.
    UsedInAgent {},
    Continues {
        session: String,
        prompt: String,
        tool_call: String,
    },
    Asked {
        tool_call: String,
        call: String,
        tool: Option<String>,
    },
    Answered {
        session: String,
        agent: String,
        call: String,
        answers: AnswersDto,
    },
}

/// The tool call that started a subagent; no `agent` stands for the session itself.
#[derive(Deserialize)]
pub struct StarterDto {
    pub tool_call: String,
    pub agent: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswersDto {
    Opening,
    Later { prompt: Option<String> },
    OtherAgent(String),
    Copied,
    Untold,
}

#[derive(Deserialize)]
pub struct MadeDto {
    pub tool_call: String,
    pub commit: String,
    pub how: Option<HowDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HowDto {
    New,
    Amended,
    CherryPicked,
}

#[derive(Deserialize)]
pub struct SiteDto {
    pub call: String,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    pub repo: Option<String>,
}

#[derive(Deserialize)]
pub struct SkillDto {
    pub call: String,
    pub skill: String,
    pub loaded_by: Option<String>,
}

#[derive(Deserialize)]
pub struct WorkedDto {
    pub call: String,
    pub tool_call: String,
    pub worktree: Option<String>,
    pub repo: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartDto {
    Opened {
        id: Uuid,
        name: String,
        copied_from: Option<CopiedFromDto>,
    },
    Renamed {
        chart: Uuid,
        name: String,
    },
    Versioned {
        chart: Uuid,
        version: VersionDto,
    },
    Taken(WholeDto),
    Used(Uuid),
}

#[derive(Deserialize)]
pub struct RulesDto {
    pub id: Uuid,
    pub by: String,
    pub at_unix_nanos: i64,
    pub chart: Uuid,
    pub rules: Vec<crate::store::rules::RuleDto>,
}

#[derive(Deserialize)]
pub struct PricesDto {
    pub line: String,
    pub basis: String,
    pub by: String,
    pub at_unix_nanos: i64,
    pub prices: Vec<crate::store::price::PricedDto>,
}

#[derive(Deserialize)]
pub struct GroupDto {
    pub name: String,
    pub tags: BTreeSet<String>,
}

#[derive(Deserialize)]
pub struct LabelDto {
    pub id: Uuid,
    pub subject: SubjectDto,
    pub says: SaysDto,
    pub by: String,
    pub at_unix_nanos: i64,
    pub strength: StrengthDto,
    pub replaces: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectDto {
    Call(String),
    ToolCall(String),
    Prompt(String),
    Session(String),
    Agent(String),
    MadeWith(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaysDto {
    Account {
        chart: Uuid,
        version: Uuid,
        account: Uuid,
    },
    NoAccount,
    Tag(String),
    NoTag(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrengthDto {
    Record,
    Estimate,
}
