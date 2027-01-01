//! A label on a prompt reaches the calls its subagents made for it, and no other.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tokenprobe::adapters::Agent;
use tokenprobe_core::app::intake;
use tokenprobe_core::domain::words::{AgentId, AgentKey, PromptId, SessionId};

const SESSION: &str = "c9000000-0000-4000-8000-000000000000";
const AGENT: &str = "a9000000000000001";
const NESTED: &str = "a9000000000000002";
const FIRST: &str = "c9000000-0000-4000-8000-0000000000b1";
const SECOND: &str = "c9000000-0000-4000-8000-0000000000b2";

fn id(n: u32) -> String {
    format!("c9000000-0000-4000-8000-{n:012x}")
}

fn line(n: u32, parent: Option<u32>, agent: Option<&str>, more: Value) -> Value {
    let mut line = json!({
        "type": "user",
        "uuid": id(n),
        "parentUuid": parent.map(id),
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"},
    });
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
    }
    for (name, value) in more.as_object().unwrap() {
        line[name] = value.clone();
    }
    line
}

/// A response; `tool` is the id, the name and the input of the tool call it asks for.
fn response(n: u32, call: &str, agent: Option<&str>, tool: Option<(&str, &str, Value)>) -> Value {
    let content = match tool {
        None => json!([{"type": "text", "text": "placeholder"}]),
        Some((id, name, input)) => {
            json!([{"type": "tool_use", "id": id, "name": name, "input": input}])
        }
    };
    let usage = json!({"input_tokens": 1, "output_tokens": 2,
                       "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4});
    let message = json!({"id": format!("msg_{call}"), "model": "model-a", "role": "assistant",
                         "content": content, "stop_reason": "end_turn", "usage": usage});
    line(
        n,
        Some(n - 1),
        agent,
        json!({"type": "assistant", "requestId": call, "message": message}),
    )
}

/// The session starts AGENT in the first prompt; AGENT starts NESTED. In the second prompt the
/// session sends a message to `to`, while AGENT still works.
fn records(to: &str) -> Vec<(String, String)> {
    let start = || json!({"description": "placeholder", "prompt": "placeholder"});
    let main = [
        line(1, None, None, json!({"promptId": FIRST})),
        response(
            2,
            "req_main_first",
            None,
            Some(("toolu_1", "Agent", start())),
        ),
        line(3, Some(2), None, json!({"promptId": SECOND})),
        response(
            4,
            "req_main_second",
            None,
            Some((
                "toolu_2",
                "SendMessage",
                json!({"to": to, "message": "placeholder"}),
            )),
        ),
    ];
    let agent = Some(AGENT);
    let result = json!({"promptId": SECOND, "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": "toolu_9", "content": "placeholder"}]}});
    let later = json!({"isMeta": true, "origin": {"kind": "coordinator"}, "promptId": SECOND});
    let of_agent = [
        line(11, None, agent, json!({"promptId": FIRST})),
        response(
            12,
            "req_opening",
            agent,
            Some(("toolu_3", "Agent", start())),
        ),
        // Written while the session was in the second prompt: it answers the opening still.
        line(13, Some(12), agent, result),
        response(14, "req_late_line", agent, None),
        line(15, Some(14), agent, later),
        response(16, "req_later", agent, None),
    ];
    let nested = [
        line(21, None, Some(NESTED), json!({"promptId": SECOND})),
        response(22, "req_nested", Some(NESTED), None),
    ];
    let text = |lines: &[Value]| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let below = format!("{SESSION}/subagents");
    vec![
        (format!("{SESSION}.jsonl"), text(&main)),
        (format!("{below}/agent-{AGENT}.jsonl"), text(&of_agent)),
        (
            format!("{below}/agent-{AGENT}.meta.json"),
            json!({"agentType": "general-purpose", "toolUseId": "toolu_1"}).to_string(),
        ),
        (format!("{below}/agent-{NESTED}.jsonl"), text(&nested)),
        (
            format!("{below}/agent-{NESTED}.meta.json"),
            json!({"agentType": "Explore", "toolUseId": "toolu_3", "parentAgentId": AGENT})
                .to_string(),
        ),
    ]
}

struct Shelf {
    ledger: PathBuf,
}

impl Shelf {
    fn of(test: &str, records: &[(String, String)]) -> Shelf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
        let _ = std::fs::remove_dir_all(&dir);
        for (name, text) in records {
            let path = dir.join("records").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let shelf = Shelf {
            ledger: dir.join("ledger.jsonl"),
        };
        let records = dir.join("records");
        let said = shelf.ok(&["import", records.to_str().unwrap()]);
        assert!(said.contains("could not be read: 0"), "{said}");
        let again = shelf.ok(&["import", records.to_str().unwrap()]);
        assert!(
            again.starts_with("calls: 0 new") && again.contains("links between calls: 0 new"),
            "{again}"
        );
        shelf
    }

