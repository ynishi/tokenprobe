//! The form an entry is kept in, and the way to and from the values of the core.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::IgnoredAny;
use serde::de::value::{Error as Unnamed, StringDeserializer};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use strum::EnumDiscriminants;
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
    /// The file of a chart is of another version of the form.
    #[error("it is of version {0} of the form, which this tokenprobe does not know")]
    Version(u32),
    /// The file of a chart has members this program does not know; where each stands.
    #[error("it has members this tokenprobe does not know: {0}")]
    Member(String),
    /// An entry of a line is not one name with what it holds.
    #[error("an entry that is not of one kind")]
    NotOneKind,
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

/// A line that is written.
#[derive(Serialize)]
pub struct BatchDto {
    pub v: u32,
    pub entries: Vec<EntryDto>,
}

/// A line that is read: its entries, each as it stands, and nothing of its version.
#[derive(Deserialize)]
pub struct LineDto<'a> {
    #[serde(borrow)]
    pub entries: Vec<&'a RawValue>,
}

/// The kind an entry names; none when this program does not know it.
pub fn kind_of(entry: &RawValue) -> Result<Option<KindDto>, NotAnEntry> {
    let named: BTreeMap<String, IgnoredAny> = serde_json::from_str(entry.get())?;
    let mut names = named.into_keys();
    match (names.next(), names.next()) {
        // A name that is none of the kinds is the one way this can fail.
        (Some(name), None) => {
            Ok(KindDto::deserialize(StringDeserializer::<Unnamed>::new(name)).ok())
        }
        _ => Err(NotAnEntry::NotOneKind),
    }
}

/// Which of the lines of a write an entry goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOf {
    /// Of the kinds the release 0.3.0 knows.
    Released,
    /// Of the kinds added after it.
    Added,
}

impl KindDto {
    /// The line of a kind: 0.3.0 passes over a whole line with a kind it does not know.
    pub fn line(self) -> LineOf {
        match self {
            KindDto::Call
            | KindDto::Unread
            | KindDto::Link
            | KindDto::Chart
            | KindDto::Rules
            | KindDto::Group
            | KindDto::Label => LineOf::Released,
            KindDto::Made
            | KindDto::MadeIn
            | KindDto::MadeInSkill
            | KindDto::WorkedOn
            | KindDto::Prices => LineOf::Added,
        }
    }
}

#[derive(Serialize, Deserialize, EnumDiscriminants)]
#[serde(rename_all = "snake_case")]
#[strum_discriminants(name(KindDto), derive(Deserialize), serde(rename_all = "snake_case"))]
#[cfg_attr(test, strum_discriminants(derive(strum::EnumIter)))]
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
struct AgentDto {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

#[derive(Serialize, Deserialize)]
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

/// What holds the kinds of 0.3.0 to the members and the choices they have there.
#[cfg(test)]
pub(super) mod shape {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    const KEEP: &str = "0.3.0 reads this kind and passes over the whole line of one that has \
                        more: add a new kind of entry instead (ADR-168)";

    /// The entry is written as 0.3.0 writes it.
    pub fn written(value: impl Serialize, expected: Value) {
        assert_eq!(serde_json::to_value(value).unwrap(), expected, "{KEEP}");
    }

