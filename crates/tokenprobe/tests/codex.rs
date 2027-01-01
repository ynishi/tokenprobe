//! The session records of Codex, read into the ledger and written as rows. Every record here is made
//! by the test, with ids and texts of its own.

mod common;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokenprobe::adapters::codex::hook::LIMIT;
use tokenprobe::adapters::shared::repos::Repos;
use tokenprobe::adapters::shared::unread::UnreadBefore;
use tokenprobe::adapters::{Agent, Recorded};
use tokenprobe::records::{Following, ReadOn, Records, read_file};
use tokenprobe_core::domain::words::{Moment, SessionId, ToolCallId};
use tokenprobe_core::ports::LabelRepository;

const SESSION: &str = "c0de0000-0000-4000-8000-000000000001";
const CHILD: &str = "c0de0000-0000-4000-8000-000000000002";
const OTHER: &str = "c0de0000-0000-4000-8000-000000000003";
const GRANDCHILD: &str = "c0de0000-0000-4000-8000-000000000004";

/// What stands in the records of the tests where the user, the conversation or a path would.
const PRIVATE: [&str; 6] = [
    "person@example.test",
    "account-of-a-person",
    "words-of-the-conversation",
    "/srv/hidden",
    "command-that-was-run",
    "branch-of-the-start",
];

fn line(kind: &str, payload: Value) -> String {
    json!({ "timestamp": "2030-01-02T03:04:05.000Z", "type": kind, "payload": payload }).to_string()
}

fn event(payload: Value) -> String {
    line("event_msg", payload)
}

fn meta(thread: &str, parent: Option<&str>) -> String {
    let mut payload = json!({
        "session_id": SESSION,
        "id": thread,
        "model_provider": "acme",
        "creator_user_id": "person@example.test",
        "creator_account_id": "account-of-a-person",
        "base_instructions": { "text": "words-of-the-conversation" },
        "cwd": "/srv/hidden",
        "git": { "branch": "branch-of-the-start" },
    });
    if let Some(parent) = parent {
        payload["parent_thread_id"] = json!(parent);
        payload["agent_role"] = json!("explorer");
    }
    line("session_meta", payload)
}

fn said() -> String {
    let content = json!([{ "type": "text", "text": "words-of-the-conversation" }]);
    line(
        "response_item",
        json!({ "type": "message", "content": content }),
    )
}

fn started(turn: &str, parent: Option<&str>) -> String {
    event(json!({
        "type": "task_started",
        "turn_id": turn,
        "turn_attribution": { "turn_id": turn, "parent_turn_id": parent },
    }))
}

fn context(turn: &str, cwd: &str) -> String {
    line("turn_context", json!({ "turn_id": turn, "cwd": cwd }))
}

fn usage(thread: &str, turn: &str, response: &str) -> String {
    used(thread, turn, response, [100, 40, 10, 7, 107])
}

/// The counts are input, read from the cache, written to it, output and total.
fn used(thread: &str, turn: &str, response: &str, counts: [u64; 5]) -> String {
    let [input, cached, written, output, total] = counts;
    line(
        "token_usage_record",
        json!({
            "thread_id": thread,
            "turn_id": turn,
            "session_id": SESSION,
            "root_turn_id": "t1",
            "response_id": response,
            "model": "model-x",
            "usage": {
                "input_tokens": input,
                "cached_input_tokens": cached,
                "cache_write_input_tokens": written,
                "output_tokens": output,
                "total_tokens": total,
            },
        }),
    )
}

fn item(thread: &str, turn: &str, item: Value) -> String {
    event(json!({ "type": "item_completed", "thread_id": thread, "turn_id": turn, "item": item }))
}

fn command(id: &str) -> Value {
    json!({
        "type": "CommandExecution",
        "id": id,
        "cwd": "file:///srv/hidden/.worktrees/login",
        "command": ["command-that-was-run"],
    })
}

fn activity(id: &str, kind: &str, agent: &str) -> Value {
    json!({ "type": "SubAgentActivity", "id": id, "kind": kind, "agent_thread_id": agent })
}

/// The record of the session: one prompt, a response, a command and a subagent.
fn main_record() -> Vec<String> {
    vec![
        meta(SESSION, None),
        started("t1", None),
        context("t1", "/srv/hidden"),
        said(),
        usage(SESSION, "t1", "r1"),
        item(SESSION, "t1", command("cmd1")),
        item(SESSION, "t1", activity("spawn1", "started", CHILD)),
        item(SESSION, "t1", activity("end1", "completed", CHILD)),
        item(
            SESSION,
            "t1",
            json!({ "type": "Reasoning", "id": "think1" }),
        ),
        item(SESSION, "t1", json!({ "type": "Hologram", "id": "h1" })),
    ]
}

/// That of the subagent, which begins with a copy of its parent's.
fn child_record() -> Vec<String> {
    vec![
        meta(CHILD, Some(SESSION)),
        meta(SESSION, None),
        started("t1", None),
        context("t1", "/srv/hidden"),
        item(SESSION, "t1", command("cmd1")),
        started("c1", Some("t1")),
        context("c1", "/srv/hidden/.worktrees/search"),
        usage(CHILD, "c1", "r2"),
        item(CHILD, "c1", command("cmd2")),
    ]
}

