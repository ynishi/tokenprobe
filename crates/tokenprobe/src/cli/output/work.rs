//! The outputs of pieces of work: the result of `work start`, `work continue`
//! and `work stop`, the result of `work status`, and the section `work` of
//! `report --by work` (REQ-40; ADR-106).
//!
//! Nothing here places a call, decides what is open or counts anything: the
//! output writes what the core gave ([`tokenprobe::domain::work`]), with the
//! words of `wire_names`.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::app::work::Marked;
use tokenprobe::domain::place::RunStop;
use tokenprobe::domain::totals::{CallSplit, ScopeView, TotalsError};
use tokenprobe::domain::uncounted::{Damaged, DamagedFile};
use tokenprobe::domain::work::{
    DisagreedPrompt, KeptWorkMark, OutsideWork, StampSource, WorkGroup, WorkId, WorkMarks,
    WorkPlaces, WorkScope, WorkSlot,
};
use tokenprobe::infra::wire_names;

use super::{
    DamagedFilesOutput, Figures, FindingsOutput, KeptName, Location, Moment, TimeConvention,
    VERSION, figure_lines, findings_lines, ledger_line,
};

/// A scope of work marks: its kind, and the session id or the 64 characters
/// that name the worktree.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ScopeOutput {
    kind: &'static str,
    id: String,
}

impl ScopeOutput {
    fn of(scope: &WorkScope) -> Self {
        Self {
            kind: wire_names::work_scope(scope),
            id: match scope {
                WorkScope::Session(session) => session.as_str().to_owned(),
                WorkScope::Worktree(worktree) => worktree.to_hex(),
            },
        }
    }

    /// `session <id>`, or `worktree <the first 12 characters of its name>`.
    fn words(&self) -> String {
        match self.id.get(..12) {
            Some(short) if self.id.len() == 64 && self.kind == "worktree" => {
                format!("{} {short}", self.kind)
            }
            _ => format!("{} {}", self.kind, self.id),
        }
    }
}

// ---- work start | continue | stop ---------------------------------------------

/// The result of `work start`, `work continue` and `work stop`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    mark: MarkHeld,
    /// The work the mark closed, when it stopped work or started another.
    closed: Option<String>,
    /// Which prompts the mark reaches: the prompts of its scope submitted after
    /// it. A prompt already submitted keeps the stamp it has.
    reaches: &'static str,
}

/// A work mark as the ledger holds it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct MarkHeld {
    key: String,
    scope: ScopeOutput,
    says: &'static str,
    /// The work the mark opens; null for a stop.
    work: Option<String>,
    /// The label a start gave; null when it gave none, and for the others.
    label: Option<String>,
    made_at: Moment,
    /// The session the command ran in, when the agent's environment named one.
    made_in: Option<String>,
}

impl MarkHeld {
    fn of(kept: &KeptWorkMark) -> Self {
        let mark = kept.mark();
        let label = match mark.says() {
            tokenprobe::domain::work::WorkSays::Start { label, .. } => {
                label.as_ref().map(|word| word.as_str().to_owned())
            }
            tokenprobe::domain::work::WorkSays::Continue { .. }
            | tokenprobe::domain::work::WorkSays::Stop => None,
        };
        Self {
            key: kept.key().to_hex(),
            scope: ScopeOutput::of(mark.scope()),
            says: wire_names::work_says(mark.says()),
            work: mark.says().opens().map(|work| work.as_str().to_owned()),
            label,
            made_at: Moment::of(mark.made_at()),
            made_in: mark.made_in().map(|session| session.as_str().to_owned()),
        }
    }
}

/// What `reaches` says: a mark applies from the next prompt of its scope.
const REACHES: &str = "prompts_submitted_after";

impl WorkOutput {
    /// The output of a mark that came to `marked`.
    pub(crate) fn new(location: Location, marked: &Marked) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            kept: KeptName(marked.kept().kept()),
            conventions: TimeConvention::new(),
            mark: MarkHeld::of(marked.kept().record()),
            closed: marked.closed().map(|work| work.as_str().to_owned()),
            reaches: REACHES,
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let said = self.kept.said("work mark");
        let scope = self.mark.scope.words();
        let what = match (&self.mark.work, self.mark.says) {
            (Some(work), "start") => format!("the work {work} is started in {scope}"),
            (Some(work), _) => format!("the work {work} is continued in {scope}"),
            (None, _) => format!("the work of {scope} is stopped"),
        };
        let mut lines = vec![ledger_line(&self.ledger), format!("{said}: {what}")];
        if let Some(label) = &self.mark.label {
            lines.push(format!("label: {label}"));
        }
        if let Some(closed) = &self.closed {
            lines.push(format!("closed: {closed}"));
        }
        lines.push(format!("made at: {}", self.mark.made_at));
        lines.push(
            "reaches: the prompts of the scope submitted after this mark; a prompt already \
             submitted keeps its stamp"
                .to_owned(),
        );
        lines.join("\n")
    }
}

