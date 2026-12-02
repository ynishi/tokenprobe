//! The kinds of call Claude Code's events state, and which of them the session
//! record does not carry (ADR-55).
//!
//! An event of a call states what the call was for in its attribute
//! `query_source`, which the adapter keeps as `claude_code.query_source`. This is
//! the one place that reads that value into an [`EventKind`], and the one place
//! the provider's values for it are listed. The kind is read when the ledger is
//! read, from the fact the ledger already keeps, so correcting the list applies
//! to a ledger already written.
//!
//! ```text
//! the fact of an event
//!   no attribute `claude_code.query_source`  ──> EventKind::NotStated
//!   a value in OUTSIDE_RECORD                ──> EventKind::Unrecorded(value)
//!   any other value                          ──> EventKind::Unlisted(value)
//! ```
//!
//! The list holds only what was measured as not written in the record, and it is
//! the one declaration of it, [`OUTSIDE_RECORD`]. It was measured with Claude
//! Code v2.1.334 ([`MEASURED_WITH`]): in an interactive session the events alone
//! held the title of the session and the summaries of its subagents, and
//! compaction was seen by the events alone there and in a session without a
//! person. Every other value is not on the list, and is read as
//! [`EventKind::Unlisted`], which is counted as one the record carries, so a
//! kind that is new, or one this list has not seen, shows as missing from the
//! record and is looked at (REQ-27). Of the values seen on calls that both paths
//! held, `sdk` and `agent:builtin:Explore` were seen; they are not listed either:
//! the list says what is absent from the record, and nothing else.
//!
//! Invariants:
//!
//! - The attribute is read by its name only, as text; the value is not
//!   interpreted beyond being equal to a listed value, and is kept whole as the
//!   label.
//! - A fact whose attribute is there but is not text states no kind. The
//!   adapter's own reading of an event never keeps such a fact; the case only
//!   keeps the function total.
//! - The reader is asked for event facts only, which is the caller's to
//!   ensure ([`crate::domain::call::Received::new`] does).

use super::events;
use super::shape::kept;
use crate::app::ports::{AdapterIdError, KindReader, KindSource, ProviderVersion};
use crate::domain::attributes::AttributeValue;
use crate::domain::kind::{EventKind, KindLabel};
use crate::domain::observation::Fact;

/// The provider and the version the list below was measured with.
const MEASURED_WITH: &str = "claude-code 2.1.334";

/// The values of `query_source` of calls the session record does not carry, as
/// measured with the version in [`MEASURED_WITH`]: the title of a session, the
/// summary of a subagent and compaction.
const OUTSIDE_RECORD: [&str; 3] = ["generate_session_title", "agent_summary", "compact"];

/// The reader of the kind of a Claude Code call from the fact of its event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClaudeCodeKinds {
    source: KindSource,
}

/// The reader of kinds, built once when a ledger is opened.
///
/// It returns the checked results of the constructors of the names it is made
/// of; for the constants used here they are `Ok`, which the tests below check.
pub(crate) fn kind_reader() -> Result<ClaudeCodeKinds, AdapterIdError> {
    Ok(ClaudeCodeKinds {
        source: KindSource::new(events::adapter_id()?, ProviderVersion::new(MEASURED_WITH)?),
    })
}

impl KindReader for ClaudeCodeKinds {
    fn kind_of(&self, fact: &Fact) -> EventKind {
        let stated = fact
            .attributes()
            .iter()
            .find(|(name, _)| name.as_str() == kept::QUERY_SOURCE)
            .map(|(_, value)| value);
        match stated {
            Some(AttributeValue::Text(text)) => {
                let label = KindLabel::new(text.as_str());
                if OUTSIDE_RECORD.contains(&text.as_str()) {
                    EventKind::Unrecorded(label)
                } else {
                    EventKind::Unlisted(label)
                }
            }
            Some(AttributeValue::Integer(_) | AttributeValue::Boolean(_)) | None => {
                EventKind::NotStated
            }
        }
    }

