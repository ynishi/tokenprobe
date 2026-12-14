//! Measures: whether the figures of a range can be trusted, judged first, and
//! only then the yield as a set (REQ-28, REQ-29, REQ-31, REQ-32; ADR-25,
//! ADR-26, ADR-30).
//!
//! ```text
//! MeasureReport::of(account, reconciliation, unreadable_records)
//!   |-- TrustChecks::of            what the measurement itself shows:
//!   |     calls of the range, calls where the two paths disagree, calls with
//!   |     tokens or a reported cost absent, unreadable records, commits judged,
//!   |     links on an estimate, reported cost of the range and of the runs not
//!   |     settled (unknown + mixed + no link)
//!   |-- TrustChecks::judge(bounds)  Ok, or every reason it fails, in one order:
//!   |     no calls                                  -> no_calls (alone)
//!   |     a call the paths disagree on              -> paths_disagree
//!   |     tokens absent / cost absent               -> tokens_absent / cost_absent
//!   |     an unreadable record                      -> unreadable_records
//!   |     no commit judged                          -> nothing_judged
//!   |     links on an estimate above the share      -> estimate_links
//!   |     reported cost of the range is zero        -> no_cost
//!   |     cost not settled above the share          -> unsettled
//!   `-- Offered = Measure(MeasureSet)               when the checks pass
//!               | Withheld(NonEmpty<Distrust>)      otherwise: no value at all
//!
//! MeasureSet: yield over the reported cost (ADR-26), the yield over the four
//!             kinds of tokens summed and over output tokens beside it, the
//!             baseline (none is kept, ADR-25), the spread over sessions, and
//!             the counts it rests on
//! ```
//!
//! Invariants:
//!
//! - A measure is never offered alone: [`Offered::Measure`] holds the whole
//!   set, and the report always holds the checks, the definition and the
//!   bounds it was judged under (REQ-29).
//! - A measure that cannot be trusted has no value to show: [`Offered::Withheld`]
//!   carries the reasons and nothing else, so no output can print a yield the
//!   checks refused (REQ-28).
//! - A share is never a float and never divides: a share of a cost is the two
//!   decimals ([`CostShare`]), a share of a count the two counts ([`Ratio`]),
//!   and a share over nothing has no value (REQ-31). A bound is compared by
//!   multiplying across.
//! - One report is of one definition (REQ-32), named by its id, version, day
//!   and digest; no baseline of another is read, and none is kept (ADR-25).
//! - The checks are of the same range as the account: the caller gives the
//!   reconciliation of the calls the account split, and a reconciliation of
//!   another number of calls is refused ([`MeasureError::Range`]).
//!
//! # The bounds
//!
//! [`TrustBounds::V1`]: no call where the two paths disagree, no token count or
//! reported cost absent, no unreadable record, at least one commit judged, and
//! at most one tenth of the commits judged linked on an estimate and of the
//! reported cost in runs not settled. One tenth is the most what the checks
//! cannot vouch for may move a yield, the width ADR-25 asks of a baseline. A
//! run whose commits are pending is settled for this: the state is what the
//! definition says of it now.
//!
//! # Errors
//!
//! [`MeasureError`]: a sum or a product of the figures does not fit its type
//! (see [`crate::domain::totals`]), or the reconciliation is not of the
//! account's range.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::domain::call::{Standing, Verdict};
use crate::domain::cost::{Decimal, DecimalError};
use crate::domain::ids::SessionId;
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::EvidencePolicy;
use crate::domain::nonempty::NonEmpty;
use crate::domain::outcome::{DefinitionRef, OutcomeAccount, OutcomePart, OutcomeState};
use crate::domain::reconcile::{Ratio, Reconciliation};
use crate::domain::time::Timestamp;
use crate::domain::tokens::TokenError;
use crate::domain::totals::ScopeView;

/// Why a measure cannot be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MeasureError {
    /// A sum of tokens does not fit.
    #[error("a token sum failed")]
    Tokens(#[from] TokenError),
    /// A sum or product of costs does not fit.
    #[error("a cost sum failed")]
    Cost(#[from] DecimalError),
    /// The reconciliation is of another range than the account's.
    #[error("the reconciliation has {reconciled} calls and the account {split}")]
    Range {
        /// The calls reconciled.
        reconciled: u64,
        /// The calls the account split.
        split: u64,
    },
}

// ---- shares ---------------------------------------------------------------------

/// One reported cost over another, kept as the two decimals; the whole is never
/// zero (REQ-31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostShare {
    part: Decimal,
    whole: Decimal,
}

