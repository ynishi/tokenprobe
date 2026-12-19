//! The place of prompts, calls and tool calls on the axis of work, decided in
//! one place from every fact the ledger holds about them (REQ-40, REQ-9).
//!
//! ```text
//! PlaceFacts (submissions, stamps, tool call records, run starts, instructions,
//!             placements, the marks of tokenprobe's tools, each file by itself)
//!
//! PlaceFacts::new   for each mark of a tool, once: the path of its tool call
//!                   (tool_call_at, as place_of_tool_call) ─> the prompt reached
//!                   ─> that prompt's tool marks ; stopped ─> unplaced_marks(why)
//!                   the path reads no stamp, mark or placement
//!
//! place_of(call)
//!   run = main      ─> its own prompt id ─> place_of_prompt          (none: NoPrompt, ADR-101)
//!   run = agent a   ─> instruction (session, a, the call's request id)
//!     not seen        ─> run_start_not_seen when a's start is not seen either,
//!                        else instruction_not_seen
//!     disputed        ─> instruction_disputed
//!     Opening         ─> start of a ─ (tool call T, made in P) ─> step Start
//!                        ─> place_of_tool_call(T, P)
//!     OpeningNotUnique ─> instruction_opening_not_unique
//!     MainRun(p)      ─> the main run's tool calls that sent a message to a,
//!                        whose prompt is p: one or more ─> place_of_prompt(p)
//!                        none ─> instruction_not_confirmed
//!     MainRun(none)   ─> instruction_prompt_not_carried
//!     OtherRun(b)     ─> instruction_from_run (the sender b)
//!     NotReached(_)   ─> instruction_not_reached
//!     Copied          ─> start of a ─ parent P ─> step Copied
//!                        P = main: its own prompt id, as a call of the main run
//!                        P = agent b: the same path, as a call of b
//! place_of_tool_call(T, run R)
//!   R = main     ─> the hook's tie and the main file's tool use
//!                   one prompt named ─> place_of_prompt ; two that differ ─> stop
//!   R = agent b  ─> the tool use of T in b's file ─> the instruction its line
//!                   answers, followed as a call of b is
//! a run reached twice ─> run_start_loops
//! place_of_prompt(prompt) ─> PromptPlace { base: prompt_base(stamp, tool marks),
//!                                          late: current_under(Prompt, each switch) }
//! prompt_base: the stamp and the tool marks reaching the prompt that start or
//!   continue work (a stop names none), decided once
//!   no tool mark names work ─> the stamp alone: In { by: Stamp } | its reason
//!   stamp Work or NoWork:  one work named ─> In { by: ToolMark }
//!                          two or more   ─> marks_disagree, what each named
//!   stamp Disagree ─> sources_disagree, the stamp's and the marks' names
//!   stamp Undecided, missing, submission not seen ─> that reason; the work the
//!                          marks named is held back, not placed
//! a path ending at a prompt ─> CallPlace.base = place_of_prompt(p).base, read once
//! place_of_linked_commit(commit, Makers, estimates) (ADR-111, ADR-114)
//!   the makers' place M (ADR-111, unchanged):
//!     Correction  ─> outside: linked_by_correction
//!     NotInSpan   ─> outside: maker_not_in_span
//!     Calls { run, makers } ─> place_of_tool_call(maker, run) for each,
//!                              .work_under(estimates): with estimates excluded
//!                              an estimate's placement is passed over (REQ-11)
//!       all in work w     ─> In { w, tie: estimate when any is, else record }
//!       all outside for r ─> outside: r, the call's own reason
//!       otherwise         ─> outside: makers_disagree
//!   own = current_under(Commit(hash), estimates)
//!     M = In { w }      ─> Makers { w, tie, beside: own }   own decides nothing
//!                            Nothing (none, withdraw last) | Agrees | Differs | Broken
//!     M = outside r     ─> own Nothing          ─> MakersOutside(r)
//!                          own Work(w') | NoWork | Broken
//!                                              ─> Placement { over: r, own }
//! own_place(commit, estimates)   a commit no counted link places: own, or none
//!   OwnPlace::In { w' } ─> In { w', tie: estimate iff its basis is }
//!   OwnPlace::None      ─> outside: placed_none(basis)
//!   OwnPlace::Broken    ─> outside: placement_broken (subject commit)
//!
//! current_under(subject, estimates)   the one place the switch reads a chain
//!   counted   ─> Placements::current: the last placement holds
//!   excluded  ─> Placements::current_without_estimates: the last placement
//!                whose basis is not `estimate` holds, a withdraw among them
//! the work placements over the path (ADR-110), in this order, read under
//! each switch (CallPlace::late, CallPlace::late_under):
//!   current_under(Call(request id))   Placed ─> LateOf::Call   Broken ─> LateOf::Broken { kind: Call }
//!     Nothing ─> the prompt the path reached: place_of_prompt(P).late_under(..)
//!                  Placed ─> LateOf::Prompt  Broken ─> LateOf::Broken { kind: Prompt }
//!                  Nothing ─> LateOf::Nothing
//!                no prompt reached ─> LateOf::Nothing
//! work       = work_over(base, late.effect())        every placement
//! work_under = work_over(base, late_under(estimates).effect())
//!   none                       ─> base (In { by: Stamp | ToolMark } as prompt_base put it)
//!   Placed: Work(w)            ─> In { work: w, by: Placement(basis) }
//!           NoWork             ─> PlacedNone(basis)
//!   Broken                     ─> PlacementBroken(kind of the subject)
//! ```
//!
//! Invariants:
//!
//! - This is the one place a prompt, a call or a tool call is placed: the line
//!   of each call and `report --by work` read [`PlaceFacts::place_of`]. A
//!   linked commit is placed by the tool calls that made it
//!   ([`PlaceFacts::place_of_linked_commit`]): no new path, time or order.
//!   Only where they give no piece of work does the commit's own work
//!   placement decide (ADR-114); no place of a call, a prompt or a tool call
//!   reads a commit's chain.
//! - The place of a prompt without placements is decided in one place,
//!   `prompt_base`, from its stamp and the marks of tokenprobe's tools whose
//!   tool call's path reaches it (ADR-112). The prompt is the unit: every call
//!   whose path reaches it, those made before the mark included, takes that
//!   place. No source ranks above another, and a stamp is never changed.
//! - A path reads no stamp, no mark and no placement: it ends at a prompt or
//!   stops, and the place is read after it. So the marks are reached without
//!   reading what they place.
//! - The work placements are read over the path, never in it: the path, the
//!   stamps and the place without placements ([`CallPlace::base`]) stay as
//!   they are. A call's own placements come before those of the prompt its
//!   path reached, and those before the stamp and the marks (ADR-110). A placement of a call
//!   holds wherever its path ended; a call's placements that are not one chain
//!   put it outside by name, without reading the prompt's or the stamp.
//! - The placements of a prompt are read by [`PlaceFacts::place_of_prompt`]
//!   alone, and a placement is turned into a place by one function,
//!   `work_over`, for a prompt and for a call alike. Which placements act
//!   under the switch of estimates is decided by one function beside it,
//!   `current_under`, for a prompt's chain and a call's alike.
//! - No basis ranks above another, and no time of a placement is read (ADR-110).
//! - A call of the main run is placed by its own prompt id; a call of a
//!   subagent's run by the instruction it answers, never by the prompt id it
//!   carries.
//! - Only equalities of ids are read: no time, no order of lines, no
//!   neighbouring call. The parent of a nested run is the one its start
//!   names, never the parent a call's run holds.
//! - The prompt of a tool call of the main run is the one its records name;
//!   records that name different prompts stop the path, and neither is chosen.
//!   A path that stops says where and why, and falls back to nothing.
//! - A tool use is read only in the file of the run the path names. A
//!   record with a dispute stops the path.
//!
//! Nothing here fails: what is not seen or cannot be read is a reason a path
//! stops.

use std::collections::{BTreeMap, BTreeSet};

use super::call::Call;
use super::commit::CommitHash;
use super::ids::{AgentId, PromptId, SessionId, ToolCallId};
use super::instruction::{Answers, CallInstructions, WalkEnd};
use super::link::links::{EvidencePolicy, LinkedRun, Maker, Makers};
use super::link::sighting::CallKey;
use super::measured::Measured;
use super::observation::{Parent, RunRef, SeenPlace};
use super::placement::{
    Basis, BrokenChain, Current, Late, LateSays, PathSubject, PlacementSubject, Placements,
};
use super::prompt::{OutsidePrompt, PromptRef, Submissions};
use super::tie::{CarriedPrompt, Read, RunStarts, StartedBy, ToolCallRecords};
use super::uncounted::Damaged;
use super::work::{
    BaseBy, CallWork, KeptWorkMark, MadeBy, OutsideWork, PlacedBy, PromptWork, StampSource,
    Stamped, Stamps, Tie, WorkId, WorkMarkKey, WorkSays,
};

/// A mark of one of tokenprobe's tools, read by itself: whether the marks of
/// its scope make one chain is not read here (ADR-108, ADR-112).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolMark {
    key: WorkMarkKey,
    call: CallKey,
    run: SeenPlace,
    says: WorkSays,
}

impl ToolMark {
    /// The key it is kept under.
    pub fn key(&self) -> &WorkMarkKey {
        &self.key
    }

    /// The tool call that made it.
    pub fn call(&self) -> &CallKey {
        &self.call
    }

    /// The run the tool call was made in, as its tie said.
    pub fn run(&self) -> &SeenPlace {
        &self.run
    }

    /// What it says.
    pub fn says(&self) -> &WorkSays {
        &self.says
    }
}

/// The marks of tokenprobe's tools of the ledger, in the order of their keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolMarks(Vec<ToolMark>);

impl ToolMarks {
    /// The marks of `kept` a tool made; a command's are left out. Each is read
    /// by itself: two marks of one scope that are not one chain are both read.
    pub fn of(kept: impl IntoIterator<Item = KeptWorkMark>) -> Self {
        let mut marks: Vec<ToolMark> = kept
            .into_iter()
            .filter_map(|kept| match kept.mark().by() {
                MadeBy::Tool { call, run } => Some(ToolMark {
                    key: *kept.key(),
                    call: call.clone(),
                    run: run.clone(),
                    says: kept.mark().says().clone(),
                }),
                MadeBy::Command { .. } => None,
            })
            .collect();
        marks.sort_by_key(|a| a.key);
        marks.dedup_by(|a, b| a.key == b.key);
        Self(marks)
    }

    /// Every mark, in the order of their keys.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &ToolMark> {
        self.0.iter()
    }
}

/// What named a piece of work for a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NamedBy {
    /// A source of the prompt's stamp.
    Stamp(StampSource),
    /// A mark of one of tokenprobe's tools that reaches the prompt.
    ToolMark(WorkMarkKey),
}

/// The pieces of work named for one prompt, each with what named it. Made in
/// this module alone; never empty, and no piece of work with an empty set.
/// Owned, so a report keeps it beyond the facts it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedWork(BTreeMap<WorkId, BTreeSet<NamedBy>>);

impl NamedWork {
    /// `named` when it holds a piece of work and each has a namer.
    fn of(named: BTreeMap<WorkId, BTreeSet<NamedBy>>) -> Option<Self> {
        if named.is_empty() || named.values().any(BTreeSet::is_empty) {
            None
        } else {
            Some(Self(named))
        }
    }

    /// Each piece of work named, with what named it.
    pub fn named(&self) -> &BTreeMap<WorkId, BTreeSet<NamedBy>> {
        &self.0
    }
}

/// Where a prompt stands by its stamp and the marks of tools that reach it,
/// and what named work for it when it is outside for that. Made by
/// `prompt_base` alone, through [`PlaceFacts::place_of_prompt`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptBase<'a> {
    work: PromptWork<'a>,
    /// The tool marks that reach the prompt, in the order of their keys.
    marks: Vec<&'a ToolMark>,
    /// Some exactly when the prompt is outside for `sources_disagree` or
    /// `marks_disagree`, or outside for a stamp that did not decide while a
    /// tool mark named work (held back).
    named: Option<NamedWork>,
}

impl<'a> PromptBase<'a> {
    /// Where the prompt stands without placements.
    pub fn work(&self) -> PromptWork<'a> {
        self.work
    }

    /// The marks of tools that reach the prompt, a stop among them, in the
    /// order of their keys.
    pub fn marks(&self) -> &[&'a ToolMark] {
        &self.marks
    }

    /// What named work for the prompt, when it is outside for a disagreement
    /// or for a stamp that did not decide while a tool's mark named work.
    pub fn named(&self) -> Option<&NamedWork> {
        self.named.as_ref()
    }
}

/// A mark of a tool whose tool call's path reached no prompt, and where it
/// stopped. It places nothing, and is counted with that reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnplacedMark<'a> {
    mark: &'a ToolMark,
    why: RunStop,
}

impl<'a> UnplacedMark<'a> {
    /// The mark.
    pub fn mark(&self) -> &'a ToolMark {
        self.mark
    }

    /// Why its tool call's path stopped.
    pub fn why(&self) -> RunStop {
        self.why
    }
}

/// Where the path of each tool mark's tool call ended: the marks (by their
/// index in [`ToolMarks`]) reaching each prompt, and those whose path stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct MarkReach {
    reached: BTreeMap<PromptRef, Vec<usize>>,
    unplaced: Vec<(usize, RunStop)>,
}

/// The facts the place of a prompt, a call or a tool call is decided from: the
/// prompt submissions and stamps, the records of tool calls, the starts of
/// subagents' runs, the instructions their calls answer, the work placements
/// and the marks of tokenprobe's tools, each read by itself, with every file
/// of those kinds that could not be read. Whether the work marks make one
/// chain, the marks a command made and the work declarations are not read: a
/// place does not depend on them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceFacts {
    submissions: Submissions,
    stamps: Stamps,
    records: ToolCallRecords,
    starts: RunStarts,
    instructions: CallInstructions,
    placements: Placements,
    tool_marks: ToolMarks,
    reach: MarkReach,
    damaged: Damaged,
}

