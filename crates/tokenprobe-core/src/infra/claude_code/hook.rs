//! The reader of what Claude Code passes to a hook, and the settings that make
//! it pass them (ADR-64, ADR-76, ADR-101, REQ-31, REQ-37, REQ-40).
//!
//! This is the only place that knows the words of a hook's input and of the
//! settings that name a hook. What it hands to [`crate::app`] is a
//! [`HookRead`] of domain values, so nothing past this module sees a member name.
//!
//! ```text
//! bytes ──read_hook──> HookRead
//!   not UTF-8, not JSON, not an object, a member read twice ─> Unreadable
//!   event unknown ───────────────────────────────────────────> NotTaken
//!   UserPromptSubmit   session_id and prompt_id, both ids ───> Submitted
//!                      either missing, or not an id ─────────> Unreadable
//!                      cwd, when it is a text that is not empty: the directory
//!                      (no tool and no text of the prompt is read)
//!   PreToolUse, tool not in TIED_TOOLS ──────────────────────> NotTaken
//!   PostToolUse(Failure), tool not Bash ─────────────────────> NotTaken
//!   a member that is needed missing or of another type ──────> Unreadable
//!   PreToolUse ──────────────────────────────────────────────> Before
//!     agent_id   an id ─> Seen(Agent) ; missing ─> Seen(Main) ; else ─> Unreadable
//!     prompt_id  an id ─> Carried ; missing ─> NotCarried ; else ─> Unreadable
//!                (the input is read all the same for either: the tie is keyed
//!                by the call, and the mark holds no run and no prompt)
//!     Bash         cwd, needed and not empty ────────────────> BeforeTool::Bash
//!     Agent        nothing more ─────────────────────────────> BeforeTool::SubagentStart
//!     SendMessage  tool_input.to, as prompt_id is read ──────> BeforeTool::SubagentMessage
//!     mcp__tokenprobe__work_start|continue|stop  (ADR-112)
//!                  cwd, when it is a text that is not empty ─> BeforeTool::WorkMark { dir }
//!     mcp__tokenprobe__work_say  nothing more ───────────────> BeforeTool::WorkSay
//!                  (no member of tool_input is read for tokenprobe's tools)
//!   PostToolUse   tool_response an object ──> short hashes ──> After(Succeeded)
//!                 tool_response a text ───────────────────────> After(Failed)
//!   PostToolUseFailure ──────────────────────────────────────> After(Failed)
//!
//! a reader of bytes ──read_hook_from──> the bytes, up to a limit ──> read_hook
//!
//! hook_settings(command, timeout) ──> HookSettings ──serde──> {"hooks": {…}}
//! ```
//!
//! What is read, what is taken and what is kept, and what the reason of an
//! unreadable input says, are the section "What a hook reads and keeps" of the
//! documentation of [`super`]. The names of the members are those the inputs of
//! Claude Code v2.1.346 carried, as measured (ADR-64): if a later version names
//! one the reader needs otherwise, every input is an unreadable input, and the
//! tests on hand-written inputs still pass.
//!
//! Invariants:
//!
//! - The input is read through private structures that name only the members
//!   used, each as a [`Member`], so a member of another type is refused with its
//!   name and is not taken for one that is not there. A member that is not named
//!   is never read into a value, and one the reader does not know is not refused:
//!   the provider adds members between versions. One structure serves every
//!   event; a prompt submitted is read again through a structure of its own
//!   that holds its two ids, and the hook before a tool call reads `prompt_id`
//!   and `tool_input.to` through structures of their own, so `prompt_id` is
//!   read for a prompt submitted and before a tool call, and nowhere else, and
//!   one of them that cannot be read is that member unreadable, not the input.
//! - The names of the events are written once, in `HookEvent`, and those of the
//!   tools once, in `TIED_TOOLS` (`super::tied`); the reader and the settings
//!   both take them from there, and the settings take from there which event has
//!   a matcher.
//! - Of `tool_input`, only `to` is read, and only of `SendMessage`: the command
//!   of a Bash call, the prompt of a subagent and the arguments of tokenprobe's
//!   tools are never read.
//! - The text of a prompt is never read: the structure has no member for `prompt`,
//!   and a prompt submitted is read for its two ids only (ADR-101).
//! - The name of a member is written once, as the field of its structure
//!   (`members!`): serde reads by it and a reason names the member by the constant
//!   made from it, so the two cannot be changed apart.
//! - A reason names a member and what is wrong with it and never quotes a value;
//!   every reason is worded in `reason`.
//! - The output of a call never leaves the reader: what leaves it is the short
//!   hashes `short_hashes` finds in it, standard output first (ADR-60, ADR-64).
//! - An input that lacks a member it needs is unreadable, never a call that
//!   printed nothing (REQ-31).
//!
//! # Errors
//!
//! None: reading does not fail. An input that cannot be read is
//! [`HookRead::Unreadable`] (ADR-42).

use std::fmt;
use std::io::{ErrorKind, Read};
use std::path::PathBuf;

use serde::de::value::MapAccessDeserializer;
use serde::de::{self, DeserializeOwned, IgnoredAny, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::shape::{Digesting, Member, opens_an_object, unreadable_of};
use super::tied::{Tied, matcher as tied_matcher, name_of, tied};
use crate::app::ports::hook::{
    AfterEnd, AfterInput, BeforeInput, BeforeRun, BeforeTool, HookRead, SubmissionInput, WorkingDir,
};
use crate::app::ports::{AdapterId, AdapterIdError};
use crate::domain::ids::{AgentId, IdError, PromptId, SessionId, ToolCallId};
use crate::domain::observation::SeenPlace;
use crate::domain::tie::{Addressee, CarriedPrompt};
use crate::infra::git::summary::short_hashes;
use crate::infra::object::Obj;

/// The name the adapter reads facts under.
const ADAPTER_NAME: &str = "claude-code-hook";

/// The adapter's name and version, which the ledger keeps with every unreadable
/// input this adapter received.
///
/// It returns the checked result of [`AdapterId::new`]; for the constants used
/// here that result is always `Ok`, which the test below checks, and the ledger
/// builds it once when it is opened.
pub(crate) fn hook_adapter_id() -> Result<AdapterId, AdapterIdError> {
    AdapterId::new(ADAPTER_NAME, env!("CARGO_PKG_VERSION"))
}

/// The most of an input that is held: 16 MiB (ADR-80).
const MAX_HOOK_INPUT: usize = 16 * 1024 * 1024;

// ---- the events and the tool ------------------------------------------------

/// The hooks that are taken, with the names the provider gives them: the one
/// place those names are written. One is before a call of a tool of
/// `TIED_TOOLS`, two are after a Bash call; one is of a prompt submitted, which
/// is of no tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookEvent {
    /// Before the call.
    Before,
    /// After a call that went through.
    After,
    /// After a call that failed.
    AfterFailure,
    /// A prompt was submitted (ADR-101).
    PromptSubmitted,
}

impl HookEvent {
    /// Every event that is taken, in the order the settings list them.
    const ALL: [HookEvent; 4] = [
        Self::Before,
        Self::After,
        Self::AfterFailure,
        Self::PromptSubmitted,
    ];

    /// The name the provider gives the event.
    fn name(self) -> &'static str {
        match self {
            Self::Before => "PreToolUse",
            Self::After => "PostToolUse",
            Self::AfterFailure => "PostToolUseFailure",
            Self::PromptSubmitted => "UserPromptSubmit",
        }
    }

    /// The matcher of the event's entry in the settings: every tool of
    /// `TIED_TOOLS` before a call, Bash after one, and none for the event of a
    /// prompt, which is of no tool.
    fn matcher(self) -> Option<String> {
        match self {
            Self::Before => Some(tied_matcher()),
            Self::After | Self::AfterFailure => Some(name_of(Tied::Bash).to_owned()),
            Self::PromptSubmitted => None,
        }
    }

    /// The event named `name`, if it is one that is taken.
    fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == name)
    }
}