    /// The choices of a value are those of 0.3.0.
    pub fn choices<T: for<'de> Deserialize<'de>>(expected: &[&str]) {
        // The refusal of a choice not known names every one there is.
        let said = serde_json::from_str::<T>(r#"{"?":null}"#).err().unwrap();
        let said = said.to_string();
        let choices: Vec<&str> = said.split('`').skip(3).step_by(2).collect();
        assert_eq!(choices, expected, "{KEEP}");
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use strum::IntoEnumIterator;

    use super::shape::{choices, written};
    use super::*;

    const ONE: &str = "00000000-0000-0000-0000-000000000001";
    const TWO: &str = "00000000-0000-0000-0000-000000000002";

    #[test]
    fn a_call_and_an_unread_input_have_the_shape_of_0_3_0() {
        choices::<PathDto>(&["event", "record"]);
        for (path, said) in [(PathDto::Event, "event"), (PathDto::Record, "record")] {
            let call = CallDto {
                path,
                id: "c".into(),
                session: "s".into(),
                agent: Some(AgentDto {
                    id: "a".into(),
                    name: Some("n".into()),
                }),
                prompt: Some("p".into()),
                model: Some("m".into()),
                purpose: Some("u".into()),
                at_unix_nanos: Some(5),
                input: 6,
                output: 7,
                cache_read: 8,
                cache_write: 9,
                cache_write_split: Some((3, 4)),
                reported_cost: Some("r".into()),
            };
            written(
                EntryDto::Call(call),
                json!({ "call": {
                    "path": said, "id": "c", "session": "s", "agent": { "id": "a", "name": "n" },
                    "prompt": "p", "model": "m", "purpose": "u", "at_unix_nanos": 5,
                    "input": 6, "output": 7, "cache_read": 8, "cache_write": 9,
                    "cache_write_split": [3, 4], "reported_cost": "r",
                }}),
            );
        }
        for (path, said) in [(PathDto::Event, "event"), (PathDto::Record, "record")] {
            let unread = UnreadDto {
                digest: "d".into(),
                size: 2,
                path,
                why: "w".into(),
                at_unix_nanos: 5,
            };
            written(
                EntryDto::Unread(unread),
                json!({ "unread": {
                    "digest": "d", "size": 2, "path": said, "why": "w", "at_unix_nanos": 5,
                }}),
            );
        }
    }

    #[test]
    fn rules_and_a_group_have_the_shape_of_0_3_0() {
        let rule = RuleDto {
            name: "n".into(),
            model: Some("m".into()),
            agent: Some("a".into()),
            purpose: Some("u".into()),
            account: Uuid::from_u128(2),
        };
        let rules = EntryDto::Rules {
            id: Uuid::from_u128(1),
            by: "me".into(),
            at_unix_nanos: 5,
            chart: Uuid::from_u128(2),
            rules: vec![rule],
        };
        written(
            rules,
            json!({ "rules": {
                "id": ONE, "by": "me", "at_unix_nanos": 5, "chart": TWO,
                "rules": [
                    { "name": "n", "model": "m", "agent": "a", "purpose": "u", "account": TWO },
                ],
            }}),
        );
        let group = EntryDto::Group {
            name: "g".into(),
            tags: BTreeSet::from(["#a".to_string()]),
        };
        written(group, json!({ "group": { "name": "g", "tags": ["#a"] } }));
    }

    #[test]
    fn a_label_has_the_shape_of_0_3_0() {
        choices::<SubjectDto>(&[
            "call",
            "tool_call",
            "prompt",
            "session",
            "agent",
            "made_with",
        ]);
        choices::<SaysDto>(&["account", "no_account", "tag", "no_tag"]);
        choices::<StrengthDto>(&["record", "estimate"]);
        let id = || "x".to_string();
        let subjects = [
            (SubjectDto::Call(id()), "call"),
            (SubjectDto::ToolCall(id()), "tool_call"),
            (SubjectDto::Prompt(id()), "prompt"),
            (SubjectDto::Session(id()), "session"),
            (SubjectDto::Agent(id()), "agent"),
            (SubjectDto::MadeWith(id()), "made_with"),
        ];
        let label = |subject, says, strength| {
            EntryDto::Label(LabelDto {
                id: Uuid::from_u128(1),
                subject,
                says,
                by: "me".into(),
                at_unix_nanos: 5,
                strength,
                replaces: Some(Uuid::from_u128(2)),
            })
        };
        let expected = |subject: Value, says: Value, strength: &str| {
            json!({ "label": {
                "id": ONE, "subject": subject, "says": says, "by": "me",
                "at_unix_nanos": 5, "strength": strength, "replaces": TWO,
            }})
        };
        for (subject, name) in subjects {
            written(
                label(subject, SaysDto::NoAccount, StrengthDto::Record),
                expected(json!({ name: "x" }), json!("no_account"), "record"),
            );
        }
        let account = SaysDto::Account {
            chart: Uuid::from_u128(1),
            version: Uuid::from_u128(2),
            account: Uuid::from_u128(1),
        };
        let says = [
            (
                account,
                json!({ "account": { "chart": ONE, "version": TWO, "account": ONE } }),
            ),
            (SaysDto::Tag(id()), json!({ "tag": "x" })),
            (SaysDto::NoTag(id()), json!({ "no_tag": "x" })),
        ];
        for (says, said) in says {
            written(
                label(SubjectDto::Call(id()), says, StrengthDto::Estimate),
                expected(json!({ "call": "x" }), said, "estimate"),
            );
        }
    }

    #[test]
    fn the_kinds_0_3_0_knows_and_no_other_are_on_its_line() {
        let known = ["call", "unread", "link", "chart", "rules", "group", "label"];
        let known = known.map(|name| serde_json::from_value::<KindDto>(name.into()).unwrap());
        for kind in KindDto::iter() {
            let released = kind.line() == LineOf::Released;
            assert_eq!(released, known.contains(&kind), "{kind:?}");
        }
    }

    #[test]
    fn an_entry_of_no_kind_or_of_two_is_no_entry() {
        for entry in [
            "{}",
            r#"{"later":{},"other":{}}"#,
            r#"{"call":{},"later":{}}"#,
        ] {
            let entry: &RawValue = serde_json::from_str(entry).unwrap();
            assert!(matches!(kind_of(entry), Err(NotAnEntry::NotOneKind)));
        }
    }

    /// Puts a member nobody knows into every object of an entry whose members are known by name.
    fn with_a_later_member(entry: &mut Value) {
        let (kind, held) = entry.as_object_mut().unwrap().iter_mut().next().unwrap();
        // What these two hold names a choice first, and its members are inside.
        let held = match kind.as_str() {
            "link" | "chart" => held.as_object_mut().unwrap().values_mut().next().unwrap(),
            _ => held,
        };
        held["later_member"] = true.into();
    }

    #[test]
    fn each_kind_has_the_name_its_entry_is_written_under() {
        let samples = [
            json!({ "call": {
                "path": "event", "id": "c", "session": "s",
                "input": 0, "output": 0, "cache_read": 0, "cache_write": 0,
            }}),
            json!({ "unread": {
                "digest": "d", "size": 0, "path": "event", "why": "w", "at_unix_nanos": 0,
            }}),
            json!({ "link": { "continues": { "session": "s", "prompt": "p", "tool_call": "t" } } }),
            json!({ "made": { "tool_call": "t", "commit": "c" } }),
            json!({ "made_in": { "call": "c" } }),
            json!({ "made_in_skill": { "call": "c", "skill": "s" } }),
            json!({ "worked_on": { "call": "c", "tool_call": "t" } }),
            json!({ "chart": { "opened": { "id": ONE, "name": "n" } } }),
            json!({ "rules": {
                "id": ONE, "by": "me", "at_unix_nanos": 0, "chart": ONE, "rules": [],
            }}),
            json!({ "prices": {
                "line": "l", "basis": "b", "by": "me", "at_unix_nanos": 0, "prices": [],
            }}),
            json!({ "group": { "name": "g", "tags": [] } }),
            json!({ "label": {
                "id": ONE, "subject": { "call": "c" }, "says": "no_account", "by": "me",
                "at_unix_nanos": 0, "strength": "record",
            }}),
        ];
        let mut seen = Vec::new();
        for sample in samples {
            let entry: EntryDto = serde_json::from_value(sample.clone()).unwrap();
            let kind = KindDto::from(&entry);
            let written = serde_json::to_value(&entry).unwrap();
            // A member not known is ignored in each of them.
            let mut later = sample;
            with_a_later_member(&mut later);
            let read: EntryDto = serde_json::from_value(later).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), written);
            let name = written.as_object().unwrap().keys().next().unwrap().clone();
            assert_eq!(
                serde_json::from_value::<KindDto>(name.into()).unwrap(),
                kind
            );
            seen.push(kind);
        }
        assert!(KindDto::iter().all(|kind| seen.contains(&kind)));
    }
}
