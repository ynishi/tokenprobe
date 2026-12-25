//! What the commands print: the output values, as JSON and as text.
//!
//! [`ImportOutput`], [`ReportOutput`], [`ReconcileOutput`], [`LinksOutput`] (in
//! `output/links.rs`, which uses the types here), [`CorrectOutput`] (in
//! `output/correct.rs`, which writes a correction as `links` does),
//! [`ListeningOutput`],
//! [`StoppedOutput`] and [`SetupOutput`] are the shape of the output. With
//! `--json` a value is written as one JSON document with serde, so the types
//! here are the only description of the document besides the tables in the
//! "Command line" section of the crate doc, which names these types and their
//! members; the two change together. What the version member `v` promises is
//! the "Compatibility" section of the crate doc. Without `--json` the same
//! value is written as plain text (`text`), so the two outputs say the same
//! things.
//!
//! `export` is the exception to both: its document is a sequence of lines,
//! [`ExportHeader`], one [`ExportCall`] for each call and [`ExportEnd`], each
//! written as one JSON line whatever `--json` says, and it has no text. The
//! lines of `export --format otel-genai` are not made here: they are the core's
//! ([`tokenprobe::infra::otel_genai`]), written as they are. The document of
//! `classes --sorted` is a sequence of lines too (`output/sorted.rs`):
//! [`SortedHeader`], one [`SortedEntryLine`] for each call and [`SortedEnd`],
//! written as `export` writes its lines. So is the document of `work export`
//! (`output/works.rs`).
//!
//! ```text
//! core values ──new──> an output type (one per kind of output) ──┬─ serde_json ──> one JSON document
//!                                                                 └─ text()      ──> labelled lines
//!
//! a call ──ExportCall::of──> one line, written as soon as it is made
//! a SortedEntry ──SortedEntryLine::of──> one line, likewise
//!        both lines take the values of the call from CallValues::of (output/call.rs)
//! ```
//!
//! Invariants:
//!
//! - The members and their order are those of the structs, or, for a type that
//!   holds a value of the core, of its hand-written `Serialize`, and a flattened
//!   member's members at its place.
//! - A count is a JSON integer. A decimal amount is a JSON string, exactly as
//!   the core prints it, so no float is ever made from money.
//! - A name that both outputs show (where the location came from) is defined
//!   once, on its type, and both outputs take it from there.
//! - A count by reason in `links` (the short hashes that name no commit, the
//!   journals that gave no span) has a member for every reason the core lists in
//!   `wire_names`, 0 included, because it is a count that was made; what could
//!   not be counted is a member of its own.
//! - No document adds up a token or a cost (REQ-56), and nothing here counts
//!   calls: the counts of calls and of findings are the core's, and a ratio is
//!   its two numbers, never a quotient.
//! - The entry of a call in `not_agreeing` and in `noted` starts with the id of
//!   the call, then its `session` and its `run`.
//! - The kind of a call in `not_agreeing` and `noted` is written as the `state`
//!   `wire_names::call_kind` names, with the `label` the provider wrote when the
//!   core's kind has one; what the kinds were read with (`kind_sources`) is
//!   written as the app's `KindSource` says it. A kind is not a value of a call,
//!   so `export` and `report` write none.
//! - The machine-readable name of a kind of the core's (a kind of finding, why
//!   a value is absent, which paths observed a call, the kind of a run, a
//!   currency) is the one `tokenprobe::infra::wire_names` gives it: the members
//!   of `findings`, the `kind` of a reason of a call and the like are those
//!   names, and nothing here names a kind of its own. What the text says of a
//!   kind of finding is its label, [`finding_label`]. A reason carries the
//!   values the core's finding carries and none it does not.
//! - A kind of the core is held as the core's value (or a newtype over it),
//!   never as the name it is written under: the name is made in `Serialize`
//!   through `wire_names`, and the text matches on the value or, where the text
//!   is by decision the written name with `_` read as a space, takes that name
//!   from `wire_names` for the value it holds; no text compares or edits a held
//!   name. A kind that carries members is held as the core's sum, never as a
//!   struct of `Option`s or a copy of the sum. Not yet so, and left to a
//!   follow-up: the `currency` of a cost here; the `evidence`, `strength`,
//!   `says`, `made_by` and `reason` of `links`; the `fields` of
//!   `FindingOutput::FieldsDiffer` (held as the words of `wire_names::call_field`)
//!   and `FindingOutput` itself, a copy of the core's `Finding`; in
//!   `output/links.rs` the `differing` of `ClaimOutput` (held as the words of
//!   `wire_names::sighting_field`) and the copies `LinkedRunOutput` and
//!   `LinkedPlace` (of `LinkedRun`), `SightingNameOutput` (of `SightingName`),
//!   `ReplacedOutput` (of `Judgement`) and `ReasonMembers`.
//! - A value of a call in an export is written as the pair `value` and
//!   `absent_reason` (`Observed`): the value and `null`, or `null` and the name of the reason
//!   the core gives for its absence. Its cost is the one the provider reported
//!   (REQ-44): a call with none has an absent cost, never 0 (REQ-54). The
//!   location of the ledger is written as the rule that decided it and never as
//!   a path.
//! - The values of a call are made once, by `CallValues::of` (`output/call.rs`),
//!   and both lines of a call (`ExportCall` and `SortedEntryLine`) hold its
//!   parts, so the two documents write the same bytes for the same call. A line
//!   lists no member of a call again. Its `work` is the place the core's
//!   `PlaceFacts::place_of` says, named by
//!   `wire_names::{work_part, outside_work, run_stop, outside_prompt}`.
//! - The end line of `export` and of the sorted entries keeps `damaged_files`
//!   for the files whose facts are not among the lines, and writes the files
//!   of the whole ledger a place is decided from that could not be read apart,
//!   in `place_damaged_files` (the prompt, stamp, record, placement and work
//!   mark files): the calls of their prompts are among the lines.
//! - `report` is the state of the intake and adds up no token and no cost
//!   (REQ-62). Which prompts were submitted with no call, or that it is not
//!   observed, is the core's [`SeenWithoutCalls`], named by
//!   `wire_names::seen_without_calls` in the JSON and in the text alike.
//! - A time is written by one value, `Moment`, in every document: RFC 3339 in
//!   UTC through [`tokenprobe::infra::rfc3339::time_text`]. A document that
//!   writes a `Moment` states the form with `TimeConvention`: a document of one
//!   object holds it as its member `conventions`, and a document of lines in the
//!   `conventions` of its header. No document writes a time without it. A call's
//!   time that may be absent is `time_observed`, an `Observed<Moment>`. The test
//!   `every_json_document_that_writes_a_time_states_its_form_as_the_export_does`
//!   in `crates/tokenprobe/tests/works.rs` runs every command that prints JSON
//!   and checks this rule; a command added to the program fails it until the
//!   test walks it or lists it with a reason.

mod call;
mod chart;
mod classes;
mod correct;
mod links;
mod sorted;
mod work;
mod works;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use tokenprobe::app::import::ImportReport;
use tokenprobe::app::kept::Kept;
use tokenprobe::app::ports::KindSource;
use tokenprobe::domain::call::{
    Bearing, Call, Calls, Finding, FindingCounts, FindingKind, ObservedBy, SameResponse, Standing,
};
use tokenprobe::domain::cost::{Currency, Decimal};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::kind::{CallKind, EventKind, KindLabel};
use tokenprobe::domain::measured::{AbsentReason, Measured};
use tokenprobe::domain::observation::{Parent, RunRef};
use tokenprobe::domain::place::CallPlace;
use tokenprobe::domain::prompt::{PromptRef, SeenWithoutCalls};
use tokenprobe::domain::reconcile::Reconciliation;
use tokenprobe::domain::time::Timestamp;
use tokenprobe::domain::tokens::{CacheWriteSplit, TokenCounts};
use tokenprobe::domain::uncounted::{Damaged, DamagedFile};
use tokenprobe::infra::claude_code::HookSettings;
use tokenprobe::infra::rfc3339::time_text;
use tokenprobe::infra::wire_names;

use call::{CallIdentity, CallMeasures, CallOrigin, CallPresence, CallPrompt, CallValues};

use super::args::HOOK;
use super::error::CliError;
use super::listen::Tally;
use super::location::{Location, Source};

pub(crate) use chart::{AccountOutput, AccountsOutput, ChartOutput, ChartVersions, ChartsOutput};
pub(crate) use classes::LabelOutput;
pub(crate) use correct::CorrectOutput;
pub(crate) use links::LinksOutput;
pub(crate) use sorted::{SortedEnd, SortedEntryLine, SortedHeader};
pub(crate) use work::{
    WorkDeclareOutput, WorkOutput, WorkPlaceOutput, WorkStatusOutput, place_lines_text,
    tool_mark_text, tool_status_text,
};
pub(crate) use works::{CommitLine, WorkLine, WorksEnd, WorksHeader};

/// The version of every document that has not a version of its own: `report`,
/// `links`, `correct`, the export, the sorted entries and `work export` each
/// have a constant.
const VERSION: u8 = 1;

/// The sentence every document that writes a cost carries about it (REQ-44).
const NOTICE: &str = "The reported cost is not a bill.";

/// What could not be counted, as a command that reads facts tells it beside its
/// figures: the records of unreadable input the ledger holds, and the files of
/// the ledger the read met that could not be read (ADR-85).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Unreadable<'a> {
    /// The records of unreadable input the ledger holds, whatever their session.
    pub(crate) records: u64,
    /// The damaged files the read met.
    pub(crate) damaged: &'a Damaged,
}

/// A file of the ledger that could not be read, with where it is and why.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct DamagedFileOutput {
    /// Where it is, relative to the directory of the ledger.
    path: String,
    /// Why it cannot be read.
    reason: String,
}

/// The damaged files of a read, as one member `damaged_files` of every document
/// that reads facts: how many, and each one. The count is 0 and the list empty
/// when none is damaged, and the member stays.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DamagedFilesOutput {
    count: u64,
    files: Vec<DamagedFileOutput>,
}

impl DamagedFilesOutput {
    /// What `damaged` holds.
    pub(crate) fn of(damaged: &Damaged) -> Self {
        Self::of_files(damaged.files())
    }

    /// The files `files` gives, in its order: for files held in more than one
    /// value, given as one sequence without being copied into one.
    pub(crate) fn of_files<'a>(files: impl IntoIterator<Item = &'a DamagedFile>) -> Self {
        let files: Vec<DamagedFileOutput> = files
            .into_iter()
            .map(|file| DamagedFileOutput {
                path: file.location().to_owned(),
                reason: file.reason().to_owned(),
            })
            .collect();
        Self {
            // A count of files in memory fits a `u64`; the saturation only
            // keeps the conversion total, as `Damaged::count` does.
            count: u64::try_from(files.len()).unwrap_or(u64::MAX),
            files,
        }
    }

    /// The lines of the text: the count, then each file with its reason.
    pub(crate) fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!("damaged files: {}", self.count));
        for file in &self.files {
            lines.push(format!("  {}: {}", file.path, file.reason));
        }
    }
}

// ---- import -----------------------------------------------------------------

/// The result of `import`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ImportOutput {
    v: u8,
    ledger: Location,
    stored: u64,
    already_there: u64,
    differing: u64,
    unreadable: u64,
    unreadable_records: u64,
    /// The last pieces of transcript files with no line break after them: not
    /// whole yet, so skipped and not unreadable, and read whole by a later
    /// import (ADR-84).
    incomplete_lines: u64,
    /// The transcript files that were listed and were gone when they were read
    /// (ADR-84).
    files_gone: u64,
    /// The facts this import handed to the ledger that have no prompt id; the
    /// report's `without_prompt` counts calls, and the two are not the same
    /// number (ADR-44).
    facts_without_prompt: u64,
    lines_not_about_a_call: LinesNotAboutACall,
}

/// The lines that yielded no fact of their own.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LinesNotAboutACall {
    other_kinds: u64,
    without_call_key: u64,
    error_responses: u64,
    repeated: u64,
}

