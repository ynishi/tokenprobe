//! Which call asked for which tool call, and which prompt a notice of a finished tool call began,
//! from the session records. Ids and the name of the tool are kept, and nothing of what the tool
//! was given.
//!
//! A tool call that runs on in the background ends with a notice, which begins a prompt of its
//! own. The record marks such a line by its origin; the tool call it is about stands in its text
//! as `<tool-use-id>`, as measured with Claude Code. When that form changes, no link is made.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;
use tokenprobe_core::domain::route::Link;
use tokenprobe_core::domain::words::{CallId, PromptId, SessionId, ToolCallId, ToolName};

/// The origin of a line that a notice of a finished tool call wrote.
const NOTICE: &str = "task-notification";
/// What stands around the id of the tool call in the text of a notice.
const OPEN: &str = "<tool-use-id>";
const CLOSE: &str = "</tool-use-id>";

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "sessionId")]
    session: Option<String>,
    #[serde(rename = "agentId")]
    agent: Option<String>,
    #[serde(rename = "promptId")]
    prompt: Option<String>,
    origin: Option<Origin>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Origin {
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<Block>),
    Other(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    name: Option<String>,
    text: Option<String>,
}

/// The links of the records at or below a path. A line that is no response, or cannot be read,
/// gives none: the reader of the calls counts it.
pub fn links_below(path: &Path) -> io::Result<Vec<Link>> {
    let mut links = Vec::new();
    collect(path, &mut links)?;
    Ok(links)
}

fn collect(path: &Path, links: &mut Vec<Link>) -> io::Result<()> {
    if path.is_dir() {
        let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::path);
        for entry in entries {
            if !entry.file_type()?.is_symlink() {
                collect(&entry.path(), links)?;
            }
        }
    } else if path
        .extension()
        .is_some_and(|extension| extension == "jsonl")
    {
        let bytes = match fs::read(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            read => read?,
        };
        for line in bytes.split(|byte| *byte == b'\n') {
            if let Ok(line) = serde_json::from_slice(line) {
                links.extend(of_line(line));
            }
        }
    }
    Ok(())
}

fn of_line(line: Line) -> Vec<Link> {
    let kind = line
        .origin
        .as_ref()
        .and_then(|origin| origin.kind.as_deref());
    if kind == Some(NOTICE) && line.agent.is_none() {
        return continues(line).unwrap_or_default();
    }
    let call = line.request_id.and_then(|id| CallId::new(&id).ok());
    let content = line.message.and_then(|message| message.content);
    let (Some(call), Some(Content::Blocks(blocks))) = (call, content) else {
        return Vec::new();
    };
    let tool_uses = blocks
        .into_iter()
        .filter(|block| block.kind.as_deref() == Some("tool_use"));
    let asked = tool_uses.filter_map(|block| {
        Some(Link::Asked {
            tool_call: ToolCallId::new(&block.id?).ok()?,
            call: call.clone(),
            tool: block.name.and_then(|name| ToolName::new(&name).ok()),
        })
    });
    asked.collect()
}

/// A link for each tool call the notice names; the core follows none when there are several.
fn continues(line: Line) -> Option<Vec<Link>> {
    let session = SessionId::new(&line.session?).ok()?;
    let prompt = PromptId::new(&line.prompt?).ok()?;
    let text = match line.message?.content? {
        Content::Text(text) => text,
        Content::Blocks(blocks) => blocks.into_iter().filter_map(|block| block.text).collect(),
        Content::Other(_) => return None,
    };
    let named = text.split(OPEN).skip(1);
    let ids = named.filter_map(|rest| ToolCallId::new(rest.split_once(CLOSE)?.0.trim()).ok());
    let link = |tool_call| Link::Continues {
        session: session.clone(),
        prompt: prompt.clone(),
        tool_call,
    };
    Some(ids.map(link).collect())
}
