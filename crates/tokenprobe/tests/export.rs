//! `tokenprobe export --format json`, run as a program over the core's
//! synthetic fixtures (made-up data; see their README), each test with a ledger
//! directory of its own under the target directory.
//!
//! The session records are imported with the command itself. The events are
//! received into the ledger by the core, called from the test, so that no
//! `listen` has to run; the body is the fixture `nested_events.json`, which
//! describes the calls of the transcript case `nested`, or that body with one
//! number changed.
//!
//! A parsed JSON object does not keep the order of its members, so where the
//! order of the members is the point, the text of the line is searched.
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use serde_json::{Value, json};
use tokenprobe::infra::ledger::open;

const NESTED_SESSION: &str = "e1000000-0000-4000-8000-000000000000";
const NESTED_PROMPT: &str = "e1000000-0000-4000-8000-0000000000b1";
const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const CHILD: &str = "a0123456789abcdef";
const GRANDCHILD: &str = "a1111111111111111";
const NOTICE: &str = "Neither the reported cost nor a computed cost is a bill.";

/// The directory of the transcript fixture `name`.
fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

/// The made-up price table `name` of the core's fixtures.
fn prices_fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/prices"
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

/// An empty directory for the test `name`, to hold a ledger. Each name is used
/// by one test, and what an earlier run left under it is removed first.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("export")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// The path as text.
fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// The program with `--ledger <ledger>` and no location variable in its
/// environment.
fn command(ledger: &Path, json: bool, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.arg("--ledger").arg(ledger);
    if json {
        command.arg("--json");
    }
    command
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA");
    command
}

fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let output = command(ledger, json, arguments)
        .output()
        .expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

/// `export --format json` with these further arguments.
fn export(ledger: &Path, further: &[&str]) -> Run {
    let mut arguments = vec!["export", "--format", "json"];
    arguments.extend_from_slice(further);
    in_ledger(ledger, false, &arguments)
}

/// `export --format json --prices <table>` with these further arguments.
fn export_priced(ledger: &Path, table: &Path, further: &[&str]) -> Run {
    let mut arguments = vec!["--prices", text_of(table)];
    arguments.extend_from_slice(further);
    export(ledger, &arguments)
}

/// A failed run: exit 2, nothing on standard output, one `tokenprobe: ` line on
/// standard error. Returns that line.
fn failure(run: &Run) -> &str {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    let line = run.stderr.trim_end_matches('\n');
    assert!(!line.contains('\n'), "{line:?}");
    assert!(line.starts_with("tokenprobe: "), "{line:?}");
    line
}

/// A usage error: exit 2, nothing on standard output, the parser's text on
/// standard error. Returns it.
fn usage_error(run: &Run) -> &str {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    assert!(!run.stderr.is_empty());
    &run.stderr
}

/// Imports the transcript fixture `case` into the ledger.
fn import(ledger: &Path, case: &str) {
    import_path(ledger, &fixture(case));
}

fn import_path(ledger: &Path, path: &Path) {
    let run = in_ledger(ledger, true, &["import", text_of(path)]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stderr, "");
}

/// A ledger with the fixture `case` imported.
fn imported(name: &str, case: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    import(&ledger, case);
    ledger
}

/// Receives the events of `body` into the ledger, as `listen` would, and says
/// how many calls were new.
fn receive_new(ledger: &Path, body: &str) -> u64 {
    let ledger = open(ledger).expect("the ledger is opened");
    let report = ledger
        .receive_events(body.as_bytes())
        .expect("the events are received");
    report.ingest().created()
}

/// The lines of an export, each of them JSON on its own.
struct Export {
    /// The lines as they were written.
    lines: Vec<String>,
    header: Value,
    calls: Vec<Value>,
    end: Value,
}

/// An export that was written whole: exit 0, nothing on standard error, a
/// header, a line for each call and an end that counts them.
fn whole(run: &Run) -> Export {
    assert_eq!(
        run.code,
        Some(0),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stderr, "");
    assert!(run.stdout.ends_with('\n'), "{:?}", run.stdout);
    let lines: Vec<String> = run.stdout.lines().map(str::to_owned).collect();
    assert!(lines.len() >= 2, "{:?}", run.stdout);
    let mut values: Vec<Value> = lines
        .iter()
        .map(|line| serde_json::from_str(line).expect("each line is JSON on its own"))
        .collect();
    assert!(values.iter().all(Value::is_object));
    let end = values.pop().expect("an end line");
    let header = values.remove(0);
    assert_eq!(header["kind"], "header");
    assert_eq!(header["v"], 1);
    for call in &values {
        assert_eq!(call["kind"], "call");
    }
    assert_eq!(end["kind"], "end");
    assert_eq!(
        end["calls"],
        values.len(),
        "the end line counts the lines of calls"
    );
    Export {
        lines,
        header,
        calls: values,
        end,
    }
}

