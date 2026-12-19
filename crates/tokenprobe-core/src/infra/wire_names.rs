//! The names under which the core's kinds are written to the outside.
//!
//! A kind of finding, a reason a value is absent, a reason a call is unpriced
//! and the others are enums of the domain; how a label or a correction was kept
//! is the result of a use case that a command writes
//! ([`crate::app::kept::Kept`]). When a program writes them for
//! another program to read, each has one name, and every output takes it from
//! here: the member of a JSON document, the value of a field, a key of an
//! attribute. A name is machine-readable and stable; what a person reads
//! ("event and transcript tokens differ") is an output's own label and is not
//! kept here.
//!
//! ```text
//! domain kind or use-case result --exhaustive match--> &'static str --> an output
//!
//! finding            FindingKind     absent             AbsentReason
//! presence           ObservedBy      call_field         CallField
//! run_kind           RunRef          parent_kind        Parent
//! unpriced           UnpricedKind    currency           Currency
//! call_cost_state    CallCost        scope_cost_state   ScopeCost
//! pricing_state      Pricing         standing           Standing
//! same_response      SameResponse    call_kind          CallKind
//! evidence           Evidence        strength           Strength
//! row_evidence       ConditionKind   unlinked_reason    UnlinkedReason
//! short_reason       ShortReason     unread             Unread
//! run_part           RunPart         followed           Followed
//! sighting_field     SightingField   seen_place         SeenPlace
//! says               Says            corrected_reason   Unlinking
//! outcome_state      OutcomeState    estimates_switch   EvidencePolicy
//! outcome_part       OutcomePart     unknown_reason     UnknownReason
//! run_links          RunOutcome      answer             Answer
//! basis              Basis           stop               Stop
//! condition_kind     Condition       pull_request_state PullRequestState
//! run_place          RunPlace        share              Share
//! share_slot         ShareSlot       distrust           Distrust
//! baseline           Baseline        unlinked_run       UnlinkedRun
//! kept               Kept            kind_place         KindPlace
//! kind_slot          KindSlot        run_kind_of        RunKind
//! unit_kind          UnitKind        made_by            MadeBy
//! submitted          Submitted       outside_prompt     OutsidePrompt
//! seen_without_calls SeenWithoutCalls  work_part        WorkSlot
//! run_stop           RunStop         place_step         Step
//! place_end          End             prompt_from        PromptFrom
//! stopped_at         place::Stop     placement_basis    placement::Basis
//! placement_subject  SubjectKind     placement_says     PlacementSays
//! chain_breakage     ChainBreakage   placement_refused  PlacementRefused
//! line_result        LineResult      written            placement::Written
//! tie                Tie             placed_by          PlacedBy
//! unit               Unit            work_stated        WorkStated
//! work_outcome       work_outcome::WorkPart
//! call_outside       CallOutside     commit_outside     CommitOutside
//! commit_reason      CommitReason    beside             place::Beside
//! DECIDED_BY_MAKERS, DECIDED_BY_PLACEMENT  the `by` of a commit's place (ADR-114)
//! base_by            BaseBy          named_by           place::NamedBy
//! call_worktree      CallWorktree    tool_call_refused  app::work::ToolCallRefused
//! work_distrust      WorkDistrust
//! PLACED_NONE, PLACEMENT_BROKEN      the reasons of CallWork::PlacedNone and
//!                                    CallWork::PlacementBroken
//! ```
//!
//! An output that writes a count for every value of a kind, 0 included, goes
//! through the list of all its values that the domain's enum holds (`ALL`, as
//! [`FindingKind::ALL`] does), and writes each by the name given here.
//!
//! Invariants:
//!
//! - Every function is an exhaustive `match` on the kind, so a kind the domain
//!   or a use case adds does not compile until it is named here, and no output
//!   keeps a name of its own for a kind.
//! - A name is the same wherever it is written: the name of a kind in a member
//!   of one document is its name in a value of another.
//! - The names of one kind differ from each other.
//! - The names of the places of the axis of kinds that are not a kind are the
//!   domain's ([`NotAKind::name`]), because a kind's name is refused when it is
//!   one (ADR-100); every place of the axis is named through [`kind_place`],
//!   which the three functions that read a place type call.
//!
//! The shape of what is written around a name (the object of a run, the order
//! of the members) belongs to the output that writes it.

use crate::app::kept::Kept;
use crate::app::work::ToolCallRefused;
use crate::domain::call::{CallField, FindingKind, ObservedBy, SameResponse, Standing};
use crate::domain::classed::UnitKind;
use crate::domain::classify::{
    ClassRules, KindName, KindPlace, KindSlot, NotAKind, RunKind, RunPlace, Share, ShareSlot,
};
use crate::domain::cost::Currency;
use crate::domain::journal::{Lost, NoPositionAtMark, NotRead, NowState, Unread};
use crate::domain::kind::{CallKind, EventKind};
use crate::domain::link::correction::{MadeBy, Says, Unlinking};
use crate::domain::link::evidence::{Evidence, Strength};
use crate::domain::link::links::{EvidencePolicy, ShortReason, UnlinkedReason};
use crate::domain::link::replacement::{Followed, Stop};
use crate::domain::link::sighting::SightingField;
use crate::domain::link_account::{RunPart, UnlinkedRun};
use crate::domain::measure::{Baseline, Distrust, WorkDistrust};
use crate::domain::measured::AbsentReason;
use crate::domain::observation::{Parent, RunRef, SeenPlace};
use crate::domain::outcome::{
    Answer, Basis, Condition, ConditionKind, OutcomePart, OutcomeState, PullRequestState,
    RunOutcome, Unit, UnknownReason,
};
use crate::domain::place::{
    Beside, CallOutside, CommitOutside, CommitReason, End, InstructionStopWord, NamedBy,
    PromptFrom, RunStop, StartStop, Step, Stop as PlaceStop, ToolCallStop,
};
use crate::domain::placement::{
    Basis as PlacementBasis, ChainBreakage, LineResult, PlacementRefused, PlacementSays,
    SubjectKind, Written,
};
use crate::domain::price::{CallCost, Pricing, TableCost, UnpricedKind};
use crate::domain::prompt::{OutsidePrompt, SeenWithoutCalls, Submitted};
use crate::domain::reconcile::RangeEvents;
use crate::domain::tie::CallWorktree;
use crate::domain::totals::ScopeCost;
use crate::domain::work::{
    BaseBy, OutsideWork, PlacedBy, StampSource, Tie, WorkSays, WorkScope, WorkSlot, WorkStated,
};
use crate::domain::work_outcome::WorkPart;

/// The name of a kind of finding.
pub const fn finding(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::TokensDiffer => "tokens_differ",
        FindingKind::SplitDiffers => "split_differs",
        FindingKind::SeveralTranscriptObservations => "several_transcript_observations",
        FindingKind::FieldsDiffer => "fields_differ",
        FindingKind::SplitMismatch => "split_mismatch",
        FindingKind::DifferingReceived => "differing_received",
        FindingKind::Copied => "copied",
    }
}

/// The name of where a call stands between the paths: the member of a
/// reconciliation that counts the calls in it, and the `standing` of a call
/// that is listed.
pub const fn standing(stands: Standing) -> &'static str {
    match stands {
        Standing::Agrees => "agreeing",
        Standing::AgreesMarked => "agreeing_marked",
        Standing::OutsideRecord => "outside_record",
        Standing::MissingFromRecord => "missing_from_record",
        Standing::MissingFromEvents => "missing_from_events",
        Standing::Disagrees => "in_disagreement",
    }
}

/// The name of the state of the kind of a call: whether an event observed the
/// call, and what its event says. The label the provider wrote, when there is
/// one, is not a name of the core's and is written beside the state.
pub const fn call_kind(kind: &CallKind) -> &'static str {
    match kind {
        CallKind::NoEvent => "no_event",
        CallKind::Event(EventKind::Unrecorded(_)) => "unrecorded",
        CallKind::Event(EventKind::Unlisted(_)) => "unlisted",
        CallKind::Event(EventKind::NotStated) => "not_stated",
    }
}

/// The name of the direction a response written in several sessions is said to
/// have been copied: from the session the call's event names, or unknown.
pub const fn same_response(same: &SameResponse) -> &'static str {
    match same {
        SameResponse::CopiedInto(_) => "from_event",
        SameResponse::AlsoIn(_) => "unknown",
    }
}

/// The name of the reason a value is absent.
pub const fn absent(reason: AbsentReason) -> &'static str {
    match reason {
        AbsentReason::NotCarried => "not_carried",
        AbsentReason::AmbiguousTranscript => "ambiguous_transcript",
    }
}

/// The name of which paths observed a call.
pub const fn presence(observed_by: ObservedBy) -> &'static str {
    match observed_by {
        ObservedBy::EventOnly => "event_only",
        ObservedBy::TranscriptOnly => "transcript_only",
        ObservedBy::Both => "both",
    }
}

/// The name of the field of a call the paths disagree about.
pub const fn call_field(field: CallField) -> &'static str {
    match field {
        CallField::Session => "session",
        CallField::Run => "run",
        CallField::Model => "model",
    }
}

/// The two kinds of a run's place, whether the place is a [`RunRef`] of a run of
/// the ledger or a [`SeenPlace`] a hook named: the one place their names are
/// written, so that a place has one name whichever value it is read from.
#[derive(Clone, Copy)]
enum PlaceKind {
    Main,
    Agent,
}

impl PlaceKind {
    const fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Agent => "agent",
        }
    }
}

/// The name of the kind of a run's place: the main run, or an agent's.
pub const fn run_kind(place: &RunRef) -> &'static str {
    match place {
        RunRef::Main => PlaceKind::Main,
        RunRef::Agent { .. } => PlaceKind::Agent,
    }
    .name()
}

/// The name of the kind of the place a hook named for a run: the main run, or an
/// agent's. It is the name [`run_kind`] gives the place of a run of the ledger.
pub const fn seen_place(place: &SeenPlace) -> &'static str {
    match place {
        SeenPlace::Main => PlaceKind::Main,
        SeenPlace::Agent(_) => PlaceKind::Agent,
    }
    .name()
}

/// The name of the kind of a run's parent: the main run, or an agent. It is the
/// name [`run_kind`] gives the run that is the parent.
pub const fn parent_kind(parent: &Parent) -> &'static str {
    match parent {
        Parent::Main => PlaceKind::Main,
        Parent::Agent(_) => PlaceKind::Agent,
    }
    .name()
}

