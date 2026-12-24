//! The shapes of the files of a tool call tie, a transcript's tool use, a run
//! start and a call's instruction, and the mapping between them and the domain.
//!
//! The rules of the format and an example of each file are in the module doc of
//! [`super`]. They follow the conventions of [`super::work_dto`], and a dispute
//! of a key is a file of the same shape as the record of the key.
//!
//! ```text
//! write   ToolCallTie | TranscriptToolUse | RunStart | CallInstruction | WorkToolCall
//!            ──(total)──> DTO ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> the value
//!                  └─ not JSON, unknown version, unknown or missing member,
//!                     an id the domain refuses
//!                          ─> StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - No member is optional. What may be absent is a form of its own
//!   (`"not_carried"`, `"unreadable"`), and the one `null` is the prompt id of a
//!   later instruction of the main run whose line carried none
//!   (`{"main_run":null}`).
//! - A value is built with the constructors of the domain and nothing else.
//! - No file holds a time, a path, a text of a prompt or anything of a tool's
//!   input: ids and words only.

use serde::{Deserialize, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::ids::{AgentId, PromptId, RequestId, SessionId, ToolCallId};
use crate::domain::instruction::{Answers, CallInstruction, WalkEnd};
use crate::domain::link::sighting::CallKey;
use crate::domain::observation::{Parent, SeenPlace};
use crate::domain::tie::{
    Addressee, CallWorktree, CarriedPrompt, MarkTool, NoWorktree, RunStart, StartedBy, TiedCall,
    ToolCallTie, ToolUseRun, TranscriptToolUse, UsedTool, WorkToolCall,
};
use crate::domain::work::WorktreeRef;

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id, unreadable,
};

// ---- shared forms -------------------------------------------------------------

/// A run, or the run a tool call was made in, tagged as a run is in a fact file.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum PlaceDto {
    /// The main run.
    Main {},
    /// This agent's run.
    Agent {
        /// The agent id.
        id: String,
    },
}

/// What a record said of a prompt.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PromptDto {
    /// This prompt id.
    Carried(String),
    /// None.
    NotCarried,
    /// One that is not an id.
    Unreadable,
}

/// A tool, with what the record says of the worktree of a marking tool's call:
/// a [`WorktreeDto`] in a tie, a [`NoWorktreeDto`] in a transcript's tool use.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum ToolDto<W> {
    /// The tool that runs a shell command.
    Bash,
    /// The tool that starts a subagent.
    SubagentStart,
    /// The tool that sends a message to a running agent.
    SubagentMessage {
        /// The addressee.
        to: AddresseeDto,
    },
    /// One of tokenprobe's tools that mark work (ADR-112).
    WorkMark {
        /// Which one.
        tool: MarkToolDto,
        /// The worktree of the call's directory.
        worktree: W,
    },
    /// A tool of an earlier build that stated work done or dropped: read, and
    /// written no more.
    WorkSay,
}

/// Which of tokenprobe's marking tools.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum MarkToolDto {
    /// `work_start`.
    Start,
    /// `work_continue`.
    Continue,
    /// `work_stop`.
    Stop,
}

/// The worktree a tie of a call of a marking tool names.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WorktreeDto {
    /// This worktree, as the 64 characters a stamp names it by.
    In(String),
    /// The directory is in no worktree.
    NotInWorktree,
    /// No directory, or git could not be asked.
    Unreadable,
}

/// The worktree a transcript's tool use of a marking tool names: none.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum NoWorktreeDto {
    /// The record names none.
    NotCarried,
}

/// The addressee of a message.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AddresseeDto {
    /// This agent id.
    Agent(String),
    /// None.
    NotCarried,
    /// One that is not an id.
    Unreadable,
}

/// The instruction a call or a line answers.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AnswersDto {
    /// The run's opening instruction.
    Opening,
    /// More than one line of the shape of an opening instruction.
    OpeningNotUnique,
    /// A later instruction of the main run, with the prompt id its line carried,
    /// or `null` when it carried none.
    MainRun(Option<String>),
    /// A message from the run of this agent id.
    OtherRun(String),
    /// A response copied from the run that started this one.
    Copied,
    /// The links ended before an instruction.
    NotReached(WalkEndDto),
}

/// Where the links ended.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum WalkEndDto {
    CompactSummary,
    UnknownOrigin,
    NoParent,
    ParentNotInFile,
}

