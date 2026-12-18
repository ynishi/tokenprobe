//! The shapes of the files of a work mark and of a prompt stamp, and the mapping
//! between them and the domain.
//!
//! The rules of the format and an example of each file are in the module doc of
//! [`super`]. They follow the conventions of [`super::label_dto`].
//!
//! ```text
//! write   WorkMark | PromptStamp ──(total)──> DTO ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> the value
//!                  └─ not JSON, unknown version, unknown or missing member,
//!                     an id or a key the domain refuses, a stamp of work with
//!                     no source, a disagreement of fewer than two
//!                          ─> StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - No member is optional and none is written as `null`: what may be absent is
//!   a form of its own (`"first"`, `"no_label"`, `"no_session"`, `"no_work"`).
//!   The one exception is a mark's `tool_call` (ADR-112): only a tool's mark
//!   writes it, and a file without it is a command's, as every file before it
//!   was. A command's mark is written without it, byte for byte as before.
//! - A value is built with the constructors of the domain and nothing else.
//! - A mark's time is a member of its own: it is data, and is neither the name
//!   of the file nor compared. A stamp holds no time.
//! - Neither file holds a path, a text of a prompt or anything of what was done:
//!   a worktree is the digest that names it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::ids::{AgentId, PromptId, SessionId, ToolCallId};
use crate::domain::link::sighting::CallKey;
use crate::domain::observation::SeenPlace;
use crate::domain::prompt::PromptRef;
use crate::domain::time::Timestamp;
use crate::domain::work::{
    Disagreement, MadeBy, PromptStamp, StampSource, Stamped, Undecided, WorkId, WorkLabel,
    WorkMark, WorkMarkKey, WorkSays, WorkScope, WorktreeRef,
};

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id, unreadable,
};

// ---- work marks ---------------------------------------------------------------

/// The file of one work mark.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkFileDto {
    /// The version of the format.
    v: u64,
    /// The command that made the mark, with its version (ADR-38).
    adapter: AdapterDto,
    /// When the mark was made, in nanoseconds since the Unix epoch.
    made_at: i64,
    /// The session the command ran in, when the agent's environment named one;
    /// for a tool, the session of its call.
    made_in: MadeInDto,
    /// The tool call that made the mark (ADR-112). A command's mark is written
    /// without the member, so its bytes are as before ADR-112, and a file
    /// without it is a command's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call: Option<ToolCallDto>,
    /// What the mark says.
    mark: MarkDto,
}

/// The call of tokenprobe's tools that wrote a mark or a statement (ADR-112).
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ToolCallDto {
    /// The id of the tool call.
    call: String,
    /// The run the call was made in.
    run: ToolRunDto,
}

/// The run a call of tokenprobe's tools was made in.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ToolRunDto {
    /// The main run.
    Main,
    /// This agent's run.
    Agent(String),
}

/// The member `tool_call` of who wrote a mark or a statement.
pub(super) fn tool_call_to_dto(by: &MadeBy) -> Option<ToolCallDto> {
    match by {
        MadeBy::Command { .. } => None,
        MadeBy::Tool { call, run } => Some(ToolCallDto {
            call: call.call().as_str().to_owned(),
            run: match run {
                SeenPlace::Main => ToolRunDto::Main,
                SeenPlace::Agent(agent) => ToolRunDto::Agent(agent.as_str().to_owned()),
            },
        }),
    }
}

/// Who wrote a mark or a statement, from its members `made_in` and
/// `tool_call`. A tool's call was made in a session, so a tool call with no
/// session is refused, and the session is the one `made_in` names.
pub(super) fn made_by_from_dto(
    made_in: Option<SessionId>,
    tool_call: Option<ToolCallDto>,
) -> Result<MadeBy, String> {
    let Some(tool_call) = tool_call else {
        return Ok(MadeBy::Command { made_in });
    };
    let Some(session) = made_in else {
        return Err("a tool call is written with no session it was made in".to_owned());
    };
    let call = text_id::<ToolCallId>(&tool_call.call, "the tool call id")?;
    let run = match tool_call.run {
        ToolRunDto::Main => SeenPlace::Main,
        ToolRunDto::Agent(text) => {
            SeenPlace::Agent(text_id::<AgentId>(&text, "the agent id of the run")?)
        }
    };
    Ok(MadeBy::Tool {
        call: CallKey::new(session, call),
        run,
    })
}

/// The session a mark was made in.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MadeInDto {
    /// The environment named none.
    NoSession,
    /// This session.
    Session(String),
}

