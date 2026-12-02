//! The session records of Claude Code as a [`TranscriptSource`].
//!
//! [`TranscriptFiles`] reads one `.jsonl` file, or every `.jsonl` file below a
//! directory, and turns each response into facts (ADR-4, ADR-5, ADR-21, ADR-40,
//! ADR-43, ADR-44, REQ-3, REQ-8). The members it reads and the attributes it
//! keeps are listed once, in [`super`].
//!
//! ```text
//! path ──> files, in sorted path order        a symlink is not followed
//!            │
//!          one file: lines in file order
//!            │   each line ── not JSON, not an object, no `type` ──> unreadable input
//!            │            │
//!            │            ├─ every line: uuid, parentUuid, promptId ──> index of the file
//!            │            ├─ other type ───────────────────────────> other_kinds
//!            │            └─ assistant
//!            │                 no requestId or no usage ───────────> without_call_key
//!            │                 a value that is not valid ──────────> unreadable input
//!            │                 the run cannot be told ─────────────> unreadable input
//!            │                 else ───────────────────────────────> a call line
//!            v
//!          call lines grouped by (message id, request id)
//!            │   prompt id: parentUuid chain through the index to the first promptId
//!            │               a promptId that is not valid ───────> every line of the group
//!            │                                                      is an unreadable input
//!            │   a line whose fact, but for its time, is one of the group's already:
//!            │                                                   ──> repeated
//!            │   any other line ─────────────────────────────────> begins a fact
//!            v
//!          one Fact per line that begins one  ──> TranscriptBatch
//! ```
//!
//! Where a run comes from (ADR-21): in a file that is not a subagent's, a line
//! with no agent id is the main run. A subagent's file is `agent-<id>.jsonl` in
//! a directory named `subagents`, with `agent-<id>.meta.json` beside it; there
//! the agent is the one the file is named for, every line must name that agent,
//! and the parent comes from the meta file: a parent agent id there names the
//! parent, none means the main run. A line that does not fit (an agent id in a
//! file that is not a subagent's, no agent id or another one in a subagent's
//! file, no meta file or one that cannot be read) cannot be placed, and is an
//! unreadable input.
//!
//! Invariants:
//!
//! - Every line is accounted for exactly once:
//!   `lines read = lines that began a fact + repeated + other kinds + without
//!   call key + unreadable inputs`. The facts of a batch are the lines that began
//!   one, and the counts are those of [`IgnoredLines`].
//! - One fact for each response and each distinct fact in it. One response is
//!   written as several lines that repeat one usage, and a line whose fact is
//!   one the response already has, apart from its time, is a repeat and yields
//!   nothing, so a response is counted once however many lines it took (REQ-2,
//!   ADR-5). Files are not joined: a response in two files is two groups.
//! - The adapter chooses nothing. A line of a response that differs from the
//!   first in anything but the time (the counts, the split, the session, the
//!   model, the run, the attributes) gives a fact of its own, in order of first
//!   appearance, and the intake keeps the first and sets the others apart as
//!   differing (ADR-40, ADR-43).
//! - Nothing about content is kept: the structures that read a line name only the
//!   members used, no member that holds content, a path or an account is read
//!   into a value that outlives the line, and the reason of an unreadable input
//!   states what was wrong with the line, never what it said.
//! - A value that is there and is not valid is never dropped quietly: a member of
//!   another JSON type, an id the domain refuses, a time that is not a time, a
//!   count that is not a whole number of zero or more, an attribute member of
//!   another type, a prompt id that is not valid on the line the chain reaches,
//!   make an unreadable input that names the member. Absent means only that the
//!   member is not there, or that the chain of `parentUuid` ends, or loops,
//!   before it reaches a prompt id (REQ-4).
//! - The chain of lines is never followed through a member of an unexpected
//!   form. A response line whose `uuid` or `parentUuid` is there and is not text
//!   (or null, for the parent) is an unreadable input. A line of another kind
//!   with such a member makes the file's links unreadable: a chain that reaches
//!   it by its parent, or that ends on a parent the file does not hold in such a
//!   file, is a refusal, and every line of the response is an unreadable input
//!   that names the member. "Not reached" is only: the parent is null or not
//!   there, the parent is in no line of a file whose links can all be read, or
//!   the chain loops. A file in a `subagents` directory named `agent-<x>.jsonl`
//!   is a subagent's file even when `<x>` is not an id the ledger accepts; no
//!   line of it can be placed.
//! - A member that is an object is read from a JSON object only, never by
//!   position from an array.
//! - The time of a line is parsed here by hand, to the nanosecond, and never
//!   rounded.
//!
//! # Errors
//!
//! See [`super`]: only a file that cannot be read, or a path that is not a
//! transcript, fails the read. Everything wrong inside a line is an unreadable
//! input in the batch.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::de::value::MapAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use crate::app::ports::{
    IgnoredLines, InputDigest, SourceError, TranscriptBatch, TranscriptSource, UnreadableInput,
};
use crate::domain::attributes::{AttributeName, AttributeValue, Attributes};
use crate::domain::ids::{AgentId, IdError, MessageId, ModelId, PromptId, RequestId, SessionId};
use crate::domain::measured::{AbsentReason, Measured};
use crate::domain::observation::{Fact, ObservationKey, RunRef};
use crate::domain::time::Timestamp;
use crate::domain::tokens::{CacheWriteSplit, TokenCounts};

