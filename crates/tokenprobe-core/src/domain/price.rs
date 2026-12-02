//! Pricing: the cost of a call, worked out from a price table.
//!
//! A price table is a definition the user writes: per model and per period of
//! effect, a price for each kind of token (TERM-19, ADR-45). The domain holds
//! its shape and its checks and computes with it; it holds no prices of its own.
//! What a table computes for a call is a computed cost (TERM-20): an estimate,
//! kept apart from the cost the provider reported and never added to it
//! (REQ-6, ADR-7). A call that cannot be priced is unpriced, with a reason,
//! and is never priced as 0 (REQ-31).
//!
//! ```text
//! TableRef { version, date, currency, digest }       which table a figure came from
//! PriceTable = TableRef + [ PriceEntry { model, Period [from, until), ModelPrices } ]
//!
//! Pricing --price(call)--> CallCost
//!   NoTable            ->  NotComputed                    no table was given
//!   Table(&PriceTable) ->  Table(PriceTable::price(call))
//!
//! PriceTable::price(call) --> TableCost
//!   first that applies, in this order:
//!     tokens absent                          Unpriced(TokensAbsent)
//!     time absent                            Unpriced(TimeAbsent)
//!     no entry for the call's model          Unpriced(ModelNotInTable)
//!     no period of the entry holds the time  Unpriced(NotInEffect)
//!     writes to cache need the split, absent Unpriced(SplitAbsent)
//!     writes to cache need the split, and
//!       the call carries a SplitMismatch     Unpriced(SplitMismatch)
//!   else                                     Priced(ComputedCost)
//!
//! amount = input x price + output x price + cache read x price
//!        + cache write x price            (by lifetime when the split is needed)
//! ```
//!
//! Invariants:
//!
//! - The entries of one model have periods of effect that do not overlap, and a
//!   period starts before it ends ([`PriceTable::new`], [`Period::new`], ADR-46).
//! - A price is an unsigned decimal per token, and 0 is a price (free), not a
//!   missing one ([`ModelPrices`]).
//! - A computed cost is exact: nothing is rounded (ADR-49). It is a different
//!   type from [`ReportedCost`](super::cost::ReportedCost), and no function adds
//!   one to the other.
//! - Every result of pricing, a computed cost and an unpriced call alike, holds
//!   the [`TableRef`] of the table it came from (REQ-27, ADR-47).
//! - A call is priced from the values it carries: its tokens (ADR-41), and its
//!   model and time as the call carries them (ADR-48); which path gives the
//!   model and the time is open (ADR-51). Pricing does not choose again, and it
//!   does not check again whether the split adds up to the cache writes: it
//!   reads the call's `SplitMismatch` finding, so the two cannot disagree.
//! - Cache writes are priced by lifetime only when that matters: when the call
//!   has cache writes and the entry prices the two lifetimes differently. When
//!   the two prices are equal there is nothing to choose, and the call is
//!   priced without the split (ADR-48).
//! - A model matches an entry when the two names are equal.
//!
//! # Errors
//!
//! - [`TableDateError::OutOfRange`]: a day count is outside the days a table's
//!   date can name. Check the date the count was made from.
//! - [`PeriodError::Empty`]: a period does not start before it ends. Swap the
//!   two times or drop the entry.
//! - [`PriceTableError`]: a table has no entry (`Empty`), or two entries of one
//!   model hold the same moment (`Overlap`, with the model and the positions of
//!   the two entries). End the earlier period where the later one starts.
//! - [`DecimalError`], from [`ModelPrices::new`]: a price has more digits after
//!   the point than a price may have (`TooManyDigits`). Write the price with
//!   fewer digits.
//! - [`DecimalError`], from [`PriceTable::price`]: a product or a sum does not
//!   fit the decimal type. Prices and token counts of that size are not real;
//!   check the price.

use super::call::{Call, FindingKind};
use super::cost::{Currency, Decimal, DecimalError};
use super::ids::{ModelId, id_newtype};
use super::measured::{AbsentReason, Measured};
use super::time::Timestamp;

id_newtype!(
    /// The name a user gives a writing of a price table, to tell a corrected
    /// writing from the one before it (ADR-46).
    TableVersion
);

/// A day count that is not a date a table can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TableDateError {
    /// The count is before `TableDate::MIN_DAYS` or after `TableDate::MAX_DAYS`.
    #[error("a table date is a day from 0000-01-01 to 9999-12-31")]
    OutOfRange,
}

/// The day a price table was written, as a count of days since the Unix epoch
/// (1970-01-01, which is day 0).
///
/// The domain carries the day: it does not order it, compute with it, parse it
/// or write it, and it knows no calendar. The range is closed so that every day
/// in it is writable as four digits of year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TableDate {
    days_since_epoch: i32,
}

impl TableDate {
    /// The first day a table can be dated: 0000-01-01.
    pub const MIN_DAYS: i32 = -719_528;

    /// The last day a table can be dated: 9999-12-31.
    pub const MAX_DAYS: i32 = 2_932_896;

    /// The day `days` after the Unix epoch (before it, when negative).
    pub fn new(days: i32) -> Result<TableDate, TableDateError> {
        if (Self::MIN_DAYS..=Self::MAX_DAYS).contains(&days) {
            Ok(Self {
                days_since_epoch: days,
            })
        } else {
            Err(TableDateError::OutOfRange)
        }
    }

    /// The count of days since the Unix epoch.
    pub fn days_since_epoch(&self) -> i32 {
        self.days_since_epoch
    }
}

/// The SHA-256 of the bytes of the file a price table was read from.
///
/// It tells two files with one version name apart (ADR-47). The domain does not
/// compute it: it is passed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TableDigest([u8; 32]);

impl TableDigest {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The 32 bytes of the digest.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The digest as 64 lowercase hexadecimal characters, the form every output
    /// writes it in.
    pub fn to_hex(&self) -> String {
        super::hex::lower_hex(&self.0)
    }
}

/// The table a result of pricing came from: its version, its date, its currency
/// and the digest of its file (ADR-47).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TableRef {
    version: TableVersion,
    date: TableDate,
    currency: Currency,
    digest: TableDigest,
}

impl TableRef {
    /// Names a table.
    pub fn new(
        version: TableVersion,
        date: TableDate,
        currency: Currency,
        digest: TableDigest,
    ) -> Self {
        Self {
            version,
            date,
            currency,
            digest,
        }
    }

    /// The version the user gave the table.
    pub fn version(&self) -> &TableVersion {
        &self.version
    }

    /// The day the table was written.
    pub fn date(&self) -> TableDate {
        self.date
    }

    /// The currency of every price in the table, and of every cost computed from
    /// it.
    pub fn currency(&self) -> Currency {
        self.currency
    }

    /// The digest of the file the table was read from.
    pub fn digest(&self) -> &TableDigest {
        &self.digest
    }
}

