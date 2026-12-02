//! What the commands print: the output values, as JSON and as text.
//!
//! [`ImportOutput`], [`ReportOutput`], [`ListeningOutput`], [`StoppedOutput`]
//! and [`SetupOutput`] are the shape of the output. With
//! `--json` a value is written as one JSON document with serde, so the types
//! here are the only description of the document besides the tables in the
//! "Command line" section of the crate doc, which names these types and their
//! members; the two change together. What the version member `v` promises is
//! the "Compatibility" section of the crate doc. Without `--json` the same
//! value is written as plain text (`text`), so the two outputs say the same
//! things.
//!
//! ```text
//! core values ──new──> an output type (one per kind of output) ──┬─ serde_json ──> one JSON document
//!                                                                 └─ text()      ──> labelled lines
//! ```
//!
//! Invariants:
//!
//! - The members and their order are those of the structs.
//! - A count is a JSON integer. A decimal amount is a JSON string, exactly as
//!   the core prints it, so no float is ever made from money.
//! - The `value` of a figure is `null` when no call was counted into it, and
//!   the text says "none counted": an absent value is never shown as zero.
//! - A name that both outputs show (where the location came from, the state of
//!   the computed cost and its reason) is defined once, on its type, and both
//!   outputs take it from there.
//! - Nothing here adds up or counts anything: the sums and the counts of calls
//!   (in a run, without a prompt id) are the core's totals.
//! - The entry of a run in `runs` starts with `session`, then `run`, and the
//!   text of a run starts with a line that names both (see
//!   [`tokenprobe::domain::observation::Run`]).

use serde::{Serialize, Serializer};
use tokenprobe::app::import::ImportReport;
use tokenprobe::domain::call::{FindingCounts, FindingKind};
use tokenprobe::domain::cost::Currency;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::observation::{Parent, RunRef};
use tokenprobe::domain::totals::{Figure, RunTotals, Totals, TotalsError};

use super::listen::Tally;
use super::location::Location;

/// The version of every document.
const VERSION: u8 = 1;

/// The sentence every report carries about cost.
const NOTICE: &str = "Neither the reported cost nor a computed cost is a bill.";

/// `1 call`, `2 calls`.
fn calls_phrase(number: u64) -> String {
    if number == 1 {
        "1 call".to_owned()
    } else {
        format!("{number} calls")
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
    without_prompt: u64,
    lines_not_about_a_call: LinesNotAboutACall,
}

/// The lines that yielded no fact of their own.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LinesNotAboutACall {
    other_kinds: u64,
    without_call_key: u64,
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
            without_prompt: report.without_prompt(),
            lines_not_about_a_call: LinesNotAboutACall {
                other_kinds: report.ignored().other_kinds(),
                without_call_key: report.ignored().without_call_key(),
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
            format!("calls without a prompt id: {}", self.without_prompt),
            format!(
                "lines not about a call: {} of other kinds, {} without a call key, {} repeated",
                self.lines_not_about_a_call.other_kinds,
                self.lines_not_about_a_call.without_call_key,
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

/// The result of `report`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ReportOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    calls: u64,
    totals: Figures,
    runs: Vec<RunOutput>,
    findings: FindingsOutput,
    without_prompt: u64,
    unreadable_records: u64,
    cost: CostOutput,
}

/// The three figures of a scope: the whole report, or one run.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Figures {
    tokens: Counted<TokenValue>,
    cache_write_split: Counted<SplitValue>,
    reported_cost: Counted<CostValue>,
}

/// A value with how many calls it adds up and how many it leaves out. The value
/// is `None` (JSON `null`) when no call was counted: nothing was measured, and
/// an empty sum is not a measurement of zero.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Counted<T> {
    value: Option<T>,
    counted: u64,
    absent: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct TokenValue {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    total: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct SplitValue {
    five_minutes: u64,
    one_hour: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct CostValue {
    currency: &'static str,
    amount: String,
}

/// One run: its session and its place in it (TERM-3), how many calls ran in
/// it, its figures and the findings of its calls.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RunOutput {
    session: String,
    run: RunName,
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum RunName {
    Main,
    Agent { id: String, parent: ParentName },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum ParentName {
    Main,
    Agent { id: String },
}

/// How many calls carry each kind of finding.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct FindingsOutput {
    tokens_differ: u64,
    split_differs: u64,
    several_transcript_observations: u64,
    fields_differ: u64,
    split_mismatch: u64,
    differing_received: u64,
}

/// What the report says about cost besides the reported figure.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CostOutput {
    computed: ComputedCost,
    notice: &'static str,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct ComputedCost {
    state: ComputedState,
    reason: ComputedReason,
}

/// Whether a cost was computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComputedState {
    NotComputed,
}

impl ComputedState {
    /// The name in the JSON output.
    const fn as_str(self) -> &'static str {
        match self {
            Self::NotComputed => "not_computed",
        }
    }

    /// The name as the text output says it.
    fn words(self) -> String {
        self.as_str().replace('_', " ")
    }
}

