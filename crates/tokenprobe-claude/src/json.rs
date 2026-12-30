//! What the readers of Claude Code's JSON share: a structure that is read from an object only, and a
//! member that is checked for its type.
//!
//! ```text
//! a structure  a JSON object ─────────────────────> Obj(structure)
//!              an array, a text, a number, null ──> an error, never read by position
//!
//! a member     not there, or null ────────────────> Member::Missing
//!              there, of the type asked ──────────> Member::Is(value)
//!              there, of another type ────────────> Member::Wrong        (never dropped)
//! ```
//!
//! serde reads a structure from a JSON array as well, by position: a record whose members are written
//! as an array of the right length would be read as other members. [`Obj`] refuses all but an object.
//!
//! A [`Member`] makes a value of all it is given before it asks for the type, so a text or a number in
//! it that serde_json can make no value of fails the structure around it, though nothing reads it. A
//! member read by [`unbuffered`] is passed over as it is written and read afterwards: what its type
//! does not read is never made a value.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

/// A structure read from a JSON object only.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Obj<T>(pub(crate) T);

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

/// Whether the first character of `bytes` that is not white space opens an object.
pub(crate) fn opens_an_object(bytes: &[u8]) -> bool {
    let mut bytes = bytes.iter();
    bytes.find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{')
}

/// A member of an object: not there (or null), there with a value of the type asked for, or there
/// with a value of another type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Member<T> {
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

impl<T> Member<T> {
    /// The value, for a reader to whom one that is not there and one of another type are the same.
    pub(crate) fn value(&self) -> Option<&T> {
        match self {
            Member::Is(value) => Some(value),
            Member::Missing | Member::Wrong => None,
        }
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

/// The [`Member`] a value is, read from its text as it is written: none, or null, is missing.
pub(crate) fn member_of<'de, T: Deserialize<'de>>(written: Option<&'de RawValue>) -> Member<T> {
    match written {
        None => Member::Missing,
        Some(written) => serde_json::from_str(written.get()).map_or(Member::Wrong, Member::Is),
    }
}

/// Reads a [`Member`] as [`member_of`] does, for `deserialize_with`. Only serde_json reading a text can
/// give this, and not a value already made of it, so the structures around such a member are read this
/// way too.
pub(crate) fn unbuffered<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Member<T>, D::Error> {
    Option::<&'de RawValue>::deserialize(deserializer).map(member_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, Eq, Deserialize)]
    #[serde(default)]
    struct Two {
        one: Member<u64>,
        two: Member<Obj<Inner>>,
    }

    #[derive(Debug, Default, PartialEq, Eq, Deserialize)]
    #[serde(default)]
    struct Inner {
        text: Member<String>,
    }

    #[test]
    fn a_member_is_missing_wrong_or_there() {
        let read = |text: &str| serde_json::from_str::<Two>(text).expect("a structure").one;
        assert_eq!(read("{}"), Member::Missing);
        assert_eq!(read(r#"{"one":null}"#), Member::Missing);
        assert_eq!(read(r#"{"one":-1}"#), Member::Wrong);
        assert_eq!(read(r#"{"one":7}"#), Member::Is(7));
    }

    #[test]
    fn an_object_is_not_read_from_an_array() {
        assert!(serde_json::from_str::<Obj<Two>>("[1,2]").is_err());
        let two: Two = serde_json::from_str(r#"{"one":1,"two":["a"]}"#).expect("a structure");
        assert_eq!((two.one, two.two), (Member::Is(1), Member::Wrong));
    }

    #[test]
    fn a_member_that_is_not_there_is_missing_for_a_type_with_no_default() {
        struct NoDefault;
        assert!(matches!(Member::<NoDefault>::default(), Member::Missing));
    }
}
