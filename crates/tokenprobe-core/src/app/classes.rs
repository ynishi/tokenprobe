//! Classes: read every observation and label of the ledger, and hand the calls
//! of the range, the agents' names their facts carry and the labels, with a set
//! of rules, to the one entrance of the domain that classifies each call
//! (REQ-22, REQ-23, REQ-25, REQ-27; ADR-27).
//!
//! ```text
//! store.all() + differing.received() ──> every observation, read once
//!     ├─ traits.agent_name(fact) ─────> the names, by request id
//!     │                                 (stored and set apart alike)
//!     └─ calls_of(stored, set_apart, kinds, scope) ─> ReadCalls
//!                                       (the one path of crate::app::calls)
//! labels ──read_labels──> Labels
//!                 ClassAccount::of(calls, names, labels, rules, pricing)
//!                 ReadClasses { account, calls, kind_sources }
//! ```
//!
//! Invariants:
//!
//! - Nothing is classified here: this function only gathers what the rules may
//!   read. The names come from every observation of a call, the kept ones and
//!   those set apart, so that a call whose observations do not agree on the
//!   agent has more than one name and is covered by no rule that names one.
//! - The calls are built the one way [`crate::app::calls`] builds them, from the
//!   same observations the names were read from: the ledger is read once.
//! - What the kinds of the calls were read with is told beside the account
//!   ([`ReadClasses::kind_sources`], REQ-27), as [`crate::app::calls::ReadCalls`]
//!   tells it beside the calls.
//! - Nothing is written: a classification is never kept (REQ-23).
//!
//! # Errors
//!
//! [`ReadClassesError`] says which read failed: `Store` and `Calls` as for
//! [`crate::app::calls`], `Labels` ([`ReadLabelsError`]), and `Totals` when a sum
//! does not fit its type.

use crate::app::calls::calls_of;
use crate::app::label::{ReadLabelsError, read_labels};
use crate::app::ports::{
    DifferingLog, FactStore, KindReader, KindSource, LabelStore, Scope, StoreError, TraitReader,
};
use crate::domain::call::{Calls, CallsError};
use crate::domain::classify::{AgentNames, ClassAccount, ClassRules};
use crate::domain::observation::Observation;
use crate::domain::price::Pricing;
use crate::domain::totals::TotalsError;
use crate::domain::uncounted::Damaged;

/// Why the classes could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum ReadClassesError {
    /// A stored observation cannot be read back.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The observations read cannot be put together into calls.
    #[error(transparent)]
    Calls(#[from] CallsError),
    /// The labels cannot be read.
    #[error(transparent)]
    Labels(#[from] ReadLabelsError),
    /// The calls of the range could not be summed.
    #[error(transparent)]
    Totals(#[from] TotalsError),
}

/// The ports `classes` reads.
pub struct ClassPorts<'a> {
    /// The observations.
    pub store: &'a dyn FactStore,
    /// The observations that differed from those kept.
    pub differing: &'a dyn DifferingLog,
    /// The kinds of the calls' events.
    pub kinds: &'a dyn KindReader,
    /// The agents' names the facts carry.
    pub traits: &'a dyn TraitReader,
    /// The session labels.
    pub labels: &'a dyn LabelStore,
}

/// The calls of a range classified, with the calls the account was made from
/// and what their kinds were read with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadClasses {
    account: ClassAccount,
    calls: Calls,
    kind_sources: Vec<KindSource>,
    damaged: Damaged,
}

impl ReadClasses {
    /// The calls of the range classified under the rules.
    pub fn account(&self) -> &ClassAccount {
        &self.account
    }

    /// The calls of the range the account was made from.
    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// What the kinds of the calls were read with: one for each list that was
    /// used (REQ-27).
    pub fn kind_sources(&self) -> &[KindSource] {
        &self.kind_sources
    }

    /// The files of the ledger that could not be read, of the observations and
    /// the labels, whatever the range. Each cost what it held, and which session
    /// that was cannot be told (ADR-85).
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }
}

/// Every observation of the ledger, read once, with the agents' names their
/// facts carry and the files that could not be read.
pub(crate) struct Observed {
    pub(crate) stored: Vec<Observation>,
    pub(crate) set_apart: Vec<Observation>,
    pub(crate) names: AgentNames,
    pub(crate) damaged: Damaged,
}

/// Reads every observation, stored and set apart, once, and the names their
/// facts carry.
pub(crate) fn observed(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    traits: &dyn TraitReader,
) -> Result<Observed, StoreError> {
    let (stored, mut damaged) = store.all()?.into_parts();
    let (set_apart, damaged_apart) = differing.received()?.into_parts();
    damaged.absorb(damaged_apart);
    let names = names_of(traits, stored.iter().chain(set_apart.iter()));
    Ok(Observed {
        stored,
        set_apart,
        names,
        damaged,
    })
}

/// The calls of `scope` classified under `rules`, priced as `pricing` says,
/// with the calls and what their kinds were read with.
pub fn classes(
    ports: &ClassPorts<'_>,
    scope: &Scope,
    rules: ClassRules,
    pricing: &Pricing<'_>,
) -> Result<ReadClasses, ReadClassesError> {
    let Observed {
        stored,
        set_apart,
        names,
        damaged,
    } = observed(ports.store, ports.differing, ports.traits)?;
    let (calls, kind_sources, mut damaged) =
        calls_of(stored, set_apart, damaged, ports.kinds, scope)?.into_parts();
    let (labels, damaged_labels) = read_labels(ports.labels)?;
    damaged.absorb(damaged_labels);
    let account = ClassAccount::of(&calls, &names, &labels, rules, pricing)?;
    Ok(ReadClasses {
        account,
        calls,
        kind_sources,
        damaged,
    })
}

