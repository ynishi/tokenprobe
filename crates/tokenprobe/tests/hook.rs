//! The command `hook` as Claude Code runs it: an event on standard input, an answer on standard
//! output.

mod common;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokenprobe_core::domain::call::{Call, Run, Source, Statement, Tokens, Unasked};
use tokenprobe_core::domain::words::{CallId, Moment, PromptId, SessionId};
use tokenprobe_core::ports::CallRepository;

/// The place of a ledger that is not there yet, in a directory that is.
fn ledger(test: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hook_{test}"));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("ledger.jsonl")
}

fn ran(ledger: &Path, args: &[&str], input: &[u8], attended: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.env_remove("CLAUDE_CODE_SESSION_ATTENDED");
    if let Some(attended) = attended {
        command.env("CLAUDE_CODE_SESSION_ATTENDED", attended);
    }
    let mut child = command
        .arg("--ledger")
        .arg(ledger)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    out
}

/// A port no one listens at.
fn free_port() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.local_addr().unwrap().port().to_string()
}

/// The answer to an event with `listen` asked for at a port, none when nothing is written.
fn answered(ledger: &Path, port: &str, event: &Value, attended: Option<&str>) -> Option<Value> {
    let args = ["hook", "--port", port];
    let out = ran(ledger, &args, event.to_string().as_bytes(), attended);
    let text = String::from_utf8(out.stdout).unwrap();
    (!text.is_empty()).then(|| serde_json::from_str(&text).unwrap())
}

/// What the agent is answered, none when nothing is. That no one listens is told to the user, and
/// at a message alone.
fn hook(ledger: &Path, event: Value, attended: Option<&str>) -> Option<Value> {
    let mut answer = answered(ledger, &free_port(), &event, attended);
    let members = answer.as_mut().and_then(Value::as_object_mut);
    let to_user = members.and_then(|members| members.remove("systemMessage"));
    let is_message = event["hook_event_name"] == "UserPromptSubmit";
    assert_eq!(to_user.is_some(), is_message, "{event}");
    answer.filter(|answer| answer != &json!({}))
}

/// Gives a label through the tool in a tool call of this id, and runs the hook that follows it.
fn label_by_tool(ledger: &Path, tool_call: &str, mut event: Value) -> Option<Value> {
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "label",
        "arguments": event["tool_input"],
        "_meta": { "claudecode/toolUseId": tool_call },
    }});
    let out = ran(ledger, &["mcp"], format!("{request}\n").as_bytes(), None);
    let done: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(done["result"]["isError"], false, "{done}");
    event["tool_use_id"] = tool_call.into();
    hook(ledger, event, None)
}

/// The directory of the files of a ledger.
fn store_of(ledger: &Path) -> PathBuf {
    ledger.with_extension("store")
}

/// Puts what is no database in the place of a file of the store.
fn damage(ledger: &Path, file: &str) {
    std::fs::create_dir_all(store_of(ledger)).unwrap();
    std::fs::write(store_of(ledger).join(file), "no database ".repeat(100)).unwrap();
}

fn event(name: &str, prompt: &str) -> Value {
    json!({
        "hook_event_name": name,
        "session_id": "session-a",
        "prompt_id": prompt,
        "stop_hook_active": false,
        "prompt": "the words of the message",
        "cwd": "/srv/work/place",
        "transcript_path": "/srv/work/record.jsonl",
    })
}

/// A call of `label` that was done.
fn labelled(prompt: &str, input: Value) -> Value {
    let mut event = event("PostToolUse", prompt);
    event["tool_name"] = "mcp__tokenprobe__label".into();
    event["tool_input"] = input;
    event
}

fn told(answer: Option<Value>) -> String {
    let answer = answer.expect("an answer");
    let text = &answer["hookSpecificOutput"]["additionalContext"];
    text.as_str().unwrap().to_string()
}

/// Whether the answer to a stop has the agent go on, and is not shown to the user as a problem.
fn holds(answer: &Value) -> bool {
    let said = &answer["hookSpecificOutput"];
    said["hookEventName"] == "Stop"
        && said["additionalContext"].is_string()
        && answer.get("decision").is_none()
}

