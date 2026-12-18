//! Totals: sums over calls, each with what it rests on.
//!
//! A total is a [`Figure`]: the value, how many calls were added into it, how
//! many could not be, and how many calls carry each kind of finding. The number
//! and its evidence are one value that cannot be taken apart (REQ-27). Totals
//! are given for the whole range and for each run, and the per-run figures add
//! up to the whole (REQ-3), a run being a [`Run`].
//!
//! ```text
//! Calls --Totals::of(calls, pricing)--> Totals
//!                                         |-- all()    ScopeView   every call
//!                                         `-- runs()   Runs        the same calls, split:
//!                                                      (&Run, ScopeView) for each run,
//!                                                      Run = session + place (RunRef)
//!
//! Calls --Totals::split(calls, pricing, part_of)--> Split<P>
//!                                         |-- all()    the same ScopeView as Totals::of gives
//!                                         |-- runs()   (&Run, P, ScopeView): each run with the
//!                                         |            part `part_of` put it in, asked once
//!                                         `-- part(p)  ScopeView of the calls of the runs of
//!                                                      part p; the scope of no call when none
//!
//! ScopeView { totals: RunTotals,                          counts of the scope
//!             cost:   ScopeCost }
//! RunTotals { calls, without_prompt,
//!             tokens, cache_write_split, reported_cost }  each a Figure
//! ScopeCost = NotComputed                                 no price table was given
//!           | Computed { table, figure: ComputedCostFigure }
//! ComputedCostFigure { figure: Figure<Decimal>, unpriced: UnpricedCounts }
//!
//! per call, per figure:
//!   value Present -> added into the value      counted += 1
//!   value Absent  -> not added                 absent  += 1
//!   findings of the call -> counted by kind (whether added or not)
//!
//! per call, with a table (the computed cost):
//!   PriceTable::price -> Priced   -> amount added into the value   counted += 1
//!                     -> Unpriced -> not added                     absent  += 1,
//!                                    and counted under its reason
//! ```
//!
//! Invariants:
//!
//! - A value that is absent is counted as absent and never added as zero
//!   (REQ-4). `counted + absent` is the number of calls in the scope.
//! - Every call is in the whole and in exactly one run, so the figures of the
//!   runs add up to the figure of the whole (REQ-3, REQ-8). The same holds for
//!   the number of calls and the number without a prompt id, and for the
//!   computed cost: its value, its counts and its counts by reason. One loop,
//!   generic over what it adds, puts each call in the whole and in its run, so
//!   this holds whether or not a table was given.
//! - [`Totals::split`] goes through the same loop as [`Totals::of`], which also
//!   puts each call in the part of its run: every call is in the whole, in its
//!   run and in the one part of its run, so the figures of the parts add up to
//!   the figure of the whole in everything listed above. A part is decided once
//!   for each run, when the run is first met, and is the one `runs` returns; and
//!   a part that no call fell in is the scope of no call, never missing. No sum
//!   fails for a part alone: a call is added to the whole first, and a part's
//!   sum is part of the whole's, of values that are never negative.
//! - Whether a cost was computed is decided once for the whole [`Totals`], by
//!   the [`Pricing`] it was made with: every scope has a computed cost or none
//!   does, and the scopes never differ.
//! - A computed cost is the sum of the calls that were priced; a call that was
//!   not is counted as absent and under its reason, so that `absent` is the sum
//!   of the counts by reason (REQ-4, REQ-31). It is a figure of its own and is
//!   never added to the reported cost (REQ-6, ADR-7). It names the table it came
//!   from (REQ-27, ADR-47).
//! - A call without a prompt id is one whose prompt is absent
//!   ([`Measured::is_absent`]); it is counted here, once, so that nothing
//!   outside the domain counts calls (REQ-8, ADR-44).
//! - The token total and the cache-write split total are separate figures: the
//!   split is not folded into the tokens.
//! - Reported costs are summed exactly, with no float (REQ-6). So are computed
//!   costs, and nothing is rounded (ADR-49).
//!
//! # Errors
//!
//! [`TotalsError`] says why a total cannot be formed.
//!
//! - `Tokens`: a token or cache-write sum does not fit in a `u64`. Counts of
//!   that size are not real; look for a count read from the wrong field.
//! - `Cost`: a reported-cost sum does not fit the decimal type. Look for a
//!   cost read from the wrong field.
//! - `ComputedCost`: pricing a call or summing the computed costs does not fit
//!   the decimal type. Look for a price, or a count, of the wrong size.

use std::collections::BTreeMap;
use std::collections::btree_map;

use super::call::{Call, Calls, FindingCounts, increment};
use super::cost::{Currency, Decimal, DecimalError, ReportedCost};
use super::measured::Measured;
use super::observation::Run;
use super::price::{PriceTable, Pricing, TableCost, TableRef, UnpricedCounts};
use super::tokens::{CacheWriteSplit, TokenCounts, TokenError};

/// Why a total cannot be formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TotalsError {
    /// A token or cache-write sum does not fit.
    #[error("a token sum failed")]
    Tokens(#[from] TokenError),
    /// A reported-cost sum does not fit.
    #[error("a cost sum failed")]
    Cost(#[source] DecimalError),
    /// A computed cost, or a sum of them, does not fit.
    #[error("a computed cost failed")]
    ComputedCost(#[source] DecimalError),
}

/// A number together with what it rests on (REQ-27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure<T> {
    value: T,
    counted: u64,
    absent: u64,
    findings: FindingCounts,
}

impl<T> Figure<T> {
    /// The sum over the calls whose value was present.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// How many calls were added into the value.
    pub fn counted(&self) -> u64 {
        self.counted
    }

    /// How many calls had no value and so were not added (REQ-4).
    pub fn absent(&self) -> u64 {
        self.absent
    }

    /// How many of the calls in range carry each kind of finding, whether they
    /// were added or not.
    pub fn findings(&self) -> &FindingCounts {
        &self.findings
    }
}

/// The figures of one scope: the whole range, or one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTotals {
    calls: u64,
    without_prompt: u64,
    tokens: Figure<TokenCounts>,
    cache_write_split: Figure<CacheWriteSplit>,
    reported_cost: Figure<ReportedCost>,
}

impl RunTotals {
    /// How many calls the scope holds.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// How many of those calls have no prompt id (REQ-8, ADR-44).
    pub fn without_prompt(&self) -> u64 {
        self.without_prompt
    }

    /// The token counts, kind by kind.
    pub fn tokens(&self) -> &Figure<TokenCounts> {
        &self.tokens
    }

    /// The split of cache writes by lifetime, a figure of its own.
    pub fn cache_write_split(&self) -> &Figure<CacheWriteSplit> {
        &self.cache_write_split
    }

    /// The sum of the costs the provider reported. Calls without a reported
    /// cost are counted as absent (REQ-6).
    pub fn reported_cost(&self) -> &Figure<ReportedCost> {
        &self.reported_cost
    }
}

/// The computed cost of one scope: the sum of what the calls priced came to, and
/// how many calls were not priced, and why.
///
/// The currency of the sum is the table's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedCostFigure {
    figure: Figure<Decimal>,
    unpriced: UnpricedCounts,
}

impl ComputedCostFigure {
    /// The sum over the calls that were priced (`counted`), with the calls that
    /// were not (`absent`).
    pub fn figure(&self) -> &Figure<Decimal> {
        &self.figure
    }

    /// How many calls were not priced, for each kind of reason. They add up to
    /// the `absent` of [`ComputedCostFigure::figure`].
    pub fn unpriced(&self) -> &UnpricedCounts {
        &self.unpriced
    }
}

/// What a scope has of a computed cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeCost<'a> {
    /// No table was given, so no cost was computed.
    NotComputed,
    /// A table was given: the cost computed from it, and the table.
    Computed {
        /// The table the cost was computed from.
        table: &'a TableRef,
        /// The computed cost of the scope.
        figure: &'a ComputedCostFigure,
    },
}

/// One scope, the whole range or a run: its counts and its computed cost, which
/// belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeView<'a> {
    totals: &'a RunTotals,
    cost: ScopeCost<'a>,
}

impl<'a> ScopeView<'a> {
    /// The counts and the figures of the scope.
    pub fn totals(&self) -> &'a RunTotals {
        self.totals
    }

    /// The computed cost of the scope, or that none was computed.
    pub fn cost(&self) -> ScopeCost<'a> {
        self.cost
    }
}

/// The totals of a range of calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals(Inner);

/// The totals of the two ways a range is made: with no table, and with one. A
/// scope of the second has a computed cost without fail, and one of the first
/// has none to hold.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Inner {
    NotComputed {
        all: Box<RunTotals>,
        by_run: BTreeMap<Run, RunTotals>,
    },
    Computed {
        table: TableRef,
        all: Box<Priced>,
        by_run: BTreeMap<Run, Priced>,
    },
}

/// A scope's counts with its computed cost.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Priced {
    totals: RunTotals,
    cost: ComputedCostFigure,
}

