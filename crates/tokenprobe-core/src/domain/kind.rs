//! The kind of a call: what the event of a call says the call was for.
//!
//! A provider makes calls the user did not ask for (a session's title, the
//! summary of a subagent, compaction) and says on the event of each call what
//! it was for. Some of those calls are not written in the session record, so a
//! call that only the events observed is not always one the record is missing.
//! The domain does not know any provider's words: an adapter reads what the
//! event says into an [`EventKind`], and the domain keeps the words it was
//! given, uninterpreted, as a [`KindLabel`].
//!
//! ```text
//! an event's fact --adapter--> EventKind::Unrecorded(label)    listed as a kind the record
//!                                                              does not carry
//!                              EventKind::Unlisted(label)  stated, not listed
//!                              EventKind::NotStated            the event does not say
//!
//! a call --------------------> CallKind::NoEvent               no event observed the call
//!                              CallKind::Event(EventKind)      the kind its event has
//! ```
//!
//! Invariants:
//!
//! - A kind is read from an event only. A call with no event has
//!   [`CallKind::NoEvent`]: no path that states a kind observed it, which is not
//!   the same as an event that states none ([`EventKind::NotStated`]).
//! - Only the absence from the record is listed. A kind that is not listed, or
//!   not stated, is counted as one the record carries, so that a new kind of
//!   call shows as missing from the record and is looked at (REQ-27).
//! - [`EventKind::is_outside_record`] is the one place that says whether a kind
//!   is one the record does not carry.

/// What a provider called a kind of call, as it wrote it.
///
/// The domain does not interpret it: any text is a label, an empty one
/// included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KindLabel(String);

impl KindLabel {
    /// A label of the text the provider wrote.
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text, as the provider wrote it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the event of a call says about its kind, as an adapter reads it.
///
/// `Unlisted` means "not on the list of kinds measured as not written in the
/// record"; it does not mean that the adapter finds the value strange.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// The kind is one the adapter lists as not written in the session record.
    Unrecorded(KindLabel),
    /// The event states a kind that is not on the adapter's list of kinds
    /// measured as not written in the record. That is all it says: it does not
    /// say whether the value is right or whether the record carries the call.
    /// It is counted as one the record carries.
    Unlisted(KindLabel),
    /// The event does not state a kind. It is counted as one the record carries.
    NotStated,
}

impl EventKind {
    /// Whether the record does not carry a call of this kind: the one place
    /// that decides it.
    pub fn is_outside_record(&self) -> bool {
        match self {
            Self::Unrecorded(_) => true,
            Self::Unlisted(_) | Self::NotStated => false,
        }
    }

    /// What the provider called the kind, when the event states one.
    pub fn label(&self) -> Option<&KindLabel> {
        match self {
            Self::Unrecorded(label) | Self::Unlisted(label) => Some(label),
            Self::NotStated => None,
        }
    }
}

/// The kind of a call: its event's, or none when no event observed it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CallKind {
    /// No event observed the call, so no path that states a kind did.
    NoEvent,
    /// The kind the call's event has.
    Event(EventKind),
}

impl CallKind {
    /// Whether the record does not carry a call of this kind. A call with no
    /// event is not of such a kind.
    pub fn is_outside_record(&self) -> bool {
        match self {
            Self::NoEvent => false,
            Self::Event(kind) => kind.is_outside_record(),
        }
    }

    /// What the provider called the kind, when the call's event states one.
    pub fn label(&self) -> Option<&KindLabel> {
        match self {
            Self::NoEvent => None,
            Self::Event(kind) => kind.label(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(text: &str) -> KindLabel {
        KindLabel::new(text)
    }

    #[test]
    fn a_label_keeps_any_text_as_written() {
        for text in ["", "compact", "agent:x y", " padded ", "日本語"] {
            assert_eq!(label(text).as_str(), text);
        }
    }

    #[test]
    fn only_a_listed_kind_is_outside_the_record() {
        assert!(EventKind::Unrecorded(label("a")).is_outside_record());
        assert!(!EventKind::Unlisted(label("a")).is_outside_record());
        assert!(!EventKind::NotStated.is_outside_record());
    }

    #[test]
    fn a_call_with_no_event_is_not_of_a_kind_outside_the_record() {
        assert!(!CallKind::NoEvent.is_outside_record());
        assert!(CallKind::Event(EventKind::Unrecorded(label("a"))).is_outside_record());
        assert!(!CallKind::Event(EventKind::Unlisted(label("a"))).is_outside_record());
        assert!(!CallKind::Event(EventKind::NotStated).is_outside_record());
    }

    #[test]
    fn the_label_is_there_when_the_event_states_a_kind() {
        assert_eq!(
            EventKind::Unrecorded(label("a"))
                .label()
                .map(KindLabel::as_str),
            Some("a")
        );
        assert_eq!(
            EventKind::Unlisted(label("b"))
                .label()
                .map(KindLabel::as_str),
            Some("b")
        );
        assert_eq!(EventKind::NotStated.label(), None);
        assert_eq!(CallKind::NoEvent.label(), None);
        assert_eq!(
            CallKind::Event(EventKind::Unlisted(label("b")))
                .label()
                .map(KindLabel::as_str),
            Some("b")
        );
        assert_eq!(CallKind::Event(EventKind::NotStated).label(), None);
    }

    #[test]
    fn no_event_and_an_event_that_states_no_kind_are_different_values() {
        assert_ne!(CallKind::NoEvent, CallKind::Event(EventKind::NotStated));
    }
}
