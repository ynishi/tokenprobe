//! The shape of the file of a session label, and the mapping between it and the
//! domain.
//!
//! The rules of the format and an example of each file are in the module doc of
//! [`super`]. It follows the conventions of [`super::correction_dto`].
//!
//! ```text
//! write   SessionLabel ──(total)──> LabelFileDto ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> SessionLabel
//!                  └─ not JSON, unknown version, unknown or missing member,
//!                     an id or a key the domain refuses
//!                          ─> StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - No member is optional and none is written as `null`: the label the file
//!   follows is `"first"` or `{"after": <key>}`.
//! - A value is built with the constructors of the domain and nothing else.
//! - The time is a member of its own, outside `label`: it is data, and is
//!   neither the name of the file nor compared.

use serde::{Deserialize, Serialize};

use crate::app::ports::{AdapterId, StoreError};
use crate::domain::ids::SessionId;
use crate::domain::label::{LabelKey, LabelText, SessionLabel};
use crate::domain::time::Timestamp;

use super::dto::{
    AdapterDto, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, unreadable,
};

/// The file of one label.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelFileDto {
    /// The version of the format.
    v: u64,
    /// The command that gave the label, with its version (ADR-38).
    adapter: AdapterDto,
    /// When the label was given, in nanoseconds since the Unix epoch.
    made_at: i64,
    /// What the label says.
    label: LabelDto,
}

/// What a label says.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelDto {
    /// The session it labels.
    session_id: String,
    /// The label of the same session that it follows.
    follows: FollowsDto,
    /// The word.
    text: String,
}

/// The label a label follows, written as a form of its own.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FollowsDto {
    /// None: the first label of its session.
    First,
    /// The label with this key: 64 lowercase hexadecimal characters.
    After(String),
}

/// The bytes of the file that holds `label`, made by `adapter`.
pub(super) fn encode_label(
    label: &SessionLabel,
    adapter: &AdapterId,
) -> Result<Vec<u8>, StoreError> {
    let dto = LabelFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        made_at: label.made_at().as_unix_nanos(),
        label: LabelDto {
            session_id: label.session().as_str().to_owned(),
            follows: match label.after() {
                None => FollowsDto::First,
                Some(key) => FollowsDto::After(key.to_hex()),
            },
            text: label.text().as_str().to_owned(),
        },
    };
    serialize(&dto, "serializing a label file")
}

/// The label held by the file `bytes`, read from `location`, every member
/// checked.
pub(super) fn decode_label(bytes: &[u8], location: &str) -> Result<SessionLabel, StoreError> {
    let dto: LabelFileDto = parse(bytes, location)?;
    label_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn label_from_dto(dto: LabelFileDto) -> Result<SessionLabel, String> {
    adapter_from_dto(dto.adapter)?;
    let made_at = Timestamp::from_unix_nanos(dto.made_at);
    let said = dto.label;
    let session = SessionId::try_from(said.session_id.as_str())
        .map_err(|error| format!("the session id is not valid: {error}"))?;
    let after = match said.follows {
        FollowsDto::First => None,
        FollowsDto::After(text) => Some(
            LabelKey::from_hex(&text)
                .map_err(|error| format!("the label followed is not valid: {error}"))?,
        ),
    };
    let text = LabelText::try_from(said.text.as_str())
        .map_err(|error| format!("the label is not valid: {error}"))?;
    Ok(SessionLabel::new(session, after, text, made_at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-label", "1.0.0").expect("a valid adapter")
    }

    fn label(after: Option<LabelKey>, word: &str, nanos: i64) -> SessionLabel {
        SessionLabel::new(
            SessionId::try_from("sess_01").expect("valid"),
            after,
            LabelText::try_from(word).expect("valid"),
            Timestamp::from_unix_nanos(nanos),
        )
    }

    #[test]
    fn a_label_is_written_as_the_golden_files_and_read_back() {
        let first = label(None, "fix", 1_700_000_000_000_000_000);
        let bytes = encode_label(&first, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/label-first-v1.json");
        assert_eq!(String::from_utf8(bytes.clone()).expect("text"), golden);
        assert_eq!(decode_label(&bytes, "here").expect("read"), first);
        assert_eq!(
            decode_label(golden.as_bytes(), "the golden file").expect("read"),
            first
        );

        let key = LabelKey::from_hex(&"ab12".repeat(16)).expect("a valid key");
        let later = label(Some(key), "research", 1_700_000_100_000_000_000);
        let bytes = encode_label(&later, &adapter()).expect("encoded");
        let golden = include_str!("../../../../tests/golden/label-after-v1.json");
        assert_eq!(String::from_utf8(bytes.clone()).expect("text"), golden);
        assert_eq!(decode_label(&bytes, "here").expect("read"), later);
    }

    #[test]
    fn a_member_that_is_missing_or_not_listed_or_not_valid_is_refused() {
        let good =
            String::from_utf8(encode_label(&label(None, "fix", 1), &adapter()).expect("encoded"))
                .expect("text");
        let cases = [
            ("no follows", good.replace(r#""follows":"first","#, "")),
            (
                "an extra member",
                good.replace(r#""text":"fix""#, r#""text":"fix","by":"x""#),
            ),
            (
                "null for the form",
                good.replace(r#""follows":"first""#, r#""follows":null"#),
            ),
            (
                "a key that is not 64 characters",
                good.replace(r#""follows":"first""#, r#""follows":{"after":"abc"}"#),
            ),
            ("another version", good.replace(r#""v":1"#, r#""v":2"#)),
            ("an empty session", good.replace("sess_01", "")),
            (
                "an empty label",
                good.replace(r#""text":"fix""#, r#""text":"""#),
            ),
        ];
        for (name, text) in cases {
            assert!(
                matches!(
                    decode_label(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{name}"
            );
        }
    }
}