impl PlaceFacts {
    /// The facts given, with `damaged`, the files of their kinds that could not
    /// be read. The path of each tool mark's tool call is followed here, once.
    #[expect(
        clippy::too_many_arguments,
        reason = "each is one kind of fact a place is decided from; grouping them would only move the list"
    )]
    pub fn new(
        submissions: Submissions,
        stamps: Stamps,
        records: ToolCallRecords,
        starts: RunStarts,
        instructions: CallInstructions,
        placements: Placements,
        tool_marks: ToolMarks,
        damaged: Damaged,
    ) -> Self {
        let mut facts = Self {
            submissions,
            stamps,
            records,
            starts,
            instructions,
            placements,
            tool_marks,
            reach: MarkReach::default(),
            damaged,
        };
        facts.reach = facts.mark_reach();
        facts
    }

    /// Where the path of each tool mark's tool call ends: the same path as
    /// [`PlaceFacts::place_of_tool_call`], which reads no stamp, no mark and
    /// no placement, so nothing here depends on what the marks place.
    fn mark_reach(&self) -> MarkReach {
        let mut reach = MarkReach::default();
        for (index, mark) in self.tool_marks.0.iter().enumerate() {
            let mut walk = Walk::default();
            let session = mark.call.session();
            let end = self.tool_call(
                session,
                mark.call.call(),
                RunAt::of_seen(&mark.run),
                &mut walk,
            );
            match &end {
                End::OwnPrompt { prompt, .. } | End::Instruction { prompt, .. } => reach
                    .reached
                    .entry(PromptRef::new(session.clone(), (*prompt).clone()))
                    .or_default()
                    .push(index),
                End::ToolCall(found) => reach
                    .reached
                    .entry(PromptRef::new(session.clone(), found.prompt.clone()))
                    .or_default()
                    .push(index),
                End::Stopped(stop) => reach.unplaced.push((index, stop.reason())),
                // A tool call's path never ends here: only a call of the main
                // run that carries no prompt id does.
                End::NoPrompt(_) => {}
            }
        }
        reach
    }

    /// The marks of tokenprobe's tools the facts hold.
    pub fn tool_marks(&self) -> &ToolMarks {
        &self.tool_marks
    }

    /// The tool marks whose tool call's path reached no prompt, with why, in
    /// the order of their keys.
    pub fn unplaced_marks(&self) -> impl Iterator<Item = UnplacedMark<'_>> {
        self.reach.unplaced.iter().filter_map(|(index, why)| {
            self.tool_marks
                .0
                .get(*index)
                .map(|mark| UnplacedMark { mark, why: *why })
        })
    }

    /// Where `prompt` stands by its stamp and the tool marks that reach it,
    /// without placements: the one place a stamp or a tool mark is read as a
    /// place (ADR-112). Read through [`PlaceFacts::place_of_prompt`] alone.
    fn prompt_base(&self, prompt: &PromptRef) -> PromptBase<'_> {
        let marks: Vec<&ToolMark> = self
            .reach
            .reached
            .get(prompt)
            .map(|indices| {
                indices
                    .iter()
                    .filter_map(|index| self.tool_marks.0.get(*index))
                    .collect()
            })
            .unwrap_or_default();
        // The work the marks that start or continue work name; a stop names none.
        let mut by_marks: BTreeMap<WorkId, BTreeSet<NamedBy>> = BTreeMap::new();
        let mut first_named: Option<&WorkId> = None;
        for mark in marks.iter().copied() {
            if let Some(work) = mark.says.opens() {
                first_named.get_or_insert(work);
                by_marks
                    .entry(work.clone())
                    .or_default()
                    .insert(NamedBy::ToolMark(mark.key));
            }
        }
        let outside = |reason, named: BTreeMap<WorkId, BTreeSet<NamedBy>>| PromptBase {
            work: PromptWork::Outside(reason),
            marks: marks.clone(),
            named: NamedWork::of(named),
        };
        let stamp_reason = match self.stamps.of(prompt) {
            Some(Stamped::Work(stamped)) => {
                if by_marks.is_empty() {
                    return PromptBase {
                        work: PromptWork::In {
                            work: stamped.work(),
                            by: BaseBy::Stamp,
                        },
                        marks: marks.clone(),
                        named: None,
                    };
                }
                let mut all = by_marks;
                all.entry(stamped.work().clone())
                    .or_default()
                    .extend(stamped.from().iter().copied().map(NamedBy::Stamp));
                if all.len() == 1 {
                    return PromptBase {
                        work: PromptWork::In {
                            work: stamped.work(),
                            by: BaseBy::ToolMark,
                        },
                        marks: marks.clone(),
                        named: None,
                    };
                }
                return outside(OutsideWork::MarksDisagree, all);
            }
            Some(Stamped::NoWork) => {
                return match (by_marks.len(), first_named) {
                    (1, Some(work)) => PromptBase {
                        work: PromptWork::In {
                            work,
                            by: BaseBy::ToolMark,
                        },
                        marks: marks.clone(),
                        named: None,
                    },
                    (0, _) | (_, None) => outside(OutsideWork::StampedNone, BTreeMap::new()),
                    (_, Some(_)) => outside(OutsideWork::MarksDisagree, by_marks),
                };
            }
            Some(Stamped::Disagree(disagreement)) => {
                let mut all = by_marks;
                for (work, sources) in disagreement.named() {
                    all.entry(work.clone())
                        .or_default()
                        .extend(sources.iter().copied().map(NamedBy::Stamp));
                }
                return outside(OutsideWork::SourcesDisagree, all);
            }
            Some(Stamped::Undecided(_)) => OutsideWork::StampUndecided,
            None if self.submissions.holds(prompt) => OutsideWork::StampMissing,
            None => OutsideWork::SubmissionNotSeen,
        };
        // The stamp did not decide: a source not read may have named other
        // work, so the marks do not place the prompt; what they named is held
        // back (REQ-40).
        outside(stamp_reason, by_marks)
    }

    /// The prompt submissions.
    pub fn submissions(&self) -> &Submissions {
        &self.submissions
    }

    /// The prompt stamps.
    pub fn stamps(&self) -> &Stamps {
        &self.stamps
    }

    /// The records of tool calls.
    pub fn records(&self) -> &ToolCallRecords {
        &self.records
    }

    /// The files of the kinds read here that could not be read.
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// The work placements, one chain for each subject.
    pub fn placements(&self) -> &Placements {
        &self.placements
    }

    /// Where `prompt` stands on the axis of work: by its stamp and the marks of
    /// tokenprobe's tools that reach it (the base, decided once), and the work
    /// placements of the prompt that hold over it. This is the one place the
    /// base and the placements of a prompt are read.
    pub fn place_of_prompt(&self, prompt: &PromptRef) -> PromptPlace<'_> {
        let subject = PlacementSubject::Prompt(prompt.clone());
        PromptPlace {
            base: self.prompt_base(prompt),
            late: current_under(&self.placements, &subject, EvidencePolicy::WithEstimates),
            without_estimates: current_under(
                &self.placements,
                &subject,
                EvidencePolicy::RecordsOnly,
            ),
        }
    }

    /// Where `call` stands on the axis of work, and the path that put it there.
    pub fn place_of<'a>(&'a self, call: &'a Call) -> CallPlace<'a> {
        let mut walk = Walk::default();
        let end = match call.run() {
            RunRef::Main => self.own_prompt(call),
            RunRef::Agent { id, .. } => self.call_of_run(call, id, &mut walk),
        };
        let late = |estimates| self.call_late(call, &end, estimates);
        let (all, without) = (
            late(EvidencePolicy::WithEstimates),
            late(EvidencePolicy::RecordsOnly),
        );
        walk.into_place(self, call.session(), end, all, without)
    }

    /// The work placements that hold over `call`, whose path ended at `end`,
    /// read under `estimates`: the call's own come first, wherever its path
    /// ended; only when none holds are the prompt's read (ADR-110).
    fn call_late<'a>(
        &'a self,
        call: &'a Call,
        end: &End<'a>,
        estimates: EvidencePolicy,
    ) -> LateOf<'a> {
        let own = PlacementSubject::Call(call.request_id().clone());
        match current_under(&self.placements, &own, estimates) {
            Current::Placed(late) => LateOf::Call(late),
            Current::Broken(chain) => LateOf::Broken {
                chain,
                kind: PathSubject::Call,
            },
            Current::Nothing => self.prompt_late(call.session(), end, estimates),
        }
    }

    /// Where the tool call `key`, made in `run`, stands on the axis of work, and
    /// the path that put it there. A placement of a call is of a provider's
    /// call, never of a tool call: only the prompt's placements are read.
    pub fn place_of_tool_call<'a>(&'a self, key: &'a CallKey, run: &'a SeenPlace) -> CallPlace<'a> {
        self.tool_call_at(key, RunAt::of_seen(run))
    }

    /// [`PlaceFacts::place_of_tool_call`], with the run named as a path names
    /// it: what a hook's run and the run of a link are both read as.
    fn tool_call_at<'a>(&'a self, key: &'a CallKey, run: RunAt<'a>) -> CallPlace<'a> {
        let mut walk = Walk::default();
        let end = self.tool_call(key.session(), key.call(), run, &mut walk);
        let all = self.prompt_late(key.session(), &end, EvidencePolicy::WithEstimates);
        let without = self.prompt_late(key.session(), &end, EvidencePolicy::RecordsOnly);
        walk.into_place(self, key.session(), end, all, without)
    }

    /// Where a commit a counted link places stands on the axis of work
    /// (ADR-111, ADR-114).
    ///
    /// First its makers' place, by the rule of ADR-111, unchanged: the place
    /// of the tool calls that made it, each asked of
    /// [`PlaceFacts::place_of_tool_call`] with the run of the link. A link a
    /// correction made is outside with `linked_by_correction`, one with no
    /// maker with `maker_not_in_span`; makers all in one piece of work put the
    /// commit there, tied by `estimate` when any of them is and by `record`
    /// otherwise; makers all outside for one reason put it outside for that
    /// reason; any other mix is `makers_disagree`.
    ///
    /// Then the commit's own placements, read under the same switch. When the
    /// makers' place is a piece of work, they decide nothing: the last of
    /// them is told beside it ([`Beside`]), and the place is the makers'. When
    /// the makers' place is outside, for any reason, the last of them decides
    /// ([`LinkedDecided::Placement`], the makers' reason kept as `over`), as a
    /// call's own placement is read before its prompt's (ADR-110); with no
    /// placement, or a withdraw last, the makers' reason stands.
    ///
    /// Every place is read under `estimates`, the one switch of the definition
    /// that judges the commit ([`CallPlace::work_under`]): with estimates
    /// excluded, a placement of basis `estimate` decides nothing, and the place
    /// under it is read (REQ-11). Two makers outside for `placed_none` of two
    /// different bases stand apart: a placement that puts a call in no work,
    /// stated and estimated, is not one fact.
    pub fn place_of_linked_commit<'a>(
        &'a self,
        commit: &'a CommitHash,
        makers: &Makers<'a>,
        estimates: EvidencePolicy,
    ) -> LinkedPlace<'a> {
        let (found, makers_side) = self.makers_place(makers, estimates);
        let own = self.own_current(commit, estimates);
        let decided = match makers_side {
            Ok((work, tie)) => LinkedDecided::Makers {
                work,
                tie,
                beside: Beside::of(work, own),
            },
            Err(over) => match OwnPlace::of(own) {
                Some(own) => LinkedDecided::Placement { over, own },
                None => LinkedDecided::MakersOutside(over),
            },
        };
        LinkedPlace {
            makers: found,
            decided,
        }
    }

    /// Where a commit no counted link places stands: its own chain under
    /// `estimates` (ADR-114); none when no placement of it holds under the
    /// switch, or its last is a withdraw. Reached only through
    /// [`PlacedOnly`](super::work_outcome::PlacedOnly), whose members all
    /// have one.
    pub(crate) fn own_place<'a>(
        &'a self,
        commit: &'a CommitHash,
        estimates: EvidencePolicy,
    ) -> Option<OwnPlace<'a>> {
        OwnPlace::of(self.own_current(commit, estimates))
    }

    /// Every commit a work placement names, its chain readable or broken, in
    /// the order of the commits.
    pub fn placed_commits(&self) -> impl Iterator<Item = &CommitHash> + '_ {
        self.placements
            .subjects()
            .filter_map(|subject| match subject {
                PlacementSubject::Commit(commit) => Some(commit),
                PlacementSubject::Prompt(_) | PlacementSubject::Call(_) => None,
            })
    }

    /// What the commit's own chain says under the switch.
    fn own_current<'a>(&'a self, commit: &CommitHash, estimates: EvidencePolicy) -> Current<'a> {
        current_under(
            &self.placements,
            &PlacementSubject::Commit(commit.clone()),
            estimates,
        )
    }

    /// The makers' place (ADR-111): each maker with its place, and the piece
    /// of work they are all in with its tie, or the reason they put the
    /// commit outside. It decides nothing beyond comparing the places of the
    /// makers.
    fn makers_place<'a>(
        &'a self,
        makers: &Makers<'a>,
        estimates: EvidencePolicy,
    ) -> (
        Vec<MakerPlace<'a>>,
        Result<(&'a WorkId, Tie), CommitOutside>,
    ) {
        let (run, found) = match makers {
            Makers::Correction => return (Vec::new(), Err(CommitOutside::LinkedByCorrection)),
            Makers::NotInSpan => return (Vec::new(), Err(CommitOutside::MakerNotInSpan)),
            Makers::Calls { run, makers } => (*run, makers),
        };
        let place = |maker: &Maker<'a>| MakerPlace {
            maker: *maker,
            place: self.tool_call_at(maker.key(), RunAt::of_linked(run)),
        };
        let head = place(found.first());
        let tail: Vec<MakerPlace<'a>> = found.as_slice().iter().skip(1).map(place).collect();
        // `None` once two makers stand apart: in two pieces of work, one in a
        // piece of work and one outside, or outside for two reasons.
        let joined = tail
            .iter()
            .try_fold(Side::of(head.place.work_under(estimates)), |held, next| {
                join(Some(held), Side::of(next.place.work_under(estimates)))
            });
        let side = match joined {
            Some(Side::In { work, tie }) => Ok((work, tie)),
            Some(Side::Out(reason)) => Err(CommitOutside::Maker(reason)),
            None => Err(CommitOutside::MakersDisagree),
        };
        let mut makers = Vec::with_capacity(tail.len().saturating_add(1));
        makers.push(head);
        makers.extend(tail);
        (makers, side)
    }

    /// What the placements of the prompt `end` reached, in `session`, say
    /// over it under `estimates`: read through [`PlaceFacts::place_of_prompt`].
    /// Nothing when the path reached no prompt.
    fn prompt_late<'a>(
        &'a self,
        session: &SessionId,
        end: &End<'a>,
        estimates: EvidencePolicy,
    ) -> LateOf<'a> {
        let Some(prompt) = end.prompt() else {
            return LateOf::Nothing;
        };
        match *self
            .place_of_prompt(&PromptRef::new(session.clone(), prompt.clone()))
            .late_under(estimates)
        {
            Current::Nothing => LateOf::Nothing,
            Current::Placed(late) => LateOf::Prompt(late),
            Current::Broken(chain) => LateOf::Broken {
                chain,
                kind: PathSubject::Prompt,
            },
        }
    }

    /// A call placed by its own prompt id, as a call of the main run is.
    fn own_prompt<'a>(&'a self, call: &'a Call) -> End<'a> {
        match call.prompt() {
            Measured::Present(prompt) => End::OwnPrompt { prompt },
            Measured::Absent(_) => End::NoPrompt(OutsidePrompt::of(call.observed_by())),
        }
    }

    /// A call placed as a call of the run of `agent`: by the instruction the
    /// call's request id answers in that run.
    fn call_of_run<'a>(
        &'a self,
        call: &'a Call,
        agent: &'a AgentId,
        walk: &mut Walk<'a>,
    ) -> End<'a> {
        let session = call.session();
        match self.instructions.of(session, agent, call.request_id()) {
            Read::Kept(answers) => self.follow(session, agent, answers, Subject::Call(call), walk),
            Read::Disputed => stop_instruction(agent, InstructionStop::Disputed),
            Read::NotSeen => match self.starts.of(session, agent) {
                Read::NotSeen => End::Stopped(Stop::Start {
                    run: agent,
                    why: StartStop::NotSeen,
                }),
                Read::Kept(_) | Read::Disputed => stop_instruction(agent, InstructionStop::NotSeen),
            },
        }
    }

    /// Follows what a line of the run of `agent` answers, for `subject`, a call
    /// or a tool call of that run.
    fn follow<'a>(
        &'a self,
        session: &'a SessionId,
        agent: &'a AgentId,
        answers: &'a Answers,
        subject: Subject<'a>,
        walk: &mut Walk<'a>,
    ) -> End<'a> {
        if !walk.visit(agent) {
            return End::Stopped(Stop::Start {
                run: agent,
                why: StartStop::Loops,
            });
        }
        match answers {
            Answers::Opening => match self.start_of(session, agent) {
                Err(why) => End::Stopped(Stop::Start { run: agent, why }),
                Ok((tool_call, parent)) => {
                    walk.steps.push(Step::Start {
                        run: agent,
                        started_by: tool_call,
                        started_in: parent,
                    });
                    self.tool_call(session, tool_call, RunAt::of_parent(parent), walk)
                }
            },
            Answers::OpeningNotUnique => stop_instruction(agent, InstructionStop::OpeningNotUnique),
            Answers::MainRun(Some(prompt)) => self.later_instruction(session, agent, prompt),
            Answers::MainRun(None) => stop_instruction(agent, InstructionStop::PromptNotCarried),
            Answers::OtherRun(sender) => {
                stop_instruction(agent, InstructionStop::FromRun { sender })
            }
            Answers::NotReached(end) => stop_instruction(agent, InstructionStop::NotReached(*end)),
            Answers::Copied => match self.start_of(session, agent) {
                Err(why) => End::Stopped(Stop::Start { run: agent, why }),
                Ok((_, parent)) => {
                    walk.steps.push(Step::Copied {
                        run: agent,
                        starter: parent,
                    });
                    match (subject, parent) {
                        (Subject::Call(call), Parent::Main) => self.own_prompt(call),
                        (Subject::Call(call), Parent::Agent(starter)) => {
                            self.call_of_run(call, starter, walk)
                        }
                        (Subject::ToolCall(tool_call), _) => {
                            self.tool_call(session, tool_call, RunAt::of_parent(parent), walk)
                        }
                    }
                }
            },
        }
    }

    /// The tool call that started the run of `agent` and the run it was made in,
    /// as the run's start says, or why that is not known.
    fn start_of<'a>(
        &'a self,
        session: &SessionId,
        agent: &AgentId,
    ) -> Result<(&'a ToolCallId, &'a Parent), StartStop> {
        match self.starts.of(session, agent) {
            Read::Kept(StartedBy::ToolCall { tool_call, parent }) => Ok((tool_call, parent)),
            Read::Kept(StartedBy::NotCarried) => Err(StartStop::NotCarried),
            Read::Disputed => Err(StartStop::Disputed),
            Read::NotSeen => Err(StartStop::NotSeen),
        }
    }

    /// A later instruction of the main run to `agent`, whose line carries
    /// `prompt`: placed by that prompt when a tool call of the main run made in
    /// it sent a message to `agent`.
    fn later_instruction<'a>(
        &'a self,
        session: &'a SessionId,
        agent: &'a AgentId,
        prompt: &'a PromptId,
    ) -> End<'a> {
        let by: Vec<&'a ToolCallId> = self
            .records
            .messages_to(session, agent)
            .filter(|sent| {
                let key = CallKey::new(session.clone(), (*sent).clone());
                matches!(self.main_tool_call_prompt(&key), Ok((named, _)) if named == prompt)
            })
            .collect();
        if by.is_empty() {
            return stop_instruction(agent, InstructionStop::NotConfirmed);
        }
        End::Instruction {
            run: agent,
            prompt,
            by,
        }
    }

    /// The tool call `tool_call` of `session`, made in `run`, placed.
    fn tool_call<'a>(
        &'a self,
        session: &'a SessionId,
        tool_call: &'a ToolCallId,
        run: RunAt<'a>,
        walk: &mut Walk<'a>,
    ) -> End<'a> {
        let key = CallKey::new(session.clone(), tool_call.clone());
        let stop = |why| End::Stopped(Stop::ToolCall { tool_call, why });
        let agent = match run {
            RunAt::Main => {
                return match self.main_tool_call_prompt(&key) {
                    Ok((prompt, from)) => End::ToolCall(ToolCallPrompt {
                        reached_through: tool_call,
                        from,
                        prompt,
                    }),
                    Err(why) => stop(why),
                };
            }
            RunAt::Agent(agent) => agent,
        };
        match self.records.tie(&key) {
            Read::Disputed => return stop(ToolCallStop::TieDisputed),
            Read::Kept(tie) if !run.is(tie.run()) => return stop(ToolCallStop::RunDisagrees),
            Read::Kept(_) | Read::NotSeen => {}
        }
        // A tool use is kept under the run its own value names, so the one found
        // in the file of `agent` is of that run.
        match self.records.agent_use_answers(&key, agent) {
            Read::NotSeen => stop(ToolCallStop::NotSeen),
            Read::Disputed => stop(ToolCallStop::ToolUseDisputed),
            Read::Kept(answers) => {
                self.follow(session, agent, answers, Subject::ToolCall(tool_call), walk)
            }
        }
    }

    /// The prompt a tool call of the main run was made in, by its two records,
    /// and which of them named it; or why it is not known.
    fn main_tool_call_prompt<'a>(
        &'a self,
        key: &CallKey,
    ) -> Result<(&'a PromptId, PromptFrom), ToolCallStop> {
        let tie = match self.records.tie(key) {
            Read::Disputed => return Err(ToolCallStop::TieDisputed),
            Read::Kept(tie) if tie.run() != &SeenPlace::Main => {
                return Err(ToolCallStop::RunDisagrees);
            }
            Read::Kept(tie) => Some(tie.prompt()),
            Read::NotSeen => None,
        };
        let used = match self.records.main_use_prompt(key) {
            Read::Disputed => return Err(ToolCallStop::ToolUseDisputed),
            Read::Kept(prompt) => Some(prompt),
            Read::NotSeen => None,
        };
        let named = |carried: Option<&'a CarriedPrompt>| carried.and_then(CarriedPrompt::prompt);
        match (named(tie), named(used)) {
            (Some(hook), Some(transcript)) if hook == transcript => Ok((hook, PromptFrom::Both)),
            (Some(_), Some(_)) => Err(ToolCallStop::PromptsDisagree),
            (Some(hook), None) => Ok((hook, PromptFrom::Hook)),
            (None, Some(transcript)) => Ok((transcript, PromptFrom::Transcript)),
            (None, None) if tie.is_none() && used.is_none() => Err(ToolCallStop::NotSeen),
            (None, None) if [tie, used].contains(&Some(&CarriedPrompt::Unreadable)) => {
                Err(ToolCallStop::PromptUnreadable)
            }
            (None, None) => Err(ToolCallStop::PromptNotCarried),
        }
    }
}