/// What a work mark says.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkDto {
    /// The scope it applies to.
    scope: ScopeDto,
    /// The mark of the same scope that it follows.
    follows: FollowsDto,
    /// What it says of the scope.
    says: SaysDto,
}

/// A scope.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScopeDto {
    /// The prompts of this session.
    Session(String),
    /// The prompts submitted in this worktree: 64 lowercase hexadecimal
    /// characters.
    Worktree(String),
}

/// The mark a mark follows.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FollowsDto {
    /// None: the first mark of its scope.
    First,
    /// The mark with this key: 64 lowercase hexadecimal characters.
    After(String),
}

/// What a mark says of its scope.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SaysDto {
    /// This work is open from here on.
    Start {
        /// The work.
        work: String,
        /// The word it is shown with.
        label: LabelDto,
    },
    /// This work is open again from here on.
    Continue {
        /// The work.
        work: String,
    },
    /// No work is open from here on.
    Stop,
}

/// The label a start gives.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LabelDto {
    /// None.
    NoLabel,
    /// This word.
    Word(String),
}

/// The bytes of the file that holds `mark`, made by `adapter`.
pub(super) fn encode_mark(mark: &WorkMark, adapter: &AdapterId) -> Result<Vec<u8>, StoreError> {
    let dto = MarkFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        made_at: mark.made_at().as_unix_nanos(),
        made_in: match mark.made_in() {
            None => MadeInDto::NoSession,
            Some(session) => MadeInDto::Session(session.as_str().to_owned()),
        },
        tool_call: tool_call_to_dto(mark.by()),
        mark: MarkDto {
            scope: match mark.scope() {
                WorkScope::Session(session) => ScopeDto::Session(session.as_str().to_owned()),
                WorkScope::Worktree(worktree) => ScopeDto::Worktree(worktree.to_hex()),
            },
            follows: match mark.after() {
                None => FollowsDto::First,
                Some(key) => FollowsDto::After(key.to_hex()),
            },
            says: match mark.says() {
                WorkSays::Start { work, label } => SaysDto::Start {
                    work: work.as_str().to_owned(),
                    label: match label {
                        None => LabelDto::NoLabel,
                        Some(word) => LabelDto::Word(word.as_str().to_owned()),
                    },
                },
                WorkSays::Continue { work } => SaysDto::Continue {
                    work: work.as_str().to_owned(),
                },
                WorkSays::Stop => SaysDto::Stop,
            },
        },
    };
    serialize(&dto, "serializing a work mark file")
}

/// The mark held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_mark(bytes: &[u8], location: &str) -> Result<WorkMark, StoreError> {
    let dto: MarkFileDto = parse(bytes, location)?;
    mark_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn mark_from_dto(dto: MarkFileDto) -> Result<WorkMark, String> {
    adapter_from_dto(dto.adapter)?;
    let made_at = Timestamp::from_unix_nanos(dto.made_at);
    let made_in = match dto.made_in {
        MadeInDto::NoSession => None,
        MadeInDto::Session(text) => Some(text_id::<SessionId>(
            &text,
            "the session the mark was made in",
        )?),
    };
    let by = made_by_from_dto(made_in, dto.tool_call)?;
    let said = dto.mark;
    let scope = match said.scope {
        ScopeDto::Session(text) => {
            WorkScope::Session(text_id::<SessionId>(&text, "the session of the scope")?)
        }
        ScopeDto::Worktree(text) => WorkScope::Worktree(
            WorktreeRef::from_hex(&text)
                .map_err(|error| format!("the worktree of the scope is not valid: {error}"))?,
        ),
    };
    let after = match said.follows {
        FollowsDto::First => None,
        FollowsDto::After(text) => Some(
            WorkMarkKey::from_hex(&text)
                .map_err(|error| format!("the mark followed is not valid: {error}"))?,
        ),
    };
    let says = match said.says {
        SaysDto::Start { work, label } => WorkSays::Start {
            work: text_id::<WorkId>(&work, "the work id")?,
            label: match label {
                LabelDto::NoLabel => None,
                LabelDto::Word(word) => Some(text_id::<WorkLabel>(&word, "the label")?),
            },
        },
        SaysDto::Continue { work } => WorkSays::Continue {
            work: text_id::<WorkId>(&work, "the work id")?,
        },
        SaysDto::Stop => WorkSays::Stop,
    };
    Ok(WorkMark::new(scope, after, says, made_at, by))
}

// ---- prompt stamps ------------------------------------------------------------

