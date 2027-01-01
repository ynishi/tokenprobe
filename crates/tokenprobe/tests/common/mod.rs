//! What a test asks of a ledger beside what the commands say of it.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokenprobe::adapters::Agent;
use tokenprobe::member_key;
use tokenprobe::store::Store;
use tokenprobe_core::domain::offer::{Offer, Thing};
use tokenprobe_core::ports::{
    CallRepository, ChartRepository, GroupRepository, LabelRepository, PriceRepository,
    RulesRepository, SubagentRepository,
};

/// The records the tests of the adapter are made with.
pub const RECORDS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude_code");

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

/// A member that a row names as not offered is one the row has and has nothing in, and no row of the
/// same client and sort of run has anything in it: else its agent is said not to offer what it does.
/// A prompt that was not told has no member but why it was stopped, and the first go of a subagent
/// has the one its later goes lack.
pub fn lacks_hold(rows: &[Value]) {
    let sort = |row: &Value| {
        let of_the_session = row["run"] == "main";
        (row["row"].clone(), row["client"].clone(), of_the_session)
    };
    for row in rows {
        let Some(lacks) = row["not_offered"].as_object() else {
            continue;
        };
        for key in lacks.keys() {
            if key == "serves.prompt" {
                assert_eq!(row["serves"]["stopped"], "not_offered", "{row:#}");
                continue;
            }
            assert!(!values_at(row, key).is_empty(), "{key}: {row:#}");
            for other in rows.iter().filter(|other| sort(other) == sort(row)) {
                let values = values_at(other, key);
                assert!(
                    values.iter().all(|value| is_nothing(value)),
                    "{key}: {other:#}"
                );
            }
        }
    }
}

/// What an agent declares it offers, held against rows of what it did, from a fixture that has all
/// of the agent: every thing it offers has a value on some row of it, and one it does not offer on
/// none. No thing is left out.
pub fn offers_hold(agent: Agent, rows: &[Value]) {
    let own: Vec<&Value> = rows
        .iter()
        .filter(|row| row["client"] == agent.name())
        .collect();
    assert!(!own.is_empty(), "no row of {}: {rows:#?}", agent.name());
    for &thing in Thing::ALL {
        let declared = agent.offers().of(thing);
        assert_eq!(
            has_a_value(thing, &own),
            declared == Offer::Offered,
            "{}: {thing:?}, at `{}`, is declared {declared:?}: {own:#?}",
            agent.name(),
            member_key(thing),
        );
    }
}

/// Whether one of these rows has a value of the thing, at the member `not_offered` names it by.
/// Where that member says more than the thing, the rows on which it says the thing are looked at.
fn has_a_value(thing: Thing, rows: &[&Value]) -> bool {
    let key = member_key(thing);
    let mut with_a_value = rows
        .iter()
        .filter(|row| values_at(row, &key).iter().any(|value| !is_nothing(value)));
    let is_of_a_subagent = |row: &Value| row["run"]["agent"].is_string();
    match thing {
        // The two are under one name: a row is of the session itself or of a subagent.
        Thing::Prompt => with_a_value.any(|row| row["run"] == "main"),
        Thing::PromptOfSubagent => with_a_value.any(|row| is_of_a_subagent(row)),
        // A row of a call has a `work` too, which says what the call served.
        Thing::WorkedOn => with_a_value.any(|row| row["row"] == "tool_call"),
        // No row says which instruction it is of. Which prompt a later one was of is told where the
        // calls of one subagent served two prompts.
        Thing::LaterInstruction => {
            let mut first = BTreeMap::new();
            with_a_value.any(|row| {
                let prompt = &row["serves"]["prompt"];
                let of = (row["session"].to_string(), row["run"]["agent"].to_string());
                is_of_a_subagent(row) && *first.entry(of).or_insert(prompt) != prompt
            })
        }
        _ => with_a_value.next().is_some(),
    }
}

/// Whether a member holds no value.
fn is_nothing(value: &Value) -> bool {
    value.is_null() || value.as_array().is_some_and(Vec::is_empty)
}

/// The values at the members a dot joins, of each one where a member is a list.
fn values_at<'a>(row: &'a Value, path: &str) -> Vec<&'a Value> {
    path.split('.').fold(vec![row], |values, member| {
        let each = values.into_iter().flat_map(|value| match value {
            Value::Array(all) => all.iter().collect(),
            one => vec![one],
        });
        each.filter_map(|value| value.get(member)).collect()
    })
}

/// Lines of the ledger as it was up to 0.3.0, one for each of these batches of entries.
pub fn old_lines(batches: &[Vec<Value>]) -> String {
    let line = |entries: &Vec<Value>| format!("{}\n", json!({ "v": 1, "entries": entries }));
    batches.iter().map(line).collect()
}
