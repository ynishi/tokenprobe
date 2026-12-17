//! Correct: record that a run made a commit, or did not, as a fact that follows
//! the last correction of the commit (REQ-14; ADR-38, ADR-78, ADR-79).
//!
//! ```text
//!   calls(.., &Scope::All) ─────────> every call
//!   read_sightings ─────────────────> every sighting
//!   read_corrections ───────────────> Corrections::new(store.corrections()), and the
//!                                     files that could not be read
//!   clock.now() once ───────────────> made_at
//!                 AdmittedCorrection::of(proposal, made_at, calls, sightings, corrections)
//!                   Err(refused) ───> CorrectError::Refused          nothing is written
//!                   Ok(admitted)
//!                     put_correction  Created ─────────────────> read back ─> KeepOutcome::of(Kept::New, kept)
//!                                     Exists(kept) ─ admitted.against(&kept)
//!                                        Ok ──> KeepOutcome::of(Kept::Already, kept)
//!                                        Err ─> CorrectError::Refused(RecordedAtOnce)
//!                     (the branch on the put is `app::kept::keep_once`)
//! ```
//!
//! Invariants:
//!
//! - Every judgement is the domain's: whether the ledger accepts the correction
//!   and which correction it follows is `AdmittedCorrection::of`, whether the
//!   corrections make one chain is `Corrections::new`, and whether the one found
//!   under the same name is the same is `AdmittedCorrection::against`. The store
//!   never compares (ADR-38).
//! - The clock is read once, after everything is read, and what it says is data
//!   of the correction only (ADR-71).
//! - Nothing is written for a correction that is refused. A correction written
//!   stays: it is never rewritten or removed.
//!
//! # Errors
//!
//! [`CorrectError`] says which step failed.
//!
//! - `Calls`, `Sightings`: the ledger's calls or commit sightings cannot be read;
//!   see [`crate::app::calls`] and [`crate::app::hook::ReadSightingsError`].
//! - `Corrections`: the store failed, or the corrections of a commit are not
//!   one chain; see [`ReadCorrectionsError`]. No correction is made until it is
//!   mended, as no `links` is. A correction file that cannot be read is not
//!   this: it and the corrections that follow it are damaged files, and the
//!   read goes on.
//! - `Store`, `Clock`: a store or the clock failed; see [`crate::app::ports`].
//! - `Refused`: the ledger does not accept the correction; the message says why
//!   and what to do. Nothing was written.
//! - `KeptUnread`, `Lost`: the correction was written, and then the corrections
//!   could not be read again (`KeptUnread`: a file cannot be read, or they are
//!   not one chain) or the correction is not among them (`Lost`: something
//!   outside the ledger removed it). [`CorrectError::was_written`] says so: it is
//!   the one thing a caller cannot tell from the others, and it matters, since
//!   running the same command again adds the same correction to the chain once
//!   more. Look at what `links` says first.

use std::collections::BTreeSet;

use crate::app::calls::{ReadError, calls};
use crate::app::hook::{ReadSightingsError, read_sightings};
use crate::app::kept::{KeepOutcome, keep_once};
use crate::app::ports::hook::SightingStore;
use crate::app::ports::{
    AdapterId, Clock, ClockError, CorrectionStore, DifferingLog, FactStore, KindReader, Scope,
    StoreError,
};
use crate::domain::link::correction::{
    AdmittedCorrection, BrokenChain, CorrectionRefused, Corrections, KeptCorrection, Proposal,
};
use crate::domain::uncounted::{Damaged, DamagedFile, cut_after_unread};

/// The ports a correction is made through, and the adapter it is kept as.
pub struct CorrectPorts<'a> {
    /// The ledger's observations.
    pub store: &'a dyn FactStore,
    /// The observations set apart.
    pub differing: &'a dyn DifferingLog,
    /// What reads the kind of a call.
    pub kinds: &'a dyn KindReader,
    /// The commit sightings.
    pub sightings: &'a dyn SightingStore,
    /// The corrections.
    pub corrections: &'a dyn CorrectionStore,
    /// The time a correction is made at.
    pub clock: &'a dyn Clock,
    /// The adapter the correction is kept as.
    pub adapter: &'a AdapterId,
}

