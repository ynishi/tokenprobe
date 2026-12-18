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
//!     PlaceFacts::place_of_commit(makers, estimates) where it stands; with
//!                                  estimates excluded, an estimate's placement
//!                                  is passed over (CallPlace::work_under)
//! CommitPlaces::of(link account, places)  each linked commit, PlacedCommit::of,
//!                                  when no definition judges (every placement read)
//!
//! WorkOutcomes::of(account, places, sightings, pricing)   (the core's own)
//!   for each judged commit of the account (JudgedUnit):
//!     PlacedCommit::of(.., the definition's estimates)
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
//! ```
//!
//! Invariants:
//!
//! - No new decision of place: a commit is placed by
//!   [`PlaceFacts::place_of_commit`], which asks
//!   [`PlaceFacts::place_of_tool_call`] of each maker, and a call by
//!   [`PlaceFacts::place_of`]. The tool calls that made a commit are
//!   [`Makers::of`]'s alone, with the run of the commit's own link, and a
//!   link becomes a placed commit through [`PlacedCommit::of`] alone, for a
//!   judged commit and a commit only linked alike.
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
use crate::domain::outcome::{JudgedUnit, OutcomeAccount, OutcomeState};
use crate::domain::place::{CallOutside, CommitPlace, CommitWork, PlaceFacts};
use crate::domain::price::Pricing;
use crate::domain::totals::{CallSplit, Totals, TotalsError};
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

/// A linked commit, the tool calls that made it, and its place on the axis of
/// work: what a judged commit and a commit only linked are both placed by.
///
/// It is made by [`PlacedCommit::of`] alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedCommit<'a> {
    commit: &'a CommitHash,
    link: Strength,
    makers: Makers<'a>,
    place: CommitPlace<'a>,
}

impl<'a> PlacedCommit<'a> {
    /// `commit`, linked as `made` says, placed by `places`: its makers are
    /// [`Makers::of`] the link, with the link's own run, and its place
    /// [`PlaceFacts::place_of_commit`] of those makers, read under
    /// `estimates`. The one entrance from a link to the place of its commit
    /// (ADR-111).
    pub fn of(
        commit: &'a CommitHash,
        made: &MadeLink<'a>,
        places: &'a PlaceFacts,
        estimates: EvidencePolicy,
    ) -> Self {
        let makers = Makers::of(made);
        let place = places.place_of_commit(&makers, estimates);
        Self {
            commit,
            link: made.strength(),
            makers,
            place,
        }
    }

    /// The commit.
    pub fn commit(&self) -> &'a CommitHash {
        self.commit
    }

    /// The strength of its link.
    pub fn link(&self) -> Strength {
        self.link
    }

    /// The tool calls that made it ([`Makers::of`]).
    pub fn makers(&self) -> &Makers<'a> {
        &self.makers
    }

    /// Its place ([`PlaceFacts::place_of_commit`]).
    pub fn place(&self) -> &CommitPlace<'a> {
        &self.place
    }
}

/// Each commit a link account settles as linked, placed by
/// [`PlacedCommit::of`], in the order of the account's commits: what is
/// placed when no definition judges the commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitPlaces<'a>(Vec<PlacedCommit<'a>>);

impl<'a> CommitPlaces<'a> {
    /// The commits `account` settles as linked, each placed by `places`; a
    /// commit settled as not linked is not among them. No definition judges
    /// them, so no switch passes a placement over: every placement that
    /// holds is read ([`EvidencePolicy::WithEstimates`]), and the tie says
    /// which are an estimate's.
    pub fn of(account: &'a LinkAccount, places: &'a PlaceFacts) -> Self {
        Self(
            account
                .commits()
                .filter_map(|judged| match judged.settled().settles() {
                    Settles::Linked(made) => Some(PlacedCommit::of(
                        judged.commit(),
                        &made,
                        places,
                        EvidencePolicy::WithEstimates,
                    )),
                    Settles::Unlinked(_) => None,
                })
                .collect(),
        )
    }

    /// Each placed commit, in the order of the account's commits.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &PlacedCommit<'a>> {
        self.0.iter()
    }
}

/// One judged commit, with the tool calls that made it and its place on the
/// axis of work, which says whether it counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedCommit<'a> {
    unit: &'a JudgedUnit,
    placed: PlacedCommit<'a>,
}

