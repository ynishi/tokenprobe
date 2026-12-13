//! Outcomes: read every call, sighting and correction of the ledger, and hand
//! them, with a definition and the readers of evidence, to the one entrance of
//! the domain that judges each linked commit and splits the calls by the state
//! of their run (REQ-13, REQ-17, REQ-18, REQ-20, REQ-27, REQ-32; ADR-81).
//!
//! ```text
//! store, differing, kinds ──calls(.., &Scope::All)──> every call
//! sightings ────────────────read_sightings────────> every sighting
//! corrections ──────────────read_corrections──────> every correction
//! clock ────────────────────now────────────────────> the time of judgement
//!                                                         │
//! OutcomeAccount::of(calls, sightings, corrections, definition, session,
//!                    pricing, judged_at,
//!                    presence = repository.presence,
//!                    ask      = Reachable | Reverted  -> repository
//!                               PullRequest           -> pull_requests, or Off)
//! ```
//!
//! Invariants:
//!
//! - The calls, sightings and corrections are always the whole ledger's, as the
//!   links ask (ADR-77); the range of a session is chosen by the domain.
//! - Nothing is judged here: this function only says which reader answers which
//!   kind of evidence. A pull request is never asked about when no reader of
//!   pull requests is given; its rows answer [`Answer::Off`] (REQ-35).
//! - Nothing is written: a judgement is never kept (REQ-17).
//!
//! # Errors
//!
//! [`ReadOutcomesError`] says which read failed: `Calls`, `Sightings` and
//! `Corrections` as for `links` ([`crate::app::links`]), `Totals` when a sum
//! does not fit its type, and `Clock` when the time of judgement cannot be read.

use crate::app::calls::{ReadError, calls};
use crate::app::correction::{ReadCorrectionsError, read_corrections};
use crate::app::hook::{ReadSightingsError, read_sightings};
use crate::app::ports::hook::SightingStore;
use crate::app::ports::outcome::{PullRequestEvidence, RepositoryEvidence};
use crate::app::ports::{
    Clock, ClockError, CorrectionStore, DifferingLog, FactStore, KindReader, Scope,
};
use crate::domain::outcome::{Answer, Condition, Definition, OutcomeAccount};
use crate::domain::price::Pricing;
use crate::domain::totals::TotalsError;

