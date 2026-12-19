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
//!
//! under a definition of unit `work` (ADR-119), the whole ledger only:
//! WorkMeasureReport::of(work outcomes, works open now, unreadable, told beside)
//!   |-- WorkChecks::of             the checks of the range (RangeChecks, the
//!   |     same as above; the unreadable records hold the files
//!   |     `place_damaged_files` counts, ADR-109, ADR-112), the linked commits
//!   |     judged and those on an
//!   |     estimate, the commits placed with no link judged and those tied by
//!   |     an estimate (never added to the linked), the calls outside any piece
//!   |     of work and with no prompt id (TieSlot::Outside, TieSlot::NoPrompt),
//!   |     the reported cost tied by an estimate (none under `excluded`), the
//!   |     reported cost not settled by work (tied by record to pieces of work
//!   |     of the parts unsettled_work_parts gives, and outside any piece of
//!   |     work), and, with no bound: the calls and cost in work open now, the
//!   |     work marks cut from their chain and the declaration files told
//!   |     beside, what `excluded` passed over
//!   |-- WorkChecks::judge(work-1)   Trusted, or every reason, in one order:
//!   |     no_calls (with unreadable_records), paths_disagree, tokens_absent,
//!   |     cost_absent, unreadable_records,
//!   |     nothing_judged (no linked and no placed commit) | estimate_links,
//!   |     estimate_placed,
//!   |     outside_work, no_prompt_id                (shares of the calls)
//!   |     no_cost | estimate_ties, unsettled_work  (shares of the cost)
//!   `-- WorkOffered = Measure(WorkMeasureSet) | Withheld(NonEmpty<WorkDistrust>)
//!
//! WorkMeasureSet: read on the record tie only (ADR-110): the yield over the
//!             reported cost, over the four kinds of tokens summed and over
//!             output tokens; the tokens and cost of the range beside every
//!             piece of work of part `yield`, called or not (never divided);
//!             the spread over those with a call tied by record, those with
//!             none counted apart; each piece of work with a call: its part,
//!             whether it is open, and its record and estimate ties apart (the
//!             estimate tie none under `excluded`); the counts it rests on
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
//! [`unsettled_parts`]'s to say. Version 1 is the bounds of a definition of
//! unit `run`, and of it only.
//!
//! [`WorkBounds::WORK_1`] (ADR-119), the bounds of a definition of unit
//! `work`: the checks of the range as in version 1 (no call the two paths
//! disagree on, nothing absent, no unreadable record, the files
//! `place_damaged_files` counts among them, ADR-109, ADR-112); a commit
//! judged, linked or placed with no
//! link; at most one tenth of the linked commits linked on an estimate, and of
//! the placed commits tied by an estimate, each over its own count; at most one
//! tenth of the range's calls outside any piece of work for a reason other than
//! a missing prompt id, and of those with no prompt id, each over the calls of
//! the range (REQ-28); at most one tenth of the reported cost tied by an
//! estimate, which the yield, read on the record tie, does not read (ADR-110);
//! and at most one tenth of the reported cost not settled by work. A piece of
//! work of a part that [`unsettled_work_parts`] does not give is settled, as a
//! run is: pending is a state now (ADR-82). The cost not settled by run is not
//! a check of this unit: the run is a fact there, not the unit (REQ-40). The
//! work open now, the work marks cut from their chain and the declaration files
//! that could not be read (they decide no place, ADR-112) and what `excluded`
//! passed over are written with no bound.
//!
//! # Errors
//!
//! [`MeasureError`]: a sum or a product of the figures does not fit its type
//! (see [`crate::domain::totals`]).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::{Standing, Verdict};
use crate::domain::cost::{Decimal, DecimalError, compare_ratios};
use crate::domain::ids::SessionId;
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::EvidencePolicy;
use crate::domain::nonempty::NonEmpty;
use crate::domain::outcome::{DefinitionRef, OutcomeAccount, OutcomePart, OutcomeState};
use crate::domain::place::CommitWork;
use crate::domain::reconcile::{RangeEvents, Ratio, Reconciliation};
use crate::domain::time::Timestamp;
use crate::domain::tokens::TokenError;
use crate::domain::totals::ScopeView;
use crate::domain::uncounted::RangeUnreadable;
use crate::domain::work::{Tie, TieSlot, WorkId};
use crate::domain::work_outcome::{ByWorkSlot, JudgedCommit, WorkOutcomes, WorkPart};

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

/// What the measurement shows of the calls of a range, the same under both
/// units: the part [`TrustChecks`] and [`WorkChecks`] share, worked out in
/// one place.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RangeChecks {
    calls: u64,
    disagreeing: u64,
    events: RangeEvents,
    agreement: Option<Ratio>,
    tokens_absent: u64,
    cost_absent: u64,
    unreadable_records: u64,
    unreadable_beside: u64,
    cost: Decimal,
}

impl RangeChecks {
    /// The checks of the account's range: the paths are reconciled over the
    /// calls the account holds of the range, and what could not be counted is
    /// `unreadable`, as it bears on the range.
    fn of(account: &OutcomeAccount, unreadable: RangeUnreadable) -> RangeChecks {
        let all = account.runs().all().totals();
        let reconciliation = Reconciliation::of(account.range_calls());
        let disagreeing = Standing::ALL
            .iter()
            .filter(|standing| standing.verdict() == Verdict::Disagree)
            .fold(0u64, |sum, standing| {
                sum.saturating_add(reconciliation.standings().get(*standing))
            });
        RangeChecks {
            calls: all.calls(),
            disagreeing,
            events: reconciliation.events(),
            agreement: reconciliation.comparable_agreement(),
            tokens_absent: all.tokens().absent(),
            cost_absent: all.reported_cost().absent(),
            unreadable_records: unreadable.withholding(),
            unreadable_beside: unreadable.beside(),
            cost: all.reported_cost().value().amount().clone(),
        }
    }
}

