//! The shape of the files of marks and sightings, and the mapping between it and
//! the domain.
//!
//! The rules of the format and an example of each file are in the module doc of
//! [`super`]; this module holds what a person reading the code needs: what each
//! member is for, and where each value is checked. It follows the conventions of
//! [`super::dto`].
//!
//! ```text
//! write   domain value ──(total)──> DTO ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> domain value
//!                  │                                      │
//!                  └─ not JSON, unknown version,          └─ a value a constructor of the
//!                     unknown or missing member              domain refuses, a list not in
//!                                                            its order, no journal marked
//!                          \_____ StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - No type here has an optional member and none is written as `null`: each
//!   member is always written, and a file that lacks one is refused, never read
//!   with a default. A value that is one of several forms is an enum tagged by
//!   its form, and no enum is untagged or flattened, so an unknown member and an
//!   unknown form are both refused.
//! - A value is built with the constructors of the domain and nothing else, so a
//!   stored hash, a journal id, a place, a lookup and the spans of the journals
//!   are checked as a hook would have made them.
//! - The lists of the format are written in a fixed order and read only in it:
//!   the journals by their ids and the differing fields by the order they are
//!   declared in, each once. [`in_order`] is the one check. The lists whose order
//!   is the value (the candidates, the printed short hashes, the entries added)
//!   are read as written.
//! - A digest is made from the bytes of a value written here, so a value read and
//!   written again must give the same bytes: the members are written in the order
//!   the types declare them, and every list is written in the order it is kept
//!   in.
//! - Only what ADR-64 lists is a member: no type has a place for a command, an
//!   output, a path, a branch, a subject or an author.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use crate::domain::ids::{AgentId, SessionId, ToolCallId};
use crate::domain::journal::{
    HeadMarks, JournalId, JournalMark, JournalPlace, JournalSpans, KeptOutcome, Lost,
    MarkedOutcome, NoPositionAtMark, NotRead, NowState, Position,
};
use crate::domain::link::sighting::{
    CallEnd, CallKey, CallSpan, CommitSighting, HeadMark, MarkField, Printed, SightedCall,
    SightingContent, SightingField,
};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{SeenPlace, SeenRun};
use crate::domain::time::Timestamp;

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id, unreadable,
};

// ---- the files ---------------------------------------------------------------

/// The file of the first mark of a key.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that made the mark, with its version (ADR-38, TERM-4).
    adapter: AdapterDto,
    /// The session and the tool call the mark is found again by (ADR-61).
    key: CallKeyDto,
    /// What each journal of HEAD of the repository held before the call, in the
    /// order of the journal ids; at least one (ADR-61).
    journals: Vec<JournalMarkDto>,
}

/// The file of a mark of a key that already had a first one, set apart whole
/// (ADR-71): the members of the first mark's file, and the fields that differed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkApartFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that made the mark, with its version.
    adapter: AdapterDto,
    /// The session and the tool call of the mark.
    key: CallKeyDto,
    /// What each journal held, in the order of the journal ids.
    journals: Vec<JournalMarkDto>,
    /// In what the mark differs from the first one: the key, or a journal; in
    /// the order of [`MarkField`], each once, at least one.
    differing_fields: Vec<MarkFieldDto>,
}

/// The file of the first sighting of an identity.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SightingFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that made the sighting, with its version.
    adapter: AdapterDto,
    /// When the hook looked, in nanoseconds since the Unix epoch. It is not part
    /// of the content: two sightings that differ in it only are the same
    /// (ADR-71).
    seen_at: i64,
    /// What the hook saw: the part that is compared, and that names a sighting
    /// of a call that carried no id.
    content: ContentDto,
}

/// The file of a sighting of an identity that already had a first one, set apart
/// whole (ADR-43): the members of the first sighting's file, and the fields that
/// differed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SightingApartFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that made the sighting, with its version.
    adapter: AdapterDto,
    /// When the hook looked.
    seen_at: i64,
    /// What the hook saw.
    content: ContentDto,
    /// In what the content differs from the first one's, in the order of
    /// [`SightingField`], each once, at least one.
    differing_fields: Vec<SightingFieldDto>,
}

// ---- what a mark holds ---------------------------------------------------------

/// The key of a mark: the session and the id of the tool call.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallKeyDto {
    /// The session of the call.
    session_id: String,
    /// The id the agent gave the tool call.
    tool_call_id: String,
}

/// What one journal held before the call.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalMarkDto {
    /// The journal, as 64 lowercase hexadecimal characters: an identifier that is
    /// not a path (ADR-64).
    journal: String,
    /// Where the journal stood, or why that is not known.
    mark: MarkDto,
}

/// Where a journal stood: a position, or the reason it had none.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MarkDto {
    /// The journal had a newest entry: its place and the entry whole (ADR-69).
    Position(PositionDto),
    /// The journal had no position, for this reason.
    NoPosition(NoPositionDto),
}

/// A position in a journal.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PositionDto {
    /// The place of the newest entry, counted from 1 at the oldest: the number of
    /// entries.
    newest_at: u64,
    /// The newest entry, whole.
    newest: EntryDto,
}

/// Why a journal kept no position at the mark.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum NoPositionDto {
    /// The journal is turned off.
    Off,
    /// The journal is on and has no entry yet.
    NoEntries,
    /// The state or the newest entry could not be read.
    Unreadable,
}

/// One entry of a journal of HEAD.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryDto {
    /// The commit HEAD moved to: 40 lowercase hexadecimal characters.
    new: String,
    /// Whether the entry is an amend or only moved HEAD, and where HEAD moved
    /// from (ADR-70).
    kind: KindDto,
}

/// What kind of entry it is.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum KindDto {
    /// An amend: the new commit took the place of the one named, which an amend
    /// always has.
    Amend {
        /// The commit the amend replaced.
        replaced: String,
    },
    /// HEAD moved to a commit that was there; no commit was made (ADR-70).
    Moved {
        /// Where HEAD moved from.
        old: OldDto,
    },
    /// Any other entry, one whose words the reader does not know included.
    Other {
        /// Where HEAD moved from.
        old: OldDto,
    },
}

