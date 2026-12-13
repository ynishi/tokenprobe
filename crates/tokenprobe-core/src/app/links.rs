//! Links: read every call and every sighting of the ledger and hand them to the
//! one entrance of the domain that works out what `links` reports (REQ-11,
//! REQ-12, REQ-13, REQ-27; ADR-57, ADR-77).
//!
//! ```text
//!           store, differing, kinds ──calls(.., &Scope::All)──> every call
//!                                                                  │
//!           sightings ────────────────read_sightings────────> every sighting
//!                                                                  │
//! scope ──> Scope::All          ──> None     ┐                     v
//!           Scope::Session(id)  ──> Some(id) ┴─> LinkAccount::of(calls, &sightings,
//!                                                               policy, session, pricing)
//!                                                                  │
//!                                       ReadError | ReadSightingsError | TotalsError
//!                                                                  v
//!                                                             LinkAccount
//! ```
//!
//! Invariants:
//!
//! - The calls are always those of the whole ledger, whatever the scope: the
//!   links are judged by what other runs claim and what other calls' spans hold
//!   (ADR-61), so a range of one session is chosen by
//!   [`LinkAccount::of`] after the links are worked out (ADR-77), and not by
//!   the calls this function reads.
//! - Nothing is judged, chosen or counted here: that is the domain's, through
//!   one call of [`LinkAccount::of`]. Nothing is written.
//!
//! # Errors
//!
//! [`ReadLinksError`] says which read failed.
//!
//! - `Calls`: the ledger's observations cannot be read, or cannot be put
//!   together into calls; see [`crate::app::calls`].
//! - `Sightings`: the commit sightings cannot be read back, or are not a
//!   consistent set; see [`crate::app::hook::ReadSightingsError`].
//! - `Totals`: a sum of the calls does not fit its type; see
//!   [`crate::domain::totals`].

use crate::app::calls::{ReadError, calls};
use crate::app::hook::{ReadSightingsError, read_sightings};
use crate::app::ports::hook::SightingStore;
use crate::app::ports::{DifferingLog, FactStore, KindReader, Scope};
use crate::domain::link::links::EvidencePolicy;
use crate::domain::link_account::LinkAccount;
use crate::domain::price::Pricing;
use crate::domain::totals::TotalsError;