/// The end of a path that stopped at an instruction of the run of `agent`.
fn stop_instruction<'a>(agent: &'a AgentId, why: InstructionStop<'a>) -> End<'a> {
    End::Stopped(Stop::Instruction { run: agent, why })
}

/// What a path places: a call, or a tool call reached through the start of a
/// run.
#[derive(Clone, Copy)]
enum Subject<'a> {
    Call(&'a Call),
    ToolCall(&'a ToolCallId),
}

/// A run a tool call was made in, as a path names it.
#[derive(Clone, Copy)]
enum RunAt<'a> {
    Main,
    Agent(&'a AgentId),
}

impl<'a> RunAt<'a> {
    fn of_seen(place: &'a SeenPlace) -> Self {
        match place {
            SeenPlace::Main => Self::Main,
            SeenPlace::Agent(agent) => Self::Agent(agent),
        }
    }

    /// The run of a link, by its place, its parent not looked at: as
    /// [`LinkedRun::seen`] names it.
    fn of_linked(run: &'a LinkedRun) -> Self {
        match run {
            LinkedRun::Ledger(run) => match run.place() {
                RunRef::Main => Self::Main,
                RunRef::Agent { id, .. } => Self::Agent(id),
            },
            LinkedRun::NoCalls(seen) => Self::of_seen(seen.place()),
        }
    }

    fn of_parent(parent: &'a Parent) -> Self {
        match parent {
            Parent::Main => Self::Main,
            Parent::Agent(agent) => Self::Agent(agent),
        }
    }

    /// Whether `place` names this run.
    fn is(self, place: &SeenPlace) -> bool {
        match (self, place) {
            (Self::Main, SeenPlace::Main) => true,
            (Self::Agent(agent), SeenPlace::Agent(other)) => agent == other,
            (Self::Main, SeenPlace::Agent(_)) | (Self::Agent(_), SeenPlace::Main) => false,
        }
    }
}

/// The steps a path took and the runs it went through.
#[derive(Default)]
struct Walk<'a> {
    steps: Vec<Step<'a>>,
    visited: BTreeSet<&'a AgentId>,
}

impl<'a> Walk<'a> {
    /// Notes that the path reached the run of `agent`: false when it had already.
    fn visit(&mut self, agent: &'a AgentId) -> bool {
        self.visited.insert(agent)
    }

    /// The place of a path that ended at `end`, in `session`: the base of the
    /// prompt it reached is read once, from [`PlaceFacts::place_of_prompt`],
    /// after the path.
    fn into_place(
        self,
        facts: &'a PlaceFacts,
        session: &SessionId,
        end: End<'a>,
        late: LateOf<'a>,
        without_estimates: LateOf<'a>,
    ) -> CallPlace<'a> {
        let of_prompt = |prompt: &'a PromptId| {
            let place = facts.place_of_prompt(&PromptRef::new(session.clone(), prompt.clone()));
            (
                place.base().work().as_call_work(),
                place.base().marks().to_vec(),
            )
        };
        let (base, marks) = match &end {
            End::OwnPrompt { prompt } | End::Instruction { prompt, .. } => of_prompt(prompt),
            End::ToolCall(found) => of_prompt(found.prompt),
            End::NoPrompt(path) => (CallWork::NoPrompt(*path), Vec::new()),
            End::Stopped(stop) => (CallWork::RunStopped(stop.reason()), Vec::new()),
        };
        CallPlace {
            steps: self.steps,
            end,
            base,
            marks,
            late,
            without_estimates,
        }
    }
}

/// What the work placements say over a place: a placement that holds, or
/// placements that are not one chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateEffect<'a> {
    /// This placement holds.
    Placed(Late<'a>),
    /// The placements of the subject are not one chain; the subject is of
    /// `kind`, a prompt or a call: a call's path reads no commit's chain
    /// (ADR-114), so a commit is never the subject here.
    Broken {
        /// The placements that are not one chain.
        chain: &'a BrokenChain,
        /// The kind of their subject on the call's path.
        kind: PathSubject,
    },
}

impl<'a> Current<'a> {
    /// What the placements of a subject of `kind` on a call's path (a prompt
    /// or a call) do to its place: none when no placement holds.
    pub fn effect_on(&self, kind: PathSubject) -> Option<LateEffect<'a>> {
        match *self {
            Current::Nothing => None,
            Current::Placed(late) => Some(LateEffect::Placed(late)),
            Current::Broken(chain) => Some(LateEffect::Broken { chain, kind }),
        }
    }
}

/// Turns the work placements that hold over a place into the place: the one
/// place a placement becomes a place, for a prompt and for a call alike
/// (ADR-110).
///
/// With none, the place without placements stays. A placement of a piece of
/// work puts the subject in it, placed by the placement and its basis; one of
/// none puts it outside under `placed_none` with its basis; placements that
/// are not one chain put it outside under `placement_broken`, with the kind of
/// their subject.
fn work_over<'a>(base: CallWork<'a>, late: Option<LateEffect<'a>>) -> CallWork<'a> {
    match late {
        None => base,
        Some(LateEffect::Placed(late)) => {
            let basis = late.placement().basis();
            match late.says() {
                LateSays::Work(work) => CallWork::In {
                    work,
                    by: PlacedBy::Placement(basis),
                },
                LateSays::NoWork => CallWork::PlacedNone(basis),
            }
        }
        // The chain read over a call's place is the call's own or its
        // prompt's, never a commit's (ADR-114): its kind on the path is
        // carried from where the chain was read.
        Some(LateEffect::Broken { kind, .. }) => CallWork::PlacementBroken(kind),
    }
}

/// What the work placements of `subject` say under the one switch `estimates`
/// (REQ-11, ADR-111): the one place the switch chooses which placements act,
/// for a prompt and for a call alike. With estimates counted, every placement
/// acts and the last of the chain holds ([`Placements::current`]); with them
/// excluded, a placement of basis `estimate` decides nothing, and the last
/// placement of another basis holds, a withdraw among them
/// ([`Placements::current_without_estimates`]). A placement of basis `stated`
/// or `test` therefore still acts when an estimate follows it.
fn current_under<'a>(
    placements: &'a Placements,
    subject: &PlacementSubject,
    estimates: EvidencePolicy,
) -> Current<'a> {
    match estimates {
        EvidencePolicy::WithEstimates => placements.current(subject),
        EvidencePolicy::RecordsOnly => placements.current_without_estimates(subject),
    }
}

/// Where a prompt stands on the axis of work: by its stamp and the marks of
/// tokenprobe's tools that reach it, and the work placements of the prompt
/// over it, read with and without those of basis `estimate`.
///
/// It is made by [`PlaceFacts::place_of_prompt`] alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptPlace<'a> {
    base: PromptBase<'a>,
    late: Current<'a>,
    without_estimates: Current<'a>,
}

impl<'a> PromptPlace<'a> {
    /// The place without placements: what the stamp and the marks of tools
    /// that reach the prompt say, and what they named when the prompt is
    /// outside for them.
    pub fn base(&self) -> &PromptBase<'a> {
        &self.base
    }

    /// What the placements of the prompt say now.
    pub fn late(&self) -> &Current<'a> {
        &self.late
    }

    /// What the placements of the prompt say under the switch `estimates`
    /// (`current_under`): [`PromptPlace::late`] with estimates counted.
    pub fn late_under(&self, estimates: EvidencePolicy) -> &Current<'a> {
        match estimates {
            EvidencePolicy::WithEstimates => &self.late,
            EvidencePolicy::RecordsOnly => &self.without_estimates,
        }
    }

    /// The place of a call whose path reached this prompt and has no placement
    /// of its own.
    pub fn work(&self) -> CallWork<'a> {
        work_over(
            self.base.work.as_call_work(),
            self.late.effect_on(PathSubject::Prompt),
        )
    }
}

/// Which subject's work placements hold over a call's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateOf<'a> {
    /// None holds: the call's have none or end in a withdraw, and so do those
    /// of the prompt its path reached, or the path reached no prompt.
    Nothing,
    /// A placement of the call.
    Call(Late<'a>),
    /// A placement of the prompt the call's path reached.
    Prompt(Late<'a>),
    /// The placements that would decide the place are not one chain: the
    /// call's, or, when the call has none that holds, the prompt's; `kind`
    /// says which.
    Broken {
        /// The placements that are not one chain.
        chain: &'a BrokenChain,
        /// Whose they are: the call's or the prompt's.
        kind: PathSubject,
    },
}

impl<'a> LateOf<'a> {
    /// What these placements do to the place: none when none holds.
    pub fn effect(&self) -> Option<LateEffect<'a>> {
        match *self {
            LateOf::Nothing => None,
            LateOf::Call(late) | LateOf::Prompt(late) => Some(LateEffect::Placed(late)),
            LateOf::Broken { chain, kind } => Some(LateEffect::Broken { chain, kind }),
        }
    }
}

/// Where a call (or a tool call) stands on the axis of work, and through what:
/// the runs its path went up, where the path ended, and the work placements
/// over it.
///
/// It is made by [`PlaceFacts::place_of`] and [`PlaceFacts::place_of_tool_call`]
/// alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallPlace<'a> {
    steps: Vec<Step<'a>>,
    end: End<'a>,
    /// The place without placements, read once after the path.
    base: CallWork<'a>,
    /// The marks of tools that reach the prompt the path reached.
    marks: Vec<&'a ToolMark>,
    late: LateOf<'a>,
    /// The placements that hold when those of basis `estimate` decide
    /// nothing (`current_under` with estimates excluded).
    without_estimates: LateOf<'a>,
}

impl<'a> CallPlace<'a> {
    /// The runs the path went up, from the call's own run.
    pub fn steps(&self) -> &[Step<'a>] {
        &self.steps
    }

