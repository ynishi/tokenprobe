//! The price table as a file: what a user writes, read into the domain's
//! [`PriceTable`].
//!
//! A price table is a definition the user writes, not a fact received (TERM-19,
//! ADR-45). tokenprobe holds the shape of the file and its checks and ships no
//! price. [`read`] reads the file given to `--prices`, checks every member, and
//! makes the table the domain prices with; one table is used by one run
//! (ADR-46).
//!
//! ```text
//! file bytes ──┬─ SHA-256 ──────────────────────────────────────────┐
//!              │                                                     v
//!              └─ serde_json ──> DTO ──(checked, in file order)──> PriceTable { TableRef, entries }
//!                    │                  │
//!                    │                  ├─ currency, unit, version, date ──> the table's reference
//!                    │                  ├─ per entry: model, period, prices
//!                    │                  │              (a price: text ──Decimal──> per million tokens
//!                    │                  │               ──scaled_down(6)──> per token)
//!                    │                  └─ PriceTable::new: at least one entry, no overlap
//!                    └─ not JSON, not an object (the table, an entry), an unknown, a
//!                       missing or a repeated member, a wrong type,
//!                       another `v`, another `unit` or `currency`
//!                               \_____ PriceFileError
//! ```
//!
//! # File format, version 1
//!
//! A file is one UTF-8 JSON object. The example is made up, and the prices in it
//! are not those of any provider:
//!
//! ```text
//! {
//!   "v": 1,
//!   "version": "example-2026-12",
//!   "date": "2026-12-01",
//!   "currency": "usd",
//!   "unit": "per_million_tokens",
//!   "prices": [
//!     { "model": "example-model-small",
//!       "from": "2026-01-01T00:00:00Z", "until": "2026-07-01T00:00:00Z",
//!       "input": "1.25", "output": "5", "cache_read": "0.125",
//!       "cache_write_5m": "1.5", "cache_write_1h": "2.5" },
//!     { "model": "example-model-small",
//!       "from": "2026-07-01T00:00:00Z",
//!       "input": "1", "output": "4", "cache_read": "0.1",
//!       "cache_write_5m": "1.25", "cache_write_1h": "2" }
//!   ]
//! }
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the format, 1; a file of another version is refused, never guessed at |
//! | `version` | the name the user gives this writing of the table, to tell a corrected writing from the one before it (ADR-46); the rules of an id: not empty, at most 256 bytes, no control character |
//! | `date` | the day the table was written, `YYYY-MM-DD`, a day the calendar has |
//! | `currency` | the currency of every price, `usd` |
//! | `unit` | what a price is for, `per_million_tokens`; it is written so that the day the unit changes, an old file is not read as the new unit |
//! | `prices` | the entries, one or more, in any order |
//!
//! An entry has these members, all but `until` required:
//!
//! | member | meaning |
//! |--------|---------|
//! | `model` | the model's name, as the ledger records it; it matches a call's model when the two are equal |
//! | `from` | the first moment the prices are in effect, RFC 3339 in UTC (`Z`) |
//! | `until` | the first moment they are not; without it, or with `null`, the prices have no end. The period is `[from, until)` and `from` is before `until` |
//! | `input` | the price of 1,000,000 input tokens, which do not count cache reads and writes |
//! | `output` | the same for output tokens |
//! | `cache_read` | the same for cache reads |
//! | `cache_write_5m` | the same for cache writes that live five minutes |
//! | `cache_write_1h` | the same for cache writes that live one hour |
//!
//! A change of price over time is written as entries of one model with periods
//! that do not overlap, as in the example. A price of `"0"` is a price: the
//! tokens are free, which is not the same as no entry.
//!
//! # Invariants
//!
//! - A price is a JSON string of plain digits with at most one decimal point,
//!   and never passes through a float. A JSON number, a sign, an exponent, an
//!   empty string and a thousands separator are refused. A price has at most 20
//!   digits after the point (trailing zeros are not counted): it is moved six
//!   places to be a price per token, and the domain keeps the digits of a price
//!   per token to the limit stated in [`crate::domain::cost`]. It is refused,
//!   never rounded (ADR-49).
//! - The table and each entry are read from a JSON object only, never by
//!   position from an array: an array of the right length would otherwise give
//!   a price to the wrong member. Every object refuses a member it does not
//!   list and a member written twice, so a misspelt, an added or a repeated
//!   member is reported and not dropped or overwritten.
//! - A table is read whole or not at all. The first thing wrong is the error,
//!   and no entry is used from a table that has one: leaving the entries that
//!   are wrong out would price their calls as unpriced for a reason the output
//!   could not give.
//! - The table's reference carries the SHA-256 of the file's bytes exactly as
//!   they were read, so two files with one version name are told apart
//!   (ADR-47). The same bytes give the same digest, and a change to any byte
//!   changes it.
//! - This module checks the shape and the values of the file. What a table must
//!   be for the domain (an entry at least, no overlap, a period that starts
//!   before it ends, a price within the digits a price may have) is the
//!   domain's, and its errors are written here as this module's own.
//!
//! # Errors
//!
//! [`PriceFileError`] says what is wrong with the file, and where. The member is
//! named as the file writes it: `prices[2].input` is the member `input` of the
//! third entry, the entries being counted from 0. The file's own text may be
//! quoted, and is the user's own; nothing else is read.
//!
//! - `Io`: the file cannot be read (it does not exist, or the permissions refuse
//!   it). Check the path given to `--prices`.
//! - `Format`: the file is not JSON, the table or an entry is not an object, an
//!   object lacks a member, has one it does not know or has one twice, a member
//!   is of another type, the file is of another `v`, or its
//!   `unit` or `currency` is not one this reader knows. The reason says which,
//!   with the line and the column where serde finds it.
//! - `Price`: a price is not a decimal in a string (a JSON number, a sign, an
//!   exponent, an empty string), or has more than 20 digits after the point.
//!   Write it as plain digits in a string.
//! - `Id`: `version` or `model` is empty, longer than 256 bytes or has a control
//!   character.
//! - `Time`: `date` is not a day the calendar has, or `from` or `until` is not a
//!   time in UTC written `YYYY-MM-DDTHH:MM:SS[.fraction]Z`.
//! - `Period`: an entry's `from` is not before its `until`.
//! - `Table`: there is no entry, or two entries of one model are in effect at the
//!   same moment. End the earlier period where the later one starts.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::IgnoredAny;
use sha2::{Digest, Sha256};