    fn ok(&self, args: &[&str]) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        let out = command
            .arg("--ledger")
            .arg(&self.ledger)
            .args(args)
            // The settings of whoever runs the test limit nothing here.
            .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("HOME", env!("CARGO_TARGET_TMPDIR"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn rows(&self) -> Vec<Value> {
        let lines = self.ok(&["rows"]);
        let lines = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        lines
            .filter(|line: &Value| line["call"].is_string())
            .collect()
    }

    fn row(&self, call: &str) -> Value {
        self.rows()
            .into_iter()
            .find(|row| row["call"] == call)
            .unwrap()
    }

    /// The calls that have the tag, by id.
    fn tagged(&self, tag: &str) -> Vec<String> {
        let has = |row: &Value| {
            row["tags"]
                .as_array()
                .unwrap()
                .iter()
                .any(|has| has["tag"] == tag)
        };
        let rows = self.rows();
        rows.iter()
            .filter(|row| has(row))
            .map(|row| row["call"].as_str().unwrap().into())
            .collect()
    }
}

#[test]
fn a_label_on_a_prompt_reaches_the_calls_its_subagents_made_for_it() {
    let shelf = Shelf::of("reaches", &records(AGENT));
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--prompt",
        FIRST,
        "--tag",
        "#commit:a1b2",
    ]);
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--prompt",
        SECOND,
        "--tag",
        "#commit:c3d4",
    ]);
    let first = [
        "req_late_line",
        "req_main_first",
        "req_nested",
        "req_opening",
    ];
    assert_eq!(shelf.tagged("#commit:a1b2"), first);
    assert_eq!(
        shelf.tagged("#commit:c3d4"),
        ["req_later", "req_main_second"]
    );

    // The prompt the record names is kept as it is, beside the one the call served.
    let late = shelf.row("req_late_line");
    assert_eq!(
        (&late["prompt"], &late["serves"]["prompt"]),
        (&json!(SECOND), &json!(FIRST))
    );
    let nested = shelf.row("req_nested");
    assert_eq!(
        nested["serves"],
        json!({
            "prompt": FIRST, "way": "records", "through": [NESTED, AGENT], "continued": [],
            "strength": "record",
        })
    );
}

/// ADR-149 as it is amended: while no record says what a call of a subagent answers, the prompt the
/// hook says it was started in stands, as an estimate, and gives way to the records.
#[test]
fn a_subagent_has_the_prompt_it_was_started_in_until_its_record_is_imported() {
    let whole = records(AGENT);
    let shelf = Shelf::of("started_in", &whole[..1]);
    // The events tell of a call of it, with the prompt its session is in at that moment.
    let ledger = &shelf.ledger;
    let event = include_str!("fixtures/claude_code_events/nested_events.json");
    let parts = tokenprobe::adapters::decode_logs(
        event.as_bytes(),
        tokenprobe_core::domain::words::Moment::at(1),
    );
    let store = common::store(ledger);
    for (_, decoded) in parts {
        intake::take(decoded.told, &mut store.calls(), &mut store.subagents()).unwrap();
    }
    let row = shelf
        .rows()
        .into_iter()
        .find(|row| row["run"]["agent"].is_string())
        .unwrap();
    let (call, agent) = (
        row["call"].as_str().unwrap(),
        row["run"]["agent"].as_str().unwrap(),
    );
    assert!(row["serves"]["stopped"].is_string(), "{row}");

    let key = AgentKey {
        session: SessionId::new(row["session"].as_str().unwrap()).unwrap(),
        agent: AgentId::new(agent).unwrap(),
    };
    intake::began(key, PromptId::new(FIRST).unwrap(), &mut store.subagents()).unwrap();
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--record",
        "--prompt",
        FIRST,
        "--account",
        "fix",
    ]);
    let started = shelf.row(call);
    let serves = json!({
        "prompt": FIRST, "way": "start", "through": [agent], "continued": [], "strength": "estimate",
    });
    assert_eq!(started["serves"], serves);
    assert_eq!(started["account"]["path"], json!(["work", "fix"]));
    assert_eq!(started["account"]["strength"], "estimate");
}