/// The name of the reason a call is unpriced.
pub const fn unpriced(kind: UnpricedKind) -> &'static str {
    match kind {
        UnpricedKind::TokensAbsent => "tokens_absent",
        UnpricedKind::TimeAbsent => "time_absent",
        UnpricedKind::ModelNotInTable => "model_not_in_table",
        UnpricedKind::NotInEffect => "not_in_effect",
        UnpricedKind::SplitAbsent => "split_absent",
        UnpricedKind::SplitMismatch => "split_mismatch",
    }
}

/// The name of a currency.
pub const fn currency(currency: Currency) -> &'static str {
    match currency {
        Currency::Usd => "usd",
    }
}

/// The name of the kind of evidence a link or a claim rests on.
pub const fn evidence(evidence: &Evidence) -> &'static str {
    match evidence {
        Evidence::NamedAndAdded(_) => "named_and_added",
        Evidence::NamedOnly => "named_only",
        Evidence::AddedOnly(_) => "added_only",
        Evidence::AddedInFailedCall(_) => "added_in_failed_call",
    }
}

/// The name of whether evidence is a record or an estimate.
pub const fn strength(strength: Strength) -> &'static str {
    match strength {
        Strength::Record => "record",
        Strength::Estimate => "estimate",
    }
}

/// The name of the reason a commit is not linked.
pub const fn unlinked_reason(reason: &UnlinkedReason) -> &'static str {
    match reason {
        UnlinkedReason::SpansOverlap { .. } => "spans_overlap",
        UnlinkedReason::SeveralRuns { .. } => "several_runs",
        UnlinkedReason::RunAmbiguous { .. } => "run_ambiguous",
        UnlinkedReason::EstimateNotCounted { .. } => "estimate_not_counted",
    }
}

/// The name of the reason a printed short hash names no commit.
pub const fn short_reason(reason: ShortReason) -> &'static str {
    match reason {
        ShortReason::NotFound => "not_found",
        ShortReason::Several => "several",
        ShortReason::NotACommit => "not_a_commit",
        ShortReason::Unanswered => "unanswered",
    }
}

/// The name of why a journal gave a call no span.
pub const fn unread(why: Unread) -> &'static str {
    match why {
        Unread::Kept(NotRead::Lost(Lost::TooShort)) => "lost_too_short",
        Unread::Kept(NotRead::Lost(Lost::EntryDiffers)) => "lost_entry_differs",
        Unread::Kept(NotRead::WorktreeGone) => "worktree_gone",
        Unread::Kept(NotRead::OffNow) => "off_now",
        Unread::Kept(NotRead::Unreadable) => "unreadable_now",
        Unread::NoPosition(NoPositionAtMark::Off) => "no_position_off",
        Unread::NoPosition(NoPositionAtMark::NoEntries) => "no_position_no_entries",
        Unread::NoPosition(NoPositionAtMark::Unreadable) => "no_position_unreadable",
        Unread::Unmarked(NowState::On) => "unmarked_on",
        Unread::Unmarked(NowState::Unreadable) => "unmarked_unreadable",
    }
}

/// The name of an outcome state, in a definition's file and in the output.
pub const fn outcome_state(state: OutcomeState) -> &'static str {
    match state {
        OutcomeState::Yield => "yield",
        OutcomeState::Loss => "loss",
        OutcomeState::Pending => "pending",
        OutcomeState::Unknown => "unknown",
    }
}

/// The name of a kind of evidence a row asks about, as a definition's file
/// writes it.
pub const fn row_evidence(kind: ConditionKind) -> &'static str {
    match kind {
        ConditionKind::Reachable => "reachable",
        ConditionKind::Reverted => "reverted",
        ConditionKind::PullRequest => "pull_request",
    }
}

/// The name of a row's kind of evidence, as a definition's file writes it.
pub const fn condition_kind(condition: &Condition) -> &'static str {
    row_evidence(condition.kind())
}

/// The name of where a run sits, as a rules file writes it in a condition. It
/// is the name [`run_kind`] gives a run in the same place.
pub const fn run_place(place: RunPlace) -> &'static str {
    match place {
        RunPlace::Main => PlaceKind::Main,
        RunPlace::Agent => PlaceKind::Agent,
    }
    .name()
}

/// The name of a share, in a rules file and in the output.
pub const fn share(share: Share) -> &'static str {
    match share {
        Share::Direct => "direct",
        Share::Indirect => "indirect",
    }
}

/// The name of the place of a call on the axis of shares, in the output: the
/// share's name, `unclassified` or `not_observed`.
pub const fn share_slot(slot: ShareSlot) -> &'static str {
    match slot {
        ShareSlot::Share(given) => share(given),
        ShareSlot::Unclassified => UNCLASSIFIED,
        ShareSlot::NotObserved => NOT_OBSERVED,
    }
}

/// What the output writes for a call no row of an axis covers: on the axis of
/// kinds [`KindSlot::Unclassified`],
/// on the axis of shares [`ShareSlot::Unclassified`]. A run, and a commit of
/// that run, all of whose calls no kind row covers is of this kind too.
///
/// The name the domain gives [`NotAKind::Unclassified`]. It, [`NOT_OBSERVED`],
/// `mixed` and `no_calls` ([`NotAKind::name`]) are what the output writes where
/// no kind is, so none of the four can be the name of a kind a set of rules
/// lists, which [`ClassRules::new`] refuses (ADR-100). The axis of shares and
/// the split of runs by links write the same two places by these two names.
pub const UNCLASSIFIED: &str = NotAKind::Unclassified.name();

/// What the output writes for a call whose place on an axis cannot be told
/// because what a row asks about was not observed of it (a call with no hook
/// event has no purpose to read): on the axis of kinds
/// [`KindSlot::NotObserved`], on
/// the axis of shares [`ShareSlot::NotObserved`]. A run whose calls are in no
/// more than one place and has such a call is of this kind too.
///
/// The name the domain gives [`NotAKind::NotObserved`], which [`ClassRules::new`]
/// refuses as a kind's name (ADR-100).
pub const NOT_OBSERVED: &str = NotAKind::NotObserved.name();

/// The name of a place on the axis of kinds under `rules`: the kind's name, or
/// the name the domain gives the place that is not a kind (ADR-100). A kind
/// index the rules do not have (a place of other rules) is written as
/// unclassified, as before; [`ClassRules::new`] and `Classified::of` make no
/// such place.
pub fn kind_place(rules: &ClassRules, place: KindPlace) -> &str {
    match place {
        KindPlace::Kind(index) => rules
            .kind_name(KindSlot::Kind(index))
            .map_or(NotAKind::Unclassified.name(), KindName::as_str),
        KindPlace::NotAKind(place) => place.name(),
    }
}

/// The name of where a call is on the axis of kinds.
pub fn kind_slot(rules: &ClassRules, slot: KindSlot) -> &str {
    kind_place(rules, slot.place())
}

/// The name of the kind of a run.
pub fn run_kind_of(rules: &ClassRules, kind: RunKind) -> &str {
    kind_place(rules, kind.place())
}

/// The name of where a judged commit is counted on the axis of kinds.
pub fn unit_kind(rules: &ClassRules, unit: UnitKind) -> &str {
    kind_place(rules, unit.place())
}

/// The name of a pull request's state, as a definition's file writes it.
pub const fn pull_request_state(state: PullRequestState) -> &'static str {
    match state {
        PullRequestState::Merged => "merged",
        PullRequestState::Open => "open",
    }
}

/// The name of whether estimates count, in every document that says it and in a
/// definition's file (ADR-99): `excluded` when only a record counts, `counted`
/// when an estimate counts too.
pub const fn estimates_switch(policy: EvidencePolicy) -> &'static str {
    match policy {
        EvidencePolicy::RecordsOnly => "excluded",
        EvidencePolicy::WithEstimates => "counted",
    }
}

/// The name of the unit a definition counts over, in a definition's file of
/// version 2 and in every document that says it (ADR-111).
pub const fn unit(unit: Unit) -> &'static str {
    match unit {
        Unit::Run => "run",
        Unit::Work => "work",
    }
}

/// The name of what a work statement says, in the file of a statement and in
/// every document that writes it (ADR-111).
pub const fn work_stated(stated: WorkStated) -> &'static str {
    match stated {
        WorkStated::Done => "done",
        WorkStated::Dropped => "dropped",
    }
}

/// What the output writes for the place of a run with no counted link, when the
/// ledger holds a commit sighting of its session ([`UnlinkedRun::Sighted`]), in
/// every document that writes it: the parts and a run's part of `links` and of
/// `outcomes`, and the part and the kind of the links of a sorted entry
/// (ADR-96).
pub const NO_LINK: &str = "no_link";

/// What the output writes for the place of a run with one or more counted
/// links, in every document that writes it: the parts and a run's part of
/// `links`, and the kind of the links of a sorted entry
/// ([`RunOutcome::Linked`], ADR-96). `outcomes` splits that place by the state of
/// its commits and has no part of this name.
pub const LINKED: &str = "linked";

/// The name of the place of a run that no counted link names, the same in every
/// document that writes it (ADR-96): [`NO_LINK`] when the ledger holds a commit
/// sighting of its session, [`NOT_OBSERVED`] when it holds none.
pub const fn unlinked_run(place: UnlinkedRun) -> &'static str {
    match place {
        UnlinkedRun::Sighted => NO_LINK,
        UnlinkedRun::NotObserved => NOT_OBSERVED,
    }
}

/// The name of the part a run's calls go to by the state of its commits.
pub const fn outcome_part(part: OutcomePart) -> &'static str {
    match part {
        OutcomePart::State(state) => outcome_state(state),
        OutcomePart::Mixed => "mixed",
        OutcomePart::Unlinked(place) => unlinked_run(place),
    }
}

/// The name of what came of a piece of work under a definition of unit `work`
/// (ADR-111): the state of its counted commits, `mixed`, or, with no commit
/// placed in it, [`NO_LINK`] and [`NOT_OBSERVED`], the words ADR-96 gives a
/// run in the same case.
pub const fn work_outcome(part: WorkPart) -> &'static str {
    match part {
        WorkPart::State(state) => outcome_state(state),
        WorkPart::Mixed => outcome_part(OutcomePart::Mixed),
        WorkPart::NoLink => NO_LINK,
        WorkPart::NotObserved => NOT_OBSERVED,
    }
}

