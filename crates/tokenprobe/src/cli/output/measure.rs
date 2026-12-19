//! The output of `measure`: the definition and the bounds judged under, the
//! checks of the measurement, whether the figures can be trusted and, only when
//! they can, the measure as a set (REQ-28, REQ-29, REQ-31, REQ-32).
//!
//! It writes what [`MeasureReport`] holds and decides nothing; every kind is
//! named by [`wire_names`]; a reason is the core's [`Distrust`], written with
//! the members of its kind and no other. A share is written as its two numbers
//! and nothing else, `numerator` and `denominator`, as `reconcile` and `links`
//! write a share of counts: the two numbers are the figure, and no float is
//! made of them. A share of counts has two JSON integers; a share of costs has
//! two decimals, each a JSON string, exactly as the core prints it. The text
//! says a quotient beside the two numbers, for reading only, and it is made
//! there. A share over nothing is `null` (REQ-31). When the figures cannot be
//! trusted `measure` is `null` and `reasons` says why; there is no member a
//! yield could be read from. `trusted`, `reasons` and `measure` are written
//! together from the core's [`Offered`], so a set is never written beside a
//! reason, and a measure withheld has at least one.
//!
//! `judged_at` is a `Moment`, stated by `conventions.time`.
//!
//! Under a definition of unit `work` (ADR-119) the document has the same
//! members in the same places, and two more: `checks_by_work`, right after
//! `checks`, and `measure_by_work`, right after `measure`. No member a release
//! carried changes its meaning or its type: `checks` and `measure`, which hold
//! figures by run only, are `null`; `bounds` names `work-1`; `trusted` and
//! `reasons` say whether the measure by piece of work is trusted and why not,
//! a reason of the range in the word version 1 gives it and each reason of
//! work in its own. Under the unit `run` the two members are not written at
//! all, so its document is the one written before. A reader tells the two
//! apart by `bounds.version`.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use tokenprobe::app::measure::{Measured, ReadMeasure};
use tokenprobe::domain::cost::Currency;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::measure::{
    Baseline, CostShare, Distrust, Fraction, MeasureSet, Offered, PassedOverCounts, SessionSpread,
    TieFigures, TrustChecks, WorkChecks, WorkDistrust, WorkFigures, WorkMeasureSet, WorkOffered,
    unsettled_parts, unsettled_work_parts,
};
use tokenprobe::domain::nonempty::NonEmpty;
use tokenprobe::domain::reconcile::{RangeEvents, Ratio};
use tokenprobe::infra::wire_names;

use super::outcomes::{DefinitionOutput, PartName};
use super::{
    DamagedFilesOutput, EstimatesName, Location, Moment, NOTICE, TimeConvention, VERSION,
    calls_phrase, ledger_line,
};

/// The result of `measure`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct MeasureOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    definition: DefinitionOutput,
    estimates: EstimatesName,
    judged_at: Moment,
    github: Option<String>,
    conventions: TimeConvention,
    bounds: BoundsOutput,
    /// `checks`, and under the unit `work` `checks_by_work` after it.
    #[serde(flatten)]
    checks: ChecksMembers,
    /// The files of the ledger that could not be read; for a measure of the
    /// whole ledger they count in `checks.unreadable_records`, and for one of a
    /// session in `checks.unreadable_beside` (ADR-84); under the unit `work`
    /// in `checks_by_work.unreadable_records`.
    damaged_files: DamagedFilesOutput,
    /// `trusted`, `reasons`, `measure`, and under the unit `work`
    /// `measure_by_work` after them.
    #[serde(flatten)]
    offered: OfferedMembers,
    currency: &'static str,
    notice: &'static str,
}

/// The members of the checks, by the unit of the definition: `checks` alone
/// under the unit `run`; `checks` written `null` and `checks_by_work` under
/// the unit `work`.
#[derive(Debug, PartialEq, Eq)]
enum ChecksMembers {
    Run(ChecksOutput),
    Work(WorkChecksOutput),
}

impl Serialize for ChecksMembers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            ChecksMembers::Run(checks) => map.serialize_entry("checks", checks)?,
            ChecksMembers::Work(checks) => {
                map.serialize_entry("checks", &None::<ChecksOutput>)?;
                map.serialize_entry("checks_by_work", checks)?;
            }
        }
        map.end()
    }
}

impl ChecksMembers {
    fn lines(&self, lines: &mut Vec<String>) {
        match self {
            ChecksMembers::Run(checks) => checks.lines(lines),
            ChecksMembers::Work(checks) => checks.lines(lines),
        }
    }
}

/// What is offered, by the unit of the definition.
#[derive(Debug, PartialEq, Eq)]
enum OfferedMembers {
    Run(OfferedOutput),
    Work(WorkOfferedOutput),
}

impl Serialize for OfferedMembers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            OfferedMembers::Run(offered) => offered.serialize(serializer),
            OfferedMembers::Work(offered) => offered.serialize(serializer),
        }
    }
}

impl OfferedMembers {
    fn lines(&self, lines: &mut Vec<String>) {
        match self {
            OfferedMembers::Run(offered) => offered.lines(lines),
            OfferedMembers::Work(offered) => offered.lines(lines),
        }
    }
}

/// Whether the figures are trusted, and what is offered, as the core gives it
/// (REQ-28, REQ-29, ADR-82): the members `trusted`, `reasons` and `measure` of
/// the document, flattened into it at their place. A measure is written as
/// `true`, `[]` and its set. A withheld one is written as `false`, its reasons
/// (never none) and `null`. No other three can be written.
#[derive(Debug, PartialEq, Eq)]
struct OfferedOutput(Offered);

impl Serialize for OfferedOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(3))?;
        match &self.0 {
            Offered::Measure(set) => {
                map.serialize_entry("trusted", &true)?;
                map.serialize_entry("reasons", &[] as &[ReasonOutput<'_>])?;
                map.serialize_entry("measure", &SetOutput::of(set))?;
            }
            Offered::Withheld(reasons) => {
                let reasons: Vec<ReasonOutput<'_>> =
                    reasons.as_slice().iter().map(ReasonOutput).collect();
                map.serialize_entry("trusted", &false)?;
                map.serialize_entry("reasons", &reasons)?;
                map.serialize_entry("measure", &None::<SetOutput<'_>>)?;
            }
        }
        map.end()
    }
}

impl OfferedOutput {
    /// `trusted: yes` and the set, or `trusted: no`, one line for each reason,
    /// and the line that says no measure is offered.
    fn lines(&self, lines: &mut Vec<String>) {
        match &self.0 {
            Offered::Measure(set) => {
                lines.push("trusted: yes".to_owned());
                SetOutput::of(set).lines(lines);
            }
            Offered::Withheld(reasons) => {
                lines.push("trusted: no".to_owned());
                for reason in reasons.as_slice() {
                    lines.push(format!("  {}", ReasonOutput(reason).words()));
                }
                lines.push("measure: none offered, as the figures cannot be trusted".to_owned());
            }
        }
    }
}

/// The bounds, by version and the share they allow.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct BoundsOutput {
    version: &'static str,
    share_at_most: CountShareOutput,
}

