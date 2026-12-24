//! The shape of a stored file, and the mapping between it and the domain.
//!
//! The domain carries no serialisation; the shape a value is stored in belongs
//! here, at the edge. Each file is written from a DTO (a plain struct made for
//! the format) and read back through the same DTO, and two mapper functions per
//! value translate between the DTO and the domain.
//!
//! ```text
//! write   domain value ──(total)──> DTO ──serde_json──> bytes
//! read    bytes ──serde_json──> DTO ──(checked)──> domain value
//!                   │                    │
//!                   └─ not JSON,         └─ an id, a decimal or a time the
//!                      unknown version,     domain refuses
//!                      unknown member
//!                              \_____ StoreError::Unreadable { location, reason }
//! ```
//!
//! The members of the format of a fact file, a differing record and an
//! unreadable-input record are described in [`super`]. The helpers that read and
//! write the version, the adapter and an id are shared with the files of marks
//! and sightings, which have their own types in `hook_dto`.
//!
//! Invariants:
//!
//! - The direction from the domain is total: every domain value has a stored
//!   form, so writing cannot fail on a value.
//! - The direction to the domain checks every value with the domain's own
//!   constructors, so an invalid stored value is reported and never repaired or
//!   defaulted.
//! - The version member is read first, so a file of another version is reported
//!   as such and not as whatever its members would fail to match.
//! - Every DTO refuses a member it does not know, so a misspelled or added
//!   member is reported and not dropped on the way in.

use std::fmt;

use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::app::ports::{AdapterId, Envelope, InputDigest, StoreError, UnreadableInput};
use crate::domain::attributes::{AttributeName, AttributeValue, Attributes};
use crate::domain::cost::{Currency, Decimal, ReportedCost};
use crate::domain::ids::{
    AgentId, IdError, MessageId, ModelId, ObservationId, PromptId, RequestId, SessionId,
};
use crate::domain::measured::{AbsentReason, Measured};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Fact, FactField, Observation, ObservationKey, Parent, RunRef};
use crate::domain::time::Timestamp;
use crate::domain::tokens::{CacheWriteSplit, TokenCounts};

/// The version of the file of every kind, the `v` of each file, which [`parse`]
/// checks. It is not the format of the ledger, which is the marker's number (see
/// [`Kind::format`]).
pub(super) const VERSION: u64 = 1;

/// The format of a ledger that holds no kind of a later format: what a writing
/// open puts in a ledger it makes.
pub(super) const FIRST_FORMAT: u64 = 1;

/// The kinds of fact a ledger keeps, one directory of the layout each.
///
/// A kind is made once and never changed; a kind of a later format is a
/// directory and a file shape of its own (ADR-101).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// `facts/v1`.
    Facts,
    /// `differing/v1`.
    Differing,
    /// `unreadable/v1`.
    Unreadable,
    /// `marks/v1`.
    Marks,
    /// `sightings/v1`.
    Sightings,
    /// `corrections/v1`.
    Corrections,
    /// `labels/v1`.
    Labels,
    /// `prompts/v1`.
    Prompts,
    /// `stamps/v1`.
    Stamps,
    /// `work_marks/v1`.
    WorkMarks,
    /// `tool_call_ties/v1`.
    ToolCallTies,
    /// `tie_disputes/v1`.
    TieDisputes,
    /// `transcript_tool_uses/v1`.
    TranscriptToolUses,
    /// `tool_use_disputes/v1`.
    ToolUseDisputes,
    /// `run_starts/v1`.
    RunStarts,
    /// `run_start_disputes/v1`.
    RunStartDisputes,
    /// `call_instructions/v1`.
    CallInstructions,
    /// `call_instruction_disputes/v1`.
    CallInstructionDisputes,
    /// `work_placements/v1`.
    WorkPlacements,
    /// `work_placement_keys/v1`.
    WorkPlacementKeys,
    /// `work_declarations/v1`.
    WorkDeclarations,
    /// `work_tool_calls/v1` (ADR-112).
    WorkToolCalls,
    /// `work_tool_call_disputes/v1` (ADR-112).
    WorkToolCallDisputes,
    /// `charts/v1` (ADR-147).
    Charts,
    /// `chart_uses/v1` (ADR-147).
    ChartUses,
    /// The kind `workspace`, version 1 (ADR-147).
    Workspace,
}

impl Kind {
    /// Every kind.
    pub(super) const ALL: [Kind; 26] = [
        Kind::Facts,
        Kind::Differing,
        Kind::Unreadable,
        Kind::Marks,
        Kind::Sightings,
        Kind::Corrections,
        Kind::Labels,
        Kind::Prompts,
        Kind::Stamps,
        Kind::WorkMarks,
        Kind::ToolCallTies,
        Kind::TieDisputes,
        Kind::TranscriptToolUses,
        Kind::ToolUseDisputes,
        Kind::RunStarts,
        Kind::RunStartDisputes,
        Kind::CallInstructions,
        Kind::CallInstructionDisputes,
        Kind::WorkPlacements,
        Kind::WorkPlacementKeys,
        Kind::WorkDeclarations,
        Kind::WorkToolCalls,
        Kind::WorkToolCallDisputes,
        Kind::Charts,
        Kind::ChartUses,
        Kind::Workspace,
    ];