/// Where HEAD moved from: a commit, or nowhere for the first entry of a journal.
/// It is written as a form of its own and never as an absent member.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OldDto {
    /// The commit HEAD moved from: 40 lowercase hexadecimal characters.
    Commit(String),
    /// The journal's first entry, whose old value is all zeros.
    FirstEntry,
}

/// One thing in which two marks differ.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MarkFieldDto {
    /// The key.
    Key,
    /// The mark of this journal, written as its 64 hexadecimal characters.
    Journal(String),
}

// ---- what a sighting holds -----------------------------------------------------

/// What the hook saw.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContentDto {
    /// The run the hook named.
    run: SeenRunDto,
    /// What it saw of the call.
    call: CallDto,
}

/// The run the hook named: the session, and the place in it as far as an agent id
/// tells it (ADR-65).
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SeenRunDto {
    /// The session.
    session_id: String,
    /// The main run, or an agent's.
    place: PlaceDto,
}

/// Where the run sits, tagged as a run is in a fact file.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum PlaceDto {
    /// No agent id: the main run.
    Main {},
    /// This agent's run.
    Agent {
        /// The agent id.
        id: String,
    },
}

/// What the hook saw of the call, with or without the id the mark is found by.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum CallDto {
    /// The hook input carried the id of the tool call.
    Identified {
        /// The id of the tool call.
        tool_call_id: String,
        /// How the call ended.
        end: EndDto,
        /// What the journals said after the call.
        span: SpanDto,
    },
    /// It did not: no mark can be found, and no journal was read (ADR-61).
    Unidentified {
        /// How the call ended.
        end: EndDto,
    },
}

/// How the call ended.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EndDto {
    /// The call succeeded; the short hashes its output printed, in the order
    /// printed, none when it printed none.
    Succeeded(Vec<PrintedDto>),
    /// The call failed; its output is not read.
    Failed,
}

/// One short hash found in the output.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum PrintedDto {
    /// The repository answered for the short hash (ADR-60).
    Answered {
        /// The short hash asked: 4 to 40 lowercase hexadecimal characters.
        asked: String,
        /// Every object whose name begins with it, in the order the repository
        /// listed them, none when it found none.
        candidates: Vec<CandidateDto>,
    },
    /// The repository could not be asked, or its answer was not an answer to this
    /// short hash: the short hash is kept (ADR-75).
    Unanswered(String),
}

/// What one object a short hash may name is.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CandidateDto {
    /// A commit, by its 40 lowercase hexadecimal characters.
    Commit(String),
    /// An object of another type, by the same.
    Other(String),
}

/// What the journals said after the call, or why none was read.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum SpanDto {
    /// No mark was found for the call: no journal was read.
    NoMark,
    /// The mark found was taken in another repository (ADR-75).
    MarkElsewhere,
    /// A mark was found and the repository could not be read after the call
    /// (ADR-75).
    RepositoryUnread,
    /// What each journal said (ADR-68).
    Journals {
        /// The journals that had a mark, in the order of the ids; at least one.
        marked: Vec<MarkedJournalDto>,
        /// The journals that had none, with the state found now, in the order of
        /// the ids.
        unmarked: Vec<UnmarkedJournalDto>,
    },
}

/// What one journal that had a mark said.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkedJournalDto {
    /// The journal, as 64 lowercase hexadecimal characters.
    journal: String,
    /// What it said.
    outcome: OutcomeDto,
}

/// What a journal that had a mark said: it held a position and was read, or it
/// held none.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum OutcomeDto {
    /// The mark kept a position; it is kept whatever the journal said (ADR-68).
    Kept {
        /// The place of the newest entry at the mark.
        at: u64,
        /// What the journal said when read from there.
        outcome: KeptDto,
    },
    /// The mark kept no position, for the reason the mark gave.
    NoPosition(NoPositionDto),
}

/// What a journal that had a position said when read from it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KeptDto {
    /// The position held; the entries added since, oldest first, none included.
    Added(Vec<EntryDto>),
    /// Nothing was read as added, for this reason.
    NotRead(NotReadDto),
}

/// Why nothing was read as added from a journal that had a position.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum NotReadDto {
    /// The journal ends before the position kept.
    LostTooShort,
    /// The entry at the position kept is not the one kept.
    LostEntryDiffers,
    /// The worktree of the journal is gone.
    WorktreeGone,
    /// The journal is turned off now.
    OffNow,
    /// The journal could not be read.
    Unreadable,
}

/// What a journal that had no mark was found to be after the call.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnmarkedJournalDto {
    /// The journal, as 64 lowercase hexadecimal characters.
    journal: String,
    /// Its state now.
    state: NowStateDto,
}

/// The state of a journal that had no mark.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum NowStateDto {
    /// The journal is on.
    On,
    /// The state could not be told.
    Unreadable,
}

/// One field of a sighting's content in which two differ.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SightingFieldDto {
    /// The run.
    Run,
    /// The id of the call, or that there is none.
    Call,
    /// How the call ended.
    End,
    /// What the journals said.
    Span,
}

// ---- the public face of this module --------------------------------------------

/// The bytes of the file that holds the first mark `mark`, made by `adapter`.
pub(super) fn encode_mark(mark: &HeadMark, adapter: &AdapterId) -> Result<Vec<u8>, StoreError> {
    let dto = MarkFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        key: key_to_dto(mark.key()),
        journals: journals_to_dto(mark.marks()),
    };
    serialize(&dto, "serializing a mark file")
}

/// The bytes of the file that holds the mark `mark`, set apart from the first
/// one of its key, which it differs from in `fields`.
pub(super) fn encode_mark_apart(
    mark: &HeadMark,
    adapter: &AdapterId,
    fields: &NonEmpty<MarkField>,
) -> Result<Vec<u8>, StoreError> {
    let dto = MarkApartFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        key: key_to_dto(mark.key()),
        journals: journals_to_dto(mark.marks()),
        differing_fields: fields.as_slice().iter().map(mark_field_to_dto).collect(),
    };
    serialize(&dto, "serializing a mark file set apart")
}

/// The bytes of the marks of the journals of `mark`: what a mark set apart is
/// named by a digest of.
pub(super) fn marks_bytes(mark: &HeadMark) -> Result<Vec<u8>, StoreError> {
    serialize(
        &journals_to_dto(mark.marks()),
        "serializing the journals of a mark",
    )
}

