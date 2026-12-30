//! What a test asks of a ledger beside what the commands say of it.

#![allow(dead_code)]

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokenprobe_core::ports::{
    CallRepository, ChartRepository, GroupRepository, LabelRepository, PriceRepository,
    RulesRepository, SubagentRepository,
};
use tokenprobe_store::Store;

/// The records the tests of the adapter are made with.
pub const RECORDS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../tokenprobe-claude/tests/fixtures/claude_code"
);

/// The files of a ledger.
pub fn store(ledger: &Path) -> Store {
    Store::of(ledger, Duration::from_secs(20))
}

/// Everything a ledger holds, as a text to compare.
pub fn kept(ledger: &Path) -> String {
    let store = store(ledger);
    let calls = store.calls();
    let sessions = calls.sessions().unwrap();
    let charts = store.charts();
    let of_calls = (
        calls.of_sessions(&sessions).unwrap(),
        calls.held(&calls.only_named().unwrap()).unwrap(),
        calls.unasked().unwrap(),
        calls.unread().unwrap(),
        store.subagents().of_sessions(&sessions).unwrap(),
    );
    let of_the_rest = (
        store.labels().all().unwrap(),
        (charts.all().unwrap(), charts.in_use().unwrap()),
        store.rules().in_place().unwrap(),
        store.prices().all().unwrap(),
        store.groups().all().unwrap(),
    );
    format!("{of_calls:#?}\n{of_the_rest:#?}")
}

/// The bytes of every file of a ledger, one after the other, as far as they are text.
pub fn bytes(ledger: &Path) -> String {
    let mut all = String::new();
    for entry in std::fs::read_dir(store(ledger).path()).unwrap() {
        let file = entry.unwrap().path();
        all.push_str(&String::from_utf8_lossy(&std::fs::read(file).unwrap()));
    }
    assert!(!all.is_empty());
    all
}

/// Removes what a ledger left behind.
pub fn cleared(ledger: &Path) {
    let _ = std::fs::remove_file(ledger);
    let _ = std::fs::remove_dir_all(store(ledger).path());
}

/// Lines of the ledger as it was up to 0.3.0, one for each of these batches of entries.
pub fn old_lines(batches: &[Vec<Value>]) -> String {
    let line = |entries: &Vec<Value>| format!("{}\n", json!({ "v": 1, "entries": entries }));
    batches.iter().map(line).collect()
}