    /// Where the path ended.
    pub fn end(&self) -> &End<'a> {
        &self.end
    }

    /// The place without placements: where the path, and the stamp and the
    /// marks of tools of the prompt it reached, put the call.
    pub fn base(&self) -> CallWork<'a> {
        self.base
    }

    /// The marks of tokenprobe's tools that reach the prompt the path
    /// reached, a stop among them, in the order of their keys; none when the
    /// path reached no prompt.
    pub fn marks(&self) -> &[&'a ToolMark] {
        &self.marks
    }

    /// The work placements that hold over the place.
    pub fn late(&self) -> &LateOf<'a> {
        &self.late
    }

    /// The call's part of `report --by work` and the line's `work`: the place
    /// without placements, with the placements that hold over it.
    pub fn work(&self) -> CallWork<'a> {
        work_over(self.base(), self.late.effect())
    }

    /// The work placements that hold over the place under the switch
    /// `estimates` (`current_under`): [`CallPlace::late`] with estimates
    /// counted. With them excluded, a placement of basis `estimate` decides
    /// nothing in either chain, the call's or the prompt's: the last
    /// placement of another basis holds, and when the call's chain has none,
    /// the prompt's is read, as when the call has no placement (ADR-110).
    pub fn late_under(&self, estimates: EvidencePolicy) -> &LateOf<'a> {
        match estimates {
            EvidencePolicy::WithEstimates => &self.late,
            EvidencePolicy::RecordsOnly => &self.without_estimates,
        }
    }

    /// The place as a judgement under the one switch `estimates` reads it
    /// (REQ-11, ADR-111): the place without placements, with the placements
    /// [`CallPlace::late_under`] gives over it. With estimates counted it is
    /// [`CallPlace::work`]; with them excluded, a placement of basis
    /// `estimate` is passed over, and a placement of another basis (`stated`,
    /// `test`) under it still acts, as do placements that are not one chain.
    pub fn work_under(&self, estimates: EvidencePolicy) -> CallWork<'a> {
        work_over(self.base(), self.late_under(estimates).effect())
    }

    /// The prompt the call was placed by: its own for the main run, the one
    /// reached for a subagent's; none when the path reached no prompt.
    pub fn prompt(&self) -> Option<&'a PromptId> {
        self.end.prompt()
    }

    /// The tool call that started the call's own run: that of the first
    /// [`Step::Start`].
    pub fn started_by(&self) -> Option<&'a ToolCallId> {
        self.steps.iter().find_map(|step| match step {
            Step::Start { started_by, .. } => Some(*started_by),
            Step::Copied { .. } => None,
        })
    }
}

/// Where a commit a counted link places stands on the axis of work: the place
/// of each tool call that made it, and what decided (ADR-111, ADR-114).
///
/// It is made by [`PlaceFacts::place_of_linked_commit`] alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedPlace<'a> {
    makers: Vec<MakerPlace<'a>>,
    decided: LinkedDecided<'a>,
}

impl<'a> LinkedPlace<'a> {
    /// Where the commit stands, worked out from what decided.
    pub fn work(&self) -> CommitWork<'a> {
        match self.decided {
            LinkedDecided::Makers { work, tie, .. } => CommitWork::In { work, tie },
            LinkedDecided::MakersOutside(reason) => {
                CommitWork::Outside(CommitReason::Makers(reason))
            }
            LinkedDecided::Placement { own, .. } => own.work(),
        }
    }

    /// Each tool call that made it, with its place, in the order of the
    /// sightings; none when a correction made the link or no claim rests on an
    /// entry added in a span.
    pub fn makers(&self) -> &[MakerPlace<'a>] {
        &self.makers
    }

    /// What decided the place: the makers, or the commit's own placement.
    pub fn decided(&self) -> &LinkedDecided<'a> {
        &self.decided
    }
}

/// What decided the place of a commit a counted link places (ADR-114).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkedDecided<'a> {
    /// Its makers are all in this piece of work (ADR-111); its own
    /// placements decide nothing and are told beside it.
    Makers {
        /// The work.
        work: &'a WorkId,
        /// `estimate` when any of its makers is placed by an estimate,
        /// `record` otherwise ([`PlacedBy::tie`]).
        tie: Tie,
        /// The last of its own placements under the switch, beside the
        /// makers' place.
        beside: Beside<'a>,
    },
    /// Its makers put it outside, and no placement of its own holds.
    MakersOutside(CommitOutside),
    /// Its makers put it outside for `over`, and its own chain decides.
    Placement {
        /// The makers' reason, which the placement is read over.
        over: CommitOutside,
        /// What the commit's own chain holds.
        own: OwnPlace<'a>,
    },
}

/// A commit's own chain of work placements, read under the switch, when it
/// holds something: the place it gives (ADR-114).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnPlace<'a> {
    /// The last placement says this piece of work; the tie is `estimate`
    /// when its basis is, and `record` otherwise.
    In {
        /// The work.
        work: &'a WorkId,
        /// The placement that says it.
        late: Late<'a>,
    },
    /// The last placement says none (`placed_none`, with its basis).
    None(Late<'a>),
    /// The placements are not one chain (`placement_broken`).
    Broken(&'a BrokenChain),
}

impl<'a> OwnPlace<'a> {
    /// What a chain holds now, as a place: none when nothing holds (no
    /// placement, or a withdraw last).
    fn of(current: Current<'a>) -> Option<Self> {
        match current {
            Current::Nothing => None,
            Current::Placed(late) => Some(match late.says() {
                LateSays::Work(work) => OwnPlace::In { work, late },
                LateSays::NoWork => OwnPlace::None(late),
            }),
            Current::Broken(broken) => Some(OwnPlace::Broken(broken)),
        }
    }

    /// Where the commit stands by this placement.
    pub fn work(&self) -> CommitWork<'a> {
        match *self {
            OwnPlace::In { work, late } => CommitWork::In {
                work,
                tie: PlacedBy::Placement(late.placement().basis()).tie(),
            },
            OwnPlace::None(late) => {
                CommitWork::Outside(CommitReason::PlacedNone(late.placement().basis()))
            }
            OwnPlace::Broken(_) => CommitWork::Outside(CommitReason::PlacementBroken),
        }
    }
}

/// A linked commit's own chain, read under the switch, beside a makers' place
/// that is a piece of work: it decides nothing there (ADR-114).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside<'a> {
    /// No placement holds under the switch, or the last is a withdraw.
    Nothing,
    /// The last placement says the same piece of work.
    Agrees(Late<'a>),
    /// It says another piece of work, or none.
    Differs(Late<'a>),
    /// The placements are not one chain.
    Broken(&'a BrokenChain),
}

impl<'a> Beside<'a> {
    /// What `current` says beside the makers' piece of work `work`.
    fn of(work: &WorkId, current: Current<'a>) -> Self {
        match current {
            Current::Nothing => Beside::Nothing,
            Current::Placed(late) => match late.says() {
                LateSays::Work(placed) if placed == work => Beside::Agrees(late),
                LateSays::Work(_) | LateSays::NoWork => Beside::Differs(late),
            },
            Current::Broken(broken) => Beside::Broken(broken),
        }
    }
}

/// A tool call that made a commit, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MakerPlace<'a> {
    maker: Maker<'a>,
    place: CallPlace<'a>,
}

impl<'a> MakerPlace<'a> {
    /// The claim read as made by the tool call.
    pub fn maker(&self) -> &Maker<'a> {
        &self.maker
    }

    /// The place of the tool call ([`PlaceFacts::place_of_tool_call`]).
    pub fn place(&self) -> &CallPlace<'a> {
        &self.place
    }
}

/// Where a commit stands on the axis of work, worked out from its place: what
/// a part counts by (ADR-111, ADR-114).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitWork<'a> {
    /// It is in this piece of work.
    In {
        /// The work.
        work: &'a WorkId,
        /// `estimate` when an estimate takes part in the tie (one of its
        /// makers, or the placement that decided, is placed by one), `record`
        /// otherwise ([`PlacedBy::tie`]).
        tie: Tie,
    },
    /// It is in no piece of work, for this reason.
    Outside(CommitReason),
}

/// Why a commit is in no piece of work: its makers' reason, or that of its own
/// placement (ADR-114). No reason is folded into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommitReason {
    /// Its makers put it outside, for this reason, and no placement of its
    /// own holds.
    Makers(CommitOutside),
    /// Its own last placement puts it in no piece of work (`placed_none`).
    PlacedNone(Basis),
    /// Its own placements are not one chain (`placement_broken`, the subject
    /// `commit`).
    PlacementBroken,
}

/// Why a linked commit's makers put it in no piece of work (ADR-111). No
/// reason is folded into another. A commit's own placement never gives one:
/// that is [`CommitReason`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommitOutside {
    /// A correction made its link, which has no claim (`linked_by_correction`).
    LinkedByCorrection,
    /// Every claim of the link's strength rests on the output alone
    /// (`maker_not_in_span`).
    MakerNotInSpan,
    /// The tool calls that made it stand in different places
    /// (`makers_disagree`).
    MakersDisagree,
    /// Every tool call that made it is outside, for this one reason: the
    /// reason of a call, in its own word.
    Maker(CallOutside),
}

/// Why a call, or a tool call, is in no piece of work: every place of
/// [`CallWork`] but [`CallWork::In`], with what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallOutside {
    /// [`CallWork::Outside`].
    Outside(OutsideWork),
    /// [`CallWork::RunStopped`].
    RunStopped(RunStop),
    /// [`CallWork::NoPrompt`]. A tool call's path never ends here: only a
    /// call of the main run that carries no prompt id does.
    NoPrompt(OutsidePrompt),
    /// [`CallWork::PlacedNone`]. Its basis is part of the reason: two
    /// `placed_none` of different bases are not the same fact, so two makers
    /// of a commit outside for them are `makers_disagree`, though each is
    /// written with the one word `placed_none`.
    PlacedNone(Basis),
    /// [`CallWork::PlacementBroken`].
    PlacementBroken(PathSubject),
}

impl CallOutside {
    /// Why `work` is outside every piece of work; none when it is in one.
    pub fn of(work: &CallWork<'_>) -> Option<Self> {
        Self::in_or_out(*work).err()
    }

    /// `work` read as in a piece of work, with the tie of what put it there
    /// ([`PlacedBy::tie`]), or as outside, with its reason: the one reading
    /// of a place as in or out, which [`CallOutside::of`] and
    /// [`PlaceFacts::place_of_linked_commit`] also make of its makers.
    pub fn in_or_out(work: CallWork<'_>) -> Result<(&WorkId, Tie), Self> {
        match Side::of(work) {
            Side::In { work, tie } => Ok((work, tie)),
            Side::Out(reason) => Err(reason),
        }
    }
}

/// A place of a call read as in a piece of work, with its tie, or outside,
/// with its reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side<'a> {
    In { work: &'a WorkId, tie: Tie },
    Out(CallOutside),
}

impl<'a> Side<'a> {
    /// The one reading of a [`CallWork`] as in or out.
    fn of(work: CallWork<'a>) -> Self {
        match work {
            CallWork::In { work, by } => Side::In {
                work,
                tie: by.tie(),
            },
            CallWork::Outside(reason) => Side::Out(CallOutside::Outside(reason)),
            CallWork::RunStopped(reason) => Side::Out(CallOutside::RunStopped(reason)),
            CallWork::NoPrompt(path) => Side::Out(CallOutside::NoPrompt(path)),
            CallWork::PlacedNone(basis) => Side::Out(CallOutside::PlacedNone(basis)),
            CallWork::PlacementBroken(kind) => Side::Out(CallOutside::PlacementBroken(kind)),
        }
    }
}

/// The place of the makers read so far, `held`, with one more: the same piece
/// of work (an estimate's tie winning over a record's), or the same reason
/// outside; `None` when they stand apart. The reason is compared whole, with
/// what it holds: `placed_none` of basis `stated` and of basis `estimate` are
/// two reasons, as are two stops of a path at different places.
fn join<'a>(held: Option<Side<'a>>, next: Side<'a>) -> Option<Side<'a>> {
    match (held?, next) {
        (
            Side::In { work, tie },
            Side::In {
                work: other,
                tie: more,
            },
        ) if work == other => {
            let tie = match (tie, more) {
                (Tie::Estimate, _) | (_, Tie::Estimate) => Tie::Estimate,
                (Tie::Record, Tie::Record) => Tie::Record,
            };
            Some(Side::In { work, tie })
        }
        (Side::Out(reason), Side::Out(other)) if reason == other => Some(Side::Out(reason)),
        (Side::In { .. } | Side::Out(_), Side::In { .. } | Side::Out(_)) => None,
    }
}

/// One run a path went up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<'a> {
    /// A run answered its opening instruction: the tool call that started it,
    /// made in `started_in`.
    Start {
        /// The run.
        run: &'a AgentId,
        /// The tool call that started it.
        started_by: &'a ToolCallId,
        /// The run that tool call was made in.
        started_in: &'a Parent,
    },
    /// A response copied from the record of the run that started `run`: placed
    /// as a call of `starter`.
    Copied {
        /// The run whose file holds the copy.
        run: &'a AgentId,
        /// The run that started it.
        starter: &'a Parent,
    },
}

/// Where a path ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End<'a> {
    /// A call of the main run, by its own prompt id (ADR-106).
    OwnPrompt {
        /// The prompt id.
        prompt: &'a PromptId,
    },
    /// A call of the main run that carries no prompt id (ADR-101).
    NoPrompt(OutsidePrompt),
    /// A tool call of the main run, by its records.
    ToolCall(ToolCallPrompt<'a>),
    /// A later instruction of the main run to `run`, sent by the main run's
    /// tool calls `by`.
    Instruction {
        /// The run instructed.
        run: &'a AgentId,
        /// The prompt the instruction's line carries.
        prompt: &'a PromptId,
        /// The tool calls of the main run, made in that prompt, that sent a
        /// message to `run`: at least one.
        by: Vec<&'a ToolCallId>,
    },
    /// The path stopped: where, and why.
    Stopped(Stop<'a>),
}

impl<'a> End<'a> {
    /// The prompt the path reached; none when it reached none.
    fn prompt(&self) -> Option<&'a PromptId> {
        match self {
            End::OwnPrompt { prompt, .. } | End::Instruction { prompt, .. } => Some(*prompt),
            End::ToolCall(found) => Some(found.prompt),
            End::NoPrompt(_) | End::Stopped(_) => None,
        }
    }
}

/// The tool call of the main run a path ended at, and the prompt its records
/// name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolCallPrompt<'a> {
    reached_through: &'a ToolCallId,
    from: PromptFrom,
    prompt: &'a PromptId,
}

impl<'a> ToolCallPrompt<'a> {
    /// The tool call.
    pub fn reached_through(&self) -> &'a ToolCallId {
        self.reached_through
    }

    /// Which of its records named the prompt.
    pub fn prompt_from(&self) -> PromptFrom {
        self.from
    }

    /// The prompt.
    pub fn prompt(&self) -> &'a PromptId {
        self.prompt
    }
}

/// Which records of a tool call of the main run named its prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PromptFrom {
    /// The hook's tie alone.
    Hook,
    /// The transcript's tool use alone.
    Transcript,
    /// Both, naming the same prompt.
    Both,
}

/// Where a path stopped, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop<'a> {
    /// At the start of `run`.
    Start {
        /// The run.
        run: &'a AgentId,
        /// Why.
        why: StartStop,
    },
    /// At a tool call.
    ToolCall {
        /// The tool call.
        tool_call: &'a ToolCallId,
        /// Why.
        why: ToolCallStop,
    },
    /// At the instruction a line of `run` answers.
    Instruction {
        /// The run.
        run: &'a AgentId,
        /// Why.
        why: InstructionStop<'a>,
    },
}

impl Stop<'_> {
    /// The reason a call whose path stopped here is in no piece of work.
    pub fn reason(&self) -> RunStop {
        match self {
            Stop::Start { why, .. } => RunStop::Start(*why),
            Stop::ToolCall { why, .. } => RunStop::ToolCall(*why),
            Stop::Instruction { why, .. } => RunStop::Instruction(why.word()),
        }
    }
}

