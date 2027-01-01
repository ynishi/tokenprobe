//! The labels of the ledger of JSON lines.

use rusqlite::Connection;
use serde_json::value::RawValue;
use tokenprobe_core::domain::evidence::{Evidence, Strength};
use tokenprobe_core::domain::label::{Label, Says, Subject};
use tokenprobe_core::domain::words::{
    AccountAt, AccountId, AgentId, CallId, ChartId, LabelId, Moment, PromptId, SessionId,
    ToolCallId, VersionId, Writer,
};

use super::dto::{LabelDto, SaysDto, StrengthDto, SubjectDto};
use super::{Follow, Old, PassedBy};
use crate::store::failed::Fault;
use crate::store::label::{put, warrant_of};
use crate::store::value::{tag, word};

pub(crate) const LABEL: Old = Old {
    follow: Follow::BeforeUse,
    kinds: &["label"],
    take,
};

/// A label is taken in whatever it names: it was right when it was given, and what it names may
/// come later.
fn take(db: &Connection, _: &str, holds: &RawValue) -> Result<(), PassedBy> {
    Ok(put(db, &label(serde_json::from_str(holds.get())?)?)?)
}

fn label(dto: LabelDto) -> Result<Label, Fault> {
    let subject = match dto.subject {
        SubjectDto::Call(id) => Subject::Call(word(id, CallId::kept)?),
        SubjectDto::ToolCall(id) => Subject::ToolCall(word(id, ToolCallId::kept)?),
        SubjectDto::Prompt(id) => Subject::Prompt(word(id, PromptId::kept)?),
        SubjectDto::Session(id) => Subject::Session(word(id, SessionId::kept)?),
        SubjectDto::Agent(id) => Subject::Agent(word(id, AgentId::kept)?),
        SubjectDto::MadeWith(id) => Subject::MadeWith(word(id, ToolCallId::kept)?),
    };
    let says = match dto.says {
        SaysDto::Account {
            chart,
            version,
            account,
        } => Says::Gives(AccountAt {
            chart: ChartId::of(chart.as_u128()),
            version: VersionId::of(version.as_u128()),
            account: AccountId::of(account.as_u128()),
        }),
        SaysDto::NoAccount => Says::TakesBack,
        SaysDto::Tag(text) => Says::Tag(tag(&text)?),
        SaysDto::NoTag(text) => Says::NoTag(tag(&text)?),
    };
    let strength = match dto.strength {
        StrengthDto::Record => Strength::Record,
        StrengthDto::Estimate => Strength::Estimate,
    };
    let evidence = Evidence {
        by: word(dto.by, Writer::kept)?,
        at: Moment::at(dto.at_unix_nanos),
        // No entry of that ledger says what a label rests on.
        warrant: warrant_of(None, strength, &subject),
        // No entry of that ledger says it.
        corrects: false,
    };
    let replaces = dto.replaces.map(|id| LabelId::of(id.as_u128()));
    let id = LabelId::of(dto.id.as_u128());
    Ok(Label::kept(id, subject, says, evidence, replaces))
}