/// The linked commits judged (the units of the account), and how many of
/// them are linked on an estimate: what both units count the same way.
fn linked_judged(account: &OutcomeAccount) -> (u64, u64) {
    let units = account.units();
    (
        count(units.len()),
        count(
            units
                .iter()
                .filter(|unit| unit.link() == Strength::Estimate)
                .count(),
        ),
    )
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
        let RangeChecks {
            calls,
            disagreeing,
            events,
            agreement,
            tokens_absent,
            cost_absent,
            unreadable_records,
            unreadable_beside,
            cost,
        } = RangeChecks::of(account, unreadable);
        let mut unsettled_cost = Decimal::zero();
        for part in unsettled_parts() {
            unsettled_cost = unsettled_cost.checked_add(&cost_of(split.part(part)))?;
        }
        let (judged, estimate_links) = linked_judged(account);
        Ok(TrustChecks {
            calls,
            disagreeing,
            events,
            agreement,
            tokens_absent,
            cost_absent,
            unreadable_records,
            unreadable_beside,
            judged,
            estimate_links,
            cost,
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

// ---- a measure by piece of work (ADR-119) ------------------------------------------

/// The bounds a measure by piece of work is judged under, with the version it
/// is reported with (REQ-29): only [`WorkBounds::WORK_1`]. Version 1
/// ([`TrustBounds::V1`]) is the bounds of the unit `run` and stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkBounds {
    version: &'static str,
    share: Fraction,
}

impl WorkBounds {
    /// The first bounds of a measure by piece of work; see the module doc.
    pub const WORK_1: WorkBounds = WorkBounds {
        version: "work-1",
        share: Fraction {
            numerator: 1,
            denominator: 10,
        },
    };

    /// The version the bounds are named by.
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// The most each share the bounds limit may be, of its whole.
    pub fn share(&self) -> Fraction {
        self.share
    }
}

/// Why a measure by piece of work cannot be trusted, each with what it was
/// found to be (REQ-28). The reasons of the range are those of version 1, by
/// the same words; the cost not settled by run is not among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkDistrust {
    /// The range has no call: there is nothing to measure.
    NoCalls,
    /// The two paths disagree on these calls, as [`Distrust::PathsDisagree`].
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
    /// These calls have no reported cost, which the yield is over.
    CostAbsent {
        /// The calls.
        calls: u64,
    },
    /// The ledger keeps inputs that could not be read: every unreadable record,
    /// every damaged file of the calls, the sightings and the corrections, and
    /// the files `place_damaged_files` counts (ADR-109, ADR-112: the prompt and
    /// stamp files, the records of the route, the run starts, the
    /// instructions, the work placement files and the work mark files), since
    /// each could have held a call or a place (ADR-84).
    UnreadableRecords {
        /// The records and files.
        count: u64,
    },
    /// No commit is judged: none linked and none placed with no link.
    NothingJudged,
    /// More of the linked commits judged than the bounds allow are linked on
    /// an estimate.
    EstimateLinks {
        /// The links on an estimate.
        links: u64,
        /// The linked commits judged.
        judged: u64,
    },
    /// More of the commits placed with no link than the bounds allow are tied
    /// to their piece of work by an estimate; never added to the linked.
    EstimatePlaced {
        /// The placed commits tied by an estimate.
        placed: u64,
        /// The placed commits judged.
        judged: u64,
    },
    /// More of the range's calls than the bounds allow are outside any piece
    /// of work for a reason other than a missing prompt id.
    OutsideWork {
        /// The calls outside.
        calls: u64,
        /// The calls of the range.
        of: u64,
    },
    /// More of the range's calls than the bounds allow carry no prompt id.
    NoPromptId {
        /// The calls with no prompt id.
        calls: u64,
        /// The calls of the range.
        of: u64,
    },
    /// The reported cost of the range is zero: a yield over it has no value.
    NoCost,
    /// More of the reported cost than the bounds allow is in calls tied to a
    /// piece of work by an estimate: the yield reads the record tie only.
    EstimateTies {
        /// The cost tied by an estimate, over the cost of the range.
        share: CostShare,
    },
    /// More of the reported cost than the bounds allow is not settled by work:
    /// tied by record to pieces of work of a part not settled, or outside any
    /// piece of work.
    UnsettledWork {
        /// The cost not settled by work, over the cost of the range.
        share: CostShare,
    },
}

/// What a definition that excludes estimates passed over (ADR-117), as the
/// checks write it beside them: counts with no bound, read by no judgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassedOverCounts {
    linked: u64,
    unlinked: u64,
    calls: u64,
}

impl PassedOverCounts {
    /// The linked commits passed over.
    pub fn linked(&self) -> u64 {
        self.linked
    }

    /// The commits with no counted link passed over.
    pub fn unlinked(&self) -> u64 {
        self.unlinked
    }

    /// The calls of the range passed over.
    pub fn calls(&self) -> u64 {
        self.calls
    }
}

/// What the measurement shows over the whole ledger under a definition of
/// unit `work` (REQ-28, ADR-119).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkChecks {
    range: RangeChecks,
    linked_judged: u64,
    estimate_links: u64,
    placed_judged: u64,
    estimate_placed: u64,
    calls_outside: u64,
    calls_no_prompt: u64,
    /// `None` under a definition that excludes estimates: they were not
    /// counted, which is not a cost of zero (REQ-31).
    estimate_tie_cost: Option<Decimal>,
    unsettled_work_cost: Decimal,
    calls_open: u64,
    cost_open: Decimal,
    work_damaged_beside: u64,
    /// `None` under a definition that counts estimates.
    passed_over: Option<PassedOverCounts>,
}

/// Whether the cost tied by record to a piece of work of `part` counts as
/// settled for a measure by piece of work (ADR-119): as for a run
/// ([`counts_as_settled`]), a piece of work whose commits are a yield, a loss
/// or pending is settled, and one whose commits are unknown or differ in state,
/// or in which no commit is placed, is not. The match is exhaustive over the
/// parts, with no wildcard arm on them, so a part the core adds does not
/// compile until it is decided here.
const fn work_part_counts_as_settled(part: WorkPart) -> bool {
    match part {
        WorkPart::State(OutcomeState::Yield | OutcomeState::Loss | OutcomeState::Pending) => true,
        WorkPart::State(OutcomeState::Unknown)
        | WorkPart::Mixed
        | WorkPart::NoLink
        | WorkPart::NotObserved => false,
    }
}

/// The parts of a piece of work whose cost tied by record is not settled, in
/// the order of [`WorkPart::ALL`]: what [`WorkChecks::unsettled_work_cost`]
/// sums with the cost outside any piece of work, and what an output names
/// beside it.
pub fn unsettled_work_parts() -> Vec<WorkPart> {
    WorkPart::ALL
        .into_iter()
        .filter(|part| !work_part_counts_as_settled(*part))
        .collect()
}

/// The reported cost of the calls of the range in pieces of work of `part`,
/// tied by `tie`.
fn part_cost(work: &WorkOutcomes<'_>, part: WorkPart, tie: Tie) -> Decimal {
    cost_of(work.parts().part(ByWorkSlot::Work { part, tie }))
}

