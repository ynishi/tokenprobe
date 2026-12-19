//! The shapes of the files of a work placement, of a sender's key and of a work
//! declaration, and the mapping between them and the domain.
//!
//! The rules of the format and the members of each file are in the module doc
//! of [`super`]. They follow the conventions of [`super::work_dto`], but for
//! one: a member that may be absent is written as `null`, and is still never
//! left out.
//!
//! ```text
//! write   Placement | SentKey | WorkDeclaration ──(total)──> DTO ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> the value
//!                  └─ not JSON, unknown version, unknown or missing member, an
//!                     id or a key the domain refuses, a word that is not one,
//!                     an estimate whose method is null
//!                          ─> StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - Every member is written; one that may be absent is `null` when it is, and
//!   a file that leaves it out is refused, so nothing is filled in.
//! - A value is built with the constructors of the domain and nothing else.
//! - A time is data: it is neither the name of the file nor compared.
//! - No file holds a path, the text of a prompt or anything of what was done:
//!   ids and words only.

use serde::{Deserialize, Deserializer, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::commit::{CommitHash, ObjectHash};
use crate::domain::ids::{BatchId, MethodId, PromptId, RequestId, SendKey, SessionId, WriterName};
use crate::domain::placement::{
    Basis, Grounds, Placement, PlacementContent, PlacementKey, PlacementSays, PlacementSubject,
    SentKey, WorkDeclaration,
};
use crate::domain::prompt::PromptRef;
use crate::domain::time::Timestamp;
use crate::domain::work::{WorkId, WorkLabel};

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id, unreadable,
};

/// Reads a member that may be `null`, and refuses a file that leaves it out:
/// with a reader of its own, a missing member is an error and not `None`.
fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

// ---- what the files share ------------------------------------------------------

/// The subject of a placement.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SubjectDto {
    /// A prompt, by its session and its prompt id.
    Prompt(PromptSubjectDto),
    /// A call, by its request id.
    Call(CallSubjectDto),
    /// A commit, by its full hash (ADR-114).
    Commit(CommitSubjectDto),
}

/// A commit as a subject.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitSubjectDto {
    /// The full hash of the commit: 40 lowercase hexadecimal characters.
    hash: String,
}

/// A prompt as a subject.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PromptSubjectDto {
    /// The session of the prompt.
    session: String,
    /// The id of the prompt.
    prompt: String,
}

/// A call as a subject.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallSubjectDto {
    /// The request id of the call.
    request: String,
}

/// What a placement says.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SaysDto {
    /// The subject is in this piece of work.
    Work(String),
    /// The subject is in no piece of work.
    #[serde(rename = "none")]
    NoWork,
    /// What was put before is withdrawn.
    Withdraw,
}

/// The basis of a placement.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum BasisDto {
    /// An estimate made afterwards.
    Estimate,
    /// Said by a person or an agent.
    Stated,
    /// Put in to check the tool.
    Test,
}

fn subject_to_dto(subject: &PlacementSubject) -> SubjectDto {
    match subject {
        PlacementSubject::Prompt(prompt) => SubjectDto::Prompt(PromptSubjectDto {
            session: prompt.session().as_str().to_owned(),
            prompt: prompt.prompt().as_str().to_owned(),
        }),
        PlacementSubject::Call(request) => SubjectDto::Call(CallSubjectDto {
            request: request.as_str().to_owned(),
        }),
        PlacementSubject::Commit(commit) => SubjectDto::Commit(CommitSubjectDto {
            hash: commit.as_str().to_owned(),
        }),
    }
}

fn subject_from_dto(subject: SubjectDto) -> Result<PlacementSubject, String> {
    match subject {
        SubjectDto::Prompt(prompt) => Ok(PlacementSubject::Prompt(PromptRef::new(
            text_id::<SessionId>(&prompt.session, "the session of the subject")?,
            text_id::<PromptId>(&prompt.prompt, "the prompt id of the subject")?,
        ))),
        SubjectDto::Call(call) => Ok(PlacementSubject::Call(text_id::<RequestId>(
            &call.request,
            "the request id of the subject",
        )?)),
        // The repository said it is a commit when the placement was received
        // (ADR-114); a file keeps only what was received then.
        SubjectDto::Commit(commit) => ObjectHash::try_from(commit.hash.as_str())
            .map(|object| PlacementSubject::Commit(CommitHash::from_object(object)))
            .map_err(|error| format!("the commit of the subject is not valid: {error}")),
    }
}