// ---- the structure of an input ----------------------------------------------

/// Defines a structure of members that are read, from one list. Each member is a
/// field, which serde reads by its name, and the name of each, as a reason says
/// it, is a constant made from that field by `stringify!`: the name of a member is
/// written once, so a name that is changed is changed for the reading and for the
/// reasons together.
macro_rules! members {
    (
        $(#[$meta:meta])*
        struct $name:ident {
            $($field:ident: $ty:ty => $constant:ident),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        struct $name {
            $($field: $ty),+
        }

        impl $name {
            $(const $constant: &'static str = stringify!($field);)+
        }
    };
}

members! {
    /// The members of a hook input that are read; every other member is skipped.
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Input {
        hook_event_name: Member<String> => EVENT_NAME,
        tool_name: Member<String> => TOOL_NAME,
        session_id: Member<String> => SESSION_ID,
        cwd: Member<String> => CWD,
        tool_use_id: Member<String> => TOOL_USE_ID,
        agent_id: Member<String> => AGENT_ID,
        tool_response: Member<Response> => TOOL_RESPONSE,
    }
}

members! {
    /// The members of the input of a prompt submitted that are read, and no
    /// other: not the text of the prompt. It is read for that event only;
    /// `prompt_id` is read for a prompt submitted and before a tool call
    /// (`BeforePrompt`), and nowhere else.
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Submission {
        session_id: Member<String> => SESSION_ID,
        prompt_id: Member<String> => PROMPT_ID,
    }
}

// The three structures below are read for what they say, never for a reason: a
// member of them that cannot be read is kept as the word `unreadable`, so none of
// their names is written into a reason, and they are not declared by `members!`.

/// The member of the input before a tool call that names the prompt, read apart
/// so that one that cannot be read is the prompt unreadable, and not the input.
#[derive(Deserialize, Default)]
#[serde(default)]
struct BeforePrompt {
    prompt_id: Member<String>,
}

/// The member of the input before a call of `SendMessage` that holds what the
/// call was given; of it, only the addressee is read.
#[derive(Deserialize, Default)]
#[serde(default)]
struct MessageInput {
    tool_input: Member<Obj<Addressed>>,
}

/// What a message is given, of which only the addressee is read: not the text of
/// the message.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Addressed {
    to: Member<String>,
}

/// What the input before a tool call says of the prompt: an id, none, or a
/// member that cannot be read as one, which is kept as such and does not make
/// the input unreadable (the tie is named by the call, not the prompt).
fn carried_prompt(bytes: &[u8]) -> CarriedPrompt {
    match parse::<BeforePrompt>(bytes).map(|read| read.prompt_id) {
        Ok(Member::Missing) => CarriedPrompt::NotCarried,
        Ok(Member::Is(text)) => match PromptId::try_from(text.as_str()) {
            Ok(prompt) => CarriedPrompt::Carried(prompt),
            Err(_) => CarriedPrompt::Unreadable,
        },
        Ok(Member::Wrong) | Err(_) => CarriedPrompt::Unreadable,
    }
}

/// The addressee the input before a call of `SendMessage` names, read as the
/// prompt is: an agent id, none, or one that cannot be read.
fn addressee(bytes: &[u8]) -> Addressee {
    match parse::<MessageInput>(bytes).map(|read| read.tool_input) {
        Ok(Member::Missing) => Addressee::NotCarried,
        Ok(Member::Is(Obj(Addressed {
            to: Member::Missing,
        }))) => Addressee::NotCarried,
        Ok(Member::Is(Obj(Addressed {
            to: Member::Is(text),
        }))) => match AgentId::try_from(text.as_str()) {
            Ok(agent) => Addressee::Agent(agent),
            Err(_) => Addressee::Unreadable,
        },
        Ok(Member::Wrong | Member::Is(Obj(Addressed { to: Member::Wrong }))) | Err(_) => {
            Addressee::Unreadable
        }
    }
}

/// What `tool_response` is: an object that holds the output, or a text, which is
/// the text of an error and holds no output.
enum Response {
    Output(Output),
    /// The text is not kept.
    Text,
}

members! {
    /// The output of a call, of which only the short hashes of the summary lines
    /// are taken.
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Output {
        stdout: Member<String> => STDOUT,
        stderr: Member<String> => STDERR,
    }
}

impl<'de> Deserialize<'de> for Response {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectOrText;

        impl<'de> Visitor<'de> for ObjectOrText {
            type Value = Response;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object or a text")
            }

            // An object only, never an array read by position (see `Obj`).
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Response, A::Error> {
                Output::deserialize(MapAccessDeserializer::new(map)).map(Response::Output)
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Response, E> {
                Ok(Response::Text)
            }
        }

        deserializer.deserialize_any(ObjectOrText)
    }
}

// ---- the reasons ------------------------------------------------------------

/// What is wrong with a member of an input, which is named as the structure of
/// the input names it.
enum Flaw<'a> {
    Missing(&'a str),
    NotText(&'a str),
    NotId(&'a str, IdError),
    Empty(&'a str),
    NeitherObjectNorText(&'a str),
}

/// The reason an input is unreadable for `flaw`: the member and what is wrong
/// with it, never its value. The one place the reasons are worded.
fn reason(flaw: &Flaw<'_>) -> String {
    match flaw {
        Flaw::Missing(name) => format!("`{name}` is missing"),
        Flaw::NotText(name) => format!("`{name}` is not a text"),
        Flaw::NotId(name, error) => format!("`{name}` is not an id: {error}"),
        Flaw::Empty(name) => format!("`{name}` is empty"),
        Flaw::NeitherObjectNorText(name) => {
            format!("`{name}` is neither an object nor a text")
        }
    }
}

/// The reason for an input that is not JSON: where it stops being JSON, and no
/// word of what it says.
fn not_json(error: &serde_json::Error) -> String {
    format!(
        "the input is not valid JSON (it stops being so at column {})",
        error.column()
    )
}

/// A member that is a text, and is needed.
fn needed_text(member: Member<String>, name: &str) -> Result<String, String> {
    match member {
        Member::Is(text) => Ok(text),
        Member::Missing => Err(reason(&Flaw::Missing(name))),
        Member::Wrong => Err(reason(&Flaw::NotText(name))),
    }
}

/// A member that is an id, and is needed.
fn needed_id<T>(member: Member<String>, name: &str) -> Result<T, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    let text = needed_text(member, name)?;
    T::try_from(text.as_str()).map_err(|error| reason(&Flaw::NotId(name, error)))
}

/// A member that is an id when it is there.
fn optional_id<T>(member: Member<String>, name: &str) -> Result<Option<T>, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    match member {
        Member::Missing => Ok(None),
        member => needed_id(member, name).map(Some),
    }
}

// ---- reading ----------------------------------------------------------------

/// The structure `T` of `bytes`, or why they are not that of an input.
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    // The JSON reader does not check the text of a member it skips, so the whole
    // input is checked first: what is not read is no less an input that is wrong.
    if let Err(error) = std::str::from_utf8(bytes) {
        return Err(format!(
            "the input is not valid UTF-8 (it stops being so at byte {})",
            error.valid_up_to()
        ));
    }
    if !opens_an_object(bytes) {
        return Err(match serde_json::from_slice::<IgnoredAny>(bytes) {
            Ok(_) => "the input is JSON but not an object".to_owned(),
            Err(error) => not_json(&error),
        });
    }
    match serde_json::from_slice::<Obj<T>>(bytes) {
        Ok(Obj(input)) => Ok(input),
        // A member that is read, twice: the only way a member that is of any
        // type fails to be read.
        Err(error) if error.is_data() => Err(format!(
            "a member that is read appears more than once (it is found at column {})",
            error.column()
        )),
        Err(error) => Err(not_json(&error)),
    }
}

/// How a PostToolUse ended the call, from its `tool_response`.
fn ended(response: Member<Response>) -> Result<AfterEnd, String> {
    match response {
        Member::Missing => Err(reason(&Flaw::Missing(Input::TOOL_RESPONSE))),
        // Also a `tool_response` that has a member twice: it is read as neither.
        Member::Wrong => Err(reason(&Flaw::NeitherObjectNorText(Input::TOOL_RESPONSE))),
        Member::Is(Response::Text) => Ok(AfterEnd::Failed),
        Member::Is(Response::Output(Output { stdout, stderr })) => {
            let stdout_name = format!("{}.{}", Input::TOOL_RESPONSE, Output::STDOUT);
            let stderr_name = format!("{}.{}", Input::TOOL_RESPONSE, Output::STDERR);
            let stdout = needed_text(stdout, &stdout_name)?;
            let stderr = needed_text(stderr, &stderr_name)?;
            let mut shorts = short_hashes(&stdout);
            shorts.extend(short_hashes(&stderr));
            Ok(AfterEnd::Succeeded(shorts))
        }
    }
}

/// What `bytes` are as a hook input, or why they are unreadable.
fn read(bytes: &[u8]) -> Result<HookRead, String> {
    let Input {
        hook_event_name,
        tool_name,
        session_id,
        cwd,
        tool_use_id,
        agent_id,
        tool_response,
    } = parse(bytes)?;
    let name = needed_text(hook_event_name, Input::EVENT_NAME)?;
    let Some(event) = HookEvent::of(&name) else {
        return Ok(HookRead::NotTaken);
    };
    // A prompt submitted is of no tool: its two ids are what is needed, read by a
    // structure of its own, so that `prompt_id` is read for this event only and an
    // input of any other event is read as it always was. The directory, read with
    // the members of every input, finds the worktree the prompt was submitted in
    // and is not needed: one that is missing, empty or not a text is none, which
    // the stamp says it could not read.
    if event == HookEvent::PromptSubmitted {
        let Submission {
            session_id,
            prompt_id,
        } = parse(bytes)?;
        let session = needed_id::<SessionId>(session_id, Submission::SESSION_ID)?;
        let prompt = needed_id::<PromptId>(prompt_id, Submission::PROMPT_ID)?;
        let input = SubmissionInput::new(session, prompt);
        return Ok(HookRead::Submitted(match cwd {
            Member::Is(dir) if !dir.is_empty() => input.in_dir(WorkingDir::new(PathBuf::from(dir))),
            Member::Is(_) | Member::Missing | Member::Wrong => input,
        }));
    }
    // Before a call every tool of the table is taken; after one, Bash only.
    let tool = match tied(&needed_text(tool_name, Input::TOOL_NAME)?) {
        Some(tool) if event == HookEvent::Before || tool == Tied::Bash => tool,
        Some(_) | None => return Ok(HookRead::NotTaken),
    };
    let session = needed_id::<SessionId>(session_id, Input::SESSION_ID)?;
    if event == HookEvent::Before {
        let call = optional_id::<ToolCallId>(tool_use_id, Input::TOOL_USE_ID)?;
        // The run goes to the tie only, as the prompt does: one that cannot be
        // read costs the tie, not the input, so the mark of a Bash call, which
        // holds no run, is taken all the same (ADR-61).
        let run = match optional_id::<AgentId>(agent_id, Input::AGENT_ID) {
            Ok(agent) => BeforeRun::Seen(SeenPlace::from_agent(agent)),
            Err(_) => BeforeRun::Unreadable,
        };
        let before = match tool {
            Tied::Bash => BeforeTool::Bash {
                dir: working_dir(cwd)?,
            },
            Tied::SubagentStart => BeforeTool::SubagentStart,
            Tied::SubagentMessage => BeforeTool::SubagentMessage {
                to: addressee(bytes),
            },
            // The directory finds the worktree the mark's tie keeps, as for a
            // prompt submitted, and is not needed: one that is missing, empty or
            // not a text is none, which the tie keeps as unreadable. No member
            // of `tool_input` is read (ADR-112).
            Tied::WorkMark(tool) => BeforeTool::WorkMark {
                tool,
                dir: match cwd {
                    Member::Is(dir) if !dir.is_empty() => Some(WorkingDir::new(PathBuf::from(dir))),
                    Member::Is(_) | Member::Missing | Member::Wrong => None,
                },
            },
            // Neither the directory nor `tool_input` is read (ADR-112).
            Tied::WorkSay => BeforeTool::WorkSay,
        };
        return Ok(HookRead::Before(BeforeInput::new(
            session,
            call,
            run,
            carried_prompt(bytes),
            before,
        )));
    }
    let dir = working_dir(cwd)?;
    let call = optional_id::<ToolCallId>(tool_use_id, Input::TOOL_USE_ID)?;
    let agent = optional_id::<AgentId>(agent_id, Input::AGENT_ID)?;
    // A PostToolUse ends the call as its response says; the other event after a
    // call, PostToolUseFailure, ends it as failed and its response is not read.
    let end = if event == HookEvent::After {
        ended(tool_response)?
    } else {
        AfterEnd::Failed
    };
    Ok(HookRead::After(AfterInput::new(
        session, agent, call, dir, end,
    )))
}

/// The directory a hook of a Bash call ran in: needed, a text, and not empty.
fn working_dir(cwd: Member<String>) -> Result<WorkingDir, String> {
    let dir = needed_text(cwd, Input::CWD)?;
    if dir.is_empty() {
        return Err(reason(&Flaw::Empty(Input::CWD)));
    }
    Ok(WorkingDir::new(PathBuf::from(dir)))
}

/// Reads one hook input that is held whole.
///
/// It never fails: an input that cannot be read is [`HookRead::Unreadable`], kept
/// by the digest and size of `bytes` (ADR-42). The module documentation says what
/// is read.
pub fn read_hook(bytes: &[u8]) -> HookRead {
    match read(bytes) {
        Ok(read) => read,
        Err(reason) => {
            let input = unreadable_of(bytes, reason);
            HookRead::Unreadable(match session_of(bytes) {
                Some(session) => input.in_session(session),
                None => input,
            })
        }
    }
}

/// The session an input that could not be read names, when the bytes still say
/// it: they are the structure of an input, and `session_id` is a text the ledger
/// accepts. An input that is cut short, too long or not read to its end holds
/// nothing that can be told, and is of no session (ADR-84).
fn session_of(bytes: &[u8]) -> Option<SessionId> {
    let Input {
        session_id: Member::Is(text),
        ..
    } = parse::<Input>(bytes).ok()?
    else {
        return None;
    };
    SessionId::try_from(text.as_str()).ok()
}

/// Reads one hook input from `input`, to its end, holding at most 16 MiB of it.
///
/// It never fails. An input longer than the limit is read to its end and not
/// held, and is one unreadable input with the digest and size of all of it; one
/// that cannot be read to its end is one with the digest and size of what was
/// read, and a reason that names the kind of the failure and nothing else of it.
pub fn read_hook_from(input: &mut dyn Read) -> HookRead {
    let mut held = Vec::new();
    let mut digesting = Digesting::new();
    let mut too_long = false;
    let mut piece = vec![0_u8; 64 * 1024];
    loop {
        let length = match input.read(&mut piece) {
            Ok(0) => break,
            Ok(length) => length,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => {
                return HookRead::Unreadable(digesting.unreadable(format!(
                    "the hook input could not be read to its end ({:?})",
                    error.kind()
                )));
            }
        };
        let chunk = &piece[..length];
        digesting.update(chunk);
        if too_long {
            continue;
        }
        if length <= MAX_HOOK_INPUT - held.len() {
            held.extend_from_slice(chunk);
        } else {
            too_long = true;
            held = Vec::new();
        }
    }
    if too_long {
        return HookRead::Unreadable(digesting.unreadable(format!(
            "the hook input is larger than {} MiB",
            MAX_HOOK_INPUT / (1024 * 1024)
        )));
    }
    read_hook(&held)
}

// ---- the settings -----------------------------------------------------------

/// The part of a Claude Code settings file that makes the hooks of a tool call and
/// the hook of a prompt submitted run a command: the whole `{"hooks": {…}}`, to be
/// merged into the file.
///
/// It is made by [`hook_settings`] and written with serde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HookSettings {
    hooks: Events,
}

impl HookSettings {
    /// The names of the events the settings name, in the order they are listed:
    /// the lists of a settings file that the settings add an entry to.
    pub fn events(&self) -> Vec<&'static str> {
        self.hooks.0.iter().map(|(event, _)| event.name()).collect()
    }
}