/// The file of one prompt stamp.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StampFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept the stamp, with its version (ADR-38).
    adapter: AdapterDto,
    /// The session the prompt was submitted in.
    session_id: String,
    /// The id of the prompt.
    prompt_id: String,
    /// What the prompt was stamped with.
    stamped: StampedDto,
}

/// What a prompt was stamped with.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StampedDto {
    /// Every source that named work named this one.
    Work(NamedDto),
    /// No source named work.
    NoWork,
    /// Sources named different work, in the order of the ids.
    Disagree(Vec<NamedDto>),
    /// The hook could not decide.
    Undecided(UndecidedDto),
}

/// A piece of work and the sources that named it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedDto {
    /// The work.
    work: String,
    /// The sources, in the order they are declared.
    from: Vec<SourceDto>,
}

/// A source of a stamp.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum SourceDto {
    /// The variable of the agent's environment.
    Variable,
    /// The scope of the session.
    SessionScope,
    /// The scope of the worktree.
    WorktreeScope,
}

/// Why the hook could not decide.
#[derive(Serialize, Deserialize, Clone, Copy)]
enum UndecidedDto {
    /// The work marks could not be read.
    #[serde(rename = "marks_not_read")]
    Marks,
    /// The worktree could not be told.
    #[serde(rename = "worktree_not_read")]
    Worktree,
    /// The variable is not an id.
    #[serde(rename = "variable_not_read")]
    Variable,
}

fn source_to_dto(source: StampSource) -> SourceDto {
    match source {
        StampSource::Variable => SourceDto::Variable,
        StampSource::SessionScope => SourceDto::SessionScope,
        StampSource::WorktreeScope => SourceDto::WorktreeScope,
    }
}

fn source_from_dto(source: SourceDto) -> StampSource {
    match source {
        SourceDto::Variable => StampSource::Variable,
        SourceDto::SessionScope => StampSource::SessionScope,
        SourceDto::WorktreeScope => StampSource::WorktreeScope,
    }
}

fn named_to_dto(work: &WorkId, from: &BTreeSet<StampSource>) -> NamedDto {
    NamedDto {
        work: work.as_str().to_owned(),
        from: from.iter().copied().map(source_to_dto).collect(),
    }
}

/// The work and the sources of `named`; a source written twice is refused, so
/// that a file says one thing one way.
fn named_from_dto(named: NamedDto) -> Result<(WorkId, BTreeSet<StampSource>), String> {
    let work = text_id::<WorkId>(&named.work, "the work id")?;
    let mut from = BTreeSet::new();
    for source in named.from {
        if !from.insert(source_from_dto(source)) {
            return Err("a source of the stamp is written twice".to_owned());
        }
    }
    Ok((work, from))
}

/// The bytes of the file that holds `stamp`, kept by `adapter`.
pub(super) fn encode_stamp(
    stamp: &PromptStamp,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let prompt = stamp.prompt();
    let dto = StampFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        session_id: prompt.session().as_str().to_owned(),
        prompt_id: prompt.prompt().as_str().to_owned(),
        stamped: match stamp.stamped() {
            Stamped::Work(stamped) => {
                StampedDto::Work(named_to_dto(stamped.work(), stamped.from()))
            }
            Stamped::NoWork => StampedDto::NoWork,
            Stamped::Disagree(named) => StampedDto::Disagree(
                named
                    .named()
                    .iter()
                    .map(|(work, from)| named_to_dto(work, from))
                    .collect(),
            ),
            Stamped::Undecided(why) => StampedDto::Undecided(match why {
                Undecided::MarksNotRead => UndecidedDto::Marks,
                Undecided::WorktreeNotRead => UndecidedDto::Worktree,
                Undecided::VariableNotRead => UndecidedDto::Variable,
            }),
        },
    };
    serialize(&dto, "serializing a prompt stamp file")
}