fn says_to_dto(says: &PlacementSays) -> SaysDto {
    match says {
        PlacementSays::Work(work) => SaysDto::Work(work.as_str().to_owned()),
        PlacementSays::NoWork => SaysDto::NoWork,
        PlacementSays::Withdraw => SaysDto::Withdraw,
    }
}

fn says_from_dto(says: SaysDto) -> Result<PlacementSays, String> {
    match says {
        SaysDto::Work(work) => Ok(PlacementSays::Work(text_id::<WorkId>(
            &work,
            "the work id",
        )?)),
        SaysDto::NoWork => Ok(PlacementSays::NoWork),
        SaysDto::Withdraw => Ok(PlacementSays::Withdraw),
    }
}

fn basis_to_dto(basis: Basis) -> BasisDto {
    match basis {
        Basis::Estimate => BasisDto::Estimate,
        Basis::Stated => BasisDto::Stated,
        Basis::Test => BasisDto::Test,
    }
}

fn basis_from_dto(basis: BasisDto) -> Basis {
    match basis {
        BasisDto::Estimate => Basis::Estimate,
        BasisDto::Stated => Basis::Stated,
        BasisDto::Test => Basis::Test,
    }
}

/// The grounds the members `basis` and `method` hold; an estimate whose method
/// is `null` is refused, since an estimate always names its method.
fn grounds_from_dto(basis: BasisDto, method: Option<String>) -> Result<Grounds, String> {
    Grounds::of(
        basis_from_dto(basis),
        optional_id::<MethodId>(method, "the method")?,
    )
    .ok_or_else(|| "a placement of basis estimate names no method".to_owned())
}

fn after_from_text(after: Option<String>, what: &str) -> Result<Option<PlacementKey>, String> {
    after
        .map(|text| {
            PlacementKey::from_hex(&text).map_err(|error| format!("{what} is not valid: {error}"))
        })
        .transpose()
}

fn optional_id<T>(text: Option<String>, what: &str) -> Result<Option<T>, String>
where
    T: for<'a> TryFrom<&'a str, Error = crate::domain::ids::IdError>,
{
    text.map(|text| text_id::<T>(&text, what)).transpose()
}

// ---- work placements ------------------------------------------------------------

/// The file of one work placement.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlacementFileDto {
    /// The version of the format.
    v: u64,
    /// The command that received the placement, with its version (ADR-38).
    adapter: AdapterDto,
    /// What it puts somewhere.
    subject: SubjectDto,
    /// The name of the placement of the same subject it follows, `null` for the
    /// first: 64 lowercase hexadecimal characters.
    #[serde(deserialize_with = "present_or_null")]
    after: Option<String>,
    /// What it says.
    says: SaysDto,
    /// What it rests on.
    basis: BasisDto,
    /// The method that made it, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    method: Option<String>,
    /// The name its writer gives.
    writer: String,
    /// The key its sender gave, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    key: Option<String>,
    /// The batch it was sent in, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    batch: Option<String>,
    /// When it was received, in nanoseconds since the Unix epoch.
    placed_at: i64,
    /// The session the command ran in, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    made_in: Option<String>,
}

/// The bytes of the file that holds `placement`, received by `adapter`.
pub(super) fn encode_placement(
    placement: &Placement,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = PlacementFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        subject: subject_to_dto(placement.subject()),
        after: placement.after().map(PlacementKey::to_hex),
        says: says_to_dto(placement.says()),
        basis: basis_to_dto(placement.basis()),
        method: placement.method().map(|method| method.as_str().to_owned()),
        writer: placement.writer().as_str().to_owned(),
        key: placement.key().map(|key| key.as_str().to_owned()),
        batch: placement.batch().map(|batch| batch.as_str().to_owned()),
        placed_at: placement.placed_at().as_unix_nanos(),
        made_in: placement
            .made_in()
            .map(|session| session.as_str().to_owned()),
    };
    serialize(&dto, "serializing a work placement file")
}