/// The first mark held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_mark(bytes: &[u8], location: &str) -> Result<HeadMark, StoreError> {
    let dto: MarkFileDto = parse(bytes, location)?;
    let mark = mark_from_dto(dto.adapter, dto.key, dto.journals);
    mark.map_err(|reason| unreadable(location, reason))
}

/// The bytes of the file that holds the first sighting `sighting`, made by
/// `adapter`.
pub(super) fn encode_sighting(
    sighting: &CommitSighting,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = SightingFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        seen_at: sighting.seen_at().as_unix_nanos(),
        content: content_to_dto(sighting.content()),
    };
    serialize(&dto, "serializing a sighting file")
}

/// The bytes of the file that holds the sighting `sighting`, set apart from the
/// first one of its identity, which it differs from in `fields`.
pub(super) fn encode_sighting_apart(
    sighting: &CommitSighting,
    adapter: &AdapterId,
    fields: &NonEmpty<SightingField>,
) -> Result<Vec<u8>, StoreError> {
    let dto = SightingApartFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        seen_at: sighting.seen_at().as_unix_nanos(),
        content: content_to_dto(sighting.content()),
        differing_fields: fields
            .as_slice()
            .iter()
            .copied()
            .map(sighting_field_to_dto)
            .collect(),
    };
    serialize(&dto, "serializing a sighting file set apart")
}

/// The bytes of the content of a sighting: what the digest that names it is made
/// of. The same content is always the same bytes.
pub(super) fn content_bytes(content: &SightingContent) -> Result<Vec<u8>, StoreError> {
    serialize(
        &content_to_dto(content),
        "serializing the content of a sighting",
    )
}

/// The first sighting held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_sighting(bytes: &[u8], location: &str) -> Result<CommitSighting, StoreError> {
    let dto: SightingFileDto = parse(bytes, location)?;
    sighting_from_dto(dto.adapter, dto.seen_at, dto.content)
        .map_err(|reason| unreadable(location, reason))
}

/// The sighting set apart held by the file `bytes`, read from `location`, every
/// member checked, the fields it differs in included.
pub(super) fn decode_sighting_apart(
    bytes: &[u8],
    location: &str,
) -> Result<CommitSighting, StoreError> {
    let dto: SightingApartFileDto = parse(bytes, location)?;
    let sighting = sighting_from_dto(dto.adapter, dto.seen_at, dto.content)
        .map_err(|reason| unreadable(location, reason))?;
    differing_from_dto(dto.differing_fields).map_err(|reason| unreadable(location, reason))?;
    Ok(sighting)
}

// ---- domain to DTO: total ------------------------------------------------------

fn key_to_dto(key: &CallKey) -> CallKeyDto {
    CallKeyDto {
        session_id: key.session().as_str().to_owned(),
        tool_call_id: key.call().as_str().to_owned(),
    }
}

fn journals_to_dto(marks: &HeadMarks) -> Vec<JournalMarkDto> {
    marks
        .marks()
        .iter()
        .map(|(journal, mark)| JournalMarkDto {
            journal: journal.to_hex(),
            mark: mark_to_dto(mark),
        })
        .collect()
}

fn mark_to_dto(mark: &JournalMark) -> MarkDto {
    match mark {
        JournalMark::NoPosition(why) => MarkDto::NoPosition(no_position_to_dto(*why)),
        JournalMark::Kept(position) => MarkDto::Position(PositionDto {
            newest_at: position.newest_at().get().get(),
            newest: entry_to_dto(position.newest()),
        }),
    }
}

fn no_position_to_dto(why: NoPositionAtMark) -> NoPositionDto {
    match why {
        NoPositionAtMark::Off => NoPositionDto::Off,
        NoPositionAtMark::NoEntries => NoPositionDto::NoEntries,
        NoPositionAtMark::Unreadable => NoPositionDto::Unreadable,
    }
}

fn entry_to_dto(entry: &JournalEntry) -> EntryDto {
    EntryDto {
        new: entry.new_commit().as_str().to_owned(),
        kind: match entry.kind() {
            EntryKind::Amend { replaced } => KindDto::Amend {
                replaced: replaced.as_str().to_owned(),
            },
            EntryKind::Moved { old } => KindDto::Moved {
                old: old_to_dto(old.as_ref()),
            },
            EntryKind::Other { old } => KindDto::Other {
                old: old_to_dto(old.as_ref()),
            },
        },
    }
}

fn old_to_dto(old: Option<&CommitHash>) -> OldDto {
    match old {
        Some(commit) => OldDto::Commit(commit.as_str().to_owned()),
        None => OldDto::FirstEntry,
    }
}

fn mark_field_to_dto(field: &MarkField) -> MarkFieldDto {
    match field {
        MarkField::Key => MarkFieldDto::Key,
        MarkField::Journal(journal) => MarkFieldDto::Journal(journal.to_hex()),
    }
}

/// The run a hook named, in the form a sighting and a correction both write it.
pub(super) fn seen_run_to_dto(run: &SeenRun) -> SeenRunDto {
    SeenRunDto {
        session_id: run.session().as_str().to_owned(),
        place: match run.place() {
            SeenPlace::Main => PlaceDto::Main {},
            SeenPlace::Agent(agent) => PlaceDto::Agent {
                id: agent.as_str().to_owned(),
            },
        },
    }
}

fn content_to_dto(content: &SightingContent) -> ContentDto {
    ContentDto {
        run: seen_run_to_dto(content.run()),
        call: match content.call() {
            SightedCall::Identified { id, end, span } => CallDto::Identified {
                tool_call_id: id.as_str().to_owned(),
                end: end_to_dto(end),
                span: span_to_dto(span),
            },
            SightedCall::Unidentified { end } => CallDto::Unidentified {
                end: end_to_dto(end),
            },
        },
    }
}

fn end_to_dto(end: &CallEnd) -> EndDto {
    match end {
        CallEnd::Succeeded(printed) => {
            EndDto::Succeeded(printed.iter().map(printed_to_dto).collect())
        }
        CallEnd::Failed => EndDto::Failed,
    }
}

