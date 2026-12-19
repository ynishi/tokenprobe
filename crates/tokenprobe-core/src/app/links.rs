//! Links: read every call and every sighting of the ledger and hand them to the
//! one entrance of the domain that works out what `links` reports (REQ-11,
//! REQ-12, REQ-13, REQ-27; ADR-57, ADR-77).
//!
//! ```text
//!           store, differing, kinds ──calls(.., &Scope::All)──> every call
//!                                                                  │
//!           sightings ────────────────read_sightings────────> every sighting
//!                                                                  │
//!           corrections ──────────────read_corrections──────> every correction,
//!                                                              one chain a commit
//!                                                                  │
//! scope ──> Scope::All          ──> None     ┐                     v
//!           Scope::Session(id)  ──> Some(id) ┴─> LinkAccount::of(calls, &sightings,
//!                                                  &corrections, policy, session, pricing)
//!                                                                  │
//!                         ReadError | ReadSightingsError | ReadCorrectionsError | TotalsError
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
//!   the calls this function reads. The same holds for the sightings and the
//!   corrections (ADR-79).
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
//! - `Corrections`: a correction cannot be read back, or the corrections of a
//!   commit are not one chain; see [`crate::app::correction::ReadCorrectionsError`].
//! - `Totals`: a sum of the calls does not fit its type; see
//!   [`crate::domain::totals`].

use crate::app::calls::{ReadError, calls};
use crate::app::correction::{ReadCorrectionsError, read_corrections};
use crate::app::hook::{ReadSightingsError, read_sightings};
use crate::app::ports::hook::SightingStore;
use crate::app::ports::{CorrectionStore, DifferingLog, FactStore, KindReader, Scope};
use crate::app::work::KnownCommits;
use crate::domain::link::links::EvidencePolicy;
use crate::domain::link_account::LinkAccount;
use crate::domain::price::Pricing;
use crate::domain::totals::TotalsError;
use crate::domain::uncounted::Damaged;

