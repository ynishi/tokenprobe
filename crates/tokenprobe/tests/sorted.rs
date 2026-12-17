//! `tokenprobe classes --sorted`, run as a program over a ledger made by
//! importing the core's synthetic fixtures with the command itself and by
//! receiving the events of one of them: the document `tokenprobe.sorted_entries`
//! (a header line, a line for each call, an end line), whose figures are those
//! of the summary of the same command (#121). The lines of `outcomes --sorted`
//! are tested with the repository they need, in `outcomes.rs`.
#![cfg(feature = "cli")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokenprobe::infra::ledger::open;
use tokenprobe::infra::rfc3339::parse_time;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod members;

const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
const NESTED_SESSION: &str = "e1000000-0000-4000-8000-000000000000";
const AGENT_A: &str = "a5555555555555555";
const NESTED_AGENT: &str = "a0123456789abcdef";
const REQ_1: &str = "req_ee0200000000000000000001";
const REQ_2: &str = "req_ee0200000000000000000002";
const REQ_3: &str = "req_ee0200000000000000000003";
const REQ_4: &str = "req_ee0200000000000000000004";

/// The rules these tests sort under: the kind of a session labelled `fix`, and
/// of a call made for compaction, and the share of a call made for compaction
/// and of every other call of an observed run. Two rows read what an event says
/// (`purpose`), so a call no event observed is told by neither.
const RULES: &str = r#"{
  "v": 1,
  "id": "sorted-test",
  "version": "1",
  "date": "2026-12-13",
  "kinds": ["tidy", "fix"],
  "kind_rules": [
    { "when": { "label": "fix" }, "kind": "fix" },
    { "when": { "purpose": "compact" }, "kind": "tidy" }
  ],
  "share_rules": [
    { "when": { "purpose": "compact" }, "share": "indirect" },
    { "when": { "run": "main" }, "share": "direct" },
    { "when": { "run": "agent" }, "share": "direct" }
  ]
}
"#;

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

/// The body of the events of the nested case.
fn nested_events() -> String {
    fs::read_to_string(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code_events/nested_events.json"
    )))
    .expect("the fixture is readable")
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("sorted")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    fs::canonicalize(&dir).expect("the directory has a path")
}

fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(ledger)
        .args(if json { &["--json"][..] } else { &[][..] })
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA")
        .output()
        .expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

fn document(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
}

fn failure(run: &Run) -> String {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    run.stderr.trim_end_matches('\n').to_owned()
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// The lines of a document of sorted entries, each of them JSON on its own.
struct Sorted {
    header: Value,
    entries: Vec<Value>,
    end: Value,
}

fn sorted(run: &Run) -> Sorted {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let mut lines: Vec<Value> = run
        .stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
        .collect();
    assert!(lines.len() >= 2, "{}", run.stdout);
    let end = lines.pop().expect("an end line");
    let rest = lines.split_off(1);
    Sorted {
        header: lines.pop().expect("a header"),
        entries: rest,
        end,
    }
}

/// What the user said in the transcripts these tests import: a sentence of its
/// own (the fixtures say `placeholder`), so that a check that it is not in the
/// output has something to find if it is.
const PROMPT: &str = "Reorder the Quarterly-Ledger rows by tenant before the audit";

/// Copies the fixture directory `from` to `to`, with the text of every user line
/// of a transcript (`placeholder` in the fixture) replaced by [`PROMPT`]. Returns
/// how many lines were rewritten.
fn copy_with_prompt(from: &Path, to: &Path) -> usize {
    fs::create_dir_all(to).expect("the directory is created");
    let said = r#""content":"placeholder""#;
    let mut rewritten = 0;
    for item in fs::read_dir(from).expect("a directory") {
        let path = item.expect("an entry").path();
        let target = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            rewritten += copy_with_prompt(&path, &target);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            let text = fs::read_to_string(&path).expect("a transcript");
            rewritten += text.matches(said).count();
            let replaced = text.replace(said, &format!(r#""content":"{PROMPT}""#));
            fs::write(&target, replaced).expect("written");
        } else {
            fs::copy(&path, &target).expect("copied");
        }
    }
    rewritten
}

/// A ledger with the two sessions imported (transcripts only) and the nested
/// session imported with its events, two of which say they were for compaction.
/// Session A is labelled `fix`. Returns the directory and the ledger, and
/// the file of the rules.
fn built(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = fresh_dir(name);
    let ledger = dir.join("ledger");
    for case in ["two_sessions", "nested"] {
        let copy = dir.join("input").join(case);
        assert!(
            copy_with_prompt(&fixture(case), &copy) > 0,
            "{case} has a user line"
        );
        let run = in_ledger(&ledger, true, &["import", text_of(&copy)]);
        document(&run);
    }
    let ask =
        |value: u32| format!(r#"{{"key":"cost_usd_micros","value":{{"intValue":{value}}}}},"#);
    let mut body = nested_events();
    for value in [1000, 2000] {
        let said = format!(
            r#"{{"key":"query_source","value":{{"stringValue":"compact"}}}},{}"#,
            ask(value)
        );
        assert!(body.contains(&ask(value)), "the fixture has {value}");
        body = body.replacen(&ask(value), &said, 1);
    }
    open(&ledger)
        .expect("the ledger is opened")
        .receive_events(body.as_bytes())
        .expect("the events are received");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "fix"],
    ));
    let rules = dir.join("rules.json");
    fs::write(&rules, RULES).expect("written");
    (dir, ledger, rules)
}

