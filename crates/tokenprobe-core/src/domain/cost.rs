//! Money the provider reported, as exact decimals.
//!
//! A cost a provider reports is kept exactly: parsed from text, added digit by
//! digit, printed back as text. It never goes through a binary float, so
//! `0.1 + 0.02` is `0.12` and a total has no rounding error to explain.
//! Trailing zeros of the fraction are not kept: `0.10` prints as `0.1`. A
//! reported cost is what the provider said, not a bill and not a price computed
//! here (REQ-6).
//!
//! ```text
//! "0.0421" --FromStr--> Decimal --checked_add--> Decimal --Display--> "0.0421"
//! Decimal + Currency::Usd --ReportedCost::new--> ReportedCost
//! ```
//!
//! Invariants: a [`Decimal`] is unsigned and held as an integer count of
//! digits with a scale, with trailing zeros removed, so equal values are equal
//! (`0.10` and `0.1` are the same). Its printed form always parses back to the
//! same value. There is one currency, so adding two costs can never mix
//! currencies.
//!
//! # Errors
//!
//! [`DecimalError`] says why a text is not a decimal or a sum does not fit.
//!
//! - `Empty`: the text has no characters. A missing cost is an absent value,
//!   not an empty decimal.
//! - `Invalid`: the text is not digits with at most one decimal point and a
//!   digit on each side of it. A sign, an exponent, a thousands separator or
//!   a second point is refused; rewrite the number in plain form at the edge.
//! - `Overflow`: the value has more digits than the type holds (about 38), or
//!   a sum would. Costs of that size are not real; check the source field.

use std::fmt;
use std::str::FromStr;

/// Why a text is not a decimal, or why a sum cannot be formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecimalError {
    /// The text is empty.
    #[error("a decimal cannot be empty")]
    Empty,
    /// The text is not plain unsigned digits with an optional decimal point.
    #[error("a decimal is plain digits with at most one decimal point")]
    Invalid,
    /// The value or the sum has more digits than the type holds.
    #[error("a decimal does not fit")]
    Overflow,
}

/// An unsigned decimal number that never passes through a float.
///
/// It exists so costs add exactly, with no rounding. A value prints back as the
/// same number, not necessarily the same text: trailing zeros of the fraction
/// are not kept.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Decimal {
    mantissa: u128,
    scale: usize,
}

impl Decimal {
    /// The decimal `0`, the start of a sum.
    pub fn zero() -> Self {
        Self {
            mantissa: 0,
            scale: 0,
        }
    }

    /// Strips trailing zeros of the fraction so equal values have one form.
    fn normalized(mut mantissa: u128, mut scale: usize) -> Self {
        while scale > 0 && mantissa.is_multiple_of(10) {
            mantissa /= 10;
            scale -= 1;
        }
        Self { mantissa, scale }
    }

    /// The mantissa expressed at a larger or equal `scale`.
    fn at_scale(&self, scale: usize) -> Result<u128, DecimalError> {
        if self.mantissa == 0 {
            return Ok(0);
        }
        // `scale` is never below `self.scale`; a caller that breaks that gets
        // an error instead of a wrong sum.
        let exponent = scale
            .checked_sub(self.scale)
            .and_then(|difference| u32::try_from(difference).ok())
            .ok_or(DecimalError::Overflow)?;
        let factor = 10u128.checked_pow(exponent).ok_or(DecimalError::Overflow)?;
        self.mantissa
            .checked_mul(factor)
            .ok_or(DecimalError::Overflow)
    }

    /// Adds two decimals after lining up their digits.
    pub fn checked_add(&self, other: &Decimal) -> Result<Decimal, DecimalError> {
        let scale = self.scale.max(other.scale);
        let sum = self
            .at_scale(scale)?
            .checked_add(other.at_scale(scale)?)
            .ok_or(DecimalError::Overflow)?;
        Ok(Self::normalized(sum, scale))
    }
}

