//! What came of a piece of work under a definition of unit `work`: each linked
//! commit placed in the piece of work of the tool calls that made it, and each
//! piece of work given its part from the counted commits placed in it
//! (REQ-40, REQ-11, REQ-13; ADR-111).
//!
//! ```text
//! PlacedCommit::of(commit, made link, places, estimates)
//!                                  the one entrance from a link to a place:
//!     Makers::of(made link)                          which claims made it, with
//!                                                    the run of that link
//!     PlaceFacts::place_of_linked_commit(commit, makers, estimates)
//!                                  where it stands: its makers' place, or,
//!                                  when they put it outside, its own placement;
//!                                  with estimates excluded, an estimate's
//!                                  placement is passed over (CallPlace::work_under)
//! PlacedOnly::of(places, linked, estimates)   the one entrance for a commit no
//!                                  counted link places: each commit a placement
//!                                  names, not linked, whose own chain holds
//!                                  something under the switch (ADR-114)
//! CommitPlaces::of(link account, places)  each linked commit, PlacedCommit::of,
//!                                  then each of PlacedOnly, when no definition
//!                                  judges (every placement read)
//!
//! WorkOutcomes::of(account, places, sightings, pricing)   (the core's own)
//!   for each judged commit of the account (JudgedUnit):
//!     the same entrance as PlacedCommit::of (.., the definition's estimates)
//!                                       -> JudgedCommit::Linked
//!   for each commit the account judged with no link (judge_placed, PlacedOnly)
//!                                       -> JudgedCommit::Placed
//!     counted = In { .. }: the switch made the link and read the place
//!   for each piece of work:
//!     commits placed in one state       -> State(s)
//!     commits placed in two or more     -> Mixed
//!     none placed, a commit sighting of a tool call placed in it
//!                                       -> NoLink
//!     none placed, no such sighting     -> NotObserved
//!   for each call of the account's range, read once:
//!     PlaceFacts::place_of(call).work_under(the definition's estimates)
//!       In { work, by } -> Work { part of work, tie: by.tie() }
//!                          and TieSlot::In { work, tie: by.tie() }
//!       otherwise       -> Outside(CallOutside::of)
//!                          and TieSlot::Outside | TieSlot::NoPrompt
//!   Totals::split_placed(calls, pricing)   parts, and split_ties from the same
//!                                          reading; each adds up to the range
//!   with estimates excluded only, what the switch passed over
//!   (EstimatesPassedOver, ADR-117): each place read again with estimates
//!   counted, and compared on the axis of work alone (passed_over):
//!     each linked commit: place_of_linked_commit(.., counted) vs its place
//!     PlacedOnly::passed_over: own_place(.., counted) vs own_place(.., excluded)
//!     each call of the range, in the one reading: work() vs work_under(..)
//! ```
//!
//! Invariants:
//!
//! - No new decision of place from a call: a linked commit is placed by
//!   [`PlaceFacts::place_of_linked_commit`], which asks
//!   [`PlaceFacts::place_of_tool_call`] of each maker and reads the commit's
//!   own placements only where its makers give no piece of work, and a call by
//!   [`PlaceFacts::place_of`], which reads no commit's chain. The tool calls
//!   that made a commit are [`Makers::of`]'s alone, with the run of the
//!   commit's own link, and a link becomes a placed commit through one
//!   function, for a judged commit and a commit only linked alike. Which
//!   commits are placed with no counted link is [`PlacedOnly::of`] alone
//!   (ADR-114).
//! - A definition that excludes estimates is not decided by an estimate
//!   (REQ-11): the place of a commit's makers, of a commit sighting and of
//!   each call of the range is read under its switch
//!   ([`crate::domain::place::CallPlace::work_under`]), so a placement of
//!   basis `estimate` is passed over and the last placement of another basis
//!   under it, or the place without placements, is read. One judgement reads
//!   the place of one prompt one way: the cost of a call is in the part of the
//!   piece of work its commits and sightings are read in.
//! - So the calls of a piece of work summed here are those `report --by work`
//!   sums for it (every placement acts there) only under a definition that
//!   counts estimates. Under one that excludes them they can differ, and the
//!   parts still add up to the range. The ties of each piece of work
//!   ([`WorkOutcomes::split_ties`]) and the tie of each call
//!   ([`WorkOutcomes::slot_of_call`]) are of the same reading as the parts,
//!   so the pieces of work of a part, each tie apart, add up to that part
//!   under either switch; an output gives them from here and does not read
//!   the place again.
//! - One switch: the definition's `estimates` decides whether a commit counts
//!   by what it lets through, never a second time (ADR-81, ADR-111). Its link
//!   is made under it, so an excluding definition links by record only, and
//!   the place of its makers is read under it, so an excluding definition
//!   ties by record only. A commit placed in a piece of work is therefore
//!   counted, and no piece of work has commits placed in it and none counted.
//!   A placement of basis `test` is a record's tie (ADR-110).
//! - The part of a piece of work is worked out in one place
//!   (`part_in`), for [`WorkOutcomes::part_of`], [`WorkOutcomes::works`] and
//!   the part of each call alike. `unknown` is only ever one of the four
//!   states of its commits, never the part of a piece of work with no counted
//!   commit.
//! - A piece of work in which no commit is placed is `no_link` when a commit
//!   sighting of a tool call placed in it is kept, and `not_observed`
//!   otherwise. A call the hook after saw nothing in keeps nothing (ADR-75), so
//!   nothing here says that a piece of work made no commit.
//! - The cost of a piece of work is never split among its commits. The parts
//!   are summed call by call in one loop over the range of the account
//!   ([`OutcomeAccount::range_calls`]), so they add up to it (REQ-13); a part
//!   of a piece of work is held in its two ties, never added into one figure
//!   (ADR-110).
//! - What a definition that excludes estimates passed over
//!   ([`EstimatesPassedOver`]) is read on the axis of work alone: a place is
//!   passed over when, read with estimates counted, it is in another piece of
//!   work than under the switch, or in one where the switch leaves it in
//!   none, or the reverse. One comparison (`passed_over`) decides it for the
//!   linked commits, the commits with no counted link and the calls alike;
//!   the tie, the basis, what placed it and the reason outside are not part
//!   of it. The counts are written beside the judgement: no state, part, tie
//!   or place moves for them, and they are added into no figure (REQ-4,
//!   REQ-40; ADR-117).
//! - A work statement is not read here.
//!
//! # Errors
//!
//! [`TotalsError`]: a sum of the calls does not fit its type.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::Call;
use crate::domain::commit::CommitHash;
use crate::domain::link::correction::{MadeLink, Settles};
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::{EvidencePolicy, KeptSightings, Makers};
use crate::domain::link::sighting::SightingName;
use crate::domain::link_account::LinkAccount;
use crate::domain::outcome::{
    JudgedPlaced, JudgedUnit, OutcomeAccount, OutcomeState, PlacedCommits, Verdict,
};
use crate::domain::place::{CallOutside, CommitWork, LinkedPlace, OwnPlace, PlaceFacts};
use crate::domain::price::Pricing;
use crate::domain::totals::{CallSplit, ScopeView, Totals, TotalsError};
use crate::domain::work::{CallWork, Tie, TieSlot, WorkId};

/// What came of a piece of work, as tokenprobe can tell it (ADR-111).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkPart {
    /// Every commit placed in it is in this state (ADR-81's four). A commit
    /// placed is a counted one: see the invariants of the module.
    State(OutcomeState),
    /// Its commits are in two or more states: never split (`mixed`).
    Mixed,
    /// No commit is placed in it, and a commit sighting of a tool call placed
    /// in it is kept (`no_link`, as ADR-96 says of a run). This is also the
    /// part when that sighting's commit is linked but placed in no piece of
    /// work, as `makers_disagree` or `maker_not_in_span` puts it: a commit
    /// outside every piece of work is placed in none, though its link is
    /// there. A run in that case has its link, so ADR-96 does not say the
    /// same of it.
    NoLink,
    /// No commit is placed in it and no such sighting is kept
    /// (`not_observed`).
    NotObserved,
}

impl WorkPart {
    /// Every part, in the order the output lists them.
    pub const ALL: [WorkPart; 7] = [
        WorkPart::State(OutcomeState::Yield),
        WorkPart::State(OutcomeState::Loss),
        WorkPart::State(OutcomeState::Pending),
        WorkPart::State(OutcomeState::Unknown),
        WorkPart::Mixed,
        WorkPart::NoLink,
        WorkPart::NotObserved,
    ];
}

/// The part of a call under the unit `work`: the part of the piece of work its
/// place is in, or why it is in none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ByWorkPart {
    /// Its place is in a piece of work, which has this part.
    Work(WorkPart),
    /// Its place is in no piece of work, for this reason.
    Outside(CallOutside),
}

/// A call's key in [`WorkOutcomes::parts`]: the part of its piece of work, in
/// the tie of its place, or the reason it is in none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ByWorkSlot {
    /// In a piece of work of this part, tied to it by `tie`
    /// ([`crate::domain::work::PlacedBy::tie`]).
    Work {
        /// The part of the piece of work.
        part: WorkPart,
        /// The tie of the call's place.
        tie: Tie,
    },
    /// In no piece of work, for this reason.
    Outside(CallOutside),
}

impl ByWorkSlot {
    /// The part, without the tie.
    pub fn part(self) -> ByWorkPart {
        match self {
            ByWorkSlot::Work { part, .. } => ByWorkPart::Work(part),
            ByWorkSlot::Outside(reason) => ByWorkPart::Outside(reason),
        }
    }
}

/// The commits no counted link places that a work placement names and whose
/// own chain holds something under the switch: the one entrance that says
/// which commits are placed with no link (ADR-114). A judgement and a read
/// with no definition both take them from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedOnly<'a>(Vec<(&'a CommitHash, OwnPlace<'a>)>);

impl<'a> PlacedOnly<'a> {
    /// Each commit a work placement of `places` names that is not in
    /// `linked` (the commits the caller's account settles as linked), with
    /// its own place under `estimates` (`PlaceFacts::own_place`); a commit
    /// whose chain holds nothing under the switch (no placement that acts, or
    /// a withdraw last) is not among them.
    pub fn of(
        places: &'a PlaceFacts,
        linked: &BTreeSet<&CommitHash>,
        estimates: EvidencePolicy,
    ) -> Self {
        Self(
            places
                .placed_commits()
                .filter(|commit| !linked.contains(*commit))
                .filter_map(|commit| {
                    places
                        .own_place(commit, estimates)
                        .map(|place| (commit, place))
                })
                .collect(),
        )
    }

    /// The commits, in the order of the commits.
    pub fn commits(&self) -> impl Iterator<Item = &'a CommitHash> + '_ {
        self.0.iter().map(|(commit, _)| *commit)
    }

    /// Each commit with its own place, in the order of the commits.
    pub fn iter(&self) -> impl Iterator<Item = (&'a CommitHash, OwnPlace<'a>)> + '_ {
        self.0.iter().copied()
    }

    /// The own place of `commit`, when it is one of them.
    fn place_of(&self, commit: &CommitHash) -> Option<OwnPlace<'a>> {
        self.0
            .iter()
            .find(|(placed, _)| *placed == commit)
            .map(|(_, place)| *place)
    }

    /// How many commits a work placement of `places` names that are not in
    /// `linked` (the same commits [`PlacedOnly::of`] reads) a definition that
    /// excludes estimates passed over: their own place read with estimates
    /// counted and read with them excluded differ on the axis of work
    /// (`passed_over`). A chain that holds nothing is in no piece of work.
    fn passed_over(places: &PlaceFacts, linked: &BTreeSet<&CommitHash>) -> u64 {
        fn own<'p>(
            places: &'p PlaceFacts,
            commit: &'p CommitHash,
            estimates: EvidencePolicy,
        ) -> OnWork<'p> {
            places
                .own_place(commit, estimates)
                .and_then(|place| commit_on_work(place.work()))
        }
        places
            .placed_commits()
            .filter(|commit| !linked.contains(*commit))
            .filter(|commit| {
                passed_over(
                    own(places, commit, EvidencePolicy::WithEstimates),
                    own(places, commit, EvidencePolicy::RecordsOnly),
                )
            })
            .fold(0, |number: u64, _| number.saturating_add(1))
    }
}