impl<'a> JudgedCommit<'a> {
    /// The commit as the account judged it: its link and its state.
    pub fn unit(&self) -> &'a JudgedUnit {
        self.unit
    }

    /// The commit placed ([`PlacedCommit::of`]).
    pub fn placed(&self) -> &PlacedCommit<'a> {
        &self.placed
    }

    /// The tool calls that made it ([`Makers::of`]).
    pub fn makers(&self) -> &Makers<'a> {
        self.placed.makers()
    }

    /// Its place ([`PlaceFacts::place_of_commit`]).
    pub fn place(&self) -> &CommitPlace<'a> {
        self.placed.place()
    }

    /// Whether it counts in the part of its piece of work: whether its place
    /// is in one, worked out from the place and held nowhere else. Its link
    /// and its place were read under the definition's switch, so what the
    /// switch leaves out is in no place to count.
    pub fn counted(&self) -> bool {
        matches!(self.place().work(), CommitWork::In { .. })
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
        let mut commits = Vec::new();
        let mut gathered: BTreeMap<&'a WorkId, Gathered> = BTreeMap::new();
        for unit in account.units() {
            let placed = PlacedCommit::of(unit.commit(), &unit.made(), places, policy);
            // The link was made and the place read under the switch: a commit
            // placed in a piece of work counts (see the invariants).
            if let CommitWork::In { work, .. } = *placed.place().work() {
                let state = unit.verdict().state();
                gathered
                    .entry(work)
                    .and_modify(|held| held.mixed |= held.first != state)
                    .or_insert(Gathered {
                        first: state,
                        mixed: false,
                    });
            }
            commits.push(JudgedCommit { unit, placed });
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
        // call are all summed from this one reading.
        let sides: Vec<(&'a Call, CallSide<'a>)> = account
            .range_calls()
            .iter()
            .map(|call| (call, side_of(places, policy, call)))
            .collect();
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
        Ok(Self {
            places,
            estimates: policy,
            commits,
            works,
            sighted,
            parts,
            ties,
            called,
        })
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
            .filter(move |judged| match judged.place().work() {
                CommitWork::In { work: placed, .. } => *placed == work,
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
        DefinitionVersion, Presence, RefName, RefTarget, Rule, Unit,
    };
    use crate::domain::place::CommitOutside;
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
    #[derive(Default)]
    struct Facts {
        stamps: Vec<(&'static str, &'static str)>,
        ties: Vec<ToolCallTie>,
        uses: Vec<TranscriptToolUse>,
        starts: Vec<((SessionId, AgentId), StartedBy)>,
        placements: Vec<KeptPlacement>,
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
        fn placed(mut self, prompt_text: &str, says: PlacementSays, basis: PlacementBasis) -> Self {
            let number = u8::try_from(self.placements.len() + 1).expect("few placements");
            let method = match basis {
                PlacementBasis::Estimate => Some(MethodId::try_from("window/1").expect("valid")),
                PlacementBasis::Stated | PlacementBasis::Test => None,
            };
            let subject =
                PlacementSubject::Prompt(PromptRef::new(session("s1"), prompt(prompt_text)));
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
                Placements::new(self.placements, BTreeSet::new()),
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
            .find(|judged| judged.unit().commit() == &commit(byte))
            .expect("the commit is judged")
    }

    /// The ids of the tool calls that made `judged`, in the order of the
    /// sightings.
    fn made_by(judged: &JudgedCommit<'_>) -> Vec<String> {
        judged
            .place()
            .makers()
            .iter()
            .map(|maker| maker.maker().key().call().as_str().to_owned())
            .collect()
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
            *three.place().work(),
            CommitWork::In {
                work: &work("A"),
                tie: Tie::Record
            }
        );
        assert_eq!(made_by(three), ["t1"]);
        assert!(three.counted());
        assert_eq!(three.unit().link(), Strength::Record);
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
        assert_eq!(three.unit().link(), Strength::Estimate);
        assert_eq!(
            *three.place().work(),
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
        assert_eq!(three.makers(), &Makers::NotInSpan);
        assert_eq!(
            *three.place().work(),
            CommitWork::Outside(CommitOutside::MakerNotInSpan)
        );
        assert!(three.place().makers().is_empty());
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
            *judged(&outcomes, 3).place().work(),
            CommitWork::Outside(CommitOutside::MakerNotInSpan)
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
        assert_eq!(four.makers(), &Makers::Correction);
        assert_eq!(
            *four.place().work(),
            CommitWork::Outside(CommitOutside::LinkedByCorrection)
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
            *three.place().work(),
            CommitWork::Outside(CommitOutside::MakersDisagree)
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
            *judged(&outcomes, 5).place().work(),
            CommitWork::Outside(CommitOutside::Maker(CallOutside::RunStopped(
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
            *judged(&outcomes, 5).place().work(),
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
            assert_eq!(three.unit().link(), Strength::Record);
            assert_eq!(
                *three.place().work(),
                CommitWork::In {
                    work: &work(placed_in),
                    tie
                }
            );
            assert!(three.counted());
            assert_eq!(outcomes.part_of(&work("A")), a_part);
            assert_eq!(outcomes.part_of(&work("B")), b_part);
            // The state of the commit is the same under either switch.
            assert_eq!(three.unit().verdict().state(), OutcomeState::Yield);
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
                *three.place().work(),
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
                *three.place().work(),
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
            *three.place().work(),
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
            *three.place().work(),
            CommitWork::Outside(CommitOutside::MakersDisagree)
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
            *judged(&outcomes, 3).place().work(),
            CommitWork::Outside(CommitOutside::MakersDisagree)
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
            *judged(&outcomes, 3).place().work(),
            CommitWork::Outside(CommitOutside::MakersDisagree)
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
            *judged(&outcomes, 3).place().work(),
            CommitWork::Outside(CommitOutside::Maker(CallOutside::PlacedNone(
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
}