fn name(thread: &str) -> String {
    format!("rollout-2030-01-02T03-04-05-{thread}.jsonl")
}

/// A directory of a test, with nothing in it.
fn place(test: &str) -> PathBuf {
    let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("codex_{test}"));
    let _ = fs::remove_dir_all(&place);
    fs::create_dir_all(&place).unwrap();
    place
}

fn write(directory: &Path, below: &str, file: &str, lines: &[String]) -> PathBuf {
    let directory = directory.join(below);
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join(file);
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

fn program(ledger: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.arg("--ledger").arg(ledger).args(args);
    command.env("HOME", env!("CARGO_TARGET_TMPDIR"));
    command.env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"));
    command.env_remove("CLAUDE_CONFIG_DIR");
    command.env_remove("CODEX_HOME");
    command
}

fn run(ledger: &Path, args: &[&str]) -> (String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = program(ledger, args).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let (stdout, stderr) = (text(stdout), text(stderr));
    assert!(status.success(), "{stdout}{stderr}");
    (stdout, stderr)
}

fn import(ledger: &Path, records: &Path) -> (String, String) {
    run(ledger, &["import", records.to_str().unwrap()])
}

/// The rows without the line before them and the one after.
fn rows(ledger: &Path) -> Vec<Value> {
    let (out, _) = run(ledger, &["rows"]);
    let mut lines: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    lines.remove(0);
    lines.pop();
    lines
}

fn row<'a>(rows: &'a [Value], kind: &str, id: &str) -> &'a Value {
    let found = rows
        .iter()
        .find(|row| row["row"] == kind && row[kind] == id);
    found.unwrap_or_else(|| panic!("no {kind} {id}: {rows:#?}"))
}

/// Gives a label with the tool, as Codex asks for it from this thread and turn.
fn label(ledger: &Path, thread: &str, turn: &str, tool_call: &str, account: &str) {
    let answer = labelled(ledger, thread, turn, tool_call, account);
    assert_eq!(answer["result"]["isError"], false, "{answer}");
}