fn classes_sorted(ledger: &Path, rules: &Path, further: &[&str]) -> Run {
    let mut arguments = vec!["classes", "--rules", text_of(rules), "--sorted"];
    arguments.extend_from_slice(further);
    in_ledger(ledger, false, &arguments)
}

fn entry<'a>(sorted: &'a Sorted, request: &str) -> &'a Value {
    sorted
        .entries
        .iter()
        .find(|entry| entry["request_id"] == request)
        .unwrap_or_else(|| panic!("{request} is an entry"))
}

/// How many entries are in each place of `member` of their `class`.
fn counted(entries: &[Value], member: &str) -> BTreeMap<String, u64> {
    let mut found = BTreeMap::new();
    for entry in entries {
        let place = entry["class"][member].as_str().expect("a place");
        *found.entry(place.to_owned()).or_insert(0) += 1;
    }
    found
}

/// The tokens of the lines that are in `place` of `member` of their `class`: the
/// `total` of each line that has tokens, the lines without left out as the
/// summary leaves them out.
fn tokens_of(entries: &[Value], member: &str, place: &str) -> u64 {
    entries
        .iter()
        .filter(|entry| entry["class"][member] == place)
        .filter_map(|entry| entry["tokens"]["value"]["total"].as_u64())
        .sum()
}

/// The tokens of every line, as [`tokens_of`] counts them.
fn tokens_of_all(entries: &[Value]) -> u64 {
    entries
        .iter()
        .filter_map(|entry| entry["tokens"]["value"]["total"].as_u64())
        .sum()
}

/// The `total` of the tokens of a scope of a summary (`tokens` of the scope):
/// nothing when no call of the scope was counted, which the summary writes as a
/// `null` value, and an empty sum is no more than 0 here.
fn tokens_in(tokens: &Value) -> u64 {
    tokens["value"]["total"].as_u64().unwrap_or(0)
}