// ---- work status --------------------------------------------------------------

/// A piece of work with the word it is shown with.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkName {
    work: String,
    label: Option<String>,
}

impl WorkName {
    fn of(work: &WorkId, marks: &WorkMarks) -> Self {
        Self {
            work: work.as_str().to_owned(),
            label: marks.label_of(work).map(|word| word.as_str().to_owned()),
        }
    }

    /// `issue-12 "fix"`, or `issue-12`.
    fn words(&self) -> String {
        match &self.label {
            Some(label) => format!("{} \"{label}\"", self.work),
            None => self.work.clone(),
        }
    }
}

/// A scope with the work it has open.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct OpenOutput {
    scope: ScopeOutput,
    #[serde(flatten)]
    work: WorkName,
}

/// The result of `work status`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkStatusOutput {
    v: u8,
    ledger: Location,
    scope: ScopeOutput,
    /// The work the scope has open; null when it has none.
    open: Option<WorkName>,
    /// The work `work continue` without an id would reopen; null when the
    /// scope's last mark is not a stop.
    last_stopped: Option<WorkName>,
    /// How many marks the scope has.
    marks: u64,
    /// Every scope of the ledger that has work open, this one included.
    open_scopes: Vec<OpenOutput>,
    damaged_files: DamagedFilesOutput,
}

impl WorkStatusOutput {
    /// What `marks` say of `scope`, with the mark files that could not be read.
    pub(crate) fn new(
        location: Location,
        scope: &WorkScope,
        marks: &WorkMarks,
        damaged: &Damaged,
    ) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            scope: ScopeOutput::of(scope),
            open: marks.open(scope).map(|work| WorkName::of(work, marks)),
            last_stopped: marks
                .last_stopped(scope)
                .map(|work| WorkName::of(work, marks)),
            marks: u64::try_from(marks.chain(scope).len()).unwrap_or(u64::MAX),
            open_scopes: marks
                .open_now()
                .into_iter()
                .map(|(scope, work)| OpenOutput {
                    scope: ScopeOutput::of(scope),
                    work: WorkName::of(work, marks),
                })
                .collect(),
            damaged_files: DamagedFilesOutput::of(damaged),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!("scope: {}", self.scope.words()),
            match &self.open {
                Some(open) => format!("open: {}", open.words()),
                None => "open: no work".to_owned(),
            },
        ];
        if let Some(stopped) = &self.last_stopped {
            lines.push(format!("last stopped: {}", stopped.words()));
        }
        lines.push(format!("marks of the scope: {}", self.marks));
        lines.push(format!(
            "scopes with work open, of the whole ledger: {}",
            self.open_scopes.len()
        ));
        for open in &self.open_scopes {
            lines.push(format!("  {}: {}", open.scope.words(), open.work.words()));
        }
        self.damaged_files.lines(&mut lines);
        lines.join("\n")
    }
}

// ---- report --by work ---------------------------------------------------------

/// The calls of `report --by work` bundled by the piece of work the prompt
/// their route reached was stamped with (a call of the main run by its own
/// prompt id, a call of a subagent's run by the instruction it answers:
/// ADR-109): what the core's [`WorkPlaces`] decided of each call, and the
/// figures of the one [`WorkPlaces::split`].
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkSection {
    /// The prompt files, the stamp files and the work mark files that could not
    /// be read, of the whole ledger.
    damaged_files: DamagedFilesOutput,
    groups: Vec<WorkGroupOutput>,
    outside: OutsideWorkOutput,
    no_prompt: NoPromptOutput,
    findings: WorkFindings,
}

/// A piece of work that has a call in range.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkGroupOutput {
    #[serde(flatten)]
    name: WorkName,
    /// Whether a scope has it open now.
    open: bool,
    prompts: u64,
    sessions: Vec<String>,
    first_call_at: Option<Moment>,
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

/// Counts per reason a prompt is in no piece of work: one member for each
/// reason, 0 included, named by `wire_names::outside_work`.
#[derive(Debug, PartialEq, Eq)]
struct OutsideReasons(Vec<(OutsideWork, u64)>);

impl Serialize for OutsideReasons {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (reason, number) in &self.0 {
            map.serialize_entry(wire_names::outside_work(*reason), number)?;
        }
        map.end()
    }
}

impl OutsideReasons {
    fn of(counts: &std::collections::BTreeMap<OutsideWork, u64>) -> Self {
        Self(
            counts
                .iter()
                .map(|(reason, number)| (*reason, *number))
                .collect(),
        )
    }