impl CostShare {
    /// `part` over `whole`, or `None` when `whole` is zero.
    pub fn of(part: Decimal, whole: Decimal) -> Option<CostShare> {
        if whole == Decimal::zero() {
            None
        } else {
            Some(Self { part, whole })
        }
    }

    /// The part.
    pub fn part(&self) -> &Decimal {
        &self.part
    }

    /// The whole; never zero.
    pub fn whole(&self) -> &Decimal {
        &self.whole
    }

    /// How two shares compare, by multiplying across.
    fn checked_cmp(&self, other: &CostShare) -> Result<Ordering, DecimalError> {
        let left = self.part.checked_mul(&other.whole)?;
        let right = other.part.checked_mul(&self.whole)?;
        left.checked_cmp(&right)
    }
}

/// The most a share may be, as a fraction of two counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fraction {
    numerator: u64,
    denominator: u64,
}

impl Fraction {
    /// The part.
    pub fn numerator(&self) -> u64 {
        self.numerator
    }

    /// The whole; never zero.
    pub fn denominator(&self) -> u64 {
        self.denominator
    }

    /// Whether `part` over `whole` is above this fraction, by multiplying
    /// across. Nothing over nothing is not above it.
    fn exceeded_by_counts(&self, part: u64, whole: u64) -> bool {
        u128::from(part) * u128::from(self.denominator)
            > u128::from(whole) * u128::from(self.numerator)
    }

    /// Whether `part` over `whole` is above this fraction, by multiplying
    /// across.
    fn exceeded_by_costs(&self, part: &Decimal, whole: &Decimal) -> Result<bool, DecimalError> {
        let left = part.checked_mul_count(self.denominator)?;
        let right = whole.checked_mul_count(self.numerator)?;
        Ok(left.checked_cmp(&right)? == Ordering::Greater)
    }
}

// ---- the bounds and the checks ---------------------------------------------------

/// The bounds the checks are judged under, with the version they are reported
/// with (REQ-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustBounds {
    version: &'static str,
    share: Fraction,
}

impl TrustBounds {
    /// The first bounds; see the module doc.
    pub const V1: TrustBounds = TrustBounds {
        version: "1",
        share: Fraction {
            numerator: 1,
            denominator: 10,
        },
    };

    /// The version the bounds are named by.
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// The most the links on an estimate and the cost not settled may be, each
    /// of its whole.
    pub fn share(&self) -> Fraction {
        self.share
    }
}

/// Why the figures of a range cannot be trusted, each with what it was found
/// to be (REQ-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Distrust {
    /// The range has no call: there is nothing to measure.
    NoCalls,
    /// The two paths disagree on these calls (ADR-30): the record is missing a
    /// call, the events are missing one, or a finding points to a disagreement.
    PathsDisagree {
        /// The calls.
        calls: u64,
    },
    /// These calls have no token count.
    TokensAbsent {
        /// The calls.
        calls: u64,
    },
    /// These calls have no reported cost, which the yield is over (ADR-26).
    CostAbsent {
        /// The calls.
        calls: u64,
    },
    /// The ledger keeps inputs that could not be read: what they held is not
    /// counted anywhere.
    UnreadableRecords {
        /// The records.
        count: u64,
    },
    /// No commit is linked to a run of the range, so no cost is attributed.
    NothingJudged,
    /// More of the commits judged than the bounds allow are linked on an
    /// estimate.
    EstimateLinks {
        /// The links on an estimate.
        links: u64,
        /// The commits judged.
        judged: u64,
    },
    /// The reported cost of the range is zero: a yield over it has no value.
    NoCost,
    /// More of the reported cost than the bounds allow is in runs whose commits
    /// are unknown, differ in state, or are not linked.
    Unsettled {
        /// The cost not settled, over the cost of the range.
        share: CostShare,
    },
}

/// What the measurement itself shows over a range (REQ-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustChecks {
    calls: u64,
    disagreeing: u64,
    agreement: Option<Ratio>,
    tokens_absent: u64,
    cost_absent: u64,
    unreadable_records: u64,
    judged: u64,
    estimate_links: u64,
    cost: Decimal,
    unsettled_cost: Decimal,
}