fn is_held(ledger: &Path, prompt: &str) -> bool {
    let answer = hook(ledger, event("Stop", prompt), Some("1"));
    if let Some(answer) = &answer {
        assert!(holds(answer), "{answer}");
    }
    answer.is_some()
}

#[test]
fn each_event_has_its_answer_and_no_prompt_or_path_is_in_it() {
    let ledger = ledger("events");
    let prompt = hook(&ledger, event("UserPromptSubmit", "p1"), None).unwrap();
    assert_eq!(
        prompt["hookSpecificOutput"]["hookEventName"],
        "UserPromptSubmit"
    );
    let subagent = hook(&ledger, event("SubagentStart", "p1"), None);
    assert!(told(subagent).contains("for this subagent"));
    let stop = hook(&ledger, event("Stop", "p1"), Some("1")).unwrap();
    assert!(holds(&stop), "{stop}");
    let label = labelled("p1", json!({ "account": "fix" }));
    assert_eq!(label_by_tool(&ledger, "toolu_1", label), None);

    let all = [prompt.to_string(), stop.to_string()].concat();
    for kept in ["the words of the message", "/srv/work"] {
        assert!(!all.contains(kept), "{all}");
    }
}

#[test]
fn what_cannot_be_taken_is_answered_with_nothing() {
    let ledger = ledger("broken");
    for input in [
        "not json",
        "{}",
        r#"{"hook_event_name":"SessionStart","session_id":"a"}"#,
    ] {
        let out = ran(&ledger, &["hook"], input.as_bytes(), Some("1"));
        assert!(out.stdout.is_empty(), "{input}");
    }

    // Charts that cannot be read, and then labels: the agent is told nothing, and the user that no
    // one listens.
    for file in ["chart.db", "label.db"] {
        damage(&ledger, file);
        for name in ["UserPromptSubmit", "Stop"] {
            if (file, name) == ("label.db", "UserPromptSubmit") {
                continue;
            }
            let input = event(name, "p1");
            assert_eq!(hook(&ledger, input.clone(), Some("1")), None, "{file}");
            let args = ["hook", "--port", &free_port()];
            let out = ran(&ledger, &args, input.to_string().as_bytes(), Some("1"));
            let why = String::from_utf8(out.stderr).unwrap();
            assert!(why.contains(file), "{file}, {name}: {why}");
        }
        std::fs::remove_dir_all(store_of(&ledger)).unwrap();
    }
}

#[test]
fn a_subagent_is_told_also_when_its_start_cannot_be_kept() {
    let ledger = ledger("unkept_start");
    damage(&ledger, "subagent.db");
    let mut start = event("SubagentStart", "p1");
    start["agent_id"] = "a1".into();
    let args = ["hook", "--port", &free_port()];
    let out = ran(&ledger, &args, start.to_string().as_bytes(), None);
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("subagent.db")
    );
    let answer = serde_json::from_slice(&out.stdout).unwrap();
    assert!(told(Some(answer)).contains("for this subagent"));
}

#[test]
fn an_id_that_cannot_be_used_is_said_and_the_event_is_answered() {
    let ledger = ledger("unused_id");
    let mut start = event("SubagentStart", "p1");
    start["agent_id"] = "".into();
    let args = ["hook", "--port", &free_port()];
    let out = ran(&ledger, &args, start.to_string().as_bytes(), None);
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(why.contains("`agent_id` of the input"), "{why}");
    let answer = serde_json::from_slice(&out.stdout).unwrap();
    assert!(told(Some(answer)).contains("for this subagent"));
}

#[test]
fn a_label_of_the_prompt_lets_the_agent_stop() {
    let ledger = ledger("marked");
    let label = labelled("p1", json!({ "account": "fix", "tags": ["#a"] }));
    assert_eq!(label_by_tool(&ledger, "toolu_1", label), None);
    assert!(!is_held(&ledger, "p1"));
    assert!(is_held(&ledger, "p2"));
}