#[test]
fn the_document_is_a_header_a_line_for_each_call_and_an_end() {
    let (_, ledger, rules) = built("shape");
    let run = classes_sorted(&ledger, &rules, &[]);
    assert_eq!(run.stderr, "");
    let sorted = sorted(&run);

    assert_eq!(sorted.header["kind"], "header");
    assert_eq!(sorted.header["v"], 2);
    assert_eq!(sorted.header["format"], "tokenprobe.sorted_entries");
    // The sentence on the commits of a run is in this header too: the document
    // is one form, though no line of `classes` has an `outcome`.
    assert!(sorted.header["conventions"]["links"].is_string());
    assert_eq!(sorted.header["session"], Value::Null);
    assert_eq!(sorted.header["definition"], Value::Null);
    assert_eq!(sorted.header["rules"]["id"], "sorted-test");
    assert_eq!(sorted.header["rules"]["version"], "1");
    assert_eq!(
        sorted.header["rules"]["sha256"].as_str().map(str::len),
        Some(64)
    );
    // The ledger is named by the rule that located it, never by its path.
    assert_eq!(sorted.header["ledger"], json!({"from": "argument"}));

    assert_eq!(sorted.end["kind"], "end");
    assert_eq!(sorted.end["entries"], sorted.entries.len());
    assert_eq!(sorted.end["unreadable_records"], 0);
    assert_eq!(
        sorted.end["damaged_files"],
        json!({"count": 0, "files": []})
    );
    for entry in &sorted.entries {
        assert_eq!(entry["kind"], "sorted_entry");
        // The lines of `classes` hold no part of a run's outcome.
        assert!(entry.get("outcome").is_none(), "{entry}");
    }

    // A line is a line: the document is as many lines as its parts.
    assert_eq!(
        run.stdout.matches('\n').count(),
        sorted.entries.len() + 2,
        "{}",
        run.stdout
    );
    assert!(run.stdout.ends_with('\n'));

    // The calls are those of the summary of the same rules.
    let summary = document(&in_ledger(
        &ledger,
        true,
        &["classes", "--rules", text_of(&rules)],
    ));
    assert_eq!(
        number(&summary["totals"]["calls"]),
        sorted.entries.len() as u64
    );
}

#[test]
fn each_call_is_in_the_place_the_rules_give_it_and_says_which_row_gave_it() {
    let (_, ledger, rules) = built("places");
    let sorted = sorted(&classes_sorted(&ledger, &rules, &[]));

    // A session labelled `fix`: its calls are of that kind by the first row, and
    // no event said what they were for, so their share is not observed.
    let a_calls: Vec<&Value> = sorted
        .entries
        .iter()
        .filter(|entry| entry["session"] == SESSION_A)
        .collect();
    assert!(!a_calls.is_empty());
    for call in &a_calls {
        assert_eq!(call["class"]["kind"], "fix", "{call}");
        assert_eq!(call["class"]["kind_row"], 0, "{call}");
        assert_eq!(call["class"]["share"], "not_observed", "{call}");
        assert_eq!(call["class"]["share_row"], Value::Null, "{call}");
        assert_eq!(call["class"]["run_kind"], "fix", "{call}");
    }

    // A session with no label and no event: neither axis can be told.
    let b_calls: Vec<&Value> = sorted
        .entries
        .iter()
        .filter(|entry| entry["session"] == SESSION_B)
        .collect();
    assert!(!b_calls.is_empty());
    for call in &b_calls {
        assert_eq!(call["class"]["kind"], "not_observed", "{call}");
        assert_eq!(call["class"]["kind_row"], Value::Null, "{call}");
        assert_eq!(call["class"]["share"], "not_observed", "{call}");
        assert_eq!(call["class"]["run_kind"], "not_observed", "{call}");
    }

    // Two calls whose event says they were for compaction: tidy and indirect.
    let first = entry(&sorted, REQ_1);
    assert_eq!(first["class"]["kind"], "tidy");
    assert_eq!(first["class"]["kind_row"], 1);
    assert_eq!(first["class"]["share"], "indirect");
    assert_eq!(first["class"]["share_row"], 0);
    assert_eq!(first["class"]["run_kind"], "tidy");
    assert_eq!(first["run"], json!({"kind": "main"}));
    assert_eq!(first["agent_types"], json!([]));

    // The agent's run holds a call that is tidy and one whose event says nothing
    // of its purpose, which no row covers: the run is mixed, the call is not
    // folded into a kind.
    let second = entry(&sorted, REQ_2);
    assert_eq!(second["class"]["kind"], "tidy");
    assert_eq!(second["class"]["run_kind"], "mixed");
    assert_eq!(second["run"]["id"], NESTED_AGENT);
    let third = entry(&sorted, REQ_3);
    assert_eq!(third["class"]["kind"], "unclassified");
    assert_eq!(third["class"]["kind_row"], Value::Null);
    assert_eq!(third["class"]["share"], "direct");
    assert_eq!(third["class"]["share_row"], 2);
    assert_eq!(third["class"]["run_kind"], "mixed");
    assert_eq!(third["run"]["id"], NESTED_AGENT);
    assert_eq!(third["agent_types"].as_array().map(Vec::len), Some(1));

    // The other agent's run is of the one place that was observed.
    let fourth = entry(&sorted, REQ_4);
    assert_eq!(fourth["class"]["kind"], "unclassified");
    assert_eq!(fourth["class"]["run_kind"], "unclassified");
    assert_eq!(fourth["class"]["share"], "direct");

    // The agents of the transcript's session carry the type their meta names.
    let agent_a: Vec<&Value> = a_calls
        .iter()
        .copied()
        .filter(|call| call["run"]["id"] == AGENT_A)
        .collect();
    assert!(!agent_a.is_empty());
    for call in agent_a {
        assert_eq!(call["agent_types"], json!(["general-purpose"]), "{call}");
    }
    for call in a_calls
        .iter()
        .copied()
        .filter(|call| call["run"]["kind"] == "main")
    {
        assert_eq!(call["agent_types"], json!([]), "{call}");
    }
}