/// The name of the reason a call, or a tool call, is in no piece of work: the
/// `reason` a line's `work` writes for the same place.
pub const fn call_outside(reason: CallOutside) -> &'static str {
    match reason {
        CallOutside::Outside(reason) => outside_work(reason),
        CallOutside::RunStopped(reason) => run_stop(reason),
        CallOutside::NoPrompt(path) => outside_prompt(path),
        CallOutside::PlacedNone(_) => PLACED_NONE,
        CallOutside::PlacementBroken(_) => PLACEMENT_BROKEN,
    }
}

/// The name of the reason a linked commit is in no piece of work (ADR-111):
/// `linked_by_correction`, `maker_not_in_span`, `makers_disagree`, or the
/// reason of the one place its makers reached, as [`call_outside`] names it.
pub const fn commit_outside(reason: CommitOutside) -> &'static str {
    match reason {
        CommitOutside::LinkedByCorrection => "linked_by_correction",
        CommitOutside::MakerNotInSpan => "maker_not_in_span",
        CommitOutside::MakersDisagree => "makers_disagree",
        CommitOutside::Maker(reason) => call_outside(reason),
    }
}

/// The name of the reason a commit is in no piece of work (ADR-111,
/// ADR-114): its makers' reason as [`commit_outside`] names it, or, when its
/// own placement decided, `placed_none` and `placement_broken`, the words of
/// the same reasons of a call.
pub const fn commit_reason(reason: CommitReason) -> &'static str {
    match reason {
        CommitReason::Makers(reason) => commit_outside(reason),
        CommitReason::PlacedNone(_) => PLACED_NONE,
        CommitReason::PlacementBroken => PLACEMENT_BROKEN,
    }
}

/// The `by` of a commit's place when the tool calls that made it decided it
/// (ADR-111, ADR-114).
pub const DECIDED_BY_MAKERS: &str = "makers";

/// The `by` of a commit's place when its own work placement decided it
/// (ADR-114).
pub const DECIDED_BY_PLACEMENT: &str = "placement";

/// What a commit's own placements say beside a place its makers gave in a
/// piece of work (ADR-114): `agrees`, `differs` or `broken`; no word when
/// none holds.
pub const fn beside(beside: &Beside<'_>) -> Option<&'static str> {
    match beside {
        Beside::Nothing => None,
        Beside::Agrees(_) => Some("agrees"),
        Beside::Differs(_) => Some("differs"),
        Beside::Broken(_) => Some("broken"),
    }
}

/// The name of the kind of the links of a run, as an entry of the sorted
/// outcomes writes it: `linked` when a counted link names the run, `no_link`
/// when none does and the ledger holds a commit sighting of its session, and
/// `not_observed` when none does and it holds none.
pub const fn run_links(outcome: RunOutcome<'_>) -> &'static str {
    match outcome {
        RunOutcome::Linked(_) => LINKED,
        RunOutcome::Unlinked(place) => unlinked_run(place),
    }
}

/// The name of why a commit is unknown.
pub const fn unknown_reason(reason: UnknownReason) -> &'static str {
    match reason {
        UnknownReason::Forked => FORKED,
        UnknownReason::Uncounted => UNCOUNTED,
        UnknownReason::Returns => RETURNS,
        UnknownReason::Missing => NOT_IN_REPOSITORY,
        UnknownReason::Unreadable => EVIDENCE_UNREADABLE,
        UnknownReason::Off => ADAPTER_OFF,
        UnknownReason::EstimateExcluded => ESTIMATE_EXCLUDED,
        UnknownReason::Defined => "defined",
    }
}

/// The name of why the figures of a range are not trusted.
pub const fn distrust(reason: &Distrust) -> &'static str {
    match reason {
        Distrust::NoCalls => "no_calls",
        Distrust::PathsDisagree { .. } => "paths_disagree",
        Distrust::TokensAbsent { .. } => "tokens_absent",
        Distrust::CostAbsent { .. } => "cost_absent",
        Distrust::UnreadableRecords { .. } => "unreadable_records",
        Distrust::NothingJudged => "nothing_judged",
        Distrust::EstimateLinks { .. } => "estimate_links",
        Distrust::NoCost => "no_cost",
        Distrust::Unsettled { .. } => "unsettled",
    }
}

/// The name of why the figures of a measure by piece of work are not trusted
/// (ADR-119): a reason of the range has the word of its [`Distrust`] of
/// version 1, and each reason of work its own.
pub const fn work_distrust(reason: &WorkDistrust) -> &'static str {
    match reason {
        WorkDistrust::NoCalls => "no_calls",
        WorkDistrust::PathsDisagree { .. } => "paths_disagree",
        WorkDistrust::TokensAbsent { .. } => "tokens_absent",
        WorkDistrust::CostAbsent { .. } => "cost_absent",
        WorkDistrust::UnreadableRecords { .. } => "unreadable_records",
        WorkDistrust::NothingJudged => "nothing_judged",
        WorkDistrust::EstimateLinks { .. } => "estimate_links",
        WorkDistrust::EstimatePlaced { .. } => "estimate_placed",
        WorkDistrust::OutsideWork { .. } => "outside_work",
        WorkDistrust::NoPromptId { .. } => "no_prompt_id",
        WorkDistrust::NoCost => "no_cost",
        WorkDistrust::EstimateTies { .. } => "estimate_ties",
        WorkDistrust::UnsettledWork { .. } => "unsettled_work",
    }
}

/// The name of what a reason that the paths disagree says of the events of
/// the range, when it says anything: `none_received` when the events hold no
/// call of it; nothing is written when they hold one.
pub const fn range_events(events: RangeEvents) -> Option<&'static str> {
    match events {
        RangeEvents::Received => None,
        RangeEvents::NoneReceived => Some("none_received"),
    }
}

/// The name of the baseline a measure is reported with.
pub const fn baseline(baseline: Baseline) -> &'static str {
    match baseline {
        Baseline::NotKept => "not_kept",
    }
}

/// The name of how a record of a chain was kept: the value of the member `kept`
/// of `label` and `correct`.
pub const fn kept(kept: Kept) -> &'static str {
    match kept {
        Kept::New => "new",
        Kept::Already => "already",
    }
}

/// The name of what decided a commit's state.
pub const fn basis(basis: &Basis) -> &'static str {
    match basis {
        Basis::NotFollowed(_) => "not_followed",
        Basis::Missing(_) => NOT_IN_REPOSITORY,
        Basis::PresenceUnreadable { .. } => "presence_unreadable",
        Basis::Row { .. } => "row",
        Basis::Unreadable { .. } => EVIDENCE_UNREADABLE,
        Basis::Off { .. } => ADAPTER_OFF,
        Basis::EstimateExcluded { .. } => ESTIMATE_EXCLUDED,
        Basis::Otherwise => "otherwise",
    }
}

/// The name of what an adapter answered of a row.
pub const fn answer(answer: &Answer) -> &'static str {
    match answer {
        Answer::Holds(_) => "holds",
        Answer::DoesNotHold => "does_not_hold",
        Answer::Unreadable(_) => "unreadable",
        Answer::Off => "off",
    }
}

/// The name of whether the calls of a run are of a run that has a link
/// ([`LINKED`]), of a run the hook was seen of and that has none ([`NO_LINK`]),
/// or of a run the hook was not seen of ([`NOT_OBSERVED`]): the words the kind
/// of the links of a sorted entry writes for the same places and, for the two
/// places with no link, the words of the parts of `outcomes` (ADR-96).
pub const fn run_part(part: RunPart) -> &'static str {
    match part {
        RunPart::WithLink => LINKED,
        RunPart::Unlinked(place) => unlinked_run(place),
    }
}

// The names of the stops of a judgement that make the reason a commit is
// unknown are written once, here: `basis` gives them, and `unknown_reason` gives
// the reason the basis makes the same name (`Basis::unknown_reason`), so
// `basis.kind` and `unknown_reasons` name one stop alike.

/// The name of a commit the repository does not have, as a basis and as the
/// reason it makes.
const NOT_IN_REPOSITORY: &str = "not_in_repository";
/// The name of evidence that could not be read, as a basis and as the reason it
/// makes.
const EVIDENCE_UNREADABLE: &str = "evidence_unreadable";
/// The name of an adapter that is off, as a basis and as the reason it makes.
const ADAPTER_OFF: &str = "adapter_off";
/// The name of a row only an estimate held while estimates are excluded, as a
/// basis and as the reason it makes.
const ESTIMATE_EXCLUDED: &str = "estimate_excluded";

// The names of where following stopped (`Stop`) are written once, here: `stop`
// gives them, and `unknown_reason` gives the reason a stop makes the same name,
// so `followed`, `basis.stopped` and `unknown_reasons` name one stop alike.

/// The name of a stop at a fork, and of the reason it makes.
const FORKED: &str = "forked";
/// The name of a stop at a replacement not counted, and of the reason it makes.
const UNCOUNTED: &str = "uncounted";
/// The name of a stop where the chain came back, and of the reason it makes.
const RETURNS: &str = "returns";

/// The name of where following the replacements from a commit stopped.
pub const fn stop(stop: &Stop) -> &'static str {
    match stop {
        Stop::Forked { .. } => FORKED,
        Stop::Uncounted { .. } => UNCOUNTED,
        Stop::Returns { .. } => RETURNS,
    }
}

/// The name of where following the replacements from a commit ended: `stands`,
/// or the name of where it stopped.
pub const fn followed(followed: &Followed) -> &'static str {
    match followed {
        Followed::Stands { .. } => "stands",
        Followed::Stopped { stop: stopped, .. } => stop(stopped),
    }
}

/// The name of a field of a sighting, as a later sighting is said to differ in it.
pub const fn sighting_field(field: SightingField) -> &'static str {
    match field {
        SightingField::Run => "run",
        SightingField::Call => "call",
        SightingField::End => "end",
        SightingField::Span => "span",
    }
}

/// What a link says it was made by: `sightings` for a link the rule made from
/// the sightings of the hook, and `correction` for one a person's correction
/// made, not a sighting (ADR-79). A link of another origin has another value,
/// so a reader that does not know the value reads the link as not drawn from a
/// sighting.
pub const fn made_by(made: MadeBy) -> &'static str {
    match made {
        MadeBy::Sightings => "sightings",
        MadeBy::Correction => "correction",
    }
}

