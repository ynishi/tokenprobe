//! Comparing two values of one kind by what they say (ADR-43, ADR-71).
//!
//! ```text
//! Fact::compare            ─┐
//! HeadMark::compare        ─┼─ the fields that differ, as a BTreeSet ─> Comparison::of
//! SightingContent::compare ─┘        empty ─> Same | else ─> Differs(Differences)
//! ```
//!
//! Invariants:
//!
//! - `Differences` is made only by `Comparison::of`. It holds at least one field,
//!   each once, in the order of `F`. The compare functions make their result only
//!   through `of`.
//! - What tells a value apart and is not what it says (the id and the time of receipt
//!   of an observation, the time a sighting was seen, the adapter) is not a field of
//!   any kind, so there is no result between the same and different.

use std::collections::BTreeSet;

use crate::domain::nonempty::NonEmpty;

/// The result of comparing two values of one kind by what they say: the same, or the
/// fields of what they say in which they differ (ADR-43, ADR-71).
///
/// It is one notion for the three kinds that are compared: the fact of an observation
/// ([`Fact::compare`](crate::domain::observation::Fact::compare)), a mark
/// ([`HeadMark::compare`](crate::domain::link::sighting::HeadMark::compare)) and the
/// content of a sighting
/// ([`SightingContent::compare`](crate::domain::link::sighting::SightingContent::compare)).
/// One rule says when two are the same. `F`, the field of the kind, is the only thing
/// that differs, and it stays in the type, so the comparison of one kind is never taken
/// for another's. Two values that differ only in what they are told apart by are
/// [`Comparison::Same`]: there is no third result. What a caller makes of the result is
/// the caller's: a receipt keeps the first and sets a differing one apart whole, and
/// the calls read the fields that differ to tell a copy (ADR-56) from a disagreement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison<F> {
    /// Every field is equal.
    Same,
    /// These fields differ.
    Differs(Differences<F>),
}

impl<F: Ord> Comparison<F> {
    /// The one way a comparison is made: [`Comparison::Same`] when `differing` is
    /// empty, else [`Comparison::Differs`] with those fields in the order of `F`.
    pub fn of(differing: BTreeSet<F>) -> Comparison<F> {
        match NonEmpty::new(differing.into_iter().collect()) {
            Some(fields) => Comparison::Differs(Differences(fields)),
            None => Comparison::Same,
        }
    }
}

/// The fields in which two values differ: at least one, each once, in the order of `F`
/// (the order its fields are declared). Made only by [`Comparison::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Differences<F>(NonEmpty<F>);

impl<F> Differences<F> {
    /// The fields, in the order of `F`.
    pub fn as_slice(&self) -> &[F] {
        self.0.as_slice()
    }

    /// The fields as the ports take them, to be written in this order.
    pub fn fields(&self) -> &NonEmpty<F> {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_set_of_differing_fields_is_the_same() {
        assert_eq!(Comparison::of(BTreeSet::<u8>::new()), Comparison::Same);
    }

    #[test]
    fn the_fields_are_in_the_order_of_the_field_type() {
        let Comparison::Differs(fields) = Comparison::of(BTreeSet::from([3u8, 1, 2])) else {
            panic!("fields were given, so the values differ");
        };
        assert_eq!(fields.as_slice(), &[1, 2, 3]);
    }

    #[test]
    fn the_fields_for_a_port_are_the_same_fields_in_the_same_order() {
        let Comparison::Differs(fields) = Comparison::of(BTreeSet::from([3u8, 1, 2])) else {
            panic!("fields were given, so the values differ");
        };
        assert_eq!(fields.fields().as_slice(), fields.as_slice());
    }
}