impl Priced {
    fn view<'a>(&'a self, table: &'a TableRef) -> ScopeView<'a> {
        ScopeView {
            totals: &self.totals,
            cost: ScopeCost::Computed {
                table,
                figure: &self.cost,
            },
        }
    }
}

/// A running sum for one scope.
trait ScopeAccumulator {
    /// Adds one call.
    fn add(&mut self, call: &Call) -> Result<(), TotalsError>;
}

/// The running sum of the counts of a scope: tokens, split, reported cost.
struct PlainAcc {
    calls: u64,
    without_prompt: u64,
    tokens: TokenCounts,
    tokens_counted: u64,
    tokens_absent: u64,
    split: CacheWriteSplit,
    split_counted: u64,
    split_absent: u64,
    cost: ReportedCost,
    cost_counted: u64,
    cost_absent: u64,
    findings: FindingCounts,
}

impl PlainAcc {
    fn new() -> Self {
        Self {
            calls: 0,
            without_prompt: 0,
            tokens: TokenCounts::new(0, 0, 0, 0),
            tokens_counted: 0,
            tokens_absent: 0,
            split: CacheWriteSplit::new(0, 0),
            split_counted: 0,
            split_absent: 0,
            cost: ReportedCost::new(Currency::Usd, Decimal::zero()),
            cost_counted: 0,
            cost_absent: 0,
            findings: FindingCounts::default(),
        }
    }

    fn finish(self) -> RunTotals {
        RunTotals {
            calls: self.calls,
            without_prompt: self.without_prompt,
            tokens: Figure {
                value: self.tokens,
                counted: self.tokens_counted,
                absent: self.tokens_absent,
                findings: self.findings.clone(),
            },
            cache_write_split: Figure {
                value: self.split,
                counted: self.split_counted,
                absent: self.split_absent,
                findings: self.findings.clone(),
            },
            reported_cost: Figure {
                value: self.cost,
                counted: self.cost_counted,
                absent: self.cost_absent,
                findings: self.findings,
            },
        }
    }
}

impl ScopeAccumulator for PlainAcc {
    fn add(&mut self, call: &Call) -> Result<(), TotalsError> {
        increment(&mut self.calls);
        if call.prompt().is_absent() {
            increment(&mut self.without_prompt);
        }
        match call.tokens() {
            Measured::Present(tokens) => {
                self.tokens = self.tokens.checked_add(tokens)?;
                increment(&mut self.tokens_counted);
            }
            Measured::Absent(_) => increment(&mut self.tokens_absent),
        }
        match call.cache_write_split() {
            Measured::Present(split) => {
                self.split = self.split.checked_add(split)?;
                increment(&mut self.split_counted);
            }
            Measured::Absent(_) => increment(&mut self.split_absent),
        }
        match call.reported_cost() {
            Measured::Present(cost) => {
                self.cost = self.cost.checked_add(cost).map_err(TotalsError::Cost)?;
                increment(&mut self.cost_counted);
            }
            Measured::Absent(_) => increment(&mut self.cost_absent),
        }
        self.findings.tally(call.findings());
        Ok(())
    }
}

/// The running sum of a scope that is priced: the counts, and the computed cost.
struct PricedAcc<'t> {
    plain: PlainAcc,
    table: &'t PriceTable,
    sum: Decimal,
    counted: u64,
    absent: u64,
    unpriced: UnpricedCounts,
}

impl<'t> PricedAcc<'t> {
    fn new(table: &'t PriceTable) -> Self {
        Self {
            plain: PlainAcc::new(),
            table,
            sum: Decimal::zero(),
            counted: 0,
            absent: 0,
            unpriced: UnpricedCounts::default(),
        }
    }

    fn finish(self) -> Priced {
        let findings = self.plain.findings.clone();
        Priced {
            totals: self.plain.finish(),
            cost: ComputedCostFigure {
                figure: Figure {
                    value: self.sum,
                    counted: self.counted,
                    absent: self.absent,
                    findings,
                },
                unpriced: self.unpriced,
            },
        }
    }
}

impl ScopeAccumulator for PricedAcc<'_> {
    fn add(&mut self, call: &Call) -> Result<(), TotalsError> {
        self.plain.add(call)?;
        match self.table.price(call).map_err(TotalsError::ComputedCost)? {
            TableCost::Priced(cost) => {
                self.sum = self
                    .sum
                    .checked_add(cost.amount())
                    .map_err(TotalsError::ComputedCost)?;
                increment(&mut self.counted);
            }
            TableCost::Unpriced(unpriced) => {
                increment(&mut self.absent);
                self.unpriced.tally(unpriced.reason());
            }
        }
        Ok(())
    }
}

/// The sums of a loop over calls: the whole, each run with the part it was put
/// in, and each part.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sums<A, P> {
    all: A,
    by_run: BTreeMap<Run, (P, A)>,
    by_part: BTreeMap<P, A>,
}

impl<A, P: Ord> Sums<A, P> {
    /// Finishes every sum.
    fn finish<T>(self, finish: impl Fn(A) -> T) -> Sums<T, P> {
        Sums {
            all: finish(self.all),
            by_run: self
                .by_run
                .into_iter()
                .map(|(run, (part, accumulator))| (run, (part, finish(accumulator))))
                .collect(),
            by_part: self
                .by_part
                .into_iter()
                .map(|(part, accumulator)| (part, finish(accumulator)))
                .collect(),
        }
    }
}

/// Puts every call in the whole, in its run and in the part of its run, in one
/// loop: the only place a call is put in a run or a part, whatever is added.
///
/// `part_of` is asked once for each run, when the run is first met, and what it
/// answers is the part of every call of that run. A call is added to the whole
/// first, so a sum that does not fit fails there, before any part is touched.
fn accumulate<A: ScopeAccumulator, P: Ord + Copy>(
    calls: &Calls,
    make: impl Fn() -> A,
    part_of: impl Fn(&Run) -> P,
) -> Result<Sums<A, P>, TotalsError> {
    let mut all = make();
    let mut by_run: BTreeMap<Run, (P, A)> = BTreeMap::new();
    let mut by_part: BTreeMap<P, A> = BTreeMap::new();
    for call in calls.iter() {
        all.add(call)?;
        let (part, in_run) = by_run
            .entry(call.in_run())
            .or_insert_with_key(|run| (part_of(run), make()));
        in_run.add(call)?;
        by_part.entry(*part).or_insert_with(&make).add(call)?;
    }
    Ok(Sums {
        all,
        by_run,
        by_part,
    })
}

/// Puts every call given in the whole and in the part given with it, in one
/// loop: the only place a call is put in a part of a [`CallSplit`]. The whole
/// and the parts are summed over the same calls, so they add up whatever the
/// parts are. No run is kept. A call is added to the whole first, so a sum that
/// does not fit fails there, before any part is touched.
fn accumulate_calls<'c, A: ScopeAccumulator, P: Ord + Copy>(
    placed: impl IntoIterator<Item = (&'c Call, P)>,
    make: impl Fn() -> A,
) -> Result<Sums<A, P>, TotalsError> {
    let mut all = make();
    let mut by_part: BTreeMap<P, A> = BTreeMap::new();
    for (call, part) in placed {
        all.add(call)?;
        by_part.entry(part).or_insert_with(&make).add(call)?;
    }
    Ok(Sums {
        all,
        by_run: BTreeMap::new(),
        by_part,
    })
}

impl Totals {
    /// Sums the calls, for the whole range and for each run (REQ-3).
    ///
    /// With [`Pricing::NoTable`] no cost is computed, in any scope. With a table
    /// every scope has a computed cost, and every call is priced by the table's
    /// [`PriceTable::price`].
    pub fn of(calls: &Calls, pricing: &Pricing<'_>) -> Result<Totals, TotalsError> {
        match *pricing {
            Pricing::NoTable => {
                let sums = accumulate(calls, PlainAcc::new, |_| ())?.finish(PlainAcc::finish);
                Ok(Totals(Inner::NotComputed {
                    all: Box::new(sums.all),
                    by_run: runs_only(sums.by_run),
                }))
            }
            Pricing::Table(table) => {
                let sums =
                    accumulate(calls, || PricedAcc::new(table), |_| ())?.finish(PricedAcc::finish);
                Ok(Totals(Inner::Computed {
                    table: table.reference().clone(),
                    all: Box::new(sums.all),
                    by_run: runs_only(sums.by_run),
                }))
            }
        }
    }

