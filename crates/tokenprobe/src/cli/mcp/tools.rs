//! The tools of `tokenprobe mcp`: their descriptions for `tools/list`, and a
//! call of one turned into a call of the ledger (ADR-112).
//!
//! ```text
//! ToolCallAsked { name, arguments, tool_use_id }
//!   WorkTool::from_name(name)            none ─> -32602
//!   the arguments, by their names        one the tool does not take ─> -32602
//!   the arguments, by their form         a member of the wrong type ─> -32602
//!   a tool that writes and no tool_use_id ─> isError no_tool_call (nothing opened)
//!   work_start | work_continue | work_stop ─> Ledger::work_mark_by_tool(asked, scope, call)
//!   work_say                               ─> Ledger::work_say_by_tool(work, says, call)
//!   work_status                            ─> Ledger::work_marks, work_declarations
//!   ─> the text of output::{tool_mark_text, tool_say_text, tool_status_text}
//!   what the ledger refused or could not do ─> isError "<word>: <sentence>"
//! ```
//!
//! Invariants:
//!
//! - This module decides nothing of a mark or a statement: whether a tool call
//!   is tied, which session, run and worktree it has, and whether the mark is
//!   accepted are the core's ([`tokenprobe::app::work::mark_by_tool`]). It
//!   reads only the form of the arguments and the id of the tool call.
//! - A tool takes the arguments [`takes`] names and no other: they are the
//!   properties of its schema, and a call with another is refused with
//!   `-32602` before anything is opened. `scope` is an argument of the three
//!   tools that mark alone.
//! - It reads neither the environment nor the working directory.
//! - A tool that could not do what it was asked answers a result with
//!   `isError`, whose text begins with a word a reader can test
//!   (`no_tool_call`, `ledger`, `work_id`, `work_label`, the words of
//!   `wire_names::tool_call_refused`, `recorded_at_once`, `refused`,
//!   `written_unread`, `failed`) followed by a sentence that says what to do.

use serde_json::{Map, Value, json};
use tokenprobe::app::work::{SayError, ToolScope, WorkError};
use tokenprobe::domain::ids::ToolCallId;
use tokenprobe::domain::placement::DeclaredWork;
use tokenprobe::domain::work::{WorkAsked, WorkId, WorkLabel, WorkRefused, WorkStated};
use tokenprobe::infra::wire_names;
use tokenprobe::infra::work_tools::WorkTool;

use super::rpc::{ToolCallAsked, tool_result};
use crate::cli::error::{CliError, chain};
use crate::cli::output::{tool_mark_text, tool_say_text, tool_status_text};
use crate::cli::{Access, Opener};

/// The descriptions of the tools, for `tools/list`.
pub(super) fn list() -> Vec<Value> {
    let scope = json!({
        "type": "string",
        "enum": ["session", "worktree"],
        "description": "The scope the mark applies to: the session the tool call is made in \
                        (the default), or the worktree of the directory it is made in.",
    });
    let id = json!({"type": "string", "description": "The id of the piece of work: an issue key, a task name."});
    WorkTool::ALL
        .into_iter()
        .map(|tool| {
            let (description, properties, required): (&str, Value, Vec<&str>) = match tool {
                WorkTool::Start => (
                    "Start a piece of work in this prompt: the calls of the prompt you are working \
                     in, made before and after, and the prompts of the scope after it, are \
                     bundled into the work by tokenprobe. The work open in the scope is closed.",
                    json!({
                        "id": id,
                        "label": {"type": "string", "description": "The word the work is shown with."},
                        "scope": scope,
                    }),
                    vec!["id"],
                ),
                WorkTool::Continue => (
                    "Continue a piece of work started before, in this prompt and the prompts of \
                     the scope after it. Without an id, the work the last stop closed.",
                    json!({"id": id, "scope": scope}),
                    vec![],
                ),
                WorkTool::Stop => (
                    "Stop the work open in the scope: the prompts after it are in no work. The \
                     prompt you are working in stays in the work it is in.",
                    json!({"scope": scope}),
                    vec![],
                ),
                WorkTool::Status => (
                    "Tell the work open now in every scope of the ledger. It writes nothing.",
                    json!({}),
                    vec![],
                ),
                WorkTool::Say => (
                    "Say that a piece of work is done or dropped. It is kept beside the work as \
                     what was said, and places nothing.",
                    json!({
                        "id": id,
                        "says": {"type": "string", "enum": ["done", "dropped"]},
                    }),
                    vec!["id", "says"],
                ),
            };
            json!({
                "name": tool.name(),
                "description": description,
                "inputSchema": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false,
                },
            })
        })
        .collect()
}

