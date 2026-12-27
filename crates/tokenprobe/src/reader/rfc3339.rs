//! Times as text: the one place the calendar is known.
//!
//! The domain carries a time as a count of nanoseconds ([`Timestamp`]) and knows
//! no calendar. A record writes it as text, and this module turns that text into
//! the count, checks that the day exists, and writes a time back. Every part that
//! reads or writes a time uses it, so that the calendar is not known twice.
//!
//! ```text
//! "2026-12-02T03:04:05.678Z" --parse_time--> Timestamp   (nanoseconds since 1970-01-01)
//! Timestamp                  --time_text---> "2026-12-02T03:04:05.678Z"
//! ```
//!
//! Invariants:
//!
//! - The calendar is the proleptic Gregorian one, and a year is four digits, so
//!   a day runs from `0000-01-01` to `9999-12-31` and year 0 is a leap year.
//!   The days between two dates are exact, with no time zone and no leap
//!   second.
//! - A time is `YYYY-MM-DDTHH:MM:SS[.fraction]Z`: UTC only, the fraction of
//!   at most nanoseconds, read whole and never rounded.
//!   Any other shape (a sign, a space, a lowercase letter, an offset, a digit
//!   that is not ASCII) is refused, and so is a day the calendar does not have.
//! - A time that 64 bits of nanoseconds cannot hold (one before 1677-09-21T00:12:44Z
//!   or after 2262-04-11T23:47:16Z, to the second) is refused: it is not read as
//!   another time.
//! - [`time_text`] writes the time in the form [`parse_time`] reads, the
//!   fraction only when there is one, and the two are inverse over every
//!   [`Timestamp`] but the earliest.
//!
//! # Errors
//!
//! [`TimeTextError`] says why a text is not a time. Its message
//! continues a sentence that names the member, as in "`timestamp` is not
//! YYYY-MM-DDTHH:MM:SS[.fraction]Z", and quotes none of the text it refused.
//!
//! - `TimeShape`: the text is not written in the form. Write it as
//!   the message says.
//! - `TimeRange`: the day does not exist, a field is out of its range (a 13th
//!   month, a 24th hour), or the time does not fit 64 bits of nanoseconds.

use crate::reader::domain::time::Timestamp;

/// Why a text is not a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TimeTextError {
    /// The text is not `YYYY-MM-DDTHH:MM:SS[.fraction]Z`.
    #[error("is not YYYY-MM-DDTHH:MM:SS[.fraction]Z")]
    TimeShape,
    /// The text has the form of a time, and the time does not exist or does not
    /// fit.
    #[error("is a time that does not exist, or that 64 bits of nanoseconds cannot hold")]
    TimeRange,
}