impl ImportOutput {
    /// The output of an import that returned `report`, with the number of
    /// unreadable-input records the ledger holds afterwards.
    pub(crate) fn new(location: Location, report: &ImportReport, unreadable_records: u64) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            stored: report.ingest().created(),
            already_there: report.ingest().same(),
            differing: report.ingest().differing(),
            unreadable: report.unreadable(),
            unreadable_records,
            incomplete_lines: report.incomplete_lines(),
            files_gone: report.files_gone(),
            facts_without_prompt: report.without_prompt(),
            lines_not_about_a_call: LinesNotAboutACall {
                other_kinds: report.ignored().other_kinds(),
                without_call_key: report.ignored().without_call_key(),
                error_responses: report.ignored().error_responses(),
                repeated: report.ignored().repeated(),
            },
        }
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        [
            ledger_line(&self.ledger),
            format!("stored: {}", self.stored),
            format!("already there: {}", self.already_there),
            format!("differing: {}", self.differing),
            format!("unreadable inputs met: {}", self.unreadable),
            format!(
                "unreadable records in the ledger: {}",
                self.unreadable_records
            ),
            format!(
                "last lines without a line break, left for a later import: {}",
                self.incomplete_lines
            ),
            format!("files gone before they were read: {}", self.files_gone),
            format!("facts without a prompt id: {}", self.facts_without_prompt),
            format!(
                "lines not about a call: {} of other kinds, {} without a call key, {} error responses, {} repeated",
                self.lines_not_about_a_call.other_kinds,
                self.lines_not_about_a_call.without_call_key,
                self.lines_not_about_a_call.error_responses,
                self.lines_not_about_a_call.repeated
            ),
        ]
        .join("\n")
    }
}

fn ledger_line(location: &Location) -> String {
    format!(
        "ledger: {} (from {})",
        location.path.display(),
        location.from.as_str()
    )
}

// ---- report -----------------------------------------------------------------

/// The version of the document of `report`: 2, since it is the state of the
/// intake and holds no token, no cost and no run.
const REPORT_VERSION: u8 = 2;

/// The result of `report`: the state of the intake (REQ-62).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ReportOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    calls: u64,
    findings: FindingsOutput,
    without_prompt: u64,
    /// The prompts submitted with no call, or that this is not observed
    /// (ADR-138).
    seen_without_calls: SeenWithoutCallsOutput,
    unreadable_records: u64,
    /// The files of the calls and of the prompt submissions that could not be
    /// read.
    damaged_files: DamagedFilesOutput,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct TokenValue {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct SplitValue {
    five_minutes: u64,
    one_hour: u64,
}

impl TokenValue {
    fn of(counts: &TokenCounts) -> Self {
        Self {
            input: counts.input(),
            output: counts.output(),
            cache_read: counts.cache_read(),
            cache_write: counts.cache_write(),
        }
    }

    /// `input 1, output 2, cache read 3, cache write 4`.
    fn words(&self) -> String {
        format!(
            "input {}, output {}, cache read {}, cache write {}",
            self.input, self.output, self.cache_read, self.cache_write
        )
    }
}

impl SplitValue {
    fn of(split: &CacheWriteSplit) -> Self {
        Self {
            five_minutes: split.five_minutes(),
            one_hour: split.one_hour(),
        }
    }

    /// `5 minutes 2, 1 hour 2`.
    fn words(&self) -> String {
        format!("5 minutes {}, 1 hour {}", self.five_minutes, self.one_hour)
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct CostValue {
    currency: &'static str,
    amount: String,
}

impl CostValue {
    /// An amount, exactly as the core prints it, with its currency.
    fn of(currency: Currency, amount: &Decimal) -> Self {
        Self {
            currency: wire_names::currency(currency),
            amount: amount.to_string(),
        }
    }
}

/// A run's place as the outputs write it: an object whose `kind` is the kind
/// of the place, followed, for an agent, by its `id` and its `parent`.
#[derive(Debug, PartialEq, Eq)]
struct RunName(RunRef);

impl Serialize for RunName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", wire_names::run_kind(&self.0))?;
        if let RunRef::Agent { id, parent } = &self.0 {
            map.serialize_entry("id", id.as_str())?;
            map.serialize_entry("parent", &ParentName(parent))?;
        }
        map.end()
    }
}

/// The parent of an agent's run, written like a place: its `kind`, and for an
/// agent its `id`.
#[derive(Debug, PartialEq, Eq)]
struct ParentName<'a>(&'a Parent);

impl Serialize for ParentName<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", wire_names::parent_kind(self.0))?;
        if let Parent::Agent(id) = self.0 {
            map.serialize_entry("id", id.as_str())?;
        }
        map.end()
    }
}

/// How many calls carry each kind of finding: one member per kind, in the order
/// of [`FindingKind::ALL`], named by `wire_names::finding`.
#[derive(Debug, PartialEq, Eq)]
struct FindingsOutput(Vec<(FindingKind, u64)>);

impl Serialize for FindingsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (kind, number) in &self.0 {
            map.serialize_entry(wire_names::finding(*kind), number)?;
        }
        map.end()
    }
}

/// What the header of a document whose lines write a cost says about it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CostOutput {
    notice: &'static str,
}

impl CostOutput {
    fn new() -> Self {
        Self { notice: NOTICE }
    }
}

impl RunName {
    fn of(run: &RunRef) -> Self {
        Self(run.clone())
    }

    fn text(&self) -> String {
        match &self.0 {
            RunRef::Main => "main".to_owned(),
            RunRef::Agent {
                id,
                parent: Parent::Main,
            } => format!("agent {}, started by main", id.as_str()),
            RunRef::Agent {
                id,
                parent: Parent::Agent(parent_id),
            } => format!(
                "agent {}, started by agent {}",
                id.as_str(),
                parent_id.as_str()
            ),
        }
    }
}

/// What the text says of a kind of finding, in the lines of counts and in the
/// line of a call. The match is exhaustive, so a kind the core adds does not
/// compile until it has a label here.
const fn finding_label(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::TokensDiffer => "event and transcript tokens differ",
        FindingKind::SplitDiffers => "event and transcript cache write splits differ",
        FindingKind::SeveralTranscriptObservations => "several transcript observations",
        FindingKind::FieldsDiffer => "observations disagree about fields",
        FindingKind::SplitMismatch => "cache write split does not add up",
        FindingKind::DifferingReceived => "a differing observation was set apart",
        FindingKind::Copied => "the same response is in another session's record",
    }
}

impl FindingsOutput {
    fn of(counts: &FindingCounts) -> Self {
        Self(
            FindingKind::ALL
                .into_iter()
                .map(|kind| (kind, counts.get(kind)))
                .collect(),
        )
    }

    /// The labels of the findings that are not zero, with their counts.
    fn nonzero(&self) -> Vec<(&'static str, u64)> {
        self.0
            .iter()
            .filter(|(_, number)| *number > 0)
            .map(|(kind, number)| (finding_label(*kind), *number))
            .collect()
    }
}

impl ReportOutput {
    /// The state of the intake for the calls of one session (or of all):
    /// `calls`, the prompts submitted with none of them (`without_calls`), and
    /// what could not be read. `damaged_prompt_files` are the prompt files that
    /// could not be read, which `unreadable` does not count.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        calls: &Calls,
        without_calls: SeenWithoutCalls,
        unreadable: Unreadable<'_>,
        damaged_prompt_files: &Damaged,
    ) -> Self {
        Self {
            v: REPORT_VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            // A count of calls in memory fits a `u64`; the saturation only
            // keeps the conversion total.
            calls: u64::try_from(calls.len()).unwrap_or(u64::MAX),
            findings: FindingsOutput::of(&FindingCounts::of(calls)),
            without_prompt: calls.without_prompt(),
            seen_without_calls: SeenWithoutCallsOutput(without_calls),
            unreadable_records: unreadable.records,
            damaged_files: DamagedFilesOutput::of_files(
                unreadable
                    .damaged
                    .files()
                    .iter()
                    .chain(damaged_prompt_files.files()),
            ),
        }
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            match &self.session {
                None => "session: all".to_owned(),
                Some(id) => format!("session: {id}"),
            },
            format!("calls: {}", self.calls),
        ];
        let findings = self.findings.nonzero();
        if findings.is_empty() {
            lines.push("findings: no findings".to_owned());
        } else {
            lines.push("findings:".to_owned());
            for (label, number) in findings {
                lines.push(format!("  {label}: {number}"));
            }
        }
        lines.push(format!(
            "calls without a prompt id: {}",
            self.without_prompt
        ));
        self.seen_without_calls.lines(&mut lines);
        lines.push(format!("unreadable records: {}", self.unreadable_records));
        self.damaged_files.lines(&mut lines);
        lines.join("\n")
    }
}

/// A prompt as a pair of ids: the name of one that was submitted and has no call.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct PromptName {
    session: String,
    prompt: String,
}

impl PromptName {
    fn of(prompt: &PromptRef) -> Self {
        Self {
            session: prompt.session().as_str().to_owned(),
            prompt: prompt.prompt().as_str().to_owned(),
        }
    }
}

/// The prompts submitted with no call in the ledger, or that this is not
/// observed: the core's value, written as `{state, damaged_files, prompts}`, with
/// `prompts` null when the state is not observed.
#[derive(Debug, PartialEq, Eq)]
struct SeenWithoutCallsOutput(SeenWithoutCalls);

impl Serialize for SeenWithoutCallsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("state", wire_names::seen_without_calls(&self.0))?;
        match &self.0 {
            SeenWithoutCalls::NotObserved { damaged_files } => {
                map.serialize_entry("damaged_files", damaged_files)?;
                map.serialize_entry("prompts", &())?;
            }
            SeenWithoutCalls::Observed {
                prompts,
                damaged_files,
            } => {
                map.serialize_entry("damaged_files", damaged_files)?;
                let named: Vec<PromptName> = prompts.iter().map(PromptName::of).collect();
                map.serialize_entry("prompts", &named)?;
            }
        }
        map.end()
    }
}

impl SeenWithoutCallsOutput {
    /// The lines of the text: how many prompts were submitted with no call, or
    /// that it is not observed, then each prompt.
    fn lines(&self, lines: &mut Vec<String>) {
        let state = wire_names::seen_without_calls(&self.0);
        match &self.0 {
            SeenWithoutCalls::NotObserved { damaged_files } => {
                lines.push(format!(
                    "submitted with no call in the ledger: {state}, no prompt submission in range \
                     (damaged prompt files: {damaged_files})"
                ));
            }
            SeenWithoutCalls::Observed {
                prompts,
                damaged_files,
            } => {
                let seen = prompts.len();
                lines.push(format!(
                    "submitted with no call in the ledger: {state}, {seen} of the submissions seen \
                     (damaged prompt files: {damaged_files})"
                ));
                for named in prompts {
                    let PromptName { session, prompt } = PromptName::of(named);
                    lines.push(format!("  prompt {prompt} (session {session})"));
                }
            }
        }
    }
}

// ---- reconcile --------------------------------------------------------------

/// The result of `reconcile`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ReconcileOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    kind_sources: Vec<KindSourceOutput>,
    calls: u64,
    #[serde(flatten)]
    standings: StandingsOutput,
    comparable: u64,
    comparable_agreement: Option<RatioOutput>,
    findings: FindingsOutput,
    unreadable_records: u64,
    damaged_files: DamagedFilesOutput,
    not_agreeing: Vec<CallOutput>,
    noted: Vec<CallOutput>,
}

/// What the kinds of the calls were read with: the adapter that read them and
/// the version of the provider its list of kinds was measured with.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct KindSourceOutput {
    adapter: AdapterOutput,
    measured_with: String,
}

/// An adapter's name and version.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct AdapterOutput {
    name: String,
    version: String,
}

impl KindSourceOutput {
    fn of(source: &KindSource) -> Self {
        Self {
            adapter: AdapterOutput {
                name: source.adapter().name().to_owned(),
                version: source.adapter().version().to_owned(),
            },
            measured_with: source.measured_with().as_str().to_owned(),
        }
    }

    /// The line of text that says it.
    fn line(&self) -> String {
        format!(
            "call kinds read by: {} {} (measured with {})",
            self.adapter.name, self.adapter.version, self.measured_with
        )
    }
}

/// The kind of a call: written as its state, the name `wire_names::call_kind`
/// gives it, and the label the provider wrote when its event states one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KindName(CallKind);

impl Serialize for KindName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("state", wire_names::call_kind(&self.0))?;
        if let Some(label) = self.0.label() {
            map.serialize_entry("label", label.as_str())?;
        }
        map.end()
    }
}

impl KindName {
    /// What the text says of the kind. The label is the provider's own word, so
    /// it is written as it is, and an empty one is made visible.
    fn words(&self) -> String {
        let shown = |label: &KindLabel| {
            if label.as_str().is_empty() {
                "\"\"".to_owned()
            } else {
                label.as_str().to_owned()
            }
        };
        match &self.0 {
            CallKind::NoEvent => "none (no event)".to_owned(),
            CallKind::Event(EventKind::Unrecorded(label)) => {
                format!("{} (not carried by the record)", shown(label))
            }
            CallKind::Event(EventKind::Unlisted(label)) => {
                format!("{} (not listed as outside the record)", shown(label))
            }
            CallKind::Event(EventKind::NotStated) => "not stated".to_owned(),
        }
    }
}

/// How many calls stand in each [`Standing`]: one member per standing, in the
/// order of [`Standing::ALL`], named by `wire_names::standing`.
#[derive(Debug, PartialEq, Eq)]
struct StandingsOutput(Vec<(Standing, u64)>);

