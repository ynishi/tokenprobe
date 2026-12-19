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
//! unit `work`, for a caller that places commits only (ADR-114, ADR-119:
//! `outcomes`, the classed outcomes, and `measure` through `judge_work`;
//! `measure` under the unit `run` places none and reads none of this), by the
//! one way `place_and_judge`:
//!   KnownCommits::of(sightings, corrections)
//!   ports.work.read(every call, known commits) ─> WorkFacts   read once, here
//! OutcomeAccount::of(calls, sightings, corrections, definition, session,
//!                    pricing, judged_at,
//!                    presence = repository.presence,
//!                    ask      = Reachable | Reverted  -> repository
//!                               PullRequest           -> pull_requests, or Off)
//! unit `work` only:
//!   PlacedOnly::of(work facts' places, account.linked(), account.estimates())
//!   account.judge_placed(placed only, sightings, definition, presence, ask)
//! ReadOutcomes { account, sightings, work facts, damaged }
//!   (judge_work: WorkJudgement { account, sightings, work facts, damaged },
//!    the work facts always there)
//! ReadOutcomes::work(pricing) | WorkJudgement::work(pricing)
//!   WorkOutcomes::of(account, work facts' places, sightings, pricing)
//!                                     under the unit `work` (ADR-111, ADR-114)
//! ```
//!
//! Invariants:
//!
//! - The calls, sightings and corrections are always the whole ledger's, as the
//!   links ask (ADR-77); the range of a session is chosen by the domain.
//! - A range of one session under a definition of unit `work` is refused
//!   before anything is read (`refuse_session_under_work`, for `outcomes` and
//!   the classed outcomes alike): a piece of work spans sessions (ADR-111).
//! - The files of the ledger that could not be read, whichever of the three reads
//!   met them, are told beside the account ([`ReadOutcomes::damaged`]); each cost
//!   what it held and is counted with the unreadable inputs (ADR-85).
//! - Nothing is judged here: this function only says which reader answers which
//!   kind of evidence. A pull request is never asked about when no reader of
//!   pull requests is given; its rows answer [`Answer::Off`] (REQ-35).
//! - Nothing is written: a judgement is never kept (REQ-17).
//!
//! # Errors
//!
//! [`ReadOutcomesError`] says which read failed: `Calls`, `Sightings` and
//! `Corrections` as for `links` ([`crate::app::links`]), `Totals` when a sum
//! does not fit its type, `Clock` when the time of judgement cannot be read, and
//! `SessionUnderWorkUnit` when one session is asked under the unit `work`.

use crate::app::calls::{ReadError, calls};
use crate::app::correction::{ReadCorrectionsError, read_corrections};
use crate::app::hook::{ReadSightingsError, read_sightings};
use crate::app::ports::hook::SightingStore;
use crate::app::ports::outcome::{PullRequestEvidence, RepositoryEvidence};
use crate::app::ports::{
    Clock, ClockError, CorrectionStore, DifferingLog, FactStore, KindReader, Scope,
};
use crate::app::work::{KnownCommits, ReadWorkError, WorkFactPorts, WorkFacts};
use crate::domain::call::Calls;
use crate::domain::commit::CommitHash;
use crate::domain::ids::SessionId;
use crate::domain::link::correction::Corrections;
use crate::domain::link::links::KeptSightings;
use crate::domain::outcome::{Answer, Condition, Definition, OutcomeAccount, Presence, Unit};
use crate::domain::price::Pricing;
use crate::domain::time::Timestamp;
use crate::domain::totals::TotalsError;
use crate::domain::uncounted::Damaged;
use crate::domain::work_outcome::{PlacedOnly, WorkOutcomes};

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
    /// The range is one session and the definition's unit is `work`: a piece
    /// of work spans sessions, so what came of it is not told from one
    /// session's commits and calls (ADR-111). Nothing was read.
    #[error(
        "a definition of unit work cannot be read over one session: a piece of work spans sessions"
    )]
    SessionUnderWorkUnit,
    /// Under the unit `work`, what the ledger holds about work could not be
    /// read.
    #[error(transparent)]
    WorkFacts(#[from] ReadWorkError),
}

