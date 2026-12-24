//! Facts and observations: what one path said about one call, and the record
//! of having received it.
//!
//! A [`Fact`] is what one path (the provider's events, or the session
//! transcript) said about one call. An [`Observation`] is a received fact with
//! the id it was given on receipt: the unit a ledger keeps (ADR-40, TERM-18).
//! A call is not a fact; it is built from observations in the `call` module.
//! The module also holds the place an agent id tells ([`SeenPlace`]) and the run
//! a hook names ([`SeenRun`]).
//!
//! ```text
//! received Fact + ObservationId --Observation::new--> Observation
//!
//! Fact::compare(a, b) --> Comparison::of: Same | Differs(fields in field order)
//!
//! ObservationKey ::= Event(RequestId)
//!                  | Transcript(MessageId, RequestId)    what a ledger looks up by
//!   canonical()  -->  "event\n<request id>"
//!                     "transcript\n<message id>\n<request id>"
//!
//! RunRef::from_ids(agent, parent): (None, None)       -> Main
//!                                  (Some a, None)     -> Agent a, parent Main
//!                                  (Some a, Some p)   -> Agent a, parent Agent p
//!                                  (None, Some _)     -> ParentWithoutAgent
//!
//! Run::new(session, place)         a run: the session and the RunRef in it
//!   Main of session A  !=  Main of session B
//!
//! SeenPlace::from_agent(agent): None    -> Main         the one place ADR-21's
//!                               Some a  -> Agent a      "no agent id" is decided
//! RunRef::from_ids(agent, parent) = from_agent(agent), then the parent
//!
//! SeenRun::new(session, place)          a hook's run: no parent (ADR-65)
//! SeenRun::match_in(runs): same session, same place whatever the parent, each run once
//!    none -> NoCalls   one -> One(Run)   two or more -> Several { first, rest }
//! ```
//!
//! Invariants:
//!
//! - Two facts are the same when every field is equal. The id, the time of
//!   receipt and the adapter's version are not fields of a fact, so they never
//!   make two facts differ (REQ-2, ADR-38). [`Fact::compare`] is the one place
//!   this is decided.
//! - A key has one canonical text form, and the order of keys used to choose a
//!   "first" observation is the order of that text.
//! - A run's parent is only named when the run itself is named: a parent
//!   without an agent cannot be built (ADR-21).
//! - [`RunRef`] is only the place of a run; the run is a [`Run`].
//! - Whether an agent id makes a run the main run or an agent's run is decided
//!   by [`SeenPlace::from_agent`] alone, so the path of events and transcripts
//!   ([`RunRef::from_ids`]) and the path of a hook follow the same rule.
//! - A [`SeenRun`] says no parent, and it meets the ledger's runs only through
//!   [`SeenRun::match_in`]. A [`Run`] never holds an unknown parent.
//! - A [`RunMatch::Several`] holds two or more runs, and the main place never
//!   makes one: a session has one main run.
//!
//! # Errors
//!
//! [`RunRefError::ParentWithoutAgent`] means an adapter reported a parent
//! agent id but no agent id for the run. The record is inconsistent; the
//! adapter should report the run as `Main` only when it has no agent id at all,
//! and otherwise give both ids or only the agent id.

use std::collections::BTreeSet;

use super::attributes::Attributes;
use super::compare::Comparison;
use super::cost::ReportedCost;
use super::ids::{AgentId, MessageId, ModelId, ObservationId, PromptId, RequestId, SessionId};
use super::measured::Measured;
use super::nonempty::NonEmpty;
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