impl Serialize for StandingsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (standing, number) in &self.0 {
            map.serialize_entry(wire_names::standing(*standing), number)?;
        }
        map.end()
    }
}

/// What the text says of a standing, in the lines of counts. The match is
/// exhaustive, so a standing the core adds does not compile until it has a
/// label here.
const fn standing_label(standing: Standing) -> &'static str {
    match standing {
        Standing::Agrees => "agreeing",
        Standing::AgreesMarked => "agreeing with marks",
        Standing::OutsideRecord => "outside the record",
        Standing::MissingFromRecord => "missing from the record",
        Standing::MissingFromEvents => "missing from the events",
        Standing::Disagrees => "in disagreement",
    }
}

impl StandingsOutput {
    fn of(reconciliation: &Reconciliation) -> Self {
        Self(
            Standing::ALL
                .into_iter()
                .map(|standing| (standing, reconciliation.standings().get(standing)))
                .collect(),
        )
    }
}

/// A count over a count, as the core keeps it: the two numbers, not their
/// quotient.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RatioOutput {
    numerator: u64,
    denominator: u64,
}

/// One call of the lists of `reconcile`: one the paths do not agree about, or
/// one they agree about with something to tell, or one the record does not
/// carry.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CallOutput {
    request_id: String,
    session: String,
    run: RunName,
    presence: PresenceName,
    standing: StandingName,
    kind: KindName,
    /// Why the call's tokens are absent, or `None` (JSON `null`) when it has
    /// them; the values themselves are in the call's reasons or in `export`.
    tokens_absent: Option<AbsentName>,
    reasons: Vec<FindingOutput>,
}

/// Where a call stands between the paths: written as the name
/// `wire_names::standing` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StandingName(Standing);

impl Serialize for StandingName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::standing(self.0))
    }
}

/// Why a value of a call is absent, as the core says it: written as the name
/// `wire_names::absent` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AbsentName(AbsentReason);

impl Serialize for AbsentName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::absent(self.0))
    }
}

impl AbsentName {
    fn of(reason: AbsentReason) -> Self {
        Self(reason)
    }

    fn words(self) -> &'static str {
        match self.0 {
            AbsentReason::NotCarried => "not carried",
            AbsentReason::AmbiguousTranscript => "several transcript observations disagree",
        }
    }
}

/// Which paths observed a call: written as the name `wire_names::presence`
/// gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PresenceName(ObservedBy);

impl Serialize for PresenceName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::presence(self.0))
    }
}

/// How a record was kept, written as `wire_names::kept` names it, and said in the
/// text as `<what> kept` or `<what> already kept`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeptName(Kept);

impl Serialize for KeptName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::kept(self.0))
    }
}

impl KeptName {
    /// The words of the text.
    fn said(self, what: &str) -> String {
        match self.0 {
            Kept::New => format!("{what} kept"),
            Kept::Already => format!("{what} already kept"),
        }
    }
}

/// One finding of a call, with the values the core's finding carries. It is
/// written as an object whose `kind` is the member of `findings` for its kind
/// (`wire_names::finding`), then its values.
#[derive(Debug, PartialEq, Eq)]
enum FindingOutput {
    TokensDiffer {
        event: TokenValue,
        transcript: TokenValue,
    },
    SplitDiffers {
        event: SplitValue,
        transcript: SplitValue,
    },
    SeveralTranscriptObservations {
        count: u32,
    },
    FieldsDiffer {
        fields: Vec<&'static str>,
    },
    SplitMismatch,
    DifferingReceived,
    /// The core's value is kept: it names the way the response was copied
    /// (`wire_names::same_response`) and the other sessions.
    Copied {
        same: SameResponse,
    },
}

impl PresenceName {
    fn of(observed_by: ObservedBy) -> Self {
        Self(observed_by)
    }

    fn words(self) -> &'static str {
        match self.0 {
            ObservedBy::EventOnly => "event only",
            ObservedBy::TranscriptOnly => "transcript only",
            ObservedBy::Both => "event and transcript",
        }
    }
}

impl Serialize for FindingOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", wire_names::finding(self.kind()))?;
        match self {
            Self::TokensDiffer { event, transcript } => {
                map.serialize_entry("event", event)?;
                map.serialize_entry("transcript", transcript)?;
            }
            Self::SplitDiffers { event, transcript } => {
                map.serialize_entry("event", event)?;
                map.serialize_entry("transcript", transcript)?;
            }
            Self::SeveralTranscriptObservations { count } => {
                map.serialize_entry("count", count)?;
            }
            Self::FieldsDiffer { fields } => {
                map.serialize_entry("fields", fields)?;
            }
            Self::Copied { same } => {
                map.serialize_entry("direction", wire_names::same_response(same))?;
                let sessions: Vec<&str> = same
                    .sessions()
                    .as_slice()
                    .iter()
                    .map(SessionId::as_str)
                    .collect();
                map.serialize_entry("sessions", &sessions)?;
            }
            Self::SplitMismatch | Self::DifferingReceived => {}
        }
        map.end()
    }
}

impl FindingOutput {
    /// The kind of the finding this was made from.
    fn kind(&self) -> FindingKind {
        match self {
            Self::TokensDiffer { .. } => FindingKind::TokensDiffer,
            Self::SplitDiffers { .. } => FindingKind::SplitDiffers,
            Self::SeveralTranscriptObservations { .. } => {
                FindingKind::SeveralTranscriptObservations
            }
            Self::FieldsDiffer { .. } => FindingKind::FieldsDiffer,
            Self::SplitMismatch => FindingKind::SplitMismatch,
            Self::DifferingReceived => FindingKind::DifferingReceived,
            Self::Copied { .. } => FindingKind::Copied,
        }
    }

    fn of(finding: &Finding) -> Self {
        match finding {
            Finding::TokensDiffer(diff) => Self::TokensDiffer {
                event: TokenValue::of(diff.event()),
                transcript: TokenValue::of(diff.transcript()),
            },
            Finding::SplitDiffers { event, transcript } => Self::SplitDiffers {
                event: SplitValue::of(event),
                transcript: SplitValue::of(transcript),
            },
            Finding::SeveralTranscriptObservations(count) => {
                Self::SeveralTranscriptObservations { count: *count }
            }
            Finding::FieldsDiffer(fields) => Self::FieldsDiffer {
                fields: fields
                    .as_slice()
                    .iter()
                    .map(|field| wire_names::call_field(*field))
                    .collect(),
            },
            Finding::SplitMismatch => Self::SplitMismatch,
            Finding::DifferingReceived => Self::DifferingReceived,
            Finding::Copied(same) => Self::Copied { same: same.clone() },
        }
    }

    /// How the text introduces the finding of a call: a reason when it points
    /// to a disagreement, a note when it only tells something. The core says
    /// which, by the bearing of the kind.
    fn introduction(&self) -> &'static str {
        match self.kind().bearing() {
            Bearing::Disagreement => "reason",
            Bearing::Note => "note",
        }
    }

    /// The finding as one line of text: its label, then its values.
    fn text(&self) -> String {
        match self {
            Self::TokensDiffer { event, transcript } => format!(
                "{}: event {}; transcript {}",
                finding_label(FindingKind::TokensDiffer),
                event.words(),
                transcript.words()
            ),
            Self::SplitDiffers { event, transcript } => format!(
                "{}: event {}; transcript {}",
                finding_label(FindingKind::SplitDiffers),
                event.words(),
                transcript.words()
            ),
            Self::SeveralTranscriptObservations { count } => format!(
                "{}: {count}",
                finding_label(FindingKind::SeveralTranscriptObservations)
            ),
            Self::FieldsDiffer { fields } => format!(
                "{}: {}",
                finding_label(FindingKind::FieldsDiffer),
                fields.join(", ")
            ),
            Self::SplitMismatch => finding_label(FindingKind::SplitMismatch).to_owned(),
            Self::DifferingReceived => finding_label(FindingKind::DifferingReceived).to_owned(),
            Self::Copied { same } => {
                let sessions = same.sessions().as_slice();
                let names: Vec<&str> = sessions.iter().map(SessionId::as_str).collect();
                let record = if sessions.len() == 1 {
                    "the record of session"
                } else {
                    "the records of sessions"
                };
                match same {
                    SameResponse::CopiedInto(_) => format!(
                        "copied into {record} {}; the event names the session it came from",
                        names.join(", ")
                    ),
                    SameResponse::AlsoIn(_) => {
                        format!("the same response is also in {record} {}", names.join(", "))
                    }
                }
            }
        }
    }
}

impl CallOutput {
    fn of(call: &Call) -> Self {
        Self {
            request_id: call.request_id().as_str().to_owned(),
            session: call.session().as_str().to_owned(),
            run: RunName::of(call.run()),
            presence: PresenceName::of(call.observed_by()),
            standing: StandingName(call.standing()),
            kind: KindName(call.kind().clone()),
            tokens_absent: match call.tokens() {
                Measured::Present(_) => None,
                Measured::Absent(reason) => Some(AbsentName::of(*reason)),
            },
            reasons: call.findings().iter().map(FindingOutput::of).collect(),
        }
    }

    /// The lines of the call, the first starting at the left edge.
    fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("call: {}", self.request_id),
            format!("  session: {}", self.session),
            format!("  run: {}", self.run.text()),
            format!("  seen by: {}", self.presence.words()),
            format!("  standing: {}", standing_label(self.standing.0)),
            format!("  kind: {}", self.kind.words()),
        ];
        if let Some(reason) = self.tokens_absent {
            lines.push(format!("  tokens: absent ({})", reason.words()));
        }
        for reason in &self.reasons {
            lines.push(format!("  {}: {}", reason.introduction(), reason.text()));
        }
        lines
    }
}

impl ReconcileOutput {
    /// The output for the calls of one session (or of all) that
    /// `reconciliation` counts, read with `kind_sources`, with the calls that do
    /// not agree and the calls that agree with something to tell or that the
    /// record does not carry, each in the order they are to be listed.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        kind_sources: &[KindSource],
        reconciliation: &Reconciliation,
        not_agreeing: &[&Call],
        noted: &[&Call],
        unreadable: Unreadable<'_>,
    ) -> Self {
        let listed = |calls: &[&Call]| -> Vec<CallOutput> {
            calls.iter().map(|call| CallOutput::of(call)).collect()
        };
        Self {
            v: VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            kind_sources: kind_sources.iter().map(KindSourceOutput::of).collect(),
            calls: reconciliation.calls(),
            standings: StandingsOutput::of(reconciliation),
            comparable: reconciliation.comparable(),
            comparable_agreement: reconciliation
                .comparable_agreement()
                .map(|ratio| RatioOutput {
                    numerator: ratio.numerator(),
                    denominator: ratio.denominator(),
                }),
            findings: FindingsOutput::of(reconciliation.findings()),
            unreadable_records: unreadable.records,
            damaged_files: DamagedFilesOutput::of(unreadable.damaged),
            not_agreeing: listed(not_agreeing),
            noted: listed(noted),
        }
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            match &self.session {
                None => "session: all".to_owned(),
                Some(id) => format!("session: {id}"),
            },
        ];
        // What the kinds were read with comes before the counts that rest on it.
        lines.extend(self.kind_sources.iter().map(KindSourceOutput::line));
        lines.push(format!("calls: {}", self.calls));
        lines.extend(
            self.standings
                .0
                .iter()
                .map(|(standing, number)| format!("{}: {number}", standing_label(*standing))),
        );
        lines.push(match &self.comparable_agreement {
            None => "agreement of comparable calls: no calls".to_owned(),
            Some(ratio) => format!(
                "agreement of comparable calls: {} of {}",
                ratio.numerator, ratio.denominator
            ),
        });
        let findings = self.findings.nonzero();
        if findings.is_empty() {
            lines.push("findings: no findings".to_owned());
        } else {
            lines.push("findings:".to_owned());
            for (label, number) in findings {
                lines.push(format!("  {label}: {number}"));
            }
        }
        lines.push(format!("unreadable records: {}", self.unreadable_records));
        self.damaged_files.lines(&mut lines);
        for (heading, calls) in [
            ("calls that do not agree", &self.not_agreeing),
            ("calls noted", &self.noted),
        ] {
            if calls.is_empty() {
                lines.push(format!("{heading}: none"));
            } else {
                lines.push(format!("{heading}:"));
                for call in calls {
                    lines.extend(call.lines());
                }
            }
        }
        lines.join("\n")
    }
}

// ---- export -----------------------------------------------------------------

/// The name of the form of the lines of an export, which its header carries.
const EXPORT_FORMAT: &str = "tokenprobe.calls";

