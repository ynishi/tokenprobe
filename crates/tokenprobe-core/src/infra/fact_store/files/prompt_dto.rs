//! The shape of the file of a prompt submission, and the mapping between it and
//! the domain.
//!
//! The rules of the format and an example of the file are in the module doc of
//! [`super`]. It follows the conventions of [`super::label_dto`].
//!
//! ```text
//! write   PromptSubmission ──(total)──> SubmissionFileDto ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> PromptSubmission
//!                  └─ not JSON, unknown version, unknown or missing member,
//!                     an id the domain refuses
//!                          ─> StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - The file holds the two ids of the prompt and the adapter that kept it, and
//!   nothing else: no time, no text of the prompt, no working directory. A member
//!   the format does not list is refused, so what a later writer might add is
//!   never read as if it were nothing.
//! - A value is built with the constructors of the domain and nothing else.

use serde::{Deserialize, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::ids::{PromptId, SessionId};
use crate::domain::prompt::{PromptRef, PromptSubmission};

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id, unreadable,
};

/// The file of one prompt submission.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmissionFileDto {
    /// The version of the format.
    v: u64,
    /// The reader that kept the submission, with its version (ADR-38).
    adapter: AdapterDto,
    /// The session the prompt was submitted in.
    session_id: String,
    /// The id of the prompt.
    prompt_id: String,
}

/// The bytes of the file that holds `submission`, kept by `adapter`.
pub(super) fn encode_submission(
    submission: &PromptSubmission,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let prompt = submission.prompt();
    let dto = SubmissionFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        session_id: prompt.session().as_str().to_owned(),
        prompt_id: prompt.prompt().as_str().to_owned(),
    };
    serialize(&dto, "serializing a prompt submission file")
}

/// The submission held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_submission(
    bytes: &[u8],
    location: &str,
) -> Result<PromptSubmission, StoreError> {
    let dto: SubmissionFileDto = parse(bytes, location)?;
    submission_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn submission_from_dto(dto: SubmissionFileDto) -> Result<PromptSubmission, String> {
    adapter_from_dto(dto.adapter)?;
    let session = text_id::<SessionId>(&dto.session_id, "the session id")?;
    let prompt = text_id::<PromptId>(&dto.prompt_id, "the prompt id")?;
    Ok(PromptSubmission::new(PromptRef::new(session, prompt)))
}