fn seen_place_to_dto(place: &SeenPlace) -> PlaceDto {
    match place {
        SeenPlace::Main => PlaceDto::Main {},
        SeenPlace::Agent(agent) => PlaceDto::Agent {
            id: agent.as_str().to_owned(),
        },
    }
}

fn seen_place_from_dto(dto: PlaceDto, what: &str) -> Result<SeenPlace, String> {
    Ok(match dto {
        PlaceDto::Main {} => SeenPlace::Main,
        PlaceDto::Agent { id } => SeenPlace::Agent(text_id::<AgentId>(&id, what)?),
    })
}

fn parent_to_dto(parent: &Parent) -> PlaceDto {
    match parent {
        Parent::Main => PlaceDto::Main {},
        Parent::Agent(agent) => PlaceDto::Agent {
            id: agent.as_str().to_owned(),
        },
    }
}

fn parent_from_dto(dto: PlaceDto) -> Result<Parent, String> {
    Ok(match dto {
        PlaceDto::Main {} => Parent::Main,
        PlaceDto::Agent { id } => Parent::Agent(text_id::<AgentId>(&id, "the parent agent id")?),
    })
}

fn prompt_to_dto(prompt: &CarriedPrompt) -> PromptDto {
    match prompt {
        CarriedPrompt::Carried(id) => PromptDto::Carried(id.as_str().to_owned()),
        CarriedPrompt::NotCarried => PromptDto::NotCarried,
        CarriedPrompt::Unreadable => PromptDto::Unreadable,
    }
}

fn prompt_from_dto(dto: PromptDto) -> Result<CarriedPrompt, String> {
    Ok(match dto {
        PromptDto::Carried(id) => {
            CarriedPrompt::Carried(text_id::<PromptId>(&id, "the prompt id")?)
        }
        PromptDto::NotCarried => CarriedPrompt::NotCarried,
        PromptDto::Unreadable => CarriedPrompt::Unreadable,
    })
}

fn tool_to_dto<W, D>(tool: &TiedCall<W>, worktree_to_dto: impl FnOnce(&W) -> D) -> ToolDto<D> {
    match tool {
        TiedCall::Bash => ToolDto::Bash,
        TiedCall::SubagentStart => ToolDto::SubagentStart,
        TiedCall::SubagentMessage { to } => ToolDto::SubagentMessage {
            to: match to {
                Addressee::Agent(agent) => AddresseeDto::Agent(agent.as_str().to_owned()),
                Addressee::NotCarried => AddresseeDto::NotCarried,
                Addressee::Unreadable => AddresseeDto::Unreadable,
            },
        },
        TiedCall::WorkMark { tool, worktree } => ToolDto::WorkMark {
            tool: match tool {
                MarkTool::Start => MarkToolDto::Start,
                MarkTool::Continue => MarkToolDto::Continue,
                MarkTool::Stop => MarkToolDto::Stop,
            },
            worktree: worktree_to_dto(worktree),
        },
        TiedCall::WorkSay => ToolDto::WorkSay,
    }
}

fn tool_from_dto<W, D>(
    dto: ToolDto<D>,
    worktree_from_dto: impl FnOnce(D) -> Result<W, String>,
) -> Result<TiedCall<W>, String> {
    Ok(match dto {
        ToolDto::Bash => TiedCall::Bash,
        ToolDto::SubagentStart => TiedCall::SubagentStart,
        ToolDto::SubagentMessage { to } => TiedCall::SubagentMessage {
            to: match to {
                AddresseeDto::Agent(id) => {
                    Addressee::Agent(text_id::<AgentId>(&id, "the addressee")?)
                }
                AddresseeDto::NotCarried => Addressee::NotCarried,
                AddresseeDto::Unreadable => Addressee::Unreadable,
            },
        },
        ToolDto::WorkMark { tool, worktree } => TiedCall::WorkMark {
            tool: match tool {
                MarkToolDto::Start => MarkTool::Start,
                MarkToolDto::Continue => MarkTool::Continue,
                MarkToolDto::Stop => MarkTool::Stop,
            },
            worktree: worktree_from_dto(worktree)?,
        },
        ToolDto::WorkSay => TiedCall::WorkSay,
    })
}

fn tie_tool_to_dto(tool: &TiedCall) -> ToolDto<WorktreeDto> {
    tool_to_dto(tool, |worktree| match worktree {
        CallWorktree::In(worktree) => WorktreeDto::In(worktree.to_hex()),
        CallWorktree::NotInWorktree => WorktreeDto::NotInWorktree,
        CallWorktree::Unreadable => WorktreeDto::Unreadable,
    })
}