fn printed_to_dto(printed: &Printed) -> PrintedDto {
    match printed {
        Printed::Answered(lookup) => PrintedDto::Answered {
            asked: lookup.asked().as_str().to_owned(),
            candidates: lookup.candidates().iter().map(candidate_to_dto).collect(),
        },
        Printed::Unanswered(short) => PrintedDto::Unanswered(short.as_str().to_owned()),
    }
}

fn candidate_to_dto(candidate: &Candidate) -> CandidateDto {
    match candidate {
        Candidate::Commit(commit) => CandidateDto::Commit(commit.as_str().to_owned()),
        Candidate::Other(object) => CandidateDto::Other(object.as_str().to_owned()),
    }
}

fn span_to_dto(span: &CallSpan) -> SpanDto {
    match span {
        CallSpan::NoMark => SpanDto::NoMark,
        CallSpan::MarkElsewhere => SpanDto::MarkElsewhere,
        CallSpan::RepositoryUnread => SpanDto::RepositoryUnread,
        CallSpan::Journals(spans) => SpanDto::Journals {
            marked: spans
                .marked()
                .iter()
                .map(|(journal, outcome)| MarkedJournalDto {
                    journal: journal.to_hex(),
                    outcome: outcome_to_dto(outcome),
                })
                .collect(),
            unmarked: spans
                .unmarked()
                .iter()
                .map(|(journal, state)| UnmarkedJournalDto {
                    journal: journal.to_hex(),
                    state: now_state_to_dto(*state),
                })
                .collect(),
        },
    }
}

fn outcome_to_dto(outcome: &MarkedOutcome) -> OutcomeDto {
    match outcome {
        MarkedOutcome::Kept { at, outcome } => OutcomeDto::Kept {
            at: at.get().get(),
            outcome: kept_to_dto(outcome),
        },
        MarkedOutcome::NoPosition(why) => OutcomeDto::NoPosition(no_position_to_dto(*why)),
    }
}

fn kept_to_dto(outcome: &KeptOutcome) -> KeptDto {
    match outcome {
        KeptOutcome::Added(entries) => KeptDto::Added(entries.iter().map(entry_to_dto).collect()),
        KeptOutcome::NotRead(why) => KeptDto::NotRead(not_read_to_dto(*why)),
    }
}

fn not_read_to_dto(why: NotRead) -> NotReadDto {
    match why {
        NotRead::Lost(Lost::TooShort) => NotReadDto::LostTooShort,
        NotRead::Lost(Lost::EntryDiffers) => NotReadDto::LostEntryDiffers,
        NotRead::WorktreeGone => NotReadDto::WorktreeGone,
        NotRead::OffNow => NotReadDto::OffNow,
        NotRead::Unreadable => NotReadDto::Unreadable,
    }
}

fn now_state_to_dto(state: NowState) -> NowStateDto {
    match state {
        NowState::On => NowStateDto::On,
        NowState::Unreadable => NowStateDto::Unreadable,
    }
}

fn sighting_field_to_dto(field: SightingField) -> SightingFieldDto {
    match field {
        SightingField::Run => SightingFieldDto::Run,
        SightingField::Call => SightingFieldDto::Call,
        SightingField::End => SightingFieldDto::End,
        SightingField::Span => SightingFieldDto::Span,
    }
}

// ---- DTO to domain: checked ----------------------------------------------------

/// Checks that `items` are in their order, each once: every one is after the one
/// before it. The one check of the order of a list, whatever the list is.
fn in_order<T: Ord>(items: &[T], what: &str) -> Result<(), String> {
    if items
        .windows(2)
        .all(|pair| matches!(pair, [before, after] if before < after))
    {
        Ok(())
    } else {
        Err(format!("{what} are not in their order, each once"))
    }
}

/// Checks that the journals of a list are in the order of their ids, each once.
fn in_id_order<T>(items: &[(JournalId, T)], what: &str) -> Result<(), String> {
    let ids: Vec<&JournalId> = items.iter().map(|(journal, _)| journal).collect();
    in_order(&ids, what)
}

fn journal_from_text(text: &str) -> Result<JournalId, String> {
    JournalId::from_hex(text).map_err(|error| format!("a journal id is not valid: {error}"))
}

fn commit_from_text(text: &str, what: &str) -> Result<CommitHash, String> {
    object_from_text(text, what).map(CommitHash::from_object)
}

fn object_from_text(text: &str, what: &str) -> Result<ObjectHash, String> {
    ObjectHash::try_from(text).map_err(|error| format!("{what} is not valid: {error}"))
}

fn short_from_text(text: &str, what: &str) -> Result<ShortHash, String> {
    ShortHash::try_from(text).map_err(|error| format!("{what} is not valid: {error}"))
}

fn place_from_number(number: u64, what: &str) -> Result<JournalPlace, String> {
    NonZeroU64::new(number)
        .map(JournalPlace::new)
        .ok_or_else(|| format!("{what} is 0, and a place counts from 1"))
}

fn mark_from_dto(
    adapter: AdapterDto,
    key: CallKeyDto,
    journals: Vec<JournalMarkDto>,
) -> Result<HeadMark, String> {
    adapter_from_dto(adapter)?;
    let key = key_from_dto(key)?;
    let marks = marks_from_dto(journals)?;
    Ok(HeadMark::new(key, marks))
}

fn key_from_dto(dto: CallKeyDto) -> Result<CallKey, String> {
    Ok(CallKey::new(
        text_id::<SessionId>(&dto.session_id, "the session id")?,
        text_id::<ToolCallId>(&dto.tool_call_id, "the tool call id")?,
    ))
}

fn marks_from_dto(journals: Vec<JournalMarkDto>) -> Result<HeadMarks, String> {
    let mut listed = Vec::with_capacity(journals.len());
    for item in journals {
        let journal = journal_from_text(&item.journal)?;
        listed.push((journal, journal_mark_from_dto(item.mark)?));
    }
    in_id_order(&listed, "the journals of a mark")?;
    let listed = NonEmpty::new(listed).ok_or_else(|| "no journal is marked".to_owned())?;
    HeadMarks::new(listed).map_err(|error| format!("the marks are not valid: {error}"))
}