/// What a definition that excludes estimates passed over under the unit
/// `work`: the commits and the calls that a work placement of basis
/// `estimate` would put in another piece of work, in one where the switch
/// leaves them in none, or in none where the switch puts them in one, had
/// the definition counted estimates (REQ-11, REQ-40; ADR-117). Made by
/// [`WorkOutcomes`] alone; nothing it holds is a part of any figure there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstimatesPassedOver {
    /// Linked commits (the account's units) passed over.
    linked: u64,
    /// Commits a work placement names, with no counted link, passed over:
    /// the commits a reader of transcripts sends, which are on no line
    /// under `excluded` (ADR-114).
    unlinked: u64,
    /// The calls of the range passed over, summed under one key.
    calls: CallSplit<()>,
}

impl EstimatesPassedOver {
    /// How many linked commits were passed over.
    pub fn linked(&self) -> u64 {
        self.linked
    }

    /// How many commits with no counted link were passed over.
    pub fn unlinked(&self) -> u64 {
        self.unlinked
    }

    /// The figures of the calls passed over.
    pub fn calls(&self) -> ScopeView<'_> {
        self.calls.part(())
    }

    /// Whether anything was passed over: a commit of either kind or a call.
    pub fn any(&self) -> bool {
        self.linked > 0 || self.unlinked > 0 || self.calls().totals().calls() > 0
    }
}

/// A place on the axis of work alone: the piece of work, or none. The tie,
/// the basis, what placed it, `late` and the reason outside are not part of
/// it (ADR-117).
type OnWork<'a> = Option<&'a WorkId>;

/// A commit's place on the axis of work.
fn commit_on_work(work: CommitWork<'_>) -> OnWork<'_> {
    match work {
        CommitWork::In { work, .. } => Some(work),
        CommitWork::Outside(_) => None,
    }
}

/// A call's place on the axis of work: `In` gives its work, every other
/// variant none.
fn call_on_work(work: CallWork<'_>) -> OnWork<'_> {
    match work {
        CallWork::In { work, .. } => Some(work),
        CallWork::Outside(_)
        | CallWork::RunStopped(_)
        | CallWork::NoPrompt(_)
        | CallWork::PlacedNone(_)
        | CallWork::PlacementBroken(_) => None,
    }
}

/// Whether the switch passed a place over: read with estimates counted
/// (`counted`) it is in another piece of work than under the switch
/// (`under`), or in one where the switch leaves it in none, or the reverse.
/// Two places outside, for any reasons, are not passed over. The one
/// comparison of the linked commits, the commits with no counted link and the
/// calls.
fn passed_over(counted: OnWork<'_>, under: OnWork<'_>) -> bool {
    counted != under
}

/// A commit and its place on the axis of work: what a judged commit and a
/// commit only linked or only placed are both placed by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacedCommit<'a> {
    /// A commit a counted link places.
    Linked {
        /// The commit.
        commit: &'a CommitHash,
        /// The strength of its link.
        link: Strength,
        /// The tool calls that made it ([`Makers::of`]).
        makers: Makers<'a>,
        /// Its place ([`PlaceFacts::place_of_linked_commit`]).
        place: LinkedPlace<'a>,
    },
    /// A commit no counted link places, by its own chain ([`PlacedOnly`]).
    Placed {
        /// The commit.
        commit: &'a CommitHash,
        /// Its own place.
        place: OwnPlace<'a>,
    },
}

impl<'a> PlacedCommit<'a> {
    /// `commit`, linked as `made` says, placed by `places`: its makers are
    /// [`Makers::of`] the link, with the link's own run, and its place
    /// [`PlaceFacts::place_of_linked_commit`], read under `estimates`. The
    /// one entrance from a link to the place of its commit (ADR-111,
    /// ADR-114).
    pub fn of(
        commit: &'a CommitHash,
        made: &MadeLink<'a>,
        places: &'a PlaceFacts,
        estimates: EvidencePolicy,
    ) -> Self {
        let (link, makers, place) = linked_place(commit, made, places, estimates);
        PlacedCommit::Linked {
            commit,
            link,
            makers,
            place,
        }
    }

    /// The commit.
    pub fn commit(&self) -> &'a CommitHash {
        match self {
            PlacedCommit::Linked { commit, .. } | PlacedCommit::Placed { commit, .. } => commit,
        }
    }

    /// Where it stands.
    pub fn work(&self) -> CommitWork<'a> {
        match self {
            PlacedCommit::Linked { place, .. } => place.work(),
            PlacedCommit::Placed { place, .. } => place.work(),
        }
    }
}

/// The one way from a link to the place of its commit, for
/// [`PlacedCommit::of`] and a judged commit alike: its strength, its makers
/// ([`Makers::of`] the link, with the link's own run) and its place
/// ([`PlaceFacts::place_of_linked_commit`]) under `estimates`.
fn linked_place<'a>(
    commit: &'a CommitHash,
    made: &MadeLink<'a>,
    places: &'a PlaceFacts,
    estimates: EvidencePolicy,
) -> (Strength, Makers<'a>, LinkedPlace<'a>) {
    let makers = Makers::of(made);
    let place = places.place_of_linked_commit(commit, &makers, estimates);
    (made.strength(), makers, place)
}

/// Each commit a link account settles as linked, placed by
/// [`PlacedCommit::of`], in the order of the account's commits, then each
/// commit of [`PlacedOnly`]: what is placed when no definition judges the
/// commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitPlaces<'a>(Vec<PlacedCommit<'a>>);

impl<'a> CommitPlaces<'a> {
    /// The commits `account` settles as linked, each placed by `places`, and
    /// the commits a placement places with no counted link; a commit settled
    /// as not linked and placed by nothing is not among them. No definition
    /// judges them, so no switch passes a placement over: every placement
    /// that holds is read ([`EvidencePolicy::WithEstimates`]), and the tie
    /// says which are an estimate's.
    pub fn of(account: &'a LinkAccount, places: &'a PlaceFacts) -> Self {
        let mut linked = BTreeSet::new();
        let mut placed: Vec<PlacedCommit<'a>> = account
            .commits()
            .filter_map(|judged| match judged.settled().settles() {
                Settles::Linked(made) => {
                    linked.insert(judged.commit());
                    Some(PlacedCommit::of(
                        judged.commit(),
                        &made,
                        places,
                        EvidencePolicy::WithEstimates,
                    ))
                }
                Settles::Unlinked(_) => None,
            })
            .collect();
        let only = PlacedOnly::of(places, &linked, EvidencePolicy::WithEstimates);
        placed.extend(
            only.iter()
                .map(|(commit, place)| PlacedCommit::Placed { commit, place }),
        );
        Self(placed)
    }

    /// Each placed commit: the linked in the order of the account's commits,
    /// then those placed with no link, in the order of the commits.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &PlacedCommit<'a>> {
        self.0.iter()
    }
}

/// A judged commit and where it stands: the two kinds hold their own fields,
/// so a linked commit cannot hold a place only a placement gives (ADR-114).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JudgedCommit<'a> {
    /// A commit a counted link places.
    Linked {
        /// The commit as the account judged it: its link and its state.
        unit: &'a JudgedUnit,
        /// The strength of its link.
        link: Strength,
        /// The tool calls that made it ([`Makers::of`]).
        makers: Makers<'a>,
        /// Its place ([`PlaceFacts::place_of_linked_commit`]).
        place: LinkedPlace<'a>,
    },
    /// A commit no counted link places, placed by its own chain.
    Placed {
        /// The commit as the account judged it
        /// ([`OutcomeAccount::judge_placed`]).
        commit: &'a JudgedPlaced,
        /// Its own place.
        place: OwnPlace<'a>,
    },
}

impl<'a> JudgedCommit<'a> {
    /// The commit.
    pub fn commit(&self) -> &'a CommitHash {
        match self {
            JudgedCommit::Linked { unit, .. } => unit.commit(),
            JudgedCommit::Placed { commit, .. } => commit.commit(),
        }
    }

    /// Its state and what it rests on.
    pub fn verdict(&self) -> &'a Verdict {
        match self {
            JudgedCommit::Linked { unit, .. } => unit.verdict(),
            JudgedCommit::Placed { commit, .. } => commit.verdict(),
        }
    }

    /// Where it stands.
    pub fn work(&self) -> CommitWork<'a> {
        match self {
            JudgedCommit::Linked { place, .. } => place.work(),
            JudgedCommit::Placed { place, .. } => place.work(),
        }
    }

    /// Whether it counts in the part of its piece of work: whether its place
    /// is in one, worked out from the place and held nowhere else. Its link
    /// and its place were read under the definition's switch, so what the
    /// switch leaves out is in no place to count.
    pub fn counted(&self) -> bool {
        matches!(self.work(), CommitWork::In { .. })
    }
}

/// A piece of work in which a commit is placed, with its part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JudgedWork<'a> {
    work: &'a WorkId,
    part: WorkPart,
}

impl<'a> JudgedWork<'a> {
    /// The piece of work.
    pub fn work(&self) -> &'a WorkId {
        self.work
    }

    /// Its part: a state or `mixed`.
    pub fn part(&self) -> WorkPart {
        self.part
    }
}

/// What came of each piece of work under a definition of unit `work`, and the
/// calls of the range split by the part of their piece of work (ADR-111).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkOutcomes<'a> {
    /// The account every commit and call here was judged in: the one range.
    account: &'a OutcomeAccount,
    places: &'a PlaceFacts,
    /// The definition's switch, which every place here is read under.
    estimates: EvidencePolicy,
    commits: Vec<JudgedCommit<'a>>,
    works: BTreeMap<&'a WorkId, JudgedWork<'a>>,
    /// The pieces of work a commit sighting of a tool call placed in them is
    /// kept for: what tells `no_link` from `not_observed`.
    sighted: BTreeSet<WorkId>,
    parts: CallSplit<ByWorkSlot>,
    /// The same calls by piece of work and tie, read as `parts` reads them.
    ties: CallSplit<TieSlot<'a>>,
    /// The pieces of work a call of the range is in, read as `parts` reads
    /// them.
    called: BTreeSet<&'a WorkId>,
    /// What the switch passed over; none when the definition counts
    /// estimates.
    passed_over: Option<EstimatesPassedOver>,
}

/// The states of the commits placed in one piece of work: the first, and
/// whether another differs from it. Held only for a piece of work a commit is
/// placed in, so it always has a state.
struct Gathered {
    first: OutcomeState,
    mixed: bool,
}