/// The parts whose runs are not settled.
const UNSETTLED: [OutcomePart; 3] = [
    OutcomePart::State(OutcomeState::Unknown),
    OutcomePart::Mixed,
    OutcomePart::NoLink,
];

/// The reported cost of a scope; the calls without one are counted apart.
fn cost_of(view: ScopeView<'_>) -> Decimal {
    view.totals().reported_cost().value().amount().clone()
}

impl TrustChecks {
    /// The checks of the account's range, with the reconciliation of the same
    /// calls and the number of records the ledger could not read.
    ///
    /// # Errors
    ///
    /// [`MeasureError`]: a sum does not fit, or the reconciliation is of
    /// another range.
    pub fn of(
        account: &OutcomeAccount,
        reconciliation: &Reconciliation,
        unreadable_records: u64,
    ) -> Result<TrustChecks, MeasureError> {
        let split = account.runs();
        let all = split.all().totals();
        if reconciliation.calls() != all.calls() {
            return Err(MeasureError::Range {
                reconciled: reconciliation.calls(),
                split: all.calls(),
            });
        }
        let disagreeing = Standing::ALL
            .iter()
            .filter(|standing| standing.verdict() == Verdict::Disagree)
            .fold(0u64, |sum, standing| {
                sum.saturating_add(reconciliation.standings().get(*standing))
            });
        let mut unsettled_cost = Decimal::zero();
        for part in UNSETTLED {
            unsettled_cost = unsettled_cost.checked_add(&cost_of(split.part(part)))?;
        }
        let units = account.units();
        Ok(TrustChecks {
            calls: all.calls(),
            disagreeing,
            agreement: reconciliation.comparable_agreement(),
            tokens_absent: all.tokens().absent(),
            cost_absent: all.reported_cost().absent(),
            unreadable_records,
            judged: count(units.len()),
            estimate_links: count(
                units
                    .iter()
                    .filter(|unit| unit.link() == Strength::Estimate)
                    .count(),
            ),
            cost: all.reported_cost().value().amount().clone(),
            unsettled_cost,
        })
    }

    /// Every reason the checks fail the bounds, in the order of the module
    /// doc, or nothing when they pass.
    ///
    /// # Errors
    ///
    /// [`MeasureError::Cost`]: a product of the costs does not fit.
    pub fn judge(&self, bounds: &TrustBounds) -> Result<Option<NonEmpty<Distrust>>, MeasureError> {
        if self.calls == 0 {
            return Ok(Some(NonEmpty::with_head(Distrust::NoCalls, vec![])));
        }
        let mut reasons = Vec::new();
        if self.disagreeing > 0 {
            reasons.push(Distrust::PathsDisagree {
                calls: self.disagreeing,
            });
        }
        if self.tokens_absent > 0 {
            reasons.push(Distrust::TokensAbsent {
                calls: self.tokens_absent,
            });
        }
        if self.cost_absent > 0 {
            reasons.push(Distrust::CostAbsent {
                calls: self.cost_absent,
            });
        }
        if self.unreadable_records > 0 {
            reasons.push(Distrust::UnreadableRecords {
                count: self.unreadable_records,
            });
        }
        if self.judged == 0 {
            reasons.push(Distrust::NothingJudged);
        } else if bounds
            .share
            .exceeded_by_counts(self.estimate_links, self.judged)
        {
            reasons.push(Distrust::EstimateLinks {
                links: self.estimate_links,
                judged: self.judged,
            });
        }
        match CostShare::of(self.unsettled_cost.clone(), self.cost.clone()) {
            None => reasons.push(Distrust::NoCost),
            Some(share) => {
                if bounds.share.exceeded_by_costs(share.part(), share.whole())? {
                    reasons.push(Distrust::Unsettled { share });
                }
            }
        }
        Ok(NonEmpty::new(reasons))
    }

    /// The calls of the range.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// The calls the two paths disagree on.
    pub fn disagreeing(&self) -> u64 {
        self.disagreeing
    }

    /// The calls that agree over the calls both paths can be asked about, or
    /// `None` when there are none.
    pub fn agreement(&self) -> Option<Ratio> {
        self.agreement
    }

    /// The calls with no token count.
    pub fn tokens_absent(&self) -> u64 {
        self.tokens_absent
    }

    /// The calls with no reported cost.
    pub fn cost_absent(&self) -> u64 {
        self.cost_absent
    }

    /// The records the ledger could not read.
    pub fn unreadable_records(&self) -> u64 {
        self.unreadable_records
    }