/// The records, with AGENT compacted after the line it wrote late in the first prompt's work;
/// `names` is what the line that marks the compaction names.
fn compacted(names: Value) -> Vec<(String, String)> {
    let mut records = records(AGENT);
    let agent = Some(AGENT);
    let mut boundary = json!({"type": "system", "subtype": "compact_boundary"});
    for (name, value) in names.as_object().unwrap() {
        boundary[name] = value.clone();
    }
    let boundary = line(31, None, agent, boundary);
    let summary = line(
        32,
        Some(31),
        agent,
        json!({"promptId": SECOND, "isCompactSummary": true}),
    );
    let after = response(33, "req_compacted", agent, None);
    records[1].1 += &format!("{boundary}\n{summary}\n{after}\n");
    records
}

/// What the line that marks the compaction of [`compacted`] names.
fn names_the_last_line() -> Value {
    json!({"compactMetadata": {"preservedSegment": {"tailUuid": id(14)}}})
}

#[test]
fn a_label_on_a_prompt_reaches_the_calls_after_a_compaction() {
    let shelf = Shelf::of("compacted", &compacted(names_the_last_line()));
    shelf.ok(&["label", "--by", "me", "--prompt", FIRST, "--tag", "#first"]);
    assert_eq!(
        shelf.tagged("#first"),
        [
            "req_compacted",
            "req_late_line",
            "req_main_first",
            "req_nested",
            "req_opening",
        ]
    );
}

/// The ledger first holds that no instruction could be told of the call, and the same records,
/// read again with the line named, place it.
#[test]
fn a_call_the_ledger_held_as_untold_is_placed_by_another_import() {
    let shelf = Shelf::of("compacted_again", &compacted(json!({})));
    shelf.ok(&["label", "--by", "me", "--prompt", FIRST, "--tag", "#first"]);
    assert_eq!(
        shelf.row("req_compacted")["serves"],
        json!({"stopped": "answer_untold", "at": AGENT})
    );
    shelf.import(&compacted(names_the_last_line()));
    assert_eq!(shelf.row("req_compacted")["serves"]["prompt"], FIRST);
    assert!(shelf.tagged("#first").contains(&"req_compacted".to_owned()));
}