impl BoundsOutput {
    fn of(version: &'static str, share: Fraction) -> Self {
        Self {
            version,
            share_at_most: CountShareOutput {
                numerator: share.numerator(),
                denominator: share.denominator(),
            },
        }
    }
}

/// A share of two counts: its two numbers.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CountShareOutput {
    numerator: u64,
    denominator: u64,
}

impl CountShareOutput {
    fn of(ratio: Ratio) -> Self {
        Self {
            numerator: ratio.numerator(),
            denominator: ratio.denominator(),
        }
    }

    /// The quotient to four places, then the two numbers; the quotient is made
    /// here, for the text only.
    fn words(&self) -> String {
        format!(
            "{:.4} ({} of {})",
            quotient(self.numerator as f64, self.denominator as f64),
            self.numerator,
            self.denominator
        )
    }
}

/// A share of two costs: its two decimals, each written exactly.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CostShareOutput {
    numerator: String,
    denominator: String,
}

/// A decimal text as a float, for reading only.
fn approximate(decimal: &str) -> f64 {
    decimal.parse().unwrap_or(f64::NAN)
}

/// `part / whole`; the whole of a share is never zero.
fn quotient(part: f64, whole: f64) -> f64 {
    part / whole
}

impl CostShareOutput {
    fn of(share: &CostShare) -> Self {
        Self {
            numerator: share.part().to_string(),
            denominator: share.whole().to_string(),
        }
    }

    /// The quotient to four places, then the two decimals; the quotient is made
    /// here, for the text only.
    fn words(&self) -> String {
        format!(
            "{:.4} ({} of {})",
            quotient(approximate(&self.numerator), approximate(&self.denominator)),
            self.numerator,
            self.denominator
        )
    }
}

/// What the measurement itself shows (REQ-28).
///
/// `unreadable_records` is what withholds a measure of the range: the records
/// of its session, or for the whole ledger every record and every damaged file.
/// `unreadable_beside` is what is told beside a measure of a session and does
/// not withhold it: the records of no session that could be told, and the
/// damaged files (ADR-84). It is 0 for the whole ledger.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ChecksOutput {
    calls: u64,
    disagreeing: u64,
    agreement: Option<CountShareOutput>,
    tokens_absent: u64,
    cost_absent: u64,
    unreadable_records: u64,
    unreadable_beside: u64,
    commits_judged: u64,
    estimate_links: u64,
    cost: String,
    unsettled_cost: String,
}

impl ChecksOutput {
    fn of(checks: &TrustChecks) -> Self {
        Self {
            calls: checks.calls(),
            disagreeing: checks.disagreeing(),
            agreement: checks.agreement().map(CountShareOutput::of),
            tokens_absent: checks.tokens_absent(),
            cost_absent: checks.cost_absent(),
            unreadable_records: checks.unreadable_records(),
            unreadable_beside: checks.unreadable_beside(),
            commits_judged: checks.judged(),
            estimate_links: checks.estimate_links(),
            cost: checks.cost().to_string(),
            unsettled_cost: checks.unsettled_cost().to_string(),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push("checks:".to_owned());
        lines.push(format!("  calls: {}", self.calls));
        lines.push(format!(
            "  calls the two paths disagree on: {}",
            self.disagreeing
        ));
        lines.push(match &self.agreement {
            Some(share) => format!("  comparable calls that agree: {}", share.words()),
            None => "  comparable calls that agree: none to compare".to_owned(),
        });
        lines.push(format!(
            "  calls with no token count: {}; with no reported cost: {}",
            self.tokens_absent, self.cost_absent
        ));
        lines.push(format!(
            "  unreadable records of the range, which withhold it: {}",
            self.unreadable_records
        ));
        lines.push(format!(
            "  unreadable records of no session and damaged files, told beside it: {}",
            self.unreadable_beside
        ));
        lines.push(format!(
            "  commits judged: {}, of them linked on an estimate: {}",
            self.commits_judged, self.estimate_links
        ));
        lines.push(format!(
            "  reported cost: {}, of it in runs not settled ({}): {}",
            self.cost,
            unsettled_words(),
            self.unsettled_cost
        ));
    }
}

/// The parts the cost not settled is of, as `outcomes` names them, with the
/// written name's `_` read as a space (the core's [`unsettled_parts`] says
/// which parts, so the text lists none by hand).
fn unsettled_words() -> String {
    unsettled_parts()
        .into_iter()
        .map(|part| PartName(part).words())
        .collect::<Vec<_>>()
        .join(", ")
}

/// One reason the figures are not trusted, as the core gives it (REQ-28,
/// ADR-82). It is written as an object: `kind`, the name `wire_names::distrust`
/// gives, then the members of that kind and no other (`calls`, then for
/// `paths_disagree` `events` when `wire_names::range_events` names one;
/// `count`; `links` then `judged`; `share`). A member that does not belong to
/// the kind is left out, never written `null`.
#[derive(Debug, PartialEq, Eq)]
struct ReasonOutput<'a>(&'a Distrust);

impl Serialize for ReasonOutput<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", wire_names::distrust(self.0))?;
        match self.0 {
            Distrust::NoCalls | Distrust::NothingJudged | Distrust::NoCost => {}
            Distrust::PathsDisagree { calls, events } => {
                map.serialize_entry("calls", calls)?;
                if let Some(name) = wire_names::range_events(*events) {
                    map.serialize_entry("events", name)?;
                }
            }
            Distrust::TokensAbsent { calls } | Distrust::CostAbsent { calls } => {
                map.serialize_entry("calls", calls)?
            }
            Distrust::UnreadableRecords { count } => map.serialize_entry("count", count)?,
            Distrust::EstimateLinks { links, judged } => {
                map.serialize_entry("links", links)?;
                map.serialize_entry("judged", judged)?;
            }
            Distrust::Unsettled { share } => {
                map.serialize_entry("share", &CostShareOutput::of(share))?;
            }
        }
        map.end()
    }
}

