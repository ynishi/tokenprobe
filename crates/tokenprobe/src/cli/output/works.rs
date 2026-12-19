//! The lines of `work export`: the document `tokenprobe.works`, each piece of
//! work and each linked commit as data, for another tool to read and judge by
//! the id of the work (REQ-40, REQ-11, REQ-13; ADR-111).
//!
//! ```text
//! WorksHeader  (the version, the form, the rule that located the ledger,
//!               the definition and its unit, or null, the conventions)  first line
//! WorkLine     one a piece of work: its label, whether it is open, its marks,
//!              its statements, the commits placed in it by tie and by what
//!              decided (makers, or a placement of each basis), its part
//! CommitLine   one a commit a counted link places, or one its own work
//!              placement places with no link (ADR-114): its link or null,
//!              its place (CommitPlaceOutput, as outcomes writes
//!              commits[].work: by, over, beside, late), its makers, whether
//!              it counts and its state
//! WorksEnd     how many works and commits, the commits by place, the commits
//!              a definition that excludes estimates passed over (ADR-117),
//!              the files that could not be read: of the calls, of a place,
//!              of a piece of work                                    last line
//! ```
//!
//! It writes what the core holds and decides nothing: the place of a linked
//! commit is
//! [`PlaceFacts::place_of_linked_commit`](tokenprobe::domain::place::PlaceFacts::place_of_linked_commit)'s,
//! which commits are placed with no link
//! [`PlacedOnly::of`](tokenprobe::domain::work_outcome::PlacedOnly::of)'s,
//! its makers [`Makers::of`]'s, the part of a piece of work
//! [`WorkOutcomes::part_of`](tokenprobe::domain::work_outcome::WorkOutcomes::part_of)'s,
//! the marks of a piece of work [`WorkMarks::marks_of`]'s, every word
//! [`wire_names`]'. A statement is written beside the part, never read into
//! it. Nothing a line of a call gives (the times, the cost, the count of
//! calls) is written again here: the lines of `export` and of
//! `outcomes --sorted` carry the id of the work of each call.

use std::collections::BTreeMap;

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::domain::commit::CommitHash;
use tokenprobe::domain::link::evidence::Strength;
use tokenprobe::domain::link::links::Makers;
use tokenprobe::domain::outcome::{OutcomeAccount, OutcomeState};
use tokenprobe::domain::place::{CommitWork, LinkedDecided, LinkedPlace, OwnPlace};
use tokenprobe::domain::placement::Basis;
use tokenprobe::domain::uncounted::DamagedFile;
use tokenprobe::domain::work::{
    KeptWorkMark, StatementsOf, Tie, WorkId, WorkLabel, WorkMarks, WorkScope, WorkStatements,
};
use tokenprobe::domain::work_outcome::{EstimatesPassedOver, WorkPart};
use tokenprobe::infra::wire_names;

use super::links::PlaceName;
use super::outcomes::{CommitPlaceOutput, CommitsOutside, DefinitionOutput, PassedCommitsOutput};
use super::work::{LastStatement, ScopeOutput};
use super::{
    DamagedFilesOutput, END_KIND, EstimatesName, HEADER_KIND, LedgerRule, Moment, Source,
    TimeConvention,
};

/// The version of the document `tokenprobe.works`.
const WORKS_VERSION: u8 = 1;

/// The name of the form of the lines, which the header carries.
const WORKS_FORMAT: &str = "tokenprobe.works";

/// The `kind` of the line of a piece of work.
const WORK_KIND: &str = "work";

/// The `kind` of the line of a linked commit.
const COMMIT_KIND: &str = "commit";

/// What a line writes for a part or a state when no definition was given.
const NOT_JUDGED: &str = "not_judged";

/// What the header says the id of a piece of work is.
const WORK_CONVENTION: &str = "work: the id of a piece of work, the same value as the work of a line of export and of outcomes --sorted, of report --by work and of work status; a piece of work is on one line, whether or not a call or a commit is placed in it";