    /// The format a ledger is at once a fact of this kind is in it: the number the
    /// marker `ledger.json` holds then, or a higher one.
    pub(super) const fn format(self) -> u64 {
        match self {
            Kind::Facts
            | Kind::Differing
            | Kind::Unreadable
            | Kind::Marks
            | Kind::Sightings
            | Kind::Corrections
            | Kind::Labels => FIRST_FORMAT,
            // The kinds of format 2 came in one release: a ledger that holds any
            // of them is refused by a build that reads format 1 alone. No release
            // wrote format 2 before the records of tool calls, run starts and
            // instructions, and the work placements, their keys, the work
            // declarations and the work tool calls with
            // their disputes (ADR-112), were added to it.
            Kind::Prompts
            | Kind::Stamps
            | Kind::WorkMarks
            | Kind::ToolCallTies
            | Kind::TieDisputes
            | Kind::TranscriptToolUses
            | Kind::ToolUseDisputes
            | Kind::RunStarts
            | Kind::RunStartDisputes
            | Kind::CallInstructions
            | Kind::CallInstructionDisputes
            | Kind::WorkPlacements
            | Kind::WorkPlacementKeys
            | Kind::WorkDeclarations
            | Kind::WorkToolCalls
            | Kind::WorkToolCallDisputes => 2,
            // A build that reads format 2 alone would label calls under the chart it
            // provides, whatever chart the ledger chose.
            Kind::Charts | Kind::ChartUses | Kind::Workspace => 3,
        }
    }
}

/// The highest format of any kind: the highest marker this build reads. It is
/// worked out from [`Kind::format`] and written nowhere else.
pub(super) const KNOWN: u64 = highest_format();

/// The highest [`Kind::format`] over [`Kind::ALL`].
const fn highest_format() -> u64 {
    let mut highest = FIRST_FORMAT;
    let mut index = 0;
    while index < Kind::ALL.len() {
        let format = Kind::ALL[index].format();
        if format > highest {
            highest = format;
        }
        index += 1;
    }
    highest
}

/// A differing record read back. The rest of the record (envelope, stored id,
/// fields) is checked on the way in and is not needed by a reader.
pub(super) struct DifferingRecord {
    /// The observation that was received and set aside.
    pub(super) observation: Observation,
}