/// A period that ends before it starts, or when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PeriodError {
    /// `from` is not before `until`.
    #[error("a period must start before it ends")]
    Empty,
}

/// The time a price is in effect: `[from, until)`, with no end when `until` is
/// absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Period {
    from: Timestamp,
    until: Option<Timestamp>,
}

impl Period {
    /// The period from `from`, included, to `until`, excluded; with no end when
    /// `until` is `None`. `from` must be before `until`.
    pub fn new(from: Timestamp, until: Option<Timestamp>) -> Result<Period, PeriodError> {
        match until {
            Some(end) if from >= end => Err(PeriodError::Empty),
            _ => Ok(Self { from, until }),
        }
    }

    /// The first moment of the period.
    pub fn from(&self) -> Timestamp {
        self.from
    }

    /// The first moment after the period, or `None` when it has no end.
    pub fn until(&self) -> Option<Timestamp> {
        self.until
    }

    /// Whether `at` is in the period: `from` is, `until` is not.
    pub fn contains(&self, at: Timestamp) -> bool {
        self.from <= at && self.until.is_none_or(|end| at < end)
    }

    /// Whether the two periods hold a moment in common. A period that ends where
    /// the other starts does not overlap it.
    fn overlaps(&self, other: &Period) -> bool {
        let before = self.until.is_some_and(|end| end <= other.from);
        let after = other.until.is_some_and(|end| end <= self.from);
        !(before || after)
    }
}

/// The price of each kind of token of one model for one period, per token.
///
/// The prices are unsigned decimals. A price of 0 is a price: tokens of that
/// kind are free, which is different from no price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPrices {
    input: Decimal,
    output: Decimal,
    cache_read: Decimal,
    cache_write_five_minutes: Decimal,
    cache_write_one_hour: Decimal,
}

impl ModelPrices {
    /// The five prices, per token: input (which does not count cache reads and
    /// writes), output, cache reads, and cache writes of each of the two
    /// lifetimes.
    ///
    /// A price with more digits after the point than
    /// [`PRICE_SCALE_LIMIT`](super::cost::PRICE_SCALE_LIMIT) is refused with
    /// `TooManyDigits`, never rounded (ADR-49).
    pub fn new(
        input: Decimal,
        output: Decimal,
        cache_read: Decimal,
        cache_write_five_minutes: Decimal,
        cache_write_one_hour: Decimal,
    ) -> Result<Self, DecimalError> {
        Ok(Self {
            input: input.within_price_scale()?,
            output: output.within_price_scale()?,
            cache_read: cache_read.within_price_scale()?,
            cache_write_five_minutes: cache_write_five_minutes.within_price_scale()?,
            cache_write_one_hour: cache_write_one_hour.within_price_scale()?,
        })
    }

    /// The price of one input token.
    pub fn input(&self) -> &Decimal {
        &self.input
    }

    /// The price of one output token.
    pub fn output(&self) -> &Decimal {
        &self.output
    }

    /// The price of one cache-read token.
    pub fn cache_read(&self) -> &Decimal {
        &self.cache_read
    }

    /// The price of one cache-write token whose entry lives five minutes.
    pub fn cache_write_five_minutes(&self) -> &Decimal {
        &self.cache_write_five_minutes
    }

    /// The price of one cache-write token whose entry lives one hour.
    pub fn cache_write_one_hour(&self) -> &Decimal {
        &self.cache_write_one_hour
    }

    /// Whether the two lifetimes of a cache write are priced differently.
    fn prices_lifetimes_differently(&self) -> bool {
        self.cache_write_five_minutes != self.cache_write_one_hour
    }
}

/// One row of a price table: a model, the period its prices are in effect, and
/// the prices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceEntry {
    model: ModelId,
    period: Period,
    prices: ModelPrices,
}

impl PriceEntry {
    /// The prices of `model` for `period`.
    pub fn new(model: ModelId, period: Period, prices: ModelPrices) -> Self {
        Self {
            model,
            period,
            prices,
        }
    }

    /// The model the prices are for.
    pub fn model(&self) -> &ModelId {
        &self.model
    }

    /// When the prices are in effect.
    pub fn period(&self) -> &Period {
        &self.period
    }

    /// The prices.
    pub fn prices(&self) -> &ModelPrices {
        &self.prices
    }
}

/// Why a list of entries is not a price table.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PriceTableError {
    /// There is no entry.
    #[error("a price table needs at least one entry")]
    Empty,
    /// Two entries of one model are in effect at the same moment.
    #[error(
        "entries {first} and {second} price model {} over periods that overlap",
        .model.as_str()
    )]
    Overlap {
        /// The model both entries are for.
        model: ModelId,
        /// The position of the earlier of the two entries, counted from 0.
        first: usize,
        /// The position of the later of the two entries, counted from 0.
        second: usize,
    },
}

/// A price table: the reference that names it, and its entries. It prices a
/// call with [`PriceTable::price`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceTable {
    reference: TableRef,
    entries: Vec<PriceEntry>,
}

impl PriceTable {
    /// A table of `entries` that `reference` names.
    ///
    /// It has at least one entry, and the entries of one model have periods that
    /// do not overlap (ADR-46).
    pub fn new(
        reference: TableRef,
        entries: Vec<PriceEntry>,
    ) -> Result<PriceTable, PriceTableError> {
        if entries.is_empty() {
            return Err(PriceTableError::Empty);
        }
        for (second, later) in entries.iter().enumerate() {
            for (first, earlier) in entries.iter().take(second).enumerate() {
                if earlier.model == later.model && earlier.period.overlaps(&later.period) {
                    return Err(PriceTableError::Overlap {
                        model: later.model.clone(),
                        first,
                        second,
                    });
                }
            }
        }
        Ok(Self { reference, entries })
    }

    /// The reference that names the table.
    pub fn reference(&self) -> &TableRef {
        &self.reference
    }

    /// The entries, in the order they were given.
    pub fn entries(&self) -> &[PriceEntry] {
        &self.entries
    }

    /// Prices one call, or says why it cannot be priced.
    ///
    /// This is the one place a call is priced; the module doc gives the order
    /// of the reasons. An error is a product or a sum that does not fit, which
    /// is not a reason to leave the call unpriced.
    pub fn price(&self, call: &Call) -> Result<TableCost<'_>, DecimalError> {
        let tokens = match call.tokens() {
            Measured::Present(tokens) => tokens,
            Measured::Absent(reason) => {
                return Ok(self.unpriced(UnpricedReason::TokensAbsent(*reason)));
            }
        };
        let at = match call.occurred_at() {
            Measured::Present(at) => *at,
            Measured::Absent(reason) => {
                return Ok(self.unpriced(UnpricedReason::TimeAbsent(*reason)));
            }
        };
        let mut of_model = self
            .entries
            .iter()
            .filter(|entry| entry.model == *call.model())
            .peekable();
        if of_model.peek().is_none() {
            return Ok(self.unpriced(UnpricedReason::ModelNotInTable));
        }
        let Some(entry) = of_model.find(|entry| entry.period.contains(at)) else {
            return Ok(self.unpriced(UnpricedReason::NotInEffect));
        };
        let prices = &entry.prices;