impl WorkChecks {
    /// The checks of the range of `work` (the whole ledger), its account
    /// [`WorkOutcomes::account`]: the checks of the range as for version 1,
    /// what is judged, and the shares outside work and on an estimate, every
    /// call's place taken from `work`'s one reading; the pieces of work in
    /// `open` are those a scope has open now, and `work_damaged_beside` the
    /// work mark and declaration files told beside the range.
    ///
    /// # Errors
    ///
    /// [`MeasureError`]: a sum does not fit.
    pub fn of(
        work: &WorkOutcomes<'_>,
        open: &BTreeSet<&WorkId>,
        unreadable: RangeUnreadable,
        work_damaged_beside: u64,
    ) -> Result<WorkChecks, MeasureError> {
        let account = work.account();
        let range = RangeChecks::of(account, unreadable);
        let (linked_judged, estimate_links) = linked_judged(account);
        let (mut placed_judged, mut estimate_placed) = (0u64, 0u64);
        for judged in work.commits() {
            if let JudgedCommit::Placed { .. } = judged {
                placed_judged = placed_judged.saturating_add(1);
                if let CommitWork::In {
                    tie: Tie::Estimate, ..
                } = judged.work()
                {
                    estimate_placed = estimate_placed.saturating_add(1);
                }
            }
        }
        let ties = work.split_ties();
        let outside = ties.part(TieSlot::Outside);
        let no_prompt = ties.part(TieSlot::NoPrompt);
        let mut unsettled_work_cost = cost_of(outside).checked_add(&cost_of(no_prompt))?;
        let mut estimate_tie_cost = Decimal::zero();
        for part in WorkPart::ALL {
            if !work_part_counts_as_settled(part) {
                unsettled_work_cost =
                    unsettled_work_cost.checked_add(&part_cost(work, part, Tie::Record))?;
            }
            estimate_tie_cost =
                estimate_tie_cost.checked_add(&part_cost(work, part, Tie::Estimate))?;
        }
        let estimate_tie_cost = match account.estimates() {
            EvidencePolicy::WithEstimates => Some(estimate_tie_cost),
            EvidencePolicy::RecordsOnly => None,
        };
        let (mut calls_open, mut cost_open) = (0u64, Decimal::zero());
        for called in work.called_works().filter(|called| open.contains(*called)) {
            for tie in Tie::ALL {
                let view = ties.part(TieSlot::In { work: called, tie });
                calls_open = calls_open.saturating_add(view.totals().calls());
                cost_open = cost_open.checked_add(&cost_of(view))?;
            }
        }
        Ok(WorkChecks {
            linked_judged,
            estimate_links,
            placed_judged,
            estimate_placed,
            calls_outside: outside.totals().calls(),
            calls_no_prompt: no_prompt.totals().calls(),
            estimate_tie_cost,
            unsettled_work_cost,
            calls_open,
            cost_open,
            work_damaged_beside,
            passed_over: work.passed_over().map(|passed| PassedOverCounts {
                linked: passed.linked(),
                unlinked: passed.unlinked(),
                calls: passed.calls().totals().calls(),
            }),
            range,
        })
    }

    /// Judges the checks under `bounds`: [`Trusted`], holding the reported
    /// cost of the range, when they pass, or every reason they fail, in the
    /// order of the module doc.
    ///
    /// # Errors
    ///
    /// [`MeasureError::Cost`]: a cost multiplied by a count of the bounds does
    /// not fit.
    pub fn judge(
        &self,
        bounds: &WorkBounds,
    ) -> Result<Result<Trusted, NonEmpty<WorkDistrust>>, MeasureError> {
        let range = &self.range;
        let share = bounds.share;
        if range.calls == 0 {
            let unreadable = if range.unreadable_records > 0 {
                vec![WorkDistrust::UnreadableRecords {
                    count: range.unreadable_records,
                }]
            } else {
                vec![]
            };
            return Ok(Err(NonEmpty::with_head(WorkDistrust::NoCalls, unreadable)));
        }
        let mut reasons = Vec::new();
        if range.disagreeing > 0 {
            reasons.push(WorkDistrust::PathsDisagree {
                calls: range.disagreeing,
                events: range.events,
            });
        }
        if range.tokens_absent > 0 {
            reasons.push(WorkDistrust::TokensAbsent {
                calls: range.tokens_absent,
            });
        }
        if range.cost_absent > 0 {
            reasons.push(WorkDistrust::CostAbsent {
                calls: range.cost_absent,
            });
        }
        if range.unreadable_records > 0 {
            reasons.push(WorkDistrust::UnreadableRecords {
                count: range.unreadable_records,
            });
        }
        if self.linked_judged == 0 && self.placed_judged == 0 {
            reasons.push(WorkDistrust::NothingJudged);
        } else {
            if share.exceeded_by_counts(self.estimate_links, self.linked_judged) {
                reasons.push(WorkDistrust::EstimateLinks {
                    links: self.estimate_links,
                    judged: self.linked_judged,
                });
            }
            if share.exceeded_by_counts(self.estimate_placed, self.placed_judged) {
                reasons.push(WorkDistrust::EstimatePlaced {
                    placed: self.estimate_placed,
                    judged: self.placed_judged,
                });
            }
        }
        if share.exceeded_by_counts(self.calls_outside, range.calls) {
            reasons.push(WorkDistrust::OutsideWork {
                calls: self.calls_outside,
                of: range.calls,
            });
        }
        if share.exceeded_by_counts(self.calls_no_prompt, range.calls) {
            reasons.push(WorkDistrust::NoPromptId {
                calls: self.calls_no_prompt,
                of: range.calls,
            });
        }
        // The cost is asked last: its answer ends the reasons, or is what the
        // checks hold when no reason is found.
        let cost: Result<Trusted, NonEmpty<WorkDistrust>> = if range.cost == Decimal::zero() {
            Err(NonEmpty::with_head(WorkDistrust::NoCost, Vec::new()))
        } else {
            let whole = &range.cost;
            let mut failing = Vec::new();
            if let Some(estimate) = &self.estimate_tie_cost
                && share.exceeded_by_costs(estimate, whole)?
            {
                failing.push(WorkDistrust::EstimateTies {
                    share: CostShare {
                        part: estimate.clone(),
                        whole: whole.clone(),
                    },
                });
            }
            if share.exceeded_by_costs(&self.unsettled_work_cost, whole)? {
                failing.push(WorkDistrust::UnsettledWork {
                    share: CostShare {
                        part: self.unsettled_work_cost.clone(),
                        whole: whole.clone(),
                    },
                });
            }
            match NonEmpty::new(failing) {
                None => Ok(Trusted {
                    cost: whole.clone(),
                }),
                Some(failing) => Err(failing),
            }
        };
        Ok(match cost {
            Ok(trusted) => match NonEmpty::new(reasons) {
                None => Ok(trusted),
                Some(reasons) => Err(reasons),
            },
            Err(last) => Err(joined(reasons, last)),
        })
    }

    /// The calls of the range.
    pub fn calls(&self) -> u64 {
        self.range.calls
    }

    /// The calls the two paths disagree on.
    pub fn disagreeing(&self) -> u64 {
        self.range.disagreeing
    }

    /// The calls that agree over the calls both paths can be asked about, or
    /// `None` when there are none.
    pub fn agreement(&self) -> Option<Ratio> {
        self.range.agreement
    }

    /// The calls with no token count.
    pub fn tokens_absent(&self) -> u64 {
        self.range.tokens_absent
    }

    /// The calls with no reported cost.
    pub fn cost_absent(&self) -> u64 {
        self.range.cost_absent
    }

