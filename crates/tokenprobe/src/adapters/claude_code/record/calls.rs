//! What a line says of tool calls, of every tool, and of where it was received. It is told whatever else
//! of the line can be used, and counts no line of its own.
//!
//! ```text
//! a response ──> gitBranch, cwd ─────────> the site of its call (see `site`)
//!            └─> each `tool_use` block ──> a tool call of it: the tool, the places it worked on
//! a result ──> the commit its tool call made, the workflow it ran (see `result`)
//! a notice of a finished tool call ──> the prompt it began, the tool calls its text names
//! ```
//!
//! A tool call that runs on in the background ends with a notice, which begins a prompt of its own. The
//! record marks such a line by its origin; the tool call it is about stands in its text as
//! `<tool-use-id>`, as measured with Claude Code. When that form changes, nothing is told of it.
//!
//! A block of a form that is not known is passed over alone, and counted. What none of the structures
//! here reads, the output of a tool among it, costs nothing: every one on the way to a member that is
//! read is taken [`unbuffered`].

use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use tokenprobe_core::domain::call::Commit;
use tokenprobe_core::domain::words::{CallId, PromptId, SessionId, ToolCallId, ToolName};

use super::line::Origin;
use super::result::{Said, ToolResult, made_by, sole_answered, workflow_of};
use super::site::{PlaceInput, site_of};
use super::walk::NOTICE;
use crate::adapters::claude_code::facts::{Telling, count};
use crate::adapters::shared::read::Unused;
use crate::adapters::shared::repos::Repos;
use crate::adapters::wire::json::{Member, Obj, member_of, opens_an_object, unbuffered};

/// What stands around the id of the tool call in the text of a notice.
const OPEN: &str = "<tool-use-id>";
const CLOSE: &str = "</tool-use-id>";

/// What a line is read for here. A member of another form costs that member alone.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ToolLine {
    session_id: Member<String>,
    agent_id: Member<String>,
    prompt_id: Member<String>,
    request_id: Member<String>,
    git_branch: Member<String>,
    cwd: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    origin: Member<Obj<Origin>>,
    #[serde(deserialize_with = "unbuffered")]
    message: Member<Obj<ToolMessage>>,
    #[serde(deserialize_with = "unbuffered")]
    tool_use_result: Member<Obj<ToolResult>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ToolMessage {
    #[serde(deserialize_with = "unbuffered")]
    content: Member<Content>,
}

/// A text, or a list of blocks. Read by hand: serde's untagged enum would make a value of all that a
/// block holds.
enum Content {
    Text(String),
    Blocks(Vec<Member<Obj<ToolBlock>>>),
}

impl<'de> Deserialize<'de> for Content {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextOrBlocks;

        impl<'de> Visitor<'de> for TextOrBlocks {
            type Value = Content;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a text or a list of blocks")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
                Ok(Content::Text(text.to_owned()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut blocks = Vec::new();
                while let Some(written) = seq.next_element::<Option<&'de RawValue>>()? {
                    blocks.push(member_of(written));
                }
                Ok(Content::Blocks(blocks))
            }
        }

        deserializer.deserialize_any(TextOrBlocks)
    }
}

/// A block: its kind, the id and the name of a `tool_use` and the members of its input that say a place,
/// the id a `tool_result` answers, and the text, which is looked at in a notice only.
#[derive(Deserialize, Default)]
#[serde(default)]
struct ToolBlock {
    #[serde(rename = "type")]
    kind: Member<String>,
    id: Member<String>,
    name: Member<String>,
    tool_use_id: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    input: Member<Obj<PlaceInput>>,
    #[serde(deserialize_with = "unbuffered")]
    text: Member<String>,
}

/// That a notice about tool calls began a prompt.
pub(super) struct Begun {
    pub(super) session: SessionId,
    pub(super) prompt: PromptId,
    /// Every one its text names: the core follows none when there are several.
    pub(super) tool_calls: Vec<ToolCallId>,
}

/// That a tool call ran a workflow whose records are in the directory of this name.
pub(super) struct Workflow {
    pub(super) session: SessionId,
    pub(super) tool_call: ToolCallId,
    pub(super) run: String,
}

/// What the lines of a file say that is told once all of them are read.
#[derive(Default)]
pub(super) struct Later {
    /// The session of the first line that names one.
    pub(super) session: Option<SessionId>,
    pub(super) notices: Vec<Begun>,
    /// The commits tool calls made. The lines they were asked for on can be others.
    pub(super) made: Vec<(ToolCallId, Commit)>,
    pub(super) workflows: Vec<Workflow>,
    /// The blocks of responses that were passed over.
    pub(super) blocks_passed_over: u64,
}