/// ADR-161: a way that could not be used says nothing a later record would dispute.
#[test]
fn a_prompt_that_could_not_be_used_is_told_by_another_import() {
    let whole = records(AGENT);
    let first = format!(r#""promptId":"{FIRST}""#);
    for (name, unusable) in [
        ("number", r#""promptId":7"#),
        ("blank", r#""promptId":" ""#),
    ] {
        let mut broken = whole.clone();
        assert!(broken[0].1.contains(&first));
        broken[0].1 = broken[0].1.replace(&first, unusable);
        let shelf = Shelf::of(&format!("told_again_{name}"), &broken);
        assert_eq!(shelf.row("req_main_first")["prompt"], Value::Null);
        let opening = shelf.row("req_opening");
        assert!(opening["serves"]["stopped"].is_string(), "{opening}");
        assert!(opening["tokens"]["input"].is_u64(), "{opening}");
        shelf.import(&whole);
        for call in ["req_main_first", "req_opening", "req_nested"] {
            assert_eq!(shelf.row(call)["serves"]["prompt"], FIRST, "{name}: {call}");
        }
    }
}

#[test]
fn a_call_whose_prompt_cannot_be_told_says_why_and_takes_no_label_of_a_prompt() {
    let shelf = Shelf::of("stops", &records(NESTED));
    shelf.ok(&[
        "label", "--by", "me", "--prompt", SECOND, "--tag", "#second",
    ]);
    assert_eq!(shelf.tagged("#second"), ["req_main_second"]);
    let later = shelf.row("req_later");
    assert_eq!(
        later["serves"],
        json!({"stopped": "not_confirmed", "at": AGENT})
    );
}

/// The same session later: the session itself and AGENT have each called the tool `label`.
fn records_after_labels() -> Vec<(String, String)> {
    let mut records = records(AGENT);
    let label = |id| Some((id, "mcp__tokenprobe__label", json!({})));
    let main = response(5, "req_main_label", None, label("toolu_label_main"));
    let agent = response(
        17,
        "req_agent_label",
        Some(AGENT),
        label("toolu_label_agent"),
    );
    records[0].1 += &format!("{main}\n");
    records[1].1 += &format!("{agent}\n");
    records
}

fn call(id: u32, tool_call: Option<&str>, arguments: Value) -> Value {
    let mut params = json!({ "name": "label", "arguments": arguments });
    if let Some(tool_call) = tool_call {
        params["_meta"] = json!({ "claudecode/toolUseId": tool_call });
    }
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params })
}

impl Shelf {
    /// What the server of the tool answers to these messages.
    fn mcp(&self, messages: &[Value]) -> Vec<Value> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command.arg("--ledger").arg(&self.ledger).arg("mcp");
        let command = command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut server = command.spawn().unwrap();
        let mut input = server.stdin.take().unwrap();
        for message in messages {
            writeln!(input, "{message}").unwrap();
        }
        drop(input);
        let out = server.wait_with_output().unwrap();
        assert!(out.status.success());
        let out = String::from_utf8(out.stdout).unwrap();
        out.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn waiting(&self) -> Value {
        let rows = self.ok(&["rows"]);
        let last: Value = serde_json::from_str(rows.lines().last().unwrap()).unwrap();
        last["end"]["labels_waiting"].clone()
    }

    fn import(&self, records: &[(String, String)]) {
        let dir = self.ledger.with_file_name("records");
        for (name, text) in records {
            std::fs::write(dir.join(name), text).unwrap();
        }
        self.ok(&["import", dir.to_str().unwrap()]);
    }
}

#[test]
fn an_agent_labels_the_work_it_is_doing_and_the_import_finds_which_that_was() {
    let shelf = Shelf::of("agent_labels", &records(AGENT));
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "fix"]);
    shelf.ok(&["chart", "add", "review"]);
    let client =
        json!({ "clientInfo": { "name": "claude-code" }, "protocolVersion": "2025-06-18" });
    let answers = shelf.mcp(&[
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": client }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        call(
            3,
            Some("toolu_label_main"),
            json!({ "account": "fix", "tags": ["#issue:12"] }),
        ),
        call(4, Some("toolu_label_agent"), json!({ "account": "review" })),
    ]);
    assert_eq!(answers.len(), 4, "a notification is not answered");
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
    let described = answers[1]["result"]["tools"][0]["description"]
        .as_str()
        .unwrap();
    assert!(described.ends_with("Accounts: fix, review."), "{described}");
    assert_eq!(answers[2]["result"]["isError"], false, "{}", answers[2]);

    // The record of the tool calls is not imported yet: the labels wait, and are counted.
    assert_eq!(shelf.waiting(), 3);
    assert!(shelf.tagged("#issue:12").is_empty());
    shelf.import(&records_after_labels());
    assert_eq!(shelf.waiting(), 0);

    // The session's label is on its prompt, and reaches what its subagents did for that prompt.
    let second = [
        "req_agent_label",
        "req_later",
        "req_main_label",
        "req_main_second",
    ];
    assert_eq!(shelf.tagged("#issue:12"), second);
    let account = |call: &str| shelf.row(call)["account"]["path"][0].clone();
    assert_eq!(account("req_main_second"), "fix");
    // The subagent's label is on all it did, and on what the subagent it started did.
    for call in ["req_opening", "req_later", "req_nested"] {
        assert_eq!(account(call), "review", "{call}");
    }
    assert_eq!(
        shelf.row("req_main_first")["account"]["unlabelled"],
        "not_covered"
    );
    let from = &shelf.row("req_nested")["account"]["from"];
    assert_eq!(
        (&from["on"], &from["by"], &from["strength"]),
        (&json!("agent"), &json!("claude-code"), &json!("record"))
    );
    assert_eq!(
        (&from["on_id"], &from["made_with"]),
        (&json!(AGENT), &json!("toolu_label_agent"))
    );
    let from = &shelf.row("req_main_second")["account"]["from"];
    assert_eq!(
        (&from["on_id"], &from["made_with"]),
        (&json!(SECOND), &json!("toolu_label_main"))
    );
}

#[test]
fn the_last_label_holds_whichever_way_it_was_given() {
    let shelf = Shelf::of("last_holds", &records(AGENT));
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "fix"]);
    shelf.ok(&["chart", "add", "docs"]);
    shelf.import(&records_after_labels());
    let account = || shelf.row("req_main_second")["account"]["path"][0].clone();
    // It puts right what the agent gave: an estimate would not hold over that (ADR-177).
    let by_hand = |name: &str| {
        let given = ["label", "--by", "me", "--prompt", SECOND, "--account", name];
        shelf.ok(&[&given[..], &["--correct"]].concat())
    };
    by_hand("fix");
    shelf.mcp(&[call(
        1,
        Some("toolu_label_main"),
        json!({ "account": "docs" }),
    )]);
    assert_eq!(account(), "docs");
    assert_eq!(by_hand("fix"), "labels: 1 new, 0 held already\n");
    assert_eq!(account(), "fix");
    // The same word by another writer is kept: it says who else said it (ADR-148). The same
    // again from that writer is not.
    let by_agent = || {
        let answers = shelf.mcp(&[call(
            1,
            Some("toolu_label_main"),
            json!({ "account": "fix" }),
        )]);
        answers[0]["result"]["content"][0]["text"].clone()
    };
    assert_eq!(by_agent(), "labels: 1 new, 0 held already");
    assert_eq!(by_agent(), "labels: 0 new, 1 held already");
}