/// What a ledger looks up an observation by (ADR-5).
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

    /// The one text form of the key.
    ///
    /// Storage hashes it to name a file, and the call builder sorts by it to
    /// choose a "first" observation, so every layer agrees on one order.
    /// Ids carry no line break, so the form is unambiguous.
    pub fn canonical(&self) -> String {
        match self {
            Self::Event(request) => format!("event\n{}", request.as_str()),
            Self::Transcript(message, request) => {
                format!("transcript\n{}\n{}", message.as_str(), request.as_str())
            }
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

/// Where a run sits in its session as far as an agent id tells it: the main run
/// when there is none, that agent's run when there is one.
///
/// The parent is left unsaid. [`RunRef::from_ids`] adds it when a record carries
/// it, and a hook input carries none (ADR-21, ADR-65).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SeenPlace {
    /// No agent id: the main run.
    Main,
    /// This agent's run, whoever started it.
    Agent(AgentId),
}

impl SeenPlace {
    /// The place an optional agent id tells: the one place ADR-21's "no agent id
    /// is the main run" is decided.
    pub fn from_agent(agent: Option<AgentId>) -> SeenPlace {
        match agent {
            None => Self::Main,
            Some(id) => Self::Agent(id),
        }
    }
}

/// Where a run sits in its session: the main run, or an agent and who started
/// it (ADR-21, TERM-3).
///
/// It is a place, not a run: every session has a main run, so `Main` of one
/// session and `Main` of another are the same place. The run itself is a
/// [`Run`], which adds the session.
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
    /// pair (a parent with no agent) is refused rather than guessed at. Whether
    /// the agent id makes the main run or an agent's is [`SeenPlace::from_agent`]'s
    /// to decide.
    pub fn from_ids(
        agent: Option<AgentId>,
        parent: Option<AgentId>,
    ) -> Result<RunRef, RunRefError> {
        match (SeenPlace::from_agent(agent), parent) {
            (SeenPlace::Main, None) => Ok(Self::Main),
            (SeenPlace::Main, Some(_)) => Err(RunRefError::ParentWithoutAgent),
            (SeenPlace::Agent(id), None) => Ok(Self::Agent {
                id,
                parent: Parent::Main,
            }),
            (SeenPlace::Agent(id), Some(parent)) => Ok(Self::Agent {
                id,
                parent: Parent::Agent(parent),
            }),
        }
    }
}

/// One agent running once: a session and a place in it (TERM-3).
///
/// A run belongs to one session, and its [`RunRef`] names it only within that
/// session: every session has a main run, and the main run has no id of its
/// own. So a run is a session and a place in it, and calls are kept apart per
/// `Run` (REQ-3). It orders, with the session first and then the place, so it
/// can key a map.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Run {
    session: SessionId,
    place: RunRef,
}

impl Run {
    /// The run at `place` in `session`.
    pub fn new(session: SessionId, place: RunRef) -> Self {
        Self { session, place }
    }

    /// The session the run belongs to.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// Where the run sits in its session.
    pub fn place(&self) -> &RunRef {
        &self.place
    }

    /// The run as a hook would name it: its session and its place, its parent
    /// not looked at (ADR-65).
    pub fn seen(&self) -> SeenRun {
        SeenRun::new(self.session.clone(), seen_place(&self.place))
    }
}

/// The run a hook names: its session and its place, without a parent (ADR-65).
///
/// It is not a [`Run`]: a run's parent is always known (ADR-21), and a hook's
/// input does not carry one. It meets the runs of a ledger only through
/// [`SeenRun::match_in`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeenRun {
    session: SessionId,
    place: SeenPlace,
}

impl SeenRun {
    /// The run at `place` in `session`, as a hook names it.
    pub fn new(session: SessionId, place: SeenPlace) -> Self {
        Self { session, place }
    }

    /// The session the hook names.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The place the hook's agent id tells.
    pub fn place(&self) -> &SeenPlace {
        &self.place
    }

    /// Which run of the ledger this is (ADR-65): the ledger's run of the same
    /// session and the same agent id, whatever its parent, or the session's main
    /// run for the main place.
    ///
    /// `runs` may name a run more than once, in any order: each run counts once,
    /// and several are given in the order of [`Run`].
    pub fn match_in<'a>(&self, runs: impl IntoIterator<Item = &'a Run>) -> RunMatch {
        let matched: BTreeSet<&Run> = runs
            .into_iter()
            .filter(|run| run.session() == &self.session && seen_place(run.place()) == self.place)
            .collect();
        let mut matched = matched.into_iter().cloned();
        match (matched.next(), matched.next()) {
            (None, _) => RunMatch::NoCalls,
            (Some(run), None) => RunMatch::One(run),
            (Some(first), Some(second)) => RunMatch::Several {
                first,
                rest: NonEmpty::with_head(second, matched.collect()),
            },
        }
    }
}