#[test]
fn the_places_of_the_lines_add_up_to_the_summary_of_the_same_command() {
    let (_, ledger, rules) = built("sums");
    for further in [
        &[][..],
        &["--session", SESSION_A][..],
        &["--session", NESTED_SESSION][..],
    ] {
        let what = further.join(" ");
        let sorted = sorted(&classes_sorted(&ledger, &rules, further));
        let mut arguments = vec!["classes", "--rules", text_of(&rules)];
        arguments.extend_from_slice(further);
        let summary = document(&in_ledger(&ledger, true, &arguments));

        assert_eq!(
            number(&summary["totals"]["calls"]),
            sorted.entries.len() as u64,
            "{what}"
        );
        let kinds = counted(&sorted.entries, "kind");
        for item in summary["kinds"].as_array().expect("a list") {
            let name = item["kind"].as_str().expect("a kind");
            let calls = number(&item["calls"]);
            assert_eq!(
                kinds.get(name).copied().unwrap_or(0),
                calls,
                "{what}: kind {name}"
            );
            // The tokens of the lines of a kind are the tokens of that kind in
            // the summary.
            assert_eq!(
                tokens_of(&sorted.entries, "kind", name),
                tokens_in(&item["tokens"]),
                "{what}: tokens of kind {name}"
            );
        }
        let shares = counted(&sorted.entries, "share");
        for name in ["direct", "indirect", "unclassified", "not_observed"] {
            assert_eq!(
                shares.get(name).copied().unwrap_or(0),
                number(&summary["shares"][name]["calls"]),
                "{what}: share {name}"
            );
            assert_eq!(
                tokens_of(&sorted.entries, "share", name),
                tokens_in(&summary["shares"][name]["tokens"]),
                "{what}: tokens of share {name}"
            );
        }
        assert_eq!(
            tokens_of_all(&sorted.entries),
            tokens_in(&summary["totals"]["tokens"]),
            "{what}: tokens of the whole"
        );
        assert_eq!(sorted.header["session"].as_str(), further.get(1).copied());
    }
}