/// The names of the arguments `tool` takes: the properties of its schema in
/// [`list`], and the only names a call of it may carry.
fn takes(tool: WorkTool) -> &'static [&'static str] {
    match tool {
        WorkTool::Start => &["id", "label", "scope"],
        WorkTool::Continue => &["id", "scope"],
        WorkTool::Stop => &["scope"],
        WorkTool::Status => &[],
        WorkTool::Say => &["id", "says"],
    }
}

/// What a call of a tool came to: the result of `tools/call`.
///
/// # Errors
///
/// A sentence for `-32602`: the tool is not one the server has, an argument
/// is one the tool does not take, or an argument is not of the form the tool
/// takes.
pub(super) fn call(asked: &ToolCallAsked, open: &dyn Opener) -> Result<Value, &'static str> {
    let tool = WorkTool::from_name(&asked.name).ok_or("the server has no such tool")?;
    let arguments = Arguments(&asked.arguments);
    // The name and the form of every argument are checked before anything is
    // opened.
    arguments.only(takes(tool))?;
    let wanted = match tool {
        WorkTool::Start => Wanted::Mark(
            Marking::Start {
                id: arguments.required_text("id")?,
                label: arguments.text("label")?,
            },
            arguments.scope()?,
        ),
        WorkTool::Continue => {
            Wanted::Mark(Marking::Continue(arguments.text("id")?), arguments.scope()?)
        }
        WorkTool::Stop => Wanted::Mark(Marking::Stop, arguments.scope()?),
        WorkTool::Status => Wanted::Status,
        WorkTool::Say => Wanted::Say {
            id: arguments.required_text("id")?,
            says: arguments.says()?,
        },
    };
    Ok(match answer(wanted, asked.tool_use_id.as_deref(), open) {
        Ok(text) => tool_result(&text, false),
        Err(text) => tool_result(&text, true),
    })
}