    /// Sums the calls as [`Totals::of`] does, and puts them in parts by run:
    /// `part_of` is asked once for each run that has a call, and each call is
    /// added to the whole, to its run and to the part of its run in one loop, so
    /// that the figures of the parts add up to the whole's whatever `part_of`
    /// answers.
    ///
    /// # Errors
    ///
    /// The errors of [`Totals::of`], for the same calls and the same pricing: the
    /// whole fails first, and no part fails alone.
    pub fn split<P: Ord + Copy>(
        calls: &Calls,
        pricing: &Pricing<'_>,
        part_of: impl Fn(&Run) -> P,
    ) -> Result<Split<P>, TotalsError> {
        Ok(Split(match *pricing {
            Pricing::NoTable => {
                let sums = accumulate(calls, PlainAcc::new, part_of)?.finish(PlainAcc::finish);
                SplitInner::NotComputed(Box::new(Parted {
                    sums,
                    empty: PlainAcc::new().finish(),
                }))
            }
            Pricing::Table(table) => {
                let sums =
                    accumulate(calls, || PricedAcc::new(table), part_of)?.finish(PricedAcc::finish);
                SplitInner::Computed {
                    table: table.reference().clone(),
                    parted: Box::new(Parted {
                        sums,
                        empty: PricedAcc::new(table).finish(),
                    }),
                }
            }
        }))
    }

    /// Sums the calls as [`Totals::of`] does, and puts each call in the part
    /// `part_of` says, in one loop, so that the parts add up to the whole
    /// whatever `part_of` answers. Unlike [`Totals::split`], a part is asked of
    /// each call, not of its run, so the calls of one run can be in several
    /// parts, and no figure of a run is kept.
    ///
    /// # Errors
    ///
    /// The errors of [`Totals::of`], for the same calls and the same pricing.
    pub fn split_calls<P: Ord + Copy>(
        calls: &Calls,
        pricing: &Pricing<'_>,
        part_of: impl Fn(&Call) -> P,
    ) -> Result<CallSplit<P>, TotalsError> {
        Self::split_placed(calls.iter().map(|call| (call, part_of(call))), pricing)
    }

    /// Sums the calls given as [`Totals::split_calls`] does, each in the part
    /// given with it: for a caller that decided each call's part before, so
    /// that the part is not looked up again. The whole is summed over the calls
    /// given, so the parts add up to it.
    ///
    /// # Errors
    ///
    /// The errors of [`Totals::of`], for the same calls and the same pricing.
    pub fn split_placed<'c, P: Ord + Copy>(
        placed: impl IntoIterator<Item = (&'c Call, P)>,
        pricing: &Pricing<'_>,
    ) -> Result<CallSplit<P>, TotalsError> {
        Ok(CallSplit(match *pricing {
            Pricing::NoTable => {
                let sums = accumulate_calls(placed, PlainAcc::new)?.finish(PlainAcc::finish);
                SplitInner::NotComputed(Box::new(Parted {
                    sums,
                    empty: PlainAcc::new().finish(),
                }))
            }
            Pricing::Table(table) => {
                let sums =
                    accumulate_calls(placed, || PricedAcc::new(table))?.finish(PricedAcc::finish);
                SplitInner::Computed {
                    table: table.reference().clone(),
                    parted: Box::new(Parted {
                        sums,
                        empty: PricedAcc::new(table).finish(),
                    }),
                }
            }
        }))
    }

    /// The figures, and the computed cost, over every call in range.
    pub fn all(&self) -> ScopeView<'_> {
        match &self.0 {
            Inner::NotComputed { all, .. } => ScopeView {
                totals: all,
                cost: ScopeCost::NotComputed,
            },
            Inner::Computed { table, all, .. } => all.view(table),
        }
    }

    /// Each run that has a call, with its figures and its computed cost, in the
    /// order of [`Run`]: by session id, as text, then by place. The runs add up
    /// to [`Totals::all`].
    pub fn runs(&self) -> Runs<'_> {
        Runs(match &self.0 {
            Inner::NotComputed { by_run, .. } => RunsInner::NotComputed(by_run.iter()),
            Inner::Computed { table, by_run, .. } => RunsInner::Computed {
                table,
                runs: by_run.iter(),
            },
        })
    }
}

/// The runs of a [`Totals`], each with its [`ScopeView`], in the order of
/// [`Run`].
#[derive(Debug, Clone)]
pub struct Runs<'a>(RunsInner<'a>);

#[derive(Debug, Clone)]
enum RunsInner<'a> {
    NotComputed(btree_map::Iter<'a, Run, RunTotals>),
    Computed {
        table: &'a TableRef,
        runs: btree_map::Iter<'a, Run, Priced>,
    },
}

impl<'a> Iterator for Runs<'a> {
    type Item = (&'a Run, ScopeView<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.0 {
            RunsInner::NotComputed(runs) => runs.next().map(|(run, totals)| {
                (
                    run,
                    ScopeView {
                        totals,
                        cost: ScopeCost::NotComputed,
                    },
                )
            }),
            RunsInner::Computed { table, runs } => {
                runs.next().map(|(run, priced)| (run, priced.view(table)))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.0 {
            RunsInner::NotComputed(runs) => runs.size_hint(),
            RunsInner::Computed { runs, .. } => runs.size_hint(),
        }
    }
}

impl ExactSizeIterator for Runs<'_> {}

/// The runs of the sums without their parts, as [`Totals`] keeps them.
fn runs_only<T>(by_run: BTreeMap<Run, ((), T)>) -> BTreeMap<Run, T> {
    by_run
        .into_iter()
        .map(|(run, ((), totals))| (run, totals))
        .collect()
}

/// The totals of a range of calls put in parts by run (see [`Totals::split`]):
/// the whole, each run with its part, and the sum of each part.
///
/// The whole is what [`Totals::of`] gives for the same calls and the same
/// pricing, and the parts add up to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split<P>(SplitInner<P>);

/// The sums of a split with a table, or with none, and the scope of no call
/// that a part with no call has.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SplitInner<P> {
    NotComputed(Box<Parted<RunTotals, P>>),
    Computed {
        table: TableRef,
        parted: Box<Parted<Priced, P>>,
    },
}

/// The sums of one kind of scope, with the scope a part that no call fell in
/// has.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Parted<T, P> {
    sums: Sums<T, P>,
    empty: T,
}

impl<P: Ord + Copy> Split<P> {
    /// The figures, and the computed cost, over every call in range: what
    /// [`Totals::all`] gives for the same calls and the same pricing.
    pub fn all(&self) -> ScopeView<'_> {
        match &self.0 {
            SplitInner::NotComputed(parted) => plain_view(&parted.sums.all),
            SplitInner::Computed { table, parted } => parted.sums.all.view(table),
        }
    }

    /// The calls of the runs `part_of` put in `part`. A part no call fell in is
    /// the scope of no call, with nothing counted, never missing.
    pub fn part(&self, part: P) -> ScopeView<'_> {
        match &self.0 {
            SplitInner::NotComputed(parted) => {
                plain_view(parted.sums.by_part.get(&part).unwrap_or(&parted.empty))
            }
            SplitInner::Computed { table, parted } => parted
                .sums
                .by_part
                .get(&part)
                .unwrap_or(&parted.empty)
                .view(table),
        }
    }

    /// Each run that has a call, with the part `part_of` put it in and its
    /// figures, in the order of [`Run`]. The runs add up to [`Split::all`], and
    /// the runs of one part to [`Split::part`].
    pub fn runs(&self) -> SplitRuns<'_, P> {
        SplitRuns(match &self.0 {
            SplitInner::NotComputed(parted) => {
                SplitRunsInner::NotComputed(parted.sums.by_run.iter())
            }
            SplitInner::Computed { table, parted } => SplitRunsInner::Computed {
                table,
                runs: parted.sums.by_run.iter(),
            },
        })
    }

    /// The part `part_of` put `run` in: the part [`Split::runs`] gives it. None
    /// when the run has no call in the range.
    pub fn run_part(&self, run: &Run) -> Option<P> {
        match &self.0 {
            SplitInner::NotComputed(parted) => parted.sums.by_run.get(run).map(|(part, _)| *part),
            SplitInner::Computed { parted, .. } => {
                parted.sums.by_run.get(run).map(|(part, _)| *part)
            }
        }
    }
}

/// The totals of a range of calls put in parts call by call (see
/// [`Totals::split_calls`]): the whole and the sum of each part.
///
/// The whole is what [`Totals::of`] gives for the same calls and the same
/// pricing, and the parts add up to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSplit<P>(SplitInner<P>);

impl<P: Ord + Copy> CallSplit<P> {
    /// The figures, and the computed cost, over every call in range.
    pub fn all(&self) -> ScopeView<'_> {
        match &self.0 {
            SplitInner::NotComputed(parted) => plain_view(&parted.sums.all),
            SplitInner::Computed { table, parted } => parted.sums.all.view(table),
        }
    }

    /// The calls `part_of` put in `part`. A part no call fell in is the scope of
    /// no call, with nothing counted, never missing.
    pub fn part(&self, part: P) -> ScopeView<'_> {
        match &self.0 {
            SplitInner::NotComputed(parted) => {
                plain_view(parted.sums.by_part.get(&part).unwrap_or(&parted.empty))
            }
            SplitInner::Computed { table, parted } => parted
                .sums
                .by_part
                .get(&part)
                .unwrap_or(&parted.empty)
                .view(table),
        }
    }
}

/// The scope of counts with no computed cost.
fn plain_view(totals: &RunTotals) -> ScopeView<'_> {
    ScopeView {
        totals,
        cost: ScopeCost::NotComputed,
    }
}