/// Refuses the range of one session under a definition of unit `work`
/// ([`ReadOutcomesError::SessionUnderWorkUnit`]): the one check, made before
/// anything is read, for [`outcomes`] and for the classed outcomes alike.
pub(crate) fn refuse_session_under_work(
    scope: &Scope,
    definition: &Definition,
) -> Result<(), ReadOutcomesError> {
    match (scope, definition.unit()) {
        (Scope::Session(_), Unit::Work) => Err(ReadOutcomesError::SessionUnderWorkUnit),
        (Scope::All, _) | (Scope::Session(_), Unit::Run) => Ok(()),
    }
}

/// Whether the caller of [`judge`] places commits in pieces of work, chosen by
/// the caller: a command that places no commit names no commit and reads
/// nothing about work, under any unit (ADR-114). `measure` under the unit
/// `work` places commits through [`judge_work`] instead (ADR-119).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitsPlaced {
    /// `outcomes` and the classed outcomes: under the unit `work` the work
    /// facts are read once, before the commits are judged, and the commits
    /// placed with no counted link are judged by the same rows.
    Placed,
    /// `measure` under the unit `run`: no work fact is read and no commit
    /// placed with no link is judged.
    NotPlaced,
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
    /// What a call and a commit are placed by: read under the unit `work`
    /// only (ADR-114).
    pub work: WorkFactPorts<'a>,
}

/// The outcomes of a range, with the files of the ledger that could not be read
/// while they were worked out (ADR-85).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOutcomes {
    account: OutcomeAccount,
    /// Every commit sighting of the ledger, read once for the account: what
    /// [`ReadOutcomes::work`] tells `no_link` from `not_observed` by.
    sightings: KeptSightings,
    /// Under the unit `work`, what the ledger holds about work, read once
    /// before the commits were judged, its placement files named by the
    /// commits of the sightings and the corrections; `None` under the unit
    /// `run` (ADR-114).
    work: Option<WorkFacts>,
    damaged: Damaged,
}

impl ReadOutcomes {
    /// The account: each commit linked to a run judged, and the calls of the
    /// range split by the state of their run.
    pub fn account(&self) -> &OutcomeAccount {
        &self.account
    }

    /// Under the unit `work`, what the ledger holds about work, read once
    /// before the commits were judged ([`ReadOutcomes::work`] reads its place
    /// facts); `None` under the unit `run`.
    pub fn work_facts(&self) -> Option<&WorkFacts> {
        self.work.as_ref()
    }

    /// What came of each piece of work (ADR-111, ADR-114): the account's
    /// commits placed in a piece of work, by the tool calls that made them or
    /// by their own placements, from the place facts read once before they
    /// were judged ([`ReadOutcomes::work_facts`]), and the calls of the
    /// account's range split by the part of their piece of work, priced as
    /// `pricing` says. It is worked out by the core's one entrance to
    /// [`WorkOutcomes`] alone (`WorkOutcomes::of`), from the same account and
    /// the same sightings, so the commits are judged once. `None` under the
    /// unit `run`, where no place fact is read.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    pub fn work(&self, pricing: &Pricing<'_>) -> Result<Option<WorkOutcomes<'_>>, TotalsError> {
        self.work
            .as_ref()
            .map(|facts| WorkOutcomes::of(&self.account, facts.placed(), &self.sightings, pricing))
            .transpose()
    }

    /// The files that could not be read, of the calls, the sightings and the
    /// corrections the account was made from. Each cost what it held, and which
    /// session that was cannot be told.
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// The account and the damaged files, apart.
    pub fn into_parts(self) -> (OutcomeAccount, Damaged) {
        (self.account, self.damaged)
    }

    /// The account, every commit sighting it was judged from, what the ledger
    /// holds about work under the unit `work`, and the damaged files, apart:
    /// what a use case that keeps the account also keeps to tell what came of
    /// each piece of work ([`WorkOutcomes`], through the core's own
    /// `WorkOutcomes::of`).
    pub fn into_judged(self) -> (OutcomeAccount, KeptSightings, Option<WorkFacts>, Damaged) {
        (self.account, self.sightings, self.work, self.damaged)
    }
}

