//! The output of `measure`: the definition and the bounds judged under, the
//! checks of the measurement, whether the figures can be trusted and, only when
//! they can, the measure as a set (REQ-28, REQ-29, REQ-31, REQ-32).
//!
//! It writes what [`MeasureReport`] holds and decides nothing; every kind is
//! named by [`wire_names`]. A share is written as its two numbers and nothing
//! else, `numerator` and `denominator`, as `reconcile` and `links` write a
//! share of counts: the two numbers are the figure, and no float is made of
//! them. A share of counts has two JSON integers; a share of costs has two
//! decimals, each a JSON string, exactly as the core prints it. The text says a
//! quotient beside the two numbers, for reading only, and it is made there. A
//! share over nothing is `null` (REQ-31). When the figures cannot be trusted
//! `measure` is `null` and `reasons` says why; there is no member a yield could
//! be read from.
//!
//! `judged_at` is a `Moment`, stated by `conventions.time`.

use serde::Serialize;
use tokenprobe::app::measure::ReadMeasure;
use tokenprobe::domain::cost::Currency;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::measure::{
    CostShare, Distrust, MeasureReport, MeasureSet, Offered, TrustBounds, TrustChecks,
    unsettled_parts,
};
use tokenprobe::domain::reconcile::Ratio;
use tokenprobe::infra::wire_names;

use super::outcomes::{DefinitionOutput, estimates_line};
use super::{
    DamagedFilesOutput, Location, Moment, NOTICE, TimeConvention, VERSION, calls_phrase,
    ledger_line,
};

/// The result of `measure`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct MeasureOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    definition: DefinitionOutput,
    estimates: &'static str,
    judged_at: Moment,
    github: Option<String>,
    conventions: TimeConvention,
    bounds: BoundsOutput,
    checks: ChecksOutput,
    /// The files of the ledger that could not be read; for a measure of the
    /// whole ledger they count in `checks.unreadable_records`, and for one of a
    /// session in `checks.unreadable_beside` (ADR-84).
    damaged_files: DamagedFilesOutput,
    trusted: bool,
    reasons: Vec<ReasonOutput>,
    measure: Option<SetOutput>,
    currency: &'static str,
    notice: &'static str,
}

/// The bounds, by version and the share they allow.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct BoundsOutput {
    version: &'static str,
    share_at_most: CountShareOutput,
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
        .map(|part| wire_names::outcome_part(part).replace('_', " "))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One reason the figures are not trusted, with what was found.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ReasonOutput {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    calls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    links: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    judged: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    share: Option<CostShareOutput>,
    /// What the text says of it, from the same reason.
    #[serde(skip)]
    words: String,
}

impl ReasonOutput {
    fn of(reason: &Distrust) -> Self {
        let mut out = Self {
            words: reason_words(reason),
            kind: wire_names::distrust(reason),
            calls: None,
            count: None,
            links: None,
            judged: None,
            share: None,
        };
        match reason {
            Distrust::NoCalls | Distrust::NothingJudged | Distrust::NoCost => {}
            Distrust::PathsDisagree { calls }
            | Distrust::TokensAbsent { calls }
            | Distrust::CostAbsent { calls } => out.calls = Some(*calls),
            Distrust::UnreadableRecords { count } => out.count = Some(*count),
            Distrust::EstimateLinks { links, judged } => {
                out.links = Some(*links);
                out.judged = Some(*judged);
            }
            Distrust::Unsettled { share } => out.share = Some(CostShareOutput::of(share)),
        }
        out
    }
}

/// What the text says of a reason.
fn reason_words(reason: &Distrust) -> String {
    match reason {
        Distrust::NoCalls => "the range has no call".to_owned(),
        Distrust::PathsDisagree { calls } => format!(
            "the two paths disagree on {} (see reconcile)",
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

/// The spread over the sessions.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SpreadOutput {
    sessions_with_share: u64,
    sessions_without_share: u64,
    lowest: Option<CostShareOutput>,
    highest: Option<CostShareOutput>,
}

/// What a measure rests on.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CountsOutput {
    commits: u64,
    sessions: u64,
    calls: u64,
}

/// The measure as a set (REQ-29).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SetOutput {
    #[serde(rename = "yield")]
    cost_yield: CostShareOutput,
    four_summed: Option<CountShareOutput>,
    output_only: Option<CountShareOutput>,
    baseline: &'static str,
    spread: SpreadOutput,
    counts: CountsOutput,
}

