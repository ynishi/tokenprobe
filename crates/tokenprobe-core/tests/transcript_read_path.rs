//! The read path of the transcript adapter on files made by the tests: line
//! endings, values that are not valid, objects that are arrays, where a run
//! comes from, prompt ids that are not valid, what is a repeat, and that every
//! line is accounted for exactly once.

use std::fs;
use std::path::{Path, PathBuf};

use tokenprobe_core::app::ports::{TranscriptBatch, TranscriptSource};
use tokenprobe_core::domain::ids::AgentId;
use tokenprobe_core::domain::measured::Measured;
use tokenprobe_core::domain::observation::{Parent, RunRef};
use tokenprobe_core::infra::claude_code::TranscriptFiles;

const USAGE: &str = r#"{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":4}"#;

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("transcript_read_path")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// Writes `content` as a file, with a line break at its end as the provider ends
/// every line it writes: a last piece with none is a line still being written,
/// which a read skips (ADR-84).
fn write(dir: &Path, relative: &str, content: &str) {
    let path = dir.join(relative);
    fs::create_dir_all(path.parent().expect("a parent")).expect("created");
    let mut text = content.to_owned();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    fs::write(path, text).expect("written");
}

fn read(path: &Path) -> TranscriptBatch {
    TranscriptFiles::new(path).read().expect("read")
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("readable") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The lines of every `.jsonl` file under `dir`.
fn lines_read(dir: &Path) -> usize {
    files_under(dir)
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .map(|path| fs::read_to_string(path).expect("readable").lines().count())
        .sum()
}

/// What the batch accounts for: the lines that began a fact, the repeats, the
/// lines of other kinds, those without a call key, the error responses and the
/// unreadable inputs.
fn accounted(batch: &TranscriptBatch) -> usize {
    let ignored = batch.ignored();
    let counted = |number: u64| usize::try_from(number).expect("a small count");
    batch.facts().len()
        + counted(ignored.repeated())
        + counted(ignored.other_kinds())
        + counted(ignored.without_call_key())
        + counted(ignored.error_responses())
        + batch.unreadable().len()
}

fn reasons(batch: &TranscriptBatch) -> Vec<String> {
    batch
        .unreadable()
        .iter()
        .map(|input| input.reason().to_owned())
        .collect()
}

/// An assistant line, with the parts a test changes.
struct Asst {
    response: u8,
    seq: u8,
    parent: String,
    request: String,
    timestamp: String,
    model: String,
    session: String,
    agent: String,
    usage: String,
}

impl Asst {
    fn new(response: u8, seq: u8) -> Self {
        Self {
            response,
            seq,
            parent: "null".to_owned(),
            request: format!("\"req_gen{response}\""),
            timestamp: format!("2026-12-02T12:00:0{seq}.000Z"),
            model: "model-a".to_owned(),
            session: "gen-session".to_owned(),
            agent: String::new(),
            usage: USAGE.to_owned(),
        }
    }

    fn line(&self) -> String {
        format!(
            r#"{{"type":"assistant","uuid":"gen-{r}-{s}","parentUuid":{parent},"timestamp":"{ts}","sessionId":"{session}","requestId":{request}{agent},"message":{{"id":"msg_gen{r}","model":"{model}","role":"assistant","content":[],"usage":{usage}}}}}"#,
            r = self.response,
            s = self.seq,
            parent = self.parent,
            ts = self.timestamp,
            session = self.session,
            request = self.request,
            agent = self.agent,
            model = self.model,
            usage = self.usage,
        )
    }
}

/// A user line; `parent` and `prompt` are JSON, written as they should appear.
fn user(uuid: &str, parent: &str, prompt: &str) -> String {
    format!(
        r#"{{"type":"user","uuid":"{uuid}","parentUuid":{parent},"promptId":{prompt},"message":{{"role":"user","content":"placeholder"}}}}"#
    )
}

#[test]
fn crlf_endings_a_last_line_without_a_break_and_an_empty_line_are_read_line_by_line() {
    let dir = fresh_dir("line_endings");
    let content = format!(
        "{}\r\n\r\n{}",
        Asst::new(1, 1).line(),
        Asst::new(2, 2).line()
    );
    write(&dir, "s.jsonl", &content);
    let batch = read(&dir);

    // Both lines are facts, the one with CRLF and the last one with no break.
    assert_eq!(batch.facts().len(), 2);
    // The empty line is an input that could not be read, of no bytes.
    assert_eq!(batch.unreadable().len(), 1);
    assert_eq!(batch.unreadable()[0].size(), 0);
    assert!(batch.unreadable()[0].reason().contains("empty"));
    assert_eq!(accounted(&batch), 3);
    assert_eq!(lines_read(&dir), 3);
}

#[test]
fn a_count_that_is_not_a_whole_number_a_count_too_big_and_an_id_of_another_type_are_unreadable() {
    let dir = fresh_dir("bad_values");
    let mut float = Asst::new(1, 1);
    float.usage = USAGE.replace("\"input_tokens\":1", "\"input_tokens\":1.5");
    let mut big = Asst::new(2, 1);
    big.usage = USAGE.replace(
        "\"input_tokens\":1",
        "\"input_tokens\":18446744073709551616",
    );
    let mut id = Asst::new(3, 1);
    id.request = "5".to_owned();
    let valid = Asst::new(4, 1);
    let content = [float.line(), big.line(), id.line(), valid.line()].join("\n");
    write(&dir, "s.jsonl", &content);
    let batch = read(&dir);

    assert_eq!(batch.facts().len(), 1);
    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 3);
    assert!(
        reasons[0].contains("`message.usage.input_tokens`"),
        "{reasons:?}"
    );
    assert!(
        reasons[1].contains("`message.usage.input_tokens`"),
        "{reasons:?}"
    );
    assert!(reasons[2].contains("`requestId`"), "{reasons:?}");
    assert_eq!(accounted(&batch), lines_read(&dir));
}