impl ReasonOutput<'_> {
    /// What the text says of it.
    fn words(&self) -> String {
        match self.0 {
            Distrust::NoCalls => "the range has no call".to_owned(),
            Distrust::PathsDisagree {
                calls,
                events: RangeEvents::Received,
            } => format!(
                "the two paths disagree on {} (see reconcile)",
                calls_phrase(*calls)
            ),
            Distrust::PathsDisagree {
                calls,
                events: RangeEvents::NoneReceived,
            } => format!(
                "the two paths disagree on {}: no call of the range was received as an event (none was listened to, or every one was lost); see reconcile, and report for the figures of the transcripts",
                calls_phrase(*calls)
            ),
            Distrust::TokensAbsent { calls } => {
                format!("{} with no token count", calls_phrase(*calls))
            }
            Distrust::CostAbsent { calls } => format!(
                "{} with no reported cost, which the yield is over",
                calls_phrase(*calls)
            ),
            Distrust::UnreadableRecords { count } => {
                format!("{count} unreadable records: what they held is not counted")
            }
            Distrust::NothingJudged => "no commit is linked to a run of the range".to_owned(),
            Distrust::EstimateLinks { links, judged } => format!(
                "{links} of {judged} commits judged are linked on an estimate, more than the bounds allow"
            ),
            Distrust::NoCost => {
                "the reported cost of the range is zero: a yield over it has no value".to_owned()
            }
            Distrust::Unsettled { share } => format!(
                "{} of the reported cost is in runs not settled, more than the bounds allow",
                CostShareOutput::of(share).words()
            ),
        }
    }
}

/// The spread over the sessions, as the core gives it: `sessions_with_share`,
/// `sessions_without_share`, then `lowest` and `highest`. The two are shares of
/// costs when a session has a share, and both `null` when none has.
#[derive(Debug, PartialEq, Eq)]
struct SpreadOutput<'a>(&'a SessionSpread);

impl Serialize for SpreadOutput<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(4))?;
        map.serialize_entry("sessions_with_share", &self.0.with_share())?;
        map.serialize_entry("sessions_without_share", &self.0.without_share())?;
        match self.0.range() {
            Some((lowest, highest)) => {
                map.serialize_entry("lowest", &CostShareOutput::of(lowest))?;
                map.serialize_entry("highest", &CostShareOutput::of(highest))?;
            }
            None => {
                map.serialize_entry("lowest", &None::<CostShareOutput>)?;
                map.serialize_entry("highest", &None::<CostShareOutput>)?;
            }
        }
        map.end()
    }
}

impl SpreadOutput<'_> {
    /// The line of the spread: the lowest and the highest share, or none.
    fn line(&self) -> String {
        match self.0.range() {
            Some((lowest, highest)) => format!(
                "spread over sessions: lowest {}, highest {}; sessions with a share {}, without {}",
                CostShareOutput::of(lowest).words(),
                CostShareOutput::of(highest).words(),
                self.0.with_share(),
                self.0.without_share()
            ),
            None => format!(
                "spread over sessions: none (no session has a reported cost); sessions without a share {}",
                self.0.without_share()
            ),
        }
    }
}

/// What a measure rests on.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CountsOutput {
    commits: u64,
    sessions: u64,
    calls: u64,
}

/// The baseline a measure is reported with, as the core holds it (ADR-25),
/// written as `wire_names::baseline` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BaselineName(Baseline);

impl Serialize for BaselineName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::baseline(self.0))
    }
}

impl BaselineName {
    /// `baseline: none kept`.
    fn line(self) -> &'static str {
        match self.0 {
            Baseline::NotKept => "baseline: none kept",
        }
    }
}

/// The measure as a set (REQ-29).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SetOutput<'a> {
    #[serde(rename = "yield")]
    cost_yield: CostShareOutput,
    four_summed: Option<CountShareOutput>,
    output_only: Option<CountShareOutput>,
    baseline: BaselineName,
    spread: SpreadOutput<'a>,
    counts: CountsOutput,
}

impl<'a> SetOutput<'a> {
    fn of(set: &'a MeasureSet) -> Self {
        Self {
            cost_yield: CostShareOutput::of(set.cost_yield()),
            four_summed: set.four_summed().map(CountShareOutput::of),
            output_only: set.output_only().map(CountShareOutput::of),
            baseline: BaselineName(set.baseline()),
            spread: SpreadOutput(set.spread()),
            counts: CountsOutput {
                commits: set.counts().commits(),
                sessions: set.counts().sessions(),
                calls: set.counts().calls(),
            },
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "yield over the reported cost: {}",
            self.cost_yield.words()
        ));
        let optional = |share: &Option<CountShareOutput>| match share {
            Some(share) => share.words(),
            None => "none (no such token in the range)".to_owned(),
        };
        lines.push(format!(
            "yield over the four kinds of tokens summed: {}",
            optional(&self.four_summed)
        ));
        lines.push(format!(
            "yield over output tokens: {}",
            optional(&self.output_only)
        ));
        lines.push(self.baseline.line().to_owned());
        lines.push(self.spread.line());
        lines.push(format!(
            "counts: commits {}, sessions {}, calls {}",
            self.counts.commits, self.counts.sessions, self.counts.calls
        ));
    }
}

// ---- a measure by piece of work (ADR-119) ---------------------------------------

/// What the measurement shows over the whole ledger under the unit `work`:
/// `checks_by_work`. The members of the range are those of `checks`, by the
/// same names; `unreadable_records` also holds the files
/// `place_damaged_files` counts (ADR-109, ADR-112), and `unreadable_beside` is
/// 0 (the whole
/// ledger). `commits_judged` is the linked commits (`judged.linked` of
/// `outcomes`) and `commits_placed` the commits placed with no link
/// (`judged.placed`), never added. `estimate_tie_cost` is `null` under a
/// definition that excludes estimates, which counts none; `estimates_passed_over`
/// is `null` under one that counts them.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkChecksOutput {
    calls: u64,
    disagreeing: u64,
    agreement: Option<CountShareOutput>,
    tokens_absent: u64,
    cost_absent: u64,
    unreadable_records: u64,
    unreadable_beside: u64,
    commits_judged: u64,
    estimate_links: u64,
    commits_placed: u64,
    estimate_placed: u64,
    calls_outside_work: u64,
    calls_no_prompt: u64,
    cost: String,
    estimate_tie_cost: Option<String>,
    unsettled_work_cost: String,
    calls_in_open_work: u64,
    cost_in_open_work: String,
    work_damaged_files: u64,
    estimates_passed_over: Option<PassedOverOutput>,
}

