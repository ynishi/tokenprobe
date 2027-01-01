//! The session records of Codex, read into the ledger and written as rows. Every record here is made
//! by the test, with ids and texts of its own.

mod common;

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use tokenprobe::adapters::{Agent, Repos, UnreadBefore};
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
        let mut records = Records::below(Agent::Codex, place.join("grows"));
        let looked = records.of(Agent::Codex, &SessionId::new(SESSION).unwrap());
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

/// The session sends its subagent a later instruction, the subagent starts one of its own and sends
/// the session a message.
#[test]
fn a_later_instruction_goes_up_from_the_session_and_a_subagent_of_a_subagent_from_its_own() {
    let place = place("later");
    let records = place.join("records");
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
    write(&records, "sessions", &name(SESSION), &main);
    let file = write(&records, "sessions", &name(CHILD), &child);
    write(&records, "sessions", &name(GRANDCHILD), &grandchild);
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
        let mut records = Records::below(Agent::Codex, place.clone());
        let looked = records.of(Agent::Codex, &SessionId::new(session).unwrap());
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
