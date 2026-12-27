//! A structure that is read from a JSON object only.
//!
//! serde reads a struct from a JSON array as well, by position, and
//! `deny_unknown_fields` does not stop it. A file or a record whose members are
//! reordered, or written as an array of the right length, would then be read as
//! other members: a price would go to the wrong kind of token. [`Obj`] wraps the
//! structure, and refuses everything that is not an object.
//!
//! ```text
//! a JSON object ──────────────────────────> Obj(structure)
//! an array, a text, a number, null ───────> an error, never read by position
//! ```
//!
//! Invariant: what is inside an [`Obj`] was read from the members of a JSON
//! object, by name. The errors are serde's: the structure's own for a member
//! that is wrong, and "expected a JSON object" for a value that is not one.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A structure read from a JSON object only: an array is refused, and is not
/// read by position.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Obj<T>(pub(crate) T);

/// It is written as the structure is.
impl<T: Serialize> Serialize for Obj<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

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