/// The session records below a path, as a source of facts.
#[derive(Debug, Clone)]
pub struct TranscriptFiles {
    path: PathBuf,
}

impl TranscriptFiles {
    /// A source over `path`: one `.jsonl` file, or a directory searched
    /// recursively for them. Nothing is read until [`TranscriptSource::read`].
    pub fn new(path: &Path) -> TranscriptFiles {
        TranscriptFiles {
            path: path.to_path_buf(),
        }
    }
}

impl TranscriptSource for TranscriptFiles {
    fn read(&self) -> Result<TranscriptBatch, SourceError> {
        let mut found = Found::default();
        for file in transcript_files(&self.path)? {
            read_file(&file, &mut found)?;
        }
        Ok(TranscriptBatch::new(
            found.facts,
            found.unreadable,
            IgnoredLines::new(found.other_kinds, found.without_call_key, found.repeated),
        ))
    }
}

/// What the files read so far gave.
#[derive(Default)]
struct Found {
    facts: Vec<Fact>,
    unreadable: Vec<UnreadableInput>,
    other_kinds: u64,
    without_call_key: u64,
    repeated: u64,
}

// ---- which files ----------------------------------------------------------

fn io_error(what: &str, path: &Path, source: io::Error) -> SourceError {
    SourceError::Io {
        context: format!("{what} ({})", path.display()),
        source,
    }
}

fn is_jsonl(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "jsonl")
}

/// The files `path` names, in sorted path order.
fn transcript_files(path: &Path) -> Result<Vec<PathBuf>, SourceError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(SourceError::NotATranscript {
                reason: "the path does not exist".to_owned(),
            });
        }
        Err(error) => return Err(io_error("reading the attributes of the path", path, error)),
    };
    if metadata.is_file() {
        if is_jsonl(path) {
            return Ok(vec![path.to_path_buf()]);
        }
        return Err(SourceError::NotATranscript {
            reason: "the path is a file whose name does not end in .jsonl".to_owned(),
        });
    }
    if metadata.is_dir() {
        let mut found = Vec::new();
        collect_files(path, &mut found)?;
        found.sort();
        return Ok(found);
    }
    Err(SourceError::NotATranscript {
        reason: "the path is neither a file nor a directory".to_owned(),
    })
}

/// Adds the `.jsonl` files below `dir`. A symlink is neither a file nor a
/// directory here, so it is not followed; other files are not transcripts.
fn collect_files(dir: &Path, found: &mut Vec<PathBuf>) -> Result<(), SourceError> {
    let what = "listing a directory of transcripts";
    for entry in fs::read_dir(dir).map_err(|error| io_error(what, dir, error))? {
        let entry = entry.map_err(|error| io_error(what, dir, error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| io_error(what, dir, error))?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_files(&path, found)?;
        } else if file_type.is_file() && is_jsonl(&path) {
            found.push(path);
        }
    }
    Ok(())
}

// ---- reading what a member holds ----------------------------------------

/// A member of a line: not there (or null), there with a value of the type
/// asked for, or there with a value of another type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Member<T> {
    #[default]
    Missing,
    Wrong,
    Is(T),
}

/// A value of the type asked for, or any other value, skipped.
#[derive(Deserialize)]
#[serde(untagged)]
enum Loose<T> {
    Is(T),
    Other(IgnoredAny),
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Member<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::<Loose<T>>::deserialize(deserializer)? {
            None => Member::Missing,
            Some(Loose::Is(value)) => Member::Is(value),
            Some(Loose::Other(_)) => Member::Wrong,
        })
    }
}

/// A structure read from a JSON object only: an array is refused, and is not
/// read by position.
#[derive(Default)]
struct Obj<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Obj<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OnlyAMap<U>(PhantomData<U>);

        impl<'de, U: Deserialize<'de>> Visitor<'de> for OnlyAMap<U> {
            type Value = Obj<U>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                U::deserialize(MapAccessDeserializer::new(map)).map(Obj)
            }
        }

        deserializer.deserialize_map(OnlyAMap(PhantomData))
    }
}

/// What every line is read for.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Head {
    #[serde(rename = "type")]
    kind: Member<String>,
    uuid: Member<String>,
    parent_uuid: Member<String>,
    prompt_id: Member<String>,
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
    is_sidechain: Member<bool>,
    message: Option<Obj<Message>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Message {
    id: Member<String>,
    model: Member<String>,
    stop_reason: Member<String>,
    usage: Option<Obj<Usage>>,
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

/// What the meta file of a subagent is read for.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Meta {
    parent_agent_id: Member<String>,
}

/// Whether the first character of `bytes` that is not white space opens an
/// object.
fn opens_an_object(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'{')
}

