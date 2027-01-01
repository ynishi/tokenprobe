//! One line of a session record: its place in the chain of lines, and the response it is, when it is
//! one.
//!
//! ```text
//! a line ── not JSON, not an object ──────────────────> refused
//!   │
//!   ├─ every line: uuid, parentUuid, promptId, and its shape ─> Start (see `walk`)
//!   ├─ no `type` that is text ────────────────────────> unread
//!   ├─ another type ──────────────────────────────────> no call
//!   └─ assistant, the mark checked first
//!        `isApiErrorMessage` not true or false ───────> unread
//!        marked ──────────────────────────────────────> an error response
//!          (a count above zero ───────────────────────> unread)
//!        no requestId or no usage ────────────────────> without an id
//!        a value that is not valid ───────────────────> unread
//!        the run cannot be told ──────────────────────> unread
//!        else ────────────────────────────────────────> a response
//! ```
//!
//! A reason states what was wrong with the line, and never what it said. On a line that is a response
//! a value that is there and is not valid is never dropped quietly: it makes the line unread, and the
//! reason names the member. The exceptions cost the call nothing but themselves, and are counted: the
//! type of a subagent, the addressee of a message, and what only leads to a prompt (ADR-161).

use serde::Deserialize;
use serde::de::IgnoredAny;
use tokenprobe_core::domain::call::{CacheWriteSplit, Run, Source, Statement, Tokens};
use tokenprobe_core::domain::words::{AgentId, CallId, Model, NotAWord, SessionId, ToolCallId};

use super::placement::Placement;
use super::tied::{Tied, tied};
use super::walk::{LineShape, Link, Start, line_id};
use crate::adapters::claude_code::facts::count;
use crate::adapters::claude_code::time::parse_time;
use crate::adapters::wire::json::{Member, Obj, opens_an_object};
use crate::adapters::wire::otlp::no_word;

/// What every line is read for: its place in the chain of lines, and the shape that tells, in the
/// file of a subagent, the instruction a call answers (ADR-149).
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Head {
    #[serde(rename = "type")]
    pub(super) kind: Member<String>,
    uuid: Member<String>,
    parent_uuid: Member<String>,
    prompt_id: Member<String>,
    pub(super) is_meta: Member<bool>,
    pub(super) is_compact_summary: Member<bool>,
    pub(super) subtype: Member<String>,
    pub(super) logical_parent_uuid: Member<String>,
    pub(super) compact_metadata: Member<Obj<CompactMetadata>>,
    pub(super) origin: Member<Obj<Origin>>,
    pub(super) message: Member<Obj<Blocks>>,
}

/// What a line that marks a compaction says was kept of what was before it.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct CompactMetadata {
    pub(super) preserved_segment: Member<Obj<PreservedSegment>>,
}

/// Of the kept lines, the last one only.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct PreservedSegment {
    pub(super) tail_uuid: Member<String>,
}

/// Where a meta line came from: its kind, and the run that sent it.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Origin {
    pub(super) kind: Member<String>,
    pub(super) from: Member<String>,
}

/// The blocks of a line's `message.content`, when it is a list; a text is no block.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Blocks {
    pub(super) content: Member<Vec<Member<Obj<Block>>>>,
}