use crate::domain::cost::{Currency, Decimal, DecimalError, PRICE_SCALE_LIMIT};
use crate::domain::ids::{IdError, ModelId};
use crate::domain::price::{
    ModelPrices, Period, PeriodError, PriceEntry, PriceTable, PriceTableError, TableDigest,
    TableRef, TableVersion,
};
use crate::domain::time::Timestamp;
use crate::infra::object::Obj;
use crate::infra::rfc3339::{TimeTextError, parse_date, parse_time};
use crate::infra::wire_names;

/// The version of the format this module reads.
const VERSION: u64 = 1;

/// The one unit a price is written in.
const UNIT: &str = "per_million_tokens";

/// How far the point moves from a price per million tokens to a price per token.
const PER_MILLION_DIGITS: u32 = 6;

/// The most digits after the point a price per million tokens may have: what a
/// price per token may have, less the places the point moves.
const FRACTION_DIGITS: usize = PRICE_SCALE_LIMIT - PER_MILLION_DIGITS as usize;

/// What is wrong with a price file, and where.
#[derive(Debug, thiserror::Error)]
pub enum PriceFileError {
    /// The file cannot be read.
    #[error("the price table {} cannot be read", .path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The file is not a price table of the form this reader reads.
    #[error("the price table {} has the wrong form: {reason}", .path.display())]
    Format {
        /// The file.
        path: PathBuf,
        /// What is wrong, with where.
        reason: String,
    },
    /// A price is not one.
    #[error("`prices[{index}].{field}` of the price table {} is not a price", .path.display())]
    Price {
        /// The file.
        path: PathBuf,
        /// The entry, counted from 0.
        index: usize,
        /// The member.
        field: &'static str,
        /// Why.
        #[source]
        source: PriceValueError,
    },
    /// A name is not one the ledger accepts.
    #[error("`{}` of the price table {} is not a name the ledger accepts", place(.index, .field), .path.display())]
    Id {
        /// The file.
        path: PathBuf,
        /// The entry, counted from 0, or `None` for a member of the table.
        index: Option<usize>,
        /// The member.
        field: &'static str,
        /// Why.
        #[source]
        source: IdError,
    },
    /// A date or a time is not one.
    #[error("`{}` of the price table {} {reason}", place(.index, .field), .path.display())]
    Time {
        /// The file.
        path: PathBuf,
        /// The entry, counted from 0, or `None` for a member of the table.
        index: Option<usize>,
        /// The member.
        field: &'static str,
        /// Why; the words continue the sentence that names the member.
        reason: TimeTextError,
    },
    /// An entry's period does not start before it ends.
    #[error("`prices[{index}]` of the price table {} is not a period", .path.display())]
    Period {
        /// The file.
        path: PathBuf,
        /// The entry, counted from 0.
        index: usize,
        /// Why.
        #[source]
        source: PeriodError,
    },
    /// The entries do not make a table.
    #[error("the entries of the price table {} do not make a table", .path.display())]
    Table {
        /// The file.
        path: PathBuf,
        /// Why; an overlap names the model and the two entries.
        #[source]
        source: PriceTableError,
    },
}

/// Why a text is not a price.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PriceValueError {
    /// The member is not a JSON string.
    #[error("a price is written as a string such as \"1.25\", not as a number or anything else")]
    NotAString,
    /// The text has more digits after the point than a price may have.
    #[error(
        "a price per million tokens has at most {} digits after the point",
        FRACTION_DIGITS
    )]
    TooManyDigits,
    /// The text is not a decimal.
    #[error(transparent)]
    Decimal(DecimalError),
}

/// Where a member is, as the file writes it: `prices[2].input` or `date`.
fn place(index: &Option<usize>, field: &str) -> String {
    match index {
        Some(index) => format!("prices[{index}].{field}"),
        None => field.to_owned(),
    }
}