/// What the header says the two ties are.
const TIE_CONVENTION: &str = "tie: record when every tool call that made a commit is placed by a record (the stamp of its prompt, or a work placement of basis stated or test), estimate when any is placed by a work placement of basis estimate; when the commit's own work placement decides its place, estimate when that placement's basis is estimate and record otherwise; link: the strength of the commit's link to its run, record or estimate, null for a commit with no link; the two are never added into one";

/// What the header says the part of a piece of work and the state of a commit
/// are.
const OUTCOME_CONVENTION: &str = "outcome.part of a piece of work: the state of the counted commits placed in it (yield, loss, pending, unknown), mixed when they are in two or more states, no_link when none is placed and a commit sighting of a tool call placed in it is kept, not_observed when none is placed and no such sighting is kept, and not_judged without a definition; a commit is placed by the tool calls that made it (an entry added in the call's span), and is outside with linked_by_correction, maker_not_in_span, makers_disagree or the reason of the one place its makers reached; where its makers put it outside, and for a commit with no link, the last work placement of the commit itself decides (by placement, over the makers' reason): a piece of work, none (placed_none with its basis), or placement_broken (subject commit); where its makers put it in a piece of work it stays there, and beside says whether its own placement agrees, differs or is broken; stated is what was said of the work (done or dropped), never read into its part";

/// The definition the parts were judged under, as the header names it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorksDefinition {
    #[serde(flatten)]
    named: DefinitionOutput,
    unit: &'static str,
    estimates: EstimatesName,
}

impl WorksDefinition {
    /// The definition `account` was judged under.
    pub(crate) fn of(account: &OutcomeAccount) -> Self {
        Self {
            named: DefinitionOutput::of(account.definition()),
            unit: wire_names::unit(account.unit()),
            estimates: EstimatesName(account.estimates()),
        }
    }
}

/// What the members of the lines mean.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorksConventions {
    #[serde(flatten)]
    times: TimeConvention,
    work: &'static str,
    tie: &'static str,
    outcome: &'static str,
}

/// The first line.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorksHeader {
    v: u8,
    kind: &'static str,
    format: &'static str,
    ledger: LedgerRule,
    /// The definition the parts were judged under; `null` without one.
    definition: Option<WorksDefinition>,
    conventions: WorksConventions,
}

impl WorksHeader {
    /// The header of a document of the ledger `from` located, judged under
    /// `definition` when one is given.
    pub(crate) fn new(from: Source, definition: Option<WorksDefinition>) -> Self {
        Self {
            v: WORKS_VERSION,
            kind: HEADER_KIND,
            format: WORKS_FORMAT,
            ledger: LedgerRule { from },
            definition,
            conventions: WorksConventions {
                times: TimeConvention::new(),
                work: WORK_CONVENTION,
                tie: TIE_CONVENTION,
                outcome: OUTCOME_CONVENTION,
            },
        }
    }
}

/// One mark that names a piece of work.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct MarkOutput {
    scope: ScopeOutput,
    says: &'static str,
    made_at: Moment,
}

/// One statement of a piece of work.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct StatementOutput {
    says: &'static str,
    made_at: Moment,
}

/// The commits placed in a piece of work, by the tie of their place.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct TieCounts {
    record: u64,
    estimate: u64,
}

impl TieCounts {
    /// Counts one more commit placed by `tie`.
    pub(crate) fn add(&mut self, tie: Tie) {
        match tie {
            Tie::Record => self.record = self.record.saturating_add(1),
            Tie::Estimate => self.estimate = self.estimate.saturating_add(1),
        }
    }
}

/// The part of a piece of work, or `not_judged` without a definition.
#[derive(Debug, PartialEq, Eq)]
struct PartOutput(Option<WorkPart>);

impl Serialize for PartOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(
            "part",
            match self.0 {
                Some(part) => wire_names::work_outcome(part),
                None => NOT_JUDGED,
            },
        )?;
        map.end()
    }
}

