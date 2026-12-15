//! Money as exact decimals: the cost a provider reported, and the amounts a
//! price table computes.
//!
//! A cost is kept exactly: parsed from text, added digit by digit, printed back
//! as text. It never goes through a binary float, so `0.1 + 0.02` is `0.12` and
//! a total has no rounding error to explain. Trailing zeros of the fraction are
//! not kept: `0.10` prints as `0.1`. A reported cost is what the provider said,
//! not a bill and not a computed cost (see [`super::price`], REQ-6).
//!
//! ```text
//! "0.0421" --FromStr--> Decimal --checked_add--> Decimal --Display--> "0.0421"
//! Decimal + Currency::Usd --ReportedCost::new--> ReportedCost
//!
//! price per million tokens --scaled_down(6)--> price per token
//! price per token --checked_mul_count(tokens)--> amount
//!
//! a --checked_cmp(b)--> Ordering     the digits lined up as for a sum, or the
//!                                    integer parts first when they do not fit
//! compare_ratios(a, b, c, d)         a/b against c/d: each pair lined up at
//!   --> Ordering                     its own scale, then the integer quotients
//!                                    compared, then the remainders turned over
//!                                    (Euclid); no two digit counts multiplied
//! ```
//!
//! Invariants: a [`Decimal`] is unsigned and held as an integer count of
//! digits with a scale, with trailing zeros removed, so equal values are equal
//! (`0.10` and `0.1` are the same, and every zero is [`Decimal::zero`]). Its
//! printed form always parses back to the same value. Moving the point and
//! multiplying by a count are exact: neither rounds. There is one currency, so
//! adding two costs can never mix currencies.
//!
//! # The scale of a price
//!
//! A [`Decimal`] holds its digits in a `u128`, which is at most about
//! 3.4×10^38. A sum is made at the larger scale of its two terms, so a value
//! with `s` digits after the point leaves an integer part of only about
//! 3.4×10^(38−s) before a sum with it overflows. A computed cost has the scale
//! of its price, because multiplying by a count does not change the scale.
//! [`PRICE_SCALE_LIMIT`] caps the scale of a price per token at 26, which
//! leaves an integer part of about 3.4×10^12 in a sum, twelve digits and more.
//! A price per million tokens moves its point six places, so it may have 20
//! digits after the point. Every price is checked against the limit in one
//! place, whether it is made by moving the point or given as it is.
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
//!   a sum or a product would. Costs of that size are not real; check the
//!   source field.
//! - `TooManyDigits`: a price per token would have more than
//!   [`PRICE_SCALE_LIMIT`] digits after the point. Prices are refused, never
//!   rounded; write the price with fewer digits.
//! - `OverZero`: a ratio given to [`compare_ratios`] is over zero, which has
//!   no value. A caller holds the whole as non-zero before it asks.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

/// Why a text is not a decimal, or why a sum or a comparison cannot be formed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecimalError {
    /// The text is empty.
    #[error("a decimal cannot be empty")]
    Empty,
    /// The text is not plain unsigned digits with an optional decimal point.
    #[error("a decimal is plain digits with at most one decimal point")]
    Invalid,
    /// The value, the sum or the product has more digits than the type holds.
    #[error("a decimal does not fit")]
    Overflow,
    /// A price per token would have more digits after the point than
    /// [`PRICE_SCALE_LIMIT`] allows.
    #[error("a price has too many digits after the point")]
    TooManyDigits,
    /// A ratio to compare is over zero, which has no value.
    #[error("a ratio over zero has no value")]
    OverZero,
}

