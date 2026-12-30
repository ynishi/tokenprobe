//! The form an entry is kept in, and the way to and from the values of the core.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::book::Entry;
use tokenprobe_core::domain::call::{CacheWriteSplit, Call, Run, Tokens};
use tokenprobe_core::domain::chart::AccountAt;
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::label::{Evidence, Label, Says, Strength, Subject};
use tokenprobe_core::domain::price::NotAPrice;
use tokenprobe_core::domain::received::{Path, Received, Unread};
use tokenprobe_core::domain::rules::{NothingAsked, Rule, Rules, When};
use tokenprobe_core::domain::tag::{NotATag, Tag};
use tokenprobe_core::domain::words::{
    AccountId, AgentId, AgentName, CallId, ChartId, Digest, GroupName, LabelId, Model, Moment,
    NotAHash, NotAWord, PromptId, Purpose, Reason, ReportedCost, RuleName, RulesId, SessionId,
    ToolCallId, VersionId, Writer,
};
use uuid::Uuid;

use super::chart_dto::ChartDto;
use super::link_dto::LinkDto;
use super::made_dto::MadeDto;
use super::price_dto::PriceTableDto;
use super::site_dto::{SiteDto, WorkedDto};
use super::skill_dto::SkillDto;

/// Why a line is not entries.
#[derive(Debug, thiserror::Error)]
pub enum NotAnEntry {
    /// It is not JSON of the form.
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// It is of another version of the form.
    #[error("it is of version {0} of the form, which this tokenprobe does not know")]
    Version(u32),
    /// A value is no word.
    #[error("a word: {0}")]
    Word(#[from] NotAWord),
    /// A value is no tag.
    #[error("a tag: {0}")]
    Tag(#[from] NotATag),
    /// A rule asks nothing.
    #[error("a rule: {0}")]
    NothingAsked(#[from] NothingAsked),
    /// A value is no hash of a commit.
    #[error("a hash: {0}")]
    Hash(#[from] NotAHash),
    /// A value is no price.
    #[error("{0}")]
    Price(#[from] NotAPrice),
    /// What was worked on names neither a worktree nor a repository.
    #[error("a place without a name")]
    NoPlace,
}

/// The version of the form of a line, whatever else the line has.
#[derive(Deserialize)]
pub struct FormDto {
    pub v: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchDto {
    pub v: u32,
    pub entries: Vec<EntryDto>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryDto {
    Call(CallDto),
    Unread(UnreadDto),
    Link(LinkDto),
    Made(MadeDto),
    MadeIn(SiteDto),
    MadeInSkill(SkillDto),
    WorkedOn(WorkedDto),
    Chart(ChartDto),
    Rules {
        id: Uuid,
        by: String,
        at_unix_nanos: i64,
        chart: Uuid,
        rules: Vec<RuleDto>,
    },
    Prices(PriceTableDto),
    Group {
        name: String,
        tags: BTreeSet<String>,
    },
    Label(LabelDto),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallDto {
    path: PathDto,
    id: String,
    session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<AgentDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    purpose: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at_unix_nanos: Option<i64>,
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    /// Five minutes, one hour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_write_split: Option<(u64, u64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reported_cost: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnreadDto {
    digest: String,
    size: u64,
    path: PathDto,
    why: String,
    at_unix_nanos: i64,
}

/// The path a call was received by.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PathDto {
    Event,
    Record,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentDto {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleDto {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    purpose: Option<String>,
    account: Uuid,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelDto {
    id: Uuid,
    subject: SubjectDto,
    says: SaysDto,
    by: String,
    at_unix_nanos: i64,
    strength: StrengthDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaces: Option<Uuid>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SubjectDto {
    Call(String),
    ToolCall(String),
    Prompt(String),
    Session(String),
    Agent(String),
    MadeWith(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SaysDto {
    Account {
        chart: Uuid,
        version: Uuid,
        account: Uuid,
    },
    NoAccount,
    Tag(String),
    NoTag(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StrengthDto {
    Record,
    Estimate,
}

pub(super) fn uuid(id: AccountId) -> Uuid {
    Uuid::from_u128(id.0)
}

pub(super) fn account(id: Uuid) -> AccountId {
    AccountId(id.as_u128())
}

pub(super) fn texts(tags: &BTreeSet<Tag>) -> BTreeSet<String> {
    tags.iter().map(|tag| tag.as_str().to_string()).collect()
}

pub(super) fn tags(texts: &BTreeSet<String>) -> Result<BTreeSet<Tag>, NotATag> {
    texts.iter().map(|text| Tag::new(text)).collect()
}

/// The value of a word that may be absent.
pub(super) fn word<T>(
    text: Option<&String>,
    made: impl Fn(&str) -> Result<T, NotAWord>,
) -> Result<Option<T>, NotAWord> {
    text.map(|text| made(text)).transpose()
}

impl From<Entry> for EntryDto {
    fn from(entry: Entry) -> EntryDto {
        match entry {
            Entry::Call(call) => EntryDto::Call(call.into()),
            Entry::Unread(unread) => EntryDto::Unread(UnreadDto {
                digest: unread.digest.to_string(),
                size: unread.size,
                path: unread.path.into(),
                why: unread.why.to_string(),
                at_unix_nanos: unread.at.0,
            }),
            Entry::Link(link) => EntryDto::Link(link.into()),
            Entry::Made(made) => EntryDto::Made(made.into()),
            Entry::MadeIn(made) => EntryDto::MadeIn(made.into()),
            Entry::MadeInSkill(made) => EntryDto::MadeInSkill(made.into()),
            Entry::WorkedOn(worked) => EntryDto::WorkedOn(worked.into()),
            Entry::Chart(entry) => EntryDto::Chart(entry.into()),
            Entry::Rules(rules) => EntryDto::Rules {
                id: Uuid::from_u128(rules.id.0),
                by: rules.by.to_string(),
                at_unix_nanos: rules.at.0,
                chart: Uuid::from_u128(rules.chart.0),
                rules: rules.rules.into_iter().map(Into::into).collect(),
            },
            Entry::Prices(table) => EntryDto::Prices(table.into()),
            Entry::Group(group) => EntryDto::Group {
                name: group.name.to_string(),
                tags: texts(&group.tags),
            },
            Entry::Label(label) => EntryDto::Label(label.into()),
        }
    }
}

impl TryFrom<EntryDto> for Entry {
    type Error = NotAnEntry;

    fn try_from(dto: EntryDto) -> Result<Entry, NotAnEntry> {
        Ok(match dto {
            EntryDto::Call(call) => Entry::Call(call.try_into()?),
            EntryDto::Unread(dto) => Entry::Unread(Unread {
                digest: Digest::new(&dto.digest)?,
                size: dto.size,
                path: dto.path.into(),
                why: Reason::new(&dto.why)?,
                at: Moment(dto.at_unix_nanos),
            }),
            EntryDto::Link(link) => Entry::Link(link.try_into()?),
            EntryDto::Made(made) => Entry::Made(made.try_into()?),
            EntryDto::MadeIn(made) => Entry::MadeIn(made.try_into()?),
            EntryDto::MadeInSkill(made) => Entry::MadeInSkill(made.try_into()?),
            EntryDto::WorkedOn(worked) => Entry::WorkedOn(worked.try_into()?),
            EntryDto::Chart(entry) => Entry::Chart(entry.try_into()?),
            EntryDto::Rules {
                id,
                by,
                at_unix_nanos,
                chart,
                rules,
            } => {
                let rules = rules
                    .into_iter()
                    .map(Rule::try_from)
                    .collect::<Result<_, _>>()?;
                Entry::Rules(Rules {
                    id: RulesId(id.as_u128()),
                    by: Writer::new(&by)?,
                    at: Moment(at_unix_nanos),
                    chart: ChartId(chart.as_u128()),
                    rules,
                })
            }
            EntryDto::Prices(table) => Entry::Prices(table.try_into()?),
            EntryDto::Group { name, tags: texts } => Entry::Group(Group {
                name: GroupName::kept(&name)?,
                tags: tags(&texts)?,
            }),
            EntryDto::Label(label) => Entry::Label(label.try_into()?),
        })
    }
}

impl From<Path> for PathDto {
    fn from(path: Path) -> PathDto {
        match path {
            Path::Event => PathDto::Event,
            Path::Record => PathDto::Record,
        }
    }
}

impl From<PathDto> for Path {
    fn from(dto: PathDto) -> Path {
        match dto {
            PathDto::Event => Path::Event,
            PathDto::Record => Path::Record,
        }
    }
}

impl From<Received> for CallDto {
    fn from(received: Received) -> CallDto {
        let Received { path, call, tokens } = received;
        let agent = match call.run {
            Run::Main => None,
            Run::Agent { id, name } => Some(AgentDto {
                id: id.to_string(),
                name: name.map(|name| name.to_string()),
            }),
        };
        let split = tokens.cache_write_split;
        CallDto {
            path: path.into(),
            id: call.id.to_string(),
            session: call.session.to_string(),
            agent,
            prompt: call.prompt.map(|id| id.to_string()),
            model: call.model.map(|model| model.to_string()),
            purpose: call.purpose.map(|purpose| purpose.to_string()),
            at_unix_nanos: call.at.map(|at| at.0),
            input: tokens.input,
            output: tokens.output,
            cache_read: tokens.cache_read,
            cache_write: tokens.cache_write,
            cache_write_split: split.map(|split| (split.five_minutes, split.one_hour)),
            reported_cost: call.cost.map(|cost| cost.to_string()),
        }
    }
}

impl TryFrom<CallDto> for Received {
    type Error = NotAnEntry;

    fn try_from(dto: CallDto) -> Result<Received, NotAnEntry> {
        let run = match dto.agent {
            None => Run::Main,
            Some(agent) => Run::Agent {
                id: AgentId::new(&agent.id)?,
                name: word(agent.name.as_ref(), AgentName::new)?,
            },
        };
        let split = dto.cache_write_split;
        let call = Call {
            id: CallId::new(&dto.id)?,
            session: SessionId::new(&dto.session)?,
            run,
            prompt: word(dto.prompt.as_ref(), PromptId::new)?,
            model: word(dto.model.as_ref(), Model::new)?,
            purpose: word(dto.purpose.as_ref(), Purpose::new)?,
            at: dto.at_unix_nanos.map(Moment),
            cost: word(dto.reported_cost.as_ref(), ReportedCost::new)?,
        };
        Ok(Received {
            path: dto.path.into(),
            call,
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
        })
    }
}

impl From<Rule> for RuleDto {
    fn from(rule: Rule) -> RuleDto {
        RuleDto {
            name: rule.name.to_string(),
            model: rule.when.model().map(|model| model.to_string()),
            agent: rule.when.agent().map(|agent| agent.to_string()),
            purpose: rule.when.purpose().map(|purpose| purpose.to_string()),
            account: uuid(rule.account),
        }
    }
}

impl TryFrom<RuleDto> for Rule {
    type Error = NotAnEntry;

    fn try_from(dto: RuleDto) -> Result<Rule, NotAnEntry> {
        Ok(Rule {
            name: RuleName::kept(&dto.name)?,
            when: When::new(
                word(dto.model.as_ref(), Model::new)?,
                word(dto.agent.as_ref(), AgentName::new)?,
                word(dto.purpose.as_ref(), Purpose::new)?,
            )?,
            account: account(dto.account),
        })
    }
}

impl From<Label> for LabelDto {
    fn from(label: Label) -> LabelDto {
        LabelDto {
            id: Uuid::from_u128(label.id.0),
            subject: match label.subject {
                Subject::Call(id) => SubjectDto::Call(id.to_string()),
                Subject::ToolCall(id) => SubjectDto::ToolCall(id.to_string()),
                Subject::Prompt(id) => SubjectDto::Prompt(id.to_string()),
                Subject::Session(id) => SubjectDto::Session(id.to_string()),
                Subject::Agent(id) => SubjectDto::Agent(id.to_string()),
                Subject::MadeWith(id) => SubjectDto::MadeWith(id.to_string()),
            },
            says: match label.says {
                Says::Account(at) => SaysDto::Account {
                    chart: Uuid::from_u128(at.chart.0),
                    version: Uuid::from_u128(at.version.0),
                    account: uuid(at.account),
                },
                Says::NoAccount => SaysDto::NoAccount,
                Says::Tag(tag) => SaysDto::Tag(tag.as_str().to_string()),
                Says::NoTag(tag) => SaysDto::NoTag(tag.as_str().to_string()),
            },
            by: label.evidence.by.to_string(),
            at_unix_nanos: label.evidence.at.0,
            strength: match label.evidence.strength {
                Strength::Record => StrengthDto::Record,
                Strength::Estimate => StrengthDto::Estimate,
            },
            replaces: label.replaces.map(|id| Uuid::from_u128(id.0)),
        }
    }
}

impl TryFrom<LabelDto> for Label {
    type Error = NotAnEntry;

    fn try_from(dto: LabelDto) -> Result<Label, NotAnEntry> {
        Ok(Label {
            id: LabelId(dto.id.as_u128()),
            subject: match dto.subject {
                SubjectDto::Call(id) => Subject::Call(CallId::new(&id)?),
                SubjectDto::ToolCall(id) => Subject::ToolCall(ToolCallId::new(&id)?),
                SubjectDto::Prompt(id) => Subject::Prompt(PromptId::new(&id)?),
                SubjectDto::Session(id) => Subject::Session(SessionId::new(&id)?),
                SubjectDto::Agent(id) => Subject::Agent(AgentId::new(&id)?),
                SubjectDto::MadeWith(id) => Subject::MadeWith(ToolCallId::new(&id)?),
            },
            says: match dto.says {
                SaysDto::Account {
                    chart,
                    version,
                    account: id,
                } => Says::Account(AccountAt {
                    chart: ChartId(chart.as_u128()),
                    version: VersionId(version.as_u128()),
                    account: account(id),
                }),
                SaysDto::NoAccount => Says::NoAccount,
                SaysDto::Tag(text) => Says::Tag(Tag::new(&text)?),
                SaysDto::NoTag(text) => Says::NoTag(Tag::new(&text)?),
            },
            evidence: Evidence {
                by: Writer::new(&dto.by)?,
                at: Moment(dto.at_unix_nanos),
                strength: match dto.strength {
                    StrengthDto::Record => Strength::Record,
                    StrengthDto::Estimate => Strength::Estimate,
                },
            },
            replaces: dto.replaces.map(|id| LabelId(id.as_u128())),
        })
    }
}