impl<'a> WorkOutcomes<'a> {
    /// Places each commit `account` judged, gives each piece of work its part,
    /// and splits the calls of the account's range by the part of their piece
    /// of work, priced as `pricing` says.
    ///
    /// `places` and `sightings` are the whole ledger's: the facts a place is
    /// decided from, and every commit sighting.
    ///
    /// The core's own: `account` must cover every session, since a piece of
    /// work spans sessions (ADR-111). The use cases refuse a range of one
    /// session under the unit `work` before they read anything, and reach
    /// this only through their own entrances.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    pub(crate) fn of(
        account: &'a OutcomeAccount,
        places: &'a PlaceFacts,
        sightings: &KeptSightings,
        pricing: &Pricing<'_>,
    ) -> Result<Self, TotalsError> {
        let policy = account.estimates();
        let excluded = policy == EvidencePolicy::RecordsOnly;
        let mut commits = Vec::new();
        let mut linked_passed: u64 = 0;
        for unit in account.units() {
            let (link, makers, place) = linked_place(unit.commit(), &unit.made(), places, policy);
            // With estimates excluded, the same commit with the same makers
            // (its link is the switch's, not counted here) read with
            // estimates counted.
            if excluded {
                let counted = places.place_of_linked_commit(
                    unit.commit(),
                    &makers,
                    EvidencePolicy::WithEstimates,
                );
                if passed_over(commit_on_work(counted.work()), commit_on_work(place.work())) {
                    linked_passed = linked_passed.saturating_add(1);
                }
            }
            commits.push(JudgedCommit::Linked {
                unit,
                link,
                makers,
                place,
            });
        }
        // The commits placed with no link, judged by `judge_placed` from the
        // same entrance (PlacedOnly); each holds its own place under the
        // switch.
        let linked = account.linked();
        let only = PlacedOnly::of(places, &linked, policy);
        for judged in account
            .placed()
            .map(PlacedCommits::units)
            .unwrap_or_default()
        {
            if let Some(place) = only.place_of(judged.commit()) {
                commits.push(JudgedCommit::Placed {
                    commit: judged,
                    place,
                });
            }
        }
        let mut gathered: BTreeMap<&'a WorkId, Gathered> = BTreeMap::new();
        for judged in &commits {
            // The link was made and the place read under the switch: a commit
            // placed in a piece of work counts (see the invariants).
            if let CommitWork::In { work, .. } = judged.work() {
                let state = judged.verdict().state();
                gathered
                    .entry(work)
                    .and_modify(|held| held.mixed |= held.first != state)
                    .or_insert(Gathered {
                        first: state,
                        mixed: false,
                    });
            }
        }
        let works: BTreeMap<&'a WorkId, JudgedWork<'a>> = gathered
            .into_iter()
            .map(|(work, held)| {
                (
                    work,
                    JudgedWork {
                        work,
                        part: held.part(),
                    },
                )
            })
            .collect();
        let sighted = sighted_works(places, sightings, policy);
        // The place of each call of the range, read once under the switch: the
        // parts, the ties of each piece of work and the pieces of work with a
        // call are all summed from this one reading. With estimates excluded
        // the same place is also read with them counted, to tell the calls
        // the switch passed over.
        let mut sides: Vec<(&'a Call, CallSide<'a>)> = Vec::new();
        let mut calls_passed: Vec<&'a Call> = Vec::new();
        for call in account.range_calls().iter() {
            let place = places.place_of(call);
            let under = place.work_under(policy);
            if excluded && passed_over(call_on_work(place.work()), call_on_work(under)) {
                calls_passed.push(call);
            }
            sides.push((call, CallOutside::in_or_out(under)));
        }
        let parts = Totals::split_placed(
            sides
                .iter()
                .map(|(call, side)| (*call, slot_of(&works, &sighted, *side))),
            pricing,
        )?;
        let ties = Totals::split_placed(
            sides.iter().map(|(call, side)| (*call, tie_slot_of(*side))),
            pricing,
        )?;
        let called = sides
            .iter()
            .filter_map(|(_, side)| (*side).ok().map(|(work, _)| work))
            .collect();
        let passed_over = if excluded {
            Some(EstimatesPassedOver {
                linked: linked_passed,
                unlinked: PlacedOnly::passed_over(places, &linked),
                calls: Totals::split_placed(
                    calls_passed.into_iter().map(|call| (call, ())),
                    pricing,
                )?,
            })
        } else {
            None
        };
        Ok(Self {
            account,
            places,
            estimates: policy,
            commits,
            works,
            sighted,
            parts,
            ties,
            called,
            passed_over,
        })
    }

    /// The account these outcomes were worked out from: its commits are the
    /// ones judged here, and its range the calls split here, so a reader of
    /// both reads one range.
    pub fn account(&self) -> &'a OutcomeAccount {
        self.account
    }

    /// What the definition's switch passed over; `None` when the definition
    /// counts estimates, since nothing is passed over then.
    pub fn passed_over(&self) -> Option<&EstimatesPassedOver> {
        self.passed_over.as_ref()
    }

    /// The part of `work`: also of a piece of work no commit and no call of the
    /// range is in.
    pub fn part_of(&self, work: &WorkId) -> WorkPart {
        part_in(&self.works, &self.sighted, work)
    }

    /// The part of the piece of work `call`'s place is in, or why it is in
    /// none: the part [`WorkOutcomes::parts`] sums the call in, without its
    /// tie.
    pub fn outcome_of_call(&self, call: &Call) -> ByWorkPart {
        self.slot_of_call(call).part()
    }

    /// The part `call` is summed in, with the tie of its place.
    pub fn slot_of_call(&self, call: &Call) -> ByWorkSlot {
        slot_in(
            &self.works,
            &self.sighted,
            self.places,
            self.estimates,
            call,
        )
    }

    /// Each judged commit, in the order of the account's commits.
    pub fn commits(&self) -> impl ExactSizeIterator<Item = &JudgedCommit<'a>> {
        self.commits.iter()
    }

    /// The pieces of work in which a commit is placed, by id.
    pub fn works(&self) -> impl ExactSizeIterator<Item = &JudgedWork<'a>> {
        self.works.values()
    }

    /// The judged commits placed in `work`, in the order of the account's
    /// commits.
    pub fn commits_in<'s>(
        &'s self,
        work: &'s WorkId,
    ) -> impl Iterator<Item = &'s JudgedCommit<'a>> + 's {
        self.commits
            .iter()
            .filter(move |judged| match judged.work() {
                CommitWork::In { work: placed, .. } => *placed == *work,
                CommitWork::Outside(_) => false,
            })
    }

    /// The calls of the range split by the part of their piece of work, each
    /// in the tie of its place; the parts add up to the range.
    pub fn parts(&self) -> &CallSplit<ByWorkSlot> {
        &self.parts
    }

    /// The same calls by piece of work and tie, each call's place read as
    /// [`WorkOutcomes::parts`] reads it (under the definition's switch): the
    /// ties of the pieces of work of one part add up to that part, and a
    /// call in no work is under [`TieSlot::NoPrompt`] when its reason is
    /// [`CallOutside::NoPrompt`] and under [`TieSlot::Outside`] otherwise.
    /// Under a definition that counts estimates these are the sums of
    /// [`crate::domain::work::WorkPlaces::split_ties`] for the same range;
    /// under one that excludes them they can differ.
    pub fn split_ties(&self) -> &CallSplit<TieSlot<'a>> {
        &self.ties
    }

    /// The pieces of work a call of the range is in, read as
    /// [`WorkOutcomes::split_ties`] reads it, by id.
    pub fn called_works(&self) -> impl ExactSizeIterator<Item = &'a WorkId> + '_ {
        self.called.iter().copied()
    }
}

impl Gathered {
    /// The part of a piece of work in which a commit is placed: the one place
    /// it is worked out from its commits.
    fn part(&self) -> WorkPart {
        if self.mixed {
            WorkPart::Mixed
        } else {
            WorkPart::State(self.first)
        }
    }
}

/// The part of `work`: that of its placed commits when it has any, and
/// otherwise `no_link` or `not_observed` by its sightings.
fn part_in(
    works: &BTreeMap<&WorkId, JudgedWork<'_>>,
    sighted: &BTreeSet<WorkId>,
    work: &WorkId,
) -> WorkPart {
    match works.get(work) {
        Some(judged) => judged.part,
        None if sighted.contains(work) => WorkPart::NoLink,
        None => WorkPart::NotObserved,
    }
}

/// The slot of `call`: the part of the piece of work its place is in, with
/// the tie of the place, or the reason it is in none. The place is read under
/// the definition's switch `estimates`, as a commit's makers and a commit
/// sighting are ([`crate::domain::place::CallPlace::work_under`]): one
/// judgement reads the place of one prompt one way.
fn slot_in(
    works: &BTreeMap<&WorkId, JudgedWork<'_>>,
    sighted: &BTreeSet<WorkId>,
    places: &PlaceFacts,
    estimates: EvidencePolicy,
    call: &Call,
) -> ByWorkSlot {
    slot_of(works, sighted, side_of(places, estimates, call))
}

/// A call's place read as in a piece of work, with its tie, or in none, with
/// the reason.
type CallSide<'a> = Result<(&'a WorkId, Tie), CallOutside>;

/// The place of `call` under the definition's switch `estimates`
/// ([`crate::domain::place::CallPlace::work_under`]): the one reading every
/// split of [`WorkOutcomes`] is made from.
fn side_of<'a>(places: &'a PlaceFacts, estimates: EvidencePolicy, call: &'a Call) -> CallSide<'a> {
    CallOutside::in_or_out(places.place_of(call).work_under(estimates))
}

/// The slot of a call whose place is read as `side`.
fn slot_of(
    works: &BTreeMap<&WorkId, JudgedWork<'_>>,
    sighted: &BTreeSet<WorkId>,
    side: CallSide<'_>,
) -> ByWorkSlot {
    match side {
        Ok((work, tie)) => ByWorkSlot::Work {
            part: part_in(works, sighted, work),
            tie,
        },
        Err(reason) => ByWorkSlot::Outside(reason),
    }
}