    /// Every record the ledger could not read and every damaged file that
    /// could have held a call or a place: those of the calls, the sightings and
    /// the corrections, and the files `place_damaged_files` counts (ADR-109,
    /// ADR-112).
    pub fn unreadable_records(&self) -> u64 {
        self.range.unreadable_records
    }

    /// What is told beside the range: zero for the whole ledger, which counts
    /// everything in [`WorkChecks::unreadable_records`].
    pub fn unreadable_beside(&self) -> u64 {
        self.range.unreadable_beside
    }

    /// The linked commits judged: `judged.linked` of `outcomes`.
    pub fn linked_judged(&self) -> u64 {
        self.linked_judged
    }

    /// The linked commits judged that are linked on an estimate.
    pub fn estimate_links(&self) -> u64 {
        self.estimate_links
    }

    /// The commits placed with no link judged: `judged.placed` of
    /// `outcomes`, never added to the linked (ADR-116).
    pub fn placed_judged(&self) -> u64 {
        self.placed_judged
    }

    /// The commits placed with no link that are tied to their piece of work
    /// by an estimate.
    pub fn estimate_placed(&self) -> u64 {
        self.estimate_placed
    }

    /// The calls of the range outside any piece of work for a reason other
    /// than a missing prompt id.
    pub fn calls_outside(&self) -> u64 {
        self.calls_outside
    }

    /// The calls of the range with no prompt id.
    pub fn calls_no_prompt(&self) -> u64 {
        self.calls_no_prompt
    }

    /// The reported cost of the range, over the calls that have one.
    pub fn cost(&self) -> &Decimal {
        &self.range.cost
    }

    /// The reported cost of the calls tied to a piece of work by an estimate;
    /// `None` under a definition that excludes estimates, which counts none.
    pub fn estimate_tie_cost(&self) -> Option<&Decimal> {
        self.estimate_tie_cost.as_ref()
    }

    /// The reported cost not settled by work: the calls tied by record to
    /// pieces of work of the parts [`unsettled_work_parts`] gives, and the
    /// calls outside any piece of work.
    pub fn unsettled_work_cost(&self) -> &Decimal {
        &self.unsettled_work_cost
    }

    /// The calls of the range in pieces of work a scope has open now, in both
    /// ties. No bound is put on them.
    pub fn calls_open(&self) -> u64 {
        self.calls_open
    }

    /// The reported cost of those calls.
    pub fn cost_open(&self) -> &Decimal {
        &self.cost_open
    }

    /// The work mark files left out of their chain and the work declaration
    /// files that could not be read: told beside the range, since they decide
    /// no place (ADR-112).
    pub fn work_damaged_beside(&self) -> u64 {
        self.work_damaged_beside
    }

    /// What a definition that excludes estimates passed over; `None` under one
    /// that counts them.
    pub fn passed_over(&self) -> Option<PassedOverCounts> {
        self.passed_over
    }
}

/// `reasons` with `tail` after them, which is never empty.
fn joined<T: Clone>(reasons: Vec<T>, tail: NonEmpty<T>) -> NonEmpty<T> {
    let mut items = reasons;
    items.extend(tail.as_slice().iter().cloned());
    NonEmpty::new(items).unwrap_or(tail)
}

/// The figures of the calls of one tie of a piece of work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TieFigures {
    calls: u64,
    tokens: u64,
    cost: Decimal,
}

impl TieFigures {
    /// The figures of `view`.
    fn of(view: ScopeView<'_>) -> Result<TieFigures, MeasureError> {
        let totals = view.totals();
        Ok(TieFigures {
            calls: totals.calls(),
            tokens: totals.tokens().value().total()?,
            cost: cost_of(view),
        })
    }

    /// The calls.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// The four kinds of tokens summed.
    pub fn tokens(&self) -> u64 {
        self.tokens
    }

    /// The reported cost.
    pub fn cost(&self) -> &Decimal {
        &self.cost
    }
}

/// One piece of work with a call in the range: its part, whether a scope has
/// it open now, and the figures of its two ties, never added (ADR-110).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkFigures {
    work: WorkId,
    part: WorkPart,
    open: bool,
    record: TieFigures,
    /// `None` under a definition that excludes estimates: they were not
    /// counted, which is not a tie of no call (REQ-31).
    estimate: Option<TieFigures>,
}

impl WorkFigures {
    /// The piece of work.
    pub fn work(&self) -> &WorkId {
        &self.work
    }

    /// Its part, as `outcomes` gives it.
    pub fn part(&self) -> WorkPart {
        self.part
    }

    /// Whether a scope has it open now.
    pub fn open(&self) -> bool {
        self.open
    }

    /// The calls tied to it by record.
    pub fn record(&self) -> &TieFigures {
        &self.record
    }

    /// The calls tied to it by an estimate; `None` under a definition that
    /// excludes estimates, which counts none.
    pub fn estimate(&self) -> Option<&TieFigures> {
        self.estimate.as_ref()
    }
}

/// The figures tied by record of each piece of work of part `yield` that has a
/// call tied to it by record: the lowest and the highest, and how many there
/// are. A piece of work of part `yield` with no call tied by record (a commit
/// placed in work whose calls are outside the range, or tied by an estimate
/// only) has no figure to spread: it is counted apart, never as a figure of 0
/// (REQ-31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkSpread {
    works: u64,
    without_record_call: u64,
    cost: Option<(Decimal, Decimal)>,
    tokens: Option<(u64, u64)>,
}

impl WorkSpread {
    /// The pieces of work of part `yield` with a call tied by record: those
    /// the lowest and the highest are taken over.
    pub fn works(&self) -> u64 {
        self.works
    }

    /// The pieces of work of part `yield` with no call tied by record: not
    /// among those the lowest and the highest are taken over.
    pub fn without_record_call(&self) -> u64 {
        self.without_record_call
    }

    /// The lowest and the highest reported cost tied by record of one of them,
    /// or `None` when there is none.
    pub fn cost(&self) -> Option<&(Decimal, Decimal)> {
        self.cost.as_ref()
    }

    /// The lowest and the highest tokens tied by record of one of them, or
    /// `None` when there is none.
    pub fn tokens(&self) -> Option<(u64, u64)> {
        self.tokens
    }
}

/// The tokens and the reported cost of the range beside the pieces of work of
/// part `yield` (REQ-28's tokens per unit of work), kept as the figures and
/// never divided (REQ-31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerYieldedWork {
    tokens: u64,
    cost: Decimal,
    works: u64,
}

impl PerYieldedWork {
    /// The four kinds of tokens summed over the range, outside work included.
    pub fn tokens(&self) -> u64 {
        self.tokens
    }

    /// The reported cost of the range.
    pub fn cost(&self) -> &Decimal {
        &self.cost
    }

    /// Every piece of work of part `yield`: each piece of work in which a
    /// commit is placed and whose commits are a yield, whether or not a call
    /// of the range is tied to it, and by either tie; never zero.
    pub fn works(&self) -> u64 {
        self.works
    }
}