#[test]
fn a_member_that_is_an_object_is_not_read_from_an_array() {
    let dir = fresh_dir("arrays");
    let mut cache = Asst::new(1, 1);
    cache.usage = USAGE.replace('}', r#","cache_creation":[1,2]}"#);
    let mut usage = Asst::new(2, 1);
    usage.usage = "[1,2,3,4]".to_owned();
    let content = [cache.line(), usage.line()].join("\n");
    write(&dir, "s.jsonl", &content);
    let batch = read(&dir);

    assert!(batch.facts().is_empty());
    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 2);
    assert!(
        reasons[0].contains("`message.usage.cache_creation`"),
        "{reasons:?}"
    );
    assert!(reasons[1].contains("unexpected shape"), "{reasons:?}");
}

#[test]
fn a_subagents_lines_take_their_agent_from_the_file_name_and_the_others_cannot_be_placed() {
    let dir = fresh_dir("placement");

    // A file that is not a subagent's: a line that names an agent cannot be placed.
    let mut named = Asst::new(1, 1);
    named.agent = r#","agentId":"a1""#.to_owned();
    let main = Asst::new(2, 1);
    write(&dir, "main.jsonl", &[named.line(), main.line()].join("\n"));

    // A subagent's file: the line must name the agent the file is named for.
    let mut unnamed = Asst::new(3, 1);
    unnamed.agent = String::new();
    let mut other = Asst::new(4, 1);
    other.agent = r#","agentId":"a9""#.to_owned();
    let mut right = Asst::new(5, 1);
    right.agent = r#","agentId":"a1""#.to_owned();
    write(
        &dir,
        "s/subagents/agent-a1.jsonl",
        &[unnamed.line(), other.line(), right.line()].join("\n"),
    );
    write(&dir, "s/subagents/agent-a1.meta.json", "{}");

    // A subagent's file whose meta names a parent that is not a valid id.
    let mut broken = Asst::new(6, 1);
    broken.agent = r#","agentId":"a3""#.to_owned();
    write(&dir, "s/subagents/agent-a3.jsonl", &broken.line());
    write(
        &dir,
        "s/subagents/agent-a3.meta.json",
        r#"{"parentAgentId":""}"#,
    );

    let batch = read(&dir);
    assert_eq!(batch.facts().len(), 2);
    let main_fact = batch
        .facts()
        .iter()
        .find(|fact| fact.run() == &RunRef::Main)
        .expect("a main fact");
    assert_eq!(main_fact.key().request_id().as_str(), "req_gen2");
    let agent_fact = batch
        .facts()
        .iter()
        .find(|fact| fact.run() != &RunRef::Main)
        .expect("a subagent fact");
    assert_eq!(
        agent_fact.run(),
        &RunRef::Agent {
            id: AgentId::try_from("a1").expect("valid"),
            parent: Parent::Main,
        }
    );
    assert_eq!(agent_fact.key().request_id().as_str(), "req_gen5");

    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 4);
    assert!(
        reasons
            .iter()
            .all(|reason| reason.contains("the run of this line cannot be told")),
        "{reasons:?}"
    );
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("not a subagent's"))
    );
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("names no agent"))
    );
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("not the one the file is named for"))
    );
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("`parentAgentId`"))
    );
    assert_eq!(accounted(&batch), lines_read(&dir));
}

