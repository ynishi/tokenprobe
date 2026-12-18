//! The members of the lines of a call as the documents write them, for the
//! test targets that read those lines: `export.rs` (`export --format json`),
//! `sorted.rs` (`classes --sorted`) and `outcomes.rs` (`outcomes --sorted`).
//! `links.rs` uses the check of the members of an object for the parts of
//! `links`.
//! Each name is written once, in its group: the five runs of members both
//! lines share (identity, origin, prompt, presence, measures) and the members
//! one line has of its own. The order of a line is written as an order of
//! groups.
//!
//! The `mod members;` of each target carries `#[allow(dead_code, reason = …)]`,
//! as the core's `tests/common` does: each target uses part of it.

use std::collections::BTreeSet;

/// A run of members that stands together in a line.
type Group = &'static [&'static str];

// The five parts both lines share, in the order inside each part.
const IDENTITY: Group = &["request_id", "session", "run"];
const ORIGIN: Group = &["model", "occurred_at"];
const PROMPT: Group = &["prompt", "work", "placed"];
const PRESENCE: Group = &["presence"];
const MEASURES: Group = &[
    "tokens",
    "cache_write_split",
    "reported_cost",
    "computed_cost",
    "marks",
];

// The members a line has of its own.
const KIND: Group = &["kind"];
const AGENT_TYPES: Group = &["agent_types"];
const CLASS: Group = &["class"];
const OUTCOME: Group = &["outcome", "work_outcome"];

/// The order of the groups of each line.
const EXPORT: &[Group] = &[KIND, IDENTITY, ORIGIN, PROMPT, PRESENCE, MEASURES];
const CLASSES: &[Group] = &[
    KIND,
    IDENTITY,
    AGENT_TYPES,
    PROMPT,
    ORIGIN,
    PRESENCE,
    CLASS,
    MEASURES,
];
const OUTCOMES: &[Group] = &[
    KIND,
    IDENTITY,
    AGENT_TYPES,
    PROMPT,
    ORIGIN,
    PRESENCE,
    CLASS,
    OUTCOME,
    MEASURES,
];
const SHARED: &[Group] = &[IDENTITY, ORIGIN, PROMPT, PRESENCE, MEASURES];

fn flat(groups: &[Group]) -> Vec<&'static str> {
    groups
        .iter()
        .flat_map(|group| group.iter().copied())
        .collect()
}

/// The members of a line of `export --format json`, in the order written.
pub fn call_members() -> Vec<&'static str> {
    flat(EXPORT)
}

/// The members of a line of `classes --sorted`, in the order written.
pub fn classes_members() -> Vec<&'static str> {
    flat(CLASSES)
}

/// The members of a line of `outcomes --sorted`, in the order written.
pub fn outcomes_members() -> Vec<&'static str> {
    flat(OUTCOMES)
}

/// The 13 members both lines of a call write, each with the same bytes.
pub fn shared_members() -> Vec<&'static str> {
    flat(SHARED)
}

/// The members are in the text of the line in this order, as members of the
/// line's own object. `outcomes.rs` uses it also for the top-level members of a
/// document of one object, whose text is one line.
pub fn assert_members_in_order(line: &str, members: &[&str]) {
    let mut from = 0;
    for member in members {
        let key = format!("\"{member}\":");
        let at = line[from..]
            .find(&key)
            .unwrap_or_else(|| panic!("{member} is not after byte {from} in {line}"));
        from += at + key.len();
    }
}

/// The line's top-level members are exactly `members`, in this order: in
/// order, and the same set as the keys of the line's object.
pub fn assert_members_are(line: &str, members: &[&str]) {
    assert_members_in_order(line, members);
    let object: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(line).expect("a line is one JSON object");
    let found: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    assert_eq!(
        found,
        members.iter().copied().collect::<BTreeSet<_>>(),
        "{line}"
    );
}