impl FromStr for Decimal {
    type Err = DecimalError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(DecimalError::Empty);
        }
        let (integer, fraction) = match text.split_once('.') {
            Some((integer, fraction)) if !integer.is_empty() && !fraction.is_empty() => {
                (integer, fraction)
            }
            Some(_) => return Err(DecimalError::Invalid),
            None => (text, ""),
        };
        // Trailing zeros of the fraction do not change the value and are not
        // kept, so they must not count toward the digits the type holds.
        let fraction = fraction.trim_end_matches('0');
        let mut mantissa: u128 = 0;
        for character in integer.chars().chain(fraction.chars()) {
            let digit = if character.is_ascii_digit() {
                character.to_digit(10).ok_or(DecimalError::Invalid)?
            } else {
                return Err(DecimalError::Invalid);
            };
            mantissa = mantissa
                .checked_mul(10)
                .and_then(|shifted| shifted.checked_add(u128::from(digit)))
                .ok_or(DecimalError::Overflow)?;
        }
        Ok(Self::normalized(mantissa, fraction.len()))
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.mantissa.to_string();
        if self.scale == 0 {
            return f.write_str(&digits);
        }
        // Padding to `scale + 1` digits leaves at least one digit before the
        // point, so `len - scale` is always in range.
        let width = self.scale.saturating_add(1);
        let padded = format!("{digits:0>width$}");
        let integer_len = padded.chars().count().saturating_sub(self.scale);
        let integer: String = padded.chars().take(integer_len).collect();
        let fraction: String = padded.chars().skip(integer_len).collect();
        write!(f, "{integer}.{fraction}")
    }
}

/// The currency of a reported cost.
///
/// There is one, so a sum of costs cannot mix currencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Currency {
    /// United States dollars.
    Usd,
}

/// A cost the provider reported for a call: an amount and its currency.
///
/// It is the provider's own figure, not a bill and not a computed price
/// (REQ-6).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReportedCost {
    currency: Currency,
    amount: Decimal,
}

impl ReportedCost {
    /// Pairs an amount with its currency.
    pub fn new(currency: Currency, amount: Decimal) -> Self {
        Self { currency, amount }
    }

    /// The currency of the amount.
    pub fn currency(&self) -> Currency {
        self.currency
    }

    /// The amount, exactly as reported.
    pub fn amount(&self) -> &Decimal {
        &self.amount
    }

