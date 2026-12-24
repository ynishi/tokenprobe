//! The lines of `work export`: the document `tokenprobe.works`, each piece of
//! work and each linked commit as data, for another tool to read by the id of
//! the work (REQ-40, REQ-11, REQ-13; ADR-143, ADR-145).
//!
//! ```text
//! WorksHeader  (the version, the form, the rule that located the ledger,
//!               the conventions)                                      first line
//! WorkLine     one a piece of work: its label, whether it is open, its marks
//! CommitLine   one a linked commit, or one its own work placement places with
//!              no link (ADR-114): its link or null, its place
//!              (CommitPlaceOutput: by, over, beside, late), its makers
//! WorksEnd     how many lines of works and of commits, and the files that
//!              could not be read: of the calls, of a place, of a piece of
//!              work                                                   last line
//! ```
//!
//! It writes what the core holds and decides nothing: the place of a commit is
//! [`PlacedCommit`]'s, its makers [`Makers::of`]'s, the marks of a piece of work
//! [`WorkMarks::marks_of`]'s, every word [`wire_names`]'. It says nothing of
//! what came of a piece of work or of a commit, and adds nothing up: the end
//! line counts lines. Nothing a line of a call gives (the times, the cost) is
//! written again here: the lines of `export` and of `classes --sorted` carry the
//! id of the work of each call.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::domain::commit_places::PlacedCommit;
use tokenprobe::domain::link::links::Makers;
use tokenprobe::domain::place::{
    Beside, CallOutside, CommitOutside, CommitReason, CommitWork, LinkedDecided, LinkedPlace,
    OwnPlace,
};
use tokenprobe::domain::placement::{Late, SubjectKind};
use tokenprobe::domain::uncounted::DamagedFile;
use tokenprobe::domain::work::{Tie, WorkId, WorkLabel, WorkMarks};
use tokenprobe::infra::wire_names;

use super::links::PlaceName;
use super::work::ScopeOutput;
use super::{
    DamagedFilesOutput, END_KIND, HEADER_KIND, LedgerRule, Moment, Source, TimeConvention,
};

/// The version of the document `tokenprobe.works`.
const WORKS_VERSION: u8 = 1;

/// The name of the form of the lines, which the header carries.
const WORKS_FORMAT: &str = "tokenprobe.works";

/// The `kind` of the line of a piece of work.
const WORK_KIND: &str = "work";

/// The `kind` of the line of a commit.
const COMMIT_KIND: &str = "commit";

/// The part of the place of a commit in a piece of work.
const GROUPS: &str = "groups";

/// The part of the place of a commit in no piece of work.
const OUTSIDE: &str = "outside";

/// What the header says the id of a piece of work is.
const WORK_CONVENTION: &str = "work: the id of a piece of work, the same value as the work of a line of export and of classes --sorted, and of work status; a piece of work is on one line, whether or not a call or a commit is placed in it";

/// What the header says the two ties are.
const TIE_CONVENTION: &str = "tie: record when every tool call that made a commit is placed by a record (the stamp of its prompt, or a work placement of basis stated or test), estimate when any is placed by a work placement of basis estimate; when the commit's own work placement decides its place, estimate when that placement's basis is estimate and record otherwise; link: the strength of the commit's link to its run, record or estimate, null for a commit with no link";

/// What the header says the place of a commit is.
const PLACE_CONVENTION: &str = "the work of a commit: a commit is placed by the tool calls that made it (an entry added in the call's span), and is outside with linked_by_correction, maker_not_in_span, makers_disagree or the reason of the one place its makers reached; where its makers put it outside, and for a commit with no link, the last work placement of the commit itself decides (by placement, over the makers' reason): a piece of work, none (placed_none with its basis), or placement_broken (subject commit); where its makers put it in a piece of work it stays there, and beside says whether its own placement agrees, differs or is broken";

/// What the members of the lines mean.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorksConventions {
    #[serde(flatten)]
    times: TimeConvention,
    work: &'static str,
    tie: &'static str,
    place: &'static str,
}

/// The first line.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorksHeader {
    v: u8,
    kind: &'static str,
    format: &'static str,
    ledger: LedgerRule,
    conventions: WorksConventions,
}

