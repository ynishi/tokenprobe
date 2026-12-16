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
//! head + Vec<T> --NonEmpty::with_head--> NonEmpty<T>   never empty
//! ```
//!
//! Invariant: a `NonEmpty<T>` always holds at least one element, and the only
//! ways to build one are [`NonEmpty::new`] (which may refuse) and
//! [`NonEmpty::with_head`] (which cannot). There is no error type: the empty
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

    /// A list of `head` followed by `tail`.
    ///
    /// It never fails: the head is the one element the type needs. Use it where
    /// the caller already holds an element, so there is no empty case to handle.
    pub fn with_head(head: T, tail: Vec<T>) -> Self {
        let mut items = vec![head];
        items.extend(tail);
        Self(items)
    }

    /// The elements, in the order they were given. The slice is never empty.
    pub fn as_slice(&self) -> &[T] {
        &self.0
    }

    /// The first element. It always exists, so there is no `Option` to handle.
    pub fn first(&self) -> &T {
        &self.0[0]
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

    #[test]
    fn with_head_puts_the_head_first_and_keeps_the_tail_in_order() {
        assert_eq!(NonEmpty::with_head(1, vec![2, 3]).as_slice(), &[1, 2, 3]);
    }

    #[test]
    fn with_head_and_an_empty_tail_is_one_element() {
        assert_eq!(NonEmpty::with_head("a", vec![]).as_slice(), &["a"]);
    }

    #[test]
    fn first_is_the_head_whatever_follows_it() {
        assert_eq!(NonEmpty::with_head(1, vec![2, 3]).first(), &1);
        assert_eq!(NonEmpty::with_head("a", vec![]).first(), &"a");
        assert_eq!(NonEmpty::new(vec![3, 1, 2]).expect("three").first(), &3);
    }
}