/// The name of the kind of evidence a link a correction made rests on. It is not
/// in [`evidence`], which names the evidence of a sighting.
pub const EVIDENCE_CORRECTION: &str = "correction";

/// The name of what a correction says of a run and a commit.
pub const fn says(says: Says) -> &'static str {
    match says {
        Says::Made => "made",
        Says::NotMade => "not_made",
    }
}

/// The name of the reason a commit is not linked after the corrections decided
/// it: the one place a reason of the corrections is named. The outcome that
/// links the commit has none, and is told from the others by
/// [`CorrectedOutcome::split`](crate::domain::link::correction::CorrectedOutcome::split),
/// so no reason is asked for it. Not in
/// [`unlinked_reason`], which names the rule's reasons.
pub const fn corrected_reason(why: Unlinking) -> &'static str {
    match why {
        Unlinking::NotCounted => "correction_not_counted",
        Unlinking::RunAmbiguous => "correction_run_ambiguous",
        Unlinking::Removed => "removed_by_correction",
    }
}

/// The states of a cost, of a call or of a scope: the one place their names
/// are written, so that a state has one name whichever value it is read from.
#[derive(Clone, Copy)]
enum CostState {
    NotComputed,
    Computed,
    Priced,
    Unpriced,
}

impl CostState {
    const fn name(self) -> &'static str {
        match self {
            Self::NotComputed => "not_computed",
            Self::Computed => "computed",
            Self::Priced => "priced",
            Self::Unpriced => "unpriced",
        }
    }
}

/// The name of the state of the cost of a call: priced, unpriced, or not
/// computed because no table was given.
pub const fn call_cost_state(cost: &CallCost<'_>) -> &'static str {
    match cost {
        CallCost::NotComputed => CostState::NotComputed,
        CallCost::Table(TableCost::Priced(_)) => CostState::Priced,
        CallCost::Table(TableCost::Unpriced(_)) => CostState::Unpriced,
    }
    .name()
}

/// The name of the state of the cost of a scope: computed, or not computed
/// because no table was given.
pub const fn scope_cost_state(cost: &ScopeCost<'_>) -> &'static str {
    match cost {
        ScopeCost::NotComputed => CostState::NotComputed,
        ScopeCost::Computed { .. } => CostState::Computed,
    }
    .name()
}

/// The name of whether a run computes a cost: computed when a table is given,
/// and not computed when none is. It is the name `scope_cost_state` gives the
/// cost of a scope that was priced with the same [`Pricing`].
pub const fn pricing_state(pricing: &Pricing<'_>) -> &'static str {
    match pricing {
        Pricing::NoTable => CostState::NotComputed,
        Pricing::Table(_) => CostState::Computed,
    }
    .name()
}

/// The name of whether the submission of a prompt that has calls was seen. Not
/// seen is not "did not happen" (TERM-28).
pub const fn submitted(submitted: Submitted) -> &'static str {
    match submitted {
        Submitted::Seen => "seen",
        Submitted::NotSeen => "not_seen",
    }
}

/// The name of the reason a call is outside every prompt: the path that could
/// have named its prompt carried no prompt id.
pub const fn outside_prompt(reason: OutsidePrompt) -> &'static str {
    match reason {
        OutsidePrompt::EventCarriedNone => "event_carried_none",
        OutsidePrompt::TranscriptCarriedNone => "transcript_carried_none",
        OutsidePrompt::EventCarriedNoneTranscriptNotRead => {
            "event_carried_none_transcript_not_read"
        }
    }
}

/// The name of the state of the prompts submitted with no call: `observed`
/// when the range holds a readable submission, whether or not any prompt has no
/// call, and `not_observed` when it holds none.
pub const fn seen_without_calls(seen: &SeenWithoutCalls) -> &'static str {
    match seen {
        SeenWithoutCalls::NotObserved { .. } => "not_observed",
        SeenWithoutCalls::Observed { .. } => "observed",
    }
}

/// The name of the reason a call that carries a prompt id is in no piece of
/// work (ADR-106).
pub const fn outside_work(reason: OutsideWork) -> &'static str {
    match reason {
        OutsideWork::StampedNone => "stamped_none",
        OutsideWork::SourcesDisagree => "sources_disagree",
        OutsideWork::MarksDisagree => "marks_disagree",
        OutsideWork::StampUndecided => "stamp_undecided",
        OutsideWork::StampMissing => "stamp_missing",
        OutsideWork::SubmissionNotSeen => "submission_not_seen",
    }
}

/// The name of the reason the path of a call of a subagent's run reached no
/// prompt (ADR-109): where it stopped, at the start of a run, at a tool call or
/// at an instruction, and why.
pub const fn run_stop(reason: RunStop) -> &'static str {
    match reason {
        RunStop::Start(why) => match why {
            StartStop::NotSeen => "run_start_not_seen",
            StartStop::NotCarried => "run_start_not_carried",
            StartStop::Disputed => "run_start_disputed",
            StartStop::Loops => "run_start_loops",
        },
        RunStop::ToolCall(why) => match why {
            ToolCallStop::NotSeen => "tool_call_not_seen",
            ToolCallStop::TieDisputed => "tie_disputed",
            ToolCallStop::ToolUseDisputed => "tool_use_disputed",
            ToolCallStop::RunDisagrees => "tool_call_run_disagrees",
            ToolCallStop::PromptNotCarried => "tool_call_prompt_not_carried",
            ToolCallStop::PromptUnreadable => "tool_call_prompt_unreadable",
            ToolCallStop::PromptsDisagree => "tool_call_prompts_disagree",
        },
        RunStop::Instruction(why) => match why {
            InstructionStopWord::NotSeen => "instruction_not_seen",
            InstructionStopWord::Disputed => "instruction_disputed",
            InstructionStopWord::PromptNotCarried => "instruction_prompt_not_carried",
            InstructionStopWord::NotConfirmed => "instruction_not_confirmed",
            InstructionStopWord::FromRun => "instruction_from_run",
            InstructionStopWord::NotReached => "instruction_not_reached",
            InstructionStopWord::OpeningNotUnique => "instruction_opening_not_unique",
        },
    }
}

/// The name of a run a call's path went up, as the member `step` of an item of
/// a line's `placed.steps` (ADR-109): `start` when the run answered its opening
/// instruction, `copied` when the call is a copy of a response of the run that
/// started it.
pub const fn place_step(step: &Step<'_>) -> &'static str {
    match step {
        Step::Start { .. } => "start",
        Step::Copied { .. } => "copied",
    }
}

/// The name of where a call's path ended, as a line's `placed.end` (ADR-109).
pub const fn place_end(end: &End<'_>) -> &'static str {
    match end {
        End::OwnPrompt { .. } => "own_prompt",
        End::NoPrompt(_) => "no_prompt",
        End::ToolCall(_) => "tool_call",
        End::Instruction { .. } => "instruction",
        End::Stopped(_) => "stopped",
    }
}

/// The name of the records of a tool call of the main run that named its
/// prompt, as a line's `placed.prompt_from`.
pub const fn prompt_from(from: PromptFrom) -> &'static str {
    match from {
        PromptFrom::Hook => "hook",
        PromptFrom::Transcript => "transcript",
        PromptFrom::Both => "both",
    }
}

/// The name of where a path stopped, as the member `at` of a line's
/// `placed.stopped_at`.
pub const fn stopped_at(stop: &PlaceStop<'_>) -> &'static str {
    match stop {
        PlaceStop::Start { .. } => "start",
        PlaceStop::ToolCall { .. } => "tool_call",
        PlaceStop::Instruction { .. } => "instruction",
    }
}

/// The name of the part of `report --by work` a call's place is summed in:
/// `groups`, `outside` or `no_prompt`, the names of the members `work.groups`,
/// `work.outside` and `work.no_prompt` of `report --by work`.
pub const fn work_part(slot: &WorkSlot<'_>) -> &'static str {
    match slot {
        WorkSlot::In { .. } => "groups",
        WorkSlot::Outside => "outside",
        WorkSlot::NoPrompt => "no_prompt",
    }
}

/// The reason of a call a work placement put in no piece of work
/// ([`crate::domain::work::CallWork::PlacedNone`]): the `reason` of a line's
/// `work`, and the member of the part `outside` of `report --by work` that
/// counts those calls.
pub const PLACED_NONE: &str = "placed_none";

/// The reason of a call whose place the work placements of a subject would
/// decide and that are not one chain
/// ([`crate::domain::work::CallWork::PlacementBroken`]): the `reason` of a
/// line's `work`, and the member of the part `outside` of `report --by work`
/// that counts those calls.
pub const PLACEMENT_BROKEN: &str = "placement_broken";

/// The name of what put a call in a piece of work: `stamp`, `tool_mark`
/// (ADR-112) or `placement`, the `by` of a line's `work`.
pub const fn placed_by(by: &PlacedBy) -> &'static str {
    match by {
        PlacedBy::Stamp => "stamp",
        PlacedBy::ToolMark => "tool_mark",
        PlacedBy::Placement(_) => "placement",
    }
}

/// The name of what put a prompt in its work before any placement: `stamp`
/// or `tool_mark` (ADR-112), the words of [`placed_by`].
pub const fn base_by(by: BaseBy) -> &'static str {
    match by {
        BaseBy::Stamp => "stamp",
        BaseBy::ToolMark => "tool_mark",
    }
}

/// The name of what named a piece of work for a prompt (ADR-112): a source of
/// its stamp, `stamp_variable`, `stamp_session` or `stamp_worktree`, or
/// `tool_mark`.
pub const fn named_by(by: &NamedBy) -> &'static str {
    match by {
        NamedBy::Stamp(StampSource::Variable) => "stamp_variable",
        NamedBy::Stamp(StampSource::SessionScope) => "stamp_session",
        NamedBy::Stamp(StampSource::WorktreeScope) => "stamp_worktree",
        NamedBy::ToolMark(_) => "tool_mark",
    }
}

/// The name of the worktree a tie of a call of a marking tool names
/// (ADR-112): `in`, `not_in_worktree` or `unreadable`, the words of the file.
pub const fn call_worktree(worktree: &CallWorktree) -> &'static str {
    match worktree {
        CallWorktree::In(_) => "in",
        CallWorktree::NotInWorktree => "not_in_worktree",
        CallWorktree::Unreadable => "unreadable",
    }
}