/// What a line of a piece of work is made of.
pub(crate) struct WorkFacts<'a> {
    /// The piece of work.
    pub(crate) work: &'a WorkId,
    /// The word its start or its declaration gave it.
    pub(crate) label: Option<&'a WorkLabel>,
    /// Whether a scope has it open now.
    pub(crate) open: bool,
    /// The marks of every scope, as [`WorkMarks::marks_of`] gives them.
    pub(crate) marks: &'a WorkMarks,
    /// The statements of the ledger.
    pub(crate) statements: &'a WorkStatements,
    /// The commits placed in it, by tie.
    pub(crate) commits: TieCounts,
    /// The commits placed in it, by what decided their place (ADR-114).
    pub(crate) commits_by: DecidedCounts,
    /// Its part, when a definition was given.
    pub(crate) part: Option<WorkPart>,
}

/// The line of one piece of work.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkLine {
    kind: &'static str,
    work: String,
    label: Option<String>,
    open: bool,
    marks: Vec<MarkOutput>,
    /// The last statement: `null`, `"broken"` or what it says.
    stated: LastStatement,
    /// Every statement of its chain, in order; none when they are not one
    /// chain.
    statements: Vec<StatementOutput>,
    commits: TieCounts,
    /// The same commits by what decided their place: `makers`, and
    /// `placement` by basis (ADR-114).
    commits_by: DecidedCounts,
    outcome: PartOutput,
}

impl WorkLine {
    pub(crate) fn of(facts: WorkFacts<'_>) -> Self {
        let marks = facts
            .marks
            .marks_of(facts.work)
            .into_iter()
            .map(|(scope, kept): (&WorkScope, &KeptWorkMark)| MarkOutput {
                scope: ScopeOutput::of(scope),
                says: wire_names::work_says(kept.mark().says()),
                made_at: Moment::of(kept.mark().made_at()),
            })
            .collect();
        let statements = match facts.statements.of(facts.work) {
            StatementsOf::Chain(kept) => kept
                .iter()
                .map(|one| StatementOutput {
                    says: wire_names::work_stated(one.statement().says()),
                    made_at: Moment::of(one.statement().made_at()),
                })
                .collect(),
            StatementsOf::Broken(_) => Vec::new(),
        };
        Self {
            kind: WORK_KIND,
            work: facts.work.as_str().to_owned(),
            label: facts.label.map(|word| word.as_str().to_owned()),
            open: facts.open,
            marks,
            stated: LastStatement::of(facts.work, facts.statements),
            statements,
            commits: facts.commits,
            commits_by: facts.commits_by,
            outcome: PartOutput(facts.part),
        }
    }
}

/// A tool call that made a commit (ADR-111): its session, its id, the run of
/// the commit's link as a hook names it, and the evidence of its claim.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct MadeByOutput {
    session: String,
    tool_call: String,
    run: PlaceName,
    evidence: &'static str,
}

/// What placed a commit (ADR-111, ADR-114): a counted link with its makers,
/// or its own work placement with no counted link.
pub(crate) enum CommitOf<'c, 'a> {
    /// A commit a counted link places.
    Linked {
        /// The strength of its link.
        link: Strength,
        /// The tool calls that made it.
        makers: &'c Makers<'a>,
        /// Its place: its makers', or its own placement's where they give no
        /// piece of work.
        place: &'c LinkedPlace<'a>,
    },
    /// A commit no counted link places, placed by its own chain.
    Placed {
        /// Its place.
        place: &'c OwnPlace<'a>,
    },
}

/// What a line of a commit is made of.
pub(crate) struct CommitFacts<'c, 'a> {
    /// The commit.
    pub(crate) commit: &'c CommitHash,
    /// What placed it.
    pub(crate) of: CommitOf<'c, 'a>,
    /// Whether it counts and its state, when a definition was given.
    pub(crate) judged: Option<(bool, OutcomeState)>,
}