        let cache_write = if tokens.cache_write() != 0 && prices.prices_lifetimes_differently() {
            match call.cache_write_split() {
                Measured::Absent(reason) => {
                    return Ok(self.unpriced(UnpricedReason::SplitAbsent(*reason)));
                }
                Measured::Present(split) => {
                    if call.findings().has(FindingKind::SplitMismatch) {
                        return Ok(self.unpriced(UnpricedReason::SplitMismatch));
                    }
                    prices
                        .cache_write_five_minutes
                        .checked_mul_count(split.five_minutes())?
                        .checked_add(
                            &prices
                                .cache_write_one_hour
                                .checked_mul_count(split.one_hour())?,
                        )?
                }
            }
        } else {
            prices
                .cache_write_five_minutes
                .checked_mul_count(tokens.cache_write())?
        };
        let mut amount = cache_write;
        for (price, count) in [
            (&prices.input, tokens.input()),
            (&prices.output, tokens.output()),
            (&prices.cache_read, tokens.cache_read()),
        ] {
            amount = amount.checked_add(&price.checked_mul_count(count)?)?;
        }
        Ok(TableCost::Priced(ComputedCost {
            table: &self.reference,
            amount,
        }))
    }

    fn unpriced(&self, reason: UnpricedReason) -> TableCost<'_> {
        TableCost::Unpriced(Unpriced {
            table: &self.reference,
            reason,
        })
    }
}

/// Why a call could not be priced.
///
/// A reason that rests on an absent value keeps why that value is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnpricedReason {
    /// The call's tokens are absent (ADR-41).
    TokensAbsent(AbsentReason),
    /// The time the call happened is absent.
    TimeAbsent(AbsentReason),
    /// The table has no entry for the call's model.
    ModelNotInTable,
    /// The table has entries for the call's model and no period of them holds
    /// the time of the call.
    NotInEffect,
    /// Cache writes have to be priced by lifetime, and the split is absent.
    SplitAbsent(AbsentReason),
    /// Cache writes have to be priced by lifetime, and the split does not add up
    /// to them.
    SplitMismatch,
}

impl UnpricedReason {
    /// The kind of this reason, without what it rests on.
    pub fn kind(&self) -> UnpricedKind {
        match self {
            Self::TokensAbsent(_) => UnpricedKind::TokensAbsent,
            Self::TimeAbsent(_) => UnpricedKind::TimeAbsent,
            Self::ModelNotInTable => UnpricedKind::ModelNotInTable,
            Self::NotInEffect => UnpricedKind::NotInEffect,
            Self::SplitAbsent(_) => UnpricedKind::SplitAbsent,
            Self::SplitMismatch => UnpricedKind::SplitMismatch,
        }
    }

    /// Why the value this reason rests on is absent, for the reasons that rest
    /// on one, and `None` for the others.
    pub fn absent_reason(&self) -> Option<AbsentReason> {
        match self {
            Self::TokensAbsent(cause) | Self::TimeAbsent(cause) | Self::SplitAbsent(cause) => {
                Some(*cause)
            }
            Self::ModelNotInTable | Self::NotInEffect | Self::SplitMismatch => None,
        }
    }
}

#[cfg(test)]
mod absent_reason_tests {
    use super::*;

    #[test]
    fn only_the_reasons_that_rest_on_an_absent_value_have_its_reason() {
        let cause = AbsentReason::AmbiguousTranscript;
        for reason in [
            UnpricedReason::TokensAbsent(cause),
            UnpricedReason::TimeAbsent(cause),
            UnpricedReason::SplitAbsent(cause),
        ] {
            assert_eq!(reason.absent_reason(), Some(cause), "{reason:?}");
        }
        for reason in [
            UnpricedReason::ModelNotInTable,
            UnpricedReason::NotInEffect,
            UnpricedReason::SplitMismatch,
        ] {
            assert_eq!(reason.absent_reason(), None, "{reason:?}");
        }
    }
}

/// Declares [`UnpricedKind`] and [`UnpricedKind::ALL`] from one list of
/// variants, so that the list of every kind cannot differ from the enum.
macro_rules! unpriced_kinds {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {
        /// The kinds of reason a call is unpriced, so figures can count calls by
        /// reason.
        ///
        /// [`UnpricedKind::ALL`] lists every kind, in the order declared here,
        /// which is the order in which the reasons are tried.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum UnpricedKind {
            $($(#[$meta])* $name),+
        }

        impl UnpricedKind {
            /// Every kind of reason, in the order of the declaration.
            pub const ALL: [UnpricedKind; [$(UnpricedKind::$name),+].len()] =
                [$(UnpricedKind::$name),+];
        }
    };
}

unpriced_kinds! {
    /// See [`UnpricedReason::TokensAbsent`].
    TokensAbsent,
    /// See [`UnpricedReason::TimeAbsent`].
    TimeAbsent,
    /// See [`UnpricedReason::ModelNotInTable`].
    ModelNotInTable,
    /// See [`UnpricedReason::NotInEffect`].
    NotInEffect,
    /// See [`UnpricedReason::SplitAbsent`].
    SplitAbsent,
    /// See [`UnpricedReason::SplitMismatch`].
    SplitMismatch,
}

/// How many calls are unpriced for each kind of reason.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnpricedCounts {
    tokens_absent: u64,
    time_absent: u64,
    model_not_in_table: u64,
    not_in_effect: u64,
    split_absent: u64,
    split_mismatch: u64,
}

impl UnpricedCounts {
    /// The number of calls unpriced for a reason of `kind`.
    pub fn get(&self, kind: UnpricedKind) -> u64 {
        match kind {
            UnpricedKind::TokensAbsent => self.tokens_absent,
            UnpricedKind::TimeAbsent => self.time_absent,
            UnpricedKind::ModelNotInTable => self.model_not_in_table,
            UnpricedKind::NotInEffect => self.not_in_effect,
            UnpricedKind::SplitAbsent => self.split_absent,
            UnpricedKind::SplitMismatch => self.split_mismatch,
        }
    }

    /// Counts one unpriced call under its reason.
    pub(crate) fn tally(&mut self, reason: UnpricedReason) {
        let counter = match reason.kind() {
            UnpricedKind::TokensAbsent => &mut self.tokens_absent,
            UnpricedKind::TimeAbsent => &mut self.time_absent,
            UnpricedKind::ModelNotInTable => &mut self.model_not_in_table,
            UnpricedKind::NotInEffect => &mut self.not_in_effect,
            UnpricedKind::SplitAbsent => &mut self.split_absent,
            UnpricedKind::SplitMismatch => &mut self.split_mismatch,
        };
        super::call::increment(counter);
    }
}

