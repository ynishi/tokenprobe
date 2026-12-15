//! The output of `measure`: the definition and the bounds judged under, the
//! checks of the measurement, whether the figures can be trusted and, only when
//! they can, the measure as a set (REQ-28, REQ-29, REQ-31, REQ-32).
//!
//! It writes what [`MeasureReport`] holds and decides nothing; every kind is
//! named by [`wire_names`]. A share is written as its two numbers, exactly, and
//! a `value` beside them, their quotient as a float, for reading only: the two
//! numbers are the figure. A share over nothing is `null` (REQ-31). When the
//! figures cannot be trusted `measure` is `null` and `reasons` says why; there
//! is no member a yield could be read from.

use serde::Serialize;
use tokenprobe::domain::cost::{Currency, Decimal};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::measure::{
    CostShare, Distrust, MeasureReport, MeasureSet, Offered, TrustBounds, TrustChecks,
};
use tokenprobe::domain::reconcile::Ratio;
use tokenprobe::infra::rfc3339::time_text;
use tokenprobe::infra::wire_names;

use super::outcomes::{DefinitionOutput, estimates_line};
use super::{Location, NOTICE, VERSION, ledger_line};

/// The result of `measure`.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct MeasureOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    definition: DefinitionOutput,
    estimates: &'static str,
    judged_at: String,
    github: Option<String>,
    bounds: BoundsOutput,
    checks: ChecksOutput,
    trusted: bool,
    reasons: Vec<ReasonOutput>,
    measure: Option<SetOutput>,
    currency: &'static str,
    notice: &'static str,
}

/// The bounds, by version and the share they allow.
#[derive(Debug, PartialEq, Serialize)]
struct BoundsOutput {
    version: &'static str,
    share_at_most: CountShareOutput,
}

/// A share of two counts.
#[derive(Debug, PartialEq, Serialize)]
struct CountShareOutput {
    part: u64,
    whole: u64,
    value: f64,
}

impl CountShareOutput {
    fn of(ratio: Ratio) -> Self {
        Self {
            part: ratio.numerator(),
            whole: ratio.denominator(),
            value: quotient(ratio.numerator() as f64, ratio.denominator() as f64),
        }
    }

    fn words(&self) -> String {
        format!("{:.4} ({} of {})", self.value, self.part, self.whole)
    }
}

/// A share of two costs, each written exactly.
#[derive(Debug, PartialEq, Serialize)]
struct CostShareOutput {
    part: String,
    whole: String,
    value: f64,
}

/// A decimal as a float, for reading only.
fn approximate(decimal: &Decimal) -> f64 {
    decimal.to_string().parse().unwrap_or(f64::NAN)
}

/// `part / whole`; the whole of a share is never zero.
fn quotient(part: f64, whole: f64) -> f64 {
    part / whole
}

impl CostShareOutput {
    fn of(share: &CostShare) -> Self {
        Self {
            part: share.part().to_string(),
            whole: share.whole().to_string(),
            value: quotient(approximate(share.part()), approximate(share.whole())),
        }
    }

    fn words(&self) -> String {
        format!("{:.4} ({} of {})", self.value, self.part, self.whole)
    }
}

/// What the measurement itself shows (REQ-28).
#[derive(Debug, PartialEq, Serialize)]
struct ChecksOutput {
    calls: u64,
    disagreeing: u64,
    agreement: Option<CountShareOutput>,
    tokens_absent: u64,
    cost_absent: u64,
    unreadable_records: u64,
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
        lines.push(format!("  unreadable records: {}", self.unreadable_records));
        lines.push(format!(
            "  commits judged: {}, of them linked on an estimate: {}",
            self.commits_judged, self.estimate_links
        ));
        lines.push(format!(
            "  reported cost: {}, of it in runs not settled (unknown, mixed, no link): {}",
            self.cost, self.unsettled_cost
        ));
    }
}

/// One reason the figures are not trusted, with what was found.
#[derive(Debug, PartialEq, Serialize)]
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
            calls_words(*calls)
        ),
        Distrust::TokensAbsent { calls } => format!("{} with no token count", calls_words(*calls)),
        Distrust::CostAbsent { calls } => format!(
            "{} with no reported cost, which the yield is over",
            calls_words(*calls)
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

/// `1 call`, `2 calls`.
fn calls_words(count: u64) -> String {
    if count == 1 {
        "1 call".to_owned()
    } else {
        format!("{count} calls")
    }
}

/// The spread over the sessions.
#[derive(Debug, PartialEq, Serialize)]
struct SpreadOutput {
    sessions_with_share: u64,
    sessions_without_share: u64,
    lowest: Option<CostShareOutput>,
    highest: Option<CostShareOutput>,
}

/// What a measure rests on.
#[derive(Debug, PartialEq, Serialize)]
struct CountsOutput {
    commits: u64,
    sessions: u64,
    calls: u64,
}

/// The measure as a set (REQ-29).
#[derive(Debug, PartialEq, Serialize)]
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
    /// The output of `measure`, the measure of a range.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        report: &MeasureReport,
        github: Option<&str>,
    ) -> Self {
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
            judged_at: time_text(report.judged_at()),
            github: github.map(str::to_owned),
            bounds: BoundsOutput {
                version: bounds.version(),
                share_at_most: CountShareOutput {
                    part: share.numerator(),
                    whole: share.denominator(),
                    value: quotient(share.numerator() as f64, share.denominator() as f64),
                },
            },
            checks: ChecksOutput::of(report.checks()),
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
                self.bounds.share_at_most.part,
                self.bounds.share_at_most.whole
            ),
        ];
        self.checks.lines(&mut lines);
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