/// The outcomes of `scope` under `definition`, priced as `pricing` says.
///
/// # Errors
///
/// [`ReadOutcomesError::SessionUnderWorkUnit`] when `scope` is one session and
/// `definition` is of unit `work`, before anything is read; otherwise as
/// [`ReadOutcomesError`] says.
pub fn outcomes(
    ports: &OutcomePorts<'_>,
    scope: &Scope,
    definition: &Definition,
    pricing: &Pricing<'_>,
) -> Result<ReadOutcomes, ReadOutcomesError> {
    refuse_session_under_work(scope, definition)?;
    let (every_call, _, damaged) =
        calls(ports.store, ports.differing, ports.kinds, &Scope::All)?.into_parts();
    judge(
        ports,
        every_call,
        damaged,
        scope,
        definition,
        pricing,
        CommitsPlaced::Placed,
    )
}

/// What [`outcomes`] gives, from `every_call` the caller has read already (the
/// ledger's whole, as for `outcomes`) with the `damaged` files of that read, so
/// that a use case that needs the same calls for more than the outcomes (the
/// classes of a kind of work) reads them once. `places` says whether the
/// caller places commits: with [`CommitsPlaced::NotPlaced`] nothing about work
/// is read and [`ReadOutcomes::work_facts`] is `None` under any unit.
pub(crate) fn judge(
    ports: &OutcomePorts<'_>,
    every_call: Calls,
    damaged: Damaged,
    scope: &Scope,
    definition: &Definition,
    pricing: &Pricing<'_>,
    places: CommitsPlaced,
) -> Result<ReadOutcomes, ReadOutcomesError> {
    let session = match scope {
        Scope::All => None,
        Scope::Session(session) => Some(session),
    };
    // Under the unit `work`, for a caller that places commits, the commits are
    // placed and judged by the one way `judge_work` takes too. A caller that
    // places no commit reads nothing about work.
    match (places, UnderWork::of(definition)) {
        (CommitsPlaced::Placed, Some(under)) => Ok(place_and_judge(
            ports, every_call, damaged, session, under, pricing,
        )?
        .into_read_outcomes()),
        (CommitsPlaced::Placed, None) | (CommitsPlaced::NotPlaced, _) => {
            let evidence = Evidence::read(ports, damaged)?;
            let account = OutcomeAccount::of(
                every_call,
                &evidence.sightings,
                &evidence.corrections,
                definition,
                session,
                pricing,
                evidence.judged_at,
                presence_of(ports),
                ask_of(ports),
            )?;
            Ok(ReadOutcomes {
                account,
                sightings: evidence.sightings,
                work: None,
                damaged: evidence.damaged,
            })
        }
    }
}

/// A definition of unit `work`: what only [`UnderWork::of`] makes, so a step
/// that places commits cannot be given a definition of unit `run`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnderWork<'a>(&'a Definition);

impl<'a> UnderWork<'a> {
    /// `definition` when its unit is `work`; `None` when it is `run`.
    pub(crate) fn of(definition: &'a Definition) -> Option<UnderWork<'a>> {
        match definition.unit() {
            Unit::Work => Some(UnderWork(definition)),
            Unit::Run => None,
        }
    }

    /// The definition.
    pub(crate) fn definition(&self) -> &'a Definition {
        self.0
    }
}

/// What the judgement gives under the unit `work`: the account, every commit
/// sighting it was judged from, what the ledger holds about work (always
/// there, read once before the commits were judged) and the files of the
/// calls, the sightings and the corrections that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkJudgement {
    account: OutcomeAccount,
    sightings: KeptSightings,
    facts: WorkFacts,
    damaged: Damaged,
}

impl WorkJudgement {
    /// What the ledger holds about work.
    pub(crate) fn facts(&self) -> &WorkFacts {
        &self.facts
    }