/// Reads one line's [`Head`], saying why it cannot when it cannot. The reason
/// states what is wrong, never what the line holds.
fn read_head(line: &[u8]) -> Result<Head, String> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Err("the line is empty".to_owned());
    }
    if !opens_an_object(line) {
        return match serde_json::from_slice::<IgnoredAny>(line) {
            Ok(_) => Err("the line is JSON but not an object".to_owned()),
            Err(error) => Err(not_json(&error)),
        };
    }
    serde_json::from_slice::<Head>(line).map_err(|error| {
        if error.is_data() {
            "a member of the line cannot be read".to_owned()
        } else {
            not_json(&error)
        }
    })
}

/// The reason for a line that is not JSON: where it stops being JSON, and no
/// word of what it says.
fn not_json(error: &serde_json::Error) -> String {
    format!(
        "the line is not valid JSON (it stops being so at column {})",
        error.column()
    )
}

// ---- values, checked ----------------------------------------------------

fn id_of<T>(member: &Member<String>, name: &str) -> Result<T, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    match member {
        Member::Is(text) => T::try_from(text.as_str())
            .map_err(|error| format!("`{name}` is not an id the ledger accepts: {error}")),
        Member::Missing => Err(format!("`{name}` is missing")),
        Member::Wrong => Err(format!("`{name}` is not text")),
    }
}

fn optional_id_of<T>(member: &Member<String>, name: &str) -> Result<Option<T>, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    match member {
        Member::Missing => Ok(None),
        _ => id_of(member, name).map(Some),
    }
}

fn count_of(member: &Member<u64>, name: &str) -> Result<u64, String> {
    match member {
        Member::Is(count) => Ok(*count),
        Member::Missing => Err(format!("`{name}` is missing")),
        Member::Wrong => Err(format!("`{name}` is not a whole number of zero or more")),
    }
}

/// The object a member holds, if it is there; a member of another type is an
/// error that names it.
fn object_of<'a, T>(member: &'a Member<Obj<T>>, name: &str) -> Result<Option<&'a T>, String> {
    match member {
        Member::Is(object) => Ok(Some(&object.0)),
        Member::Missing => Ok(None),
        Member::Wrong => Err(format!("`{name}` is not an object")),
    }
}

fn attribute_name(name: &str) -> Result<AttributeName, String> {
    AttributeName::try_from(name).map_err(|error| format!("an attribute name is refused: {error}"))
}

/// The attributes of a fact, collected by name and type. A member that is not
/// there is not kept; one that is there with another type is an error that names
/// the member.
#[derive(Default)]
struct Pairs(Vec<(AttributeName, AttributeValue)>);

impl Pairs {
    fn text(&mut self, name: &str, member: &str, value: &Member<String>) -> Result<(), String> {
        match value {
            Member::Is(text) => self
                .0
                .push((attribute_name(name)?, AttributeValue::Text(text.clone()))),
            Member::Missing => {}
            Member::Wrong => return Err(format!("`{member}` is not text")),
        }
        Ok(())
    }

    fn integer(&mut self, name: &str, member: &str, value: &Member<i64>) -> Result<(), String> {
        match value {
            Member::Is(number) => self
                .0
                .push((attribute_name(name)?, AttributeValue::Integer(*number))),
            Member::Missing => {}
            Member::Wrong => return Err(format!("`{member}` is not a whole number")),
        }
        Ok(())
    }

    fn flag(&mut self, name: &str, member: &str, value: &Member<bool>) -> Result<(), String> {
        match value {
            Member::Is(flag) => self
                .0
                .push((attribute_name(name)?, AttributeValue::Boolean(*flag))),
            Member::Missing => {}
            Member::Wrong => return Err(format!("`{member}` is not true or false")),
        }
        Ok(())
    }
}

fn attributes_of(
    line: &AssistantLine,
    message: &Message,
    usage: &Usage,
) -> Result<Attributes, String> {
    let mut pairs = Pairs::default();
    pairs.text("claude_code.version", "version", &line.version)?;
    pairs.text(
        "claude_code.requested_model",
        "requestedModel",
        &line.requested_model,
    )?;
    pairs.text("claude_code.effort", "effort", &line.effort)?;
    pairs.text(
        "claude_code.stop_reason",
        "message.stop_reason",
        &message.stop_reason,
    )?;
    pairs.text(
        "claude_code.service_tier",
        "message.usage.service_tier",
        &usage.service_tier,
    )?;
    pairs.text("claude_code.speed", "message.usage.speed", &usage.speed)?;
    pairs.text(
        "claude_code.inference_geo",
        "message.usage.inference_geo",
        &usage.inference_geo,
    )?;
    if let Some(details) = object_of(
        &usage.output_tokens_details,
        "message.usage.output_tokens_details",
    )? {
        pairs.integer(
            "claude_code.thinking_tokens",
            "message.usage.output_tokens_details.thinking_tokens",
            &details.thinking_tokens,
        )?;
    }
    if let Some(tools) = object_of(&usage.server_tool_use, "message.usage.server_tool_use")? {
        pairs.integer(
            "claude_code.web_search_requests",
            "message.usage.server_tool_use.web_search_requests",
            &tools.web_search_requests,
        )?;
        pairs.integer(
            "claude_code.web_fetch_requests",
            "message.usage.server_tool_use.web_fetch_requests",
            &tools.web_fetch_requests,
        )?;
    }
    pairs.flag("claude_code.sidechain", "isSidechain", &line.is_sidechain)?;
    Attributes::new(pairs.0).map_err(|error| format!("the attributes are refused: {error}"))
}