    /// Adds two reported costs. With one currency there is nothing to mix.
    pub fn checked_add(&self, other: &ReportedCost) -> Result<ReportedCost, DecimalError> {
        Ok(Self {
            currency: self.currency,
            amount: self.amount.checked_add(&other.amount)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Decimal {
        text.parse().expect("valid decimal")
    }

    #[test]
    fn integer_text_parses_and_prints_back() {
        assert_eq!(dec("123").to_string(), "123");
    }

    #[test]
    fn fraction_text_parses_and_prints_back() {
        assert_eq!(dec("0.0421").to_string(), "0.0421");
    }

    #[test]
    fn trailing_zeros_of_the_fraction_do_not_change_the_value() {
        assert_eq!(dec("0.10"), dec("0.1"));
        assert_eq!(dec("5.000"), dec("5"));
        assert_eq!(dec("0.10").to_string(), "0.1");
    }

    #[test]
    fn zero_in_any_spelling_is_the_zero_decimal() {
        assert_eq!(dec("0.000"), Decimal::zero());
        assert_eq!(Decimal::zero().to_string(), "0");
    }

    #[test]
    fn empty_text_is_refused() {
        assert_eq!("".parse::<Decimal>(), Err(DecimalError::Empty));
    }

    #[test]
    fn sign_exponent_and_stray_characters_are_refused() {
        for text in ["-1", "+1", "1e3", "1E3", "1,000", " 1", "1 ", "a", "0x10"] {
            assert_eq!(
                text.parse::<Decimal>(),
                Err(DecimalError::Invalid),
                "{text:?}"
            );
        }
    }

    #[test]
    fn point_needs_a_digit_on_each_side_and_may_appear_once() {
        for text in [".5", "5.", ".", "1.2.3"] {
            assert_eq!(
                text.parse::<Decimal>(),
                Err(DecimalError::Invalid),
                "{text:?}"
            );
        }
    }

    #[test]
    fn value_with_more_digits_than_the_type_holds_overflows() {
        let text = "9".repeat(40);
        assert_eq!(text.parse::<Decimal>(), Err(DecimalError::Overflow));
    }

    #[test]
    fn a_long_run_of_trailing_zeros_does_not_count_toward_the_digits() {
        let text = format!("1.{}", "0".repeat(60));
        assert_eq!(text.parse::<Decimal>(), Ok(dec("1")));
    }

    #[test]
    fn trailing_zeros_after_a_small_fraction_are_not_kept() {
        let text = format!("0.01{}", "0".repeat(40));
        assert_eq!(text.parse::<Decimal>(), Ok(dec("0.01")));
    }

    #[test]
    fn a_point_with_only_zeros_after_it_is_still_a_valid_shape_but_a_bare_point_is_not() {
        assert_eq!("5.0".parse::<Decimal>(), Ok(dec("5")));
        assert_eq!("5.".parse::<Decimal>(), Err(DecimalError::Invalid));
        assert_eq!(".0".parse::<Decimal>(), Err(DecimalError::Invalid));
    }

    #[test]
    fn a_value_too_large_still_overflows_when_it_has_trailing_zeros() {
        let text = format!("{}.{}", "9".repeat(40), "0".repeat(5));
        assert_eq!(text.parse::<Decimal>(), Err(DecimalError::Overflow));
    }

    #[test]
    fn sum_of_values_with_different_digit_counts_is_exact() {
        assert_eq!(dec("0.1").checked_add(&dec("0.02")), Ok(dec("0.12")));
        assert_eq!(
            dec("0.1")
                .checked_add(&dec("0.02"))
                .expect("fits")
                .to_string(),
            "0.12"
        );
    }

    #[test]
    fn sum_carries_across_the_decimal_point() {
        assert_eq!(dec("0.95").checked_add(&dec("0.05")), Ok(dec("1")));
        assert_eq!(dec("1.5").checked_add(&dec("2.75")), Ok(dec("4.25")));
    }

    #[test]
    fn sum_that_does_not_fit_overflows() {
        // 2 * 10^38 fits in the mantissa; twice that does not.
        let big = format!("2{}", "0".repeat(38))
            .parse::<Decimal>()
            .expect("fits");
        assert_eq!(big.checked_add(&big), Err(DecimalError::Overflow));
        // Just below the limit the sum is a value, not an error.
        let fits = "9".repeat(38).parse::<Decimal>().expect("fits");
        assert!(fits.checked_add(&fits).is_ok());
    }

    #[test]
    fn zero_added_to_a_value_with_a_long_fraction_stays_that_value() {
        let tiny = dec("0.0000000000000000000000000000000000000001");
        assert_eq!(Decimal::zero().checked_add(&tiny), Ok(tiny));
    }

    #[test]
    fn printed_form_parses_back_to_the_same_value() {
        for text in ["0", "7", "0.5", "12.0034", "0.0000001"] {
            let value = dec(text);
            assert_eq!(dec(&value.to_string()), value, "{text:?}");
        }
    }

    #[test]
    fn reported_cost_keeps_currency_and_amount() {
        let cost = ReportedCost::new(Currency::Usd, dec("0.5"));
        assert_eq!(cost.currency(), Currency::Usd);
        assert_eq!(cost.amount(), &dec("0.5"));
    }

    #[test]
    fn reported_costs_add_amount_by_amount() {
        let a = ReportedCost::new(Currency::Usd, dec("0.1"));
        let b = ReportedCost::new(Currency::Usd, dec("0.02"));
        assert_eq!(
            a.checked_add(&b),
            Ok(ReportedCost::new(Currency::Usd, dec("0.12")))
        );
    }

    #[test]
    fn reported_cost_overflow_is_an_error() {
        let big = ReportedCost::new(
            Currency::Usd,
            format!("2{}", "0".repeat(38)).parse().expect("fits"),
        );
        assert_eq!(big.checked_add(&big), Err(DecimalError::Overflow));
    }
}