/// The name of the reason one of tokenprobe's tools refused to write
/// (ADR-112): the `reason` of the tool's error.
pub const fn tool_call_refused(reason: &ToolCallRefused) -> &'static str {
    match reason {
        ToolCallRefused::NotTied => "not_tied",
        ToolCallRefused::CallIdInSessions => "call_id_in_sessions",
        ToolCallRefused::TieDisputed => "tie_disputed",
        ToolCallRefused::TieUnread(_) => "tie_unread",
        ToolCallRefused::OtherTool => "other_tool",
        ToolCallRefused::WorktreeNotTied(_) => "worktree_not_tied",
    }
}

/// The name of a part of a group: `record` or `estimate`, the `tie` of a
/// line's `work` and a member of a group of `report --by work`.
pub const fn tie(part: Tie) -> &'static str {
    match part {
        Tie::Record => "record",
        Tie::Estimate => "estimate",
    }
}

/// The name of a source a stamp read the work of a prompt from.
pub const fn stamp_source(source: StampSource) -> &'static str {
    match source {
        StampSource::Variable => "variable",
        StampSource::SessionScope => "session_scope",
        StampSource::WorktreeScope => "worktree_scope",
    }
}

/// The name of the kind of a scope of work marks.
pub const fn work_scope(scope: &WorkScope) -> &'static str {
    match scope {
        WorkScope::Session(_) => "session",
        WorkScope::Worktree(_) => "worktree",
    }
}

/// The name of what a work mark says of its scope.
pub const fn work_says(says: &WorkSays) -> &'static str {
    match says {
        WorkSays::Start { .. } => "start",
        WorkSays::Continue { .. } => "continue",
        WorkSays::Stop => "stop",
    }
}

/// The name of the basis of a work placement: the word of the member `basis`
/// of its file, of a line and of the intake.
pub const fn placement_basis(basis: PlacementBasis) -> &'static str {
    match basis {
        PlacementBasis::Estimate => "estimate",
        PlacementBasis::Stated => "stated",
        PlacementBasis::Test => "test",
    }
}

/// The name of the kind of the subject of a work placement.
pub const fn placement_subject(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Prompt => "prompt",
        SubjectKind::Call => "call",
        SubjectKind::Commit => "commit",
    }
}

/// The name of what a work placement says, as a word: `work` for a piece of
/// work, whose id is written beside it.
pub const fn placement_says(says: &PlacementSays) -> &'static str {
    match says {
        PlacementSays::Work(_) => "work",
        PlacementSays::NoWork => "none",
        PlacementSays::Withdraw => "withdraw",
    }
}

/// The name of how the work placements of a subject fail to be one chain.
pub const fn chain_breakage(breakage: ChainBreakage) -> &'static str {
    match breakage {
        ChainBreakage::Branch => "branch",
        ChainBreakage::Unreached => "unreached",
        ChainBreakage::Unread => "unread",
    }
}

/// The name of why a work placement is not accepted: the `reason` of a line of
/// `work place`.
pub const fn placement_refused(refused: &PlacementRefused) -> &'static str {
    match refused {
        PlacementRefused::UnknownPrompt => "unknown_prompt",
        PlacementRefused::UnknownCall => "unknown_call",
        PlacementRefused::CallSessionDiffers { .. } => "call_session_differs",
        PlacementRefused::Undeclared(_) => "undeclared",
        PlacementRefused::MethodMissing => "method_missing",
        PlacementRefused::NothingToWithdraw => "nothing_to_withdraw",
        PlacementRefused::KeyDiffers(_) => "key_differs",
        PlacementRefused::KeyChainMoved { .. } => "key_chain_moved",
        PlacementRefused::ChainBroken(_) => "chain_broken",
        PlacementRefused::Differs => "differs",
        PlacementRefused::CommitNotInRepository(_) => "commit_not_in_repository",
        PlacementRefused::RepositoryUnreadable { .. } => "repository_unreadable",
    }
}

/// The name of what a line of `work place` came to: the `result` of the line.
pub const fn line_result(result: &LineResult) -> &'static str {
    match result {
        LineResult::Kept => "kept",
        LineResult::Already => "already",
        LineResult::Refused(_) => "refused",
        LineResult::NotChecked => "not_checked",
        LineResult::NotWritten => "not_written",
    }
}