/// The placement held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_placement(bytes: &[u8], location: &str) -> Result<Placement, StoreError> {
    let dto: PlacementFileDto = parse(bytes, location)?;
    placement_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn placement_from_dto(dto: PlacementFileDto) -> Result<Placement, String> {
    adapter_from_dto(dto.adapter)?;
    let content = PlacementContent::new(
        subject_from_dto(dto.subject)?,
        says_from_dto(dto.says)?,
        grounds_from_dto(dto.basis, dto.method)?,
        text_id::<WriterName>(&dto.writer, "the writer")?,
    );
    Ok(Placement::new(
        content,
        after_from_text(dto.after, "the placement followed")?,
        optional_id::<SendKey>(dto.key, "the key")?,
        optional_id::<BatchId>(dto.batch, "the batch")?,
        Timestamp::from_unix_nanos(dto.placed_at),
        optional_id::<SessionId>(dto.made_in, "the session the placement was made in")?,
    ))
}

// ---- senders' keys --------------------------------------------------------------

/// The file of one sender's key.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFileDto {
    /// The version of the format.
    v: u64,
    /// The command that wrote it, with its version (ADR-38).
    adapter: AdapterDto,
    /// The key.
    key: String,
    /// The subject sent under it.
    subject: SubjectDto,
    /// What was said under it.
    says: SaysDto,
    /// The basis sent under it.
    basis: BasisDto,
    /// The method sent under it, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    method: Option<String>,
    /// The writer that sent it.
    writer: String,
    /// The name of the last placement of the subject's chain when the send was
    /// checked, or `null` when it had none.
    #[serde(deserialize_with = "present_or_null")]
    after: Option<String>,
}

/// The bytes of the file that holds `sent`, written by `adapter`.
pub(super) fn encode_key(sent: &SentKey, adapter: &AdapterId) -> Result<Vec<u8>, StoreError> {
    let content = sent.content();
    let dto = KeyFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        key: sent.key().as_str().to_owned(),
        subject: subject_to_dto(content.subject()),
        says: says_to_dto(content.says()),
        basis: basis_to_dto(content.basis()),
        method: content.method().map(|method| method.as_str().to_owned()),
        writer: content.writer().as_str().to_owned(),
        after: sent.after().map(PlacementKey::to_hex),
    };
    serialize(&dto, "serializing a work placement key file")
}

/// The key held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_key(bytes: &[u8], location: &str) -> Result<SentKey, StoreError> {
    let dto: KeyFileDto = parse(bytes, location)?;
    key_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn key_from_dto(dto: KeyFileDto) -> Result<SentKey, String> {
    adapter_from_dto(dto.adapter)?;
    let content = PlacementContent::new(
        subject_from_dto(dto.subject)?,
        says_from_dto(dto.says)?,
        grounds_from_dto(dto.basis, dto.method)?,
        text_id::<WriterName>(&dto.writer, "the writer")?,
    );
    Ok(SentKey::new(
        text_id::<SendKey>(&dto.key, "the key")?,
        content,
        after_from_text(dto.after, "the last placement when the send was checked")?,
    ))
}

// ---- work declarations ----------------------------------------------------------

/// The file of one work declaration.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclarationFileDto {
    /// The version of the format.
    v: u64,
    /// The command that made it, with its version (ADR-38).
    adapter: AdapterDto,
    /// The work it declares.
    work: String,
    /// The word the work is shown with, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    label: Option<String>,
    /// When it was made, in nanoseconds since the Unix epoch.
    declared_at: i64,
    /// The session the command ran in, or `null`.
    #[serde(deserialize_with = "present_or_null")]
    made_in: Option<String>,
}

/// The bytes of the file that holds `declaration`, made by `adapter`.
pub(super) fn encode_declaration(
    declaration: &WorkDeclaration,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = DeclarationFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        work: declaration.work().as_str().to_owned(),
        label: declaration.label().map(|label| label.as_str().to_owned()),
        declared_at: declaration.declared_at().as_unix_nanos(),
        made_in: declaration
            .made_in()
            .map(|session| session.as_str().to_owned()),
    };
    serialize(&dto, "serializing a work declaration file")
}