fn tie_tool_from_dto(dto: ToolDto<WorktreeDto>) -> Result<TiedCall, String> {
    tool_from_dto(dto, |worktree| {
        Ok(match worktree {
            WorktreeDto::In(text) => CallWorktree::In(
                WorktreeRef::from_hex(&text)
                    .map_err(|error| format!("the worktree of the call: {error}"))?,
            ),
            WorktreeDto::NotInWorktree => CallWorktree::NotInWorktree,
            WorktreeDto::Unreadable => CallWorktree::Unreadable,
        })
    })
}

fn used_tool_to_dto(tool: &UsedTool) -> ToolDto<NoWorktreeDto> {
    tool_to_dto(tool, |NoWorktree| NoWorktreeDto::NotCarried)
}

fn used_tool_from_dto(dto: ToolDto<NoWorktreeDto>) -> Result<UsedTool, String> {
    tool_from_dto(dto, |NoWorktreeDto::NotCarried| Ok(NoWorktree))
}

fn walk_end_to_dto(end: WalkEnd) -> WalkEndDto {
    match end {
        WalkEnd::CompactSummary => WalkEndDto::CompactSummary,
        WalkEnd::UnknownOrigin => WalkEndDto::UnknownOrigin,
        WalkEnd::NoParent => WalkEndDto::NoParent,
        WalkEnd::ParentNotInFile => WalkEndDto::ParentNotInFile,
    }
}

fn walk_end_from_dto(end: WalkEndDto) -> WalkEnd {
    match end {
        WalkEndDto::CompactSummary => WalkEnd::CompactSummary,
        WalkEndDto::UnknownOrigin => WalkEnd::UnknownOrigin,
        WalkEndDto::NoParent => WalkEnd::NoParent,
        WalkEndDto::ParentNotInFile => WalkEnd::ParentNotInFile,
    }
}

fn answers_to_dto(answers: &Answers) -> AnswersDto {
    match answers {
        Answers::Opening => AnswersDto::Opening,
        Answers::OpeningNotUnique => AnswersDto::OpeningNotUnique,
        Answers::MainRun(prompt) => {
            AnswersDto::MainRun(prompt.as_ref().map(|id| id.as_str().to_owned()))
        }
        Answers::OtherRun(agent) => AnswersDto::OtherRun(agent.as_str().to_owned()),
        Answers::Copied => AnswersDto::Copied,
        Answers::NotReached(end) => AnswersDto::NotReached(walk_end_to_dto(*end)),
    }
}

fn answers_from_dto(dto: AnswersDto) -> Result<Answers, String> {
    Ok(match dto {
        AnswersDto::Opening => Answers::Opening,
        AnswersDto::OpeningNotUnique => Answers::OpeningNotUnique,
        AnswersDto::MainRun(None) => Answers::MainRun(None),
        AnswersDto::MainRun(Some(id)) => Answers::MainRun(Some(text_id::<PromptId>(
            &id,
            "the prompt id of the instruction",
        )?)),
        AnswersDto::OtherRun(id) => {
            Answers::OtherRun(text_id::<AgentId>(&id, "the run that sent the message")?)
        }
        AnswersDto::Copied => Answers::Copied,
        AnswersDto::NotReached(end) => Answers::NotReached(walk_end_from_dto(end)),
    })
}

fn call_key_from_dto(session_id: &str, tool_use_id: &str) -> Result<CallKey, String> {
    Ok(CallKey::new(
        text_id::<SessionId>(session_id, "the session id")?,
        text_id::<ToolCallId>(tool_use_id, "the tool call id")?,
    ))
}

// ---- tool call ties -----------------------------------------------------------

/// The file of one tie of a tool call.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TieFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept the tie, with its version (ADR-38).
    adapter: AdapterDto,
    /// The session.
    session_id: String,
    /// The id of the tool call.
    tool_use_id: String,
    /// The run the call was made in, as far as the agent id tells it.
    run: PlaceDto,
    /// The tool.
    tool: ToolDto<WorktreeDto>,
    /// What the input said of the prompt.
    prompt: PromptDto,
}

/// The bytes of the file that holds `tie`, kept by `adapter`.
pub(super) fn encode_tie(tie: &ToolCallTie, adapter: &AdapterId) -> Result<Vec<u8>, StoreError> {
    let dto = TieFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        session_id: tie.key().session().as_str().to_owned(),
        tool_use_id: tie.key().call().as_str().to_owned(),
        run: seen_place_to_dto(tie.run()),
        tool: tie_tool_to_dto(tie.tool()),
        prompt: prompt_to_dto(tie.prompt()),
    };
    serialize(&dto, "serializing a tool call tie file")
}