/// The ids the `tool_result` blocks of a message answer.
fn answered(message: &Member<Obj<ToolMessage>>) -> impl Iterator<Item = &Member<String>> {
    let blocks = match message {
        Member::Is(Obj(ToolMessage {
            content: Member::Is(Content::Blocks(blocks)),
        })) => blocks.as_slice(),
        _ => &[],
    };
    let results = blocks.iter().filter_map(|block| block.value());
    let is_result =
        |block: &&ToolBlock| block.kind.value().is_some_and(|kind| kind == "tool_result");
    results
        .map(|Obj(block)| block)
        .filter(is_result)
        .map(|block| &block.tool_use_id)
}

/// Tells what a line says of tool calls and of where it was received. A line that is not a JSON object
/// tells nothing: the reading of the calls counts it.
pub(super) fn read_calls(
    line: &[u8],
    repos: &Repos,
    telling: &mut Telling,
    later: &mut Later,
    unused: &mut Unused,
) {
    if !opens_an_object(line) {
        return;
    }
    let Ok(line) = serde_json::from_slice::<ToolLine>(line) else {
        return;
    };
    let session = line
        .session_id
        .value()
        .and_then(|id| SessionId::new(id).ok());
    let call = line.request_id.value().and_then(|id| CallId::new(id).ok());
    if later.session.is_none() {
        later.session.clone_from(&session);
    }

    // Asked before anything of the message can end the reading of the line.
    let answers = sole_answered(answered(&line.message));
    match made_by(&line.tool_use_result, answers.as_ref()) {
        Said::Made(tool_call, commit) => later.made.push((tool_call, commit)),
        Said::Nothing => {}
        Said::Unusable => count(&mut unused.commits),
    }
    if let (Some(run), Some(session), Some(tool_call)) =
        (workflow_of(&line.tool_use_result), &session, answers)
    {
        let run = run.to_owned();
        later.workflows.push(Workflow {
            session: session.clone(),
            tool_call,
            run,
        });
    }
    if let Some(call) = &call {
        let site = site_of(&line.git_branch, &line.cwd, repos, &mut unused.sites);
        telling.call(call).made_at(site);
    }

    let Member::Is(Obj(ToolMessage { content })) = line.message else {
        return;
    };
    let content = match content {
        Member::Is(content) => content,
        Member::Missing => return,
        Member::Wrong => {
            // Of a response alone: the blocks of other lines are no tool calls.
            if call.is_some() {
                count(&mut later.blocks_passed_over);
            }
            return;
        }
    };
    let origin = line
        .origin
        .value()
        .and_then(|Obj(origin)| origin.kind.value());
    if origin.is_some_and(|kind| kind == NOTICE) && line.agent_id == Member::Missing {
        let prompt = line.prompt_id.value().and_then(|id| PromptId::new(id).ok());
        if let (Some(session), Some(prompt)) = (session, prompt) {
            later.notices.push(Begun {
                session,
                prompt,
                tool_calls: named_in(content),
            });
        }
        return;
    }
    if let (Some(call), Content::Blocks(blocks)) = (call, content) {
        for block in &blocks {
            let is_known = read_block(block, &call, repos, &line.cwd, telling, unused);
            if !is_known {
                count(&mut later.blocks_passed_over);
            }
        }
    }
}

/// Tells of the tool call a block of a response asks for, when it asks for one, and says whether its
/// form is known.
fn read_block(
    block: &Member<Obj<ToolBlock>>,
    call: &CallId,
    repos: &Repos,
    cwd: &Member<String>,
    telling: &mut Telling,
    unused: &mut Unused,
) -> bool {
    let Member::Is(Obj(block)) = block else {
        return false;
    };
    match block.kind.value() {
        None => return false,
        Some(kind) if kind != "tool_use" => return true,
        Some(_) => {}
    }
    let Some(id) = block.id.value().and_then(|id| ToolCallId::new(id).ok()) else {
        return false;
    };
    let tool_call = telling.call(call).asked_for(id);
    if let Some(tool) = block.name.value().and_then(|name| ToolName::new(name).ok()) {
        tool_call.is_of(tool);
    }
    if let Member::Is(Obj(input)) = &block.input {
        for place in input.places(repos, cwd, &mut unused.sites) {
            tool_call.worked_on(place);
        }
    }
    true
}

/// The tool calls the text of a notice names.
fn named_in(content: Content) -> Vec<ToolCallId> {
    let text = match content {
        Content::Text(text) => text,
        Content::Blocks(blocks) => {
            let texts = blocks
                .iter()
                .filter_map(|block| block.value()?.0.text.value());
            texts.map(String::as_str).collect()
        }
    };
    let named = text.split(OPEN).skip(1);
    named
        .filter_map(|rest| ToolCallId::new(rest.split_once(CLOSE)?.0.trim()).ok())
        .collect()
}