    /// The commits judged.
    pub fn judged(&self) -> u64 {
        self.judged
    }

    /// The commits judged that are linked on an estimate.
    pub fn estimate_links(&self) -> u64 {
        self.estimate_links
    }

    /// The reported cost of the range, over the calls that have one.
    pub fn cost(&self) -> &Decimal {
        &self.cost
    }

    /// The reported cost of the runs not settled.
    pub fn unsettled_cost(&self) -> &Decimal {
        &self.unsettled_cost
    }
}

/// A count of items in memory as a `u64`.
fn count(items: usize) -> u64 {
    u64::try_from(items).unwrap_or(u64::MAX)
}

// ---- the set ---------------------------------------------------------------------

/// The baseline a measure is reported with (REQ-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// None is kept: there are not yet enough linked sessions of real work
    /// under one definition to tell a level from its spread (ADR-25).
    NotKept,
}

/// The yield of each session of the range over its reported cost: the lowest
/// and the highest, and how many sessions had a share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSpread {
    with_share: u64,
    without_share: u64,
    range: Option<(CostShare, CostShare)>,
}

impl SessionSpread {
    /// The sessions whose reported cost is above zero.
    pub fn with_share(&self) -> u64 {
        self.with_share
    }

    /// The sessions whose reported cost is zero: they have no share (REQ-31).
    pub fn without_share(&self) -> u64 {
        self.without_share
    }

    /// The lowest share and the highest, or `None` when no session has one.
    pub fn range(&self) -> Option<&(CostShare, CostShare)> {
        self.range.as_ref()
    }

    fn of(account: &OutcomeAccount) -> Result<SessionSpread, MeasureError> {
        let yield_part = OutcomePart::State(OutcomeState::Yield);
        let mut sessions: BTreeMap<&SessionId, (Decimal, Decimal)> = BTreeMap::new();
        for (run, part, view) in account.runs().runs() {
            let cost = cost_of(view);
            let entry = sessions
                .entry(run.session())
                .or_insert_with(|| (Decimal::zero(), Decimal::zero()));
            if part == yield_part {
                entry.0 = entry.0.checked_add(&cost)?;
            }
            entry.1 = entry.1.checked_add(&cost)?;
        }
        let mut spread = SessionSpread {
            with_share: 0,
            without_share: 0,
            range: None,
        };
        for (part, whole) in sessions.into_values() {
            let Some(share) = CostShare::of(part, whole) else {
                spread.without_share = spread.without_share.saturating_add(1);
                continue;
            };
            spread.with_share = spread.with_share.saturating_add(1);
            spread.range = Some(match spread.range.take() {
                None => (share.clone(), share),
                Some((lowest, highest)) => {
                    let lowest = if share.checked_cmp(&lowest)? == Ordering::Less {
                        share.clone()
                    } else {
                        lowest
                    };
                    let highest = if share.checked_cmp(&highest)? == Ordering::Greater {
                        share
                    } else {
                        highest
                    };
                    (lowest, highest)
                }
            });
        }
        Ok(spread)
    }
}

/// What a measure rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasureCounts {
    commits: u64,
    sessions: u64,
    calls: u64,
}

impl MeasureCounts {
    /// The commits judged.
    pub fn commits(&self) -> u64 {
        self.commits
    }

    /// The sessions with a call in the range.
    pub fn sessions(&self) -> u64 {
        self.sessions
    }

    /// The calls of the range.
    pub fn calls(&self) -> u64 {
        self.calls
    }
}

/// The yield as a set (REQ-29): only made when the checks pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasureSet {
    cost_yield: CostShare,
    four_summed: Option<Ratio>,
    output_only: Option<Ratio>,
    baseline: Baseline,
    spread: SessionSpread,
    counts: MeasureCounts,
}

impl MeasureSet {
    /// The reported cost of the runs whose commits are a yield, over that of
    /// the range (ADR-26).
    pub fn cost_yield(&self) -> &CostShare {
        &self.cost_yield
    }

    /// The same over the four kinds of tokens summed, or `None` when the range
    /// has no token.
    pub fn four_summed(&self) -> Option<Ratio> {
        self.four_summed
    }

    /// The same over output tokens, or `None` when the range has none.
    pub fn output_only(&self) -> Option<Ratio> {
        self.output_only
    }

    /// The baseline.
    pub fn baseline(&self) -> Baseline {
        self.baseline
    }