    /// The files of the calls, the sightings and the corrections that could
    /// not be read, as [`ReadOutcomes::damaged`].
    pub(crate) fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// What came of each piece of work, by the core's one entrance
    /// (`WorkOutcomes::of`), from the same account, place facts and sightings
    /// the commits were judged from.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    pub(crate) fn work(&self, pricing: &Pricing<'_>) -> Result<WorkOutcomes<'_>, TotalsError> {
        WorkOutcomes::of(&self.account, self.facts.placed(), &self.sightings, pricing)
    }

    /// The files a place is decided from that could not be read: the files
    /// `place_damaged_files` counts (ADR-109, ADR-112): the prompt and stamp
    /// files, the records of the route, the run starts, the instructions, the
    /// work placement files and the work mark files.
    pub(crate) fn place_damaged(&self) -> &Damaged {
        self.facts.placed().damaged()
    }

    /// How many work marks were left out of their chain and work declaration
    /// files could not be read: neither decides a place (ADR-112), so they are
    /// told beside a measure and withhold nothing.
    pub(crate) fn work_damaged_beside(&self) -> u64 {
        self.facts
            .mark_damaged()
            .count()
            .saturating_add(self.facts.declaration_damaged().count())
    }

    /// What `outcomes` gives of the same judgement.
    pub(crate) fn into_read_outcomes(self) -> ReadOutcomes {
        ReadOutcomes {
            account: self.account,
            sightings: self.sightings,
            work: Some(self.facts),
            damaged: self.damaged,
        }
    }
}

/// The judgement of the whole ledger under the definition `under` gives, its
/// commits placed in pieces of work as `outcomes` places them: what a use case
/// that measures by piece of work reads, with the work facts always there.
/// The caller has refused a range of one session before reading anything
/// ([`refuse_session_under_work`]).
///
/// # Errors
///
/// As [`ReadOutcomesError`] says.
pub(crate) fn judge_work(
    ports: &OutcomePorts<'_>,
    every_call: Calls,
    damaged: Damaged,
    under: UnderWork<'_>,
    pricing: &Pricing<'_>,
) -> Result<WorkJudgement, ReadOutcomesError> {
    place_and_judge(ports, every_call, damaged, None, under, pricing)
}

/// The sightings, the corrections and the time of judgement, with the files
/// of the calls, the sightings and the corrections that could not be read.
struct Evidence {
    sightings: KeptSightings,
    corrections: Corrections,
    judged_at: Timestamp,
    damaged: Damaged,
}

impl Evidence {
    /// Reads them, adding the damaged files to those of the calls.
    fn read(ports: &OutcomePorts<'_>, mut damaged: Damaged) -> Result<Evidence, ReadOutcomesError> {
        let (sightings, damaged_sightings) = read_sightings(ports.sightings)?;
        let (corrections, damaged_corrections) = read_corrections(ports.corrections)?;
        damaged.absorb(damaged_sightings);
        damaged.absorb(damaged_corrections);
        let judged_at = ports.clock.now()?;
        Ok(Evidence {
            sightings,
            corrections,
            judged_at,
            damaged,
        })
    }
}

/// How the repository answers whether it has a commit.
fn presence_of<'p>(ports: &'p OutcomePorts<'_>) -> impl Fn(&CommitHash) -> Presence + Copy + 'p {
    let repository = ports.repository;
    move |commit: &CommitHash| repository.presence(commit)
}

/// Which reader answers which kind of evidence: Git the reachability and the
/// revert, the hosting service a pull request, or [`Answer::Off`] when none is
/// given.
fn ask_of<'p>(
    ports: &'p OutcomePorts<'_>,
) -> impl Fn(&CommitHash, &Condition) -> Answer + Copy + 'p {
    let repository = ports.repository;
    let pull_requests = ports.pull_requests;
    move |commit: &CommitHash, condition: &Condition| match condition {
        Condition::Reachable(target) => repository.reachable(commit, target),
        Condition::Reverted(reference) => repository.reverted(commit, reference),
        Condition::PullRequest(state) => match pull_requests {
            Some(reader) => reader.pull_request(commit, *state),
            None => Answer::Off,
        },
    }
}