/// What a measure by piece of work rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkMeasureCounts {
    commits_linked: u64,
    commits_placed: u64,
    works: u64,
    calls: u64,
}

impl WorkMeasureCounts {
    /// The linked commits judged.
    pub fn commits_linked(&self) -> u64 {
        self.commits_linked
    }

    /// The commits placed with no link judged, never added to the linked.
    pub fn commits_placed(&self) -> u64 {
        self.commits_placed
    }

    /// The pieces of work with a call in the range.
    pub fn works(&self) -> u64 {
        self.works
    }

    /// The calls of the range.
    pub fn calls(&self) -> u64 {
        self.calls
    }
}

/// A measure by piece of work as a set (REQ-29): only made when the checks
/// pass. Every share is read on the record tie only (ADR-110).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkMeasureSet {
    cost_yield: CostShare,
    four_summed: Option<Ratio>,
    output_only: Option<Ratio>,
    baseline: Baseline,
    per_yielded: Option<PerYieldedWork>,
    spread: WorkSpread,
    works: Vec<WorkFigures>,
    counts: WorkMeasureCounts,
}

impl WorkMeasureSet {
    /// The reported cost of the calls tied by record to pieces of work of
    /// part `yield`, over that of the range.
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

    /// The baseline: none is kept (ADR-25).
    pub fn baseline(&self) -> Baseline {
        self.baseline
    }

    /// The tokens and cost of the range beside the pieces of work of part
    /// `yield`; `None` when there is none.
    pub fn per_yielded(&self) -> Option<&PerYieldedWork> {
        self.per_yielded.as_ref()
    }

    /// The spread over the pieces of work of part `yield` with a call tied by
    /// record, those with none counted apart.
    pub fn spread(&self) -> &WorkSpread {
        &self.spread
    }

    /// Each piece of work with a call in the range, by id.
    pub fn works(&self) -> &[WorkFigures] {
        &self.works
    }

    /// What the measure rests on.
    pub fn counts(&self) -> WorkMeasureCounts {
        self.counts
    }

    /// The set of a range whose checks passed.
    fn of(
        work: &WorkOutcomes<'_>,
        open: &BTreeSet<&WorkId>,
        checks: &WorkChecks,
        trusted: &Trusted,
    ) -> Result<WorkMeasureSet, MeasureError> {
        let yield_part = WorkPart::State(OutcomeState::Yield);
        let all = work.parts().all();
        let all = all.totals();
        let yields = work.parts().part(ByWorkSlot::Work {
            part: yield_part,
            tie: Tie::Record,
        });
        let yields = yields.totals();
        let ties = work.split_ties();
        let counts_estimates = match work.account().estimates() {
            EvidencePolicy::WithEstimates => true,
            EvidencePolicy::RecordsOnly => false,
        };
        let mut works = Vec::new();
        for called in work.called_works() {
            let estimate = if counts_estimates {
                Some(TieFigures::of(ties.part(TieSlot::In {
                    work: called,
                    tie: Tie::Estimate,
                }))?)
            } else {
                None
            };
            works.push(WorkFigures {
                work: called.clone(),
                part: work.part_of(called),
                open: open.contains(called),
                record: TieFigures::of(ties.part(TieSlot::In {
                    work: called,
                    tie: Tie::Record,
                }))?,
                estimate,
            });
        }
        let mut spread = WorkSpread {
            works: 0,
            without_record_call: 0,
            cost: None,
            tokens: None,
        };
        let mut yielded = 0u64;
        for judged in work.works().filter(|judged| judged.part() == yield_part) {
            yielded = yielded.saturating_add(1);
            let record = TieFigures::of(ties.part(TieSlot::In {
                work: judged.work(),
                tie: Tie::Record,
            }))?;
            // A piece of work with no call tied by record has no figure to
            // spread: counted apart, never as a figure of 0 (REQ-31).
            if record.calls == 0 {
                spread.without_record_call = spread.without_record_call.saturating_add(1);
                continue;
            }
            spread.works = spread.works.saturating_add(1);
            spread.cost = Some(match spread.cost.take() {
                None => (record.cost.clone(), record.cost.clone()),
                Some((lowest, highest)) => {
                    let lowest = if record.cost.checked_cmp(&lowest)? == Ordering::Less {
                        record.cost.clone()
                    } else {
                        lowest
                    };
                    let highest = if record.cost.checked_cmp(&highest)? == Ordering::Greater {
                        record.cost.clone()
                    } else {
                        highest
                    };
                    (lowest, highest)
                }
            });
            spread.tokens = Some(match spread.tokens {
                None => (record.tokens, record.tokens),
                Some((lowest, highest)) => (lowest.min(record.tokens), highest.max(record.tokens)),
            });
        }
        let per_yielded = if yielded == 0 {
            None
        } else {
            Some(PerYieldedWork {
                tokens: all.tokens().value().total()?,
                cost: trusted.cost().clone(),
                works: yielded,
            })
        };
        let counts = WorkMeasureCounts {
            commits_linked: checks.linked_judged,
            commits_placed: checks.placed_judged,
            works: count(works.len()),
            calls: checks.range.calls,
        };
        Ok(WorkMeasureSet {
            cost_yield: trusted.share_of(cost_of(work.parts().part(ByWorkSlot::Work {
                part: yield_part,
                tie: Tie::Record,
            }))),
            four_summed: Ratio::of(
                yields.tokens().value().total()?,
                all.tokens().value().total()?,
            ),
            output_only: Ratio::of(
                yields.tokens().value().output(),
                all.tokens().value().output(),
            ),
            baseline: Baseline::NotKept,
            per_yielded,
            spread,
            works,
            counts,
        })
    }
}

/// What is offered of a range by piece of work: the set, or why none is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkOffered {
    /// The checks passed. The set is boxed: it is many times the size of the
    /// reasons.
    Measure(Box<WorkMeasureSet>),
    /// The checks failed, for these reasons; no figure of the work is shown.
    Withheld(NonEmpty<WorkDistrust>),
}

/// What `measure` reports under a definition of unit `work`: the checks of the
/// whole ledger, judged first under [`WorkBounds::WORK_1`], and the measure by
/// piece of work or why there is none (ADR-119).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkMeasureReport {
    definition: DefinitionRef,
    estimates: EvidencePolicy,
    judged_at: Timestamp,
    bounds: WorkBounds,
    checks: WorkChecks,
    offered: WorkOffered,
}