impl Serialize for ComputedState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Why a cost was not computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComputedReason {
    NoPriceTable,
}

impl ComputedReason {
    /// The reason, as both outputs say it.
    const fn as_str(self) -> &'static str {
        match self {
            Self::NoPriceTable => "no price table",
        }
    }
}

impl Serialize for ComputedReason {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// A figure of the core as an output figure: its value only when some call was
/// counted into it.
fn counted<V, T>(
    figure: &Figure<V>,
    make: impl FnOnce(&V) -> Result<T, TotalsError>,
) -> Result<Counted<T>, TotalsError> {
    let value = if figure.counted() == 0 {
        None
    } else {
        Some(make(figure.value())?)
    };
    Ok(Counted {
        value,
        counted: figure.counted(),
        absent: figure.absent(),
    })
}

impl Figures {
    fn of(totals: &RunTotals) -> Result<Self, TotalsError> {
        Ok(Self {
            tokens: counted(totals.tokens(), |counts| {
                Ok(TokenValue {
                    input: counts.input(),
                    output: counts.output(),
                    cache_read: counts.cache_read(),
                    cache_write: counts.cache_write(),
                    total: counts.total()?,
                })
            })?,
            cache_write_split: counted(totals.cache_write_split(), |split| {
                Ok(SplitValue {
                    five_minutes: split.five_minutes(),
                    one_hour: split.one_hour(),
                })
            })?,
            reported_cost: counted(totals.reported_cost(), |cost| {
                Ok(CostValue {
                    currency: match cost.currency() {
                        Currency::Usd => "usd",
                    },
                    amount: cost.amount().to_string(),
                })
            })?,
        })
    }
}

impl RunName {
    fn of(run: &RunRef) -> Self {
        match run {
            RunRef::Main => Self::Main,
            RunRef::Agent { id, parent } => Self::Agent {
                id: id.as_str().to_owned(),
                parent: match parent {
                    Parent::Main => ParentName::Main,
                    Parent::Agent(parent_id) => ParentName::Agent {
                        id: parent_id.as_str().to_owned(),
                    },
                },
            },
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Main => "main".to_owned(),
            Self::Agent {
                id,
                parent: ParentName::Main,
            } => format!("agent {id}, started by main"),
            Self::Agent {
                id,
                parent: ParentName::Agent { id: parent_id },
            } => format!("agent {id}, started by agent {parent_id}"),
        }
    }
}

impl FindingsOutput {
    fn of(counts: &FindingCounts) -> Self {
        Self {
            tokens_differ: counts.get(FindingKind::TokensDiffer),
            split_differs: counts.get(FindingKind::SplitDiffers),
            several_transcript_observations: counts.get(FindingKind::SeveralTranscriptObservations),
            fields_differ: counts.get(FindingKind::FieldsDiffer),
            split_mismatch: counts.get(FindingKind::SplitMismatch),
            differing_received: counts.get(FindingKind::DifferingReceived),
        }
    }

