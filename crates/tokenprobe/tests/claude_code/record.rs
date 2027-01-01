//! One file of session records, read as a whole: what it tells of calls and of subagents.

mod follow;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokenprobe::adapters::Recorded;
use tokenprobe::adapters::record_files as list;
use tokenprobe::adapters::shared::read::{Read, SourceError};
use tokenprobe::adapters::shared::repos::Repos;
use tokenprobe::adapters::shared::unread::UnreadBefore;
use tokenprobe::records::read_file;
use tokenprobe_core::domain::call::{Answers, Call, How, Run, Unread};
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::words::{AgentId, Digest, Moment, PromptId, ToolCallId};

/// A value that must be found in nothing that is told.
const SECRET: &str = "secret-text-5d1c";

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/claude_code");

// ---- lines and files ---------------------------------------------------

/// A line of `kind` with its own id, its parent, the session `s`, and the members of `more`.
fn line(kind: &str, uuid: &str, parent: Option<&str>, more: Value) -> String {
    let mut value = json!({ "type": kind, "uuid": uuid, "parentUuid": parent, "sessionId": "s" });
    for (name, held) in more.as_object().expect("members") {
        value[name] = held.clone();
    }
    value.to_string()
}

/// A response `request` of the agent `agent` (none: the session itself), whose `message.content` is
/// `content`.
fn response(
    uuid: &str,
    parent: Option<&str>,
    request: &str,
    agent: Option<&str>,
    content: Value,
) -> String {
    let mut more = json!({
        "timestamp": "2026-12-02T00:00:00Z",
        "requestId": request,
        "message": {
            "id": format!("m-{request}"),
            "model": "x",
            "usage": { "input_tokens": 1, "output_tokens": 1,
                       "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0 },
            "content": content
        }
    });
    if let Some(agent) = agent {
        more["agentId"] = json!(agent);
    }
    line("assistant", uuid, parent, more)
}

/// A response of the agent `a1` with one text block.
fn said(uuid: &str, parent: Option<&str>, request: &str) -> String {
    let content = json!([{ "type": "text", "text": SECRET }]);
    response(uuid, parent, request, Some("a1"), content)
}

/// A user line, an instruction that carries no prompt id.
fn instruction(uuid: &str, parent: Option<&str>) -> String {
    line(
        "user",
        uuid,
        parent,
        json!({ "message": { "content": SECRET } }),
    )
}

/// A meta user line of `origin`, carrying `prompt`.
fn meta_line(uuid: &str, parent: &str, origin: Value, prompt: Value) -> String {
    let more = json!({ "isMeta": true, "origin": origin, "promptId": prompt,
                       "message": { "content": SECRET } });
    line("user", uuid, Some(parent), more)
}

fn attachment(uuid: &str, parent: Option<&str>) -> String {
    line(
        "attachment",
        uuid,
        parent,
        json!({ "attachment": { "content": SECRET } }),
    )
}

/// A line under this prompt: of a person, or with the result of a tool call.
fn under(uuid: &str, parent: Option<&str>, prompt: &str, result_of: Option<&str>) -> String {
    let content = result_of.map_or_else(
        || json!(SECRET),
        |id| json!([{ "type": "tool_result", "tool_use_id": id, "content": SECRET }]),
    );
    line(
        "user",
        uuid,
        parent,
        json!({ "promptId": prompt, "message": { "content": content } }),
    )
}

/// A line that marks a compaction, with no parent, naming what `names` holds.
fn boundary(uuid: &str, names: Value) -> String {
    let mut more = json!({ "subtype": "compact_boundary" });
    for (name, held) in names.as_object().expect("members") {
        more[name] = held.clone();
    }
    line("system", uuid, None, more)
}

/// The names of a compaction whose preserved segment ends at `uuid`.
fn tail(uuid: &str) -> Value {
    json!({ "compactMetadata": { "preservedSegment": { "tailUuid": uuid } } })
}

fn summary(uuid: &str, parent: &str) -> String {
    let more = json!({ "isCompactSummary": true, "message": { "content": SECRET } });
    line("user", uuid, Some(parent), more)
}

/// A fresh directory of the test `name`.
fn fresh(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("record")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn write(file: &Path, lines: &[String]) {
    fs::create_dir_all(file.parent().expect("a directory")).expect("the directory is made");
    fs::write(
        file,
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>(),
    )
    .expect("the file is written");
}

/// All of one file, read at the first moment, with these inputs looked for.
fn read_with(file: &Path, before: &[Unread]) -> Result<Read, SourceError> {
    let (repos, before) = (Repos::default(), UnreadBefore::of(before));
    read_file(file, Moment::at(0), &repos, &before)
}

fn read(file: &Path) -> Read {
    let read = read_with(file, &[]).expect("it is read");
    let told = format!("{read:?}");
    assert!(!told.contains(SECRET), "{told}");
    read
}

/// Reads `lines` as the record of the agent `a1` beside a meta file `meta`, or, with none, as that of a
/// session.
fn read_lines(name: &str, meta: Option<&str>, lines: &[String]) -> Read {
    let dir = fresh(name);
    let file = match meta {
        Some(meta) => {
            let dir = dir.join("subagents");
            fs::create_dir_all(&dir).expect("the directory is made");
            fs::write(dir.join("agent-a1.meta.json"), meta).expect("the meta file is written");
            dir.join("agent-a1.jsonl")
        }
        None => dir.join("s.jsonl"),
    };
    write(&file, lines);
    read(&file)
}

// ---- what is told --------------------------------------------------------

/// So an import of records of Claude Code alone says no count of another agent, not even as none.
#[test]
fn a_record_of_claude_code_counts_nothing_beyond_the_common_counts() {
    let read = read_lines("nothing_beyond", None, &[said("u1", None, "r1")]);
    assert_eq!(read.beside.each().count(), 0);
}

/// The calls a response was read of, by their ids.
fn calls(read: &Read) -> BTreeMap<&str, &Call> {
    let calls = read
        .told
        .calls
        .iter()
        .filter(|call| call.statements().next().is_some());
    calls.map(|call| (call.id().as_str(), call)).collect()
}

/// How many calls were read, how many ways could not be used, and that every line was read.
fn counts(read: &Read) -> (usize, u64) {
    assert!(read.unread_at.is_empty(), "{:?}", read.unread_at);
    (calls(read).len(), read.unused.ways)
}

/// What each call of the subagent `a1` answers.
fn answers(read: &Read) -> Vec<(&str, Answers)> {
    let answer = |call: &Call| {
        let [(key, told)] = call.every_answer().iter().collect::<Vec<_>>()[..] else {
            panic!("one answer: {call:?}")
        };
        assert_eq!((key.session.as_str(), key.agent.as_str()), ("s", "a1"));
        told.agreed().expect("one").clone()
    };
    calls(read)
        .into_iter()
        .map(|(id, call)| (id, answer(call)))
        .collect()
}

fn prompts(read: &Read) -> Vec<(&str, Option<&str>)> {
    let prompt = |call: &'_ Call| {
        call.statements()
            .next()
            .and_then(|one| one.prompt.clone())
            .map(|id| id.to_string())
    };
    let calls = calls(read).into_iter();
    calls
        .map(|(id, call)| {
            (
                id,
                prompt(call).map(|prompt| &*Box::leak(prompt.into_boxed_str())),
            )
        })
        .collect()
}

fn later(prompt: &str) -> Answers {
    Answers::Later(Some(PromptId::new(prompt).expect("an id")))
}

fn tool_call(id: &str) -> ToolCallId {
    ToolCallId::new(id).expect("an id")
}

fn one_subagent(read: &Read) -> &Subagent {
    let [subagent] = read.told.subagents.as_slice() else {
        panic!("one subagent: {:?}", read.told.subagents)
    };
    subagent
}

// ---- files ---------------------------------------------------------------

#[test]
fn a_directory_gives_its_records_and_nothing_else_of_it() {
    let dir = fresh("files");
    for name in [
        "s.jsonl",
        "s/subagents/agent-a1.jsonl",
        "s/subagents/workflows/wf_1/agent-a2.jsonl",
        "s/subagents/workflows/wf_1/journal.jsonl",
        "._s.jsonl",
        "notes.txt",
    ] {
        write(&dir.join(name), &[]);
    }
    let listed = list(&dir).expect("listed");
    let names: Vec<_> = listed
        .files
        .iter()
        .map(|file| file.strip_prefix(&dir).unwrap())
        .collect();
    assert_eq!(
        names,
        [
            Path::new("s/subagents/agent-a1.jsonl"),
            Path::new("s/subagents/workflows/wf_1/agent-a2.jsonl"),
            Path::new("s.jsonl"),
        ]
    );
    assert!(listed.unopened.is_empty());

    let of = |name: &str| list(&dir.join(name));
    assert_eq!(
        of("s.jsonl").expect("one file").files,
        [dir.join("s.jsonl")]
    );
    for name in ["notes.txt", "gone"] {
        assert!(
            matches!(of(name), Err(SourceError::NotATranscript(_))),
            "{name}"
        );
    }
}

#[test]
fn a_file_that_is_gone_when_it_is_read_is_no_error() {
    let gone = fresh("gone").join("s.jsonl");
    let read = read(&gone);
    assert!(read.gone && read.told.calls.is_empty() && read.unread_at.is_empty());
}

#[test]
fn a_line_that_is_still_being_written_is_left_for_the_next_import() {
    let file = fresh("unfinished").join("s.jsonl");
    let whole = response("a1", None, "r1", None, json!([]));
    let half = response("a2", None, "r2", None, json!([]));
    fs::write(&file, format!("{whole}\n{half}")).expect("written");
    let read = read(&file);
    assert_eq!((counts(&read).0, read.unfinished), (1, true));
}

#[test]
fn an_unread_line_says_where_it_is_and_why() {
    let lines = [
        instruction("u1", None),
        "not json".to_owned(),
        "[]".to_owned(),
    ];
    let read = read_lines("unread", None, &lines);
    let at: Vec<u64> = read.unread_at.iter().map(|one| one.line).collect();
    assert_eq!((at, read.told.unread.len()), (vec![2, 3], 2));
}

/// Of what could not be read before, that is told which is read now, by its bytes: not what still
/// cannot be, and not another line of the same size.
#[test]
fn a_line_that_could_not_be_read_before_is_told_when_it_is_read() {
    let dir = fresh("read_since");
    let file = dir.join("session.jsonl");
    write(&file, &["not json".to_owned()]);
    let still = read(&file).told.unread.swap_remove(0);
    let line = instruction("u1", None);
    let digest = |text: &str| -> String {
        let digest = Sha256::digest(text.as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    let named = |digest: &str| Unread {
        digest: Digest::new(digest).expect("a word"),
        size: line.len() as u64,
        ..still.clone()
    };
    let (now, other) = (named(&digest(&line)), named(&digest("another line")));

    write(&file, &[line.clone(), "not json".to_owned()]);
    let before = [still.clone(), now.clone(), other];
    let told = read_with(&file, &before).expect("read").told;
    assert_eq!(told.read_since, [now.digest].into_iter().collect());
    assert_eq!(told.unread, [still]);
    assert!(read(&file).told.read_since.is_empty());
}

// ---- the fixtures ----------------------------------------------------------

/// What every file of a case told.
fn case(name: &str) -> Vec<Read> {
    let listed = list(&Path::new(FIXTURES).join(name)).expect("listed");
    assert!(!listed.files.is_empty(), "{name}");
    listed
        .files
        .iter()
        .map(|file| read_with(file, &[]).expect("read"))
        .collect()
}

#[test]
fn nothing_marked_in_the_fixtures_is_told_but_the_branch() {
    for name in [
        "attributes",
        "dedupe",
        "differing",
        "ignored",
        "nested",
        "nometa",
        "prompts",
        "split",
        "two_prompts",
        "two_sessions",
        "unreadable",
    ] {
        for read in case(name) {
            let told = format!("{:?}", read.told).replace(r#"BranchName("marker-branch")"#, "");
            assert!(!told.contains("marker-"), "{name}: {told}");
        }
    }
}

#[test]
fn a_response_on_several_lines_says_each_thing_once() {
    let statements = |name: &str| {
        let [read] = case(name).try_into().expect("one file");
        let calls = calls(&read);
        assert_eq!(calls.len(), 1, "{name}");
        calls
            .values()
            .map(|call| call.statements().count())
            .sum::<usize>()
    };
    assert_eq!((statements("dedupe"), statements("differing")), (1, 2));
}

#[test]
fn a_subagents_file_tells_what_started_it() {
    let mut started: Vec<(String, bool)> = Vec::new();
    for read in case("nested") {
        for subagent in &read.told.subagents {
            let is_under_main = subagent.parent() == Ok(&Parent::Main);
            started.push((subagent.key().agent.to_string(), is_under_main));
        }
        let agents = calls(&read);
        let agents = agents.values().filter_map(|call| call.statements().next());
        let of_agents = agents
            .filter(|one| matches!(one.run, Run::Agent { .. }))
            .count();
        assert_eq!(of_agents > 0, !read.told.subagents.is_empty());
    }
    started.sort();
    let agents: Vec<&str> = started.iter().map(|(agent, _)| agent.as_str()).collect();
    assert_eq!(agents, ["a0123456789abcdef", "a1111111111111111"]);
}

#[test]
fn a_subagents_file_with_no_meta_file_cannot_be_placed() {
    let reads = case("nometa");
    let why: Vec<&str> = reads
        .iter()
        .flat_map(|read| &read.unread_at)
        .map(|one| one.why.as_str())
        .collect();
    assert!(
        !why.is_empty()
            && why
                .iter()
                .all(|why| why.contains("its meta file is missing"))
    );
}

// ---- the run ---------------------------------------------------------------

#[test]
fn the_type_a_subagent_was_started_as_is_the_name_of_its_calls() {
    let lines = [instruction("l1", None), said("a1", Some("l1"), "r1")];
    for (name, meta, told, unused) in [
        ("type", r#"{"agentType":"Explore"}"#, Some("Explore"), 0),
        ("no-type", "{}", None, 0),
        ("type-wrong", r#"{"agentType":7}"#, None, 1),
        ("type-no-word", r#"{"agentType":" "}"#, None, 1),
    ] {
        let read = read_lines(name, Some(meta), &lines);
        let of_call = calls(&read)["r1"]
            .statements()
            .next()
            .expect("one")
            .run
            .clone();
        let Run::Agent { id, name: held } = of_call else {
            panic!("a subagent's: {name}")
        };
        assert_eq!(id, AgentId::new("a1").expect("an id"));
        assert_eq!(held.as_ref().map(|name| name.as_str()), told, "{name}");
        assert_eq!(read.unused.agent_names, unused, "{name}");
    }
}

#[test]
fn a_line_that_does_not_fit_its_file_cannot_be_placed() {
    let other = said("a1", None, "r1").replace(r#""agentId":"a1""#, r#""agentId":"b1""#);
    for (name, meta, line, why) in [
        (
            "agent-in-session",
            None,
            said("a1", None, "r1"),
            "the file is not a subagent's record",
        ),
        (
            "other-agent",
            Some("{}"),
            other,
            "is not the one the file is named for",
        ),
        (
            "no-agent",
            Some("{}"),
            response("a1", None, "r1", None, json!([])),
            "it names no agent",
        ),
        (
            "meta-tool-use-id",
            Some(r#"{"toolUseId":7}"#),
            said("a1", None, "r1"),
            "`toolUseId`",
        ),
        (
            "meta-no-object",
            Some("[]"),
            said("a1", None, "r1"),
            "is not a JSON object",
        ),
    ] {
        let read = read_lines(name, meta, &[line]);
        let [unread] = read.unread_at.as_slice() else {
            panic!("{name}: {:?}", read.unread_at)
        };
        assert!(unread.why.contains(why), "{name}: {}", unread.why);
        assert!(calls(&read).is_empty(), "{name}");
    }
}

// ---- the instruction a call answers (ADR-149) --------------------------------

/// A subagent's record whose lines reach each kind of line the walk stops at, and what each response
/// answers.
fn every_stop() -> (Vec<String>, Vec<(&'static str, Answers)>) {
    let result =
        json!({ "content": [{ "type": "tool_result", "tool_use_id": "x", "content": SECRET }] });
    let lines = vec![
        // The opening: a user line with no parent, carrying no prompt id.
        instruction("l1", None),
        said("a1", Some("l1"), "r1"),
        // A later instruction, then a tool's result that carries another prompt id: no instruction.
        meta_line("c1", "a1", json!({ "kind": "coordinator" }), json!("p2")),
        line(
            "user",
            "t1",
            Some("c1"),
            json!({ "promptId": "p3", "message": result }),
        ),
        said("a2", Some("t1"), "r2"),
        // A notice is passed over.
        meta_line(
            "n1",
            "a2",
            json!({ "kind": "task-notification" }),
            json!("p4"),
        ),
        line(
            "user",
            "m1",
            Some("n1"),
            json!({ "isMeta": true, "message": { "content": SECRET } }),
        ),
        said("a3", Some("m1"), "r3"),
        meta_line(
            "e1",
            "a3",
            json!({ "kind": "peer", "from": "a2" }),
            json!("p5"),
        ),
        said("a4", Some("e1"), "r4"),
        line("user", "s1", None, json!({ "isCompactSummary": true })),
        said("a5", Some("s1"), "r5"),
        meta_line(
            "u1",
            "a1",
            json!({ "kind": "a-kind-not-known" }),
            json!("p6"),
        ),
        said("a6", Some("u1"), "r6"),
        said("a7", Some("not-in-the-file"), "r7"),
        boundary("x1", json!({})),
        said("a8", Some("x1"), "r8"),
    ];
    let expected = vec![
        ("r1", Answers::Opening),
        ("r2", later("p2")),
        ("r3", later("p2")),
        (
            "r4",
            Answers::OtherAgent(AgentId::new("a2").expect("an id")),
        ),
        ("r5", Answers::Untold),
        ("r6", Answers::Untold),
        ("r7", Answers::Untold),
        ("r8", Answers::Untold),
    ];
    (lines, expected)
}

#[test]
fn a_call_of_a_subagent_answers_the_first_instruction_its_links_reach_in_any_order() {
    let (mut lines, expected) = every_stop();
    for name in ["every-stop", "every-stop-reversed"] {
        let read = read_lines(name, Some(r#"{"toolUseId":"t0"}"#), &lines);
        // A way that ends is not one that cannot be used.
        assert_eq!(counts(&read), (8, 0));
        assert_eq!(answers(&read), expected);
        let subagent = one_subagent(&read);
        assert_eq!(subagent.starter(), Ok((&tool_call("t0"), Strength::Record)));
        assert_eq!(subagent.parent(), Ok(&Parent::Main));
        lines.reverse();
    }
}

#[test]
fn a_meta_file_that_names_no_tool_call_says_that_the_subagent_is_there_alone() {
    let read = read_lines("not-started", Some("{}"), &[said("a1", None, "r1")]);
    let subagent = one_subagent(&read);
    assert!(subagent.starter().is_err() && subagent.parent().is_err());
}

#[test]
fn the_origin_of_an_instruction_on_a_line_not_of_its_shape_stops_the_walk() {
    let lines = [
        instruction("l1", None),
        said("a1", Some("l1"), "r1"),
        // A user line of the coordinator that is not meta.
        line(
            "user",
            "c1",
            Some("a1"),
            json!({ "origin": { "kind": "coordinator" }, "promptId": "p2" }),
        ),
        said("a2", Some("c1"), "r2"),
        // A meta line of a peer that is not a user line.
        line(
            "system",
            "e1",
            Some("a1"),
            json!({ "isMeta": true, "origin": { "kind": "peer", "from": "a2" } }),
        ),
        said("a3", Some("e1"), "r3"),
        // One of a peer that names no sender.
        meta_line("e2", "a1", json!({ "kind": "peer" }), json!("p1")),
        said("a4", Some("e2"), "r4"),
    ];
    let read = read_lines("off-shape", Some("{}"), &lines);
    let untold = Answers::Untold;
    assert_eq!(
        answers(&read),
        [
            ("r1", Answers::Opening),
            ("r2", untold.clone()),
            ("r3", untold.clone()),
            ("r4", untold)
        ]
    );
    assert_eq!(counts(&read), (4, 0));
}

/// An opening and its response `r1`, a compaction naming what `names` holds, and the response `r2`
/// after it.
fn compacted_once(names: Value) -> Vec<String> {
    vec![
        instruction("l1", None),
        said("a1", Some("l1"), "r1"),
        boundary("b1", names),
        attachment("at1", Some("b1")),
        summary("s1", "at1"),
        said("a2", Some("s1"), "r2"),
    ]
}

fn with(mut names: Value, member: &str, value: &str) -> Value {
    names[member] = json!(value);
    names
}

#[test]
fn a_call_after_a_compaction_answers_what_the_line_it_names_leads_to() {
    for (name, names, answer) in [
        ("tail", tail("a1"), Answers::Opening),
        // The logical parent, when the tail is not in the file.
        (
            "logical",
            with(tail("gone"), "logicalParentUuid", "a1"),
            Answers::Opening,
        ),
        ("none", json!({}), Answers::Untold),
        (
            "not-held",
            with(tail("gone"), "logicalParentUuid", "nor-this"),
            Answers::Untold,
        ),
        // One with a parent is followed by it, and not by the line after it that it names.
        (
            "parent",
            with(tail("s1"), "parentUuid", "a1"),
            Answers::Opening,
        ),
        ("loop", tail("s1"), Answers::Untold),
    ] {
        let read = read_lines(
            &format!("compaction-{name}"),
            Some("{}"),
            &compacted_once(names),
        );
        assert_eq!(answers(&read)[1], ("r2", answer), "{name}");
        assert_eq!(counts(&read), (2, 0), "{name}");
    }
}

#[test]
fn the_walk_goes_past_every_compaction_to_the_last_instruction_before_it() {
    let lines = [
        instruction("l1", None),
        said("a1", Some("l1"), "r1"),
        boundary("b1", tail("a1")),
        summary("s1", "b1"),
        said("a2", Some("s1"), "r2"),
        meta_line("c1", "a2", json!({ "kind": "coordinator" }), json!("p2")),
        said("a3", Some("c1"), "r3"),
        boundary("b2", tail("a3")),
        summary("s2", "b2"),
        said("a4", Some("s2"), "r4"),
    ];
    let read = read_lines("compactions", Some("{}"), &lines);
    assert_eq!(
        answers(&read),
        [
            ("r1", Answers::Opening),
            ("r2", Answers::Opening),
            ("r3", later("p2")),
            ("r4", later("p2")),
        ]
    );
}

/// That both calls are read, and the way of `r2` alone cannot be used.
fn only_the_later_call_is_untold(name: &str, lines: &[String]) {
    let read = read_lines(name, Some("{}"), lines);
    assert_eq!(
        answers(&read),
        [("r1", Answers::Opening), ("r2", Answers::Untold)],
        "{name}"
    );
    assert_eq!(counts(&read), (2, 1), "{name}");
}

#[test]
fn a_name_of_a_compaction_that_cannot_be_used_leaves_the_call_after_it_untold() {
    let wrong_tail = json!({ "logicalParentUuid": "a1",
        "compactMetadata": { "preservedSegment": { "tailUuid": 7 } } });
    for (name, names) in [
        ("tail", wrong_tail),
        (
            "segment",
            json!({ "compactMetadata": { "preservedSegment": "a1" } }),
        ),
        ("metadata", json!({ "compactMetadata": ["a1"] })),
        ("logical-parent", json!({ "logicalParentUuid": 7 })),
        ("blank-tail", tail(" ")),
        ("blank-parent", json!({ "logicalParentUuid": "" })),
    ] {
        only_the_later_call_is_untold(&format!("wrong-{name}"), &compacted_once(names));
    }
    // The line it names may be one whose id cannot be read.
    let mut lines = compacted_once(tail("gone"));
    lines.push(json!({ "type": "system", "uuid": 7, "sessionId": "s" }).to_string());
    only_the_later_call_is_untold("wrong-link", &lines);
}

#[test]
fn a_member_of_the_way_to_an_instruction_that_cannot_be_used_keeps_the_call_untold() {
    let coordinator = |prompt| meta_line("x", "a1", json!({ "kind": "coordinator" }), prompt);
    let peer = |from: &str| {
        meta_line(
            "x",
            "a1",
            json!({ "kind": "peer", "from": from }),
            json!("p1"),
        )
    };
    let under = |kind: &str, more: Value| line(kind, "x", Some("a1"), more);
    for (name, between) in [
        ("uuid", under("system", json!({ "uuid": 7 }))),
        ("parent", under("system", json!({ "parentUuid": 7 }))),
        ("blank-uuid", under("system", json!({ "uuid": " " }))),
        ("blank-parent", under("system", json!({ "parentUuid": "" }))),
        ("meta", under("user", json!({ "isMeta": "yes" }))),
        (
            "summary",
            under("user", json!({ "isCompactSummary": "yes" })),
        ),
        ("origin", under("user", json!({ "origin": "coordinator" }))),
        (
            "origin-kind",
            under("user", json!({ "origin": { "kind": 7 } })),
        ),
        ("prompt", coordinator(json!(7))),
        ("prompt-blank", coordinator(json!(" "))),
        ("sender", peer("")),
        ("sender-blank", peer(" ")),
    ] {
        let lines = [
            instruction("l1", None),
            said("a1", Some("l1"), "r1"),
            between,
            said("a2", Some("x"), "r2"),
        ];
        only_the_later_call_is_untold(&format!("way-{name}"), &lines);
    }
}

#[test]
fn an_opening_stands_under_attachments_alone() {
    let gone = attachment("at1", Some("not-in-the-file"));
    for (name, above, parent, answer) in [
        (
            "one",
            vec![attachment("at1", None)],
            "at1",
            Answers::Opening,
        ),
        (
            "two",
            vec![attachment("at1", None), attachment("at2", Some("at1"))],
            "at2",
            Answers::Opening,
        ),
        (
            "loop",
            vec![
                attachment("at1", Some("at2")),
                attachment("at2", Some("at1")),
            ],
            "at2",
            Answers::Untold,
        ),
        (
            "other-kind",
            vec![line(
                "system",
                "x1",
                None,
                json!({ "subtype": "a-subtype" }),
            )],
            "x1",
            Answers::Untold,
        ),
        ("not-held", vec![gone], "at1", Answers::Untold),
    ] {
        let mut lines = above;
        lines.push(instruction("l1", Some(parent)));
        lines.push(said("a1", Some("l1"), "r1"));
        for turned in ["", "-reversed"] {
            let read = read_lines(&format!("opening-{name}{turned}"), Some("{}"), &lines);
            assert_eq!(answers(&read), [("r1", answer.clone())], "{name}{turned}");
            assert_eq!(counts(&read), (1, 0), "{name}");
            lines.reverse();
        }
    }
}

#[test]
fn no_opening_is_chosen_of_two_or_beside_a_line_that_may_be_one() {
    let two = |second: String| {
        vec![
            instruction("l1", None),
            said("a1", Some("l1"), "r1"),
            second,
            said("a2", Some("l1"), "r2"),
        ]
    };
    let unplaced = line("user", "l2", None, json!({ "uuid": 7 }));
    for (name, second, ways) in [
        ("two", instruction("l2", None), 0),
        (
            "may-be-summary",
            line("user", "l2", None, json!({ "isCompactSummary": "yes" })),
            2,
        ),
        ("unplaced", unplaced, 2),
    ] {
        let read = read_lines(&format!("openings-{name}"), Some("{}"), &two(second));
        let untold = |id| (id, Answers::Untold);
        assert_eq!(answers(&read), [untold("r1"), untold("r2")], "{name}");
        assert_eq!(counts(&read), (2, ways), "{name}");
    }
}

/// The record of a subagent started with a copy of what the run that started it had said: `result` is
/// what the line with the result of the starting tool call says besides.
fn fork(result: Value) -> Vec<String> {
    let start = json!([{ "type": "tool_use", "id": "t0", "name": "Agent",
                         "input": { "prompt": SECRET } }]);
    let mut opening = json!({ "message": {
        "content": [{ "type": "tool_result", "tool_use_id": "t0" }] } });
    for (name, held) in result.as_object().expect("members") {
        opening[name] = held.clone();
    }
    vec![
        line("user", "k0", None, json!({ "promptId": "p0" })),
        response("k1", Some("k0"), "r0", Some("a1"), start),
        line("user", "o1", Some("k1"), opening),
        said("b1", Some("o1"), "r1"),
    ]
}

#[test]
fn in_a_file_that_holds_a_copy_the_result_of_the_starting_tool_call_is_the_opening() {
    let meta = r#"{"toolUseId":"t0","parentAgentId":"b0"}"#;
    // Whatever else its line says.
    for (name, more) in [
        ("fork", json!({})),
        ("fork-more", json!({ "isCompactSummary": "yes" })),
    ] {
        let read = read_lines(name, Some(meta), &fork(more));
        assert_eq!(
            answers(&read),
            [("r0", Answers::Copied), ("r1", Answers::Opening)],
            "{name}"
        );
        assert_eq!(counts(&read), (2, 0), "{name}");
        let parent = Parent::Agent(AgentId::new("b0").expect("an id"));
        assert_eq!(one_subagent(&read).parent(), Ok(&parent));
        // The copied tool call is of the response that is copied.
        assert!(
            calls(&read)["r0"]
                .tool_calls()
                .contains_key(&tool_call("t0"))
        );
    }
}

#[test]
fn a_copy_on_a_line_whose_id_cannot_be_used_leaves_every_call_of_the_file_untold() {
    let mut lines = fork(json!({}));
    lines[1] = lines[1].replace(r#""uuid":"k1""#, r#""uuid":7"#);
    // Without the copy, `k0` has the shape of an opening.
    lines[3] = said("b1", Some("k0"), "r1");
    let read = read_lines("fork-unplaced", Some(r#"{"toolUseId":"t0"}"#), &lines);
    assert_eq!(
        answers(&read),
        [("r0", Answers::Untold), ("r1", Answers::Untold)]
    );
    assert_eq!(counts(&read), (2, 2));
}

#[test]
fn a_response_of_several_lines_whose_way_cannot_be_used_is_counted_once() {
    let lines = [
        instruction("l1", None),
        said("a0", Some("l1"), "r0"),
        meta_line("c1", "a0", json!({ "kind": "coordinator" }), json!(7)),
        said("a1", Some("c1"), "r1"),
        said("a2", Some("a0"), "r2"),
        said("a3", Some("a1"), "r1"),
    ];
    let read = read_lines("several-lines", Some(r#"{"toolUseId":"t0"}"#), &lines);
    assert_eq!(counts(&read), (3, 1));
    assert_eq!(calls(&read)["r1"].statements().count(), 1);
}

// ---- the prompt (ADR-44, ADR-161) ----------------------------------------------

#[test]
fn a_member_of_the_way_to_a_prompt_that_cannot_be_used_keeps_the_call_with_none() {
    let under = |more: Value| Some(line("system", "x", Some("a0"), more));
    let later = |parent: &str| response("a1", Some(parent), "r1", None, json!([]));
    let own = |from: &str, to: &str| later("a0").replace(from, to);
    for (name, between, last, prompt, ways) in [
        ("way", under(json!({})), later("x"), Some("p1"), 0),
        (
            "prompt-type",
            under(json!({ "promptId": 7 })),
            later("x"),
            None,
            1,
        ),
        (
            "prompt-id",
            under(json!({ "promptId": "" })),
            later("x"),
            None,
            1,
        ),
        (
            "parent",
            under(json!({ "parentUuid": 7 })),
            later("x"),
            None,
            1,
        ),
        ("uuid", under(json!({ "uuid": 7 })), later("x"), None, 1),
        (
            "blank-parent",
            under(json!({ "parentUuid": " " })),
            later("x"),
            None,
            1,
        ),
        (
            "blank-uuid",
            under(json!({ "uuid": " " })),
            later("x"),
            None,
            1,
        ),
        (
            "own-parent",
            None,
            own(r#""parentUuid":"a0""#, r#""parentUuid":7"#),
            None,
            1,
        ),
        // Its own id is not needed by the way from it.
        (
            "own-uuid",
            None,
            own(r#""uuid":"a1""#, r#""uuid":7"#),
            Some("p1"),
            0,
        ),
        // A chain that ends is not one that cannot be used.
        ("ended", None, later("gone"), None, 0),
    ] {
        let mut lines = vec![
            line("user", "l1", None, json!({ "promptId": "p1" })),
            response("a0", Some("l1"), "r0", None, json!([])),
        ];
        lines.extend(between);
        lines.push(last);
        let read = read_lines(&format!("prompt-{name}"), None, &lines);
        assert_eq!(
            prompts(&read),
            [("r0", Some("p1")), ("r1", prompt)],
            "{name}"
        );
        assert_eq!(counts(&read), (2, ways), "{name}");
    }
}

// ---- tool calls ----------------------------------------------------------------

#[test]
fn a_response_tells_of_its_tool_calls_and_of_the_messages_it_sent() {
    let lines = [
        line("user", "l1", None, json!({ "promptId": "p1" })),
        response(
            "a1",
            Some("l1"),
            "r1",
            None,
            json!([
                { "type": "text", "text": SECRET },
                { "type": "tool_use", "id": "t1", "name": "Bash",
                  "input": { "command": format!("ls /{SECRET}/.worktrees/login") } },
                { "type": 7 }
            ]),
        ),
        // A second line of the same response that says the same, with the next block.
        response(
            "a2",
            Some("a1"),
            "r1",
            None,
            json!([{ "type": "tool_use", "id": "t2", "name": "SendMessage",
                     "input": { "to": "a1", "message": SECRET } }]),
        ),
        response(
            "a3",
            Some("a2"),
            "r2",
            None,
            json!([{ "type": "tool_use", "id": "t3", "name": "SendMessage", "input": { "to": 7 } }]),
        ),
    ];
    let read = read_lines("tool-calls", None, &lines);
    assert_eq!((counts(&read), read.unused.addressees), ((2, 0), 1));
    assert_eq!(read.blocks_passed_over, 1);
    let call = calls(&read)["r1"];
    assert_eq!(call.statements().count(), 1);
    let told = |id: &str| &call.tool_calls()[&tool_call(id)];
    assert_eq!(told("t1").tool().map(|tool| tool.as_str()), Some("Bash"));
    assert_eq!(told("t1").places().len(), 1);
    let to: Vec<&str> = told("t2").messaged().iter().map(|id| id.as_str()).collect();
    assert_eq!(to, ["a1"]);
    assert!(read.told.subagents.is_empty() && call.every_answer().is_empty());
}

#[test]
fn a_tool_that_ties_a_subagent_has_an_id_or_its_line_is_unread() {
    for tool in ["Agent", "Workflow", "SendMessage"] {
        let content = json!([{ "type": "tool_use", "id": 7, "name": tool, "input": {} }]);
        let lines = [response("a1", None, "r1", None, content)];
        let read = read_lines(&format!("no-id-{tool}"), None, &lines);
        let [unread] = read.unread_at.as_slice() else {
            panic!("{tool}: {:?}", read.unread_at)
        };
        assert!(
            unread.why.contains("`message.content.id`"),
            "{}",
            unread.why
        );
        assert!(calls(&read).is_empty(), "{tool}");
    }
}

/// A response of the session that asks for the tool calls `t1` and `t2`, and a line with a result.
fn with_result(answered: &[&str], result: &Value, agent: Option<&str>) -> Vec<String> {
    let asked = json!([{ "type": "tool_use", "id": "t1", "name": "Bash" },
                       { "type": "tool_use", "id": "t2", "name": "Bash" }]);
    let blocks: Vec<Value> = answered
        .iter()
        .map(|id| json!({ "type": "tool_result", "tool_use_id": id, "content": SECRET }))
        .collect();
    let mut more = json!({ "toolUseResult": result, "message": { "content": blocks } });
    if let Some(agent) = agent {
        more["agentId"] = json!(agent);
    }
    vec![
        response("a1", None, "r1", agent, asked),
        line("user", "u1", Some("a1"), more),
    ]
}

/// The commits the tool calls of a file made: the tool call, the hash and how it came about.
fn commits(read: &Read) -> Vec<(String, String, Option<How>)> {
    let tool_calls = read.told.calls.iter().flat_map(|call| call.tool_calls());
    let made = tool_calls.flat_map(|(id, tool)| {
        let commits = tool.commits().into_iter();
        commits.map(|commit| (id.to_string(), commit.hash.to_string(), commit.how))
    });
    made.collect()
}

fn one_commit(how: Option<How>) -> Vec<(String, String, Option<How>)> {
    vec![("t1".to_owned(), "a1b2c3d".to_owned(), how)]
}

/// The result of a tool call that says it made this commit, with what else such a result holds.
fn made(commit: Value) -> Value {
    json!({ "stdout": SECRET, "gitOperation": {
        "commit": commit, "branch": { "action": "merged", "ref": SECRET } } })
}

#[test]
fn the_commit_a_result_names_is_of_the_tool_call_the_line_answers() {
    for (name, kind, how) in [
        ("committed", json!("committed"), Some(How::New)),
        ("amended", json!("amended"), Some(How::Amended)),
        ("picked", json!("cherry-picked"), Some(How::CherryPicked)),
        ("unknown", json!("squashed"), None),
        ("not-text", json!(7), None),
        ("no-kind", Value::Null, None),
    ] {
        let result = made(json!({ "sha": "a1b2c3d", "kind": kind }));
        let mut lines = with_result(&["t1"], &result, None);
        for turned in ["", "-reversed"] {
            let read = read_lines(&format!("made-{name}{turned}"), None, &lines);
            assert_eq!(
                (commits(&read), read.unused.commits),
                (one_commit(how), 0),
                "{name}"
            );
            lines.reverse();
        }
        let of_agent = with_result(&["t1"], &result, Some("a1"));
        let read = read_lines(&format!("made-agent-{name}"), Some("{}"), &of_agent);
        assert_eq!(commits(&read), one_commit(how), "{name}");
    }
}

#[test]
fn a_result_that_names_no_commit_says_nothing_and_one_that_cannot_be_used_is_counted() {
    let commit = || json!({ "sha": "a1b2c3d", "kind": "committed" });
    for (name, answered, result, unusable) in [
        ("a-text", vec!["t1"], json!("the tool failed"), 0),
        ("no-operation", vec!["t1"], json!({ "stdout": SECRET }), 0),
        (
            "branch",
            vec!["t1"],
            json!({ "gitOperation": { "branch": { "ref": SECRET } } }),
            0,
        ),
        (
            "operation-no-object",
            vec!["t1"],
            json!({ "gitOperation": SECRET }),
            1,
        ),
        ("commit-no-object", vec!["t1"], made(json!("a1b2c3d")), 1),
        (
            "no-sha",
            vec!["t1"],
            made(json!({ "kind": "committed" })),
            1,
        ),
        ("sha-no-text", vec!["t1"], made(json!({ "sha": 7 })), 1),
        ("sha-no-word", vec!["t1"], made(json!({ "sha": " " })), 1),
        ("no-block", vec![], made(commit()), 1),
        ("two-blocks", vec!["t1", "t2"], made(commit()), 1),
        ("no-id", vec![""], made(commit()), 1),
    ] {
        let lines = with_result(&answered, &result, None);
        let read = read_lines(&format!("made-none-{name}"), None, &lines);
        assert_eq!(
            (commits(&read), read.unused.commits),
            (vec![], unusable),
            "{name}"
        );
        assert!(read.told.unasked.is_empty(), "{name}");
        assert_eq!(counts(&read), (1, 0), "{name}");
    }
}

/// ADR-162: a commit of a tool call that no response of the file asked for is told all the same.
#[test]
fn a_commit_of_a_tool_call_no_response_asked_for_is_told_without_one() {
    let result = made(json!({ "sha": "a1b2c3d", "kind": "amended" }));
    let lines = with_result(&["t9"], &result, None);
    let read = read_lines("made-not-asked", None, &lines);
    assert_eq!((commits(&read), read.unused.commits), (vec![], 0));
    let told = read.told.unasked.tool_calls().iter();
    let told: Vec<_> = told
        .map(|(id, tool)| (id.as_str(), tool.commits()))
        .collect();
    let [("t9", commits)] = told.as_slice() else {
        panic!("one tool call: {told:?}")
    };
    assert_eq!(commits.len(), 1);
    assert_eq!(
        (commits[0].hash.as_str(), commits[0].how),
        ("a1b2c3d", Some(How::Amended))
    );
}

/// ADR-162: what a tool wrote is not read, so what JSON can write and no value can be made of takes
/// nothing off the fact beside it.
#[test]
fn what_is_not_read_of_a_result_cannot_take_what_is() {
    let commit = json!({ "sha": "a1b2c3d", "kind": "committed", "more": "?" });
    let result = json!({ "stdout": "?", "gitOperation": { "commit": commit, "branch": "?" } });
    for (number, written) in [r#""\ud800""#, "1e999"].into_iter().enumerate() {
        let mut lines = with_result(&["t1"], &result, None);
        let notice = json!({ "promptId": "p1", "toolUseResult": { "stdout": "?" },
            "origin": { "kind": "task-notification" },
            "message": { "content": "<tool-use-id>t1</tool-use-id>" } });
        lines.push(line("user", "n1", None, notice));
        lines.push(response("a2", Some("n1"), "r2", None, json!([])));
        for line in &mut lines {
            *line = line.replace(r#""?""#, written);
        }
        let read = read_lines(&format!("not-read-{number}"), None, &lines);
        assert_eq!(
            (commits(&read), read.unused.commits),
            (one_commit(Some(How::New)), 0)
        );
        assert_eq!(calls(&read)["r2"].notices().len(), 1, "{written}");
    }
}

#[test]
fn a_notice_is_told_of_the_first_response_of_the_prompt_it_began() {
    let notice = |text: &str| {
        json!({ "promptId": "p2", "origin": { "kind": "task-notification" },
                "message": { "content": [{ "type": "text", "text": text }] } })
    };
    let text = format!(
        "{SECRET}<tool-use-id> t1 </tool-use-id>{SECRET}<tool-use-id>t2</tool-use-id><tool-use-id>t3"
    );
    let begun = line("user", "n1", None, notice(&text));
    let lines = [
        begun.clone(),
        response("a1", Some("n1"), "r2", None, json!([])),
        response("a2", Some("a1"), "r1", None, json!([])),
    ];
    let read = read_lines("notice", None, &lines);
    let told = |id: &str| {
        let notices = calls(&read)[id].notices().iter();
        notices
            .map(|one| {
                (
                    one.session.to_string(),
                    one.prompt.to_string(),
                    one.of.to_string(),
                )
            })
            .collect::<Vec<_>>()
    };
    let of = |id: &str| ("s".to_owned(), "p2".to_owned(), id.to_owned());
    assert_eq!(told("r2"), [of("t1"), of("t2")]);
    assert_eq!(told("r1"), []);
    // A prompt with no response has no row to say it on, and a subagent's line begins none.
    let read = read_lines("notice-alone", None, &[begun]);
    assert!(read.told.calls.is_empty() && read.unread_at.is_empty());
}

// ---- workflows -------------------------------------------------------------------

/// The record of a session that ran a workflow, and those of the subagents of this.
fn workflow(dir: &Path, run: &str) -> (PathBuf, PathBuf) {
    let session = dir.join("s.jsonl");
    let asked = json!([{ "type": "tool_use", "id": "t1", "name": "Workflow", "input": {} }]);
    let result = json!({ "runId": run, "stdout": SECRET });
    let more = json!({ "toolUseResult": result, "message": {
        "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": SECRET }] } });
    write(
        &session,
        &[
            line("user", "l1", None, json!({ "promptId": "p1" })),
            response("a1", Some("l1"), "r1", None, asked),
            line("user", "u1", Some("a1"), more),
        ],
    );
    let agent = dir.join("s/subagents/workflows/wf_1/agent-a1.jsonl");
    write(
        &agent,
        &[instruction("l1", None), said("a2", Some("l1"), "r2")],
    );
    fs::write(
        agent.with_file_name("agent-a1.meta.json"),
        r#"{"agentType":"Explore"}"#,
    )
    .expect("the meta file is written");
    write(&agent.with_file_name("journal.jsonl"), &["{}".to_owned()]);
    (session, agent)
}

#[test]
fn the_subagents_of_a_workflow_were_started_by_the_tool_call_that_ran_it() {
    let (session, agent) = workflow(&fresh("workflow"), "wf_1");
    let of_agent = read(&agent);
    assert_eq!(answers(&of_agent), [("r2", Answers::Opening)]);
    // Its own files do not say what started it.
    assert!(one_subagent(&of_agent).starter().is_err());

    let of_session = read(&session);
    let subagent = one_subagent(&of_session);
    assert_eq!(subagent.key(), one_subagent(&of_agent).key());
    assert_eq!(subagent.starter(), Ok((&tool_call("t1"), Strength::Record)));
    assert_eq!(subagent.parent(), Ok(&Parent::Main));
}

/// A record that is named for no id is not of a subagent that can be named, and is not left unsaid.
#[test]
fn a_record_of_a_workflow_that_is_named_for_no_id_is_counted() {
    let (session, agent) = workflow(&fresh("workflow-no-id"), "wf_1");
    assert_eq!(read(&session).unused.agent_ids, 0);
    let mut names = vec![std::ffi::OsString::from("agent-.jsonl")];
    // A name that is no text can be given on some file systems alone.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStringExt;
        names.push(std::ffi::OsString::from_vec(b"agent-\xff.jsonl".to_vec()));
    }
    for name in &names {
        fs::write(agent.with_file_name(name), "").expect("the record is written");
    }
    let of_session = read(&session);
    assert_eq!(of_session.unused.agent_ids, names.len() as u64);
    // The one that can be named is told of all the same.
    assert_eq!(
        one_subagent(&of_session).starter(),
        Ok((&tool_call("t1"), Strength::Record))
    );
}

#[test]
fn a_workflow_whose_records_are_not_found_leaves_the_calls_of_its_subagents() {
    for (name, run) in [
        ("workflow-other", "wf_2"),
        ("workflow-path", "../workflows/wf_1"),
    ] {
        let (session, agent) = workflow(&fresh(name), run);
        let of_session = read(&session);
        assert!(
            of_session.told.subagents.is_empty() && of_session.unopened.is_empty(),
            "{name}"
        );
        assert_eq!(counts(&read(&agent)), (1, 0), "{name}");
    }
}

// ---- skills (ADR-167) --------------------------------------------------------------

/// A response received in this skill, which loads others: the tool call and its skill.
fn in_skill(uuid: &str, parent: &str, skill: &str, loads: &[(&str, &str)]) -> String {
    let loads = loads.iter().map(|(id, skill)| {
        json!({ "type": "tool_use", "id": id, "name": "Skill",
                "input": { "skill": skill, "args": SECRET } })
    });
    let line = response(
        uuid,
        Some(parent),
        &format!("r-{uuid}"),
        None,
        loads.collect(),
    );
    let mut line: Value = serde_json::from_str(&line).expect("JSON");
    line["attributionSkill"] = json!(skill);
    line.to_string()
}

type LoadedBy = Vec<(String, Option<String>)>;

/// The tool call that loaded the skill of each response, in the order of their ids.
fn loaded(name: &str, meta: Option<&str>, lines: &[String]) -> LoadedBy {
    let read = read_lines(name, meta, lines);
    let runs = calls(&read).into_iter().flat_map(|(id, call)| {
        call.runs_of_skills()
            .iter()
            .map(move |ran| (id.to_owned(), ran.by.as_ref().map(|by| by.to_string())))
    });
    runs.collect()
}

fn by(told: &[(&str, Option<&str>)]) -> LoadedBy {
    told.iter()
        .map(|(uuid, by)| (format!("r-{uuid}"), by.map(str::to_owned)))
        .collect()
}

/// The lines as those of the agent `a1`.
fn of_agent(lines: &[String]) -> Vec<String> {
    let session = r#""sessionId":"s""#;
    let agent = r#""sessionId":"s","agentId":"a1""#;
    lines
        .iter()
        .map(|line| line.replace(session, agent))
        .collect()
}

/// Two prompts of a session: in the first a tool call loads `draft`, in which another loads `cargo`;
/// the second is one in which a person begins `draft`.
fn skills_of_a_session() -> Vec<String> {
    let draft = json!([{ "type": "tool_use", "id": "t1", "name": "Skill",
                         "input": { "skill": "draft" } }]);
    vec![
        under("u1", None, "p1", None),
        response("a1", Some("u1"), "r-a1", None, draft),
        under("u2", Some("a1"), "p1", Some("t1")),
        in_skill("a2", "u2", "draft", &[("t2", "cargo")]),
        under("u3", Some("a2"), "p1", Some("t2")),
        in_skill("a3", "u3", "cargo", &[]),
        in_skill("a4", "a3", "draft", &[]),
        under("u4", Some("a4"), "p2", None),
        in_skill("a5", "u4", "draft", &[]),
        in_skill("a6", "a5", "draft", &[("t3", "draft")]),
        under("u5", Some("a6"), "p2", Some("t3")),
        in_skill("a7", "u5", "draft", &[]),
    ]
}

#[test]
fn the_tool_call_that_loaded_a_skill_is_the_nearest_up_the_links_within_the_prompt() {
    let told = by(&[
        ("a2", Some("t1")),
        ("a3", Some("t2")),
        ("a4", Some("t1")),
        ("a5", None),
        ("a6", None),
        ("a7", Some("t3")),
    ]);
    let mut lines = skills_of_a_session();
    assert_eq!(loaded("skills", None, &lines), told);
    lines.reverse();
    assert_eq!(loaded("skills-reversed", None, &lines), told);
}

#[test]
fn of_two_tool_calls_that_load_one_skill_in_a_prompt_the_nearest_counts() {
    let mut lines = vec![
        under("u1", None, "p1", None),
        in_skill("a1", "u1", "review", &[("t1", "draft")]),
        under("u2", Some("a1"), "p1", Some("t1")),
        in_skill("a2", "u2", "draft", &[("t2", "draft")]),
        under("u3", Some("a2"), "p1", Some("t2")),
        in_skill("a3", "u3", "draft", &[("t3", "draft"), ("t4", "draft")]),
        under("u4", Some("a3"), "p1", Some("t4")),
        in_skill("a4", "u4", "draft", &[]),
    ];
    // Of two at once neither is chosen.
    let mut told = [
        ("a1", None),
        ("a2", Some("t1")),
        ("a3", Some("t2")),
        ("a4", None),
    ];
    assert_eq!(loaded("skills-twice", None, &lines), by(&told));
    // Another tool whose input has a member of that name loads nothing.
    lines[3] = lines[3].replace(r#""name":"Skill""#, r#""name":"Other""#);
    told[2].1 = Some("t1");
    assert_eq!(loaded("skills-other-tool", None, &lines), by(&told));
    // One that loads a skill it does not name is taken for no other, nor is the one above.
    lines[3] = lines[3].replace(r#""name":"Other""#, r#""name":"Skill""#);
    lines[3] = lines[3].replace(r#""skill":"draft""#, r#""skill":7"#);
    told[2].1 = None;
    assert_eq!(loaded("skills-unnamed", None, &lines), by(&told));
}

/// Where a member that is needed cannot be used, or the prompt of the tool call is not known, no tool
/// call is told, and never one above.
#[test]
fn what_cannot_be_used_ends_the_way_to_what_loaded_a_skill() {
    let session = skills_of_a_session();
    let of = |name: &str, lines: &[String], call: &str| {
        let told = loaded(name, None, lines);
        told.into_iter()
            .find(|(id, _)| *id == format!("r-{call}"))
            .and_then(|(_, by)| by)
    };
    let changed = |line: usize, from: &str, to: &str| {
        let mut lines = session.clone();
        assert!(lines[line].contains(from), "{}", lines[line]);
        lines[line] = lines[line].replace(from, to);
        lines
    };
    let prompt = changed(7, r#""promptId":"p2""#, r#""promptId":7"#);
    assert_eq!(of("skills-prompt-wrong", &prompt, "a5"), None);
    let mut unknown = session.clone();
    for line in &mut unknown[..7] {
        *line = line.replace(r#""promptId":"p1""#, r#""promptId":null"#);
    }
    assert_eq!(
        of("skills-prompt-unknown", &unknown, "a4"),
        Some("t1".to_owned())
    );
    assert_eq!(of("skills-prompt-unknown", &unknown, "a5"), None);
    let input = changed(9, r#""skill":"draft""#, r#""skill":7"#);
    assert_eq!(of("skills-input-wrong", &input, "a7"), None);
    assert_eq!(
        read_lines("skills-input-wrong", None, &input).unused.skills,
        1
    );
}

/// The record of a subagent that was started with a copy of the session: the copy is read as the
/// session is, and the calls of the subagent do not go up into it.
#[test]
fn a_copy_of_the_session_says_of_a_skill_what_the_session_says() {
    let mut lines = skills_of_a_session();
    lines.truncate(9);
    let session = loaded("skills-original", None, &lines);
    let start = json!([{ "type": "tool_use", "id": "t0", "name": "Agent", "input": {} }]);
    lines.push(response("f1", Some("a5"), "r-f1", None, start));
    lines.push(under("f2", Some("f1"), "p2", Some("t0")));
    lines.push(in_skill("f3", "f2", "draft", &[("t9", "cargo")]));
    lines.push(in_skill("f4", "f3", "cargo", &[]));
    let mut lines = of_agent(&lines);
    let meta = r#"{"agentType":"fork","toolUseId":"t0"}"#;
    let told = loaded("skills-fork", Some(meta), &lines);
    assert_eq!(told[..4], session[..]);
    assert_eq!(told[4..], by(&[("f3", None), ("f4", Some("t9"))]));

    // Started where a tool call had loaded the skill: what started it leads there.
    lines.retain(|line| !line.contains(r#""p2""#) && !line.contains("r-a5"));
    let start = lines
        .iter_mut()
        .find(|line| line.contains("r-f1"))
        .expect("what started it");
    *start = start.replace(r#""parentUuid":"a5""#, r#""parentUuid":"a4""#);
    lines.extend(of_agent(&[under("f2", Some("f1"), "p1", Some("t0"))]));
    let told = loaded("skills-fork-2", Some(meta), &lines);
    let all = [("a2", Some("t1")), ("a3", Some("t2")), ("a4", Some("t1"))];
    assert_eq!(told[..3], by(&all));
    assert_eq!(told[3..], by(&[("f3", None), ("f4", Some("t9"))]));
}

#[test]
fn the_way_to_what_loaded_a_skill_goes_past_a_compaction() {
    let mut lines = skills_of_a_session();
    lines.truncate(7);
    lines.push(boundary("b1", tail("a4")));
    lines.push(in_skill("a8", "b1", "draft", &[]));
    // One whose line names nothing of the file: the way ends.
    lines.push(boundary("b2", tail("gone")));
    lines.push(in_skill("a9", "b2", "draft", &[]));
    let told = loaded("skills-compacted", None, &lines);
    assert_eq!(told[3..], by(&[("a8", Some("t1")), ("a9", None)]));
}

/// The prompts a subagent's record names are those the session was in meanwhile.
#[test]
fn a_prompt_ends_no_way_to_what_loaded_a_skill_in_the_record_of_a_subagent() {
    let mut lines = skills_of_a_session();
    // Received in the skill the subagent was started in, and loaded by no tool call of it.
    lines.push(under("u9", None, "p1", None));
    lines.push(in_skill("a9", "u9", "draft", &[]));
    let meta = r#"{"agentType":"x","toolUseId":"t0"}"#;
    let told = loaded("skills-agent", Some(meta), &of_agent(&lines));
    assert_eq!(told[3], by(&[("a5", Some("t1"))])[0]);
    assert_eq!(told[6], by(&[("a9", None)])[0]);
}

/// Of tool calls asked for together, the links pass one result, and it need not be that of the one that
/// loaded the skill.
#[test]
fn what_loaded_a_skill_is_found_where_the_links_pass_the_result_of_another_tool_call() {
    let lines = [
        under("u1", None, "p1", None),
        in_skill("a1", "u1", "review", &[("t1", "draft")]),
        in_skill("a2", "a1", "review", &[]),
        under("u2", Some("a1"), "p1", Some("t1")),
        under("u3", Some("a2"), "p1", Some("t2")),
        in_skill("a3", "u3", "draft", &[]),
    ];
    let told = by(&[("a1", None), ("a2", None), ("a3", Some("t1"))]);
    assert_eq!(loaded("skills-together", None, &lines), told);
}

/// Which lines are a copy cannot be told when the one that starts the subagent has no id that can be
/// used: then a call could be of either.
#[test]
fn what_loaded_a_skill_is_not_told_where_the_copy_cannot_be_told() {
    let start = json!([{ "type": "tool_use", "id": "t0", "name": "Agent", "input": {} }]);
    let meta = r#"{"agentType":"fork","toolUseId":"t0"}"#;
    for (name, uuid, told) in [
        ("skills-sure", r#""uuid":"f1""#, Some("t1")),
        ("skills-unsure", r#""uuid":7"#, None),
    ] {
        let mut lines = skills_of_a_session();
        lines.truncate(4);
        let started = response("f1", None, "r-f1", None, start.clone());
        lines.push(started.replace(r#""uuid":"f1""#, uuid));
        assert_eq!(
            loaded(name, Some(meta), &of_agent(&lines)),
            by(&[("a2", told)]),
            "{name}"
        );
    }
}

#[test]
fn a_loop_ends_the_way_to_what_loaded_a_skill() {
    let lines = [
        in_skill("a1", "a2", "draft", &[]),
        in_skill("a2", "a1", "draft", &[]),
    ];
    assert_eq!(
        loaded("skills-loop", None, &lines),
        by(&[("a1", None), ("a2", None)])
    );
}

#[test]
fn a_skill_that_cannot_be_used_is_counted_and_the_call_is_kept() {
    for (name, written) in [("wrong", "1"), ("no-word", r#""a\nb""#)] {
        let line = in_skill("a1", "u1", "draft", &[]);
        let line = line.replace(
            r#""attributionSkill":"draft""#,
            &format!(r#""attributionSkill":{written}"#),
        );
        let read = read_lines(&format!("skill-{name}"), None, &[line]);
        assert_eq!((counts(&read), read.unused.skills), ((1, 0), 1), "{name}");
        assert!(calls(&read)["r-a1"].runs_of_skills().is_empty(), "{name}");
    }
}