/// What a tool is asked, its arguments read for their form.
enum Wanted<'a> {
    Mark(Marking<'a>, ToolScope),
    Status,
    Say { id: &'a str, says: WorkStated },
}

/// What a tool that marks is asked.
enum Marking<'a> {
    Start { id: &'a str, label: Option<&'a str> },
    Continue(Option<&'a str>),
    Stop,
}

/// The text of the answer, or of the error, of a tool whose arguments have
/// the form it takes.
fn answer(
    wanted: Wanted<'_>,
    tool_use_id: Option<&str>,
    open: &dyn Opener,
) -> Result<String, String> {
    match wanted {
        Wanted::Status => {
            let (location, ledger) = open.open(Access::Read).map_err(ledger_error)?;
            let (marks, damaged) = ledger
                .work_marks()
                .map_err(|source| format!("failed: {}", chain(&source)))?;
            let (declarations, damaged_declarations) = ledger
                .work_declarations()
                .map_err(|source| format!("failed: {}", chain(&source)))?;
            let declared = DeclaredWork::of(&marks, &declarations);
            Ok(tool_status_text(
                &location,
                &marks,
                &declared,
                damaged.files().iter().chain(damaged_declarations.files()),
            ))
        }
        Wanted::Mark(marking, scope) => {
            let call = tool_call(tool_use_id)?;
            let asked = match marking {
                Marking::Start { id, label } => WorkAsked::Start {
                    work: work_id(id)?,
                    label: label.map(work_label).transpose()?,
                },
                Marking::Continue(id) => WorkAsked::Continue(id.map(work_id).transpose()?),
                Marking::Stop => WorkAsked::Stop,
            };
            let (location, ledger) = open.open(Access::Write).map_err(ledger_error)?;
            let marked = ledger
                .work_mark_by_tool(asked, scope, call)
                .map_err(|error| mark_error(&error))?;
            Ok(tool_mark_text(location, &marked))
        }
        Wanted::Say { id, says } => {
            let call = tool_call(tool_use_id)?;
            let work = work_id(id)?;
            let (location, ledger) = open.open(Access::Write).map_err(ledger_error)?;
            let said = ledger
                .work_say_by_tool(work, says, call)
                .map_err(|error| say_error(&error))?;
            Ok(tool_say_text(location, &said))
        }
    }
}

/// The id of the tool call the agent gave in `_meta`.
fn tool_call(tool_use_id: Option<&str>) -> Result<ToolCallId, String> {
    let missing = || {
        "no_tool_call: the call carried no id of its tool call (`_meta` \
         `claudecode/toolUseId`), so it cannot be tied to the prompt it was made in; \
         nothing was written"
            .to_owned()
    };
    let text = tool_use_id.ok_or_else(missing)?;
    ToolCallId::try_from(text).map_err(|source| {
        format!(
            "no_tool_call: the id of the tool call is not an id ({source}); nothing was written"
        )
    })
}

/// The id of the work `text` names.
fn work_id(text: &str) -> Result<WorkId, String> {
    WorkId::try_from(text).map_err(|source| {
        format!("work_id: the id of the work is not an id ({source}); nothing was written")
    })
}

/// The label `text` gives.
fn work_label(text: &str) -> Result<WorkLabel, String> {
    WorkLabel::try_from(text).map_err(|source| {
        format!("work_label: the label is not a word ({source}); nothing was written")
    })
}

/// The text of a ledger that could not be opened.
fn ledger_error(error: CliError) -> String {
    format!("ledger: {}; nothing was written", error.line())
}

/// The text of what a mark came to when it was not kept.
fn mark_error(error: &WorkError) -> String {
    match error {
        WorkError::ToolCall(refused) => {
            format!(
                "{}: {}",
                wire_names::tool_call_refused(refused),
                chain(error)
            )
        }
        WorkError::Refused(WorkRefused::RecordedAtOnce) => "recorded_at_once: another writer \
             (another tool call, or a `work` command) wrote a mark in the same place first, so \
             this tool call wrote nothing; call the tool again, and the new call follows that mark"
            .to_owned(),
        WorkError::Refused(_) => format!("refused: {}", chain(error)),
        _ if error.was_written() => format!(
            "written_unread: the mark was written and could not be read back: {}",
            chain(error)
        ),
        _ => format!("failed: {}", chain(error)),
    }
}

/// The text of what a statement came to when it was not kept.
fn say_error(error: &SayError) -> String {
    match error {
        SayError::ToolCall(refused) => {
            format!(
                "{}: {}",
                wire_names::tool_call_refused(refused),
                chain(error)
            )
        }
        SayError::Refused(_) => format!("refused: {}", chain(error)),
        _ if error.was_written() => format!(
            "written_unread: the statement was written and could not be read back: {}",
            chain(error)
        ),
        _ => format!("failed: {}", chain(error)),
    }
}

/// The arguments of a call, read for their form.
struct Arguments<'a>(&'a Map<String, Value>);