#[test]
fn a_label_of_a_subagent_or_of_tags_alone_is_none_of_the_prompt() {
    let ledger = ledger("unmarked");
    let mut within = labelled("p1", json!({ "account": "fix" }));
    within["agent_id"] = "a1".into();
    // The subagent did what it was told, and is not told of the work of another.
    assert_eq!(label_by_tool(&ledger, "toolu_1", within), None);

    let of_one = || labelled("p1", json!({ "account": "fix", "agent": "a1" }));
    let of_tags = || labelled("p1", json!({ "tags": ["#a"] }));
    let said = told(label_by_tool(&ledger, "toolu_2", of_one()));
    assert!(said.contains("on the subagent it names"), "{said}");
    let said = told(label_by_tool(&ledger, "toolu_3", of_tags()));
    assert!(said.contains("gave no account"), "{said}");
    assert!(is_held(&ledger, "p1"));

    // Once the prompt has its own, nothing is missed.
    let own = labelled("p1", json!({ "account": "docs" }));
    assert_eq!(label_by_tool(&ledger, "toolu_4", own), None);
    assert_eq!(label_by_tool(&ledger, "toolu_5", of_one()), None);
    assert_eq!(label_by_tool(&ledger, "toolu_6", of_tags()), None);
    assert!(!is_held(&ledger, "p1"));
}

/// The command a text names, with an account in its place.
#[cfg(unix)]
fn command_in(text: &str, account: &str) -> String {
    let named = text.split('`').find(|part| part.ends_with(" ACCOUNT"));
    let command = named.unwrap_or_else(|| panic!("no command: {text}"));
    command.replace(" ACCOUNT", &format!(" {account}"))
}

#[cfg(unix)]
#[test]
fn the_command_that_is_told_labels_the_work_without_the_tool() {
    let ledger = ledger("it's by hand");
    let run = |command: &str| {
        let done = Command::new("/bin/sh").args(["-c", command]).output();
        let done = done.unwrap();
        assert!(done.status.success(), "{command}: {done:?}");
        assert!(done.stderr.is_empty(), "{command}: {done:?}");
    };
    let of_prompt = told(hook(&ledger, event("UserPromptSubmit", "p1"), None));
    run(&command_in(&of_prompt, "fix"));
    assert!(!is_held(&ledger, "p1"));

    // The one it is held with is of the prompt it is held for.
    let held = told(hook(&ledger, event("Stop", "p2"), Some("1")));
    run(&command_in(&held, "fix"));
    assert!(!is_held(&ledger, "p2"));

    // That of a subagent is of the subagent, and not of the prompt.
    let mut start = event("SubagentStart", "p3");
    start["agent_id"] = "a1".into();
    let of_subagent = command_in(&told(hook(&ledger, start, None)), "docs");
    assert!(of_subagent.contains(" --agent a1 "), "{of_subagent}");
    run(&of_subagent);
    assert!(is_held(&ledger, "p3"));
}

/// Keeps a call the session of the events made in a prompt, so many hours ago.
fn made(ledger: &Path, call: &str, in_prompt: &str, hours: i64) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let now = i64::try_from(now.as_nanos()).unwrap();
    let mut made = Call::named(CallId::new(call).unwrap());
    made.says(Statement {
        from: Source::Record,
        session: SessionId::new("session-a").unwrap(),
        run: Run::Main,
        prompt: Some(PromptId::new(in_prompt).unwrap()),
        model: None,
        at: Some(Moment::at(now - hours * 60 * 60 * 1_000_000_000)),
        tokens: Tokens {
            input: 1,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            cache_write_split: None,
        },
        client: None,
    });
    let (mut calls, unasked) = (common::store(ledger).calls(), Unasked::default());
    calls
        .take(
            vec![made],
            unasked,
            Vec::new(),
            Vec::new(),
            BTreeSet::new(),
            BTreeSet::new(),
        )
        .unwrap();
}