/// The stamp held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_stamp(bytes: &[u8], location: &str) -> Result<PromptStamp, StoreError> {
    let dto: StampFileDto = parse(bytes, location)?;
    stamp_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn stamp_from_dto(dto: StampFileDto) -> Result<PromptStamp, String> {
    adapter_from_dto(dto.adapter)?;
    let session = text_id::<SessionId>(&dto.session_id, "the session id")?;
    let prompt = text_id::<PromptId>(&dto.prompt_id, "the prompt id")?;
    let stamped = match dto.stamped {
        StampedDto::Work(named) => {
            let (work, from) = named_from_dto(named)?;
            Stamped::work(work, from).map_err(|error| error.to_string())?
        }
        StampedDto::NoWork => Stamped::NoWork,
        StampedDto::Disagree(all) => {
            let mut named = BTreeMap::new();
            for one in all {
                let (work, from) = named_from_dto(one)?;
                if named.insert(work, from).is_some() {
                    return Err("a piece of work of the disagreement is written twice".to_owned());
                }
            }
            Stamped::Disagree(Disagreement::new(named).map_err(|error| error.to_string())?)
        }
        StampedDto::Undecided(why) => Stamped::Undecided(match why {
            UndecidedDto::Marks => Undecided::MarksNotRead,
            UndecidedDto::Worktree => Undecided::WorktreeNotRead,
            UndecidedDto::Variable => Undecided::VariableNotRead,
        }),
    };
    Ok(PromptStamp::new(PromptRef::new(session, prompt), stamped))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-work", "1.0.0").expect("a valid adapter")
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    fn prompt() -> PromptRef {
        PromptRef::new(
            session("sess_01"),
            PromptId::try_from("prompt_01").expect("valid"),
        )
    }

    fn text_of(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).expect("text")
    }

    #[test]
    fn a_work_mark_is_written_as_the_golden_files_and_read_back() {
        let first = WorkMark::new(
            WorkScope::Worktree(WorktreeRef::from_sha256(&[0xab; 32])),
            None,
            WorkSays::Start {
                work: work("issue-12"),
                label: Some(WorkLabel::try_from("fix").expect("valid")),
            },
            Timestamp::from_unix_nanos(1_700_000_000_000_000_000),
            MadeBy::Command { made_in: None },
        );
        let bytes = encode_mark(&first, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/work-mark-start-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_mark(&bytes, "here").expect("read"), first);

        let later = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            Some(WorkMarkKey::from_hex(&"ab12".repeat(16)).expect("a valid key")),
            WorkSays::Stop,
            Timestamp::from_unix_nanos(1_700_000_100_000_000_000),
            MadeBy::Command {
                made_in: Some(session("sess_01")),
            },
        );
        let bytes = encode_mark(&later, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/work-mark-stop-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_mark(&bytes, "here").expect("read"), later);

        let again = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            None,
            WorkSays::Continue {
                work: work("issue-12"),
            },
            Timestamp::from_unix_nanos(1),
            MadeBy::Command { made_in: None },
        );
        let bytes = encode_mark(&again, &adapter()).expect("encoded");
        assert_eq!(decode_mark(&bytes, "here").expect("read"), again);
    }

    fn by_tool(run: SeenPlace) -> MadeBy {
        MadeBy::Tool {
            call: CallKey::new(
                session("sess_01"),
                ToolCallId::try_from("toolu_01").expect("valid"),
            ),
            run,
        }
    }

    #[test]
    fn a_mark_of_a_tool_is_written_with_its_call_and_read_back() {
        let in_main = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            None,
            WorkSays::Stop,
            Timestamp::from_unix_nanos(1),
            by_tool(SeenPlace::Main),
        );
        let text = text_of(encode_mark(&in_main, &adapter()).expect("encoded"));
        assert!(
            text.contains(
                r#""made_in":{"session":"sess_01"},"tool_call":{"call":"toolu_01","run":"main"},"#
            ),
            "{text}"
        );
        assert_eq!(decode_mark(text.as_bytes(), "here").expect("read"), in_main);

        let in_agent = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            None,
            WorkSays::Stop,
            Timestamp::from_unix_nanos(1),
            by_tool(SeenPlace::Agent(
                AgentId::try_from("agent_01").expect("valid"),
            )),
        );
        let text = text_of(encode_mark(&in_agent, &adapter()).expect("encoded"));
        assert!(
            text.contains(r#""tool_call":{"call":"toolu_01","run":{"agent":"agent_01"}},"#),
            "{text}"
        );
        assert_eq!(
            decode_mark(text.as_bytes(), "here").expect("read"),
            in_agent
        );
    }

    #[test]
    fn a_mark_without_a_tool_call_is_a_commands() {
        let mark = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            None,
            WorkSays::Stop,
            Timestamp::from_unix_nanos(1),
            MadeBy::Command {
                made_in: Some(session("sess_01")),
            },
        );
        let text = text_of(encode_mark(&mark, &adapter()).expect("encoded"));
        assert!(!text.contains("tool_call"), "{text}");
        assert_eq!(decode_mark(text.as_bytes(), "here").expect("read"), mark);
    }

    #[test]
    fn a_tool_call_with_no_session_or_a_bad_id_is_refused() {
        let mark = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            None,
            WorkSays::Stop,
            Timestamp::from_unix_nanos(1),
            by_tool(SeenPlace::Main),
        );
        let good = text_of(encode_mark(&mark, &adapter()).expect("encoded"));
        let cases = [
            (
                "no session",
                good.replace(
                    r#""made_in":{"session":"sess_01"}"#,
                    r#""made_in":"no_session""#,
                ),
            ),
            ("an empty call id", good.replace("toolu_01", "")),
            (
                "an empty agent id",
                good.replace(r#""run":"main""#, r#""run":{"agent":""}"#),
            ),
            (
                "a run that is not one",
                good.replace(r#""run":"main""#, r#""run":"side""#),
            ),
            (
                "an extra member",
                good.replace(r#""run":"main""#, r#""run":"main","cwd":"x""#),
            ),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_mark(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn a_prompt_stamp_is_written_as_the_golden_files_and_read_back() {
        let in_work = PromptStamp::new(
            prompt(),
            Stamped::work(
                work("issue-12"),
                BTreeSet::from([StampSource::Variable, StampSource::WorktreeScope]),
            )
            .expect("a source"),
        );
        let bytes = encode_stamp(&in_work, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/prompt-stamp-work-v1.json");
        assert_eq!(text_of(bytes.clone()), golden);
        assert_eq!(decode_stamp(&bytes, "here").expect("read"), in_work);

        let disagree = Disagreement::new(BTreeMap::from([
            (work("a"), BTreeSet::from([StampSource::Variable])),
            (work("b"), BTreeSet::from([StampSource::SessionScope])),
        ]))
        .expect("two pieces of work");
        for stamped in [
            Stamped::NoWork,
            Stamped::Disagree(disagree),
            Stamped::Undecided(Undecided::MarksNotRead),
            Stamped::Undecided(Undecided::WorktreeNotRead),
            Stamped::Undecided(Undecided::VariableNotRead),
        ] {
            let stamp = PromptStamp::new(prompt(), stamped);
            let bytes = encode_stamp(&stamp, &adapter()).expect("encoded");
            assert_eq!(decode_stamp(&bytes, "here").expect("read"), stamp);
        }
        let none = PromptStamp::new(prompt(), Stamped::NoWork);
        let golden = include_str!("../../../../tests/golden/prompt-stamp-none-v1.json");
        assert_eq!(
            text_of(encode_stamp(&none, &adapter()).expect("encoded")),
            golden
        );
    }

    #[test]
    fn a_member_that_is_missing_or_not_listed_or_not_valid_is_refused() {
        let stamp = PromptStamp::new(
            prompt(),
            Stamped::work(work("a"), BTreeSet::from([StampSource::Variable])).expect("a source"),
        );
        let good = text_of(encode_stamp(&stamp, &adapter()).expect("encoded"));
        let cases = [
            ("no source", good.replace(r#"["variable"]"#, "[]")),
            (
                "a source twice",
                good.replace(r#"["variable"]"#, r#"["variable","variable"]"#),
            ),
            (
                "a source that is not one",
                good.replace(r#"["variable"]"#, r#"["guess"]"#),
            ),
            (
                "an extra member",
                good.replace(r#""work":"a""#, r#""work":"a","at":1"#),
            ),
            (
                "an empty work id",
                good.replace(r#""work":"a""#, r#""work":"""#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
            ("an empty prompt id", good.replace("prompt_01", "")),
            (
                "a disagreement of one",
                good.replace(
                    r#"{"work":{"work":"a","from":["variable"]}}"#,
                    r#"{"disagree":[{"work":"a","from":["variable"]}]}"#,
                ),
            ),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_stamp(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
        let mark = WorkMark::new(
            WorkScope::Session(session("sess_01")),
            None,
            WorkSays::Stop,
            Timestamp::from_unix_nanos(1),
            MadeBy::Command { made_in: None },
        );
        let good = text_of(encode_mark(&mark, &adapter()).expect("encoded"));
        let cases = [
            ("no follows", good.replace(r#""follows":"first","#, "")),
            (
                "a key that is not 64 characters",
                good.replace(r#""follows":"first""#, r#""follows":{"after":"abc"}"#),
            ),
            (
                "a worktree that is not 64 characters",
                good.replace(r#"{"session":"sess_01"}"#, r#"{"worktree":"abc"}"#),
            ),
            (
                "a saying that is not one",
                good.replace(r#""says":"stop""#, r#""says":"pause""#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_mark(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
    }
}