    /// The labels of the findings that are not zero, with their counts.
    fn nonzero(&self) -> Vec<(&'static str, u64)> {
        [
            ("event and transcript tokens differ", self.tokens_differ),
            (
                "event and transcript cache write splits differ",
                self.split_differs,
            ),
            (
                "several transcript observations",
                self.several_transcript_observations,
            ),
            ("observations disagree about fields", self.fields_differ),
            ("cache write split does not add up", self.split_mismatch),
            (
                "a differing observation was set apart",
                self.differing_received,
            ),
        ]
        .into_iter()
        .filter(|(_, number)| *number > 0)
        .collect()
    }
}

impl ReportOutput {
    /// The output for the calls of one session (or of all) that `totals` sum,
    /// with the number of unreadable-input records the ledger holds.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        totals: &Totals,
        unreadable_records: u64,
    ) -> Result<Self, TotalsError> {
        let mut runs = Vec::new();
        for (run, run_totals) in totals.by_run() {
            runs.push(RunOutput {
                session: run.session().as_str().to_owned(),
                run: RunName::of(run.place()),
                calls: run_totals.calls(),
                figures: Figures::of(run_totals)?,
                findings: FindingsOutput::of(run_totals.tokens().findings()),
            });
        }
        Ok(Self {
            v: VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            calls: totals.all().calls(),
            totals: Figures::of(totals.all())?,
            runs,
            findings: FindingsOutput::of(totals.all().tokens().findings()),
            without_prompt: totals.all().without_prompt(),
            unreadable_records,
            cost: CostOutput {
                computed: ComputedCost {
                    state: ComputedState::NotComputed,
                    reason: ComputedReason::NoPriceTable,
                },
                notice: NOTICE,
            },
        })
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
        figure_lines(&mut lines, &self.totals, "");
        lines.push(format!(
            "computed cost: {} ({})",
            self.cost.computed.state.words(),
            self.cost.computed.reason.as_str()
        ));
        lines.push(format!("notice: {}", self.cost.notice));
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
        lines.push(format!("unreadable records: {}", self.unreadable_records));
        for run in &self.runs {
            lines.push(format!("run: {} (session {})", run.run.text(), run.session));
            lines.push(format!("  calls: {}", run.calls));
            figure_lines(&mut lines, &run.figures, "  ");
            let findings = run.findings.nonzero();
            if !findings.is_empty() {
                lines.push("  findings:".to_owned());
                for (label, number) in findings {
                    lines.push(format!("    {label}: {number}"));
                }
            }
        }
        lines.join("\n")
    }
}

/// `(4 calls counted, 0 not counted)`.
fn counted_phrase<T>(figure: &Counted<T>) -> String {
    format!(
        "({} counted, {} not counted)",
        calls_phrase(figure.counted),
        figure.absent
    )
}

/// The lines of a scope's three figures, each starting with `indent`. A figure
/// that counted nothing is one line, `none counted`.
fn figure_lines(lines: &mut Vec<String>, figures: &Figures, indent: &str) {
    let tokens = &figures.tokens;
    match &tokens.value {
        None => lines.push(format!(
            "{indent}tokens: none counted {}",
            counted_phrase(tokens)
        )),
        Some(value) => {
            lines.push(format!("{indent}tokens input: {}", value.input));
            lines.push(format!("{indent}tokens output: {}", value.output));
            lines.push(format!("{indent}tokens cache read: {}", value.cache_read));
            lines.push(format!("{indent}tokens cache write: {}", value.cache_write));
            lines.push(format!(
                "{indent}tokens total: {} {}",
                value.total,
                counted_phrase(tokens)
            ));
        }
    }
    let split = &figures.cache_write_split;
    lines.push(match &split.value {
        None => format!(
            "{indent}cache write split: none counted {}",
            counted_phrase(split)
        ),
        Some(value) => format!(
            "{indent}cache write split: 5 minutes {}, 1 hour {} {}",
            value.five_minutes,
            value.one_hour,
            counted_phrase(split)
        ),
    });
    let cost = &figures.reported_cost;
    lines.push(match &cost.value {
        None => format!(
            "{indent}reported cost: none counted {}",
            counted_phrase(cost)
        ),
        Some(value) => format!(
            "{indent}reported cost: {} {} {}",
            value.amount,
            value.currency,
            counted_phrase(cost)
        ),
    });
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
const SETUP_NOTICE: &str = "This command changes nothing: setting these variables is up to you. \
If you had set any of them before, restore its earlier value instead of using unset.";

/// One variable to set.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Variable {
    name: &'static str,
    value: String,
}