/// A message that was interrupted before its label comes to no stop: the next one asks for it.
#[test]
fn a_message_before_that_has_no_account_is_asked_for_at_the_next_one() {
    let ledger = ledger("before");
    let at = |prompt: &str| told(hook(&ledger, event("UserPromptSubmit", prompt), None));
    let named = |text: &str| -> Vec<String> {
        let commands = text.split('`').filter(|part| part.ends_with(" ACCOUNT"));
        let prompts = commands.map(|command| {
            let (_, after) = command.split_once(" --prompt ").unwrap();
            after.split(' ').next().unwrap().to_string()
        });
        prompts.collect()
    };
    assert_eq!(named(&at("p9")), ["p9"]);
    for (call, prompt, hours) in [
        ("c0", "yesterday", 25),
        ("c1", "p1", 6),
        ("c2", "p2", 5),
        ("c3", "p3", 4),
        ("c4", "p4", 3),
        ("c5", "p5", 2),
        ("c9", "p9", 0),
    ] {
        made(&ledger, call, prompt, hours);
    }
    let label = labelled("p4", json!({ "account": "fix" }));
    assert_eq!(label_by_tool(&ledger, "toolu_1", label), None);
    // Of the last three before it, those that have no label.
    let text = at("p9");
    assert_eq!(named(&text), ["p9", "p5", "p3"]);
    // Their work is over, so what is said of it now is no record.
    let of_before = text.split('`').find(|part| part.contains("--prompt p5"));
    assert!(!of_before.unwrap().contains("--record"), "{text}");
    assert!(text.contains("Accounts: "), "{text}");

    // One that is labelled so is not asked for again.
    let label = |prompt: &str| {
        let on = ["label", "--by", "agent", "--prompt", prompt];
        let given = [&on[..], &["--account", "docs"]].concat();
        ran(&ledger, &given, b"", None);
    };
    named(&text).iter().for_each(|prompt| label(prompt));
    assert_eq!(named(&at("p9")), ["p9"]);

    // One the agent passed over is asked for at the stop, though the message itself has its label.
    let stop = |person| hook(&ledger, event("Stop", "p9"), person);
    assert_eq!(stop(Some("1")), None);
    made(&ledger, "c6", "p6", 1);
    let held = stop(Some("1")).expect("an answer");
    assert!(holds(&held), "{held}");
    assert_eq!(named(&told(Some(held))), ["p6"]);
    assert_eq!(stop(None), None);
    // Of several, one command is said, and the ids of the others: the user sees all of it.
    made(&ledger, "c7", "p7", 1);
    made(&ledger, "c8", "p8", 1);
    let held = told(stop(Some("1")));
    assert_eq!(named(&held).len(), 1, "{held}");
    for prompt in ["p6", "p7", "p8"] {
        assert_eq!(held.matches(prompt).count(), 1, "{held}");
    }
    // The message itself can lack one too: its label is a record, and that of those before is none.
    let held = told(hook(&ledger, event("Stop", "p10"), Some("1")));
    let commands: Vec<_> = held
        .split('`')
        .filter(|part| part.ends_with(" ACCOUNT"))
        .collect();
    assert_eq!(commands.len(), 2, "{held}");
    assert!(commands[0].contains(" --prompt p10 ") && commands[0].contains(" --record "));
    assert!(!commands[1].contains("--record"), "{held}");
    ["p6", "p7", "p8"].into_iter().for_each(label);
    assert_eq!(stop(Some("1")), None);

    // What is before cannot be told: the message is answered all the same, and one line says why.
    damage(&ledger, "call.db");
    let args = ["hook", "--port", &free_port()];
    let input = event("UserPromptSubmit", "p9").to_string();
    let out = ran(&ledger, &args, input.as_bytes(), None);
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(why.contains("call.db") && why.lines().count() == 1, "{why}");
    let answer = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(named(&told(Some(answer))), ["p9"]);
}

/// A `listen` that is stopped when the test is done with it.
struct Listening(Child, String);