/// The names each observation's fact carries, gathered by request id.
fn names_of<'a>(
    traits: &dyn TraitReader,
    observations: impl Iterator<Item = &'a Observation>,
) -> AgentNames {
    let mut names = AgentNames::new();
    for observation in observations {
        let fact = observation.fact();
        if let Some(name) = traits.agent_name(fact) {
            names
                .entry(fact.key().request_id().clone())
                .or_default()
                .insert(name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeDiffering, FakeKinds, FakeLabelStore, FakeStore, FakeTraits};
    use crate::app::ports::{AdapterId, Envelope, ProviderVersion};
    use crate::domain::classify::{
        AgentName, Axis, Condition, ConditionParts, KindName, KindRule, KindSlot, RulesDigest,
        RulesId, RulesRef, RulesVersion,
    };
    use crate::domain::nonempty::NonEmpty;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{FactField, Parent, RunRef};
    use crate::domain::price::TableDate;
    use crate::domain::time::Timestamp;

    fn rules() -> ClassRules {
        let explore = Condition::new(
            ConditionParts {
                agent: Some(explore()),
                ..ConditionParts::default()
            },
            Axis::Kind,
            0,
        )
        .expect("a condition");
        ClassRules::new(
            RulesRef::new(
                RulesId::try_from("t").expect("valid"),
                RulesVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                RulesDigest::from_sha256(&[0; 32]),
            ),
            vec![KindName::try_from("research").expect("valid")],
            vec![KindRule::new(
                explore,
                KindName::try_from("research").expect("valid"),
            )],
            vec![],
        )
        .expect("rules")
    }

    fn explore() -> AgentName {
        AgentName::try_from("Explore").expect("valid")
    }

    fn adapter() -> AdapterId {
        AdapterId::new("fake", "1").expect("valid")
    }

    fn envelope() -> Envelope {
        Envelope::new(Timestamp::from_unix_nanos(1), adapter())
    }

    fn kinds() -> FakeKinds {
        FakeKinds::new(KindSource::new(
            adapter(),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ))
    }

    fn agent_run() -> RunRef {
        RunRef::Agent {
            id: agent("a1"),
            parent: Parent::Main,
        }
    }

    /// The classes of the whole ledger of `store` and `differing`, with the
    /// names `traits` reads and no label.
    fn classes_of(
        store: &FakeStore,
        differing: &FakeDiffering,
        traits: &FakeTraits,
    ) -> ReadClasses {
        let kinds = kinds();
        let labels = FakeLabelStore::default();
        let ports = ClassPorts {
            store,
            differing,
            kinds: &kinds,
            traits,
            labels: &labels,
        };
        classes(&ports, &Scope::All, rules(), &Pricing::NoTable).expect("read")
    }

    #[test]
    fn the_name_a_fact_carries_reaches_the_rules_and_the_rest_is_unclassified() {
        let store = FakeStore::default();
        let named = FactSpec::event("r1").run(agent_run());
        store.insert(named.observation(1), envelope());
        store.insert(FactSpec::event("r2").observation(2), envelope());
        let traits = FakeTraits::default().naming(named.build(), explore());
        let read = classes_of(&store, &FakeDiffering::default(), &traits);
        assert_eq!(read.account().kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(read.account().kind_count(KindSlot::Unclassified), 1);
        assert_eq!(read.calls().len(), 2);
        let source = kinds().source().clone();
        assert_eq!(read.kind_sources(), std::slice::from_ref(&source));
    }

    #[test]
    fn a_name_only_an_observation_set_apart_carries_is_read() {
        // The stored event carries no name; the event received later under the
        // same key, set apart because its tokens differ, carries one.
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let stored = FactSpec::event("r1").run(agent_run());
        store.insert(stored.observation(1), envelope());
        let later = stored.clone().tokens(99, 5, 3, 2);
        differing
            .record(
                &later.observation(2),
                &envelope(),
                *stored.observation(1).id(),
                &NonEmpty::new(vec![FactField::Tokens]).expect("one field"),
            )
            .expect("recorded");
        let traits = FakeTraits::default().naming(later.build(), explore());
        let read = classes_of(&store, &differing, &traits);
        assert_eq!(read.calls().len(), 1);
        assert_eq!(read.account().kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(read.account().kind_count(KindSlot::Unclassified), 0);
    }

    #[test]
    fn a_call_whose_observations_carry_two_names_is_covered_by_no_rule_that_names_one() {
        // The event and the record of one request name different agents: the
        // call holds both names, so the rule naming `Explore` does not hold and
        // the call falls through to unclassified.
        let store = FakeStore::default();
        let event = FactSpec::event("r1").run(agent_run());
        let record = FactSpec::transcript("m1", "r1").run(agent_run());
        store.insert(event.observation(1), envelope());
        store.insert(record.observation(2), envelope());
        let traits = FakeTraits::default()
            .naming(event.build(), explore())
            .naming(record.build(), AgentName::try_from("Plan").expect("valid"));
        let read = classes_of(&store, &FakeDiffering::default(), &traits);
        assert_eq!(read.calls().len(), 1);
        assert_eq!(read.account().kind_count(KindSlot::Kind(0)), 0);
        assert_eq!(read.account().kind_count(KindSlot::Unclassified), 1);
    }
}