/// What a definition that excludes estimates passed over, as counts.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct PassedOverOutput {
    commits_linked: u64,
    commits_unlinked: u64,
    calls: u64,
}

impl PassedOverOutput {
    fn of(passed: PassedOverCounts) -> Self {
        Self {
            commits_linked: passed.linked(),
            commits_unlinked: passed.unlinked(),
            calls: passed.calls(),
        }
    }
}

impl WorkChecksOutput {
    fn of(checks: &WorkChecks) -> Self {
        Self {
            calls: checks.calls(),
            disagreeing: checks.disagreeing(),
            agreement: checks.agreement().map(CountShareOutput::of),
            tokens_absent: checks.tokens_absent(),
            cost_absent: checks.cost_absent(),
            unreadable_records: checks.unreadable_records(),
            unreadable_beside: checks.unreadable_beside(),
            commits_judged: checks.linked_judged(),
            estimate_links: checks.estimate_links(),
            commits_placed: checks.placed_judged(),
            estimate_placed: checks.estimate_placed(),
            calls_outside_work: checks.calls_outside(),
            calls_no_prompt: checks.calls_no_prompt(),
            cost: checks.cost().to_string(),
            estimate_tie_cost: checks.estimate_tie_cost().map(ToString::to_string),
            unsettled_work_cost: checks.unsettled_work_cost().to_string(),
            calls_in_open_work: checks.calls_open(),
            cost_in_open_work: checks.cost_open().to_string(),
            work_damaged_files: checks.work_damaged_beside(),
            estimates_passed_over: checks.passed_over().map(PassedOverOutput::of),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push("checks by piece of work:".to_owned());
        lines.push(format!("  calls: {}", self.calls));
        lines.push(format!(
            "  calls the two paths disagree on: {}",
            self.disagreeing
        ));
        lines.push(match &self.agreement {
            Some(share) => format!("  comparable calls that agree: {}", share.words()),
            None => "  comparable calls that agree: none to compare".to_owned(),
        });
        lines.push(format!(
            "  calls with no token count: {}; with no reported cost: {}",
            self.tokens_absent, self.cost_absent
        ));
        lines.push(format!(
            "  unreadable records and the files place_damaged_files counts (ADR-109, ADR-112), which withhold it: {}",
            self.unreadable_records
        ));
        lines.push(format!(
            "  work marks cut from their chain and work declaration files that could not be read, told beside it: {}",
            self.work_damaged_files
        ));
        lines.push(format!(
            "  commits judged: {} linked, of them on an estimate: {}; {} placed with no link, of them tied by an estimate: {}",
            self.commits_judged, self.estimate_links, self.commits_placed, self.estimate_placed
        ));
        lines.push(format!(
            "  calls outside any piece of work: {} of {}; with no prompt id: {} of {}",
            self.calls_outside_work, self.calls, self.calls_no_prompt, self.calls
        ));
        lines.push(format!(
            "  reported cost: {}, of it tied by an estimate: {}, not settled by work ({}): {}",
            self.cost,
            match &self.estimate_tie_cost {
                Some(cost) => cost.clone(),
                None => "not counted (estimates excluded)".to_owned(),
            },
            unsettled_work_words(),
            self.unsettled_work_cost
        ));
        lines.push(format!(
            "  in work open now, with no bound: calls {}, reported cost {}",
            self.calls_in_open_work, self.cost_in_open_work
        ));
        if let Some(passed) = &self.estimates_passed_over {
            lines.push(format!(
                "  passed over by estimates excluded, with no bound: commits linked {}, with no link {}; calls {}",
                passed.commits_linked, passed.commits_unlinked, passed.calls
            ));
        }
    }
}

/// The parts of a piece of work whose cost tied by record is not settled, as
/// `outcomes` names them with `_` read as a space (the core's
/// [`unsettled_work_parts`] says which), then the calls outside any piece of
/// work.
fn unsettled_work_words() -> String {
    let mut words: Vec<String> = unsettled_work_parts()
        .into_iter()
        .map(|part| wire_names::work_outcome(part).replace('_', " "))
        .collect();
    words.push("outside any piece of work".to_owned());
    words.join(", ")
}

/// Whether a measure by piece of work is trusted, and what is offered: the
/// members `trusted`, `reasons`, `measure` (always `null`: it holds a measure
/// by run) and `measure_by_work`, flattened into the document at their place.
/// It is made from the core's [`WorkOffered`] alone, so a set is never written
/// beside a reason, and a measure withheld has at least one.
#[derive(Debug, PartialEq, Eq)]
enum WorkOfferedOutput {
    /// The checks passed: the set, as it is written (boxed: it is much larger
    /// than the reasons).
    Measure(Box<WorkSetOutput>),
    /// The checks failed, for these reasons.
    Withheld(NonEmpty<WorkDistrust>),
}

impl WorkOfferedOutput {
    fn of(offered: &WorkOffered) -> Self {
        match offered {
            WorkOffered::Measure(set) => {
                WorkOfferedOutput::Measure(Box::new(WorkSetOutput::of(set)))
            }
            WorkOffered::Withheld(reasons) => WorkOfferedOutput::Withheld(reasons.clone()),
        }
    }
}

impl Serialize for WorkOfferedOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(4))?;
        match self {
            WorkOfferedOutput::Measure(set) => {
                map.serialize_entry("trusted", &true)?;
                map.serialize_entry("reasons", &[] as &[WorkReasonOutput<'_>])?;
                map.serialize_entry("measure", &None::<SetOutput<'_>>)?;
                map.serialize_entry("measure_by_work", set)?;
            }
            WorkOfferedOutput::Withheld(reasons) => {
                let reasons: Vec<WorkReasonOutput<'_>> =
                    reasons.as_slice().iter().map(WorkReasonOutput).collect();
                map.serialize_entry("trusted", &false)?;
                map.serialize_entry("reasons", &reasons)?;
                map.serialize_entry("measure", &None::<SetOutput<'_>>)?;
                map.serialize_entry("measure_by_work", &None::<WorkSetOutput>)?;
            }
        }
        map.end()
    }
}

impl WorkOfferedOutput {
    fn lines(&self, lines: &mut Vec<String>) {
        match self {
            WorkOfferedOutput::Measure(set) => {
                lines.push("trusted: yes".to_owned());
                set.lines(lines);
            }
            WorkOfferedOutput::Withheld(reasons) => {
                lines.push("trusted: no".to_owned());
                for reason in reasons.as_slice() {
                    lines.push(format!("  {}", WorkReasonOutput(reason).words()));
                }
                lines.push("measure: none offered, as the figures cannot be trusted".to_owned());
            }
        }
    }
}

/// One reason a measure by piece of work is not trusted, written as an object:
/// `kind`, the name `wire_names::work_distrust` gives, then the members of
/// that kind and no other. A reason of the range is written, and said, as
/// version 1 writes and says it.
#[derive(Debug, PartialEq, Eq)]
struct WorkReasonOutput<'a>(&'a WorkDistrust);

/// What the text says of a reason of version 1.
fn run_words(reason: &Distrust) -> String {
    ReasonOutput(reason).words()
}

impl WorkReasonOutput<'_> {
    /// What the text says of it.
    fn words(&self) -> String {
        match self.0 {
            WorkDistrust::NoCalls => run_words(&Distrust::NoCalls),
            WorkDistrust::PathsDisagree { calls, events } => run_words(&Distrust::PathsDisagree {
                calls: *calls,
                events: *events,
            }),
            WorkDistrust::TokensAbsent { calls } => {
                run_words(&Distrust::TokensAbsent { calls: *calls })
            }
            WorkDistrust::CostAbsent { calls } => {
                run_words(&Distrust::CostAbsent { calls: *calls })
            }
            WorkDistrust::EstimateLinks { links, judged } => run_words(&Distrust::EstimateLinks {
                links: *links,
                judged: *judged,
            }),
            WorkDistrust::NoCost => run_words(&Distrust::NoCost),
            WorkDistrust::UnreadableRecords { count } => format!(
                "{count} unreadable records and files place_damaged_files counts (ADR-109, ADR-112): what they held is not counted"
            ),
            WorkDistrust::NothingJudged => {
                "no commit is judged: none is linked and none is placed with no link".to_owned()
            }
            WorkDistrust::EstimatePlaced { placed, judged } => format!(
                "{placed} of {judged} commits placed with no link are tied by an estimate, more than the bounds allow"
            ),
            WorkDistrust::OutsideWork { calls, of } => format!(
                "{calls} of {of} calls are outside any piece of work, more than the bounds allow"
            ),
            WorkDistrust::NoPromptId { calls, of } => {
                format!("{calls} of {of} calls carry no prompt id, more than the bounds allow")
            }
            WorkDistrust::EstimateTies { share } => format!(
                "{} of the reported cost is tied to a piece of work by an estimate, more than the bounds allow",
                CostShareOutput::of(share).words()
            ),
            WorkDistrust::UnsettledWork { share } => format!(
                "{} of the reported cost is not settled by work, more than the bounds allow",
                CostShareOutput::of(share).words()
            ),
        }
    }
}