impl WorksHeader {
    /// The header of a document of the ledger `from` located.
    pub(crate) fn new(from: Source) -> Self {
        Self {
            v: WORKS_VERSION,
            kind: HEADER_KIND,
            format: WORKS_FORMAT,
            ledger: LedgerRule { from },
            conventions: WorksConventions {
                times: TimeConvention::new(),
                work: WORK_CONVENTION,
                tie: TIE_CONVENTION,
                place: PLACE_CONVENTION,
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

/// The line of one piece of work.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkLine {
    kind: &'static str,
    work: String,
    label: Option<String>,
    open: bool,
    marks: Vec<MarkOutput>,
}

impl WorkLine {
    /// The line of `work`: the `label` its start or its declaration gave it,
    /// whether a scope has it `open` now, and its marks among `marks`, of every
    /// scope, as [`WorkMarks::marks_of`] gives them.
    pub(crate) fn of(
        work: &WorkId,
        label: Option<&WorkLabel>,
        open: bool,
        marks: &WorkMarks,
    ) -> Self {
        Self {
            kind: WORK_KIND,
            work: work.as_str().to_owned(),
            label: label.map(|word| word.as_str().to_owned()),
            open,
            marks: marks
                .marks_of(work)
                .into_iter()
                .map(|(scope, kept)| MarkOutput {
                    scope: ScopeOutput::of(scope),
                    says: wire_names::work_says(kept.mark().says()),
                    made_at: Moment::of(kept.mark().made_at()),
                })
                .collect(),
        }
    }
}

/// Why a commit is in no piece of work, as an object (ADR-114): `{"reason"}`,
/// with `basis` when the reason is `placed_none` and `subject` when it is
/// `placement_broken`, as a call's `work` writes them. The `outside` of a
/// commit's place and its `over` are this one object.
#[derive(Debug, PartialEq, Eq)]
struct CommitOutsideOutput {
    reason: &'static str,
    basis: Option<&'static str>,
    subject: Option<&'static str>,
}

impl CommitOutsideOutput {
    /// The reason `reason`, with the members it holds.
    fn of(reason: CommitReason) -> Self {
        let (basis, subject) = match reason {
            CommitReason::Makers(CommitOutside::Maker(CallOutside::PlacedNone(basis)))
            | CommitReason::PlacedNone(basis) => (Some(wire_names::placement_basis(basis)), None),
            CommitReason::Makers(CommitOutside::Maker(CallOutside::PlacementBroken(kind))) => {
                (None, Some(wire_names::placement_subject(kind.kind())))
            }
            // A commit's own chain is the chain of a commit (ADR-114).
            CommitReason::PlacementBroken => (
                None,
                Some(wire_names::placement_subject(SubjectKind::Commit)),
            ),
            CommitReason::Makers(_) => (None, None),
        };
        Self {
            reason: wire_names::commit_reason(reason),
            basis,
            subject,
        }
    }

    /// Writes the reason and the members it holds.
    fn write<M: SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        map.serialize_entry("reason", self.reason)?;
        if let Some(basis) = self.basis {
            map.serialize_entry("basis", basis)?;
        }
        if let Some(subject) = self.subject {
            map.serialize_entry("subject", subject)?;
        }
        Ok(())
    }
}

impl Serialize for CommitOutsideOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        self.write(&mut map)?;
        map.end()
    }
}

/// The placement of a commit's own chain a line writes: its basis, method,
/// writer, batch, key and the time it was received (ADR-114).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CommitLateOutput {
    basis: &'static str,
    method: Option<String>,
    writer: String,
    batch: Option<String>,
    key: Option<String>,
    placed_at: Moment,
}

impl CommitLateOutput {
    fn of(late: &Late<'_>) -> Self {
        let placement = late.placement();
        Self {
            basis: wire_names::placement_basis(placement.basis()),
            method: placement.method().map(|method| method.as_str().to_owned()),
            writer: placement.writer().as_str().to_owned(),
            batch: placement.batch().map(|batch| batch.as_str().to_owned()),
            key: placement.key().map(|key| key.as_str().to_owned()),
            placed_at: Moment::of(placement.placed_at()),
        }
    }

    /// The placement of `own` that holds, when one does.
    fn of_own(own: &OwnPlace<'_>) -> Option<Self> {
        match own {
            OwnPlace::In { late, .. } | OwnPlace::None(late) => Some(Self::of(late)),
            OwnPlace::Broken(_) => None,
        }
    }
}

/// The part of a commit's place: in a piece of work by a tie, or outside.
#[derive(Debug, PartialEq, Eq)]
enum CommitPartOutput {
    In { work: String, tie: Tie },
    Outside(CommitOutsideOutput),
}

impl CommitPartOutput {
    fn of(work: CommitWork<'_>) -> Self {
        match work {
            CommitWork::In { work, tie } => Self::In {
                work: work.as_str().to_owned(),
                tie,
            },
            CommitWork::Outside(reason) => Self::Outside(CommitOutsideOutput::of(reason)),
        }
    }
}

