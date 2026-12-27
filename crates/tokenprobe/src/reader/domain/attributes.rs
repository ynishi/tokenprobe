//! The extra attributes a path attaches to a fact.
//!
//! A provider sends more than the fields the domain reasons about. What the
//! adapter chooses to keep rides along as named attributes: carried and
//! compared (two facts that differ only in an attribute differ), but never
//! interpreted by a rule here.
//!
//! ```text
//! Vec<(AttributeName, AttributeValue)> --Attributes::new--> Attributes (by name)
//!                                        \-> AttributesError::DuplicateName
//! ```
//!
//! Invariant: each name appears once, and iteration is in name order, so two
//! sets with the same pairs are equal however they were listed.
//!
//! # Errors
//!
//! [`AttributesError::DuplicateName`] means the same attribute name was given
//! twice. Which value wins is a judgement the domain refuses to make: fix the
//! adapter so that it emits one value per name.

use std::collections::BTreeMap;

use super::ids::id_newtype;

id_newtype!(
    /// The name of an attribute. It follows the same rules as the other ids.
    AttributeName
);

/// The value of an attribute.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AttributeValue {
    /// Free text.
    Text(String),
    /// A whole number.
    Integer(i64),
    /// A yes or no.
    Boolean(bool),
}

/// Why a set of attributes cannot be formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AttributesError {
    /// The same name was given more than once.
    #[error("an attribute name was given more than once")]
    DuplicateName,
}

/// A set of named attributes, ordered by name.
///
/// It is the part of a fact the domain carries but does not interpret.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Attributes(BTreeMap<AttributeName, AttributeValue>);

impl Attributes {
    /// Builds the set, refusing a name that appears twice.
    pub fn new(pairs: Vec<(AttributeName, AttributeValue)>) -> Result<Self, AttributesError> {
        let mut map = BTreeMap::new();
        for (name, value) in pairs {
            if map.insert(name, value).is_some() {
                return Err(AttributesError::DuplicateName);
            }
        }
        Ok(Self(map))
    }

    /// The attributes in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&AttributeName, &AttributeValue)> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> AttributeName {
        AttributeName::try_from(text).expect("valid name")
    }

    #[test]
    fn duplicate_name_is_refused_even_with_the_same_value() {
        let result = Attributes::new(vec![
            (name("a"), AttributeValue::Integer(1)),
            (name("a"), AttributeValue::Integer(1)),
        ]);
        assert_eq!(result, Err(AttributesError::DuplicateName));
    }

    #[test]
    fn sets_with_the_same_pairs_in_another_order_are_equal() {
        let one = Attributes::new(vec![
            (name("a"), AttributeValue::Integer(1)),
            (name("b"), AttributeValue::Integer(2)),
        ])
        .expect("ok");
        let other = Attributes::new(vec![
            (name("b"), AttributeValue::Integer(2)),
            (name("a"), AttributeValue::Integer(1)),
        ])
        .expect("ok");
        assert_eq!(one, other);
    }
}