#[test]
fn a_subagent_is_labelled_by_the_one_who_started_it() {
    let shelf = Shelf::of("kicker", &records(AGENT));
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "review"]);
    shelf.mcp(&[call(
        1,
        Some("toolu_unknown"),
        json!({ "account": "review", "agent": NESTED }),
    )]);
    let labelled = |call: &str| shelf.row(call)["account"]["path"][0] == "review";
    assert!(labelled("req_nested") && !labelled("req_opening") && !labelled("req_main_first"));
}

#[test]
fn a_tool_call_that_cannot_be_kept_says_what_to_do_and_keeps_nothing() {
    let shelf = Shelf::of("tool_refused", &records(AGENT));
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "fix"]);
    let kept = common::kept(&shelf.ledger);
    let answers = shelf.mcp(&[
        call(1, Some("toolu_label_main"), json!({ "account": "fxi" })),
        call(2, None, json!({ "account": "fix" })),
        call(3, Some("toolu_label_main"), json!({ "acount": "fix" })),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }),
    ]);
    let text = |at: usize| {
        answers[at]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
    };
    assert!(
        text(0).contains("no account named fxi; it has: fix"),
        "{}",
        text(0)
    );
    assert!(text(1).contains("no id of this tool call"), "{}", text(1));
    // The agent sees what is wrong with what it gave as the result of the tool.
    assert_eq!(answers[2]["result"]["isError"], true);
    assert!(text(2).contains("acount"), "{}", text(2));
    assert_eq!(answers[3]["error"]["code"], -32601);
    assert_eq!(common::kept(&shelf.ledger), kept);
}

#[test]
fn agents_that_label_at_the_same_time_all_keep_their_labels() {
    let shelf = Shelf::of("at_once", &records(AGENT));
    std::thread::scope(|scope| {
        for writer in 0..8 {
            let shelf = &shelf;
            scope.spawn(move || {
                let tag = format!("#writer:{writer}");
                let answers =
                    shelf.mcp(&[call(1, Some("toolu_label_main"), json!({ "tags": [tag] }))]);
                assert_eq!(answers[0]["result"]["isError"], false, "{}", answers[0]);
            });
        }
    });
    shelf.import(&records_after_labels());
    assert_eq!(
        shelf.row("req_main_second")["tags"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
}

#[test]
fn the_turn_a_finished_subagent_begins_continues_the_prompt_that_started_it() {
    const NOTICED: &str = "c9000000-0000-4000-8000-0000000000b3";
    let mut records = records(AGENT);
    let text = "<task-notification>\n<tool-use-id>toolu_1</tool-use-id>\n</task-notification>";
    let notice = line(
        5,
        Some(4),
        None,
        json!({
            "promptId": NOTICED,
            "origin": {"kind": "task-notification"},
            "message": {"role": "user", "content": text},
        }),
    );
    let after = response(6, "req_main_noticed", None, None);
    records[0].1 += &format!("{notice}\n{after}\n");
    let shelf = Shelf::of("noticed", &records);
    shelf.ok(&["chart", "new", "own"]);
    shelf.ok(&["chart", "add", "fix"]);
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--record",
        "--prompt",
        FIRST,
        "--account",
        "fix",
    ]);
    // It is of the prompt that started the subagent, not of the one before it in the record.
    let row = shelf.row("req_main_noticed");
    let serves = json!({
        "prompt": FIRST, "way": "records", "through": [], "continued": [NOTICED],
        "strength": "estimate",
    });
    assert_eq!(row["serves"], serves);
    assert_eq!(row["account"]["path"], json!(["fix"]));
    assert_eq!(row["account"]["strength"], "estimate");
    assert_eq!(shelf.row("req_main_first")["account"]["strength"], "record");
    // A label on the turn itself is nearer.
    shelf.ok(&["chart", "add", "docs"]);
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--record",
        "--prompt",
        NOTICED,
        "--account",
        "docs",
    ]);
    // The record of the call names that turn, so nothing is estimated on the way to it.
    let account = &shelf.row("req_main_noticed")["account"];
    assert_eq!(account["path"], json!(["docs"]));
    assert_eq!(account["strength"], "record");
}