/// The tie held by the file `bytes`, read from `location`, every member checked.
pub(super) fn decode_tie(bytes: &[u8], location: &str) -> Result<ToolCallTie, StoreError> {
    let dto: TieFileDto = parse(bytes, location)?;
    tie_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn tie_from_dto(dto: TieFileDto) -> Result<ToolCallTie, String> {
    adapter_from_dto(dto.adapter)?;
    Ok(ToolCallTie::new(
        call_key_from_dto(&dto.session_id, &dto.tool_use_id)?,
        seen_place_from_dto(dto.run, "the agent id of the run")?,
        tie_tool_from_dto(dto.tool)?,
        prompt_from_dto(dto.prompt)?,
    ))
}

// ---- work tool calls (ADR-112) --------------------------------------------------

/// The file of one work tool call: the session a call of tokenprobe's tools was
/// made in, named by the id of the call alone.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkToolCallFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept it, with its version (ADR-38).
    adapter: AdapterDto,
    /// The id of the tool call.
    call: String,
    /// The session the call was made in.
    session: String,
}

/// The bytes of the file that holds `call`, kept by `adapter`.
pub(super) fn encode_work_tool_call(
    call: &WorkToolCall,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = WorkToolCallFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        call: call.call().as_str().to_owned(),
        session: call.session().as_str().to_owned(),
    };
    serialize(&dto, "serializing a work tool call file")
}

/// The work tool call held by the file `bytes`, read from `location`, every
/// member checked. That it is under the name of its call is checked by the
/// store, which names it.
pub(super) fn decode_work_tool_call(
    bytes: &[u8],
    location: &str,
) -> Result<WorkToolCall, StoreError> {
    let dto: WorkToolCallFileDto = parse(bytes, location)?;
    work_tool_call_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn work_tool_call_from_dto(dto: WorkToolCallFileDto) -> Result<WorkToolCall, String> {
    adapter_from_dto(dto.adapter)?;
    Ok(WorkToolCall::new(
        text_id::<ToolCallId>(&dto.call, "the tool call id")?,
        text_id::<SessionId>(&dto.session, "the session id")?,
    ))
}

// ---- transcript tool uses -----------------------------------------------------

/// The file of one tool use a transcript wrote.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolUseFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept it, with its version (ADR-38).
    adapter: AdapterDto,
    /// The session.
    session_id: String,
    /// The id of the tool call.
    tool_use_id: String,
    /// The tool.
    tool: ToolDto<NoWorktreeDto>,
    /// The run of the file and what the line says in it.
    run: UseRunDto,
}

/// The run of the file of a tool use.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum UseRunDto {
    /// The main run's file, and the prompt of the line.
    Main {
        /// The prompt.
        prompt: PromptDto,
    },
    /// A subagent's file, and the instruction the line answers.
    Agent {
        /// The agent id.
        id: String,
        /// The instruction.
        answers: AnswersDto,
    },
}

/// The bytes of the file that holds `used`, kept by `adapter`.
pub(super) fn encode_tool_use(
    used: &TranscriptToolUse,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = ToolUseFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        session_id: used.key().session().as_str().to_owned(),
        tool_use_id: used.key().call().as_str().to_owned(),
        tool: used_tool_to_dto(used.tool()),
        run: match used.run() {
            ToolUseRun::Main { prompt } => UseRunDto::Main {
                prompt: prompt_to_dto(prompt),
            },
            ToolUseRun::Agent { agent, answers } => UseRunDto::Agent {
                id: agent.as_str().to_owned(),
                answers: answers_to_dto(answers),
            },
        },
    };
    serialize(&dto, "serializing a transcript tool use file")
}