/// The result of `setup --print`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SetupOutput {
    v: u8,
    variables: Vec<Variable>,
    export: Vec<String>,
    unset: Vec<String>,
    notice: &'static str,
}

impl SetupOutput {
    /// The output for these variables, in this order; the shell lines are made
    /// from them.
    pub(crate) fn new(variables: Vec<(&'static str, String)>) -> Self {
        let export = variables
            .iter()
            .map(|(name, value)| format!("export {name}={value}"))
            .collect();
        let unset = variables
            .iter()
            .map(|(name, _)| format!("unset {name}"))
            .collect();
        Self {
            v: VERSION,
            variables: variables
                .into_iter()
                .map(|(name, value)| Variable { name, value })
                .collect(),
            export,
            unset,
            notice: SETUP_NOTICE,
        }
    }

    /// The output as plain text, without a final line break. A line that
    /// starts with `#` is a comment to the shell, so the whole text can be
    /// pasted.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            format!("# {}", self.notice),
            "# To send Claude Code's events to `tokenprobe listen`, run these in the shell that starts it:"
                .to_owned(),
        ];
        lines.extend(self.export.iter().cloned());
        lines.push("# To undo it, run these in the same shell:".to_owned());
        lines.extend(self.unset.iter().cloned());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::cli::location::Source;

    fn counted_of<T>(value: Option<T>, counted: u64, absent: u64) -> Counted<T> {
        Counted {
            value,
            counted,
            absent,
        }
    }