/// The members are in the text of the line in this order, as members of the
/// line's own object.
fn assert_members_in_order(line: &str, members: &[&str]) {
    let mut from = 0;
    for member in members {
        let key = format!("\"{member}\":");
        let at = line[from..]
            .find(&key)
            .unwrap_or_else(|| panic!("{member} is not after byte {from} in {line}"));
        from += at + key.len();
    }
}

/// The members of the line of a call, in the order they are written.
const CALL_MEMBERS: [&str; 13] = [
    "kind",
    "request_id",
    "session",
    "run",
    "model",
    "occurred_at",
    "prompt",
    "presence",
    "tokens",
    "cache_write_split",
    "reported_cost",
    "computed_cost",
    "marks",
];

/// The request ids of the nested case, in the order of its runs.
const NESTED_REQUESTS: [&str; 4] = [
    "req_ee0200000000000000000001",
    "req_ee0200000000000000000002",
    "req_ee0200000000000000000003",
    "req_ee0200000000000000000004",
];

/// What the nested case holds of each call, in the order of its request ids:
/// the second of its time (the 2nd of December 2026 at 04:00:0x UTC), its
/// tokens (input, output, cache read, cache write), the split of its cache
/// write, and what the example table makes of it, in whole currency units.
const NESTED: [(u64, [u64; 4], [u64; 2], &str); 4] = [
    (1_796_184_001, [1, 2, 3, 4], [2, 2], "0.0000225"),
    (1_796_184_003, [10, 20, 30, 40], [15, 25], "0.00047"),
    (1_796_184_004, [100, 200, 300, 400], [150, 250], "0.0047"),
    (
        1_796_184_006,
        [1000, 2000, 3000, 4000],
        [1500, 2500],
        "0.047",
    ),
];

fn nested_run(index: usize) -> Value {
    match index {
        0 => json!({"kind": "main"}),
        1 | 2 => json!({"kind": "agent", "id": CHILD, "parent": {"kind": "main"}}),
        _ => json!({
            "kind": "agent",
            "id": GRANDCHILD,
            "parent": {"kind": "agent", "id": CHILD}
        }),
    }
}

fn token_value(tokens: [u64; 4]) -> Value {
    json!({
        "input": tokens[0],
        "output": tokens[1],
        "cache_read": tokens[2],
        "cache_write": tokens[3],
        "total": tokens.iter().sum::<u64>(),
    })
}

/// The value of a call that is there.
fn there(value: Value) -> Value {
    json!({"value": value, "absent_reason": null})
}

/// The value of a call that is absent, and why.
fn absent(reason: &str) -> Value {
    json!({"value": null, "absent_reason": reason})
}

/// The reference of the table at `path`, as the core reads it and an export
/// writes it.
fn table_of(path: &Path) -> Value {
    let table = tokenprobe::infra::prices::read(path).expect("a table");
    let reference = table.reference();
    let sha256: String = reference
        .digest()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(sha256.len(), 64);
    json!({
        "version": reference.version().as_str(),
        "date": tokenprobe::infra::rfc3339::date_text(reference.date()),
        "currency": "usd",
        "sha256": sha256,
    })
}

/// The calls of the nested case as an export without a table writes them, over
/// the records alone.
fn assert_nested_calls_from_records(calls: &[Value]) {
    assert_eq!(calls.len(), 4);
    for (index, call) in calls.iter().enumerate() {
        let (second, tokens, split, _) = NESTED[index];
        assert_eq!(call["request_id"], NESTED_REQUESTS[index]);
        assert_eq!(call["session"], NESTED_SESSION);
        assert_eq!(call["run"], nested_run(index));
        assert_eq!(call["model"], "model-a");
        assert_eq!(
            call["occurred_at"],
            there(json!(format!("{second}000000000")))
        );
        assert_eq!(call["prompt"], there(json!(NESTED_PROMPT)));
        assert_eq!(call["presence"], "transcript_only");
        assert_eq!(call["tokens"], there(token_value(tokens)));
        assert_eq!(
            call["cache_write_split"],
            there(json!({"five_minutes": split[0], "one_hour": split[1]}))
        );
        // The records carry no cost: it is absent, and it is not 0.
        assert_eq!(call["reported_cost"], absent("not_carried"));
        assert_eq!(call["marks"], json!([]));
    }
}