    /// The spread over the sessions.
    pub fn spread(&self) -> &SessionSpread {
        &self.spread
    }

    /// What the measure rests on.
    pub fn counts(&self) -> MeasureCounts {
        self.counts
    }

    /// The set of a range whose checks passed, with its yield over the reported
    /// cost already made.
    fn of(
        account: &OutcomeAccount,
        checks: &TrustChecks,
        cost_yield: CostShare,
    ) -> Result<MeasureSet, MeasureError> {
        let split = account.runs();
        let all = split.all().totals();
        let yields = split.part(OutcomePart::State(OutcomeState::Yield));
        let yields = yields.totals();
        let sessions = {
            let mut seen: Vec<&SessionId> = split.runs().map(|(run, _, _)| run.session()).collect();
            seen.dedup();
            count(seen.len())
        };
        Ok(MeasureSet {
            cost_yield,
            four_summed: Ratio::of(yields.tokens().value().total()?, all.tokens().value().total()?),
            output_only: Ratio::of(
                yields.tokens().value().output(),
                all.tokens().value().output(),
            ),
            baseline: Baseline::NotKept,
            spread: SessionSpread::of(account)?,
            counts: MeasureCounts {
                commits: checks.judged,
                sessions,
                calls: checks.calls,
            },
        })
    }
}

// ---- the report ------------------------------------------------------------------

/// What is offered of a range: the set, or why none is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offered {
    /// The checks passed.
    Measure(MeasureSet),
    /// The checks failed, for these reasons; no value is shown.
    Withheld(NonEmpty<Distrust>),
}

/// What `measure` reports: the checks of a range under one definition, judged
/// first, and the measure or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasureReport {
    definition: DefinitionRef,
    estimates: EvidencePolicy,
    judged_at: Timestamp,
    bounds: TrustBounds,
    checks: TrustChecks,
    offered: Offered,
}

impl MeasureReport {
    /// Judges the checks of the account's range under [`TrustBounds::V1`] and
    /// makes the set when they pass.
    ///
    /// `reconciliation` is of the calls the account split, and
    /// `unreadable_records` the number of inputs the ledger could not read.
    ///
    /// # Errors
    ///
    /// [`MeasureError`]: a sum does not fit, or the reconciliation is of
    /// another range.
    pub fn of(
        account: &OutcomeAccount,
        reconciliation: &Reconciliation,
        unreadable_records: u64,
    ) -> Result<MeasureReport, MeasureError> {
        let bounds = TrustBounds::V1;
        let checks = TrustChecks::of(account, reconciliation, unreadable_records)?;
        let yield_cost = cost_of(account.runs().part(OutcomePart::State(OutcomeState::Yield)));
        let offered = match checks.judge(&bounds)? {
            Some(reasons) => Offered::Withheld(reasons),
            // The checks refuse a range whose cost is zero, so the share has a
            // whole; were it ever made without one, it is withheld for that.
            None => match CostShare::of(yield_cost, checks.cost.clone()) {
                Some(share) => Offered::Measure(MeasureSet::of(account, &checks, share)?),
                None => Offered::Withheld(NonEmpty::with_head(Distrust::NoCost, vec![])),
            },
        };
        Ok(MeasureReport {
            definition: account.definition().clone(),
            estimates: account.estimates(),
            judged_at: account.judged_at(),
            bounds,
            checks,
            offered,
        })
    }

    /// The definition judged under.
    pub fn definition(&self) -> &DefinitionRef {
        &self.definition
    }

    /// The switch of estimates the links and the evidence were counted under.
    pub fn estimates(&self) -> EvidencePolicy {
        self.estimates
    }

    /// When the commits were judged.
    pub fn judged_at(&self) -> Timestamp {
        self.judged_at
    }

    /// The bounds the checks were judged under.
    pub fn bounds(&self) -> &TrustBounds {
        &self.bounds
    }

    /// The checks.
    pub fn checks(&self) -> &TrustChecks {
        &self.checks
    }