/// The same, and what the tool answers, whatever it is.
fn labelled(ledger: &Path, thread: &str, turn: &str, tool_call: &str, account: &str) -> Value {
    let meta = json!({
        "callId": tool_call,
        "x-codex-turn-metadata": {
            "session_id": SESSION, "thread_id": thread, "turn_id": turn,
        },
    });
    let params = json!({ "name": "label", "arguments": { "account": account }, "_meta": meta });
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
    let mut child = program(ledger, &["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    let out = child.wait_with_output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

/// The name of the account of a row, or none.
fn account(row: &Value) -> Option<&str> {
    row["account"]["path"].as_array()?.last()?.as_str()
}

#[test]
fn a_session_is_rows_with_its_subagent_its_places_and_the_label_of_its_prompt() {
    let place = place("session");
    let records = place.join("records");
    write(
        &records,
        "sessions/2030/01/02",
        &name(SESSION),
        &main_record(),
    );
    write(
        &records,
        "sessions/2030/01/02",
        &name(CHILD),
        &child_record(),
    );
    let ledger = place.join("ledger.jsonl");

    // The label comes first, and waits for a call of the prompt it names.
    label(&ledger, SESSION, "t1", "cmd1", "fix");
    let (out, err) = import(&ledger, &records);
    assert!(out.contains("calls: 2 new"), "{out}");
    for counted in [
        "records with responses of an earlier version of Codex, which have no id: 0",
        "items of records of a kind that is not known, passed over: 1",
        "values of records of Codex that could not be used: 0",
        "records that could not be read: 0",
    ] {
        assert!(out.contains(counted), "{counted}: {out}");
    }
    let (again, _) = import(&ledger, &records);
    assert!(again.contains("calls: 0 new"), "{again}");
    assert!(again.contains("links between calls: 0 new"), "{again}");
    assert!(
        again.contains("places that tool calls worked on: 0 new"),
        "{again}"
    );

    let all = rows(&ledger);
    assert_eq!(all.len(), 5, "{all:#?}");
    let main = row(&all, "call", "r1");
    let sub = row(&all, "call", "r2");
    for call in [main, sub] {
        assert_eq!(call["client"], "codex");
        assert_eq!(call["session"], SESSION);
        assert_eq!(call["serves"]["prompt"], "t1", "{call:#}");
        assert_eq!(account(call), Some("fix"), "{call:#}");
        let tokens = &call["tokens"];
        let counted = [
            &tokens["input"],
            &tokens["output"],
            &tokens["cache_read"],
            &tokens["cache_write"],
        ];
        assert_eq!(counted, [50, 7, 40, 10]);
    }
    assert_eq!(main["run"], "main");
    assert_eq!(main["worktree"], Value::Null);
    assert_eq!(sub["run"]["agent"], CHILD);
    assert_eq!(sub["run"]["name"], "explorer");
    assert_eq!(sub["run"]["started_by"], "spawn1");
    assert_eq!(sub["worktree"], "search");
    for (tool_call, tool) in [("cmd1", "CommandExecution"), ("cmd2", "CommandExecution")] {
        let row = row(&all, "tool_call", tool_call);
        assert_eq!(row["asked_by"], Value::Null);
        assert_eq!(row["client"], "codex");
        assert_eq!(row["tool"], tool);
        assert_eq!(row["serves"]["prompt"], "t1", "{row:#}");
        assert_eq!(row["work"]["worktree"], "login", "{row:#}");
        assert_eq!(
            account(row),
            None,
            "a label of the prompt is of its calls: {row:#}"
        );
    }
    assert_eq!(row(&all, "tool_call", "spawn1")["run"], "main");
    assert_eq!(row(&all, "tool_call", "cmd2")["run"]["agent"], CHILD);
    // What Codex does not offer is named with why, and a row a run asked for has no member for the
    // prompt the record names or for the name of the subagent.
    assert_eq!(main["not_offered"]["purpose"], "not_read", "{main:#}");
    assert_eq!(main["not_offered"]["reported_cost"], "not_told", "{main:#}");
    let asked = &row(&all, "tool_call", "cmd2")["not_offered"];
    assert_eq!(asked["asked_by"], "no_id", "{asked}");
    assert_eq!(
        (&asked["prompt"], &asked["run.name"]),
        (&Value::Null, &Value::Null)
    );
    common::lacks_hold(&all);

    let (report, _) = run(&ledger, &["report"]);
    assert!(report.contains("sessions: 1\n"), "{report}");

    let (spans, _) = run(&ledger, &["spans"]);
    assert!(
        spans.contains("\"acme\"") && !spans.contains("anthropic"),
        "{spans}"
    );
    assert!(spans.contains("tokenprobe.client"), "{spans}");

    // Nothing of the user, of the conversation or of a path is kept or said.
    let kept = common::bytes(&ledger);
    let written = format!("{out}{err}{}{spans}", json!(all));
    for private in PRIVATE {
        assert!(!kept.contains(private), "{private}");
        assert!(!written.contains(private), "{private}");
    }
}

#[test]
fn a_label_waits_while_the_record_says_another_place_than_the_request() {
    let place = place("elsewhere");
    let records = place.join("records");
    write(&records, "sessions", &name(SESSION), &main_record());
    let ledger = place.join("ledger.jsonl");
    label(&ledger, SESSION, "t9", "cmd1", "fix");
    import(&ledger, &records);
    assert_eq!(account(row(&rows(&ledger), "call", "r1")), None);
}

#[test]
fn what_cannot_be_read_or_has_no_id_is_counted_and_is_no_call() {
    let place = place("unread");
    let old = vec![
        meta(OTHER, None),
        event(json!({ "type": "token_count", "info": { "total_token_usage": {} } })),
    ];
    let lines = vec![
        meta(SESSION, None),
        "words-of-the-conversation".to_owned(),
        // Less input than went through the cache, and a total that is not their sum.
        used(SESSION, "t1", "r3", [40, 40, 10, 7, 47]),
        used(SESSION, "t1", "r4", [100, 40, 10, 7, 108]),
        line(
            "token_usage_record",
            json!({ "thread_id": SESSION, "response_id": "account-of-a-person" }),
        ),
        item(
            SESSION,
            "t1",
            json!({ "type": "CommandExecution", "id": "c", "cwd": "file://host/x" }),
        ),
        used(SESSION, "t1", "r5", [100, 0, 0, 7, 107]),
    ];
    write(&place, "records", &name(SESSION), &lines);
    write(&place, "records", &name(OTHER), &old);
    let ledger = place.join("ledger.jsonl");
    let (out, err) = import(&ledger, &place.join("records"));
    for counted in [
        "calls: 1 new",
        "records that could not be read: 4",
        "records with responses of an earlier version of Codex, which have no id: 1",
        "values of records of Codex that could not be used: 1",
    ] {
        assert!(out.contains(counted), "{counted}: {out}");
    }
    let said = format!("{out}{err}");
    for private in PRIVATE {
        assert!(!said.contains(private), "{private}: {said}");
    }
    let call = row(&rows(&ledger), "call", "r5").clone();
    assert_eq!(call["tokens"]["input"], 100);
}

/// The record of a session that was gone on with by a later version, beside one of Claude Code.
#[test]
fn a_directory_holds_both_agents_and_a_record_gone_on_with_gives_its_later_responses() {
    let place = place("both");
    let continued = vec![
        meta(SESSION, None),
        event(json!({ "type": "token_count", "info": { "total_token_usage": {} } })),
        usage(SESSION, "t1", "r1"),
    ];
    write(&place, "records", &name(SESSION), &continued);
    let of_claude = json!({
        "type": "assistant",
        "uuid": "u1",
        "parentUuid": null,
        "sessionId": OTHER,
        "requestId": "req_other",
        "message": {
            "id": "m1",
            "model": "x",
            "usage": {
                "input_tokens": 1,
                "output_tokens": 1,
                "cache_read_input_tokens": 0,
                "cache_creation_input_tokens": 0,
            },
        },
    });
    let file = format!("{OTHER}.jsonl");
    write(&place, "records", &file, &[of_claude.to_string()]);
    let ledger = place.join("ledger.jsonl");
    let (out, _) = import(&ledger, &place.join("records"));
    assert!(out.contains("calls: 2 new"), "{out}");
    let counted = "records with responses of an earlier version of Codex, which have no id: 1";
    assert!(out.contains(counted), "{out}");
    let all = rows(&ledger);
    assert_eq!(row(&all, "call", "r1")["client"], "codex");
    assert_eq!(row(&all, "call", "req_other")["client"], "claude_code");
}

/// The first line stays: it says whose the record is.
#[test]
fn neither_the_order_of_the_lines_nor_the_pieces_change_what_a_record_tells() {
    let place = place("order");
    let (repos, before) = (Repos::default(), UnreadBefore::of(&[]));
    let told = |path: &Path| {
        let read = read_file(path, Moment::at(0), &repos, &before).unwrap();
        format!("{:?}", read.told)
    };
    let lines = child_record();
    let whole = told(&write(&place, "whole", &name(CHILD), &lines));
    assert!(whole.contains("r2") && !whole.contains("cmd1"), "{whole}");

    let mut turned = lines.clone();
    turned[1..].reverse();
    assert_eq!(told(&write(&place, "turned", &name(CHILD), &turned)), whole);

    let mut following = Following::begun();
    let mut last = None;
    for end in 1..=lines.len() {
        write(&place, "grows/sessions", &name(CHILD), &lines[..end]);
        let mut records = Records::below(Recorded::Codex, place.join("grows"));
        let looked = records.of(Recorded::Codex, &SessionId::new(SESSION).unwrap());
        let [found] = looked.found.as_slice() else {
            panic!("one record");
        };
        let read = following.read_on(found, Moment::at(0), &repos, &[], &mut || true);
        match read.unwrap() {
            ReadOn::Told(read) => last = Some(format!("{:?}", read.told)),
            _ => panic!("not told"),
        }
    }
    assert_eq!(last, Some(whole));
}

/// Writes the records of a session that sends its subagent a later instruction, the subagent
/// starting one of its own and sending the session a message: the file of the subagent.
fn later_instruction(records: &Path) -> PathBuf {
    let mut main = main_record();
    main.extend([
        started("t2", None),
        usage(SESSION, "t2", "r3"),
        item(SESSION, "t2", activity("int1", "interacted", CHILD)),
    ]);
    let mut child = child_record();
    child.extend([
        item(CHILD, "c1", activity("spawn2", "started", GRANDCHILD)),
        item(CHILD, "c1", activity("report1", "interacted", SESSION)),
        started("c2", Some("t2")),
        usage(CHILD, "c2", "r4"),
    ]);
    let grandchild = vec![
        meta(GRANDCHILD, Some(CHILD)),
        started("g1", Some("c1")),
        usage(GRANDCHILD, "g1", "r5"),
    ];
    write(records, "sessions", &name(SESSION), &main);
    let file = write(records, "sessions", &name(CHILD), &child);
    write(records, "sessions", &name(GRANDCHILD), &grandchild);
    file
}

#[test]
fn a_later_instruction_goes_up_from_the_session_and_a_subagent_of_a_subagent_from_its_own() {
    let place = place("later");
    let records = place.join("records");
    let file = later_instruction(&records);
    let ledger = place.join("ledger.jsonl");
    let (out, _) = import(&ledger, &records);
    let counted = "values of records of Codex that could not be used: 0";
    assert!(out.contains(counted), "{out}");

    let all = rows(&ledger);
    for (call, prompt) in [("r2", "t1"), ("r3", "t2"), ("r4", "t2"), ("r5", "t1")] {
        let row = row(&all, "call", call);
        assert_eq!(row["serves"]["prompt"], prompt, "{row:#}");
    }

    // A message to the session is none to a subagent.
    let (repos, before) = (Repos::default(), UnreadBefore::of(&[]));
    let read = read_file(&file, Moment::at(0), &repos, &before).unwrap();
    let report = ToolCallId::new("report1").unwrap();
    let report = &read.told.unasked.tool_calls()[&report];
    assert!(report.messaged().is_empty(), "{report:?}");
}

#[test]
fn a_subagent_labels_itself_with_the_tool() {
    let place = place("own_label");
    let records = place.join("records");
    write(&records, "sessions", &name(SESSION), &main_record());
    write(&records, "sessions", &name(CHILD), &child_record());
    let ledger = place.join("ledger.jsonl");
    label(&ledger, CHILD, "c1", "cmd2", "fix");
    import(&ledger, &records);
    let all = rows(&ledger);
    assert_eq!(account(row(&all, "call", "r2")), Some("fix"), "{all:#?}");
    assert_eq!(account(row(&all, "call", "r1")), None, "{all:#?}");
}

#[test]
fn a_response_that_one_of_two_files_of_a_thread_holds_is_a_call() {
    let place = place("two_files");
    let records = place.join("records");
    write(&records, "sessions", &name(SESSION), &main_record());
    let again = format!("rollout-2030-01-02T03-04-05-{SESSION}_{OTHER}.jsonl");
    let mut more = main_record();
    more.push(usage(SESSION, "t1", "r9"));
    write(&records, "sessions", &again, &more);
    let ledger = place.join("ledger.jsonl");
    let (out, _) = import(&ledger, &records);
    assert!(out.contains("calls: 2 new"), "{out}");
    let all = rows(&ledger);
    row(&all, "call", "r1");
    row(&all, "call", "r9");
}

#[test]
fn no_label_is_written_where_its_place_cannot_be() {
    let place = place("unplaced");
    let ledger = place.join("ledger.jsonl");
    label(&ledger, SESSION, "t1", "cmd1", "fix");
    let labels = || format!("{:?}", common::store(&ledger).labels().all().unwrap());
    let before = labels();

    // Nothing can be added to the places, and the labels can still be written.
    let file = common::store(&ledger).path().join("label.db");
    let db = rusqlite::Connection::open(file).unwrap();
    db.execute_batch(
        "CREATE TRIGGER no_place BEFORE INSERT ON placed
         BEGIN SELECT RAISE(ABORT, 'no place is taken'); END",
    )
    .unwrap();
    let answer = labelled(&ledger, SESSION, "t1", "cmd2", "feat");
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert_eq!(labels(), before);
}

/// Each is told without what could not be used.
#[test]
fn values_of_a_record_that_cannot_be_used_are_counted() {
    let place = place("values");
    let records = place.join("records");
    let no_root =
        usage(CHILD, "c1", "r2").replace(r#""root_turn_id":"t1""#, r#""root_turn_id":"a\u0001""#);
    let no_time = usage(CHILD, "c1", "r3").replace("2030-01-02T03:04:05.000Z", "no-time");
    let lines = vec![
        meta(CHILD, Some(SESSION)),
        no_root,
        no_time,
        item(
            CHILD,
            "c1",
            json!({ "type": "SubAgentActivity", "id": "a1", "kind": "started" }),
        ),
        item(
            CHILD,
            "c1",
            json!({
                "type": "CommandExecution",
                "id": "cmd1",
                "cwd": "file:///srv/work/.worktrees/a%01b",
            }),
        ),
    ];
    write(&records, "sessions", &name(CHILD), &lines);
    let ledger = place.join("ledger.jsonl");
    let (out, _) = import(&ledger, &records);
    for counted in [
        "calls: 2 new",
        "values of records of Codex that could not be used: 3",
        "names of branches and worktrees that could not be used: 1",
    ] {
        assert!(out.contains(counted), "{counted}: {out}");
    }
}

#[test]
fn a_record_whose_first_line_does_not_say_whose_it_is_is_counted_and_not_read() {
    let place = place("unsaid");
    let records = place.join("records");
    let broken = vec![
        "words-of-the-conversation".to_owned(),
        usage(SESSION, "t1", "r1"),
    ];
    write(&records, "sessions", &name(SESSION), &broken);
    let nameless = line("session_meta", json!({ "id": OTHER }));
    write(
        &records,
        "sessions",
        &name(OTHER),
        &[nameless, usage(OTHER, "t1", "r2")],
    );
    // One of which no line is written whole yet is not counted.
    fs::write(records.join("sessions").join(name(CHILD)), "{").unwrap();
    let ledger = place.join("ledger.jsonl");
    let (out, err) = import(&ledger, &records);
    for counted in [
        "calls: 0 new",
        "records that could not be read: 0",
        "records of Codex whose first line does not say whose they are, not read: 2",
    ] {
        assert!(out.contains(counted), "{counted}: {out}");
    }
    let said = format!("{out}{err}");
    assert!(!said.contains("words-of-the-conversation"), "{said}");
}

#[test]
fn each_file_of_a_thread_is_a_record_and_keeps_its_name_when_it_is_moved() {
    let place = place("files");
    let again = format!("rollout-2030-01-02T03-04-05-{SESSION}_{OTHER}.jsonl");
    let first = write(
        &place,
        "sessions/2030/01/02",
        &name(SESSION),
        &main_record(),
    );
    write(&place, "sessions/2030/01/03", &again, &main_record());
    write(&place, "sessions/2030/01/02", &name(CHILD), &child_record());
    write(&place, "sessions", "rollout-notes.jsonl", &main_record());
    write(&place, "sessions", "history.jsonl", &main_record());
    let found = |session: &str| {
        let mut records = Records::below(Recorded::Codex, place.clone());
        let looked = records.of(Recorded::Codex, &SessionId::new(session).unwrap());
        let names = looked.found.iter().map(|one| one.of.clone());
        names.collect::<Vec<_>>()
    };
    let all = found(SESSION);
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all.iter().filter(|one| one.run.is_none()).count(), 2);
    assert!(found(OTHER).is_empty());

    let archived = place.join("archived_sessions");
    fs::create_dir_all(&archived).unwrap();
    fs::rename(first, archived.join(name(SESSION))).unwrap();
    assert_eq!(found(SESSION), all);
}

// ---- the hooks ------------------------------------------------------------

/// The branch the directories of the hook tests are on.
const BRANCH: &str = "feat/hooked";

/// A `listen` that reads the records below `codex`, stopped when the test is done with it.
struct Listening(Child, String);

impl Listening {
    fn start(ledger: &Path, codex: &Path) -> Listening {
        let mut child = program(ledger, &["listen", "--port", "0"])
            .env("CODEX_HOME", codex)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        out.read_line(&mut line).unwrap();
        let port = line.trim().rsplit(':').next().unwrap().to_string();
        Listening(child, port)
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A repository in a worktree directory named `search`, on [`BRANCH`].
fn worktree(place: &Path) -> PathBuf {
    let directory = place.join("demo/.worktrees/search");
    fs::create_dir_all(&directory).unwrap();
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        let status = command.arg("-C").arg(&directory).args(args).status();
        assert!(status.unwrap().success(), "{args:?}");
    };
    git(&["init", "--quiet"]);
    git(&["symbolic-ref", "HEAD", &format!("refs/heads/{BRANCH}")]);
    directory
}

/// The input of a hook of Codex, with what stands where the conversation would.
fn hook_input(name: &str, directory: &Path, more: Value) -> Value {
    let mut input = json!({
        "hook_event_name": name,
        "session_id": SESSION,
        "turn_id": "t1",
        "cwd": directory,
        "prompt": "words-of-the-conversation",
        "tool_input": { "command": "command-that-was-run" },
        "last_assistant_message": "words-of-the-conversation",
    });
    for (member, value) in more.as_object().unwrap() {
        input[member] = value.clone();
    }
    input
}

/// Runs `hook --for codex`: it always succeeds. What it writes and what it says.
fn hook(ledger: &Path, port: &str, input: &str) -> (String, String) {
    let mut child = program(ledger, &["hook", "--for", "codex", "--port", port])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    to.write_all(input.as_bytes()).unwrap();
    drop(to);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(out.stdout), text(out.stderr))
}

/// A hook of a place: it writes nothing and says nothing.
fn placed(ledger: &Path, port: &str, input: &Value) {
    let (out, said) = hook(ledger, port, &input.to_string());
    assert_eq!((out.as_str(), said.as_str()), ("", ""), "{input}");
}

/// The rows once there is one for each of these calls: records are read a moment after a hook.
fn rows_with(ledger: &Path, calls: &[&str]) -> Vec<Value> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let rows = rows(ledger);
        let has = |call: &&str| rows.iter().any(|row| row["call"] == *call);
        if calls.iter().all(has) {
            return rows;
        }
        assert!(Instant::now() < until, "{rows:#?}");
        thread::sleep(Duration::from_millis(100));
    }
}

/// A session at work with a subagent, told by its records and its hooks below `place`: the ledger,
/// the directory it worked in, and the rows once both of its calls are there.
fn at_work(place: &Path) -> (PathBuf, PathBuf, Vec<Value>) {
    let (ledger, codex) = (place.join("ledger.jsonl"), place.join("codex"));
    let directory = worktree(place);
    let cwd = directory.to_str().unwrap();
    let listening = Listening::start(&ledger, &codex);
    let port = listening.1.as_str();
    let main = [
        meta(SESSION, None),
        started("t1", None),
        context("t1", cwd),
        usage(SESSION, "t1", "r1"),
        item(SESSION, "t1", command("cmd1")),
        item(SESSION, "t1", activity("spawn1", "started", CHILD)),
    ];
    let child = [
        meta(CHILD, Some(SESSION)),
        started("c1", Some("t1")),
        context("c1", cwd),
        usage(CHILD, "c1", "r2"),
        item(CHILD, "c1", command("cmd2")),
    ];
    let sessions = "sessions/2030/01/02";
    write(&codex, sessions, &name(SESSION), &main);
    write(&codex, sessions, &name(CHILD), &child);

    let asked = |tool_call: &str, more: Value| {
        let mut input = hook_input("PreToolUse", &directory, more);
        input["tool_use_id"] = json!(tool_call);
        placed(&ledger, port, &input);
    };
    asked("cmd1", json!({}));
    asked("spawn1", json!({}));
    asked("cmd2", json!({ "agent_id": CHILD, "turn_id": "c1" }));
    let end = json!({ "agent_id": CHILD, "turn_id": "c1" });
    placed(&ledger, port, &hook_input("SubagentStop", &directory, end));
    placed(&ledger, port, &hook_input("Stop", &directory, json!({})));
    label(&ledger, CHILD, "c1", "label1", "fix");

    let rows = rows_with(&ledger, &["r1", "r2"]);
    drop(listening);
    (ledger, directory, rows)
}

#[test]
fn the_hooks_of_a_session_at_work_give_its_calls_their_branch() {
    let (ledger, directory, rows) = at_work(&place("hooks"));
    for call in ["r1", "r2"] {
        let row = row(&rows, "call", call);
        assert_eq!(row["branch"], BRANCH, "{row}");
        assert_eq!(row["worktree"], "search", "{row}");
        assert_eq!(row["client"], "codex", "{row}");
    }
    // The record, the request to the MCP server and the hook name one subagent by the same id.
    assert_eq!(account(row(&rows, "call", "r2")), Some("fix"));
    let kept = common::bytes(&ledger);
    let cwd = directory.to_str().unwrap();
    for private in ["words-of-the-conversation", "command-that-was-run", cwd] {
        assert!(!kept.contains(private), "{private}");
    }
}

/// Its records give a later instruction, and a repository where the import names one; a branch
/// comes from its hooks alone.
#[test]
fn what_codex_offers_is_what_its_rows_show() {
    let (_, _, mut all) = at_work(&place("offers_at_work"));
    let place = place("offers_later");
    let records = place.join("records");
    later_instruction(&records);
    let repos = place.join("repos.json");
    let named = json!([{ "repo": "acme/demo", "path": "/srv/hidden" }]);
    fs::write(&repos, named.to_string()).unwrap();
    let ledger = place.join("ledger.jsonl");
    let (records, repos) = (records.to_str().unwrap(), repos.to_str().unwrap());
    run(&ledger, &["import", records, "--repos", repos]);
    all.extend(rows(&ledger));
    common::offers_hold(Agent::Codex, &all);
}

#[test]
fn a_run_that_lost_a_hook_or_moved_has_no_branch() {
    for lost in ["the end", "a tool call", "the same branch"] {
        let place = place(&format!("hooks_without_{}", lost.replace(' ', "_")));
        let (ledger, codex) = (place.join("ledger.jsonl"), place.join("codex"));
        let directory = worktree(&place);
        let listening = Listening::start(&ledger, &codex);
        let port = listening.1.as_str();
        let main = [
            meta(SESSION, None),
            started("t1", None),
            context("t1", directory.to_str().unwrap()),
            usage(SESSION, "t1", "r1"),
            item(SESSION, "t1", command("cmd1")),
            item(SESSION, "t1", command("cmd2")),
        ];
        write(&codex, "sessions/2030/01/02", &name(SESSION), &main);
        let asked = |tool_call: &str| {
            let more = json!({ "tool_use_id": tool_call });
            placed(&ledger, port, &hook_input("PreToolUse", &directory, more));
        };
        asked("cmd1");
        if lost == "the same branch" {
            // Between the two the branch is another.
            let mut git = Command::new("git");
            git.arg("-C").arg(&directory);
            git.args(["symbolic-ref", "HEAD", "refs/heads/other"]);
            assert!(git.status().unwrap().success());
        }
        if lost != "a tool call" {
            asked("cmd2");
        }
        if lost != "the end" {
            placed(&ledger, port, &hook_input("Stop", &directory, json!({})));
        }
        let rows = rows_with(&ledger, &["r1"]);
        let row = row(&rows, "call", "r1");
        assert_eq!(row["branch"], Value::Null, "{lost}: {row}");
    }
}

#[test]
fn without_listen_or_with_a_broken_input_the_hook_succeeds_and_writes_nothing() {
    let place = place("hooks_alone");
    let ledger = place.join("ledger.jsonl");
    // Nothing listens at the port of one that was let go.
    let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = free.local_addr().unwrap().port().to_string();
    drop(free);
    let directory = place.join("command-that-was-run");
    for name in ["PreToolUse", "Stop", "SubagentStop"] {
        let more = json!({ "tool_use_id": "cmd1", "agent_id": CHILD });
        let input = hook_input(name, &directory, more).to_string();
        for input in [input.as_str(), "words-of-the-conversation"] {
            let (out, said) = hook(&ledger, &port, input);
            assert_eq!(out, "", "{name}");
            assert_eq!(said.lines().count(), 1, "{said}");
            assert!(
                !said.contains("words-of-the-conversation")
                    && !said.contains("command-that-was-run"),
                "{said}"
            );
        }
    }
    // One that lacks what tells a place says so, and that `listen` did not take it, on one line.
    let input = hook_input("PreToolUse", &directory, json!({})).to_string();
    let (out, said) = hook(&ledger, &port, &input);
    assert_eq!(out, "");
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(
        said.contains("`tool_use_id`") && said.contains("did not answer"),
        "{said}"
    );
    assert!(
        !said.contains("words-of-the-conversation") && !said.contains("command-that-was-run"),
        "{said}"
    );
    // Neither the ledger nor its store was made.
    assert_eq!(fs::read_dir(&place).unwrap().count(), 0);
}

#[test]
fn a_message_is_answered_as_one_of_claude_code_is_and_a_subagent_is_not_kept() {
    let place = place("hooks_told");
    let ledger = place.join("ledger.jsonl");
    let told = |input: Value| {
        let (out, _) = hook(&ledger, "1", &input.to_string());
        let answer: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(answer["systemMessage"], Value::Null, "{answer}");
        answer["hookSpecificOutput"].clone()
    };
    let message = told(hook_input("UserPromptSubmit", &place, json!({})));
    assert_eq!(message["hookEventName"], "UserPromptSubmit");
    let of_message = message["additionalContext"].as_str().unwrap();
    assert!(of_message.contains("--prompt t1 "), "{of_message}");
    assert!(!of_message.contains("words-of-the-conversation"));

    let claude = json!({ "hook_event_name": "UserPromptSubmit", "session_id": SESSION,
        "prompt_id": "t1" });
    let mut child = program(&ledger, &["hook", "--port", "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{claude}").unwrap();
    let out = child.wait_with_output().unwrap();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["hookSpecificOutput"], message);

    let start = json!({ "agent_id": CHILD, "turn_id": "c1" });
    let start = told(hook_input("SubagentStart", &place, start));
    assert_eq!(start["hookEventName"], "SubagentStart");
    let of_start = start["additionalContext"].as_str().unwrap();
    assert!(
        of_start.contains(&format!("--agent {CHILD} ")),
        "{of_start}"
    );
    let store = common::store(&ledger);
    assert!(!store.path().join("subagent.db").exists());
}

#[test]
fn setup_for_codex_writes_what_to_set_and_changes_nothing() {
    let place = place("setup");
    let ledger = place.join("ledger.jsonl");
    let codex = place.join("codex");
    let set = |args: &[&str]| {
        program(&ledger, args)
            .env("CODEX_HOME", &codex)
            .output()
            .unwrap()
    };
    let out = set(&["setup", "--for", "codex"]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for said in [
        "codex mcp add tokenprobe -- ",
        "codex mcp remove tokenprobe",
        "[mcp_servers.tokenprobe.tools.label]\napproval_mode = \"approve\"",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    if !cfg!(windows) {
        for said in [
            "hook --for codex --port 4318 || true",
            "/hooks",
            "SubagentStop",
        ] {
            assert!(text.contains(said), "{said}: {text}");
        }
    }
    for action in ["install", "uninstall"] {
        let out = set(&["setup", "--for", "codex", action]);
        assert!(!out.status.success(), "{action}");
        let why = String::from_utf8(out.stderr).unwrap();
        assert!(why.contains("not there for Codex yet"), "{why}");
    }
    assert_eq!(fs::read_dir(&place).unwrap().count(), 0);
}

/// What the agent is told at a message of this turn.
fn told_at_a_message(ledger: &Path, turn: &str) -> String {
    let input = hook_input(
        "UserPromptSubmit",
        Path::new("/srv/hidden"),
        json!({ "turn_id": turn }),
    );
    // Nothing is asked of `listen` for what Codex is told.
    let (out, said) = hook(ledger, "0", &input.to_string());
    assert_eq!(said, "");
    let answer: Value = serde_json::from_str(&out).unwrap();
    let of_hook = &answer["hookSpecificOutput"];
    assert_eq!(of_hook["hookEventName"], "UserPromptSubmit", "{answer}");
    of_hook["additionalContext"].as_str().unwrap().to_string()
}

/// The accounts are told by their names alone once what belongs to them is past the bytes Codex
/// takes, though it is within that number of characters.
#[test]
fn what_codex_is_told_is_shortened_to_the_bytes_it_takes() {
    let place = place("long");
    let ledger = place.join("ledger.jsonl");
    fs::write(&ledger, "").unwrap();
    run(&ledger, &["chart", "new", "mine"]);
    let described = "é".repeat(100);
    let add = |number: usize| {
        let name = format!("{number:010}");
        run(
            &ledger,
            &["chart", "add", &name, "--description", &described],
        );
        name
    };

    let first = add(0);
    assert!(told_at_a_message(&ledger, "t1").contains(&format!("{first} (é")));
    let accounts = LIMIT / described.len() + 5;
    for number in 1..accounts {
        add(number);
    }
    // More bytes than are taken, and far fewer characters.
    assert!(accounts * described.len() > LIMIT);
    assert!(accounts * (described.chars().count() + 20) < LIMIT * 4 / 5);
    let told = told_at_a_message(&ledger, "t1");
    assert!(told.contains(&first) && !told.contains('é'), "{told}");
    assert!(told.len() <= LIMIT, "{}", told.len());
}

#[test]
fn a_prompt_before_that_has_no_account_is_named_at_the_next_one() {
    let place = place("before");
    let records = place.join("records");
    // The prompts of the last day are looked at: a time yet to come is one of them whenever this runs.
    let lines: Vec<String> = main_record()
        .iter()
        .map(|line| line.replace("2030-01-02T", "2200-01-02T"))
        .collect();
    write(&records, "sessions", &name(SESSION), &lines);
    let ledger = place.join("ledger.jsonl");
    import(&ledger, &records);
    let told = told_at_a_message(&ledger, "t2");
    assert!(
        told.contains("--prompt t1 --by agent --account ACCOUNT"),
        "{told}"
    );
}

#[test]
fn a_hook_of_a_place_that_cannot_be_read_is_said_and_counted_by_listen() {
    let place = place("hooks_unread");
    let (ledger, codex) = (place.join("ledger.jsonl"), place.join("codex"));
    let mut listen = program(&ledger, &["listen", "--port", "0"])
        .env("CODEX_HOME", &codex)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(listen.stdout.take().unwrap());
    let err = BufReader::new(listen.stderr.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let port = first.trim().rsplit(':').next().unwrap().to_string();
    let listening = Listening(listen, port);
    let (to, from) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for line in err.lines().map_while(Result::ok) {
            if to.send(line).is_err() {
                break;
            }
        }
    });

    // With no id of the tool call.
    let input = hook_input("PreToolUse", &place.join("command-that-was-run"), json!({}));
    let (out, said) = hook(&ledger, &listening.1, &input.to_string());
    assert_eq!(out, "");
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(said.contains("`tool_use_id`"), "{said}");
    assert!(!said.contains("did not answer"), "{said}");
    loop {
        let line = from.recv_timeout(Duration::from_secs(30)).unwrap();
        if line.contains("a hook could not be read") {
            break;
        }
    }
}