/// Where a commit stands on the axis of work, as the core's [`LinkedPlace`]
/// and [`OwnPlace`] hold it (ADR-114): `{"part":"groups","work","tie"}` or
/// `{"part":"outside","reason",…}`, then `by` (`makers` or `placement`, what
/// decided), `over` (the makers' reason a placement decided over, as `outside`
/// writes a reason; else null), `beside` (`agrees`, `differs`, `broken`, or
/// null: what the commit's own placements say beside a place its makers gave in
/// a piece of work), `breakage` (the word of the chain when `beside` is
/// `broken`; else null) and `late` (the placement written: the one that decided,
/// or the one `beside` compares; else null).
#[derive(Debug, PartialEq, Eq)]
struct CommitPlaceOutput {
    part: CommitPartOutput,
    by: &'static str,
    over: Option<CommitOutsideOutput>,
    beside: Option<&'static str>,
    breakage: Option<&'static str>,
    late: Option<CommitLateOutput>,
}

impl Serialize for CommitPlaceOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match &self.part {
            CommitPartOutput::In { work, tie } => {
                map.serialize_entry("part", GROUPS)?;
                map.serialize_entry("work", work)?;
                map.serialize_entry("tie", wire_names::tie(*tie))?;
            }
            CommitPartOutput::Outside(outside) => {
                map.serialize_entry("part", OUTSIDE)?;
                outside.write(&mut map)?;
            }
        }
        map.serialize_entry("by", self.by)?;
        map.serialize_entry("over", &self.over)?;
        map.serialize_entry("beside", &self.beside)?;
        map.serialize_entry("breakage", &self.breakage)?;
        map.serialize_entry("late", &self.late)?;
        map.end()
    }
}

impl CommitPlaceOutput {
    /// The place of a commit that is linked.
    fn of_linked(place: &LinkedPlace<'_>) -> Self {
        let part = CommitPartOutput::of(place.work());
        match place.decided() {
            LinkedDecided::Makers { beside, .. } => {
                let (late, breakage) = match beside {
                    Beside::Nothing => (None, None),
                    Beside::Agrees(late) | Beside::Differs(late) => {
                        (Some(CommitLateOutput::of(late)), None)
                    }
                    Beside::Broken(broken) => {
                        (None, Some(wire_names::chain_breakage(broken.breakage())))
                    }
                };
                Self {
                    part,
                    by: wire_names::DECIDED_BY_MAKERS,
                    over: None,
                    beside: wire_names::beside(beside),
                    breakage,
                    late,
                }
            }
            LinkedDecided::MakersOutside(_) => Self {
                part,
                by: wire_names::DECIDED_BY_MAKERS,
                over: None,
                beside: None,
                breakage: None,
                late: None,
            },
            LinkedDecided::Placement { over, own } => Self {
                part,
                by: wire_names::DECIDED_BY_PLACEMENT,
                over: Some(CommitOutsideOutput::of(CommitReason::Makers(*over))),
                beside: None,
                breakage: None,
                late: CommitLateOutput::of_own(own),
            },
        }
    }

    /// The place of a commit with no link: its own chain decided.
    fn of_placed(own: &OwnPlace<'_>) -> Self {
        Self {
            part: CommitPartOutput::of(own.work()),
            by: wire_names::DECIDED_BY_PLACEMENT,
            over: None,
            beside: None,
            breakage: None,
            late: CommitLateOutput::of_own(own),
        }
    }
}

/// A tool call that made a commit: its session, its id, the run of the commit's
/// link as a hook names it, and the evidence of its claim.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct MadeByOutput {
    session: String,
    tool_call: String,
    run: PlaceName,
    evidence: &'static str,
}

/// The line of one commit: one that is linked, and one placed by its own work
/// placement with no link (ADR-114).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CommitLine {
    kind: &'static str,
    commit: String,
    /// The strength of its link; `null` for a commit with no link.
    link: Option<&'static str>,
    work: CommitPlaceOutput,
    /// The tool calls that made it; empty for a commit with no link.
    made_by: Vec<MadeByOutput>,
}

impl CommitLine {
    /// The line of `placed`.
    pub(crate) fn of(placed: &PlacedCommit<'_>) -> Self {
        let (link, made_by, work) = match placed {
            PlacedCommit::Linked {
                link,
                makers,
                place,
                ..
            } => (
                Some(wire_names::strength(*link)),
                made_by(makers),
                CommitPlaceOutput::of_linked(place),
            ),
            PlacedCommit::Placed { place, .. } => {
                (None, Vec::new(), CommitPlaceOutput::of_placed(place))
            }
        };
        Self {
            kind: COMMIT_KIND,
            commit: placed.commit().as_str().to_owned(),
            link,
            work,
            made_by,
        }
    }
}

