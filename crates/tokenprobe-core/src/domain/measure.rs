//! Measures: whether the figures of a range can be trusted, judged first, and
//! only then the yield as a set (REQ-28, REQ-29, REQ-31, REQ-32; ADR-25,
//! ADR-26, ADR-30, ADR-82).
//!
//! ```text
//! MeasureReport::of(account, unreadable of the range)
//!   |-- TrustChecks::of            what the measurement itself shows:
//!   |     calls of the range (the account's own: Reconciliation::of(
//!   |     account.range_calls())), calls where the two paths disagree, calls
//!   |     with tokens or a reported cost absent, unreadable records of the range
//!   |     (and those beside it), commits judged, links on an estimate, reported
//!   |     cost of the range and of the runs not settled (the four parts
//!   |     unsettled_parts gives: unknown, mixed, no_link, not_observed)
//!   |-- TrustChecks::judge(bounds)  Trusted (the cost of the range, above
//!   |     zero), or every reason it fails, in one order:
//!   |     no calls                                  -> no_calls (then
//!   |                                                  unreadable_records, when
//!   |                                                  there are any, and no
//!   |                                                  other)
//!   |     a call the paths disagree on              -> paths_disagree (events:
//!   |                                                  none_received when the
//!   |                                                  events hold no call of
//!   |                                                  the range)
//!   |     tokens absent / cost absent               -> tokens_absent / cost_absent
//!   |     an unreadable record of the range         -> unreadable_records
//!   |     no commit of the range judged             -> nothing_judged
//!   |     links on an estimate above the share      -> estimate_links
//!   |     reported cost of the range is zero        -> no_cost
//!   |     cost not settled above the share          -> unsettled
//!   `-- Offered = Measure(MeasureSet)               Trusted: the yield over
//!               |                                   the cost it holds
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
//!   multiplying across; two shares of a cost by
//!   [`crate::domain::cost::compare_ratios`], which multiplies no two costs.
//! - One report is of one definition (REQ-32), named by its id, version, day
//!   and digest; no baseline of another is read, and none is kept (ADR-25).
//! - The checks are of the same range as the account because they take their
//!   calls from it ([`OutcomeAccount::range_calls`]): the range is chosen once,
//!   by the account, and there is no second range to be of another size.
//! - What counts against a range is
//!   [`UnreadableCounts::against`](crate::domain::uncounted::UnreadableCounts::against)'s
//!   to say: an unreadable record of a session withholds a measure of that
//!   session and of the whole ledger; one of no session that could be told, and
//!   a damaged file, withhold a measure of the whole ledger only, and are told
//!   beside a measure of a session ([`TrustChecks::unreadable_beside`], ADR-84).
//!
//! # The bounds
//!
//! The bounds are decided in ADR-82, version 1 first.
//!
//! [`TrustBounds::V1`]: no call where the two paths disagree, no token count or
//! reported cost absent, no unreadable record of the range (ADR-84), at least
//! one commit judged, and
//! at most one tenth of the commits judged linked on an estimate and of the
//! reported cost in runs not settled. One tenth is the most what the checks
//! cannot vouch for may move a yield, the width ADR-25 asks of a baseline. A
//! run whose commits are pending is settled for this (ADR-82): the state is
//! what the definition says of it now. Which parts are not settled is
//! [`unsettled_parts`]'s to say.
//!
//! # Errors
//!
//! [`MeasureError`]: a sum or a product of the figures does not fit its type
//! (see [`crate::domain::totals`]).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::domain::call::{Standing, Verdict};
use crate::domain::cost::{Decimal, DecimalError, compare_ratios};
use crate::domain::ids::SessionId;
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::EvidencePolicy;
use crate::domain::nonempty::NonEmpty;
use crate::domain::outcome::{DefinitionRef, OutcomeAccount, OutcomePart, OutcomeState};
use crate::domain::reconcile::{RangeEvents, Ratio, Reconciliation};
use crate::domain::time::Timestamp;
use crate::domain::tokens::TokenError;
use crate::domain::totals::ScopeView;
use crate::domain::uncounted::RangeUnreadable;