    fn source(&self) -> &KindSource {
        &self.source
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::attributes::{AttributeName, Attributes};
    use crate::domain::ids::{ModelId, RequestId, SessionId};
    use crate::domain::measured::{AbsentReason, Measured};
    use crate::domain::observation::{ObservationKey, RunRef};
    use crate::domain::tokens::TokenCounts;

    fn name(text: &str) -> AttributeName {
        AttributeName::try_from(text).expect("valid name")
    }

    /// The fact of an event with these attributes.
    fn event_with(attributes: Vec<(AttributeName, AttributeValue)>) -> Fact {
        Fact::new(
            ObservationKey::Event(RequestId::try_from("r1").expect("valid")),
            SessionId::try_from("s1").expect("valid"),
            RunRef::Main,
            Measured::Absent(AbsentReason::NotCarried),
            ModelId::try_from("m1").expect("valid"),
            Measured::Absent(AbsentReason::NotCarried),
            TokenCounts::new(1, 1, 1, 1),
            Measured::Absent(AbsentReason::NotCarried),
            Measured::Absent(AbsentReason::NotCarried),
            Attributes::new(attributes).expect("no duplicate name"),
        )
    }

    fn stating(value: &str) -> Fact {
        event_with(vec![(
            name("claude_code.query_source"),
            AttributeValue::Text(value.to_owned()),
        )])
    }

    fn reader() -> ClaudeCodeKinds {
        kind_reader().expect("the adapter's names are valid")
    }

    #[test]
    fn the_measured_values_are_kinds_the_record_does_not_carry() {
        for value in ["generate_session_title", "agent_summary", "compact"] {
            let kind = reader().kind_of(&stating(value));
            assert_eq!(
                kind,
                EventKind::Unrecorded(KindLabel::new(value)),
                "{value}"
            );
            assert!(kind.is_outside_record(), "{value}");
        }
    }

    #[test]
    fn a_value_seen_in_both_paths_is_not_listed_and_is_counted_as_carried_by_the_record() {
        for value in ["sdk", "agent:builtin:Explore", "agent:custom"] {
            let kind = reader().kind_of(&stating(value));
            assert_eq!(kind, EventKind::Unlisted(KindLabel::new(value)), "{value}");
            assert!(!kind.is_outside_record(), "{value}");
        }
    }

    #[test]
    fn a_value_that_is_not_known_is_counted_as_carried_by_the_record_and_kept_whole() {
        for value in [
            "repl_main_thread",
            "example_upkeep",
            "",
            " compact",
            "compact ",
            "Compact",
            "COMPACT",
            "compact:more",
            "agent_summary2",
        ] {
            let kind = reader().kind_of(&stating(value));
            assert_eq!(
                kind,
                EventKind::Unlisted(KindLabel::new(value)),
                "{value:?}"
            );
            assert!(!kind.is_outside_record(), "{value:?}");
        }
    }

    #[test]
    fn an_event_without_the_attribute_states_no_kind() {
        let kind = reader().kind_of(&event_with(Vec::new()));
        assert_eq!(kind, EventKind::NotStated);
        assert!(!kind.is_outside_record());
    }

    #[test]
    fn another_attribute_is_not_a_kind() {
        let other = event_with(vec![(
            name("claude_code.effort"),
            AttributeValue::Text("compact".to_owned()),
        )]);
        assert_eq!(reader().kind_of(&other), EventKind::NotStated);
    }

    #[test]
    fn an_attribute_that_is_not_text_states_no_kind() {
        for value in [AttributeValue::Integer(1), AttributeValue::Boolean(true)] {
            let fact = event_with(vec![(name("claude_code.query_source"), value)]);
            assert_eq!(reader().kind_of(&fact), EventKind::NotStated);
        }
    }

    #[test]
    fn the_source_names_the_events_adapter_and_the_version_the_list_was_measured_with() {
        let reader = reader();
        let source = reader.source();
        assert_eq!(source.adapter().name(), "claude-code-events");
        assert_eq!(source.adapter().version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(source.measured_with().as_str(), "claude-code 2.1.334");
        assert_eq!(source.adapter(), &events::adapter_id().expect("valid"));
    }
}