impl Serialize for WorkReasonOutput<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = wire_names::work_distrust(self.0);
        match self.0 {
            WorkDistrust::NoCalls => ReasonOutput(&Distrust::NoCalls).serialize(serializer),
            WorkDistrust::PathsDisagree { calls, events } => {
                ReasonOutput(&Distrust::PathsDisagree {
                    calls: *calls,
                    events: *events,
                })
                .serialize(serializer)
            }
            WorkDistrust::TokensAbsent { calls } => {
                ReasonOutput(&Distrust::TokensAbsent { calls: *calls }).serialize(serializer)
            }
            WorkDistrust::CostAbsent { calls } => {
                ReasonOutput(&Distrust::CostAbsent { calls: *calls }).serialize(serializer)
            }
            WorkDistrust::EstimateLinks { links, judged } => {
                ReasonOutput(&Distrust::EstimateLinks {
                    links: *links,
                    judged: *judged,
                })
                .serialize(serializer)
            }
            WorkDistrust::NoCost => ReasonOutput(&Distrust::NoCost).serialize(serializer),
            WorkDistrust::NothingJudged => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("kind", kind)?;
                map.end()
            }
            WorkDistrust::UnreadableRecords { count } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", kind)?;
                map.serialize_entry("count", count)?;
                map.end()
            }
            WorkDistrust::EstimatePlaced { placed, judged } => {
                let mut map = serializer.serialize_map(Some(3))?;
                map.serialize_entry("kind", kind)?;
                map.serialize_entry("placed", placed)?;
                map.serialize_entry("judged", judged)?;
                map.end()
            }
            WorkDistrust::OutsideWork { calls, of } | WorkDistrust::NoPromptId { calls, of } => {
                let mut map = serializer.serialize_map(Some(3))?;
                map.serialize_entry("kind", kind)?;
                map.serialize_entry("calls", calls)?;
                map.serialize_entry("of", of)?;
                map.end()
            }
            WorkDistrust::EstimateTies { share } | WorkDistrust::UnsettledWork { share } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", kind)?;
                map.serialize_entry("share", &CostShareOutput::of(share))?;
                map.end()
            }
        }
    }
}

/// The figures of one tie of a piece of work.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct TieFiguresOutput {
    calls: u64,
    tokens: u64,
    cost: String,
}

impl TieFiguresOutput {
    fn of(figures: &TieFigures) -> Self {
        Self {
            calls: figures.calls(),
            tokens: figures.tokens(),
            cost: figures.cost().to_string(),
        }
    }

    fn words(&self) -> String {
        format!(
            "calls {}, tokens {}, reported cost {}",
            self.calls, self.tokens, self.cost
        )
    }
}

/// One piece of work with a call in the range. `estimate` is `null` under a
/// definition that excludes estimates, which counts none (REQ-31).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkFiguresOutput {
    work: String,
    part: &'static str,
    open: bool,
    record: TieFiguresOutput,
    estimate: Option<TieFiguresOutput>,
}

impl WorkFiguresOutput {
    fn of(figures: &WorkFigures) -> Self {
        Self {
            work: figures.work().as_str().to_owned(),
            part: wire_names::work_outcome(figures.part()),
            open: figures.open(),
            record: TieFiguresOutput::of(figures.record()),
            estimate: figures.estimate().map(TieFiguresOutput::of),
        }
    }
}

/// The spread over the pieces of work of part `yield` with a call tied by
/// record, on the record tie: `works` of them; `works_without_record_call`
/// counts the pieces of work of part `yield` with none, which have no figure
/// to spread and are never written as 0.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkSpreadOutput {
    works: u64,
    works_without_record_call: u64,
    lowest_cost: Option<String>,
    highest_cost: Option<String>,
    lowest_tokens: Option<u64>,
    highest_tokens: Option<u64>,
}

