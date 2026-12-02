//! What both adapters of Claude Code share: a member that is checked for its
//! type, a structure that is read from a JSON object only, and the one place the
//! digest and the size of an unreadable input are made.
//!
//! ```text
//! a member   not there, or null ──> Member::Missing
//!            there, of the type asked ──> Member::Is(value)
//!            there, of another type ──> Member::Wrong        (never dropped)
//!
//! a structure  a JSON object ──> Obj(structure)
//!              an array, a text, a number ──> an error, never read by position
//! ```
//!
//! Invariants: a member of another type is a value of its own, so the caller can
//! refuse it with a reason that names the member and not mistake it for one that
//! is not there. A structure is read from an object only: serde would otherwise
//! also read a struct from an array by position, and a provider's reordered
//! array would then be read as other members.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use crate::app::ports::{InputDigest, UnreadableInput};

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
    let hash: [u8; 32] = Sha256::digest(bytes).into();
    // `usize` is no wider than 64 bits (asserted above), so the conversion
    // cannot fail; the fallback only keeps the function total.
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    (InputDigest::from_sha256(&hash), size)
}

/// An unreadable input made of `bytes`, refused for `reason`.
pub(super) fn unreadable_of(bytes: &[u8], reason: String) -> UnreadableInput {
    let (digest, size) = digest_and_size(bytes);
    UnreadableInput::new(digest, size, reason)
}

/// A member of an object: not there (or null), there with a value of the type
/// asked for, or there with a value of another type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Member<T> {
    #[default]
    Missing,
    Wrong,
    Is(T),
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

/// A structure read from a JSON object only: an array is refused, and is not
/// read by position.
#[derive(Default)]
pub(super) struct Obj<T>(pub(super) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Obj<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OnlyAMap<U>(PhantomData<U>);

        impl<'de, U: Deserialize<'de>> Visitor<'de> for OnlyAMap<U> {
            type Value = Obj<U>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                U::deserialize(MapAccessDeserializer::new(map)).map(Obj)
            }
        }

        deserializer.deserialize_map(OnlyAMap(PhantomData))
    }
}