fn journal_mark_from_dto(dto: MarkDto) -> Result<JournalMark, String> {
    match dto {
        MarkDto::Position(position) => {
            let at = place_from_number(position.newest_at, "the place of the newest entry")?;
            let newest = entry_from_dto(position.newest)?;
            Ok(JournalMark::Kept(Position::new(at, newest)))
        }
        MarkDto::NoPosition(why) => Ok(JournalMark::NoPosition(no_position_from_dto(why))),
    }
}

fn no_position_from_dto(dto: NoPositionDto) -> NoPositionAtMark {
    match dto {
        NoPositionDto::Off => NoPositionAtMark::Off,
        NoPositionDto::NoEntries => NoPositionAtMark::NoEntries,
        NoPositionDto::Unreadable => NoPositionAtMark::Unreadable,
    }
}

fn entry_from_dto(dto: EntryDto) -> Result<JournalEntry, String> {
    let new = commit_from_text(&dto.new, "the new value of an entry")?;
    let kind = match dto.kind {
        KindDto::Amend { replaced } => EntryKind::Amend {
            replaced: commit_from_text(&replaced, "the commit an amend replaced")?,
        },
        KindDto::Moved { old } => EntryKind::Moved {
            old: old_from_dto(old)?,
        },
        KindDto::Other { old } => EntryKind::Other {
            old: old_from_dto(old)?,
        },
    };
    Ok(JournalEntry::new(new, kind))
}

fn old_from_dto(dto: OldDto) -> Result<Option<CommitHash>, String> {
    match dto {
        OldDto::Commit(text) => commit_from_text(&text, "the old value of an entry").map(Some),
        OldDto::FirstEntry => Ok(None),
    }
}

/// The fields a mark set apart differs in: in the order of [`MarkField`], each
/// once, at least one. No port reads a mark set apart, so only the tests of this
/// module do.
#[cfg(test)]
fn mark_differing_from_dto(dto: Vec<MarkFieldDto>) -> Result<NonEmpty<MarkField>, String> {
    let mut fields = Vec::with_capacity(dto.len());
    for field in dto {
        fields.push(match field {
            MarkFieldDto::Key => MarkField::Key,
            MarkFieldDto::Journal(text) => MarkField::Journal(journal_from_text(&text)?),
        });
    }
    in_order(&fields, "the differing fields")?;
    NonEmpty::new(fields).ok_or_else(|| "no differing field is named".to_owned())
}

fn sighting_from_dto(
    adapter: AdapterDto,
    seen_at: i64,
    content: ContentDto,
) -> Result<CommitSighting, String> {
    adapter_from_dto(adapter)?;
    let seen_at = Timestamp::from_unix_nanos(seen_at);
    Ok(CommitSighting::new(seen_at, content_from_dto(content)?))
}

/// The run a hook named, from the form a sighting and a correction both write
/// it, every id checked.
pub(super) fn seen_run_from_dto(dto: SeenRunDto) -> Result<SeenRun, String> {
    let session = text_id::<SessionId>(&dto.session_id, "the session id")?;
    let place = match dto.place {
        PlaceDto::Main {} => SeenPlace::Main,
        PlaceDto::Agent { id } => SeenPlace::Agent(text_id::<AgentId>(&id, "the agent id")?),
    };
    Ok(SeenRun::new(session, place))
}

fn content_from_dto(dto: ContentDto) -> Result<SightingContent, String> {
    let run = seen_run_from_dto(dto.run)?;
    let call = match dto.call {
        CallDto::Identified {
            tool_call_id,
            end,
            span,
        } => SightedCall::Identified {
            id: text_id::<ToolCallId>(&tool_call_id, "the tool call id")?,
            end: end_from_dto(end)?,
            span: span_from_dto(span)?,
        },
        CallDto::Unidentified { end } => SightedCall::Unidentified {
            end: end_from_dto(end)?,
        },
    };
    Ok(SightingContent::new(run, call))
}

fn end_from_dto(dto: EndDto) -> Result<CallEnd, String> {
    match dto {
        EndDto::Succeeded(printed) => printed
            .into_iter()
            .map(printed_from_dto)
            .collect::<Result<Vec<_>, _>>()
            .map(CallEnd::Succeeded),
        EndDto::Failed => Ok(CallEnd::Failed),
    }
}

fn printed_from_dto(dto: PrintedDto) -> Result<Printed, String> {
    match dto {
        PrintedDto::Answered { asked, candidates } => {
            let asked = short_from_text(&asked, "the short hash asked")?;
            let candidates = candidates
                .into_iter()
                .map(candidate_from_dto)
                .collect::<Result<Vec<_>, _>>()?;
            HashLookup::new(asked, candidates)
                .map(Printed::Answered)
                .map_err(|error| format!("the answer is not valid: {error}"))
        }
        PrintedDto::Unanswered(text) => {
            short_from_text(&text, "the short hash printed").map(Printed::Unanswered)
        }
    }
}

fn candidate_from_dto(dto: CandidateDto) -> Result<Candidate, String> {
    match dto {
        CandidateDto::Commit(text) => {
            commit_from_text(&text, "a candidate commit").map(Candidate::Commit)
        }
        CandidateDto::Other(text) => {
            object_from_text(&text, "a candidate object").map(Candidate::Other)
        }
    }
}

fn span_from_dto(dto: SpanDto) -> Result<CallSpan, String> {
    match dto {
        SpanDto::NoMark => Ok(CallSpan::NoMark),
        SpanDto::MarkElsewhere => Ok(CallSpan::MarkElsewhere),
        SpanDto::RepositoryUnread => Ok(CallSpan::RepositoryUnread),
        SpanDto::Journals { marked, unmarked } => {
            spans_from_dto(marked, unmarked).map(CallSpan::Journals)
        }
    }
}

fn spans_from_dto(
    marked: Vec<MarkedJournalDto>,
    unmarked: Vec<UnmarkedJournalDto>,
) -> Result<JournalSpans, String> {
    let mut outcomes = Vec::with_capacity(marked.len());
    for item in marked {
        let journal = journal_from_text(&item.journal)?;
        outcomes.push((journal, outcome_from_dto(item.outcome)?));
    }
    in_id_order(&outcomes, "the marked journals")?;
    let mut states = Vec::with_capacity(unmarked.len());
    for item in unmarked {
        let journal = journal_from_text(&item.journal)?;
        states.push((journal, now_state_from_dto(item.state)));
    }
    in_id_order(&states, "the unmarked journals")?;
    let outcomes = NonEmpty::new(outcomes).ok_or_else(|| "no journal is marked".to_owned())?;
    JournalSpans::restore(outcomes, states)
        .map_err(|error| format!("the journals are not valid: {error}"))
}