/// The part of [`WorkOutcomes::split_ties`] a call whose place is read as
/// `side` is summed in.
fn tie_slot_of(side: CallSide<'_>) -> TieSlot<'_> {
    match side {
        Ok((work, tie)) => TieSlot::In { work, tie },
        Err(CallOutside::NoPrompt(_)) => TieSlot::NoPrompt,
        Err(
            CallOutside::Outside(_)
            | CallOutside::RunStopped(_)
            | CallOutside::PlacedNone(_)
            | CallOutside::PlacementBroken(_),
        ) => TieSlot::Outside,
    }
}

/// The pieces of work a kept commit sighting of a tool call is placed in: each
/// sighting with the id of its call, through
/// [`PlaceFacts::place_of_tool_call`] with the run the hook named, read under
/// the definition's switch `estimates` as a commit's makers are
/// ([`crate::domain::place::CallPlace::work_under`]).
fn sighted_works(
    places: &PlaceFacts,
    sightings: &KeptSightings,
    estimates: EvidencePolicy,
) -> BTreeSet<WorkId> {
    let mut sighted = BTreeSet::new();
    for claimed in sightings.iter() {
        let sighting = claimed.kept().sighting();
        let SightingName::Identified(key) = sighting.name() else {
            continue;
        };
        let run = sighting.content().run();
        if let CallWork::In { work, .. } = places
            .place_of_tool_call(&key, run.place())
            .work_under(estimates)
        {
            sighted.insert(work.clone());
        }
    }
    sighted
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::call::{Calls, Received};
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::ids::{AgentId, MethodId, PromptId, SessionId, WriterName};
    use crate::domain::instruction::{Answers, CallInstructions};
    use crate::domain::kind::EventKind;
    use crate::domain::link::correction::{
        Correction, CorrectionKey, Corrections, KeptCorrection, Says,
    };
    use crate::domain::link::links::fixtures::{
        adding, agent_run, gained, identified, kept_at_three, kept_sightings, seen, seen_agent,
        session, spans, spans_from, succeeded, tool, unidentified,
    };
    use crate::domain::link::sighting::{CallEnd, CallKey, CallSpan, SightingContent};
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{Parent, SeenPlace};
    use crate::domain::outcome::{
        Answer, Condition, Definition, DefinitionDigest, DefinitionId, DefinitionRef,
        DefinitionVersion, Presence, RefName, RefTarget, Rule, Unit, UnknownReason,
    };
    use crate::domain::place::{Beside, CommitOutside, CommitReason, LinkedDecided};
    use crate::domain::placement::{
        Basis as PlacementBasis, Grounds, KeptPlacement, Placement, PlacementContent, PlacementKey,
        PlacementSays, PlacementSubject, Placements,
    };
    use crate::domain::price::TableDate;
    use crate::domain::prompt::{PromptRef, PromptSubmission, Submissions};
    use crate::domain::tie::{
        CarriedPrompt, Kept, RunStarts, StartedBy, TiedCall, ToolCallRecords, ToolCallTie,
        ToolUseRun, TranscriptToolUse,
    };
    use crate::domain::time::Timestamp;
    use crate::domain::uncounted::Damaged;
    use crate::domain::work::{OutsideWork, PromptStamp, StampSource, Stamped, Stamps};

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn prompt(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid")
    }

    fn key(id: &str) -> CallKey {
        CallKey::new(session("s1"), tool(id))
    }

    /// The facts a test places tool calls and calls with, all of session s1:
    /// prompts stamped with work, the hook's ties of the main run's tool
    /// calls, the tool uses of a subagent's file, the starts of subagents'
    /// runs and the work placements of prompts.
    #[derive(Clone, Default)]
    struct Facts {
        stamps: Vec<(&'static str, &'static str)>,
        ties: Vec<ToolCallTie>,
        uses: Vec<TranscriptToolUse>,
        starts: Vec<((SessionId, AgentId), StartedBy)>,
        placements: Vec<KeptPlacement>,
        /// Subjects under whose name a file could not be read.
        unread: BTreeSet<PlacementSubject>,
    }

    impl Facts {
        /// Prompt `prompt_text` is stamped with `work_text`.
        fn stamp(mut self, prompt_text: &'static str, work_text: &'static str) -> Self {
            self.stamps.push((prompt_text, work_text));
            self
        }

        /// The tool call `id` of the main run, made in `prompt_text`, by the
        /// hook's tie.
        fn tool_call(mut self, id: &str, tool_kind: TiedCall, prompt_text: &str) -> Self {
            self.ties.push(ToolCallTie::new(
                key(id),
                SeenPlace::Main,
                tool_kind,
                CarriedPrompt::Carried(prompt(prompt_text)),
            ));
            self
        }

        /// A Bash tool call `id` of the main run, made in `prompt_text`.
        fn bash(self, id: &str, prompt_text: &str) -> Self {
            self.tool_call(id, TiedCall::Bash, prompt_text)
        }

        /// The run of `run` was started by the main run's tool call `by`, made
        /// in `prompt_text`.
        fn started(mut self, run: &str, by: &str, prompt_text: &str) -> Self {
            self.starts.push((
                (session("s1"), agent(run)),
                StartedBy::ToolCall {
                    tool_call: tool(by),
                    parent: Parent::Main,
                },
            ));
            self.tool_call(by, TiedCall::SubagentStart, prompt_text)
        }

        /// A Bash tool call `id` in the file of `run`, on a line that answers
        /// the run's opening instruction.
        fn agent_bash(mut self, id: &str, run: &str) -> Self {
            self.uses.push(TranscriptToolUse::new(
                key(id),
                TiedCall::Bash,
                ToolUseRun::Agent {
                    agent: agent(run),
                    answers: Answers::Opening,
                },
            ));
            self
        }

        /// A placement of basis estimate puts prompt `prompt_text` in
        /// `work_text`.
        fn estimate(self, prompt_text: &str, work_text: &str) -> Self {
            self.placed(
                prompt_text,
                PlacementSays::Work(work(work_text)),
                PlacementBasis::Estimate,
            )
        }

        /// A placement of `basis` says `says` of prompt `prompt_text`, after
        /// the last one of that prompt; an estimate names a method, the
        /// others none.
        fn placed(self, prompt_text: &str, says: PlacementSays, basis: PlacementBasis) -> Self {
            let subject =
                PlacementSubject::Prompt(PromptRef::new(session("s1"), prompt(prompt_text)));
            self.placed_subject(subject, says, basis)
        }

        /// A placement of `basis` says `says` of commit `byte` (ADR-114),
        /// after the last one of that commit.
        fn commit_placed(self, byte: u8, says: PlacementSays, basis: PlacementBasis) -> Self {
            self.placed_subject(PlacementSubject::Commit(commit(byte)), says, basis)
        }

        /// A file under the name of commit `byte` could not be read.
        fn commit_unread(mut self, byte: u8) -> Self {
            self.unread.insert(PlacementSubject::Commit(commit(byte)));
            self
        }

        fn placed_subject(
            mut self,
            subject: PlacementSubject,
            says: PlacementSays,
            basis: PlacementBasis,
        ) -> Self {
            let number = u8::try_from(self.placements.len() + 1).expect("few placements");
            let method = match basis {
                PlacementBasis::Estimate => Some(MethodId::try_from("window/1").expect("valid")),
                PlacementBasis::Stated | PlacementBasis::Test => None,
            };
            let after = self
                .placements
                .iter()
                .rev()
                .find(|kept| kept.placement().subject() == &subject)
                .map(|kept| *kept.key());
            let content = PlacementContent::new(
                subject,
                says,
                Grounds::of(basis, method).expect("an estimate names its method"),
                WriterName::try_from("reader").expect("valid"),
            );
            self.placements.push(KeptPlacement::new(
                PlacementKey::from_sha256(&[number; 32]),
                Placement::new(
                    content,
                    after,
                    None,
                    None,
                    Timestamp::from_unix_nanos(1_000),
                    None,
                ),
            ));
            self
        }

        /// The same facts with every placement of basis estimate dropped: the
        /// others kept in their order, each after the last one kept of its
        /// subject, so a chain stays one.
        fn without_estimates(mut self) -> Self {
            let placements = std::mem::take(&mut self.placements);
            placements
                .iter()
                .map(KeptPlacement::placement)
                .filter(|placement| placement.basis() != PlacementBasis::Estimate)
                .fold(self, |facts, placement| {
                    facts.placed_subject(
                        placement.subject().clone(),
                        placement.says().clone(),
                        placement.basis(),
                    )
                })
        }

        fn build(self) -> PlaceFacts {
            let prompts = || {
                self.stamps
                    .iter()
                    .map(|(p, _)| PromptRef::new(session("s1"), prompt(p)))
            };
            let stamps = Stamps::new(self.stamps.iter().map(|(p, w)| {
                PromptStamp::new(
                    PromptRef::new(session("s1"), prompt(p)),
                    Stamped::work(work(w), BTreeSet::from([StampSource::Variable]))
                        .expect("a source"),
                )
            }));
            let submissions = Submissions::new(prompts().map(PromptSubmission::new));
            PlaceFacts::new(
                submissions,
                stamps,
                ToolCallRecords::new(
                    self.ties,
                    Vec::<ToolCallTie>::new(),
                    self.uses,
                    Vec::<TranscriptToolUse>::new(),
                ),
                RunStarts::new(Kept::new(self.starts, Vec::<(SessionId, AgentId)>::new())),
                CallInstructions::default(),
                Placements::new(self.placements, self.unread),
                crate::domain::place::ToolMarks::default(),
                Damaged::default(),
            )
        }
    }

    /// The calls of session s1, each made of a spec.
    fn calls_of(specs: Vec<FactSpec>) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated));
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    /// Calls of the main run of s1: r1 in prompt p1, r2 in p2, and r3 in p9,
    /// a prompt no hook saw.
    fn main_calls() -> Calls {
        calls_of(vec![
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p2"),
            FactSpec::event("r3").prompt("p9"),
        ])
    }

    /// Prompt p1 is in work A and p2 in work B.
    fn two_works() -> Facts {
        Facts::default().stamp("p1", "A").stamp("p2", "B")
    }

    fn definition(unit: Unit, estimates: EvidencePolicy) -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            unit,
            estimates,
            vec![Rule::new(
                Condition::Reachable(RefTarget::Exact(
                    RefName::try_from("refs/heads/main").expect("valid"),
                )),
                OutcomeState::Yield,
            )],
            OutcomeState::Loss,
        )
        .expect("rows")
    }

    /// The account of `calls` and `sightings` under a definition of unit
    /// `work`: every commit is in the repository, and reachable from main
    /// (a yield) unless it is one of `lost` (a loss).
    fn account(
        calls: Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
        estimates: EvidencePolicy,
        lost: &[u8],
    ) -> OutcomeAccount {
        account_of(
            calls,
            sightings,
            corrections,
            &definition(Unit::Work, estimates),
            lost,
        )
    }

    fn account_of(
        calls: Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
        definition: &Definition,
        lost: &[u8],
    ) -> OutcomeAccount {
        let lost: Vec<CommitHash> = lost.iter().map(|byte| commit(*byte)).collect();
        OutcomeAccount::of(
            calls,
            sightings,
            corrections,
            definition,
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            |_| Presence::Present,
            |hash, _| {
                if lost.contains(hash) {
                    Answer::DoesNotHold
                } else {
                    Answer::Holds(Strength::Record)
                }
            },
        )
        .expect("fits")
    }

    /// The judged commit `byte`.
    fn judged<'o, 'a>(outcomes: &'o WorkOutcomes<'a>, byte: u8) -> &'o JudgedCommit<'a> {
        outcomes
            .commits()
            .find(|judged| judged.commit() == &commit(byte))
            .expect("the commit is judged")
    }

    /// The ids of the tool calls that made `judged`, in the order of the
    /// sightings.
    fn made_by(judged: &JudgedCommit<'_>) -> Vec<String> {
        linked(judged)
            .makers()
            .iter()
            .map(|maker| maker.maker().key().call().as_str().to_owned())
            .collect()
    }

    /// The account's unit of a linked commit.
    fn unit<'a>(judged: &JudgedCommit<'a>) -> &'a JudgedUnit {
        match judged {
            JudgedCommit::Linked { unit, .. } => unit,
            JudgedCommit::Placed { .. } => panic!("a linked commit"),
        }
    }

    /// The tool calls that made a linked commit.
    fn makers_of<'o, 'a>(judged: &'o JudgedCommit<'a>) -> &'o Makers<'a> {
        match judged {
            JudgedCommit::Linked { makers, .. } => makers,
            JudgedCommit::Placed { .. } => panic!("a linked commit"),
        }
    }

    /// The place of a linked commit.
    fn linked<'o, 'a>(judged: &'o JudgedCommit<'a>) -> &'o LinkedPlace<'a> {
        match judged {
            JudgedCommit::Linked { place, .. } => place,
            JudgedCommit::Placed { .. } => panic!("a linked commit"),
        }
    }

    /// A commit its makers put outside for `reason`, with no placement of its
    /// own that holds.
    fn outside_by_makers(reason: CommitOutside) -> CommitWork<'static> {
        CommitWork::Outside(CommitReason::Makers(reason))
    }

    /// The outcomes under a definition of unit `work` with `estimates`, the
    /// commits placed with no link judged as the use case judges them
    /// (`PlacedOnly::of`, then `judge_placed`); every commit a yield.
    fn outcomes_with_placed<'a>(
        account: &'a mut OutcomeAccount,
        places: &'a PlaceFacts,
        sightings: &KeptSightings,
        estimates: EvidencePolicy,
    ) -> WorkOutcomes<'a> {
        let only = PlacedOnly::of(places, &account.linked(), estimates);
        account.judge_placed(
            &only,
            sightings,
            &definition(Unit::Work, estimates),
            |_| Presence::Present,
            |_, _| Answer::Holds(Strength::Record),
        );
        WorkOutcomes::of(account, places, sightings, &Pricing::NoTable).expect("fits")
    }

    /// The judged commit `byte`, when it is among the commits.
    fn find<'o, 'a>(outcomes: &'o WorkOutcomes<'a>, byte: u8) -> Option<&'o JudgedCommit<'a>> {
        outcomes
            .commits()
            .find(|judged| judged.commit() == &commit(byte))
    }

    /// What decided the place of linked commit `byte`.
    fn decided<'a>(outcomes: &WorkOutcomes<'a>, byte: u8) -> LinkedDecided<'a> {
        *linked(judged(outcomes, byte)).decided()
    }

    /// A call of `id`, made in the main run of s1, whose output printed commit
    /// `byte` and whose span added it to journal 1: a record.
    fn recorded(id: &str, byte: u8) -> SightingContent {
        identified(
            &seen("s1"),
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    /// As [`recorded`], the entry added to journal `journal`: two calls that
    /// both made a commit add it in different journals, so their spans hold
    /// no entry in common (ADR-61).
    fn recorded_in(id: &str, byte: u8, journal: u8) -> SightingContent {
        identified(
            &seen("s1"),
            id,
            succeeded(&[byte]),
            CallSpan::Journals(spans(vec![(journal, gained(vec![made(Some(2), byte)]))])),
        )
    }

    /// A call of `id` that printed commit `byte` and added nothing: `git log`.
    fn printed_only(id: &str, byte: u8) -> SightingContent {
        identified(&seen("s1"), id, succeeded(&[byte]), adding(vec![]))
    }

    /// A call of `id` that printed nothing and whose span added commit `byte`
    /// to journal `journal`: an estimate.
    fn added_only(id: &str, byte: u8, journal: u8) -> SightingContent {
        identified(
            &seen("s1"),
            id,
            succeeded(&[]),
            CallSpan::Journals(spans(vec![(journal, gained(vec![made(Some(2), byte)]))])),
        )
    }

    #[test]
    fn a_commit_is_placed_by_the_call_that_made_it_and_not_by_a_later_call_that_printed_it() {
        let sightings = kept_sightings(vec![recorded("t1", 3), printed_only("t2", 3)]);
        let places = two_works().bash("t1", "p1").bash("t2", "p2").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let three = judged(&outcomes, 3);
        assert_eq!(
            three.work(),
            CommitWork::In {
                work: &work("A"),
                tie: Tie::Record
            }
        );
        assert_eq!(made_by(three), ["t1"]);
        assert!(three.counted());
        assert_eq!(unit(three).link(), Strength::Record);
        assert_eq!(
            outcomes.part_of(&work("A")),
            WorkPart::State(OutcomeState::Yield)
        );
        // t2's sighting is placed in B and no commit is: `no_link`.
        assert_eq!(outcomes.part_of(&work("B")), WorkPart::NoLink);
    }

    #[test]
    fn a_commit_a_failed_call_added_is_placed_by_it_and_not_split_by_a_call_that_printed_it() {
        let failed = identified(
            &seen("s1"),
            "t1",
            CallEnd::Failed,
            adding(vec![made(Some(2), 3)]),
        );
        let sightings = kept_sightings(vec![failed, printed_only("t2", 3)]);
        let places = two_works().bash("t1", "p1").bash("t2", "p2").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let three = judged(&outcomes, 3);
        assert_eq!(unit(three).link(), Strength::Estimate);
        assert_eq!(
            three.work(),
            CommitWork::In {
                work: &work("A"),
                tie: Tie::Record
            }
        );
        assert_eq!(made_by(three), ["t1"]);
    }

    #[test]
    fn a_commit_only_printed_has_no_maker_and_is_counted_in_no_work() {
        let sightings = kept_sightings(vec![printed_only("t2", 3)]);
        let places = two_works().bash("t2", "p2").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let three = judged(&outcomes, 3);
        assert_eq!(makers_of(three), &Makers::NotInSpan);
        assert_eq!(
            three.work(),
            outside_by_makers(CommitOutside::MakerNotInSpan)
        );
        assert!(linked(three).makers().is_empty());
        assert!(!three.counted());
        assert_eq!(outcomes.part_of(&work("B")), WorkPart::NoLink);
    }

    #[test]
    fn a_commit_a_sighting_without_a_call_id_printed_has_no_maker() {
        let sightings = kept_sightings(vec![unidentified(&seen("s1"), succeeded(&[3]))]);
        let places = two_works().build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(
            judged(&outcomes, 3).work(),
            outside_by_makers(CommitOutside::MakerNotInSpan)
        );
        assert_eq!(outcomes.part_of(&work("A")), WorkPart::NotObserved);
    }

    #[test]
    fn a_commit_a_correction_linked_is_outside_with_its_reason() {
        let sightings = kept_sightings(vec![added_only("t1", 4, 1)]);
        let places = two_works().bash("t1", "p1").build();
        let correction = Correction::new(
            commit(4),
            None,
            seen("s2"),
            Says::Made,
            Timestamp::from_unix_nanos(1),
        );
        let corrections = Corrections::new(vec![KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            correction,
        )])
        .expect("one chain");
        let account = account(
            main_calls(),
            &sightings,
            &corrections,
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let four = judged(&outcomes, 4);
        assert_eq!(makers_of(four), &Makers::Correction);
        assert_eq!(
            four.work(),
            outside_by_makers(CommitOutside::LinkedByCorrection)
        );
        // t1's sighting is placed in A, and the commit is not.
        assert_eq!(outcomes.part_of(&work("A")), WorkPart::NoLink);
    }

    #[test]
    fn makers_placed_in_two_pieces_of_work_put_the_commit_outside() {
        let sightings = kept_sightings(vec![added_only("t1", 3, 1), added_only("t2", 3, 2)]);
        let places = two_works().bash("t1", "p1").bash("t2", "p2").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let three = judged(&outcomes, 3);
        assert_eq!(
            three.work(),
            outside_by_makers(CommitOutside::MakersDisagree)
        );
        assert_eq!(made_by(three), ["t1", "t2"]);
        assert_eq!(outcomes.part_of(&work("A")), WorkPart::NoLink);
        assert_eq!(outcomes.part_of(&work("B")), WorkPart::NoLink);
    }

    #[test]
    fn a_maker_whose_tool_use_is_not_seen_puts_the_commit_outside_with_the_call_reason() {
        let sightings = kept_sightings(vec![identified(
            &seen_agent("s1", "a1"),
            "t9",
            succeeded(&[5]),
            adding(vec![made(Some(2), 5)]),
        )]);
        // The run of a1 was started from p1, and its file holds no tool use of
        // t9.
        let places = two_works().started("a1", "t0", "p1").build();
        let calls = calls_of(vec![
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r4").run(agent_run("a1", None)),
        ]);
        let account = account(
            calls,
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(
            judged(&outcomes, 5).work(),
            outside_by_makers(CommitOutside::Maker(CallOutside::RunStopped(
                crate::domain::place::RunStop::ToolCall(
                    crate::domain::place::ToolCallStop::NotSeen
                )
            )))
        );
    }

    #[test]
    fn a_subagent_commit_is_placed_in_the_work_of_the_instruction_its_run_answers() {
        let sightings = kept_sightings(vec![identified(
            &seen_agent("s1", "a1"),
            "t9",
            succeeded(&[5]),
            adding(vec![made(Some(2), 5)]),
        )]);
        let places = two_works()
            .started("a1", "t0", "p2")
            .agent_bash("t9", "a1")
            .build();
        let calls = calls_of(vec![
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r4").run(agent_run("a1", None)),
        ]);
        let account = account(
            calls,
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(
            judged(&outcomes, 5).work(),
            CommitWork::In {
                work: &work("B"),
                tie: Tie::Record
            }
        );
        assert_eq!(
            outcomes.part_of(&work("B")),
            WorkPart::State(OutcomeState::Yield)
        );
    }

    #[test]
    fn an_estimate_places_a_commit_only_when_the_definition_counts_estimates() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        // p1 is stamped A, and a placement of basis estimate puts it in B.
        let places = two_works().bash("t1", "p1").estimate("p1", "B").build();
        let yielded = WorkPart::State(OutcomeState::Yield);
        // Estimates excluded: the estimate's placement decides nothing, and
        // the commit and t1's sighting are read at the stamp's A (REQ-11).
        // Estimates counted: the placement puts them in B, tied by estimate.
        for (estimates, placed_in, tie, a_part, b_part) in [
            (
                EvidencePolicy::RecordsOnly,
                "A",
                Tie::Record,
                yielded,
                WorkPart::NotObserved,
            ),
            (
                EvidencePolicy::WithEstimates,
                "B",
                Tie::Estimate,
                WorkPart::NotObserved,
                yielded,
            ),
        ] {
            let account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                estimates,
                &[],
            );
            let outcomes =
                WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
            let three = judged(&outcomes, 3);
            assert_eq!(unit(three).link(), Strength::Record);
            assert_eq!(
                three.work(),
                CommitWork::In {
                    work: &work(placed_in),
                    tie
                }
            );
            assert!(three.counted());
            assert_eq!(outcomes.part_of(&work("A")), a_part);
            assert_eq!(outcomes.part_of(&work("B")), b_part);
            // The state of the commit is the same under either switch.
            assert_eq!(unit(three).verdict().state(), OutcomeState::Yield);
            // The call of p1 is read as its commit is: its cost is in the part
            // of the work the commit counts in, in the same tie.
            let r1 = account
                .range_calls()
                .iter()
                .find(|call| call.request_id().as_str() == "r1")
                .expect("r1");
            assert_eq!(
                outcomes.slot_of_call(r1),
                ByWorkSlot::Work { part: yielded, tie }
            );
        }
    }

    /// ADR-111: the ties of each piece of work are read as the parts are, so
    /// with estimates excluded a call whose prompt an estimate puts in
    /// another piece of work is summed at its stamp, by record, and the pieces
    /// of work of a part add up to it in each tie.
    #[test]
    fn the_ties_of_each_piece_of_work_are_read_as_the_parts_are() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        // p1 is stamped A, and a placement of basis estimate puts it in B.
        let places = two_works().bash("t1", "p1").estimate("p1", "B").build();
        let yielded = WorkPart::State(OutcomeState::Yield);
        for (estimates, called, tie) in [
            (EvidencePolicy::RecordsOnly, "A", Tie::Record),
            (EvidencePolicy::WithEstimates, "B", Tie::Estimate),
        ] {
            let account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                estimates,
                &[],
            );
            let outcomes =
                WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
            let ids: Vec<&str> = outcomes.called_works().map(WorkId::as_str).collect();
            // r1 of p1 is in `called`; r2 of p2 is in B by its stamp.
            let mut expected = vec![called, "B"];
            expected.sort_unstable();
            expected.dedup();
            assert_eq!(ids, expected, "{estimates:?}");
            let ties = outcomes.split_ties();
            let in_work = |id: &str, tie: Tie| {
                ties.part(TieSlot::In {
                    work: &work(id),
                    tie,
                })
                .totals()
                .calls()
            };
            assert_eq!(in_work(called, tie), 1, "{estimates:?}");
            let other = if called == "A" { "B" } else { "A" };
            if other == "A" {
                assert_eq!(in_work("A", Tie::Record), 0, "{estimates:?}");
                assert_eq!(in_work("A", Tie::Estimate), 0, "{estimates:?}");
            } else {
                // r2 of p2 is in B by its stamp, by record; r1 is not in B.
                assert_eq!(in_work("B", Tie::Record), 1, "{estimates:?}");
                assert_eq!(in_work("B", Tie::Estimate), 0, "{estimates:?}");
            }
            for part in WorkPart::ALL {
                for tie in [Tie::Record, Tie::Estimate] {
                    let rows: u64 = outcomes
                        .called_works()
                        .filter(|id| outcomes.part_of(id) == part)
                        .map(|id| ties.part(TieSlot::In { work: id, tie }).totals().calls())
                        .sum();
                    assert_eq!(
                        rows,
                        outcomes
                            .parts()
                            .part(ByWorkSlot::Work { part, tie })
                            .totals()
                            .calls(),
                        "{estimates:?} {part:?} {tie:?}"
                    );
                }
            }
            assert_eq!(outcomes.part_of(&work(called)), yielded, "{estimates:?}");
            // r3 of p9 is in no piece of work, in either reading.
            assert_eq!(ties.part(TieSlot::Outside).totals().calls(), 1);
            assert_eq!(ties.all().totals().calls(), 3);
        }
    }

    /// REQ-11, ADR-111: with estimates excluded, a `stated` placement still
    /// acts when an estimate follows it on the same prompt; the commit, the
    /// sighting and the call of the prompt are all read at the stated
    /// placement's piece of work, not at the stamp.
    #[test]
    fn a_stated_placement_under_a_later_estimate_still_places_when_estimates_are_excluded() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        // p1 is stamped A; a stated placement puts it in W, and a later
        // estimate in C.
        let places = two_works()
            .bash("t1", "p1")
            .placed("p1", PlacementSays::Work(work("W")), PlacementBasis::Stated)
            .estimate("p1", "C")
            .build();
        let yielded = WorkPart::State(OutcomeState::Yield);
        for (estimates, placed_in, tie) in [
            (EvidencePolicy::RecordsOnly, "W", Tie::Record),
            (EvidencePolicy::WithEstimates, "C", Tie::Estimate),
        ] {
            let account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                estimates,
                &[],
            );
            let outcomes =
                WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
            let three = judged(&outcomes, 3);
            assert_eq!(
                three.work(),
                CommitWork::In {
                    work: &work(placed_in),
                    tie
                },
                "{estimates:?}"
            );
            assert!(three.counted());
            assert_eq!(outcomes.part_of(&work(placed_in)), yielded);
            for other in ["A", "W", "C"].into_iter().filter(|id| *id != placed_in) {
                assert_eq!(
                    outcomes.part_of(&work(other)),
                    WorkPart::NotObserved,
                    "{estimates:?} {other}"
                );
            }
            let r1 = account
                .range_calls()
                .iter()
                .find(|call| call.request_id().as_str() == "r1")
                .expect("r1");
            assert_eq!(
                outcomes.slot_of_call(r1),
                ByWorkSlot::Work { part: yielded, tie }
            );
        }
    }

    #[test]
    fn a_stated_placement_places_a_commit_whether_or_not_estimates_count() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        // p1 is stamped A, and a placement of basis stated puts it in B.
        let places = two_works()
            .bash("t1", "p1")
            .placed("p1", PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        for estimates in EvidencePolicy::ALL {
            let account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                estimates,
                &[],
            );
            let outcomes =
                WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
            let three = judged(&outcomes, 3);
            assert_eq!(
                three.work(),
                CommitWork::In {
                    work: &work("B"),
                    tie: Tie::Record
                }
            );
            assert!(three.counted());
            assert_eq!(
                outcomes.part_of(&work("B")),
                WorkPart::State(OutcomeState::Yield)
            );
            assert_eq!(outcomes.part_of(&work("A")), WorkPart::NotObserved);
        }
    }

    #[test]
    fn makers_by_record_and_by_estimate_in_one_work_tie_the_commit_by_estimate() {
        // t1 and t2 both added commit 3 in their span and printed it: two
        // makers of the record's strength. p1 is stamped A; an estimate puts
        // p2 in A too.
        let sightings = kept_sightings(vec![recorded("t1", 3), recorded_in("t2", 3, 2)]);
        let places = two_works()
            .bash("t1", "p1")
            .bash("t2", "p2")
            .estimate("p2", "A")
            .build();
        // Estimates counted: both makers are in A, one by estimate, so the
        // commit is tied by estimate (ADR-111) and counts.
        let counted = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&counted, &places, &sightings, &Pricing::NoTable).expect("fits");
        let three = judged(&outcomes, 3);
        assert_eq!(made_by(three), ["t1", "t2"]);
        assert_eq!(
            three.work(),
            CommitWork::In {
                work: &work("A"),
                tie: Tie::Estimate
            }
        );
        assert!(three.counted());
        // Estimates excluded: t2 is read at its stamp's B, so the makers stand
        // apart and the commit counts nowhere.
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let three = judged(&outcomes, 3);
        assert_eq!(
            three.work(),
            outside_by_makers(CommitOutside::MakersDisagree)
        );
        assert!(!three.counted());
    }

    #[test]
    fn makers_outside_for_two_reasons_put_the_commit_outside_as_makers_disagree() {
        // t1 has no record of the prompt it was made in: its path stops. t2's
        // prompt is placed in no work by a stated placement.
        let sightings = kept_sightings(vec![recorded("t1", 3), recorded_in("t2", 3, 2)]);
        let places = two_works()
            .bash("t2", "p2")
            .placed("p2", PlacementSays::NoWork, PlacementBasis::Stated)
            .build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(
            judged(&outcomes, 3).work(),
            outside_by_makers(CommitOutside::MakersDisagree)
        );
    }

    #[test]
    fn makers_placed_in_no_work_on_two_bases_disagree() {
        // Both prompts are placed in no work: p1 by a stated placement, p2 by
        // an estimate. Each maker is `placed_none`, of a different basis.
        let sightings = kept_sightings(vec![recorded("t1", 3), recorded_in("t2", 3, 2)]);
        let places = two_works()
            .bash("t1", "p1")
            .bash("t2", "p2")
            .placed("p1", PlacementSays::NoWork, PlacementBasis::Stated)
            .placed("p2", PlacementSays::NoWork, PlacementBasis::Estimate)
            .build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(
            judged(&outcomes, 3).work(),
            outside_by_makers(CommitOutside::MakersDisagree)
        );
        // The same basis twice is one reason.
        let places = two_works()
            .bash("t1", "p1")
            .bash("t2", "p2")
            .placed("p1", PlacementSays::NoWork, PlacementBasis::Stated)
            .placed("p2", PlacementSays::NoWork, PlacementBasis::Stated)
            .build();
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(
            judged(&outcomes, 3).work(),
            outside_by_makers(CommitOutside::Maker(CallOutside::PlacedNone(
                PlacementBasis::Stated
            )))
        );
    }

    #[test]
    fn commits_in_two_states_make_the_work_mixed() {
        let sightings = kept_sightings(vec![
            recorded("t1", 3),
            identified(
                &seen("s1"),
                "t2",
                succeeded(&[4]),
                CallSpan::Journals(spans(vec![(2, gained(vec![made(Some(3), 4)]))])),
            ),
        ]);
        let places = two_works().bash("t1", "p1").bash("t2", "p1").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[4],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(outcomes.part_of(&work("A")), WorkPart::Mixed);
        assert_eq!(outcomes.commits_in(&work("A")).count(), 2);
    }

    #[test]
    fn a_sighting_that_claims_nothing_and_met_a_journal_it_could_not_read_makes_its_work_no_link() {
        // The journal of t1 had a position at its mark and could not be read
        // after the call: the sighting is kept for what it could not read, and
        // claims no commit.
        let unread = CallSpan::Journals(spans_from(vec![(1, kept_at_three())], vec![], vec![]));
        let sightings = kept_sightings(vec![identified(&seen("s1"), "t1", succeeded(&[]), unread)]);
        let places = two_works().bash("t1", "p1").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(outcomes.commits().len(), 0);
        assert_eq!(outcomes.part_of(&work("A")), WorkPart::NoLink);
        assert_eq!(outcomes.part_of(&work("B")), WorkPart::NotObserved);
    }

    #[test]
    fn a_piece_of_work_with_no_sighting_is_not_observed() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        // t5 is a Bash call of p2 the hook tied and kept no sighting of.
        let places = two_works().bash("t1", "p1").bash("t5", "p2").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        assert_eq!(outcomes.part_of(&work("B")), WorkPart::NotObserved);
        assert_eq!(outcomes.part_of(&work("Z")), WorkPart::NotObserved);
    }

    #[test]
    fn each_call_is_in_the_part_of_its_piece_of_work_and_the_parts_add_up_to_the_range() {
        let sightings = kept_sightings(vec![recorded("t1", 3), printed_only("t2", 3)]);
        let places = two_works().bash("t1", "p1").bash("t2", "p2").build();
        let account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let slots: Vec<ByWorkSlot> = account
            .range_calls()
            .iter()
            .map(|call| outcomes.slot_of_call(call))
            .collect();
        let yielded = ByWorkSlot::Work {
            part: WorkPart::State(OutcomeState::Yield),
            tie: Tie::Record,
        };
        let no_link = ByWorkSlot::Work {
            part: WorkPart::NoLink,
            tie: Tie::Record,
        };
        let outside = ByWorkSlot::Outside(CallOutside::Outside(OutsideWork::SubmissionNotSeen));
        assert_eq!(slots, [yielded, no_link, outside]);
        let parts = outcomes.parts();
        let sum: u64 = [yielded, no_link, outside]
            .into_iter()
            .map(|slot| parts.part(slot).totals().calls())
            .sum();
        assert_eq!(sum, parts.all().totals().calls());
        assert_eq!(parts.all().totals().calls(), 3);
        for call in account.range_calls().iter() {
            assert_eq!(
                outcomes.outcome_of_call(call),
                outcomes.slot_of_call(call).part()
            );
        }
    }

    #[test]
    fn two_definitions_that_differ_only_in_unit_give_each_commit_the_same_state() {
        let sightings = kept_sightings(vec![
            recorded("t1", 3),
            identified(
                &seen("s1"),
                "t3",
                succeeded(&[4]),
                CallSpan::Journals(spans(vec![(2, gained(vec![made(Some(3), 4)]))])),
            ),
        ]);
        let states = |unit: Unit| -> Vec<(CommitHash, OutcomeState)> {
            account_of(
                main_calls(),
                &sightings,
                &Corrections::default(),
                &definition(unit, EvidencePolicy::RecordsOnly),
                &[4],
            )
            .units()
            .iter()
            .map(|judged| (judged.commit().clone(), judged.verdict().state()))
            .collect()
        };
        assert_eq!(states(Unit::Run), states(Unit::Work));
    }

    #[test]
    fn a_commit_no_link_places_is_placed_by_its_own_last_placement_under_the_switch() {
        use PlacementBasis::{Estimate, Stated};
        use PlacementSays::{NoWork, Withdraw};
        let a = work("A");
        let b = work("B");
        let to = |text: &str| PlacementSays::Work(work(text));
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let base = || two_works().bash("t1", "p1");
        // Commit 7 has no sighting and no link: only its placements say where
        // it stands (ADR-114).
        for (facts, estimates, expected) in [
            (
                base().commit_placed(7, to("B"), Stated),
                EvidencePolicy::RecordsOnly,
                Some(CommitWork::In {
                    work: &b,
                    tie: Tie::Record,
                }),
            ),
            (
                base().commit_placed(7, to("B"), Estimate),
                EvidencePolicy::WithEstimates,
                Some(CommitWork::In {
                    work: &b,
                    tie: Tie::Estimate,
                }),
            ),
            // Estimates excluded and only an estimate: no line.
            (
                base().commit_placed(7, to("B"), Estimate),
                EvidencePolicy::RecordsOnly,
                None,
            ),
            // A stated placement under a later estimate still acts.
            (
                base()
                    .commit_placed(7, to("B"), Stated)
                    .commit_placed(7, to("A"), Estimate),
                EvidencePolicy::RecordsOnly,
                Some(CommitWork::In {
                    work: &b,
                    tie: Tie::Record,
                }),
            ),
            // Two placements move it: the last holds.
            (
                base()
                    .commit_placed(7, to("A"), Stated)
                    .commit_placed(7, to("B"), Stated),
                EvidencePolicy::RecordsOnly,
                Some(CommitWork::In {
                    work: &b,
                    tie: Tie::Record,
                }),
            ),
            (
                base().commit_placed(7, NoWork, Stated),
                EvidencePolicy::RecordsOnly,
                Some(CommitWork::Outside(CommitReason::PlacedNone(Stated))),
            ),
            (
                base().commit_unread(7),
                EvidencePolicy::RecordsOnly,
                Some(CommitWork::Outside(CommitReason::PlacementBroken)),
            ),
            // A withdraw last: no line.
            (
                base()
                    .commit_placed(7, to("B"), Stated)
                    .commit_placed(7, Withdraw, Stated),
                EvidencePolicy::RecordsOnly,
                None,
            ),
        ] {
            let places = facts.build();
            let mut account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                estimates,
                &[],
            );
            let outcomes = outcomes_with_placed(&mut account, &places, &sightings, estimates);
            let seven = find(&outcomes, 7);
            assert_eq!(seven.map(JudgedCommit::work), expected);
            assert!(seven.is_none_or(|judged| matches!(judged, JudgedCommit::Placed { .. })));
            // The linked commit stays where its maker put it.
            assert_eq!(
                judged(&outcomes, 3).work(),
                CommitWork::In {
                    work: &a,
                    tie: Tie::Record
                }
            );
            let in_b = matches!(expected, Some(CommitWork::In { work, .. }) if *work == b);
            let b_part = if in_b {
                WorkPart::State(OutcomeState::Yield)
            } else {
                WorkPart::NotObserved
            };
            assert_eq!(outcomes.part_of(&b), b_part);
        }
    }

    #[test]
    fn the_commits_placed_with_no_link_are_counted_apart_from_the_linked() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let places = two_works()
            .bash("t1", "p1")
            .commit_placed(7, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        let mut account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut account,
            &places,
            &sightings,
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(outcomes.commits().len(), 2);
        assert_eq!(account.count(OutcomeState::Yield), 1);
        let placed = account
            .placed()
            .expect("placements are read under the unit work");
        assert_eq!(placed.count(OutcomeState::Yield), 1);
        assert_eq!(placed.units().len(), 1);
    }

    #[test]
    fn a_commit_placed_with_no_link_is_judged_by_the_commit_that_amended_it() {
        use crate::domain::commit::fixtures::amended;
        use crate::domain::link::replacement::Followed;

        // Commit 7 is placed in B and no sighting claims it; t8 amended it as
        // commit 8, named and added: a replacement of record. Commit 8 is
        // lost, commit 7 would be a yield.
        let sightings = kept_sightings(vec![
            recorded("t1", 3),
            identified(
                &seen("s1"),
                "t8",
                succeeded(&[8]),
                adding(vec![amended(7, 8)]),
            ),
        ]);
        let places = two_works()
            .bash("t1", "p1")
            .commit_placed(7, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        let mut account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[8],
        );
        // The repository answers for the commits with no link as it does for
        // the linked: commit 8 does not hold.
        let only = PlacedOnly::of(&places, &account.linked(), EvidencePolicy::RecordsOnly);
        account.judge_placed(
            &only,
            &sightings,
            &definition(Unit::Work, EvidencePolicy::RecordsOnly),
            |_| Presence::Present,
            |hash, _| {
                if *hash == commit(8) {
                    Answer::DoesNotHold
                } else {
                    Answer::Holds(Strength::Record)
                }
            },
        );
        let outcomes =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let seven = find(&outcomes, 7).expect("commit 7 is on a line");
        assert!(matches!(seven, JudgedCommit::Placed { .. }));
        assert_eq!(seven.verdict().state(), OutcomeState::Loss);
        let placed = account
            .placed()
            .expect("placements are read under the unit work")
            .units()
            .iter()
            .find(|placed| placed.commit() == &commit(7))
            .expect("commit 7 is judged as placed");
        assert_eq!(placed.verdict().state(), OutcomeState::Loss);
        assert!(
            matches!(placed.followed(), Followed::Stands { now, through }
                if *now == commit(8) && through.len() == 1),
            "{:?}",
            placed.followed()
        );
    }

    #[test]
    fn the_commits_placed_with_no_link_are_judged_once_and_never_under_the_unit_run() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let places = two_works()
            .bash("t1", "p1")
            .commit_placed(7, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        let judge = |account: &mut OutcomeAccount, unit: Unit| {
            let only = PlacedOnly::of(&places, &account.linked(), EvidencePolicy::RecordsOnly);
            account.judge_placed(
                &only,
                &sightings,
                &definition(unit, EvidencePolicy::RecordsOnly),
                |_| Presence::Present,
                |_, _| Answer::Holds(Strength::Record),
            );
        };
        let mut work_unit = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        judge(&mut work_unit, Unit::Work);
        judge(&mut work_unit, Unit::Work);
        let placed = work_unit
            .placed()
            .expect("placements are read under the unit work");
        assert_eq!(placed.units().len(), 1);
        assert_eq!(placed.count(OutcomeState::Yield), 1);
        assert_eq!(work_unit.judged().placed(), Some(1));

        let mut run_unit = account_of(
            main_calls(),
            &sightings,
            &Corrections::default(),
            &definition(Unit::Run, EvidencePolicy::RecordsOnly),
            &[],
        );
        judge(&mut run_unit, Unit::Run);
        assert_eq!(run_unit.placed(), None);
        assert_eq!(run_unit.judged().placed(), None);
    }

    #[test]
    fn the_unknown_of_a_commit_placed_with_no_link_is_counted_by_its_reason_apart_from_the_linked()
    {
        // A definition of unit `work` that passes estimates over, whose one
        // row asks whether the commit was reverted on main. Commit 7 is placed
        // in B by a placement of record, so the switch keeps it; the
        // repository answers the row for it by an estimate only.
        let definition = Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            Unit::Work,
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                Condition::Reverted(RefName::try_from("refs/heads/main").expect("valid")),
                OutcomeState::Loss,
            )],
            OutcomeState::Pending,
        )
        .expect("rows");
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let places = two_works()
            .bash("t1", "p1")
            .commit_placed(7, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        let mut account = account_of(
            main_calls(),
            &sightings,
            &Corrections::default(),
            &definition,
            &[],
        );
        let only = PlacedOnly::of(&places, &account.linked(), EvidencePolicy::RecordsOnly);
        account.judge_placed(
            &only,
            &sightings,
            &definition,
            |_| Presence::Present,
            |_, _| Answer::Holds(Strength::Estimate),
        );
        let placed = account
            .placed()
            .expect("placements are read under the unit work");
        assert_eq!(placed.count(OutcomeState::Unknown), 1);
        assert_eq!(
            placed.unknown_reasons().collect::<Vec<_>>(),
            vec![(UnknownReason::EstimateExcluded, 1)]
        );
        let reasons: u64 = placed.unknown_reasons().map(|(_, count)| count).sum();
        assert_eq!(reasons, placed.count(OutcomeState::Unknown));
        // The linked commit is judged by a record and is not unknown: the
        // reasons of the linked commits hold none of the placed one.
        assert_eq!(account.count(OutcomeState::Unknown), 0);
        assert_eq!(account.unknown_reasons().count(), 0);
    }

    #[test]
    fn the_commits_judged_are_the_counts_of_the_linked_and_of_the_placed_never_added() {
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let places = two_works()
            .bash("t1", "p1")
            .commit_placed(7, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .commit_placed(8, PlacementSays::NoWork, PlacementBasis::Stated)
            .build();
        let mut account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[8],
        );
        assert_eq!(account.judged().placed(), None);
        let only = PlacedOnly::of(&places, &account.linked(), EvidencePolicy::RecordsOnly);
        account.judge_placed(
            &only,
            &sightings,
            &definition(Unit::Work, EvidencePolicy::RecordsOnly),
            |_| Presence::Present,
            |hash, _| {
                if *hash == commit(8) {
                    Answer::DoesNotHold
                } else {
                    Answer::Holds(Strength::Record)
                }
            },
        );
        let judged = account.judged();
        let linked: u64 = OutcomeState::ALL
            .into_iter()
            .map(|state| account.count(state))
            .sum();
        let placed = account
            .placed()
            .expect("placements are read under the unit work");
        let placed_sum: u64 = OutcomeState::ALL
            .into_iter()
            .map(|state| placed.count(state))
            .sum();
        assert_eq!(judged.linked(), linked);
        assert_eq!(judged.linked(), 1);
        assert_eq!(judged.placed(), Some(placed_sum));
        assert_eq!(judged.placed(), Some(2));
    }

    #[test]
    fn a_commit_its_makers_put_in_a_piece_of_work_stays_there_and_its_placement_is_told_beside() {
        use PlacementBasis::Stated;
        use PlacementSays::{NoWork, Withdraw};
        let a = work("A");
        let to = |text: &str| PlacementSays::Work(work(text));
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let base = || two_works().bash("t1", "p1");
        type Kind = fn(&Beside<'_>) -> bool;
        let nothing: Kind = |beside| matches!(beside, Beside::Nothing);
        let agrees: Kind = |beside| matches!(beside, Beside::Agrees(_));
        let differs: Kind = |beside| matches!(beside, Beside::Differs(_));
        let broken: Kind = |beside| matches!(beside, Beside::Broken(_));
        for (facts, beside_is) in [
            (base(), nothing),
            (
                base()
                    .commit_placed(3, to("B"), Stated)
                    .commit_placed(3, Withdraw, Stated),
                nothing,
            ),
            (base().commit_placed(3, to("A"), Stated), agrees),
            (base().commit_placed(3, to("B"), Stated), differs),
            (base().commit_placed(3, NoWork, Stated), differs),
            (base().commit_unread(3), broken),
        ] {
            let places = facts.build();
            let mut account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                EvidencePolicy::RecordsOnly,
                &[],
            );
            let outcomes = outcomes_with_placed(
                &mut account,
                &places,
                &sightings,
                EvidencePolicy::RecordsOnly,
            );
            assert_eq!(
                judged(&outcomes, 3).work(),
                CommitWork::In {
                    work: &a,
                    tie: Tie::Record
                }
            );
            match decided(&outcomes, 3) {
                LinkedDecided::Makers { work, beside, .. } => {
                    assert_eq!(work, &a);
                    assert!(beside_is(&beside), "{beside:?}");
                }
                other => panic!("decided by its makers: {other:?}"),
            }
            // A linked commit is never judged again as one placed with no link.
            assert_eq!(outcomes.commits().len(), 1);
        }
    }

    #[test]
    fn a_commit_its_makers_put_outside_is_placed_by_its_own_placement_over_their_reason() {
        use PlacementBasis::{Estimate, Stated};
        use PlacementSays::{NoWork, Withdraw};
        let b = work("B");
        let to = |text: &str| PlacementSays::Work(work(text));
        // Commit 3's link is a correction's (to a run of s2).
        let corrected = Corrections::new(vec![KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            Correction::new(
                commit(3),
                None,
                seen("s2"),
                Says::Made,
                Timestamp::from_unix_nanos(1),
            ),
        )])
        .expect("one chain");
        // Each reason its makers put commit 3 outside for: the sightings, the
        // corrections, the tool calls of the place facts, and the reason.
        type Base = fn() -> Facts;
        let reasons: [(KeptSightings, Corrections, Base, CommitOutside); 4] = [
            (
                kept_sightings(vec![added_only("t1", 3, 1)]),
                corrected,
                || two_works().bash("t1", "p1"),
                CommitOutside::LinkedByCorrection,
            ),
            (
                // t2 only printed it: its maker is not in a span.
                kept_sightings(vec![printed_only("t2", 3)]),
                Corrections::default(),
                || two_works().bash("t2", "p2"),
                CommitOutside::MakerNotInSpan,
            ),
            (
                // t1 in A and t2 in B both added it.
                kept_sightings(vec![added_only("t1", 3, 1), added_only("t2", 3, 2)]),
                Corrections::default(),
                || two_works().bash("t1", "p1").bash("t2", "p2"),
                CommitOutside::MakersDisagree,
            ),
            (
                // t1 made it in p9, which no hook saw.
                kept_sightings(vec![recorded("t1", 3)]),
                Corrections::default(),
                || two_works().bash("t1", "p9"),
                CommitOutside::Maker(CallOutside::Outside(OutsideWork::SubmissionNotSeen)),
            ),
        ];
        for (sightings, corrections, base, over) in &reasons {
            let over = *over;
            for (facts, expected, by_placement) in [
                (base(), outside_by_makers(over), false),
                (
                    base()
                        .commit_placed(3, to("B"), Stated)
                        .commit_placed(3, Withdraw, Stated),
                    outside_by_makers(over),
                    false,
                ),
                (
                    base().commit_placed(3, to("B"), Stated),
                    CommitWork::In {
                        work: &b,
                        tie: Tie::Record,
                    },
                    true,
                ),
                (
                    base().commit_placed(3, to("B"), Estimate),
                    CommitWork::In {
                        work: &b,
                        tie: Tie::Estimate,
                    },
                    true,
                ),
                (
                    base().commit_placed(3, NoWork, Stated),
                    CommitWork::Outside(CommitReason::PlacedNone(Stated)),
                    true,
                ),
                (
                    base().commit_unread(3),
                    CommitWork::Outside(CommitReason::PlacementBroken),
                    true,
                ),
            ] {
                let places = facts.build();
                let mut account = account(
                    main_calls(),
                    sightings,
                    corrections,
                    EvidencePolicy::WithEstimates,
                    &[],
                );
                let outcomes = outcomes_with_placed(
                    &mut account,
                    &places,
                    sightings,
                    EvidencePolicy::WithEstimates,
                );
                assert_eq!(judged(&outcomes, 3).work(), expected, "{over:?}");
                match decided(&outcomes, 3) {
                    LinkedDecided::Placement { over: reason, .. } => {
                        assert!(by_placement, "{over:?}");
                        assert_eq!(reason, over);
                    }
                    LinkedDecided::MakersOutside(reason) => {
                        assert!(!by_placement, "{over:?}");
                        assert_eq!(reason, over);
                    }
                    LinkedDecided::Makers { .. } => panic!("its makers put it outside: {over:?}"),
                }
            }
        }
    }

    #[test]
    fn a_commit_whose_makers_disagree_is_placed_by_its_own_placement_and_their_works_stay_no_link()
    {
        let sightings = kept_sightings(vec![added_only("t1", 3, 1), added_only("t2", 3, 2)]);
        let places = two_works()
            .bash("t1", "p1")
            .bash("t2", "p2")
            .commit_placed(3, PlacementSays::Work(work("C")), PlacementBasis::Stated)
            .build();
        let mut account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut account,
            &places,
            &sightings,
            EvidencePolicy::WithEstimates,
        );
        assert_eq!(
            judged(&outcomes, 3).work(),
            CommitWork::In {
                work: &work("C"),
                tie: Tie::Record
            }
        );
        assert!(matches!(
            decided(&outcomes, 3),
            LinkedDecided::Placement {
                over: CommitOutside::MakersDisagree,
                ..
            }
        ));
        // The sightings' tool calls are in A and B, and no commit is placed
        // there: `no_link`; C holds the commit's state.
        assert_eq!(outcomes.part_of(&work("A")), WorkPart::NoLink);
        assert_eq!(outcomes.part_of(&work("B")), WorkPart::NoLink);
        assert_eq!(
            outcomes.part_of(&work("C")),
            WorkPart::State(OutcomeState::Yield)
        );
    }

    #[test]
    fn the_switch_can_change_what_decides_a_linked_commit() {
        let a = work("A");
        let b = work("B");
        // t1 made commit 3 in p9, which no hook saw: only an estimate's
        // placement of p9 puts its maker in A. The commit's own stated
        // placement says B.
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let places = two_works()
            .bash("t1", "p9")
            .estimate("p9", "A")
            .commit_placed(3, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        let mut counted = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut counted,
            &places,
            &sightings,
            EvidencePolicy::WithEstimates,
        );
        assert_eq!(
            judged(&outcomes, 3).work(),
            CommitWork::In {
                work: &a,
                tie: Tie::Estimate
            }
        );
        assert!(matches!(
            decided(&outcomes, 3),
            LinkedDecided::Makers {
                beside: Beside::Differs(_),
                ..
            }
        ));
        let mut excluded = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut excluded,
            &places,
            &sightings,
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(
            judged(&outcomes, 3).work(),
            CommitWork::In {
                work: &b,
                tie: Tie::Record
            }
        );
        assert!(matches!(
            decided(&outcomes, 3),
            LinkedDecided::Placement { .. }
        ));
    }

    #[test]
    fn a_commit_placed_only_by_an_estimate_keeps_its_makers_reason_when_estimates_are_excluded() {
        // t1 made commit 3 in p9, which no hook saw: its maker is outside. The
        // commit's own placement is an estimate's.
        let sightings = kept_sightings(vec![recorded("t1", 3)]);
        let places = two_works()
            .bash("t1", "p9")
            .commit_placed(3, PlacementSays::Work(work("A")), PlacementBasis::Estimate)
            .build();
        let mut account = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut account,
            &places,
            &sightings,
            EvidencePolicy::RecordsOnly,
        );
        let three = judged(&outcomes, 3);
        // No hook saw p9: its maker is outside, the submission of its prompt
        // not seen.
        let reason = CommitOutside::Maker(CallOutside::Outside(OutsideWork::SubmissionNotSeen));
        assert_eq!(
            *linked(three).decided(),
            LinkedDecided::MakersOutside(reason)
        );
        assert_eq!(three.work(), outside_by_makers(reason));
    }

    #[test]
    fn placed_only_holds_no_linked_commit_and_no_commit_whose_chain_holds_nothing() {
        let places = two_works()
            .commit_placed(3, PlacementSays::Work(work("A")), PlacementBasis::Stated)
            .commit_placed(7, PlacementSays::Work(work("A")), PlacementBasis::Estimate)
            .commit_placed(8, PlacementSays::Work(work("B")), PlacementBasis::Stated)
            .build();
        let three = commit(3);
        let linked = BTreeSet::from([&three]);
        let only = PlacedOnly::of(&places, &linked, EvidencePolicy::RecordsOnly);
        assert_eq!(only.commits().collect::<Vec<_>>(), [&commit(8)]);
        let every = places.placed_commits().cloned().collect::<Vec<_>>();
        assert_eq!(every, [commit(3), commit(7), commit(8)]);
    }

    /// ADR-117: two places differ on the axis of work when they are in two
    /// pieces of work, or one is in a piece of work and the other in none;
    /// two places outside never do.
    #[test]
    fn a_place_is_passed_over_only_when_its_piece_of_work_changes() {
        let w = work("W");
        let v = work("V");
        for (counted, under, expected) in [
            (Some(&w), Some(&w), false),
            (Some(&w), Some(&v), true),
            (Some(&w), None, true),
            (None, Some(&w), true),
            (None, None, false),
        ] {
            assert_eq!(
                passed_over(counted, under),
                expected,
                "{counted:?} {under:?}"
            );
        }
    }

    /// What `outcomes` passed over, as (linked, unlinked, calls).
    fn passed(outcomes: &WorkOutcomes<'_>) -> (u64, u64, u64) {
        let over = outcomes
            .passed_over()
            .expect("a definition that excludes estimates");
        (
            over.linked(),
            over.unlinked(),
            over.calls().totals().calls(),
        )
    }

    /// Each judged commit with its place on its line, in order.
    fn commit_places<'a>(outcomes: &WorkOutcomes<'a>) -> Vec<(&'a CommitHash, CommitWork<'a>)> {
        outcomes
            .commits()
            .map(|judged| (judged.commit(), judged.work()))
            .collect()
    }

    /// ADR-117: under `excluded`, the commits and the calls a placement of
    /// basis `estimate` would have put in another piece of work, or in or out
    /// of one, are counted; one that keeps its piece of work, whatever its
    /// tie, and one outside under both readings, whatever the reasons, are
    /// not. What is counted moves no part, tie or place of a commit: each is
    /// that of the same ledger with no placement of basis estimate. Under
    /// `counted` nothing is passed over.
    #[test]
    fn what_a_definition_that_excludes_estimates_passed_over_is_counted_on_the_axis_of_work() {
        use PlacementBasis::{Estimate, Stated};
        use PlacementSays::NoWork;
        let to = |text: &str| PlacementSays::Work(work(text));
        let one = || kept_sightings(vec![recorded("t1", 3)]);
        // Calls: r1 in p1 (stamped A), r2 in p2 (stamped B), r3 in p9, which
        // no hook saw.
        // A case: its name, its facts, its sightings, and the commits linked,
        // the commits with no link and the calls it passes over.
        type Case<'a> = (&'a str, Facts, KeptSightings, (u64, u64, u64));
        let cases: Vec<Case<'_>> = vec![
            // (a) a linked commit its maker puts outside, its own placement an
            // estimate's in W.
            (
                "a",
                two_works()
                    .bash("t1", "p9")
                    .commit_placed(3, to("W"), Estimate),
                one(),
                (1, 0, 0),
            ),
            // (b) its maker in A by record, its own estimate in A agrees.
            (
                "b",
                two_works()
                    .bash("t1", "p1")
                    .commit_placed(3, to("A"), Estimate),
                one(),
                (0, 0, 0),
            ),
            // (c) an estimate, then a stated placement of the commit.
            (
                "c",
                two_works()
                    .bash("t1", "p9")
                    .commit_placed(3, to("A"), Estimate)
                    .commit_placed(3, to("B"), Stated),
                one(),
                (0, 0, 0),
            ),
            // (d) a commit with no link, placed by an estimate alone: the
            // reader of transcripts.
            (
                "d",
                two_works().commit_placed(7, to("W"), Estimate),
                kept_sightings(vec![]),
                (0, 1, 0),
            ),
            // (e) a call of a prompt no hook saw, put in W by an estimate.
            (
                "e",
                two_works().estimate("p9", "W"),
                kept_sightings(vec![]),
                (0, 0, 1),
            ),
            // (k) a call stamped A, put in B by an estimate.
            (
                "k",
                two_works().estimate("p1", "B"),
                kept_sightings(vec![]),
                (0, 0, 1),
            ),
            // (f) stated W, then an estimate of W: of a prompt and of a
            // commit with no link.
            (
                "f",
                two_works()
                    .placed("p1", to("W"), Stated)
                    .estimate("p1", "W")
                    .commit_placed(7, to("W"), Stated)
                    .commit_placed(7, to("W"), Estimate),
                kept_sightings(vec![]),
                (0, 0, 0),
            ),
            // (g) a call stamped A, put in A by an estimate.
            (
                "g",
                two_works().estimate("p1", "A"),
                kept_sightings(vec![]),
                (0, 0, 0),
            ),
            // (h) one maker, its prompt's chain stated W, then an estimate
            // of W.
            (
                "h",
                two_works()
                    .bash("t1", "p1")
                    .placed("p1", to("W"), Stated)
                    .estimate("p1", "W"),
                one(),
                (0, 0, 0),
            ),
            // Two makers, one stated in W, the other in W by an estimate
            // alone and at its stamp B without it: counted, both are in W;
            // excluded, they disagree. Its call is passed over too.
            (
                "h, two makers",
                two_works()
                    .bash("t1", "p1")
                    .bash("t2", "p2")
                    .placed("p1", to("W"), Stated)
                    .estimate("p2", "W"),
                kept_sightings(vec![recorded("t1", 3), recorded_in("t2", 3, 2)]),
                (1, 0, 1),
            ),
            // (i) a call outside, put in none by an estimate.
            (
                "i",
                two_works().placed("p9", NoWork, Estimate),
                kept_sightings(vec![]),
                (0, 0, 0),
            ),
            // (j) a commit with no link, put in none by an estimate alone.
            (
                "j",
                two_works().commit_placed(7, NoWork, Estimate),
                kept_sightings(vec![]),
                (0, 0, 0),
            ),
            // A commit an estimate alone links, with no placement: a link is
            // not counted here (`links` names it).
            (
                "link by estimate",
                two_works().bash("t1", "p1"),
                kept_sightings(vec![printed_only("t1", 3)]),
                (0, 0, 0),
            ),
        ];
        for (name, facts, sightings, expected) in cases {
            // The same ledger with no placement of basis estimate: what the
            // judgement under `excluded` is when nothing is there to pass
            // over (ADR-111).
            let without = facts.clone().without_estimates().build();
            let places = facts.build();
            let mut excluded = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                EvidencePolicy::RecordsOnly,
                &[],
            );
            let outcomes = outcomes_with_placed(
                &mut excluded,
                &places,
                &sightings,
                EvidencePolicy::RecordsOnly,
            );
            assert_eq!(passed(&outcomes), expected, "{name}");
            // What is passed over moves nothing (R3): the parts, the ties and
            // each commit's place are those of the ledger with no estimate.
            let mut without_account = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                EvidencePolicy::RecordsOnly,
                &[],
            );
            let reference = outcomes_with_placed(
                &mut without_account,
                &without,
                &sightings,
                EvidencePolicy::RecordsOnly,
            );
            assert_eq!(passed(&reference), (0, 0, 0), "{name}");
            assert_eq!(
                (
                    outcomes.parts(),
                    outcomes.split_ties(),
                    commit_places(&outcomes)
                ),
                (
                    reference.parts(),
                    reference.split_ties(),
                    commit_places(&reference)
                ),
                "{name}"
            );
            // A commit with no link that an estimate alone places is on no
            // line, as before: it is only counted.
            if name == "d" {
                assert!(find(&outcomes, 7).is_none());
            }
            let mut counted = account(
                main_calls(),
                &sightings,
                &Corrections::default(),
                EvidencePolicy::WithEstimates,
                &[],
            );
            let outcomes = outcomes_with_placed(
                &mut counted,
                &places,
                &sightings,
                EvidencePolicy::WithEstimates,
            );
            assert!(outcomes.passed_over().is_none(), "{name}");
        }
    }

    /// ADR-117: the calls passed over are summed with their figures, apart
    /// from the parts, which still add up to the range.
    #[test]
    fn the_calls_passed_over_are_summed_beside_the_parts() {
        let sightings = kept_sightings(vec![]);
        let places = two_works().estimate("p1", "B").estimate("p9", "B").build();
        let mut excluded = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut excluded,
            &places,
            &sightings,
            EvidencePolicy::RecordsOnly,
        );
        let over = outcomes.passed_over().expect("excluded");
        assert_eq!(over.calls().totals().calls(), 2);
        assert!(over.any());
        assert_eq!(outcomes.parts().all().totals().calls(), 3);
        let nothing = two_works().build();
        let mut excluded = account(
            main_calls(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            &[],
        );
        let outcomes = outcomes_with_placed(
            &mut excluded,
            &nothing,
            &sightings,
            EvidencePolicy::RecordsOnly,
        );
        assert!(!outcomes.passed_over().expect("excluded").any());
    }
}