/// The tool calls `makers` names, each with the run of the link as a hook names
/// it.
fn made_by(makers: &Makers<'_>) -> Vec<MadeByOutput> {
    match makers {
        Makers::Calls { run, makers } => {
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
        Makers::NotInSpan | Makers::Correction => Vec::new(),
    }
}

/// The last line: how many lines of each kind were written, and the files that
/// could not be read. A reader that did not get it was given a cut document.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorksEnd {
    kind: &'static str,
    works: u64,
    commits: u64,
    /// The files of the calls, the sightings and the corrections that could
    /// not be read.
    damaged_files: DamagedFilesOutput,
    /// The files a place is decided from that could not be read, as
    /// `place_damaged_files` of an export names them (ADR-108, ADR-110).
    place_damaged_files: DamagedFilesOutput,
    /// The files a piece of work is read from that could not be read: those of
    /// `place_damaged_files` first (the work mark files that could not be read
    /// among them, ADR-112), then the mark files left out of their chain and the
    /// declaration files. A declaration decides no place, so its files are here
    /// and not in `place_damaged_files` (ADR-110).
    work_damaged_files: DamagedFilesOutput,
}

impl WorksEnd {
    /// The end of a document of `works` lines of works and `commits` lines of
    /// commits.
    pub(crate) fn new<'d>(
        works: u64,
        commits: u64,
        damaged: impl IntoIterator<Item = &'d DamagedFile>,
        place_damaged: impl IntoIterator<Item = &'d DamagedFile>,
        work_damaged: impl IntoIterator<Item = &'d DamagedFile>,
    ) -> Self {
        Self {
            kind: END_KIND,
            works,
            commits,
            damaged_files: DamagedFilesOutput::of_files(damaged),
            place_damaged_files: DamagedFilesOutput::of_files(place_damaged),
            work_damaged_files: DamagedFilesOutput::of_files(work_damaged),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokenprobe::domain::placement::{Basis, PathSubject};

    use super::*;

    #[test]
    fn the_header_names_the_form_and_writes_no_path() {
        let value = serde_json::to_value(WorksHeader::new(Source::Argument)).expect("json");
        assert_eq!(value["v"], 1);
        assert_eq!(value["kind"], "header");
        assert_eq!(value["format"], "tokenprobe.works");
        assert_eq!(value["ledger"], json!({ "from": "argument" }));
        for member in ["time", "work", "tie", "place"] {
            assert!(value["conventions"][member].is_string(), "{member}");
        }
        assert!(!value.to_string().contains("path"));
    }

    #[test]
    fn a_reason_a_commit_is_in_no_work_is_written_with_the_member_it_holds() {
        let written = |reason| serde_json::to_value(CommitOutsideOutput::of(reason)).expect("json");
        assert_eq!(
            written(CommitReason::Makers(CommitOutside::MakerNotInSpan)),
            json!({ "reason": "maker_not_in_span" })
        );
        assert_eq!(
            written(CommitReason::Makers(CommitOutside::Maker(
                CallOutside::PlacedNone(Basis::Estimate)
            ))),
            json!({ "reason": "placed_none", "basis": "estimate" })
        );
        assert_eq!(
            written(CommitReason::Makers(CommitOutside::Maker(
                CallOutside::PlacementBroken(PathSubject::Prompt)
            ))),
            json!({ "reason": "placement_broken", "subject": "prompt" })
        );
        assert_eq!(
            written(CommitReason::PlacedNone(Basis::Stated)),
            json!({ "reason": "placed_none", "basis": "stated" })
        );
        assert_eq!(
            written(CommitReason::PlacementBroken),
            json!({ "reason": "placement_broken", "subject": "commit" })
        );
    }

    #[test]
    fn the_end_counts_the_lines_and_names_no_state_of_a_commit() {
        assert_eq!(
            serde_json::to_string(&WorksEnd::new(2, 3, [], [], [])).expect("json"),
            concat!(
                r#"{"kind":"end","works":2,"commits":3,"damaged_files":{"count":0,"files":[]},"#,
                r#""place_damaged_files":{"count":0,"files":[]},"#,
                r#""work_damaged_files":{"count":0,"files":[]}}"#
            )
        );
    }
}
