//! `tokenprobe export`, in both its formats (`json`, then `otel-genai` from the
//! section "the form otel-genai" on), run as a program over the core's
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

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use serde_json::{Value, json};
use tokenprobe::infra::ledger::open;
use tokenprobe::infra::otel_genai as genai;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod members;
use members::{assert_members_in_order, call_members};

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

/// The end line of an export of `calls` calls with no damaged file.
fn end_of(calls: usize) -> Value {
    json!({
        "kind": "end",
        "calls": calls,
        "damaged_files": {"count": 0, "files": []},
        "place_damaged_files": {"count": 0, "files": []}
    })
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
    assert_eq!(header["v"], 2);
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

/// The time of a call of the nested case as an export writes it: RFC 3339 in
/// UTC, a whole second, in the minute 04:00 of the 2nd of December 2026, the
/// second being the distance of `second` from 04:00:00.
fn nested_time(second: u64) -> String {
    format!("2026-12-02T04:00:{:02}Z", second - 1_796_184_000)
}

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
        assert_eq!(call["occurred_at"], there(json!(nested_time(second))));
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
    assert_eq!(export.end, end_of(4));
    // The lines are the header, the four calls and the end, in that order.
    assert!(export.lines[0].starts_with(r#"{"v":2,"kind":"header","#));
    for line in &export.lines[1..5] {
        assert!(
            line.starts_with(r#"{"kind":"call","request_id":"#),
            "{line}"
        );
    }
    assert_eq!(
        export.lines[5],
        concat!(
            r#"{"kind":"end","calls":4,"damaged_files":{"count":0,"files":[]},"#,
            r#""place_damaged_files":{"count":0,"files":[]}}"#
        )
    );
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
        assert_members_in_order(line, &call_members());
    }
}

#[test]
fn the_header_says_the_version_the_form_the_tokens_the_times_and_that_no_cost_was_computed() {
    let ledger = imported("header", "nested");

    let export = whole(&export(&ledger, &[]));
    assert_eq!(
        export.header,
        json!({
            "v": 2,
            "kind": "header",
            "format": "tokenprobe.calls",
            "ledger": {"from": "argument"},
            "session": null,
            "conventions": {
                "input": "excludes cache reads and cache writes",
                "time": "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one",
                "work": "the part of report --by work the call is summed in, by the name of that part: `groups`, with `work`, the id of the piece of work the call's place names (the last work placement of the call, else the last work placement of the prompt the call's route reached, else that prompt's place by its stamp and by the marks of tokenprobe's tools that reach it), `tie`, the part of the group the call is summed in (`record` or `estimate`, never added into one figure), `by`, what put it there (`stamp`, `tool_mark` or `placement`), and for a placement its `basis` (estimate, stated or test; only estimate is summed in `estimate`); `outside`, with the `reason` that prompt is in none (stamped_none, sources_disagree, marks_disagree, stamp_undecided, stamp_missing, submission_not_seen), or the `reason` the route of a call of a subagent's run reached no prompt (run_start_not_seen, run_start_not_carried, run_start_disputed, run_start_loops, tool_call_not_seen, tie_disputed, tool_use_disputed, tool_call_run_disagrees, tool_call_prompt_not_carried, tool_call_prompt_unreadable, tool_call_prompts_disagree, instruction_not_seen, instruction_disputed, instruction_prompt_not_carried, instruction_not_confirmed, instruction_from_run, instruction_not_reached, instruction_opening_not_unique), or the `reason` placed_none, with the `basis` of the work placement that put the call in no work, or placement_broken, with the `subject` (call or prompt) whose work placements are not one chain; or `no_prompt`, for a call placed as a call of the main run (one of the main run, or a response of it copied into a subagent's file), with the `reason` that says which of the event and the transcript carried no prompt id (event_carried_none, transcript_carried_none, event_carried_none_transcript_not_read); the lines of each part, and of each tie of a group, add up to that part of report --by work",
                "placed": "the route the call was placed through: a call of the main run, and a response of it copied into a subagent's file, by its own prompt id, a call of a subagent's run by the instruction it answers; `steps`, the runs the route went up, each a `start` (the run answered its opening instruction: `started_by`, the tool call that started it, made in the run `started_in`) or a `copied` (a response of the run `starter` copied into the run's file); `end`, where the route ended: `own_prompt`, `no_prompt`, `tool_call` (a tool call of the main run, `reached_through`, whose records named the prompt: `prompt_from` hook, transcript or both), `instruction` (a later instruction of the main run, sent by its tool calls `instructed_by`) or `stopped` (`stopped_at`, the run or tool call it stopped at, the sending run for instruction_from_run; the reason is `work.reason`, or `late.base.reason` when a work placement holds); `prompt`, the prompt the route reached, which the line's `prompt`, the id the call carried, can differ from; `marks`, the marks of tokenprobe's tools that reach the prompt the route reached, each with the id of the tool `call` that made it, what it `says` and the `work` it names (null for a stop), empty when the route reached no prompt; `late`, the work placements that hold over the place, null when none does: the `subject` (call or prompt) of the one that holds, its `method`, `writer`, `batch`, `key` and `placed_at`, the time it was received, or, when they are not one chain, the `subject` and how (`broken`: branch, unreached or unread), each with `base`, the place without work placements, written as `work` is; a member that does not apply is null"
            },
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
    // 1796205602 seconds after the epoch: 10:00:02 UTC on the 2nd of December
    // 2026, a whole second, so no fraction.
    assert_eq!(
        export.calls[1]["occurred_at"],
        there(json!("2026-12-02T10:00:02Z"))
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
    assert_eq!(one.end, end_of(3));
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
    assert_eq!(export.end, end_of(0));
}

#[test]
fn an_empty_ledger_is_a_header_and_an_end_of_no_calls() {
    let ledger = fresh_dir("empty");
    // A directory with nothing in it is not a ledger; opening it to write
    // makes one.
    open(&ledger).expect("the ledger is made");

    let run = export(&ledger, &[]);
    let export = whole(&run);
    assert_eq!(export.lines.len(), 2);
    assert!(export.calls.is_empty());
    assert_eq!(
        export.lines[1],
        concat!(
            r#"{"kind":"end","calls":0,"damaged_files":{"count":0,"files":[]},"#,
            r#""place_damaged_files":{"count":0,"files":[]}}"#
        )
    );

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
        let mut expected: Vec<&str> = call_members();
        expected.sort_unstable();
        assert_eq!(members, expected);
    }
}

// ---- errors ---------------------------------------------------------------------

#[test]
fn a_format_is_required_and_only_the_formats_the_parser_lists_are_known() {
    let ledger = imported("formats", "nested");

    let missing = in_ledger(&ledger, false, &["export"]);
    assert!(usage_error(&missing).contains("--format"));
    for value in ["csv", "JSON", "otel_genai", ""] {
        let run = in_ledger(&ledger, false, &["export", "--format", value]);
        let text = usage_error(&run);
        assert!(text.contains("--format"), "{value:?}: {text}");
    }
    // The global option is not a format.
    let json_only = in_ledger(&ledger, true, &["export"]);
    assert!(usage_error(&json_only).contains("--format"));
}

#[test]
fn a_directory_that_is_not_a_ledger_is_exit_2_and_nothing_is_created() {
    let parent = fresh_dir("no_ledger");
    let ledger = parent.join("absent");
    let run = export(&ledger, &[]);
    let line = failure(&run);
    assert!(line.contains("is not a ledger"), "{line}");
    assert!(line.contains("import"), "{line}");
    assert!(!ledger.exists(), "{} was created", ledger.display());
    // A directory that is there and holds nothing is not a ledger either, and
    // nothing is laid out in it.
    let empty = parent.join("empty");
    fs::create_dir(&empty).expect("a directory");
    let line = failure(&export(&empty, &[])).to_owned();
    assert!(line.contains("is not a ledger"), "{line}");
    assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
}

#[test]
fn a_damaged_file_is_counted_in_the_end_line_and_told_on_standard_error() {
    let ledger = imported("damaged", "nested");
    let mut pending = vec![ledger.join("facts")];
    let mut damaged = None;
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if damaged.is_none() {
                fs::write(&path, "{").expect("damaged");
                damaged = Some(path);
            }
        }
    }
    assert!(damaged.is_some());
    for arguments in [&["--format", "json"][..], &["--format", "otel-genai"][..]] {
        let mut all = vec!["export"];
        all.extend_from_slice(arguments);
        let run = in_ledger(&ledger, false, &all);
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert!(
            run.stderr
                .contains("1 file of the ledger could not be read"),
            "{arguments:?}: {}",
            run.stderr
        );
    }
    let run = export(&ledger, &[]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let last = run.stdout.lines().last().expect("an end line");
    let end: Value = serde_json::from_str(last).expect("JSON");
    assert_eq!(end["calls"], 3);
    assert_eq!(end["damaged_files"]["count"], 1);
    let path = end["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("facts/"), "{path}");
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

// ---- the form otel-genai ----------------------------------------------------------

/// What the notice says when two calls were left out.
const NOTICE_OF_TWO: &str = "tokenprobe: notice: 2 calls have no time and were not exported as spans; export --format json carries them\n";

/// `export --format otel-genai` with these further arguments.
fn export_otel(ledger: &Path, further: &[&str]) -> Run {
    let mut arguments = vec!["export", "--format", "otel-genai"];
    arguments.extend_from_slice(further);
    in_ledger(ledger, false, &arguments)
}

/// `export --format otel-genai --prices <table>` with these further arguments.
fn export_otel_priced(ledger: &Path, table: &Path, further: &[&str]) -> Run {
    let mut arguments = vec!["--prices", text_of(table)];
    arguments.extend_from_slice(further);
    export_otel(ledger, &arguments)
}

/// The lines of an export of spans, each of them JSON on its own and a trace.
/// The run answered: exit 0, and the lines end in a line break.
fn otel_lines(run: &Run) -> Vec<Value> {
    assert_eq!(
        run.code,
        Some(0),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert!(
        run.stdout.is_empty() || run.stdout.ends_with('\n'),
        "{:?}",
        run.stdout
    );
    run.stdout
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).expect("each line is JSON on its own");
            assert!(value["resourceSpans"].is_array(), "{line}");
            value
        })
        .collect()
}

fn genai_span(line: &Value) -> &Value {
    &line["resourceSpans"][0]["scopeSpans"][0]["spans"][0]
}

fn genai_scope(line: &Value) -> &Value {
    &line["resourceSpans"][0]["scopeSpans"][0]["scope"]
}

/// The value of the attribute `key` of a span or of a scope, when it has one.
fn genai_attribute<'a>(owner: &'a Value, key: &str) -> Option<&'a Value> {
    owner["attributes"]
        .as_array()?
        .iter()
        .find(|entry| entry["key"] == key)
        .map(|entry| &entry["value"])
}

fn genai_keys(owner: &Value) -> Vec<&str> {
    owner["attributes"]
        .as_array()
        .expect("attributes")
        .iter()
        .map(|entry| entry["key"].as_str().expect("a key"))
        .collect()
}

fn string_value(text: &str) -> Value {
    json!({ "stringValue": text })
}

fn int_value(number: u64) -> Value {
    json!({ "intValue": number.to_string() })
}

/// How many calls of an export in the form json have a time.
fn json_calls_with_time(ledger: &Path, further: &[&str]) -> usize {
    whole(&export(ledger, further))
        .calls
        .iter()
        .filter(|call| call["occurred_at"]["value"].is_string())
        .count()
}

/// Whether `text` is `length` digits of hexadecimal, lower case, not all 0.
fn is_id(text: &str, length: usize) -> bool {
    text.len() == length
        && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        && text.chars().any(|c| c != '0')
}

/// What one call of a made-up session record holds: the time it was written at,
/// when it has one, and its counts (input, output, cache read, cache write).
struct RecordedCall {
    time: Option<&'static str>,
    usage: [u64; 4],
}

/// A made-up session whose calls are these, in the order of their request ids,
/// imported into a new ledger. A call with no time has no `timestamp` member.
fn ledger_of_recorded_calls(name: &str, calls: &[RecordedCall]) -> PathBuf {
    const SESSION: &str = "f3000000-0000-4000-8000-000000000000";
    let mut lines = vec![json!({
        "type": "user",
        "uuid": "f3000000-0000-4000-8000-0000000000a1",
        "parentUuid": null,
        "promptId": "f3000000-0000-4000-8000-0000000000b1",
        "sessionId": SESSION,
        "timestamp": "2026-12-02T09:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"}
    })];
    for (number, call) in calls.iter().enumerate() {
        let mut line = json!({
            "type": "assistant",
            "uuid": format!("f3000000-0000-4000-8000-{:012}", number + 1),
            "parentUuid": "f3000000-0000-4000-8000-0000000000a1",
            "sessionId": SESSION,
            "requestId": format!("req_f3{number:06}"),
            "message": {
                "id": format!("msg_f3{number:06}"),
                "model": "model-a",
                "role": "assistant",
                "content": [{"type": "text", "text": "placeholder"}],
                "stop_reason": "end_turn",
                "usage": {
                    "input_tokens": call.usage[0],
                    "output_tokens": call.usage[1],
                    "cache_read_input_tokens": call.usage[2],
                    "cache_creation_input_tokens": call.usage[3]
                }
            }
        });
        if let (Some(time), Some(object)) = (call.time, line.as_object_mut()) {
            object.insert("timestamp".to_owned(), json!(time));
        }
        lines.push(line);
    }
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

#[test]
fn an_export_is_a_trace_of_one_span_to_a_line_for_each_call_with_a_time_and_nothing_else() {
    let ledger = imported("otel_form", "nested");

    let run = export_otel(&ledger, &[]);
    let lines = otel_lines(&run);
    assert_eq!(lines.len(), 4);
    assert_eq!(run.stdout.matches('\n').count(), 4);
    // Nothing is said on standard error when no call was left out.
    assert_eq!(run.stderr, "");
    for (index, line) in lines.iter().enumerate() {
        // No header and no end: a line is a trace and nothing else.
        let object = line.as_object().expect("an object");
        assert_eq!(object.len(), 1);
        assert!(object.contains_key("resourceSpans"));
        assert_eq!(line["resourceSpans"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            line["resourceSpans"][0]["resource"]["attributes"],
            json!([{"key": "service.name", "value": {"stringValue": "tokenprobe"}}])
        );
        assert_eq!(
            line["resourceSpans"][0]["scopeSpans"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            line["resourceSpans"][0]["scopeSpans"][0]["spans"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        let span = genai_span(line);
        assert_eq!(span["name"], "chat model-a");
        assert_eq!(span["kind"], 3);
        // The span starts and ends at the time of the call, in a string.
        let second = NESTED[index].0;
        assert_eq!(
            span["startTimeUnixNano"],
            json!(format!("{second}000000000"))
        );
        assert_eq!(span["endTimeUnixNano"], span["startTimeUnixNano"]);
        assert_eq!(
            genai_attribute(span, genai::REQUEST_ID),
            Some(&string_value(NESTED_REQUESTS[index]))
        );
        assert_eq!(
            genai_attribute(span, genai::CONVERSATION_ID),
            Some(&string_value(NESTED_SESSION))
        );
        assert_eq!(
            genai_attribute(span, genai::OPERATION_NAME),
            Some(&string_value("chat"))
        );
        assert_eq!(
            genai_attribute(span, genai::PROVIDER_NAME),
            Some(&string_value("anthropic"))
        );
        assert_eq!(
            genai_attribute(span, genai::RESPONSE_MODEL),
            Some(&string_value("model-a"))
        );
    }
    // Members of a line are written in the order of OTLP's form.
    assert_members_in_order(
        run.stdout.lines().next().expect("a line"),
        &[
            "resourceSpans",
            "resource",
            "scopeSpans",
            "scope",
            "spans",
            "traceId",
            "spanId",
            "name",
            "kind",
            "startTimeUnixNano",
            "endTimeUnixNano",
            "attributes",
        ],
    );
}

#[test]
fn the_input_of_the_conventions_includes_the_cache_and_the_ledgers_input_is_kept() {
    let ledger = imported("otel_conversion", "nested");

    let run = export_otel(&ledger, &[]);
    let lines = otel_lines(&run);
    assert_eq!(lines.len(), 4);
    for (index, line) in lines.iter().enumerate() {
        let tokens = NESTED[index].1;
        let span = genai_span(line);
        assert_eq!(
            genai_attribute(span, genai::USAGE_INPUT_TOKENS),
            Some(&int_value(tokens[0] + tokens[2] + tokens[3])),
            "the ledger's input, the cache reads and the cache writes"
        );
        assert_eq!(
            genai_attribute(span, genai::USAGE_OUTPUT_TOKENS),
            Some(&int_value(tokens[1]))
        );
        assert_eq!(
            genai_attribute(span, genai::USAGE_CACHE_READ_INPUT_TOKENS),
            Some(&int_value(tokens[2]))
        );
        assert_eq!(
            genai_attribute(span, genai::USAGE_CACHE_WRITE_INPUT_TOKENS),
            Some(&int_value(tokens[3]))
        );
        assert_eq!(
            genai_attribute(span, genai::INPUT_TOKENS_EXCLUDING_CACHE),
            Some(&int_value(tokens[0]))
        );
        // The conversion and the version are on every line, in its scope.
        let scope = genai_scope(line);
        assert_eq!(
            genai_attribute(scope, genai::SCOPE_CONVERSION_INPUT_TOKENS),
            Some(&string_value(genai::CONVERSION_TEXT))
        );
        assert_eq!(
            genai_attribute(scope, genai::SCOPE_SEMCONV_GENAI),
            Some(&string_value(genai::SEMCONV_VERSION))
        );
        assert_eq!(
            genai_attribute(scope, genai::SCOPE_SPAN_TIME),
            Some(&string_value(genai::SPAN_TIME_TEXT))
        );
        assert_eq!(
            genai_attribute(scope, genai::SCOPE_CALLS_WITHOUT_TIME),
            Some(&int_value(0))
        );
    }
    // The text of the conversion says what it is.
    assert!(genai::CONVERSION_TEXT.contains("cache_read"));
    assert!(genai::CONVERSION_TEXT.contains("cache_write"));
    assert_eq!(genai::SEMCONV_VERSION, "0.1.0");
}

#[test]
fn every_attribute_is_a_name_of_the_conventions_or_in_the_namespace() {
    let ledger = imported("otel_names", "nested");
    import(&ledger, "two_sessions");
    import(&ledger, "split");
    let table = prices_fixture("example-2026-12.json");

    for run in [
        export_otel(&ledger, &[]),
        export_otel_priced(&ledger, &table, &[]),
    ] {
        let lines = otel_lines(&run);
        // The four calls of `nested`, the five of `two_sessions` and the two of
        // `split` that have a time (the third of `split` has none).
        assert_eq!(lines.len(), 11);
        for line in &lines {
            for key in genai_keys(genai_span(line)) {
                assert!(
                    genai::GEN_AI_ATTRIBUTES.contains(&key) || key.starts_with(genai::NAMESPACE),
                    "{key}"
                );
            }
            // The scope is the project's own: its attributes are exactly the
            // listed ones.
            let scope_keys: BTreeSet<&str> = genai_keys(genai_scope(line)).into_iter().collect();
            let listed: BTreeSet<&str> = genai::SCOPE_ATTRIBUTES.iter().copied().collect();
            assert_eq!(scope_keys, listed);
        }
    }
}

#[test]
fn a_cache_count_of_0_has_no_attribute_and_one_that_is_not_0_has() {
    let ledger = ledger_of_recorded_calls(
        "otel_zero_cache",
        &[
            RecordedCall {
                time: Some("2026-12-02T09:00:01.000Z"),
                usage: [5, 6, 0, 0],
            },
            RecordedCall {
                time: Some("2026-12-02T09:00:02.000Z"),
                usage: [5, 6, 7, 0],
            },
            RecordedCall {
                time: Some("2026-12-02T09:00:03.000Z"),
                usage: [5, 6, 0, 8],
            },
        ],
    );

    let lines = otel_lines(&export_otel(&ledger, &[]));
    assert_eq!(lines.len(), 3);
    let read = |index: usize| {
        genai_attribute(
            genai_span(&lines[index]),
            genai::USAGE_CACHE_READ_INPUT_TOKENS,
        )
    };
    let write = |index: usize| {
        genai_attribute(
            genai_span(&lines[index]),
            genai::USAGE_CACHE_WRITE_INPUT_TOKENS,
        )
    };
    let input =
        |index: usize| genai_attribute(genai_span(&lines[index]), genai::USAGE_INPUT_TOKENS);
    assert_eq!((read(0), write(0)), (None, None));
    assert_eq!(input(0), Some(&int_value(5)));
    assert_eq!((read(1), write(1)), (Some(&int_value(7)), None));
    assert_eq!(input(1), Some(&int_value(12)));
    assert_eq!((read(2), write(2)), (None, Some(&int_value(8))));
    assert_eq!(input(2), Some(&int_value(13)));
}

#[test]
fn tokens_that_are_absent_have_no_usage_attribute_and_say_why() {
    let ledger = ledger_of_ambiguous_tokens("otel_absent_tokens");

    let lines = otel_lines(&export_otel(&ledger, &[]));
    assert_eq!(lines.len(), 1);
    let span = genai_span(&lines[0]);
    for key in genai_keys(span) {
        assert!(!key.starts_with("gen_ai.usage."), "{key}");
    }
    assert_eq!(
        genai_attribute(span, genai::INPUT_TOKENS_EXCLUDING_CACHE),
        None
    );
    assert_eq!(
        genai_attribute(span, genai::TOKENS_ABSENT),
        Some(&string_value("ambiguous_transcript"))
    );
    assert_eq!(
        genai_attribute(span, genai::MARKS),
        Some(&json!({"arrayValue": {"values": [
            {"stringValue": "several_transcript_observations"}
        ]}}))
    );
}

#[test]
fn calls_with_no_time_are_not_spans_and_are_told_once_on_standard_error_with_exit_0() {
    let ledger = ledger_of_recorded_calls(
        "otel_no_time",
        &[
            RecordedCall {
                time: Some("2026-12-02T09:00:01.000Z"),
                usage: [1, 2, 3, 4],
            },
            RecordedCall {
                time: None,
                usage: [1, 2, 3, 4],
            },
            RecordedCall {
                time: Some("2026-12-02T09:00:03.000Z"),
                usage: [1, 2, 3, 4],
            },
            RecordedCall {
                time: None,
                usage: [1, 2, 3, 4],
            },
            RecordedCall {
                time: Some("2026-12-02T09:00:05.000Z"),
                usage: [1, 2, 3, 4],
            },
        ],
    );

    let run = export_otel(&ledger, &[]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let lines = otel_lines(&run);
    assert_eq!(lines.len(), 3);
    // The number is in the scope of every line, and the notice is one line.
    for line in &lines {
        assert_eq!(
            genai_attribute(genai_scope(line), genai::SCOPE_CALLS_WITHOUT_TIME),
            Some(&int_value(2))
        );
    }
    assert_eq!(run.stderr, NOTICE_OF_TWO);
    assert_eq!(run.stderr.matches('\n').count(), 1);
    // The calls that are not spans are the ones without a time, and the JSON
    // export carries all five of them.
    let requests: Vec<&Value> = lines
        .iter()
        .map(|line| genai_attribute(genai_span(line), genai::REQUEST_ID).expect("a request id"))
        .collect();
    assert_eq!(
        requests,
        [
            &string_value("req_f3000000"),
            &string_value("req_f3000002"),
            &string_value("req_f3000004"),
        ]
    );
    let json_export = whole(&export(&ledger, &[]));
    assert_eq!(json_export.calls.len(), 5);
    assert_eq!(json_calls_with_time(&ledger, &[]), 3);
}

#[test]
fn one_call_with_no_time_is_told_in_the_singular() {
    let ledger = ledger_of_recorded_calls(
        "otel_no_time_one",
        &[
            RecordedCall {
                time: None,
                usage: [1, 2, 3, 4],
            },
            RecordedCall {
                time: Some("2026-12-02T09:00:02.000Z"),
                usage: [1, 2, 3, 4],
            },
        ],
    );

    let run = export_otel(&ledger, &[]);
    assert_eq!(otel_lines(&run).len(), 1);
    assert_eq!(
        run.stderr,
        "tokenprobe: notice: 1 call has no time and was not exported as a span; export --format json carries it\n"
    );
}

#[test]
fn a_trace_id_is_the_same_for_a_session_and_a_span_id_is_not_the_same_for_two_calls() {
    let ledger = imported("otel_ids", "nested");
    import(&ledger, "two_sessions");

    let first = export_otel(&ledger, &[]);
    let second = export_otel(&ledger, &[]);
    // The same ledger exported again gives the same lines, ids included.
    assert_eq!(first.stdout, second.stdout);

    let lines = otel_lines(&first);
    assert_eq!(lines.len(), json_calls_with_time(&ledger, &[]));
    let mut traces: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut span_ids: BTreeSet<String> = BTreeSet::new();
    for line in &lines {
        let span = genai_span(line);
        let trace = span["traceId"].as_str().expect("a trace id");
        let id = span["spanId"].as_str().expect("a span id");
        assert!(is_id(trace, 32), "{trace}");
        assert!(is_id(id, 16), "{id}");
        let session = genai_attribute(span, genai::CONVERSATION_ID)
            .and_then(|value| value["stringValue"].as_str())
            .expect("a session");
        traces
            .entry(session.to_owned())
            .or_default()
            .insert(trace.to_owned());
        span_ids.insert(id.to_owned());
    }
    // Each session is one trace, and two sessions are two traces.
    // `nested` is one session and `two_sessions` is two; every call of the
    // three has a time, so there are nine spans.
    assert_eq!(traces.len(), 3, "{traces:?}");
    assert_eq!(lines.len(), 9);
    for (session, ids) in &traces {
        assert_eq!(ids.len(), 1, "{session}");
    }
    let distinct: BTreeSet<&String> = traces.values().flatten().collect();
    assert_eq!(distinct.len(), traces.len());
    // Each call has a span id of its own.
    assert_eq!(span_ids.len(), lines.len());
}

#[test]
fn the_main_run_and_the_agents_are_written_with_their_parents() {
    let ledger = imported("otel_runs", "nested");

    let lines = otel_lines(&export_otel(&ledger, &[]));
    assert_eq!(lines.len(), 4);
    let attribute = |index: usize, key: &str| genai_attribute(genai_span(&lines[index]), key);
    // The main run has no agent and no parent.
    assert_eq!(attribute(0, genai::RUN_KIND), Some(&string_value("main")));
    for key in [
        genai::RUN_AGENT_ID,
        genai::RUN_PARENT_KIND,
        genai::RUN_PARENT_AGENT_ID,
    ] {
        assert_eq!(attribute(0, key), None, "{key}");
    }
    // An agent started by the main run has no parent agent.
    for index in [1, 2] {
        assert_eq!(
            attribute(index, genai::RUN_KIND),
            Some(&string_value("agent"))
        );
        assert_eq!(
            attribute(index, genai::RUN_AGENT_ID),
            Some(&string_value(CHILD))
        );
        assert_eq!(
            attribute(index, genai::RUN_PARENT_KIND),
            Some(&string_value("main"))
        );
        assert_eq!(attribute(index, genai::RUN_PARENT_AGENT_ID), None);
    }
    // An agent started by an agent names it.
    assert_eq!(attribute(3, genai::RUN_KIND), Some(&string_value("agent")));
    assert_eq!(
        attribute(3, genai::RUN_AGENT_ID),
        Some(&string_value(GRANDCHILD))
    );
    assert_eq!(
        attribute(3, genai::RUN_PARENT_KIND),
        Some(&string_value("agent"))
    );
    assert_eq!(
        attribute(3, genai::RUN_PARENT_AGENT_ID),
        Some(&string_value(CHILD))
    );
}

#[test]
fn with_a_table_each_span_has_its_computed_cost_exactly_and_its_table() {
    let ledger = imported("otel_priced", "nested");
    let table = prices_fixture("example-2026-12.json");
    let reference = table_of(&table);

    let run = export_otel_priced(&ledger, &table, &[]);
    let lines = otel_lines(&run);
    assert_eq!(lines.len(), 4);
    assert_eq!(run.stderr, "");
    for (index, line) in lines.iter().enumerate() {
        let span = genai_span(line);
        assert_eq!(
            genai_attribute(span, genai::COST_COMPUTED_STATE),
            Some(&string_value("priced"))
        );
        assert_eq!(
            genai_attribute(span, genai::COST_COMPUTED_AMOUNT),
            Some(&string_value(NESTED[index].3))
        );
        assert_eq!(
            genai_attribute(span, genai::PRICE_TABLE_CURRENCY),
            Some(&string_value("usd"))
        );
        assert_eq!(
            genai_attribute(span, genai::PRICE_TABLE_VERSION),
            Some(&string_value(
                reference["version"].as_str().expect("a text")
            ))
        );
        assert_eq!(
            genai_attribute(span, genai::PRICE_TABLE_DATE),
            Some(&string_value("2026-12-01"))
        );
        assert_eq!(
            genai_attribute(span, genai::PRICE_TABLE_SHA256),
            Some(&string_value(reference["sha256"].as_str().expect("a text")))
        );
        // The records carry no reported cost: it is absent and says so, and it
        // is not 0.
        assert_eq!(genai_attribute(span, genai::COST_REPORTED_AMOUNT), None);
        assert_eq!(
            genai_attribute(span, genai::COST_REPORTED_ABSENT),
            Some(&string_value("not_carried"))
        );
    }
}

#[test]
fn a_call_that_cannot_be_priced_is_a_span_with_its_reason_and_no_amount() {
    // `split`: a call priced, a call with cache writes and no split to price them
    // by, and a call with no time, which is not a span.
    let ledger = imported("otel_unpriced", "split");
    let table = prices_fixture("example-2026-12.json");

    let run = export_otel_priced(&ledger, &table, &[]);
    let lines = otel_lines(&run);
    assert_eq!(lines.len(), 2);
    assert_eq!(
        genai_attribute(genai_span(&lines[0]), genai::COST_COMPUTED_AMOUNT),
        Some(&string_value("0.000353"))
    );
    let unpriced = genai_span(&lines[1]);
    assert_eq!(
        genai_attribute(unpriced, genai::COST_COMPUTED_STATE),
        Some(&string_value("unpriced"))
    );
    assert_eq!(
        genai_attribute(unpriced, genai::COST_COMPUTED_UNPRICED),
        Some(&string_value("split_absent"))
    );
    assert_eq!(
        genai_attribute(unpriced, genai::COST_COMPUTED_UNPRICED_CAUSE),
        Some(&string_value("not_carried"))
    );
    assert_eq!(genai_attribute(unpriced, genai::COST_COMPUTED_AMOUNT), None);
    assert_eq!(
        run.stderr,
        "tokenprobe: notice: 1 call has no time and was not exported as a span; export --format json carries it\n"
    );
}

#[test]
fn without_a_table_no_cost_is_computed_and_no_table_is_named() {
    let ledger = imported("otel_not_computed", "nested");

    let lines = otel_lines(&export_otel(&ledger, &[]));
    assert_eq!(lines.len(), 4);
    for line in &lines {
        let span = genai_span(line);
        assert_eq!(
            genai_attribute(span, genai::COST_COMPUTED_STATE),
            Some(&string_value("not_computed"))
        );
        for key in [
            genai::COST_COMPUTED_AMOUNT,
            genai::PRICE_TABLE_VERSION,
            genai::PRICE_TABLE_DATE,
            genai::PRICE_TABLE_SHA256,
        ] {
            assert_eq!(genai_attribute(span, key), None, "{key}");
        }
    }
}

#[test]
fn a_session_narrows_the_spans_and_the_global_json_option_changes_nothing() {
    let ledger = imported("otel_session", "nested");
    import(&ledger, "two_sessions");

    for session in [SESSION_A, NESTED_SESSION] {
        let run = export_otel(&ledger, &["--session", session]);
        let lines = otel_lines(&run);
        assert!(!lines.is_empty());
        assert_eq!(
            lines.len(),
            json_calls_with_time(&ledger, &["--session", session])
        );
        for line in &lines {
            assert_eq!(
                genai_attribute(genai_span(line), genai::CONVERSATION_ID),
                Some(&string_value(session))
            );
        }
    }
    let plain = export_otel(&ledger, &[]);
    let json_run = in_ledger(&ledger, true, &["export", "--format", "otel-genai"]);
    assert_eq!(plain.stdout, json_run.stdout);
    assert_eq!(plain.stderr, json_run.stderr);
}

#[test]
fn an_empty_ledger_and_a_session_with_no_call_are_no_lines() {
    let empty = fresh_dir("otel_empty");
    open(&empty).expect("the ledger is made");
    let run = export_otel(&empty, &[]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "");

    let ledger = imported("otel_session_none", "nested");
    let run = export_otel(&ledger, &["--session", "no-such-session"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "");
}

#[test]
fn a_cost_that_does_not_fit_is_exit_2_with_nothing_written() {
    // The second call is priced at a period whose prices are as large as a price
    // may be, so that its cost does not fit; the plan is made whole before a
    // line is written, so no line is.
    let ledger = imported("otel_overflow", "nested");
    let big = "9".repeat(38);
    let table = format!(
        r#"{{"v":1,"version":"example-overflow","date":"2026-12-01","currency":"usd",
"unit":"per_million_tokens","prices":[
{{"model":"model-a","from":"2026-01-01T00:00:00Z","until":"2026-12-02T04:00:03Z",
"input":"1","output":"2","cache_read":"0.5","cache_write_5m":"3","cache_write_1h":"5"}},
{{"model":"model-a","from":"2026-12-02T04:00:03Z",
"input":"{big}","output":"{big}","cache_read":"{big}","cache_write_5m":"{big}","cache_write_1h":"{big}"}}]}}"#
    );
    let path = fresh_dir("otel_overflow_table").join("prices.json");
    fs::write(&path, table).expect("the table is written");

    let run = export_otel_priced(&ledger, &path, &[]);
    let line = failure(&run);
    assert!(
        line.starts_with("tokenprobe: the calls cannot be exported as OpenTelemetry GenAI spans"),
        "{line}"
    );
    // The second call of `nested` is the one that does not fit.
    assert!(
        line.contains(&format!(
            "the cost of the call {} cannot be computed",
            NESTED_REQUESTS[1]
        )),
        "{line}"
    );
}

#[test]
fn a_call_before_1970_stops_the_export_and_is_named_by_its_request_id() {
    let ledger = ledger_of_recorded_calls(
        "otel_before_epoch",
        &[RecordedCall {
            time: Some("1969-12-31T23:59:59.000Z"),
            usage: [1, 2, 3, 4],
        }],
    );

    let run = export_otel(&ledger, &[]);
    let line = failure(&run);
    assert!(line.contains("req_f3000000"), "{line}");
    assert!(line.contains("before 1970"), "{line}");
    // The JSON export of the same ledger carries the call.
    let json_export = whole(&export(&ledger, &[]));
    assert_eq!(json_export.calls.len(), 1);
    assert_eq!(json_export.calls[0]["request_id"], "req_f3000000");
}

#[test]
fn a_table_that_cannot_be_used_is_refused_before_the_ledger_is_read() {
    let ledger = imported("otel_bad_table", "nested");
    let missing = fresh_dir("otel_bad_table_file").join("no-such-table.json");

    let run = export_otel_priced(&ledger, &missing, &[]);
    assert!(failure(&run).contains("no-such-table.json"));
}

#[test]
fn an_export_of_spans_needs_a_ledger_that_exists_and_creates_none() {
    let parent = fresh_dir("otel_no_ledger");
    let ledger = parent.join("absent");
    let run = export_otel(&ledger, &[]);
    let line = failure(&run);
    assert!(line.contains("is not a ledger"), "{line}");
    assert!(!ledger.exists(), "{} was created", ledger.display());
}

#[test]
fn nothing_the_work_said_and_no_path_is_in_an_export_of_spans() {
    let ledger = fresh_dir("otel_no_text");
    assert_eq!(receive_new(&ledger, &nested_events()), 4);
    import(&ledger, "nested");
    let table = prices_fixture("example-2026-12.json");

    let run = export_otel_priced(&ledger, &table, &[]);
    assert_eq!(otel_lines(&run).len(), 4);
    for marker in ["marker-email", "placeholder", "user.email", "content"] {
        assert!(
            !run.stdout.contains(marker),
            "{marker} is in {}",
            run.stdout
        );
    }
    // Neither the path of the ledger nor the path of the table is written.
    assert!(!run.stdout.contains(text_of(&ledger)), "{}", run.stdout);
    assert!(!run.stdout.contains(text_of(&table)), "{}", run.stdout);
}

// ---- a large ledger ---------------------------------------------------------------

/// How many calls the large ledger holds: enough that the lines are far more
/// than a pipe holds, and no more, because each call is a file written and
/// synced to the disk.
const MANY: usize = 1_000;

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
    assert_eq!(export.end, end_of(MANY));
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