/// The tokens and the cost of the range beside the pieces of work of part
/// `yield`, never divided: `works` counts every piece of work of part `yield`,
/// whether or not a call of the range is tied to it, by either tie.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct PerYieldedOutput {
    tokens: u64,
    cost: String,
    works: u64,
}

/// What a measure by piece of work rests on.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkCountsOutput {
    commits_linked: u64,
    commits_placed: u64,
    works: u64,
    calls: u64,
}

/// The measure by piece of work as a set (REQ-29): `measure_by_work`.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkSetOutput {
    #[serde(rename = "yield")]
    cost_yield: CostShareOutput,
    four_summed: Option<CountShareOutput>,
    output_only: Option<CountShareOutput>,
    baseline: BaselineName,
    per_yielded_work: Option<PerYieldedOutput>,
    spread: WorkSpreadOutput,
    works: Vec<WorkFiguresOutput>,
    counts: WorkCountsOutput,
}

impl WorkSetOutput {
    fn of(set: &WorkMeasureSet) -> Self {
        let spread = set.spread();
        Self {
            cost_yield: CostShareOutput::of(set.cost_yield()),
            four_summed: set.four_summed().map(CountShareOutput::of),
            output_only: set.output_only().map(CountShareOutput::of),
            baseline: BaselineName(set.baseline()),
            per_yielded_work: set.per_yielded().map(|per| PerYieldedOutput {
                tokens: per.tokens(),
                cost: per.cost().to_string(),
                works: per.works(),
            }),
            spread: WorkSpreadOutput {
                works: spread.works(),
                works_without_record_call: spread.without_record_call(),
                lowest_cost: spread.cost().map(|(lowest, _)| lowest.to_string()),
                highest_cost: spread.cost().map(|(_, highest)| highest.to_string()),
                lowest_tokens: spread.tokens().map(|(lowest, _)| lowest),
                highest_tokens: spread.tokens().map(|(_, highest)| highest),
            },
            works: set.works().iter().map(WorkFiguresOutput::of).collect(),
            counts: WorkCountsOutput {
                commits_linked: set.counts().commits_linked(),
                commits_placed: set.counts().commits_placed(),
                works: set.counts().works(),
                calls: set.counts().calls(),
            },
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "yield over the reported cost, tied by record: {}",
            self.cost_yield.words()
        ));
        let optional = |share: &Option<CountShareOutput>| match share {
            Some(share) => share.words(),
            None => "none (no such token in the range)".to_owned(),
        };
        lines.push(format!(
            "yield over the four kinds of tokens summed, tied by record: {}",
            optional(&self.four_summed)
        ));
        lines.push(format!(
            "yield over output tokens, tied by record: {}",
            optional(&self.output_only)
        ));
        lines.push(self.baseline.line().to_owned());
        lines.push(match &self.per_yielded_work {
            Some(per) => format!(
                "the range beside its pieces of work of part yield: tokens {}, reported cost {}, pieces of work {}",
                per.tokens, per.cost, per.works
            ),
            None => "the range beside its pieces of work of part yield: none (no piece of work is of part yield)".to_owned(),
        });
        let spread = &self.spread;
        lines.push(match (&spread.lowest_cost, &spread.highest_cost, spread.lowest_tokens, spread.highest_tokens) {
            (Some(lowest_cost), Some(highest_cost), Some(lowest_tokens), Some(highest_tokens)) => format!(
                "spread over the pieces of work of part yield with a call tied by record: {} pieces of work; reported cost lowest {lowest_cost}, highest {highest_cost}; tokens lowest {lowest_tokens}, highest {highest_tokens}; of part yield with no call tied by record, not spread: {}",
                spread.works, spread.works_without_record_call
            ),
            _ => format!(
                "spread over the pieces of work of part yield with a call tied by record: none; of part yield with no call tied by record, not spread: {}",
                spread.works_without_record_call
            ),
        });
        for work in &self.works {
            lines.push(format!(
                "work {}: {}{}; record: {}; estimate: {}",
                work.work,
                work.part.replace('_', " "),
                if work.open { ", open now" } else { "" },
                work.record.words(),
                match &work.estimate {
                    Some(estimate) => estimate.words(),
                    None => "not counted (estimates excluded)".to_owned(),
                }
            ));
        }
        lines.push(format!(
            "counts: commits {} linked, {} placed with no link; pieces of work {}; calls {}",
            self.counts.commits_linked,
            self.counts.commits_placed,
            self.counts.works,
            self.counts.calls
        ));
    }
}