/// Why a path stopped at the start of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StartStop {
    /// No start of the run was seen.
    NotSeen,
    /// The run's metadata named no tool call.
    NotCarried,
    /// Starts that differ were received for the run.
    Disputed,
    /// The path reached a run it had gone through.
    Loops,
}

impl StartStop {
    /// Every reason, in the order they are declared.
    pub const ALL: [StartStop; 4] = [
        StartStop::NotSeen,
        StartStop::NotCarried,
        StartStop::Disputed,
        StartStop::Loops,
    ];
}

/// Why a path stopped at a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ToolCallStop {
    /// No record of the tool call was seen.
    NotSeen,
    /// Ties that differ were received for it.
    TieDisputed,
    /// Tool uses that differ were received for it in the file of its run.
    ToolUseDisputed,
    /// Its tie names a run other than the one the path names. (A tool use is
    /// kept under the run of its file, so it is found only in the run it names.)
    RunDisagrees,
    /// Its records carried no prompt id.
    PromptNotCarried,
    /// Its records carried none that is an id, and one carried one that is not.
    PromptUnreadable,
    /// Its two records name different prompts.
    PromptsDisagree,
}

impl ToolCallStop {
    /// Every reason, in the order they are declared.
    pub const ALL: [ToolCallStop; 7] = [
        ToolCallStop::NotSeen,
        ToolCallStop::TieDisputed,
        ToolCallStop::ToolUseDisputed,
        ToolCallStop::RunDisagrees,
        ToolCallStop::PromptNotCarried,
        ToolCallStop::PromptUnreadable,
        ToolCallStop::PromptsDisagree,
    ];
}

/// Why a path stopped at the instruction a line of a run answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstructionStop<'a> {
    /// No instruction of the call was seen, and the run's start was.
    NotSeen,
    /// Instructions that differ were received for the call.
    Disputed,
    /// A later instruction of the main run whose line carries no prompt id.
    PromptNotCarried,
    /// A later instruction of the main run that no tool call of the main run,
    /// made in the prompt its line carries, sent to the run.
    NotConfirmed,
    /// A message from another run: the run that sent it.
    FromRun {
        /// The run that sent it.
        sender: &'a AgentId,
    },
    /// The parent links ended before an instruction.
    NotReached(WalkEnd),
    /// The file holds more than one line of the shape of an opening instruction.
    OpeningNotUnique,
}

impl InstructionStop<'_> {
    /// The reason, without what it names.
    pub fn word(&self) -> InstructionStopWord {
        match self {
            Self::NotSeen => InstructionStopWord::NotSeen,
            Self::Disputed => InstructionStopWord::Disputed,
            Self::PromptNotCarried => InstructionStopWord::PromptNotCarried,
            Self::NotConfirmed => InstructionStopWord::NotConfirmed,
            Self::FromRun { .. } => InstructionStopWord::FromRun,
            Self::NotReached(_) => InstructionStopWord::NotReached,
            Self::OpeningNotUnique => InstructionStopWord::OpeningNotUnique,
        }
    }
}

/// The reason of an [`InstructionStop`], without what it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InstructionStopWord {
    /// [`InstructionStop::NotSeen`].
    NotSeen,
    /// [`InstructionStop::Disputed`].
    Disputed,
    /// [`InstructionStop::PromptNotCarried`].
    PromptNotCarried,
    /// [`InstructionStop::NotConfirmed`].
    NotConfirmed,
    /// [`InstructionStop::FromRun`].
    FromRun,
    /// [`InstructionStop::NotReached`].
    NotReached,
    /// [`InstructionStop::OpeningNotUnique`].
    OpeningNotUnique,
}

impl InstructionStopWord {
    /// Every reason, in the order they are declared.
    pub const ALL: [InstructionStopWord; 7] = [
        InstructionStopWord::NotSeen,
        InstructionStopWord::Disputed,
        InstructionStopWord::PromptNotCarried,
        InstructionStopWord::NotConfirmed,
        InstructionStopWord::FromRun,
        InstructionStopWord::NotReached,
        InstructionStopWord::OpeningNotUnique,
    ];
}

/// Why a call's path reached no prompt: the reason of `report --by work`'s
/// `run_reasons`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunStop {
    /// At the start of a run.
    Start(StartStop),
    /// At a tool call.
    ToolCall(ToolCallStop),
    /// At an instruction.
    Instruction(InstructionStopWord),
}

impl RunStop {
    /// Every reason, the starts first, then the tool calls, then the
    /// instructions, each in the order they are declared.
    pub const ALL: [RunStop; 18] = [
        RunStop::Start(StartStop::NotSeen),
        RunStop::Start(StartStop::NotCarried),
        RunStop::Start(StartStop::Disputed),
        RunStop::Start(StartStop::Loops),
        RunStop::ToolCall(ToolCallStop::NotSeen),
        RunStop::ToolCall(ToolCallStop::TieDisputed),
        RunStop::ToolCall(ToolCallStop::ToolUseDisputed),
        RunStop::ToolCall(ToolCallStop::RunDisagrees),
        RunStop::ToolCall(ToolCallStop::PromptNotCarried),
        RunStop::ToolCall(ToolCallStop::PromptUnreadable),
        RunStop::ToolCall(ToolCallStop::PromptsDisagree),
        RunStop::Instruction(InstructionStopWord::NotSeen),
        RunStop::Instruction(InstructionStopWord::Disputed),
        RunStop::Instruction(InstructionStopWord::PromptNotCarried),
        RunStop::Instruction(InstructionStopWord::NotConfirmed),
        RunStop::Instruction(InstructionStopWord::FromRun),
        RunStop::Instruction(InstructionStopWord::NotReached),
        RunStop::Instruction(InstructionStopWord::OpeningNotUnique),
    ];
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::call::{Calls, Received};
    use crate::domain::ids::RequestId;
    use crate::domain::ids::WriterName;
    use crate::domain::kind::EventKind;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::placement::{
        Basis, ChainBreakage, KeptPlacement, PathSubject, Placement, PlacementContent,
        PlacementKey, PlacementSays,
    };
    use crate::domain::prompt::PromptSubmission;
    use crate::domain::tie::{
        Addressee, Kept, TiedCall, ToolCallTie, ToolUseRun, TranscriptToolUse, UsedTool,
    };
    use crate::domain::time::Timestamp;
    use crate::domain::work::{OutsideWork, PromptStamp, StampSource, Stamped, WorkId};

    fn session() -> SessionId {
        SessionId::try_from("s1").expect("valid")
    }

    fn agent(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid")
    }

    fn tool(text: &str) -> ToolCallId {
        ToolCallId::try_from(text).expect("valid")
    }

    fn prompt(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid")
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    /// The place of a call the stamp put in `work`.
    fn stamped(work: &WorkId) -> CallWork<'_> {
        CallWork::In {
            work,
            by: PlacedBy::Stamp,
        }
    }