impl Listening {
    fn start(ledger: &Path) -> Listening {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
            .arg("--ledger")
            .arg(ledger)
            .args(["listen", "--port", "0"])
            .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("HOME", env!("CARGO_TARGET_TMPDIR"))
            .env_remove("CLAUDE_CONFIG_DIR")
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

#[test]
fn the_user_is_told_at_a_message_when_no_one_receives_the_events_and_not_otherwise() {
    let (one, other) = (ledger("listened"), ledger("not_listened"));
    let message = event("UserPromptSubmit", "p1");
    let to_user = |ledger: &Path, port: &str| {
        let answer = answered(ledger, port, &message, None).unwrap();
        // The agent is told the same whoever listens.
        assert!(answer["hookSpecificOutput"].is_object(), "{answer}");
        answer["systemMessage"].as_str().map(String::from)
    };
    let port = free_port();
    let said = to_user(&one, &port).expect("a warning");
    assert!(said.contains("do not come again"), "{said}");
    assert!(
        said.contains("ledger.jsonl listen --port") && said.ends_with(&port),
        "{said}"
    );

    let listening = Listening::start(&one);
    assert_eq!(to_user(&one, &listening.1), None);
    // It receives them for another ledger.
    let said = to_user(&other, &listening.1).expect("a warning");
    assert!(said.contains("is not `listen` for this ledger"), "{said}");
}

#[test]
fn the_agent_is_not_held_twice_nor_when_no_person_is_there() {
    let ledger = ledger("unheld");
    let mut again = event("Stop", "p1");
    again["stop_hook_active"] = true.into();
    assert_eq!(hook(&ledger, again, Some("1")), None);
    for attended in [Some("0"), Some("yes"), None] {
        assert_eq!(hook(&ledger, event("Stop", "p1"), attended), None);
    }
}

/// One agent alone says whether a person is there: the stop of another is not held, also where the
/// variable of that one says that someone is.
#[test]
fn a_stop_of_another_agent_is_not_held() {
    let ledger = ledger("unheld_others");
    let of_codex = json!({ "hook_event_name": "Stop", "session_id": "session-a",
        "turn_id": "p1", "cwd": "/srv/work/place" });
    let of_antigravity = json!({ "hookEventName": "Stop", "conversationId": "session-a",
        "rootConversationId": "session-a", "cwd": "/srv/work/place" });
    for (agent, input) in [("codex", of_codex), ("antigravity", of_antigravity)] {
        let args = ["hook", "--for", agent, "--port", &free_port()];
        let out = ran(&ledger, &args, input.to_string().as_bytes(), Some("1"));
        assert!(out.stdout.is_empty(), "{agent}: {out:?}");
    }
}

#[test]
fn the_accounts_are_those_of_the_chart_and_the_rules_in_use() {
    let ledger = ledger("accounts");
    let of_prompt = || told(hook(&ledger, event("UserPromptSubmit", "p1"), None));

    // Without those of the calls around the work, and without the accounts above others.
    let provided = of_prompt();
    assert!(provided.contains("feat ("), "{provided}");
    for around in ["session-title", "agent-summary", "compaction", "overhead ("] {
        assert!(!provided.contains(around), "{provided}");
    }

    std::fs::write(&ledger, "").unwrap();
    ran(&ledger, &["chart", "copy", "mine"], b"", None);
    ran(&ledger, &["chart", "add", "review"], b"", None);
    ran(&ledger, &["chart", "add", "gone"], b"", None);
    assert!(of_prompt().contains("gone"));
    ran(&ledger, &["chart", "retire", "gone"], b"", None);
    let changed = of_prompt();
    assert!(changed.contains("review"), "{changed}");
    assert!(!changed.contains("gone"), "{changed}");

    // The description of the tool names the same.
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} });
    let out = ran(&ledger, &["mcp"], format!("{list}\n").as_bytes(), None);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let described = answer["result"]["tools"][0]["description"]
        .as_str()
        .unwrap();
    let (_, accounts) = changed.split_once("Accounts: ").unwrap();
    for account in accounts.trim_end_matches('.').split("; ") {
        assert!(described.contains(account), "{account}: {described}");
    }
    assert!(!described.contains("session-title"), "{described}");

    let rules = ledger.with_file_name("rules.json");
    let text = r#"[{"name":"t","purpose":"generate_session_title","account":"review"}]"#;
    std::fs::write(&rules, text).unwrap();
    ran(
        &ledger,
        &["rules", "set", rules.to_str().unwrap()],
        b"",
        None,
    );
    let ruled = of_prompt();
    assert!(!ruled.contains("review"), "{ruled}");
}