impl WorkMeasureReport {
    /// Judges the checks of `work`'s range ([`WorkChecks::of`]) under
    /// [`WorkBounds::WORK_1`] and makes the set when they pass.
    ///
    /// # Errors
    ///
    /// [`MeasureError`]: a sum does not fit.
    pub fn of(
        work: &WorkOutcomes<'_>,
        open: &BTreeSet<&WorkId>,
        unreadable: RangeUnreadable,
        work_damaged_beside: u64,
    ) -> Result<WorkMeasureReport, MeasureError> {
        let bounds = WorkBounds::WORK_1;
        let checks = WorkChecks::of(work, open, unreadable, work_damaged_beside)?;
        let offered = match checks.judge(&bounds)? {
            Err(reasons) => WorkOffered::Withheld(reasons),
            Ok(trusted) => {
                WorkOffered::Measure(Box::new(WorkMeasureSet::of(work, open, &checks, &trusted)?))
            }
        };
        let account = work.account();
        Ok(WorkMeasureReport {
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

    /// The switch of estimates the links, the places and the ties were read
    /// under.
    pub fn estimates(&self) -> EvidencePolicy {
        self.estimates
    }

    /// When the commits were judged.
    pub fn judged_at(&self) -> Timestamp {
        self.judged_at
    }

    /// The bounds the checks were judged under: always `work-1`.
    pub fn bounds(&self) -> &WorkBounds {
        &self.bounds
    }

    /// The checks.
    pub fn checks(&self) -> &WorkChecks {
        &self.checks
    }

    /// The measure, or why none is offered.
    pub fn offered(&self) -> &WorkOffered {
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

    // ---- a measure by piece of work: the judgement --------------------------

    /// Checks by work that pass `work-1`: 10 calls that agree, all with tokens
    /// and a cost of 1, 4 linked commits and 2 placed judged on records, a
    /// tenth of the calls outside, a tenth with no prompt id, a tenth of the
    /// cost on an estimate and a tenth not settled.
    fn passing_work() -> WorkChecks {
        WorkChecks {
            range: RangeChecks {
                calls: 10,
                disagreeing: 0,
                events: RangeEvents::Received,
                agreement: Ratio::of(10, 10),
                tokens_absent: 0,
                cost_absent: 0,
                unreadable_records: 0,
                unreadable_beside: 0,
                cost: dec("1"),
            },
            linked_judged: 4,
            estimate_links: 0,
            placed_judged: 2,
            estimate_placed: 0,
            calls_outside: 1,
            calls_no_prompt: 1,
            estimate_tie_cost: Some(dec("0.1")),
            unsettled_work_cost: dec("0.1"),
            calls_open: 0,
            cost_open: Decimal::zero(),
            work_damaged_beside: 0,
            passed_over: None,
        }
    }

    fn work_reasons(checks: &WorkChecks) -> Vec<WorkDistrust> {
        match checks.judge(&WorkBounds::WORK_1).expect("fits") {
            Ok(_) => vec![],
            Err(reasons) => reasons.as_slice().to_vec(),
        }
    }

    #[test]
    fn the_bounds_of_a_measure_by_work_are_work_1_and_a_tenth_and_version_1_is_unchanged() {
        let bounds = WorkBounds::WORK_1;
        assert_eq!(bounds.version(), "work-1");
        assert_eq!(
            (bounds.share().numerator(), bounds.share().denominator()),
            (1, 10)
        );
        assert_eq!(TrustBounds::V1.version(), "1");
    }

    #[test]
    fn checks_by_work_at_every_bound_give_no_reason_and_hold_the_cost() {
        let checks = passing_work();
        assert_eq!(work_reasons(&checks), vec![]);
        let trusted = checks
            .judge(&WorkBounds::WORK_1)
            .expect("fits")
            .expect("the checks pass");
        assert_eq!(trusted.cost(), &dec("1"));
    }

    #[test]
    fn a_range_by_work_with_no_call_gives_that_reason_and_its_unreadable_records() {
        let checks = WorkChecks {
            range: RangeChecks {
                calls: 0,
                unreadable_records: 2,
                cost: Decimal::zero(),
                ..passing_work().range
            },
            calls_outside: 0,
            calls_no_prompt: 0,
            ..passing_work()
        };
        assert_eq!(
            work_reasons(&checks),
            vec![
                WorkDistrust::NoCalls,
                WorkDistrust::UnreadableRecords { count: 2 }
            ]
        );
    }

    #[test]
    fn every_reason_by_work_is_given_in_its_order() {
        let checks = WorkChecks {
            range: RangeChecks {
                disagreeing: 2,
                tokens_absent: 1,
                cost_absent: 3,
                unreadable_records: 4,
                ..passing_work().range
            },
            estimate_links: 1,
            linked_judged: 2,
            estimate_placed: 1,
            placed_judged: 2,
            calls_outside: 2,
            calls_no_prompt: 3,
            estimate_tie_cost: Some(dec("0.2")),
            unsettled_work_cost: dec("0.3"),
            ..passing_work()
        };
        assert_eq!(
            work_reasons(&checks),
            vec![
                WorkDistrust::PathsDisagree {
                    calls: 2,
                    events: RangeEvents::Received
                },
                WorkDistrust::TokensAbsent { calls: 1 },
                WorkDistrust::CostAbsent { calls: 3 },
                WorkDistrust::UnreadableRecords { count: 4 },
                WorkDistrust::EstimateLinks {
                    links: 1,
                    judged: 2
                },
                WorkDistrust::EstimatePlaced {
                    placed: 1,
                    judged: 2
                },
                WorkDistrust::OutsideWork { calls: 2, of: 10 },
                WorkDistrust::NoPromptId { calls: 3, of: 10 },
                WorkDistrust::EstimateTies {
                    share: CostShare::of(dec("0.2"), dec("1")).expect("a whole")
                },
                WorkDistrust::UnsettledWork {
                    share: CostShare::of(dec("0.3"), dec("1")).expect("a whole")
                },
            ]
        );
    }

    #[test]
    fn commits_placed_alone_are_judged_and_neither_count_is_added_to_the_other() {
        let placed_only = WorkChecks {
            linked_judged: 0,
            placed_judged: 3,
            ..passing_work()
        };
        assert_eq!(work_reasons(&placed_only), vec![]);
        let none = WorkChecks {
            linked_judged: 0,
            placed_judged: 0,
            ..passing_work()
        };
        assert_eq!(work_reasons(&none), vec![WorkDistrust::NothingJudged]);
        // Two of ten placed commits on an estimate fail over the placed alone,
        // though over the twenty judged in all they would be a tenth.
        let estimate_placed = WorkChecks {
            linked_judged: 10,
            placed_judged: 10,
            estimate_placed: 2,
            ..passing_work()
        };
        assert_eq!(
            work_reasons(&estimate_placed),
            vec![WorkDistrust::EstimatePlaced {
                placed: 2,
                judged: 10
            }]
        );
    }

    #[test]
    fn the_shares_of_calls_outside_work_and_with_no_prompt_id_are_bounded_apart() {
        let above_outside = WorkChecks {
            calls_outside: 2,
            ..passing_work()
        };
        assert_eq!(
            work_reasons(&above_outside),
            vec![WorkDistrust::OutsideWork { calls: 2, of: 10 }]
        );
        let above_no_prompt = WorkChecks {
            calls_no_prompt: 2,
            ..passing_work()
        };
        assert_eq!(
            work_reasons(&above_no_prompt),
            vec![WorkDistrust::NoPromptId { calls: 2, of: 10 }]
        );
    }

    #[test]
    fn the_cost_on_an_estimate_tie_above_a_tenth_fails_and_none_counted_is_not_judged() {
        let above = WorkChecks {
            estimate_tie_cost: Some(dec("0.1000001")),
            ..passing_work()
        };
        assert_eq!(
            work_reasons(&above),
            vec![WorkDistrust::EstimateTies {
                share: CostShare::of(dec("0.1000001"), dec("1")).expect("a whole")
            }]
        );
        let excluded = WorkChecks {
            estimate_tie_cost: None,
            ..passing_work()
        };
        assert_eq!(work_reasons(&excluded), vec![]);
    }

    #[test]
    fn a_range_by_work_whose_cost_is_zero_has_no_yield() {
        let checks = WorkChecks {
            range: RangeChecks {
                cost: Decimal::zero(),
                ..passing_work().range
            },
            estimate_tie_cost: Some(Decimal::zero()),
            unsettled_work_cost: Decimal::zero(),
            ..passing_work()
        };
        assert_eq!(work_reasons(&checks), vec![WorkDistrust::NoCost]);
    }

    #[test]
    fn work_open_now_and_what_is_told_beside_withhold_nothing() {
        let checks = WorkChecks {
            calls_open: 10,
            cost_open: dec("1"),
            work_damaged_beside: 3,
            passed_over: Some(PassedOverCounts {
                linked: 1,
                unlinked: 1,
                calls: 5,
            }),
            ..passing_work()
        };
        assert_eq!(work_reasons(&checks), vec![]);
    }

    #[test]
    fn a_bound_by_work_on_costs_of_a_million_dollars_at_scale_20_fits() {
        let whole = dec(&format!("1000000.{}1", "0".repeat(18)));
        let checks = WorkChecks {
            range: RangeChecks {
                cost: whole,
                ..passing_work().range
            },
            estimate_tie_cost: Some(dollars(100_000, 1)),
            unsettled_work_cost: dollars(100_000, 1),
            ..passing_work()
        };
        assert_eq!(work_reasons(&checks), vec![]);
    }

    #[test]
    fn the_parts_of_work_not_settled_are_unknown_mixed_no_link_and_not_observed() {
        assert_eq!(
            unsettled_work_parts(),
            vec![
                WorkPart::State(OutcomeState::Unknown),
                WorkPart::Mixed,
                WorkPart::NoLink,
                WorkPart::NotObserved,
            ]
        );
    }

    // ---- a measure by piece of work: from the facts -------------------------

    /// The facts of session s1: prompt p1 stamped A and p2 stamped B, the main
    /// run's Bash call t1 made in p1, and a placement of basis estimate that
    /// puts p2 in A.
    fn work_places() -> crate::domain::place::PlaceFacts {
        use crate::domain::ids::{MethodId, PromptId, WriterName};
        use crate::domain::instruction::CallInstructions;
        use crate::domain::link::links::fixtures::{session, tool};
        use crate::domain::link::sighting::CallKey;
        use crate::domain::observation::SeenPlace;
        use crate::domain::place::{PlaceFacts, ToolMarks};
        use crate::domain::placement::{
            Basis as PlacementBasis, Grounds, KeptPlacement, Placement, PlacementContent,
            PlacementKey, PlacementSays, PlacementSubject, Placements,
        };
        use crate::domain::prompt::{PromptRef, PromptSubmission, Submissions};
        use crate::domain::tie::{
            CarriedPrompt, Kept, RunStarts, StartedBy, TiedCall, ToolCallRecords, ToolCallTie,
            TranscriptToolUse,
        };
        use crate::domain::uncounted::Damaged;
        use crate::domain::work::{PromptStamp, StampSource, Stamped, Stamps};

        let prompt =
            |text: &str| PromptRef::new(session("s1"), PromptId::try_from(text).expect("valid"));
        let stamps = [("p1", "A"), ("p2", "B")];
        let placement = KeptPlacement::new(
            PlacementKey::from_sha256(&[1; 32]),
            Placement::new(
                PlacementContent::new(
                    PlacementSubject::Prompt(prompt("p2")),
                    PlacementSays::Work(WorkId::try_from("A").expect("valid")),
                    Grounds::of(
                        PlacementBasis::Estimate,
                        Some(MethodId::try_from("window/1").expect("valid")),
                    )
                    .expect("an estimate names its method"),
                    WriterName::try_from("reader").expect("valid"),
                ),
                None,
                None,
                None,
                Timestamp::from_unix_nanos(1_000),
                None,
            ),
        );
        PlaceFacts::new(
            Submissions::new(stamps.iter().map(|(p, _)| PromptSubmission::new(prompt(p)))),
            Stamps::new(stamps.iter().map(|(p, w)| {
                PromptStamp::new(
                    prompt(p),
                    Stamped::work(
                        WorkId::try_from(*w).expect("valid"),
                        BTreeSet::from([StampSource::Variable]),
                    )
                    .expect("a source"),
                )
            })),
            ToolCallRecords::new(
                vec![ToolCallTie::new(
                    CallKey::new(session("s1"), tool("t1")),
                    SeenPlace::Main,
                    TiedCall::Bash,
                    CarriedPrompt::Carried(PromptId::try_from("p1").expect("valid")),
                )],
                Vec::<ToolCallTie>::new(),
                Vec::<TranscriptToolUse>::new(),
                Vec::<TranscriptToolUse>::new(),
            ),
            RunStarts::new(Kept::new(
                Vec::<((SessionId, crate::domain::ids::AgentId), StartedBy)>::new(),
                Vec::<(SessionId, crate::domain::ids::AgentId)>::new(),
            )),
            CallInstructions::default(),
            Placements::new(vec![placement], BTreeSet::new()),
            ToolMarks::default(),
            Damaged::default(),
        )
    }

    /// The account under a definition of unit `work` and `estimates` of: r1
    /// in p1 (8), r2 in p2 (1), and r3 in p9, a prompt no hook saw (1); commit
    /// 3, made by t1, a yield.
    fn work_account(estimates: EvidencePolicy) -> OutcomeAccount {
        let stored = [("r1", "p1", "8"), ("r2", "p2", "1"), ("r3", "p9", "1")]
            .into_iter()
            .zip(1u128..)
            .map(|((request, prompt, cost), n)| {
                let spec = FactSpec::event(request).prompt(prompt).cost(cost);
                Received::new(spec.observation(n), |_| EventKind::NotStated)
            });
        let calls = Calls::from_evidence(stored, Vec::new()).expect("no duplicate key");
        let definition = Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            Unit::Work,
            estimates,
            vec![Rule::new(
                Condition::PullRequest(PullRequestState::Merged),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows");
        OutcomeAccount::of(
            calls,
            &kept_sightings(vec![record(3, &seen("s1"), "t1")]),
            &Corrections::default(),
            &definition,
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            |_, _| Answer::Holds(Strength::Record),
        )
        .expect("fits")
    }

    fn work_id(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    #[test]
    fn a_measure_by_work_reads_the_yield_on_the_record_tie_and_writes_the_estimate_beside() {
        let places = work_places();
        let account = work_account(EvidencePolicy::WithEstimates);
        let sightings = kept_sightings(vec![record(3, &seen("s1"), "t1")]);
        let work =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let a = work_id("A");
        let open = BTreeSet::from([&a]);
        let checks = WorkChecks::of(&work, &open, RangeUnreadable::default(), 0).expect("fits");
        // r2 is in A by the estimate: its cost is on the estimate tie, and r3
        // is outside any piece of work.
        assert_eq!(checks.estimate_tie_cost(), Some(&dec("1")));
        assert_eq!(checks.unsettled_work_cost(), &dec("1"));
        assert_eq!(checks.calls_outside(), 1);
        assert_eq!(checks.calls_no_prompt(), 0);
        assert_eq!((checks.calls_open(), checks.cost_open()), (2, &dec("9")));
        assert_eq!(checks.passed_over(), None);
        let trusted = Trusted { cost: dec("10") };
        let set = WorkMeasureSet::of(&work, &open, &checks, &trusted).expect("fits");
        // The yield is read on the record tie alone: 8 of 10, not 9.
        assert_eq!(
            set.cost_yield(),
            &CostShare::of(dec("8"), dec("10")).expect("a whole")
        );
        assert_eq!(set.works().len(), 1);
        let figures = &set.works()[0];
        assert_eq!(figures.work(), &a);
        assert_eq!(figures.part(), work.part_of(&a));
        assert_eq!(figures.part(), WorkPart::State(OutcomeState::Yield));
        assert!(figures.open());
        assert_eq!(
            (figures.record().calls(), figures.record().cost()),
            (1, &dec("8"))
        );
        let estimate = figures.estimate().expect("estimates are counted");
        assert_eq!((estimate.calls(), estimate.cost()), (1, &dec("1")));
        assert_eq!(set.spread().works(), 1);
        assert_eq!(set.spread().without_record_call(), 0);
        assert_eq!(set.spread().cost(), Some(&(dec("8"), dec("8"))));
        let per = set.per_yielded().expect("a piece of work of yield");
        assert_eq!((per.cost(), per.works()), (&dec("10"), 1));
        assert_eq!(set.counts().commits_linked(), 1);
        assert_eq!(set.counts().commits_placed(), 0);
        assert_eq!(set.counts().calls(), 3);
    }

    #[test]
    fn a_measure_by_work_that_excludes_estimates_counts_none_and_says_what_it_passed_over() {
        let places = work_places();
        let account = work_account(EvidencePolicy::RecordsOnly);
        let sightings = kept_sightings(vec![record(3, &seen("s1"), "t1")]);
        let work =
            WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
        let checks =
            WorkChecks::of(&work, &BTreeSet::new(), RangeUnreadable::default(), 0).expect("fits");
        // Not counted, which is not a cost of zero.
        assert_eq!(checks.estimate_tie_cost(), None);
        // r2 stays in B by its stamp, a piece of work no commit is placed in:
        // its cost is not settled, with r3 outside.
        assert_eq!(checks.unsettled_work_cost(), &dec("2"));
        assert_eq!(checks.passed_over().map(|passed| passed.calls()), Some(1));
        let set = WorkMeasureSet::of(
            &work,
            &BTreeSet::new(),
            &checks,
            &Trusted { cost: dec("10") },
        )
        .expect("fits");
        // No estimate tie is counted: none, not a tie of no call.
        let parts: Vec<(&str, WorkPart, Option<&TieFigures>)> = set
            .works()
            .iter()
            .map(|figures| (figures.work().as_str(), figures.part(), figures.estimate()))
            .collect();
        assert_eq!(
            parts,
            vec![
                ("A", WorkPart::State(OutcomeState::Yield), None),
                ("B", WorkPart::NotObserved, None),
            ]
        );
    }

    /// The account of [`work_account`] with every call in p2, so no call of
    /// the range is in p1, where commit 3's tool call put it in A.
    fn account_with_calls_in_p2(estimates: EvidencePolicy) -> OutcomeAccount {
        let stored = [("r1", "p2", "8"), ("r2", "p2", "2")]
            .into_iter()
            .zip(1u128..)
            .map(|((request, prompt, cost), n)| {
                let spec = FactSpec::event(request).prompt(prompt).cost(cost);
                Received::new(spec.observation(n), |_| EventKind::NotStated)
            });
        let calls = Calls::from_evidence(stored, Vec::new()).expect("no duplicate key");
        let base = work_account(estimates);
        let definition = Definition::new(
            base.definition().clone(),
            Unit::Work,
            estimates,
            vec![Rule::new(
                Condition::PullRequest(PullRequestState::Merged),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows");
        OutcomeAccount::of(
            calls,
            &kept_sightings(vec![record(3, &seen("s1"), "t1")]),
            &Corrections::default(),
            &definition,
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            present,
            |_, _| Answer::Holds(Strength::Record),
        )
        .expect("fits")
    }

    #[test]
    fn a_piece_of_work_of_yield_with_no_call_tied_by_record_is_counted_apart_from_the_spread() {
        let places = work_places();
        let sightings = kept_sightings(vec![record(3, &seen("s1"), "t1")]);
        // Excluded: p2 stays in B by its stamp, and A, where commit 3 is
        // placed, has no call at all. Counted: p2 is in A by the estimate, so
        // A has calls tied by an estimate only.
        for estimates in [EvidencePolicy::RecordsOnly, EvidencePolicy::WithEstimates] {
            let account = account_with_calls_in_p2(estimates);
            let work =
                WorkOutcomes::of(&account, &places, &sightings, &Pricing::NoTable).expect("fits");
            assert_eq!(
                work.part_of(&work_id("A")),
                WorkPart::State(OutcomeState::Yield)
            );
            let checks = WorkChecks::of(&work, &BTreeSet::new(), RangeUnreadable::default(), 0)
                .expect("fits");
            let set = WorkMeasureSet::of(
                &work,
                &BTreeSet::new(),
                &checks,
                &Trusted { cost: dec("10") },
            )
            .expect("fits");
            let spread = set.spread();
            assert_eq!(
                (spread.works(), spread.without_record_call()),
                (0, 1),
                "{estimates:?}"
            );
            // No lowest or highest of 0 is taken from it.
            assert_eq!(spread.cost(), None, "{estimates:?}");
            assert_eq!(spread.tokens(), None, "{estimates:?}");
            // It is still a piece of work of part `yield` beside the range.
            let per = set.per_yielded().expect("a piece of work of yield");
            assert_eq!((per.cost(), per.works()), (&dec("10"), 1), "{estimates:?}");
        }
    }
}