    /// The place of a call a placement of `basis` put in `work`.
    fn placed(work: &WorkId, basis: Basis) -> CallWork<'_> {
        CallWork::In {
            work,
            by: PlacedBy::Placement(basis),
        }
    }

    /// The prompt `text` of session s1, as a subject of placements.
    fn on_prompt(text: &str) -> PlacementSubject {
        PlacementSubject::Prompt(PromptRef::new(session(), prompt(text)))
    }

    /// The call `request`, as a subject of placements.
    fn on_call(request: &str) -> PlacementSubject {
        PlacementSubject::Call(RequestId::try_from(request).expect("valid"))
    }

    fn into(text: &str) -> PlacementSays {
        PlacementSays::Work(work(text))
    }

    fn key(text: &str) -> CallKey {
        CallKey::new(session(), tool(text))
    }

    fn carried(text: &str) -> CarriedPrompt {
        CarriedPrompt::Carried(prompt(text))
    }

    /// The facts a test places calls with: prompts stamped with work, and the
    /// records of tool calls, starts and instructions, each kind given whole.
    #[derive(Default)]
    struct Ledger {
        stamps: Vec<(&'static str, &'static str)>,
        ties: Vec<ToolCallTie>,
        tie_disputes: Vec<ToolCallTie>,
        uses: Vec<TranscriptToolUse>,
        use_disputes: Vec<TranscriptToolUse>,
        starts: Vec<((SessionId, AgentId), StartedBy)>,
        start_disputes: Vec<(SessionId, AgentId)>,
        instructions: Vec<((SessionId, AgentId, RequestId), Answers)>,
        instruction_disputes: Vec<(SessionId, AgentId, RequestId)>,
        placements: Vec<KeptPlacement>,
        unread: BTreeSet<PlacementSubject>,
        /// Prompts of session s1 with a stamp of any kind.
        stamped: Vec<(&'static str, Stamped)>,
        /// Prompts of session s1 submitted with no stamp.
        submitted: Vec<&'static str>,
        marks: Vec<KeptWorkMark>,
    }

    impl Ledger {
        /// Prompt `prompt_text` of session s1 is stamped with `stamp`.
        fn stamp_as(mut self, prompt_text: &'static str, stamp: Stamped) -> Self {
            self.stamped.push((prompt_text, stamp));
            self
        }

        /// Prompt `prompt_text` of session s1 was submitted, and no stamp names it.
        fn submitted(mut self, prompt_text: &'static str) -> Self {
            self.submitted.push(prompt_text);
            self
        }

        /// A mark the tool call `id` of session s1, made in `run`, wrote: the
        /// `number`th, saying `says`, in the session's scope, after none.
        fn tool_mark(mut self, number: u8, id: &str, run: SeenPlace, says: WorkSays) -> Self {
            self.marks.push(KeptWorkMark::new(
                WorkMarkKey::from_sha256(&[number; 32]),
                crate::domain::work::WorkMark::new(
                    crate::domain::work::WorkScope::Session(session()),
                    None,
                    says,
                    Timestamp::from_unix_nanos(i64::from(number)),
                    MadeBy::Tool { call: key(id), run },
                ),
            ));
            self
        }

        /// Prompt `prompt` of session s1 is stamped with `work`.
        fn stamp(mut self, prompt_text: &'static str, work_text: &'static str) -> Self {
            self.stamps.push((prompt_text, work_text));
            self
        }

        fn tie(
            mut self,
            id: &str,
            run: SeenPlace,
            tool_call: TiedCall,
            said: CarriedPrompt,
        ) -> Self {
            self.ties
                .push(ToolCallTie::new(key(id), run, tool_call, said));
            self
        }

        fn main_use(mut self, id: &str, tool_call: UsedTool, said: CarriedPrompt) -> Self {
            self.uses.push(TranscriptToolUse::new(
                key(id),
                tool_call,
                ToolUseRun::Main { prompt: said },
            ));
            self
        }

        fn agent_use(mut self, id: &str, run: &str, answers: Answers) -> Self {
            self.uses.push(TranscriptToolUse::new(
                key(id),
                TiedCall::SubagentStart,
                ToolUseRun::Agent {
                    agent: agent(run),
                    answers,
                },
            ));
            self
        }

        fn start(mut self, run: &str, by: &str, parent: Parent) -> Self {
            self.starts.push((
                (session(), agent(run)),
                StartedBy::ToolCall {
                    tool_call: tool(by),
                    parent,
                },
            ));
            self
        }

        fn answers(mut self, run: &str, request: &str, answers: Answers) -> Self {
            self.instructions.push((
                (
                    session(),
                    agent(run),
                    RequestId::try_from(request).expect("valid"),
                ),
                answers,
            ));
            self
        }

        /// Puts a placement of `subject` saying `says` with `basis` after the
        /// last one of its chain. Each is received earlier than the one before
        /// it, so that only the chain can order them (ADR-110).
        fn place(mut self, subject: PlacementSubject, says: PlacementSays, basis: Basis) -> Self {
            let after = self
                .placements
                .iter()
                .rfind(|kept| kept.placement().subject() == &subject)
                .map(|kept| *kept.key());
            let number = u8::try_from(self.placements.len() + 1).expect("few placements");
            // An estimate names its method; the other bases name none.
            let method = (basis == Basis::Estimate)
                .then(|| crate::domain::ids::MethodId::try_from("window/1").expect("valid"));
            let content = PlacementContent::new(
                subject,
                says,
                crate::domain::placement::Grounds::of(basis, method)
                    .expect("an estimate names its method"),
                WriterName::try_from("reader").expect("valid"),
            );
            self.placements.push(KeptPlacement::new(
                PlacementKey::from_sha256(&[number; 32]),
                Placement::new(
                    content,
                    after,
                    None,
                    None,
                    Timestamp::from_unix_nanos(1_000 - i64::from(number)),
                    None,
                ),
            ));
            self
        }

        /// A file under the name of `subject` could not be read.
        fn unread(mut self, subject: PlacementSubject) -> Self {
            self.unread.insert(subject);
            self
        }

        fn facts(self) -> PlaceFacts {
            let stamps = Stamps::new(
                self.stamps
                    .iter()
                    .map(|(p, w)| {
                        PromptStamp::new(
                            PromptRef::new(session(), prompt(p)),
                            Stamped::work(work(w), BTreeSet::from([StampSource::Variable]))
                                .expect("a source"),
                        )
                    })
                    .chain(self.stamped.iter().map(|(p, stamp)| {
                        PromptStamp::new(PromptRef::new(session(), prompt(p)), stamp.clone())
                    })),
            );
            let submissions = Submissions::new(
                self.stamps
                    .iter()
                    .map(|(p, _)| *p)
                    .chain(self.stamped.iter().map(|(p, _)| *p))
                    .chain(self.submitted.iter().copied())
                    .map(|p| PromptSubmission::new(PromptRef::new(session(), prompt(p)))),
            );
            PlaceFacts::new(
                submissions,
                stamps,
                ToolCallRecords::new(self.ties, self.tie_disputes, self.uses, self.use_disputes),
                RunStarts::new(Kept::new(self.starts, self.start_disputes)),
                CallInstructions::new(Kept::new(self.instructions, self.instruction_disputes)),
                Placements::new(self.placements, self.unread),
                ToolMarks::of(self.marks),
                Damaged::default(),
            )
        }
    }

    /// A call of the run of `run` (main when none, else an agent whose parent
    /// the record says is main), with the request id `request`, carrying
    /// `carried` as its prompt id.
    fn call(request: &str, run: Option<&str>, carried: Option<&str>) -> Calls {
        let mut spec = FactSpec::transcript(&format!("m-{request}"), request);
        spec = match carried {
            Some(text) => spec.prompt(text),
            None => spec.no_prompt(),
        };
        if let Some(id) = run {
            spec = spec.run(RunRef::Agent {
                id: agent(id),
                parent: Parent::Main,
            });
        }
        calls_of(&[spec])
    }

    fn calls_of(specs: &[FactSpec]) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated));
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    fn only(calls: &Calls) -> &Call {
        calls.iter().next().expect("one call")
    }

    fn starts_main(run: &str, by: &str) -> Ledger {
        Ledger::default().start(run, by, Parent::Main)
    }

    fn start_tool<W>() -> TiedCall<W> {
        TiedCall::SubagentStart
    }

    fn message_to<W>(run: &str) -> TiedCall<W> {
        TiedCall::SubagentMessage {
            to: Addressee::Agent(agent(run)),
        }
    }

    #[test]
    fn a_call_of_the_main_run_is_placed_by_its_own_prompt() {
        let facts = Ledger::default().stamp("p1", "A").facts();
        let calls = call("r1", None, Some("p1"));
        let place = facts.place_of(only(&calls));
        assert!(place.steps().is_empty());
        assert!(matches!(place.end(), End::OwnPrompt { .. }));
        assert_eq!(place.work(), stamped(&work("A")));
        assert_eq!(place.prompt(), Some(&prompt("p1")));

        let none = call("r2", None, None);
        let place = facts.place_of(only(&none));
        assert!(place.steps().is_empty());
        assert_eq!(
            place.work(),
            CallWork::NoPrompt(OutsidePrompt::TranscriptCarriedNone)
        );
        assert_eq!(place.prompt(), None);
    }

    /// The call answers its run's opening instruction and carries the
    /// id of a later prompt that sent the run nothing.
    #[test]
    fn a_subagents_call_answering_its_opening_is_in_the_work_of_the_tool_call_that_started_it() {
        let facts = starts_main("a", "T")
            .stamp("p1", "A")
            .stamp("p2", "B")
            .main_use("T", start_tool(), carried("p1"))
            .answers("a", "r1", Answers::Opening)
            .facts();
        let calls = call("r1", Some("a"), Some("p2"));
        let place = facts.place_of(only(&calls));
        assert_eq!(place.work(), stamped(&work("A")));
        assert_eq!(place.prompt(), Some(&prompt("p1")));
        assert_eq!(place.started_by(), Some(&tool("T")));
        assert_eq!(
            place.steps(),
            &[Step::Start {
                run: &agent("a"),
                started_by: &tool("T"),
                started_in: &Parent::Main,
            }]
        );
        let End::ToolCall(found) = place.end() else {
            panic!("expected the end at a tool call, got {:?}", place.end());
        };
        assert_eq!(found.reached_through(), &tool("T"));
        assert_eq!(found.prompt_from(), PromptFrom::Transcript);
    }

    /// A later instruction of the main run, sent in p2.
    #[test]
    fn a_call_answering_a_later_instruction_is_in_the_work_of_the_prompt_that_sent_it() {
        let base = || {
            starts_main("a", "T")
                .stamp("p1", "A")
                .stamp("p2", "B")
                .main_use("T", start_tool(), carried("p1"))
                .answers("a", "r1", Answers::MainRun(Some(prompt("p2"))))
        };
        // The call carries p3: the id changed again after the instruction.
        let calls = call("r1", Some("a"), Some("p3"));

        let facts = base()
            .main_use("T2", message_to("a"), carried("p2"))
            .facts();
        let place = facts.place_of(only(&calls));
        assert_eq!(place.work(), stamped(&work("B")));
        assert!(place.steps().is_empty());
        assert_eq!(place.started_by(), None);
        let End::Instruction {
            by, prompt: sent, ..
        } = place.end()
        else {
            panic!("expected the end at an instruction, got {:?}", place.end());
        };
        assert_eq!(by, &vec![&tool("T2")]);
        assert_eq!(*sent, &prompt("p2"));

        let not_confirmed =
            CallWork::RunStopped(RunStop::Instruction(InstructionStopWord::NotConfirmed));
        // No record of T2.
        let facts = base().facts();
        assert_eq!(facts.place_of(only(&calls)).work(), not_confirmed);
        // T2 was sent to another agent.
        let facts = base()
            .main_use("T2", message_to("b"), carried("p2"))
            .facts();
        assert_eq!(facts.place_of(only(&calls)).work(), not_confirmed);
        // T2 was made in another prompt.
        let facts = base()
            .main_use("T2", message_to("a"), carried("p1"))
            .facts();
        assert_eq!(facts.place_of(only(&calls)).work(), not_confirmed);

        // The instruction's line carries no prompt id.
        let facts = starts_main("a", "T")
            .main_use("T2", message_to("a"), carried("p2"))
            .answers("a", "r1", Answers::MainRun(None))
            .facts();
        assert_eq!(
            facts.place_of(only(&calls)).work(),
            CallWork::RunStopped(RunStop::Instruction(InstructionStopWord::PromptNotCarried))
        );
    }

    /// The place reads ids only; the call's time changes nothing.
    #[test]
    fn the_time_of_a_call_does_not_move_it() {
        let facts = starts_main("a", "T")
            .stamp("p1", "A")
            .main_use("T", start_tool(), carried("p1"))
            .answers("a", "r1", Answers::Opening)
            .facts();
        let spec = FactSpec::transcript("m1", "r1")
            .prompt("p9")
            .run(RunRef::Agent {
                id: agent("a"),
                parent: Parent::Main,
            });
        let early = calls_of(&[spec.clone().at(1)]);
        let late = calls_of(&[spec.at(9_000_000)]);
        assert_eq!(facts.place_of(only(&early)), facts.place_of(only(&late)));
    }

    /// The two records of a tool call of the main run.
    #[test]
    fn a_tool_call_of_the_main_run_takes_the_prompt_its_records_name() {
        let calls = call("r1", Some("a"), Some("p9"));
        let place_with = |ledger: Ledger| {
            let facts = ledger
                .stamp("p1", "A")
                .stamp("p2", "B")
                .answers("a", "r1", Answers::Opening)
                .facts();
            let place = facts.place_of(only(&calls));
            match place.end() {
                End::ToolCall(found) => Ok(found.prompt_from()),
                End::Stopped(stop) => Err(stop.reason()),
                other => panic!("unexpected end {other:?}"),
            }
        };
        let main = SeenPlace::Main;
        assert_eq!(
            place_with(starts_main("a", "T").tie("T", main.clone(), start_tool(), carried("p1"))),
            Ok(PromptFrom::Hook)
        );
        assert_eq!(
            place_with(starts_main("a", "T").main_use("T", start_tool(), carried("p1"))),
            Ok(PromptFrom::Transcript)
        );
        assert_eq!(
            place_with(
                starts_main("a", "T")
                    .tie("T", main.clone(), start_tool(), carried("p1"))
                    .main_use("T", start_tool(), carried("p1"))
            ),
            Ok(PromptFrom::Both)
        );
        assert_eq!(
            place_with(
                starts_main("a", "T")
                    .tie("T", main.clone(), start_tool(), carried("p1"))
                    .main_use("T", start_tool(), carried("p2"))
            ),
            Err(RunStop::ToolCall(ToolCallStop::PromptsDisagree))
        );
        assert_eq!(
            place_with(
                starts_main("a", "T")
                    .tie("T", main.clone(), start_tool(), CarriedPrompt::Unreadable)
                    .main_use("T", start_tool(), carried("p1"))
            ),
            Ok(PromptFrom::Transcript)
        );
        assert_eq!(
            place_with(starts_main("a", "T").tie(
                "T",
                main.clone(),
                start_tool(),
                CarriedPrompt::Unreadable
            )),
            Err(RunStop::ToolCall(ToolCallStop::PromptUnreadable))
        );
    }

    /// A path that stops says where and why, and the prompt id the
    /// call carries never places it.
    #[test]
    fn a_path_that_stops_says_why_and_falls_back_to_nothing() {
        let calls = call("r1", Some("a"), Some("p1"));
        let reason = |ledger: Ledger| {
            let facts = ledger.stamp("p1", "A").facts();
            let place = facts.place_of(only(&calls));
            assert_eq!(place.prompt(), None);
            match place.work() {
                CallWork::RunStopped(stop) => stop,
                other => panic!("expected a stopped path, got {other:?}"),
            }
        };
        let opening = |ledger: Ledger| ledger.answers("a", "r1", Answers::Opening);
        let main = SeenPlace::Main;

        assert_eq!(
            reason(Ledger::default()),
            RunStop::Start(StartStop::NotSeen)
        );
        assert_eq!(
            reason(starts_main("a", "T")),
            RunStop::Instruction(InstructionStopWord::NotSeen)
        );
        let mut not_carried = opening(Ledger::default());
        not_carried
            .starts
            .push(((session(), agent("a")), StartedBy::NotCarried));
        assert_eq!(reason(not_carried), RunStop::Start(StartStop::NotCarried));
        let mut disputed = opening(starts_main("a", "T"));
        disputed.start_disputes.push((session(), agent("a")));
        assert_eq!(reason(disputed), RunStop::Start(StartStop::Disputed));
        assert_eq!(
            reason(opening(starts_main("a", "T"))),
            RunStop::ToolCall(ToolCallStop::NotSeen)
        );
        assert_eq!(
            reason(opening(starts_main("a", "T")).tie(
                "T",
                main.clone(),
                start_tool(),
                CarriedPrompt::NotCarried
            )),
            RunStop::ToolCall(ToolCallStop::PromptNotCarried)
        );
        let mut two_ties =
            opening(starts_main("a", "T")).tie("T", main.clone(), start_tool(), carried("p1"));
        two_ties.tie_disputes.push(ToolCallTie::new(
            key("T"),
            main.clone(),
            start_tool(),
            carried("p2"),
        ));
        assert_eq!(
            reason(two_ties),
            RunStop::ToolCall(ToolCallStop::TieDisputed)
        );
        let mut two_uses =
            opening(starts_main("a", "T")).main_use("T", start_tool(), carried("p1"));
        two_uses.use_disputes.push(TranscriptToolUse::new(
            key("T"),
            start_tool(),
            ToolUseRun::Main {
                prompt: carried("p2"),
            },
        ));
        assert_eq!(
            reason(two_uses),
            RunStop::ToolCall(ToolCallStop::ToolUseDisputed)
        );
        // The tie says the tool call of the main run was made in a subagent.
        assert_eq!(
            reason(opening(starts_main("a", "T")).tie(
                "T",
                SeenPlace::Agent(agent("z")),
                start_tool(),
                carried("p1")
            )),
            RunStop::ToolCall(ToolCallStop::RunDisagrees)
        );
        // The tie says the tool call of a subagent was made in the main run.
        let mut nested = opening(Ledger::default())
            .start("b", "T", Parent::Main)
            .main_use("T", start_tool(), carried("p1"))
            .tie("U", main.clone(), start_tool(), carried("p1"))
            .agent_use("U", "b", Answers::Opening);
        nested.starts.push((
            (session(), agent("a")),
            StartedBy::ToolCall {
                tool_call: tool("U"),
                parent: Parent::Agent(agent("b")),
            },
        ));
        assert_eq!(
            reason(nested),
            RunStop::ToolCall(ToolCallStop::RunDisagrees)
        );
        // Instructions that differ for the call.
        let mut two = starts_main("a", "T").answers("a", "r1", Answers::Opening);
        two.instruction_disputes.push((
            session(),
            agent("a"),
            RequestId::try_from("r1").expect("valid"),
        ));
        assert_eq!(
            reason(two),
            RunStop::Instruction(InstructionStopWord::Disputed)
        );
        // A run whose start names a tool call of itself.
        let looping = Ledger::default()
            .start("a", "U", Parent::Agent(agent("a")))
            .agent_use("U", "a", Answers::Opening)
            .answers("a", "r1", Answers::Opening);
        assert_eq!(reason(looping), RunStop::Start(StartStop::Loops));
    }

    /// On the side of the place, what the reader decided stops the path
    /// with its own reason, and names the sender of a message.
    #[test]
    fn an_instruction_that_places_nothing_says_which() {
        let calls = call("r1", Some("a"), Some("p1"));
        let facts = starts_main("a", "T")
            .stamp("p1", "A")
            .answers("a", "r1", Answers::OtherRun(agent("b")))
            .facts();
        let place = facts.place_of(only(&calls));
        assert_eq!(
            place.end(),
            &End::Stopped(Stop::Instruction {
                run: &agent("a"),
                why: InstructionStop::FromRun {
                    sender: &agent("b")
                },
            })
        );
        for (answers, word) in [
            (
                Answers::NotReached(WalkEnd::CompactSummary),
                InstructionStopWord::NotReached,
            ),
            (
                Answers::NotReached(WalkEnd::UnknownOrigin),
                InstructionStopWord::NotReached,
            ),
            (
                Answers::OpeningNotUnique,
                InstructionStopWord::OpeningNotUnique,
            ),
        ] {
            let facts = starts_main("a", "T")
                .stamp("p1", "A")
                .answers("a", "r1", answers)
                .facts();
            assert_eq!(
                facts.place_of(only(&calls)).work(),
                CallWork::RunStopped(RunStop::Instruction(word))
            );
        }
    }

    /// The tool use read is the one in the file of the run the path names,
    /// not a copy of it in another run's file.
    #[test]
    fn a_tool_call_is_read_in_the_file_of_its_own_run() {
        let facts = starts_main("a", "T")
            .stamp("p1", "A")
            .stamp("p2", "B")
            .main_use("T", start_tool(), carried("p1"))
            .agent_use("T", "a", Answers::Copied)
            .answers("a", "r1", Answers::Opening)
            .facts();
        let calls = call("r1", Some("a"), Some("p2"));
        assert_eq!(facts.place_of(only(&calls)).work(), stamped(&work("A")));
    }

    /// The parent of a nested run is the one its start names, not the one
    /// the call's run holds (here main, as an event that carries none gives it).
    #[test]
    fn a_nested_run_follows_its_starts_to_the_main_run() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p9").run(RunRef::Agent {
            id: agent("b"),
            parent: Parent::Main,
        })]);
        let nested = || {
            Ledger::default()
                .stamp("p1", "A")
                .stamp("p2", "B")
                .start("b", "U", Parent::Agent(agent("a")))
                .answers("b", "r1", Answers::Opening)
                .main_use("T", start_tool(), carried("p1"))
                .main_use("T2", message_to("a"), carried("p2"))
        };

        let facts = nested()
            .start("a", "T", Parent::Main)
            .agent_use("U", "a", Answers::Opening)
            .facts();
        let place = facts.place_of(only(&calls));
        assert_eq!(place.work(), stamped(&work("A")));
        assert_eq!(
            place.steps(),
            &[
                Step::Start {
                    run: &agent("b"),
                    started_by: &tool("U"),
                    started_in: &Parent::Agent(agent("a")),
                },
                Step::Start {
                    run: &agent("a"),
                    started_by: &tool("T"),
                    started_in: &Parent::Main,
                },
            ]
        );
        assert_eq!(place.started_by(), Some(&tool("U")));
        let End::ToolCall(found) = place.end() else {
            panic!("expected the end at a tool call, got {:?}", place.end());
        };
        assert_eq!(found.reached_through(), &tool("T"));

        // The start of `a` is not seen: the path stops at `a`.
        let facts = nested().agent_use("U", "a", Answers::Opening).facts();
        assert_eq!(
            facts.place_of(only(&calls)).end(),
            &End::Stopped(Stop::Start {
                run: &agent("a"),
                why: StartStop::NotSeen,
            })
        );

        // U's line answers a later instruction of the main run, sent by T2.
        let facts = nested()
            .start("a", "T", Parent::Main)
            .agent_use("U", "a", Answers::MainRun(Some(prompt("p2"))))
            .facts();
        let place = facts.place_of(only(&calls));
        assert_eq!(place.work(), stamped(&work("B")));
        assert_eq!(place.steps().len(), 1);
        assert!(matches!(place.end(), End::Instruction { .. }));
    }

    /// A response copied into a's file from the run that started a is
    /// placed as a call of that run.
    #[test]
    fn a_copied_response_is_placed_as_a_call_of_the_run_that_started_it() {
        // a was started by b; b by the main run's T.
        let ledger = || {
            Ledger::default()
                .stamp("p1", "A")
                .start("a", "U", Parent::Agent(agent("b")))
                .start("b", "T", Parent::Main)
                .main_use("T", start_tool(), carried("p1"))
                .answers("a", "r1", Answers::Copied)
                .answers("b", "r1", Answers::Opening)
        };
        let calls = call("r1", Some("a"), Some("p9"));
        let facts = ledger().facts();
        let place = facts.place_of(only(&calls));
        assert_eq!(place.work(), stamped(&work("A")));
        assert_eq!(
            place.steps(),
            &[
                Step::Copied {
                    run: &agent("a"),
                    starter: &Parent::Agent(agent("b")),
                },
                Step::Start {
                    run: &agent("b"),
                    started_by: &tool("T"),
                    started_in: &Parent::Main,
                },
            ]
        );

        // A copy of the main run's response: placed by the call's own prompt id.
        let facts = Ledger::default()
            .stamp("p1", "A")
            .start("a", "T", Parent::Main)
            .answers("a", "r1", Answers::Copied)
            .facts();
        let calls = call("r1", Some("a"), Some("p1"));
        let place = facts.place_of(only(&calls));
        assert_eq!(place.work(), stamped(&work("A")));
        assert!(matches!(place.end(), End::OwnPrompt { .. }));
    }

    /// A ledger with none of the records of runs places a subagent's call
    /// outside, its start not seen, whatever prompt id it carries.
    #[test]
    fn with_no_records_a_subagents_call_is_outside_its_start_not_seen() {
        let facts = Ledger::default().stamp("p1", "A").facts();
        let calls = call("r1", Some("a"), Some("p1"));
        assert_eq!(
            facts.place_of(only(&calls)).work(),
            CallWork::RunStopped(RunStop::Start(StartStop::NotSeen))
        );
    }

    #[test]
    fn a_tool_call_is_placed_by_the_same_path() {
        let facts = starts_main("a", "T")
            .stamp("p1", "A")
            .main_use("T", start_tool(), carried("p1"))
            .agent_use("U", "a", Answers::Opening)
            .facts();
        let tool_key = key("U");
        let run = SeenPlace::Agent(agent("a"));
        let place = facts.place_of_tool_call(&tool_key, &run);
        assert_eq!(place.work(), stamped(&work("A")));
        assert_eq!(place.started_by(), Some(&tool("T")));

        let main_key = key("T");
        let main = SeenPlace::Main;
        let place = facts.place_of_tool_call(&main_key, &main);
        assert!(place.steps().is_empty());
        assert_eq!(place.prompt(), Some(&prompt("p1")));
    }

    #[test]
    fn a_prompt_reached_in_no_work_is_outside_with_the_prompts_reason() {
        let facts = starts_main("a", "T")
            .main_use("T", start_tool(), carried("p7"))
            .answers("a", "r1", Answers::Opening)
            .facts();
        let calls = call("r1", Some("a"), Some("p1"));
        let place = facts.place_of(only(&calls));
        assert_eq!(
            place.work(),
            CallWork::Outside(OutsideWork::SubmissionNotSeen)
        );
        assert_eq!(place.prompt(), Some(&prompt("p7")));
    }

    #[test]
    fn every_reason_of_a_stopped_path_is_listed_once() {
        let all: BTreeSet<RunStop> = RunStop::ALL.into_iter().collect();
        assert_eq!(all.len(), 18);
        let parts: BTreeMap<&str, usize> = BTreeMap::from([
            ("start", StartStop::ALL.len()),
            ("tool_call", ToolCallStop::ALL.len()),
            ("instruction", InstructionStopWord::ALL.len()),
        ]);
        assert_eq!(parts.values().sum::<usize>(), 18);
    }

    /// ADR-110: the last placement of a chain holds, whatever its basis and
    /// whenever it was received; a withdraw returns the subject to the place
    /// without placements, which stays as the base.
    #[test]
    fn the_last_placement_of_a_chain_holds_and_a_withdraw_returns_to_the_stamp() {
        let calls = call("r1", None, Some("p1"));
        let (a, c) = (work("A"), work("C"));
        let holds = |ledger: Ledger, wanted: CallWork<'_>, by_prompt: bool| {
            let facts = ledger.facts();
            let place = facts.place_of(only(&calls));
            assert_eq!(place.base(), stamped(&a));
            assert_eq!(place.prompt(), Some(&prompt("p1")));
            assert_eq!(place.work(), wanted);
            assert_eq!(matches!(place.late(), LateOf::Prompt(_)), by_prompt);
        };
        let stamped_a = || Ledger::default().stamp("p1", "A");

        holds(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Stated)
                .place(on_prompt("p1"), into("C"), Basis::Estimate),
            placed(&c, Basis::Estimate),
            true,
        );
        holds(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Estimate)
                .place(on_prompt("p1"), into("C"), Basis::Stated),
            placed(&c, Basis::Stated),
            true,
        );
        holds(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Stated)
                .place(on_prompt("p1"), PlacementSays::Withdraw, Basis::Stated),
            stamped(&a),
            false,
        );
        holds(
            stamped_a().place(on_prompt("p1"), PlacementSays::NoWork, Basis::Test),
            CallWork::PlacedNone(Basis::Test),
            true,
        );
    }

    /// REQ-11, ADR-111: with estimates excluded, a placement of basis
    /// `estimate` decides nothing and the last placement of another basis
    /// holds, a withdraw among them; a `stated` placement under an estimate
    /// still acts. With estimates counted the reading is that of `work`.
    #[test]
    fn with_estimates_excluded_the_last_placement_not_an_estimate_holds() {
        let calls = call("r1", None, Some("p1"));
        let (a, b, c) = (work("A"), work("B"), work("C"));
        let reads = |ledger: Ledger, counted: CallWork<'_>, excluded: CallWork<'_>| {
            let facts = ledger.facts();
            let place = facts.place_of(only(&calls));
            assert_eq!(
                place.work_under(EvidencePolicy::WithEstimates),
                place.work()
            );
            assert_eq!(place.work_under(EvidencePolicy::WithEstimates), counted);
            assert_eq!(place.work_under(EvidencePolicy::RecordsOnly), excluded);
            assert_eq!(place.base(), stamped(&a));
        };
        let stamped_a = || Ledger::default().stamp("p1", "A");

        // Stated, then an estimate: the stated placement holds when excluded.
        reads(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Stated)
                .place(on_prompt("p1"), into("C"), Basis::Estimate),
            placed(&c, Basis::Estimate),
            placed(&b, Basis::Stated),
        );
        // An estimate, then stated: the stated one holds either way.
        reads(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Estimate)
                .place(on_prompt("p1"), into("C"), Basis::Stated),
            placed(&c, Basis::Stated),
            placed(&c, Basis::Stated),
        );
        // An estimate, then a stated withdraw: the stamp either way.
        reads(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Estimate)
                .place(on_prompt("p1"), PlacementSays::Withdraw, Basis::Stated),
            stamped(&a),
            stamped(&a),
        );
        // Only an estimate: the stamp when excluded.
        reads(
            stamped_a().place(on_prompt("p1"), into("B"), Basis::Estimate),
            placed(&b, Basis::Estimate),
            stamped(&a),
        );
        // The call's own estimate over its prompt's stated placement: when
        // excluded the call's chain has none that acts, so the prompt's holds.
        reads(
            stamped_a()
                .place(on_prompt("p1"), into("B"), Basis::Stated)
                .place(on_call("r1"), into("C"), Basis::Estimate),
            placed(&c, Basis::Estimate),
            placed(&b, Basis::Stated),
        );
    }

    /// ADR-110: a call's placement comes before its prompt's, and the prompt's
    /// before the stamp; a call whose placements are not one chain is outside
    /// by name, whatever its prompt's say. A prompt and a call read the same
    /// placement into the same place.
    #[test]
    fn a_calls_placement_comes_before_its_prompts_and_both_before_the_stamp() {
        let calls = calls_of(&[
            FactSpec::transcript("m-r1", "r1").prompt("p1"),
            FactSpec::transcript("m-r2", "r2").prompt("p1"),
        ]);
        let of = |request: &str| {
            calls
                .iter()
                .find(|call| call.request_id().as_str() == request)
                .expect("the call")
        };
        let stamped_x = || {
            Ledger::default()
                .stamp("p1", "X")
                .place(on_prompt("p1"), into("Y"), Basis::Estimate)
        };

        let facts = stamped_x()
            .place(on_call("r1"), into("Z"), Basis::Stated)
            .facts();
        let first = facts.place_of(of("r1"));
        assert_eq!(first.work(), placed(&work("Z"), Basis::Stated));
        assert!(matches!(first.late(), LateOf::Call(_)));
        assert_eq!(first.base(), stamped(&work("X")));
        let second = facts.place_of(of("r2"));
        assert_eq!(second.work(), placed(&work("Y"), Basis::Estimate));
        assert!(matches!(second.late(), LateOf::Prompt(_)));
        assert_eq!(second.base(), stamped(&work("X")));
        // The prompt's own place and the place of a call with no placement of
        // its own are one reading of the same placement.
        let prompt_place = facts.place_of_prompt(&PromptRef::new(session(), prompt("p1")));
        assert_eq!(prompt_place.work(), second.work());
        assert_eq!(
            prompt_place.base().work(),
            PromptWork::In {
                work: &work("X"),
                by: BaseBy::Stamp
            }
        );

        let broken = stamped_x()
            .place(on_call("r1"), into("Z"), Basis::Stated)
            .unread(on_call("r1"))
            .facts();
        let first = broken.place_of(of("r1"));
        assert_eq!(first.work(), CallWork::PlacementBroken(PathSubject::Call));
        let LateOf::Broken {
            chain,
            kind: PathSubject::Call,
        } = first.late()
        else {
            panic!("expected a broken chain, got {:?}", first.late());
        };
        assert_eq!(chain.breakage(), ChainBreakage::Unread);
        assert_eq!(first.base(), stamped(&work("X")));
        assert_eq!(
            broken.place_of(of("r2")).work(),
            placed(&work("Y"), Basis::Estimate)
        );

        // A call whose own chain ends in a withdraw reads its prompt's.
        let withdrawn = stamped_x()
            .place(on_call("r1"), into("Z"), Basis::Stated)
            .place(on_call("r1"), PlacementSays::Withdraw, Basis::Stated)
            .facts();
        assert_eq!(
            withdrawn.place_of(of("r1")).work(),
            placed(&work("Y"), Basis::Estimate)
        );

        // A prompt whose chain is broken puts every call it reaches outside.
        let prompt_broken = Ledger::default()
            .stamp("p1", "X")
            .unread(on_prompt("p1"))
            .facts();
        assert_eq!(
            prompt_broken.place_of(of("r2")).work(),
            CallWork::PlacementBroken(PathSubject::Prompt)
        );
        assert_eq!(
            prompt_broken
                .place_of_prompt(&PromptRef::new(session(), prompt("p1")))
                .work(),
            CallWork::PlacementBroken(PathSubject::Prompt)
        );
    }

    /// ADR-110: a call's placement holds wherever its path ended: on a call whose
    /// path stopped before a prompt, and on a call with no prompt id. The base
    /// keeps the reason.
    #[test]
    fn a_calls_placement_holds_where_its_path_reached_no_prompt() {
        let stopped = call("r1", Some("a"), Some("p1"));
        let facts = Ledger::default()
            .stamp("p1", "A")
            .place(on_call("r1"), into("B"), Basis::Estimate)
            .facts();
        let place = facts.place_of(only(&stopped));
        assert_eq!(place.work(), placed(&work("B"), Basis::Estimate));
        assert_eq!(
            place.base(),
            CallWork::RunStopped(RunStop::Start(StartStop::NotSeen))
        );
        assert_eq!(place.prompt(), None);

        let none = call("r2", None, None);
        let facts = Ledger::default()
            .place(on_call("r2"), PlacementSays::NoWork, Basis::Stated)
            .facts();
        let place = facts.place_of(only(&none));
        assert_eq!(place.work(), CallWork::PlacedNone(Basis::Stated));
        assert_eq!(
            place.base(),
            CallWork::NoPrompt(OutsidePrompt::TranscriptCarriedNone)
        );
    }

    /// ADR-110: a prompt's placement reaches, by ids alone, every call whose path
    /// reaches the prompt: the subagent's call answering its opening, through
    /// the tool call made in the prompt, the call answering a later
    /// instruction sent in it, and a tool call placed by the same path.
    #[test]
    fn a_prompts_placement_reaches_every_call_its_path_reaches() {
        let facts = starts_main("a", "T")
            .stamp("p1", "A")
            .main_use("T", start_tool(), carried("p1"))
            .main_use("T2", message_to("a"), carried("p1"))
            .agent_use("U", "a", Answers::Opening)
            .answers("a", "r1", Answers::Opening)
            .answers("a", "r2", Answers::MainRun(Some(prompt("p1"))))
            .place(on_prompt("p1"), into("B"), Basis::Stated)
            .facts();
        let calls = calls_of(&[
            FactSpec::transcript("m-r1", "r1")
                .prompt("p9")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: Parent::Main,
                }),
            FactSpec::transcript("m-r2", "r2")
                .prompt("p9")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: Parent::Main,
                }),
        ]);
        for call in calls.iter() {
            let place = facts.place_of(call);
            assert_eq!(place.prompt(), Some(&prompt("p1")));
            assert_eq!(place.base(), stamped(&work("A")));
            assert_eq!(place.work(), placed(&work("B"), Basis::Stated));
        }
        let tool_key = key("U");
        let run = SeenPlace::Agent(agent("a"));
        assert_eq!(
            facts.place_of_tool_call(&tool_key, &run).work(),
            placed(&work("B"), Basis::Stated)
        );
    }

    // ---- the marks of tokenprobe's tools (ADR-112) ----------------------------------

    /// The tie of a call of `work_start`.
    fn work_tool() -> TiedCall {
        TiedCall::WorkMark {
            tool: crate::domain::tie::MarkTool::Start,
            worktree: crate::domain::tie::CallWorktree::NotInWorktree,
        }
    }

    /// A transcript's tool use of `work_start`.
    fn used_work_tool() -> UsedTool {
        TiedCall::WorkMark {
            tool: crate::domain::tie::MarkTool::Start,
            worktree: crate::domain::tie::NoWorktree,
        }
    }

    fn starts(text: &str) -> WorkSays {
        WorkSays::Start {
            work: work(text),
            label: None,
        }
    }

    fn mark_key(number: u8) -> WorkMarkKey {
        WorkMarkKey::from_sha256(&[number; 32])
    }

    fn by_mark(number: u8) -> NamedBy {
        NamedBy::ToolMark(mark_key(number))
    }

    fn by_stamp(source: StampSource) -> NamedBy {
        NamedBy::Stamp(source)
    }

    fn p1() -> PromptRef {
        PromptRef::new(session(), prompt("p1"))
    }

    /// A mark of the main run's tool call `t<number>` made in prompt p1.
    fn main_mark(ledger: Ledger, number: u8, says: WorkSays) -> Ledger {
        let id = format!("t{number}");
        ledger
            .main_use(&id, used_work_tool(), carried("p1"))
            .tool_mark(number, &id, SeenPlace::Main, says)
    }

    /// The place of a call by the stamp or a tool mark, in `work`.
    fn by_tool(work: &WorkId) -> CallWork<'_> {
        CallWork::In {
            work,
            by: PlacedBy::ToolMark,
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum StampCase {
        Work,
        NoWork,
        Disagree,
        Undecided,
        Missing,
        NotSeen,
    }

    #[derive(Debug)]
    enum Expect {
        In(&'static str, BaseBy),
        Out(OutsideWork),
    }

    fn named(entries: &[(&str, &[NamedBy])]) -> Option<BTreeMap<WorkId, BTreeSet<NamedBy>>> {
        Some(
            entries
                .iter()
                .map(|(id, by)| (work(id), by.iter().copied().collect()))
                .collect(),
        )
    }

    fn with_stamp(ledger: Ledger, case: StampCase) -> Ledger {
        match case {
            StampCase::Work => ledger.stamp("p1", "W"),
            StampCase::NoWork => ledger.stamp_as("p1", Stamped::NoWork),
            StampCase::Disagree => ledger.stamp_as(
                "p1",
                Stamped::Disagree(
                    crate::domain::work::Disagreement::new(BTreeMap::from([
                        (work("W"), BTreeSet::from([StampSource::Variable])),
                        (work("V"), BTreeSet::from([StampSource::SessionScope])),
                    ]))
                    .expect("two pieces of work"),
                ),
            ),
            StampCase::Undecided => ledger.stamp_as(
                "p1",
                Stamped::Undecided(crate::domain::work::Undecided::MarksNotRead),
            ),
            StampCase::Missing => ledger.submitted("p1"),
            StampCase::NotSeen => ledger,
        }
    }

    /// The marks of a column of the table: each opens the work named, or stops.
    fn with_marks(ledger: Ledger, marks: &[Option<&str>]) -> Ledger {
        marks
            .iter()
            .zip(1u8..)
            .fold(ledger, |ledger, (says, number)| {
                let says = says.map_or(WorkSays::Stop, starts);
                main_mark(ledger, number, says)
            })
    }

    /// The base of a prompt is decided once, from its stamp and the tool marks
    /// that reach it: every cell of stamp × marks.
    #[test]
    fn the_base_of_a_prompt_is_decided_from_its_stamp_and_the_tool_marks_that_reach_it() {
        use OutsideWork::*;
        use StampCase as S;
        type Col = &'static [Option<&'static str>];
        type Named = Option<BTreeMap<WorkId, BTreeSet<NamedBy>>>;
        type Row = (StampCase, Vec<(Col, Expect, Named)>);
        const NONE: Col = &[];
        const W: Col = &[Some("W")];
        const U: Col = &[Some("U")];
        const WU: Col = &[Some("W"), Some("U")];
        const STOP: Col = &[None];
        let (none, w, u, wu, stop) = (NONE, W, U, WU, STOP);
        let var = by_stamp(StampSource::Variable);
        let ses = by_stamp(StampSource::SessionScope);
        let held = |reason: OutsideWork| -> Vec<(Col, Expect, Named)> {
            vec![
                (none, Expect::Out(reason), None),
                (w, Expect::Out(reason), named(&[("W", &[by_mark(1)])])),
                (u, Expect::Out(reason), named(&[("U", &[by_mark(1)])])),
                (
                    wu,
                    Expect::Out(reason),
                    named(&[("W", &[by_mark(1)]), ("U", &[by_mark(2)])]),
                ),
                (stop, Expect::Out(reason), None),
            ]
        };
        let table: Vec<Row> = vec![
            (
                S::Work,
                vec![
                    (none, Expect::In("W", BaseBy::Stamp), None),
                    (w, Expect::In("W", BaseBy::ToolMark), None),
                    (
                        u,
                        Expect::Out(MarksDisagree),
                        named(&[("W", &[var]), ("U", &[by_mark(1)])]),
                    ),
                    (
                        wu,
                        Expect::Out(MarksDisagree),
                        named(&[("W", &[var, by_mark(1)]), ("U", &[by_mark(2)])]),
                    ),
                    (stop, Expect::In("W", BaseBy::Stamp), None),
                ],
            ),
            (
                S::NoWork,
                vec![
                    (none, Expect::Out(StampedNone), None),
                    (w, Expect::In("W", BaseBy::ToolMark), None),
                    (u, Expect::In("U", BaseBy::ToolMark), None),
                    (
                        wu,
                        Expect::Out(MarksDisagree),
                        named(&[("W", &[by_mark(1)]), ("U", &[by_mark(2)])]),
                    ),
                    (stop, Expect::Out(StampedNone), None),
                ],
            ),
            (
                S::Disagree,
                vec![
                    (
                        none,
                        Expect::Out(SourcesDisagree),
                        named(&[("W", &[var]), ("V", &[ses])]),
                    ),
                    (
                        w,
                        Expect::Out(SourcesDisagree),
                        named(&[("W", &[var, by_mark(1)]), ("V", &[ses])]),
                    ),
                    (
                        u,
                        Expect::Out(SourcesDisagree),
                        named(&[("W", &[var]), ("V", &[ses]), ("U", &[by_mark(1)])]),
                    ),
                    (
                        wu,
                        Expect::Out(SourcesDisagree),
                        named(&[
                            ("W", &[var, by_mark(1)]),
                            ("V", &[ses]),
                            ("U", &[by_mark(2)]),
                        ]),
                    ),
                    (
                        stop,
                        Expect::Out(SourcesDisagree),
                        named(&[("W", &[var]), ("V", &[ses])]),
                    ),
                ],
            ),
            (S::Undecided, held(StampUndecided)),
            (S::Missing, held(StampMissing)),
            (S::NotSeen, held(SubmissionNotSeen)),
        ];
        for (stamp, row) in table {
            for (marks, expect, expected_named) in row {
                let facts = with_marks(with_stamp(Ledger::default(), stamp), marks).facts();
                let place = facts.place_of_prompt(&p1());
                let base = place.base();
                match (base.work(), &expect) {
                    (PromptWork::In { work: id, by }, Expect::In(want, want_by)) => {
                        assert_eq!(id.as_str(), *want, "stamp {stamp:?}, marks {marks:?}");
                        assert_eq!(by, *want_by, "stamp {stamp:?}, marks {marks:?}");
                    }
                    (PromptWork::Outside(reason), Expect::Out(want)) => {
                        assert_eq!(reason, *want, "stamp {stamp:?}, marks {marks:?}");
                    }
                    (got, _) => {
                        panic!("stamp {stamp:?}, marks {marks:?}: {got:?}, expected {expect:?}")
                    }
                }
                assert_eq!(
                    base.named().map(|named| named.named().clone()),
                    expected_named,
                    "stamp {stamp:?}, marks {marks:?}"
                );
                assert_eq!(base.marks().len(), marks.len());
                // NamedWork: never empty, no empty set; two or more for a
                // disagreement.
                if let Some(named) = base.named() {
                    assert!(!named.named().is_empty());
                    assert!(named.named().values().all(|set| !set.is_empty()));
                    if let PromptWork::Outside(reason) = base.work()
                        && reason.lists() == crate::domain::work::NamedList::Disagreement
                    {
                        assert!(named.named().len() >= 2);
                    }
                }
            }
        }
    }

    /// The prompt is the unit: every call whose path reaches it, those made
    /// before the mark and a subagent's, is in the work the mark named.
    #[test]
    fn a_tool_mark_puts_the_whole_prompt_in_its_work() {
        let ledger = starts_main("a", "T")
            .stamp_as("p1", Stamped::NoWork)
            .main_use("T", start_tool(), carried("p1"))
            .answers("a", "r4", Answers::Opening);
        let facts = main_mark(ledger, 1, starts("W")).facts();
        let calls = calls_of(&[
            FactSpec::transcript("m-r1", "r1").prompt("p1"),
            FactSpec::transcript("m-r2", "r2").prompt("p1"),
            FactSpec::transcript("m-r3", "r3").prompt("p1"),
            FactSpec::transcript("m-r4", "r4")
                .prompt("p9")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: Parent::Main,
                }),
        ]);
        assert_eq!(calls.iter().count(), 4);
        for call in calls.iter() {
            let place = facts.place_of(call);
            assert_eq!(place.work(), by_tool(&work("W")));
            assert_eq!(
                place
                    .marks()
                    .iter()
                    .map(|mark| *mark.key())
                    .collect::<Vec<_>>(),
                vec![mark_key(1)]
            );
        }
    }

    /// A mark made inside a subagent reaches the main prompt its run's
    /// instruction came from, once the subagent's transcript is read; before,
    /// it is counted as unplaced, with the reason its path stopped.
    #[test]
    fn a_subagents_tool_mark_reaches_the_main_prompt_through_its_path() {
        let without_use = starts_main("a", "T")
            .stamp_as("p1", Stamped::NoWork)
            .main_use("T", start_tool(), carried("p1"))
            .tool_mark(1, "t", SeenPlace::Agent(agent("a")), starts("W"));
        let with_use = starts_main("a", "T")
            .stamp_as("p1", Stamped::NoWork)
            .main_use("T", start_tool(), carried("p1"))
            .agent_use("t", "a", Answers::Opening)
            .tool_mark(1, "t", SeenPlace::Agent(agent("a")), starts("W"));
        let calls = call("r1", None, Some("p1"));

        let facts = without_use.facts();
        assert_eq!(
            facts.place_of(only(&calls)).work(),
            CallWork::Outside(OutsideWork::StampedNone)
        );
        let unplaced: Vec<(WorkMarkKey, RunStop)> = facts
            .unplaced_marks()
            .map(|unplaced| (*unplaced.mark().key(), unplaced.why()))
            .collect();
        assert_eq!(
            unplaced,
            vec![(mark_key(1), RunStop::ToolCall(ToolCallStop::NotSeen))]
        );

        let facts = with_use.facts();
        assert_eq!(facts.place_of(only(&calls)).work(), by_tool(&work("W")));
        assert_eq!(facts.unplaced_marks().count(), 0);
    }

    /// A dispute of the tie or a run that disagrees stops the path of a
    /// mark's tool call, as it stops any tool call's.
    #[test]
    fn a_tool_marks_path_stops_where_a_tool_calls_path_stops() {
        let tie = |run| ToolCallTie::new(key("t1"), run, work_tool(), carried("p1"));
        let mut disputed = Ledger::default().stamp_as("p1", Stamped::NoWork);
        disputed.ties.push(tie(SeenPlace::Main));
        disputed.tie_disputes.push(tie(SeenPlace::Main));
        let disputed = disputed
            .tool_mark(1, "t1", SeenPlace::Main, starts("W"))
            .facts();
        assert_eq!(
            disputed
                .unplaced_marks()
                .map(|u| u.why())
                .collect::<Vec<_>>(),
            vec![RunStop::ToolCall(ToolCallStop::TieDisputed)]
        );

        let other_run = Ledger::default()
            .stamp_as("p1", Stamped::NoWork)
            .tie(
                "t1",
                SeenPlace::Agent(agent("b")),
                work_tool(),
                carried("p1"),
            )
            .tool_mark(1, "t1", SeenPlace::Main, starts("W"))
            .facts();
        assert_eq!(
            other_run
                .unplaced_marks()
                .map(|u| u.why())
                .collect::<Vec<_>>(),
            vec![RunStop::ToolCall(ToolCallStop::RunDisagrees)]
        );
        assert_eq!(
            other_run.place_of_prompt(&p1()).base().work(),
            PromptWork::Outside(OutsideWork::StampedNone)
        );
    }

    /// A stop names no work: after a start of W in the same prompt, the prompt
    /// is in W by the tool's mark.
    #[test]
    fn a_tool_stop_names_no_work() {
        let ledger = Ledger::default().stamp_as("p1", Stamped::NoWork);
        let ledger = main_mark(main_mark(ledger, 1, starts("W")), 2, WorkSays::Stop);
        let facts = ledger.facts();
        assert_eq!(
            facts.place_of_prompt(&p1()).base().work(),
            PromptWork::In {
                work: &work("W"),
                by: BaseBy::ToolMark
            }
        );
    }

    /// Two subagents of one prompt that mark different work put the whole
    /// prompt outside: the main run's calls and both subagents'.
    #[test]
    fn subagents_that_mark_different_work_put_the_whole_prompt_outside() {
        let facts = Ledger::default()
            .start("a", "Ta", Parent::Main)
            .start("b", "Tb", Parent::Main)
            .stamp_as("p1", Stamped::NoWork)
            .main_use("Ta", start_tool(), carried("p1"))
            .main_use("Tb", start_tool(), carried("p1"))
            .agent_use("ta", "a", Answers::Opening)
            .agent_use("tb", "b", Answers::Opening)
            .answers("a", "r2", Answers::Opening)
            .answers("b", "r3", Answers::Opening)
            .tool_mark(1, "ta", SeenPlace::Agent(agent("a")), starts("W"))
            .tool_mark(2, "tb", SeenPlace::Agent(agent("b")), starts("V"))
            .facts();
        let calls = calls_of(&[
            FactSpec::transcript("m-r1", "r1").prompt("p1"),
            FactSpec::transcript("m-r2", "r2")
                .prompt("p9")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: Parent::Main,
                }),
            FactSpec::transcript("m-r3", "r3")
                .prompt("p9")
                .run(RunRef::Agent {
                    id: agent("b"),
                    parent: Parent::Main,
                }),
        ]);
        for call in calls.iter() {
            assert_eq!(
                facts.place_of(call).work(),
                CallWork::Outside(OutsideWork::MarksDisagree)
            );
        }
    }

    /// A placement holds over the base a tool's mark made, and a withdraw
    /// returns to it.
    #[test]
    fn a_placement_holds_over_the_base_of_a_tool_mark() {
        let ledger = main_mark(
            Ledger::default().stamp_as("p1", Stamped::NoWork),
            1,
            starts("W"),
        );
        let calls = call("r1", None, Some("p1"));
        let placed_v = ledger
            .place(on_prompt("p1"), into("V"), Basis::Stated)
            .facts();
        let place = placed_v.place_of(only(&calls));
        assert_eq!(place.base(), by_tool(&work("W")));
        assert_eq!(place.work(), placed(&work("V"), Basis::Stated));

        let ledger = main_mark(
            Ledger::default().stamp_as("p1", Stamped::NoWork),
            1,
            starts("W"),
        )
        .place(on_prompt("p1"), into("V"), Basis::Stated)
        .place(on_prompt("p1"), PlacementSays::Withdraw, Basis::Stated);
        let withdrawn = ledger.facts();
        assert_eq!(withdrawn.place_of(only(&calls)).work(), by_tool(&work("W")));
    }

    /// A tool call made in a prompt a tool's mark placed is placed there too:
    /// the commit it makes follows it (ADR-111).
    #[test]
    fn a_tool_call_of_a_prompt_a_tool_mark_placed_is_in_its_work() {
        let ledger = main_mark(
            Ledger::default().stamp_as("p1", Stamped::NoWork),
            1,
            starts("W"),
        )
        .main_use("B", TiedCall::Bash, carried("p1"));
        let facts = ledger.facts();
        let bash = key("B");
        assert_eq!(
            facts.place_of_tool_call(&bash, &SeenPlace::Main).work(),
            by_tool(&work("W"))
        );
    }

    /// The path reads no stamp, no mark and no placement: with the same
    /// records, every call and every tool mark reaches the same prompt.
    #[test]
    fn the_path_reads_no_stamp_mark_or_placement() {
        let records = || {
            starts_main("a", "T")
                .main_use("T", start_tool(), carried("p1"))
                .agent_use("t", "a", Answers::Opening)
                .answers("a", "r2", Answers::Opening)
        };
        let bare = records()
            .tool_mark(1, "t", SeenPlace::Agent(agent("a")), WorkSays::Stop)
            .facts();
        let full = records()
            .stamp("p1", "A")
            .tool_mark(1, "t", SeenPlace::Agent(agent("a")), starts("W"))
            .place(on_prompt("p1"), into("B"), Basis::Stated)
            .facts();
        let calls = calls_of(&[
            FactSpec::transcript("m-r1", "r1").prompt("p1"),
            FactSpec::transcript("m-r2", "r2")
                .prompt("p9")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: Parent::Main,
                }),
        ]);
        for call in calls.iter() {
            let (one, other) = (bare.place_of(call), full.place_of(call));
            assert_eq!(one.prompt(), other.prompt());
            assert_eq!(one.steps(), other.steps());
            assert_eq!(
                one.marks().iter().map(|m| *m.key()).collect::<Vec<_>>(),
                other.marks().iter().map(|m| *m.key()).collect::<Vec<_>>()
            );
        }
        assert_eq!(bare.unplaced_marks().count(), 0);
        assert_eq!(full.unplaced_marks().count(), 0);
    }

    /// Only the marks a tool made are read; a command's are left out.
    #[test]
    fn tool_marks_leave_out_a_commands_marks() {
        let command = KeptWorkMark::new(
            mark_key(9),
            crate::domain::work::WorkMark::new(
                crate::domain::work::WorkScope::Session(session()),
                None,
                starts("W"),
                Timestamp::from_unix_nanos(1),
                MadeBy::Command { made_in: None },
            ),
        );
        assert_eq!(ToolMarks::of([command]).iter().count(), 0);
    }
}
