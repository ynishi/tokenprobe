//! The price table as a file: read from the made-up tables under
//! `tests/fixtures/prices/` and from files the tests write, and what a table
//! read from a file computes over the transcript fixtures, worked by hand (see
//! the README of the fixtures).

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokenprobe_core::app::ports::Scope;
use tokenprobe_core::domain::cost::{Currency, Decimal};
use tokenprobe_core::domain::price::{PriceTable, Pricing, UnpricedKind};
use tokenprobe_core::domain::totals::{ComputedCostFigure, ScopeCost, Totals};
use tokenprobe_core::infra::ledger::open;
use tokenprobe_core::infra::prices::{PriceFileError, read};
use tokenprobe_core::infra::rfc3339::date_text;

fn prices_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/prices")
        .join(name)
}

fn transcript_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/claude_code")
        .join(name)
}

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("prices_file")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn dec(text: &str) -> Decimal {
    text.parse().expect("valid decimal")
}

// ---- reading the tables of the fixtures ------------------------------------

#[test]
fn the_example_table_is_read_with_its_reference_and_the_digest_of_its_bytes() {
    let path = prices_fixture("example-2026-12.json");
    let table = read(&path).expect("a table");
    let reference = table.reference();
    assert_eq!(reference.version().as_str(), "example-2026-12");
    assert_eq!(date_text(reference.date()), "2026-12-01");
    assert_eq!(reference.currency(), Currency::Usd);
    let models: Vec<&str> = table
        .entries()
        .iter()
        .map(|entry| entry.model().as_str())
        .collect();
    assert_eq!(
        models,
        [
            "model-a",
            "model-a",
            "example-model-small",
            "example-model-small"
        ]
    );
    let bytes = fs::read(&path).expect("readable");
    let expected: [u8; 32] = Sha256::digest(&bytes).into();
    assert_eq!(reference.digest().as_bytes(), &expected);
}

#[test]
fn the_other_tables_of_the_fixtures_are_valid() {
    for name in ["example-other-models.json", "example-ended.json"] {
        let table = read(&prices_fixture(name)).expect(name);
        assert!(!table.entries().is_empty(), "{name}");
    }
}

// ---- a file that is not there or is not a table -------------------------------

#[test]
fn a_file_that_is_not_there_is_an_error_that_names_it() {
    let dir = fresh_dir("missing");
    let missing = dir.join("no-such-table.json");
    let error = read(&missing).expect_err("no such file");
    assert!(
        matches!(&error, PriceFileError::Io { path, .. } if path == &missing),
        "{error:?}"
    );
    assert!(error.to_string().contains("no-such-table.json"), "{error}");
}

#[test]
fn a_directory_is_not_a_table() {
    let dir = fresh_dir("directory");
    let error = read(&dir).expect_err("a directory");
    assert!(matches!(error, PriceFileError::Io { .. }), "{error:?}");
}

#[test]
fn a_file_that_is_not_a_table_is_an_error_that_names_the_file() {
    let dir = fresh_dir("not_json");
    let path = dir.join("broken.json");
    fs::write(&path, b"{ not json").expect("written");
    let error = read(&path).expect_err("not a table");
    assert!(
        matches!(&error, PriceFileError::Format { path: named, .. } if named == &path),
        "{error:?}"
    );
    assert!(error.to_string().contains("broken.json"), "{error}");
}

#[test]
fn a_file_that_is_not_utf_8_is_not_a_table() {
    let dir = fresh_dir("not_utf_8");
    let path = dir.join("bytes.json");
    fs::write(&path, [0xff, 0xfe, 0x00]).expect("written");
    assert!(matches!(read(&path), Err(PriceFileError::Format { .. })));
}

#[test]
fn the_digest_follows_the_bytes_of_the_file_and_nothing_else() {
    let dir = fresh_dir("digest");
    let original = fs::read_to_string(prices_fixture("example-2026-12.json")).expect("readable");
    let first = dir.join("first.json");
    let second = dir.join("second.json");
    let spaced = dir.join("spaced.json");
    fs::write(&first, &original).expect("written");
    fs::write(&second, &original).expect("written");
    fs::write(&spaced, original.replacen("\"v\": 1", "\"v\":  1", 1)).expect("written");

    let a = read(&first).expect("a table");
    let b = read(&second).expect("a table");
    let c = read(&spaced).expect("a table");
    // Two files of the same bytes in two places are one table.
    assert_eq!(a.reference(), b.reference());
    // One more space is the same entries under another digest.
    assert_eq!(a.entries(), c.entries());
    assert_eq!(a.reference().version(), c.reference().version());
    assert_ne!(a.reference().digest(), c.reference().digest());
}

// ---- what a table read from a file computes ------------------------------------------

/// A ledger with the transcript fixture `case` imported, and its calls priced
/// with `table`.
fn totals_of(name: &str, case: &str, table: &PriceTable) -> Totals {
    let dir = fresh_dir(name);
    let ledger = open(&dir).expect("the ledger opens");
    ledger
        .import_transcripts(&transcript_fixture(case))
        .expect("imported");
    let calls = ledger.calls(&Scope::All).expect("the calls are read");
    Totals::of(&calls, &Pricing::Table(table)).expect("fits")
}