impl<'a> Arguments<'a> {
    /// Whether every argument is one of `names`.
    fn only(&self, names: &[&str]) -> Result<(), &'static str> {
        if self.0.keys().all(|name| names.contains(&name.as_str())) {
            Ok(())
        } else {
            Err("an argument is one the tool does not take")
        }
    }

    /// The text of `name`, none when it is absent or null.
    fn text(&self, name: &str) -> Result<Option<&'a str>, &'static str> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.as_str())),
            Some(_) => Err("an argument that is a text is of another type"),
        }
    }

    /// The text of `name`, which the tool requires.
    fn required_text(&self, name: &str) -> Result<&'a str, &'static str> {
        self.text(name)?
            .ok_or("an argument the tool requires is missing")
    }

    /// The scope asked: the session when none is given.
    fn scope(&self) -> Result<ToolScope, &'static str> {
        match self.text("scope")? {
            None | Some("session") => Ok(ToolScope::Session),
            Some("worktree") => Ok(ToolScope::Worktree),
            Some(_) => Err("the scope is `session` or `worktree`"),
        }
    }

    /// What `work_say` says.
    fn says(&self) -> Result<WorkStated, &'static str> {
        match self.required_text("says")? {
            "done" => Ok(WorkStated::Done),
            "dropped" => Ok(WorkStated::Dropped),
            _ => Err("`says` is `done` or `dropped`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_listed_with_an_object_schema() {
        let tools = list();
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(
            names,
            [
                "work_start",
                "work_continue",
                "work_stop",
                "work_status",
                "work_say"
            ]
        );
        for tool in &tools {
            assert_eq!(tool["inputSchema"]["type"], json!("object"));
        }
    }

    #[test]
    fn the_properties_of_a_schema_are_the_arguments_the_tool_takes() {
        for (tool, listed) in WorkTool::ALL.into_iter().zip(list()) {
            let mut properties: Vec<&str> = listed["inputSchema"]["properties"]
                .as_object()
                .map(|properties| properties.keys().map(String::as_str).collect())
                .unwrap_or_default();
            properties.sort_unstable();
            let mut taken = takes(tool).to_vec();
            taken.sort_unstable();
            assert_eq!(properties, taken, "{}", tool.name());
        }
    }

    #[test]
    fn an_argument_the_tool_does_not_take_is_an_error_of_the_parameters() {
        struct Never;
        impl Opener for Never {
            fn open(
                &self,
                _access: Access,
            ) -> Result<
                (
                    crate::cli::location::Location,
                    tokenprobe::infra::ledger::Ledger,
                ),
                CliError,
            > {
                Err(CliError::NoWorkingDir)
            }
        }
        for (name, arguments) in [
            ("work_start", json!({"id": "issue-1", "colour": "red"})),
            ("work_status", json!({"scope": "worktree"})),
            (
                "work_say",
                json!({"id": "issue-1", "says": "done", "scope": "session"}),
            ),
        ] {
            let Value::Object(arguments) = arguments else {
                return;
            };
            let asked = ToolCallAsked {
                name: name.to_owned(),
                arguments,
                tool_use_id: Some("toolu_1".to_owned()),
            };
            assert_eq!(
                call(&asked, &Never),
                Err("an argument is one the tool does not take"),
                "{name}"
            );
        }
    }

    #[test]
    fn an_argument_of_another_type_or_word_is_refused_before_anything_is_opened() {
        let arguments = json!({"id": 3, "scope": "everywhere", "says": "maybe"});
        let Value::Object(arguments) = arguments else {
            return;
        };
        let read = Arguments(&arguments);
        assert!(read.text("id").is_err());
        assert!(read.scope().is_err());
        assert!(read.says().is_err());
        let empty = Map::new();
        assert_eq!(Arguments(&empty).scope(), Ok(ToolScope::Session));
        assert!(Arguments(&empty).required_text("id").is_err());
    }

    #[test]
    fn a_mark_another_writer_put_first_is_answered_recorded_at_once() {
        // Another writer puts its mark between the tool's check and its put:
        // the core's racing store makes it (`app::work`); here, the answer.
        let text = mark_error(&WorkError::Refused(WorkRefused::RecordedAtOnce));
        assert_eq!(text.split(':').next(), Some("recorded_at_once"), "{text}");
        assert!(text.contains("call the tool again"), "{text}");
        assert!(text.contains("wrote nothing"), "{text}");
    }

    #[test]
    fn a_tool_the_server_does_not_have_is_an_error_of_the_parameters() {
        let asked = ToolCallAsked {
            name: "work_place".to_owned(),
            arguments: Map::new(),
            tool_use_id: Some("toolu_1".to_owned()),
        };
        struct Never;
        impl Opener for Never {
            fn open(
                &self,
                _access: Access,
            ) -> Result<
                (
                    crate::cli::location::Location,
                    tokenprobe::infra::ledger::Ledger,
                ),
                CliError,
            > {
                Err(CliError::NoWorkingDir)
            }
        }
        assert!(call(&asked, &Never).is_err());
    }
}