/// The runs of a [`Split`], each with its part and its [`ScopeView`], in the
/// order of [`Run`].
#[derive(Debug, Clone)]
pub struct SplitRuns<'a, P>(SplitRunsInner<'a, P>);

#[derive(Debug, Clone)]
enum SplitRunsInner<'a, P> {
    NotComputed(btree_map::Iter<'a, Run, (P, RunTotals)>),
    Computed {
        table: &'a TableRef,
        runs: btree_map::Iter<'a, Run, (P, Priced)>,
    },
}

impl<'a, P: Copy> Iterator for SplitRuns<'a, P> {
    type Item = (&'a Run, P, ScopeView<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.0 {
            SplitRunsInner::NotComputed(runs) => runs
                .next()
                .map(|(run, (part, totals))| (run, *part, plain_view(totals))),
            SplitRunsInner::Computed { table, runs } => runs
                .next()
                .map(|(run, (part, priced))| (run, *part, priced.view(table))),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.0 {
            SplitRunsInner::NotComputed(runs) => runs.size_hint(),
            SplitRunsInner::Computed { runs, .. } => runs.size_hint(),
        }
    }
}

impl<P: Copy> ExactSizeIterator for SplitRuns<'_, P> {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::FindingKind;
    use crate::domain::ids::{ModelId, SessionId};
    use crate::domain::measured::AbsentReason;
    use crate::domain::observation::Parent;
    use crate::domain::observation::RunRef;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::price::{
        ModelPrices, Period, PriceEntry, TableDate, TableDigest, TableVersion, UnpricedKind,
    };
    use crate::domain::time::Timestamp;

    const SMALL: &str = "example-model-small";

    fn run_in(session: &str, place: &RunRef) -> Run {
        Run::new(
            SessionId::try_from(session).expect("valid session id"),
            place.clone(),
        )
    }

    fn calls_of(specs: &[FactSpec]) -> Calls {
        calls_with(specs, &[])
    }

    /// The calls of the stored `specs`, numbered from 1, with the `set_apart`
    /// specs, numbered from 1000.
    fn calls_with(specs: &[FactSpec], set_apart: &[FactSpec]) -> Calls {
        let observations = specs.iter().zip(1u128..).map(|(spec, n)| {
            crate::domain::call::Received::new(spec.observation(n), |_| {
                crate::domain::kind::EventKind::NotStated
            })
        });
        let apart = set_apart
            .iter()
            .zip(1000u128..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_evidence(observations, apart).expect("no duplicate key")
    }

    fn dec(text: &str) -> Decimal {
        text.parse().expect("valid decimal")
    }

    /// The totals of `calls` with no price table.
    fn totals_of(calls: &Calls) -> Totals {
        Totals::of(calls, &Pricing::NoTable).expect("fits")
    }

    /// The figures of the run `place` of `session`.
    fn totals_of_run<'a>(totals: &'a Totals, session: &str, place: &RunRef) -> &'a RunTotals {
        let wanted = run_in(session, place);
        totals
            .runs()
            .find(|(run, _)| **run == wanted)
            .map(|(_, view)| view.totals())
            .expect("run present")
    }

    // ---- token sums -----------------------------------------------------

    #[test]
    fn a_total_over_no_calls_is_zero_with_nothing_counted() {
        let totals = totals_of(&calls_of(&[]));
        let all = totals.all().totals();
        assert_eq!(all.tokens().value(), &TokenCounts::new(0, 0, 0, 0));
        assert_eq!(all.tokens().counted(), 0);
        assert_eq!(all.tokens().absent(), 0);
        assert_eq!(totals.runs().count(), 0);
    }

    #[test]
    fn token_totals_add_kind_by_kind_and_never_fold_cache_into_input() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 2, 3, 4).split(2, 2),
            FactSpec::event("r2").tokens(10, 20, 30, 40).split(20, 20),
        ]);
        let totals = totals_of(&calls);
        let tokens = totals.all().totals().tokens();
        assert_eq!(tokens.value(), &TokenCounts::new(11, 22, 33, 44));
        assert_eq!(tokens.value().input(), 11);
        assert_eq!(tokens.counted(), 2);
    }

    #[test]
    fn a_token_sum_that_does_not_fit_is_an_error() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(u64::MAX, 0, 0, 0).no_split(),
            FactSpec::event("r2").tokens(1, 0, 0, 0).no_split(),
        ]);
        assert_eq!(
            Totals::of(&calls, &Pricing::NoTable),
            Err(TotalsError::Tokens(TokenError::Overflow))
        );
    }

    // ---- absent values and findings -------------------------------------

    #[test]
    fn an_absent_call_is_counted_as_absent_and_adds_nothing() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 1),
            // two transcripts that disagree, no event: tokens are absent
            FactSpec::transcript("m1", "r2").tokens(5, 5, 5, 5),
            FactSpec::transcript("m2", "r2").tokens(6, 5, 5, 5),
        ]);
        let totals = totals_of(&calls);
        let tokens = totals.all().totals().tokens();
        assert_eq!(tokens.value(), &TokenCounts::new(1, 1, 1, 2));
        assert_eq!(tokens.counted(), 1);
        assert_eq!(tokens.absent(), 1);
        let split = totals.all().totals().cache_write_split();
        assert_eq!(split.value(), &CacheWriteSplit::new(1, 1));
        assert_eq!(split.counted(), 1);
        assert_eq!(split.absent(), 1);
    }

    #[test]
    fn findings_are_counted_by_kind_over_added_and_not_added_calls_alike() {
        let calls = calls_with(
            &[
                // r1: differing received (set apart below)
                FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 1),
                // r2: tokens differ across paths
                FactSpec::event("r2").tokens(1, 1, 1, 2).split(1, 1),
                FactSpec::transcript("m1", "r2").tokens(9, 1, 1, 2),
                // r3: ambiguous (absent tokens), several transcripts
                FactSpec::transcript("m1", "r3").tokens(5, 5, 5, 5),
                FactSpec::transcript("m2", "r3").tokens(6, 5, 5, 5),
                // r4: split mismatch
                FactSpec::event("r4").tokens(1, 1, 1, 2).split(1, 2),
                // r5: clean
                FactSpec::event("r5").tokens(1, 1, 1, 2).split(1, 1),
            ],
            &[FactSpec::event("r1").tokens(9, 1, 1, 2).split(1, 1)],
        );
        let totals = totals_of(&calls);
        let findings = totals.all().totals().tokens().findings();
        assert_eq!(findings.get(FindingKind::DifferingReceived), 1);
        assert_eq!(findings.get(FindingKind::TokensDiffer), 1);
        assert_eq!(findings.get(FindingKind::SeveralTranscriptObservations), 1);
        assert_eq!(findings.get(FindingKind::SplitMismatch), 1);
        assert_eq!(findings.get(FindingKind::FieldsDiffer), 0);
        // the absent call (r3) is counted in the findings too
        assert_eq!(totals.all().totals().tokens().absent(), 1);
    }

    #[test]
    fn a_call_with_a_finding_still_adds_its_value_to_the_total() {
        let calls = calls_with(
            &[FactSpec::event("r1").tokens(4, 3, 2, 1).no_split()],
            &[FactSpec::event("r1").tokens(9, 3, 2, 1).no_split()],
        );
        let totals = totals_of(&calls);
        let tokens = totals.all().totals().tokens();
        assert_eq!(tokens.value(), &TokenCounts::new(4, 3, 2, 1));
        assert_eq!(tokens.counted(), 1);
        assert_eq!(tokens.findings().get(FindingKind::DifferingReceived), 1);
    }

    #[test]
    fn a_response_copied_into_another_session_is_one_call_and_adds_up_once() {
        // R14: a copy is one call, in the session of its event, so its figures
        // are counted once and the runs are those of the call alone.
        let stored = [
            FactSpec::event("r1").session("sa").tokens(4, 3, 2, 1),
            FactSpec::transcript("m1", "r1")
                .session("sa")
                .tokens(4, 3, 2, 1),
        ];
        let alone = totals_of(&calls_of(&stored));
        let copied = totals_of(&calls_with(
            &stored,
            &[FactSpec::transcript("m1", "r1")
                .session("sb")
                .prompt("pb")
                .tokens(4, 3, 2, 1)],
        ));
        let figures = copied.all().totals();
        assert_eq!(figures.calls(), 1);
        assert_eq!(figures.tokens().counted(), 1);
        assert_eq!(
            figures.tokens().value(),
            alone.all().totals().tokens().value()
        );
        assert_eq!(copied.runs().len(), alone.runs().len());
        assert_eq!(figures.tokens().findings().get(FindingKind::Copied), 1);
    }

    #[test]
    fn the_split_total_is_a_separate_figure_from_the_token_total() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 1, 1, 5).split(3, 2),
            FactSpec::event("r2").tokens(1, 1, 1, 7).split(4, 3),
        ]);
        let totals = totals_of(&calls);
        let all = totals.all().totals();
        assert_eq!(all.tokens().value().cache_write(), 12);
        let split = all.cache_write_split().value();
        assert_eq!((split.five_minutes(), split.one_hour()), (7, 5));
    }

    #[test]
    fn a_figure_carries_the_same_finding_counts_for_every_figure_of_the_scope() {
        let calls = calls_of(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)]);
        let totals = totals_of(&calls);
        let all = totals.all().totals();
        assert_eq!(all.tokens().findings(), all.cache_write_split().findings());
        assert_eq!(all.tokens().findings(), all.reported_cost().findings());
        assert_eq!(all.tokens().findings().get(FindingKind::SplitMismatch), 1);
    }

    // ---- per run --------------------------------------------------------

    #[test]
    fn totals_by_run_add_up_to_the_whole_with_grandchildren() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let grandchild = RunRef::Agent {
            id: agent("grand"),
            parent: Parent::Agent(agent("child")),
        };
        let calls = calls_of(&[
            FactSpec::event("r1")
                .tokens(1, 2, 3, 4)
                .split(1, 3)
                .cost("0.1"),
            FactSpec::event("r2")
                .tokens(10, 20, 30, 40)
                .split(10, 30)
                .cost("0.02")
                .run(child.clone()),
            FactSpec::event("r3")
                .tokens(100, 200, 300, 400)
                .split(100, 300)
                .run(child.clone()),
            FactSpec::event("r4")
                .tokens(1000, 2000, 3000, 4000)
                .split(1000, 3000)
                .cost("0.003")
                .run(grandchild.clone()),
            // Two transcripts that disagree and no event: tokens and split are
            // absent. This call ran in the child run.
            FactSpec::transcript("m1", "r5")
                .tokens(5, 5, 5, 5)
                .run(child.clone()),
            FactSpec::transcript("m2", "r5")
                .tokens(6, 5, 5, 5)
                .run(child.clone()),
        ]);
        let totals = totals_of(&calls);

        assert_eq!(totals.runs().len(), 3);
        let per_run = |place: &RunRef| totals_of_run(&totals, "s1", place);
        assert_eq!(
            per_run(&RunRef::Main).tokens().value(),
            &TokenCounts::new(1, 2, 3, 4)
        );
        assert_eq!(
            per_run(&child).tokens().value(),
            &TokenCounts::new(110, 220, 330, 440)
        );
        assert_eq!(per_run(&child).tokens().counted(), 2);
        assert_eq!(per_run(&child).tokens().absent(), 1);
        assert_eq!(
            per_run(&grandchild).tokens().value(),
            &TokenCounts::new(1000, 2000, 3000, 4000)
        );

        // The runs add up to the whole, in every figure.
        let mut tokens = TokenCounts::new(0, 0, 0, 0);
        let mut split = CacheWriteSplit::new(0, 0);
        let mut cost = Decimal::zero();
        let (mut counted, mut absent) = (0, 0);
        let (mut split_counted, mut split_absent) = (0, 0);
        let (mut cost_counted, mut cost_absent) = (0, 0);
        for (_, view) in totals.runs() {
            let run_totals = view.totals();
            tokens = tokens
                .checked_add(run_totals.tokens().value())
                .expect("fits");
            split = split
                .checked_add(run_totals.cache_write_split().value())
                .expect("fits");
            cost = cost
                .checked_add(run_totals.reported_cost().value().amount())
                .expect("fits");
            counted += run_totals.tokens().counted();
            absent += run_totals.tokens().absent();
            split_counted += run_totals.cache_write_split().counted();
            split_absent += run_totals.cache_write_split().absent();
            cost_counted += run_totals.reported_cost().counted();
            cost_absent += run_totals.reported_cost().absent();
        }
        let all = totals.all().totals();
        assert_eq!(&tokens, all.tokens().value());
        assert_eq!(tokens, TokenCounts::new(1111, 2222, 3333, 4444));
        assert_eq!(&split, all.cache_write_split().value());
        assert_eq!(split, CacheWriteSplit::new(1111, 3333));
        assert_eq!(&cost, all.reported_cost().value().amount());
        assert_eq!(cost, dec("0.123"));
        assert_eq!(
            (counted, absent),
            (all.tokens().counted(), all.tokens().absent())
        );
        assert_eq!((counted, absent), (4, 1));
        assert_eq!(
            (split_counted, split_absent),
            (
                all.cache_write_split().counted(),
                all.cache_write_split().absent()
            )
        );
        assert_eq!(
            (cost_counted, cost_absent),
            (all.reported_cost().counted(), all.reported_cost().absent())
        );
        assert_eq!((cost_counted, cost_absent), (3, 2));
    }

    #[test]
    fn the_main_runs_of_two_sessions_are_two_runs_that_add_up_to_the_whole() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1")
                .session("sa")
                .tokens(1, 2, 3, 4)
                .split(1, 3),
            FactSpec::event("r2")
                .session("sa")
                .tokens(10, 20, 30, 40)
                .split(10, 30),
            FactSpec::event("r3")
                .session("sa")
                .tokens(100, 200, 300, 400)
                .split(100, 300)
                .run(child.clone()),
            FactSpec::event("r4")
                .session("sb")
                .tokens(1000, 2000, 3000, 4000)
                .split(1000, 3000),
        ]);
        let totals = totals_of(&calls);

        let runs: Vec<&Run> = totals.runs().map(|(run, _)| run).collect();
        assert_eq!(
            runs,
            [
                &run_in("sa", &RunRef::Main),
                &run_in("sa", &child),
                &run_in("sb", &RunRef::Main),
            ]
        );
        let tokens_of = |session: &str, place: &RunRef| {
            *totals_of_run(&totals, session, place).tokens().value()
        };
        assert_eq!(
            tokens_of("sa", &RunRef::Main),
            TokenCounts::new(11, 22, 33, 44)
        );
        assert_eq!(
            tokens_of("sa", &child),
            TokenCounts::new(100, 200, 300, 400)
        );
        assert_eq!(
            tokens_of("sb", &RunRef::Main),
            TokenCounts::new(1000, 2000, 3000, 4000)
        );
        assert_eq!(totals_of_run(&totals, "sa", &RunRef::Main).calls(), 2);
        assert_eq!(totals_of_run(&totals, "sb", &RunRef::Main).calls(), 1);

        // Every call of a scope is counted or absent in its token figure.
        for run_totals in totals
            .runs()
            .map(|(_, view)| view.totals())
            .chain([totals.all().totals()])
        {
            assert_eq!(
                run_totals.tokens().counted() + run_totals.tokens().absent(),
                run_totals.calls()
            );
        }

        // The runs add up to the whole: tokens, calls and the figures' counts.
        let mut sum = TokenCounts::new(0, 0, 0, 0);
        let (mut counted, mut count) = (0, 0);
        for (_, view) in totals.runs() {
            let run_totals = view.totals();
            sum = sum.checked_add(run_totals.tokens().value()).expect("fits");
            counted += run_totals.tokens().counted();
            count += run_totals.calls();
        }
        let all = totals.all().totals();
        assert_eq!(&sum, all.tokens().value());
        assert_eq!(sum, TokenCounts::new(1111, 2222, 3333, 4444));
        assert_eq!(counted, all.tokens().counted());
        assert_eq!(count, all.calls());
        assert_eq!(count, 4);
    }

    #[test]
    fn the_calls_of_a_scope_and_those_without_a_prompt_id_are_counted_in_it() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1").session("sa"),
            FactSpec::event("r2").session("sa").no_prompt(),
            FactSpec::event("r3").session("sb").no_prompt(),
            FactSpec::event("r4")
                .session("sb")
                .no_prompt()
                .run(child.clone()),
            FactSpec::event("r5").session("sb").run(child.clone()),
            FactSpec::event("r6").session("sb").run(child.clone()),
        ]);
        let totals = totals_of(&calls);
        let all = totals.all().totals();
        assert_eq!(all.calls(), 6);
        assert_eq!(all.without_prompt(), 3);
        let of = |session: &str, place: &RunRef| {
            let run_totals = totals_of_run(&totals, session, place);
            (run_totals.calls(), run_totals.without_prompt())
        };
        assert_eq!(of("sa", &RunRef::Main), (2, 1));
        assert_eq!(of("sb", &RunRef::Main), (1, 1));
        assert_eq!(of("sb", &child), (3, 1));
        let (calls_sum, without_sum) = totals
            .runs()
            .map(|(_, view)| view.totals())
            .fold((0, 0), |(c, w), t| (c + t.calls(), w + t.without_prompt()));
        assert_eq!((calls_sum, without_sum), (6, 3));
    }

    #[test]
    fn a_total_over_no_calls_has_no_calls_and_none_without_a_prompt() {
        let totals = totals_of(&calls_of(&[]));
        assert_eq!(totals.all().totals().calls(), 0);
        assert_eq!(totals.all().totals().without_prompt(), 0);
    }

    #[test]
    fn a_subagent_call_is_in_the_total() {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 0, 0, 0).no_split(),
            FactSpec::event("r2")
                .tokens(2, 0, 0, 0)
                .no_split()
                .run(child),
        ]);
        let totals = totals_of(&calls);
        let tokens = totals.all().totals().tokens();
        assert_eq!(tokens.value().input(), 3);
        assert_eq!(tokens.counted(), 2);
    }

    // ---- cost -----------------------------------------------------------

    #[test]
    fn reported_costs_are_summed_exactly_across_different_digit_counts() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().cost("0.1"),
            FactSpec::event("r2").no_split().cost("0.02"),
        ]);
        let totals = totals_of(&calls);
        let cost = totals.all().totals().reported_cost();
        assert_eq!(cost.value().amount(), &dec("0.12"));
        assert_eq!(cost.value().currency(), Currency::Usd);
        assert_eq!(cost.counted(), 2);
        assert_eq!(cost.absent(), 0);
    }

    #[test]
    fn calls_without_a_reported_cost_are_counted_as_absent_in_the_cost_figure() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().cost("0.5"),
            // transcript only: no reported cost, whatever the transcript says
            FactSpec::transcript("m1", "r2").no_split().cost("9"),
            // event with no cost
            FactSpec::event("r3").no_split(),
        ]);
        let totals = totals_of(&calls);
        let cost = totals.all().totals().reported_cost();
        assert_eq!(cost.value().amount(), &dec("0.5"));
        assert_eq!(cost.counted(), 1);
        assert_eq!(cost.absent(), 2);
    }

    #[test]
    fn a_cost_sum_that_does_not_fit_is_an_error() {
        // 2 * 10^38 fits in a cost; the sum of two does not.
        let big = format!("2{}", "0".repeat(38));
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().cost(&big),
            FactSpec::event("r2").no_split().cost(&big),
        ]);
        assert_eq!(
            Totals::of(&calls, &Pricing::NoTable),
            Err(TotalsError::Cost(DecimalError::Overflow))
        );
    }

    #[test]
    fn a_range_with_no_reported_cost_has_a_zero_value_and_every_call_absent() {
        let calls = calls_of(&[FactSpec::event("r1").no_split()]);
        let totals = totals_of(&calls);
        let cost = totals.all().totals().reported_cost();
        assert_eq!(cost.value().amount(), &Decimal::zero());
        assert_eq!(cost.counted(), 0);
        assert_eq!(cost.absent(), 1);
    }

    // ---- what a call carries --------------------------------------------

    #[test]
    fn totals_add_the_value_a_call_carries_not_the_other_paths() {
        // The call carries the event's tokens (ADR-41); the total adds those.
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(10, 0, 0, 0).no_split(),
            FactSpec::transcript("m1", "r1")
                .tokens(999, 0, 0, 0)
                .no_split(),
        ]);
        let totals = totals_of(&calls);
        let tokens = totals.all().totals().tokens();
        assert_eq!(tokens.value().input(), 10);
        assert_eq!(tokens.findings().get(FindingKind::TokensDiffer), 1);
    }

    #[test]
    fn absent_values_are_counted_as_absent_whatever_the_reason() {
        // r1: split NotCarried; r2: split AmbiguousTranscript.
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(1, 0, 0, 0).no_split(),
            FactSpec::transcript("m1", "r2")
                .tokens(1, 0, 0, 0)
                .split(1, 1),
            FactSpec::transcript("m2", "r2")
                .tokens(1, 0, 0, 0)
                .split(2, 2),
        ]);
        let first = calls.iter().next().expect("first call");
        assert_eq!(
            first.cache_write_split(),
            &Measured::Absent(AbsentReason::NotCarried)
        );
        let totals = totals_of(&calls);
        assert_eq!(totals.all().totals().cache_write_split().absent(), 2);
        assert_eq!(totals.all().totals().cache_write_split().counted(), 0);
    }

    // ---- findings of the fields and the split ---------------------------

    #[test]
    fn calls_whose_paths_disagree_about_a_field_are_counted_as_fields_differ() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_split().model("a"),
            FactSpec::transcript("m1", "r1").no_split().model("b"),
            FactSpec::event("r2").no_split().session("x"),
            FactSpec::transcript("m1", "r2").no_split().session("y"),
            FactSpec::event("r3").no_split(),
            FactSpec::transcript("m1", "r3").no_split(),
        ]);
        let totals = totals_of(&calls);
        assert_eq!(
            totals
                .all()
                .totals()
                .tokens()
                .findings()
                .get(FindingKind::FieldsDiffer),
            2
        );
    }

    #[test]
    fn calls_whose_splits_differ_across_paths_are_counted_as_split_differs() {
        let calls = calls_of(&[
            FactSpec::event("r1").split(1, 1),
            FactSpec::transcript("m1", "r1").split(2, 0),
            FactSpec::event("r2").split(1, 1),
            FactSpec::transcript("m1", "r2").split(1, 1),
        ]);
        let totals = totals_of(&calls);
        let all = totals.all().totals();
        assert_eq!(
            all.cache_write_split()
                .findings()
                .get(FindingKind::SplitDiffers),
            1
        );
        assert_eq!(all.tokens().findings().get(FindingKind::TokensDiffer), 0);
        // The call keeps the event's split in the total.
        assert_eq!(all.cache_write_split().value(), &CacheWriteSplit::new(2, 2));
    }

    // ---- the computed cost ----------------------------------------------

    fn per_million(text: &str) -> Decimal {
        dec(text).scaled_down(6).expect("fits")
    }

    fn reference(version: &str) -> TableRef {
        TableRef::new(
            TableVersion::try_from(version).expect("valid version"),
            TableDate::new(20_000).expect("in range"),
            Currency::Usd,
            TableDigest::from_sha256(&[3; 32]),
        )
    }

    /// One model for all time, at 1.25, 5, 0.125, 1.5 and 2.5 per million
    /// tokens: input, output, cache read, cache write for five minutes and for
    /// an hour.
    fn table() -> PriceTable {
        PriceTable::new(
            reference("example-2026-12"),
            vec![PriceEntry::new(
                ModelId::try_from(SMALL).expect("valid model id"),
                Period::new(Timestamp::from_unix_nanos(0), None).expect("a period"),
                ModelPrices::new(
                    per_million("1.25"),
                    per_million("5"),
                    per_million("0.125"),
                    per_million("1.5"),
                    per_million("2.5"),
                )
                .expect("prices within the scale limit"),
            )],
        )
        .expect("a table")
    }

    fn small(spec: FactSpec) -> FactSpec {
        spec.model(SMALL)
    }

    /// Six calls in four runs, one of them (r5) seen twice. At the table's
    /// prices, r1 costs 0.00021, r2 0.00022 and r4 nothing; r3 is for a model
    /// the table lacks, r5 has no tokens and r6 no time.
    fn calls_with_grandchildren() -> Calls {
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let grandchild = RunRef::Agent {
            id: agent("grand"),
            parent: Parent::Agent(agent("child")),
        };
        let mut without_time = small(FactSpec::event("r6")).session("s2");
        without_time.occurred_at = Measured::Absent(AbsentReason::NotCarried);
        calls_of(&[
            small(FactSpec::event("r1"))
                .tokens(10, 20, 300, 40)
                .split(40, 0),
            small(FactSpec::event("r2"))
                .tokens(10, 20, 300, 40)
                .split(30, 10)
                .run(child.clone()),
            FactSpec::event("r3")
                .model("example-model-unknown")
                .run(child.clone()),
            small(FactSpec::event("r4"))
                .tokens(0, 0, 0, 0)
                .split(0, 0)
                .run(grandchild),
            small(FactSpec::transcript("m1", "r5"))
                .tokens(5, 5, 5, 5)
                .run(child.clone()),
            small(FactSpec::transcript("m2", "r5"))
                .tokens(6, 5, 5, 5)
                .run(child),
            without_time,
        ])
    }

    fn computed_of(view: ScopeView<'_>) -> (&TableRef, &ComputedCostFigure) {
        match view.cost() {
            ScopeCost::Computed { table, figure } => (table, figure),
            ScopeCost::NotComputed => panic!("a computed cost was expected"),
        }
    }

    fn unpriced_numbers(figure: &ComputedCostFigure) -> Vec<u64> {
        UnpricedKind::ALL
            .into_iter()
            .map(|kind| figure.unpriced().get(kind))
            .collect()
    }

    #[test]
    fn runs_are_the_same_with_a_table_and_without_one_and_only_the_cost_differs() {
        let calls = calls_with_grandchildren();
        let table = table();
        let without = Totals::of(&calls, &Pricing::NoTable).expect("fits");
        let with = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");

        let runs_without: Vec<&Run> = without.runs().map(|(run, _)| run).collect();
        let runs_with: Vec<&Run> = with.runs().map(|(run, _)| run).collect();
        let child = RunRef::Agent {
            id: agent("child"),
            parent: Parent::Main,
        };
        let grandchild = RunRef::Agent {
            id: agent("grand"),
            parent: Parent::Agent(agent("child")),
        };
        assert_eq!(runs_without, runs_with);
        assert_eq!(
            runs_with,
            [
                &run_in("s1", &RunRef::Main),
                &run_in("s1", &child),
                &run_in("s1", &grandchild),
                &run_in("s2", &RunRef::Main),
            ]
        );
        for ((_, a), (_, b)) in without.runs().zip(with.runs()) {
            assert_eq!(a.totals(), b.totals());
        }
        assert_eq!(without.all().totals(), with.all().totals());
        assert_eq!(with.all().totals().calls(), 6);
    }

    #[test]
    fn every_scope_has_the_computed_cost_of_the_table_or_none_of_them_does() {
        let calls = calls_with_grandchildren();
        let table = table();
        let without = Totals::of(&calls, &Pricing::NoTable).expect("fits");
        assert_eq!(without.all().cost(), ScopeCost::NotComputed);
        assert_eq!(without.runs().len(), 4);
        for (_, view) in without.runs() {
            assert_eq!(view.cost(), ScopeCost::NotComputed);
        }

        let with = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let (all_table, _) = computed_of(with.all());
        assert_eq!(all_table, table.reference());
        assert_eq!(with.runs().len(), 4);
        for (_, view) in with.runs() {
            let (run_table, _) = computed_of(view);
            assert_eq!(run_table, table.reference());
        }
    }

    #[test]
    fn the_runs_are_a_named_type_whose_calls_add_up_to_the_whole() {
        let calls = calls_with_grandchildren();
        let table = table();
        for pricing in [Pricing::NoTable, Pricing::Table(&table)] {
            let totals = Totals::of(&calls, &pricing).expect("fits");
            let runs: Runs<'_> = totals.runs();
            assert_eq!(runs.len(), 4, "one run for each that has a call");
            let per_run: Vec<u64> = runs.map(|(_, view)| view.totals().calls()).collect();
            assert_eq!(per_run, [1, 3, 1, 1]);
            assert_eq!(per_run.iter().sum::<u64>(), totals.all().totals().calls());
        }
    }

    #[test]
    fn the_computed_cost_counts_priced_calls_and_leaves_the_others_out_with_their_reason() {
        let calls = calls_with_grandchildren();
        let table = table();
        let totals = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let (_, cost) = computed_of(totals.all());
        let figure = cost.figure();
        assert_eq!(figure.value(), &dec("0.00043"));
        assert_eq!((figure.counted(), figure.absent()), (3, 3));
        // tokens absent, time absent, model not in the table, in the order of
        // `UnpricedKind::ALL`.
        assert_eq!(unpriced_numbers(cost), [1, 1, 1, 0, 0, 0]);

        let want = [
            ("s1", RunRef::Main, "0.00021", (1, 0), [0, 0, 0, 0, 0, 0]),
            (
                "s1",
                RunRef::Agent {
                    id: agent("child"),
                    parent: Parent::Main,
                },
                "0.00022",
                (1, 2),
                [1, 0, 1, 0, 0, 0],
            ),
            (
                "s1",
                RunRef::Agent {
                    id: agent("grand"),
                    parent: Parent::Agent(agent("child")),
                },
                "0",
                (1, 0),
                [0, 0, 0, 0, 0, 0],
            ),
            ("s2", RunRef::Main, "0", (0, 1), [0, 1, 0, 0, 0, 0]),
        ];
        let runs: Vec<_> = totals.runs().collect();
        assert_eq!(runs.len(), want.len());
        for ((run, view), (session, place, value, (counted, absent), by_reason)) in
            runs.into_iter().zip(want)
        {
            assert_eq!(run, &run_in(session, &place));
            let (_, cost) = computed_of(view);
            assert_eq!(cost.figure().value(), &dec(value), "{run:?}");
            assert_eq!(
                (cost.figure().counted(), cost.figure().absent()),
                (counted, absent),
                "{run:?}"
            );
            assert_eq!(unpriced_numbers(cost), by_reason, "{run:?}");
        }
    }

    #[test]
    fn a_priced_call_of_zero_is_counted_and_an_unpriced_call_is_never_added_as_zero() {
        let calls = calls_with_grandchildren();
        let table = table();
        let totals = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let runs: Vec<_> = totals.runs().collect();
        // The grandchild's call costs 0 and counts; the second session's call
        // could not be priced and does not.
        let (_, grandchild) = computed_of(runs[2].1);
        assert_eq!(grandchild.figure().value(), &Decimal::zero());
        assert_eq!(grandchild.figure().counted(), 1);
        let (_, unpriced) = computed_of(runs[3].1);
        assert_eq!(unpriced.figure().value(), &Decimal::zero());
        assert_eq!(unpriced.figure().counted(), 0);
        assert_eq!(unpriced.figure().absent(), 1);
    }

    #[test]
    fn in_every_scope_the_calls_are_counted_or_absent_and_absent_is_the_sum_of_the_reasons() {
        let calls = calls_with_grandchildren();
        let table = table();
        let totals = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let views = std::iter::once(totals.all()).chain(totals.runs().map(|(_, view)| view));
        for view in views {
            let (_, cost) = computed_of(view);
            let figure = cost.figure();
            assert_eq!(figure.counted() + figure.absent(), view.totals().calls());
            assert_eq!(figure.absent(), unpriced_numbers(cost).iter().sum::<u64>());
        }
    }

    #[test]
    fn the_computed_cost_of_the_runs_adds_up_to_that_of_the_whole() {
        let calls = calls_with_grandchildren();
        let table = table();
        let totals = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let mut value = Decimal::zero();
        let (mut counted, mut absent) = (0, 0);
        let mut by_reason = vec![0u64; UnpricedKind::ALL.len()];
        for (_, view) in totals.runs() {
            let (_, cost) = computed_of(view);
            value = value.checked_add(cost.figure().value()).expect("fits");
            counted += cost.figure().counted();
            absent += cost.figure().absent();
            for (sum, number) in by_reason.iter_mut().zip(unpriced_numbers(cost)) {
                *sum += number;
            }
        }
        let (_, whole) = computed_of(totals.all());
        assert_eq!(&value, whole.figure().value());
        assert_eq!(value, dec("0.00043"));
        assert_eq!(counted, whole.figure().counted());
        assert_eq!(absent, whole.figure().absent());
        assert_eq!(by_reason, unpriced_numbers(whole));
    }

    #[test]
    fn the_computed_cost_carries_the_findings_of_its_calls_like_the_other_figures() {
        let calls = calls_of(&[
            small(FactSpec::event("r1"))
                .tokens(10, 20, 300, 40)
                .split(40, 0),
            // The same call seen by a transcript that reports other tokens: the
            // call is priced at the event's tokens and carries the finding.
            small(FactSpec::transcript("m1", "r1"))
                .tokens(999, 20, 300, 40)
                .split(40, 0),
        ]);
        let table = table();
        let totals = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let (_, cost) = computed_of(totals.all());
        assert_eq!(cost.figure().value(), &dec("0.00021"));
        assert_eq!(cost.figure().counted(), 1);
        assert_eq!(cost.figure().findings().get(FindingKind::TokensDiffer), 1);
        assert_eq!(
            cost.figure().findings(),
            totals.all().totals().tokens().findings()
        );
    }

    #[test]
    fn a_total_over_no_calls_with_a_table_is_zero_with_nothing_counted() {
        let table = table();
        let totals = Totals::of(&calls_of(&[]), &Pricing::Table(&table)).expect("fits");
        let (named, cost) = computed_of(totals.all());
        assert_eq!(named, table.reference());
        assert_eq!(cost.figure().value(), &Decimal::zero());
        assert_eq!((cost.figure().counted(), cost.figure().absent()), (0, 0));
        assert_eq!(totals.runs().count(), 0);
    }

    /// A table whose one entry prices an input token at `input` per million
    /// tokens and every other kind at 1.
    fn table_with_input_price(input: &str) -> PriceTable {
        PriceTable::new(
            reference("example-v"),
            vec![PriceEntry::new(
                ModelId::try_from(SMALL).expect("valid model id"),
                Period::new(Timestamp::from_unix_nanos(0), None).expect("a period"),
                ModelPrices::new(
                    per_million(input),
                    per_million("1"),
                    per_million("1"),
                    per_million("1"),
                    per_million("1"),
                )
                .expect("prices within the scale limit"),
            )],
        )
        .expect("a table")
    }

    #[test]
    fn a_product_that_does_not_fit_in_one_call_is_a_computed_cost_error() {
        // About 10^20 per million tokens, for 2^64 - 1 tokens: the mantissa of
        // the product is about 10^39, more than the type holds.
        let huge = table_with_input_price("99999999999999999999");
        let calls = calls_of(&[small(FactSpec::event("r1"))
            .tokens(u64::MAX, 0, 0, 0)
            .split(0, 0)]);
        assert_eq!(
            Totals::of(&calls, &Pricing::Table(&huge)),
            Err(TotalsError::ComputedCost(DecimalError::Overflow))
        );
        assert!(Totals::of(&calls, &Pricing::NoTable).is_ok());
    }

    #[test]
    fn a_computed_cost_sum_that_does_not_fit_is_an_error_of_its_own() {
        // The price per token has a mantissa of 1.99... x 10^38, which fits, so
        // each call's cost fits; two of them added are about 4 x 10^38, which
        // does not.
        let big = format!("1{}", "9".repeat(38));
        let huge = table_with_input_price(&big);
        let calls = calls_of(&[
            small(FactSpec::event("r1")).tokens(1, 0, 0, 0).split(0, 0),
            small(FactSpec::event("r2")).tokens(1, 0, 0, 0).split(0, 0),
        ]);
        assert_eq!(
            Totals::of(&calls, &Pricing::Table(&huge)),
            Err(TotalsError::ComputedCost(DecimalError::Overflow))
        );
        // The same calls with no table sum fine: the failure is the computed
        // cost's alone.
        assert!(Totals::of(&calls, &Pricing::NoTable).is_ok());
    }

    #[test]
    fn a_computed_cost_is_not_added_into_the_reported_cost() {
        let calls = calls_of(&[small(FactSpec::event("r1"))
            .tokens(10, 20, 300, 40)
            .split(40, 0)
            .cost("0.5")]);
        let table = table();
        let totals = Totals::of(&calls, &Pricing::Table(&table)).expect("fits");
        let all = totals.all();
        assert_eq!(all.totals().reported_cost().value().amount(), &dec("0.5"));
        let (_, cost) = computed_of(all);
        assert_eq!(cost.figure().value(), &dec("0.00021"));
    }

    // ---- split ---------------------------------------------------------

    /// The main run of session `s1` is one part, every other run the other.
    fn in_first_main(run: &Run) -> bool {
        run.session().as_str() == "s1" && run.place() == &RunRef::Main
    }

    fn counted_and_absent<T>(figure: &Figure<T>) -> (u64, u64) {
        (figure.counted(), figure.absent())
    }

    fn plus(left: (u64, u64), right: (u64, u64)) -> (u64, u64) {
        (left.0 + right.0, left.1 + right.1)
    }

    #[test]
    fn the_whole_and_the_runs_of_a_split_are_those_of_totals_of() {
        let calls = calls_with_grandchildren();
        let table = table();
        for pricing in [Pricing::NoTable, Pricing::Table(&table)] {
            let totals = Totals::of(&calls, &pricing).expect("fits");
            let split = Totals::split(&calls, &pricing, in_first_main).expect("fits");
            assert_eq!(split.all(), totals.all());
            let split_runs: Vec<(&Run, ScopeView<'_>)> =
                split.runs().map(|(run, _, view)| (run, view)).collect();
            let runs: Vec<(&Run, ScopeView<'_>)> = totals.runs().collect();
            assert_eq!(split_runs, runs);
            assert_eq!(split.runs().len(), 4);
        }
    }

    #[test]
    fn the_parts_of_a_split_add_up_to_the_whole_in_everything_the_whole_holds() {
        let calls = calls_with_grandchildren();
        let table = table();
        for pricing in [Pricing::NoTable, Pricing::Table(&table)] {
            let split = Totals::split(&calls, &pricing, in_first_main).expect("fits");
            let parts = [split.part(true), split.part(false)];
            let whole = split.all().totals();
            let sum = |number: fn(&RunTotals) -> u64| -> u64 {
                parts.iter().map(|part| number(part.totals())).sum()
            };
            assert_eq!(sum(RunTotals::calls), whole.calls());
            assert_eq!(whole.calls(), 6);
            assert_eq!(sum(RunTotals::without_prompt), whole.without_prompt());

            let counts = |pick: fn(&RunTotals) -> (u64, u64)| {
                parts
                    .iter()
                    .map(|part| pick(part.totals()))
                    .fold((0, 0), plus)
            };
            assert_eq!(
                counts(|totals| counted_and_absent(totals.tokens())),
                counted_and_absent(whole.tokens())
            );
            assert_eq!(
                counts(|totals| counted_and_absent(totals.cache_write_split())),
                counted_and_absent(whole.cache_write_split())
            );
            assert_eq!(
                counts(|totals| counted_and_absent(totals.reported_cost())),
                counted_and_absent(whole.reported_cost())
            );

            let tokens = parts
                .iter()
                .try_fold(TokenCounts::new(0, 0, 0, 0), |sum, part| {
                    sum.checked_add(part.totals().tokens().value())
                })
                .expect("fits");
            assert_eq!(&tokens, whole.tokens().value());
            let writes = parts
                .iter()
                .try_fold(CacheWriteSplit::new(0, 0), |sum, part| {
                    sum.checked_add(part.totals().cache_write_split().value())
                })
                .expect("fits");
            assert_eq!(&writes, whole.cache_write_split().value());
            for kind in FindingKind::ALL {
                let found: u64 = parts
                    .iter()
                    .map(|part| part.totals().tokens().findings().get(kind))
                    .sum();
                assert_eq!(found, whole.tokens().findings().get(kind), "{kind:?}");
            }

            match pricing {
                Pricing::NoTable => {
                    for part in parts {
                        assert_eq!(part.cost(), ScopeCost::NotComputed);
                    }
                }
                Pricing::Table(_) => {
                    let figures: Vec<&ComputedCostFigure> =
                        parts.iter().map(|part| computed_of(*part).1).collect();
                    let (_, all) = computed_of(split.all());
                    let value = figures
                        .iter()
                        .try_fold(Decimal::zero(), |sum, figure| {
                            sum.checked_add(figure.figure().value())
                        })
                        .expect("fits");
                    assert_eq!(&value, all.figure().value());
                    let priced = figures
                        .iter()
                        .map(|figure| counted_and_absent(figure.figure()))
                        .fold((0, 0), plus);
                    assert_eq!(priced, counted_and_absent(all.figure()));
                    assert!(priced.0 > 0 && priced.1 > 0, "some are priced, some not");
                    for kind in UnpricedKind::ALL {
                        let left_out: u64 = figures
                            .iter()
                            .map(|figure| figure.unpriced().get(kind))
                            .sum();
                        assert_eq!(left_out, all.unpriced().get(kind), "{kind:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn each_run_is_in_the_part_part_of_put_it_in_and_the_runs_of_a_part_are_that_part() {
        let calls = calls_with_grandchildren();
        let split = Totals::split(&calls, &Pricing::NoTable, in_first_main).expect("fits");
        let parts: Vec<(&Run, bool)> = split.runs().map(|(run, part, _)| (run, part)).collect();
        assert_eq!(parts.len(), 4);
        for (run, part) in &parts {
            assert_eq!(*part, in_first_main(run));
        }
        for wanted in [true, false] {
            let calls_of_part: u64 = split
                .runs()
                .filter(|(_, part, _)| *part == wanted)
                .map(|(_, _, view)| view.totals().calls())
                .sum();
            assert_eq!(split.part(wanted).totals().calls(), calls_of_part);
        }
    }

    #[test]
    fn a_part_is_decided_once_for_each_run_however_many_calls_it_has() {
        let calls = calls_with_grandchildren();
        let asked = std::cell::Cell::new(0_u32);
        let split = Totals::split(&calls, &Pricing::NoTable, |run| {
            asked.set(asked.get() + 1);
            in_first_main(run)
        })
        .expect("fits");
        assert_eq!(asked.get(), 4, "four runs, six calls");
        assert_eq!(split.all().totals().calls(), 6);
    }

    #[test]
    fn a_part_that_no_call_fell_in_is_the_scope_of_no_call() {
        let calls = calls_with_grandchildren();
        let table = table();
        for pricing in [Pricing::NoTable, Pricing::Table(&table)] {
            let split = Totals::split(&calls, &pricing, |_| false).expect("fits");
            let none = split.part(true);
            let empty = Totals::of(&calls_of(&[]), &pricing).expect("fits");
            assert_eq!(none, empty.all());
            assert_eq!(none.totals().calls(), 0);
            assert_eq!(counted_and_absent(none.totals().tokens()), (0, 0));
            assert_eq!(split.part(false), split.all());
        }
    }

    #[test]
    fn a_split_of_no_call_has_no_run_and_empty_parts() {
        let table = table();
        for pricing in [Pricing::NoTable, Pricing::Table(&table)] {
            let split = Totals::split(&calls_of(&[]), &pricing, in_first_main).expect("fits");
            assert_eq!(split.runs().count(), 0);
            assert_eq!(split.part(true).totals().calls(), 0);
            assert_eq!(split.all(), split.part(false));
        }
    }

    #[test]
    fn a_split_fails_as_the_totals_of_the_same_calls_do() {
        let calls = calls_of(&[
            FactSpec::event("r1").tokens(u64::MAX, 0, 0, 0).no_split(),
            FactSpec::event("r2").tokens(1, 0, 0, 0).no_split(),
        ]);
        assert_eq!(
            Totals::split(&calls, &Pricing::NoTable, |_| ()),
            Err(TotalsError::Tokens(TokenError::Overflow))
        );
    }
}
