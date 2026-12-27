//! Facts: what one path said about one call.
//!
//! A [`Fact`] is what one path (the provider's events, or the session
//! transcript) said about one call. A call is not a fact; it is put together from
//! the facts of both paths by the core.
//!
//! ```text
//! ObservationKey ::= Event(RequestId)
//!                  | Transcript(MessageId, RequestId)
//!
//! RunRef::from_ids(agent, parent): (None, None)       -> Main
//!                                  (Some a, None)     -> Agent a, parent Main
//!                                  (Some a, Some p)   -> Agent a, parent Agent p
//!                                  (None, Some _)     -> ParentWithoutAgent
//! ```
//!
//! Invariants:
//!
//! - Two facts are the same when every field is equal. The time of receipt is not
//!   a field of a fact, so it never makes two facts differ (REQ-2, ADR-38).
//! - A run's parent is only named when the run itself is named: a parent
//!   without an agent cannot be built (ADR-21).
//!
//! # Errors
//!
//! [`RunRefError::ParentWithoutAgent`] means a record named a parent agent id but
//! no agent id for the run. The record is inconsistent.

use super::attributes::Attributes;
use super::cost::Decimal;
use super::ids::{AgentId, MessageId, ModelId, PromptId, RequestId, SessionId};
use super::measured::Measured;
use super::time::Timestamp;
use super::tokens::{CacheWriteSplit, TokenCounts};

/// Which path an observation came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourcePath {
    /// The provider's event stream, the main path (ADR-4).
    Event,
    /// The session transcript the provider writes.
    Transcript,
}

/// What a fact is looked up by (ADR-5).
///
/// An event is identified by its request id; a transcript record by its
/// message id and request id. Two observations with the same key are the same
/// claim made twice.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObservationKey {
    /// An event observation.
    Event(RequestId),
    /// A transcript observation: message id, then request id.
    Transcript(MessageId, RequestId),
}

impl ObservationKey {
    /// The request id, which every key carries and which joins the paths.
    pub fn request_id(&self) -> &RequestId {
        match self {
            Self::Event(request) | Self::Transcript(_, request) => request,
        }
    }

    /// The path this key belongs to.
    pub fn path(&self) -> SourcePath {
        match self {
            Self::Event(_) => SourcePath::Event,
            Self::Transcript(..) => SourcePath::Transcript,
        }
    }
}

/// The parent of an agent run.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Parent {
    /// The main run started the agent.
    Main,
    /// Another agent started it.
    Agent(AgentId),
}

/// Why a run cannot be placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RunRefError {
    /// A parent agent was named for a run that has no agent id.
    #[error("a parent agent was given for a run that has no agent id")]
    ParentWithoutAgent,
}

/// Where a run sits in its session: the main run, or an agent and who started
/// it (ADR-21, TERM-3).
///
/// It is a place, not a run: every session has a main run, so `Main` of one
/// session and `Main` of another are the same place.
///
/// Subagent calls are calls as any other (REQ-3), and this is what lets them be
/// told apart within a session. It orders, so it can key a map.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunRef {
    /// The main run.
    Main,
    /// An agent's run.
    Agent {
        /// The agent that ran.
        id: AgentId,
        /// Who started it.
        parent: Parent,
    },
}

impl RunRef {
    /// Places a run from the ids a record carries.
    ///
    /// This is the one place the pair of ids becomes a run, so an impossible
    /// pair (a parent with no agent) is refused rather than guessed at.
    pub fn from_ids(
        agent: Option<AgentId>,
        parent: Option<AgentId>,
    ) -> Result<RunRef, RunRefError> {
        match (agent, parent) {
            (None, None) => Ok(Self::Main),
            (None, Some(_)) => Err(RunRefError::ParentWithoutAgent),
            (Some(id), None) => Ok(Self::Agent {
                id,
                parent: Parent::Main,
            }),
            (Some(id), Some(parent)) => Ok(Self::Agent {
                id,
                parent: Parent::Agent(parent),
            }),
        }
    }
}

/// What one path said about one call, as values and nothing more.
///
/// The id a fact is given on receipt, when it was received and which adapter
/// version read it are not part of it, so receiving the same claim twice
/// yields the same fact (REQ-2, ADR-38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    key: ObservationKey,
    session: SessionId,
    run: RunRef,
    prompt: Measured<PromptId>,
    model: ModelId,
    occurred_at: Measured<Timestamp>,
    tokens: TokenCounts,
    cache_write_split: Measured<CacheWriteSplit>,
    reported_cost: Measured<Decimal>,
    attributes: Attributes,
}

impl Fact {
    /// Builds a fact from the ten things a path says about a call.
    #[expect(
        clippy::too_many_arguments,
        reason = "a fact is these ten fields; grouping them would only move the list"
    )]
    pub fn new(
        key: ObservationKey,
        session: SessionId,
        run: RunRef,
        prompt: Measured<PromptId>,
        model: ModelId,
        occurred_at: Measured<Timestamp>,
        tokens: TokenCounts,
        cache_write_split: Measured<CacheWriteSplit>,
        reported_cost: Measured<Decimal>,
        attributes: Attributes,
    ) -> Self {
        Self {
            key,
            session,
            run,
            prompt,
            model,
            occurred_at,
            tokens,
            cache_write_split,
            reported_cost,
            attributes,
        }
    }

    /// The key the fact is looked up by.
    pub fn key(&self) -> &ObservationKey {
        &self.key
    }

    /// The session the call belongs to.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// Where the call ran.
    pub fn run(&self) -> &RunRef {
        &self.run
    }

    /// The prompt the call answered, when the path carries it (REQ-8).
    pub fn prompt(&self) -> &Measured<PromptId> {
        &self.prompt
    }

    /// The model the call used.
    pub fn model(&self) -> &ModelId {
        &self.model
    }

    /// When the call happened, when the path carries it.
    pub fn occurred_at(&self) -> &Measured<Timestamp> {
        &self.occurred_at
    }

    /// The token counts this path reported.
    pub fn tokens(&self) -> &TokenCounts {
        &self.tokens
    }

    /// How cache writes divide by lifetime, when the path carries it.
    pub fn cache_write_split(&self) -> &Measured<CacheWriteSplit> {
        &self.cache_write_split
    }

    /// The cost the provider reported, when the path carries it (REQ-6).
    pub fn reported_cost(&self) -> &Measured<Decimal> {
        &self.reported_cost
    }

    /// The extra attributes the adapter kept.
    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid agent id")
    }

    #[test]
    fn a_run_is_placed_by_the_ids_its_record_carries() {
        assert_eq!(RunRef::from_ids(None, None), Ok(RunRef::Main));
        assert_eq!(
            RunRef::from_ids(Some(agent("a")), None),
            Ok(RunRef::Agent {
                id: agent("a"),
                parent: Parent::Main,
            })
        );
        assert_eq!(
            RunRef::from_ids(Some(agent("a")), Some(agent("p"))),
            Ok(RunRef::Agent {
                id: agent("a"),
                parent: Parent::Agent(agent("p")),
            })
        );
    }

    #[test]
    fn a_parent_without_an_agent_is_refused() {
        assert_eq!(
            RunRef::from_ids(None, Some(agent("p"))),
            Err(RunRefError::ParentWithoutAgent)
        );
    }
}