    /// The measure, or why none is offered.
    pub fn offered(&self) -> &Offered {
        &self.offered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Decimal {
        text.parse().expect("a decimal")
    }

    /// Checks that pass the bounds: 10 calls that agree, all with tokens and a
    /// cost of 1, 4 commits judged on records, a tenth of the cost unsettled.
    fn passing() -> TrustChecks {
        TrustChecks {
            calls: 10,
            disagreeing: 0,
            agreement: Ratio::of(10, 10),
            tokens_absent: 0,
            cost_absent: 0,
            unreadable_records: 0,
            judged: 4,
            estimate_links: 0,
            cost: dec("1"),
            unsettled_cost: dec("0.1"),
        }
    }

    fn reasons(checks: &TrustChecks) -> Vec<Distrust> {
        checks
            .judge(&TrustBounds::V1)
            .expect("fits")
            .map(|reasons| reasons.as_slice().to_vec())
            .unwrap_or_default()
    }

    #[test]
    fn checks_within_the_bounds_give_no_reason() {
        assert_eq!(reasons(&passing()), vec![]);
    }

    #[test]
    fn a_range_with_no_call_gives_that_reason_alone() {
        let checks = TrustChecks {
            calls: 0,
            judged: 0,
            cost: Decimal::zero(),
            unsettled_cost: Decimal::zero(),
            ..passing()
        };
        assert_eq!(reasons(&checks), vec![Distrust::NoCalls]);
    }

    #[test]
    fn each_count_above_zero_gives_its_reason_in_order() {
        let checks = TrustChecks {
            disagreeing: 2,
            tokens_absent: 1,
            cost_absent: 3,
            unreadable_records: 4,
            ..passing()
        };
        assert_eq!(
            reasons(&checks),
            vec![
                Distrust::PathsDisagree { calls: 2 },
                Distrust::TokensAbsent { calls: 1 },
                Distrust::CostAbsent { calls: 3 },
                Distrust::UnreadableRecords { count: 4 },
            ]
        );
    }

    #[test]
    fn no_commit_judged_is_a_reason_and_the_estimate_share_is_not_asked() {
        let checks = TrustChecks {
            judged: 0,
            estimate_links: 0,
            unsettled_cost: dec("0"),
            ..passing()
        };
        assert_eq!(reasons(&checks), vec![Distrust::NothingJudged]);
    }

    #[test]
    fn links_on_an_estimate_up_to_a_tenth_pass_and_above_fail() {
        let at = TrustChecks {
            judged: 10,
            estimate_links: 1,
            ..passing()
        };
        assert_eq!(reasons(&at), vec![]);
        let above = TrustChecks {
            judged: 10,
            estimate_links: 2,
            ..passing()
        };
        assert_eq!(
            reasons(&above),
            vec![Distrust::EstimateLinks {
                links: 2,
                judged: 10
            }]
        );
    }

    #[test]
    fn cost_not_settled_above_a_tenth_fails_with_its_share() {
        let checks = TrustChecks {
            unsettled_cost: dec("0.1000001"),
            ..passing()
        };
        assert_eq!(
            reasons(&checks),
            vec![Distrust::Unsettled {
                share: CostShare::of(dec("0.1000001"), dec("1")).expect("a whole")
            }]
        );
    }

    #[test]
    fn a_range_whose_cost_is_zero_has_no_yield() {
        let checks = TrustChecks {
            cost: Decimal::zero(),
            unsettled_cost: Decimal::zero(),
            ..passing()
        };
        assert_eq!(reasons(&checks), vec![Distrust::NoCost]);
    }

    #[test]
    fn a_share_over_nothing_has_no_value() {
        assert_eq!(CostShare::of(dec("1"), Decimal::zero()), None);
        let share = CostShare::of(dec("1"), dec("4")).expect("a whole");
        assert_eq!(share.part(), &dec("1"));
        assert_eq!(share.whole(), &dec("4"));
    }

    #[test]
    fn shares_compare_by_multiplying_across() {
        let quarter = CostShare::of(dec("1"), dec("4")).expect("a whole");
        let third = CostShare::of(dec("0.5"), dec("1.5")).expect("a whole");
        let also_quarter = CostShare::of(dec("0.25"), dec("1")).expect("a whole");
        assert_eq!(quarter.checked_cmp(&third), Ok(Ordering::Less));
        assert_eq!(third.checked_cmp(&quarter), Ok(Ordering::Greater));
        assert_eq!(quarter.checked_cmp(&also_quarter), Ok(Ordering::Equal));
    }

    #[test]
    fn the_first_bounds_are_version_1_and_a_tenth() {
        let bounds = TrustBounds::V1;
        assert_eq!(bounds.version(), "1");
        assert_eq!(
            (bounds.share().numerator(), bounds.share().denominator()),
            (1, 10)
        );
    }
}
