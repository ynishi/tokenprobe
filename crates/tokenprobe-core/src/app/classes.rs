//! Classes: read every observation and label of the ledger, and hand the calls
//! of the range, the agents' names their facts carry and the labels, with a set
//! of rules, to the one entrance of the domain that classifies each call
//! (REQ-22, REQ-23, REQ-25; ADR-27).
//!
//! ```text
//! store.all() + differing.received() ──> every observation
//!     ├─ Received::new(obs, kinds.kind_of) ─> Calls::from_evidence ─> calls of scope
//!     └─ traits.agent_name(fact) ──────────> the names, by request id
//! labels ──read_labels──> Labels
//!                 ClassAccount::of(calls, names, labels, rules, pricing)
//! ```
//!
//! Invariants:
//!
//! - Nothing is classified here: this function only gathers what the rules may
//!   read. The names come from every observation of a call, the kept ones and
//!   those set apart, so that a call whose observations do not agree on the
//!   agent has more than one name and is covered by no rule that names one.
//! - Nothing is written: a classification is never kept (REQ-23).
//!
//! # Errors
//!
//! [`ReadClassesError`] says which read failed: `Store` and `Calls` as for
//! [`crate::app::calls`], `Labels` ([`ReadLabelsError`]), and `Totals` when a sum
//! does not fit its type.

use crate::app::label::{ReadLabelsError, read_labels};
use crate::app::ports::{
    DifferingLog, FactStore, KindReader, LabelStore, Scope, StoreError, TraitReader,
};
use crate::domain::call::{Calls, CallsError, Received};
use crate::domain::classify::{AgentNames, ClassAccount, ClassRules};
use crate::domain::observation::Observation;
use crate::domain::price::Pricing;
use crate::domain::totals::TotalsError;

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

/// The calls of `scope` classified under `rules`, priced as `pricing` says.
pub fn classes(
    ports: &ClassPorts<'_>,
    scope: &Scope,
    rules: ClassRules,
    pricing: &Pricing<'_>,
) -> Result<ClassAccount, ReadClassesError> {
    let stored = ports.store.all()?;
    let set_apart = ports.differing.received()?;
    let names = names_of(ports.traits, stored.iter().chain(set_apart.iter()));
    let calls = Calls::from_evidence(
        stored
            .into_iter()
            .map(|observation| Received::new(observation, |fact| ports.kinds.kind_of(fact))),
        set_apart,
    )?;
    let calls = match scope {
        Scope::All => calls,
        Scope::Session(session) => calls.of_session(session),
    };
    let labels = read_labels(ports.labels)?;
    Ok(ClassAccount::of(&calls, &names, &labels, rules, pricing)?)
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
    use crate::app::ports::{AdapterId, Envelope, KindSource, ProviderVersion};
    use crate::domain::classify::{
        AgentName, Axis, Condition, ConditionParts, KindName, KindRule, KindSlot, RulesDigest,
        RulesId, RulesRef, RulesVersion,
    };
    use crate::domain::observation::fixtures::{FactSpec, agent, request};
    use crate::domain::observation::{Parent, RunRef};
    use crate::domain::price::TableDate;
    use crate::domain::time::Timestamp;

    fn rules() -> ClassRules {
        let explore = Condition::new(
            ConditionParts {
                agent: Some(AgentName::try_from("Explore").expect("valid")),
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

    #[test]
    fn the_name_a_fact_carries_reaches_the_rules_and_the_rest_is_unclassified() {
        let adapter = AdapterId::new("fake", "1").expect("valid");
        let envelope = Envelope::new(Timestamp::from_unix_nanos(1), adapter.clone());
        let store = FakeStore::default();
        let run = RunRef::Agent {
            id: agent("a1"),
            parent: Parent::Main,
        };
        store.insert(
            FactSpec::event("r1").run(run).observation(1),
            envelope.clone(),
        );
        store.insert(FactSpec::event("r2").observation(2), envelope);
        let differing = FakeDiffering::default();
        let kinds = FakeKinds::new(KindSource::new(
            adapter,
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let traits = FakeTraits::default().naming(
            request("r1"),
            AgentName::try_from("Explore").expect("valid"),
        );
        let labels = FakeLabelStore::default();
        let ports = ClassPorts {
            store: &store,
            differing: &differing,
            kinds: &kinds,
            traits: &traits,
            labels: &labels,
        };
        let account = classes(&ports, &Scope::All, rules(), &Pricing::NoTable).expect("read");
        assert_eq!(account.kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(account.kind_count(KindSlot::Unclassified), 1);
    }
}