fn computed<'a>(cost: ScopeCost<'a>, table: &PriceTable) -> &'a ComputedCostFigure {
    match cost {
        ScopeCost::Computed {
            table: named,
            figure,
        } => {
            assert_eq!(named, table.reference());
            figure
        }
        ScopeCost::NotComputed => panic!("a table was given"),
    }
}

fn unpriced(figure: &ComputedCostFigure) -> Vec<(UnpricedKind, u64)> {
    UnpricedKind::ALL
        .into_iter()
        .map(|kind| (kind, figure.unpriced().get(kind)))
        .collect()
}

#[test]
fn the_nested_session_costs_what_the_hand_calculation_says_in_each_run_and_in_all() {
    let table = read(&prices_fixture("example-2026-12.json")).expect("a table");
    let totals = totals_of("nested", "nested", &table);

    let all = computed(totals.all().cost(), &table);
    assert_eq!(all.figure().value(), &dec("0.0521925"));
    assert_eq!((all.figure().counted(), all.figure().absent()), (4, 0));
    assert!(unpriced(all).iter().all(|(_, number)| *number == 0));

    // The main run, the first agent (its second call is at the first moment of
    // the later period), the agent that agent started.
    let runs: Vec<_> = totals.runs().collect();
    assert_eq!(runs.len(), 3);
    let amounts = ["0.0000225", "0.00517", "0.047"];
    let calls = [1, 2, 1];
    let mut sum = Decimal::zero();
    for (((_, view), amount), calls) in runs.iter().zip(amounts).zip(calls) {
        let run = computed(view.cost(), &table);
        assert_eq!(run.figure().value(), &dec(amount));
        assert_eq!(run.figure().counted(), calls);
        assert_eq!(run.figure().absent(), 0);
        sum = sum.checked_add(run.figure().value()).expect("fits");
    }
    // The runs add up to the whole.
    assert_eq!(&sum, all.figure().value());
}

#[test]
fn a_call_at_the_first_moment_of_a_period_is_priced_in_that_period_and_not_the_one_before() {
    let table = read(&prices_fixture("example-2026-12.json")).expect("a table");
    let totals = totals_of("boundary", "nested", &table);
    // The first agent's calls are at 04:00:03 (the first moment of the later
    // period) and 04:00:04: both at the later prices, 470 + 4700 millionths.
    // At the earlier prices the first would cost 235 and the run 4935.
    let (_, view) = totals.runs().nth(1).expect("the first agent");
    assert_eq!(
        computed(view.cost(), &table).figure().value(),
        &dec("0.00517")
    );
}

#[test]
fn calls_that_cannot_be_priced_are_counted_with_the_reason_and_cost_nothing() {
    let table = read(&prices_fixture("example-2026-12.json")).expect("a table");
    let totals = totals_of("split", "split", &table);
    let all = computed(totals.all().cost(), &table);
    // One call is priced (353 millionths); one has cache writes and no split to
    // price them by, and the table prices the two lifetimes differently; one has
    // no time.
    assert_eq!(all.figure().value(), &dec("0.000353"));
    assert_eq!((all.figure().counted(), all.figure().absent()), (1, 2));
    assert_eq!(
        unpriced(all),
        [
            (UnpricedKind::TokensAbsent, 0),
            (UnpricedKind::TimeAbsent, 1),
            (UnpricedKind::ModelNotInTable, 0),
            (UnpricedKind::NotInEffect, 0),
            (UnpricedKind::SplitAbsent, 1),
            (UnpricedKind::SplitMismatch, 0),
        ]
    );
    // The reasons add up to the calls left out, in the whole and in each run.
    for (_, view) in totals.runs() {
        let run = computed(view.cost(), &table);
        let by_reason: u64 = unpriced(run).iter().map(|(_, number)| number).sum();
        assert_eq!(by_reason, run.figure().absent());
    }
}

#[test]
fn a_model_the_table_has_no_entry_for_leaves_every_call_unpriced() {
    let table = read(&prices_fixture("example-other-models.json")).expect("a table");
    let totals = totals_of("other_models", "nested", &table);
    let all = computed(totals.all().cost(), &table);
    assert_eq!((all.figure().counted(), all.figure().absent()), (0, 4));
    assert_eq!(all.unpriced().get(UnpricedKind::ModelNotInTable), 4);
    assert_eq!(all.unpriced().get(UnpricedKind::NotInEffect), 0);
}

#[test]
fn a_model_whose_prices_ended_before_the_calls_leaves_every_call_unpriced_for_that() {
    let table = read(&prices_fixture("example-ended.json")).expect("a table");
    let totals = totals_of("ended", "nested", &table);
    let all = computed(totals.all().cost(), &table);
    assert_eq!((all.figure().counted(), all.figure().absent()), (0, 4));
    assert_eq!(all.unpriced().get(UnpricedKind::NotInEffect), 4);
    assert_eq!(all.unpriced().get(UnpricedKind::ModelNotInTable), 0);
}