impl CommitFacts<'_, '_> {
    /// Where it stands, as the core worked it out.
    pub(crate) fn work(&self) -> CommitWork<'_> {
        match &self.of {
            CommitOf::Linked { place, .. } => place.work(),
            CommitOf::Placed { place } => place.work(),
        }
    }

    /// What decided its place: its makers, or a work placement of its own
    /// with its basis. None only when its own chain decided and is broken: it
    /// is then in no piece of work, and no placement of it holds.
    pub(crate) fn decided_by(&self) -> Option<DecidedBy> {
        let own = match &self.of {
            CommitOf::Linked { place, .. } => match place.decided() {
                LinkedDecided::Placement { own, .. } => own,
                LinkedDecided::Makers { .. } | LinkedDecided::MakersOutside(_) => {
                    return Some(DecidedBy::Makers);
                }
            },
            CommitOf::Placed { place } => *place,
        };
        match own {
            OwnPlace::In { late, .. } | OwnPlace::None(late) => {
                Some(DecidedBy::Placement(late.placement().basis()))
            }
            OwnPlace::Broken(_) => None,
        }
    }
}

/// What decided the place of a commit (ADR-114): the tool calls that made it,
/// or a work placement of the commit itself, of this basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecidedBy {
    /// Its makers.
    Makers,
    /// Its own work placement, of this basis.
    Placement(Basis),
}

/// The line of one commit: one a counted link places, and one placed by its
/// own work placement with no counted link (ADR-114).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CommitLine {
    kind: &'static str,
    commit: String,
    /// The strength of its link; `null` for a commit with no counted link.
    link: Option<&'static str>,
    work: CommitPlaceOutput,
    /// The tool calls that made it; empty for a commit with no counted link.
    made_by: Vec<MadeByOutput>,
    counted: Option<bool>,
    state: &'static str,
}

impl CommitLine {
    pub(crate) fn of(facts: &CommitFacts<'_, '_>) -> Self {
        let (link, makers, work) = match &facts.of {
            CommitOf::Linked {
                link,
                makers,
                place,
            } => (
                Some(wire_names::strength(*link)),
                Some(*makers),
                CommitPlaceOutput::of_linked(place),
            ),
            CommitOf::Placed { place } => (None, None, CommitPlaceOutput::of_placed(place)),
        };
        let made_by = match makers {
            None => Vec::new(),
            Some(Makers::Calls { run, makers }) => {
                // The run of the link, as a hook names it.
                let seen = run.seen();
                makers
                    .as_slice()
                    .iter()
                    .map(|maker| MadeByOutput {
                        session: maker.key().session().as_str().to_owned(),
                        tool_call: maker.key().call().as_str().to_owned(),
                        run: PlaceName::Seen(seen.place().clone()),
                        evidence: wire_names::evidence(maker.claim().evidence()),
                    })
                    .collect()
            }
            Some(Makers::NotInSpan | Makers::Correction) => Vec::new(),
        };
        Self {
            kind: COMMIT_KIND,
            commit: facts.commit.as_str().to_owned(),
            link,
            work,
            made_by,
            counted: facts.judged.map(|(counted, _)| counted),
            state: match facts.judged {
                Some((_, state)) => wire_names::outcome_state(state),
                None => NOT_JUDGED,
            },
        }
    }
}

/// The commits by their place: in a piece of work by tie, and in none as
/// [`CommitsOutside`] counts them (`outside` by the makers' reason, `placed`
/// by what a commit's own placement says), as the commit lines write them.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct CommitsByPlace {
    groups: TieCounts,
    #[serde(flatten)]
    outside: CommitsOutside,
}

impl CommitsByPlace {
    /// Counts one more commit at `work`.
    pub(crate) fn add(&mut self, work: CommitWork<'_>) {
        match work {
            CommitWork::In { tie, .. } => self.groups.add(tie),
            CommitWork::Outside(reason) => self.outside.add(reason),
        }
    }
}

/// The commits placed in a piece of work, by what decided their place
/// (ADR-114): their makers, or a work placement of each basis, every basis
/// present, 0 included.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DecidedCounts {
    makers: u64,
    placement: Vec<(Basis, u64)>,
}