/// The most digits after the point a price per token may have.
///
/// The module doc gives the reason.
pub const PRICE_SCALE_LIMIT: usize = 26;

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

    /// Moves the point `digits` places to the left, which divides by
    /// `10^digits` exactly. A price per million tokens becomes a price per
    /// token with `scaled_down(6)`.
    ///
    /// The result is normalized, and it is an error when it has more than
    /// [`PRICE_SCALE_LIMIT`] digits after the point.
    pub fn scaled_down(&self, digits: u32) -> Result<Decimal, DecimalError> {
        if self.mantissa == 0 {
            return Ok(Self::zero());
        }
        let digits = usize::try_from(digits).map_err(|_| DecimalError::Overflow)?;
        let scale = self
            .scale
            .checked_add(digits)
            .ok_or(DecimalError::Overflow)?;
        Self::normalized(self.mantissa, scale).within_price_scale()
    }

    /// The value itself when it has at most [`PRICE_SCALE_LIMIT`] digits after
    /// the point, and `TooManyDigits` when it has more. This is the one place
    /// the limit is applied.
    pub(crate) fn within_price_scale(self) -> Result<Decimal, DecimalError> {
        if self.scale > PRICE_SCALE_LIMIT {
            return Err(DecimalError::TooManyDigits);
        }
        Ok(self)
    }

    /// Multiplies by a count of tokens, exactly, and normalizes the product.
    pub fn checked_mul_count(&self, count: u64) -> Result<Decimal, DecimalError> {
        let mantissa = self
            .mantissa
            .checked_mul(u128::from(count))
            .ok_or(DecimalError::Overflow)?;
        Ok(Self::normalized(mantissa, self.scale))
    }

    /// How the two values compare, after lining up their digits as a sum does.
    ///
    /// When the digits do not fit at the larger scale, the integer parts
    /// decide, and only when they are equal are the fractions lined up. It is
    /// an error only when even the fractions do not fit at the larger scale.
    pub fn checked_cmp(&self, other: &Decimal) -> Result<Ordering, DecimalError> {
        let scale = self.scale.max(other.scale);
        if let (Ok(left), Ok(right)) = (self.at_scale(scale), other.at_scale(scale)) {
            return Ok(left.cmp(&right));
        }
        let (left_integer, left_fraction) = self.split();
        let (right_integer, right_fraction) = other.split();
        match left_integer.cmp(&right_integer) {
            Ordering::Equal => {
                let left = left_fraction.at_scale(scale)?;
                let right = right_fraction.at_scale(scale)?;
                Ok(left.cmp(&right))
            }
            unequal => Ok(unequal),
        }
    }

    /// The integer part and the fraction, the fraction at the value's scale.
    /// A scale beyond what the type holds leaves no integer part.
    fn split(&self) -> (u128, Decimal) {
        let unit = u32::try_from(self.scale)
            .ok()
            .and_then(|exponent| 10u128.checked_pow(exponent));
        match unit {
            Some(unit) => (
                self.mantissa / unit,
                Decimal {
                    mantissa: self.mantissa % unit,
                    scale: self.scale,
                },
            ),
            None => (0, self.clone()),
        }
    }
}

/// How `a / b` compares with `c / d`, exactly and without a division into a
/// decimal or a float.
///
/// `b` and `d` are not zero. Each pair is lined up at its own larger scale, as
/// a sum lines up its terms, so the two ratios become two fractions of
/// integers; amounts that add without overflow line up here too. The two
/// fractions are then compared by their continued fractions (Euclid): the
/// integer quotients decide when they differ, and when they are equal the
/// remainders are compared, each over its divisor, by turning both over and
/// swapping their sides. No digit count is ever multiplied by another, so two
/// ratios of costs with twenty digits after the point compare whatever their
/// size.
///
/// # Errors
///
/// - [`DecimalError::OverZero`]: `b` or `d` is zero.
/// - [`DecimalError::Overflow`]: a pair does not fit at its larger scale.
pub fn compare_ratios(
    a: &Decimal,
    b: &Decimal,
    c: &Decimal,
    d: &Decimal,
) -> Result<Ordering, DecimalError> {
    if b.mantissa == 0 || d.mantissa == 0 {
        return Err(DecimalError::OverZero);
    }
    let left = a.scale.max(b.scale);
    let right = c.scale.max(d.scale);
    Ok(compare_fractions(
        a.at_scale(left)?,
        b.at_scale(left)?,
        c.at_scale(right)?,
        d.at_scale(right)?,
    ))
}