/// Reads the price table in the file at `path`.
///
/// The table's reference carries the SHA-256 of the file's bytes. A table with
/// anything wrong in it is not read in part: the first thing wrong is the
/// error, as the module doc lists.
pub fn read(path: &Path) -> Result<PriceTable, PriceFileError> {
    let bytes = fs::read(path).map_err(|source| PriceFileError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    table_of(path, &bytes)
}

// ---- the shape of the file --------------------------------------------------

/// Reads only the version member, whatever else the file holds, so that a file
/// of another version is reported as such and not as whatever its members would
/// fail to match.
#[derive(Deserialize)]
struct VersionProbe {
    v: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TableDto {
    // Checked first, through `VersionProbe`; named here so that it is a member
    // this object knows.
    #[serde(rename = "v")]
    _v: u64,
    version: String,
    date: String,
    currency: String,
    unit: String,
    prices: Vec<Obj<EntryDto>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryDto {
    model: String,
    from: String,
    until: Option<String>,
    input: PriceText,
    output: PriceText,
    cache_read: PriceText,
    cache_write_5m: PriceText,
    cache_write_1h: PriceText,
}

/// A price as the file has it: a string, or something else that is kept as a
/// refusal, so that the error can name the entry and the member and not only a
/// line.
enum PriceText {
    Text(String),
    NotText,
}

impl<'de> Deserialize<'de> for PriceText {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Other(IgnoredAny),
        }
        Ok(match Raw::deserialize(deserializer)? {
            Raw::Text(text) => PriceText::Text(text),
            Raw::Other(_) => PriceText::NotText,
        })
    }
}

// ---- the mapping to the domain ------------------------------------------------

/// The currency written as `text`. Every currency is named by
/// [`wire_names::currency`], so a currency added to the domain is listed here
/// and not named a second time.
fn currency_named(text: &str) -> Option<Currency> {
    Currency::ALL
        .into_iter()
        .find(|currency| wire_names::currency(*currency) == text)
}

/// The currencies a table may be in, as the file writes them: `"usd"`, or
/// `"usd" or "eur"`.
fn currencies_named() -> String {
    Currency::ALL
        .map(|currency| format!("\"{}\"", wire_names::currency(currency)))
        .join(" or ")
}

fn table_of(path: &Path, bytes: &[u8]) -> Result<PriceTable, PriceFileError> {
    let refused = |reason: String| PriceFileError::Format {
        path: path.to_path_buf(),
        reason,
    };
    let Obj(probe): Obj<VersionProbe> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    if probe.v != VERSION {
        return Err(refused(format!(
            "`v` is {}, and this reader reads only {VERSION}",
            probe.v
        )));
    }
    let Obj(dto): Obj<TableDto> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    if dto.unit != UNIT {
        return Err(refused(format!(
            "`unit` is not \"{UNIT}\", the only unit this reader knows"
        )));
    }
    let Some(currency) = currency_named(&dto.currency) else {
        return Err(refused(format!(
            "`currency` is not one this reader knows; it knows {}",
            currencies_named()
        )));
    };
    let version =
        TableVersion::try_from(dto.version.as_str()).map_err(|source| PriceFileError::Id {
            path: path.to_path_buf(),
            index: None,
            field: "version",
            source,
        })?;
    let date = parse_date(&dto.date).map_err(|reason| PriceFileError::Time {
        path: path.to_path_buf(),
        index: None,
        field: "date",
        reason,
    })?;
    let mut entries = Vec::with_capacity(dto.prices.len());
    for (index, Obj(row)) in dto.prices.iter().enumerate() {
        entries.push(entry_of(path, index, row)?);
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    let reference = TableRef::new(version, date, currency, TableDigest::from_sha256(&digest));
    PriceTable::new(reference, entries).map_err(|source| PriceFileError::Table {
        path: path.to_path_buf(),
        source,
    })
}

fn entry_of(path: &Path, index: usize, row: &EntryDto) -> Result<PriceEntry, PriceFileError> {
    let model = ModelId::try_from(row.model.as_str()).map_err(|source| PriceFileError::Id {
        path: path.to_path_buf(),
        index: Some(index),
        field: "model",
        source,
    })?;
    let from = time_of(path, index, "from", &row.from)?;
    let until = row
        .until
        .as_deref()
        .map(|text| time_of(path, index, "until", text))
        .transpose()?;
    let period = Period::new(from, until).map_err(|source| PriceFileError::Period {
        path: path.to_path_buf(),
        index,
        source,
    })?;
    let price = |field: &'static str, text: &PriceText| price_of(path, index, field, text);
    let prices = ModelPrices::new(
        price("input", &row.input)?,
        price("output", &row.output)?,
        price("cache_read", &row.cache_read)?,
        price("cache_write_5m", &row.cache_write_5m)?,
        price("cache_write_1h", &row.cache_write_1h)?,
    )
    .map_err(|source| PriceFileError::Price {
        path: path.to_path_buf(),
        index,
        // Every price is checked against the limit as it is moved, so this is
        // not reached; if it were, no one member would be the one.
        field: "input, output, cache_read, cache_write_5m or cache_write_1h",
        source: price_error(source),
    })?;
    Ok(PriceEntry::new(model, period, prices))
}

fn time_of(
    path: &Path,
    index: usize,
    field: &'static str,
    text: &str,
) -> Result<Timestamp, PriceFileError> {
    parse_time(text).map_err(|reason| PriceFileError::Time {
        path: path.to_path_buf(),
        index: Some(index),
        field,
        reason,
    })
}

/// The domain's error about a price, as the file's reader says it.
fn price_error(error: DecimalError) -> PriceValueError {
    match error {
        DecimalError::TooManyDigits => PriceValueError::TooManyDigits,
        other => PriceValueError::Decimal(other),
    }
}

/// A price per million tokens in the file, as a price per token.
fn price_of(
    path: &Path,
    index: usize,
    field: &'static str,
    text: &PriceText,
) -> Result<Decimal, PriceFileError> {
    let failed = |source: PriceValueError| PriceFileError::Price {
        path: path.to_path_buf(),
        index,
        field,
        source,
    };
    let PriceText::Text(text) = text else {
        return Err(failed(PriceValueError::NotAString));
    };
    let per_million: Decimal = text
        .parse()
        .map_err(|error| failed(PriceValueError::Decimal(error)))?;
    per_million
        .scaled_down(PER_MILLION_DIGITS)
        .map_err(|error| failed(price_error(error)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::price::TableDate;

    /// The example of the module doc, with one more entry for another model.
    const BASE: &str = r#"{
  "v": 1,
  "version": "example-2026-12",
  "date": "2026-12-01",
  "currency": "usd",
  "unit": "per_million_tokens",
  "prices": [
    {
      "model": "example-model-small",
      "from": "2026-01-01T00:00:00Z",
      "until": "2026-07-01T00:00:00Z",
      "input": "1.25",
      "output": "5",
      "cache_read": "0.125",
      "cache_write_5m": "1.5",
      "cache_write_1h": "2.5"
    },
    {
      "model": "example-model-small",
      "from": "2026-07-01T00:00:00Z",
      "input": "1",
      "output": "4",
      "cache_read": "0.1",
      "cache_write_5m": "1.25",
      "cache_write_1h": "2"
    },
    {
      "model": "example-model-large",
      "from": "2026-01-01T00:00:00Z",
      "input": "10",
      "output": "40",
      "cache_read": "1",
      "cache_write_5m": "12.5",
      "cache_write_1h": "20"
    }
  ]
}"#;

    /// `BASE` with its first `from` text replaced by `to`.
    fn with(from: &str, to: &str) -> String {
        assert!(BASE.contains(from), "{from:?} is not in the base table");
        BASE.replacen(from, to, 1)
    }

    fn read_text(text: &str) -> Result<PriceTable, PriceFileError> {
        table_of(Path::new("prices.json"), text.as_bytes())
    }

    fn dec(text: &str) -> Decimal {
        text.parse().expect("valid decimal")
    }

    fn at(text: &str) -> Timestamp {
        parse_time(text).expect("a time")
    }

    fn message(error: &PriceFileError) -> String {
        use std::error::Error;
        let mut line = error.to_string();
        let mut next = error.source();
        while let Some(source) = next {
            line.push_str(": ");
            line.push_str(&source.to_string());
            next = source.source();
        }
        line
    }

    // ---- a table that is right --------------------------------------------------

    #[test]
    fn the_example_is_read_into_a_table_with_its_reference_and_entries() {
        let table = read_text(BASE).expect("a table");
        let reference = table.reference();
        assert_eq!(reference.version().as_str(), "example-2026-12");
        assert_eq!(reference.date().days_since_epoch(), 20_788);
        assert_eq!(reference.currency(), Currency::Usd);
        let entries = table.entries();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].model().as_str(), "example-model-small");
        assert_eq!(entries[1].model().as_str(), "example-model-small");
        assert_eq!(entries[2].model().as_str(), "example-model-large");
        assert_eq!(entries[0].period().from(), at("2026-01-01T00:00:00Z"));
        assert_eq!(
            entries[0].period().until(),
            Some(at("2026-07-01T00:00:00Z"))
        );
        assert_eq!(entries[1].period().from(), at("2026-07-01T00:00:00Z"));
        assert_eq!(entries[1].period().until(), None);
        assert_eq!(entries[2].period().until(), None);
    }

    #[test]
    fn a_price_per_million_tokens_is_kept_as_a_price_per_token_by_moving_the_point() {
        let table = read_text(BASE).expect("a table");
        let first = table.entries()[0].prices();
        assert_eq!(first.input(), &dec("0.00000125"));
        assert_eq!(first.output(), &dec("0.000005"));
        assert_eq!(first.cache_read(), &dec("0.000000125"));
        assert_eq!(first.cache_write_five_minutes(), &dec("0.0000015"));
        assert_eq!(first.cache_write_one_hour(), &dec("0.0000025"));
        let large = table.entries()[2].prices();
        assert_eq!(large.input(), &dec("0.00001"));
        assert_eq!(large.cache_write_one_hour(), &dec("0.00002"));
    }

    #[test]
    fn a_price_of_zero_is_a_price_and_has_no_scale_left_over() {
        let table = read_text(&with(r#""input": "1.25""#, r#""input": "0.000""#)).expect("a table");
        assert_eq!(table.entries()[0].prices().input(), &Decimal::zero());
    }

    #[test]
    fn a_price_with_20_digits_after_the_point_is_taken_and_one_with_21_is_refused() {
        let twenty = "0.12345678901234567891";
        let table = read_text(&with(
            r#""input": "1.25""#,
            &format!(r#""input": "{twenty}""#),
        ))
        .expect("a table");
        assert_eq!(
            table.entries()[0].prices().input(),
            &dec("0.00000012345678901234567891")
        );
        let refused = read_text(&with(
            r#""input": "1.25""#,
            r#""input": "0.123456789012345678901""#,
        ))
        .expect_err("21 digits");
        assert!(
            matches!(
                refused,
                PriceFileError::Price {
                    index: 0,
                    field: "input",
                    source: PriceValueError::TooManyDigits,
                    ..
                }
            ),
            "{refused:?}"
        );
        assert!(
            message(&refused).ends_with("at most 20 digits after the point"),
            "{}",
            message(&refused)
        );
    }

    #[test]
    fn zeros_after_the_last_digit_are_not_digits_of_the_price() {
        let table = read_text(&with(
            r#""input": "1.25""#,
            r#""input": "1.250000000000000000000000""#,
        ))
        .expect("a table");
        assert_eq!(table.entries()[0].prices().input(), &dec("0.00000125"));
    }

    #[test]
    fn the_order_of_the_members_does_not_matter() {
        let reordered = r#"{"prices":[{"cache_write_1h":"2","cache_write_5m":"1","cache_read":"1",
            "output":"1","input":"1","from":"2026-01-01T00:00:00Z","model":"example-model-small"}],
            "unit":"per_million_tokens","currency":"usd","date":"2026-12-01","version":"x","v":1}"#;
        assert!(read_text(reordered).is_ok());
    }

    // ---- the digest ---------------------------------------------------------------

    #[test]
    fn the_digest_is_the_sha256_of_the_bytes_of_the_file() {
        let table = read_text(BASE).expect("a table");
        let expected: [u8; 32] = Sha256::digest(BASE.as_bytes()).into();
        assert_eq!(table.reference().digest().as_bytes(), &expected);
    }

    #[test]
    fn the_same_bytes_give_the_same_digest_and_another_byte_gives_another() {
        let first = read_text(BASE).expect("a table");
        let again = read_text(BASE).expect("a table");
        assert_eq!(first.reference(), again.reference());
        // One more space, which changes no value of the table.
        let spaced = BASE.replacen("\"v\": 1", "\"v\":  1", 1);
        let other = read_text(&spaced).expect("a table");
        assert_eq!(first.entries(), other.entries());
        assert_eq!(first.reference().version(), other.reference().version());
        assert_ne!(first.reference().digest(), other.reference().digest());
        assert_ne!(first.reference(), other.reference());
    }

    // ---- a file that cannot be read ------------------------------------------------

    #[test]
    fn a_file_that_does_not_exist_is_an_io_error_that_names_the_file() {
        let missing = Path::new("this-price-table-does-not-exist.json");
        let error = read(missing).expect_err("no such file");
        assert!(
            matches!(&error, PriceFileError::Io { path, .. } if path == missing),
            "{error:?}"
        );
        assert!(
            message(&error).starts_with(
                "the price table this-price-table-does-not-exist.json cannot be read: "
            ),
            "{}",
            message(&error)
        );
    }

    // ---- a file of the wrong form -----------------------------------------------------

    fn format_reason(text: &str) -> String {
        match read_text(text).expect_err("a refusal") {
            PriceFileError::Format { reason, .. } => reason,
            other => panic!("not a format error: {other:?}"),
        }
    }

    #[test]
    fn a_file_that_is_not_json_or_not_an_object_has_the_wrong_form() {
        for text in ["", "not json", "[1, 2]", "42", "null", "{"] {
            let error = read_text(text).expect_err("refused");
            assert!(
                matches!(error, PriceFileError::Format { .. }),
                "{text:?}: {error:?}"
            );
        }
    }

    #[test]
    fn a_member_the_format_does_not_list_is_refused_wherever_it_is() {
        let at_the_top = with(r#""unit":"#, r#""extra": 1, "unit":"#);
        assert!(format_reason(&at_the_top).contains("extra"));
        let in_an_entry = with(
            r#""model": "example-model-large","#,
            r#""model": "example-model-large", "note": "x","#,
        );
        let reason = format_reason(&in_an_entry);
        assert!(reason.contains("note"), "{reason}");
        assert!(reason.contains("line"), "{reason}");
    }

    #[test]
    fn a_member_that_is_missing_is_named() {
        let reason = format_reason(&with("  \"currency\": \"usd\",\n", ""));
        assert!(reason.contains("currency"), "{reason}");
        let reason = format_reason(&with("      \"cache_read\": \"1\",\n", ""));
        assert!(reason.contains("cache_read"), "{reason}");
        let reason = format_reason(&with("  \"v\": 1,\n", ""));
        assert!(reason.contains("`v`"), "{reason}");
    }

    #[test]
    fn a_version_other_than_1_is_refused_whatever_else_is_in_the_file() {
        let reason = format_reason(&with(r#""v": 1"#, r#""v": 2"#));
        assert!(reason.contains("`v` is 2"), "{reason}");
        // A later version may have other members: the version is what is said.
        let later = r#"{"v": 2, "something": "new"}"#;
        assert!(format_reason(later).contains("`v` is 2"));
        // A version that is not a whole number is a wrong form too.
        let error = read_text(&with(r#""v": 1"#, r#""v": "1""#)).expect_err("refused");
        assert!(matches!(error, PriceFileError::Format { .. }), "{error:?}");
    }

    #[test]
    fn a_unit_or_a_currency_that_is_not_known_is_refused() {
        let reason = format_reason(&with(r#""per_million_tokens""#, r#""per_token""#));
        assert!(reason.contains("`unit`"), "{reason}");
        assert!(reason.contains("per_million_tokens"), "{reason}");
        let reason = format_reason(&with(r#""usd""#, r#""eur""#));
        assert!(reason.contains("`currency`"), "{reason}");
        assert!(reason.contains("usd"), "{reason}");
        // Upper case is another name.
        assert!(format_reason(&with(r#""usd""#, r#""USD""#)).contains("`currency`"));
    }

    #[test]
    fn the_table_and_each_entry_are_read_from_an_object_and_never_by_position() {
        // A table as an array in the order of the members, the entries as
        // arrays in the order of theirs: every value is the right one for its
        // place, and none is read.
        let table_array = r#"[1, "x", "2026-12-01", "usd", "per_million_tokens", []]"#;
        assert!(format_reason(table_array).contains("a JSON object"));
        let entry_array = r#"{"v":1,"version":"x","date":"2026-12-01","currency":"usd",
            "unit":"per_million_tokens","prices":[
            ["example-model-small","2026-01-01T00:00:00Z",null,"1","1","1","1","1"]]}"#;
        let reason = format_reason(entry_array);
        assert!(reason.contains("a JSON object"), "{reason}");
        // The same entry as an object is read.
        let entry_object = entry_array
            .replace(
                r#"["example-model-small","2026-01-01T00:00:00Z",null,"1","1","1","1","1"]"#,
                r#"{"model":"example-model-small","from":"2026-01-01T00:00:00Z","until":null,
                    "input":"1","output":"1","cache_read":"1","cache_write_5m":"1","cache_write_1h":"1"}"#,
            );
        let table = read_text(&entry_object).expect("a table");
        assert_eq!(table.entries()[0].period().until(), None);
        // A version written as an array is not a version either.
        assert!(format_reason(r#"[1]"#).contains("a JSON object"));
        assert!(format_reason(r#"[1, 2]"#).contains("a JSON object"));
    }

    #[test]
    fn a_member_written_twice_is_refused_at_every_level() {
        let twice_in_the_table = with(
            r#""date": "2026-12-01","#,
            r#""date": "2026-12-01", "date": "2026-12-02","#,
        );
        let reason = format_reason(&twice_in_the_table);
        assert!(reason.contains("duplicate field `date`"), "{reason}");
        let twice_in_an_entry = with(
            r#""model": "example-model-large","#,
            r#""model": "example-model-large", "model": "example-model-small","#,
        );
        let reason = format_reason(&twice_in_an_entry);
        assert!(reason.contains("duplicate field `model`"), "{reason}");
        let twice_the_version = with(r#""v": 1,"#, r#""v": 1, "v": 1,"#);
        let reason = format_reason(&twice_the_version);
        assert!(reason.contains("duplicate field `v`"), "{reason}");
    }

    #[test]
    fn an_end_of_null_is_no_end() {
        let table = read_text(&with(
            r#""until": "2026-07-01T00:00:00Z""#,
            r#""until": null"#,
        ));
        // The first entry then has no end, and meets the second: an overlap.
        assert!(matches!(
            table,
            Err(PriceFileError::Table {
                source: PriceTableError::Overlap { .. },
                ..
            })
        ));
    }

    #[test]
    fn every_currency_the_reader_knows_is_found_by_its_name() {
        for currency in Currency::ALL {
            assert_eq!(
                currency_named(wire_names::currency(currency)),
                Some(currency)
            );
        }
        assert_eq!(currency_named("usd "), None);
        assert!(currencies_named().contains("\"usd\""));
        let reason = format_reason(&with(r#""usd""#, r#""eur""#));
        assert!(reason.contains(&currencies_named()), "{reason}");
    }

    #[test]
    fn a_member_of_another_type_is_refused() {
        for (from, to) in [
            (r#""version": "example-2026-12""#, r#""version": 7"#),
            (r#""model": "example-model-large""#, r#""model": ["a"]"#),
            (r#""prices": ["#, r#""prices": {"a": 1}, "x": ["#),
        ] {
            let error = read_text(&with(from, to)).expect_err("refused");
            assert!(
                matches!(error, PriceFileError::Format { .. }),
                "{to:?}: {error:?}"
            );
        }
    }

    // ---- prices that are not prices -------------------------------------------------------

    fn price_error_of(from: &str, to: &str) -> (usize, &'static str, PriceValueError) {
        match read_text(&with(from, to)).expect_err("a refusal") {
            PriceFileError::Price {
                index,
                field,
                source,
                ..
            } => (index, field, source),
            other => panic!("not a price error: {other:?}"),
        }
    }

    #[test]
    fn a_price_written_as_a_json_number_is_refused_and_names_the_entry_and_the_member() {
        assert_eq!(
            price_error_of(r#""input": "1.25""#, r#""input": 1.25"#),
            (0, "input", PriceValueError::NotAString)
        );
        assert_eq!(
            price_error_of(r#""output": "5""#, r#""output": 5"#),
            (0, "output", PriceValueError::NotAString)
        );
        assert_eq!(
            price_error_of(r#""output": "40""#, r#""output": 4e1"#),
            (2, "output", PriceValueError::NotAString)
        );
        for other in ["null", "true", "[]", "{}"] {
            assert_eq!(
                price_error_of(
                    r#""cache_read": "0.1""#,
                    &format!(r#""cache_read": {other}"#)
                ),
                (1, "cache_read", PriceValueError::NotAString),
                "{other}"
            );
        }
    }

    #[test]
    fn a_price_that_is_negative_in_an_exponent_empty_or_otherwise_not_plain_is_refused() {
        for (text, error) in [
            ("-1", DecimalError::Invalid),
            ("+1", DecimalError::Invalid),
            ("1e3", DecimalError::Invalid),
            ("1E3", DecimalError::Invalid),
            ("1,000", DecimalError::Invalid),
            (" 1", DecimalError::Invalid),
            (".5", DecimalError::Invalid),
            ("5.", DecimalError::Invalid),
            ("1.2.3", DecimalError::Invalid),
            ("0x10", DecimalError::Invalid),
            ("", DecimalError::Empty),
        ] {
            assert_eq!(
                price_error_of(
                    r#""cache_write_1h": "2.5""#,
                    &format!(r#""cache_write_1h": "{text}""#)
                ),
                (0, "cache_write_1h", PriceValueError::Decimal(error)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_price_with_more_digits_than_a_decimal_holds_is_refused() {
        let long = "9".repeat(40);
        assert_eq!(
            price_error_of(
                r#""cache_write_5m": "1.5""#,
                &format!(r#""cache_write_5m": "{long}""#)
            ),
            (
                0,
                "cache_write_5m",
                PriceValueError::Decimal(DecimalError::Overflow)
            )
        );
    }

    #[test]
    fn the_error_of_a_price_reads_as_one_line_with_where_it_is_and_why() {
        let error = read_text(&with(r#""output": "5""#, r#""output": "-5""#)).expect_err("refused");
        assert_eq!(
            message(&error),
            "`prices[0].output` of the price table prices.json is not a price: \
             a decimal is plain digits with at most one decimal point"
        );
        let error = read_text(&with(r#""input": "10""#, r#""input": 10"#)).expect_err("refused");
        assert_eq!(
            message(&error),
            "`prices[2].input` of the price table prices.json is not a price: \
             a price is written as a string such as \"1.25\", not as a number or anything else"
        );
    }

    // ---- names, dates and times ----------------------------------------------------------------

    #[test]
    fn a_version_or_a_model_that_is_not_an_id_is_refused() {
        let error = read_text(&with(r#""version": "example-2026-12""#, r#""version": """#))
            .expect_err("refused");
        assert!(
            matches!(
                error,
                PriceFileError::Id {
                    index: None,
                    field: "version",
                    source: IdError::Empty,
                    ..
                }
            ),
            "{error:?}"
        );
        let error = read_text(&with(
            r#""model": "example-model-large""#,
            r#""model": "a\nb""#,
        ))
        .expect_err("refused");
        assert!(
            matches!(
                error,
                PriceFileError::Id {
                    index: Some(2),
                    field: "model",
                    source: IdError::ControlCharacter,
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(
            message(&error),
            "`prices[2].model` of the price table prices.json is not a name the ledger accepts: \
             an id cannot contain a control character"
        );
    }

    #[test]
    fn a_date_the_calendar_does_not_have_is_refused() {
        let error = read_text(&with(r#""date": "2026-12-01""#, r#""date": "2026-02-30""#))
            .expect_err("a day");
        assert!(
            matches!(
                error,
                PriceFileError::Time {
                    index: None,
                    field: "date",
                    reason: TimeTextError::DateRange,
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(
            message(&error),
            "`date` of the price table prices.json is a date that does not exist"
        );
        for text in ["2026-12-1", "2026-12-01T00:00:00Z", "", "01-12-2026"] {
            let error = read_text(&with(
                r#""date": "2026-12-01""#,
                &format!(r#""date": "{text}""#),
            ))
            .expect_err("a shape");
            assert!(
                matches!(
                    error,
                    PriceFileError::Time {
                        reason: TimeTextError::DateShape,
                        ..
                    }
                ),
                "{text:?}: {error:?}"
            );
        }
    }

    #[test]
    fn a_time_that_is_not_in_utc_with_a_z_is_refused_and_names_the_member() {
        for text in [
            "2026-01-01T00:00:00+09:00",
            "2026-01-01T00:00:00",
            "2026-01-01",
            "2026-01-01 00:00:00Z",
            "2026-01-01T00:00:00z",
        ] {
            let error = read_text(&with(
                r#""from": "2026-01-01T00:00:00Z","#,
                &format!(r#""from": "{text}","#),
            ))
            .expect_err("a shape");
            assert!(
                matches!(
                    error,
                    PriceFileError::Time {
                        index: Some(0),
                        field: "from",
                        reason: TimeTextError::TimeShape,
                        ..
                    }
                ),
                "{text:?}: {error:?}"
            );
        }
        let error = read_text(&with(
            r#""until": "2026-07-01T00:00:00Z""#,
            r#""until": "2026-02-30T00:00:00Z""#,
        ))
        .expect_err("a day");
        assert_eq!(
            message(&error),
            "`prices[0].until` of the price table prices.json is a time that does not exist, \
             or that 64 bits of nanoseconds cannot hold"
        );
    }

    #[test]
    fn a_fraction_of_a_second_is_kept_to_the_nanosecond() {
        let table = read_text(&with(
            r#""from": "2026-07-01T00:00:00Z","#,
            r#""from": "2026-07-01T00:00:00.000000001Z","#,
        ))
        .expect("a table");
        let from = table.entries()[1].period().from();
        assert_eq!(
            from.as_unix_nanos(),
            at("2026-07-01T00:00:00Z").as_unix_nanos() + 1
        );
    }

    // ---- periods and tables ----------------------------------------------------------------------

    #[test]
    fn a_period_that_does_not_start_before_it_ends_is_refused_with_the_entry() {
        for until in ["2026-01-01T00:00:00Z", "2025-01-01T00:00:00Z"] {
            let error = read_text(&with(
                r#""until": "2026-07-01T00:00:00Z""#,
                &format!(r#""until": "{until}""#),
            ))
            .expect_err("empty");
            assert!(
                matches!(
                    error,
                    PriceFileError::Period {
                        index: 0,
                        source: PeriodError::Empty,
                        ..
                    }
                ),
                "{until}: {error:?}"
            );
        }
        let error = read_text(&with(
            r#""until": "2026-07-01T00:00:00Z""#,
            r#""until": "2026-01-01T00:00:00Z""#,
        ))
        .expect_err("empty");
        assert_eq!(
            message(&error),
            "`prices[0]` of the price table prices.json is not a period: \
             a period must start before it ends"
        );
    }

    #[test]
    fn two_entries_of_one_model_in_effect_at_once_are_refused_with_the_model_and_the_entries() {
        let error = read_text(&with(
            r#""from": "2026-07-01T00:00:00Z","#,
            r#""from": "2026-06-30T23:59:59.999999999Z","#,
        ))
        .expect_err("an overlap");
        match &error {
            PriceFileError::Table {
                source:
                    PriceTableError::Overlap {
                        model,
                        first,
                        second,
                    },
                ..
            } => {
                assert_eq!(model.as_str(), "example-model-small");
                assert_eq!((*first, *second), (0, 1));
            }
            other => panic!("not an overlap: {other:?}"),
        }
        assert_eq!(
            message(&error),
            "the entries of the price table prices.json do not make a table: \
             entries 0 and 1 price model example-model-small over periods that overlap"
        );
    }

    #[test]
    fn periods_that_meet_do_not_overlap_and_two_models_may_share_a_period() {
        // The example is that: small ends where small begins again, and large
        // has the period small's first entry has.
        assert!(read_text(BASE).is_ok());
    }

    #[test]
    fn a_table_with_no_entry_is_refused() {
        let empty = r#"{"v":1,"version":"x","date":"2026-12-01","currency":"usd",
            "unit":"per_million_tokens","prices":[]}"#;
        let error = read_text(empty).expect_err("empty");
        assert!(
            matches!(
                error,
                PriceFileError::Table {
                    source: PriceTableError::Empty,
                    ..
                }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn the_first_thing_wrong_is_the_error_and_no_entry_is_used() {
        // The first entry is right and the third is not: nothing is read.
        let error = read_text(&with(r#""input": "10""#, r#""input": "ten""#)).expect_err("refused");
        assert!(
            matches!(error, PriceFileError::Price { index: 2, .. }),
            "{error:?}"
        );
    }

    #[test]
    fn the_date_of_a_table_is_kept_as_a_table_date() {
        let table = read_text(&with(r#""date": "2026-12-01""#, r#""date": "0000-01-01""#))
            .expect("a table");
        assert_eq!(
            table.reference().date(),
            TableDate::new(TableDate::MIN_DAYS).expect("in range")
        );
        let table = read_text(&with(r#""date": "2026-12-01""#, r#""date": "9999-12-31""#))
            .expect("a table");
        assert_eq!(
            table.reference().date().days_since_epoch(),
            TableDate::MAX_DAYS
        );
    }
}