#[test]
fn accounts_that_are_all_of_the_calls_around_the_work_are_offered() {
    let ledger = ledger("around");
    std::fs::write(&ledger, "").unwrap();
    ran(&ledger, &["chart", "new", "mine"], b"", None);
    ran(&ledger, &["chart", "add", "above"], b"", None);
    let under = ["chart", "add", "titles", "--under", "above"];
    ran(&ledger, &under, b"", None);
    let rules = ledger.with_file_name("rules.json");
    let text = r#"[{"name":"t","purpose":"generate_session_title","account":"titles"}]"#;
    std::fs::write(&rules, text).unwrap();
    let set = ["rules", "set", rules.to_str().unwrap()];
    ran(&ledger, &set, b"", None);
    let told = told(hook(&ledger, event("UserPromptSubmit", "p1"), None));
    let (_, accounts) = told.split_once("Accounts: ").unwrap();
    let mut accounts: Vec<&str> = accounts.trim_end_matches('.').split("; ").collect();
    accounts.sort();
    assert_eq!(accounts, ["above", "titles"]);
}

/// The most characters Claude Code takes from a hook.
const LIMIT: usize = 10_000;

#[test]
fn a_long_chart_is_told_by_its_names_and_a_longer_one_not_at_all() {
    let ledger = ledger("long");
    std::fs::write(&ledger, "").unwrap();
    ran(&ledger, &["chart", "new", "mine"], b"", None);
    let of_prompt = || told(hook(&ledger, event("UserPromptSubmit", "p1"), None));
    let mut added = 0;
    let mut add = |wide: usize| {
        let name = format!("{added:0>wide$}");
        let described = "d".repeat(200);
        let args = ["chart", "add", &name, "--description", &described];
        ran(&ledger, &args, b"", None);
        added += 1;
        name
    };

    let first = add(10);
    assert!(of_prompt().contains(&format!("{first} (ddd")));
    for _ in 0..LIMIT / 200 {
        add(10);
    }
    let named = of_prompt();
    assert!(named.contains(&first) && !named.contains("ddd"), "{named}");
    assert!(named.chars().count() <= LIMIT);

    for _ in 0..LIMIT / 200 {
        add(200);
    }
    let told = of_prompt();
    assert!(!told.contains(&first), "{told}");
    assert!(told.contains("The tool names the accounts."), "{told}");
}

/// The names of what is in a directory.
fn names_in(directory: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(directory).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn no_file_is_made_outside_the_store() {
    let ledger = ledger("outside");
    let beside = || names_in(ledger.parent().unwrap());
    let above = ledger.parent().unwrap().with_file_name("hook_escaped");
    let _ = std::fs::remove_file(&above);
    // What only asks makes nothing.
    hook(&ledger, event("UserPromptSubmit", "p1"), None);
    hook(&ledger, event("Stop", "p1"), Some("1"));
    assert!(beside().is_empty(), "{:?}", beside());

    // An id is never a name of a file, whatever it holds.
    let mut made = Vec::new();
    for id in [
        "session-a",
        "../escaped",
        "../../hook_escaped",
        above.to_str().unwrap(),
    ] {
        let mut label = labelled(id, json!({ "account": "fix" }));
        label["session_id"] = id.into();
        label["tool_use_id"] = id.into();
        hook(&ledger, label, None);
        let mut start = event("SubagentStart", id);
        start["session_id"] = id.into();
        start["agent_id"] = id.into();
        hook(&ledger, start, None);
        assert_eq!(beside(), ["ledger.store"], "{id}");
        made.push(names_in(&store_of(&ledger)));
    }
    assert!(made.windows(2).all(|two| two[0] == two[1]), "{made:?}");
    assert!(!above.exists());
}

/// An earlier version kept beside the ledger which prompt of a session had an account.
#[test]
fn the_marks_of_an_earlier_version_are_neither_read_nor_added_to() {
    let ledger = ledger("cleared");
    let marks = ledger.with_file_name("ledger.jsonl.hook");
    std::fs::create_dir(&marks).unwrap();
    std::fs::write(marks.join("session-a"), "p1").unwrap();
    assert!(is_held(&ledger, "p1"));
    let label = labelled("p2", json!({ "account": "fix" }));
    label_by_tool(&ledger, "toolu_1", label);
    assert!(!is_held(&ledger, "p2"));
    assert_eq!(names_in(&marks), ["session-a"]);
    let mark = std::fs::read_to_string(marks.join("session-a")).unwrap();
    assert_eq!(mark, "p1");
}