// ---- the form of the document -----------------------------------------------

#[test]
fn an_export_is_a_header_a_line_for_each_call_and_an_end_that_counts_them() {
    let ledger = imported("form", "nested");

    let run = export(&ledger, &[]);
    let export = whole(&run);
    assert_eq!(export.lines.len(), 6);
    assert_eq!(export.calls.len(), 4);
    assert_eq!(export.end, json!({"kind": "end", "calls": 4}));
    // The lines are the header, the four calls and the end, in that order.
    assert!(export.lines[0].starts_with(r#"{"v":1,"kind":"header","#));
    for line in &export.lines[1..5] {
        assert!(
            line.starts_with(r#"{"kind":"call","request_id":"#),
            "{line}"
        );
    }
    assert_eq!(export.lines[5], r#"{"kind":"end","calls":4}"#);
    // Every line is a line: one JSON value, and no line break inside it.
    assert_eq!(run.stdout.matches('\n').count(), 6);

    assert_members_in_order(
        &export.lines[0],
        &[
            "v",
            "kind",
            "format",
            "ledger",
            "session",
            "conventions",
            "cost",
        ],
    );
    for line in &export.lines[1..5] {
        assert_members_in_order(line, &CALL_MEMBERS);
    }
}

#[test]
fn the_header_says_the_version_the_form_the_tokens_and_that_no_cost_was_computed() {
    let ledger = imported("header", "nested");

    let export = whole(&export(&ledger, &[]));
    assert_eq!(
        export.header,
        json!({
            "v": 1,
            "kind": "header",
            "format": "tokenprobe.calls",
            "ledger": {"from": "argument"},
            "session": null,
            "conventions": {"input": "excludes cache reads and cache writes"},
            "cost": {
                "computed": {"state": "not_computed", "reason": "no price table"},
                "notice": NOTICE
            }
        })
    );
}

#[test]
fn the_ledger_is_never_named_by_its_path() {
    let ledger = imported("no_path", "nested");

    for further in [vec![], vec!["--session", NESTED_SESSION]] {
        let run = export(&ledger, &further);
        let export = whole(&run);
        assert_eq!(export.header["ledger"], json!({"from": "argument"}));
        assert!(!run.stdout.contains(text_of(&ledger)), "{}", run.stdout);
        assert!(!run.stdout.contains("\"path\""), "{}", run.stdout);
    }
    // Not even when the path is not given as an argument.
    let run = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .args(["export", "--format", "json"])
        .env("TOKENPROBE_LEDGER", &ledger)
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA")
        .output()
        .expect("the program runs");
    let stdout = String::from_utf8(run.stdout).expect("text");
    assert!(run.status.success());
    assert!(stdout.contains(r#""ledger":{"from":"environment"}"#));
    assert!(!stdout.contains(text_of(&ledger)), "{stdout}");
}

#[test]
fn the_global_json_option_changes_nothing() {
    let ledger = imported("json_flag", "nested");

    let plain = export(&ledger, &[]);
    let json_run = in_ledger(&ledger, true, &["export", "--format", "json"]);
    assert_eq!(plain.stdout, json_run.stdout);
    assert_eq!(whole(&json_run).calls.len(), 4);
}

#[test]
fn the_same_ledger_gives_the_same_lines_in_the_order_of_the_request_ids() {
    let ledger = imported("order", "nested");
    import(&ledger, "two_sessions");
    import(&ledger, "split");

    let first = export(&ledger, &[]);
    let second = export(&ledger, &[]);
    assert_eq!(first.stdout, second.stdout);

    let calls = whole(&first).calls;
    assert_eq!(calls.len(), 12);
    let requests: Vec<&str> = calls
        .iter()
        .map(|call| call["request_id"].as_str().expect("a request id"))
        .collect();
    assert!(
        requests.windows(2).all(|pair| pair[0] < pair[1]),
        "{requests:?}"
    );
}

// ---- the values of a call, and the ones that are absent ----------------------

#[test]
fn without_a_table_each_call_has_its_values_and_no_cost_is_computed() {
    let ledger = imported("plain", "nested");

    let export = whole(&export(&ledger, &[]));
    assert_nested_calls_from_records(&export.calls);
    for call in &export.calls {
        // Not computed is not unpriced, and it is not a cost of 0: there is no
        // table and no value.
        assert_eq!(call["computed_cost"], json!({"state": "not_computed"}));
    }
}

#[test]
fn a_value_that_is_absent_is_null_with_its_reason_and_never_0() {
    // `split`: the records of its three calls carry no prompt; the second has no
    // split of its cache write, the third has no time.
    let ledger = imported("absent", "split");

    let run = export(&ledger, &[]);
    let export = whole(&run);
    assert_eq!(export.calls.len(), 3);
    for call in &export.calls {
        assert_eq!(call["prompt"], absent("not_carried"));
        assert_eq!(call["reported_cost"], absent("not_carried"));
    }
    assert_eq!(
        export.calls[0]["cache_write_split"],
        there(json!({"five_minutes": 15, "one_hour": 25}))
    );
    assert_eq!(export.calls[1]["cache_write_split"], absent("not_carried"));
    assert_eq!(export.calls[1]["tokens"], there(token_value([1, 2, 3, 40])));
    assert_eq!(
        export.calls[1]["occurred_at"],
        there(json!("1796205602000000000"))
    );
    assert_eq!(export.calls[2]["occurred_at"], absent("not_carried"));
    // A value that is absent is written as `null` with a reason; the member of
    // the value stays.
    assert!(
        run.stdout
            .contains(r#""occurred_at":{"value":null,"absent_reason":"not_carried"}"#)
    );
    assert!(!run.stdout.contains(r#""value":0"#), "{}", run.stdout);
}

#[test]
fn tokens_that_several_records_disagree_about_are_absent_with_that_reason() {
    let ledger = ledger_of_ambiguous_tokens("ambiguous");

    let table = prices_fixture("example-2026-12.json");
    let export = whole(&export_priced(&ledger, &table, &[]));
    assert_eq!(export.calls.len(), 1);
    let call = &export.calls[0];
    assert_eq!(call["presence"], "transcript_only");
    assert_eq!(call["tokens"], absent("ambiguous_transcript"));
    assert_eq!(call["cache_write_split"], absent("ambiguous_transcript"));
    assert_eq!(
        call["marks"],
        json!([{"kind": "several_transcript_observations", "count": 2}])
    );
    // The time is the records', and it is there; the call is unpriced because
    // its tokens are absent, and the cause is the same.
    assert_eq!(call["occurred_at"]["absent_reason"], Value::Null);
    assert_eq!(
        call["computed_cost"],
        json!({
            "state": "unpriced",
            "table": table_of(&table),
            "reason": "tokens_absent",
            "cause": "ambiguous_transcript"
        })
    );
}

// ---- the cost of a call -------------------------------------------------------

#[test]
fn with_a_table_each_call_is_priced_with_its_table_and_the_header_says_a_cost_was_computed() {
    let ledger = imported("priced", "nested");
    let table = prices_fixture("example-2026-12.json");

    let run = export_priced(&ledger, &table, &[]);
    let export = whole(&run);
    assert_eq!(
        export.header["cost"],
        json!({"computed": {"state": "computed"}, "notice": NOTICE})
    );
    assert_nested_calls_from_records_with_cost(&export.calls, &table);
    // Each call has the whole of the table's reference, not only its version.
    let reference = table_of(&table);
    assert_eq!(reference["version"], "example-2026-12");
    assert_eq!(reference["date"], "2026-12-01");
    assert_eq!(
        run.stdout.matches(&reference["sha256"].to_string()).count(),
        4
    );
    // The members of a priced cost are written in this order.
    let line = &export.lines[1];
    let expected = format!(
        r#""computed_cost":{{"state":"priced","table":{{"version":"example-2026-12","date":"2026-12-01","currency":"usd","sha256":{}}},"value":{{"currency":"usd","amount":"0.0000225"}}}}"#,
        reference["sha256"]
    );
    assert!(line.contains(&expected), "{line}");
}

fn assert_nested_calls_from_records_with_cost(calls: &[Value], table: &Path) {
    assert_eq!(calls.len(), 4);
    for (index, call) in calls.iter().enumerate() {
        assert_eq!(
            call["computed_cost"],
            json!({
                "state": "priced",
                "table": table_of(table),
                "value": {"currency": "usd", "amount": NESTED[index].3}
            }),
            "{}",
            call["request_id"]
        );
        assert_eq!(call["tokens"], there(token_value(NESTED[index].1)));
    }
}

#[test]
fn a_call_with_no_entry_for_its_model_is_unpriced_with_that_reason_and_has_no_value() {
    let ledger = imported("other_models", "nested");
    let table = prices_fixture("example-other-models.json");

    let export = whole(&export_priced(&ledger, &table, &[]));
    assert_eq!(export.calls.len(), 4);
    for call in &export.calls {
        assert_eq!(
            call["computed_cost"],
            json!({
                "state": "unpriced",
                "table": table_of(&table),
                "reason": "model_not_in_table"
            })
        );
        let cost = call["computed_cost"].as_object().expect("an object");
        assert!(!cost.contains_key("value"), "unpriced is not a cost of 0");
        assert!(!cost.contains_key("cause"));
    }
}

#[test]
fn a_call_no_period_of_the_table_holds_is_unpriced_with_that_reason() {
    let ledger = imported("ended", "nested");
    let table = prices_fixture("example-ended.json");

    let export = whole(&export_priced(&ledger, &table, &[]));
    for call in &export.calls {
        assert_eq!(call["computed_cost"]["state"], "unpriced");
        assert_eq!(call["computed_cost"]["reason"], "not_in_effect");
        assert_eq!(call["computed_cost"]["table"], table_of(&table));
    }
    // Another table is another reference.
    assert_ne!(
        table_of(&table),
        table_of(&prices_fixture("example-2026-12.json"))
    );
}

#[test]
fn a_call_that_lacks_what_pricing_needs_is_unpriced_with_the_reason_and_what_is_absent() {
    // `split`: a call priced, a call with cache writes and no split to price them
    // by, and a call with no time.
    let ledger = imported("unpriced", "split");
    let table = prices_fixture("example-2026-12.json");

    let export = whole(&export_priced(&ledger, &table, &[]));
    assert_eq!(export.calls.len(), 3);
    assert_eq!(
        export.calls[0]["computed_cost"],
        json!({
            "state": "priced",
            "table": table_of(&table),
            "value": {"currency": "usd", "amount": "0.000353"}
        })
    );
    assert_eq!(
        export.calls[1]["computed_cost"],
        json!({
            "state": "unpriced",
            "table": table_of(&table),
            "reason": "split_absent",
            "cause": "not_carried"
        })
    );
    assert_eq!(
        export.calls[2]["computed_cost"],
        json!({
            "state": "unpriced",
            "table": table_of(&table),
            "reason": "time_absent",
            "cause": "not_carried"
        })
    );
}

#[test]
fn a_table_that_cannot_be_used_is_refused_before_any_line_is_written() {
    let ledger = imported("bad_table", "nested");
    let missing = fresh_dir("bad_table_file").join("no-such-table.json");

    let run = export_priced(&ledger, &missing, &[]);
    let line = failure(&run);
    assert!(line.contains("no-such-table.json"), "{line}");

    let original =
        fs::read_to_string(prices_fixture("example-2026-12.json")).expect("the table is readable");
    let wrong = fresh_dir("bad_table_v2").join("prices.json");
    fs::write(&wrong, original.replacen(r#""v": 1"#, r#""v": 2"#, 1)).expect("written");
    let run = export_priced(&ledger, &wrong, &[]);
    assert!(failure(&run).contains("prices.json"));
}

#[test]
fn an_export_that_fails_after_it_began_keeps_its_lines_and_has_no_end() {
    // The first call is priced at the first period of the table, and the second
    // at a period whose prices are as large as a price may be, so that its cost
    // does not fit and the export stops there.
    let ledger = imported("overflow", "nested");
    let big = "9".repeat(38);
    let table = format!(
        r#"{{"v":1,"version":"example-overflow","date":"2026-12-01","currency":"usd",
"unit":"per_million_tokens","prices":[
{{"model":"model-a","from":"2026-01-01T00:00:00Z","until":"2026-12-02T04:00:03Z",
"input":"1","output":"2","cache_read":"0.5","cache_write_5m":"3","cache_write_1h":"5"}},
{{"model":"model-a","from":"2026-12-02T04:00:03Z",
"input":"{big}","output":"{big}","cache_read":"{big}","cache_write_5m":"{big}","cache_write_1h":"{big}"}}]}}"#
    );
    let path = fresh_dir("overflow_table").join("prices.json");
    fs::write(&path, table).expect("the table is written");

    let run = export_priced(&ledger, &path, &[]);
    assert_eq!(run.code, Some(2), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    // The header and the call before the one that failed, whole lines, and no end.
    assert_eq!(lines.len(), 2, "{:?}", run.stdout);
    assert!(run.stdout.ends_with('\n'));
    let header: Value = serde_json::from_str(lines[0]).expect("a line of JSON");
    let call: Value = serde_json::from_str(lines[1]).expect("a line of JSON");
    assert_eq!(header["kind"], "header");
    assert_eq!(call["kind"], "call");
    assert_eq!(call["request_id"], NESTED_REQUESTS[0]);
    assert_eq!(call["computed_cost"]["state"], "priced");
    assert!(!run.stdout.contains(r#""kind":"end""#));
    let line = run.stderr.trim_end_matches('\n');
    assert!(!line.contains('\n'), "{line:?}");
    assert!(line.starts_with("tokenprobe: "), "{line:?}");
}

// ---- what the calls carry about themselves -----------------------------------

/// The events of the nested case with the input tokens of the first call
/// written as 5, where the records say 1.
fn events_with_other_input() -> String {
    let original = nested_events();
    let body = original.replacen(
        r#"{"key":"input_tokens","value":{"intValue":1}}"#,
        r#"{"key":"input_tokens","value":{"intValue":5}}"#,
        1,
    );
    assert_ne!(body, original, "the number was changed");
    body
}

fn ledger_with_differing_tokens(name: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    assert_eq!(receive_new(&ledger, &events_with_other_input()), 4);
    import(&ledger, "nested");
    ledger
}

#[test]
fn a_call_the_two_paths_give_different_tokens_for_carries_its_finding_with_both_values() {
    let ledger = ledger_with_differing_tokens("differing");

    let export = whole(&export(&ledger, &[]));
    assert_eq!(export.calls.len(), 4);
    let first = &export.calls[0];
    assert_eq!(first["presence"], "both");
    // The call's tokens are the event's, and the finding keeps the two.
    assert_eq!(first["tokens"], there(token_value([5, 2, 3, 4])));
    assert_eq!(
        first["marks"],
        json!([{
            "kind": "tokens_differ",
            "event": token_value([5, 2, 3, 4]),
            "transcript": token_value([1, 2, 3, 4])
        }])
    );
    // The events carry the cost the provider reported, in millionths.
    for (index, call) in export.calls.iter().enumerate() {
        let micros = ["0.001", "0.002", "0.003", "0.004"][index];
        assert_eq!(
            call["reported_cost"],
            there(json!({"currency": "usd", "amount": micros}))
        );
        assert_eq!(call["presence"], "both");
        if index > 0 {
            assert_eq!(call["marks"], json!([]));
        }
    }
}

#[test]
fn a_call_with_a_finding_is_priced_from_the_values_the_call_uses() {
    let ledger = ledger_with_differing_tokens("differing_priced");
    let table = prices_fixture("example-2026-12.json");

    let export = whole(&export_priced(&ledger, &table, &[]));
    // 5 input, 2 output, 3 cache read and 2 + 2 cache write, in the first period
    // of the table: 5 + 4 + 1.5 + 6 + 10 millionths.
    assert_eq!(
        export.calls[0]["computed_cost"]["value"],
        json!({"currency": "usd", "amount": "0.0000265"})
    );
    assert_eq!(export.calls[0]["marks"][0]["kind"], "tokens_differ");
    for (index, call) in export.calls.iter().enumerate().skip(1) {
        assert_eq!(call["computed_cost"]["value"]["amount"], NESTED[index].3);
    }
}

/// A made-up session whose single call has two records of different tokens,
/// and no event.
fn ledger_of_ambiguous_tokens(name: &str) -> PathBuf {
    const SESSION: &str = "f1000000-0000-4000-8000-000000000000";
    const PROMPT: &str = "f1000000-0000-4000-8000-0000000000b1";
    let prompt = json!({
        "type": "user",
        "uuid": "f1000000-0000-4000-8000-0000000000a1",
        "parentUuid": null,
        "promptId": PROMPT,
        "sessionId": SESSION,
        "timestamp": "2026-12-02T08:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"}
    });
    let response = |line: u8, message: u8, input: u64| {
        json!({
            "type": "assistant",
            "uuid": format!("f1000000-0000-4000-8000-0000000000a{line}"),
            "parentUuid": "f1000000-0000-4000-8000-0000000000a1",
            "timestamp": format!("2026-12-02T08:00:0{line}.000Z"),
            "sessionId": SESSION,
            "requestId": "req_ff0200000000000000000001",
            "message": {
                "id": format!("msg_ff01{}{message}", "0".repeat(19)),
                "model": "model-a",
                "role": "assistant",
                "content": [{"type": "text", "text": "placeholder"}],
                "stop_reason": "end_turn",
                "usage": {
                    "input_tokens": input,
                    "output_tokens": 2,
                    "cache_read_input_tokens": 3,
                    "cache_creation_input_tokens": 0
                }
            }
        })
    };
    let lines = [prompt, response(2, 1, 1), response(3, 2, 9)];
    let records = fresh_dir(&format!("{name}-records"));
    let body: Vec<String> = lines.iter().map(Value::to_string).collect();
    fs::write(
        records.join(format!("{SESSION}.jsonl")),
        body.join("\n") + "\n",
    )
    .expect("the record is written");
    let ledger = fresh_dir(name);
    import_path(&ledger, &records);
    ledger
}

// ---- the range ----------------------------------------------------------------

#[test]
fn a_session_narrows_the_calls_and_the_header_names_it() {
    let ledger = imported("session", "nested");
    import(&ledger, "two_sessions");

    let whole_ledger = whole(&export(&ledger, &[]));
    assert_eq!(whole_ledger.header["session"], Value::Null);
    assert_eq!(whole_ledger.calls.len(), 9);

    let one = whole(&export(&ledger, &["--session", SESSION_A]));
    assert_eq!(one.header["session"], SESSION_A);
    assert_eq!(one.calls.len(), 3);
    assert_eq!(one.end, json!({"kind": "end", "calls": 3}));
    for call in &one.calls {
        assert_eq!(call["session"], SESSION_A);
    }

    let nested = whole(&export(&ledger, &["--session", NESTED_SESSION]));
    assert_nested_calls_from_records(&nested.calls);
}

#[test]
fn a_session_with_no_call_is_a_header_and_an_end_of_no_calls() {
    let ledger = imported("session_none", "nested");

    let run = export(&ledger, &["--session", "no-such-session"]);
    let export = whole(&run);
    assert_eq!(export.lines.len(), 2);
    assert_eq!(export.header["session"], "no-such-session");
    assert_eq!(export.end, json!({"kind": "end", "calls": 0}));
}

#[test]
fn an_empty_ledger_is_a_header_and_an_end_of_no_calls() {
    let ledger = fresh_dir("empty");

    let run = export(&ledger, &[]);
    let export = whole(&run);
    assert_eq!(export.lines.len(), 2);
    assert!(export.calls.is_empty());
    assert_eq!(export.lines[1], r#"{"kind":"end","calls":0}"#);

    // With a table, the header says a cost is computed, though there is no call.
    let table = prices_fixture("example-2026-12.json");
    let priced = whole(&export_priced(&ledger, &table, &[]));
    assert_eq!(priced.lines.len(), 2);
    assert_eq!(
        priced.header["cost"]["computed"],
        json!({"state": "computed"})
    );
}

#[test]
fn an_empty_session_id_is_refused_with_exit_2() {
    let ledger = fresh_dir("empty_session");
    let run = export(&ledger, &["--session", ""]);
    assert!(failure(&run).contains("--session"));
}

// ---- what is never in an export -----------------------------------------------

#[test]
fn nothing_the_work_said_is_in_an_export() {
    // The events carry an e-mail address, and the records the text of the
    // prompts and of the answers (each a made-up marker).
    let ledger = fresh_dir("no_text");
    assert_eq!(receive_new(&ledger, &nested_events()), 4);
    import(&ledger, "nested");

    let table = prices_fixture("example-2026-12.json");
    let run = export_priced(&ledger, &table, &[]);
    let export = whole(&run);
    assert_eq!(export.calls.len(), 4);
    for marker in ["marker-email", "placeholder", "user.email", "content"] {
        assert!(
            !run.stdout.contains(marker),
            "{marker} is in {}",
            run.stdout
        );
    }
    // What the calls are written with is what is named in the crate doc, and no
    // more.
    for call in &export.calls {
        let mut members: Vec<&str> = call
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        members.sort_unstable();
        let mut expected: Vec<&str> = CALL_MEMBERS.to_vec();
        expected.sort_unstable();
        assert_eq!(members, expected);
    }
}

// ---- errors ---------------------------------------------------------------------

#[test]
fn a_format_is_required_and_only_json_is_known() {
    let ledger = imported("formats", "nested");

    let missing = in_ledger(&ledger, false, &["export"]);
    assert!(usage_error(&missing).contains("--format"));
    for value in ["otel-genai", "csv", "JSON", ""] {
        let run = in_ledger(&ledger, false, &["export", "--format", value]);
        let text = usage_error(&run);
        assert!(text.contains("--format"), "{value:?}: {text}");
    }
    // The global option is not a format.
    let json_only = in_ledger(&ledger, true, &["export"]);
    assert!(usage_error(&json_only).contains("--format"));
}

#[test]
fn a_directory_that_does_not_exist_is_exit_2_and_nothing_is_created() {
    let parent = fresh_dir("no_ledger");
    let ledger = parent.join("absent");
    let run = export(&ledger, &[]);
    let line = failure(&run);
    assert!(line.contains("no ledger"), "{line}");
    assert!(line.contains("import"), "{line}");
    assert!(!ledger.exists(), "{} was created", ledger.display());
}

#[test]
fn a_ledger_that_cannot_be_located_is_exit_2() {
    let run = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .args(["export", "--format", "json"])
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA")
        .output()
        .expect("the program runs");
    assert_eq!(run.status.code(), Some(2));
    assert!(run.stdout.is_empty());
}

#[test]
#[cfg(target_os = "linux")]
fn an_output_that_cannot_be_written_is_exit_2_and_says_so() {
    let ledger = imported("full", "nested");
    // Every write to this device fails.
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("the device is there");
    let output = command(&ledger, false, &["export", "--format", "json"])
        .stdout(full)
        .output()
        .expect("the program runs");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("standard error is text");
    assert!(
        stderr.starts_with("tokenprobe: the output cannot be written"),
        "{stderr}"
    );
    assert_eq!(stderr.trim_end_matches('\n').matches('\n').count(), 0);
}

// ---- a large ledger ---------------------------------------------------------------

/// How many calls the large ledger holds.
const MANY: usize = 10_000;

/// A ledger of one session of `MANY` calls of the model the example table
/// prices, made once for the tests that need it.
fn large_ledger() -> &'static Path {
    static LEDGER: OnceLock<PathBuf> = OnceLock::new();
    LEDGER
        .get_or_init(|| {
            const SESSION: &str = "f2000000-0000-4000-8000-000000000000";
            let mut lines = vec![
                json!({
                    "type": "user",
                    "uuid": "f2000000-0000-4000-8000-0000000000a1",
                    "parentUuid": null,
                    "promptId": "f2000000-0000-4000-8000-0000000000b1",
                    "sessionId": SESSION,
                    "timestamp": "2026-12-02T08:00:00.000Z",
                    "message": {"role": "user", "content": "placeholder"}
                })
                .to_string(),
            ];
            for number in 0..MANY {
                lines.push(
                    json!({
                        "type": "assistant",
                        "uuid": format!("f2000000-0000-4000-8000-{number:012}"),
                        "parentUuid": "f2000000-0000-4000-8000-0000000000a1",
                        "timestamp": "2026-12-02T08:00:01.000Z",
                        "sessionId": SESSION,
                        "requestId": format!("req_{number:08}"),
                        "message": {
                            "id": format!("msg_{number:08}"),
                            "model": "model-a",
                            "role": "assistant",
                            "content": [{"type": "text", "text": "placeholder"}],
                            "stop_reason": "end_turn",
                            "usage": {
                                "input_tokens": 1,
                                "output_tokens": 2,
                                "cache_read_input_tokens": 3,
                                "cache_creation_input_tokens": 0
                            }
                        }
                    })
                    .to_string(),
                );
            }
            let records = fresh_dir("large-records");
            fs::write(
                records.join(format!("{SESSION}.jsonl")),
                lines.join("\n") + "\n",
            )
            .expect("the record is written");
            let ledger = fresh_dir("large");
            import_path(&ledger, &records);
            ledger
        })
        .as_path()
}

#[test]
fn a_large_ledger_is_exported_a_line_for_each_call_in_order() {
    let table = prices_fixture("example-2026-12.json");
    let run = export_priced(large_ledger(), &table, &[]);
    let export = whole(&run);
    assert_eq!(export.lines.len(), MANY + 2);
    assert_eq!(export.end, json!({"kind": "end", "calls": MANY}));
    for (number, call) in export.calls.iter().enumerate() {
        assert_eq!(call["request_id"], format!("req_{number:08}"));
        // 1 input, 2 output and 3 cache read in the second period of the table:
        // 2 + 8 + 3 millionths.
        assert_eq!(call["computed_cost"]["state"], "priced");
        assert_eq!(call["computed_cost"]["value"]["amount"], "0.000013");
    }
}

#[test]
#[cfg(unix)]
fn an_output_whose_reader_has_gone_is_exit_2() {
    use std::process::Stdio;

    // The output is far larger than a pipe holds, so the program is still
    // writing when the reader goes.
    let mut child = command(large_ledger(), false, &["export", "--format", "json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program runs");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("the program ends");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("standard error is text");
    assert!(
        stderr.starts_with("tokenprobe: the output cannot be written"),
        "{stderr}"
    );
}