// ---- the run of a line --------------------------------------------------

/// The agent a subagent's record is of, and where its meta file is.
struct Subagent {
    /// The agent the file is named for; none when the name holds an id the
    /// ledger refuses, and then no line of the file can be placed.
    agent: Option<AgentId>,
    meta_path: PathBuf,
}

/// Where the run of a line is told: for a subagent's record, the agent the file
/// is named for and the parent in the meta file beside it, read once.
struct Placement {
    subagent: Option<Subagent>,
    parent: Option<Result<Option<AgentId>, String>>,
}

impl Placement {
    fn of(file: &Path) -> Placement {
        Placement {
            subagent: subagent_of(file),
            parent: None,
        }
    }

    /// The run of a line that names `line_agent`, or none.
    fn run(&mut self, line_agent: Option<AgentId>) -> Result<RunRef, String> {
        let cannot = |why: &str| format!("the run of this line cannot be told: {why}");
        let Placement { subagent, parent } = self;
        match (subagent.as_ref(), line_agent) {
            (None, None) => Ok(RunRef::Main),
            (None, Some(_)) => Err(cannot(
                "it names an agent, and the file is not a subagent's record",
            )),
            (Some(Subagent { agent: None, .. }), _) => Err(cannot(
                "the file is named for an agent id the ledger does not accept",
            )),
            (Some(_), None) => Err(cannot(
                "it names no agent, and the file is a subagent's record",
            )),
            (
                Some(Subagent {
                    agent: Some(file_agent),
                    meta_path,
                }),
                Some(agent),
            ) => {
                if &agent != file_agent {
                    return Err(cannot("its agent is not the one the file is named for"));
                }
                match parent.get_or_insert_with(|| read_parent(meta_path)) {
                    Ok(parent) => RunRef::from_ids(Some(agent), parent.clone())
                        .map_err(|error| cannot(&error.to_string())),
                    Err(reason) => Err(cannot(reason)),
                }
            }
        }
    }
}

/// The agent and the meta file of the subagent record at `file`, when `file` is
/// one: `agent-<id>.jsonl` in a directory named `subagents`, whatever the id.
fn subagent_of(file: &Path) -> Option<Subagent> {
    let name = file.file_name()?.to_str()?;
    let id = name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
    let dir = file.parent()?;
    if dir.file_name()?.to_str()? != "subagents" {
        return None;
    }
    Some(Subagent {
        // A refused id is kept as none, and no line of the file is then placed.
        agent: AgentId::try_from(id).ok(),
        meta_path: dir.join(format!("agent-{id}.meta.json")),
    })
}

/// The parent agent the meta file at `path` names, or none for the main run.
fn read_parent(path: &Path) -> Result<Option<AgentId>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err("its meta file is missing".to_owned());
        }
        Err(_) => return Err("its meta file cannot be read".to_owned()),
    };
    if !opens_an_object(&bytes) {
        return Err("its meta file is not a JSON object".to_owned());
    }
    let meta: Meta =
        serde_json::from_slice(&bytes).map_err(|_| "its meta file is not valid JSON".to_owned())?;
    optional_id_of(&meta.parent_agent_id, "parentAgentId")
}

// ---- one line -----------------------------------------------------------

/// A response line that can be a fact.
struct Call {
    key: ObservationKey,
    session: SessionId,
    model: ModelId,
    run: RunRef,
    occurred_at: Measured<Timestamp>,
    tokens: TokenCounts,
    split: Measured<CacheWriteSplit>,
    attributes: Attributes,
}

impl Call {
    /// Whether the fact of `other`, a line of the same response, is this one's
    /// but for the time.
    fn same_but_time(&self, other: &Call) -> bool {
        self.session == other.session
            && self.model == other.model
            && self.run == other.run
            && self.tokens == other.tokens
            && self.split == other.split
            && self.attributes == other.attributes
    }

    fn into_fact(self, prompt: Measured<PromptId>) -> Fact {
        Fact::new(
            self.key,
            self.session,
            self.run,
            prompt,
            self.model,
            self.occurred_at,
            self.tokens,
            self.split,
            Measured::Absent(AbsentReason::NotCarried),
            self.attributes,
        )
    }
}

/// What a line that is JSON with a `type` was.
enum Kind {
    /// A line of a kind that carries no call.
    NoCall,
    /// A line of the kind that carries calls, without what identifies a call.
    WithoutCallKey,
    /// A response line.
    Call(Box<Call>),
    /// A line that cannot be read, and why.
    Unreadable(String),
}

/// What a line was.
enum Read {
    /// A line that is not JSON, not an object, or has no `type`.
    Refused(String),
    /// A line with a place in the chain of lines of its file.
    Line { start: Start, kind: Kind },
}