impl MeasureOutput {
    /// The output of `measure`, the measure of a range, with the files of the
    /// ledger that could not be read.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        read: &ReadMeasure,
        github: Option<&str>,
    ) -> Self {
        let (definition, estimates, judged_at, bounds, checks, offered) = match read.report() {
            Measured::Run(report) => (
                report.definition(),
                report.estimates(),
                report.judged_at(),
                BoundsOutput::of(report.bounds().version(), report.bounds().share()),
                ChecksMembers::Run(ChecksOutput::of(report.checks())),
                OfferedMembers::Run(OfferedOutput(report.offered().clone())),
            ),
            Measured::Work(report) => (
                report.definition(),
                report.estimates(),
                report.judged_at(),
                BoundsOutput::of(report.bounds().version(), report.bounds().share()),
                ChecksMembers::Work(WorkChecksOutput::of(report.checks())),
                OfferedMembers::Work(WorkOfferedOutput::of(report.offered())),
            ),
        };
        Self {
            v: VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            definition: DefinitionOutput::of(definition),
            estimates: EstimatesName(estimates),
            judged_at: Moment::of(judged_at),
            github: github.map(str::to_owned),
            conventions: TimeConvention::new(),
            bounds,
            checks,
            damaged_files: DamagedFilesOutput::of(read.damaged()),
            offered,
            currency: wire_names::currency(Currency::Usd),
            notice: NOTICE,
        }
    }

    /// The line of the bounds, in the words of their unit.
    fn bounds_line(&self) -> String {
        let (version, numerator, denominator) = (
            self.bounds.version,
            self.bounds.share_at_most.numerator,
            self.bounds.share_at_most.denominator,
        );
        match self.checks {
            ChecksMembers::Run(_) => format!(
                "bounds: version {version}: no call the paths disagree on, nothing absent or unreadable, a commit judged, and at most {numerator} of {denominator} of the commits judged on an estimate and of the reported cost not settled"
            ),
            ChecksMembers::Work(_) => format!(
                "bounds: version {version}: no call the paths disagree on, nothing absent or unreadable, a commit judged (linked or placed with no link), and at most {numerator} of {denominator} of the linked commits on an estimate, of the placed commits on an estimate, of the calls outside any piece of work, of the calls with no prompt id, of the reported cost tied by an estimate and of the reported cost not settled by work"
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
            self.definition.line(),
            self.estimates.line(),
            format!("judged at: {}", self.judged_at),
            match &self.github {
                None => "github: off (nothing sent)".to_owned(),
                Some(name) => format!("github: {name}"),
            },
            self.bounds_line(),
        ];
        self.checks.lines(&mut lines);
        self.damaged_files.lines(&mut lines);
        self.offered.lines(&mut lines);
        lines.push(format!("currency of the reported cost: {}", self.currency));
        lines.push(format!("notice: {}", self.notice));
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use tokenprobe::domain::cost::Decimal;
    use tokenprobe::domain::outcome::OutcomePart;

    use super::*;

    fn share(part: &str, whole: &str) -> CostShare {
        let part: Decimal = part.parse().expect("a decimal");
        let whole: Decimal = whole.parse().expect("a decimal");
        CostShare::of(part, whole).expect("a share")
    }

    #[test]
    fn every_reason_is_written_with_its_kind_and_only_its_members_and_said_so() {
        let cases: Vec<(Distrust, &str, &str)> = vec![
            (
                Distrust::NoCalls,
                r#"{"kind":"no_calls"}"#,
                "the range has no call",
            ),
            (
                Distrust::PathsDisagree {
                    calls: 4,
                    events: RangeEvents::Received,
                },
                r#"{"kind":"paths_disagree","calls":4}"#,
                "the two paths disagree on 4 calls (see reconcile)",
            ),
            (
                Distrust::PathsDisagree {
                    calls: 4,
                    events: RangeEvents::NoneReceived,
                },
                r#"{"kind":"paths_disagree","calls":4,"events":"none_received"}"#,
                "the two paths disagree on 4 calls: no call of the range was received as an event (none was listened to, or every one was lost); see reconcile, and report for the figures of the transcripts",
            ),
            (
                Distrust::TokensAbsent { calls: 1 },
                r#"{"kind":"tokens_absent","calls":1}"#,
                "1 call with no token count",
            ),
            (
                Distrust::CostAbsent { calls: 2 },
                r#"{"kind":"cost_absent","calls":2}"#,
                "2 calls with no reported cost, which the yield is over",
            ),
            (
                Distrust::UnreadableRecords { count: 3 },
                r#"{"kind":"unreadable_records","count":3}"#,
                "3 unreadable records: what they held is not counted",
            ),
            (
                Distrust::NothingJudged,
                r#"{"kind":"nothing_judged"}"#,
                "no commit is linked to a run of the range",
            ),
            (
                Distrust::EstimateLinks {
                    links: 1,
                    judged: 3,
                },
                r#"{"kind":"estimate_links","links":1,"judged":3}"#,
                "1 of 3 commits judged are linked on an estimate, more than the bounds allow",
            ),
            (
                Distrust::NoCost,
                r#"{"kind":"no_cost"}"#,
                "the reported cost of the range is zero: a yield over it has no value",
            ),
            (
                Distrust::Unsettled {
                    share: share("0.004", "0.01"),
                },
                r#"{"kind":"unsettled","share":{"numerator":"0.004","denominator":"0.01"}}"#,
                "0.4000 (0.004 of 0.01) of the reported cost is in runs not settled, more than the bounds allow",
            ),
        ];
        for (reason, written, said) in cases {
            assert_eq!(
                serde_json::to_string(&ReasonOutput(&reason)).expect("serializes"),
                written,
                "{reason:?}"
            );
            assert_eq!(ReasonOutput(&reason).words(), said, "{reason:?}");
        }
    }

    #[test]
    fn every_reason_by_work_is_written_with_its_kind_and_only_its_members_and_said_so() {
        let cases: Vec<(WorkDistrust, &str, &str)> = vec![
            (
                WorkDistrust::NoCalls,
                r#"{"kind":"no_calls"}"#,
                "the range has no call",
            ),
            (
                WorkDistrust::PathsDisagree {
                    calls: 4,
                    events: RangeEvents::NoneReceived,
                },
                r#"{"kind":"paths_disagree","calls":4,"events":"none_received"}"#,
                "the two paths disagree on 4 calls: no call of the range was received as an event (none was listened to, or every one was lost); see reconcile, and report for the figures of the transcripts",
            ),
            (
                WorkDistrust::TokensAbsent { calls: 1 },
                r#"{"kind":"tokens_absent","calls":1}"#,
                "1 call with no token count",
            ),
            (
                WorkDistrust::CostAbsent { calls: 2 },
                r#"{"kind":"cost_absent","calls":2}"#,
                "2 calls with no reported cost, which the yield is over",
            ),
            (
                WorkDistrust::UnreadableRecords { count: 3 },
                r#"{"kind":"unreadable_records","count":3}"#,
                "3 unreadable records and files place_damaged_files counts (ADR-109, ADR-112): what they held is not counted",
            ),
            (
                WorkDistrust::NothingJudged,
                r#"{"kind":"nothing_judged"}"#,
                "no commit is judged: none is linked and none is placed with no link",
            ),
            (
                WorkDistrust::EstimateLinks {
                    links: 1,
                    judged: 3,
                },
                r#"{"kind":"estimate_links","links":1,"judged":3}"#,
                "1 of 3 commits judged are linked on an estimate, more than the bounds allow",
            ),
            (
                WorkDistrust::EstimatePlaced {
                    placed: 2,
                    judged: 5,
                },
                r#"{"kind":"estimate_placed","placed":2,"judged":5}"#,
                "2 of 5 commits placed with no link are tied by an estimate, more than the bounds allow",
            ),
            (
                WorkDistrust::OutsideWork { calls: 3, of: 10 },
                r#"{"kind":"outside_work","calls":3,"of":10}"#,
                "3 of 10 calls are outside any piece of work, more than the bounds allow",
            ),
            (
                WorkDistrust::NoPromptId { calls: 2, of: 10 },
                r#"{"kind":"no_prompt_id","calls":2,"of":10}"#,
                "2 of 10 calls carry no prompt id, more than the bounds allow",
            ),
            (
                WorkDistrust::NoCost,
                r#"{"kind":"no_cost"}"#,
                "the reported cost of the range is zero: a yield over it has no value",
            ),
            (
                WorkDistrust::EstimateTies {
                    share: share("0.002", "0.01"),
                },
                r#"{"kind":"estimate_ties","share":{"numerator":"0.002","denominator":"0.01"}}"#,
                "0.2000 (0.002 of 0.01) of the reported cost is tied to a piece of work by an estimate, more than the bounds allow",
            ),
            (
                WorkDistrust::UnsettledWork {
                    share: share("0.004", "0.01"),
                },
                r#"{"kind":"unsettled_work","share":{"numerator":"0.004","denominator":"0.01"}}"#,
                "0.4000 (0.004 of 0.01) of the reported cost is not settled by work, more than the bounds allow",
            ),
        ];
        for (reason, written, said) in cases {
            assert_eq!(
                serde_json::to_string(&WorkReasonOutput(&reason)).expect("serializes"),
                written,
                "{reason:?}"
            );
            assert_eq!(WorkReasonOutput(&reason).words(), said, "{reason:?}");
        }
    }

    /// A set by piece of work as it is written: A of part yield, open now,
    /// with calls in both ties, and C of part yield with no call tied by
    /// record, counted apart from the spread.
    fn work_set(estimate: Option<TieFiguresOutput>) -> WorkSetOutput {
        WorkSetOutput {
            cost_yield: CostShareOutput {
                numerator: "8".to_owned(),
                denominator: "10".to_owned(),
            },
            four_summed: Some(CountShareOutput {
                numerator: 80,
                denominator: 100,
            }),
            output_only: None,
            baseline: BaselineName(Baseline::NotKept),
            per_yielded_work: Some(PerYieldedOutput {
                tokens: 100,
                cost: "10".to_owned(),
                works: 2,
            }),
            spread: WorkSpreadOutput {
                works: 1,
                works_without_record_call: 1,
                lowest_cost: Some("8".to_owned()),
                highest_cost: Some("8".to_owned()),
                lowest_tokens: Some(80),
                highest_tokens: Some(80),
            },
            works: vec![WorkFiguresOutput {
                work: "A".to_owned(),
                part: "yield",
                open: true,
                record: TieFiguresOutput {
                    calls: 1,
                    tokens: 80,
                    cost: "8".to_owned(),
                },
                estimate,
            }],
            counts: WorkCountsOutput {
                commits_linked: 1,
                commits_placed: 1,
                works: 1,
                calls: 3,
            },
        }
    }

    #[test]
    fn a_trusted_measure_by_work_is_written_as_these_bytes_and_said_so() {
        let offered = WorkOfferedOutput::Measure(Box::new(work_set(Some(TieFiguresOutput {
            calls: 1,
            tokens: 10,
            cost: "1".to_owned(),
        }))));
        assert_eq!(
            serde_json::to_string(&offered).expect("serializes"),
            concat!(
                r#"{"trusted":true,"reasons":[],"measure":null,"measure_by_work":{"#,
                r#""yield":{"numerator":"8","denominator":"10"},"#,
                r#""four_summed":{"numerator":80,"denominator":100},"output_only":null,"#,
                r#""baseline":"not_kept","#,
                r#""per_yielded_work":{"tokens":100,"cost":"10","works":2},"#,
                r#""spread":{"works":1,"works_without_record_call":1,"lowest_cost":"8","highest_cost":"8","lowest_tokens":80,"highest_tokens":80},"#,
                r#""works":[{"work":"A","part":"yield","open":true,"#,
                r#""record":{"calls":1,"tokens":80,"cost":"8"},"#,
                r#""estimate":{"calls":1,"tokens":10,"cost":"1"}}],"#,
                r#""counts":{"commits_linked":1,"commits_placed":1,"works":1,"calls":3}}}"#
            )
        );
        let mut lines = Vec::new();
        offered.lines(&mut lines);
        assert_eq!(
            lines,
            vec![
                "trusted: yes",
                "yield over the reported cost, tied by record: 0.8000 (8 of 10)",
                "yield over the four kinds of tokens summed, tied by record: 0.8000 (80 of 100)",
                "yield over output tokens, tied by record: none (no such token in the range)",
                "baseline: none kept",
                "the range beside its pieces of work of part yield: tokens 100, reported cost 10, pieces of work 2",
                "spread over the pieces of work of part yield with a call tied by record: 1 pieces of work; reported cost lowest 8, highest 8; tokens lowest 80, highest 80; of part yield with no call tied by record, not spread: 1",
                "work A: yield, open now; record: calls 1, tokens 80, reported cost 8; estimate: calls 1, tokens 10, reported cost 1",
                "counts: commits 1 linked, 1 placed with no link; pieces of work 1; calls 3",
            ]
        );
    }

    #[test]
    fn a_measure_by_work_that_excludes_estimates_writes_no_estimate_tie_and_says_so() {
        let offered = WorkOfferedOutput::Measure(Box::new(work_set(None)));
        let written = serde_json::to_string(&offered).expect("serializes");
        assert!(
            written.contains(r#""record":{"calls":1,"tokens":80,"cost":"8"},"estimate":null}"#),
            "{written}"
        );
        let mut lines = Vec::new();
        offered.lines(&mut lines);
        assert!(
            lines.contains(
                &"work A: yield, open now; record: calls 1, tokens 80, reported cost 8; estimate: not counted (estimates excluded)"
                    .to_owned()
            ),
            "{lines:?}"
        );
    }

    fn checks() -> ChecksOutput {
        ChecksOutput {
            calls: 1,
            disagreeing: 0,
            agreement: None,
            tokens_absent: 0,
            cost_absent: 0,
            unreadable_records: 0,
            unreadable_beside: 0,
            commits_judged: 1,
            estimate_links: 0,
            cost: "1".to_owned(),
            unsettled_cost: "0".to_owned(),
        }
    }

    /// The words of a part, as the text writes them.
    fn words_of(part: OutcomePart) -> String {
        PartName(part).words()
    }

    #[test]
    fn the_text_names_every_part_whose_cost_is_counted_as_not_settled_and_no_other() {
        let mut lines = Vec::new();
        checks().lines(&mut lines);
        let line = lines
            .iter()
            .find(|line| line.starts_with("  reported cost: "))
            .expect("the reported cost line");
        let open = line.find("not settled (").expect("a parenthesis") + "not settled (".len();
        let close = open + line[open..].find(')').expect("a closed parenthesis");
        let named: Vec<&str> = line[open..close].split(", ").collect();
        let unsettled = unsettled_parts();
        let expected: Vec<String> = unsettled.iter().copied().map(words_of).collect();
        assert_eq!(named, expected);
        for part in OutcomePart::ALL {
            if !unsettled.contains(&part) {
                assert!(
                    !named.contains(&words_of(part).as_str()),
                    "{part:?} is named as not settled"
                );
            }
        }
    }
}