/// The declaration held by the file `bytes`, read from `location`, every
/// member checked.
pub(super) fn decode_declaration(
    bytes: &[u8],
    location: &str,
) -> Result<WorkDeclaration, StoreError> {
    let dto: DeclarationFileDto = parse(bytes, location)?;
    declaration_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn declaration_from_dto(dto: DeclarationFileDto) -> Result<WorkDeclaration, String> {
    adapter_from_dto(dto.adapter)?;
    Ok(WorkDeclaration::new(
        text_id::<WorkId>(&dto.work, "the work id")?,
        optional_id::<WorkLabel>(dto.label, "the label")?,
        Timestamp::from_unix_nanos(dto.declared_at),
        optional_id::<SessionId>(dto.made_in, "the session the declaration was made in")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-work", "1.0.0").expect("a valid adapter")
    }

    fn session() -> SessionId {
        SessionId::try_from("sess_01").expect("valid")
    }

    fn text_of(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).expect("text")
    }

    fn content(subject: PlacementSubject, says: PlacementSays, basis: Basis) -> PlacementContent {
        PlacementContent::new(
            subject,
            says,
            Grounds::of(basis, Some(MethodId::try_from("window/1").expect("valid")))
                .expect("a method is named"),
            WriterName::try_from("reader").expect("valid"),
        )
    }

    fn prompt_subject() -> PlacementSubject {
        PlacementSubject::Prompt(PromptRef::new(
            session(),
            PromptId::try_from("prompt_01").expect("valid"),
        ))
    }

    fn call_subject() -> PlacementSubject {
        PlacementSubject::Call(RequestId::try_from("req_01").expect("valid"))
    }

    fn full() -> Placement {
        Placement::new(
            content(
                prompt_subject(),
                PlacementSays::Work(WorkId::try_from("issue-12").expect("valid")),
                Basis::Estimate,
            ),
            Some(PlacementKey::from_sha256(&[0xab; 32])),
            Some(SendKey::try_from("reader/p1").expect("valid")),
            Some(BatchId::try_from("b-1").expect("valid")),
            Timestamp::from_unix_nanos(1_700_000_000_000_000_000),
            Some(session()),
        )
    }

    #[test]
    fn a_placement_is_written_with_every_member_and_read_back() {
        let placement = full();
        let text = text_of(encode_placement(&placement, &adapter()).expect("encoded"));
        assert_eq!(
            text,
            format!(
                r#"{{"v":1,"adapter":{{"name":"tokenprobe-work","version":"1.0.0"}},"subject":{{"prompt":{{"session":"sess_01","prompt":"prompt_01"}}}},"after":"{}","says":{{"work":"issue-12"}},"basis":"estimate","method":"window/1","writer":"reader","key":"reader/p1","batch":"b-1","placed_at":1700000000000000000,"made_in":"sess_01"}}"#,
                "ab".repeat(32)
            )
        );
        assert_eq!(
            decode_placement(text.as_bytes(), "here").expect("read"),
            placement
        );

        let bare = Placement::new(
            PlacementContent::new(
                call_subject(),
                PlacementSays::NoWork,
                Grounds::Stated(None),
                WriterName::try_from("person").expect("valid"),
            ),
            None,
            None,
            None,
            Timestamp::from_unix_nanos(1),
            None,
        );
        let text = text_of(encode_placement(&bare, &adapter()).expect("encoded"));
        assert!(
            text.contains(r#""subject":{"call":{"request":"req_01"}},"after":null,"says":"none","basis":"stated","method":null"#),
            "{text}"
        );
        assert!(
            text.ends_with(r#""key":null,"batch":null,"placed_at":1,"made_in":null}"#),
            "{text}"
        );
        assert_eq!(
            decode_placement(text.as_bytes(), "here").expect("read"),
            bare
        );

        let withdraw = Placement::new(
            content(call_subject(), PlacementSays::Withdraw, Basis::Test),
            None,
            None,
            None,
            Timestamp::from_unix_nanos(2),
            None,
        );
        let bytes = encode_placement(&withdraw, &adapter()).expect("encoded");
        assert!(text_of(bytes.clone()).contains(r#""says":"withdraw","basis":"test""#));
        assert_eq!(decode_placement(&bytes, "here").expect("read"), withdraw);
    }

    #[test]
    fn a_member_of_a_placement_that_is_missing_or_not_listed_or_not_valid_is_refused() {
        let good = text_of(encode_placement(&full(), &adapter()).expect("encoded"));
        let after = format!(r#""after":"{}","#, "ab".repeat(32));
        let cases = [
            ("no after", good.replace(&after, "")),
            ("no method", good.replace(r#""method":"window/1","#, "")),
            (
                "an estimate whose method is null",
                good.replace(r#""method":"window/1""#, r#""method":null"#),
            ),
            ("no made_in", good.replace(r#","made_in":"sess_01""#, "")),
            (
                "an after that is not 64 characters",
                good.replace(&after, r#""after":"ab","#),
            ),
            (
                "a basis that is not one",
                good.replace(r#""basis":"estimate""#, r#""basis":"guess""#),
            ),
            (
                "a saying that is not one",
                good.replace(r#"{"work":"issue-12"}"#, r#""pause""#),
            ),
            (
                "a subject that is not one",
                good.replace(r#"{"prompt":{"session""#, r#"{"run":{"session""#),
            ),
            (
                "an extra member",
                good.replace(r#""writer":"reader""#, r#""writer":"reader","by":"x""#),
            ),
            (
                "an empty writer",
                good.replace(r#""writer":"reader""#, r#""writer":"""#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
        ];
        for (name, text) in cases {
            assert_ne!(text, good, "{name}: the case changes the file");
            assert!(
                matches!(
                    decode_placement(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn a_key_is_written_with_what_was_sent_and_where_the_chain_stood() {
        let sent = SentKey::new(
            SendKey::try_from("reader/p1").expect("valid"),
            content(prompt_subject(), PlacementSays::NoWork, Basis::Estimate),
            Some(PlacementKey::from_sha256(&[0xcd; 32])),
        );
        let text = text_of(encode_key(&sent, &adapter()).expect("encoded"));
        assert_eq!(
            text,
            format!(
                r#"{{"v":1,"adapter":{{"name":"tokenprobe-work","version":"1.0.0"}},"key":"reader/p1","subject":{{"prompt":{{"session":"sess_01","prompt":"prompt_01"}}}},"says":"none","basis":"estimate","method":"window/1","writer":"reader","after":"{}"}}"#,
                "cd".repeat(32)
            )
        );
        assert_eq!(decode_key(text.as_bytes(), "here").expect("read"), sent);

        let first = SentKey::new(
            SendKey::try_from("k").expect("valid"),
            content(call_subject(), PlacementSays::Withdraw, Basis::Test),
            None,
        );
        let bytes = encode_key(&first, &adapter()).expect("encoded");
        assert!(text_of(bytes.clone()).ends_with(r#""after":null}"#));
        assert_eq!(decode_key(&bytes, "here").expect("read"), first);

        let without_after = text.replace(&format!(r#","after":"{}""#, "cd".repeat(32)), "");
        assert!(matches!(
            decode_key(without_after.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));
        // An estimate always names its method: a key of one whose method is
        // null cannot be read.
        let estimate_without_method = text.replace(r#""method":"window/1""#, r#""method":null"#);
        assert_ne!(estimate_without_method, text);
        assert!(matches!(
            decode_key(estimate_without_method.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));
        // A stated placement may name none.
        let stated_without_method =
            estimate_without_method.replace(r#""basis":"estimate""#, r#""basis":"stated""#);
        assert!(decode_key(stated_without_method.as_bytes(), "here").is_ok());
    }

    #[test]
    fn a_declaration_is_written_with_every_member_and_read_back() {
        let labelled = WorkDeclaration::new(
            WorkId::try_from("issue-12").expect("valid"),
            Some(WorkLabel::try_from("s2").expect("valid")),
            Timestamp::from_unix_nanos(3),
            Some(session()),
        );
        let text = text_of(encode_declaration(&labelled, &adapter()).expect("encoded"));
        assert_eq!(
            text,
            r#"{"v":1,"adapter":{"name":"tokenprobe-work","version":"1.0.0"},"work":"issue-12","label":"s2","declared_at":3,"made_in":"sess_01"}"#
        );
        assert_eq!(
            decode_declaration(text.as_bytes(), "here").expect("read"),
            labelled
        );

        let bare = WorkDeclaration::new(
            WorkId::try_from("issue-12").expect("valid"),
            None,
            Timestamp::from_unix_nanos(3),
            None,
        );
        let bytes = encode_declaration(&bare, &adapter()).expect("encoded");
        assert!(text_of(bytes.clone()).contains(r#""label":null"#));
        assert_eq!(decode_declaration(&bytes, "here").expect("read"), bare);

        for broken in [
            text.replace(r#""label":"s2","#, ""),
            text.replace(r#""work":"issue-12""#, r#""work":"""#),
            text.replace(r#""v":1"#, r#""v":2"#),
        ] {
            assert!(matches!(
                decode_declaration(broken.as_bytes(), "here"),
                Err(StoreError::Unreadable { .. })
            ));
        }
    }
}