/// A session that is gone on with under another id is told there of what it began before.
#[test]
fn a_turn_that_a_notice_begins_continues_a_prompt_of_another_session() {
    const NOTICED: &str = "c9000000-0000-4000-8000-0000000000b3";
    const OTHER: &str = "c9000000-0000-4000-8000-00000000000f";
    let mut records = records(AGENT);
    let text = "<task-notification>\n<tool-use-id>toolu_1</tool-use-id>\n</task-notification>";
    let notice = json!({
        "promptId": NOTICED,
        "origin": {"kind": "task-notification"},
        "message": {"role": "user", "content": text},
    });
    let notice = line(5, None, None, notice);
    let after = response(6, "req_elsewhere", None, None);
    let lines = format!("{notice}\n{after}\n").replace(SESSION, OTHER);
    records.push((format!("{OTHER}.jsonl"), lines));
    let shelf = Shelf::of("noticed_elsewhere", &records);
    let serves = json!({
        "prompt": FIRST, "way": "records", "through": [], "continued": [NOTICED],
        "strength": "estimate",
    });
    assert_eq!(shelf.row("req_elsewhere")["serves"], serves);
}

/// A session with what [`records`] has nothing of: a skill a tool call loaded, the branch and the
/// worktree of a directory, tokens written to the cache by how long they are kept, a file a tool
/// call worked on and the commit it made.
fn records_of_the_rest() -> (String, String) {
    const OTHER: &str = "c9000000-0000-4000-8000-0000000000c0";
    let prompt = "c9000000-0000-4000-8000-0000000000b4";
    let result = |tool_call: &str| {
        json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": tool_call, "content": "placeholder"}]})
    };
    let asked = line(41, None, None, json!({"promptId": prompt}));
    let load = Some(("toolu_load", "Skill", json!({"skill": "draft"})));
    let load = response(42, "req_loads", None, load);
    let loaded = json!({"promptId": prompt, "message": result("toolu_load")});
    let loaded = line(43, Some(42), None, loaded);
    let file = json!({"file_path": "/srv/demo/.worktrees/login/a.rs"});
    let mut work = response(44, "req_works", None, Some(("toolu_work", "Bash", file)));
    work["attributionSkill"] = json!("draft");
    work["gitBranch"] = json!("feat/login");
    work["cwd"] = json!("/srv/demo/.worktrees/login");
    work["message"]["usage"]["cache_creation"] =
        json!({"ephemeral_5m_input_tokens": 1, "ephemeral_1h_input_tokens": 3});
    let commit = json!({"commit": {"sha": "a1b2c3d", "kind": "committed"}});
    let committed = json!({
        "toolUseResult": {"gitOperation": commit},
        "message": result("toolu_work"),
    });
    let committed = line(45, Some(44), None, committed);
    let text = [asked, load, loaded, work, committed]
        .into_iter()
        .map(|mut line| {
            line["sessionId"] = json!(OTHER);
            format!("{line}\n")
        })
        .collect();
    (format!("{OTHER}.jsonl"), text)
}

/// Its records give all but what its events alone say: the purpose of a call and its cost.
#[test]
fn what_claude_code_offers_is_what_its_rows_show() {
    let mut records = records(AGENT);
    let text = "<task-notification>\n<tool-use-id>toolu_1</tool-use-id>\n</task-notification>";
    let notice = json!({
        "promptId": "c9000000-0000-4000-8000-0000000000b3",
        "origin": {"kind": "task-notification"},
        "message": {"role": "user", "content": text},
    });
    let notice = line(5, Some(4), None, notice);
    let after = response(6, "req_main_noticed", None, None);
    records[0].1 += &format!("{notice}\n{after}\n");
    records.push(records_of_the_rest());
    let shelf = Shelf::of("offers", &records);

    // A repository has a name where the import gives it one.
    let dir = shelf.ledger.parent().unwrap();
    let repos = dir.join("repos.json");
    let named = json!([{"repo": "acme/demo", "path": "/srv/demo"}]);
    std::fs::write(&repos, named.to_string()).unwrap();
    let below = dir.join("records");
    let (below, repos) = (below.to_str().unwrap(), repos.to_str().unwrap());
    shelf.ok(&["import", below, "--repos", repos]);

    let event = include_str!("fixtures/claude_code_events/calls.json");
    let parts = tokenprobe::adapters::decode_logs(
        event.as_bytes(),
        tokenprobe_core::domain::words::Moment::at(1),
    );
    let store = common::store(&shelf.ledger);
    for (_, decoded) in parts {
        intake::take(decoded.told, &mut store.calls(), &mut store.subagents()).unwrap();
    }

    let rows: Vec<Value> = shelf
        .ok(&["rows"])
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|line: &Value| line["row"].is_string())
        .collect();
    common::offers_hold(Agent::ClaudeCode, &rows);
}