/// What a block is read for here: its kind, the id of a `tool_use` and its tool's name, the id a
/// `tool_result` answers, and of an input the addressee of a message and the name of a skill to load.
/// The members of an input that say a place are read with the tool calls (see `calls`).
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Block {
    #[serde(rename = "type")]
    pub(super) kind: Member<String>,
    pub(super) id: Member<String>,
    pub(super) name: Member<String>,
    pub(super) tool_use_id: Member<String>,
    pub(super) input: Member<Obj<BlockInput>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct BlockInput {
    to: Member<String>,
    pub(super) skill: Member<String>,
}

/// What an assistant line is read for, besides its [`Head`].
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct AssistantLine {
    timestamp: Member<String>,
    session_id: Member<String>,
    agent_id: Member<String>,
    request_id: Member<String>,
    version: Member<String>,
    requested_model: Member<String>,
    effort: Member<String>,
    attribution_skill: Member<String>,
    is_sidechain: Member<bool>,
    is_api_error_message: Member<bool>,
    message: Option<Obj<Message>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Message {
    id: Member<String>,
    model: Member<String>,
    stop_reason: Member<String>,
    usage: Option<Obj<Usage>>,
    content: Member<Vec<Member<Obj<Block>>>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Usage {
    input_tokens: Member<u64>,
    output_tokens: Member<u64>,
    cache_read_input_tokens: Member<u64>,
    cache_creation_input_tokens: Member<u64>,
    cache_creation: Member<Obj<CacheCreation>>,
    service_tier: Member<String>,
    speed: Member<String>,
    inference_geo: Member<String>,
    output_tokens_details: Member<Obj<OutputDetails>>,
    server_tool_use: Member<Obj<ServerToolUse>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CacheCreation {
    ephemeral_5m_input_tokens: Member<u64>,
    ephemeral_1h_input_tokens: Member<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OutputDetails {
    thinking_tokens: Member<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ServerToolUse {
    web_search_requests: Member<i64>,
    web_fetch_requests: Member<i64>,
}

/// What a line was.
pub(super) enum Read {
    /// A line that is not JSON or not an object, and why.
    Refused(String),
    /// A line with a place in the chain of lines of its file.
    Line { start: Box<Start>, kind: Kind },
}

/// What a line with a place in the chain was.
pub(super) enum Kind {
    /// A line of a kind that carries no call.
    NoCall,
    /// A line of the kind that carries calls, without what identifies one.
    WithoutId,
    /// A line the provider marks as the answer to a request that failed, and that states no tokens
    /// (ADR-58).
    ErrorResponse,
    Response(Box<Response>),
    /// A line that cannot be read, and why.
    Unread(String),
}

/// A line of a response.
pub(super) struct Response {
    pub(super) call: CallId,
    /// The id of the message, which with the call tells one response of the file from another.
    pub(super) message: String,
    /// What the line says of the call, but for its prompt, which the chain of lines tells.
    pub(super) statement: Statement,
    /// The messages to subagents among its tool calls.
    pub(super) messages: Vec<(ToolCallId, AgentId)>,
    /// The messages whose addressee cannot be used.
    pub(super) unused_addressees: u64,
    /// The type of the subagent is there and cannot be used.
    pub(super) unused_agent_name: bool,
    /// The skill the line says the response was received in.
    pub(super) skill: Member<String>,
}

impl Response {
    /// Whether another line of the same response says the same of it, but for the time.
    pub(super) fn says_the_same(&self, other: &Response) -> bool {
        let untimed = |one: &Response| Statement {
            at: None,
            ..one.statement.clone()
        };
        untimed(self) == untimed(other)
    }
}

/// Reads one line of the file `placement` is of.
pub(super) fn read_line(line: &[u8], placement: &Placement) -> Read {
    let head = match read_head(line) {
        Ok(head) => head,
        Err(reason) => return Read::Refused(reason),
    };
    let kind = match &head.kind {
        Member::Is(kind) if kind == "assistant" => read_assistant(line, placement),
        Member::Is(_) => Kind::NoCall,
        Member::Missing | Member::Wrong => {
            Kind::Unread("the line has no member `type` that is text".to_owned())
        }
    };
    let shape = LineShape::of(&head);
    let link = Link {
        prompt: head.prompt_id,
        parent: line_id(head.parent_uuid),
        shape,
    };
    Read::Line {
        start: Box::new(Start {
            uuid: line_id(head.uuid),
            link,
        }),
        kind,
    }
}

fn read_head(line: &[u8]) -> Result<Head, String> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Err("the line is empty".to_owned());
    }
    if !opens_an_object(line) {
        return Err(match serde_json::from_slice::<IgnoredAny>(line) {
            Ok(_) => "the line is JSON but not an object".to_owned(),
            Err(error) => not_json(&error),
        });
    }
    serde_json::from_slice::<Head>(line).map_err(|error| {
        if error.is_data() {
            "a member of the line cannot be read".to_owned()
        } else {
            not_json(&error)
        }
    })
}

/// The reason for a line that is not JSON: where it stops being JSON, and no word of what it says.
fn not_json(error: &serde_json::Error) -> String {
    format!(
        "the line is not valid JSON (it stops being so at column {})",
        error.column()
    )
}

// ---- values, checked ----------------------------------------------------

/// The word a member holds: none when it is not there.
pub(super) fn optional_word<T>(
    member: &Member<String>,
    name: &str,
    of: fn(&str) -> Result<T, NotAWord>,
) -> Result<Option<T>, String> {
    match member {
        Member::Missing => Ok(None),
        Member::Wrong => Err(format!("`{name}` is not text")),
        Member::Is(text) => of(text)
            .map(Some)
            .map_err(|why| format!("`{name}` cannot be used: {}", no_word(why))),
    }
}

/// Whether an id is there and names nothing. One that serves only what stands beside a call costs the
/// call nothing then (ADR-161).
pub(super) fn is_blank(member: &Member<String>) -> bool {
    member.value().is_some_and(|text| text.trim().is_empty())
}

fn word<T>(
    member: &Member<String>,
    name: &str,
    of: fn(&str) -> Result<T, NotAWord>,
) -> Result<T, String> {
    optional_word(member, name, of)?.ok_or_else(|| format!("`{name}` is missing"))
}

/// A count that may be missing.
fn optional_count(member: &Member<u64>, name: &str) -> Result<Option<u64>, String> {
    match member {
        Member::Is(count) => Ok(Some(*count)),
        Member::Missing => Ok(None),
        Member::Wrong => Err(format!("`{name}` is not a whole number of zero or more")),
    }
}

fn required_count(member: &Member<u64>, name: &str) -> Result<u64, String> {
    optional_count(member, name)?.ok_or_else(|| format!("`{name}` is missing"))
}

/// The object a member holds, if it is there.
fn object_of<'a, T>(member: &'a Member<Obj<T>>, name: &str) -> Result<Option<&'a T>, String> {
    match member {
        Member::Is(object) => Ok(Some(&object.0)),
        Member::Missing => Ok(None),
        Member::Wrong => Err(format!("`{name}` is not an object")),
    }
}

/// The first count of the usage of a line marked as an API error that is above zero, by its name. A
/// count that is missing states nothing; one that is not valid is an error whichever comes first.
fn first_count_above_zero(usage: &Usage) -> Result<Option<&'static str>, String> {
    let mut counts = vec![
        (&usage.input_tokens, "message.usage.input_tokens"),
        (&usage.output_tokens, "message.usage.output_tokens"),
        (
            &usage.cache_read_input_tokens,
            "message.usage.cache_read_input_tokens",
        ),
        (
            &usage.cache_creation_input_tokens,
            "message.usage.cache_creation_input_tokens",
        ),
    ];
    if let Some(creation) = object_of(&usage.cache_creation, "message.usage.cache_creation")? {
        counts.push((
            &creation.ephemeral_5m_input_tokens,
            "message.usage.cache_creation.ephemeral_5m_input_tokens",
        ));
        counts.push((
            &creation.ephemeral_1h_input_tokens,
            "message.usage.cache_creation.ephemeral_1h_input_tokens",
        ));
    }
    let mut first = None;
    for (member, name) in counts {
        if optional_count(member, name)?.is_some_and(|count| count > 0) {
            first = first.or(Some(name));
        }
    }
    Ok(first)
}

/// Whether the members of which the type alone is asked have it when they are there: a line on which
/// one has another is of a form that is not known.
fn checked(line: &AssistantLine, message: &Message, usage: &Usage) -> Result<(), String> {
    fn is<T>(member: &Member<T>, name: &str, what: &str) -> Result<(), String> {
        match member {
            Member::Is(_) | Member::Missing => Ok(()),
            Member::Wrong => Err(format!("`{name}` is not {what}")),
        }
    }
    for (member, name) in [
        (&line.version, "version"),
        (&line.requested_model, "requestedModel"),
        (&line.effort, "effort"),
        (&message.stop_reason, "message.stop_reason"),
        (&usage.service_tier, "message.usage.service_tier"),
        (&usage.speed, "message.usage.speed"),
        (&usage.inference_geo, "message.usage.inference_geo"),
    ] {
        is(member, name, "text")?;
    }
    let details = "message.usage.output_tokens_details";
    if let Some(told) = object_of(&usage.output_tokens_details, details)? {
        is(
            &told.thinking_tokens,
            &format!("{details}.thinking_tokens"),
            "a whole number",
        )?;
    }
    let tools = "message.usage.server_tool_use";
    if let Some(told) = object_of(&usage.server_tool_use, tools)? {
        is(
            &told.web_search_requests,
            &format!("{tools}.web_search_requests"),
            "a whole number",
        )?;
        is(
            &told.web_fetch_requests,
            &format!("{tools}.web_fetch_requests"),
            "a whole number",
        )?;
    }
    is(&line.is_sidechain, "isSidechain", "true or false")
}

// ---- a response ----------------------------------------------------------

fn read_assistant(line: &[u8], placement: &Placement) -> Kind {
    let Ok(assistant) = serde_json::from_slice::<AssistantLine>(line) else {
        return Kind::Unread("a member of the line has an unexpected shape".to_owned());
    };
    let message = assistant.message.as_ref().map(|Obj(message)| message);
    let usage = message
        .and_then(|message| message.usage.as_ref())
        .map(|Obj(usage)| usage);
    match assistant.is_api_error_message {
        Member::Wrong => {
            return Kind::Unread("`isApiErrorMessage` is not true or false".to_owned());
        }
        // The provider states on the line that it answers a failed request. The line is a count
        // alone, so its session, run, model and ids are deliberately not checked.
        Member::Is(true) => {
            return match usage.map_or(Ok(None), first_count_above_zero) {
                Ok(None) => Kind::ErrorResponse,
                Ok(Some(name)) => Kind::Unread(format!(
                    "`{name}` is above 0 on a line marked as an API error"
                )),
                Err(reason) => Kind::Unread(reason),
            };
        }
        Member::Is(false) | Member::Missing => {}
    }
    let (Some(message), Some(usage)) = (message, usage) else {
        return Kind::WithoutId;
    };
    if assistant.request_id == Member::Missing {
        return Kind::WithoutId;
    }
    match response_of(&assistant, message, usage, placement) {
        Ok(response) => Kind::Response(Box::new(response)),
        Err(reason) => Kind::Unread(reason),
    }
}

fn response_of(
    line: &AssistantLine,
    message: &Message,
    usage: &Usage,
    placement: &Placement,
) -> Result<Response, String> {
    let call = word(&line.request_id, "requestId", CallId::new)?;
    // It is compared alone, and takes the rule of a word from the id beside it.
    let id = word(&message.id, "message.id", CallId::new)?;
    let (messages, unused_addressees) = messages_of(&message.content)?;
    let session = word(&line.session_id, "sessionId", SessionId::new)?;
    let model = word(&message.model, "message.model", Model::new)?;
    let at = match &line.timestamp {
        Member::Missing => None,
        Member::Wrong => return Err("`timestamp` is not text".to_owned()),
        Member::Is(text) => {
            Some(parse_time(text).map_err(|reason| format!("`timestamp` {reason}"))?)
        }
    };
    let tokens = tokens_of(usage)?;
    let agent = optional_word(&line.agent_id, "agentId", AgentId::new)?;
    let run = match placement.run(agent)? {
        None => Run::Main,
        Some((id, meta)) => Run::Agent {
            id,
            name: meta.agent_name.clone(),
        },
    };
    checked(line, message, usage)?;
    let statement = Statement {
        // A record carries no cost, which is not zero (REQ-4).
        from: Source::Record,
        session,
        run,
        prompt: None,
        model: Some(model),
        at,
        tokens,
        client: None,
    };
    Ok(Response {
        call,
        message: id.to_string(),
        statement,
        messages,
        unused_addressees,
        unused_agent_name: placement.has_unused_agent_name(),
        skill: line.attribution_skill.clone(),
    })
}

fn tokens_of(usage: &Usage) -> Result<Tokens, String> {
    let creation = object_of(&usage.cache_creation, "message.usage.cache_creation")?;
    let split = |creation: &CacheCreation| {
        Ok::<_, String>(CacheWriteSplit {
            five_minutes: required_count(
                &creation.ephemeral_5m_input_tokens,
                "message.usage.cache_creation.ephemeral_5m_input_tokens",
            )?,
            one_hour: required_count(
                &creation.ephemeral_1h_input_tokens,
                "message.usage.cache_creation.ephemeral_1h_input_tokens",
            )?,
        })
    };
    Ok(Tokens {
        input: required_count(&usage.input_tokens, "message.usage.input_tokens")?,
        output: required_count(&usage.output_tokens, "message.usage.output_tokens")?,
        cache_read: required_count(
            &usage.cache_read_input_tokens,
            "message.usage.cache_read_input_tokens",
        )?,
        cache_write: required_count(
            &usage.cache_creation_input_tokens,
            "message.usage.cache_creation_input_tokens",
        )?,
        cache_write_split: creation.map(split).transpose()?,
    })
}

/// The messages to subagents among the blocks of a response. A tool that ties a subagent has an id
/// that is text, or the line cannot be read. A message that names no addressee ties nothing; one
/// whose addressee cannot be used does not either, and is counted in the second value.
fn messages_of(
    content: &Member<Vec<Member<Obj<Block>>>>,
) -> Result<(Vec<(ToolCallId, AgentId)>, u64), String> {
    let mut messages = Vec::new();
    let mut unused = 0;
    // A text, or no content, is no block.
    for block in content.value().into_iter().flatten() {
        let Member::Is(Obj(block)) = block else {
            continue;
        };
        if block.kind.value().map(String::as_str) != Some("tool_use") {
            continue;
        }
        let Some(tool) = block.name.value().and_then(|name| tied(name)) else {
            continue;
        };
        // It ties nothing, and is counted among the blocks that were passed over (see `calls`).
        if is_blank(&block.id) {
            continue;
        }
        let id = word(&block.id, "message.content.id", ToolCallId::new)?;
        let to = match (tool, &block.input) {
            (Tied::Start, _) | (Tied::Message, Member::Missing) => continue,
            (Tied::Message, Member::Wrong) => None,
            (Tied::Message, Member::Is(Obj(input))) => match &input.to {
                Member::Missing => continue,
                Member::Wrong => None,
                Member::Is(to) => AgentId::new(to).ok(),
            },
        };
        match to {
            Some(to) => messages.push((id, to)),
            None => count(&mut unused),
        }
    }
    Ok((messages, unused))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(line: &str) -> Kind {
        let placement = Placement::of(std::path::Path::new("s.jsonl"));
        match read_line(line.as_bytes(), &placement) {
            Read::Line { kind, .. } => kind,
            Read::Refused(reason) => panic!("the line is refused: {reason}"),
        }
    }

    fn why_unread(line: &str) -> String {
        match kind_of(line) {
            Kind::Unread(reason) => reason,
            _ => panic!("the line should be unread: {line}"),
        }
    }

    /// An assistant line with `mark` as the text of `isApiErrorMessage` (none when empty), `usage` as
    /// the text of `message.usage` and a request id.
    fn marked(mark: &str, usage: &str) -> String {
        let mark = if mark.is_empty() {
            String::new()
        } else {
            format!(r#""isApiErrorMessage":{mark},"#)
        };
        format!(
            r#"{{"type":"assistant","uuid":"u","parentUuid":null,{mark}"sessionId":"s","requestId":"r","message":{{"id":"m","model":"<synthetic>","usage":{usage}}}}}"#
        )
    }

    const ZEROS: &str = r#"{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":0}}"#;
    const ONES: &str = r#"{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":1,"cache_creation_input_tokens":1}"#;

    #[test]
    fn a_line_is_refused_for_what_is_wrong_with_it_and_without_quoting_it() {
        let placement = Placement::of(std::path::Path::new("s.jsonl"));
        for (line, wrong) in [
            (&b"secret-text {"[..], "not valid JSON"),
            (&b"[\"secret-text\"]"[..], "not an object"),
            (&b"   "[..], "empty"),
            (&b"{\"secret-text\":1}"[..], "`type`"),
            (&b"{\"type\":7,\"secret-text\":1}"[..], "`type`"),
        ] {
            let reason = match read_line(line, &placement) {
                Read::Refused(reason)
                | Read::Line {
                    kind: Kind::Unread(reason),
                    ..
                } => reason,
                Read::Line { .. } => panic!("{line:?} should be unread"),
            };
            assert!(reason.contains(wrong), "{reason}");
            assert!(!reason.contains("secret-text"), "{reason}");
        }
    }

    #[test]
    fn a_time_that_is_not_a_time_names_the_member() {
        let line =
            marked("", ONES).replace(r#""sessionId""#, r#""timestamp":"2026-12-02","sessionId""#);
        assert_eq!(
            why_unread(&line),
            "`timestamp` is not YYYY-MM-DDTHH:MM:SS[.fraction]Z"
        );
    }

    #[test]
    fn a_marked_line_that_states_no_tokens_is_an_error_response() {
        let head = r#"{"type":"assistant","uuid":"u","parentUuid":null,"isApiErrorMessage":true"#;
        for line in [
            marked("true", ZEROS),
            marked("true", "{}"),
            marked("true", r#"{"cache_creation":{}}"#),
            // With no request id, no message and no usage as well.
            format!(r#"{head},"message":{{"usage":{{"input_tokens":0}}}}}}"#),
            format!("{head}}}"),
            format!(r#"{head},"message":{{"id":"m"}}}}"#),
        ] {
            assert!(matches!(kind_of(&line), Kind::ErrorResponse), "{line}");
        }
    }

    #[test]
    fn a_marked_line_that_states_a_count_or_cannot_be_read_is_unread() {
        let above = |name: &str| format!("`{name}` is above 0 on a line marked as an API error");
        let not_whole = |name: &str| format!("`{name}` is not a whole number of zero or more");
        let of = |name: &str| format!("message.usage.{name}");
        for (usage, why) in [
            (r#"{"input_tokens":1}"#, above(&of("input_tokens"))),
            (r#"{"output_tokens":1}"#, above(&of("output_tokens"))),
            (
                r#"{"cache_read_input_tokens":1}"#,
                above(&of("cache_read_input_tokens")),
            ),
            (
                r#"{"cache_creation_input_tokens":1}"#,
                above(&of("cache_creation_input_tokens")),
            ),
            (
                r#"{"cache_creation":{"ephemeral_5m_input_tokens":1}}"#,
                above(&of("cache_creation.ephemeral_5m_input_tokens")),
            ),
            (
                r#"{"cache_creation":{"ephemeral_1h_input_tokens":1}}"#,
                above(&of("cache_creation.ephemeral_1h_input_tokens")),
            ),
            (r#"{"input_tokens":"1"}"#, not_whole(&of("input_tokens"))),
            (r#"{"output_tokens":-1}"#, not_whole(&of("output_tokens"))),
            (
                r#"{"cache_creation":{"ephemeral_1h_input_tokens":1.5}}"#,
                not_whole(&of("cache_creation.ephemeral_1h_input_tokens")),
            ),
            (
                r#"{"cache_creation":[1]}"#,
                "`message.usage.cache_creation` is not an object".into(),
            ),
        ] {
            assert_eq!(why_unread(&marked("true", usage)), why, "{usage}");
        }
    }

    #[test]
    fn a_mark_that_is_not_true_or_false_is_unread_and_one_that_is_false_is_none() {
        let without_id = r#"{"type":"assistant","isApiErrorMessage":1,"message":{"usage":{}}}"#;
        for line in [marked(r#""true""#, ZEROS), without_id.to_owned()] {
            assert_eq!(
                why_unread(&line),
                "`isApiErrorMessage` is not true or false"
            );
        }
        for mark in ["false", ""] {
            assert!(matches!(kind_of(&marked(mark, ONES)), Kind::Response(_)));
        }
    }

    #[test]
    fn a_member_whose_type_alone_is_asked_makes_the_line_unread_when_it_has_another() {
        for (from, to, why) in [
            (
                r#""type""#,
                r#""version":7,"type""#,
                "`version` is not text",
            ),
            (
                r#""type""#,
                r#""isSidechain":7,"type""#,
                "`isSidechain` is not true or false",
            ),
            (
                r#""input_tokens""#,
                r#""server_tool_use":{"web_fetch_requests":"a"},"input_tokens""#,
                "`message.usage.server_tool_use.web_fetch_requests` is not a whole number",
            ),
            (
                r#""input_tokens""#,
                r#""output_tokens_details":[],"input_tokens""#,
                "`message.usage.output_tokens_details` is not an object",
            ),
        ] {
            assert_eq!(why_unread(&marked("", ONES).replacen(from, to, 1)), why);
        }
    }
}
