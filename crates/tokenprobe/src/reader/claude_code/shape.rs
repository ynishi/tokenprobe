//! What the adapters of Claude Code share: a member that is checked for its
//! type, and the one place the digest and the size of an unreadable input are
//! made.
//!
//! ```text
//! a member   not there, or null ──> Member::Missing
//!            there, of the type asked ──> Member::Is(value)
//!            there, of another type ──> Member::Wrong        (never dropped)
//!
//! a structure  read through `crate::reader::object::Obj`: a JSON object only
//! ```
//!
//! Invariants: a member of another type is a value of its own, so the caller can
//! refuse it with a reason that names the member and not mistake it for one that
//! is not there. A structure is read from an object only, as `Obj` says.
//!
//! A [`Member`] makes a value of all it is given before it asks for the type, so
//! a text or a number in it that serde_json can make no value of fails the
//! structure around it, though nothing reads it. A member read by
//! [`unbuffered`] is passed over as it is written and read afterwards: what its
//! type does not read is never made a value.

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

use crate::reader::ports::{InputDigest, UnreadableInput};

/// Whether the first character of `bytes` that is not white space opens an
/// object.
pub(super) fn opens_an_object(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'{')
}

/// The names of the attributes a fact keeps, defined once for both paths. A
/// name used by both is the same name, so a reader of a fact need not know
/// which path it came from.
pub(super) mod kept {
    pub(in super::super) const VERSION: &str = "claude_code.version";
    pub(in super::super) const REQUESTED_MODEL: &str = "claude_code.requested_model";
    pub(in super::super) const EFFORT: &str = "claude_code.effort";
    pub(in super::super) const STOP_REASON: &str = "claude_code.stop_reason";
    pub(in super::super) const SERVICE_TIER: &str = "claude_code.service_tier";
    pub(in super::super) const SPEED: &str = "claude_code.speed";
    pub(in super::super) const INFERENCE_GEO: &str = "claude_code.inference_geo";
    pub(in super::super) const THINKING_TOKENS: &str = "claude_code.thinking_tokens";
    pub(in super::super) const WEB_SEARCH_REQUESTS: &str = "claude_code.web_search_requests";
    pub(in super::super) const WEB_FETCH_REQUESTS: &str = "claude_code.web_fetch_requests";
    pub(in super::super) const SIDECHAIN: &str = "claude_code.sidechain";
    pub(in super::super) const QUERY_SOURCE: &str = "claude_code.query_source";
    pub(in super::super) const AGENT_NAME: &str = "claude_code.agent_name";
    pub(in super::super) const DURATION_MS: &str = "claude_code.duration_ms";
    pub(in super::super) const TTFT_MS: &str = "claude_code.ttft_ms";
    pub(in super::super) const EVENT_SEQUENCE: &str = "claude_code.event_sequence";
}

// A size is counted in 64 bits from a `usize`; that is total only where `usize`
// is no wider than 64 bits, and this refuses to build anywhere else.
const _: () = assert!(usize::BITS <= 64);

/// The digest and the size of the bytes of an input, which name the record of
/// an unreadable input (ADR-42). This is the one place a digest is made.
pub(super) fn digest_and_size(bytes: &[u8]) -> (InputDigest, u64) {
    let mut digesting = Digesting::new();
    digesting.update(bytes);
    digesting.finish()
}

/// The digest and the size of an input that arrives in pieces and is not held
/// whole: what [`digest_and_size`] gives for the pieces joined.
pub(super) struct Digesting {
    hash: Sha256,
    size: u64,
}

impl Digesting {
    /// A digest of no bytes yet.
    pub(super) fn new() -> Self {
        Self {
            hash: Sha256::new(),
            size: 0,
        }
    }

    /// Adds the next `piece` of the input.
    pub(super) fn update(&mut self, piece: &[u8]) {
        self.hash.update(piece);
        // `usize` is no wider than 64 bits (asserted above), so the conversion
        // cannot fail; the fallbacks only keep the function total.
        let size = u64::try_from(piece.len()).unwrap_or(u64::MAX);
        self.size = self.size.saturating_add(size);
    }

    /// The digest and the size of what was added.
    pub(super) fn finish(self) -> (InputDigest, u64) {
        let hash: [u8; 32] = self.hash.finalize().into();
        (InputDigest::from_sha256(&hash), self.size)
    }
}

/// An unreadable input made of `bytes`, refused for `reason`.
pub(super) fn unreadable_of(bytes: &[u8], reason: String) -> UnreadableInput {
    let (digest, size) = digest_and_size(bytes);
    UnreadableInput::new(digest, size, reason)
}

/// A member of an object: not there (or null), there with a value of the type
/// asked for, or there with a value of another type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Member<T> {
    Missing,
    Wrong,
    Is(T),
}

#[expect(
    clippy::derivable_impls,
    reason = "the derive would ask the type of the member for a default, which a member that is not there must not need"
)]
impl<T> Default for Member<T> {
    fn default() -> Self {
        Member::Missing
    }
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

/// The [`Member`] a value is, read from its text as it is written: none, or
/// null, is missing. Nothing its type does not read becomes a value.
pub(super) fn member_of<'de, T: Deserialize<'de>>(written: Option<&'de RawValue>) -> Member<T> {
    match written {
        None => Member::Missing,
        Some(written) => serde_json::from_str(written.get()).map_or(Member::Wrong, Member::Is),
    }
}

/// Reads a [`Member`] as [`member_of`] does, for `deserialize_with`. Only
/// serde_json reading a line can give the text: not a value already made of it,
/// so the structures around such a member are read this way too.
pub(super) fn unbuffered<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Member<T>, D::Error> {
    Option::<&'de RawValue>::deserialize(deserializer).map(member_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_made_in_pieces_is_the_digest_of_the_pieces_joined() {
        let whole = digest_and_size(b"abcdef");
        let mut digesting = Digesting::new();
        digesting.update(b"ab");
        digesting.update(b"");
        digesting.update(b"cdef");
        assert_eq!(digesting.finish(), whole);
        assert_eq!(whole.1, 6);
    }

    #[test]
    fn a_member_that_is_not_there_is_missing_for_a_type_with_no_default() {
        struct NoDefault;
        assert!(matches!(Member::<NoDefault>::default(), Member::Missing));
    }
}