#[test]
fn a_prompt_id_that_is_not_valid_makes_the_lines_of_the_response_unreadable() {
    let dir = fresh_dir("bad_prompt");
    let mut first = Asst::new(1, 1);
    first.parent = "\"gen-u1\"".to_owned();
    let mut repeat = Asst::new(1, 2);
    repeat.parent = "\"gen-u1\"".to_owned();
    let mut second = Asst::new(2, 1);
    second.parent = "\"gen-u2\"".to_owned();
    let mut fine = Asst::new(3, 1);
    fine.parent = "\"gen-u3\"".to_owned();
    let content = [
        user("gen-u1", "null", "5"),
        first.line(),
        repeat.line(),
        user("gen-u2", "null", "\"\""),
        second.line(),
        user("gen-u3", "null", "\"p3\""),
        fine.line(),
    ]
    .join("\n");
    write(&dir, "s.jsonl", &content);
    let batch = read(&dir);

    // The two lines of the first response and the line of the second are
    // inputs that could not be read, and name the member; the third response is
    // a fact with its prompt.
    assert_eq!(batch.facts().len(), 1);
    assert!(matches!(batch.facts()[0].prompt(), Measured::Present(_)));
    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 3);
    assert!(
        reasons.iter().all(|reason| reason.contains("`promptId`")),
        "{reasons:?}"
    );
    assert_eq!(batch.ignored().repeated(), 0);
    assert_eq!(accounted(&batch), lines_read(&dir));
}

#[test]
fn only_a_line_whose_fact_is_one_already_there_but_for_the_time_is_a_repeat() {
    let dir = fresh_dir("repeats");
    let base = Asst::new(1, 1);
    // The same fact, later: a repeat.
    let later = Asst::new(1, 2);
    // Another model, another session, other counts, another run: each is a
    // fact of its own, for the intake to judge.
    let mut model = Asst::new(1, 3);
    model.model = "model-b".to_owned();
    let mut session = Asst::new(1, 4);
    session.session = "other-session".to_owned();
    let mut counts = Asst::new(1, 5);
    counts.usage = USAGE.replace("\"output_tokens\":2", "\"output_tokens\":9");
    let content = [
        base.line(),
        later.line(),
        model.line(),
        session.line(),
        counts.line(),
    ]
    .join("\n");
    write(&dir, "s.jsonl", &content);
    let batch = read(&dir);

    assert_eq!(batch.facts().len(), 4);
    assert_eq!(batch.ignored().repeated(), 1);
    assert!(batch.unreadable().is_empty());
    assert_eq!(accounted(&batch), 5);
}

#[test]
fn a_response_whose_own_parent_is_of_an_unexpected_form_is_unreadable_and_not_without_a_prompt() {
    let dir = fresh_dir("parent_of_a_wrong_form");
    let mut wrong = Asst::new(1, 1);
    wrong.parent = "5".to_owned();
    write(&dir, "s.jsonl", &wrong.line());
    let batch = read(&dir);

    assert!(batch.facts().is_empty());
    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 1);
    assert!(reasons[0].contains("`parentUuid`"), "{reasons:?}");
    assert_eq!(accounted(&batch), lines_read(&dir));
}