/// The name of how much of a batch of `work place` was written.
pub const fn written(written: Written) -> &'static str {
    match written {
        Written::All => "all",
        Written::None => "none",
        Written::Part => "part",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroU64;

    use super::*;
    use crate::domain::call::{Calls, Received};
    use crate::domain::commit::fixtures::{amended, commit, made};
    use crate::domain::commit::{CommitHash, EntryKind, JournalEntry, ObjectHash};
    use crate::domain::ids::{AgentId, ModelId, SessionId};
    use crate::domain::journal::{
        HeadMarks, JournalId, JournalMark, JournalPlace, JournalsNow, PlacedEntry, Position, Tail,
    };
    use crate::domain::kind::KindLabel;
    use crate::domain::link::correction::Corrections;
    use crate::domain::link::links::fixtures::{
        adding, identified, kept_sightings, ledger, seen, succeeded,
    };
    use crate::domain::link_account::LinkAccount;
    use crate::domain::nonempty::NonEmpty;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::outcome::{
        Definition, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion, RefName,
        RefPrefix, RefTarget, Rule, Unit,
    };
    use crate::domain::price::{
        ModelPrices, Period, PriceEntry, PriceTable, Pricing, TableDate, TableDigest, TableRef,
        TableVersion,
    };
    use crate::domain::time::Timestamp;
    use crate::domain::totals::Totals;

    fn all_distinct(names: &[&str]) -> bool {
        names.iter().collect::<BTreeSet<_>>().len() == names.len()
    }

    #[test]
    fn each_reason_a_measure_is_withheld_has_its_own_name() {
        let share = crate::domain::measure::CostShare::of(
            "1".parse().expect("a decimal"),
            "2".parse().expect("a decimal"),
        )
        .expect("a whole");
        let reasons = [
            Distrust::NoCalls,
            Distrust::PathsDisagree {
                calls: 1,
                events: RangeEvents::Received,
            },
            Distrust::TokensAbsent { calls: 1 },
            Distrust::CostAbsent { calls: 1 },
            Distrust::UnreadableRecords { count: 1 },
            Distrust::NothingJudged,
            Distrust::EstimateLinks {
                links: 1,
                judged: 1,
            },
            Distrust::NoCost,
            Distrust::Unsettled { share },
        ];
        let names: Vec<&str> = reasons.iter().map(distrust).collect();
        assert_eq!(
            names,
            [
                "no_calls",
                "paths_disagree",
                "tokens_absent",
                "cost_absent",
                "unreadable_records",
                "nothing_judged",
                "estimate_links",
                "no_cost",
                "unsettled",
            ]
        );
        assert!(all_distinct(&names));
        assert_eq!(baseline(Baseline::NotKept), "not_kept");
    }

    #[test]
    fn the_events_of_a_range_are_named_only_when_they_hold_no_call_of_it() {
        assert_eq!(range_events(RangeEvents::Received), None);
        assert_eq!(
            range_events(RangeEvents::NoneReceived),
            Some("none_received")
        );
    }

    #[test]
    fn a_finding_is_named_as_the_members_of_the_documents_that_count_findings() {
        let names: Vec<&str> = FindingKind::ALL.into_iter().map(finding).collect();
        assert_eq!(
            names,
            [
                "tokens_differ",
                "split_differs",
                "several_transcript_observations",
                "fields_differ",
                "split_mismatch",
                "differing_received",
                "copied",
            ]
        );
        assert!(all_distinct(&names));
    }

    #[test]
    fn where_a_call_stands_is_named_as_the_members_that_count_the_calls_in_it() {
        let names: Vec<&str> = Standing::ALL.into_iter().map(standing).collect();
        assert_eq!(
            names,
            [
                "agreeing",
                "agreeing_marked",
                "outside_record",
                "missing_from_record",
                "missing_from_events",
                "in_disagreement",
            ]
        );
        assert!(all_distinct(&names));
    }

    #[test]
    fn the_state_of_the_kind_of_a_call_is_named_and_the_names_differ() {
        let label = KindLabel::new("example-upkeep");
        let names = [
            call_kind(&CallKind::NoEvent),
            call_kind(&CallKind::Event(EventKind::Unrecorded(label.clone()))),
            call_kind(&CallKind::Event(EventKind::Unlisted(label))),
            call_kind(&CallKind::Event(EventKind::NotStated)),
        ];
        assert_eq!(names, ["no_event", "unrecorded", "unlisted", "not_stated"]);
        assert!(all_distinct(&names));
    }

    #[test]
    fn a_kind_is_named_by_its_state_and_never_by_the_label_the_provider_wrote() {
        let one = CallKind::Event(EventKind::Unrecorded(KindLabel::new("a")));
        let other = CallKind::Event(EventKind::Unrecorded(KindLabel::new("b")));
        assert_eq!(call_kind(&one), call_kind(&other));
    }

    #[test]
    fn the_direction_of_a_copy_is_named_and_the_names_differ() {
        let sessions =
            NonEmpty::new(vec![SessionId::try_from("sb").expect("valid")]).expect("one session");
        let names = [
            same_response(&SameResponse::CopiedInto(sessions.clone())),
            same_response(&SameResponse::AlsoIn(sessions)),
        ];
        assert_eq!(names, ["from_event", "unknown"]);
        assert!(all_distinct(&names));
    }

    #[test]
    fn a_reason_for_an_unpriced_call_is_named_in_the_order_the_reasons_are_tried() {
        let names: Vec<&str> = UnpricedKind::ALL.into_iter().map(unpriced).collect();
        assert_eq!(
            names,
            [
                "tokens_absent",
                "time_absent",
                "model_not_in_table",
                "not_in_effect",
                "split_absent",
                "split_mismatch",
            ]
        );
        assert!(all_distinct(&names));
    }

    #[test]
    fn the_reasons_a_value_is_absent_are_named() {
        let names = [
            absent(AbsentReason::NotCarried),
            absent(AbsentReason::AmbiguousTranscript),
        ];
        assert_eq!(names, ["not_carried", "ambiguous_transcript"]);
        assert!(all_distinct(&names));
    }

    #[test]
    fn the_paths_that_observed_a_call_are_named() {
        let names = [
            presence(ObservedBy::EventOnly),
            presence(ObservedBy::TranscriptOnly),
            presence(ObservedBy::Both),
        ];
        assert_eq!(names, ["event_only", "transcript_only", "both"]);
        assert!(all_distinct(&names));
    }

    #[test]
    fn the_fields_the_paths_can_disagree_about_are_named() {
        let names = [
            call_field(CallField::Session),
            call_field(CallField::Run),
            call_field(CallField::Model),
        ];
        assert_eq!(names, ["session", "run", "model"]);
        assert!(all_distinct(&names));
    }

    #[test]
    fn a_run_and_its_parent_are_named_by_their_kind_and_never_by_an_id() {
        let agent = AgentId::try_from("main").expect("valid agent id");
        assert_eq!(run_kind(&RunRef::Main), "main");
        assert_eq!(
            run_kind(&RunRef::Agent {
                id: agent.clone(),
                parent: Parent::Main,
            }),
            "agent",
            "an agent whose id is `main` is still an agent"
        );
        assert_eq!(parent_kind(&Parent::Main), "main");
        assert_eq!(parent_kind(&Parent::Agent(agent.clone())), "agent");
        let places = [
            run_kind(&RunRef::Main),
            run_kind(&RunRef::Agent {
                id: agent.clone(),
                parent: Parent::Main,
            }),
        ];
        assert!(all_distinct(&places));
        assert!(all_distinct(&[
            parent_kind(&Parent::Main),
            parent_kind(&Parent::Agent(agent)),
        ]));
    }

    #[test]
    fn a_currency_is_named() {
        assert_eq!(currency(Currency::Usd), "usd");
        let names: Vec<&str> = Currency::ALL.into_iter().map(currency).collect();
        assert!(all_distinct(&names));
    }

    fn table() -> PriceTable {
        PriceTable::new(
            TableRef::new(
                TableVersion::try_from("example-v").expect("valid version"),
                TableDate::new(0).expect("in range"),
                Currency::Usd,
                TableDigest::from_sha256(&[0; 32]),
            ),
            vec![PriceEntry::new(
                ModelId::try_from("example-model-small").expect("valid model id"),
                Period::new(Timestamp::from_unix_nanos(0), None).expect("a period"),
                ModelPrices::new(
                    "1".parse().expect("valid"),
                    "1".parse().expect("valid"),
                    "1".parse().expect("valid"),
                    "1".parse().expect("valid"),
                    "1".parse().expect("valid"),
                )
                .expect("prices within the scale limit"),
            )],
        )
        .expect("a table")
    }

    #[test]
    fn the_state_of_the_cost_of_a_call_is_priced_unpriced_or_not_computed() {
        let calls = Calls::from_evidence(
            [
                FactSpec::event("r1").model("example-model-small"),
                FactSpec::event("r2").model("example-model-unknown"),
            ]
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated)),
            Vec::new(),
        )
        .expect("no duplicate key");
        let table = table();
        let states = |pricing: Pricing<'_>| -> Vec<&'static str> {
            calls
                .iter()
                .map(|call| call_cost_state(&pricing.price(call).expect("fits")))
                .collect()
        };
        assert_eq!(
            states(Pricing::Table(&table)),
            ["priced", "unpriced"],
            "r1 is for a model the table has, r2 is not"
        );
        assert_eq!(states(Pricing::NoTable), ["not_computed", "not_computed"]);
        // The three states are three names.
        let mut seen: Vec<&str> = states(Pricing::Table(&table));
        seen.extend(states(Pricing::NoTable).into_iter().take(1));
        assert!(all_distinct(&seen));
    }

    #[test]
    fn the_state_of_the_cost_of_a_scope_is_computed_or_not_computed() {
        let calls = Calls::from_evidence(Vec::new(), Vec::new()).expect("no calls");
        let table = table();
        let without = Totals::of(&calls, &Pricing::NoTable).expect("fits");
        let with = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        assert_eq!(scope_cost_state(&without.all().cost()), "not_computed");
        assert_eq!(scope_cost_state(&with.all().cost()), "computed");
        assert!(all_distinct(&[
            scope_cost_state(&without.all().cost()),
            scope_cost_state(&with.all().cost()),
        ]));
    }

    #[test]
    fn whether_a_run_computes_a_cost_has_the_name_of_the_state_of_the_cost_of_its_scopes() {
        let calls = Calls::from_evidence(Vec::new(), Vec::new()).expect("no calls");
        let table = table();
        for pricing in [Pricing::NoTable, Pricing::Table(&table)] {
            let totals = Totals::of(&calls, &pricing).expect("fits");
            assert_eq!(
                pricing_state(&pricing),
                scope_cost_state(&totals.all().cost())
            );
        }
        assert_eq!(pricing_state(&Pricing::NoTable), "not_computed");
        assert_eq!(pricing_state(&Pricing::Table(&table)), "computed");
    }

    /// One entry read as added, made with the public values of the journals.
    fn one_placed_entry() -> NonEmpty<PlacedEntry> {
        let hash = |digit: char| {
            let text = digit.to_string().repeat(40);
            CommitHash::from_object(ObjectHash::try_from(text.as_str()).expect("40 hex digits"))
        };
        let newest = JournalEntry::new(hash('1'), EntryKind::Other { old: None });
        let added = JournalEntry::new(
            hash('2'),
            EntryKind::Other {
                old: Some(hash('1')),
            },
        );
        let place = JournalPlace::new(NonZeroU64::new(3).expect("a place is 1 or more"));
        let mark = JournalMark::Kept(Position::new(place, newest.clone()));
        let journal = JournalId::from_sha256(&[1; 32]);
        let marks = HeadMarks::new(NonEmpty::with_head((journal, mark), vec![])).expect("one");
        let now = JournalsNow::new(vec![]).expect("none listed");
        let spans = marks.since(&now, |_| Tail::Entries(vec![newest.clone(), added.clone()]));
        NonEmpty::new(spans.added()).expect("one entry was added")
    }

    #[test]
    fn the_kinds_of_evidence_and_their_strengths_are_named_and_the_names_differ() {
        let held = one_placed_entry();
        let kinds = [
            evidence(&Evidence::NamedAndAdded(held.clone())),
            evidence(&Evidence::NamedOnly),
            evidence(&Evidence::AddedOnly(held.clone())),
            evidence(&Evidence::AddedInFailedCall(held)),
        ];
        assert_eq!(
            kinds,
            [
                "named_and_added",
                "named_only",
                "added_only",
                "added_in_failed_call"
            ]
        );
        assert!(all_distinct(&kinds));
        let strengths = [strength(Strength::Record), strength(Strength::Estimate)];
        assert_eq!(strengths, ["record", "estimate"]);
        assert!(all_distinct(&strengths));
    }

    #[test]
    fn each_reason_a_short_hash_names_no_commit_is_named_and_listed_once() {
        let names: Vec<&str> = ShortReason::ALL.into_iter().map(short_reason).collect();
        assert_eq!(
            names,
            ["not_found", "several", "not_a_commit", "unanswered"]
        );
        assert!(all_distinct(&names));
        let listed: BTreeSet<ShortReason> = ShortReason::ALL.into_iter().collect();
        assert_eq!(listed.len(), ShortReason::ALL.len());
    }

    #[test]
    fn each_reason_a_journal_gave_no_span_is_named_and_listed_once() {
        let names: Vec<&str> = Unread::ALL.into_iter().map(unread).collect();
        assert_eq!(
            names,
            [
                "lost_too_short",
                "lost_entry_differs",
                "worktree_gone",
                "off_now",
                "unreadable_now",
                "no_position_off",
                "no_position_no_entries",
                "no_position_unreadable",
                "unmarked_on",
                "unmarked_unreadable",
            ]
        );
        assert!(all_distinct(&names));
        let listed: BTreeSet<Unread> = Unread::ALL.into_iter().collect();
        assert_eq!(listed.len(), Unread::ALL.len());
    }

    #[test]
    fn a_run_part_a_field_of_a_sighting_and_where_following_ended_are_named() {
        let parts = [
            run_part(RunPart::WithLink),
            run_part(RunPart::Unlinked(UnlinkedRun::Sighted)),
            run_part(RunPart::Unlinked(UnlinkedRun::NotObserved)),
        ];
        assert_eq!(parts, ["linked", "no_link", "not_observed"]);
        assert!(all_distinct(&parts));

        let fields = [
            sighting_field(SightingField::Run),
            sighting_field(SightingField::Call),
            sighting_field(SightingField::End),
            sighting_field(SightingField::Span),
        ];
        assert_eq!(fields, ["run", "call", "end", "span"]);
        assert!(all_distinct(&fields));

        let at = CommitHash::from_object(
            ObjectHash::try_from("3".repeat(40).as_str()).expect("40 hex digits"),
        );
        let others = NonEmpty::with_head(at.clone(), vec![]);
        let ended = [
            followed(&Followed::Stands {
                now: at.clone(),
                through: vec![],
            }),
            followed(&Followed::Stopped {
                stop: Stop::Forked {
                    at: at.clone(),
                    first: at.clone(),
                    rest: others,
                },
                through: vec![],
            }),
            followed(&uncounted()),
            followed(&Followed::Stopped {
                stop: Stop::Returns { at },
                through: vec![],
            }),
        ];
        assert_eq!(ended, ["stands", "forked", "uncounted", "returns"]);
        assert!(all_distinct(&ended));
    }

    /// Each way a run with no counted link is told apart, the one the output
    /// lists first being the run the hook was seen in the session of.
    fn runs_with_no_link() -> [UnlinkedRun; 2] {
        [UnlinkedRun::Sighted, UnlinkedRun::NotObserved]
    }

    #[test]
    fn the_kind_of_the_links_of_a_run_with_none_is_the_name_of_its_outcome_part() {
        for unlinked in runs_with_no_link() {
            let outcome = RunOutcome::Unlinked(unlinked);
            assert_eq!(
                run_links(outcome),
                outcome_part(outcome.part()),
                "{unlinked:?}"
            );
        }
        // The bytes, so that what agrees is not two names that moved together.
        let kinds: Vec<&str> = runs_with_no_link()
            .into_iter()
            .map(|unlinked| run_links(RunOutcome::Unlinked(unlinked)))
            .collect();
        assert_eq!(kinds, ["no_link", "not_observed"]);
        assert_eq!(kinds, [NO_LINK, NOT_OBSERVED]);
    }

    /// Where following stopped at a replacement the policy does not count: commit
    /// 1 is a record, and commit 2 amends it and is only added, not named, so the
    /// replacement is an estimate and not followed under records only. A
    /// `Replacement` has no public constructor, so the value comes from the
    /// account that follows, as it does in a program.
    fn uncounted() -> Followed {
        let s1 = seen("s1");
        let first = identified(&s1, "t1", succeeded(&[1]), adding(vec![made(Some(2), 1)]));
        let amend = identified(&s1, "t2", succeeded(&[]), adding(vec![amended(1, 2)]));
        let account = LinkAccount::of(
            ledger(&[("s1", RunRef::Main)]),
            &kept_sightings(vec![first, amend]),
            &Corrections::default(),
            EvidencePolicy::RecordsOnly,
            None,
            &Pricing::NoTable,
        )
        .expect("fits");
        let followed = account
            .commits()
            .find(|judged| judged.commit() == &commit(1))
            .map(|judged| judged.followed().clone())
            .expect("commit 1 is linked");
        assert!(
            matches!(
                followed,
                Followed::Stopped {
                    stop: Stop::Uncounted { .. },
                    ..
                }
            ),
            "{followed:?}"
        );
        followed
    }

    /// A definition of one row, estimates excluded, to judge a followed end.
    fn definition() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            Unit::Run,
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                Condition::PullRequest(PullRequestState::Merged),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    #[test]
    fn a_stop_has_one_name_as_an_end_and_as_a_reason() {
        let forked = Followed::Stopped {
            stop: Stop::Forked {
                at: commit(4),
                first: commit(5),
                rest: NonEmpty::with_head(commit(6), vec![]),
            },
            through: vec![],
        };
        let returns = Followed::Stopped {
            stop: Stop::Returns { at: commit(4) },
            through: vec![],
        };
        let stops = [
            (forked, "forked"),
            (uncounted(), "uncounted"),
            (returns, "returns"),
        ];
        for (stop, name) in stops {
            let verdict = definition().judge(
                &stop,
                |_| crate::domain::outcome::Presence::Present,
                |_, _| Answer::Off,
            );
            let reason = verdict.unknown_reason().expect("a stop is unknown");
            assert_eq!(followed(&stop), name, "{stop:?}");
            assert_eq!(unknown_reason(reason), name, "{stop:?}");
            assert_eq!(followed(&stop), unknown_reason(reason), "{stop:?}");
            // The stop itself, named by the one mapping and by `stop` alone.
            let Followed::Stopped { stop: ended, .. } = &stop else {
                panic!("a stop was expected: {stop:?}");
            };
            assert_eq!(
                super::stop(ended),
                unknown_reason(UnknownReason::of_stop(ended)),
                "{ended:?}"
            );
            assert_eq!(followed(&stop), super::stop(ended), "{ended:?}");
        }
    }

    #[test]
    fn what_a_correction_says_and_what_made_a_link_are_named_apart_from_a_sightings() {
        let said = [says(Says::Made), says(Says::NotMade)];
        assert_eq!(said, ["made", "not_made"]);
        assert!(all_distinct(&said));
        assert_eq!(made_by(MadeBy::Correction), "correction");
        assert_eq!(made_by(MadeBy::Sightings), "sightings");
        assert_ne!(made_by(MadeBy::Correction), made_by(MadeBy::Sightings));
        // The name of a link a correction made is not the name of a kind of
        // evidence of a sighting.
        let evidence_names = [
            evidence(&Evidence::NamedOnly),
            evidence(&Evidence::NamedAndAdded(one_placed_entry())),
            evidence(&Evidence::AddedOnly(one_placed_entry())),
            evidence(&Evidence::AddedInFailedCall(one_placed_entry())),
        ];
        assert!(!evidence_names.contains(&EVIDENCE_CORRECTION));
    }

    #[test]
    fn the_reasons_of_the_corrections_are_named_in_the_order_the_crate_documents_and_differ_from_the_rules()
     {
        // The crate doc's list of `reason`, in the order the reasons are tried.
        let documented = [
            "correction_run_ambiguous",
            "correction_not_counted",
            "removed_by_correction",
        ];
        let named: Vec<&str> = Unlinking::ALL.into_iter().map(corrected_reason).collect();
        assert_eq!(named, documented);
        // The rule's reasons are values the domain alone can make, so they are
        // written here as the crate doc lists them, after the three.
        let rules = [
            "spans_overlap",
            "several_runs",
            "run_ambiguous",
            "estimate_not_counted",
        ];
        let all: Vec<&str> = documented.into_iter().chain(rules).collect();
        assert!(all_distinct(&all));
    }

    #[test]
    fn the_names_an_outcome_definition_file_writes_are_pinned_and_differ() {
        // These are the file format of an outcome definition (`infra::definition`):
        // a file written today is read by the same names tomorrow.
        let states: Vec<&str> = OutcomeState::ALL.into_iter().map(outcome_state).collect();
        assert_eq!(states, ["yield", "loss", "pending", "unknown"]);
        assert!(all_distinct(&states));

        let switches = [
            estimates_switch(EvidencePolicy::RecordsOnly),
            estimates_switch(EvidencePolicy::WithEstimates),
        ];
        assert_eq!(switches, ["excluded", "counted"]);
        assert!(all_distinct(&switches));

        let units: Vec<&str> = Unit::ALL.into_iter().map(unit).collect();
        assert_eq!(units, ["run", "work"]);
        assert!(all_distinct(&units));

        let stated: Vec<&str> = WorkStated::ALL.into_iter().map(work_stated).collect();
        assert_eq!(stated, ["done", "dropped"]);
        assert!(all_distinct(&stated));

        let pull_requests = [
            pull_request_state(PullRequestState::Merged),
            pull_request_state(PullRequestState::Open),
        ];
        assert_eq!(pull_requests, ["merged", "open"]);
        assert!(all_distinct(&pull_requests));

        let main = RefName::try_from("refs/heads/main").expect("valid");
        let kinds = [
            condition_kind(&Condition::Reachable(RefTarget::Exact(main.clone()))),
            condition_kind(&Condition::Reachable(RefTarget::Prefix(
                RefPrefix::try_from("refs/tags/").expect("valid"),
            ))),
            condition_kind(&Condition::Reverted(main)),
            condition_kind(&Condition::PullRequest(PullRequestState::Merged)),
        ];
        assert_eq!(
            kinds,
            ["reachable", "reachable", "reverted", "pull_request"]
        );
        assert!(all_distinct(&kinds[1..]));
    }

    #[test]
    fn the_parts_of_an_outcome_account_are_named_and_a_states_part_has_the_states_name() {
        let parts: Vec<&str> = OutcomePart::ALL.into_iter().map(outcome_part).collect();
        assert_eq!(
            parts,
            [
                "yield",
                "loss",
                "pending",
                "unknown",
                "mixed",
                "no_link",
                "not_observed"
            ]
        );
        assert!(all_distinct(&parts));
        for state in OutcomeState::ALL {
            assert_eq!(
                outcome_part(OutcomePart::State(state)),
                outcome_state(state)
            );
        }
    }

    #[test]
    fn why_a_commit_is_unknown_what_decided_it_and_what_a_row_answered_are_named() {
        let reasons = [
            unknown_reason(UnknownReason::Forked),
            unknown_reason(UnknownReason::Uncounted),
            unknown_reason(UnknownReason::Returns),
            unknown_reason(UnknownReason::Missing),
            unknown_reason(UnknownReason::Unreadable),
            unknown_reason(UnknownReason::Off),
            unknown_reason(UnknownReason::EstimateExcluded),
            unknown_reason(UnknownReason::Defined),
        ];
        assert_eq!(
            reasons,
            [
                "forked",
                "uncounted",
                "returns",
                "not_in_repository",
                "evidence_unreadable",
                "adapter_off",
                "estimate_excluded",
                "defined",
            ]
        );
        assert!(all_distinct(&reasons));

        let at = CommitHash::from_object(
            ObjectHash::try_from("4".repeat(40).as_str()).expect("40 hex digits"),
        );
        let bases = [
            basis(&Basis::NotFollowed(Stop::Forked {
                at: at.clone(),
                first: at.clone(),
                rest: NonEmpty::with_head(at.clone(), vec![]),
            })),
            basis(&Basis::Missing(at.clone())),
            basis(&Basis::PresenceUnreadable {
                now: at,
                reason: "why".to_owned(),
            }),
            basis(&Basis::Row {
                row: 0,
                strength: Strength::Record,
            }),
            basis(&Basis::Unreadable {
                row: 0,
                reason: "why".to_owned(),
            }),
            basis(&Basis::Off { row: 0 }),
            basis(&Basis::EstimateExcluded { row: 0 }),
            basis(&Basis::Otherwise),
        ];
        assert_eq!(
            bases,
            [
                "not_followed",
                "not_in_repository",
                "presence_unreadable",
                "row",
                "evidence_unreadable",
                "adapter_off",
                "estimate_excluded",
                "otherwise",
            ]
        );
        assert!(all_distinct(&bases));
        // A basis that makes a commit unknown has the name of its reason.
        assert_eq!(bases[1], reasons[3]);
        assert_eq!(bases[4], reasons[4]);
        assert_eq!(bases[5], reasons[5]);
        assert_eq!(bases[6], reasons[6]);

        let answers = [
            answer(&Answer::Holds(Strength::Record)),
            answer(&Answer::DoesNotHold),
            answer(&Answer::Unreadable("why".to_owned())),
            answer(&Answer::Off),
        ];
        assert_eq!(answers, ["holds", "does_not_hold", "unreadable", "off"]);
        assert!(all_distinct(&answers));
    }

    #[test]
    fn a_basis_has_the_name_of_the_reason_it_makes_a_commit_unknown_where_both_are_one_stop() {
        use crate::domain::outcome::Presence as InRepository;

        let stands = Followed::Stands {
            now: commit(1),
            through: vec![],
        };
        // Each verdict is judged by the domain, so its reason is the one its
        // basis makes (`Basis::unknown_reason`), not one written here.
        let judged = [
            definition().judge(&stands, |_| InRepository::Missing, |_, _| Answer::Off),
            definition().judge(
                &stands,
                |_| InRepository::Present,
                |_, _| Answer::Unreadable("why".to_owned()),
            ),
            definition().judge(&stands, |_| InRepository::Present, |_, _| Answer::Off),
            definition().judge(
                &stands,
                |_| InRepository::Present,
                |_, _| Answer::Holds(Strength::Estimate),
            ),
        ];
        let named: Vec<(&str, &str)> = judged
            .iter()
            .map(|verdict| {
                let reason = verdict.unknown_reason().expect("each is unknown");
                (basis(verdict.basis()), unknown_reason(reason))
            })
            .collect();
        assert_eq!(
            named,
            [
                ("not_in_repository", "not_in_repository"),
                ("evidence_unreadable", "evidence_unreadable"),
                ("adapter_off", "adapter_off"),
                ("estimate_excluded", "estimate_excluded"),
            ]
        );

        // A presence the repository could not say has a name of its own, and
        // makes the reason of evidence that could not be read.
        let unsaid = definition().judge(
            &stands,
            |_| InRepository::Unreadable("why".to_owned()),
            |_, _| Answer::Off,
        );
        assert_eq!(basis(unsaid.basis()), "presence_unreadable");
        assert_eq!(
            unknown_reason(unsaid.unknown_reason().expect("unknown")),
            "evidence_unreadable"
        );
    }

    #[test]
    fn how_a_record_was_kept_is_named_and_the_names_differ() {
        let names = [kept(Kept::New), kept(Kept::Already)];
        assert_eq!(names, ["new", "already"]);
        assert!(all_distinct(&names));
    }

    #[test]
    fn the_names_of_classification_differ_and_a_place_has_the_name_of_a_run_there() {
        assert_eq!(run_place(RunPlace::Main), run_kind(&RunRef::Main));
        assert_eq!(run_place(RunPlace::Agent), "agent");
        let slots = ShareSlot::ALL.map(share_slot);
        assert_eq!(
            slots,
            ["direct", "indirect", "unclassified", "not_observed"]
        );
        assert!(all_distinct(&slots));
        assert!(all_distinct(&NotAKind::ALL.map(NotAKind::name)));
    }

    #[test]
    fn the_place_a_hook_named_has_the_name_of_the_same_place_of_a_run_of_the_ledger() {
        let agent = AgentId::try_from("a1").expect("valid agent id");
        assert_eq!(seen_place(&SeenPlace::Main), run_kind(&RunRef::Main));
        let seen_agent = SeenPlace::Agent(agent.clone());
        let in_ledger = RunRef::Agent {
            id: agent,
            parent: Parent::Main,
        };
        assert_eq!(seen_place(&seen_agent), run_kind(&in_ledger));
        assert!(all_distinct(&[
            seen_place(&SeenPlace::Main),
            seen_place(&seen_agent),
        ]));
    }

    #[test]
    fn every_word_of_the_prompt_axis_is_distinct_and_snake_case() {
        let submissions = [submitted(Submitted::Seen), submitted(Submitted::NotSeen)];
        assert_eq!(submissions, ["seen", "not_seen"]);

        let reasons = [
            outside_prompt(OutsidePrompt::EventCarriedNone),
            outside_prompt(OutsidePrompt::TranscriptCarriedNone),
            outside_prompt(OutsidePrompt::EventCarriedNoneTranscriptNotRead),
        ];
        assert_eq!(
            reasons,
            [
                "event_carried_none",
                "transcript_carried_none",
                "event_carried_none_transcript_not_read",
            ]
        );

        let states = [
            seen_without_calls(&SeenWithoutCalls::Observed {
                prompts: Vec::new(),
                damaged_files: 0,
            }),
            seen_without_calls(&SeenWithoutCalls::NotObserved { damaged_files: 0 }),
        ];
        assert_eq!(states, ["observed", "not_observed"]);

        // The state does not depend on the count of damaged files it carries.
        assert_eq!(
            seen_without_calls(&SeenWithoutCalls::NotObserved { damaged_files: 3 }),
            states[1]
        );

        let all: Vec<&str> = submissions
            .into_iter()
            .chain(reasons)
            .chain(states)
            .collect();
        assert!(all_distinct(&all), "{all:?}");
        for entry in all {
            let in_words = entry
                .split('_')
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase()));
            assert!(in_words, "{entry} is not snake case");
        }
    }

    #[test]
    fn every_reason_a_path_stops_has_its_own_word_apart_from_the_prompt_reasons() {
        let stops: Vec<&str> = RunStop::ALL.into_iter().map(run_stop).collect();
        assert_eq!(stops.len(), 18);
        assert!(all_distinct(&stops), "{stops:?}");
        let prompts = OutsideWork::ALL.map(outside_work);
        let all: Vec<&str> = stops.iter().copied().chain(prompts).collect();
        assert!(all_distinct(&all), "{all:?}");
        for entry in stops {
            let in_words = entry
                .split('_')
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase()));
            assert!(in_words, "{entry} is not snake case");
        }
    }

    #[test]
    fn the_words_of_tokenprobes_tools_are_distinct_in_each_kind() {
        use crate::domain::work::{WorkMarkKey, WorktreeRef};

        let placed: Vec<&str> = [
            PlacedBy::Stamp,
            PlacedBy::ToolMark,
            PlacedBy::Placement(PlacementBasis::Estimate),
        ]
        .iter()
        .map(placed_by)
        .collect();
        assert_eq!(placed, ["stamp", "tool_mark", "placement"]);
        assert_eq!(
            [BaseBy::Stamp, BaseBy::ToolMark].map(base_by),
            ["stamp", "tool_mark"]
        );
        let named: Vec<&str> = [
            NamedBy::Stamp(StampSource::Variable),
            NamedBy::Stamp(StampSource::SessionScope),
            NamedBy::Stamp(StampSource::WorktreeScope),
            NamedBy::ToolMark(WorkMarkKey::from_sha256(&[1; 32])),
        ]
        .iter()
        .map(named_by)
        .collect();
        assert_eq!(
            named,
            [
                "stamp_variable",
                "stamp_session",
                "stamp_worktree",
                "tool_mark"
            ]
        );
        use crate::domain::tie::NoCallWorktree;
        use crate::domain::uncounted::DamagedFile;
        let worktrees: Vec<&str> = [
            CallWorktree::In(WorktreeRef::from_sha256(&[1; 32])),
            CallWorktree::NotInWorktree,
            CallWorktree::Unreadable,
        ]
        .iter()
        .map(call_worktree)
        .collect();
        assert_eq!(worktrees, ["in", "not_in_worktree", "unreadable"]);
        let refused: Vec<&str> = [
            ToolCallRefused::NotTied,
            ToolCallRefused::CallIdInSessions,
            ToolCallRefused::TieDisputed,
            ToolCallRefused::TieUnread(DamagedFile::new(
                "tie_disputes/v1/ab/x.json".to_owned(),
                "cut short".to_owned(),
            )),
            ToolCallRefused::OtherTool,
            ToolCallRefused::WorktreeNotTied(NoCallWorktree::NotInWorktree),
        ]
        .iter()
        .map(tool_call_refused)
        .collect();
        assert_eq!(
            refused,
            [
                "not_tied",
                "call_id_in_sessions",
                "tie_disputed",
                "tie_unread",
                "other_tool",
                "worktree_not_tied"
            ]
        );
        for names in [&placed[..], &named[..], &worktrees[..], &refused[..]] {
            assert!(all_distinct(names), "{names:?}");
        }
        assert!(
            OutsideWork::ALL
                .map(outside_work)
                .contains(&"marks_disagree")
        );
    }

    #[test]
    fn the_words_of_a_work_placement_are_distinct_in_each_kind() {
        use crate::domain::work::WorkId;

        let bases = PlacementBasis::ALL.map(placement_basis);
        assert_eq!(bases, ["estimate", "stated", "test"]);
        let subjects = SubjectKind::ALL.map(placement_subject);
        assert_eq!(subjects, ["prompt", "call", "commit"]);
        let breakages = ChainBreakage::ALL.map(chain_breakage);
        assert_eq!(breakages, ["branch", "unreached", "unread"]);
        let says = [
            PlacementSays::Work(WorkId::try_from("w").expect("valid")),
            PlacementSays::NoWork,
            PlacementSays::Withdraw,
        ];
        let says: Vec<&str> = says.iter().map(placement_says).collect();
        assert_eq!(says, ["work", "none", "withdraw"]);
        for names in [&bases[..], &subjects[..], &breakages[..], &says[..]] {
            assert!(all_distinct(names), "{names:?}");
        }
    }

    #[test]
    fn the_words_of_the_intake_of_placements_are_distinct_in_each_kind() {
        use crate::domain::ids::{SendKey, SessionId};
        use crate::domain::work::WorkId;

        let key = || SendKey::try_from("k").expect("valid");
        let commit = || {
            crate::domain::commit::ObjectHash::try_from("0123456789abcdef0123456789abcdef01234567")
                .map(crate::domain::commit::CommitHash::from_object)
                .expect("valid")
        };
        let refused = [
            PlacementRefused::UnknownPrompt,
            PlacementRefused::UnknownCall,
            PlacementRefused::CallSessionDiffers {
                call_session: SessionId::try_from("s").expect("valid"),
            },
            PlacementRefused::Undeclared(WorkId::try_from("w").expect("valid")),
            PlacementRefused::MethodMissing,
            PlacementRefused::NothingToWithdraw,
            PlacementRefused::KeyDiffers(key()),
            PlacementRefused::KeyChainMoved { key: key() },
            PlacementRefused::ChainBroken(ChainBreakage::Branch),
            PlacementRefused::Differs,
            PlacementRefused::CommitNotInRepository(commit()),
            PlacementRefused::RepositoryUnreadable {
                commit: commit(),
                reason: "fatal: not a git repository".to_owned(),
            },
        ];
        let reasons: Vec<&str> = refused.iter().map(placement_refused).collect();
        assert!(reasons.contains(&"key_chain_moved"));
        assert!(reasons.contains(&"commit_not_in_repository"));
        assert!(reasons.contains(&"repository_unreadable"));
        assert!(all_distinct(&reasons), "{reasons:?}");
        let results: Vec<&str> = [
            LineResult::Kept,
            LineResult::Already,
            LineResult::Refused(PlacementRefused::Differs),
            LineResult::NotChecked,
            LineResult::NotWritten,
        ]
        .iter()
        .map(line_result)
        .collect();
        assert_eq!(
            results,
            ["kept", "already", "refused", "not_checked", "not_written"]
        );
        let amounts = [Written::All, Written::None, Written::Part].map(written);
        assert_eq!(amounts, ["all", "none", "part"]);
        for names in [&reasons[..], &results[..], &amounts[..]] {
            assert!(all_distinct(names), "{names:?}");
        }
    }
}