/// The place a ledger's run is seen as when its parent is not looked at.
fn seen_place(place: &RunRef) -> SeenPlace {
    match place {
        RunRef::Main => SeenPlace::Main,
        RunRef::Agent { id, .. } => SeenPlace::Agent(id.clone()),
    }
}

/// Which run of the ledger a hook's run is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunMatch {
    /// Exactly one run of the ledger.
    One(Run),
    /// No run of the ledger: the run has no calls there. ADR-65 keeps a link to
    /// it and counts it as such.
    NoCalls,
    /// Two or more runs of the ledger: one agent id placed under different
    /// parents.
    Several {
        /// The first run, in the order of [`Run`].
        first: Run,
        /// The others, in that order; there is at least one.
        rest: NonEmpty<Run>,
    },
}

/// One field of a [`Fact`], the unit of comparison between two facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FactField {
    /// The observation key.
    Key,
    /// The session.
    Session,
    /// The run.
    Run,
    /// The prompt.
    Prompt,
    /// The model.
    Model,
    /// When the call happened.
    OccurredAt,
    /// The token counts.
    Tokens,
    /// The split of cache writes by lifetime.
    CacheWriteSplit,
    /// The cost the provider reported.
    ReportedCost,
    /// The extra attributes.
    Attributes,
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
    reported_cost: Measured<ReportedCost>,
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
        reported_cost: Measured<ReportedCost>,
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
    pub fn reported_cost(&self) -> &Measured<ReportedCost> {
        &self.reported_cost
    }

    /// The extra attributes the adapter kept.
    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }

    /// Compares two facts field by field and names every field that differs.
    ///
    /// The one judgement of "the same fact" (REQ-2, ADR-38): when a fact is
    /// received again, this decides whether it is the same, not `==`. A different key
    /// is a difference like any other, listed as [`FactField::Key`], not an
    /// error: the caller decides what two facts under different keys mean.
    pub fn compare(&self, other: &Fact) -> Comparison<FactField> {
        let mut differing = BTreeSet::new();
        if self.key != other.key {
            differing.insert(FactField::Key);
        }
        if self.session != other.session {
            differing.insert(FactField::Session);
        }
        if self.run != other.run {
            differing.insert(FactField::Run);
        }
        if self.prompt != other.prompt {
            differing.insert(FactField::Prompt);
        }
        if self.model != other.model {
            differing.insert(FactField::Model);
        }
        if self.occurred_at != other.occurred_at {
            differing.insert(FactField::OccurredAt);
        }
        if self.tokens != other.tokens {
            differing.insert(FactField::Tokens);
        }
        if self.cache_write_split != other.cache_write_split {
            differing.insert(FactField::CacheWriteSplit);
        }
        if self.reported_cost != other.reported_cost {
            differing.insert(FactField::ReportedCost);
        }
        if self.attributes != other.attributes {
            differing.insert(FactField::Attributes);
        }
        Comparison::of(differing)
    }
}

/// A fact that was received, with the id it was given.
///
/// This is the unit a ledger keeps. The id tells two observations of one key
/// apart; it is not part of what the fact says (ADR-40, TERM-18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    id: ObservationId,
    fact: Fact,
}

impl Observation {
    /// Records that `fact` was received and gave it `id`.
    pub fn new(id: ObservationId, fact: Fact) -> Self {
        Self { id, fact }
    }

    /// The id given on receipt.
    pub fn id(&self) -> &ObservationId {
        &self.id
    }

    /// What was said.
    pub fn fact(&self) -> &Fact {
        &self.fact
    }

    /// The key of the fact, which is what the ledger looks it up by.
    pub fn key(&self) -> &ObservationKey {
        self.fact.key()
    }
}

/// Builders of facts and observations shared by the tests of the modules that
/// consume them.
#[cfg(test)]
pub(crate) mod fixtures {
    use uuid::Uuid;

    use super::*;
    use crate::domain::cost::{Currency, Decimal};
    use crate::domain::measured::AbsentReason;

    pub(crate) fn request(text: &str) -> RequestId {
        RequestId::try_from(text).expect("valid request id")
    }

    pub(crate) fn message(text: &str) -> MessageId {
        MessageId::try_from(text).expect("valid message id")
    }

    pub(crate) fn agent(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid agent id")
    }