/// Why what `outcomes` reports could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum ReadOutcomesError {
    /// The calls of the ledger could not be read.
    #[error(transparent)]
    Calls(#[from] ReadError),
    /// The commit sightings could not be read back.
    #[error(transparent)]
    Sightings(#[from] ReadSightingsError),
    /// The corrections could not be read back.
    #[error(transparent)]
    Corrections(#[from] ReadCorrectionsError),
    /// The calls of the range could not be summed.
    #[error(transparent)]
    Totals(#[from] TotalsError),
    /// The time of judgement could not be read.
    #[error("the time of the judgement cannot be read: {0}")]
    Clock(#[from] ClockError),
}

/// The ports `outcomes` reads.
pub struct OutcomePorts<'a> {
    /// The observations.
    pub store: &'a dyn FactStore,
    /// The observations that differed from those kept.
    pub differing: &'a dyn DifferingLog,
    /// The kinds of the calls' events.
    pub kinds: &'a dyn KindReader,
    /// The commit sightings.
    pub sightings: &'a dyn SightingStore,
    /// The corrections.
    pub corrections: &'a dyn CorrectionStore,
    /// The time of judgement.
    pub clock: &'a dyn Clock,
    /// The local repository the evidence is read from.
    pub repository: &'a dyn RepositoryEvidence,
    /// The hosting service, when the user turned it on.
    pub pull_requests: Option<&'a dyn PullRequestEvidence>,
}

/// The outcomes of `scope` under `definition`, priced as `pricing` says.
pub fn outcomes(
    ports: &OutcomePorts<'_>,
    scope: &Scope,
    definition: &Definition,
    pricing: &Pricing<'_>,
) -> Result<OutcomeAccount, ReadOutcomesError> {
    let every_call = calls(ports.store, ports.differing, ports.kinds, &Scope::All)?.into_calls();
    let every_sighting = read_sightings(ports.sightings)?;
    let every_correction = read_corrections(ports.corrections)?;
    let judged_at = ports.clock.now()?;
    let session = match scope {
        Scope::All => None,
        Scope::Session(session) => Some(session),
    };
    let repository = ports.repository;
    let pull_requests = ports.pull_requests;
    Ok(OutcomeAccount::of(
        every_call,
        &every_sighting,
        &every_correction,
        definition,
        session,
        pricing,
        judged_at,
        |commit| repository.presence(commit),
        |commit, condition| match condition {
            Condition::Reachable(target) => repository.reachable(commit, target),
            Condition::Reverted(reference) => repository.reverted(commit, reference),
            Condition::PullRequest(state) => match pull_requests {
                Some(reader) => reader.pull_request(commit, *state),
                None => Answer::Off,
            },
        },
    )?)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakeSightingStore, FakeStore, FixedClock,
    };
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::{AdapterId, Envelope, KindSource, ProviderVersion};
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::made;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{adding, identified, seen, sighting_at, succeeded};
    use crate::domain::observation::RunRef;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::outcome::{
        Basis, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion, OutcomeState,
        Presence, PullRequestState, RefName, RefTarget, Rule,
    };
    use crate::domain::price::TableDate;
    use crate::domain::time::Timestamp;

    struct Repo;

    impl RepositoryEvidence for Repo {
        fn presence(&self, _: &CommitHash) -> Presence {
            Presence::Present
        }
        fn reachable(&self, _: &CommitHash, _: &RefTarget) -> Answer {
            Answer::DoesNotHold
        }
        fn reverted(&self, _: &CommitHash, _: &RefName) -> Answer {
            Answer::DoesNotHold
        }
    }

    struct Hosting(Cell<u32>);

    impl PullRequestEvidence for Hosting {
        fn pull_request(&self, _: &CommitHash, state: PullRequestState) -> Answer {
            self.0.set(self.0.get() + 1);
            if state == PullRequestState::Merged {
                Answer::Holds(Strength::Record)
            } else {
                Answer::DoesNotHold
            }
        }
    }

    fn definition() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("t").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[1; 32]),
            ),
            EvidencePolicy::RecordsOnly,
            vec![
                Rule::new(
                    Condition::Reachable(RefTarget::Exact(
                        RefName::try_from("refs/heads/main").expect("valid"),
                    )),
                    OutcomeState::Yield,
                ),
                Rule::new(
                    Condition::PullRequest(PullRequestState::Merged),
                    OutcomeState::Yield,
                ),
            ],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn store() -> FakeStore {
        let store = FakeStore::default();
        let spec = FactSpec::event("r1").session("s1").run(RunRef::Main);
        store.insert(
            spec.observation(1),
            Envelope::new(
                Timestamp::from_unix_nanos(1),
                AdapterId::new("test-adapter", "1").expect("valid"),
            ),
        );
        store
    }

    fn sightings() -> FakeSightingStore {
        let content = identified(&seen("s1"), "t1", succeeded(&[3]), adding(vec![made(Some(2), 3)]));
        FakeSightingStore::holding(vec![SightingRecord::new(sighting_at(1, content), vec![])])
    }

    fn read(pull_requests: Option<&dyn PullRequestEvidence>) -> OutcomeAccount {
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let (store, sightings) = (store(), sightings());
        let ports = OutcomePorts {
            store: &store,
            differing: &FakeDiffering::default(),
            kinds: &kinds,
            sightings: &sightings,
            corrections: &FakeCorrectionStore::default(),
            clock: &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            repository: &Repo,
            pull_requests,
        };
        outcomes(&ports, &Scope::All, &definition(), &Pricing::NoTable).expect("read")
    }

    #[test]
    fn a_pull_request_row_is_off_and_nothing_is_asked_when_no_reader_is_given() {
        let account = read(None);
        assert_eq!(account.units().len(), 1);
        let verdict = account.units()[0].verdict();
        assert_eq!(verdict.state(), OutcomeState::Unknown);
        assert_eq!(verdict.basis(), &Basis::Off { row: 1 });
        assert_eq!(account.judged_at(), Timestamp::from_unix_nanos(42));
    }

    #[test]
    fn a_pull_request_row_asks_the_hosting_reader_when_it_is_given() {
        let hosting = Hosting(Cell::new(0));
        let account = read(Some(&hosting));
        assert_eq!(account.count(OutcomeState::Yield), 1);
        assert_eq!(hosting.0.get(), 1);
    }
}