/// A cursor over the bytes of a text.
struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    fn new(text: &str) -> Scan<'_> {
        Scan {
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    /// `count` ASCII digits as a number.
    fn digits(&mut self, count: usize) -> Option<i64> {
        let end = self.at.checked_add(count)?;
        let piece = self.bytes.get(self.at..end)?;
        let mut value: i64 = 0;
        for byte in piece {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(*byte - b'0');
        }
        self.at = end;
        Some(value)
    }

    /// Takes `expected` when it is next.
    fn take(&mut self, expected: u8) -> bool {
        if self.bytes.get(self.at) == Some(&expected) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// Takes `expected`, or says the text has the wrong shape.
    fn require(&mut self, expected: u8) -> Option<()> {
        self.take(expected).then_some(())
    }

    fn at_end(&self) -> bool {
        self.at == self.bytes.len()
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// The days from 1970-01-01 to the given day of the proleptic Gregorian
/// calendar (the days-from-civil computation: years are cut into eras of 400,
/// and the year starts in March so that the leap day ends it).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day of the day `days` after 1970-01-01 (the
/// civil-from-days computation, the inverse of [`days_from_civil`]).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The time written `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, the fraction of 1 to 9
/// digits, or why the text is not one.
pub fn parse_time(text: &str) -> Result<Timestamp, TimeTextError> {
    use TimeTextError::{TimeRange, TimeShape};
    let mut scan = Scan::new(text);
    let year = scan.digits(4).ok_or(TimeShape)?;
    scan.require(b'-').ok_or(TimeShape)?;
    let month = scan.digits(2).ok_or(TimeShape)?;
    scan.require(b'-').ok_or(TimeShape)?;
    let day = scan.digits(2).ok_or(TimeShape)?;
    scan.require(b'T').ok_or(TimeShape)?;
    let hour = scan.digits(2).ok_or(TimeShape)?;
    scan.require(b':').ok_or(TimeShape)?;
    let minute = scan.digits(2).ok_or(TimeShape)?;
    scan.require(b':').ok_or(TimeShape)?;
    let second = scan.digits(2).ok_or(TimeShape)?;
    let mut fraction: i64 = 0;
    if scan.take(b'.') {
        let mut places: u32 = 0;
        while let Some(digit) = scan.digits(1) {
            places += 1;
            if places > 9 {
                return Err(TimeShape);
            }
            fraction = fraction * 10 + digit;
        }
        if places == 0 {
            return Err(TimeShape);
        }
        for _ in places..9 {
            fraction *= 10;
        }
    }
    scan.require(b'Z').ok_or(TimeShape)?;
    if !scan.at_end() {
        return Err(TimeShape);
    }
    if !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(TimeRange);
    }
    let seconds = days_from_civil(year, month, day)
        .checked_mul(86_400)
        .and_then(|base| base.checked_add(hour * 3_600 + minute * 60 + second))
        .ok_or(TimeRange)?;
    seconds
        .checked_mul(1_000_000_000)
        .and_then(|nanos| nanos.checked_add(fraction))
        .map(Timestamp::from_unix_nanos)
        .ok_or(TimeRange)
}

/// The time written `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, in UTC, the fraction
/// only when there is one and without its trailing zeros. It cannot fail: a
/// [`Timestamp`] counts 64-bit nanoseconds, which are the years 1677 to 2262.
/// [`parse_time`] reads the text back to the same time, but for the earliest
/// time, whose whole seconds [`parse_time`] does not take.
pub fn time_text(time: Timestamp) -> String {
    let nanos = time.as_unix_nanos();
    let seconds = nanos.div_euclid(1_000_000_000);
    let fraction = nanos.rem_euclid(1_000_000_000);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let of_day = seconds.rem_euclid(86_400);
    let mut text = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        of_day / 3_600,
        of_day % 3_600 / 60,
        of_day % 60
    );
    if fraction != 0 {
        text.push('.');
        text.push_str(format!("{fraction:09}").trim_end_matches('0'));
    }
    text.push('Z');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_in_utc_and_read_back_to_the_same_time() {
        let cases = [
            (0, "1970-01-01T00:00:00Z"),
            (1_700_000_000_000_000_000, "2023-11-14T22:13:20Z"),
            (1_700_000_000_500_000_000, "2023-11-14T22:13:20.5Z"),
            (1_700_000_000_000_000_123, "2023-11-14T22:13:20.000000123Z"),
            (-1, "1969-12-31T23:59:59.999999999Z"),
            (-86_400_000_000_000, "1969-12-31T00:00:00Z"),
            (i64::MAX, "2262-04-11T23:47:16.854775807Z"),
        ];
        for (nanos, text) in cases {
            let time = Timestamp::from_unix_nanos(nanos);
            assert_eq!(time_text(time), text, "{nanos}");
            assert_eq!(parse_time(text), Ok(time), "{text}");
        }
    }

    /// The nanoseconds of a time text.
    fn parse_timestamp(text: &str) -> Result<i64, TimeTextError> {
        parse_time(text).map(|time| time.as_unix_nanos())
    }

    // ---- times -----------------------------------------------------------

    #[test]
    fn the_epoch_is_zero() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Ok(0));
    }

    #[test]
    fn a_leap_day_with_a_fraction_of_one_digit() {
        // 2000-02-29 00:00:00 UTC is 951_782_400 s; noon is 43_200 s later.
        assert_eq!(
            parse_timestamp("2000-02-29T12:00:00.5Z"),
            Ok(951_825_600_500_000_000)
        );
    }

    #[test]
    fn a_time_of_this_era_with_milliseconds() {
        // 2026-12-02 is day 20_789 after the epoch.
        assert_eq!(
            parse_timestamp("2026-12-02T03:04:05.678Z"),
            Ok(1_796_180_645_678_000_000)
        );
    }

    #[test]
    fn a_fraction_of_nine_digits_keeps_every_nanosecond() {
        assert_eq!(
            parse_timestamp("1970-01-01T00:00:01.123456789Z"),
            Ok(1_123_456_789)
        );
    }

    #[test]
    fn the_ends_of_a_century_year_and_of_a_leap_year() {
        assert_eq!(
            parse_timestamp("1999-12-31T23:59:59Z"),
            Ok(946_684_799_000_000_000)
        );
        assert_eq!(
            parse_timestamp("2000-01-01T00:00:00Z"),
            Ok(946_684_800_000_000_000)
        );
        assert_eq!(
            parse_timestamp("2024-02-29T23:59:59Z"),
            Ok(1_709_251_199_000_000_000)
        );
        assert_eq!(
            parse_timestamp("2024-03-01T00:00:00Z"),
            Ok(1_709_251_200_000_000_000)
        );
    }

    #[test]
    fn the_29th_of_february_exists_only_in_leap_years() {
        assert!(parse_timestamp("2000-02-29T00:00:00Z").is_ok());
        assert!(parse_timestamp("2024-02-29T00:00:00Z").is_ok());
        assert!(parse_timestamp("2100-02-29T00:00:00Z").is_err());
        assert!(parse_timestamp("2023-02-29T00:00:00Z").is_err());
    }

    #[test]
    fn days_run_to_the_end_of_their_month() {
        assert!(parse_timestamp("2026-04-30T00:00:00Z").is_ok());
        assert!(parse_timestamp("2026-04-31T00:00:00Z").is_err());
        assert!(parse_timestamp("2026-12-31T23:59:59Z").is_ok());
        assert!(parse_timestamp("2026-01-00T00:00:00Z").is_err());
    }

    #[test]
    fn texts_of_another_shape_are_refused() {
        for text in [
            "",
            "2026-12-02",
            "2026-12-02T03:04:05",
            "2026-12-02T03:04:05+09:00",
            "2026-12-02 03:04:05Z",
            "2026-12-02t03:04:05z",
            "2026-12-02T03:04:05.Z",
            "2026-12-02T03:04:05.1234567890Z",
            "2026-12-02T03:04:05Zx",
            "2026-12-02T03:04:05ZZ",
            "26-12-02T03:04:05Z",
            "2026-1-2T3:4:5Z",
            "２０２６-12-02T03:04:05Z",
            "+026-12-02T03:04:05Z",
            "2026-12-02T03:04:05.5.5Z",
        ] {
            assert!(parse_timestamp(text).is_err(), "{text:?} is refused");
        }
    }

    #[test]
    fn values_out_of_range_are_refused() {
        for text in [
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-12-02T24:00:00Z",
            "2026-12-02T03:60:00Z",
            "2026-12-02T03:04:60Z",
        ] {
            assert!(parse_timestamp(text).is_err(), "{text:?} is refused");
        }
    }

    #[test]
    fn a_time_too_far_from_1970_for_64_bits_is_refused() {
        assert!(parse_timestamp("9999-12-31T23:59:59Z").is_err());
        assert!(parse_timestamp("0001-01-01T00:00:00Z").is_err());
    }

    #[test]
    fn a_time_that_is_refused_says_why_in_words_that_continue_a_sentence() {
        assert_eq!(
            parse_time("2026-12-02").expect_err("a shape").to_string(),
            "is not YYYY-MM-DDTHH:MM:SS[.fraction]Z"
        );
        assert_eq!(
            parse_time("2026-13-01T00:00:00Z")
                .expect_err("a range")
                .to_string(),
            "is a time that does not exist, or that 64 bits of nanoseconds cannot hold"
        );
        assert_eq!(
            parse_time("2026-12-02T03:04:05+09:00"),
            Err(TimeTextError::TimeShape)
        );
        assert_eq!(
            parse_time("9999-12-31T23:59:59Z"),
            Err(TimeTextError::TimeRange)
        );
    }

    // ---- dates ----------------------------------------------------------------
}
