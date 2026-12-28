//! The commit Claude Code says a tool call made: the one place the members and
//! the words it says it in are written.
//!
//! ```text
//! a line's toolUseResult ──> gitOperation ──> commit { sha, kind }
//!   no result, or one that is a text (a tool that failed) ────> nothing said
//!   no gitOperation, or one with no commit ───────────────────> nothing said
//!   gitOperation or commit that is no object, no text `sha` ──> unusable
//!   not one tool_result block with an id in the line ─────────> unusable
//!   else ──> MadeByToolCall, its `kind` as a word of tokenprobe's own, if known
//! ```
//!
//! Of a result only `sha` and `kind` are read, and of the line the id its one
//! `tool_result` block answers. No branch, no command and no output has a place
//! in the types here, and none is made a value on the way to the members that are
//! read ([`unbuffered`]): what a tool wrote cannot cost the fact. The hash is
//! handed over as the record gives it.

use serde::Deserialize;

use super::shape::{Member, unbuffered};
use crate::reader::domain::ids::ToolCallId;
use crate::reader::domain::made::{HowMade, MadeCommit};
use crate::reader::object::Obj;
use crate::reader::ports::MadeByToolCall;

/// Of the result of a tool call, what it says of git alone.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct ToolResult {
    #[serde(deserialize_with = "unbuffered")]
    git_operation: Member<Obj<GitOperation>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct GitOperation {
    #[serde(deserialize_with = "unbuffered")]
    commit: Member<Obj<CommitSaid>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CommitSaid {
    sha: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    kind: Member<String>,
}

/// What a line says of a commit a tool call made.
pub(super) enum Said {
    /// That this tool call made this commit.
    Made(MadeByToolCall),
    /// Nothing.
    Nothing,
    /// That one was made, in a form that cannot be used.
    Unusable,
}

/// What a line says. `result` is its `toolUseResult`, and `answered` the ids
/// its `tool_result` blocks answer.
pub(super) fn made_by<'a>(
    result: &Member<Obj<ToolResult>>,
    mut answered: impl Iterator<Item = &'a Member<String>>,
) -> Said {
    let Member::Is(Obj(result)) = result else {
        return Said::Nothing;
    };
    let operation = match &result.git_operation {
        Member::Missing => return Said::Nothing,
        Member::Wrong => return Said::Unusable,
        Member::Is(Obj(operation)) => operation,
    };
    let commit = match &operation.commit {
        Member::Missing => return Said::Nothing,
        Member::Wrong => return Said::Unusable,
        Member::Is(Obj(commit)) => commit,
    };
    let Member::Is(hash) = &commit.sha else {
        return Said::Unusable;
    };
    // The result is of one tool call only when the line answers one.
    let (Some(Member::Is(id)), None) = (answered.next(), answered.next()) else {
        return Said::Unusable;
    };
    let Ok(tool_call) = ToolCallId::try_from(id.as_str()) else {
        return Said::Unusable;
    };
    Said::Made(MadeByToolCall {
        tool_call,
        commit: MadeCommit {
            hash: hash.clone(),
            how: how_made(&commit.kind),
        },
    })
}

/// The word of tokenprobe's own for a `kind`; none when it is not known, not
/// there or no text, and the commit is kept all the same.
fn how_made(kind: &Member<String>) -> Option<HowMade> {
    let Member::Is(kind) = kind else {
        return None;
    };
    match kind.as_str() {
        "committed" => Some(HowMade::New),
        "amended" => Some(HowMade::Amended),
        "cherry-picked" => Some(HowMade::CherryPicked),
        _ => None,
    }
}