fn read_line(line: &[u8], placement: &mut Placement) -> Read {
    let head = match read_head(line) {
        Ok(head) => head,
        Err(reason) => return Read::Refused(reason),
    };
    let kind = match &head.kind {
        Member::Is(kind) if kind == "assistant" => match (&head.uuid, &head.parent_uuid) {
            (Member::Wrong, _) => {
                Kind::Unreadable("`uuid` is not text, and the chain of lines needs it".to_owned())
            }
            (_, Member::Wrong) => Kind::Unreadable(
                "`parentUuid` is neither text nor null, and the chain of lines needs it".to_owned(),
            ),
            _ => read_assistant(line, placement),
        },
        Member::Is(_) => Kind::NoCall,
        Member::Missing | Member::Wrong => {
            Kind::Unreadable("the line has no member `type` that is text".to_owned())
        }
    };
    Read::Line {
        start: Start {
            uuid: head.uuid,
            link: Link {
                prompt: head.prompt_id,
                parent: head.parent_uuid,
            },
        },
        kind,
    }
}

fn read_assistant(line: &[u8], placement: &mut Placement) -> Kind {
    let Ok(assistant) = serde_json::from_slice::<AssistantLine>(line) else {
        return Kind::Unreadable("a member of the line has an unexpected shape".to_owned());
    };
    let Some(Obj(message)) = &assistant.message else {
        return Kind::WithoutCallKey;
    };
    let Some(Obj(usage)) = &message.usage else {
        return Kind::WithoutCallKey;
    };
    if assistant.request_id == Member::Missing {
        return Kind::WithoutCallKey;
    }
    match call_of(&assistant, message, usage, placement) {
        Ok(call) => Kind::Call(Box::new(call)),
        Err(reason) => Kind::Unreadable(reason),
    }
}

fn call_of(
    line: &AssistantLine,
    message: &Message,
    usage: &Usage,
    placement: &mut Placement,
) -> Result<Call, String> {
    let key = ObservationKey::Transcript(
        id_of::<MessageId>(&message.id, "message.id")?,
        id_of::<RequestId>(&line.request_id, "requestId")?,
    );
    let session = id_of::<SessionId>(&line.session_id, "sessionId")?;
    let model = id_of::<ModelId>(&message.model, "message.model")?;
    let occurred_at = match &line.timestamp {
        Member::Missing => Measured::Absent(AbsentReason::NotCarried),
        Member::Wrong => return Err("`timestamp` is not text".to_owned()),
        Member::Is(text) => Measured::Present(Timestamp::from_unix_nanos(
            parse_timestamp(text).map_err(|reason| format!("`timestamp` {reason}"))?,
        )),
    };
    let tokens = TokenCounts::new(
        count_of(&usage.input_tokens, "message.usage.input_tokens")?,
        count_of(&usage.output_tokens, "message.usage.output_tokens")?,
        count_of(
            &usage.cache_read_input_tokens,
            "message.usage.cache_read_input_tokens",
        )?,
        count_of(
            &usage.cache_creation_input_tokens,
            "message.usage.cache_creation_input_tokens",
        )?,
    );
    let split = match object_of(&usage.cache_creation, "message.usage.cache_creation")? {
        None => Measured::Absent(AbsentReason::NotCarried),
        Some(creation) => Measured::Present(CacheWriteSplit::new(
            count_of(
                &creation.ephemeral_5m_input_tokens,
                "message.usage.cache_creation.ephemeral_5m_input_tokens",
            )?,
            count_of(
                &creation.ephemeral_1h_input_tokens,
                "message.usage.cache_creation.ephemeral_1h_input_tokens",
            )?,
        )),
    };
    let attributes = attributes_of(line, message, usage)?;
    let agent = optional_id_of::<AgentId>(&line.agent_id, "agentId")?;
    let run = placement.run(agent)?;
    Ok(Call {
        key,
        session,
        model,
        run,
        occurred_at,
        tokens,
        split,
        attributes,
    })
}

// ---- one file -----------------------------------------------------------

/// What a line says about where it sits in a chain of lines.
#[derive(Clone)]
struct Link {
    prompt: Member<String>,
    parent: Member<String>,
}

/// A line's own id and its place in the chain. For a response, the chain starts
/// at its first line.
struct Start {
    uuid: Member<String>,
    link: Link,
}

/// Which input a line was: the digest of its bytes and their number.
struct LineId {
    digest: InputDigest,
    size: u64,
}

struct CallLine {
    id: LineId,
    call: Call,
}

/// The lines of a response with one key.
struct Group {
    /// How many response lines of the file came before its first.
    first_seen: usize,
    start: Start,
    lines: Vec<CallLine>,
}

fn size_of(bytes: &[u8]) -> Result<u64, SourceError> {
    u64::try_from(bytes.len()).map_err(|error| SourceError::Io {
        context: "measuring an input".to_owned(),
        source: io::Error::other(error),
    })
}

/// The digest of `bytes`, which names the record of an unreadable input.
fn digest_of(bytes: &[u8]) -> Result<InputDigest, SourceError> {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    InputDigest::from_hex(&hex).map_err(|error| SourceError::Io {
        context: "digesting an input".to_owned(),
        source: io::Error::other(error),
    })
}

fn line_id(line: &[u8]) -> Result<LineId, SourceError> {
    Ok(LineId {
        digest: digest_of(line)?,
        size: size_of(line)?,
    })
}