/// The tool use held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_tool_use(
    bytes: &[u8],
    location: &str,
) -> Result<TranscriptToolUse, StoreError> {
    let dto: ToolUseFileDto = parse(bytes, location)?;
    tool_use_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn tool_use_from_dto(dto: ToolUseFileDto) -> Result<TranscriptToolUse, String> {
    adapter_from_dto(dto.adapter)?;
    let run = match dto.run {
        UseRunDto::Main { prompt } => ToolUseRun::Main {
            prompt: prompt_from_dto(prompt)?,
        },
        UseRunDto::Agent { id, answers } => ToolUseRun::Agent {
            agent: text_id::<AgentId>(&id, "the agent id of the run")?,
            answers: answers_from_dto(answers)?,
        },
    };
    Ok(TranscriptToolUse::new(
        call_key_from_dto(&dto.session_id, &dto.tool_use_id)?,
        used_tool_from_dto(dto.tool)?,
        run,
    ))
}

// ---- run starts ---------------------------------------------------------------

/// The file of one start of a subagent's run.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunStartFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept it, with its version (ADR-38).
    adapter: AdapterDto,
    /// The session.
    session_id: String,
    /// The agent whose run was started.
    agent_id: String,
    /// What started it.
    started_by: StartedByDto,
}

/// What started a run.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum StartedByDto {
    /// This tool call, made in this run.
    ToolCall {
        /// The id of the tool call.
        id: String,
        /// The run it was made in.
        parent: PlaceDto,
    },
    /// The metadata named none.
    NotCarried,
}

/// The bytes of the file that holds `start`, kept by `adapter`.
pub(super) fn encode_run_start(
    start: &RunStart,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = RunStartFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        session_id: start.session().as_str().to_owned(),
        agent_id: start.agent().as_str().to_owned(),
        started_by: match start.by() {
            StartedBy::ToolCall { tool_call, parent } => StartedByDto::ToolCall {
                id: tool_call.as_str().to_owned(),
                parent: parent_to_dto(parent),
            },
            StartedBy::NotCarried => StartedByDto::NotCarried,
        },
    };
    serialize(&dto, "serializing a run start file")
}

/// The start held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_run_start(bytes: &[u8], location: &str) -> Result<RunStart, StoreError> {
    let dto: RunStartFileDto = parse(bytes, location)?;
    run_start_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn run_start_from_dto(dto: RunStartFileDto) -> Result<RunStart, String> {
    adapter_from_dto(dto.adapter)?;
    let by = match dto.started_by {
        StartedByDto::ToolCall { id, parent } => StartedBy::ToolCall {
            tool_call: text_id::<ToolCallId>(&id, "the tool call that started the run")?,
            parent: parent_from_dto(parent)?,
        },
        StartedByDto::NotCarried => StartedBy::NotCarried,
    };
    Ok(RunStart::new(
        text_id::<SessionId>(&dto.session_id, "the session id")?,
        text_id::<AgentId>(&dto.agent_id, "the agent id")?,
        by,
    ))
}

// ---- call instructions --------------------------------------------------------

/// The file of the instruction one call answers.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstructionFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept it, with its version (ADR-38).
    adapter: AdapterDto,
    /// The session.
    session_id: String,
    /// The agent of the run.
    agent_id: String,
    /// The request id of the call.
    request_id: String,
    /// What the call answers.
    answers: AnswersDto,
}

/// The bytes of the file that holds `given`, kept by `adapter`.
pub(super) fn encode_instruction(
    given: &CallInstruction,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = InstructionFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        session_id: given.session().as_str().to_owned(),
        agent_id: given.agent().as_str().to_owned(),
        request_id: given.request().as_str().to_owned(),
        answers: answers_to_dto(given.answers()),
    };
    serialize(&dto, "serializing a call instruction file")
}