/// Why the corrections could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadCorrectionsError {
    /// The store failed: a correction file cannot be read back, or is not under
    /// the name of what it holds, or an entry is not one the layout allows.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The corrections of a commit are not one chain. The message names the
    /// corrections to move out of the ledger.
    #[error(transparent)]
    Broken(#[from] BrokenChain),
}

/// Why a correction could not be recorded.
#[derive(Debug, thiserror::Error)]
pub enum CorrectError {
    /// The calls of the ledger could not be read.
    #[error(transparent)]
    Calls(#[from] ReadError),
    /// The commit sightings could not be read back.
    #[error(transparent)]
    Sightings(#[from] ReadSightingsError),
    /// The corrections could not be read.
    #[error(transparent)]
    Corrections(#[from] ReadCorrectionsError),
    /// A store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The ledger does not accept the correction.
    #[error(transparent)]
    Refused(#[from] CorrectionRefused),
    /// The correction was written, and the corrections could not be read again to
    /// find it: a file cannot be read, or they are not one chain.
    #[error("the corrections cannot be read again after the correction was written")]
    KeptUnread(#[source] ReadCorrectionsError),
    /// The correction was written and is not among the corrections read again.
    #[error("the correction written is not among the corrections read again")]
    Lost,
}

impl CorrectError {
    /// Whether the correction was written before this failed: a failure of the
    /// reading that finds it again, and not of what came before the write. A
    /// store that failed in the write itself may have written it too, and says
    /// so in its own error ([`StoreError`]).
    pub fn was_written(&self) -> bool {
        matches!(self, Self::KeptUnread(_) | Self::Lost)
    }
}

/// Every correction kept, put in one chain for each commit, and the files that
/// could not be read (ADR-85).
///
/// A correction that cannot be read costs itself and every correction that
/// follows it in its chain: each of those is left out and counted with it as a
/// damaged file, and the read goes on. A correction that follows one that is
/// neither kept nor in a file that cannot be read is an error of the chain
/// ([`ReadCorrectionsError`]).
pub fn read_corrections(
    store: &dyn CorrectionStore,
) -> Result<(Corrections, Damaged), ReadCorrectionsError> {
    let (kept, mut damaged) = store.corrections()?.into_parts();
    let unread: BTreeSet<String> = damaged
        .files()
        .iter()
        .map(|file| file.location().to_owned())
        .collect();
    let (standing, cut) = cut_after_unread(
        kept,
        KeptCorrection::key,
        |item| item.correction().after(),
        |key| unread.contains(&store.correction_location(key)),
    );
    for item in cut {
        damaged.push(DamagedFile::new(
            store.correction_location(item.key()),
            FOLLOWS_UNREAD.to_owned(),
        ));
    }
    Ok((Corrections::new(standing)?, damaged))
}

/// The reason given for a correction left out because one before it in its
/// chain cannot be read.
const FOLLOWS_UNREAD: &str =
    "it follows a correction that cannot be read, so it is left out with that one";

/// Records `proposal` as a correction that follows the last correction of its
/// commit, or says why the ledger does not accept it.
pub fn correct(
    proposal: Proposal,
    ports: &CorrectPorts<'_>,
) -> Result<KeepOutcome<KeptCorrection>, CorrectError> {
    let every_call = calls(ports.store, ports.differing, ports.kinds, &Scope::All)?.into_calls();
    let (every_sighting, _) = read_sightings(ports.sightings)?;
    let (corrections, _) = read_corrections(ports.corrections)?;
    let made_at = ports.clock.now()?;
    let admitted = AdmittedCorrection::of(
        proposal,
        made_at,
        &every_call,
        &every_sighting,
        &corrections,
    )?;
    let put = ports.corrections.put_correction(&admitted, ports.adapter)?;
    keep_once(
        put,
        || {
            // The store names the correction and says nothing of the name when it
            // keeps one, so it is found by what it follows.
            let (now, _) = read_corrections(ports.corrections).map_err(CorrectError::KeptUnread)?;
            let wanted = admitted.correction();
            now.chain(wanted.commit())
                .iter()
                .find(|kept| kept.correction().after() == wanted.after())
                .cloned()
                .ok_or(CorrectError::Lost)
        },
        |found| admitted.against(found).map_err(CorrectError::from),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakeSightingStore, FakeStore, FixedClock,
    };
    use crate::app::kept::Kept;
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::{Envelope, KindSource, ProviderVersion};
    use crate::domain::commit::fixtures::{commit, made, object};
    use crate::domain::link::correction::{Correction, CorrectionKey, Says};
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, seen, seen_agent, sighting_at, succeeded,
    };
    use crate::domain::link::sighting::SightingContent;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::observation::{RunRef, SeenRun};
    use crate::domain::time::Timestamp;

    fn adapter() -> AdapterId {
        AdapterId::new("test-correct", "1").expect("valid")
    }

    fn envelope() -> Envelope {
        Envelope::new(Timestamp::from_unix_nanos(1), adapter())
    }

    fn fake_kinds() -> FakeKinds {
        FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ))
    }

    /// A store with one call in the main run of session `s1`.
    fn calls_store() -> FakeStore {
        let store = FakeStore::default();
        let spec = FactSpec::event("r1").session("s1").run(RunRef::Main);
        store.insert(spec.observation(1), envelope());
        store
    }

    /// The main run of `s1` made commit 3: named and added.
    fn record() -> SightingContent {
        identified(
            &seen("s1"),
            "t1",
            succeeded(&[3]),
            adding(vec![made(Some(2), 3)]),
        )
    }

    fn sightings() -> FakeSightingStore {
        FakeSightingStore::holding(vec![SightingRecord::new(sighting_at(1, record()), vec![])])
    }

    fn clock() -> FixedClock {
        FixedClock(Ok(Timestamp::from_unix_nanos(500)))
    }

    fn proposal(run: SeenRun, says: Says) -> Proposal {
        Proposal::new(object(3), run, says)
    }

    fn run_with(
        proposal: Proposal,
        corrections: &FakeCorrectionStore,
        clock: &FixedClock,
    ) -> Result<KeepOutcome<KeptCorrection>, CorrectError> {
        run_over(&calls_store(), proposal, corrections, clock)
    }

    fn run_over(
        calls: &FakeStore,
        proposal: Proposal,
        corrections: &FakeCorrectionStore,
        clock: &FixedClock,
    ) -> Result<KeepOutcome<KeptCorrection>, CorrectError> {
        let adapter = adapter();
        correct(
            proposal,
            &CorrectPorts {
                store: calls,
                differing: &FakeDiffering::default(),
                kinds: &fake_kinds(),
                sightings: &sightings(),
                corrections,
                clock,
                adapter: &adapter,
            },
        )
    }

    fn key(n: u8) -> CorrectionKey {
        CorrectionKey::from_sha256(&[n; 32])
    }

    fn kept_of(n: u8, after: Option<u8>, run: SeenRun, says: Says) -> KeptCorrection {
        let correction = Correction::new(
            commit(3),
            after.map(key),
            run,
            says,
            Timestamp::from_unix_nanos(9),
        );
        KeptCorrection::new(key(n), correction)
    }

    /// The outcome of a correction kept already by another command: the one
    /// place a test builds it.
    fn kept_already(kept: KeptCorrection) -> KeepOutcome<KeptCorrection> {
        KeepOutcome::of(Kept::Already, kept)
    }

    /// The correction kept, or a panic that says what was found instead.
    fn kept(result: Result<KeepOutcome<KeptCorrection>, CorrectError>) -> KeptCorrection {
        match result {
            Ok(outcome) if outcome.kept() == Kept::New => outcome.into_record(),
            other => panic!("not kept: {other:?}"),
        }
    }

    #[test]
    fn a_correction_is_kept_as_the_next_of_its_chain_with_the_time_read_once() {
        let store = FakeCorrectionStore::default();
        let first = kept(run_with(proposal(seen("s1"), Says::Made), &store, &clock()));
        assert_eq!(first.correction().after(), None);
        assert_eq!(
            first.correction().made_at(),
            Timestamp::from_unix_nanos(500)
        );
        assert_eq!(store.adapters(), vec![adapter()]);

        let second = kept(run_with(
            proposal(seen("s1"), Says::NotMade),
            &store,
            &clock(),
        ));
        assert_eq!(second.correction().after(), Some(first.key()));
        assert_eq!(store.kept(), vec![first, second]);
    }

    #[test]
    fn a_correction_the_ledger_does_not_accept_writes_nothing() {
        let store = FakeCorrectionStore::default();
        let refused = run_with(
            Proposal::new(object(9), seen("s1"), Says::Made),
            &store,
            &clock(),
        );
        assert!(matches!(
            refused,
            Err(CorrectError::Refused(CorrectionRefused::UnknownCommit(_)))
        ));
        assert!(store.kept().is_empty());
        assert_eq!(store.puts(), 0);
    }

    #[test]
    fn a_clock_that_cannot_be_read_writes_nothing() {
        let store = FakeCorrectionStore::default();
        let broken = FixedClock(Err(ClockError::BeforeEpoch));
        let result = run_with(proposal(seen("s1"), Says::Made), &store, &broken);
        assert!(matches!(result, Err(CorrectError::Clock(_))));
        assert_eq!(store.puts(), 0);
    }

    #[test]
    fn the_same_correction_recorded_at_once_is_already_kept_and_another_is_refused() {
        // Another command kept a correction after nothing, while this one read
        // that the commit had none.
        let ahead = kept_of(1, None, seen("s1"), Says::Made);
        let store = FakeCorrectionStore::racing(ahead.clone());

        let same = run_with(proposal(seen("s1"), Says::Made), &store, &clock()).expect("same");
        assert_eq!(same, kept_already(ahead.clone()));
        assert_eq!(store.kept(), vec![ahead.clone()]);

        // After it, nothing is hidden: the same words again follow it.
        let store = FakeCorrectionStore::racing(ahead.clone());
        let other = run_with(proposal(seen("s1"), Says::NotMade), &store, &clock());
        match other {
            Err(CorrectError::Refused(CorrectionRefused::RecordedAtOnce { first })) => {
                assert_eq!(*first, ahead);
            }
            other => panic!("not refused: {other:?}"),
        }
        assert_eq!(store.kept(), vec![ahead.clone()]);

        // Run again, the correction follows the first.
        let next = kept(run_with(
            proposal(seen("s1"), Says::NotMade),
            &store,
            &clock(),
        ));
        assert_eq!(next.correction().after(), Some(ahead.key()));
    }

    #[test]
    fn corrections_that_are_not_one_chain_are_an_error_of_the_corrections() {
        let orphan = kept_of(2, Some(1), seen("s1"), Says::Made);
        let store = FakeCorrectionStore::holding(vec![orphan]);
        let result = run_with(proposal(seen("s1"), Says::Made), &store, &clock());
        assert!(matches!(
            result,
            Err(CorrectError::Corrections(ReadCorrectionsError::Broken(_)))
        ));
        assert_eq!(store.puts(), 0);
    }

    #[test]
    fn corrections_that_cannot_be_read_are_an_error_of_the_store() {
        let store = FakeCorrectionStore::failing();
        let result = run_with(proposal(seen("s1"), Says::Made), &store, &clock());
        assert!(matches!(
            result,
            Err(CorrectError::Corrections(ReadCorrectionsError::Store(_)))
        ));
    }

    #[test]
    fn a_correction_written_and_not_read_back_says_it_was_written() {
        // The first read finds none; the second, which looks for the correction
        // just written, fails or finds none.
        let unread = FakeCorrectionStore::failing_from_read(1);
        let result = run_with(proposal(seen("s1"), Says::Made), &unread, &clock());
        let Err(error) = result else {
            panic!("the read back failed");
        };
        assert!(matches!(error, CorrectError::KeptUnread(_)), "{error:?}");
        assert!(error.was_written());
        assert_eq!(unread.kept().len(), 1);

        let lost = FakeCorrectionStore::forgetting_from_read(1);
        let result = run_with(proposal(seen("s1"), Says::Made), &lost, &clock());
        let Err(error) = result else {
            panic!("the correction is not found");
        };
        assert!(matches!(error, CorrectError::Lost), "{error:?}");
        assert!(error.was_written());
        assert_eq!(lost.kept().len(), 1);
    }

    #[test]
    fn what_failed_before_the_write_was_not_written() {
        for (what, error) in [
            (
                "a store that cannot be read",
                run_with(
                    proposal(seen("s1"), Says::Made),
                    &FakeCorrectionStore::failing(),
                    &clock(),
                ),
            ),
            (
                "a clock",
                run_with(
                    proposal(seen("s1"), Says::Made),
                    &FakeCorrectionStore::default(),
                    &FixedClock(Err(ClockError::OutOfRange)),
                ),
            ),
            (
                "a refusal",
                run_with(
                    Proposal::new(object(9), seen("s1"), Says::Made),
                    &FakeCorrectionStore::default(),
                    &clock(),
                ),
            ),
        ] {
            let Err(error) = error else {
                panic!("{what} did not fail");
            };
            assert!(!error.was_written(), "{what}");
        }
    }

    #[test]
    fn a_correction_refused_for_one_recorded_at_once_is_refused_again_for_what_that_one_says() {
        // Runs a1 and a2 of session s1 have calls; neither claims commit 3, which
        // run s1 made. A correction says a1 made it. Another command, that read
        // as much, says a2 made it, and is first.
        let calls = calls_store();
        for (n, id) in [(2_u128, "a1"), (3, "a2")] {
            let spec = FactSpec::event(&format!("r{n}"))
                .session("s1")
                .run(agent_run(id, None));
            calls.insert(spec.observation(n), envelope());
        }
        let a1 = seen_agent("s1", "a1");
        let a2 = seen_agent("s1", "a2");
        let made_a1 = kept_of(1, None, a1.clone(), Says::Made);
        let ahead = kept_of(2, Some(1), a2, Says::Made);
        let store = FakeCorrectionStore::racing_after(vec![made_a1], ahead.clone());

        let refused = run_over(
            &calls,
            proposal(a1.clone(), Says::NotMade),
            &store,
            &clock(),
        );
        match refused {
            Err(CorrectError::Refused(CorrectionRefused::RecordedAtOnce { first })) => {
                assert_eq!(*first, ahead);
            }
            other => panic!("not refused as recorded at once: {other:?}"),
        }
        assert_eq!(store.kept().len(), 2);

        // The same command again reads the chain with the other correction: a2
        // made it now, and nothing says a1 did, so there is no link to remove.
        let again = run_over(
            &calls,
            proposal(a1.clone(), Says::NotMade),
            &store,
            &clock(),
        );
        match again {
            Err(CorrectError::Refused(CorrectionRefused::NoSuchLink { run, commit: held })) => {
                assert_eq!(run, a1);
                assert_eq!(held, commit(3));
            }
            other => panic!("not refused for the link it would remove: {other:?}"),
        }
        assert_eq!(store.kept().len(), 2);
    }

    #[test]
    fn the_corrections_read_for_links_are_one_chain_for_each_commit() {
        let first = kept_of(1, None, seen("s1"), Says::Made);
        let second = kept_of(2, Some(1), seen("s1"), Says::NotMade);
        let store = FakeCorrectionStore::holding(vec![second.clone(), first.clone()]);
        let (read, damaged) = read_corrections(&store).expect("one chain");
        assert!(damaged.is_empty());
        assert_eq!(read.chain(&commit(3)), &[first, second]);
    }

    #[test]
    fn a_correction_that_cannot_be_read_costs_the_rest_of_its_chain_and_the_read_goes_on() {
        // 1 <- 2 (cannot be read) <- 3 <- 4
        let first = kept_of(1, None, seen("s1"), Says::Made);
        let unread = kept_of(2, Some(1), seen("s1"), Says::NotMade);
        let third = kept_of(3, Some(2), seen("s1"), Says::Made);
        let fourth = kept_of(4, Some(3), seen("s1"), Says::NotMade);
        let store = FakeCorrectionStore::holding_unread(
            vec![first.clone(), third.clone(), fourth.clone()],
            vec![unread.clone()],
        );

        let (read, damaged) = read_corrections(&store).expect("the read goes on");

        assert_eq!(read.chain(&commit(3)), &[first]);
        let located: Vec<(String, String)> = damaged
            .files()
            .iter()
            .map(|file| (file.location().to_owned(), file.reason().to_owned()))
            .collect();
        let entry = |item: &KeptCorrection, reason: &str| {
            (store.correction_location(item.key()), reason.to_owned())
        };
        assert_eq!(
            located,
            vec![
                entry(&unread, "cut short"),
                entry(&third, FOLLOWS_UNREAD),
                entry(&fourth, FOLLOWS_UNREAD),
            ]
        );
    }
}
