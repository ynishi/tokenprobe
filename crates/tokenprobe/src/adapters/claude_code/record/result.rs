//! What Claude Code says the result of a tool call came to: the commit it made, and the workflow it
//! ran. The one place the members and the words it says these in are written.
//!
//! ```text
//! a line's toolUseResult ──> gitOperation ──> commit { sha, kind }
//!   no result, or one that is a text (a tool that failed) ────> nothing said
//!   no gitOperation, or one with no commit ───────────────────> nothing said
//!   gitOperation or commit that is no object, no text `sha` ──> unusable
//!   not one tool_result block with an id in the line ─────────> unusable
//!   a `sha` that is no hash ──────────────────────────────────> unusable
//!   else ──> the tool call, the hash, and how it came about, if its `kind` is a word that is known
//!
//! a line's toolUseResult ──> runId ──> the name of the directory the records of the workflow are in
//! ```
//!
//! Of a result only these are read, and of the line the id its one `tool_result` block answers. No
//! branch, no command and no output has a place in the types here, and none is made a value on the way
//! to the members that are read ([`unbuffered`]): what a tool wrote cannot cost the fact.

use serde::Deserialize;
use tokenprobe_core::domain::call::{Commit, How};
use tokenprobe_core::domain::words::{CommitHash, ToolCallId};

use crate::adapters::claude_code::json::{Member, Obj, unbuffered};

/// Of the result of a tool call, what it says of git and of a workflow alone.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct ToolResult {
    #[serde(deserialize_with = "unbuffered")]
    git_operation: Member<Obj<GitOperation>>,
    #[serde(deserialize_with = "unbuffered")]
    run_id: Member<String>,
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
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Said {
    /// That this tool call made this commit.
    Made(ToolCallId, Commit),
    /// Nothing.
    Nothing,
    /// That one was made, in a form that cannot be used.
    Unusable,
}

/// The one tool call a line answers, by the ids its `tool_result` blocks name: the result is of one
/// only when the line answers one.
pub(super) fn sole_answered<'a>(
    mut answered: impl Iterator<Item = &'a Member<String>>,
) -> Option<ToolCallId> {
    match (answered.next(), answered.next()) {
        (Some(Member::Is(id)), None) => ToolCallId::new(id).ok(),
        _ => None,
    }
}

/// The commit a line says a tool call made. `result` is its `toolUseResult`, and `answered` the one
/// tool call it answers.
pub(super) fn made_by(result: &Member<Obj<ToolResult>>, answered: Option<&ToolCallId>) -> Said {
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
    let hash = commit.sha.value().and_then(|sha| CommitHash::new(sha).ok());
    let (Some(hash), Some(tool_call)) = (hash, answered) else {
        return Said::Unusable;
    };
    Said::Made(
        tool_call.clone(),
        Commit {
            hash,
            how: how_made(&commit.kind),
        },
    )
}

/// The word of the core for a `kind`; none when it is not known, not there or no text, and the commit
/// is kept all the same.
fn how_made(kind: &Member<String>) -> Option<How> {
    match kind.value()?.as_str() {
        "committed" => Some(How::New),
        "amended" => Some(How::Amended),
        "cherry-picked" => Some(How::CherryPicked),
        _ => None,
    }
}

/// The workflow a result says it ran, by the name of the directory its records are in: one part of a
/// path, and none that leads elsewhere.
pub(super) fn workflow_of(result: &Member<Obj<ToolResult>>) -> Option<&str> {
    let Obj(result) = result.value()?;
    let run = result.run_id.value()?;
    let is_a_name = !run.is_empty()
        && !matches!(run.as_str(), "." | "..")
        && !run.contains(['/', '\\', ':', '\0']);
    is_a_name.then_some(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(text: &str) -> Member<Obj<ToolResult>> {
        Member::Is(serde_json::from_str(text).expect("a result"))
    }

    #[test]
    fn the_name_of_a_workflow_is_one_part_of_a_path() {
        let of = |run: &str| {
            let result = result(&format!(r#"{{"runId":{run},"stdout":"\ud800"}}"#));
            workflow_of(&result).map(str::to_owned)
        };
        assert_eq!(of(r#""wf_1""#).as_deref(), Some("wf_1"));
        for run in [
            r#""""#,
            r#"".""#,
            r#""..""#,
            r#""../x""#,
            r#""a\\b""#,
            r#""/srv""#,
            "7",
            "null",
        ] {
            assert_eq!(of(run), None, "{run}");
        }
        assert_eq!(workflow_of(&Member::Wrong), None);
    }

    #[test]
    fn a_result_is_of_the_one_tool_call_the_line_answers() {
        let is = |id: &str| Member::Is(id.to_owned());
        let sole = |ids: &[Member<String>]| sole_answered(ids.iter()).map(|id| id.to_string());
        assert_eq!(sole(&[is("t1")]).as_deref(), Some("t1"));
        for ids in [
            vec![],
            vec![is("t1"), is("t2")],
            vec![is("")],
            vec![Member::Wrong],
        ] {
            assert_eq!(sole(&ids), None);
        }
    }
}