    /// `reason count`, joined by a comma.
    fn words(&self) -> String {
        self.0
            .iter()
            .map(|(reason, number)| format!("{} {number}", wire_names::outside_work(*reason)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Counts per reason the route of a call of a subagent's run reached no prompt
/// (ADR-109): one member for each of the 18 reasons, 0 included, in the order
/// of [`RunStop::ALL`], named by `wire_names::run_stop`.
#[derive(Debug, PartialEq, Eq)]
struct RunReasons(Vec<(RunStop, u64)>);

impl Serialize for RunReasons {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (reason, number) in &self.0 {
            map.serialize_entry(wire_names::run_stop(*reason), number)?;
        }
        map.end()
    }
}

impl RunReasons {
    /// Every reason of [`RunStop::ALL`] with its count in `counts`; a reason
    /// `counts` does not hold is 0.
    fn of(counts: &std::collections::BTreeMap<RunStop, u64>) -> Self {
        Self(
            RunStop::ALL
                .into_iter()
                .map(|reason| (reason, counts.get(&reason).copied().unwrap_or(0)))
                .collect(),
        )
    }

    /// `reason count`, joined by a comma.
    fn words(&self) -> String {
        self.0
            .iter()
            .map(|(reason, number)| format!("{} {number}", wire_names::run_stop(*reason)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The calls outside any piece of work, with one set of figures for all of
/// them: those whose route reached a prompt that is in no piece of work, with
/// how many calls (`reasons`) and prompts (`prompts`) for each reason; and
/// those of a subagent's run whose route reached no prompt, with how many calls
/// (`run_reasons`) and runs (`runs`, a run being a session and an agent id)
/// for each reason (ADR-109). The calls of `reasons` and `run_reasons` add up
/// to `calls`.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct OutsideWorkOutput {
    reasons: OutsideReasons,
    prompts: OutsideReasons,
    run_reasons: RunReasons,
    runs: RunReasons,
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

/// The calls placed as calls of a main run (a call of a main run, or a response
/// of one copied into a subagent's file) that carry no prompt id: their work is
/// not observed.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct NoPromptOutput {
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

/// What the work marks and the stamps say beside the figures.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkFindings {
    /// The prompts with a call in range whose sources named different work.
    disagreements: Vec<DisagreementOutput>,
    /// The scopes of the whole ledger that have work open now.
    open_work: Vec<OpenOutput>,
    /// The work a start declared that has no call in range. Never a group.
    work_without_calls: Vec<String>,
}

/// A prompt whose sources named different work.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct DisagreementOutput {
    session: String,
    prompt: String,
    named: Vec<NamedOutput>,
}

/// A piece of work with the sources that named it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct NamedOutput {
    work: String,
    from: Vec<&'static str>,
}

impl DisagreementOutput {
    fn of(disagreed: &DisagreedPrompt) -> Self {
        Self {
            session: disagreed.prompt().session().as_str().to_owned(),
            prompt: disagreed.prompt().prompt().as_str().to_owned(),
            named: disagreed
                .named()
                .named()
                .iter()
                .map(|(work, from)| NamedOutput {
                    work: work.as_str().to_owned(),
                    from: sources(from),
                })
                .collect(),
        }
    }
}

/// The names of `from`, in the order the sources are declared.
fn sources(from: &std::collections::BTreeSet<StampSource>) -> Vec<&'static str> {
    from.iter()
        .map(|source| wire_names::stamp_source(*source))
        .collect()
}

impl WorkGroupOutput {
    fn of(group: &WorkGroup, view: ScopeView<'_>) -> Result<Self, TotalsError> {
        let totals = view.totals();
        Ok(Self {
            name: WorkName {
                work: group.work().as_str().to_owned(),
                label: group.label().map(|word| word.as_str().to_owned()),
            },
            open: group.open(),
            prompts: u64::try_from(group.prompts().len()).unwrap_or(u64::MAX),
            sessions: group
                .sessions()
                .into_iter()
                .map(|session| session.as_str().to_owned())
                .collect(),
            first_call_at: group.first_call_at().map(Moment::of),
            calls: totals.calls(),
            figures: Figures::of(view)?,
            findings: FindingsOutput::of(totals.tokens().findings()),
        })
    }
}

/// `1 piece of work`, `2 pieces of work`.
fn work_phrase(number: usize) -> String {
    if number == 1 {
        "1 piece of work".to_owned()
    } else {
        format!("{number} pieces of work")
    }
}

impl WorkSection {
    /// What `places` and `split` say, with the files of the place facts and
    /// the mark files that could not be read (`damaged`, in that order, as the
    /// app's `WorkFacts::damaged` gives them). `split` must be of the calls
    /// `places` was made from.
    pub(crate) fn of<'a, 'd>(
        places: &'a WorkPlaces<'_>,
        split: &CallSplit<WorkSlot<'a>>,
        marks: &WorkMarks,
        damaged: impl IntoIterator<Item = &'d DamagedFile>,
    ) -> Result<Self, TotalsError> {
        let mut groups = Vec::new();
        for group in places.groups() {
            let view = split.part(WorkSlot::In(group.work()));
            groups.push(WorkGroupOutput::of(group, view)?);
        }
        let outside = split.part(WorkSlot::Outside);
        let outside_totals = outside.totals();
        let unknown = split.part(WorkSlot::NoPrompt);
        let unknown_totals = unknown.totals();
        Ok(Self {
            damaged_files: DamagedFilesOutput::of_files(damaged),
            groups,
            outside: OutsideWorkOutput {
                reasons: OutsideReasons::of(places.outside_calls()),
                prompts: OutsideReasons::of(places.outside_prompts()),
                run_reasons: RunReasons::of(places.run_stopped_calls()),
                runs: RunReasons::of(places.run_stopped_runs()),
                calls: outside_totals.calls(),
                figures: Figures::of(outside)?,
                findings: FindingsOutput::of(outside_totals.tokens().findings()),
            },
            no_prompt: NoPromptOutput {
                calls: unknown_totals.calls(),
                figures: Figures::of(unknown)?,
                findings: FindingsOutput::of(unknown_totals.tokens().findings()),
            },
            findings: WorkFindings {
                disagreements: places
                    .disagreements()
                    .iter()
                    .map(DisagreementOutput::of)
                    .collect(),
                open_work: places
                    .open_work()
                    .iter()
                    .map(|(scope, work)| OpenOutput {
                        scope: ScopeOutput::of(scope),
                        work: WorkName::of(work, marks),
                    })
                    .collect(),
                work_without_calls: places
                    .work_without_calls()
                    .iter()
                    .map(|work| work.as_str().to_owned())
                    .collect(),
            },
        })
    }

    /// The lines of the work section of the text, after the heading's lines.
    pub(crate) fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "damaged prompt, stamp and work mark files: {}, of the whole ledger",
            self.damaged_files.count
        ));
        for file in &self.damaged_files.files {
            lines.push(format!("  {}: {}", file.path, file.reason));
        }
        lines.push(format!(
            "by work: {} with calls",
            work_phrase(self.groups.len())
        ));
        for group in &self.groups {
            let first = match group.first_call_at {
                Some(at) => at.to_string(),
                None => "no call carries a time".to_owned(),
            };
            let open = if group.open { " (open)" } else { "" };
            lines.push(format!(
                "work {}{open}  prompts: {}  sessions: {}  first call: {first}",
                group.name.words(),
                group.prompts,
                group.sessions.len()
            ));
            lines.push(format!("  calls: {}", group.calls));
            figure_lines(lines, &group.figures, "  ");
            findings_lines(lines, &group.findings);
        }
        lines.push(format!(
            "outside any work: calls by reason: {}",
            self.outside.reasons.words()
        ));
        lines.push(format!(
            "  prompts by reason: {}",
            self.outside.prompts.words()
        ));
        lines.push(format!(
            "  calls of a subagent's run whose route reached no prompt, by reason: {}",
            self.outside.run_reasons.words()
        ));
        lines.push(format!("  runs by reason: {}", self.outside.runs.words()));
        lines.push(format!("  calls: {}", self.outside.calls));
        figure_lines(lines, &self.outside.figures, "  ");
        findings_lines(lines, &self.outside.findings);
        lines.push(
            "no prompt id: calls placed as calls of a main run; the work of these calls is not observed"
                .to_owned(),
        );
        lines.push(format!("  calls: {}", self.no_prompt.calls));
        figure_lines(lines, &self.no_prompt.figures, "  ");
        findings_lines(lines, &self.no_prompt.findings);
        lines.push(format!(
            "prompts whose sources disagree: {}",
            self.findings.disagreements.len()
        ));
        for disagreed in &self.findings.disagreements {
            let named = disagreed
                .named
                .iter()
                .map(|one| format!("{} by {}", one.work, one.from.join(" and ")))
                .collect::<Vec<_>>()
                .join("; ");
            lines.push(format!(
                "  prompt {} (session {}): {named}",
                disagreed.prompt, disagreed.session
            ));
        }
        lines.push(format!(
            "work open now, of the whole ledger: {}",
            self.findings.open_work.len()
        ));
        for open in &self.findings.open_work {
            lines.push(format!("  {}: {}", open.scope.words(), open.work.words()));
        }
        lines.push(format!(
            "work started with no call in range: {}",
            self.findings.work_without_calls.len()
        ));
        for work in &self.findings.work_without_calls {
            lines.push(format!("  {work}"));
        }
    }
}