#[test]
fn the_provided_rules_know_the_agents_whose_name_says_what_they_are_for() {
    let shelf = Shelf::of("provided_rules", &records(AGENT));
    let account = || shelf.row("req_nested")["account"].clone();
    let given = account();
    assert_eq!(given["path"], json!(["work", "research"]));
    assert_eq!(
        (&given["from"]["rule"], &given["strength"]),
        (&json!("Explore"), &json!("estimate"))
    );
    assert!(given["from"]["rules"].is_string() && given["from"]["by"] == "tokenprobe");
    assert_eq!(
        shelf.row("req_opening")["account"]["unlabelled"],
        "not_covered"
    );

    // They go along to a copy, and stop when the copy does without the account.
    shelf.ok(&["chart", "copy", "mine"]);
    shelf.ok(&["chart", "rename", "research", "reading"]);
    assert_eq!(account()["path"], json!(["work", "reading"]));
    shelf.ok(&["chart", "retire", "reading"]);
    assert_eq!(account()["unlabelled"], "not_covered");
    shelf.ok(&["chart", "restore", "reading"]);
    // A label given by hand stays over them.
    shelf.ok(&["label", "--by", "me", "--prompt", FIRST, "--account", "fix"]);
    assert_eq!(account()["path"], json!(["work", "fix"]));
}

#[test]
fn a_tool_call_has_a_row_and_a_label_of_its_own_and_else_those_of_its_call() {
    let shelf = Shelf::of("tool_calls", &records(AGENT));
    let row = |id: &str| -> Value {
        let lines = shelf.ok(&["rows"]);
        let mut rows = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap());
        rows.find(|row: &Value| row["tool_call"] == id).unwrap()
    };
    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--prompt",
        FIRST,
        "--account",
        "fix",
        "--tag",
        "#a",
    ]);
    let nested = row("toolu_3");
    assert_eq!(
        (&nested["tool"], &nested["asked_by"]),
        (&json!("Agent"), &json!("req_opening"))
    );
    assert_eq!(nested["serves"]["prompt"], FIRST);
    assert_eq!(nested["account"]["path"], json!(["work", "fix"]));
    assert!(nested.get("tokens").is_none());

    shelf.ok(&[
        "label",
        "--by",
        "me",
        "--tool-call",
        "toolu_3",
        "--account",
        "docs",
        "--tag",
        "#b",
    ]);
    let own = row("toolu_3");
    assert_eq!(own["account"]["path"], json!(["work", "docs"]));
    assert_eq!(own["account"]["from"]["on"], "tool_call");
    let tags = own["tags"].as_array().unwrap();
    let tags: Vec<&Value> = tags.iter().map(|tag| &tag["tag"]).collect();
    assert_eq!(tags, ["#a", "#b", "#direct"]);
    // It reaches neither its call nor the subagent it started.
    for call in ["req_opening", "req_nested"] {
        assert_eq!(
            shelf.row(call)["account"]["path"],
            json!(["work", "fix"]),
            "{call}"
        );
    }
    assert!(shelf.tagged("#b").is_empty());
}

#[test]
fn a_label_is_held_already_only_from_the_same_writer_and_no_surer() {
    let shelf = Shelf::of("held_already", &records(AGENT));
    let give = |by: &str, record: bool| {
        let mut args = vec!["label", "--by", by, "--prompt", FIRST, "--tag", "#x"];
        args.extend(record.then_some("--record"));
        shelf.ok(&args)
    };
    let (kept, held) = (
        "labels: 1 new, 0 held already\n",
        "labels: 0 new, 1 held already\n",
    );
    assert_eq!(give("me", false), kept);
    assert_eq!(give("me", false), held);
    assert_eq!(give("you", false), kept);
    assert_eq!(give("you", true), kept);
    assert_eq!(give("you", false), held);
}

#[test]
fn a_provided_row_in_the_rules_of_a_user_is_asked_as_a_provided_one() {
    for copied in [false, true] {
        let shelf = Shelf::of(&format!("listed_rules_{copied}"), &records(AGENT));
        if copied {
            shelf.ok(&["chart", "copy", "mine"]);
        }
        let mut rules: Vec<Value> = serde_json::from_str(&shelf.ok(&["rules", "list"])).unwrap();
        rules.push(json!({"name": "own", "agent": "nobody", "account": "fix"}));
        let file = shelf.ledger.with_file_name("rules.json");
        std::fs::write(&file, json!(rules).to_string()).unwrap();
        shelf.ok(&["rules", "set", file.to_str().unwrap()]);
        // No record says what these calls were for.
        assert_eq!(
            shelf.row("req_opening")["account"]["unlabelled"],
            "not_covered"
        );
        let explore = &shelf.row("req_nested")["account"];
        assert_eq!(explore["path"], json!(["work", "research"]));
        assert_eq!(explore["from"]["when"], json!({"agent": "Explore"}));
    }
}