    fn tokens(input: u64, output: u64, cache_read: u64, cache_write: u64) -> Option<TokenValue> {
        Some(TokenValue {
            input,
            output,
            cache_read,
            cache_write,
            total: input + output + cache_read + cache_write,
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
        FindingsOutput {
            tokens_differ,
            split_differs: 0,
            several_transcript_observations: 0,
            fields_differ: 0,
            split_mismatch: 0,
            differing_received,
        }
    }

    fn computed() -> CostOutput {
        CostOutput {
            computed: ComputedCost {
                state: ComputedState::NotComputed,
                reason: ComputedReason::NoPriceTable,
            },
            notice: NOTICE,
        }
    }

    fn ledger(from: Source) -> Location {
        Location {
            path: Path::new("/tmp/ledger").to_path_buf(),
            from,
        }
    }

    fn fixed_report() -> ReportOutput {
        ReportOutput {
            v: 1,
            ledger: ledger(Source::Argument),
            session: None,
            calls: 3,
            totals: Figures {
                tokens: counted_of(tokens(6, 5, 4, 8), 3, 0),
                cache_write_split: counted_of(split(3, 3), 2, 1),
                reported_cost: counted_of(cost("0.5"), 1, 2),
            },
            runs: vec![
                RunOutput {
                    session: "s1".to_owned(),
                    run: RunName::Main,
                    calls: 2,
                    figures: Figures {
                        tokens: counted_of(tokens(1, 2, 3, 4), 2, 0),
                        cache_write_split: counted_of(split(1, 1), 1, 1),
                        reported_cost: counted_of(cost("0.5"), 1, 1),
                    },
                    findings: findings(1, 0),
                },
                RunOutput {
                    session: "s2".to_owned(),
                    run: RunName::Agent {
                        id: "a1".to_owned(),
                        parent: ParentName::Main,
                    },
                    calls: 1,
                    figures: Figures {
                        tokens: counted_of(tokens(5, 3, 1, 4), 1, 0),
                        cache_write_split: counted_of(split(2, 2), 1, 0),
                        reported_cost: counted_of(None, 0, 1),
                    },
                    findings: findings(0, 1),
                },
            ],
            findings: findings(1, 1),
            without_prompt: 1,
            unreadable_records: 0,
            cost: computed(),
        }
    }

    fn empty_report() -> ReportOutput {
        ReportOutput {
            v: 1,
            ledger: ledger(Source::Default),
            session: Some("s1".to_owned()),
            calls: 0,
            totals: Figures {
                tokens: counted_of(None, 0, 0),
                cache_write_split: counted_of(None, 0, 0),
                reported_cost: counted_of(None, 0, 0),
            },
            runs: Vec::new(),
            findings: findings(0, 0),
            without_prompt: 0,
            unreadable_records: 0,
            cost: computed(),
        }
    }

    #[test]
    fn a_report_is_one_json_document_with_these_members_in_this_order() {
        let expected = concat!(
            r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"argument"},"session":null,"calls":3,"#,
            r#""totals":{"tokens":{"value":{"input":6,"output":5,"cache_read":4,"cache_write":8,"total":23},"counted":3,"absent":0},"#,
            r#""cache_write_split":{"value":{"five_minutes":3,"one_hour":3},"counted":2,"absent":1},"#,
            r#""reported_cost":{"value":{"currency":"usd","amount":"0.5"},"counted":1,"absent":2}},"#,
            r#""runs":[{"session":"s1","run":{"kind":"main"},"calls":2,"#,
            r#""tokens":{"value":{"input":1,"output":2,"cache_read":3,"cache_write":4,"total":10},"counted":2,"absent":0},"#,
            r#""cache_write_split":{"value":{"five_minutes":1,"one_hour":1},"counted":1,"absent":1},"#,
            r#""reported_cost":{"value":{"currency":"usd","amount":"0.5"},"counted":1,"absent":1},"#,
            r#""findings":{"tokens_differ":1,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":0}},"#,
            r#"{"session":"s2","run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"calls":1,"#,
            r#""tokens":{"value":{"input":5,"output":3,"cache_read":1,"cache_write":4,"total":13},"counted":1,"absent":0},"#,
            r#""cache_write_split":{"value":{"five_minutes":2,"one_hour":2},"counted":1,"absent":0},"#,
            r#""reported_cost":{"value":null,"counted":0,"absent":1},"#,
            r#""findings":{"tokens_differ":0,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":1}}],"#,
            r#""findings":{"tokens_differ":1,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":1},"#,
            r#""without_prompt":1,"unreadable_records":0,"#,
            r#""cost":{"computed":{"state":"not_computed","reason":"no price table"},"notice":"Neither the reported cost nor a computed cost is a bill."}}"#,
        );
        assert_eq!(
            serde_json::to_string(&fixed_report()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_figure_that_counted_nothing_has_a_null_value_and_the_member_stays() {
        let expected = concat!(
            r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"default"},"session":"s1","calls":0,"#,
            r#""totals":{"tokens":{"value":null,"counted":0,"absent":0},"#,
            r#""cache_write_split":{"value":null,"counted":0,"absent":0},"#,
            r#""reported_cost":{"value":null,"counted":0,"absent":0}},"#,
            r#""runs":[],"#,
            r#""findings":{"tokens_differ":0,"split_differs":0,"several_transcript_observations":0,"fields_differ":0,"split_mismatch":0,"differing_received":0},"#,
            r#""without_prompt":0,"unreadable_records":0,"#,
            r#""cost":{"computed":{"state":"not_computed","reason":"no price table"},"notice":"Neither the reported cost nor a computed cost is a bill."}}"#,
        );
        assert_eq!(
            serde_json::to_string(&empty_report()).expect("serializes"),
            expected
        );
    }

    #[test]
    fn an_agent_started_by_an_agent_names_its_parent() {
        let run = RunName::Agent {
            id: "a2".to_owned(),
            parent: ParentName::Agent {
                id: "a1".to_owned(),
            },
        };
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
tokens input: 6
tokens output: 5
tokens cache read: 4
tokens cache write: 8
tokens total: 23 (3 calls counted, 0 not counted)
cache write split: 5 minutes 3, 1 hour 3 (2 calls counted, 1 not counted)
reported cost: 0.5 usd (1 call counted, 2 not counted)
computed cost: not computed (no price table)
notice: Neither the reported cost nor a computed cost is a bill.
findings:
  event and transcript tokens differ: 1
  a differing observation was set apart: 1
calls without a prompt id: 1
unreadable records: 0
run: main (session s1)
  calls: 2
  tokens input: 1
  tokens output: 2
  tokens cache read: 3
  tokens cache write: 4
  tokens total: 10 (2 calls counted, 0 not counted)
  cache write split: 5 minutes 1, 1 hour 1 (1 call counted, 1 not counted)
  reported cost: 0.5 usd (1 call counted, 1 not counted)
  findings:
    event and transcript tokens differ: 1
run: agent a1, started by main (session s2)
  calls: 1
  tokens input: 5
  tokens output: 3
  tokens cache read: 1
  tokens cache write: 4
  tokens total: 13 (1 call counted, 0 not counted)
  cache write split: 5 minutes 2, 1 hour 2 (1 call counted, 0 not counted)
  reported cost: none counted (0 calls counted, 1 not counted)
  findings:
    a differing observation was set apart: 1";
        assert_eq!(fixed_report().text(), expected);
    }

    #[test]
    fn a_report_where_each_figure_counted_nothing_says_none_counted() {
        let expected = "\
ledger: /tmp/ledger (from default)
session: s1
calls: 0
tokens: none counted (0 calls counted, 0 not counted)
cache write split: none counted (0 calls counted, 0 not counted)
reported cost: none counted (0 calls counted, 0 not counted)
computed cost: not computed (no price table)
notice: Neither the reported cost nor a computed cost is a bill.
findings: no findings
calls without a prompt id: 0
unreadable records: 0";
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
            without_prompt: 5,
            lines_not_about_a_call: LinesNotAboutACall {
                other_kinds: 7,
                without_call_key: 8,
                repeated: 9,
            },
        }
    }

    #[test]
    fn an_import_is_one_json_document_with_these_members_in_this_order() {
        let expected = concat!(
            r#"{"v":1,"ledger":{"path":"/tmp/ledger","from":"environment"},"#,
            r#""stored":4,"already_there":1,"differing":2,"unreadable":3,"unreadable_records":2,"#,
            r#""without_prompt":5,"#,
            r#""lines_not_about_a_call":{"other_kinds":7,"without_call_key":8,"repeated":9}}"#,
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
calls without a prompt id: 5
lines not about a call: 7 of other kinds, 8 without a call key, 9 repeated";
        assert_eq!(fixed_import().text(), expected);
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

    #[test]
    fn setup_shows_the_export_lines_the_undo_lines_and_that_it_changes_nothing() {
        let output = SetupOutput::new(vec![("A", "1".to_owned()), ("B", "x/y".to_owned())]);
        let expected = "\
# This command changes nothing: setting these variables is up to you. If you had set any of them before, restore its earlier value instead of using unset.
# To send Claude Code's events to `tokenprobe listen`, run these in the shell that starts it:
export A=1
export B=x/y
# To undo it, run these in the same shell:
unset A
unset B";
        assert_eq!(output.text(), expected);
        assert_eq!(
            serde_json::to_string(&output).expect("serializes"),
            concat!(
                r#"{"v":1,"variables":[{"name":"A","value":"1"},{"name":"B","value":"x/y"}],"#,
                r#""export":["export A=1","export B=x/y"],"unset":["unset A","unset B"],"#,
                r#""notice":"This command changes nothing: setting these variables is up to you. If you had set any of them before, restore its earlier value instead of using unset."}"#,
            )
        );
    }
}