impl Default for DecidedCounts {
    fn default() -> Self {
        Self {
            makers: 0,
            placement: Basis::ALL.into_iter().map(|basis| (basis, 0)).collect(),
        }
    }
}

impl DecidedCounts {
    /// Counts one more commit, placed by what `by` names.
    pub(crate) fn add(&mut self, by: DecidedBy) {
        let number = match by {
            DecidedBy::Makers => &mut self.makers,
            DecidedBy::Placement(basis) => {
                match self.placement.iter_mut().find(|(each, _)| *each == basis) {
                    Some((_, number)) => number,
                    None => return,
                }
            }
        };
        *number = number.saturating_add(1);
    }
}

impl Serialize for DecidedCounts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(wire_names::DECIDED_BY_MAKERS, &self.makers)?;
        let placement: BTreeMap<&str, u64> = self
            .placement
            .iter()
            .map(|(basis, number)| (wire_names::placement_basis(*basis), *number))
            .collect();
        map.serialize_entry(wire_names::DECIDED_BY_PLACEMENT, &placement)?;
        map.end()
    }
}

/// The commits a definition that excludes estimates passed over (ADR-117):
/// the calls are not written here, since a line of a call gives them.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorksPassedOver {
    commits: PassedCommitsOutput,
}

/// The last line: how many lines of each kind were written, the commits by
/// place, what a definition that excludes estimates passed over, and the
/// files that could not be read. A reader that did not get it was given a
/// cut document.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorksEnd {
    kind: &'static str,
    works: u64,
    commits: u64,
    commits_by_place: CommitsByPlace,
    /// The commits the definition's switch passed over; `null` without a
    /// definition or under one that counts estimates.
    estimates_passed_over: Option<WorksPassedOver>,
    /// The files of the calls, the sightings and the corrections that could
    /// not be read.
    damaged_files: DamagedFilesOutput,
    /// The files a place is decided from that could not be read, as
    /// `place_damaged_files` of an export names them (ADR-108, ADR-110).
    place_damaged_files: DamagedFilesOutput,
    /// The files a piece of work is read from that could not be read, as
    /// `work.damaged_files` of `report --by work` names them: those of
    /// `place_damaged_files` first (the work mark files that could not be read
    /// among them, ADR-112), then the mark files left out of their chain, the
    /// declaration files
    /// and, read here too, the statement files. A declaration or a statement
    /// decides no place, so its files are here and not in
    /// `place_damaged_files` (ADR-110).
    work_damaged_files: DamagedFilesOutput,
}