#[test]
fn a_chain_through_a_link_of_an_unexpected_form_is_a_refusal_and_not_an_absence() {
    let dir = fresh_dir("chain_through_a_wrong_link");

    // The chain passes through a line of another kind whose parent is not text.
    let mut through = Asst::new(1, 1);
    through.parent = "\"gen-t1\"".to_owned();
    write(
        &dir,
        "parent.jsonl",
        &[
            r#"{"type":"attachment","uuid":"gen-t1","parentUuid":5}"#.to_owned(),
            through.line(),
        ]
        .join("\n"),
    );

    // The chain ends on a parent that is in no line it can read, in a file with
    // a line of another kind whose own id is not text.
    let mut lost = Asst::new(2, 1);
    lost.parent = "\"gen-lost\"".to_owned();
    write(
        &dir,
        "uuid.jsonl",
        &[
            r#"{"type":"attachment","uuid":7,"parentUuid":null}"#.to_owned(),
            lost.line(),
        ]
        .join("\n"),
    );

    // A response line whose own id is not text is unreadable.
    let mut own = Asst::new(3, 1);
    own.parent = "null".to_owned();
    let own_line = own.line().replacen("\"uuid\":\"gen-3-1\"", "\"uuid\":7", 1);
    write(&dir, "own.jsonl", &own_line);

    let batch = read(&dir);
    assert!(batch.facts().is_empty());
    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 3);
    assert!(
        reasons.iter().any(|reason| reason.contains("`parentUuid`")),
        "{reasons:?}"
    );
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("`uuid` or `parentUuid`")),
        "{reasons:?}"
    );
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("`uuid` is not text")),
        "{reasons:?}"
    );
    assert_eq!(accounted(&batch), lines_read(&dir));
}

#[test]
fn a_chain_that_ends_in_a_null_or_an_unknown_parent_in_a_readable_file_is_absent() {
    let dir = fresh_dir("chain_ends");
    let null = Asst::new(1, 1);
    let mut unknown = Asst::new(2, 1);
    unknown.parent = "\"gen-lost\"".to_owned();
    write(&dir, "s.jsonl", &[null.line(), unknown.line()].join("\n"));
    let batch = read(&dir);

    assert_eq!(batch.facts().len(), 2);
    assert!(
        batch
            .facts()
            .iter()
            .all(|fact| matches!(fact.prompt(), Measured::Absent(_)))
    );
    assert!(batch.unreadable().is_empty());
}

#[test]
fn a_subagent_file_named_with_an_id_the_ledger_refuses_has_no_line_placed() {
    let dir = fresh_dir("refused_agent_name");
    let mut named = Asst::new(1, 1);
    named.agent = r#","agentId":"a1""#.to_owned();
    let unnamed = Asst::new(2, 1);
    write(
        &dir,
        "s/subagents/agent-.jsonl",
        &[named.line(), unnamed.line()].join("\n"),
    );
    let batch = read(&dir);

    // Neither line is given the main run.
    assert!(batch.facts().is_empty());
    let reasons = reasons(&batch);
    assert_eq!(reasons.len(), 2);
    assert!(reasons.iter().all(|reason| {
        reason.contains("the run of this line cannot be told") && reason.contains("does not accept")
    }));
    assert_eq!(accounted(&batch), lines_read(&dir));
}

#[test]
fn every_line_of_every_fixture_is_accounted_for_exactly_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("claude_code");
    let mut cases = 0;
    for entry in fs::read_dir(&root).expect("readable") {
        let path = entry.expect("an entry").path();
        if !path.is_dir() {
            continue;
        }
        let batch = read(&path);
        assert_eq!(
            accounted(&batch),
            lines_read(&path),
            "the lines of {} are not each accounted for once",
            path.display()
        );
        cases += 1;
    }
    assert!(cases >= 10, "the fixtures were found");
}

#[test]
fn a_line_marked_as_an_api_error_is_counted_apart_and_every_line_is_accounted_for_once() {
    let dir = fresh_dir("error_response_accounting");
    let zeros = r#"{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}"#;
    let marked = |usage: &str| {
        format!(
            r#"{{"type":"assistant","uuid":"u","parentUuid":null,"isApiErrorMessage":true,"sessionId":"s","requestId":"r","message":{{"id":"m","model":"<synthetic>","usage":{usage}}}}}"#
        )
    };
    let call = Asst::new(1, 0).line();
    let lines = [
        call.clone(),
        call,
        marked(zeros),
        marked(r#"{"input_tokens":1}"#),
        r#"{"type":"user"}"#.to_owned(),
        "not json".to_owned(),
    ];
    write(&dir, "s.jsonl", &lines.join("\n"));
    let batch = read(&dir);

    let ignored = batch.ignored();
    assert_eq!(batch.facts().len(), 1);
    assert_eq!(ignored.repeated(), 1);
    assert_eq!(ignored.error_responses(), 1);
    assert_eq!(ignored.other_kinds(), 1);
    assert_eq!(ignored.without_call_key(), 0);
    assert_eq!(batch.unreadable().len(), 2);
    assert_eq!(accounted(&batch), lines.len());
    assert_eq!(accounted(&batch), lines_read(&dir));
}