/// How `p / q` compares with `r / s`, for `q` and `s` above zero.
///
/// The integer quotients decide when they differ. When they are equal, the
/// remainders `m / q` and `n / s` are what is left to compare, and `m / q` is
/// below `n / s` exactly when `s / n` is below `q / m`: the same question one
/// step down, with smaller divisors, so the loop ends as Euclid's does.
fn compare_fractions(mut p: u128, mut q: u128, mut r: u128, mut s: u128) -> Ordering {
    loop {
        let (left, right) = (p / q, r / s);
        if left != right {
            return left.cmp(&right);
        }
        let (m, n) = (p % q, r % s);
        match (m == 0, n == 0) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            (false, false) => (p, q, r, s) = (s, n, q, m),
        }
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

/// Declares [`Currency`] and [`Currency::ALL`] from one list of variants, so
/// that the list of every currency cannot differ from the enum.
macro_rules! currencies {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {
        /// The currency of a cost.
        ///
        /// A table and every cost computed from it have one, so a sum of costs
        /// cannot mix currencies. [`Currency::ALL`] lists every currency.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Currency {
            $($(#[$meta])* $name),+
        }

        impl Currency {
            /// Every currency, in the order of the declaration.
            pub const ALL: [Currency; [$(Currency::$name),+].len()] =
                [$(Currency::$name),+];
        }
    };
}

currencies! {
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
    fn every_currency_is_listed_once() {
        assert!(!Currency::ALL.is_empty());
        assert!(Currency::ALL.contains(&Currency::Usd));
        for (at, currency) in Currency::ALL.iter().enumerate() {
            assert!(!Currency::ALL[..at].contains(currency), "{currency:?}");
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

    // ---- prices ---------------------------------------------------------

    /// A price with `digits` digits after the point, the last one a 1.
    fn tiny(digits: usize) -> Decimal {
        format!("0.{}1", "0".repeat(digits - 1))
            .parse()
            .expect("valid decimal")
    }

    #[test]
    fn a_price_per_million_tokens_moves_six_places_to_a_price_per_token() {
        let per_token = dec("1.25").scaled_down(6).expect("fits");
        assert_eq!(per_token, dec("0.00000125"));
        assert_eq!(per_token.to_string(), "0.00000125");
    }

    #[test]
    fn moving_the_point_of_a_whole_price_drops_the_zeros_it_leaves() {
        assert_eq!(dec("10").scaled_down(6), Ok(dec("0.00001")));
        assert_eq!(dec("1000000").scaled_down(6), Ok(dec("1")));
    }

    #[test]
    fn a_price_of_zero_stays_the_zero_decimal_with_no_scale_left() {
        assert_eq!(dec("0").scaled_down(6), Ok(Decimal::zero()));
        assert_eq!(dec("0.000").scaled_down(6), Ok(Decimal::zero()));
        assert_eq!(dec("0").scaled_down(u32::MAX), Ok(Decimal::zero()));
    }

    #[test]
    fn a_price_per_token_may_have_26_digits_after_the_point_and_not_27() {
        // 20 digits per million tokens is the most that fits.
        assert_eq!(PRICE_SCALE_LIMIT, 26);
        let at_the_limit = tiny(20).scaled_down(6).expect("fits");
        assert_eq!(at_the_limit, tiny(26));
        assert_eq!(
            tiny(21).scaled_down(6),
            Err(DecimalError::TooManyDigits),
            "21 digits per million tokens are 27 per token"
        );
    }

    #[test]
    fn zeros_that_are_not_kept_do_not_count_toward_the_limit() {
        // 20 digits after the point once the trailing zeros of the text go.
        let text = format!("0.{}1{}", "0".repeat(19), "0".repeat(5));
        assert_eq!(dec(&text).scaled_down(6), Ok(tiny(26)));
    }

    #[test]
    fn moving_the_point_a_huge_number_of_places_is_too_many_digits() {
        assert_eq!(
            dec("1").scaled_down(u32::MAX),
            Err(DecimalError::TooManyDigits)
        );
    }

    #[test]
    fn a_scale_that_cannot_be_added_to_is_an_overflow_not_a_wrapped_scale() {
        let wide = Decimal {
            mantissa: 1,
            scale: usize::MAX,
        };
        assert_eq!(wide.scaled_down(1), Err(DecimalError::Overflow));
    }

    #[test]
    fn a_cost_at_the_price_scale_limit_adds_to_a_cost_with_twelve_integer_digits() {
        let price = tiny(20).scaled_down(6).expect("fits");
        let small = price.checked_mul_count(7).expect("fits");
        let large = dec("999999999999.5");
        let sum = large.checked_add(&small).expect("the sum fits");
        assert_eq!(
            sum.to_string(),
            format!("999999999999.5{}7", "0".repeat(24)),
            "the digits of both terms are kept"
        );
    }

    #[test]
    fn the_limit_is_the_last_scale_at_which_a_twelve_digit_integer_part_still_adds() {
        // The sum is made at the larger scale: 999999999999.5 at 26 digits
        // after the point is about 10^38 and fits; at 27 it is about 10^39 and
        // does not.
        let large = dec("999999999999.5");
        assert!(large.checked_add(&tiny(PRICE_SCALE_LIMIT)).is_ok());
        assert_eq!(
            large.checked_add(&tiny(PRICE_SCALE_LIMIT + 1)),
            Err(DecimalError::Overflow)
        );
    }

    #[test]
    fn a_price_is_within_the_scale_limit_at_26_digits_and_not_at_27() {
        assert_eq!(tiny(26).within_price_scale(), Ok(tiny(26)));
        assert_eq!(
            tiny(27).within_price_scale(),
            Err(DecimalError::TooManyDigits)
        );
        assert_eq!(dec("12").within_price_scale(), Ok(dec("12")));
    }

    #[test]
    fn a_count_of_zero_tokens_costs_the_zero_decimal() {
        let price = dec("1.25").scaled_down(6).expect("fits");
        assert_eq!(price.checked_mul_count(0), Ok(Decimal::zero()));
    }

    #[test]
    fn a_price_of_zero_costs_the_zero_decimal_for_any_count() {
        let free = dec("0").scaled_down(6).expect("fits");
        assert_eq!(free.checked_mul_count(1_000_000), Ok(Decimal::zero()));
        assert_eq!(free.checked_mul_count(u64::MAX), Ok(Decimal::zero()));
    }

    #[test]
    fn a_product_is_exact_and_normalized() {
        // 0.1 per million tokens, 3 tokens.
        let price = dec("0.1").scaled_down(6).expect("fits");
        let cost = price.checked_mul_count(3).expect("fits");
        assert_eq!(cost, dec("0.0000003"));
        assert_eq!(cost.to_string(), "0.0000003");
        // 0.25 per token, 4 tokens: the product ends in zeros that go.
        assert_eq!(dec("0.25").checked_mul_count(4), Ok(dec("1")));
    }

    #[test]
    fn a_product_that_does_not_fit_overflows() {
        let wide = "9".repeat(38).parse::<Decimal>().expect("fits");
        assert_eq!(wide.checked_mul_count(10), Err(DecimalError::Overflow));
        assert!(wide.checked_mul_count(3).is_ok());
    }

    #[test]
    fn values_whose_digits_do_not_line_up_compare_by_their_integer_parts() {
        // 10^30 at the scale 20 of the other would be 10^50 digits long.
        let large = format!("1{}", "0".repeat(30));
        let small = format!("1.{}1", "0".repeat(19));
        assert_eq!(dec(&large).checked_cmp(&dec(&small)), Ok(Ordering::Greater));
        assert_eq!(dec(&small).checked_cmp(&dec(&large)), Ok(Ordering::Less));
    }

    /// A whole number of dollars at scale 20: `whole` and then twenty digits
    /// after the point, the last one `last`.
    fn dollars(whole: u64, last: u8) -> Decimal {
        dec(&format!("{whole}.{}{last}", "0".repeat(19)))
    }

    #[test]
    fn ratios_of_whole_dollars_at_scale_20_compare_without_overflow() {
        // Each digit count is about 10^23; a product of two would be 10^46.
        let a = dollars(1_000, 1);
        let b = dollars(4_000, 3);
        let c = dollars(2_000, 7);
        let d = dollars(5_000, 9);
        // About 1/4 against about 2/5.
        assert_eq!(compare_ratios(&a, &b, &c, &d), Ok(Ordering::Less));
        assert_eq!(compare_ratios(&c, &d, &a, &b), Ok(Ordering::Greater));
        assert_eq!(compare_ratios(&a, &b, &a, &b), Ok(Ordering::Equal));
        // A million dollars over itself and over twice itself.
        let million = dollars(1_000_000, 1);
        let two_million = dollars(2_000_000, 2);
        assert_eq!(
            compare_ratios(&million, &two_million, &dec("1"), &dec("2")),
            Ok(Ordering::Equal)
        );
    }

    #[test]
    fn equal_ratios_at_different_scales_are_equal() {
        assert_eq!(
            compare_ratios(&dec("1"), &dec("4"), &dec("0.25"), &dec("1")),
            Ok(Ordering::Equal)
        );
        assert_eq!(
            compare_ratios(&dec("0.5"), &dec("1.5"), &dec("3"), &dec("9")),
            Ok(Ordering::Equal)
        );
        assert_eq!(
            compare_ratios(&Decimal::zero(), &dec("3"), &Decimal::zero(), &dec("0.7")),
            Ok(Ordering::Equal)
        );
    }

    #[test]
    fn when_the_integer_quotients_tie_the_remainders_decide() {
        // 7/3 and 9/4 are both 2 and a rest: 1/3 against 1/4, so 7/3 is above.
        assert_eq!(
            compare_ratios(&dec("7"), &dec("3"), &dec("9"), &dec("4")),
            Ok(Ordering::Greater)
        );
        // 0.7/0.3 and 0.9/0.4, the same ratios at scale 1.
        assert_eq!(
            compare_ratios(&dec("0.7"), &dec("0.3"), &dec("0.9"), &dec("0.4")),
            Ok(Ordering::Greater)
        );
        // 5/8 and 3/5 tie at 0, the rests turned over (5/3 and 8/5) tie at 1,
        // and so do the next (5/3 and 3/2); the step after decides: 5/8 is
        // above 3/5.
        assert_eq!(
            compare_ratios(&dec("5"), &dec("8"), &dec("3"), &dec("5")),
            Ok(Ordering::Greater)
        );
        assert_eq!(
            compare_ratios(&dec("3"), &dec("5"), &dec("5"), &dec("8")),
            Ok(Ordering::Less)
        );
        // One rest runs out first: 2/1 against 5/2.
        assert_eq!(
            compare_ratios(&dec("2"), &dec("1"), &dec("5"), &dec("2")),
            Ok(Ordering::Less)
        );
    }

    #[test]
    fn a_ratio_over_zero_is_refused() {
        assert_eq!(
            compare_ratios(&dec("1"), &Decimal::zero(), &dec("1"), &dec("2")),
            Err(DecimalError::OverZero)
        );
        assert_eq!(
            compare_ratios(&dec("1"), &dec("2"), &dec("1"), &Decimal::zero()),
            Err(DecimalError::OverZero)
        );
    }

    #[test]
    fn decimals_compare_by_value_whatever_their_scales() {
        assert_eq!(dec("0.1").checked_cmp(&dec("0.10")), Ok(Ordering::Equal));
        assert_eq!(dec("0.1").checked_cmp(&dec("0.09")), Ok(Ordering::Greater));
        assert_eq!(dec("2").checked_cmp(&dec("10.5")), Ok(Ordering::Less));
        assert_eq!(
            Decimal::zero().checked_cmp(&dec("0.0001")),
            Ok(Ordering::Less)
        );
    }
}