/// The cost a table computed for one call, with the table it came from.
///
/// It is an estimate (TERM-20). It is not a
/// [`ReportedCost`](super::cost::ReportedCost), and nothing here adds the two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedCost<'a> {
    table: &'a TableRef,
    amount: Decimal,
}

impl<'a> ComputedCost<'a> {
    /// The table the cost was computed from.
    pub fn table(&self) -> &'a TableRef {
        self.table
    }

    /// The amount, in the currency of the table, exactly and unrounded.
    pub fn amount(&self) -> &Decimal {
        &self.amount
    }
}

/// A call a table could not price, with the table and the reason.
///
/// It is not a cost of 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpriced<'a> {
    table: &'a TableRef,
    reason: UnpricedReason,
}

impl<'a> Unpriced<'a> {
    /// The table that could not price the call.
    pub fn table(&self) -> &'a TableRef {
        self.table
    }

    /// Why the call could not be priced.
    pub fn reason(&self) -> UnpricedReason {
        self.reason
    }
}

/// What a table made of one call: a computed cost, or the reason it could not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableCost<'a> {
    /// The call was priced.
    Priced(ComputedCost<'a>),
    /// The call could not be priced.
    Unpriced(Unpriced<'a>),
}

/// The cost of one call once it is known whether a table was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallCost<'a> {
    /// No table was given, so no cost was computed. It is not unpriced.
    NotComputed,
    /// A table was given, and this is what it made of the call.
    Table(TableCost<'a>),
}

/// Whether a cost is computed in this run, and from which table: decided once,
/// by whoever is given the choice of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pricing<'a> {
    /// No table was given.
    NoTable,
    /// This table prices the calls.
    Table(&'a PriceTable),
}

impl<'a> Pricing<'a> {
    /// The cost of `call`: with no table nothing is computed, and with a table
    /// it is what [`PriceTable::price`] says. This adds whether there is a table
    /// and decides nothing else.
    pub fn price(&self, call: &Call) -> Result<CallCost<'a>, DecimalError> {
        match *self {
            Self::NoTable => Ok(CallCost::NotComputed),
            Self::Table(table) => Ok(CallCost::Table(table.price(call)?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::call::{Calls, Finding};
    use crate::domain::observation::fixtures::FactSpec;

    const SMALL: &str = "example-model-small";
    const LARGE: &str = "example-model-large";
    const FLAT: &str = "example-model-flat";
    const FREE: &str = "example-model-free";

    fn dec(text: &str) -> Decimal {
        text.parse().expect("valid decimal")
    }

    fn per_million(text: &str) -> Decimal {
        dec(text).scaled_down(6).expect("fits")
    }

    fn model(text: &str) -> ModelId {
        ModelId::try_from(text).expect("valid model id")
    }

    fn at(nanos: i64) -> Timestamp {
        Timestamp::from_unix_nanos(nanos)
    }

    fn period(from: i64, until: Option<i64>) -> Period {
        Period::new(at(from), until.map(at)).expect("a period")
    }

    /// Prices per million tokens, as a table file would give them.
    fn prices(
        input: &str,
        output: &str,
        read: &str,
        write_5m: &str,
        write_1h: &str,
    ) -> ModelPrices {
        ModelPrices::new(
            per_million(input),
            per_million(output),
            per_million(read),
            per_million(write_5m),
            per_million(write_1h),
        )
        .expect("prices within the scale limit")
    }

    fn entry(name: &str, from: i64, until: Option<i64>, prices: ModelPrices) -> PriceEntry {
        PriceEntry::new(model(name), period(from, until), prices)
    }

    fn reference(version: &str) -> TableRef {
        TableRef::new(
            TableVersion::try_from(version).expect("valid version"),
            TableDate::new(20_000).expect("in range"),
            Currency::Usd,
            TableDigest::from_sha256(&[7; 32]),
        )
    }

    /// Small changes its prices at 2000, large ends at 3000, flat prices both
    /// lifetimes of a cache write alike, and free costs nothing.
    fn table() -> PriceTable {
        PriceTable::new(
            reference("example-2026-12"),
            vec![
                entry(
                    SMALL,
                    0,
                    Some(2_000),
                    prices("1.25", "5", "0.125", "1.5", "2.5"),
                ),
                entry(SMALL, 2_000, None, prices("1", "4", "0.1", "1.25", "2")),
                entry(LARGE, 0, Some(3_000), prices("10", "40", "1", "12.5", "20")),
                entry(FLAT, 0, None, prices("1", "2", "0.5", "3", "3")),
                entry(FREE, 0, None, prices("0", "0", "0", "0", "0")),
            ],
        )
        .expect("a table")
    }

    fn calls_of(specs: &[FactSpec]) -> Calls {
        let observations = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_observations(observations, &BTreeSet::new()).expect("no duplicate key")
    }

    fn call_of(specs: &[FactSpec]) -> Call {
        let calls = calls_of(specs);
        assert_eq!(calls.len(), 1);
        calls.iter().next().expect("a call").clone()
    }

    fn event(model: &str) -> FactSpec {
        FactSpec::event("r1").model(model)
    }

    fn without_time(mut spec: FactSpec) -> FactSpec {
        spec.occurred_at = Measured::Absent(AbsentReason::NotCarried);
        spec
    }

    /// The tokens and split the hand calculations below are made for: at the
    /// first price of the small model they cost 0.00021.
    fn cached(spec: FactSpec) -> FactSpec {
        spec.tokens(10, 20, 300, 40).split(40, 0)
    }

    fn priced(table: &PriceTable, call: &Call) -> Decimal {
        match table.price(call).expect("fits") {
            TableCost::Priced(cost) => cost.amount().clone(),
            TableCost::Unpriced(unpriced) => panic!("unpriced: {:?}", unpriced.reason()),
        }
    }

    fn reason_of(table: &PriceTable, call: &Call) -> UnpricedReason {
        match table.price(call).expect("fits") {
            TableCost::Unpriced(unpriced) => unpriced.reason(),
            TableCost::Priced(cost) => panic!("priced: {}", cost.amount()),
        }
    }

    // ---- P1: periods and tables -------------------------------------------

    #[test]
    fn a_period_starts_before_it_ends() {
        assert_eq!(
            Period::new(at(5), Some(at(5))),
            Err(PeriodError::Empty),
            "an empty period"
        );
        assert_eq!(Period::new(at(6), Some(at(5))), Err(PeriodError::Empty));
        assert!(Period::new(at(5), Some(at(6))).is_ok());
        assert!(Period::new(at(5), None).is_ok());
    }

    #[test]
    fn a_period_includes_its_start_and_excludes_its_end() {
        let closed = period(10, Some(20));
        assert!(!closed.contains(at(9)));
        assert!(closed.contains(at(10)));
        assert!(closed.contains(at(19)));
        assert!(!closed.contains(at(20)));
        let open = period(10, None);
        assert!(!open.contains(at(9)));
        assert!(open.contains(at(10)));
        assert!(open.contains(at(i64::MAX)));
    }

    #[test]
    fn a_period_reads_back_as_given() {
        let closed = period(10, Some(20));
        assert_eq!((closed.from(), closed.until()), (at(10), Some(at(20))));
        assert_eq!(period(10, None).until(), None);
    }

    fn table_of(entries: Vec<PriceEntry>) -> Result<PriceTable, PriceTableError> {
        PriceTable::new(reference("example-v"), entries)
    }

    fn any_prices() -> ModelPrices {
        prices("1", "1", "1", "1", "1")
    }

    #[test]
    fn a_table_needs_an_entry() {
        assert_eq!(table_of(Vec::new()), Err(PriceTableError::Empty));
    }

    #[test]
    fn periods_of_one_model_that_meet_do_not_overlap() {
        let built = table_of(vec![
            entry(SMALL, 0, Some(10), any_prices()),
            entry(SMALL, 10, Some(20), any_prices()),
            entry(SMALL, 20, None, any_prices()),
        ]);
        assert!(built.is_ok());
    }

    #[test]
    fn periods_of_one_model_that_share_a_nanosecond_overlap() {
        let built = table_of(vec![
            entry(SMALL, 0, Some(11), any_prices()),
            entry(SMALL, 10, Some(20), any_prices()),
        ]);
        assert_eq!(
            built,
            Err(PriceTableError::Overlap {
                model: model(SMALL),
                first: 0,
                second: 1,
            })
        );
    }

    #[test]
    fn two_periods_with_no_end_overlap_and_a_period_inside_another_does_too() {
        for second in [period(5, None), period(2, Some(3))] {
            let built = table_of(vec![
                PriceEntry::new(model(SMALL), period(0, None), any_prices()),
                PriceEntry::new(model(SMALL), second, any_prices()),
            ]);
            assert!(
                matches!(built, Err(PriceTableError::Overlap { .. })),
                "{second:?}"
            );
        }
    }

    #[test]
    fn an_overlap_names_the_model_and_the_two_entries_in_order() {
        let built = table_of(vec![
            entry(LARGE, 0, None, any_prices()),
            entry(SMALL, 0, Some(10), any_prices()),
            entry(SMALL, 10, Some(20), any_prices()),
            entry(SMALL, 15, Some(30), any_prices()),
        ]);
        assert_eq!(
            built,
            Err(PriceTableError::Overlap {
                model: model(SMALL),
                first: 2,
                second: 3,
            })
        );
    }

    #[test]
    fn the_same_period_for_two_models_is_not_an_overlap() {
        let built = table_of(vec![
            entry(SMALL, 0, None, any_prices()),
            entry(LARGE, 0, None, any_prices()),
        ]);
        assert!(built.is_ok());
    }

    #[test]
    fn a_table_reads_back_its_reference_and_its_entries_in_order() {
        let built = table();
        assert_eq!(built.reference(), &reference("example-2026-12"));
        let models: Vec<&str> = built
            .entries()
            .iter()
            .map(|entry| entry.model().as_str())
            .collect();
        assert_eq!(models, [SMALL, SMALL, LARGE, FLAT, FREE]);
    }

    // ---- the values a table is made of ------------------------------------

    #[test]
    fn a_table_date_may_be_the_first_and_the_last_day_and_nothing_beyond() {
        assert_eq!(TableDate::MIN_DAYS, -719_528);
        assert_eq!(TableDate::MAX_DAYS, 2_932_896);
        let first = TableDate::new(TableDate::MIN_DAYS).expect("in range");
        let last = TableDate::new(TableDate::MAX_DAYS).expect("in range");
        assert_eq!(first.days_since_epoch(), TableDate::MIN_DAYS);
        assert_eq!(last.days_since_epoch(), TableDate::MAX_DAYS);
        assert_eq!(
            TableDate::new(TableDate::MIN_DAYS - 1),
            Err(TableDateError::OutOfRange)
        );
        assert_eq!(
            TableDate::new(TableDate::MAX_DAYS + 1),
            Err(TableDateError::OutOfRange)
        );
        assert_eq!(TableDate::new(i32::MIN), Err(TableDateError::OutOfRange));
        assert_eq!(TableDate::new(i32::MAX), Err(TableDateError::OutOfRange));
    }

    #[test]
    fn the_epoch_and_the_days_around_it_are_dates() {
        for days in [-1, 0, 1] {
            assert_eq!(
                TableDate::new(days).expect("in range").days_since_epoch(),
                days
            );
        }
        let (zero, one) = (
            TableDate::new(0).expect("in range"),
            TableDate::new(1).expect("in range"),
        );
        assert_eq!(zero, TableDate::new(0).expect("in range"));
        assert_ne!(zero, one);
    }

    #[test]
    fn a_digest_keeps_the_32_bytes_it_was_given() {
        let mut bytes = [0u8; 32];
        bytes[31] = 9;
        let digest = TableDigest::from_sha256(&bytes);
        assert_eq!(digest.as_bytes(), &bytes);
        assert_ne!(digest, TableDigest::from_sha256(&[0; 32]));
    }

    #[test]
    fn a_version_follows_the_rules_of_an_id() {
        assert!(TableVersion::try_from("example-2026-12").is_ok());
        assert!(TableVersion::try_from("").is_err());
        assert!(TableVersion::try_from("a\nb").is_err());
        assert!(TableVersion::try_from("a".repeat(257).as_str()).is_err());
        assert!(TableVersion::try_from("a".repeat(256).as_str()).is_ok());
    }

    #[test]
    fn a_reference_reads_back_what_names_the_table() {
        let named = reference("example-2026-12");
        assert_eq!(named.version().as_str(), "example-2026-12");
        assert_eq!(named.date().days_since_epoch(), 20_000);
        assert_eq!(named.currency(), Currency::Usd);
        assert_eq!(named.digest().as_bytes(), &[7; 32]);
        assert_ne!(reference("a"), reference("b"));
    }

    #[test]
    fn model_prices_read_back_in_the_order_they_were_given() {
        let given = prices("1", "2", "3", "4", "5");
        assert_eq!(given.input(), &per_million("1"));
        assert_eq!(given.output(), &per_million("2"));
        assert_eq!(given.cache_read(), &per_million("3"));
        assert_eq!(given.cache_write_five_minutes(), &per_million("4"));
        assert_eq!(given.cache_write_one_hour(), &per_million("5"));
    }

    #[test]
    fn a_price_per_token_with_26_digits_after_the_point_is_taken_and_one_with_27_is_refused() {
        let digits = |count: usize| -> Decimal {
            format!("0.{}1", "0".repeat(count - 1))
                .parse()
                .expect("valid decimal")
        };
        let one = || dec("1");
        let with_input = |input: Decimal| ModelPrices::new(input, one(), one(), one(), one());
        assert!(with_input(digits(26)).is_ok());
        assert_eq!(
            with_input(digits(27)),
            Err(DecimalError::TooManyDigits),
            "a price given as it is is checked like one that was moved"
        );
        // Each of the five prices is checked.
        let beyond = digits(27);
        let refused = [
            ModelPrices::new(one(), beyond.clone(), one(), one(), one()),
            ModelPrices::new(one(), one(), beyond.clone(), one(), one()),
            ModelPrices::new(one(), one(), one(), beyond.clone(), one()),
            ModelPrices::new(one(), one(), one(), one(), beyond),
        ];
        for result in refused {
            assert_eq!(result, Err(DecimalError::TooManyDigits));
        }
    }

    // ---- P4: the reasons, in order -----------------------------------------

    #[test]
    fn the_kinds_of_reason_are_listed_in_the_order_they_are_tried() {
        assert_eq!(
            UnpricedKind::ALL,
            [
                UnpricedKind::TokensAbsent,
                UnpricedKind::TimeAbsent,
                UnpricedKind::ModelNotInTable,
                UnpricedKind::NotInEffect,
                UnpricedKind::SplitAbsent,
                UnpricedKind::SplitMismatch,
            ]
        );
    }

    #[test]
    fn a_reason_is_of_its_own_kind() {
        let reasons = [
            UnpricedReason::TokensAbsent(AbsentReason::NotCarried),
            UnpricedReason::TimeAbsent(AbsentReason::NotCarried),
            UnpricedReason::ModelNotInTable,
            UnpricedReason::NotInEffect,
            UnpricedReason::SplitAbsent(AbsentReason::NotCarried),
            UnpricedReason::SplitMismatch,
        ];
        let kinds: Vec<UnpricedKind> = reasons.iter().map(UnpricedReason::kind).collect();
        assert_eq!(kinds, UnpricedKind::ALL);
    }

    #[test]
    fn the_counts_of_reasons_have_a_number_for_every_kind_and_count_each_once() {
        let mut counts = UnpricedCounts::default();
        for kind in UnpricedKind::ALL {
            assert_eq!(counts.get(kind), 0);
        }
        counts.tally(UnpricedReason::ModelNotInTable);
        counts.tally(UnpricedReason::ModelNotInTable);
        counts.tally(UnpricedReason::SplitAbsent(AbsentReason::NotCarried));
        counts.tally(UnpricedReason::SplitAbsent(
            AbsentReason::AmbiguousTranscript,
        ));
        let numbers: Vec<u64> = UnpricedKind::ALL
            .into_iter()
            .map(|kind| counts.get(kind))
            .collect();
        assert_eq!(numbers, [0, 0, 2, 0, 2, 0]);
    }

    #[test]
    fn each_reason_is_found_for_a_call_that_has_only_that_one() {
        let table = table();
        // Tokens: two transcripts that disagree and no event.
        let ambiguous = call_of(&[
            FactSpec::transcript("m1", "r1")
                .model(SMALL)
                .tokens(5, 5, 5, 5),
            FactSpec::transcript("m2", "r1")
                .model(SMALL)
                .tokens(6, 5, 5, 5),
        ]);
        assert_eq!(
            reason_of(&table, &ambiguous),
            UnpricedReason::TokensAbsent(AbsentReason::AmbiguousTranscript)
        );
        assert_eq!(
            reason_of(&table, &call_of(&[without_time(event(SMALL))])),
            UnpricedReason::TimeAbsent(AbsentReason::NotCarried)
        );
        assert_eq!(
            reason_of(&table, &call_of(&[event("example-model-unknown")])),
            UnpricedReason::ModelNotInTable
        );
        assert_eq!(
            reason_of(&table, &call_of(&[event(SMALL).at(-1)])),
            UnpricedReason::NotInEffect
        );
        assert_eq!(
            reason_of(&table, &call_of(&[cached(event(SMALL)).no_split()])),
            UnpricedReason::SplitAbsent(AbsentReason::NotCarried)
        );
        assert_eq!(
            reason_of(&table, &call_of(&[cached(event(SMALL)).split(30, 20)])),
            UnpricedReason::SplitMismatch
        );
    }

    #[test]
    fn a_call_that_two_reasons_fit_gets_the_first_in_the_order() {
        let table = table();
        let ambiguous_without_time = |model: &str| {
            call_of(&[
                without_time(
                    FactSpec::transcript("m1", "r1")
                        .model(model)
                        .tokens(5, 5, 5, 5),
                ),
                without_time(
                    FactSpec::transcript("m2", "r1")
                        .model(model)
                        .tokens(6, 5, 5, 5),
                ),
            ])
        };
        // tokens absent, time absent and no entry for the model: tokens first
        assert_eq!(
            reason_of(&table, &ambiguous_without_time("example-model-unknown")),
            UnpricedReason::TokensAbsent(AbsentReason::AmbiguousTranscript)
        );
        // time absent, and no entry for the model: time first
        assert_eq!(
            reason_of(
                &table,
                &call_of(&[without_time(event("example-model-unknown"))])
            ),
            UnpricedReason::TimeAbsent(AbsentReason::NotCarried)
        );
        // no entry for the model, and the split would be needed and is absent
        assert_eq!(
            reason_of(
                &table,
                &call_of(&[cached(event("example-model-unknown")).no_split()])
            ),
            UnpricedReason::ModelNotInTable
        );
        // not in effect, and the split would be needed and is absent
        assert_eq!(
            reason_of(&table, &call_of(&[cached(event(SMALL)).at(-1).no_split()])),
            UnpricedReason::NotInEffect
        );
        // not in effect, and the split does not add up
        assert_eq!(
            reason_of(
                &table,
                &call_of(&[cached(event(SMALL)).at(-1).split(30, 20)])
            ),
            UnpricedReason::NotInEffect
        );
    }

    #[test]
    fn only_a_present_split_that_does_not_add_up_can_make_the_mismatch_reason() {
        // The reason rests on the call's finding, which exists only when a
        // split is present, so an absent split is the other reason.
        let table = table();
        let absent = call_of(&[cached(event(SMALL)).no_split()]);
        assert!(!absent.findings().has(FindingKind::SplitMismatch));
        assert!(matches!(
            reason_of(&table, &absent),
            UnpricedReason::SplitAbsent(_)
        ));
    }

    // ---- P5, P6, P7: the amount --------------------------------------------

    #[test]
    fn a_call_is_priced_at_the_prices_of_its_period_by_hand() {
        let table = table();
        // 10 x 1.25 + 20 x 5 + 300 x 0.125 + 40 x 1.5, per million tokens:
        // 12.5 + 100 + 37.5 + 60 = 210 millionths.
        let first = call_of(&[cached(event(SMALL))]);
        assert_eq!(priced(&table, &first), dec("0.00021"));
        // The later period: 10 + 80 + 30 + 50 = 170 millionths.
        let later = call_of(&[cached(event(SMALL)).at(2_000)]);
        assert_eq!(priced(&table, &later), dec("0.00017"));
        // Another model: 100 + 800 + 300 + 500 = 1700 millionths.
        let large = call_of(&[cached(event(LARGE))]);
        assert_eq!(priced(&table, &large), dec("0.0017"));
    }

    #[test]
    fn cache_writes_are_priced_by_lifetime_when_the_prices_differ() {
        let table = table();
        // 30 x 1.5 + 10 x 2.5 = 70 millionths, in place of 60.
        let call = call_of(&[cached(event(SMALL)).split(30, 10)]);
        assert_eq!(priced(&table, &call), dec("0.00022"));
        // All the writes at one hour: 40 x 2.5 = 100 millionths.
        let hour = call_of(&[cached(event(SMALL)).split(0, 40)]);
        assert_eq!(priced(&table, &hour), dec("0.00025"));
    }

    #[test]
    fn an_absent_split_does_not_matter_when_the_two_lifetimes_cost_the_same() {
        let table = table();
        // 10 x 1 + 5 x 2 + 3 x 0.5 + 2 x 3 = 27.5 millionths.
        let call = call_of(&[event(FLAT).no_split()]);
        assert_eq!(priced(&table, &call), dec("0.0000275"));
        // The same with the split there.
        let with_split = call_of(&[event(FLAT).split(1, 1)]);
        assert_eq!(priced(&table, &with_split), dec("0.0000275"));
    }

    #[test]
    fn an_absent_split_leaves_a_call_unpriced_when_the_two_lifetimes_cost_differently() {
        let table = table();
        let call = call_of(&[event(SMALL).no_split()]);
        assert_eq!(
            reason_of(&table, &call),
            UnpricedReason::SplitAbsent(AbsentReason::NotCarried)
        );
    }

    #[test]
    fn a_call_with_no_cache_writes_does_not_need_the_split() {
        let table = table();
        let call = call_of(&[event(SMALL).tokens(10, 20, 300, 0).no_split()]);
        // 12.5 + 100 + 37.5 = 150 millionths.
        assert_eq!(priced(&table, &call), dec("0.00015"));
    }

    #[test]
    fn a_split_that_does_not_add_up_decides_the_result_only_through_the_call_s_finding() {
        let table = table();
        // The same tokens, the split changed so that it adds up or not.
        let adding_up = call_of(&[cached(event(SMALL)).split(30, 10)]);
        let not_adding_up = call_of(&[cached(event(SMALL)).split(30, 20)]);
        assert!(!adding_up.findings().has(FindingKind::SplitMismatch));
        assert!(not_adding_up.findings().has(FindingKind::SplitMismatch));
        assert_eq!(priced(&table, &adding_up), dec("0.00022"));
        assert_eq!(
            reason_of(&table, &not_adding_up),
            UnpricedReason::SplitMismatch
        );
        // The other way round, 10 and 30, adds up to 40 too and is priced at
        // its own two lifetimes.
        let reversed = call_of(&[cached(event(SMALL)).split(10, 30)]);
        assert!(!reversed.findings().has(FindingKind::SplitMismatch));
        assert_eq!(priced(&table, &reversed), dec("0.00024"));
        // The limit of this test: through `Calls::from_observations` the
        // finding and a recomputation of the sum always agree, so the calls
        // above cannot tell reading the finding from recomputing. The next
        // test can.
    }

    #[test]
    fn the_finding_and_not_the_sum_of_the_split_decides_the_mismatch_reason() {
        let table = table();
        // A split that does not add up, with the call's finding taken away: it
        // is priced at its two lifetimes, and the sum is not looked at.
        let not_adding_up = call_of(&[cached(event(SMALL)).split(30, 20)]);
        assert!(not_adding_up.findings().has(FindingKind::SplitMismatch));
        let unmarked = not_adding_up.with_findings(Vec::new());
        // 12.5 + 100 + 37.5 + 30 x 1.5 + 20 x 2.5 = 245 millionths.
        assert_eq!(priced(&table, &unmarked), dec("0.000245"));
        // A split that adds up, with the finding put on the call: unpriced.
        let adding_up = call_of(&[cached(event(SMALL)).split(30, 10)]);
        let marked = adding_up.with_findings(vec![Finding::SplitMismatch]);
        assert_eq!(reason_of(&table, &marked), UnpricedReason::SplitMismatch);
    }

    #[test]
    fn a_call_between_two_periods_of_its_model_is_not_in_effect() {
        let gap = PriceTable::new(
            reference("example-v"),
            vec![
                entry(SMALL, 0, Some(1_000), any_prices()),
                entry(SMALL, 2_000, None, any_prices()),
            ],
        )
        .expect("a table");
        let in_the_gap = call_of(&[event(SMALL).at(1_500)]);
        assert_eq!(reason_of(&gap, &in_the_gap), UnpricedReason::NotInEffect);
        // The edges of the gap: the end of the first period is in the gap, and
        // the start of the second is not.
        assert_eq!(
            reason_of(&gap, &call_of(&[event(SMALL).at(1_000)])),
            UnpricedReason::NotInEffect
        );
        assert!(matches!(
            gap.price(&call_of(&[event(SMALL).at(2_000)])),
            Ok(TableCost::Priced(_))
        ));
    }

    #[test]
    fn a_split_that_does_not_add_up_is_not_needed_when_the_lifetimes_cost_the_same() {
        let table = table();
        let call = call_of(&[event(FLAT).tokens(10, 5, 3, 2).split(5, 5)]);
        assert!(call.findings().has(FindingKind::SplitMismatch));
        assert_eq!(priced(&table, &call), dec("0.0000275"));
    }

    #[test]
    fn a_call_with_no_tokens_costs_exactly_zero() {
        let table = table();
        let call = call_of(&[event(SMALL).tokens(0, 0, 0, 0).split(0, 0)]);
        let cost = priced(&table, &call);
        assert_eq!(cost, Decimal::zero());
        assert_eq!(cost.to_string(), "0");
        // The split is not needed for no writes, so an absent one is no obstacle.
        let no_split = call_of(&[event(SMALL).tokens(0, 0, 0, 0).no_split()]);
        assert_eq!(priced(&table, &no_split), Decimal::zero());
    }

    #[test]
    fn a_price_of_zero_prices_a_call_at_zero_and_does_not_leave_it_unpriced() {
        let table = table();
        let call = call_of(&[cached(event(FREE))]);
        assert!(matches!(
            table.price(&call).expect("fits"),
            TableCost::Priced(_)
        ));
        assert_eq!(priced(&table, &call), Decimal::zero());
    }

    #[test]
    fn a_price_per_million_tokens_of_one_tenth_costs_three_ten_millionths_for_three_tokens() {
        let one_tenth = PriceTable::new(
            reference("example-v"),
            vec![entry(
                SMALL,
                0,
                None,
                prices("0.1", "0.1", "0.1", "0.1", "0.1"),
            )],
        )
        .expect("a table");
        let call = call_of(&[event(SMALL).tokens(3, 0, 0, 0).split(0, 0)]);
        let cost = priced(&one_tenth, &call);
        assert_eq!(cost, dec("0.0000003"));
        assert_eq!(cost.to_string(), "0.0000003");
    }

    #[test]
    fn a_product_that_does_not_fit_is_an_error_and_not_an_unpriced_call() {
        let huge = PriceTable::new(
            reference("example-v"),
            vec![entry(
                SMALL,
                0,
                None,
                prices("99999999999999999999", "1", "1", "1", "1"),
            )],
        )
        .expect("a table");
        let call = call_of(&[event(SMALL).tokens(u64::MAX, 0, 0, 0).split(0, 0)]);
        assert_eq!(huge.price(&call), Err(DecimalError::Overflow));
    }

    #[test]
    fn a_sum_that_does_not_fit_is_an_error() {
        // Each product is 1.99..e38 at a scale of 6; their sum is not.
        let big = format!("1{}", "9".repeat(38));
        let huge = PriceTable::new(
            reference("example-v"),
            vec![entry(SMALL, 0, None, prices(&big, &big, "1", "1", "1"))],
        )
        .expect("a table");
        let call = call_of(&[event(SMALL).tokens(1, 1, 0, 0).split(0, 0)]);
        assert_eq!(huge.price(&call), Err(DecimalError::Overflow));
    }

    // ---- the periods of effect ---------------------------------------------

    #[test]
    fn a_period_includes_the_moment_it_starts_and_excludes_the_moment_it_ends() {
        let table = table();
        let cost_at = |nanos: i64| priced(&table, &call_of(&[cached(event(SMALL)).at(nanos)]));
        assert_eq!(cost_at(0), dec("0.00021"));
        assert_eq!(cost_at(1_999), dec("0.00021"));
        assert_eq!(cost_at(2_000), dec("0.00017"));
        // Before the first period of the model, nothing is in effect.
        assert_eq!(
            reason_of(&table, &call_of(&[cached(event(SMALL)).at(-1)])),
            UnpricedReason::NotInEffect
        );
        // The last moment of the large model, and the one it ends at.
        assert!(matches!(
            table.price(&call_of(&[cached(event(LARGE)).at(2_999)])),
            Ok(TableCost::Priced(_))
        ));
        assert_eq!(
            reason_of(&table, &call_of(&[cached(event(LARGE)).at(3_000)])),
            UnpricedReason::NotInEffect
        );
    }

    // ---- P13: the values the call carries ----------------------------------

    #[test]
    fn a_call_whose_paths_differ_in_tokens_is_priced_at_the_events_tokens() {
        let table = table();
        let call = call_of(&[
            cached(event(SMALL)),
            FactSpec::transcript("m1", "r1")
                .model(SMALL)
                .tokens(999, 20, 300, 40)
                .split(40, 0),
        ]);
        assert!(call.findings().has(FindingKind::TokensDiffer));
        assert_eq!(priced(&table, &call), dec("0.00021"));
    }

    #[test]
    fn a_call_whose_paths_differ_in_model_is_priced_at_the_model_the_call_carries() {
        let table = table();
        let call = call_of(&[
            cached(event(SMALL)),
            cached(FactSpec::transcript("m1", "r1").model(LARGE)),
        ]);
        assert!(call.findings().has(FindingKind::FieldsDiffer));
        assert_eq!(call.model().as_str(), SMALL);
        assert_eq!(priced(&table, &call), dec("0.00021"));
    }

    #[test]
    fn a_finding_on_a_call_does_not_stop_it_being_priced() {
        let table = table();
        let call = call_of(&[
            cached(event(SMALL)),
            cached(FactSpec::transcript("m1", "r1").model(SMALL)).tokens(1, 20, 300, 40),
        ]);
        assert!(
            call.findings()
                .iter()
                .any(|finding| matches!(finding, Finding::TokensDiffer(_)))
        );
        assert!(matches!(
            table.price(&call).expect("fits"),
            TableCost::Priced(_)
        ));
    }

    // ---- P12: the table every result names ---------------------------------

    #[test]
    fn a_priced_call_and_an_unpriced_call_name_the_table_they_came_from() {
        let table = table();
        let priced_call = call_of(&[cached(event(SMALL))]);
        let unpriced_call = call_of(&[event("example-model-unknown")]);
        match table.price(&priced_call).expect("fits") {
            TableCost::Priced(cost) => {
                assert!(std::ptr::eq(cost.table(), table.reference()));
                assert_eq!(cost.table(), &reference("example-2026-12"));
            }
            TableCost::Unpriced(_) => panic!("the call is priced"),
        }
        match table.price(&unpriced_call).expect("fits") {
            TableCost::Unpriced(unpriced) => {
                assert!(std::ptr::eq(unpriced.table(), table.reference()));
            }
            TableCost::Priced(_) => panic!("the call is unpriced"),
        }
    }

    // ---- Pricing: whether there is a table ---------------------------------

    #[test]
    fn with_no_table_no_call_has_a_computed_cost_and_none_is_unpriced() {
        let calls = calls_of(&[
            cached(event(SMALL)),
            FactSpec::event("r2").model("example-model-unknown"),
            without_time(FactSpec::event("r3")),
        ]);
        for call in calls.iter() {
            assert_eq!(
                Pricing::NoTable.price(call).expect("fits"),
                CallCost::NotComputed
            );
        }
    }

    #[test]
    fn with_a_table_pricing_wraps_what_the_table_says_and_nothing_else() {
        let table = table();
        let pricing = Pricing::Table(&table);
        let calls = calls_of(&[
            cached(event(SMALL)),
            FactSpec::event("r2").model("example-model-unknown"),
            without_time(FactSpec::event("r3").model(SMALL)),
        ]);
        let mut seen = (0, 0);
        for call in calls.iter() {
            let wrapped = pricing.price(call).expect("fits");
            let direct = table.price(call).expect("fits");
            match &direct {
                TableCost::Priced(_) => seen.0 += 1,
                TableCost::Unpriced(_) => seen.1 += 1,
            }
            assert_eq!(wrapped, CallCost::Table(direct));
        }
        assert_eq!(seen, (1, 2));
    }

    #[test]
    fn an_overflow_with_a_table_is_an_error_of_pricing_too() {
        let huge = PriceTable::new(
            reference("example-v"),
            vec![entry(
                SMALL,
                0,
                None,
                prices("99999999999999999999", "1", "1", "1", "1"),
            )],
        )
        .expect("a table");
        let call = call_of(&[event(SMALL).tokens(u64::MAX, 0, 0, 0).split(0, 0)]);
        assert_eq!(
            Pricing::Table(&huge).price(&call),
            Err(DecimalError::Overflow)
        );
        assert_eq!(Pricing::NoTable.price(&call), Ok(CallCost::NotComputed));
    }
}