#[test]
fn the_run_of_a_line_is_a_run_of_the_report_and_every_run_is_there() {
    let (_, ledger, rules) = built("runs");
    let sorted = sorted(&classes_sorted(&ledger, &rules, &[]));
    let report = document(&in_ledger(&ledger, true, &["report"]));

    let in_report: BTreeSet<String> = report["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| format!("{} {}", run["session"], run["run"]))
        .collect();
    let in_lines: BTreeSet<String> = sorted
        .entries
        .iter()
        .map(|entry| format!("{} {}", entry["session"], entry["run"]))
        .collect();
    assert_eq!(in_lines, in_report);
    // Each run has one kind, whatever the calls of it are in.
    let mut kind_of_run: BTreeMap<String, &str> = BTreeMap::new();
    for entry in &sorted.entries {
        let run = format!("{} {}", entry["session"], entry["run"]);
        let kind = entry["class"]["run_kind"].as_str().expect("a kind");
        assert_eq!(*kind_of_run.entry(run).or_insert(kind), kind);
    }
}

#[test]
fn the_members_of_a_line_are_written_in_this_order() {
    let (_, ledger, rules) = built("order");
    let run = classes_sorted(&ledger, &rules, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let mut entries = 0;
    for line in run.stdout.lines() {
        let value: Value = serde_json::from_str(line).expect("a line is one JSON value");
        if value["kind"] == "sorted_entry" {
            entries += 1;
            members::assert_members_are(line, &members::classes_members());
        }
    }
    assert!(entries > 0, "{}", run.stdout);
}

#[test]
fn the_values_of_a_call_are_those_of_an_export_and_the_time_is_rfc_3339() {
    let (_, ledger, rules) = built("values");
    let classes = classes_sorted(&ledger, &rules, &[]);
    let sorted = sorted(&classes);
    let exported = in_ledger(&ledger, false, &["export", "--format", "json"]);
    assert_eq!(exported.code, Some(0), "stderr: {}", exported.stderr);
    let calls: Vec<Value> = exported
        .stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("JSON"))
        .filter(|line| line["kind"] == "call")
        .collect();
    assert_eq!(calls.len(), sorted.entries.len());

    // The raw lines of both documents by request id, member by member: a
    // `Value` keeps its keys sorted, so only the bytes see the order of the
    // members inside `tokens`, `computed_cost`, `run` or a mark.
    let raw_entries: BTreeMap<String, BTreeMap<&str, &RawValue>> = classes
        .stdout
        .lines()
        .map(|line| serde_json::from_str::<BTreeMap<&str, &RawValue>>(line).expect("JSON"))
        .filter(|line| line["kind"].get() == r#""sorted_entry""#)
        .map(|line| {
            let request: String =
                serde_json::from_str(line["request_id"].get()).expect("a request");
            (request, line)
        })
        .collect();
    let raw_calls: Vec<BTreeMap<&str, &RawValue>> = exported
        .stdout
        .lines()
        .map(|line| serde_json::from_str::<BTreeMap<&str, &RawValue>>(line).expect("JSON"))
        .filter(|line| {
            line.get("kind")
                .is_some_and(|kind| kind.get() == r#""call""#)
        })
        .collect();
    assert_eq!(raw_entries.len(), raw_calls.len());
    for raw_call in &raw_calls {
        let request: String =
            serde_json::from_str(raw_call["request_id"].get()).expect("a request");
        let raw_entry = &raw_entries[&request];
        for member in members::shared_members() {
            assert_eq!(
                raw_call[member].get(),
                raw_entry[member].get(),
                "{request} {member}"
            );
        }
    }

    let mut with_a_time = 0;
    for call in &calls {
        let request = call["request_id"].as_str().expect("a request");
        let line = entry(&sorted, request);
        for member in members::shared_members() {
            assert_eq!(line[member], call[member], "{request} {member}");
        }
        // The time is the same text in both documents: RFC 3339 in UTC, or the
        // reason it is absent.
        let written = &line["occurred_at"];
        match written["value"].as_str() {
            Some(text) => {
                with_a_time += 1;
                parse_time(text).expect("an RFC 3339 time");
                assert!(text.ends_with('Z'), "{text}");
            }
            None => assert!(written["absent_reason"].is_string(), "{request}"),
        }
    }
    assert!(with_a_time > 0);
    // What the headers say of the time: the same sentence, in both.
    assert!(
        sorted.header["conventions"]["time"]
            .as_str()
            .is_some_and(|text| text.starts_with("RFC 3339"))
    );
    let export_header: Value =
        serde_json::from_str(exported.stdout.lines().next().expect("a header")).expect("JSON");
    assert_eq!(
        export_header["conventions"]["time"],
        sorted.header["conventions"]["time"]
    );
    assert_eq!(
        export_header["conventions"]["input"],
        sorted.header["conventions"]["input"]
    );
    assert!(
        sorted.header["conventions"]["not_observed"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
}

#[test]
fn a_ledger_of_session_records_alone_has_every_share_not_observed() {
    let dir = fresh_dir("records_only");
    let ledger = dir.join("ledger");
    document(&in_ledger(
        &ledger,
        true,
        &["import", text_of(&fixture("two_sessions"))],
    ));
    let run = in_ledger(
        &ledger,
        false,
        &["classes", "--template", "conventional", "--sorted"],
    );
    let sorted = sorted(&run);
    assert!(!sorted.entries.is_empty());
    for entry in &sorted.entries {
        assert_eq!(entry["class"]["share"], "not_observed", "{entry}");
        assert_eq!(entry["class"]["share_row"], Value::Null, "{entry}");
        assert_eq!(entry["class"]["kind"], "unclassified", "{entry}");
    }
    assert_eq!(sorted.header["rules"]["id"], "conventional");
}

#[test]
fn the_lines_name_no_path_and_no_text_of_the_work() {
    let (dir, ledger, rules) = built("private");
    let run = classes_sorted(&ledger, &rules, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    // What must not be written is in what the command read: the user's words in
    // the transcripts it imported, and the email of the events it received.
    let transcript = dir
        .join("input")
        .join("two_sessions")
        .join(format!("{SESSION_A}.jsonl"));
    assert!(
        fs::read_to_string(&transcript)
            .expect("the transcript")
            .contains(PROMPT)
    );
    assert!(nested_events().contains("marker-"));
    assert!(!run.stdout.is_empty());
    for secret in [
        text_of(&dir),
        text_of(&ledger),
        text_of(&rules),
        PROMPT,
        "Quarterly-Ledger",
        "marker-",
        "/home/",
    ] {
        assert!(!run.stdout.contains(secret), "{secret} is written");
        assert!(!run.stderr.contains(secret), "{secret} is told");
    }
}

#[test]
fn json_changes_nothing_and_the_lines_are_the_same_in_each_run() {
    let (_, ledger, rules) = built("json");
    let plain = in_ledger(
        &ledger,
        false,
        &["classes", "--rules", text_of(&rules), "--sorted"],
    );
    let with_json = in_ledger(
        &ledger,
        true,
        &["classes", "--rules", text_of(&rules), "--sorted"],
    );
    assert_eq!(plain.code, Some(0));
    assert_eq!(with_json.code, Some(0));
    assert_eq!(plain.stdout, with_json.stdout);
    let again = classes_sorted(&ledger, &rules, &[]);
    assert_eq!(plain.stdout, again.stdout);
}

#[test]
fn a_damaged_file_is_counted_in_the_end_line_and_told_on_standard_error() {
    let (_, ledger, rules) = built("damaged");
    let mut pending = vec![ledger.join("facts")];
    let mut damaged = None;
    while let Some(current) = pending.pop() {
        for item in fs::read_dir(&current).expect("a directory") {
            let path = item.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if damaged.is_none() {
                fs::write(&path, "{").expect("damaged");
                damaged = Some(path);
            }
        }
    }
    assert!(damaged.is_some());
    let run = classes_sorted(&ledger, &rules, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert!(
        run.stderr
            .contains("1 file of the ledger could not be read"),
        "{}",
        run.stderr
    );
    let sorted = sorted(&run);
    assert_eq!(sorted.end["damaged_files"]["count"], 1);
    let path = sorted.end["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("facts/"), "{path}");
    assert_eq!(sorted.end["entries"], sorted.entries.len());
}

#[test]
fn sorted_entries_are_refused_where_the_rules_are_only_printed_or_not_given() {
    let (_, ledger, rules) = built("refused");
    // A template that is printed is not a document of calls.
    let run = in_ledger(
        &ledger,
        false,
        &[
            "classes",
            "--template",
            "conventional",
            "--print",
            "--sorted",
        ],
    );
    failure(&run);
    // `outcomes` judges under a definition, and `--sorted` also needs rules.
    let run = in_ledger(
        &ledger,
        false,
        &["outcomes", "--template", "default-branch", "--sorted"],
    );
    failure(&run);
    let run = in_ledger(
        &ledger,
        false,
        &[
            "outcomes",
            "--template",
            "default-branch",
            "--rules",
            text_of(&rules),
            "--print",
            "--sorted",
        ],
    );
    failure(&run);
}

#[test]
fn rules_that_cannot_be_read_are_refused_before_the_ledger_is_looked_for() {
    let dir = fresh_dir("before_ledger");
    let absent = dir.join("absent");
    let bad = dir.join("bad.json");
    fs::write(&bad, "this is not a rules file").expect("written");
    let run = in_ledger(
        &absent,
        false,
        &["classes", "--rules", text_of(&bad), "--sorted"],
    );
    let line = failure(&run);
    assert!(!line.contains("not a ledger"), "{line}");
    assert!(!absent.exists());
}