    /// The values of a fact, open to change before it is built.
    #[derive(Clone)]
    pub(crate) struct FactSpec {
        pub(crate) key: ObservationKey,
        pub(crate) session: SessionId,
        pub(crate) run: RunRef,
        pub(crate) prompt: Measured<PromptId>,
        pub(crate) model: ModelId,
        pub(crate) occurred_at: Measured<Timestamp>,
        pub(crate) tokens: TokenCounts,
        pub(crate) cache_write_split: Measured<CacheWriteSplit>,
        pub(crate) reported_cost: Measured<ReportedCost>,
        pub(crate) attributes: Attributes,
    }

    impl FactSpec {
        fn with_key(key: ObservationKey) -> Self {
            Self {
                key,
                session: SessionId::try_from("s1").expect("valid"),
                run: RunRef::Main,
                prompt: Measured::Present(PromptId::try_from("p1").expect("valid")),
                model: ModelId::try_from("m1").expect("valid"),
                occurred_at: Measured::Present(Timestamp::from_unix_nanos(1_000)),
                tokens: TokenCounts::new(10, 5, 3, 2),
                cache_write_split: Measured::Present(CacheWriteSplit::new(1, 1)),
                reported_cost: Measured::Absent(AbsentReason::NotCarried),
                attributes: Attributes::new(Vec::new()).expect("empty"),
            }
        }

        /// An event fact for `request_id`.
        pub(crate) fn event(request_id: &str) -> Self {
            Self::with_key(ObservationKey::Event(request(request_id)))
        }

        /// A transcript fact for `message_id` and `request_id`.
        pub(crate) fn transcript(message_id: &str, request_id: &str) -> Self {
            Self::with_key(ObservationKey::Transcript(
                message(message_id),
                request(request_id),
            ))
        }

        pub(crate) fn tokens(mut self, input: u64, output: u64, read: u64, write: u64) -> Self {
            self.tokens = TokenCounts::new(input, output, read, write);
            self
        }

        pub(crate) fn split(mut self, five_minutes: u64, one_hour: u64) -> Self {
            self.cache_write_split =
                Measured::Present(CacheWriteSplit::new(five_minutes, one_hour));
            self
        }

        pub(crate) fn no_split(mut self) -> Self {
            self.cache_write_split = Measured::Absent(AbsentReason::NotCarried);
            self
        }

        pub(crate) fn cost(mut self, amount: &str) -> Self {
            self.reported_cost = Measured::Present(ReportedCost::new(
                Currency::Usd,
                amount.parse::<Decimal>().expect("valid decimal"),
            ));
            self
        }

        pub(crate) fn session(mut self, session: &str) -> Self {
            self.session = SessionId::try_from(session).expect("valid");
            self
        }

        pub(crate) fn model(mut self, model: &str) -> Self {
            self.model = ModelId::try_from(model).expect("valid");
            self
        }

        pub(crate) fn run(mut self, run: RunRef) -> Self {
            self.run = run;
            self
        }

        pub(crate) fn at(mut self, nanos: i64) -> Self {
            self.occurred_at = Measured::Present(Timestamp::from_unix_nanos(nanos));
            self
        }

        pub(crate) fn prompt(mut self, prompt: &str) -> Self {
            self.prompt = Measured::Present(PromptId::try_from(prompt).expect("valid"));
            self
        }

        pub(crate) fn no_prompt(mut self) -> Self {
            self.prompt = Measured::Absent(AbsentReason::NotCarried);
            self
        }

        pub(crate) fn build(&self) -> Fact {
            Fact::new(
                self.key.clone(),
                self.session.clone(),
                self.run.clone(),
                self.prompt.clone(),
                self.model.clone(),
                self.occurred_at.clone(),
                self.tokens,
                self.cache_write_split.clone(),
                self.reported_cost.clone(),
                self.attributes.clone(),
            )
        }