/// Why what `links` reports could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum ReadLinksError {
    /// The calls of the ledger could not be read.
    #[error(transparent)]
    Calls(#[from] ReadError),
    /// The commit sightings could not be read back.
    #[error(transparent)]
    Sightings(#[from] ReadSightingsError),
    /// The corrections could not be read back, or are not one chain for each
    /// commit.
    #[error(transparent)]
    Corrections(#[from] ReadCorrectionsError),
    /// The calls of the range could not be summed.
    #[error(transparent)]
    Totals(#[from] TotalsError),
}

/// What `links` reports, and the files of the ledger that could not be read
/// while it was worked out (ADR-85).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadLinks {
    account: LinkAccount,
    /// The commits the sightings and the corrections the links were read from
    /// name: what a read of the placements names a file by on a path that
    /// places commits (ADR-114).
    commits: KnownCommits,
    damaged: Damaged,
}

impl ReadLinks {
    /// The commits the links were read from name: those the sightings claim
    /// by their full hash and the corrections hold, read once with the links
    /// (ADR-114).
    pub fn known_commits(&self) -> &KnownCommits {
        &self.commits
    }

    /// The links of the range, and the calls of the range split by whether their
    /// run has a link.
    pub fn account(&self) -> &LinkAccount {
        &self.account
    }

    /// The files that could not be read, of the calls, the sightings and the
    /// corrections the account was made from. Each cost what it held, and which
    /// session that was cannot be told.
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// The account and the damaged files, apart.
    pub fn into_parts(self) -> (LinkAccount, Damaged) {
        (self.account, self.damaged)
    }
}

/// The links of `scope`: every call, every sighting and every correction of the
/// ledger read, the links worked out over all of them under `policy`, and the
/// range of the session kept when `scope` is one; the calls of the range split
/// by whether their run has a link, priced as `pricing` says.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a port or a value the one entrance of the domain takes; grouping them would only move the list"
)]
pub fn links(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    kinds: &dyn KindReader,
    sightings: &dyn SightingStore,
    corrections: &dyn CorrectionStore,
    scope: &Scope,
    policy: EvidencePolicy,
    pricing: &Pricing<'_>,
) -> Result<ReadLinks, ReadLinksError> {
    let (every_call, _, mut damaged) = calls(store, differing, kinds, &Scope::All)?.into_parts();
    let (every_sighting, damaged_sightings) = read_sightings(sightings)?;
    let (every_correction, damaged_corrections) = read_corrections(corrections)?;
    damaged.absorb(damaged_sightings);
    damaged.absorb(damaged_corrections);
    let session = match scope {
        Scope::All => None,
        Scope::Session(session) => Some(session),
    };
    let commits = KnownCommits::of(&every_sighting, &every_correction);
    let account = LinkAccount::of(
        every_call,
        &every_sighting,
        &every_correction,
        policy,
        session,
        pricing,
    )?;
    Ok(ReadLinks {
        account,
        commits,
        damaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakeSightingStore, FakeStore,
    };
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::{AdapterId, Envelope, KindSource, ProviderVersion};
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::ids::SessionId;
    use crate::domain::link::correction::{
        CorrectedOutcome, Correction, CorrectionKey, Decision, KeptCorrection, Says,
    };
    use crate::domain::link::links::Judgement;
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, seen, seen_agent, sighting_at, succeeded,
    };
    use crate::domain::link::links::{LinkedRun, UnlinkedReason};
    use crate::domain::link::share::SharePart;
    use crate::domain::link::sighting::SightingContent;
    use crate::domain::link_account::JudgedCommit;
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
            &FakeCorrectionStore::default(),
            scope,
            policy,
            &Pricing::NoTable,
        )
        .expect("read")
        .into_parts()
        .0
    }

    /// What the rule judged of the commit an entry of the account holds.
    fn rule_of<'a>(commit: &JudgedCommit<'a>) -> &'a Judgement {
        match commit.settled().decision() {
            Decision::Rule(judgement) => judgement,
            other => panic!("the rule was not the decision: {other:?}"),
        }
    }

    #[test]
    fn the_links_of_the_whole_ledger_are_read_from_every_call_and_every_sighting() {
        let store = store_of(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        let sightings = held(vec![record(3, &seen("s1"), "t1")]);
        let account = read(&store, &sightings, &Scope::All, EvidencePolicy::RecordsOnly);
        let commits: Vec<_> = account.commits().collect();
        assert_eq!(commits.len(), 1);
        assert!(matches!(
            rule_of(&commits[0]),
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
            rule_of(&commits[0]),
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
        let Judgement::Unlinked(UnlinkedReason::RunAmbiguous { rest, .. }) = rule_of(&commits[0])
        else {
            panic!("not ambiguous: {:?}", rule_of(&commits[0]));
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
            &FakeCorrectionStore::default(),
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
            &FakeCorrectionStore::default(),
            &Scope::All,
            EvidencePolicy::RecordsOnly,
            &Pricing::NoTable,
        );
        assert!(matches!(result, Err(ReadLinksError::Sightings(_))));
    }

    #[test]
    fn corrections_are_read_with_the_calls_and_the_sightings_and_decide_after_the_rule() {
        let store = store_of(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        let sightings = held(vec![record(3, &seen("s1"), "t1")]);
        // A correction that says run s1 did not make commit 3.
        let removal = KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            Correction::new(
                commit(3),
                None,
                seen("s1"),
                Says::NotMade,
                Timestamp::from_unix_nanos(5),
            ),
        );
        let account = links(
            &store,
            &FakeDiffering::default(),
            &fake_kinds(),
            &sightings,
            &FakeCorrectionStore::holding(vec![removal.clone()]),
            &Scope::All,
            EvidencePolicy::RecordsOnly,
            &Pricing::NoTable,
        )
        .expect("read")
        .into_parts()
        .0;
        let commits: Vec<_> = account.commits().collect();
        assert_eq!(commits.len(), 1);
        assert_eq!(
            commits[0].settled().corrections(),
            std::slice::from_ref(&removal)
        );
        assert!(matches!(
            commits[0].settled().decision(),
            Decision::Corrected {
                outcome: CorrectedOutcome::Removed { .. },
                ..
            }
        ));
        assert_eq!(account.share().count(SharePart::Unlinked), 1);
        assert_eq!(account.share().by_correction(SharePart::Unlinked), 1);
    }

    #[test]
    fn the_files_that_could_not_be_read_are_told_beside_the_account() {
        let store = FakeStore::with_damaged(&["facts/v1/event/ab/ab.json"]);
        let sightings = FakeSightingStore::with_damaged(&["sightings/v1/first/cd/cd.json"]);
        let differing = FakeDiffering::with_damaged(&["differing/v1/event/ef/ef.json"]);
        let read = links(
            &store,
            &differing,
            &fake_kinds(),
            &sightings,
            &FakeCorrectionStore::default(),
            &Scope::All,
            EvidencePolicy::RecordsOnly,
            &Pricing::NoTable,
        )
        .expect("read");
        assert_eq!(read.damaged().count(), 3);
        assert_eq!(read.account().runs().all().totals().calls(), 0);
    }

    #[test]
    fn corrections_that_cannot_be_read_are_an_error_of_the_corrections() {
        let store = store_of(&[("s1", RunRef::Main)]);
        let orphan = KeptCorrection::new(
            CorrectionKey::from_sha256(&[2; 32]),
            Correction::new(
                commit(3),
                Some(CorrectionKey::from_sha256(&[1; 32])),
                seen("s1"),
                Says::Made,
                Timestamp::from_unix_nanos(5),
            ),
        );
        for corrections in [
            FakeCorrectionStore::failing(),
            FakeCorrectionStore::holding(vec![orphan]),
        ] {
            let result = links(
                &store,
                &FakeDiffering::default(),
                &fake_kinds(),
                &held(vec![]),
                &corrections,
                &Scope::All,
                EvidencePolicy::RecordsOnly,
                &Pricing::NoTable,
            );
            assert!(matches!(result, Err(ReadLinksError::Corrections(_))));
        }
    }
}