impl WorksEnd {
    pub(crate) fn new<'d>(
        works: u64,
        commits: u64,
        commits_by_place: CommitsByPlace,
        passed_over: Option<&EstimatesPassedOver>,
        damaged: impl IntoIterator<Item = &'d DamagedFile>,
        place_damaged: impl IntoIterator<Item = &'d DamagedFile>,
        work_damaged: impl IntoIterator<Item = &'d DamagedFile>,
    ) -> Self {
        Self {
            kind: END_KIND,
            works,
            commits,
            commits_by_place,
            estimates_passed_over: passed_over.map(|over| WorksPassedOver {
                commits: PassedCommitsOutput::of(over),
            }),
            damaged_files: DamagedFilesOutput::of_files(damaged),
            place_damaged_files: DamagedFilesOutput::of_files(place_damaged),
            work_damaged_files: DamagedFilesOutput::of_files(work_damaged),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use tokenprobe::domain::place::{CallOutside, CommitOutside, CommitReason};
    use tokenprobe::domain::placement::PathSubject;

    use super::*;

    #[test]
    fn the_header_names_the_form_and_writes_no_path() {
        let value = serde_json::to_value(WorksHeader::new(Source::Argument, None)).expect("json");
        assert_eq!(value["v"], 1);
        assert_eq!(value["kind"], "header");
        assert_eq!(value["format"], "tokenprobe.works");
        assert_eq!(value["ledger"], json!({ "from": "argument" }));
        assert_eq!(value["definition"], Value::Null);
        for member in ["time", "work", "tie", "outcome"] {
            assert!(value["conventions"][member].is_string(), "{member}");
        }
        assert!(!value.to_string().contains("path"));
    }

    #[test]
    fn a_part_without_a_definition_is_not_judged_and_with_one_is_its_word() {
        assert_eq!(
            serde_json::to_value(PartOutput(None)).expect("json"),
            json!({ "part": "not_judged" })
        );
        assert_eq!(
            serde_json::to_value(PartOutput(Some(WorkPart::Mixed))).expect("json"),
            json!({ "part": "mixed" })
        );
        assert_eq!(
            serde_json::to_value(PartOutput(Some(WorkPart::NotObserved))).expect("json"),
            json!({ "part": "not_observed" })
        );
    }

    #[test]
    fn the_commits_by_place_are_counted_by_tie_and_by_reason() {
        let mut by_place = CommitsByPlace::default();
        let work = WorkId::try_from("issue-12").expect("valid");
        by_place.add(CommitWork::In {
            work: &work,
            tie: Tie::Record,
        });
        by_place.add(CommitWork::In {
            work: &work,
            tie: Tie::Estimate,
        });
        let makers = || CommitReason::Makers(CommitOutside::MakerNotInSpan);
        by_place.add(CommitWork::Outside(makers()));
        by_place.add(CommitWork::Outside(makers()));
        // The makers' own `placed_none` and `placement_broken` are reasons of
        // the makers (ADR-111), counted under `outside` by their word.
        by_place.add(CommitWork::Outside(CommitReason::Makers(
            CommitOutside::Maker(CallOutside::PlacedNone(Basis::Estimate)),
        )));
        by_place.add(CommitWork::Outside(CommitReason::Makers(
            CommitOutside::Maker(CallOutside::PlacementBroken(PathSubject::Prompt)),
        )));
        // A commit's own placement is counted apart, under `placed`: never
        // in one count with a reason of its makers (ADR-114), and its
        // `placed_none` by basis (ADR-110).
        by_place.add(CommitWork::Outside(CommitReason::PlacedNone(Basis::Stated)));
        by_place.add(CommitWork::Outside(CommitReason::PlacedNone(Basis::Stated)));
        by_place.add(CommitWork::Outside(CommitReason::PlacedNone(Basis::Test)));
        by_place.add(CommitWork::Outside(CommitReason::PlacementBroken));
        assert_eq!(
            serde_json::to_value(&by_place).expect("json"),
            json!({
                "groups": { "record": 1, "estimate": 1 },
                "outside": {
                    "maker_not_in_span": 2,
                    "placed_none": 1,
                    "placement_broken": 1
                },
                "placed": {
                    "placed_none": { "estimate": 0, "stated": 2, "test": 1 },
                    "placement_broken": 1
                }
            })
        );
    }

    #[test]
    fn no_commit_outside_writes_every_member_at_zero() {
        assert_eq!(
            serde_json::to_value(CommitsByPlace::default()).expect("json"),
            json!({
                "groups": { "record": 0, "estimate": 0 },
                "outside": {},
                "placed": {
                    "placed_none": { "estimate": 0, "stated": 0, "test": 0 },
                    "placement_broken": 0
                }
            })
        );
    }

    #[test]
    fn the_commits_of_a_work_are_counted_by_what_decided_every_basis_written() {
        let mut by = DecidedCounts::default();
        assert_eq!(
            serde_json::to_value(&by).expect("json"),
            json!({
                "makers": 0,
                "placement": { "estimate": 0, "stated": 0, "test": 0 }
            })
        );
        by.add(DecidedBy::Makers);
        by.add(DecidedBy::Makers);
        by.add(DecidedBy::Placement(Basis::Estimate));
        by.add(DecidedBy::Placement(Basis::Stated));
        assert_eq!(
            serde_json::to_value(&by).expect("json"),
            json!({
                "makers": 2,
                "placement": { "estimate": 1, "stated": 1, "test": 0 }
            })
        );
    }
}