        /// The fact as received under a fixed id number `n`.
        pub(crate) fn observation(&self, n: u128) -> Observation {
            Observation::new(ObservationId::from_uuid(Uuid::from_u128(n)), self.build())
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::fixtures::{FactSpec, agent, message, request};
    use super::*;
    use crate::domain::attributes::{AttributeName, AttributeValue};
    use crate::domain::measured::AbsentReason;

    fn differs(fields: &[FactField]) -> Comparison<FactField> {
        Comparison::of(fields.iter().copied().collect::<BTreeSet<_>>())
    }

    #[test]
    fn a_run_is_seen_by_its_session_and_its_place_without_its_parent() {
        let session = SessionId::try_from("s1").expect("valid");
        let main = Run::new(session.clone(), RunRef::Main);
        assert_eq!(main.seen(), SeenRun::new(session.clone(), SeenPlace::Main));
        for parent in [Parent::Main, Parent::Agent(agent("p1"))] {
            let run = Run::new(
                session.clone(),
                RunRef::Agent {
                    id: agent("a1"),
                    parent,
                },
            );
            assert_eq!(
                run.seen(),
                SeenRun::new(session.clone(), SeenPlace::Agent(agent("a1")))
            );
        }
    }

    #[test]
    fn the_same_fact_compares_as_same() {
        let spec = FactSpec::event("r1");
        assert_eq!(spec.build().compare(&spec.build()), Comparison::Same);
    }

    #[test]
    fn each_single_changed_field_is_the_only_one_named() {
        let base = FactSpec::event("r1");

        let mut key = base.clone();
        key.key = ObservationKey::Event(request("r2"));
        let mut session = base.clone();
        session.session = SessionId::try_from("other").expect("valid");
        let mut run = base.clone();
        run.run = RunRef::Agent {
            id: agent("a1"),
            parent: Parent::Main,
        };
        let mut prompt = base.clone();
        prompt.prompt = Measured::Absent(AbsentReason::NotCarried);
        let mut model = base.clone();
        model.model = ModelId::try_from("other").expect("valid");
        let mut occurred_at = base.clone();
        occurred_at.occurred_at = Measured::Present(Timestamp::from_unix_nanos(2_000));
        let mut tokens = base.clone();
        tokens.tokens = TokenCounts::new(11, 5, 3, 2);
        let mut split = base.clone();
        split.cache_write_split = Measured::Present(CacheWriteSplit::new(2, 0));
        let cost = base.clone().cost("0.5");
        let mut attributes = base.clone();
        attributes.attributes = Attributes::new(vec![(
            AttributeName::try_from("k").expect("valid"),
            AttributeValue::Boolean(true),
        )])
        .expect("no duplicate");

        let cases = [
            (FactField::Key, key),
            (FactField::Session, session),
            (FactField::Run, run),
            (FactField::Prompt, prompt),
            (FactField::Model, model),
            (FactField::OccurredAt, occurred_at),
            (FactField::Tokens, tokens),
            (FactField::CacheWriteSplit, split),
            (FactField::ReportedCost, cost),
            (FactField::Attributes, attributes),
        ];
        assert_eq!(cases.len(), 10);
        for (field, changed) in cases {
            assert_eq!(
                base.build().compare(&changed.build()),
                differs(&[field]),
                "{field:?}"
            );
        }
    }

    #[test]
    fn two_changed_fields_are_both_named_in_declared_order() {
        let base = FactSpec::event("r1");
        let changed = base.clone().tokens(99, 5, 3, 2).model("other");
        assert_eq!(
            base.build().compare(&changed.build()),
            differs(&[FactField::Model, FactField::Tokens])
        );
    }

    #[test]
    fn the_fields_that_differ_are_listed_in_the_order_declared() {
        let base = FactSpec::event("r1");
        let mut changed = base.clone();
        changed.attributes = Attributes::new(vec![(
            AttributeName::try_from("k").expect("valid"),
            AttributeValue::Boolean(true),
        )])
        .expect("no duplicate");
        changed.model = ModelId::try_from("other").expect("valid");
        changed.key = ObservationKey::Event(request("r2"));

        let Comparison::Differs(fields) = base.build().compare(&changed.build()) else {
            panic!("the facts differ");
        };
        assert_eq!(
            fields.as_slice(),
            &[FactField::Key, FactField::Model, FactField::Attributes]
        );
    }

    #[test]
    fn a_different_key_is_listed_as_key_and_is_not_an_error() {
        let event = FactSpec::event("r1").build();
        let transcript = FactSpec::transcript("m1", "r1").build();
        assert_eq!(event.compare(&transcript), differs(&[FactField::Key]));
    }

    #[test]
    fn present_zero_and_absent_are_different_facts() {
        let with_split = FactSpec::event("r1").split(0, 0);
        let without_split = FactSpec::event("r1").no_split();
        assert_eq!(
            with_split.build().compare(&without_split.build()),
            differs(&[FactField::CacheWriteSplit])
        );
    }

    #[test]
    fn the_id_given_on_receipt_does_not_make_facts_differ() {
        let spec = FactSpec::event("r1");
        let first = spec.observation(1);
        let second = spec.observation(2);
        assert_ne!(first.id(), second.id());
        assert_eq!(first.fact().compare(second.fact()), Comparison::Same);
    }

    #[test]
    fn observation_reports_its_id_fact_and_key() {
        let spec = FactSpec::transcript("m1", "r1");
        let observation = spec.observation(9);
        assert_eq!(observation.id().as_uuid(), Uuid::from_u128(9));
        assert_eq!(observation.fact(), &spec.build());
        assert_eq!(
            observation.key(),
            &ObservationKey::Transcript(message("m1"), request("r1"))
        );
    }

    #[test]
    fn canonical_form_of_an_event_key() {
        assert_eq!(
            ObservationKey::Event(request("r1")).canonical(),
            "event\nr1"
        );
    }

    #[test]
    fn canonical_form_of_a_transcript_key() {
        assert_eq!(
            ObservationKey::Transcript(message("m1"), request("r1")).canonical(),
            "transcript\nm1\nr1"
        );
    }

    #[test]
    fn key_reports_its_request_id_and_path() {
        let event = ObservationKey::Event(request("r1"));
        let transcript = ObservationKey::Transcript(message("m1"), request("r2"));
        assert_eq!(event.request_id(), &request("r1"));
        assert_eq!(event.path(), SourcePath::Event);
        assert_eq!(transcript.request_id(), &request("r2"));
        assert_eq!(transcript.path(), SourcePath::Transcript);
    }

    #[test]
    fn no_ids_is_the_main_run() {
        assert_eq!(RunRef::from_ids(None, None), Ok(RunRef::Main));
    }

    #[test]
    fn an_agent_alone_is_started_by_the_main_run() {
        assert_eq!(
            RunRef::from_ids(Some(agent("a")), None),
            Ok(RunRef::Agent {
                id: agent("a"),
                parent: Parent::Main
            })
        );
    }

    #[test]
    fn an_agent_with_a_parent_is_started_by_that_agent() {
        assert_eq!(
            RunRef::from_ids(Some(agent("a")), Some(agent("p"))),
            Ok(RunRef::Agent {
                id: agent("a"),
                parent: Parent::Agent(agent("p"))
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

    #[test]
    fn runs_with_the_same_agent_and_different_parents_are_different_runs() {
        let under_main = RunRef::from_ids(Some(agent("a")), None).expect("valid");
        let under_agent = RunRef::from_ids(Some(agent("a")), Some(agent("p"))).expect("valid");
        assert_ne!(under_main, under_agent);
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid session id")
    }

    #[test]
    fn the_main_runs_of_two_sessions_are_two_runs() {
        let first = Run::new(session("s1"), RunRef::Main);
        let second = Run::new(session("s2"), RunRef::Main);
        assert_ne!(first, second);
        assert_eq!(first.session(), &session("s1"));
        assert_eq!(first.place(), &RunRef::Main);
    }

    #[test]
    fn runs_order_by_session_first_and_then_by_place() {
        let agent_place = RunRef::from_ids(Some(agent("a")), None).expect("valid");
        let mut runs = vec![
            Run::new(session("s2"), RunRef::Main),
            Run::new(session("s1"), agent_place.clone()),
            Run::new(session("s1"), RunRef::Main),
        ];
        runs.sort();
        assert_eq!(
            runs,
            vec![
                Run::new(session("s1"), RunRef::Main),
                Run::new(session("s1"), agent_place),
                Run::new(session("s2"), RunRef::Main),
            ]
        );
    }

    #[test]
    fn no_agent_id_is_the_main_place() {
        assert_eq!(SeenPlace::from_agent(None), SeenPlace::Main);
    }

    #[test]
    fn an_agent_id_is_that_agents_place() {
        assert_eq!(
            SeenPlace::from_agent(Some(agent("a"))),
            SeenPlace::Agent(agent("a"))
        );
    }

    #[test]
    fn from_ids_and_from_agent_name_the_same_place_without_a_parent() {
        for id in [None, Some(agent("a"))] {
            let place = RunRef::from_ids(id.clone(), None).expect("no parent is valid");
            let run = Run::new(session("s1"), place);
            let seen = SeenRun::new(session("s1"), SeenPlace::from_agent(id));
            assert_eq!(seen.match_in([&run]), RunMatch::One(run.clone()));
        }
    }

    fn main_run(in_session: &str) -> Run {
        Run::new(session(in_session), RunRef::Main)
    }

    fn agent_run(in_session: &str, id: &str, parent: Option<&str>) -> Run {
        let place = RunRef::from_ids(Some(agent(id)), parent.map(agent)).expect("valid");
        Run::new(session(in_session), place)
    }

    fn seen_main(in_session: &str) -> SeenRun {
        SeenRun::new(session(in_session), SeenPlace::Main)
    }

    fn seen_agent(in_session: &str, id: &str) -> SeenRun {
        SeenRun::new(session(in_session), SeenPlace::Agent(agent(id)))
    }

    #[test]
    fn a_seen_run_reads_back_its_session_and_place() {
        let seen = seen_agent("s1", "a");
        assert_eq!(seen.session(), &session("s1"));
        assert_eq!(seen.place(), &SeenPlace::Agent(agent("a")));
    }

    #[test]
    fn no_runs_is_no_calls() {
        let none: [&Run; 0] = [];
        assert_eq!(seen_main("s1").match_in(none), RunMatch::NoCalls);
    }

    #[test]
    fn the_main_run_of_the_same_session_is_one() {
        let main = main_run("s1");
        assert_eq!(
            seen_main("s1").match_in([&main]),
            RunMatch::One(main.clone())
        );
    }

    #[test]
    fn the_main_run_of_another_session_is_no_calls() {
        let main = main_run("s2");
        assert_eq!(seen_main("s1").match_in([&main]), RunMatch::NoCalls);
    }

    #[test]
    fn the_main_place_does_not_match_an_agent_run() {
        let agent_only = agent_run("s1", "a", None);
        assert_eq!(seen_main("s1").match_in([&agent_only]), RunMatch::NoCalls);
    }

    #[test]
    fn an_agent_started_by_the_main_run_is_one() {
        let run = agent_run("s1", "a", None);
        assert_eq!(
            seen_agent("s1", "a").match_in([&run]),
            RunMatch::One(run.clone())
        );
    }

    #[test]
    fn an_agent_started_by_another_agent_is_one_whatever_its_parent() {
        let run = agent_run("s1", "a", Some("p"));
        assert_eq!(
            seen_agent("s1", "a").match_in([&run]),
            RunMatch::One(run.clone())
        );
    }

    #[test]
    fn one_agent_under_two_parents_is_several_in_run_order() {
        let under_main = agent_run("s1", "a", None);
        let under_agent = agent_run("s1", "a", Some("p"));
        let seen = seen_agent("s1", "a");
        let expected = RunMatch::Several {
            first: under_main.clone(),
            rest: NonEmpty::with_head(under_agent.clone(), vec![]),
        };
        assert_eq!(seen.match_in([&under_main, &under_agent]), expected);
        assert_eq!(seen.match_in([&under_agent, &under_main]), expected);
    }

    #[test]
    fn another_agent_and_the_main_run_do_not_match_an_agent() {
        let other = agent_run("s1", "b", None);
        let main = main_run("s1");
        assert_eq!(
            seen_agent("s1", "a").match_in([&other, &main]),
            RunMatch::NoCalls
        );
    }

    #[test]
    fn the_same_agent_in_another_session_only_is_no_calls() {
        let run = agent_run("s2", "a", None);
        assert_eq!(seen_agent("s1", "a").match_in([&run]), RunMatch::NoCalls);
    }

    #[test]
    fn the_same_run_given_twice_is_one() {
        let run = agent_run("s1", "a", None);
        assert_eq!(
            seen_agent("s1", "a").match_in([&run, &run]),
            RunMatch::One(run.clone())
        );
    }
}