/// Why a measure cannot be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MeasureError {
    /// A sum of tokens does not fit.
    #[error("a token sum failed")]
    Tokens(#[from] TokenError),
    /// A sum or product of costs does not fit.
    #[error("a cost sum failed")]
    Cost(#[from] DecimalError),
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

    /// How two shares compare, exactly and with no product of two costs
    /// ([`compare_ratios`]): a cost with twenty digits after the point times
    /// another would not fit.
    fn checked_cmp(&self, other: &CostShare) -> Result<Ordering, DecimalError> {
        compare_ratios(&self.part, &self.whole, &other.part, &other.whole)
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
    /// across. Each cost is multiplied by a count only, never by another cost,
    /// so a million dollars with twenty digits after the point fits.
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
    /// `events` says whether the events hold any call of the range: when they
    /// hold none, every call of the range is one the two paths disagree on, and
    /// `calls` is every call.
    PathsDisagree {
        /// The calls.
        calls: u64,
        /// Whether the events hold any call of the range.
        events: RangeEvents,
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
    /// The ledger keeps inputs that could not be read, of this range: what they
    /// held is not counted anywhere. For a session they are its own records;
    /// for the whole ledger, every record and every damaged file (ADR-84).
    UnreadableRecords {
        /// The records.
        count: u64,
    },
    /// No commit of the range is judged. A commit linked to a run with no call
    /// counts as judged; its cost, being none, changes nothing.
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

/// The checks of a range passed: what [`TrustChecks::judge`] gives when no
/// reason is found, holding the reported cost of the range, which the
/// judgement found above zero.
///
/// It is only made by the judgement, so a share over its cost needs no second
/// test of zero ([`Trusted::share_of`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trusted {
    cost: Decimal,
}

impl Trusted {
    /// The reported cost of the range; never zero.
    pub fn cost(&self) -> &Decimal {
        &self.cost
    }

    /// `part` over the reported cost of the range.
    pub fn share_of(&self, part: Decimal) -> CostShare {
        CostShare {
            part,
            whole: self.cost.clone(),
        }
    }
}

/// What the measurement itself shows over a range (REQ-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustChecks {
    calls: u64,
    disagreeing: u64,
    events: RangeEvents,
    agreement: Option<Ratio>,
    tokens_absent: u64,
    cost_absent: u64,
    unreadable_records: u64,
    unreadable_beside: u64,
    judged: u64,
    estimate_links: u64,
    cost: Decimal,
    unsettled_cost: Decimal,
}

/// Whether the cost of the runs of `part` counts as settled for a measure
/// (ADR-82): the rule of a measure, not a property of the part, and not the
/// "settled" of the link domain. A run whose commits are a yield, a loss or
/// pending is settled, since its state is what the definition says of it now. A
/// run whose commits are unknown or differ in state is not settled, and neither
/// is a run that no counted commit is linked to, whatever place the links gave
/// it (ADR-89). The match is exhaustive over the parts, with no wildcard arm on
/// them, so a part the core adds does not compile until it is decided here.
const fn counts_as_settled(part: OutcomePart) -> bool {
    match part {
        OutcomePart::State(OutcomeState::Yield | OutcomeState::Loss | OutcomeState::Pending) => {
            true
        }
        OutcomePart::State(OutcomeState::Unknown)
        | OutcomePart::Mixed
        | OutcomePart::Unlinked(_) => false,
    }
}

/// The parts whose runs are not settled, in the order of [`OutcomePart::ALL`]:
/// what [`TrustChecks::unsettled_cost`] sums, and what an output names beside
/// it.
pub fn unsettled_parts() -> Vec<OutcomePart> {
    OutcomePart::ALL
        .into_iter()
        .filter(|part| !counts_as_settled(*part))
        .collect()
}

/// The reported cost of a scope; the calls without one are counted apart.
fn cost_of(view: ScopeView<'_>) -> Decimal {
    view.totals().reported_cost().value().amount().clone()
}

impl TrustChecks {
    /// The checks of the account's range: the paths are reconciled over the
    /// calls the account holds of the range, the ones it split, so the range is
    /// chosen once and the two cannot be of different calls (ADR-77); and what
    /// could not be counted is `unreadable`, as it bears on the range
    /// ([`UnreadableCounts::against`](crate::domain::uncounted::UnreadableCounts::against)).
    ///
    /// # Errors
    ///
    /// [`MeasureError`]: a sum does not fit.
    pub fn of(
        account: &OutcomeAccount,
        unreadable: RangeUnreadable,
    ) -> Result<TrustChecks, MeasureError> {
        let split = account.runs();
        let all = split.all().totals();
        let reconciliation = Reconciliation::of(account.range_calls());
        let disagreeing = Standing::ALL
            .iter()
            .filter(|standing| standing.verdict() == Verdict::Disagree)
            .fold(0u64, |sum, standing| {
                sum.saturating_add(reconciliation.standings().get(*standing))
            });
        let mut unsettled_cost = Decimal::zero();
        for part in unsettled_parts() {
            unsettled_cost = unsettled_cost.checked_add(&cost_of(split.part(part)))?;
        }
        let units = account.units();
        Ok(TrustChecks {
            calls: all.calls(),
            disagreeing,
            events: reconciliation.events(),
            agreement: reconciliation.comparable_agreement(),
            tokens_absent: all.tokens().absent(),
            cost_absent: all.reported_cost().absent(),
            unreadable_records: unreadable.withholding(),
            unreadable_beside: unreadable.beside(),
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

    /// Judges the checks under `bounds`: [`Trusted`], holding the reported
    /// cost of the range, when they pass, or every reason they fail, in the
    /// order of the module doc.
    ///
    /// This is the one place the cost of the range is tested for zero: a cost
    /// of zero is [`Distrust::NoCost`], and any other is what [`Trusted`]
    /// holds.
    ///
    /// # Errors
    ///
    /// [`MeasureError::Cost`]: a cost multiplied by a count of the bounds does
    /// not fit.
    pub fn judge(
        &self,
        bounds: &TrustBounds,
    ) -> Result<Result<Trusted, NonEmpty<Distrust>>, MeasureError> {
        if self.calls == 0 {
            // Nothing is left to measure, and what could not be counted is told
            // with it: it may be what the range lacks (ADR-84).
            let unreadable = if self.unreadable_records > 0 {
                vec![Distrust::UnreadableRecords {
                    count: self.unreadable_records,
                }]
            } else {
                vec![]
            };
            return Ok(Err(NonEmpty::with_head(Distrust::NoCalls, unreadable)));
        }
        let mut reasons = Vec::new();
        if self.disagreeing > 0 {
            reasons.push(Distrust::PathsDisagree {
                calls: self.disagreeing,
                events: self.events,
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
        // The cost is asked last: its answer is the last reason, or what the
        // checks hold when no reason is found.
        let cost = match CostShare::of(self.unsettled_cost.clone(), self.cost.clone()) {
            None => Err(Distrust::NoCost),
            Some(share) => {
                if bounds
                    .share
                    .exceeded_by_costs(share.part(), share.whole())?
                {
                    Err(Distrust::Unsettled { share })
                } else {
                    Ok(Trusted { cost: share.whole })
                }
            }
        };
        Ok(match cost {
            Ok(trusted) => match NonEmpty::new(reasons) {
                None => Ok(trusted),
                Some(reasons) => Err(reasons),
            },
            Err(last) => Err(ending_with(reasons, last)),
        })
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

    /// The records the ledger could not read that count against the range: those
    /// of its session, or for the whole ledger every record and every damaged
    /// file.
    pub fn unreadable_records(&self) -> u64 {
        self.unreadable_records
    }

    /// What could not be counted and may be of any session, told beside a
    /// measure of a session: the records with no session that could be told and
    /// the damaged files. It does not withhold the measure (ADR-84). It is zero
    /// for the whole ledger, which counts them in
    /// [`TrustChecks::unreadable_records`].
    pub fn unreadable_beside(&self) -> u64 {
        self.unreadable_beside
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

/// `reasons` with `last` after them, which is never empty.
fn ending_with(reasons: Vec<Distrust>, last: Distrust) -> NonEmpty<Distrust> {
    let mut items = reasons.into_iter();
    match items.next() {
        None => NonEmpty::with_head(last, Vec::new()),
        Some(head) => {
            let mut tail: Vec<Distrust> = items.collect();
            tail.push(last);
            NonEmpty::with_head(head, tail)
        }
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

    /// The sessions with a run in the range, with a share or without: each
    /// counted once, by the session its runs are summed under.
    fn sessions(&self) -> u64 {
        self.with_share.saturating_add(self.without_share)
    }

    /// The share of each session, its runs summed: the reported cost of its
    /// runs whose commits are a yield over that of all its runs.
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
        let spread = SessionSpread::of(account)?;
        let sessions = spread.sessions();
        Ok(MeasureSet {
            cost_yield,
            four_summed: Ratio::of(
                yields.tokens().value().total()?,
                all.tokens().value().total()?,
            ),
            output_only: Ratio::of(
                yields.tokens().value().output(),
                all.tokens().value().output(),
            ),
            baseline: Baseline::NotKept,
            spread,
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
    /// The checks passed. The set is boxed: it is many times the size of the
    /// reasons.
    Measure(Box<MeasureSet>),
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
    /// `unreadable` is what could not be counted, as it bears on the range
    /// ([`TrustChecks::of`]).
    ///
    /// # Errors
    ///
    /// [`MeasureError`]: a sum does not fit.
    pub fn of(
        account: &OutcomeAccount,
        unreadable: RangeUnreadable,
    ) -> Result<MeasureReport, MeasureError> {
        let bounds = TrustBounds::V1;
        let checks = TrustChecks::of(account, unreadable)?;
        let offered = match checks.judge(&bounds)? {
            Err(reasons) => Offered::Withheld(reasons),
            Ok(trusted) => {
                let yield_cost =
                    cost_of(account.runs().part(OutcomePart::State(OutcomeState::Yield)));
                let share = trusted.share_of(yield_cost);
                Offered::Measure(Box::new(MeasureSet::of(account, &checks, share)?))
            }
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
    use crate::domain::call::{Calls, Received};
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::kind::{EventKind, KindLabel};
    use crate::domain::link::correction::Corrections;
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, kept_sightings, seen, succeeded,
    };
    use crate::domain::link::sighting::{CallSpan, SightingContent};
    use crate::domain::link_account::UnlinkedRun;
    use crate::domain::observation::fixtures::FactSpec;
    use crate::domain::observation::{RunRef, SeenRun};
    use crate::domain::outcome::{
        Answer, Condition, Definition, DefinitionDigest, DefinitionId, DefinitionVersion, Presence,
        PullRequestState, RefName, Rule, Unit,
    };
    use crate::domain::price::{Pricing, TableDate};
    use crate::domain::uncounted::{Damaged, DamagedFile, UnreadableCounts};

    fn dec(text: &str) -> Decimal {
        text.parse().expect("a decimal")
    }

    /// Checks that pass the bounds: 10 calls that agree, all with tokens and a
    /// cost of 1, 4 commits judged on records, a tenth of the cost unsettled.
    fn passing() -> TrustChecks {
        TrustChecks {
            calls: 10,
            disagreeing: 0,
            events: RangeEvents::Received,
            agreement: Ratio::of(10, 10),
            tokens_absent: 0,
            cost_absent: 0,
            unreadable_records: 0,
            unreadable_beside: 0,
            judged: 4,
            estimate_links: 0,
            cost: dec("1"),
            unsettled_cost: dec("0.1"),
        }
    }

    fn reasons(checks: &TrustChecks) -> Vec<Distrust> {
        match checks.judge(&TrustBounds::V1).expect("fits") {
            Ok(_) => vec![],
            Err(reasons) => reasons.as_slice().to_vec(),
        }
    }

    #[test]
    fn checks_within_the_bounds_give_no_reason() {
        assert_eq!(reasons(&passing()), vec![]);
    }

    #[test]
    fn checks_that_pass_hold_the_cost_of_the_range_and_share_over_it() {
        let trusted = passing()
            .judge(&TrustBounds::V1)
            .expect("fits")
            .expect("the checks pass");
        assert_eq!(trusted.cost(), &dec("1"));
        assert_eq!(
            trusted.share_of(dec("0.4")),
            CostShare::of(dec("0.4"), dec("1")).expect("a whole")
        );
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
    fn a_range_with_no_call_and_an_unreadable_record_gives_both_reasons() {
        let checks = TrustChecks {
            calls: 0,
            judged: 0,
            tokens_absent: 3,
            unreadable_records: 2,
            cost: Decimal::zero(),
            unsettled_cost: Decimal::zero(),
            ..passing()
        };
        // Nothing else is told of a range with no call, but what could not be
        // read may be what the range lacks.
        assert_eq!(
            reasons(&checks),
            vec![Distrust::NoCalls, Distrust::UnreadableRecords { count: 2 }]
        );
    }

    #[test]
    fn what_is_told_beside_the_range_does_not_withhold_it() {
        let checks = TrustChecks {
            unreadable_beside: 5,
            ..passing()
        };
        assert_eq!(reasons(&checks), vec![]);
        assert_eq!(checks.unreadable_beside(), 5);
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
                Distrust::PathsDisagree {
                    calls: 2,
                    events: RangeEvents::Received
                },
                Distrust::TokensAbsent { calls: 1 },
                Distrust::CostAbsent { calls: 3 },
                Distrust::UnreadableRecords { count: 4 },
            ]
        );
    }

    #[test]
    fn a_range_the_events_hold_no_call_of_gives_paths_disagree_over_every_call_saying_so() {
        let checks = TrustChecks {
            calls: 4,
            disagreeing: 4,
            events: RangeEvents::NoneReceived,
            ..passing()
        };
        assert_eq!(
            reasons(&checks),
            vec![Distrust::PathsDisagree {
                calls: 4,
                events: RangeEvents::NoneReceived
            }]
        );
    }

    #[test]
    fn no_commit_judged_leaves_all_the_cost_unsettled_and_the_estimate_share_is_not_asked() {
        // With nothing judged every run has no link, so all the cost of the
        // range is not settled.
        let checks = TrustChecks {
            judged: 0,
            estimate_links: 0,
            unsettled_cost: dec("1"),
            ..passing()
        };
        assert_eq!(
            reasons(&checks),
            vec![
                Distrust::NothingJudged,
                Distrust::Unsettled {
                    share: CostShare::of(dec("1"), dec("1")).expect("a whole")
                },
            ]
        );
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
    fn shares_compare_by_value() {
        let quarter = CostShare::of(dec("1"), dec("4")).expect("a whole");
        let third = CostShare::of(dec("0.5"), dec("1.5")).expect("a whole");
        let also_quarter = CostShare::of(dec("0.25"), dec("1")).expect("a whole");
        assert_eq!(quarter.checked_cmp(&third), Ok(Ordering::Less));
        assert_eq!(third.checked_cmp(&quarter), Ok(Ordering::Greater));
        assert_eq!(quarter.checked_cmp(&also_quarter), Ok(Ordering::Equal));
    }

    /// A whole number of dollars at scale 20, as `cost_usd` reports them:
    /// `whole`, then twenty digits after the point, the last one `last`.
    fn dollars(whole: u64, last: u8) -> Decimal {
        dec(&format!("{whole}.{}{last}", "0".repeat(19)))
    }

    #[test]
    fn shares_of_whole_dollars_at_scale_20_compare_without_overflow() {
        // A product of two of these costs would be about 10^46.
        let quarter = CostShare::of(dollars(1_000, 1), dollars(4_000, 3)).expect("a whole");
        let two_fifths = CostShare::of(dollars(2_000, 7), dollars(5_000, 9)).expect("a whole");
        assert_eq!(quarter.checked_cmp(&two_fifths), Ok(Ordering::Less));
        assert_eq!(two_fifths.checked_cmp(&quarter), Ok(Ordering::Greater));
        assert_eq!(quarter.checked_cmp(&quarter), Ok(Ordering::Equal));
    }

    #[test]
    fn equal_shares_at_different_scales_compare_equal() {
        let tiny = format!("0.{}", "0".repeat(19));
        let quarter = CostShare::of(dec("1"), dec("4")).expect("a whole");
        let tiny_quarter =
            CostShare::of(dec(&format!("{tiny}1")), dec(&format!("{tiny}4"))).expect("a whole");
        assert_eq!(quarter.checked_cmp(&tiny_quarter), Ok(Ordering::Equal));
        assert_eq!(tiny_quarter.checked_cmp(&quarter), Ok(Ordering::Equal));
    }

    #[test]
    fn shares_whose_integer_quotients_tie_are_told_apart_by_the_rests() {
        // 7/3 and 9/4 are both 2 and a rest; 1/3 is above 1/4.
        let seven_thirds = CostShare::of(dollars(7, 7), dollars(3, 3)).expect("a whole");
        let nine_quarters = CostShare::of(dec("9"), dec("4")).expect("a whole");
        assert_eq!(
            seven_thirds.checked_cmp(&nine_quarters),
            Ok(Ordering::Greater)
        );
        assert_eq!(nine_quarters.checked_cmp(&seven_thirds), Ok(Ordering::Less));
    }

    #[test]
    fn a_bound_on_costs_of_a_million_dollars_at_scale_20_fits() {
        let share = TrustBounds::V1.share();
        let whole = dec(&format!("1000000.{}1", "0".repeat(18)));
        // Exactly a tenth of the whole, and a little above it.
        assert_eq!(
            share.exceeded_by_costs(&dollars(100_000, 1), &whole),
            Ok(false)
        );
        assert_eq!(
            share.exceeded_by_costs(&dollars(100_000, 2), &whole),
            Ok(true)
        );
        let checks = TrustChecks {
            cost: whole.clone(),
            unsettled_cost: dollars(100_000, 1),
            ..passing()
        };
        assert_eq!(reasons(&checks), vec![]);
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

    // ---- from the facts ---------------------------------------------------

    /// A ledger with one call seen by the events in each run, `(session,
    /// place, reported cost)`.
    fn costed(calls: &[(&str, RunRef, &str)]) -> Calls {
        let stored = calls.iter().zip(1u128..).map(|((session, run, cost), n)| {
            let spec = FactSpec::event(&format!("r{n}"))
                .session(session)
                .run(run.clone())
                .cost(cost);
            Received::new(spec.observation(n), |_| EventKind::NotStated)
        });
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    /// A sighting that records commit `byte` for `run`.
    fn record(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(
            run,
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    /// A revert of main is a loss, a merged pull request a yield, an open one
    /// pending, and pending otherwise.
    fn by_pull_request() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            Unit::Run,
            EvidencePolicy::RecordsOnly,
            vec![
                Rule::new(
                    Condition::Reverted(RefName::try_from("refs/heads/main").expect("valid")),
                    OutcomeState::Loss,
                ),
                Rule::new(
                    Condition::PullRequest(PullRequestState::Merged),
                    OutcomeState::Yield,
                ),
                Rule::new(
                    Condition::PullRequest(PullRequestState::Open),
                    OutcomeState::Pending,
                ),
            ],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn present(_: &CommitHash) -> Presence {
        Presence::Present
    }

    fn account_of(
        calls: Calls,
        sightings: Vec<SightingContent>,
        ask: impl FnMut(&CommitHash, &Condition) -> Answer,
    ) -> OutcomeAccount {
        OutcomeAccount::of(
            calls,
            &kept_sightings(sightings),
            &Corrections::default(),
            &by_pull_request(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            ask,
        )
        .expect("fits")
    }

    #[test]
    fn the_paths_are_reconciled_over_the_calls_the_account_holds_of_its_range() {
        let calls = costed(&[
            ("s1", RunRef::Main, "1"),
            ("s2", RunRef::Main, "1"),
            ("s2", agent_run("a1", None), "1"),
        ]);
        let account = account_of(calls, vec![], |_, _| Answer::DoesNotHold);
        // The account chose the range once; the checks take it from the account.
        let range = OutcomeAccount::of(
            costed(&[
                ("s1", RunRef::Main, "1"),
                ("s2", RunRef::Main, "1"),
                ("s2", agent_run("a1", None), "1"),
            ]),
            &kept_sightings(vec![]),
            &Corrections::default(),
            &by_pull_request(),
            Some(&SessionId::try_from("s2").expect("valid")),
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            |_, _| Answer::DoesNotHold,
        )
        .expect("fits");
        assert_eq!(account.range_calls().len(), 3);
        assert_eq!(range.range_calls().len(), 2);
        let checks = TrustChecks::of(&range, RangeUnreadable::default()).expect("fits");
        assert_eq!(checks.calls(), 2);
        assert_eq!(
            TrustChecks::of(&account, RangeUnreadable::default())
                .expect("fits")
                .calls(),
            3
        );
    }

    #[test]
    fn what_could_not_be_counted_is_taken_as_it_bears_on_the_range() {
        let calls = costed(&[("s1", RunRef::Main, "1")]);
        let account = account_of(calls, vec![], |_, _| Answer::DoesNotHold);
        let mut counts = UnreadableCounts::default();
        counts.add(Some(&SessionId::try_from("s1").expect("valid")));
        counts.add(None);
        let mut damaged = Damaged::default();
        damaged.push(DamagedFile::new("a.json".to_owned(), "cut".to_owned()));
        let whole = TrustChecks::of(&account, counts.against(None, &damaged)).expect("fits");
        assert_eq!(
            (whole.unreadable_records(), whole.unreadable_beside()),
            (3, 0)
        );
        let session = SessionId::try_from("s1").expect("valid");
        let one =
            TrustChecks::of(&account, counts.against(Some(&session), &damaged)).expect("fits");
        assert_eq!((one.unreadable_records(), one.unreadable_beside()), (1, 2));
    }

    #[test]
    fn the_calls_that_disagree_are_those_missing_from_a_path_or_disagreeing() {
        let both = FactSpec::event("r1");
        let both_seen = FactSpec::transcript("m1", "r1");
        let events_only = FactSpec::event("r2");
        let record_only = FactSpec::transcript("m3", "r3");
        let differing = FactSpec::event("r4");
        let differing_seen = FactSpec::transcript("m4", "r4").tokens(11, 5, 3, 2);
        let outside = FactSpec::event("r5");
        let stored = vec![
            Received::new(both.observation(1), |_| EventKind::NotStated),
            Received::new(both_seen.observation(2), |_| EventKind::NotStated),
            Received::new(events_only.observation(3), |_| EventKind::NotStated),
            Received::new(record_only.observation(4), |_| EventKind::NotStated),
            Received::new(differing.observation(5), |_| EventKind::NotStated),
            Received::new(differing_seen.observation(6), |_| EventKind::NotStated),
            Received::new(outside.observation(7), |_| {
                EventKind::Unrecorded(KindLabel::new("outside"))
            }),
        ];
        let calls = Calls::from_evidence(stored, Vec::new()).expect("no duplicate key");
        let reconciliation = Reconciliation::of(&calls);
        let standings = reconciliation.standings();
        for standing in [
            Standing::Agrees,
            Standing::MissingFromRecord,
            Standing::MissingFromEvents,
            Standing::Disagrees,
            Standing::OutsideRecord,
        ] {
            assert_eq!(standings.get(standing), 1, "{standing:?}");
        }
        let account = account_of(calls, vec![], |_, _| Answer::DoesNotHold);
        let checks = TrustChecks::of(&account, RangeUnreadable::default()).expect("fits");
        assert_eq!(checks.calls(), 5);
        // Missing from the record, missing from the events and disagreeing;
        // the call outside the record is not counted.
        assert_eq!(checks.disagreeing(), 3);
        // The events hold calls of the range.
        assert_eq!(
            reasons(&checks).first(),
            Some(&Distrust::PathsDisagree {
                calls: 3,
                events: RangeEvents::Received
            })
        );
    }

    #[test]
    fn calls_only_the_transcripts_hold_one_with_a_finding_give_one_reason_over_all_of_them() {
        // r1 is held by one transcript; r2 by two, a finding of disagreement.
        let stored = vec![
            Received::new(FactSpec::transcript("m1", "r1").observation(1), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::transcript("m1", "r2").observation(2), |_| {
                EventKind::NotStated
            }),
            Received::new(FactSpec::transcript("m2", "r2").observation(3), |_| {
                EventKind::NotStated
            }),
        ];
        let calls = Calls::from_evidence(stored, Vec::new()).expect("no duplicate key");
        let account = account_of(calls, vec![], |_, _| Answer::DoesNotHold);
        let checks = TrustChecks::of(&account, RangeUnreadable::default()).expect("fits");
        assert_eq!((checks.calls(), checks.disagreeing()), (2, 2));
        let disagreeing: Vec<Distrust> = reasons(&checks)
            .into_iter()
            .filter(|reason| matches!(reason, Distrust::PathsDisagree { .. }))
            .collect();
        assert_eq!(
            disagreeing,
            vec![Distrust::PathsDisagree {
                calls: 2,
                events: RangeEvents::NoneReceived
            }]
        );
    }

    #[test]
    fn unsettled_cost_is_unknown_mixed_unlinked_and_not_observed_and_not_pending_or_loss() {
        let calls = costed(&[
            ("s1", RunRef::Main, "1"),
            ("s2", RunRef::Main, "2"),
            ("s3", RunRef::Main, "4"),
            ("s4", RunRef::Main, "8"),
            ("s5", RunRef::Main, "16"),
            ("s6", RunRef::Main, "32"),
            ("s7", RunRef::Main, "64"),
        ]);
        // No sighting of s6. Run s7 only names a commit, an estimate that
        // records only leaves out: the hook was seen there and no commit is
        // linked.
        let sightings = vec![
            record(3, &seen("s1"), "t1"),
            record(4, &seen("s2"), "t2"),
            record(5, &seen("s3"), "t3"),
            record(6, &seen("s4"), "t4"),
            record(7, &seen("s5"), "t5"),
            record(8, &seen("s5"), "t6"),
            identified(&seen("s7"), "t7", succeeded(&[9]), CallSpan::NoMark),
        ];
        let merged = Condition::PullRequest(PullRequestState::Merged);
        let open = Condition::PullRequest(PullRequestState::Open);
        let account = account_of(calls, sightings, |hash, condition| {
            let is = |byte: u8| *hash == commit(byte);
            if is(6) {
                return Answer::Unreadable("not read".to_owned());
            }
            let holds = ((is(3) || is(7)) && *condition == merged)
                || ((is(4) || is(8)) && matches!(condition, Condition::Reverted(_)))
                || (is(5) && *condition == open);
            if holds {
                Answer::Holds(Strength::Record)
            } else {
                Answer::DoesNotHold
            }
        });
        let parts: Vec<OutcomePart> = account.runs().runs().map(|(_, part, _)| part).collect();
        assert_eq!(
            parts,
            vec![
                OutcomePart::State(OutcomeState::Yield),
                OutcomePart::State(OutcomeState::Loss),
                OutcomePart::State(OutcomeState::Pending),
                OutcomePart::State(OutcomeState::Unknown),
                OutcomePart::Mixed,
                OutcomePart::Unlinked(UnlinkedRun::NotObserved),
                OutcomePart::Unlinked(UnlinkedRun::Sighted),
            ]
        );
        let checks = TrustChecks::of(&account, RangeUnreadable::default()).expect("fits");
        assert_eq!(checks.cost(), &dec("127"));
        // Unknown 8, mixed 16, not observed 32 and no link 64; pending
        // (ADR-82) and loss are settled.
        assert_eq!(checks.unsettled_cost(), &dec("120"));
        // The figure and the set cannot differ: the cost of the runs of the
        // parts `unsettled_parts` gives, read from the split itself.
        let unsettled = unsettled_parts();
        let mut summed = Decimal::zero();
        for (_, part, view) in account.runs().runs() {
            if unsettled.contains(&part) {
                summed = summed.checked_add(&cost_of(view)).expect("fits");
            }
        }
        assert_eq!(checks.unsettled_cost(), &summed);
    }

    #[test]
    fn unsettled_parts_are_in_the_order_of_all() {
        let unsettled = unsettled_parts();
        let mut all = OutcomePart::ALL.into_iter();
        for part in &unsettled {
            assert!(
                all.any(|candidate| candidate == *part),
                "{part:?} is out of the order of ALL"
            );
        }
        assert!(unsettled.contains(&OutcomePart::Unlinked(UnlinkedRun::NotObserved)));
    }

    #[test]
    fn the_spread_sums_the_runs_of_a_session_and_counts_each_session_once() {
        let calls = costed(&[
            ("s1", RunRef::Main, "1"),
            ("s1", agent_run("a1", None), "3"),
            ("s2", RunRef::Main, "2"),
            ("s3", RunRef::Main, "0"),
        ]);
        let sightings = vec![record(3, &seen("s1"), "t1"), record(4, &seen("s2"), "t2")];
        let merged = Condition::PullRequest(PullRequestState::Merged);
        let account = account_of(calls, sightings, |_, condition| {
            if *condition == merged {
                Answer::Holds(Strength::Record)
            } else {
                Answer::DoesNotHold
            }
        });
        let spread = SessionSpread::of(&account).expect("fits");
        // s1: its main run a yield of 1, its agent's run not linked, 3: 1 of 4.
        // s2: 2 of 2. s3: a cost of zero, so no share.
        assert_eq!(spread.with_share(), 2);
        assert_eq!(spread.without_share(), 1);
        let lowest = CostShare::of(dec("1"), dec("4")).expect("a whole");
        let highest = CostShare::of(dec("2"), dec("2")).expect("a whole");
        assert_eq!(spread.range(), Some(&(lowest, highest)));
        let checks = TrustChecks::of(&account, RangeUnreadable::default()).expect("fits");
        let share = CostShare::of(dec("3"), dec("6")).expect("a whole");
        let set = MeasureSet::of(&account, &checks, share).expect("fits");
        assert_eq!(set.counts().sessions(), 3);
        assert_eq!(set.counts().calls(), 4);
        assert_eq!(set.spread(), &spread);
    }
}