fn unreadable_input(line: &[u8], reason: String) -> Result<UnreadableInput, SourceError> {
    let id = line_id(line)?;
    Ok(UnreadableInput::new(id.digest, id.size, reason))
}

/// The line without its line break: `\n`, and the `\r` before it if any.
fn without_break(segment: &[u8]) -> &[u8] {
    match segment.strip_suffix(b"\r") {
        Some(line) => line,
        None => segment,
    }
}

fn read_file(file: &Path, found: &mut Found) -> Result<(), SourceError> {
    let bytes =
        fs::read(file).map_err(|error| io_error("reading a transcript file", file, error))?;
    let mut segments: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    // A file that ends with a line break has an empty piece after the last one.
    if segments.last().is_some_and(|last| last.is_empty()) {
        segments.pop();
    }

    let mut placement = Placement::of(file);
    let mut index: HashMap<String, Link> = HashMap::new();
    let mut groups: HashMap<ObservationKey, Group> = HashMap::new();
    let mut responses: usize = 0;
    let mut links_unreadable = false;
    for segment in segments {
        let line = without_break(segment);
        match read_line(line, &mut placement) {
            Read::Refused(reason) => found.unreadable.push(unreadable_input(line, reason)?),
            Read::Line { start, kind } => {
                if let Member::Is(uuid) = &start.uuid {
                    index
                        .entry(uuid.clone())
                        .or_insert_with(|| start.link.clone());
                }
                // A line that is not a response and whose own id or parent is not
                // text may be a link a chain needs; a chain that ends on a parent
                // the file does not hold cannot then be said not to reach one.
                if !matches!(kind, Kind::Call(_))
                    && (start.uuid == Member::Wrong || start.link.parent == Member::Wrong)
                {
                    links_unreadable = true;
                }
                match kind {
                    Kind::NoCall => {
                        // One step per line of a file: no count can reach `u64::MAX`.
                        found.other_kinds = found.other_kinds.saturating_add(1);
                    }
                    Kind::WithoutCallKey => {
                        found.without_call_key = found.without_call_key.saturating_add(1);
                    }
                    Kind::Unreadable(reason) => {
                        found.unreadable.push(unreadable_input(line, reason)?);
                    }
                    Kind::Call(call) => {
                        let call_line = CallLine {
                            id: line_id(line)?,
                            call: *call,
                        };
                        match groups.entry(call_line.call.key.clone()) {
                            Entry::Occupied(mut group) => group.get_mut().lines.push(call_line),
                            Entry::Vacant(slot) => {
                                slot.insert(Group {
                                    first_seen: responses,
                                    start,
                                    lines: vec![call_line],
                                });
                                responses = responses.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut groups: Vec<Group> = groups.into_values().collect();
    groups.sort_by_key(|group| group.first_seen);
    for group in groups {
        let prompt = match prompt_of(&group.start, &index, links_unreadable) {
            Prompt::Found(id) => Measured::Present(id),
            Prompt::NotReached => Measured::Absent(AbsentReason::NotCarried),
            Prompt::Refused(reason) => {
                for line in group.lines {
                    found.unreadable.push(UnreadableInput::new(
                        line.id.digest,
                        line.id.size,
                        reason.clone(),
                    ));
                }
                continue;
            }
        };
        let mut firsts: Vec<Call> = Vec::new();
        for line in group.lines {
            if firsts.iter().any(|first| first.same_but_time(&line.call)) {
                found.repeated = found.repeated.saturating_add(1);
            } else {
                firsts.push(line.call);
            }
        }
        for call in firsts {
            found.facts.push(call.into_fact(prompt.clone()));
        }
    }
    Ok(())
}

/// What the chain from a response reached.
enum Prompt {
    /// A line with a prompt id.
    Found(PromptId),
    /// The chain ended, or came back to a line it had seen, before one.
    NotReached,
    /// The line the chain reached has a `promptId` that is not valid.
    Refused(String),
}

/// The prompt id of the response that starts at `start`: the first `promptId`
/// met following `parentUuid` through the lines of the file.
fn prompt_of(start: &Start, index: &HashMap<String, Link>, links_unreadable: bool) -> Prompt {
    let mut visited: HashSet<&str> = HashSet::new();
    if let Member::Is(uuid) = &start.uuid {
        visited.insert(uuid.as_str());
    }
    let mut link = &start.link;
    loop {
        match &link.prompt {
            Member::Is(text) => {
                return match PromptId::try_from(text.as_str()) {
                    Ok(id) => Prompt::Found(id),
                    Err(error) => Prompt::Refused(format!(
                        "`promptId` is not an id the ledger accepts: {error}"
                    )),
                };
            }
            Member::Wrong => return Prompt::Refused("`promptId` is not text".to_owned()),
            Member::Missing => {}
        }
        let parent = match &link.parent {
            Member::Is(parent) => parent,
            Member::Missing => return Prompt::NotReached,
            Member::Wrong => {
                return Prompt::Refused(
                    "`parentUuid` is neither text nor null, so the chain of lines cannot be followed"
                        .to_owned(),
                );
            }
        };
        if !visited.insert(parent.as_str()) {
            return Prompt::NotReached;
        }
        let Some(next) = index.get(parent.as_str()) else {
            return if links_unreadable {
                Prompt::Refused(
                    "a line of the file has a `uuid` or `parentUuid` that is not text, so the \
                     chain of lines cannot be followed"
                        .to_owned(),
                )
            } else {
                Prompt::NotReached
            };
        };
        link = next;
    }
}

// ---- time ---------------------------------------------------------------

/// A cursor over the bytes of a time text.
struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    /// `count` ASCII digits as a number.
    fn digits(&mut self, count: usize) -> Option<i64> {
        let end = self.at.checked_add(count)?;
        let piece = self.bytes.get(self.at..end)?;
        let mut value: i64 = 0;
        for byte in piece {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(*byte - b'0');
        }
        self.at = end;
        Some(value)
    }

    /// Takes `expected` when it is next.
    fn take(&mut self, expected: u8) -> bool {
        if self.bytes.get(self.at) == Some(&expected) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn at_end(&self) -> bool {
        self.at == self.bytes.len()
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// The days from 1970-01-01 to the given day of the proleptic Gregorian
/// calendar (the days-from-civil computation: years are cut into eras of 400,
/// and the year starts in March so that the leap day ends it).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Nanoseconds since the Unix epoch of a time written
/// `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, the fraction of 1 to 9 digits, or why the
/// text is not one. The reason continues the sentence "`timestamp` ...".
fn parse_timestamp(text: &str) -> Result<i64, &'static str> {
    const SHAPE: &str = "is not YYYY-MM-DDTHH:MM:SS[.fraction]Z";
    const RANGE: &str = "is a time that does not exist, or that 64 bits of nanoseconds cannot hold";
    let mut scan = Scan {
        bytes: text.as_bytes(),
        at: 0,
    };
    let year = scan.digits(4).ok_or(SHAPE)?;
    scan.take(b'-').then_some(()).ok_or(SHAPE)?;
    let month = scan.digits(2).ok_or(SHAPE)?;
    scan.take(b'-').then_some(()).ok_or(SHAPE)?;
    let day = scan.digits(2).ok_or(SHAPE)?;
    scan.take(b'T').then_some(()).ok_or(SHAPE)?;
    let hour = scan.digits(2).ok_or(SHAPE)?;
    scan.take(b':').then_some(()).ok_or(SHAPE)?;
    let minute = scan.digits(2).ok_or(SHAPE)?;
    scan.take(b':').then_some(()).ok_or(SHAPE)?;
    let second = scan.digits(2).ok_or(SHAPE)?;
    let mut fraction: i64 = 0;
    if scan.take(b'.') {
        let mut places: u32 = 0;
        while let Some(digit) = scan.digits(1) {
            places += 1;
            if places > 9 {
                return Err(SHAPE);
            }
            fraction = fraction * 10 + digit;
        }
        if places == 0 {
            return Err(SHAPE);
        }
        for _ in places..9 {
            fraction *= 10;
        }
    }
    scan.take(b'Z').then_some(()).ok_or(SHAPE)?;
    if !scan.at_end() {
        return Err(SHAPE);
    }
    if !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(RANGE);
    }
    let seconds = days_from_civil(year, month, day)
        .checked_mul(86_400)
        .and_then(|base| base.checked_add(hour * 3_600 + minute * 60 + second))
        .ok_or(RANGE)?;
    seconds
        .checked_mul(1_000_000_000)
        .and_then(|nanos| nanos.checked_add(fraction))
        .ok_or(RANGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_zero() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Ok(0));
    }

    #[test]
    fn a_leap_day_with_a_fraction_of_one_digit() {
        // 2000-02-29 00:00:00 UTC is 951_782_400 s; noon is 43_200 s later.
        assert_eq!(
            parse_timestamp("2000-02-29T12:00:00.5Z"),
            Ok(951_825_600_500_000_000)
        );
    }

    #[test]
    fn a_time_of_this_era_with_milliseconds() {
        // 2026-12-02 is day 20_789 after the epoch.
        assert_eq!(
            parse_timestamp("2026-12-02T03:04:05.678Z"),
            Ok(1_796_180_645_678_000_000)
        );
    }

    #[test]
    fn a_fraction_of_nine_digits_keeps_every_nanosecond() {
        assert_eq!(
            parse_timestamp("1970-01-01T00:00:01.123456789Z"),
            Ok(1_123_456_789)
        );
    }

    #[test]
    fn the_ends_of_a_century_year_and_of_a_leap_year() {
        assert_eq!(
            parse_timestamp("1999-12-31T23:59:59Z"),
            Ok(946_684_799_000_000_000)
        );
        assert_eq!(
            parse_timestamp("2000-01-01T00:00:00Z"),
            Ok(946_684_800_000_000_000)
        );
        assert_eq!(
            parse_timestamp("2024-02-29T23:59:59Z"),
            Ok(1_709_251_199_000_000_000)
        );
        assert_eq!(
            parse_timestamp("2024-03-01T00:00:00Z"),
            Ok(1_709_251_200_000_000_000)
        );
    }

    #[test]
    fn the_29th_of_february_exists_only_in_leap_years() {
        assert!(parse_timestamp("2000-02-29T00:00:00Z").is_ok());
        assert!(parse_timestamp("2024-02-29T00:00:00Z").is_ok());
        assert!(parse_timestamp("2100-02-29T00:00:00Z").is_err());
        assert!(parse_timestamp("2023-02-29T00:00:00Z").is_err());
    }

    #[test]
    fn days_run_to_the_end_of_their_month() {
        assert!(parse_timestamp("2026-04-30T00:00:00Z").is_ok());
        assert!(parse_timestamp("2026-04-31T00:00:00Z").is_err());
        assert!(parse_timestamp("2026-12-31T23:59:59Z").is_ok());
        assert!(parse_timestamp("2026-01-00T00:00:00Z").is_err());
    }

    #[test]
    fn texts_of_another_shape_are_refused() {
        for text in [
            "",
            "2026-12-02",
            "2026-12-02T03:04:05",
            "2026-12-02T03:04:05+09:00",
            "2026-12-02 03:04:05Z",
            "2026-12-02t03:04:05z",
            "2026-12-02T03:04:05.Z",
            "2026-12-02T03:04:05.1234567890Z",
            "2026-12-02T03:04:05Zx",
            "2026-12-02T03:04:05ZZ",
            "26-12-02T03:04:05Z",
            "2026-1-2T3:4:5Z",
            "２０２６-12-02T03:04:05Z",
            "+026-12-02T03:04:05Z",
            "2026-12-02T03:04:05.5.5Z",
        ] {
            assert!(parse_timestamp(text).is_err(), "{text:?} is refused");
        }
    }

    #[test]
    fn values_out_of_range_are_refused() {
        for text in [
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-12-02T24:00:00Z",
            "2026-12-02T03:60:00Z",
            "2026-12-02T03:04:60Z",
        ] {
            assert!(parse_timestamp(text).is_err(), "{text:?} is refused");
        }
    }

    #[test]
    fn a_time_too_far_from_1970_for_64_bits_is_refused() {
        assert!(parse_timestamp("9999-12-31T23:59:59Z").is_err());
        assert!(parse_timestamp("0001-01-01T00:00:00Z").is_err());
    }

    #[test]
    fn a_subagent_record_is_named_agent_id_in_a_directory_named_subagents() {
        let agent = |path: &str| subagent_of(Path::new(path)).map(|sub| (sub.agent, sub.meta_path));
        assert_eq!(
            agent("p/s/subagents/agent-a1.jsonl"),
            Some((
                Some(AgentId::try_from("a1").expect("valid")),
                PathBuf::from("p/s/subagents/agent-a1.meta.json")
            ))
        );
        assert!(agent("p/s/agent-a1.jsonl").is_none());
        assert!(agent("p/s/subagents/other.jsonl").is_none());
        // A name with an id the ledger refuses is still a subagent's file.
        assert_eq!(
            agent("p/s/subagents/agent-.jsonl"),
            Some((None, PathBuf::from("p/s/subagents/agent-.meta.json")))
        );
    }

    #[test]
    fn a_line_is_refused_for_what_is_wrong_with_it_and_without_quoting_it() {
        let mut placement = Placement::of(Path::new("s.jsonl"));
        for (line, wrong) in [
            (&b"secret-text {"[..], "not valid JSON"),
            (&b"[\"secret-text\"]"[..], "not an object"),
            (&b"   "[..], "empty"),
            (&b"{\"secret-text\":1}"[..], "`type`"),
            (&b"{\"type\":7,\"secret-text\":1}"[..], "`type`"),
        ] {
            let reason = match read_line(line, &mut placement) {
                Read::Refused(reason)
                | Read::Line {
                    kind: Kind::Unreadable(reason),
                    ..
                } => reason,
                _ => panic!("{line:?} should be unreadable"),
            };
            assert!(reason.contains(wrong), "{reason}");
            assert!(!reason.contains("secret-text"), "{reason}");
        }
    }

    #[test]
    fn a_wrong_typed_member_is_wrong_and_a_null_one_is_missing() {
        let head: Head =
            serde_json::from_str(r#"{"type":"user","uuid":5,"parentUuid":null,"promptId":"p"}"#)
                .expect("a head");
        assert_eq!(head.kind, Member::Is("user".to_owned()));
        assert_eq!(head.uuid, Member::Wrong);
        assert_eq!(head.parent_uuid, Member::Missing);
        assert_eq!(head.prompt_id, Member::Is("p".to_owned()));
    }

    #[test]
    fn an_object_member_is_not_read_from_an_array() {
        let usage: Usage =
            serde_json::from_str(r#"{"cache_creation":[1,2],"speed":"fast"}"#).expect("a usage");
        assert!(matches!(usage.cache_creation, Member::Wrong));
        assert_eq!(usage.speed, Member::Is("fast".to_owned()));
        assert!(serde_json::from_str::<Obj<Usage>>("[1,2]").is_err());
        assert!(serde_json::from_str::<Obj<Usage>>(r#"{"speed":"fast"}"#).is_ok());
    }
}