fn outcome_from_dto(dto: OutcomeDto) -> Result<MarkedOutcome, String> {
    match dto {
        OutcomeDto::Kept { at, outcome } => Ok(MarkedOutcome::Kept {
            at: place_from_number(at, "the place kept for a journal")?,
            outcome: kept_from_dto(outcome)?,
        }),
        OutcomeDto::NoPosition(why) => Ok(MarkedOutcome::NoPosition(no_position_from_dto(why))),
    }
}

fn kept_from_dto(dto: KeptDto) -> Result<KeptOutcome, String> {
    match dto {
        KeptDto::Added(entries) => entries
            .into_iter()
            .map(entry_from_dto)
            .collect::<Result<Vec<_>, _>>()
            .map(KeptOutcome::Added),
        KeptDto::NotRead(why) => Ok(KeptOutcome::NotRead(not_read_from_dto(why))),
    }
}

fn not_read_from_dto(dto: NotReadDto) -> NotRead {
    match dto {
        NotReadDto::LostTooShort => NotRead::Lost(Lost::TooShort),
        NotReadDto::LostEntryDiffers => NotRead::Lost(Lost::EntryDiffers),
        NotReadDto::WorktreeGone => NotRead::WorktreeGone,
        NotReadDto::OffNow => NotRead::OffNow,
        NotReadDto::Unreadable => NotRead::Unreadable,
    }
}

fn now_state_from_dto(dto: NowStateDto) -> NowState {
    match dto {
        NowStateDto::On => NowState::On,
        NowStateDto::Unreadable => NowState::Unreadable,
    }
}

/// The fields a sighting set apart differs in: in the order of [`SightingField`],
/// each once, at least one.
fn differing_from_dto(dto: Vec<SightingFieldDto>) -> Result<NonEmpty<SightingField>, String> {
    let fields: Vec<SightingField> = dto.into_iter().map(sighting_field_from_dto).collect();
    in_order(&fields, "the differing fields")?;
    NonEmpty::new(fields).ok_or_else(|| "no differing field is named".to_owned())
}