/// The version of the document `tokenprobe.calls`, which is the export. It is
/// 2 because the time of a call went from nanoseconds in a string to RFC 3339
/// (ADR-90), and the lines hold no computed cost and no sum of the token kinds.
const EXPORT_VERSION: u8 = 2;

/// What the header says of the tokens of every call that follows (REQ-5).
const INPUT_CONVENTION: &str = "excludes cache reads and cache writes";

/// What the header says of every time that follows.
const TIME_CONVENTION: &str = "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one";

/// The `kind` of the first line of an export.
const HEADER_KIND: &str = "header";

/// The `kind` of the line of a call.
const CALL_KIND: &str = "call";

/// The `kind` of the last line of an export.
const END_KIND: &str = "end";

/// The first line of an export: the version of the whole document, what the
/// lines are, what the tokens and the times mean and that the cost is not a
/// bill.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ExportHeader {
    v: u8,
    kind: &'static str,
    format: &'static str,
    ledger: LedgerRule,
    session: Option<String>,
    conventions: Conventions,
    cost: CostOutput,
}

/// Where the ledger was, as an export says it: the rule that decided it. The
/// path is not written, because an output handed to another tool should not
/// carry a path that may hold a user's name.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LedgerRule {
    from: Source,
}

/// What a document says of every time it writes. The wire name `time` and its
/// sentence are written here and nowhere else. Every document that writes a
/// `Moment` holds one (see the module's rules).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct TimeConvention {
    time: &'static str,
}

impl TimeConvention {
    /// The statement of the form of a time.
    fn new() -> Self {
        Self {
            time: TIME_CONVENTION,
        }
    }
}

/// What the `work` of every call's line says.
const WORK_CONVENTION: &str = "where the call stands on the axis of work, one of three: `groups`, with `work`, the id of the piece of work the call's place names (the last work placement of the call, else the last work placement of the prompt the call's route reached, else that prompt's place by its stamp and by the marks of tokenprobe's tools that reach it), `tie` (`record` or `estimate`), `by`, what put it there (`stamp`, `tool_mark` or `placement`), and for a placement its `basis` (estimate, stated or test; only estimate gives the tie `estimate`); `outside`, with the `reason` that prompt is in none (stamped_none, sources_disagree, marks_disagree, stamp_undecided, stamp_missing, submission_not_seen), or the `reason` the route of a call of a subagent's run reached no prompt (run_start_not_seen, run_start_not_carried, run_start_disputed, run_start_loops, tool_call_not_seen, tie_disputed, tool_use_disputed, tool_call_run_disagrees, tool_call_prompt_not_carried, tool_call_prompt_unreadable, tool_call_prompts_disagree, instruction_not_seen, instruction_disputed, instruction_prompt_not_carried, instruction_not_confirmed, instruction_from_run, instruction_not_reached, instruction_opening_not_unique), or the `reason` placed_none, with the `basis` of the work placement that put the call in no work, or placement_broken, with the `subject` (call or prompt) whose work placements are not one chain; or `no_prompt`, for a call placed as a call of the main run (one of the main run, or a response of it copied into a subagent's file), with the `reason` that says which of the event and the transcript carried no prompt id (event_carried_none, transcript_carried_none, event_carried_none_transcript_not_read)";

/// What the `placed` of every call's line says: the route the call was placed
/// through (ADR-109). The sentence holds no "path": the headers write no path.
const PLACED_CONVENTION: &str = "the route the call was placed through: a call of the main run, and a response of it copied into a subagent's file, by its own prompt id, a call of a subagent's run by the instruction it answers; `steps`, the runs the route went up, each a `start` (the run answered its opening instruction: `started_by`, the tool call that started it, made in the run `started_in`) or a `copied` (a response of the run `starter` copied into the run's file); `end`, where the route ended: `own_prompt`, `no_prompt`, `tool_call` (a tool call of the main run, `reached_through`, whose records named the prompt: `prompt_from` hook, transcript or both), `instruction` (a later instruction of the main run, sent by its tool calls `instructed_by`) or `stopped` (`stopped_at`, the run or tool call it stopped at, the sending run for instruction_from_run; the reason is `work.reason`, or `late.base.reason` when a work placement holds); `prompt`, the prompt the route reached, which the line's `prompt`, the id the call carried, can differ from; `marks`, the marks of tokenprobe's tools that reach the prompt the route reached, each with the id of the tool `call` that made it, what it `says` and the `work` it names (null for a stop), empty when the route reached no prompt; `late`, the work placements that hold over the place, null when none does: the `subject` (call or prompt) of the one that holds, its `method`, `writer`, `batch`, `key` and `placed_at`, the time it was received, or, when they are not one chain, the `subject` and how (`broken`: branch, unreached or unread), each with `base`, the place without work placements, written as `work` is; a member that does not apply is null";

/// What the tokens, the time and the work of every call mean: the conventions
/// an export's header states, and the sorted entries' header states as well
/// (flattened into theirs). The names `input`, `work` and `placed` and their
/// sentences are written here; the `time` member is [`TimeConvention`]'s.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Conventions {
    input: &'static str,
    #[serde(flatten)]
    times: TimeConvention,
    work: &'static str,
    placed: &'static str,
}

impl Conventions {
    /// The conventions of a line of a call.
    fn of_calls() -> Self {
        Self {
            input: INPUT_CONVENTION,
            times: TimeConvention::new(),
            work: WORK_CONVENTION,
            placed: PLACED_CONVENTION,
        }
    }
}

impl ExportHeader {
    /// The header of an export of the calls of `session` (or of all), found at
    /// the location that `from` decided.
    pub(crate) fn new(from: Source, session: Option<&SessionId>) -> Self {
        Self {
            v: EXPORT_VERSION,
            kind: HEADER_KIND,
            format: EXPORT_FORMAT,
            ledger: LedgerRule { from },
            session: session.map(|id| id.as_str().to_owned()),
            conventions: Conventions::of_calls(),
            cost: CostOutput::new(),
        }
    }
}

/// A value of a call that may be absent: `value` is there and `absent_reason`
/// is `null`, or `value` is `null` and `absent_reason` says why. An absent value
/// is neither 0 nor missing from the line (REQ-4).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Observed<T> {
    value: Option<T>,
    absent_reason: Option<AbsentName>,
}

impl<T> Observed<T> {
    /// What the core's [`Measured`] says, with `make` writing a value that is
    /// there. This is the one place a `Measured` is turned into the pair, and
    /// the one that names the reason of an absent value in a pair
    /// ([`AbsentName::of`]).
    fn from_measured<V>(measured: &Measured<V>, make: impl FnOnce(&V) -> T) -> Self {
        match measured {
            Measured::Present(value) => Self {
                value: Some(make(value)),
                absent_reason: None,
            },
            Measured::Absent(reason) => Self {
                value: None,
                absent_reason: Some(AbsentName::of(*reason)),
            },
        }
    }
}

/// The time of a call as the lines of a call write it, in an export and in the
/// sorted entries: RFC 3339 in UTC, or why it is absent. The form is the one the
/// header's `conventions.time` says ([`TimeConvention`]). `CallValues::of`
/// calls it (`output/call.rs`), and whoever else writes a time of a call.
fn time_observed(time: &Measured<Timestamp>) -> Observed<Moment> {
    Observed::from_measured(time, |at| Moment::of(*at))
}

/// A moment as every document of this program writes it: RFC 3339 in UTC, the
/// form [`TimeConvention`] states. The one place in the CLI that turns a time
/// into text; a time member of a document has this type and no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Moment(Timestamp);

impl Moment {
    /// The moment `at`.
    fn of(at: Timestamp) -> Self {
        Self(at)
    }
}

impl std::fmt::Display for Moment {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&time_text(self.0))
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// One call of an export: its values, each with the reason it is absent when it
/// is, and the marks it carries.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ExportCall {
    kind: &'static str,
    #[serde(flatten)]
    identity: CallIdentity,
    #[serde(flatten)]
    origin: CallOrigin,
    #[serde(flatten)]
    prompt: CallPrompt,
    #[serde(flatten)]
    presence: CallPresence,
    #[serde(flatten)]
    measures: CallMeasures,
}

impl ExportCall {
    /// The line of `call`. A time is
    /// written as RFC 3339 in UTC, the form the header's `conventions.time`
    /// states and the text the sorted entries write for the same call
    /// (`time_observed`); every nanosecond of it is in the fraction. `place` is
    /// the call's place on the axis of work and the path to it, which the
    /// core's `PlaceFacts::place_of` says.
    pub(crate) fn of(call: &Call, place: &CallPlace<'_>) -> Self {
        Self::assemble(CallValues::of(call, place))
    }

    /// The line of an export holding `values`: the one place the parts go into
    /// the line. `of` and the tests' fixtures call it.
    fn assemble(values: CallValues) -> Self {
        let CallValues {
            identity,
            origin,
            prompt,
            presence,
            measures,
        } = values;
        Self {
            kind: CALL_KIND,
            identity,
            origin,
            prompt,
            presence,
            measures,
        }
    }
}

/// The last line of an export: how many calls it holds. A reader that did not
/// get it was given a cut export.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ExportEnd {
    kind: &'static str,
    calls: u64,
    damaged_files: DamagedFilesOutput,
    place_damaged_files: DamagedFilesOutput,
}

impl ExportEnd {
    /// The end of an export of `calls` calls, read with `damaged` files that
    /// could not be read: their facts are not among the calls. `place_damaged`
    /// is the files of the whole ledger a place is decided from that could not
    /// be read (the core's `PlaceFacts::damaged`: the prompt and stamp files,
    /// the records of tool calls and runs, the work placements and the work
    /// marks, ADR-112): the calls of their prompts are among the lines. Those of a prompt whose stamp file is one
    /// are outside any work; a prompt file that is one changes only a prompt
    /// with no readable stamp, from `stamp_missing` to `submission_not_seen`.
    pub(crate) fn new(calls: u64, damaged: &Damaged, place_damaged: &Damaged) -> Self {
        Self {
            kind: END_KIND,
            calls,
            damaged_files: DamagedFilesOutput::of(damaged),
            place_damaged_files: DamagedFilesOutput::of(place_damaged),
        }
    }
}

// ---- listen -----------------------------------------------------------------

/// The first line of `listen`: where it is listening.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ListeningOutput {
    v: u8,
    listening: String,
}

impl ListeningOutput {
    /// The output for the endpoint `listen` is waiting at.
    pub(crate) fn new(endpoint: String) -> Self {
        Self {
            v: VERSION,
            listening: endpoint,
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        format!("listening: {}", self.listening)
    }
}

/// What `listen` received, printed when it stops.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct StoppedOutput {
    v: u8,
    ledger: Location,
    bodies: u64,
    failed: u64,
    refused: u64,
    stored: u64,
    already_there: u64,
    differing: u64,
    events_not_about_a_call: EventsNotAboutACall,
    unreadable: u64,
    last_error: Option<String>,
    cut_short: bool,
}

/// The events that yielded no fact of their own.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct EventsNotAboutACall {
    other_kinds: u64,
    without_call_key: u64,
}

impl StoppedOutput {
    /// The output for what `tally` added up.
    pub(crate) fn new(location: Location, tally: &Tally) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            bodies: tally.bodies,
            failed: tally.failed,
            refused: tally.refused,
            stored: tally.received.ingest().created(),
            already_there: tally.received.ingest().same(),
            differing: tally.received.ingest().differing(),
            events_not_about_a_call: EventsNotAboutACall {
                other_kinds: tally.received.ignored().other_events(),
                without_call_key: tally.received.ignored().without_call_key(),
            },
            unreadable: tally.received.unreadable(),
            last_error: tally.last_error.clone(),
            cut_short: tally.cut_short,
        }
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!("bodies taken in by the ledger: {}", self.bodies),
            format!("bodies the ledger could not take: {}", self.failed),
            format!("requests refused: {}", self.refused),
            format!("stored: {}", self.stored),
            format!("already there: {}", self.already_there),
            format!("differing: {}", self.differing),
            format!(
                "events not about a call: {} of other kinds, {} without a call key",
                self.events_not_about_a_call.other_kinds,
                self.events_not_about_a_call.without_call_key
            ),
            format!("unreadable inputs met: {}", self.unreadable),
        ];
        if let Some(error) = &self.last_error {
            lines.push(format!("last ledger error: {error}"));
        }
        lines.push(
            if self.cut_short {
                "open connections: cut short"
            } else {
                "open connections: waited for"
            }
            .to_owned(),
        );
        lines.join("\n")
    }
}

// ---- setup ------------------------------------------------------------------

/// The sentence `setup --print` carries about what it does.
const SETUP_NOTICE: &str = "This command changes nothing: setting these is up to you. \
If you had set any of them before, restore its earlier value instead of using unset.";

/// One variable to set.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Variable {
    name: &'static str,
    value: String,
}

