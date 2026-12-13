//! The shape of the file of a correction, and the mapping between it and the
//! domain.
//!
//! The rules of the format and an example of each file are in the module doc of
//! [`super`]; this module holds what a person reading the code needs. It follows
//! the conventions of [`super::dto`] and of [`super::hook_dto`], whose form of
//! the run a hook named it shares.
//!
//! ```text
//! write   Correction ──(total)──> CorrectionFileDto ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> Correction
//!                  │                                   │
//!                  └─ not JSON, unknown version,       └─ a hash, a key, an id the domain
//!                     unknown or missing member           refuses
//!                          \_____ StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - No type here has an optional member and none is written as `null`: the
//!   correction the file follows is a form of its own, `"first"` for the first
//!   correction of a commit and `{"after": <key>}` for a later one, never a
//!   member that may be absent.
//! - A value is built with the constructors of the domain and nothing else, so a
//!   stored hash, key or id is checked as a command would have made it.
//! - Only what ADR-78 lists is a member: no type has a place for a person's
//!   name or a sentence.
//! - The time is a member of its own, outside `correction`: it is data, and is
//!   neither the name of the file nor compared (ADR-71, ADR-78).

use serde::{Deserialize, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::commit::{CommitHash, ObjectHash};
use crate::domain::link::correction::{Correction, CorrectionKey, Says};
use crate::domain::time::Timestamp;

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, unreadable,
};
use super::hook_dto::{SeenRunDto, seen_run_from_dto, seen_run_to_dto};

/// The file of one correction.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectionFileDto {
    /// The version of the format.
    v: u64,
    /// The command that made the correction, with its version (ADR-38). It is
    /// not a person (ADR-78).
    adapter: AdapterDto,
    /// When the correction was made, in nanoseconds since the Unix epoch. It is
    /// not part of what the correction says, and it is not in its name.
    made_at: i64,
    /// What the correction says.
    correction: CorrectionDto,
}

/// What a correction says.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectionDto {
    /// The commit whose link it corrects: 40 lowercase hexadecimal characters.
    commit: String,
    /// The correction of the same commit that it follows.
    follows: FollowsDto,
    /// The run it speaks of, as a hook names a run.
    run: SeenRunDto,
    /// Whether the run made the commit or did not.
    says: SaysDto,
}

/// The correction a correction follows, written as a form of its own.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FollowsDto {
    /// None: the first correction of its commit.
    First,
    /// The correction with this key: 64 lowercase hexadecimal characters.
    After(String),
}

/// What is said of the run and the commit.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SaysDto {
    /// The run made the commit.
    Made,
    /// The run did not make the commit.
    NotMade,
}

/// The bytes of the file that holds `correction`, made by `adapter`.
pub(super) fn encode_correction(
    correction: &Correction,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = CorrectionFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        made_at: correction.made_at().as_unix_nanos(),
        correction: CorrectionDto {
            commit: correction.commit().as_str().to_owned(),
            follows: match correction.after() {
                None => FollowsDto::First,
                Some(key) => FollowsDto::After(key.to_hex()),
            },
            run: seen_run_to_dto(correction.run()),
            says: match correction.says() {
                Says::Made => SaysDto::Made,
                Says::NotMade => SaysDto::NotMade,
            },
        },
    };
    serialize(&dto, "serializing a correction file")
}

/// The correction held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_correction(bytes: &[u8], location: &str) -> Result<Correction, StoreError> {
    let dto: CorrectionFileDto = parse(bytes, location)?;
    correction_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn correction_from_dto(dto: CorrectionFileDto) -> Result<Correction, String> {
    adapter_from_dto(dto.adapter)?;
    let made_at = Timestamp::from_unix_nanos(dto.made_at);
    let said = dto.correction;
    let object = ObjectHash::try_from(said.commit.as_str())
        .map_err(|error| format!("the commit is not valid: {error}"))?;
    let after = match said.follows {
        FollowsDto::First => None,
        FollowsDto::After(text) => Some(
            CorrectionKey::from_hex(&text)
                .map_err(|error| format!("the correction followed is not valid: {error}"))?,
        ),
    };
    let run = seen_run_from_dto(said.run)?;
    let says = match said.says {
        SaysDto::Made => Says::Made,
        SaysDto::NotMade => Says::NotMade,
    };
    Ok(Correction::new(
        CommitHash::from_object(object),
        after,
        run,
        says,
        made_at,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{AgentId, SessionId};
    use crate::domain::observation::{SeenPlace, SeenRun};

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-correct", "1.0.0").expect("a valid adapter")
    }

    fn correction(after: Option<CorrectionKey>, says: Says) -> Correction {
        let commit = ObjectHash::try_from("0123456789abcdef0123456789abcdef01234567")
            .map(CommitHash::from_object)
            .expect("a valid hash");
        let session = SessionId::try_from("sess_01").expect("valid");
        let place = SeenPlace::Agent(AgentId::try_from("agent_01").expect("valid"));
        Correction::new(
            commit,
            after,
            SeenRun::new(session, place),
            says,
            Timestamp::from_unix_nanos(1_700_000_000_000_000_000),
        )
    }

    #[test]
    fn a_correction_is_written_as_the_golden_files_and_read_back() {
        let first = correction(None, Says::Made);
        let bytes = encode_correction(&first, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/correction-first-v1.json");
        assert_eq!(String::from_utf8(bytes.clone()).expect("text"), golden);
        assert_eq!(decode_correction(&bytes, "here").expect("read"), first);
        assert_eq!(
            decode_correction(golden.as_bytes(), "the golden file").expect("read"),
            first
        );

        // The one that follows another, by the main run of the session.
        let key = CorrectionKey::from_hex(&"ab12".repeat(16)).expect("a valid key");
        let commit = ObjectHash::try_from("0123456789abcdef0123456789abcdef01234567")
            .map(CommitHash::from_object)
            .expect("a valid hash");
        let session = SessionId::try_from("sess_01").expect("valid");
        let later = Correction::new(
            commit,
            Some(key),
            SeenRun::new(session, SeenPlace::Main),
            Says::NotMade,
            Timestamp::from_unix_nanos(1_700_000_100_000_000_000),
        );
        let bytes = encode_correction(&later, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/correction-after-v1.json");
        assert_eq!(String::from_utf8(bytes.clone()).expect("text"), golden);
        assert_eq!(decode_correction(&bytes, "here").expect("read"), later);
    }

    #[test]
    fn a_member_that_is_missing_or_not_listed_or_not_valid_is_refused() {
        let good = String::from_utf8(
            encode_correction(&correction(None, Says::Made), &adapter()).expect("encoded"),
        )
        .expect("text");
        let cases = [
            ("no follows", good.replace(r#""follows":"first","#, "")),
            (
                "an extra member",
                good.replace(r#""says":"made""#, r#""says":"made","by":"x""#),
            ),
            (
                "null for the form",
                good.replace(r#""follows":"first""#, r#""follows":null"#),
            ),
            (
                "a short hash",
                good.replace("0123456789abcdef0123456789abcdef01234567", "0123456"),
            ),
            (
                "a key that is not 64 characters",
                good.replace(r#""follows":"first""#, r#""follows":{"after":"abc"}"#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
            (
                "another word for the run",
                good.replace(r#""kind":"agent""#, r#""kind":"robot""#),
            ),
            ("an empty session", good.replace("sess_01", "")),
        ];
        assert_eq!(cases.len(), 8);
        for (name, text) in cases {
            assert!(
                matches!(
                    decode_correction(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
    }
}