#[test]
fn a_rule_that_asks_for_the_type_custom_is_refused() {
    let shelf = Shelf::of("custom_type", &records(AGENT));
    let file = shelf.ledger.with_file_name("rules.json");
    let set = |agent: &str| {
        let rules = json!([{"name": "own", "agent": agent, "account": "fix"}]);
        std::fs::write(&file, rules.to_string()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
            .arg("--ledger")
            .arg(&shelf.ledger)
            .args(["rules", "set", file.to_str().unwrap()])
            .output()
            .unwrap()
    };
    let out = set("custom");
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    let why = "the rule own: `custom` is what the events say of every agent of a user's own, \
               not the name of a type";
    assert!(said.contains(why), "{said}");
    let out = set("Explore");
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn a_subagent_is_labelled_before_it_is_imported_by_an_agent_and_by_a_hand() {
    const UNSEEN: &str = "a9000000000000003";
    let shelf = Shelf::of("unseen_agent", &records(AGENT));
    let answers = shelf.mcp(&[call(
        1,
        Some("toolu_unknown"),
        json!({ "tags": ["#x"], "agent": UNSEEN }),
    )]);
    assert_eq!(answers[0]["result"]["isError"], false, "{}", answers[0]);
    assert_eq!(shelf.waiting(), 1);
    let said = shelf.ok(&["label", "--by", "me", "--agent", UNSEEN, "--tag", "#y"]);
    assert_eq!(said, "labels: 1 new, 0 held already\n");
    assert_eq!(shelf.waiting(), 2);
    // Nothing of it is refused for being unknown, and what is wrong with it is.
    let out = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(&shelf.ledger)
        .args([
            "label",
            "--by",
            "me",
            "--agent",
            UNSEEN,
            "--account",
            "none",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(shelf.waiting(), 2);
}

/// What `import` and then `report` say of these records, imported into an empty ledger.
fn imported_and_reported(test: &str, records: &[(String, String)]) -> (String, String) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    for (name, text) in records {
        let path = dir.join("records").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let shelf = Shelf {
        ledger: dir.join("ledger.jsonl"),
    };
    let records = dir.join("records");
    let imported = shelf.ok(&["import", records.to_str().unwrap()]);
    (imported, shelf.ok(&["report"]))
}

/// ADR-152: the copy a fork holds is another record of the call, and no difference.
#[test]
fn a_copy_is_counted_apart_from_a_call_on_which_what_was_received_differs() {
    let start = || json!({"description": "placeholder", "prompt": "placeholder"});
    let spawn = |agent| response(2, "req_spawn", agent, Some(("toolu_1", "Agent", start())));
    let below = format!("{SESSION}/subagents");
    let mut records = vec![
        (
            format!("{SESSION}.jsonl"),
            format!(
                "{}\n{}\n",
                line(1, None, None, json!({"promptId": FIRST})),
                spawn(None)
            ),
        ),
        (
            format!("{below}/agent-{AGENT}.jsonl"),
            format!(
                "{}\n{}\n",
                line(1, None, Some(AGENT), json!({"promptId": FIRST})),
                spawn(Some(AGENT))
            ),
        ),
        (
            format!("{below}/agent-{AGENT}.meta.json"),
            json!({"agentType": "fork", "toolUseId": "toolu_1"}).to_string(),
        ),
    ];
    let (imported, reported) = imported_and_reported("copy_apart", &records);
    assert!(
        imported.starts_with(
            "calls: 1 new, 0 held from the events, 0 held already, 1 held from another record\n\
             of the calls added, those on which what was received differs: 0\n"
        ),
        "{imported}"
    );
    assert!(
        reported.contains("on which what was received differs: 0\n"),
        "{reported}"
    );

    // Two records of one call with different tokens.
    let one = response(3, "req_twice", None, None);
    let mut other = one.clone();
    other["uuid"] = json!(id(4));
    other["message"]["usage"]["output_tokens"] = json!(5);
    records[0].1 += &format!("{one}\n{other}\n");
    let (imported, reported) = imported_and_reported("copy_and_difference", &records);
    assert!(
        imported.starts_with(
            "calls: 2 new, 0 held from the events, 0 held already, 2 held from another record\n\
             of the calls added, those on which what was received differs: 1\n"
        ),
        "{imported}"
    );
    assert!(
        reported.contains("on which what was received differs: 1\n"),
        "{reported}"
    );
}