/// How the server of `mcp` is registered with the agent (ADR-112): the
/// fragment of a file of servers, and the command of the agent that adds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct McpServerSettings {
    /// `{"mcpServers":{"tokenprobe":{"command":…,"args":["mcp"]}}}`.
    pub(crate) settings: serde_json::Value,
    /// The command of the agent that registers the same server, as shell.
    pub(crate) add_command: String,
}

/// The result of `setup --print`.
///
/// `hook_settings` is the fragment of a settings file that names the hooks, and
/// `remove_hooks` says how to take them out again; `mcp_servers` is the
/// fragment that registers the server of `mcp`, and `mcp_add` the command that
/// does the same. What is under `command`, `settings_text` and
/// `mcp_servers_text` is how the text says them, and is not part of the
/// document.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SetupOutput {
    v: u8,
    variables: Vec<Variable>,
    export: Vec<String>,
    unset: Vec<String>,
    notice: &'static str,
    hook_settings: HookSettings,
    remove_hooks: String,
    mcp_servers: serde_json::Value,
    mcp_add: String,
    #[serde(skip)]
    command: String,
    #[serde(skip)]
    settings_text: String,
    #[serde(skip)]
    mcp_servers_text: String,
}

impl SetupOutput {
    /// The output for these variables, in this order, and these settings of the
    /// hooks, which run `command`; the shell lines are made from the variables.
    ///
    /// # Errors
    ///
    /// [`CliError::Json`]: the settings cannot be written as text.
    pub(crate) fn new(
        variables: Vec<(&'static str, String)>,
        hook_settings: HookSettings,
        command: String,
        mcp: McpServerSettings,
    ) -> Result<Self, CliError> {
        let mcp_servers_text =
            serde_json::to_string_pretty(&mcp.settings).map_err(CliError::Json)?;
        let export = variables
            .iter()
            .map(|(name, value)| format!("export {name}={value}"))
            .collect();
        let unset = variables
            .iter()
            .map(|(name, _)| format!("unset {name}"))
            .collect();
        let settings_text = serde_json::to_string_pretty(&hook_settings).map_err(CliError::Json)?;
        let events = hook_settings.events().join(", ");
        let remove_hooks = format!(
            "To remove them, delete from each of the lists of the events ({events}) under \
\"hooks\" the entry whose command is `{command}`, and keep the others."
        );
        Ok(Self {
            v: VERSION,
            variables: variables
                .into_iter()
                .map(|(name, value)| Variable { name, value })
                .collect(),
            export,
            unset,
            notice: SETUP_NOTICE,
            hook_settings,
            remove_hooks,
            mcp_servers: mcp.settings,
            mcp_add: mcp.add_command,
            command,
            settings_text,
            mcp_servers_text,
        })
    }

    /// The output as plain text, without a final line break. The lines of the
    /// variables are valid shell, and the explanations are comments to it: a line
    /// that starts with `#` is. The settings of the hooks are JSON to be merged
    /// into a settings file and are not shell, so the text as a whole is not to be
    /// pasted into one.
    pub(crate) fn text(&self) -> String {
        let command = &self.command;
        let mut lines = vec![
            format!("# {}", self.notice),
            "# To send Claude Code's events to `tokenprobe listen`, run these in the shell that starts it:"
                .to_owned(),
        ];
        lines.extend(self.export.iter().cloned());
        lines.push("# To undo it, run these in the same shell:".to_owned());
        lines.extend(self.unset.iter().cloned());
        lines.push(format!(
            "# To let `{command}` see the commits of Bash calls and keep the ids of each prompt \
submitted and of the prompt each call of Bash, Agent, SendMessage and tokenprobe's tools was made \
in, merge this into a Claude Code settings file: under \"hooks\", add each event's entry to the list \
of that event, beside the entries already there."
        ));
        lines.push(self.settings_text.clone());
        lines.push(format!("# {}", self.remove_hooks));
        lines.push(
            "# To let an agent mark work inside the prompt it is working in, register the server \
of `tokenprobe mcp` under the name `tokenprobe`, as a server of its own and not inside a plugin, \
so that its tools have the names the hooks above match: merge this into the `.mcp.json` of a \
project, beside the servers already there, or run the command after it."
                .to_owned(),
        );
        lines.push(self.mcp_servers_text.clone());
        lines.push(self.mcp_add.clone());
        lines.push(format!(
            "# For another ledger than the default, make the command `{command} --ledger \
<absolute path>`, with the option after `{HOOK}`, or set TOKENPROBE_LEDGER where Claude Code \
starts."
        ));
        lines.push(
            "# When you change from an earlier tokenprobe: first replace every tokenprobe that \
reads the ledger, then these settings, then import the transcripts again."
                .to_owned(),
        );
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use tokenprobe::domain::ids::AgentId;
    use tokenprobe::domain::prompt::OutsidePrompt;
    use tokenprobe::domain::uncounted::DamagedFile;
    use tokenprobe::domain::work::{CallWork, PlacedBy, WorkId};
    use tokenprobe::infra::claude_code::hook_settings;

    use super::call::{PlacedOutput, WorkPlaceOutput};

    use super::*;

    fn agent(id: &str) -> AgentId {
        AgentId::try_from(id).expect("valid agent id")
    }

    fn main_run() -> RunName {
        RunName(RunRef::Main)
    }

    fn agent_run(id: &str, parent: Parent) -> RunName {
        RunName(RunRef::Agent {
            id: agent(id),
            parent,
        })
    }

    fn tokens(input: u64, output: u64, cache_read: u64, cache_write: u64) -> Option<TokenValue> {
        Some(TokenValue {
            input,
            output,
            cache_read,
            cache_write,
        })
    }

    fn split(five_minutes: u64, one_hour: u64) -> Option<SplitValue> {
        Some(SplitValue {
            five_minutes,
            one_hour,
        })
    }

    fn cost(amount: &str) -> Option<CostValue> {
        Some(CostValue {
            currency: "usd",
            amount: amount.to_owned(),
        })
    }

    fn findings(tokens_differ: u64, differing_received: u64) -> FindingsOutput {
        findings_with(tokens_differ, differing_received, 0)
    }

    fn findings_with(tokens_differ: u64, differing_received: u64, copied: u64) -> FindingsOutput {
        FindingsOutput(
            FindingKind::ALL
                .into_iter()
                .map(|kind| {
                    let number = match kind {
                        FindingKind::TokensDiffer => tokens_differ,
                        FindingKind::DifferingReceived => differing_received,
                        FindingKind::Copied => copied,
                        _ => 0,
                    };
                    (kind, number)
                })
                .collect(),
        )
    }

    fn ledger(from: Source) -> Location {
        Location {
            path: Path::new("/tmp/ledger").to_path_buf(),
            from,
        }
    }

    fn fixed_report() -> ReportOutput {
        ReportOutput {
            v: 2,
            ledger: ledger(Source::Argument),
            session: None,
            calls: 3,
            findings: findings(1, 1),
            without_prompt: 1,
            seen_without_calls: SeenWithoutCallsOutput(SeenWithoutCalls::Observed {
                prompts: vec![PromptRef::new(
                    SessionId::try_from("s1").expect("valid session id"),
                    tokenprobe::domain::ids::PromptId::try_from("p1").expect("valid prompt id"),
                )],
                damaged_files: 1,
            }),
            unreadable_records: 2,
            damaged_files: DamagedFilesOutput::of(&damage(&[("prompts/v1/a.json", "cut short")])),
        }
    }

    /// No file of the ledger is damaged.
    fn no_damage() -> DamagedFilesOutput {
        DamagedFilesOutput::of(&Damaged::default())
    }

    /// These files are damaged, each `(where it is, why)`.
    fn damage(files: &[(&str, &str)]) -> Damaged {
        let mut damaged = Damaged::default();
        for (location, reason) in files {
            damaged.push(DamagedFile::new(
                (*location).to_owned(),
                (*reason).to_owned(),
            ));
        }
        damaged
    }

    fn empty_report() -> ReportOutput {
        ReportOutput {
            v: 2,
            ledger: ledger(Source::Default),
            session: Some("s1".to_owned()),
            calls: 0,
            findings: findings(0, 0),
            without_prompt: 0,
            seen_without_calls: SeenWithoutCallsOutput(SeenWithoutCalls::NotObserved {
                damaged_files: 0,
            }),
            unreadable_records: 0,
            damaged_files: no_damage(),
        }
    }

    #[test]
    fn a_report_is_one_json_document_with_these_members_in_this_order() {
        let expected = concat!(
            r#"{"v":2,"ledger":{"path":"/tmp/ledger","from":"argument"},"session":null,"calls":3,"#,
            r#""findings":{"tokens_differ":1,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":1,"copied":0},"#,
            r#""without_prompt":1,"#,
            r#""seen_without_calls":{"state":"observed","damaged_files":1,"prompts":[{"session":"s1","prompt":"p1"}]},"#,
            r#""unreadable_records":2,"damaged_files":{"count":1,"files":[{"path":"prompts/v1/a.json","reason":"cut short"}]}}"#,
        );
        assert_eq!(
            serde_json::to_string(&fixed_report()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn damaged_files_are_written_as_a_count_and_each_file_with_its_reason() {
        let damaged = damage(&[
            ("facts/v1/a.json", "cut short"),
            ("facts/v1/b.json", "not JSON"),
        ]);
        let output = DamagedFilesOutput::of(&damaged);
        assert_eq!(
            serde_json::to_string(&output).expect("serializes"),
            concat!(
                r#"{"count":2,"files":[{"path":"facts/v1/a.json","reason":"cut short"},"#,
                r#"{"path":"facts/v1/b.json","reason":"not JSON"}]}"#
            )
        );
        let mut lines = Vec::new();
        output.lines(&mut lines);
        assert_eq!(
            lines,
            [
                "damaged files: 2",
                "  facts/v1/a.json: cut short",
                "  facts/v1/b.json: not JSON"
            ]
        );
        let mut none = Vec::new();
        no_damage().lines(&mut none);
        assert_eq!(none, ["damaged files: 0"]);
    }

    #[test]
    fn a_report_with_no_submission_in_range_says_not_observed_and_not_an_empty_list() {
        let expected = concat!(
            r#"{"v":2,"ledger":{"path":"/tmp/ledger","from":"default"},"session":"s1","calls":0,"#,
            r#""findings":{"tokens_differ":0,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":0,"copied":0},"#,
            r#""without_prompt":0,"#,
            r#""seen_without_calls":{"state":"not_observed","damaged_files":0,"prompts":null},"#,
            r#""unreadable_records":0,"damaged_files":{"count":0,"files":[]}}"#,
        );
        assert_eq!(
            serde_json::to_string(&empty_report()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn an_agent_started_by_an_agent_names_its_parent() {
        let run = agent_run("a2", Parent::Agent(agent("a1")));
        assert_eq!(
            serde_json::to_string(&run).expect("serializes"),
            r#"{"kind":"agent","id":"a2","parent":{"kind":"agent","id":"a1"}}"#
        );
        assert_eq!(run.text(), "agent a2, started by agent a1");
    }

    #[test]
    fn a_report_as_text_is_these_labelled_lines() {
        let expected = "\
ledger: /tmp/ledger (from argument)
session: all
calls: 3
findings:
  event and transcript tokens differ: 1
  a differing observation was set apart: 1
calls without a prompt id: 1
submitted with no call in the ledger: observed, 1 of the submissions seen (damaged prompt files: 1)
  prompt p1 (session s1)
unreadable records: 2
damaged files: 1
  prompts/v1/a.json: cut short";
        assert_eq!(fixed_report().text(), expected);
        let expected = "\
ledger: /tmp/ledger (from default)
session: s1
calls: 0
findings: no findings
calls without a prompt id: 0
submitted with no call in the ledger: not_observed, no prompt submission in range (damaged prompt files: 0)
unreadable records: 0
damaged files: 0";
        assert_eq!(empty_report().text(), expected);
    }

    fn fixed_import() -> ImportOutput {
        ImportOutput {
            v: 1,
            ledger: Location {
                path: PathBuf::from("/tmp/ledger"),
                from: Source::Environment,
            },
            stored: 4,
            already_there: 1,
            differing: 2,
            unreadable: 3,
            unreadable_records: 2,
            incomplete_lines: 1,
            files_gone: 2,
            facts_without_prompt: 5,
            lines_not_about_a_call: LinesNotAboutACall {
                other_kinds: 7,
                without_call_key: 8,
                error_responses: 6,
                repeated: 9,
            },
        }
    }

    #[test]
    fn an_import_is_one_json_document_with_these_members_in_this_order() {
        let expected = concat!(
            r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"environment"},"#,
            r#""stored":4,"already_there":1,"differing":2,"unreadable":3,"unreadable_records":2,"#,
            r#""incomplete_lines":1,"files_gone":2,"facts_without_prompt":5,"#,
            r#""lines_not_about_a_call":{"other_kinds":7,"without_call_key":8,"error_responses":6,"repeated":9}}"#,
        );
        assert_eq!(
            serde_json::to_string(&fixed_import()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn an_import_as_text_is_these_labelled_lines() {
        let expected = "\
ledger: /tmp/ledger (from environment)
stored: 4
already there: 1
differing: 2
unreadable inputs met: 3
unreadable records in the ledger: 2
last lines without a line break, left for a later import: 1
files gone before they were read: 2
facts without a prompt id: 5
lines not about a call: 7 of other kinds, 8 without a call key, 6 error responses, 9 repeated";
        assert_eq!(fixed_import().text(), expected);
    }

    fn token_value(input: u64, output: u64, cache_read: u64, cache_write: u64) -> TokenValue {
        tokens(input, output, cache_read, cache_write).expect("a value")
    }

    fn sessions_of(texts: &[&str]) -> tokenprobe::domain::nonempty::NonEmpty<SessionId> {
        tokenprobe::domain::nonempty::NonEmpty::new(
            texts
                .iter()
                .map(|text| SessionId::try_from(*text).expect("valid session id"))
                .collect(),
        )
        .expect("one session")
    }

    fn listed_call(
        request_id: &str,
        session: &str,
        presence: ObservedBy,
        standing: Standing,
        reasons: Vec<FindingOutput>,
    ) -> CallOutput {
        CallOutput {
            request_id: request_id.to_owned(),
            session: session.to_owned(),
            run: main_run(),
            presence: PresenceName(presence),
            standing: StandingName(standing),
            // No event for a call only the transcript saw, and an event that
            // states no kind otherwise.
            kind: KindName(match presence {
                ObservedBy::TranscriptOnly => CallKind::NoEvent,
                ObservedBy::EventOnly | ObservedBy::Both => CallKind::Event(EventKind::NotStated),
            }),
            tokens_absent: None,
            reasons,
        }
    }

    fn with_kind(mut call: CallOutput, kind: EventKind) -> CallOutput {
        call.kind = KindName(CallKind::Event(kind));
        call
    }

    fn example_source() -> KindSourceOutput {
        KindSourceOutput {
            adapter: AdapterOutput {
                name: "example-adapter".to_owned(),
                version: "0.0.0".to_owned(),
            },
            measured_with: "example-provider 1.2.3".to_owned(),
        }
    }

    fn fixed_reconcile() -> ReconcileOutput {
        let mut ambiguous = listed_call(
            "r3",
            "s1",
            ObservedBy::TranscriptOnly,
            Standing::Disagrees,
            vec![FindingOutput::SeveralTranscriptObservations { count: 2 }],
        );
        ambiguous.tokens_absent = Some(AbsentName(AbsentReason::AmbiguousTranscript));
        let mut differs = listed_call(
            "r4",
            "s2",
            ObservedBy::Both,
            Standing::Disagrees,
            vec![FindingOutput::TokensDiffer {
                event: token_value(1, 2, 3, 4),
                transcript: token_value(5, 2, 3, 4),
            }],
        );
        differs.run = agent_run("a1", Parent::Main);
        ReconcileOutput {
            v: 1,
            ledger: ledger(Source::Argument),
            session: None,
            kind_sources: vec![example_source()],
            calls: 8,
            standings: StandingsOutput(Standing::ALL.into_iter().zip([1, 2, 1, 1, 1, 2]).collect()),
            comparable: 7,
            comparable_agreement: Some(RatioOutput {
                numerator: 3,
                denominator: 7,
            }),
            findings: findings_with(1, 0, 2),
            unreadable_records: 2,
            damaged_files: DamagedFilesOutput::of(&damage(&[("facts/v1/ab/f.json", "cut short")])),
            not_agreeing: vec![
                with_kind(
                    listed_call(
                        "r1",
                        "s1",
                        ObservedBy::EventOnly,
                        Standing::MissingFromRecord,
                        Vec::new(),
                    ),
                    EventKind::Unlisted(KindLabel::new("example-kind")),
                ),
                listed_call(
                    "r2",
                    "s1",
                    ObservedBy::TranscriptOnly,
                    Standing::MissingFromEvents,
                    Vec::new(),
                ),
                ambiguous,
                differs,
            ],
            noted: vec![
                with_kind(
                    listed_call(
                        "r5",
                        "s1",
                        ObservedBy::Both,
                        Standing::AgreesMarked,
                        vec![FindingOutput::Copied {
                            same: SameResponse::CopiedInto(sessions_of(&["sb"])),
                        }],
                    ),
                    EventKind::Unlisted(KindLabel::new("example-kind")),
                ),
                listed_call(
                    "r6",
                    "s1",
                    ObservedBy::Both,
                    Standing::AgreesMarked,
                    vec![FindingOutput::Copied {
                        same: SameResponse::AlsoIn(sessions_of(&["sb", "sc"])),
                    }],
                ),
                with_kind(
                    listed_call(
                        "r7",
                        "s1",
                        ObservedBy::EventOnly,
                        Standing::OutsideRecord,
                        Vec::new(),
                    ),
                    EventKind::Unrecorded(KindLabel::new("example-upkeep")),
                ),
            ],
        }
    }

    fn empty_reconcile() -> ReconcileOutput {
        ReconcileOutput {
            v: 1,
            ledger: ledger(Source::Default),
            session: Some("s1".to_owned()),
            kind_sources: vec![example_source()],
            calls: 0,
            standings: StandingsOutput(Standing::ALL.into_iter().map(|s| (s, 0)).collect()),
            comparable: 0,
            comparable_agreement: None,
            findings: findings(0, 0),
            unreadable_records: 0,
            damaged_files: no_damage(),
            not_agreeing: Vec::new(),
            noted: Vec::new(),
        }
    }

    #[test]
    fn a_reconciliation_is_one_json_document_with_these_members_in_this_order() {
        let expected = concat!(
            r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"argument"},"session":null,"#,
            r#""kind_sources":[{"adapter":{"name":"example-adapter","version":"0.0.0"},"measured_with":"example-provider 1.2.3"}],"#,
            r#""calls":8,"agreeing":1,"agreeing_marked":2,"outside_record":1,"missing_from_record":1,"#,
            r#""missing_from_events":1,"in_disagreement":2,"#,
            r#""comparable":7,"comparable_agreement":{"numerator":3,"denominator":7},"#,
            r#""findings":{"tokens_differ":1,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":0,"copied":2},"#,
            r#""unreadable_records":2,"#,
            r#""damaged_files":{"count":1,"files":[{"path":"facts/v1/ab/f.json","reason":"cut short"}]},"#,
            r#""not_agreeing":[{"request_id":"r1","session":"s1","run":{"kind":"main"},"presence":"event_only","standing":"missing_from_record","kind":{"state":"unlisted","label":"example-kind"},"tokens_absent":null,"reasons":[]},"#,
            r#"{"request_id":"r2","session":"s1","run":{"kind":"main"},"presence":"transcript_only","standing":"missing_from_events","kind":{"state":"no_event"},"tokens_absent":null,"reasons":[]},"#,
            r#"{"request_id":"r3","session":"s1","run":{"kind":"main"},"presence":"transcript_only","standing":"in_disagreement","kind":{"state":"no_event"},"tokens_absent":"ambiguous_transcript","reasons":[{"kind":"several_transcript_observations","count":2}]},"#,
            r#"{"request_id":"r4","session":"s2","run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"presence":"both","standing":"in_disagreement","kind":{"state":"not_stated"},"tokens_absent":null,"#,
            r#""reasons":[{"kind":"tokens_differ","#,
            r#""event":{"input":1,"output":2,"cache_read":3,"cache_write":4},"#,
            r#""transcript":{"input":5,"output":2,"cache_read":3,"cache_write":4}}]}],"#,
            r#""noted":[{"request_id":"r5","session":"s1","run":{"kind":"main"},"presence":"both","standing":"agreeing_marked","kind":{"state":"unlisted","label":"example-kind"},"tokens_absent":null,"reasons":[{"kind":"copied","direction":"from_event","sessions":["sb"]}]},"#,
            r#"{"request_id":"r6","session":"s1","run":{"kind":"main"},"presence":"both","standing":"agreeing_marked","kind":{"state":"not_stated"},"tokens_absent":null,"reasons":[{"kind":"copied","direction":"unknown","sessions":["sb","sc"]}]},"#,
            r#"{"request_id":"r7","session":"s1","run":{"kind":"main"},"presence":"event_only","standing":"outside_record","kind":{"state":"unrecorded","label":"example-upkeep"},"tokens_absent":null,"reasons":[]}]}"#,
        );
        assert_eq!(
            serde_json::to_string(&fixed_reconcile()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_reconciliation_of_no_calls_has_a_null_agreement_and_the_members_stay() {
        let expected = concat!(
            r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"default"},"session":"s1","#,
            r#""kind_sources":[{"adapter":{"name":"example-adapter","version":"0.0.0"},"measured_with":"example-provider 1.2.3"}],"#,
            r#""calls":0,"agreeing":0,"agreeing_marked":0,"outside_record":0,"missing_from_record":0,"#,
            r#""missing_from_events":0,"in_disagreement":0,"#,
            r#""comparable":0,"comparable_agreement":null,"#,
            r#""findings":{"tokens_differ":0,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":0,"copied":0},"#,
            r#""unreadable_records":0,"damaged_files":{"count":0,"files":[]},"not_agreeing":[],"noted":[]}"#,
        );
        assert_eq!(
            serde_json::to_string(&empty_reconcile()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_copy_is_written_with_its_direction_and_the_other_sessions_and_says_it_in_words() {
        let from_event = FindingOutput::Copied {
            same: SameResponse::CopiedInto(sessions_of(&["sb"])),
        };
        assert_eq!(
            serde_json::to_string(&from_event).expect("serializes"),
            r#"{"kind":"copied","direction":"from_event","sessions":["sb"]}"#
        );
        assert_eq!(
            from_event.text(),
            "copied into the record of session sb; the event names the session it came from"
        );
        let unknown = FindingOutput::Copied {
            same: SameResponse::AlsoIn(sessions_of(&["sb", "sc"])),
        };
        assert_eq!(
            serde_json::to_string(&unknown).expect("serializes"),
            r#"{"kind":"copied","direction":"unknown","sessions":["sb","sc"]}"#
        );
        assert_eq!(
            unknown.text(),
            "the same response is also in the records of sessions sb, sc"
        );
        let one = FindingOutput::Copied {
            same: SameResponse::AlsoIn(sessions_of(&["sb"])),
        };
        assert_eq!(
            one.text(),
            "the same response is also in the record of session sb"
        );
        // A copy tells something about the call and is a note; a finding that
        // points to a disagreement is a reason.
        assert_eq!(from_event.introduction(), "note");
        assert_eq!(FindingOutput::SplitMismatch.introduction(), "reason");
        assert_eq!(FindingOutput::DifferingReceived.introduction(), "reason");
    }

    #[test]
    fn a_kind_is_written_as_its_state_with_the_providers_label_when_there_is_one() {
        let cases = [
            (
                CallKind::NoEvent,
                r#"{"state":"no_event"}"#,
                "none (no event)",
            ),
            (
                CallKind::Event(EventKind::NotStated),
                r#"{"state":"not_stated"}"#,
                "not stated",
            ),
            (
                CallKind::Event(EventKind::Unrecorded(KindLabel::new("a:b"))),
                r#"{"state":"unrecorded","label":"a:b"}"#,
                "a:b (not carried by the record)",
            ),
            (
                CallKind::Event(EventKind::Unlisted(KindLabel::new("a:b"))),
                r#"{"state":"unlisted","label":"a:b"}"#,
                "a:b (not listed as outside the record)",
            ),
            (
                CallKind::Event(EventKind::Unlisted(KindLabel::new(""))),
                r#"{"state":"unlisted","label":""}"#,
                "\"\" (not listed as outside the record)",
            ),
        ];
        for (kind, json, words) in cases {
            let written = KindName(kind);
            assert_eq!(serde_json::to_string(&written).expect("serializes"), json);
            assert_eq!(written.words(), words);
        }
    }

    #[test]
    fn the_findings_that_carry_values_or_none_are_written_by_kind() {
        let split = FindingOutput::SplitDiffers {
            event: SplitValue {
                five_minutes: 1,
                one_hour: 1,
            },
            transcript: SplitValue {
                five_minutes: 2,
                one_hour: 0,
            },
        };
        assert_eq!(
            serde_json::to_string(&split).expect("serializes"),
            r#"{"kind":"split_differs","event":{"five_minutes":1,"one_hour":1},"transcript":{"five_minutes":2,"one_hour":0}}"#
        );
        assert_eq!(
            split.text(),
            "event and transcript cache write splits differ: event 5 minutes 1, 1 hour 1; transcript 5 minutes 2, 1 hour 0"
        );
        let several = FindingOutput::SeveralTranscriptObservations { count: 2 };
        assert_eq!(
            serde_json::to_string(&several).expect("serializes"),
            r#"{"kind":"several_transcript_observations","count":2}"#
        );
        let fields = FindingOutput::FieldsDiffer {
            fields: vec!["session", "model"],
        };
        assert_eq!(
            serde_json::to_string(&fields).expect("serializes"),
            r#"{"kind":"fields_differ","fields":["session","model"]}"#
        );
        assert_eq!(
            fields.text(),
            "observations disagree about fields: session, model"
        );
        assert_eq!(
            serde_json::to_string(&FindingOutput::SplitMismatch).expect("serializes"),
            r#"{"kind":"split_mismatch"}"#
        );
        assert_eq!(
            serde_json::to_string(&FindingOutput::DifferingReceived).expect("serializes"),
            r#"{"kind":"differing_received"}"#
        );
    }

    #[test]
    fn a_reconciliation_as_text_is_these_labelled_lines() {
        let expected = "\
ledger: /tmp/ledger (from argument)
session: all
call kinds read by: example-adapter 0.0.0 (measured with example-provider 1.2.3)
calls: 8
agreeing: 1
agreeing with marks: 2
outside the record: 1
missing from the record: 1
missing from the events: 1
in disagreement: 2
agreement of comparable calls: 3 of 7
findings:
  event and transcript tokens differ: 1
  the same response is in another session's record: 2
unreadable records: 2
damaged files: 1
  facts/v1/ab/f.json: cut short
calls that do not agree:
call: r1
  session: s1
  run: main
  seen by: event only
  standing: missing from the record
  kind: example-kind (not listed as outside the record)
call: r2
  session: s1
  run: main
  seen by: transcript only
  standing: missing from the events
  kind: none (no event)
call: r3
  session: s1
  run: main
  seen by: transcript only
  standing: in disagreement
  kind: none (no event)
  tokens: absent (several transcript observations disagree)
  reason: several transcript observations: 2
call: r4
  session: s2
  run: agent a1, started by main
  seen by: event and transcript
  standing: in disagreement
  kind: not stated
  reason: event and transcript tokens differ: event input 1, output 2, cache read 3, cache write 4; transcript input 5, output 2, cache read 3, cache write 4
calls noted:
call: r5
  session: s1
  run: main
  seen by: event and transcript
  standing: agreeing with marks
  kind: example-kind (not listed as outside the record)
  note: copied into the record of session sb; the event names the session it came from
call: r6
  session: s1
  run: main
  seen by: event and transcript
  standing: agreeing with marks
  kind: not stated
  note: the same response is also in the records of sessions sb, sc
call: r7
  session: s1
  run: main
  seen by: event only
  standing: outside the record
  kind: example-upkeep (not carried by the record)";
        assert_eq!(fixed_reconcile().text(), expected);
    }

    #[test]
    fn a_reconciliation_of_no_calls_says_no_calls() {
        let expected = "\
ledger: /tmp/ledger (from default)
session: s1
call kinds read by: example-adapter 0.0.0 (measured with example-provider 1.2.3)
calls: 0
agreeing: 0
agreeing with marks: 0
outside the record: 0
missing from the record: 0
missing from the events: 0
in disagreement: 0
agreement of comparable calls: no calls
findings: no findings
unreadable records: 0
damaged files: 0
calls that do not agree: none
calls noted: none";
        assert_eq!(empty_reconcile().text(), expected);
    }

    fn fixed_stop() -> StoppedOutput {
        StoppedOutput::new(
            Location {
                path: PathBuf::from("/tmp/ledger"),
                from: Source::Argument,
            },
            // The sums of the core's reports are zero here: what they hold is
            // checked by the tests that run the program.
            &Tally {
                bodies: 2,
                failed: 1,
                refused: 3,
                last_error: Some("a delivery of events cannot be received: x".to_owned()),
                cut_short: true,
                ..Tally::default()
            },
        )
    }

    #[test]
    fn what_listen_says_is_one_json_document_each_with_these_members() {
        assert_eq!(
            serde_json::to_string(&ListeningOutput::new("http://127.0.0.1:9".to_owned()))
                .expect("serializes"),
            r#"{"v":1,"listening":"http://127.0.0.1:9"}"#
        );
        assert_eq!(
            serde_json::to_string(&fixed_stop()).expect("serializes"),
            concat!(
                r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"argument"},"#,
                r#""bodies":2,"failed":1,"refused":3,"stored":0,"already_there":0,"differing":0,"#,
                r#""events_not_about_a_call":{"other_kinds":0,"without_call_key":0},"#,
                r#""unreadable":0,"last_error":"a delivery of events cannot be received: x","#,
                r#""cut_short":true}"#,
            )
        );
    }

    #[test]
    fn what_listen_says_as_text_is_these_labelled_lines() {
        assert_eq!(
            ListeningOutput::new("http://127.0.0.1:9".to_owned()).text(),
            "listening: http://127.0.0.1:9"
        );
        let expected = "\
ledger: /tmp/ledger (from argument)
bodies taken in by the ledger: 2
bodies the ledger could not take: 1
requests refused: 3
stored: 0
already there: 0
differing: 0
events not about a call: 0 of other kinds, 0 without a call key
unreadable inputs met: 0
last ledger error: a delivery of events cannot be received: x
open connections: cut short";
        assert_eq!(fixed_stop().text(), expected);
    }

    // ---- export -----------------------------------------------------------------

    fn present<T>(value: T) -> Observed<T> {
        Observed {
            value: Some(value),
            absent_reason: None,
        }
    }

    fn missing<T>(reason: AbsentReason) -> Observed<T> {
        Observed {
            value: None,
            absent_reason: Some(AbsentName(reason)),
        }
    }

    fn a_call_with_every_value() -> ExportCall {
        ExportCall::assemble(CallValues {
            identity: CallIdentity::new("req_ex01", "s1", main_run()),
            origin: CallOrigin::new(
                "example-model-small",
                present(Moment::of(Timestamp::from_unix_nanos(
                    1_767_225_600_000_000_000,
                ))),
            ),
            prompt: CallPrompt::new(
                present("p1".to_owned()),
                WorkPlaceOutput::of(CallWork::In {
                    work: &WorkId::try_from("issue-151").expect("valid work id"),
                    by: PlacedBy::Stamp,
                }),
                PlacedOutput::own_prompt("p1"),
            ),
            presence: CallPresence::new(PresenceName(ObservedBy::Both)),
            measures: CallMeasures::new(
                Observed {
                    value: tokens(10, 20, 300, 40),
                    absent_reason: None,
                },
                Observed {
                    value: split(40, 0),
                    absent_reason: None,
                },
                Observed {
                    value: cost("0.000123"),
                    absent_reason: None,
                },
                Vec::new(),
            ),
        })
    }

    fn a_call_with_absent_values() -> ExportCall {
        ExportCall::assemble(CallValues {
            identity: CallIdentity::new(
                "req_ex02",
                "s2",
                agent_run("a1", Parent::Agent(agent("a0"))),
            ),
            origin: CallOrigin::new("example-model-large", missing(AbsentReason::NotCarried)),
            prompt: CallPrompt::new(
                missing(AbsentReason::NotCarried),
                WorkPlaceOutput::of(CallWork::NoPrompt(OutsidePrompt::TranscriptCarriedNone)),
                PlacedOutput::no_prompt(),
            ),
            presence: CallPresence::new(PresenceName(ObservedBy::TranscriptOnly)),
            measures: CallMeasures::new(
                missing(AbsentReason::AmbiguousTranscript),
                missing(AbsentReason::AmbiguousTranscript),
                missing(AbsentReason::NotCarried),
                vec![FindingOutput::SeveralTranscriptObservations { count: 2 }],
            ),
        })
    }

    #[test]
    fn the_header_of_an_export_says_the_version_the_form_the_tokens_the_times_and_the_cost() {
        let conventions = concat!(
            r#""conventions":{"input":"excludes cache reads and cache writes","#,
            r#""time":"RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one","#,
            r#""work":"where the call stands on the axis of work, one of three: `groups`, with `work`, the id of the piece of work the call's place names (the last work placement of the call, else the last work placement of the prompt the call's route reached, else that prompt's place by its stamp and by the marks of tokenprobe's tools that reach it), `tie` (`record` or `estimate`), `by`, what put it there (`stamp`, `tool_mark` or `placement`), and for a placement its `basis` (estimate, stated or test; only estimate gives the tie `estimate`); `outside`, with the `reason` that prompt is in none (stamped_none, sources_disagree, marks_disagree, stamp_undecided, stamp_missing, submission_not_seen), or the `reason` the route of a call of a subagent's run reached no prompt (run_start_not_seen, run_start_not_carried, run_start_disputed, run_start_loops, tool_call_not_seen, tie_disputed, tool_use_disputed, tool_call_run_disagrees, tool_call_prompt_not_carried, tool_call_prompt_unreadable, tool_call_prompts_disagree, instruction_not_seen, instruction_disputed, instruction_prompt_not_carried, instruction_not_confirmed, instruction_from_run, instruction_not_reached, instruction_opening_not_unique), or the `reason` placed_none, with the `basis` of the work placement that put the call in no work, or placement_broken, with the `subject` (call or prompt) whose work placements are not one chain; or `no_prompt`, for a call placed as a call of the main run (one of the main run, or a response of it copied into a subagent's file), with the `reason` that says which of the event and the transcript carried no prompt id (event_carried_none, transcript_carried_none, event_carried_none_transcript_not_read)","#,
            r#""placed":"the route the call was placed through: a call of the main run, and a response of it copied into a subagent's file, by its own prompt id, a call of a subagent's run by the instruction it answers; `steps`, the runs the route went up, each a `start` (the run answered its opening instruction: `started_by`, the tool call that started it, made in the run `started_in`) or a `copied` (a response of the run `starter` copied into the run's file); `end`, where the route ended: `own_prompt`, `no_prompt`, `tool_call` (a tool call of the main run, `reached_through`, whose records named the prompt: `prompt_from` hook, transcript or both), `instruction` (a later instruction of the main run, sent by its tool calls `instructed_by`) or `stopped` (`stopped_at`, the run or tool call it stopped at, the sending run for instruction_from_run; the reason is `work.reason`, or `late.base.reason` when a work placement holds); `prompt`, the prompt the route reached, which the line's `prompt`, the id the call carried, can differ from; `marks`, the marks of tokenprobe's tools that reach the prompt the route reached, each with the id of the tool `call` that made it, what it `says` and the `work` it names (null for a stop), empty when the route reached no prompt; `late`, the work placements that hold over the place, null when none does: the `subject` (call or prompt) of the one that holds, its `method`, `writer`, `batch`, `key` and `placed_at`, the time it was received, or, when they are not one chain, the `subject` and how (`broken`: branch, unreached or unread), each with `base`, the place without work placements, written as `work` is; a member that does not apply is null"},"#,
        );
        let without = ExportHeader::new(Source::Argument, None);
        assert_eq!(
            serde_json::to_string(&without).expect("serializes"),
            [
                r#"{"v":2,"kind":"header","format":"tokenprobe.calls","#,
                r#""ledger":{"from":"argument"},"session":null,"#,
                conventions,
                r#""cost":{"notice":"The reported cost is not a bill."}}"#,
            ]
            .concat()
        );
        let session = SessionId::try_from("s1").expect("valid session id");
        let with = ExportHeader::new(Source::Environment, Some(&session));
        assert_eq!(
            serde_json::to_string(&with).expect("serializes"),
            [
                r#"{"v":2,"kind":"header","format":"tokenprobe.calls","#,
                r#""ledger":{"from":"environment"},"session":"s1","#,
                conventions,
                r#""cost":{"notice":"The reported cost is not a bill."}}"#,
            ]
            .concat()
        );
    }

    #[test]
    fn a_call_of_an_export_has_these_members_in_this_order() {
        let expected = concat!(
            r#"{"kind":"call","request_id":"req_ex01","session":"s1","run":{"kind":"main"},"#,
            r#""model":"example-model-small","#,
            r#""occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},"#,
            r#""prompt":{"value":"p1","absent_reason":null},"#,
            r#""work":{"part":"groups","work":"issue-151","tie":"record","by":"stamp"},"#,
            r#""placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"#,
            r#""presence":"both","#,
            r#""tokens":{"value":{"input":10,"output":20,"cache_read":300,"cache_write":40},"absent_reason":null},"#,
            r#""cache_write_split":{"value":{"five_minutes":40,"one_hour":0},"absent_reason":null},"#,
            r#""reported_cost":{"value":{"currency":"usd","amount":"0.000123"},"absent_reason":null},"#,
            r#""marks":[]}"#,
        );
        assert_eq!(
            serde_json::to_string(&a_call_with_every_value()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_value_that_is_absent_is_null_with_its_reason_and_never_0() {
        let expected = concat!(
            r#"{"kind":"call","request_id":"req_ex02","session":"s2","#,
            r#""run":{"kind":"agent","id":"a1","parent":{"kind":"agent","id":"a0"}},"#,
            r#""model":"example-model-large","#,
            r#""occurred_at":{"value":null,"absent_reason":"not_carried"},"#,
            r#""prompt":{"value":null,"absent_reason":"not_carried"},"#,
            r#""work":{"part":"no_prompt","reason":"transcript_carried_none"},"#,
            r#""placed":{"steps":[],"end":"no_prompt","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"#,
            r#""presence":"transcript_only","#,
            r#""tokens":{"value":null,"absent_reason":"ambiguous_transcript"},"#,
            r#""cache_write_split":{"value":null,"absent_reason":"ambiguous_transcript"},"#,
            r#""reported_cost":{"value":null,"absent_reason":"not_carried"},"#,
            r#""marks":[{"kind":"several_transcript_observations","count":2}]}"#,
        );
        assert_eq!(
            serde_json::to_string(&a_call_with_absent_values()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_measured_is_turned_into_the_pair_of_a_value_and_a_reason() {
        let present_time = Measured::Present(Timestamp::from_unix_nanos(1_767_225_600_000_000_000));
        let absent_time: Measured<Timestamp> = Measured::Absent(AbsentReason::NotCarried);
        let absent = Observed::from_measured(&absent_time, |at| at.as_unix_nanos());
        assert_eq!(absent.value, None);
        assert_eq!(
            absent.absent_reason,
            Some(AbsentName::of(AbsentReason::NotCarried))
        );
        let present = Observed::from_measured(&present_time, |at| at.as_unix_nanos());
        assert_eq!(present.value, Some(1_767_225_600_000_000_000));
        assert_eq!(present.absent_reason, None);
    }

    /// A call that only an event observed, at `nanos`, as the core makes one.
    fn a_call_at(nanos: i64) -> Call {
        use tokenprobe::app::ports::IdSource;
        use tokenprobe::domain::attributes::Attributes;
        use tokenprobe::domain::call::{Calls, Received};
        use tokenprobe::domain::ids::{ModelId, RequestId};
        use tokenprobe::domain::observation::{Fact, Observation, ObservationKey};
        use tokenprobe::infra::ids::UuidV7Ids;
        let fact = Fact::new(
            ObservationKey::Event(RequestId::try_from("req_ex03").expect("valid")),
            SessionId::try_from("s1").expect("valid session id"),
            RunRef::Main,
            Measured::Absent(AbsentReason::NotCarried),
            ModelId::try_from("example-model-small").expect("valid"),
            Measured::Present(Timestamp::from_unix_nanos(nanos)),
            TokenCounts::new(1, 1, 1, 1),
            Measured::Absent(AbsentReason::NotCarried),
            Measured::Absent(AbsentReason::NotCarried),
            Attributes::new(Vec::new()).expect("no name"),
        );
        let observation = Observation::new(UuidV7Ids.next(), fact);
        let calls = Calls::from_evidence(
            vec![Received::new(observation, |_| EventKind::NotStated)],
            Vec::new(),
        )
        .expect("one call");
        calls.iter().next().expect("the call").clone()
    }

    #[test]
    fn the_time_of_a_call_of_an_export_is_rfc_3339_with_every_nanosecond_it_has() {
        use tokenprobe::domain::instruction::CallInstructions;
        use tokenprobe::domain::place::PlaceFacts;
        use tokenprobe::domain::placement::Placements;
        use tokenprobe::domain::prompt::Submissions;
        use tokenprobe::domain::tie::{RunStarts, ToolCallRecords};
        use tokenprobe::domain::uncounted::Damaged;
        use tokenprobe::domain::work::Stamps;
        let facts = PlaceFacts::new(
            Submissions::new(Vec::new()),
            Stamps::new(Vec::new()),
            ToolCallRecords::default(),
            RunStarts::default(),
            CallInstructions::default(),
            Placements::default(),
            tokenprobe::domain::place::ToolMarks::default(),
            Damaged::default(),
        );
        let line = |nanos| {
            let call = a_call_at(nanos);
            serde_json::to_value(ExportCall::of(&call, &facts.place_of(&call))).expect("serializes")
        };
        assert_eq!(
            line(1_767_225_600_000_000_001)["occurred_at"]["value"],
            "2026-01-01T00:00:00.000000001Z"
        );
        assert_eq!(
            line(1_767_225_600_000_000_000)["occurred_at"]["value"],
            "2026-01-01T00:00:00Z"
        );
    }

    #[test]
    fn a_moment_is_written_as_time_text_writes_it() {
        for (nanos, text) in [
            (1_700_000_000_000_000_000, "2023-11-14T22:13:20Z"),
            (1_700_000_000_000_000_001, "2023-11-14T22:13:20.000000001Z"),
            (1_700_000_000_500_000_000, "2023-11-14T22:13:20.5Z"),
            (-1, "1969-12-31T23:59:59.999999999Z"),
        ] {
            let at = Timestamp::from_unix_nanos(nanos);
            assert_eq!(time_text(at), text);
            assert_eq!(Moment::of(at).to_string(), time_text(at));
            assert_eq!(
                serde_json::to_string(&Moment::of(at)).expect("serializes"),
                serde_json::to_string(&time_text(at)).expect("serializes")
            );
        }
    }

    #[test]
    fn a_time_convention_is_the_time_of_the_export_header() {
        let convention = serde_json::to_value(TimeConvention::new()).expect("serializes");
        let conventions = serde_json::to_value(Conventions::of_calls()).expect("serializes");
        assert_eq!(convention["time"], conventions["time"]);
        assert_eq!(convention.as_object().expect("an object").len(), 1);
    }

    #[test]
    fn the_end_of_an_export_counts_its_calls() {
        let none = Damaged::default();
        assert_eq!(
            serde_json::to_string(&ExportEnd::new(0, &none, &none)).expect("serializes"),
            concat!(
                r#"{"kind":"end","calls":0,"damaged_files":{"count":0,"files":[]},"#,
                r#""place_damaged_files":{"count":0,"files":[]}}"#
            )
        );
        assert_eq!(
            serde_json::to_string(&ExportEnd::new(10_000, &none, &none)).expect("serializes"),
            concat!(
                r#"{"kind":"end","calls":10000,"damaged_files":{"count":0,"files":[]},"#,
                r#""place_damaged_files":{"count":0,"files":[]}}"#
            )
        );
        assert_eq!(
            serde_json::to_string(&ExportEnd::new(
                3,
                &damage(&[("facts/v1/ab/f.json", "cut short")]),
                &none,
            ))
            .expect("serializes"),
            concat!(
                r#"{"kind":"end","calls":3,"damaged_files":{"count":1,"#,
                r#""files":[{"path":"facts/v1/ab/f.json","reason":"cut short"}]},"#,
                r#""place_damaged_files":{"count":0,"files":[]}}"#
            )
        );
        // A stamp file that cannot be read is apart from the facts' files.
        assert_eq!(
            serde_json::to_string(&ExportEnd::new(
                3,
                &none,
                &damage(&[("stamps/v1/ab/s.json", "cut short")]),
            ))
            .expect("serializes"),
            concat!(
                r#"{"kind":"end","calls":3,"damaged_files":{"count":0,"files":[]},"#,
                r#""place_damaged_files":{"count":1,"#,
                r#""files":[{"path":"stamps/v1/ab/s.json","reason":"cut short"}]}}"#
            )
        );
    }

    #[test]
    fn setup_shows_the_export_lines_the_undo_lines_the_hooks_and_that_it_changes_nothing() {
        let output = SetupOutput::new(
            vec![("A", "1".to_owned()), ("B", "x/y".to_owned())],
            hook_settings("tokenprobe hook", 10),
            "tokenprobe hook".to_owned(),
            McpServerSettings {
                settings: serde_json::json!({"mcpServers": {"tokenprobe": {"command": "tokenprobe", "args": ["mcp"]}}}),
                add_command: "claude mcp add --scope user tokenprobe -- tokenprobe mcp".to_owned(),
            },
        )
        .expect("made");
        // Before a tool call the hook also ties the tools that start a subagent
        // and send it a message (ADR-109); after one, only Bash.
        let before_entry = r#"[
      {
        "matcher": "Bash|Agent|SendMessage|mcp__tokenprobe__work_start|mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop",
        "hooks": [
          {
            "type": "command",
            "command": "tokenprobe hook",
            "timeout": 10
          }
        ]
      }
    ]"#;
        let entry = r#"[
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "tokenprobe hook",
            "timeout": 10
          }
        ]
      }
    ]"#;
        // The event of a prompt is of no tool: its entry has no matcher.
        let prompt_entry = r#"[
      {
        "hooks": [
          {
            "type": "command",
            "command": "tokenprobe hook",
            "timeout": 10
          }
        ]
      }
    ]"#;
        let expected = format!(
            "\
# This command changes nothing: setting these is up to you. If you had set any of them before, restore its earlier value instead of using unset.
# To send Claude Code's events to `tokenprobe listen`, run these in the shell that starts it:
export A=1
export B=x/y
# To undo it, run these in the same shell:
unset A
unset B
# To let `tokenprobe hook` see the commits of Bash calls and keep the ids of each prompt submitted and of the prompt each call of Bash, Agent, SendMessage and tokenprobe's tools was made in, merge this into a Claude Code settings file: under \"hooks\", add each event's entry to the list of that event, beside the entries already there.
{{
  \"hooks\": {{
    \"PreToolUse\": {before_entry},
    \"PostToolUse\": {entry},
    \"PostToolUseFailure\": {entry},
    \"UserPromptSubmit\": {prompt_entry}
  }}
}}
# To remove them, delete from each of the lists of the events (PreToolUse, PostToolUse, PostToolUseFailure, UserPromptSubmit) under \"hooks\" the entry whose command is `tokenprobe hook`, and keep the others.
# To let an agent mark work inside the prompt it is working in, register the server of `tokenprobe mcp` under the name `tokenprobe`, as a server of its own and not inside a plugin, so that its tools have the names the hooks above match: merge this into the `.mcp.json` of a project, beside the servers already there, or run the command after it.
{{
  \"mcpServers\": {{
    \"tokenprobe\": {{
      \"args\": [
        \"mcp\"
      ],
      \"command\": \"tokenprobe\"
    }}
  }}
}}
claude mcp add --scope user tokenprobe -- tokenprobe mcp
# For another ledger than the default, make the command `tokenprobe hook --ledger <absolute path>`, with the option after `hook`, or set TOKENPROBE_LEDGER where Claude Code starts.
# When you change from an earlier tokenprobe: first replace every tokenprobe that reads the ledger, then these settings, then import the transcripts again."
        );
        assert_eq!(output.text(), expected);
        let before_compact = r#"[{"matcher":"Bash|Agent|SendMessage|mcp__tokenprobe__work_start|mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop","hooks":[{"type":"command","command":"tokenprobe hook","timeout":10}]}]"#;
        let compact = r#"[{"matcher":"Bash","hooks":[{"type":"command","command":"tokenprobe hook","timeout":10}]}]"#;
        let prompt_compact =
            r#"[{"hooks":[{"type":"command","command":"tokenprobe hook","timeout":10}]}]"#;
        assert_eq!(
            serde_json::to_string(&output).expect("serializes"),
            format!(
                concat!(
                    r#"{{"v":1,"variables":[{{"name":"A","value":"1"}},{{"name":"B","value":"x/y"}}],"#,
                    r#""export":["export A=1","export B=x/y"],"unset":["unset A","unset B"],"#,
                    r#""notice":"This command changes nothing: setting these is up to you. If you had set any of them before, restore its earlier value instead of using unset.","#,
                    r#""hook_settings":{{"hooks":{{"PreToolUse":{before_compact},"PostToolUse":{compact},"PostToolUseFailure":{compact},"UserPromptSubmit":{prompt_compact}}}}},"#,
                    r#""remove_hooks":"To remove them, delete from each of the lists of the events (PreToolUse, PostToolUse, PostToolUseFailure, UserPromptSubmit) under \"hooks\" the entry whose command is `tokenprobe hook`, and keep the others.","#,
                    r#""mcp_servers":{{"mcpServers":{{"tokenprobe":{{"args":["mcp"],"command":"tokenprobe"}}}}}},"#,
                    r#""mcp_add":"claude mcp add --scope user tokenprobe -- tokenprobe mcp"}}"#,
                ),
                before_compact = before_compact,
                compact = compact,
                prompt_compact = prompt_compact
            )
        );
    }
}