/// Why what `links` reports could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum ReadLinksError {
    /// The calls of the ledger could not be read.
    #[error(transparent)]
    Calls(#[from] ReadError),
    /// The commit sightings could not be read back.
    #[error(transparent)]
    Sightings(#[from] ReadSightingsError),
    /// The calls of the range could not be summed.
    #[error(transparent)]
    Totals(#[from] TotalsError),
}

/// The links of `scope`: every call and every sighting of the ledger read, the
/// links worked out over all of them under `policy`, and the range of the
/// session kept when `scope` is one; the calls of the range split by whether
/// their run has a link, priced as `pricing` says.
pub fn links(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    kinds: &dyn KindReader,
    sightings: &dyn SightingStore,
    scope: &Scope,
    policy: EvidencePolicy,
    pricing: &Pricing<'_>,
) -> Result<LinkAccount, ReadLinksError> {
    let every_call = calls(store, differing, kinds, &Scope::All)?.into_calls();
    let every_sighting = read_sightings(sightings)?;
    let session = match scope {
        Scope::All => None,
        Scope::Session(session) => Some(session),
    };
    Ok(LinkAccount::of(
        every_call,
        &every_sighting,
        policy,
        session,
        pricing,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeDiffering, FakeKinds, FakeSightingStore, FakeStore};
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::{AdapterId, Envelope, KindSource, ProviderVersion};
    use crate::domain::commit::fixtures::made;
    use crate::domain::ids::SessionId;
    use crate::domain::link::links::Judgement;
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, seen, seen_agent, sighting_at, succeeded,
    };
    use crate::domain::link::links::{LinkedRun, UnlinkedReason};
    use crate::domain::link::sighting::SightingContent;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::observation::{RunRef, SeenRun};
    use crate::domain::time::Timestamp;

    fn envelope() -> Envelope {
        Envelope::new(
            Timestamp::from_unix_nanos(1),
            AdapterId::new("test-adapter", "1").expect("valid"),
        )
    }

    fn fake_kinds() -> FakeKinds {
        FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ))
    }

    /// A store with one call in each of the runs `(session, run)`.
    fn store_of(runs: &[(&str, RunRef)]) -> FakeStore {
        let store = FakeStore::default();
        for (n, (session, run)) in (1u128..).zip(runs) {
            let spec = FactSpec::event(&format!("r{n}"))
                .session(session)
                .run(run.clone());
            store.insert(spec.observation(n), envelope());
        }
        store
    }

    fn held(contents: Vec<SightingContent>) -> FakeSightingStore {
        FakeSightingStore::holding(
            contents
                .into_iter()
                .zip(1_i64..)
                .map(|(content, nanos)| SightingRecord::new(sighting_at(nanos, content), vec![]))
                .collect(),
        )
    }

    /// A call that names commit `byte` and adds it to a journal.
    fn record(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(
            run,
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    fn read(
        store: &FakeStore,
        sightings: &FakeSightingStore,
        scope: &Scope,
        policy: EvidencePolicy,
    ) -> LinkAccount {
        links(
            store,
            &FakeDiffering::default(),
            &fake_kinds(),
            sightings,
            scope,
            policy,
            &Pricing::NoTable,
        )
        .expect("read")
    }

    #[test]
    fn the_links_of_the_whole_ledger_are_read_from_every_call_and_every_sighting() {
        let store = store_of(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        let sightings = held(vec![record(3, &seen("s1"), "t1")]);
        let account = read(&store, &sightings, &Scope::All, EvidencePolicy::RecordsOnly);
        let commits: Vec<_> = account.commits().collect();
        assert_eq!(commits.len(), 1);
        assert!(matches!(
            commits[0].judgement(),
            Judgement::Linked(link) if matches!(link.run(), LinkedRun::Ledger(_))
        ));
        assert_eq!(account.runs().all().totals().calls(), 2);
    }

    #[test]
    fn the_range_of_a_session_is_judged_with_the_calls_and_sightings_of_the_others() {
        let store = store_of(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        // Both runs name commit 3: in the range of s1 it is still claimed by two
        // runs, because the sightings of s2 were read too.
        let sightings = held(vec![
            record(3, &seen("s1"), "t1"),
            record(3, &seen("s2"), "t2"),
        ]);
        let session = SessionId::try_from("s1").expect("valid");
        let account = read(
            &store,
            &sightings,
            &Scope::Session(session),
            EvidencePolicy::RecordsOnly,
        );
        let commits: Vec<_> = account.commits().collect();
        assert_eq!(commits.len(), 1);
        assert!(matches!(
            commits[0].judgement(),
            Judgement::Unlinked(UnlinkedReason::SpansOverlap { .. })
        ));
        assert_eq!(account.runs().all().totals().calls(), 1);
    }

    #[test]
    fn a_link_to_a_run_the_agent_id_of_which_matches_two_runs_is_ambiguous() {
        // One agent id under two parents: two runs of the ledger that a hook's
        // run, which names no parent, cannot tell apart (ADR-65).
        let store = store_of(&[
            ("s1", agent_run("a1", None)),
            ("s1", agent_run("a1", Some("p"))),
        ]);
        let sightings = held(vec![record(3, &seen_agent("s1", "a1"), "t1")]);
        let account = read(&store, &sightings, &Scope::All, EvidencePolicy::RecordsOnly);
        let commits: Vec<_> = account.commits().collect();
        assert_eq!(commits.len(), 1);
        let Judgement::Unlinked(UnlinkedReason::RunAmbiguous { rest, .. }) = commits[0].judgement()
        else {
            panic!("not ambiguous: {:?}", commits[0].judgement());
        };
        assert_eq!(rest.as_slice().len(), 1);
    }

    #[test]
    fn a_ledger_that_cannot_be_read_is_an_error_of_the_calls() {
        let sightings = held(vec![]);
        let result = links(
            &FakeStore::failing_on_all(),
            &FakeDiffering::default(),
            &fake_kinds(),
            &sightings,
            &Scope::All,
            EvidencePolicy::RecordsOnly,
            &Pricing::NoTable,
        );
        assert!(matches!(result, Err(ReadLinksError::Calls(_))));
    }

    #[test]
    fn sightings_that_are_not_a_consistent_set_are_an_error_of_the_sightings() {
        let store = store_of(&[("s1", RunRef::Main)]);
        let content = record(3, &seen("s1"), "t1");
        let twice = FakeSightingStore::holding(vec![
            SightingRecord::new(sighting_at(1, content.clone()), vec![]),
            SightingRecord::new(sighting_at(2, content), vec![]),
        ]);
        let result = links(
            &store,
            &FakeDiffering::default(),
            &fake_kinds(),
            &twice,
            &Scope::All,
            EvidencePolicy::RecordsOnly,
            &Pricing::NoTable,
        );
        assert!(matches!(result, Err(ReadLinksError::Sightings(_))));
    }
}