fn sighting_field_from_dto(dto: SightingFieldDto) -> SightingField {
    match dto {
        SightingFieldDto::Run => SightingField::Run,
        SightingFieldDto::Call => SightingField::Call,
        SightingFieldDto::End => SightingField::End,
        SightingFieldDto::Span => SightingField::Span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{amended, checked_out, commit, made, object, short_of};
    use crate::domain::journal::{JournalsNow, Tail};

    /// The text of a hash made of the byte `byte` twenty times, as the fixtures
    /// make a commit.
    fn commit_text(byte: u8) -> String {
        commit(byte).as_str().to_owned()
    }

    /// `template` with `<1>`, `<2>` and `<3>` written as the commits of those
    /// bytes, and `<j11>`, `<j22>`, `<j33>` as the journals of those bytes.
    fn filled(template: &str) -> String {
        let mut text = template.to_owned();
        for byte in 1..=3 {
            text = text.replace(&format!("<{byte}>"), &commit_text(byte));
        }
        for byte in [0x11, 0x22, 0x33] {
            text = text.replace(&format!("<j{byte:x}>"), &journal(byte).to_hex());
        }
        text
    }

    fn adapter() -> AdapterId {
        AdapterId::new("test-reader", "1.0.0").expect("a valid adapter")
    }

    fn journal(byte: u8) -> JournalId {
        JournalId::from_sha256(&[byte; 32])
    }

    fn place(number: u64) -> JournalPlace {
        JournalPlace::new(NonZeroU64::new(number).expect("a place is 1 or more"))
    }

    fn key() -> CallKey {
        CallKey::new(
            SessionId::try_from("sess_01").expect("valid"),
            ToolCallId::try_from("toolu_01").expect("valid"),
        )
    }

    fn run() -> SeenRun {
        let session = SessionId::try_from("sess_01").expect("valid");
        SeenRun::new(session, SeenPlace::Main)
    }

    fn json<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).expect("serialized")
    }

    fn from_json<'a, T: Deserialize<'a>>(text: &'a str) -> T {
        serde_json::from_str(text).expect("read")
    }

    fn is_unreadable<T>(result: &Result<T, StoreError>) -> bool {
        matches!(result, Err(StoreError::Unreadable { .. }))
    }

    /// A mark of the journals `marks`.
    fn mark_of(marks: Vec<(u8, JournalMark)>) -> HeadMark {
        let marks = marks
            .into_iter()
            .map(|(byte, mark)| (journal(byte), mark))
            .collect();
        let marks = NonEmpty::new(marks).expect("a journal");
        HeadMark::new(key(), HeadMarks::new(marks).expect("each once"))
    }

    fn kept_at(number: u64, entry: JournalEntry) -> JournalMark {
        JournalMark::Kept(Position::new(place(number), entry))
    }

    #[test]
    fn every_reason_a_journal_kept_no_position_has_a_name_that_reads_back() {
        let cases = [
            (NoPositionAtMark::Off, r#""off""#),
            (NoPositionAtMark::NoEntries, r#""no_entries""#),
            (NoPositionAtMark::Unreadable, r#""unreadable""#),
        ];
        assert_eq!(cases.len(), 3);
        for (why, text) in cases {
            assert_eq!(json(&no_position_to_dto(why)), text);
            assert_eq!(no_position_from_dto(from_json(text)), why);
        }
    }

    #[test]
    fn every_reason_nothing_was_read_has_a_name_that_reads_back() {
        let cases = [
            (NotRead::Lost(Lost::TooShort), r#""lost_too_short""#),
            (NotRead::Lost(Lost::EntryDiffers), r#""lost_entry_differs""#),
            (NotRead::WorktreeGone, r#""worktree_gone""#),
            (NotRead::OffNow, r#""off_now""#),
            (NotRead::Unreadable, r#""unreadable""#),
        ];
        assert_eq!(cases.len(), 5);
        for (why, text) in cases {
            assert_eq!(json(&not_read_to_dto(why)), text);
            assert_eq!(not_read_from_dto(from_json(text)), why);
        }
    }

    #[test]
    fn both_states_of_a_journal_with_no_mark_have_a_name_that_reads_back() {
        let cases = [
            (NowState::On, r#""on""#),
            (NowState::Unreadable, r#""unreadable""#),
        ];
        for (state, text) in cases {
            assert_eq!(json(&now_state_to_dto(state)), text);
            assert_eq!(now_state_from_dto(from_json(text)), state);
        }
    }

    #[test]
    fn every_kind_of_entry_is_written_with_its_old_value_and_reads_back() {
        let cases = [
            (
                amended(1, 2),
                r#"{"new":"<2>","kind":{"amend":{"replaced":"<1>"}}}"#,
            ),
            (
                checked_out(Some(1), 2),
                r#"{"new":"<2>","kind":{"moved":{"old":{"commit":"<1>"}}}}"#,
            ),
            (
                checked_out(None, 2),
                r#"{"new":"<2>","kind":{"moved":{"old":"first_entry"}}}"#,
            ),
            (
                made(Some(1), 2),
                r#"{"new":"<2>","kind":{"other":{"old":{"commit":"<1>"}}}}"#,
            ),
            (
                made(None, 2),
                r#"{"new":"<2>","kind":{"other":{"old":"first_entry"}}}"#,
            ),
        ];
        for (entry, template) in cases {
            let text = filled(template);
            assert_eq!(json(&entry_to_dto(&entry)), text);
            assert_eq!(entry_from_dto(from_json(&text)), Ok(entry));
        }
    }

    #[test]
    fn a_mark_is_written_in_the_order_of_its_journals_and_reads_back() {
        let mark = mark_of(vec![
            (0x22, JournalMark::NoPosition(NoPositionAtMark::NoEntries)),
            (0x11, kept_at(3, made(Some(1), 2))),
            (0x33, JournalMark::NoPosition(NoPositionAtMark::Off)),
        ]);
        let bytes = encode_mark(&mark, &adapter()).expect("encoded");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        let expected = filled(concat!(
            r#"{"v":1,"adapter":{"name":"test-reader","version":"1.0.0"},"#,
            r#""key":{"session_id":"sess_01","tool_call_id":"toolu_01"},"journals":["#,
            r#"{"journal":"<j11>","mark":{"position":{"newest_at":3,"newest":"#,
            r#"{"new":"<2>","kind":{"other":{"old":{"commit":"<1>"}}}}}}},"#,
            r#"{"journal":"<j22>","mark":{"no_position":"no_entries"}},"#,
            r#"{"journal":"<j33>","mark":{"no_position":"off"}}]}"#,
        ));
        assert_eq!(text, expected);
        let read = decode_mark(&bytes, "loc").expect("decoded");
        assert_eq!(read, mark);
        assert_eq!(encode_mark(&read, &adapter()).expect("encoded"), bytes);
    }

    #[test]
    fn a_mark_set_apart_names_the_key_and_a_journal_in_the_order_of_the_fields() {
        let mark = mark_of(vec![(0x11, kept_at(3, made(Some(1), 2)))]);
        let both = vec![MarkField::Key, MarkField::Journal(journal(0x11))];
        let fields = NonEmpty::new(both).expect("two fields");
        let bytes = encode_mark_apart(&mark, &adapter(), &fields).expect("encoded");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        let tail = filled(r#""differing_fields":["key",{"journal":"<j11>"}]}"#);
        assert!(text.ends_with(&tail), "{text}");
        let (read, read_fields) = decode_mark_apart(&bytes, "loc").expect("decoded");
        assert_eq!((read, read_fields), (mark, fields));
    }

    /// The mark set apart read back with the fields it differs in.
    fn decode_mark_apart(
        bytes: &[u8],
        location: &str,
    ) -> Result<(HeadMark, NonEmpty<MarkField>), StoreError> {
        let dto: MarkApartFileDto = parse(bytes, location)?;
        let mark = mark_from_dto(dto.adapter, dto.key, dto.journals);
        let mark = mark.map_err(|reason| unreadable(location, reason))?;
        let fields = mark_differing_from_dto(dto.differing_fields);
        let fields = fields.map_err(|reason| unreadable(location, reason))?;
        Ok((mark, fields))
    }

    #[test]
    fn the_fields_of_a_mark_set_apart_must_be_in_order_each_once_and_not_none() {
        let key = r#""key""#;
        let one = filled(r#"{"journal":"<j11>"}"#);
        let two = filled(r#"{"journal":"<j22>"}"#);
        let (one, two) = (one.as_str(), two.as_str());
        let cases = [
            ("a key and a journal", vec![key, one], true),
            ("two journals", vec![one, two], true),
            ("a journal before the key", vec![one, key], false),
            ("journals out of order", vec![two, one], false),
            ("a journal twice", vec![one, one], false),
            ("the key twice", vec![key, key], false),
            ("none", vec![], false),
        ];
        for (name, listed, read) in cases {
            let dto: Vec<MarkFieldDto> = from_json(&format!("[{}]", listed.join(",")));
            assert_eq!(mark_differing_from_dto(dto).is_ok(), read, "{name}");
        }
    }

    #[test]
    fn a_mark_with_no_journal_or_journals_out_of_order_or_twice_is_refused() {
        let mark = mark_of(vec![
            (0x11, JournalMark::NoPosition(NoPositionAtMark::Off)),
            (0x22, JournalMark::NoPosition(NoPositionAtMark::Off)),
        ]);
        let bytes = encode_mark(&mark, &adapter()).expect("encoded");
        let text = String::from_utf8(bytes).expect("utf-8");
        let (one, two) = (journal(0x11).to_hex(), journal(0x22).to_hex());
        let swapped = text
            .replace(&one, "xx")
            .replace(&two, &one)
            .replace("xx", &two);
        let twice = text.replace(&two, &one);
        let (head, _) = text.split_once(r#""journals":"#).expect("the journals");
        let none = format!(r#"{head}"journals":[]}}"#);
        assert!(decode_mark(text.as_bytes(), "loc").is_ok());
        for (name, broken) in [("swapped", swapped), ("twice", twice), ("none", none)] {
            let read = decode_mark(broken.as_bytes(), "loc");
            assert!(is_unreadable(&read), "{name}");
        }
    }

    /// What the journals said, as the rule makes it: each `(id, mark, answer)` is a
    /// journal that had `mark` and, when it had a position, was read and said
    /// `answer`; `unmarked` are journals that had no mark.
    fn spans_of(
        journals: Vec<(u8, JournalMark, Tail)>,
        unmarked: Vec<(u8, NowState)>,
    ) -> JournalSpans {
        let marks = journals
            .iter()
            .map(|(byte, mark, _)| (journal(*byte), mark.clone()))
            .collect();
        let marks = HeadMarks::new(NonEmpty::new(marks).expect("a journal")).expect("each once");
        let now = unmarked
            .into_iter()
            .map(|(byte, state)| (journal(byte), state))
            .collect();
        let now = JournalsNow::new(now).expect("each once");
        marks.since(&now, |question| {
            let said = journals
                .iter()
                .find(|(byte, _, _)| &journal(*byte) == question.journal());
            said.map_or(Tail::Unreadable, |(_, _, tail)| tail.clone())
        })
    }

    /// An answer to the first 7 characters of the commit of `byte`: that commit,
    /// then `others`.
    fn answer(byte: u8, others: Vec<Candidate>) -> Printed {
        let asked = short_of(&object(byte), 7);
        let mut candidates = vec![Candidate::Commit(commit(byte))];
        candidates.extend(others);
        Printed::Answered(HashLookup::new(asked, candidates).expect("a prefix"))
    }

    /// Every form the journals can have said: each way an outcome and a state of
    /// a journal that had no mark can be.
    fn every_span() -> JournalSpans {
        let added = Tail::Entries(vec![made(Some(1), 2), amended(2, 4)]);
        let none_added = Tail::Entries(vec![made(Some(1), 2)]);
        let mark = || kept_at(3, made(Some(1), 2));
        let no_position = JournalMark::NoPosition;
        spans_of(
            vec![
                (0x11, mark(), added),
                (0x12, mark(), none_added),
                (0x22, mark(), Tail::Entries(vec![])),
                (0x33, mark(), Tail::Entries(vec![made(Some(9), 9)])),
                (0x44, mark(), Tail::WorktreeGone),
                (0x55, mark(), Tail::Off),
                (0x66, mark(), Tail::Unreadable),
                (0x71, no_position(NoPositionAtMark::Off), Tail::Off),
                (0x72, no_position(NoPositionAtMark::NoEntries), Tail::Off),
                (0x73, no_position(NoPositionAtMark::Unreadable), Tail::Off),
            ],
            vec![(0x77, NowState::On), (0x88, NowState::Unreadable)],
        )
    }

    /// Each end a call can have, with every form of what it printed.
    fn every_end() -> Vec<CallEnd> {
        let other_text = format!("{}{}", &commit_text(7)[..7], "0".repeat(33));
        let other = ObjectHash::try_from(other_text.as_str()).expect("a valid object hash");
        let no_candidate = HashLookup::new(short_of(&object(5), 7), vec![]).expect("no candidate");
        vec![
            CallEnd::Failed,
            CallEnd::Succeeded(vec![]),
            CallEnd::Succeeded(vec![
                answer(7, vec![Candidate::Other(other)]),
                Printed::Answered(no_candidate),
                Printed::Unanswered(short_of(&object(6), 9)),
            ]),
        ]
    }

    #[test]
    fn a_sighting_of_every_form_reads_back_and_is_written_as_the_same_bytes() {
        let spans = vec![
            CallSpan::NoMark,
            CallSpan::MarkElsewhere,
            CallSpan::RepositoryUnread,
            CallSpan::Journals(every_span()),
        ];
        let mut calls = Vec::new();
        for end in every_end() {
            calls.push(SightedCall::Unidentified { end: end.clone() });
            for span in &spans {
                calls.push(SightedCall::Identified {
                    id: ToolCallId::try_from("toolu_01").expect("valid"),
                    end: end.clone(),
                    span: span.clone(),
                });
            }
        }
        assert_eq!(calls.len(), 15);
        let agent = AgentId::try_from("agent_a").expect("valid");
        let places = [SeenPlace::Main, SeenPlace::Agent(agent)];
        for place in places {
            for call in calls.clone() {
                let session = SessionId::try_from("sess_01").expect("valid");
                let content = SightingContent::new(SeenRun::new(session, place.clone()), call);
                let sighting = CommitSighting::new(Timestamp::from_unix_nanos(-5), content);
                let bytes = encode_sighting(&sighting, &adapter()).expect("encoded");
                let read = decode_sighting(&bytes, "loc").expect("decoded");
                assert_eq!(read, sighting);
                assert_eq!(encode_sighting(&read, &adapter()).expect("encoded"), bytes);
                assert_eq!(
                    content_bytes(read.content()).expect("bytes"),
                    content_bytes(sighting.content()).expect("bytes")
                );
            }
        }
    }

    #[test]
    fn the_fields_of_a_sighting_set_apart_are_written_in_order_and_read_in_order_only() {
        let call = SightedCall::Unidentified {
            end: CallEnd::Failed,
        };
        let sighting = CommitSighting::new(
            Timestamp::from_unix_nanos(1),
            SightingContent::new(run(), call),
        );
        let every = vec![
            SightingField::Run,
            SightingField::Call,
            SightingField::End,
            SightingField::Span,
        ];
        let all = NonEmpty::new(every).expect("four fields");
        let bytes = encode_sighting_apart(&sighting, &adapter(), &all).expect("encoded");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        let listed = r#"["run","call","end","span"]"#;
        let ending = format!(r#""differing_fields":{listed}}}"#);
        assert!(text.ends_with(&ending), "{text}");
        assert_eq!(
            decode_sighting_apart(&bytes, "loc").expect("decoded"),
            sighting
        );

        let swapped = text.replace(listed, r#"["call","run","end","span"]"#);
        let twice = text.replace(listed, r#"["run","run"]"#);
        let none = text.replace(listed, "[]");
        for (name, broken) in [("swapped", swapped), ("twice", twice), ("none", none)] {
            let read = decode_sighting_apart(broken.as_bytes(), "loc");
            assert!(is_unreadable(&read), "{name}");
        }
    }
}
