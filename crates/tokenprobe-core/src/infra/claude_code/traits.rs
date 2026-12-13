//! The name of the agent a Claude Code fact says made its call, for the rules
//! of classification (ADR-27).
//!
//! Both paths keep it as the attribute `claude_code.agent_name`: the session
//! record from the `agentType` of a subagent's meta file, and an event from its
//! own attribute. This is the one place that reads it into an [`AgentName`].
//!
//! ```text
//! the fact
//!   no attribute `claude_code.agent_name`, or not text  ──> none
//!   GENERIC_AGENT ("custom") on an event's fact
//!     (what an event says of every agent the user
//!      defined, whatever its name)                       ──> none
//!   a text the ledger refuses as an id                   ──> none
//!   any other text, "custom" on a transcript's fact too  ──> AgentName(text)
//! ```
//!
//! Which path a fact came from is its key: [`ObservationKey::Event`] is an
//! event's, [`ObservationKey::Transcript`] a session record's. Only an event
//! says "custom" of every agent alike; the meta file of a subagent gives the
//! type the agent was started as, so "custom" there is the name of an agent
//! the user called so, and is kept.
//!
//! Invariants:
//!
//! - The value is read by the attribute's name only, and kept whole; nothing is
//!   read from the content of the work.
//! - A name the provider gives every agent alike tells no agent apart, and is
//!   none: a rule that names it would hold of every agent the user defined. The
//!   rules file refuses a row that names it, with the same constant
//!   ([`GENERIC_AGENT`]), since such a row could hold only of a transcript's
//!   fact and would read differently on the two paths.

use super::shape::kept;
use crate::app::ports::TraitReader;
use crate::domain::attributes::AttributeValue;
use crate::domain::classify::AgentName;
use crate::domain::observation::{Fact, ObservationKey};

/// What an event says for the name of every agent the user defined.
pub(crate) const GENERIC_AGENT: &str = "custom";

/// The reader of agents' names from Claude Code facts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ClaudeCodeTraits;

impl TraitReader for ClaudeCodeTraits {
    fn agent_name(&self, fact: &Fact) -> Option<AgentName> {
        let stated = fact
            .attributes()
            .iter()
            .find(|(name, _)| name.as_str() == kept::AGENT_NAME)
            .map(|(_, value)| value)?;
        let from_an_event = matches!(fact.key(), ObservationKey::Event(_));
        match stated {
            AttributeValue::Text(text) if from_an_event && text == GENERIC_AGENT => None,
            AttributeValue::Text(text) => AgentName::try_from(text.as_str()).ok(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::attributes::{AttributeName, Attributes};
    use crate::domain::observation::fixtures::FactSpec;

    fn with(mut spec: FactSpec, value: Option<AttributeValue>) -> Fact {
        if let Some(value) = value {
            spec.attributes = Attributes::new(vec![(
                AttributeName::try_from(kept::AGENT_NAME).expect("valid"),
                value,
            )])
            .expect("one attribute");
        }
        spec.build()
    }

    fn fact_with(value: Option<AttributeValue>) -> Fact {
        with(FactSpec::event("r1"), value)
    }

    fn transcript_fact_with(value: Option<AttributeValue>) -> Fact {
        with(FactSpec::transcript("m1", "r1"), value)
    }

    fn text(value: &str) -> Option<AttributeValue> {
        Some(AttributeValue::Text(value.to_owned()))
    }

    #[test]
    fn a_name_is_read_whole_and_the_generic_one_is_none() {
        let reader = ClaudeCodeTraits;
        assert_eq!(
            reader.agent_name(&fact_with(text("Explore"))),
            Some(AgentName::try_from("Explore").expect("valid"))
        );
        assert_eq!(reader.agent_name(&fact_with(text(""))), None);
        assert_eq!(
            reader.agent_name(&fact_with(Some(AttributeValue::Integer(1)))),
            None
        );
        assert_eq!(reader.agent_name(&fact_with(None)), None);
    }

    #[test]
    fn custom_on_an_event_is_no_name() {
        let reader = ClaudeCodeTraits;
        assert_eq!(reader.agent_name(&fact_with(text(GENERIC_AGENT))), None);
    }

    #[test]
    fn custom_on_a_transcript_fact_is_a_name() {
        let reader = ClaudeCodeTraits;
        assert_eq!(
            reader.agent_name(&transcript_fact_with(text(GENERIC_AGENT))),
            Some(AgentName::try_from(GENERIC_AGENT).expect("valid"))
        );
        assert_eq!(
            reader.agent_name(&transcript_fact_with(text("Plan"))),
            Some(AgentName::try_from("Plan").expect("valid"))
        );
    }
}