/// The instruction held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_instruction(
    bytes: &[u8],
    location: &str,
) -> Result<CallInstruction, StoreError> {
    let dto: InstructionFileDto = parse(bytes, location)?;
    instruction_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn instruction_from_dto(dto: InstructionFileDto) -> Result<CallInstruction, String> {
    adapter_from_dto(dto.adapter)?;
    Ok(CallInstruction::new(
        text_id::<SessionId>(&dto.session_id, "the session id")?,
        text_id::<AgentId>(&dto.agent_id, "the agent id")?,
        text_id::<RequestId>(&dto.request_id, "the request id")?,
        answers_from_dto(dto.answers)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter() -> AdapterId {
        AdapterId::new("claude-code-transcript", "1.0.0").expect("a valid adapter")
    }

    fn hook() -> AdapterId {
        AdapterId::new("claude-code-hook", "1.0.0").expect("a valid adapter")
    }

    fn session() -> SessionId {
        SessionId::try_from("sess_01").expect("valid")
    }

    fn agent(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid")
    }

    fn prompt(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid")
    }

    fn key() -> CallKey {
        CallKey::new(session(), ToolCallId::try_from("toolu_01").expect("valid"))
    }

    fn text_of(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).expect("text")
    }

    fn every_answer() -> Vec<Answers> {
        vec![
            Answers::Opening,
            Answers::OpeningNotUnique,
            Answers::MainRun(Some(prompt("prompt_02"))),
            Answers::MainRun(None),
            Answers::OtherRun(agent("agent_02")),
            Answers::Copied,
            Answers::NotReached(WalkEnd::CompactSummary),
            Answers::NotReached(WalkEnd::UnknownOrigin),
            Answers::NotReached(WalkEnd::NoParent),
            Answers::NotReached(WalkEnd::ParentNotInFile),
        ]
    }

    #[test]
    fn a_tie_is_written_as_the_golden_file_and_read_back() {
        let tie = ToolCallTie::new(
            key(),
            SeenPlace::Main,
            TiedCall::SubagentMessage {
                to: Addressee::Agent(agent("agent_01")),
            },
            CarriedPrompt::Carried(prompt("prompt_01")),
        );
        let bytes = encode_tie(&tie, &hook()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/tool-call-tie-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_tie(&bytes, "here").expect("read"), tie);

        let tools = [
            TiedCall::Bash,
            TiedCall::SubagentStart,
            TiedCall::SubagentMessage {
                to: Addressee::NotCarried,
            },
            TiedCall::SubagentMessage {
                to: Addressee::Unreadable,
            },
            TiedCall::WorkMark {
                tool: MarkTool::Start,
                worktree: CallWorktree::In(WorktreeRef::from_sha256(&[7; 32])),
            },
            TiedCall::WorkMark {
                tool: MarkTool::Continue,
                worktree: CallWorktree::NotInWorktree,
            },
            TiedCall::WorkMark {
                tool: MarkTool::Stop,
                worktree: CallWorktree::Unreadable,
            },
            TiedCall::WorkSay,
        ];
        let prompts = [
            CarriedPrompt::NotCarried,
            CarriedPrompt::Unreadable,
            CarriedPrompt::Carried(prompt("prompt_01")),
        ];
        for tool in tools {
            for carried in prompts.clone() {
                let tie = ToolCallTie::new(
                    key(),
                    SeenPlace::Agent(agent("agent_09")),
                    tool.clone(),
                    carried,
                );
                let bytes = encode_tie(&tie, &hook()).expect("encoded");
                assert_eq!(decode_tie(&bytes, "here").expect("read"), tie);
            }
        }
    }

    #[test]
    fn the_tools_of_tokenprobe_are_written_in_their_words() {
        let words: Vec<String> = [
            TiedCall::WorkMark {
                tool: MarkTool::Start,
                worktree: CallWorktree::In(WorktreeRef::from_sha256(&[0xab; 32])),
            },
            TiedCall::WorkMark {
                tool: MarkTool::Continue,
                worktree: CallWorktree::NotInWorktree,
            },
            TiedCall::WorkMark {
                tool: MarkTool::Stop,
                worktree: CallWorktree::Unreadable,
            },
            TiedCall::WorkSay,
        ]
        .into_iter()
        .map(|tool| {
            let tie = ToolCallTie::new(key(), SeenPlace::Main, tool, CarriedPrompt::NotCarried);
            let text = text_of(encode_tie(&tie, &hook()).expect("encoded"));
            let at = text.find(r#""tool":"#).expect("the member") + r#""tool":"#.len();
            let end = text.find(r#","prompt":"#).expect("the next member");
            text[at..end].to_owned()
        })
        .collect();
        assert_eq!(
            words,
            [
                format!(
                    r#"{{"work_mark":{{"tool":"start","worktree":{{"in":"{}"}}}}}}"#,
                    "ab".repeat(32)
                ),
                r#"{"work_mark":{"tool":"continue","worktree":"not_in_worktree"}}"#.to_owned(),
                r#"{"work_mark":{"tool":"stop","worktree":"unreadable"}}"#.to_owned(),
                r#""work_say""#.to_owned(),
            ]
        );
    }

    #[test]
    fn a_tie_names_a_worktree_and_a_tool_use_names_none() {
        // A tie whose worktree is the tool use's word is refused.
        let tie = ToolCallTie::new(
            key(),
            SeenPlace::Main,
            TiedCall::WorkMark {
                tool: MarkTool::Stop,
                worktree: CallWorktree::NotInWorktree,
            },
            CarriedPrompt::NotCarried,
        );
        let good = text_of(encode_tie(&tie, &hook()).expect("encoded"));
        let bad = good.replace(r#""not_in_worktree""#, r#""not_carried""#);
        assert_ne!(bad, good);
        assert!(matches!(
            decode_tie(bad.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));

        // A tool use of a marking tool keeps the tool, and names no worktree.
        let used = TranscriptToolUse::new(
            key(),
            TiedCall::WorkMark {
                tool: MarkTool::Continue,
                worktree: NoWorktree,
            },
            ToolUseRun::Main {
                prompt: CarriedPrompt::NotCarried,
            },
        );
        let bytes = encode_tool_use(&used, &adapter()).expect("encoded");
        let good = text_of(bytes.clone());
        assert!(
            good.contains(r#""tool":{"work_mark":{"tool":"continue","worktree":"not_carried"}}"#),
            "{good}"
        );
        assert_eq!(decode_tool_use(&bytes, "here").expect("read"), used);
        let bad = good.replace(r#""not_carried""#, r#""not_in_worktree""#);
        assert_ne!(bad, good);
        assert!(matches!(
            decode_tool_use(bad.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_work_tool_call_is_written_and_read_back_and_a_bad_one_refused() {
        let call = WorkToolCall::new(ToolCallId::try_from("toolu_01").expect("valid"), session());
        let bytes = encode_work_tool_call(&call, &hook()).expect("encoded");
        let good = text_of(bytes.clone());
        assert_eq!(
            good,
            r#"{"v":1,"adapter":{"name":"claude-code-hook","version":"1.0.0"},"call":"toolu_01","session":"sess_01"}"#
        );
        assert_eq!(decode_work_tool_call(&bytes, "here").expect("read"), call);
        let cases = [
            ("no session", good.replace(r#","session":"sess_01""#, "")),
            ("an empty call id", good.replace("toolu_01", "")),
            (
                "an extra member",
                good.replace(r#""session":"sess_01""#, r#""session":"sess_01","cwd":"x""#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_work_tool_call(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn a_worktree_that_is_not_64_hex_characters_is_refused() {
        let tie = ToolCallTie::new(
            key(),
            SeenPlace::Main,
            TiedCall::WorkMark {
                tool: MarkTool::Start,
                worktree: CallWorktree::In(WorktreeRef::from_sha256(&[0xab; 32])),
            },
            CarriedPrompt::NotCarried,
        );
        let good = text_of(encode_tie(&tie, &hook()).expect("encoded"));
        let bad = good.replace(&"ab".repeat(32), "abc");
        assert_ne!(bad, good);
        assert!(matches!(
            decode_tie(bad.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_tool_use_is_written_as_the_golden_files_and_read_back() {
        let in_main = TranscriptToolUse::new(
            key(),
            TiedCall::SubagentStart,
            ToolUseRun::Main {
                prompt: CarriedPrompt::Carried(prompt("prompt_01")),
            },
        );
        let bytes = encode_tool_use(&in_main, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/transcript-tool-use-main-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_tool_use(&bytes, "here").expect("read"), in_main);

        let in_agent = TranscriptToolUse::new(
            key(),
            TiedCall::SubagentStart,
            ToolUseRun::Agent {
                agent: agent("agent_01"),
                answers: Answers::MainRun(Some(prompt("prompt_02"))),
            },
        );
        let bytes = encode_tool_use(&in_agent, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/transcript-tool-use-agent-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_tool_use(&bytes, "here").expect("read"), in_agent);

        for answers in every_answer() {
            let used = TranscriptToolUse::new(
                key(),
                TiedCall::Bash,
                ToolUseRun::Agent {
                    agent: agent("agent_01"),
                    answers,
                },
            );
            let bytes = encode_tool_use(&used, &adapter()).expect("encoded");
            assert_eq!(decode_tool_use(&bytes, "here").expect("read"), used);
        }
        let none = TranscriptToolUse::new(
            key(),
            TiedCall::Bash,
            ToolUseRun::Main {
                prompt: CarriedPrompt::NotCarried,
            },
        );
        let bytes = encode_tool_use(&none, &adapter()).expect("encoded");
        assert_eq!(decode_tool_use(&bytes, "here").expect("read"), none);
    }

    #[test]
    fn a_run_start_is_written_as_the_golden_file_and_read_back() {
        let start = RunStart::new(
            session(),
            agent("agent_02"),
            StartedBy::ToolCall {
                tool_call: ToolCallId::try_from("toolu_01").expect("valid"),
                parent: Parent::Agent(agent("agent_01")),
            },
        );
        let bytes = encode_run_start(&start, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/run-start-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_run_start(&bytes, "here").expect("read"), start);

        for by in [
            StartedBy::NotCarried,
            StartedBy::ToolCall {
                tool_call: ToolCallId::try_from("toolu_01").expect("valid"),
                parent: Parent::Main,
            },
        ] {
            let start = RunStart::new(session(), agent("agent_02"), by);
            let bytes = encode_run_start(&start, &adapter()).expect("encoded");
            assert_eq!(decode_run_start(&bytes, "here").expect("read"), start);
        }
    }

    #[test]
    fn an_instruction_is_written_as_the_golden_file_and_read_back() {
        let request = RequestId::try_from("req_01").expect("valid");
        let given = CallInstruction::new(
            session(),
            agent("agent_01"),
            request.clone(),
            Answers::MainRun(None),
        );
        let bytes = encode_instruction(&given, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/call-instruction-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_instruction(&bytes, "here").expect("read"), given);

        let words: Vec<String> = every_answer()
            .into_iter()
            .map(|answers| {
                let given =
                    CallInstruction::new(session(), agent("agent_01"), request.clone(), answers);
                let bytes = encode_instruction(&given, &adapter()).expect("encoded");
                assert_eq!(decode_instruction(&bytes, "here").expect("read"), given);
                let text = text_of(bytes);
                let at = text.find(r#""answers":"#).expect("the member") + r#""answers":"#.len();
                text[at..text.len() - 1].to_owned()
            })
            .collect();
        assert_eq!(
            words,
            [
                r#""opening""#,
                r#""opening_not_unique""#,
                r#"{"main_run":"prompt_02"}"#,
                r#"{"main_run":null}"#,
                r#"{"other_run":"agent_02"}"#,
                r#""copied""#,
                r#"{"not_reached":"compact_summary"}"#,
                r#"{"not_reached":"unknown_origin"}"#,
                r#"{"not_reached":"no_parent"}"#,
                r#"{"not_reached":"parent_not_in_file"}"#,
            ]
        );
    }

    #[test]
    fn a_member_that_is_missing_or_not_listed_or_not_valid_is_refused() {
        let tie = ToolCallTie::new(
            key(),
            SeenPlace::Main,
            TiedCall::Bash,
            CarriedPrompt::Carried(prompt("prompt_01")),
        );
        let good = text_of(encode_tie(&tie, &hook()).expect("encoded"));
        let cases = [
            (
                "no prompt",
                good.replace(r#","prompt":{"carried":"prompt_01"}"#, ""),
            ),
            (
                "an empty prompt id",
                good.replace(r#"{"carried":"prompt_01"}"#, r#"{"carried":""}"#),
            ),
            ("a tool not listed", good.replace(r#""bash""#, r#""read""#)),
            (
                "an extra member",
                good.replace(r#""tool":"bash""#, r#""tool":"bash","input":"ls""#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
            ("an empty tool call id", good.replace("toolu_01", "")),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_tie(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }

        let given = CallInstruction::new(
            session(),
            agent("agent_01"),
            RequestId::try_from("req_01").expect("valid"),
            Answers::OtherRun(agent("agent_02")),
        );
        let good = text_of(encode_instruction(&given, &adapter()).expect("encoded"));
        let cases = [
            (
                "an empty sender",
                good.replace(r#"{"other_run":"agent_02"}"#, r#"{"other_run":""}"#),
            ),
            (
                "a walk end not listed",
                good.replace(
                    r#"{"other_run":"agent_02"}"#,
                    r#"{"not_reached":"too_far"}"#,
                ),
            ),
            (
                "no request id",
                good.replace(r#","request_id":"req_01""#, ""),
            ),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_instruction(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }

        let start = RunStart::new(session(), agent("agent_02"), StartedBy::NotCarried);
        let good = text_of(encode_run_start(&start, &adapter()).expect("encoded"));
        let bad = good.replace(
            r#""not_carried""#,
            r#"{"tool_call":{"id":"","parent":{"kind":"main"}}}"#,
        );
        assert_ne!(bad, good);
        assert!(matches!(
            decode_run_start(bad.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));

        let used = TranscriptToolUse::new(
            key(),
            TiedCall::Bash,
            ToolUseRun::Main {
                prompt: CarriedPrompt::NotCarried,
            },
        );
        let good = text_of(encode_tool_use(&used, &adapter()).expect("encoded"));
        let bad = good.replace(r#""kind":"main""#, r#""kind":"side""#);
        assert_ne!(bad, good);
        assert!(matches!(
            decode_tool_use(bad.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));
    }
}