impl SetOutput {
    fn of(set: &MeasureSet) -> Self {
        let spread = set.spread();
        let (lowest, highest) = match spread.range() {
            Some((lowest, highest)) => (
                Some(CostShareOutput::of(lowest)),
                Some(CostShareOutput::of(highest)),
            ),
            None => (None, None),
        };
        Self {
            cost_yield: CostShareOutput::of(set.cost_yield()),
            four_summed: set.four_summed().map(CountShareOutput::of),
            output_only: set.output_only().map(CountShareOutput::of),
            baseline: wire_names::baseline(set.baseline()),
            spread: SpreadOutput {
                sessions_with_share: spread.with_share(),
                sessions_without_share: spread.without_share(),
                lowest,
                highest,
            },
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
        lines.push(match self.baseline {
            "not_kept" => "baseline: none kept".to_owned(),
            other => format!("baseline: {}", other.replace('_', " ")),
        });
        lines.push(match (&self.spread.lowest, &self.spread.highest) {
            (Some(lowest), Some(highest)) => format!(
                "spread over sessions: lowest {}, highest {}; sessions with a share {}, without {}",
                lowest.words(),
                highest.words(),
                self.spread.sessions_with_share,
                self.spread.sessions_without_share
            ),
            _ => format!(
                "spread over sessions: none (no session has a reported cost); sessions without a share {}",
                self.spread.sessions_without_share
            ),
        });
        lines.push(format!(
            "counts: commits {}, sessions {}, calls {}",
            self.counts.commits, self.counts.sessions, self.counts.calls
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
        let report: &MeasureReport = read.report();
        let bounds: &TrustBounds = report.bounds();
        let share = bounds.share();
        let (trusted, reasons, measure) = match report.offered() {
            Offered::Measure(set) => (true, Vec::new(), Some(SetOutput::of(set))),
            Offered::Withheld(reasons) => (
                false,
                reasons.as_slice().iter().map(ReasonOutput::of).collect(),
                None,
            ),
        };
        Self {
            v: VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            definition: DefinitionOutput::of(report.definition()),
            estimates: wire_names::estimates_switch(report.estimates()),
            judged_at: Moment::of(report.judged_at()),
            github: github.map(str::to_owned),
            conventions: TimeConvention::new(),
            bounds: BoundsOutput {
                version: bounds.version(),
                share_at_most: CountShareOutput {
                    numerator: share.numerator(),
                    denominator: share.denominator(),
                },
            },
            checks: ChecksOutput::of(report.checks()),
            damaged_files: DamagedFilesOutput::of(read.damaged()),
            trusted,
            reasons,
            measure,
            currency: wire_names::currency(Currency::Usd),
            notice: NOTICE,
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
            estimates_line(self.estimates),
            format!("judged at: {}", self.judged_at),
            match &self.github {
                None => "github: off (nothing sent)".to_owned(),
                Some(name) => format!("github: {name}"),
            },
            format!(
                "bounds: version {}: no call the paths disagree on, nothing absent or unreadable, a commit judged, and at most {} of {} of the commits judged on an estimate and of the reported cost not settled",
                self.bounds.version,
                self.bounds.share_at_most.numerator,
                self.bounds.share_at_most.denominator
            ),
        ];
        self.checks.lines(&mut lines);
        self.damaged_files.lines(&mut lines);
        if self.trusted {
            lines.push("trusted: yes".to_owned());
        } else {
            lines.push("trusted: no".to_owned());
            for reason in &self.reasons {
                lines.push(format!("  {}", reason.words));
            }
            lines.push("measure: none offered, as the figures cannot be trusted".to_owned());
        }
        if let Some(set) = &self.measure {
            set.lines(&mut lines);
        }
        lines.push(format!("currency of the reported cost: {}", self.currency));
        lines.push(format!("notice: {}", self.notice));
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use tokenprobe::domain::outcome::OutcomePart;

    use super::*;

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
        wire_names::outcome_part(part).replace('_', " ")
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