/// The entries of each event, in the order of [`HookEvent::ALL`], written as an
/// object whose keys are the events' names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Events(Vec<(HookEvent, Vec<Matcher>)>);

/// An entry of an event's list: the tool it is for, when the event is of a tool
/// (the member is left out otherwise), and what it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Matcher {
    #[serde(skip_serializing_if = "Option::is_none")]
    matcher: Option<String>,
    hooks: Vec<Handler>,
}

/// A command a hook runs, and how long it may take, in seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Handler {
    #[serde(rename = "type")]
    kind: &'static str,
    command: String,
    timeout: u32,
}

impl Serialize for Events {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (event, matchers) in &self.0 {
            map.serialize_entry(event.name(), matchers)?;
        }
        map.end()
    }
}

/// The settings that make the hook before a tool call, with the matcher of every
/// tool of `TIED_TOOLS`, the two hooks after a Bash call, with the matcher of
/// Bash, and the hook of a prompt submitted, with no matcher, run `command`,
/// each ending after `timeout_seconds` at most.
pub fn hook_settings(command: &str, timeout_seconds: u32) -> HookSettings {
    let events = HookEvent::ALL
        .into_iter()
        .map(|event| {
            let handler = Handler {
                kind: "command",
                command: command.to_owned(),
                timeout: timeout_seconds,
            };
            let matcher = Matcher {
                matcher: event.matcher(),
                hooks: vec![handler],
            };
            (event, vec![matcher])
        })
        .collect();
    HookSettings {
        hooks: Events(events),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::app::ports::UnreadableInput;
    use crate::domain::commit::ShortHash;
    use crate::domain::tie::MarkTool;

    /// A value that must be found in no reason.
    const MARKER: &str = "marker-secret-7f3a";

    fn short(text: &str) -> ShortHash {
        ShortHash::try_from(text).expect("a short hash")
    }

    fn dir() -> WorkingDir {
        WorkingDir::new(PathBuf::from("/work"))
    }

    fn session() -> SessionId {
        SessionId::try_from("s-1").expect("an id")
    }

    fn call() -> Option<ToolCallId> {
        Some(ToolCallId::try_from("toolu_1").expect("an id"))
    }

    fn agent() -> AgentId {
        AgentId::try_from("agent-1").expect("an id")
    }

    /// An input of `event` with every member it needs, and members that are not
    /// read, some of them holding the marker.
    fn input(event: &str) -> Value {
        json!({
            "hook_event_name": event,
            "tool_name": "Bash",
            "session_id": "s-1",
            "cwd": "/work",
            "tool_use_id": "toolu_1",
            "tool_response": { "stdout": "", "stderr": "" },
            "transcript_path": format!("/srv/{MARKER}/transcript.jsonl"),
            "scratchpad_dir": format!("/srv/{MARKER}/scratch"),
            "tool_input": { "command": format!("git commit -m {MARKER}") },
            "permission_mode": "default",
            "duration_ms": 12
        })
    }

    fn with_response(mut value: Value, stdout: &str, stderr: &str) -> Value {
        value["tool_response"] = json!({ "stdout": stdout, "stderr": stderr });
        value
    }

    fn read_value(value: &Value) -> HookRead {
        read_hook(value.to_string().as_bytes())
    }

    fn unreadable(read: HookRead) -> UnreadableInput {
        match read {
            HookRead::Unreadable(input) => input,
            other => panic!("expected an unreadable input, got {other:?}"),
        }
    }

    fn after(agent: Option<AgentId>, end: AfterEnd) -> HookRead {
        HookRead::After(AfterInput::new(session(), agent, call(), dir(), end))
    }

    #[test]
    fn an_unreadable_input_names_its_session_only_when_the_bytes_still_say_it() {
        // A structured input whose other member is wrong still names its session.
        let mut wrong = input("PostToolUse");
        wrong["tool_response"] = json!(7);
        assert_eq!(
            unreadable(read_value(&wrong)).session(),
            Some(&SessionId::try_from("s-1").expect("valid"))
        );
        // A session that is missing, not text, or not an id says none.
        for value in [
            json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": "/w"}),
            json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": "/w", "session_id": 7}),
            json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": "/w", "session_id": ""}),
        ] {
            assert_eq!(unreadable(read_value(&value)).session(), None);
        }
        // Bytes that are not an input say none.
        assert_eq!(
            unreadable(read_hook(b"{\"session_id\":\"s-1\"")).session(),
            None
        );
        assert_eq!(unreadable(read_hook(b"[]")).session(), None);
    }

    #[test]
    fn an_input_that_is_too_long_is_of_no_session() {
        let text = format!(
            "{{\"session_id\":\"s-1\",\"pad\":\"{}\"}}",
            "x".repeat(MAX_HOOK_INPUT)
        );
        let mut bytes = text.as_bytes();
        match read_hook_from(&mut bytes) {
            HookRead::Unreadable(input) => assert_eq!(input.session(), None),
            other => panic!("expected an unreadable input, got {other:?}"),
        }
    }

    #[test]
    fn the_adapter_is_named_and_versioned_from_the_package() {
        let adapter = hook_adapter_id().expect("valid");
        assert_eq!(adapter.name(), "claude-code-hook");
        assert_eq!(adapter.version(), env!("CARGO_PKG_VERSION"));
    }

    // ---- the hook before a call ----

    /// The hook before the Bash call `call` of the main run, with what its input
    /// said of the prompt.
    fn before_bash(call: Option<ToolCallId>, prompt: CarriedPrompt) -> HookRead {
        HookRead::Before(BeforeInput::new(
            session(),
            call,
            BeforeRun::Seen(SeenPlace::Main),
            prompt,
            BeforeTool::Bash { dir: dir() },
        ))
    }

    fn prompt() -> PromptId {
        PromptId::try_from("p-1").expect("an id")
    }

    /// The input before a call of the tool `name`, with members that are not
    /// read, its `tool_input` holding the marker.
    fn tool_input(name: &str) -> Value {
        let mut value = input("PreToolUse");
        value["tool_name"] = json!(name);
        value["tool_input"] = json!({
            "prompt": format!("do {MARKER}"),
            "description": MARKER,
            "message": MARKER,
            "to": "agent-1"
        });
        value
    }

    #[test]
    fn the_hook_before_a_call_gives_the_session_the_call_and_the_directory() {
        assert_eq!(
            read_value(&input("PreToolUse")),
            before_bash(call(), CarriedPrompt::NotCarried)
        );
    }

    #[test]
    fn the_hook_before_a_call_without_an_id_of_the_call_has_none() {
        let mut value = input("PreToolUse");
        value
            .as_object_mut()
            .expect("an object")
            .remove("tool_use_id");
        assert_eq!(
            read_value(&value),
            before_bash(None, CarriedPrompt::NotCarried)
        );
        value["tool_use_id"] = Value::Null;
        assert_eq!(
            read_value(&value),
            before_bash(None, CarriedPrompt::NotCarried)
        );
    }

    #[test]
    fn the_hook_before_a_call_reads_the_agent_as_the_run() {
        let mut value = input("PreToolUse");
        value["agent_id"] = json!("agent-1");
        let before = |run: BeforeRun| {
            HookRead::Before(BeforeInput::new(
                session(),
                call(),
                run,
                CarriedPrompt::NotCarried,
                BeforeTool::Bash { dir: dir() },
            ))
        };
        assert_eq!(
            read_value(&value),
            before(BeforeRun::Seen(SeenPlace::Agent(agent())))
        );
        // An agent id that cannot be read leaves the input readable (the run goes
        // to the tie only, and the mark holds none) and is kept as such.
        for wrong in [json!(7), json!(""), json!({ "id": MARKER })] {
            value["agent_id"] = wrong.clone();
            assert_eq!(read_value(&value), before(BeforeRun::Unreadable), "{wrong}");
        }
        value["agent_id"] = Value::Null;
        assert_eq!(read_value(&value), before(BeforeRun::Seen(SeenPlace::Main)));
    }

    #[test]
    fn the_hook_before_a_call_reads_the_prompt_and_keeps_one_that_is_not_an_id_as_such() {
        let mut value = input("PreToolUse");
        value["prompt_id"] = json!("p-1");
        assert_eq!(
            read_value(&value),
            before_bash(call(), CarriedPrompt::Carried(prompt()))
        );
        // A prompt id that cannot be read leaves the input readable (the tie is
        // named by the call) and is kept as the word `unreadable`.
        for wrong in [json!(7), json!(""), json!({ "id": MARKER })] {
            value["prompt_id"] = wrong.clone();
            assert_eq!(
                read_value(&value),
                before_bash(call(), CarriedPrompt::Unreadable),
                "{wrong}"
            );
        }
        value["prompt_id"] = Value::Null;
        assert_eq!(
            read_value(&value),
            before_bash(call(), CarriedPrompt::NotCarried)
        );
    }

    #[test]
    fn the_hook_before_a_call_that_starts_a_subagent_needs_no_directory() {
        let mut value = tool_input("Agent");
        value["prompt_id"] = json!("p-1");
        value.as_object_mut().expect("an object").remove("cwd");
        assert_eq!(
            read_value(&value),
            HookRead::Before(BeforeInput::new(
                session(),
                call(),
                BeforeRun::Seen(SeenPlace::Main),
                CarriedPrompt::Carried(prompt()),
                BeforeTool::SubagentStart,
            ))
        );
    }

    #[test]
    fn the_hook_before_a_message_reads_the_addressee_and_nothing_else_of_the_input() {
        let message = |to: Addressee| {
            HookRead::Before(BeforeInput::new(
                session(),
                call(),
                BeforeRun::Seen(SeenPlace::Main),
                CarriedPrompt::NotCarried,
                BeforeTool::SubagentMessage { to },
            ))
        };
        let mut value = tool_input("SendMessage");
        assert_eq!(read_value(&value), message(Addressee::Agent(agent())));
        for (to, expected) in [
            (json!(7), Addressee::Unreadable),
            (json!(""), Addressee::Unreadable),
            (Value::Null, Addressee::NotCarried),
        ] {
            value["tool_input"]["to"] = to.clone();
            assert_eq!(read_value(&value), message(expected), "{to}");
        }
        value["tool_input"]
            .as_object_mut()
            .expect("an object")
            .remove("to");
        assert_eq!(read_value(&value), message(Addressee::NotCarried));
        value["tool_input"] = json!(MARKER);
        assert_eq!(read_value(&value), message(Addressee::Unreadable));
        value
            .as_object_mut()
            .expect("an object")
            .remove("tool_input");
        assert_eq!(read_value(&value), message(Addressee::NotCarried));
        // What the read holds has no word of the input.
        let held = format!("{:?}", read_value(&tool_input("SendMessage")));
        assert!(!held.contains(MARKER), "{held}");
    }

    // ---- tokenprobe's tools (ADR-112) ----

    fn before_tool(prompt: CarriedPrompt, tool: BeforeTool) -> HookRead {
        HookRead::Before(BeforeInput::new(
            session(),
            call(),
            BeforeRun::Seen(SeenPlace::Main),
            prompt,
            tool,
        ))
    }

    #[test]
    fn the_hook_before_a_marking_tool_reads_the_directory_and_nothing_of_its_input() {
        for (name, tool) in [
            ("mcp__tokenprobe__work_start", MarkTool::Start),
            ("mcp__tokenprobe__work_continue", MarkTool::Continue),
            ("mcp__tokenprobe__work_stop", MarkTool::Stop),
        ] {
            let mut value = tool_input(name);
            value["prompt_id"] = json!("p-1");
            assert_eq!(
                read_value(&value),
                before_tool(
                    CarriedPrompt::Carried(prompt()),
                    BeforeTool::WorkMark {
                        tool,
                        dir: Some(dir())
                    }
                ),
                "{name}"
            );
            // A directory that is missing, empty or not a text is none: the tie
            // keeps the worktree as unreadable, and the input is read.
            for wrong in [Value::Null, json!(""), json!(7)] {
                value["cwd"] = wrong.clone();
                assert_eq!(
                    read_value(&value),
                    before_tool(
                        CarriedPrompt::Carried(prompt()),
                        BeforeTool::WorkMark { tool, dir: None }
                    ),
                    "{name} {wrong}"
                );
            }
            value.as_object_mut().expect("an object").remove("cwd");
            assert_eq!(
                read_value(&value),
                before_tool(
                    CarriedPrompt::Carried(prompt()),
                    BeforeTool::WorkMark { tool, dir: None }
                ),
                "{name}"
            );
            // What the read holds has no word of the tool's input.
            let held = format!("{:?}", read_value(&tool_input(name)));
            assert!(!held.contains(MARKER), "{held}");
        }
    }

    #[test]
    fn the_hook_before_work_say_reads_neither_the_directory_nor_its_input() {
        let value = tool_input("mcp__tokenprobe__work_say");
        assert_eq!(
            read_value(&value),
            before_tool(CarriedPrompt::NotCarried, BeforeTool::WorkSay)
        );
        let held = format!("{:?}", read_value(&value));
        assert!(!held.contains(MARKER), "{held}");
        assert!(!held.contains("\"/work\""), "no directory is held: {held}");
    }

    #[test]
    fn work_status_and_the_tools_of_other_servers_are_not_taken() {
        for name in [
            "mcp__tokenprobe__work_status",
            "mcp__other__work_start",
            "mcp__tokenprobe__work_place",
        ] {
            assert_eq!(read_value(&tool_input(name)), HookRead::NotTaken, "{name}");
        }
        for event in ["PostToolUse", "PostToolUseFailure"] {
            let mut value = input(event);
            value["tool_name"] = json!("mcp__tokenprobe__work_start");
            assert_eq!(read_value(&value), HookRead::NotTaken, "{event}");
        }
    }

    #[test]
    fn the_hooks_after_a_call_take_bash_only() {
        for name in ["Agent", "SendMessage"] {
            for event in ["PostToolUse", "PostToolUseFailure"] {
                let mut value = input(event);
                value["tool_name"] = json!(name);
                assert_eq!(read_value(&value), HookRead::NotTaken, "{name} {event}");
            }
        }
    }

    // ---- the hook after a call ----

    #[test]
    fn the_short_hashes_of_the_output_are_taken_from_each_stream_standard_output_first() {
        let from_stdout = with_response(
            input("PostToolUse"),
            "[main cf014b1] second subject\n 1 file changed\n",
            "",
        );
        assert_eq!(
            read_value(&from_stdout),
            after(None, AfterEnd::Succeeded(vec![short("cf014b1")]))
        );
        let from_stderr = with_response(input("PostToolUse"), "", "[wtb 2aa25b3] in a worktree\n");
        assert_eq!(
            read_value(&from_stderr),
            after(None, AfterEnd::Succeeded(vec![short("2aa25b3")]))
        );
        let from_both = with_response(
            input("PostToolUse"),
            "[main (root-commit) 8e20e5d] first\n",
            "[detached HEAD d189244] other\n",
        );
        assert_eq!(
            read_value(&from_both),
            after(
                None,
                AfterEnd::Succeeded(vec![short("8e20e5d"), short("d189244")])
            )
        );
    }

    #[test]
    fn an_output_with_no_summary_line_is_a_call_that_named_no_commit() {
        let value = with_response(
            input("PostToolUse"),
            "HEAD is now at 8e20e5d first\nOn branch main\n",
            "",
        );
        assert_eq!(
            read_value(&value),
            after(None, AfterEnd::Succeeded(Vec::new()))
        );
    }

    #[test]
    fn the_agent_of_the_hook_after_a_call_is_read_when_it_is_there() {
        let mut value = input("PostToolUse");
        value["agent_id"] = json!("agent-1");
        assert_eq!(
            read_value(&value),
            after(Some(agent()), AfterEnd::Succeeded(Vec::new()))
        );
    }

    #[test]
    fn a_response_that_is_a_text_is_a_call_that_failed_and_the_text_is_not_read() {
        let mut value = input("PostToolUse");
        value["tool_response"] = json!(format!("[main cf014b1] {MARKER}"));
        assert_eq!(read_value(&value), after(None, AfterEnd::Failed));
    }

    #[test]
    fn the_hook_after_a_failure_reads_neither_the_error_nor_the_response() {
        for value in [
            input("PostToolUseFailure"),
            {
                let mut value = input("PostToolUseFailure");
                value["error"] = json!(format!("[main cf014b1] {MARKER}"));
                value
            },
            {
                let mut value = input("PostToolUseFailure");
                value["tool_response"] = json!({ "stdout": "[main cf014b1] x", "stderr": 7 });
                value
            },
            {
                let mut value = input("PostToolUseFailure");
                value
                    .as_object_mut()
                    .expect("an object")
                    .remove("tool_response");
                value
            },
        ] {
            assert_eq!(read_value(&value), after(None, AfterEnd::Failed));
        }
    }

    #[test]
    fn the_agent_of_the_hook_after_a_failure_is_read_when_it_is_there() {
        let mut value = input("PostToolUseFailure");
        value["agent_id"] = json!("agent-1");
        assert_eq!(read_value(&value), after(Some(agent()), AfterEnd::Failed));
        value["agent_id"] = json!("");
        unreadable(read_value(&value));
    }

    // ---- a prompt submitted ----

    /// An input of `UserPromptSubmit` with its two ids, and members that are not
    /// read, one of them the text of the prompt, which holds the marker.
    fn prompt_input() -> Value {
        json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": "s-1",
            "prompt_id": "p-1",
            "prompt": format!("do {MARKER}"),
            "cwd": "/work",
            "transcript_path": format!("/srv/{MARKER}/transcript.jsonl"),
            "permission_mode": "default"
        })
    }

    /// The submission with no directory.
    fn submitted_nowhere() -> SubmissionInput {
        SubmissionInput::new(session(), PromptId::try_from("p-1").expect("an id"))
    }

    fn submitted() -> HookRead {
        HookRead::Submitted(submitted_nowhere().in_dir(WorkingDir::new(PathBuf::from("/work"))))
    }

    #[test]
    fn a_prompt_submission_needs_neither_a_tool_nor_a_directory() {
        assert_eq!(read_value(&prompt_input()), submitted());
        let nowhere = HookRead::Submitted(submitted_nowhere());
        let mut value = prompt_input();
        let object = value.as_object_mut().expect("an object");
        object.remove("cwd");
        assert_eq!(read_value(&value), nowhere);
        // A directory that is not a text, or is empty, is none; the tool is not
        // looked at, whatever it holds.
        value["cwd"] = json!(7);
        value["tool_name"] = json!(["Edit"]);
        assert_eq!(read_value(&value), nowhere);
        value["tool_name"] = json!("Edit");
        value["cwd"] = json!("");
        assert_eq!(read_value(&value), nowhere);
    }

    #[test]
    fn a_prompt_submission_without_a_prompt_id_is_unreadable_because_the_prompt_id_is_missing() {
        for absent in [None, Some(Value::Null)] {
            let mut value = prompt_input();
            let object = value.as_object_mut().expect("an object");
            match absent {
                None => {
                    object.remove("prompt_id");
                }
                Some(null) => {
                    object.insert("prompt_id".to_owned(), null);
                }
            }
            let bytes = value.to_string();
            let input = unreadable(read_hook(bytes.as_bytes()));
            assert_eq!(input.reason(), "`prompt_id` is missing");
            // It is kept as every unreadable input is: by its digest and size, in
            // the session its bytes still name.
            assert_eq!(input.size(), bytes.len() as u64);
            assert_eq!(input.session(), Some(&session()));
        }
    }

    #[test]
    fn a_prompt_submission_with_a_prompt_id_that_is_not_an_id_is_unreadable() {
        let cases = [
            (json!(7), "`prompt_id` is not a text".to_owned()),
            (json!(["p-1"]), "`prompt_id` is not a text".to_owned()),
            (
                json!(""),
                "`prompt_id` is not an id: an id cannot be empty".to_owned(),
            ),
            (
                json!(format!("{MARKER}\n")),
                "`prompt_id` is not an id: an id cannot contain a control character".to_owned(),
            ),
        ];
        for (value, expected) in cases {
            let mut input = prompt_input();
            input["prompt_id"] = value;
            let reason = unreadable(read_value(&input)).reason().to_owned();
            assert_eq!(reason, expected);
            assert!(!reason.contains(MARKER), "{reason}");
        }
        // The session the id belongs to is needed as well.
        for (value, expected) in [
            (Value::Null, "`session_id` is missing"),
            (json!(7), "`session_id` is not a text"),
            (
                json!(""),
                "`session_id` is not an id: an id cannot be empty",
            ),
        ] {
            let mut input = prompt_input();
            input["session_id"] = value;
            assert_eq!(unreadable(read_value(&input)).reason(), expected);
        }
    }

    #[test]
    fn the_text_of_a_prompt_is_never_kept() {
        // What the reader hands over is the two ids, whatever the text is, whether
        // it is a text at all, and whether it is there.
        let plain = read_value(&prompt_input());
        assert_eq!(plain, submitted());
        assert!(!format!("{plain:?}").contains(MARKER));
        for prompt in [
            json!(MARKER),
            json!(7),
            json!({ "text": MARKER }),
            json!([MARKER]),
        ] {
            let mut value = prompt_input();
            value["prompt"] = prompt;
            assert_eq!(read_value(&value), plain);
        }
        let mut value = prompt_input();
        value.as_object_mut().expect("an object").remove("prompt");
        assert_eq!(read_value(&value), plain);
        // An input that cannot be read does not quote it either.
        let mut value = prompt_input();
        value["prompt_id"] = json!("");
        let input = unreadable(read_value(&value));
        assert!(!input.reason().contains(MARKER), "{}", input.reason());
        let mut value = prompt_input();
        let object = value.as_object_mut().expect("an object");
        object.remove("prompt_id");
        let input = unreadable(read_value(&value));
        assert!(!input.reason().contains(MARKER), "{}", input.reason());
    }

    // ---- what is not taken ----

    #[test]
    fn a_tool_that_is_not_bash_is_not_taken() {
        // The events of a tool; the event of a prompt names none.
        for event in HookEvent::ALL
            .into_iter()
            .filter(|event| event.matcher().is_some())
        {
            let mut value = input(event.name());
            value["tool_name"] = json!("Edit");
            assert_eq!(read_value(&value), HookRead::NotTaken, "{event:?}");
        }
    }

    #[test]
    fn an_event_that_is_not_taken_is_not_taken_whatever_else_it_lacks() {
        for event in ["SessionStart", "Stop", "pretooluse", "userpromptsubmit", ""] {
            let value = json!({ "hook_event_name": event });
            assert_eq!(read_value(&value), HookRead::NotTaken, "{event:?}");
        }
    }

    #[test]
    fn every_event_that_is_taken_is_read_as_one() {
        for event in HookEvent::ALL {
            let value = if event == HookEvent::PromptSubmitted {
                prompt_input()
            } else {
                input(event.name())
            };
            assert_ne!(read_value(&value), HookRead::NotTaken);
            assert_eq!(HookEvent::of(event.name()), Some(event));
        }
    }

    // ---- unreadable inputs ----

    #[test]
    fn an_input_that_is_not_an_object_is_unreadable_whatever_it_names() {
        let cases: [&[u8]; 9] = [
            b"",
            b"{",
            b"{\"hook_event_name\":\"PreToolUse\"",
            b"not json",
            b"[1,2]",
            b"\"PreToolUse\"",
            b"null",
            b"{\"hook_event_name\":\"SessionStart\"} {}",
            b"{\"session_id\":\"\xff\"}",
        ];
        for bytes in cases {
            let input = unreadable(read_hook(bytes));
            assert_eq!(input.size(), bytes.len() as u64, "{bytes:?}");
        }
        assert_eq!(
            unreadable(read_hook(b"[1]")).reason(),
            "the input is JSON but not an object"
        );
        assert_eq!(
            unreadable(read_hook(b"{")).reason(),
            "the input is not valid JSON (it stops being so at column 1)"
        );
    }

    #[test]
    fn bytes_that_are_not_utf_8_are_unreadable_wherever_they_are_and_the_reason_holds_only_a_place()
    {
        // In a member that is not read, which the JSON reader does not check.
        let mut bytes = br#"{"hook_event_name":"SessionStart","transcript_path":""#.to_vec();
        let at = bytes.len();
        bytes.extend_from_slice(b"\xff-");
        bytes.extend_from_slice(MARKER.as_bytes());
        bytes.extend_from_slice(br#""}"#);
        let input = unreadable(read_hook(&bytes));
        assert_eq!(
            input.reason(),
            format!("the input is not valid UTF-8 (it stops being so at byte {at})")
        );
        assert_eq!(input.size(), bytes.len() as u64);
        // Outside a string too.
        let input = unreadable(read_hook(b"\xff{}"));
        assert_eq!(
            input.reason(),
            "the input is not valid UTF-8 (it stops being so at byte 0)"
        );
    }

    #[test]
    fn a_member_of_the_response_that_is_there_twice_makes_it_neither_an_object_nor_a_text() {
        let bytes = br#"{"hook_event_name":"PostToolUse","tool_name":"Bash","session_id":"s",
            "cwd":"/work","tool_response":{"stdout":"","stdout":"","stderr":""}}"#;
        assert_eq!(
            unreadable(read_hook(bytes)).reason(),
            "`tool_response` is neither an object nor a text"
        );
    }

    #[test]
    fn the_events_of_the_settings_are_named_in_the_order_they_are_listed() {
        assert_eq!(
            hook_settings("c", 1).events(),
            [
                "PreToolUse",
                "PostToolUse",
                "PostToolUseFailure",
                "UserPromptSubmit"
            ]
        );
    }

    #[test]
    fn a_member_that_is_read_twice_is_unreadable_even_for_an_event_that_is_not_taken() {
        let bytes = br#"{"hook_event_name":"SessionStart","hook_event_name":"Stop"}"#;
        assert!(
            unreadable(read_hook(bytes)).reason().starts_with(
                "a member that is read appears more than once (it is found at column "
            ),
        );
        let bytes = br#"{"hook_event_name":"PreToolUse","session_id":"a","session_id":"b"}"#;
        unreadable(read_hook(bytes));
    }

    #[test]
    fn a_prompt_submitted_with_its_prompt_id_twice_is_unreadable_in_its_session() {
        let bytes = br#"{"hook_event_name":"UserPromptSubmit","session_id":"s-1","prompt_id":"a","prompt_id":"b"}"#;
        let input = unreadable(read_hook(bytes));
        assert!(
            input.reason().starts_with(
                "a member that is read appears more than once (it is found at column "
            ),
            "{}",
            input.reason()
        );
        assert_eq!(input.session().map(SessionId::as_str), Some("s-1"));
    }

    #[test]
    fn a_prompt_id_that_is_there_twice_changes_nothing_on_an_input_that_is_not_a_prompt_submitted()
    {
        let mut edit = input("PreToolUse");
        edit["tool_name"] = json!("Edit");
        let cases = [
            // Before a call `prompt_id` is read: twice, it cannot be read, and is
            // kept as such; the input is read all the same.
            (
                input("PreToolUse"),
                before_bash(call(), CarriedPrompt::Unreadable),
            ),
            (
                input("PostToolUse"),
                after(None, AfterEnd::Succeeded(Vec::new())),
            ),
            (input("PostToolUseFailure"), after(None, AfterEnd::Failed)),
            (edit, HookRead::NotTaken),
            (input("SessionStart"), HookRead::NotTaken),
        ];
        for (value, expected) in cases {
            // The member is put in front, twice, which `Value` cannot hold.
            let text = value.to_string();
            let rest = text.strip_prefix('{').expect("an object");
            let twice = format!(r#"{{"prompt_id":"a","prompt_id":"b",{rest}"#);
            assert_eq!(read_hook(twice.as_bytes()), expected, "{value}");
        }
    }

    #[test]
    fn an_unreadable_input_is_kept_by_the_digest_and_the_size_of_its_bytes() {
        let bytes = b"{ not json";
        let input = unreadable(read_hook(bytes));
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let expected: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(input.digest().as_str(), expected);
        assert_eq!(input.size(), bytes.len() as u64);
    }

    #[test]
    fn a_member_that_is_needed_and_not_there_is_named() {
        let cases = [
            ("PreToolUse", "hook_event_name"),
            ("PreToolUse", "tool_name"),
            ("PreToolUse", "session_id"),
            ("PreToolUse", "cwd"),
            ("PostToolUse", "tool_response"),
            ("PostToolUseFailure", "session_id"),
        ];
        for (event, member) in cases {
            for absent in [None, Some(Value::Null)] {
                let mut value = input(event);
                let object = value.as_object_mut().expect("an object");
                match absent {
                    None => {
                        object.remove(member);
                    }
                    Some(null) => {
                        object.insert(member.to_owned(), null);
                    }
                }
                assert_eq!(
                    unreadable(read_value(&value)).reason(),
                    format!("`{member}` is missing"),
                    "{event} without {member}"
                );
            }
        }
    }

    #[test]
    fn the_output_of_a_response_that_is_an_object_needs_both_streams_as_texts() {
        for (member, other) in [("stdout", "stderr"), ("stderr", "stdout")] {
            let mut value = input("PostToolUse");
            value["tool_response"] = json!({ other: "" });
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`tool_response.{member}` is missing")
            );
            value["tool_response"] = json!({ other: "", member: 7 });
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`tool_response.{member}` is not a text")
            );
            value["tool_response"] = json!({ other: "", member: null });
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`tool_response.{member}` is missing")
            );
        }
        let mut value = input("PostToolUse");
        value["tool_response"] = json!({});
        assert_eq!(
            unreadable(read_value(&value)).reason(),
            "`tool_response.stdout` is missing"
        );
    }

    #[test]
    fn a_member_of_another_type_is_named_and_not_taken_for_one_that_is_not_there() {
        for member in ["hook_event_name", "tool_name", "session_id", "cwd"] {
            let mut value = input("PreToolUse");
            value[member] = json!(7);
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`{member}` is not a text")
            );
        }
        for member in ["tool_use_id", "agent_id"] {
            let mut value = input("PostToolUse");
            value[member] = json!(["x"]);
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`{member}` is not a text")
            );
        }
        let mut value = input("PostToolUse");
        value["tool_response"] = json!(12);
        assert_eq!(
            unreadable(read_value(&value)).reason(),
            "`tool_response` is neither an object nor a text"
        );
        value["tool_response"] = json!(["a", "b"]);
        assert_eq!(
            unreadable(read_value(&value)).reason(),
            "`tool_response` is neither an object nor a text"
        );
    }

    #[test]
    fn an_id_that_is_empty_or_has_a_control_character_is_unreadable_and_not_quoted() {
        for member in ["session_id", "tool_use_id"] {
            let mut value = input("PreToolUse");
            value[member] = json!("");
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`{member}` is not an id: an id cannot be empty")
            );
            value[member] = json!(format!("{MARKER}\n"));
            assert_eq!(
                unreadable(read_value(&value)).reason(),
                format!("`{member}` is not an id: an id cannot contain a control character")
            );
        }
        let mut value = input("PostToolUse");
        value["agent_id"] = json!(format!("{MARKER}\u{7}"));
        assert_eq!(
            unreadable(read_value(&value)).reason(),
            "`agent_id` is not an id: an id cannot contain a control character"
        );
    }

    #[test]
    fn a_working_directory_that_is_empty_is_unreadable() {
        let mut value = input("PreToolUse");
        value["cwd"] = json!("");
        assert_eq!(unreadable(read_value(&value)).reason(), "`cwd` is empty");
    }

    #[test]
    fn no_reason_holds_a_value_of_the_input() {
        let mut cases = Vec::new();
        for member in ["session_id", "tool_use_id", "agent_id"] {
            let mut value = input("PostToolUse");
            value[member] = json!(format!("{MARKER}\n"));
            cases.push(value);
        }
        let mut value = input("PostToolUse");
        value["tool_response"] = json!({ "stdout": MARKER, "stderr": [MARKER] });
        cases.push(value);
        let mut value = input("PostToolUse");
        value["tool_response"] = json!([MARKER]);
        cases.push(value);
        for value in cases {
            let reason = unreadable(read_value(&value)).reason().to_owned();
            assert!(!reason.contains(MARKER), "{reason}");
        }
        let text = format!("{{\"session_id\":\"{MARKER}\",");
        let reason = unreadable(read_hook(text.as_bytes())).reason().to_owned();
        assert!(!reason.contains(MARKER), "{reason}");
    }

    // ---- what is not read ----

    #[test]
    fn members_that_are_not_read_and_members_that_are_not_known_change_nothing() {
        let plain = {
            let mut value = input("PostToolUse");
            let object = value.as_object_mut().expect("an object");
            for member in [
                "transcript_path",
                "scratchpad_dir",
                "tool_input",
                "permission_mode",
                "duration_ms",
            ] {
                object.remove(member);
            }
            value["tool_response"] = json!({ "stdout": "[main cf014b1] s", "stderr": "" });
            read_value(&value)
        };
        let mut value = input("PostToolUse");
        value["tool_response"] = json!({
            "stdout": "[main cf014b1] s",
            "stderr": "",
            "interrupted": "not a flag",
            "isImage": 7,
            "bashEditDiff": { "x": [1, 2] },
            "a_member_of_a_later_version": null
        });
        value["transcript_path"] = json!(7);
        value["tool_input"] = json!([1, 2, 3]);
        value["error"] = json!({ "any": "thing" });
        value["is_interrupt"] = json!("yes");
        // On the events of a Bash call the id of the prompt is not read.
        value["prompt_id"] = json!(7);
        value["a_member_of_a_later_version"] = json!({ "x": 1 });
        assert_eq!(read_value(&value), plain);
        assert_eq!(
            plain,
            after(None, AfterEnd::Succeeded(vec![short("cf014b1")]))
        );
    }

    // ---- reading from a reader ----

    /// A reader of a text that holds `length` bytes of one JSON object.
    fn object_of(length: usize) -> Vec<u8> {
        let head = br#"{"hook_event_name":"SessionStart","pad":""#;
        let tail = br#""}"#;
        let mut bytes = head.to_vec();
        bytes.resize(length - tail.len(), b'a');
        bytes.extend_from_slice(tail);
        assert_eq!(bytes.len(), length);
        bytes
    }

    #[test]
    fn an_input_of_the_limit_is_read_and_one_byte_more_is_unreadable_with_its_whole_size() {
        let at_the_limit = object_of(MAX_HOOK_INPUT);
        assert_eq!(
            read_hook_from(&mut at_the_limit.as_slice()),
            HookRead::NotTaken
        );
        let over = object_of(MAX_HOOK_INPUT + 1);
        let input = unreadable(read_hook_from(&mut over.as_slice()));
        assert_eq!(input.size(), (MAX_HOOK_INPUT + 1) as u64);
        assert_eq!(input.reason(), "the hook input is larger than 16 MiB");
        let (digest, size) = super::super::shape::digest_and_size(&over);
        assert_eq!(input.digest(), &digest);
        assert_eq!(input.size(), size);
    }

    /// A reader that gives what it was given, then fails with `kind`.
    struct Failing {
        given: Vec<u8>,
        kind: ErrorKind,
        interrupted_once: bool,
    }

    impl Read for Failing {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if !self.interrupted_once {
                self.interrupted_once = true;
                return Err(ErrorKind::Interrupted.into());
            }
            if self.given.is_empty() {
                return Err(std::io::Error::new(self.kind, MARKER));
            }
            let length = self.given.len().min(buffer.len());
            buffer[..length].copy_from_slice(&self.given[..length]);
            self.given.drain(..length);
            Ok(length)
        }
    }

    #[test]
    fn an_input_that_fails_to_be_read_is_unreadable_with_what_was_read_and_the_kind_only() {
        let mut reader = Failing {
            given: b"{\"hook_event_name\":".to_vec(),
            kind: ErrorKind::BrokenPipe,
            interrupted_once: false,
        };
        let input = unreadable(read_hook_from(&mut reader));
        assert_eq!(
            input.reason(),
            "the hook input could not be read to its end (BrokenPipe)"
        );
        assert_eq!(input.size(), 19);
        assert!(!input.reason().contains(MARKER));
    }

    #[test]
    fn an_input_read_in_pieces_is_the_input_read_whole() {
        struct OneByte<'a>(&'a [u8]);
        impl Read for OneByte<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let Some((first, rest)) = self.0.split_first() else {
                    return Ok(0);
                };
                buffer[0] = *first;
                self.0 = rest;
                Ok(1)
            }
        }
        let bytes = input("PreToolUse").to_string().into_bytes();
        assert_eq!(read_hook_from(&mut OneByte(&bytes)), read_hook(&bytes));
        assert_eq!(read_hook_from(&mut OneByte(b"{")), read_hook(b"{"));
    }

    // ---- the settings ----

    #[test]
    fn the_settings_are_the_fragment_that_names_each_event_with_the_matcher_and_the_command() {
        let entry = json!([{
            "matcher": "Bash",
            "hooks": [{ "type": "command", "command": "tokenprobe hook", "timeout": 10 }]
        }]);
        // Before a call, every tool whose calls are tied.
        let before_entry = json!([{
            "matcher": "Bash|Agent|SendMessage|mcp__tokenprobe__work_start|\
                        mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop|\
                        mcp__tokenprobe__work_say",
            "hooks": [{ "type": "command", "command": "tokenprobe hook", "timeout": 10 }]
        }]);
        // The event of a prompt is of no tool: its entry has no matcher.
        let prompt_entry = json!([{
            "hooks": [{ "type": "command", "command": "tokenprobe hook", "timeout": 10 }]
        }]);
        let expected = json!({
            "hooks": {
                "PreToolUse": before_entry,
                "PostToolUse": entry,
                "PostToolUseFailure": entry,
                "UserPromptSubmit": prompt_entry
            }
        });
        let settings = hook_settings("tokenprobe hook", 10);
        assert_eq!(
            serde_json::to_value(&settings).expect("serializes"),
            expected
        );
    }

    #[test]
    fn the_events_of_the_settings_are_those_that_are_taken_in_the_same_order() {
        let text = serde_json::to_string(&hook_settings("c", 1)).expect("serializes");
        let mut from = 0;
        for event in HookEvent::ALL {
            let key = format!("\"{}\":", event.name());
            let at = text[from..]
                .find(&key)
                .unwrap_or_else(|| panic!("{key} is not found in order in {text}"));
            from += at + key.len();
            assert_eq!(text.matches(&key).count(), 1, "{text}");
        }
        assert_eq!(text.matches("\"matcher\":\"Bash\"").count(), 2);
        assert_eq!(
            text.matches(
                "\"matcher\":\"Bash|Agent|SendMessage|mcp__tokenprobe__work_start|\
                 mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop|\
                 mcp__tokenprobe__work_say\""
            )
            .count(),
            1
        );
    }
}
