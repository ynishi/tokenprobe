//! A list that cannot be empty.
//!
//! Some results are only meaningful with at least one element: the list of
//! fields in which two facts differ is the reason they differ, and an empty
//! list would mean they do not. Making the empty list unrepresentable keeps
//! that reading from ever being wrong.
//!
//! ```text
//! Vec<T> --NonEmpty::new--> Some(NonEmpty<T>)   at least one element
//!                      \--> None                empty
//! ```
//!
//! Invariant: a `NonEmpty<T>` always holds at least one element, and the only
//! way to build one is [`NonEmpty::new`]. There is no error type: the empty
//! input is an ordinary answer (`None`) the caller decides what to do with.

/// A list with at least one element.
///
/// It exists so that "these are the differing fields" can never be an empty
/// list, which would read as "nothing differs".
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NonEmpty<T>(Vec<T>);

impl<T> NonEmpty<T> {
    /// Wraps `items`, or returns `None` when there is nothing to wrap.
    ///
    /// `None` is the one case the type refuses; callers turn it into whatever
    /// "nothing" means for them (for a comparison, "the same").
    pub fn new(items: Vec<T>) -> Option<Self> {
        if items.is_empty() {
            None
        } else {
            Some(Self(items))
        }
    }

    /// The elements, in the order they were given. The slice is never empty.
    pub fn as_slice(&self) -> &[T] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_vec_gives_none() {
        assert_eq!(NonEmpty::<u8>::new(Vec::new()), None);
    }

    #[test]
    fn non_empty_vec_keeps_its_elements_in_order() {
        let list = NonEmpty::new(vec![3, 1, 2]).expect("three elements");
        assert_eq!(list.as_slice(), &[3, 1, 2]);
    }

    #[test]
    fn single_element_is_accepted() {
        let list = NonEmpty::new(vec!["a"]).expect("one element");
        assert_eq!(list.as_slice(), &["a"]);
    }
}
