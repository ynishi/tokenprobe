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
//!   GENERIC ("custom": what an event says of every agent
//!            the user defined, whatever its name)        ──> none
//!   a text the ledger refuses as an id                   ──> none
//!   any other text                                       ──> AgentName(text)
//! ```
//!
//! Invariants:
//!
//! - The value is read by the attribute's name only, and kept whole; nothing is
//!   read from the content of the work.
//! - A name the provider gives every agent alike tells no agent apart, and is
//!   none: a rule that names it would hold of every agent the user defined.

use super::shape::kept;
use crate::app::ports::TraitReader;
use crate::domain::attributes::AttributeValue;
use crate::domain::classify::AgentName;
use crate::domain::observation::Fact;

/// What an event says for the name of every agent the user defined.
const GENERIC: &str = "custom";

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
        match stated {
            AttributeValue::Text(text) if text != GENERIC => {
                AgentName::try_from(text.as_str()).ok()
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::attributes::{AttributeName, Attributes};
    use crate::domain::observation::fixtures::FactSpec;

    fn fact_with(value: Option<AttributeValue>) -> Fact {
        let mut spec = FactSpec::event("r1");
        if let Some(value) = value {
            spec.attributes = Attributes::new(vec![(
                AttributeName::try_from(kept::AGENT_NAME).expect("valid"),
                value,
            )])
            .expect("one attribute");
        }
        spec.build()
    }

    #[test]
    fn a_name_is_read_whole_and_the_generic_one_is_none() {
        let reader = ClaudeCodeTraits;
        assert_eq!(
            reader.agent_name(&fact_with(Some(AttributeValue::Text("Explore".to_owned())))),
            Some(AgentName::try_from("Explore").expect("valid"))
        );
        assert_eq!(
            reader.agent_name(&fact_with(Some(AttributeValue::Text("custom".to_owned())))),
            None
        );
        assert_eq!(
            reader.agent_name(&fact_with(Some(AttributeValue::Text(String::new())))),
            None
        );
        assert_eq!(
            reader.agent_name(&fact_with(Some(AttributeValue::Integer(1)))),
            None
        );
        assert_eq!(reader.agent_name(&fact_with(None)), None);
    }
}