/// The one way commits are placed and judged under the unit `work`, for
/// [`judge`] and [`judge_work`] alike: the place facts are read once, before
/// the commits are judged, their placement files named by the commits of the
/// sightings and the corrections (ADR-114); the calls are every call of the
/// ledger, borrowed before the account takes them; then the commits placed
/// with no counted link are judged by the same rows, kept apart.
fn place_and_judge(
    ports: &OutcomePorts<'_>,
    every_call: Calls,
    damaged: Damaged,
    session: Option<&SessionId>,
    under: UnderWork<'_>,
    pricing: &Pricing<'_>,
) -> Result<WorkJudgement, ReadOutcomesError> {
    let definition = under.definition();
    let evidence = Evidence::read(ports, damaged)?;
    let commits = KnownCommits::of(&evidence.sightings, &evidence.corrections);
    let facts = ports.work.read(&every_call, &commits)?;
    let mut account = OutcomeAccount::of(
        every_call,
        &evidence.sightings,
        &evidence.corrections,
        definition,
        session,
        pricing,
        evidence.judged_at,
        presence_of(ports),
        ask_of(ports),
    )?;
    // The one entrance that says which commits are placed with no counted
    // link; they are judged by the same rows, kept apart (ADR-114).
    let only = PlacedOnly::of(facts.placed(), &account.linked(), account.estimates());
    account.judge_placed(
        &only,
        &evidence.sightings,
        definition,
        presence_of(ports),
        ask_of(ports),
    );
    Ok(WorkJudgement {
        account,
        sightings: evidence.sightings,
        facts,
        damaged: evidence.damaged,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::app::fakes::{
        FakeCorrectionStore, FakeDiffering, FakeKinds, FakePlacementStore, FakeSightingStore,
        FakeStore, FixedClock,
    };
    use crate::app::ports::hook::SightingRecord;
    use crate::app::ports::{AdapterId, Envelope, KindSource, ProviderVersion};
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::ids::SessionId;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{adding, identified, seen, sighting_at, succeeded};
    use crate::domain::observation::RunRef;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::outcome::{
        Basis, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion, OutcomeState,
        Presence, PullRequestState, RefName, RefPrefix, RefTarget, Rule, Unit, UnknownReason,
    };
    use crate::domain::price::TableDate;
    use crate::domain::time::Timestamp;

    /// What a reader of evidence was asked, with what it was asked of.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Asked {
        Presence(CommitHash),
        Reachable(CommitHash, RefTarget),
        Reverted(CommitHash, RefName),
        PullRequest(CommitHash, PullRequestState),
    }

    /// A repository that answers presence, reachability and a revert each as it
    /// is told, and keeps what it was asked, in order.
    struct Repo {
        presence: Presence,
        reachable: Answer,
        reverted: Answer,
        asked: RefCell<Vec<Asked>>,
    }

    impl Repo {
        fn answering(presence: Presence, reverted: Answer, reachable: Answer) -> Self {
            Self {
                presence,
                reachable,
                reverted,
                asked: RefCell::new(Vec::new()),
            }
        }
    }

    impl RepositoryEvidence for Repo {
        fn presence(&self, commit: &CommitHash) -> Presence {
            self.asked
                .borrow_mut()
                .push(Asked::Presence(commit.clone()));
            self.presence.clone()
        }
        fn reachable(&self, commit: &CommitHash, target: &RefTarget) -> Answer {
            self.asked
                .borrow_mut()
                .push(Asked::Reachable(commit.clone(), target.clone()));
            self.reachable.clone()
        }
        fn reverted(&self, commit: &CommitHash, reference: &RefName) -> Answer {
            self.asked
                .borrow_mut()
                .push(Asked::Reverted(commit.clone(), reference.clone()));
            self.reverted.clone()
        }
    }

    /// A hosting service whose pull request is merged, keeping what it was asked.
    struct Hosting(RefCell<Vec<Asked>>);

    impl PullRequestEvidence for Hosting {
        fn pull_request(&self, commit: &CommitHash, state: PullRequestState) -> Answer {
            self.0
                .borrow_mut()
                .push(Asked::PullRequest(commit.clone(), state));
            if state == PullRequestState::Merged {
                Answer::Holds(Strength::Record)
            } else {
                Answer::DoesNotHold
            }
        }
    }

    /// The commit the sightings link to run `r1`.
    fn linked() -> CommitHash {
        commit(3)
    }

    fn main_branch() -> RefName {
        RefName::try_from("refs/heads/main").expect("valid")
    }

    fn tags() -> RefTarget {
        RefTarget::Prefix(RefPrefix::try_from("refs/tags/").expect("valid"))
    }

    /// Row 0 a revert from `main`, row 1 reachable from a tag, row 2 a merged
    /// pull request: the two readers of Git are asked of different refs, so
    /// which method got which can be told.
    fn definition() -> Definition {
        definition_of(Unit::Run)
    }

    /// The rows of [`definition`], under `unit`.
    fn definition_of(unit: Unit) -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("t").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[1; 32]),
            ),
            unit,
            EvidencePolicy::RecordsOnly,
            vec![
                Rule::new(Condition::Reverted(main_branch()), OutcomeState::Loss),
                Rule::new(Condition::Reachable(tags()), OutcomeState::Yield),
                Rule::new(
                    Condition::PullRequest(PullRequestState::Merged),
                    OutcomeState::Yield,
                ),
            ],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    /// One call, and one file of the store that could not be read.
    fn store() -> FakeStore {
        let store = FakeStore::with_damaged(&["facts/v1/event/ab/ab.json"]);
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
        let content = identified(
            &seen("s1"),
            "t1",
            succeeded(&[3]),
            adding(vec![made(Some(2), 3)]),
        );
        FakeSightingStore::holding(vec![SightingRecord::new(sighting_at(1, content), vec![])])
    }

    use crate::app::fakes::NoWorkFacts as NoWork;

    fn read(repository: &Repo, pull_requests: Option<&dyn PullRequestEvidence>) -> OutcomeAccount {
        read_with_damage(repository, pull_requests).0
    }

    fn read_with_damage(
        repository: &Repo,
        pull_requests: Option<&dyn PullRequestEvidence>,
    ) -> (OutcomeAccount, Damaged) {
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let (store, sightings) = (store(), sightings());
        let no_work = NoWork::default();
        let ports = OutcomePorts {
            store: &store,
            differing: &FakeDiffering::default(),
            kinds: &kinds,
            sightings: &sightings,
            corrections: &FakeCorrectionStore::default(),
            clock: &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            repository,
            pull_requests,
            work: no_work.ports(),
        };
        outcomes(&ports, &Scope::All, &definition(), &Pricing::NoTable)
            .expect("read")
            .into_parts()
    }

    #[test]
    fn the_work_facts_are_read_by_the_judgement_under_the_unit_work_alone() {
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let (store, sightings) = (store(), sightings());
        let repository = neither();
        let no_work = NoWork::default();
        let ports = OutcomePorts {
            store: &store,
            differing: &FakeDiffering::default(),
            kinds: &kinds,
            sightings: &sightings,
            corrections: &FakeCorrectionStore::default(),
            clock: &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            repository: &repository,
            pull_requests: None,
            work: no_work.ports(),
        };
        let run = outcomes(
            &ports,
            &Scope::All,
            &definition_of(Unit::Run),
            &Pricing::NoTable,
        )
        .expect("read");
        assert!(run.work_facts().is_none());
        assert!(run.work(&Pricing::NoTable).expect("summed").is_none());
        let work = outcomes(
            &ports,
            &Scope::All,
            &definition_of(Unit::Work),
            &Pricing::NoTable,
        )
        .expect("read");
        assert!(work.work_facts().is_some());
        assert!(work.work(&Pricing::NoTable).expect("summed").is_some());
    }

    #[test]
    fn an_unread_placement_file_named_by_a_sightings_or_a_corrections_commit_breaks_its_chain() {
        use crate::app::ports::placement::PlacementStore;
        use crate::domain::link::correction::{Correction, CorrectionKey, KeptCorrection, Says};
        use crate::domain::placement::{ChainBreakage, Current, PlacementSubject};
        use crate::domain::uncounted::DamagedFile;

        // Commit 3 is claimed by the sighting, commit 7 held by a correction
        // alone, commit 9 named by nothing of the ledger.
        let corrected = commit(7);
        let correction = KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            Correction::new(
                corrected.clone(),
                None,
                seen("s1"),
                Says::Made,
                Timestamp::from_unix_nanos(5),
            ),
        );
        let name = |commit: &CommitHash| {
            FakePlacementStore::default().subject_name(&PlacementSubject::Commit(commit.clone()))
        };
        let unread = |commit: &CommitHash, path: &str| {
            (
                name(commit),
                DamagedFile::new(path.to_owned(), "not json".to_owned()),
            )
        };
        let placements = NoWork::with_placements(FakePlacementStore::holding(
            Vec::new(),
            vec![
                unread(&linked(), "work_placements/v1/a/1.json"),
                unread(&corrected, "work_placements/v1/b/2.json"),
                unread(&commit(9), "work_placements/v1/c/3.json"),
            ],
        ));
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let (store, sightings) = (store(), sightings());
        let repository = neither();
        let ports = OutcomePorts {
            store: &store,
            differing: &FakeDiffering::default(),
            kinds: &kinds,
            sightings: &sightings,
            corrections: &FakeCorrectionStore::holding(vec![correction]),
            clock: &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            repository: &repository,
            pull_requests: None,
            work: placements.ports(),
        };
        let read = outcomes(
            &ports,
            &Scope::All,
            &definition_of(Unit::Work),
            &Pricing::NoTable,
        )
        .expect("read");
        let facts = read.work_facts().expect("read under the unit work");
        let current = |commit: &CommitHash| {
            facts
                .placed()
                .placements()
                .current(&PlacementSubject::Commit(commit.clone()))
        };

        for named in [linked(), corrected] {
            assert!(
                matches!(
                    current(&named),
                    Current::Broken(chain) if chain.breakage() == ChainBreakage::Unread
                ),
                "{named:?}: {:?}",
                current(&named)
            );
        }
        assert_eq!(current(&commit(9)), Current::Nothing);
        // Every one of the three files is counted, named or not (ADR-114).
        assert_eq!(facts.placed().damaged().files().len(), 3);
    }

    #[test]
    fn one_session_under_a_definition_of_unit_work_is_refused_before_anything_is_read() {
        let kinds = FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ));
        let (store, sightings) = (store(), sightings());
        let repository = neither();
        let no_work = NoWork::default();
        let ports = OutcomePorts {
            store: &store,
            differing: &FakeDiffering::default(),
            kinds: &kinds,
            sightings: &sightings,
            corrections: &FakeCorrectionStore::default(),
            clock: &FixedClock(Ok(Timestamp::from_unix_nanos(42))),
            repository: &repository,
            pull_requests: None,
            work: no_work.ports(),
        };
        let session = SessionId::try_from("s1").expect("valid");
        let refused = outcomes(
            &ports,
            &Scope::Session(session.clone()),
            &definition_of(Unit::Work),
            &Pricing::NoTable,
        );
        assert!(matches!(
            refused,
            Err(ReadOutcomesError::SessionUnderWorkUnit)
        ));
        assert!(repository.asked.borrow().is_empty());
        // The same session under the unit `run`, and the whole ledger under
        // the unit `work`, are read.
        assert!(
            outcomes(
                &ports,
                &Scope::Session(session),
                &definition_of(Unit::Run),
                &Pricing::NoTable,
            )
            .is_ok()
        );
        assert!(
            outcomes(
                &ports,
                &Scope::All,
                &definition_of(Unit::Work),
                &Pricing::NoTable,
            )
            .is_ok()
        );
    }

    #[test]
    fn the_files_that_could_not_be_read_are_told_beside_the_account() {
        let (account, damaged) = read_with_damage(&neither(), None);
        assert_eq!(account.units().len(), 1);
        assert_eq!(damaged.count(), 1);
        assert_eq!(damaged.files()[0].location(), "facts/v1/event/ab/ab.json");
    }

    /// A repository that has the commit and where neither row of Git holds.
    fn neither() -> Repo {
        Repo::answering(Presence::Present, Answer::DoesNotHold, Answer::DoesNotHold)
    }

    #[test]
    fn a_reverted_row_asks_the_repository_for_a_revert_from_its_ref_and_nothing_after() {
        let repository = Repo::answering(
            Presence::Present,
            Answer::Holds(Strength::Record),
            Answer::Holds(Strength::Record),
        );
        let hosting = Hosting(RefCell::new(Vec::new()));
        let account = read(&repository, Some(&hosting));
        assert_eq!(account.units().len(), 1);
        let verdict = account.units()[0].verdict();
        assert_eq!(verdict.state(), OutcomeState::Loss);
        assert_eq!(
            verdict.basis(),
            &Basis::Row {
                row: 0,
                strength: Strength::Record
            }
        );
        assert_eq!(
            *repository.asked.borrow(),
            [
                Asked::Presence(linked()),
                Asked::Reverted(linked(), main_branch()),
            ]
        );
        assert!(hosting.0.borrow().is_empty());
    }

    #[test]
    fn a_reachable_row_asks_the_repository_for_its_target_after_the_revert() {
        let repository = Repo::answering(
            Presence::Present,
            Answer::DoesNotHold,
            Answer::Holds(Strength::Record),
        );
        let account = read(&repository, None);
        let verdict = account.units()[0].verdict();
        assert_eq!(verdict.state(), OutcomeState::Yield);
        assert_eq!(
            verdict.basis(),
            &Basis::Row {
                row: 1,
                strength: Strength::Record
            }
        );
        assert_eq!(
            *repository.asked.borrow(),
            [
                Asked::Presence(linked()),
                Asked::Reverted(linked(), main_branch()),
                Asked::Reachable(linked(), tags()),
            ]
        );
    }

    #[test]
    fn a_pull_request_row_is_off_and_nothing_is_asked_when_no_reader_is_given() {
        let repository = neither();
        let account = read(&repository, None);
        assert_eq!(account.units().len(), 1);
        let verdict = account.units()[0].verdict();
        assert_eq!(verdict.state(), OutcomeState::Unknown);
        assert_eq!(verdict.basis(), &Basis::Off { row: 2 });
        assert_eq!(account.judged_at(), Timestamp::from_unix_nanos(42));
        // The repository was asked its own rows only, never the pull request's.
        assert_eq!(
            *repository.asked.borrow(),
            [
                Asked::Presence(linked()),
                Asked::Reverted(linked(), main_branch()),
                Asked::Reachable(linked(), tags()),
            ]
        );
    }

    #[test]
    fn a_pull_request_row_asks_the_hosting_reader_when_it_is_given() {
        let repository = neither();
        let hosting = Hosting(RefCell::new(Vec::new()));
        let account = read(&repository, Some(&hosting));
        assert_eq!(account.count(OutcomeState::Yield), 1);
        assert_eq!(
            account.units()[0].verdict().basis(),
            &Basis::Row {
                row: 2,
                strength: Strength::Record
            }
        );
        assert_eq!(
            *hosting.0.borrow(),
            [Asked::PullRequest(linked(), PullRequestState::Merged)]
        );
    }

    #[test]
    fn a_commit_the_repository_does_not_have_is_unknown_and_no_row_is_asked() {
        let repository = Repo::answering(
            Presence::Missing,
            Answer::Holds(Strength::Record),
            Answer::Holds(Strength::Record),
        );
        let hosting = Hosting(RefCell::new(Vec::new()));
        let account = read(&repository, Some(&hosting));
        let verdict = account.units()[0].verdict();
        assert_eq!(verdict.state(), OutcomeState::Unknown);
        assert_eq!(verdict.basis(), &Basis::Missing(linked()));
        assert_eq!(verdict.unknown_reason(), Some(UnknownReason::Missing));
        assert_eq!(*repository.asked.borrow(), [Asked::Presence(linked())]);
        assert!(hosting.0.borrow().is_empty());
    }
}