/// Reads only the version member, whatever else the file holds.
#[derive(Deserialize)]
struct VersionProbe {
    v: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FactFileDto {
    v: u64,
    id: String,
    received_at: i64,
    adapter: AdapterDto,
    fact: FactDto,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DifferingFileDto {
    v: u64,
    id: String,
    received_at: i64,
    adapter: AdapterDto,
    fact: FactDto,
    stored_id: String,
    differing_fields: Vec<FieldDto>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnreadableFileDto {
    v: u64,
    digest: String,
    size: u64,
    reason: String,
    received_at: i64,
    adapter: AdapterDto,
    /// The session the input belonged to, when it could be told. A record
    /// written before the member existed has none, and so does one whose session
    /// could not be read from the input: both are read as of no session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
}

/// The marker file at the root of a ledger: only the format of the ledger.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkerDto {
    v: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AdapterDto {
    name: String,
    version: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FactDto {
    key: KeyDto,
    session_id: String,
    run: RunDto,
    prompt_id: MeasuredDto<String>,
    occurred_at: MeasuredDto<i64>,
    cache_write_split: MeasuredDto<SplitDto>,
    reported_cost: MeasuredDto<CostDto>,
    model: String,
    tokens: TokensDto,
    attributes: AttributesDto,
}

/// The attributes as a JSON object that keeps every entry it is given, in
/// order, so that a name written twice is seen and not collapsed by a map.
struct AttributesDto(Vec<(String, AttributeValueDto)>);

impl Serialize for AttributesDto {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, value) in &self.0 {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for AttributesDto {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct EntriesVisitor;

        impl<'de> Visitor<'de> for EntriesVisitor {
            type Value = AttributesDto;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object from attribute name to value")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = access.next_entry::<String, AttributeValueDto>()? {
                    entries.push(entry);
                }
                Ok(AttributesDto(entries))
            }
        }

        deserializer.deserialize_map(EntriesVisitor)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "path", rename_all = "snake_case", deny_unknown_fields)]
enum KeyDto {
    Event {
        request_id: String,
    },
    Transcript {
        message_id: String,
        request_id: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum RunDto {
    Main {},
    Agent { id: String, parent: ParentDto },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ParentDto {
    Main {},
    Agent { id: String },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MeasuredDto<T> {
    Present(T),
    Absent(AbsentDto),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AbsentDto {
    NotCarried,
    AmbiguousTranscript,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SplitDto {
    five_minutes: u64,
    one_hour: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CostDto {
    currency: CurrencyDto,
    amount: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CurrencyDto {
    Usd,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TokensDto {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AttributeValueDto {
    Text(String),
    Integer(i64),
    Boolean(bool),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FieldDto {
    Key,
    Session,
    Run,
    Prompt,
    Model,
    OccurredAt,
    Tokens,
    CacheWriteSplit,
    ReportedCost,
    Attributes,
}

// ---- the public face of this module -------------------------------------

/// The bytes of the file that holds `observation` and its `envelope`.
pub(super) fn encode_fact(
    observation: &Observation,
    envelope: &Envelope,
) -> Result<Vec<u8>, StoreError> {
    let dto = FactFileDto {
        v: VERSION,
        id: id_text(observation.id()),
        received_at: envelope.received_at().as_unix_nanos(),
        adapter: adapter_to_dto(envelope.adapter()),
        fact: fact_to_dto(observation.fact()),
    };
    serialize(&dto, "serializing a fact file")
}

/// The observation and envelope held by the fact file `bytes`, read from `location`.
pub(super) fn decode_fact(
    bytes: &[u8],
    location: &str,
) -> Result<(Observation, Envelope), StoreError> {
    let dto: FactFileDto = parse(bytes, location)?;
    receipt_from_dto(&dto.id, dto.received_at, dto.adapter, dto.fact)
        .map_err(|reason| unreadable(location, reason))
}

/// The bytes of the file that holds a differing observation `received`, the id
/// `stored` of the observation it differs from, and the `fields` it differs in.
pub(super) fn encode_differing(
    received: &Observation,
    envelope: &Envelope,
    stored: ObservationId,
    fields: &NonEmpty<FactField>,
) -> Result<Vec<u8>, StoreError> {
    let dto = DifferingFileDto {
        v: VERSION,
        id: id_text(received.id()),
        received_at: envelope.received_at().as_unix_nanos(),
        adapter: adapter_to_dto(envelope.adapter()),
        fact: fact_to_dto(received.fact()),
        stored_id: id_text(&stored),
        differing_fields: fields
            .as_slice()
            .iter()
            .copied()
            .map(field_to_dto)
            .collect(),
    };
    serialize(&dto, "serializing a differing record")
}

/// The differing record `bytes`, read from `location`, every member checked.
pub(super) fn decode_differing(
    bytes: &[u8],
    location: &str,
) -> Result<DifferingRecord, StoreError> {
    let dto: DifferingFileDto = parse(bytes, location)?;
    let (observation, _) = receipt_from_dto(&dto.id, dto.received_at, dto.adapter, dto.fact)
        .map_err(|reason| unreadable(location, reason))?;
    id_from_text(&dto.stored_id, "the stored id").map_err(|reason| unreadable(location, reason))?;
    if dto.differing_fields.is_empty() {
        return Err(unreadable(
            location,
            "no differing field is named".to_owned(),
        ));
    }
    Ok(DifferingRecord { observation })
}

/// The bytes of the file that holds the differing observation's fact: what
/// names a differing record (ADR-85, ADR-98). The id and the time of receipt are
/// not in it, so the same difference received again has the same bytes.
pub(super) fn fact_bytes(observation: &Observation) -> Result<Vec<u8>, StoreError> {
    serialize(&fact_to_dto(observation.fact()), "serializing a fact")
}

/// The bytes of the file that holds the record of an unreadable `input`.
pub(super) fn encode_unreadable(
    input: &UnreadableInput,
    envelope: &Envelope,
) -> Result<Vec<u8>, StoreError> {
    let dto = UnreadableFileDto {
        v: VERSION,
        digest: input.digest().as_str().to_owned(),
        size: input.size(),
        reason: input.reason().to_owned(),
        received_at: envelope.received_at().as_unix_nanos(),
        adapter: adapter_to_dto(envelope.adapter()),
        session_id: input.session().map(|session| session.as_str().to_owned()),
    };
    serialize(&dto, "serializing an unreadable-input record")
}

/// What an unreadable-input record holds that a reader needs: the digest, which
/// names the file, and the session, when one was told.
pub(super) struct UnreadableRecord {
    pub(super) digest: InputDigest,
    pub(super) session: Option<SessionId>,
}

/// The unreadable-input record `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_unreadable(
    bytes: &[u8],
    location: &str,
) -> Result<UnreadableRecord, StoreError> {
    let dto: UnreadableFileDto = parse(bytes, location)?;
    adapter_from_dto(dto.adapter).map_err(|reason| unreadable(location, reason))?;
    let digest = InputDigest::from_hex(&dto.digest)
        .map_err(|error| unreadable(location, format!("the digest is not valid: {error}")))?;
    let session = dto
        .session_id
        .as_deref()
        .map(|text| text_id::<SessionId>(text, "the session id"))
        .transpose()
        .map_err(|reason| unreadable(location, reason))?;
    Ok(UnreadableRecord { digest, session })
}

/// The bytes of the marker file of a ledger of `format`: `{"v":1}` for the first
/// format.
pub(super) fn encode_marker(format: u64) -> Result<Vec<u8>, StoreError> {
    serialize(&MarkerDto { v: format }, "serializing the ledger marker")
}

/// The format the marker file `bytes`, read from `location`, says the ledger is
/// at: a number from [`FIRST_FORMAT`] to [`KNOWN`].
///
/// A marker of a later format is [`StoreError::NewerLedger`], whatever else it
/// holds: this build cannot know what a later format added. One that is not a
/// marker, or names no format (0), or holds a member this build does not list, is
/// [`StoreError::Unreadable`].
pub(super) fn decode_marker(bytes: &[u8], location: &str) -> Result<u64, StoreError> {
    let probe: VersionProbe = serde_json::from_slice(bytes)
        .map_err(|error| unreadable(location, format!("not a ledger marker: {error}")))?;
    if probe.v > KNOWN {
        return Err(StoreError::NewerLedger {
            location: location.to_owned(),
            found: probe.v,
            known: KNOWN,
        });
    }
    let marker: MarkerDto =
        serde_json::from_slice(bytes).map_err(|error| unreadable(location, error.to_string()))?;
    if marker.v < FIRST_FORMAT {
        return Err(unreadable(
            location,
            format!(
                "format {} is not known; this build reads formats {FIRST_FORMAT} to {KNOWN}",
                marker.v
            ),
        ));
    }
    Ok(marker.v)
}

// ---- reading and writing bytes ------------------------------------------

pub(super) fn unreadable(location: &str, reason: String) -> StoreError {
    StoreError::Unreadable {
        location: location.to_owned(),
        reason,
    }
}

pub(super) fn serialize<T: Serialize>(dto: &T, context: &str) -> Result<Vec<u8>, StoreError> {
    // Encoding these DTOs to JSON cannot fail: they hold only strings, integers
    // and objects with string keys, and writing to memory does not fail. The
    // error is still mapped, and not hidden, in case a DTO ever stops being so.
    serde_json::to_vec(dto).map_err(|error| StoreError::Io {
        context: context.to_owned(),
        source: std::io::Error::other(error),
    })
}

/// Reads the version first, then the whole file as `T`.
pub(super) fn parse<T: DeserializeOwned>(bytes: &[u8], location: &str) -> Result<T, StoreError> {
    let probe: VersionProbe = serde_json::from_slice(bytes)
        .map_err(|error| unreadable(location, format!("not a stored file: {error}")))?;
    if probe.v != VERSION {
        return Err(unreadable(
            location,
            format!(
                "version {} is not known; this build reads version {VERSION}",
                probe.v
            ),
        ));
    }
    serde_json::from_slice(bytes).map_err(|error| unreadable(location, error.to_string()))
}

// ---- domain to DTO: total -----------------------------------------------

fn id_text(id: &ObservationId) -> String {
    id.as_uuid().hyphenated().to_string()
}

pub(super) fn adapter_to_dto(adapter: &AdapterId) -> AdapterDto {
    AdapterDto {
        name: adapter.name().to_owned(),
        version: adapter.version().to_owned(),
    }
}

fn fact_to_dto(fact: &Fact) -> FactDto {
    FactDto {
        key: key_to_dto(fact.key()),
        session_id: fact.session().as_str().to_owned(),
        run: run_to_dto(fact.run()),
        prompt_id: measured_to_dto(fact.prompt(), |prompt| prompt.as_str().to_owned()),
        occurred_at: measured_to_dto(fact.occurred_at(), |at| at.as_unix_nanos()),
        cache_write_split: measured_to_dto(fact.cache_write_split(), |split| SplitDto {
            five_minutes: split.five_minutes(),
            one_hour: split.one_hour(),
        }),
        reported_cost: measured_to_dto(fact.reported_cost(), |cost| CostDto {
            currency: match cost.currency() {
                Currency::Usd => CurrencyDto::Usd,
            },
            amount: cost.amount().to_string(),
        }),
        model: fact.model().as_str().to_owned(),
        tokens: TokensDto {
            input: fact.tokens().input(),
            output: fact.tokens().output(),
            cache_read: fact.tokens().cache_read(),
            cache_write: fact.tokens().cache_write(),
        },
        attributes: AttributesDto(
            fact.attributes()
                .iter()
                .map(|(name, value)| (name.as_str().to_owned(), attribute_to_dto(value)))
                .collect(),
        ),
    }
}

fn key_to_dto(key: &ObservationKey) -> KeyDto {
    match key {
        ObservationKey::Event(request) => KeyDto::Event {
            request_id: request.as_str().to_owned(),
        },
        ObservationKey::Transcript(message, request) => KeyDto::Transcript {
            message_id: message.as_str().to_owned(),
            request_id: request.as_str().to_owned(),
        },
    }
}

fn run_to_dto(run: &RunRef) -> RunDto {
    match run {
        RunRef::Main => RunDto::Main {},
        RunRef::Agent { id, parent } => RunDto::Agent {
            id: id.as_str().to_owned(),
            parent: match parent {
                Parent::Main => ParentDto::Main {},
                Parent::Agent(agent) => ParentDto::Agent {
                    id: agent.as_str().to_owned(),
                },
            },
        },
    }
}

fn measured_to_dto<T, U>(measured: &Measured<T>, present: impl FnOnce(&T) -> U) -> MeasuredDto<U> {
    match measured {
        Measured::Present(value) => MeasuredDto::Present(present(value)),
        Measured::Absent(AbsentReason::NotCarried) => MeasuredDto::Absent(AbsentDto::NotCarried),
        Measured::Absent(AbsentReason::AmbiguousTranscript) => {
            MeasuredDto::Absent(AbsentDto::AmbiguousTranscript)
        }
    }
}

fn attribute_to_dto(value: &AttributeValue) -> AttributeValueDto {
    match value {
        AttributeValue::Text(text) => AttributeValueDto::Text(text.clone()),
        AttributeValue::Integer(number) => AttributeValueDto::Integer(*number),
        AttributeValue::Boolean(flag) => AttributeValueDto::Boolean(*flag),
    }
}

fn field_to_dto(field: FactField) -> FieldDto {
    match field {
        FactField::Key => FieldDto::Key,
        FactField::Session => FieldDto::Session,
        FactField::Run => FieldDto::Run,
        FactField::Prompt => FieldDto::Prompt,
        FactField::Model => FieldDto::Model,
        FactField::OccurredAt => FieldDto::OccurredAt,
        FactField::Tokens => FieldDto::Tokens,
        FactField::CacheWriteSplit => FieldDto::CacheWriteSplit,
        FactField::ReportedCost => FieldDto::ReportedCost,
        FactField::Attributes => FieldDto::Attributes,
    }
}

// ---- DTO to domain: checked ---------------------------------------------

fn id_from_text(text: &str, what: &str) -> Result<ObservationId, String> {
    let uuid = Uuid::parse_str(text).map_err(|error| format!("{what} is not a UUID: {error}"))?;
    // One written form only, so a name made from an id and the id read from the
    // file cannot disagree by case or by hyphens.
    if uuid.hyphenated().to_string() != text {
        return Err(format!(
            "{what} is not a UUID in its canonical form (hyphenated, lowercase)"
        ));
    }
    Ok(ObservationId::from_uuid(uuid))
}

pub(super) fn text_id<T>(text: &str, what: &str) -> Result<T, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    T::try_from(text).map_err(|error| format!("{what} is not valid: {error}"))
}

/// The adapter a file names, checked by the adapter's own constructor.
pub(super) fn adapter_from_dto(adapter: AdapterDto) -> Result<AdapterId, String> {
    AdapterId::new(&adapter.name, &adapter.version)
        .map_err(|error| format!("the adapter is not valid: {error}"))
}

/// Reads what the two file kinds share: the observation and its envelope.
fn receipt_from_dto(
    id: &str,
    received_at: i64,
    adapter: AdapterDto,
    fact: FactDto,
) -> Result<(Observation, Envelope), String> {
    let id = id_from_text(id, "the observation id")?;
    let adapter = adapter_from_dto(adapter)?;
    let envelope = Envelope::new(Timestamp::from_unix_nanos(received_at), adapter);
    Ok((Observation::new(id, fact_from_dto(fact)?), envelope))
}

fn fact_from_dto(dto: FactDto) -> Result<Fact, String> {
    Ok(Fact::new(
        key_from_dto(dto.key)?,
        text_id::<SessionId>(&dto.session_id, "the session id")?,
        run_from_dto(dto.run)?,
        measured_from_dto(dto.prompt_id, |text| {
            text_id::<PromptId>(&text, "the prompt id")
        })?,
        text_id::<ModelId>(&dto.model, "the model")?,
        measured_from_dto(dto.occurred_at, |nanos| {
            Ok(Timestamp::from_unix_nanos(nanos))
        })?,
        TokenCounts::new(
            dto.tokens.input,
            dto.tokens.output,
            dto.tokens.cache_read,
            dto.tokens.cache_write,
        ),
        measured_from_dto(dto.cache_write_split, |split| {
            Ok(CacheWriteSplit::new(split.five_minutes, split.one_hour))
        })?,
        measured_from_dto(dto.reported_cost, cost_from_dto)?,
        attributes_from_dto(dto.attributes)?,
    ))
}

fn key_from_dto(dto: KeyDto) -> Result<ObservationKey, String> {
    match dto {
        KeyDto::Event { request_id } => Ok(ObservationKey::Event(text_id::<RequestId>(
            &request_id,
            "the request id",
        )?)),
        KeyDto::Transcript {
            message_id,
            request_id,
        } => Ok(ObservationKey::Transcript(
            text_id::<MessageId>(&message_id, "the message id")?,
            text_id::<RequestId>(&request_id, "the request id")?,
        )),
    }
}

fn run_from_dto(dto: RunDto) -> Result<RunRef, String> {
    match dto {
        RunDto::Main {} => Ok(RunRef::Main),
        RunDto::Agent { id, parent } => Ok(RunRef::Agent {
            id: text_id::<AgentId>(&id, "the agent id")?,
            parent: match parent {
                ParentDto::Main {} => Parent::Main,
                ParentDto::Agent { id } => {
                    Parent::Agent(text_id::<AgentId>(&id, "the parent agent id")?)
                }
            },
        }),
    }
}

fn measured_from_dto<T, U>(
    dto: MeasuredDto<U>,
    present: impl FnOnce(U) -> Result<T, String>,
) -> Result<Measured<T>, String> {
    match dto {
        MeasuredDto::Present(value) => present(value).map(Measured::Present),
        MeasuredDto::Absent(AbsentDto::NotCarried) => {
            Ok(Measured::Absent(AbsentReason::NotCarried))
        }
        MeasuredDto::Absent(AbsentDto::AmbiguousTranscript) => {
            Ok(Measured::Absent(AbsentReason::AmbiguousTranscript))
        }
    }
}

fn cost_from_dto(dto: CostDto) -> Result<ReportedCost, String> {
    let currency = match dto.currency {
        CurrencyDto::Usd => Currency::Usd,
    };
    let amount = dto
        .amount
        .parse::<Decimal>()
        .map_err(|error| format!("the reported cost is not a decimal: {error}"))?;
    Ok(ReportedCost::new(currency, amount))
}

fn attributes_from_dto(dto: AttributesDto) -> Result<Attributes, String> {
    let mut pairs = Vec::with_capacity(dto.0.len());
    for (name, value) in dto.0 {
        let name = text_id::<AttributeName>(&name, "an attribute name")?;
        let value = match value {
            AttributeValueDto::Text(text) => AttributeValue::Text(text),
            AttributeValueDto::Integer(number) => AttributeValue::Integer(number),
            AttributeValueDto::Boolean(flag) => AttributeValue::Boolean(flag),
        };
        pairs.push((name, value));
    }
    Attributes::new(pairs).map_err(|error| format!("the attributes are not valid: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::observation::fixtures::FactSpec;

    /// The bytes that pin format version 1.
    const GOLDEN: &str = include_str!("../../../../tests/golden/observation-v1.json");

    fn observation_id() -> ObservationId {
        ObservationId::from_uuid(Uuid::from_u128(0x018f_0000_0000_7000_8000_0000_0000_0001))
    }

    fn envelope() -> Envelope {
        Envelope::new(
            Timestamp::from_unix_nanos(1_700_000_000_000_000_000),
            AdapterId::new("claude-code-events", "1.2.0").expect("valid adapter"),
        )
    }

    fn name(text: &str) -> AttributeName {
        AttributeName::try_from(text).expect("valid name")
    }

    /// The observation the golden file holds: every member present.
    fn full_observation() -> Observation {
        let mut spec = FactSpec::transcript("msg_01", "req_01");
        spec.session = SessionId::try_from("sess_01").expect("valid");
        spec.run = RunRef::Agent {
            id: AgentId::try_from("agent_a").expect("valid"),
            parent: Parent::Agent(AgentId::try_from("agent_p").expect("valid")),
        };
        spec.prompt = Measured::Present(PromptId::try_from("prompt_01").expect("valid"));
        spec.model = ModelId::try_from("claude-sonnet").expect("valid");
        spec.occurred_at = Measured::Present(Timestamp::from_unix_nanos(1_699_999_999_000_000_000));
        spec.tokens = TokenCounts::new(10, 20, 30, 7);
        spec.cache_write_split = Measured::Present(CacheWriteSplit::new(3, 4));
        spec.reported_cost = Measured::Present(ReportedCost::new(
            Currency::Usd,
            "0.0421".parse::<Decimal>().expect("valid decimal"),
        ));
        spec.attributes = Attributes::new(vec![
            (name("streamed"), AttributeValue::Boolean(true)),
            (name("attempt"), AttributeValue::Integer(2)),
            (name("label"), AttributeValue::Text("x".to_owned())),
        ])
        .expect("no duplicate");
        Observation::new(observation_id(), spec.build())
    }

    /// An observation with nothing optional: absent values, the main run, no
    /// attributes.
    fn minimal_observation() -> Observation {
        let mut spec = FactSpec::event("r1");
        spec.prompt = Measured::Absent(AbsentReason::NotCarried);
        spec.occurred_at = Measured::Absent(AbsentReason::AmbiguousTranscript);
        spec.cache_write_split = Measured::Absent(AbsentReason::NotCarried);
        spec.reported_cost = Measured::Absent(AbsentReason::AmbiguousTranscript);
        Observation::new(observation_id(), spec.build())
    }

    fn round_trip(observation: &Observation) -> (Observation, Envelope) {
        let bytes = encode_fact(observation, &envelope()).expect("encoded");
        decode_fact(&bytes, "loc").expect("decoded")
    }

    fn is_unreadable(result: Result<(Observation, Envelope), StoreError>) -> bool {
        matches!(result, Err(StoreError::Unreadable { ref location, .. }) if location == "loc")
    }

    fn golden_with(from: &str, to: &str) -> Vec<u8> {
        assert!(GOLDEN.contains(from), "the golden file has {from}");
        GOLDEN.replacen(from, to, 1).into_bytes()
    }

    #[test]
    fn a_fully_populated_observation_round_trips() {
        let observation = full_observation();
        let (read, read_envelope) = round_trip(&observation);
        assert_eq!(read, observation);
        assert_eq!(read_envelope, envelope());
    }

    #[test]
    fn a_minimal_observation_round_trips() {
        let observation = minimal_observation();
        let (read, read_envelope) = round_trip(&observation);
        assert_eq!(read, observation);
        assert_eq!(read_envelope, envelope());
    }

    #[test]
    fn a_zero_is_not_an_absence_after_a_round_trip() {
        let mut spec = FactSpec::event("r1");
        spec.cache_write_split = Measured::Present(CacheWriteSplit::new(0, 0));
        let observation = Observation::new(observation_id(), spec.build());
        let (read, _) = round_trip(&observation);
        assert_eq!(
            read.fact().cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(0, 0))
        );
    }

    #[test]
    fn an_unreadable_record_round_trips_and_has_the_documented_members() {
        let digest = InputDigest::from_hex(&"ab".repeat(32)).expect("valid");
        let input = UnreadableInput::new(digest.clone(), 12, "not valid JSON".to_owned());
        let bytes = encode_unreadable(&input, &envelope()).expect("encoded");
        let record = decode_unreadable(&bytes, "loc").expect("decoded");
        assert_eq!(record.digest, digest);
        assert_eq!(record.session, None);
        let text = String::from_utf8(bytes).expect("utf-8");
        assert_eq!(
            text,
            format!(
                r#"{{"v":1,"digest":"{}","size":12,"reason":"not valid JSON","received_at":1700000000000000000,"adapter":{{"name":"claude-code-events","version":"1.2.0"}}}}"#,
                "ab".repeat(32)
            )
        );
    }

    #[test]
    fn an_unreadable_record_of_a_session_says_so_and_reads_back() {
        let digest = InputDigest::from_hex(&"ab".repeat(32)).expect("valid");
        let session = SessionId::try_from("sess_01").expect("valid");
        let input = UnreadableInput::new(digest, 12, "r".to_owned()).in_session(session.clone());
        let bytes = encode_unreadable(&input, &envelope()).expect("encoded");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(text.ends_with(
            r#""adapter":{"name":"claude-code-events","version":"1.2.0"},"session_id":"sess_01"}"#
        ));
        let record = decode_unreadable(&bytes, "loc").expect("decoded");
        assert_eq!(record.session, Some(session));
    }

    #[test]
    fn an_unreadable_record_with_a_session_id_that_is_not_valid_is_refused() {
        let bad = format!(
            r#"{{"v":1,"digest":"{}","size":1,"reason":"r","received_at":1,"adapter":{{"name":"a","version":"1"}},"session_id":""}}"#,
            "0".repeat(64)
        );
        assert!(decode_unreadable(bad.as_bytes(), "loc").is_err());
    }

    #[test]
    fn a_differing_record_is_named_by_its_fact_and_not_by_its_id_or_its_time() {
        let received = full_observation();
        let again = Observation::new(
            ObservationId::from_uuid(Uuid::from_u128(99)),
            received.fact().clone(),
        );
        assert_eq!(
            fact_bytes(&received).expect("bytes"),
            fact_bytes(&again).expect("bytes")
        );
        let other = minimal_observation();
        assert_ne!(
            fact_bytes(&received).expect("bytes"),
            fact_bytes(&other).expect("bytes")
        );
    }

    /// The bytes that pin the marker of the ledger.
    const MARKER: &str = include_str!("../../../../tests/golden/ledger-v1.json");

    #[test]
    fn the_marker_is_the_golden_file_and_reads_back() {
        assert_eq!(
            String::from_utf8(encode_marker(FIRST_FORMAT).expect("encoded")).expect("utf-8"),
            MARKER
        );
        assert_eq!(
            decode_marker(MARKER.as_bytes(), "loc").expect("read"),
            FIRST_FORMAT
        );
    }

    #[test]
    fn a_marker_of_a_later_format_says_the_ledger_is_newer_whatever_else_it_holds() {
        let later = KNOWN + 1;
        let marker = format!(r#"{{"v":{later},"layout":"other"}}"#);
        match decode_marker(marker.as_bytes(), "loc") {
            Err(StoreError::NewerLedger {
                location,
                found,
                known,
            }) => {
                assert_eq!((location.as_str(), found, known), ("loc", later, KNOWN));
            }
            other => panic!("expected NewerLedger, got {other:?}"),
        }
    }

    #[test]
    fn a_marker_that_is_not_a_marker_is_unreadable() {
        for bytes in [
            &b"not json"[..],
            br#"{"v":0}"#,
            br#"{"v":1,"extra":true}"#,
            br#"{}"#,
        ] {
            assert!(matches!(
                decode_marker(bytes, "loc"),
                Err(StoreError::Unreadable { .. })
            ));
        }
    }

    #[test]
    fn an_unreadable_record_with_a_bad_digest_or_an_added_member_is_refused() {
        let good = format!(
            r#"{{"v":1,"digest":"{}","size":1,"reason":"r","received_at":1,"adapter":{{"name":"a","version":"1"}}}}"#,
            "0".repeat(64)
        );
        assert!(decode_unreadable(good.as_bytes(), "loc").is_ok());
        let bad_digest = good.replace(&"0".repeat(64), "XYZ");
        assert!(decode_unreadable(bad_digest.as_bytes(), "loc").is_err());
        let extra = good.replace(r#""size":1,"#, r#""size":1,"extra":0,"#);
        assert!(decode_unreadable(extra.as_bytes(), "loc").is_err());
        let other_version = good.replace(r#""v":1"#, r#""v":2"#);
        assert!(decode_unreadable(other_version.as_bytes(), "loc").is_err());
    }

    #[test]
    fn a_differing_record_round_trips() {
        let received = full_observation();
        let stored = ObservationId::from_uuid(Uuid::from_u128(7));
        let fields = NonEmpty::new(vec![FactField::Model, FactField::Tokens]).expect("two");
        let bytes = encode_differing(&received, &envelope(), stored, &fields).expect("encoded");
        let record = decode_differing(&bytes, "loc").expect("decoded");
        assert_eq!(record.observation, received);
        let text = String::from_utf8(bytes).expect("utf-8");
        assert!(text.contains(r#""stored_id":"00000000-0000-0000-0000-000000000007""#));
        assert!(text.contains(r#""differing_fields":["model","tokens"]"#));
    }

    #[test]
    fn every_fact_field_has_a_stored_name_that_reads_back() {
        let all = [
            FactField::Key,
            FactField::Session,
            FactField::Run,
            FactField::Prompt,
            FactField::Model,
            FactField::OccurredAt,
            FactField::Tokens,
            FactField::CacheWriteSplit,
            FactField::ReportedCost,
            FactField::Attributes,
        ];
        let fields = NonEmpty::new(all.to_vec()).expect("ten");
        let bytes = encode_differing(
            &minimal_observation(),
            &envelope(),
            ObservationId::from_uuid(Uuid::from_u128(7)),
            &fields,
        )
        .expect("encoded");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(text.contains(
            r#""differing_fields":["key","session","run","prompt","model","occurred_at","tokens","cache_write_split","reported_cost","attributes"]"#
        ));
        assert!(decode_differing(&bytes, "loc").is_ok());
    }

    #[test]
    fn an_attribute_name_written_twice_is_unreadable() {
        let bytes = golden_with(
            r#""attempt":{"integer":2},"#,
            r#""attempt":{"integer":2},"attempt":{"integer":3},"#,
        );
        match decode_fact(&bytes, "loc") {
            Err(StoreError::Unreadable { reason, .. }) => {
                assert!(reason.contains("attributes"), "{reason}");
            }
            other => panic!("expected Unreadable, got {other:?}"),
        }
    }

    #[test]
    fn a_uuid_that_is_not_hyphenated_lowercase_is_unreadable() {
        let simple = golden_with(
            "018f0000-0000-7000-8000-000000000001",
            "018f0000000070008000000000000001",
        );
        assert!(is_unreadable(decode_fact(&simple, "loc")));
        let upper = golden_with(
            "018f0000-0000-7000-8000-000000000001",
            "018F0000-0000-7000-8000-000000000001",
        );
        assert!(is_unreadable(decode_fact(&upper, "loc")));
    }

    #[test]
    fn a_stored_id_that_is_not_hyphenated_lowercase_is_unreadable() {
        let bytes = encode_differing(
            &minimal_observation(),
            &envelope(),
            ObservationId::from_uuid(Uuid::from_u128(0xabc)),
            &NonEmpty::new(vec![FactField::Tokens]).expect("one"),
        )
        .expect("encoded");
        let text = String::from_utf8(bytes).expect("utf-8");
        assert!(text.contains("00000000-0000-0000-0000-000000000abc"));
        let upper = text.replace(
            "00000000-0000-0000-0000-000000000abc",
            "00000000-0000-0000-0000-000000000ABC",
        );
        let simple = text.replace(
            "00000000-0000-0000-0000-000000000abc",
            "00000000000000000000000000000abc",
        );
        for broken in [upper, simple] {
            assert!(matches!(
                decode_differing(broken.as_bytes(), "loc"),
                Err(StoreError::Unreadable { .. })
            ));
        }
    }

    #[test]
    fn the_golden_file_is_exactly_what_version_1_writes() {
        let bytes = encode_fact(&full_observation(), &envelope()).expect("encoded");
        assert_eq!(String::from_utf8(bytes).expect("utf-8"), GOLDEN);
    }

    #[test]
    fn the_golden_file_reads_back_as_the_same_observation() {
        let (read, read_envelope) = decode_fact(GOLDEN.as_bytes(), "loc").expect("decoded");
        assert_eq!(read, full_observation());
        assert_eq!(read_envelope, envelope());
    }

    #[test]
    fn a_text_that_is_not_a_uuid_is_unreadable() {
        let bytes = golden_with("018f0000-0000-7000-8000-000000000001", "not-a-uuid");
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_empty_id_is_unreadable() {
        let bytes = golden_with(r#""session_id":"sess_01""#, r#""session_id":"""#);
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_id_with_a_line_break_is_unreadable() {
        let bytes = golden_with(r#""model":"claude-sonnet""#, r#""model":"claude\nsonnet""#);
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_unknown_path_is_unreadable() {
        let bytes = golden_with(r#""path":"transcript""#, r#""path":"mystery""#);
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_unknown_version_is_unreadable_and_says_so() {
        let bytes = golden_with(r#""v":1"#, r#""v":2"#);
        match decode_fact(&bytes, "loc") {
            Err(StoreError::Unreadable { reason, .. }) => {
                assert!(reason.contains("version 2"), "{reason}");
            }
            other => panic!("expected Unreadable, got {other:?}"),
        }
    }

    #[test]
    fn an_unknown_member_is_unreadable() {
        let bytes = golden_with(
            r#""model":"claude-sonnet""#,
            r#""model":"claude-sonnet","extra":1"#,
        );
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn a_parent_without_an_agent_is_unreadable() {
        let bytes = golden_with(
            r#""run":{"kind":"agent","id":"agent_a","parent":{"kind":"agent","id":"agent_p"}}"#,
            r#""run":{"kind":"main","parent":{"kind":"agent","id":"agent_p"}}"#,
        );
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_agent_run_without_its_agent_id_is_unreadable() {
        let bytes = golden_with(
            r#""run":{"kind":"agent","id":"agent_a","parent":{"kind":"agent","id":"agent_p"}}"#,
            r#""run":{"kind":"agent","parent":{"kind":"main"}}"#,
        );
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn a_bad_decimal_is_unreadable() {
        let bytes = golden_with(r#""amount":"0.0421""#, r#""amount":"4e-2""#);
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_unknown_absent_reason_is_unreadable() {
        let bytes = golden_with(
            r#""prompt_id":{"present":"prompt_01"}"#,
            r#""prompt_id":{"absent":"lost"}"#,
        );
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn an_empty_adapter_name_is_unreadable() {
        let bytes = golden_with(r#""name":"claude-code-events""#, r#""name":"""#);
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn a_count_that_is_negative_is_unreadable() {
        let bytes = golden_with(r#""input":10"#, r#""input":-10"#);
        assert!(is_unreadable(decode_fact(&bytes, "loc")));
    }

    #[test]
    fn a_file_cut_in_half_is_unreadable() {
        let half = &GOLDEN.as_bytes()[..GOLDEN.len() / 2];
        assert!(is_unreadable(decode_fact(half, "loc")));
    }

    #[test]
    fn a_file_that_is_not_json_is_unreadable() {
        assert!(is_unreadable(decode_fact(b"not json", "loc")));
    }

    #[test]
    fn a_differing_record_without_fields_is_unreadable() {
        let bytes = encode_differing(
            &minimal_observation(),
            &envelope(),
            ObservationId::from_uuid(Uuid::from_u128(7)),
            &NonEmpty::new(vec![FactField::Tokens]).expect("one"),
        )
        .expect("encoded");
        let text = String::from_utf8(bytes).expect("utf-8");
        let emptied = text.replace(
            r#""differing_fields":["tokens"]"#,
            r#""differing_fields":[]"#,
        );
        assert!(matches!(
            decode_differing(emptied.as_bytes(), "loc"),
            Err(StoreError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_differing_record_with_a_bad_stored_id_is_unreadable() {
        let bytes = encode_differing(
            &minimal_observation(),
            &envelope(),
            ObservationId::from_uuid(Uuid::from_u128(7)),
            &NonEmpty::new(vec![FactField::Tokens]).expect("one"),
        )
        .expect("encoded");
        let text = String::from_utf8(bytes).expect("utf-8");
        let broken = text.replace("00000000-0000-0000-0000-000000000007", "seven");
        assert!(matches!(
            decode_differing(broken.as_bytes(), "loc"),
            Err(StoreError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_fact_file_is_not_a_differing_record() {
        assert!(matches!(
            decode_differing(GOLDEN.as_bytes(), "loc"),
            Err(StoreError::Unreadable { .. })
        ));
    }
}
