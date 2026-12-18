//! Importing session records into a ledger over a real directory: what is
//! counted once, what is placed in which run, what a call's prompt is, what is
//! set apart, what is recorded as unreadable, and what is never kept.
//!
//! The records are the synthetic ones under `tests/fixtures/claude_code/`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use tokenprobe_core::app::import::{ImportError, ImportReport};
use tokenprobe_core::app::ports::tie::InstructionStore;
use tokenprobe_core::app::ports::{Scope, SourceError};
use tokenprobe_core::domain::call::{Call, Calls, FindingKind};
use tokenprobe_core::domain::ids::{AgentId, PromptId, RequestId, SessionId};
use tokenprobe_core::domain::instruction::Answers;
use tokenprobe_core::domain::measured::{AbsentReason, Measured};
use tokenprobe_core::domain::observation::{Parent, Run, RunRef};
use tokenprobe_core::domain::place::{InstructionStopWord, RunStop};
use tokenprobe_core::domain::price::Pricing;
use tokenprobe_core::domain::tie::Read;
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::domain::tokens::{CacheWriteSplit, TokenCounts};
use tokenprobe_core::domain::totals::Totals;
use tokenprobe_core::domain::work::CallWork;
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::{Ledger, open};

/// The directory of the case `name` among the fixtures.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("claude_code")
        .join(name)
}

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("transcript_import")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// Every file under `dir`, at any depth, in path order.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("the directory is readable") {
            let path = entry.expect("the entry is readable").path();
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

fn json_of(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("the file is readable"))
        .expect("the file is JSON")
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A ledger in a fresh directory of its own, with the case `case` imported.
fn imported(test: &str, case: &str) -> (Ledger, PathBuf, ImportReport) {
    let dir = fresh_dir(test);
    let ledger = open(&dir).expect("opened");
    let report = ledger.import_transcripts(&fixture(case)).expect("imported");
    (ledger, dir, report)
}

/// The request id the fixtures give call `number` of the group `prefix`.
fn request(prefix: &str, number: u8) -> String {
    format!("req_{prefix}{}{number}", "0".repeat(19))
}

fn calls_of(ledger: &Ledger) -> Calls {
    ledger.calls(&Scope::All).expect("calls")
}

fn call_of<'a>(calls: &'a Calls, request: &str) -> &'a Call {
    calls
        .iter()
        .find(|call| call.request_id().as_str() == request)
        .unwrap_or_else(|| panic!("a call {request}"))
}

fn agent(id: &str) -> AgentId {
    AgentId::try_from(id).expect("valid agent id")
}

fn prompt(id: &str) -> Measured<PromptId> {
    Measured::Present(PromptId::try_from(id).expect("valid prompt id"))
}

fn tokens_of(call: &Call) -> TokenCounts {
    match call.tokens() {
        Measured::Present(tokens) => *tokens,
        Measured::Absent(reason) => panic!("tokens absent: {reason:?}"),
    }
}

fn session(id: &str) -> SessionId {
    SessionId::try_from(id).expect("valid session id")
}

/// The run at `place` in the session `id`.
fn run_in(id: &str, place: RunRef) -> Run {
    Run::new(session(id), place)
}

/// The sum of the counts of the calls of `run`.
fn total_of(calls: &Calls, run: &Run) -> TokenCounts {
    calls
        .of_run(run)
        .fold(TokenCounts::new(0, 0, 0, 0), |sum, call| {
            sum.checked_add(&tokens_of(call)).expect("no overflow")
        })
}

/// The stored fact files of the ledger in `dir`, as JSON.
fn stored_facts(dir: &Path) -> Vec<Value> {
    files_under(&dir.join("facts"))
        .iter()
        .map(|path| json_of(path))
        .collect()
}

fn stored_fact_of(dir: &Path, request: &str) -> Value {
    stored_facts(dir)
        .into_iter()
        .find(|stored| stored["fact"]["key"]["request_id"] == request)
        .unwrap_or_else(|| panic!("a stored fact {request}"))
}

#[test]
fn a_response_of_three_lines_with_one_usage_is_one_fact_and_importing_again_adds_nothing() {
    let dir = fresh_dir("three_lines");
    let ledger = open(&dir).expect("opened");

    let first = ledger
        .import_transcripts(&fixture("dedupe"))
        .expect("first import");
    let created = first.ingest();
    assert_eq!(
        (created.created(), created.same(), created.differing()),
        (1, 0, 0)
    );
    assert_eq!(first.unreadable(), 0);
    // The one line of another kind is the user's.
    assert_eq!(first.ignored().other_kinds(), 1);
    assert_eq!(first.ignored().without_call_key(), 0);
    // Two of the three lines only repeat the first.
    assert_eq!(first.ignored().repeated(), 2);
    assert_eq!(first.without_prompt(), 0);

    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 1);
    let call = call_of(&calls, &request("dd02", 1));
    // Counted once: the three lines repeat one response's counts.
    assert_eq!(tokens_of(call), TokenCounts::new(10, 20, 30, 40));
    // The time of the first line of the response.
    assert_eq!(
        call.occurred_at(),
        &Measured::Present(Timestamp::from_unix_nanos(1_796_180_401_000_000_000))
    );
    assert_eq!(
        call.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(15, 25))
    );
    assert_eq!(
        call.reported_cost(),
        &Measured::Absent(AbsentReason::NotCarried)
    );
    assert_eq!(files_under(&dir.join("facts")).len(), 1);

    let second = ledger
        .import_transcripts(&fixture("dedupe"))
        .expect("second import");
    let again = second.ingest();
    assert_eq!(
        (again.created(), again.same(), again.differing()),
        (0, 1, 0)
    );
    assert_eq!(second.unreadable(), 0);
    assert_eq!(ledger.unreadable_count().expect("count"), 0);
    assert_eq!(files_under(&dir.join("facts")).len(), 1);
    assert!(files_under(&dir.join("differing")).is_empty());
}

#[test]
fn a_main_session_with_a_subagent_and_a_nested_one_has_three_runs_in_one_session() {
    let (ledger, dir, report) = imported("nested", "nested");
    assert_eq!(report.ingest().created(), 4);
    assert_eq!(report.unreadable(), 0);
    assert_eq!(ledger.unreadable_count().expect("count"), 0);

    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 4);
    let main = RunRef::Main;
    let child = RunRef::from_ids(Some(agent("a0123456789abcdef")), None).expect("a run");
    let grandchild = RunRef::from_ids(
        Some(agent("a1111111111111111")),
        Some(agent("a0123456789abcdef")),
    )
    .expect("a run");
    // The nested one's parent is the subagent, and the subagent's is the main run.
    assert_eq!(
        grandchild,
        RunRef::Agent {
            id: agent("a1111111111111111"),
            parent: Parent::Agent(agent("a0123456789abcdef")),
        }
    );

    assert_eq!(call_of(&calls, &request("ee02", 1)).run(), &main);
    assert_eq!(call_of(&calls, &request("ee02", 2)).run(), &child);
    assert_eq!(call_of(&calls, &request("ee02", 3)).run(), &child);
    assert_eq!(call_of(&calls, &request("ee02", 4)).run(), &grandchild);

    // The totals of each run are the sums of its own calls.
    let id = "e1000000-0000-4000-8000-000000000000";
    assert_eq!(
        total_of(&calls, &run_in(id, main)),
        TokenCounts::new(1, 2, 3, 4)
    );
    assert_eq!(
        total_of(&calls, &run_in(id, child)),
        TokenCounts::new(110, 220, 330, 440)
    );
    assert_eq!(
        total_of(&calls, &run_in(id, grandchild)),
        TokenCounts::new(1000, 2000, 3000, 4000)
    );

    // One session across the three files.
    assert!(calls.iter().all(|call| call.session() == &session(id)));

    // Their prompt is the one the main session's user line carries, in each file.
    let expected = prompt("e1000000-0000-4000-8000-0000000000b1");
    assert!(calls.iter().all(|call| call.prompt() == &expected));
    assert_eq!(files_under(&dir.join("facts")).len(), 4);
}

const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";

#[test]
fn the_main_runs_of_two_sessions_are_two_runs_in_the_totals_of_the_whole_ledger() {
    let (ledger, _, report) = imported("two_sessions", "two_sessions");
    assert_eq!(report.ingest().created(), 5);
    assert_eq!(report.unreadable(), 0);
    assert_eq!(report.without_prompt(), 0);
    // The four user lines, one for each file.
    assert_eq!(report.ignored().other_kinds(), 4);

    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 5);
    let totals = Totals::of(&calls, &Pricing::NoTable).expect("totals");

    let main_a = run_in(SESSION_A, RunRef::Main);
    let agent_a = run_in(
        SESSION_A,
        RunRef::from_ids(Some(agent("a5555555555555555")), None).expect("a run"),
    );
    let main_b = run_in(SESSION_B, RunRef::Main);
    let agent_b = run_in(
        SESSION_B,
        RunRef::from_ids(Some(agent("a6666666666666666")), None).expect("a run"),
    );
    // By session, and within a session the main run first.
    let runs: Vec<&Run> = totals.runs().map(|(run, _)| run).collect();
    assert_eq!(runs, [&main_a, &agent_a, &main_b, &agent_b]);

    let figures = |wanted: &Run| {
        let (_, view) = totals
            .runs()
            .find(|(run, _)| *run == wanted)
            .expect("the run is there");
        (view.totals().calls(), *view.totals().tokens().value())
    };
    assert_eq!(figures(&main_a), (2, TokenCounts::new(11, 22, 33, 44)));
    assert_eq!(figures(&agent_a), (1, TokenCounts::new(100, 200, 300, 400)));
    assert_eq!(
        figures(&main_b),
        (1, TokenCounts::new(1000, 2000, 3000, 4000))
    );
    assert_eq!(
        figures(&agent_b),
        (1, TokenCounts::new(10000, 20000, 30000, 40000))
    );
    // `of_run` keeps the two main runs apart as well.
    assert_eq!(total_of(&calls, &main_a), TokenCounts::new(11, 22, 33, 44));
    assert_eq!(
        total_of(&calls, &main_b),
        TokenCounts::new(1000, 2000, 3000, 4000)
    );

    // The runs add up to the whole.
    let all = totals.all().totals();
    assert_eq!(all.calls(), 5);
    assert_eq!(all.without_prompt(), 0);
    assert_eq!(
        all.tokens().value(),
        &TokenCounts::new(11111, 22222, 33333, 44444)
    );
    assert_eq!(all.tokens().counted(), 5);
    let summed = totals
        .runs()
        .map(|(_, view)| view.totals())
        .fold(TokenCounts::new(0, 0, 0, 0), |sum, run_totals| {
            sum.checked_add(run_totals.tokens().value()).expect("fits")
        });
    assert_eq!(&summed, all.tokens().value());

    // One session is two runs.
    let only_a = ledger
        .calls(&Scope::Session(session(SESSION_A)))
        .expect("calls");
    let totals_a = Totals::of(&only_a, &Pricing::NoTable).expect("totals");
    let runs_a: Vec<&Run> = totals_a.runs().map(|(run, _)| run).collect();
    assert_eq!(runs_a, [&main_a, &agent_a]);
    assert_eq!(totals_a.all().totals().calls(), 3);
    assert_eq!(
        totals_a.all().totals().tokens().value(),
        &TokenCounts::new(111, 222, 333, 444)
    );
}

#[test]
fn a_call_gets_the_prompt_id_its_chain_of_parents_reaches() {
    let (ledger, _, report) = imported("prompts", "prompts");
    assert_eq!(report.ingest().created(), 6);
    assert_eq!(report.unreadable(), 0);
    // The unknown parent and the loop: two calls are read without a prompt id.
    assert_eq!(report.without_prompt(), 2);
    let calls = calls_of(&ledger);
    let absent = Measured::Absent(AbsentReason::NotCarried);

    // Through an attachment line and a user line that holds a tool's result, to
    // the user line of the turn.
    let turn_one = prompt("f1000000-0000-4000-8000-0000000000b1");
    assert_eq!(call_of(&calls, &request("ff02", 1)).prompt(), &turn_one);
    assert_eq!(call_of(&calls, &request("ff02", 2)).prompt(), &turn_one);
    // The second turn's own.
    assert_eq!(
        call_of(&calls, &request("ff02", 3)).prompt(),
        &prompt("f1000000-0000-4000-8000-0000000000b2")
    );
    // A parent the file does not hold.
    assert_eq!(call_of(&calls, &request("ff02", 4)).prompt(), &absent);
    // A chain that comes back to where it started.
    assert_eq!(call_of(&calls, &request("ff02", 5)).prompt(), &absent);
    // A subagent's call, through the root user line of its own file.
    let subagent = call_of(&calls, &request("ff02", 6));
    assert_eq!(
        subagent.prompt(),
        &prompt("f1000000-0000-4000-8000-0000000000b9")
    );
    assert_eq!(
        subagent.run(),
        &RunRef::from_ids(Some(agent("a2222222222222222")), None).expect("a run")
    );
}

#[test]
fn a_response_with_two_different_usages_keeps_the_first_and_sets_the_second_apart() {
    let (ledger, dir, report) = imported("differing", "differing");
    let ingested = report.ingest();
    // Two distinct usages are two facts; the third line repeats the first.
    assert_eq!(
        (ingested.created(), ingested.same(), ingested.differing()),
        (1, 0, 1)
    );

    assert_eq!(files_under(&dir.join("facts")).len(), 1);
    let kept = stored_fact_of(&dir, &request("dd02", 2));
    assert_eq!(kept["fact"]["tokens"]["output"], 20);

    // One key has a differing observation, and it is recorded whole.
    let records = files_under(&dir.join("differing"));
    assert_eq!(records.len(), 1);
    let record = json_of(&records[0]);
    assert_eq!(record["fact"]["tokens"]["output"], 21);
    // It differs in the counts, and in the time of the line that carried them.
    assert_eq!(record["differing_fields"], json!(["occurred_at", "tokens"]));
    assert_eq!(record["stored_id"], kept["id"]);
    let key_dirs: Vec<_> = fs::read_dir(dir.join("differing").join("v1").join("transcript"))
        .expect("listed")
        .collect();
    assert_eq!(key_dirs.len(), 1);

    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 1);
    let call = call_of(&calls, &request("dd02", 2));
    assert!(call.findings().has(FindingKind::DifferingReceived));
    assert_eq!(tokens_of(call), TokenCounts::new(10, 20, 30, 40));
}

#[test]
fn lines_that_cannot_be_read_are_recorded_without_their_bytes_and_the_rest_is_imported() {
    let dir = fresh_dir("unreadable");
    let ledger = open(&dir).expect("opened");
    let report = ledger
        .import_transcripts(&fixture("unreadable"))
        .expect("imported");

    // The two valid response lines are facts.
    assert_eq!(report.ingest().created(), 2);
    assert_eq!(report.unreadable(), 3);
    assert_eq!(ledger.unreadable_count().expect("count"), 3);
    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 2);
    call_of(&calls, &request("cc02", 1));
    call_of(&calls, &request("cc02", 4));

    // Each record is named by the digest of its line's bytes, and has the size.
    let text = fs::read_to_string(
        fixture("unreadable").join("c1000000-0000-4000-8000-000000000000.jsonl"),
    )
    .expect("readable");
    let lines: Vec<&str> = text.lines().collect();
    let refused = [lines[2], lines[3], lines[4]];
    let mut expected: Vec<PathBuf> = refused
        .iter()
        .map(|line| {
            dir.join("unreadable")
                .join("v1")
                .join(format!("{}.json", hex_sha256(line.as_bytes())))
        })
        .collect();
    expected.sort();
    assert_eq!(files_under(&dir.join("unreadable")), expected);
    for line in refused {
        let record = json_of(
            &dir.join("unreadable")
                .join("v1")
                .join(format!("{}.json", hex_sha256(line.as_bytes()))),
        );
        assert_eq!(record["v"], 1);
        assert_eq!(record["size"], line.len());
        assert_eq!(record["digest"], hex_sha256(line.as_bytes()));
        assert_eq!(record["adapter"]["name"], "claude-code-transcript");
        assert!(record["received_at"].as_i64().expect("a time") > 0);
        assert!(!record["reason"].as_str().expect("text").is_empty());
    }

    // No byte of a refused line is in the ledger.
    for path in files_under(&dir) {
        let held = String::from_utf8_lossy(&fs::read(&path).expect("readable")).into_owned();
        for marker in ["marker-broken", "marker-negative", "marker-timestamp"] {
            assert!(!held.contains(marker), "{marker} is in {}", path.display());
        }
    }

    // The same lines again are the same records, not new ones.
    let again = ledger
        .import_transcripts(&fixture("unreadable"))
        .expect("imported again");
    assert_eq!(again.unreadable(), 3);
    assert_eq!(ledger.unreadable_count().expect("count"), 3);
    assert_eq!(again.ingest().created(), 0);
    assert_eq!(again.ingest().same(), 2);
}

#[test]
fn lines_about_no_call_are_counted_by_why() {
    let (ledger, _, report) = imported("ignored", "ignored");
    // The user, attachment and system lines.
    assert_eq!(report.ignored().other_kinds(), 3);
    // One without a request id, one without a usage.
    assert_eq!(report.ignored().without_call_key(), 2);
    assert_eq!(report.ignored().repeated(), 0);
    assert_eq!(report.unreadable(), 0);
    assert_eq!(report.ingest().created(), 1);
    assert_eq!(calls_of(&ledger).len(), 1);
    assert_eq!(ledger.unreadable_count().expect("count"), 0);
}

#[test]
fn a_subagent_record_without_its_meta_file_is_unreadable_and_imports_nothing() {
    let (ledger, dir, report) = imported("nometa", "nometa");
    // The main session's call is imported; the subagent's two lines are not.
    assert_eq!(report.ingest().created(), 1);
    assert_eq!(report.unreadable(), 2);
    assert_eq!(ledger.unreadable_count().expect("count"), 2);
    let calls = calls_of(&ledger);
    assert_eq!(calls.len(), 1);
    assert!(calls.iter().all(|call| call.run() == &RunRef::Main));
    for path in files_under(&dir.join("unreadable")) {
        let record = json_of(&path);
        assert!(
            record["reason"]
                .as_str()
                .expect("text")
                .contains("cannot be told")
        );
    }
}

#[test]
fn the_cache_write_split_is_present_when_the_line_carries_it_and_absent_when_it_does_not() {
    let (ledger, _, report) = imported("split", "split");
    assert_eq!(report.ingest().created(), 3);
    let calls = calls_of(&ledger);

    let with = call_of(&calls, &request("8802", 1));
    assert_eq!(
        with.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(15, 25))
    );
    assert!(matches!(with.occurred_at(), Measured::Present(_)));

    let without = call_of(&calls, &request("8802", 2));
    assert_eq!(
        without.cache_write_split(),
        &Measured::Absent(AbsentReason::NotCarried)
    );
    assert_eq!(tokens_of(without).cache_write(), 40);

    // A split of zeros is a split, and a line with no time has none.
    let zeros = call_of(&calls, &request("8802", 3));
    assert_eq!(
        zeros.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(0, 0))
    );
    assert_eq!(
        zeros.occurred_at(),
        &Measured::Absent(AbsentReason::NotCarried)
    );
}

#[test]
fn only_the_listed_attributes_are_kept_and_nothing_about_content() {
    let (_, dir, report) = imported("attributes", "attributes");
    // The line with every attribute and the line with one; the line with
    // members of the wrong type is an unreadable input.
    assert_eq!(report.ingest().created(), 2);
    assert_eq!(report.unreadable(), 1);
    // The session-owner, last-prompt and user lines.
    assert_eq!(report.ignored().other_kinds(), 3);

    let all = stored_fact_of(&dir, &request("7702", 1));
    assert_eq!(
        all["fact"]["attributes"],
        json!({
            "claude_code.version": {"text": "0.0.0-fixture"},
            "claude_code.requested_model": {"text": "model-a"},
            "claude_code.effort": {"text": "high"},
            "claude_code.stop_reason": {"text": "end_turn"},
            "claude_code.service_tier": {"text": "standard"},
            "claude_code.speed": {"text": "standard"},
            "claude_code.inference_geo": {"text": "not_available"},
            "claude_code.thinking_tokens": {"integer": 5},
            "claude_code.web_search_requests": {"integer": 2},
            "claude_code.web_fetch_requests": {"integer": 3},
            "claude_code.sidechain": {"boolean": false},
        })
    );
    assert_eq!(
        all["fact"]["prompt_id"],
        json!({"present": "71000000-0000-4000-8000-0000000000b1"})
    );

    // A member that is not there is not kept.
    let one = stored_fact_of(&dir, &request("7702", 3));
    assert_eq!(
        one["fact"]["attributes"],
        json!({"claude_code.speed": {"text": "standard"}})
    );

    // A member of another JSON type is not dropped quietly and not turned into a
    // text: the line is an unreadable input that names the member.
    let records = files_under(&dir.join("unreadable"));
    assert_eq!(records.len(), 1);
    let reason = json_of(&records[0])["reason"]
        .as_str()
        .expect("text")
        .to_owned();
    assert!(reason.contains("`requestedModel`"), "{reason}");
    assert!(
        stored_facts(&dir)
            .iter()
            .all(|stored| stored["fact"]["key"]["request_id"] != request("7702", 2))
    );

    // Nothing that holds content, a path, a branch or an account is in any file.
    for path in files_under(&dir) {
        let held = String::from_utf8_lossy(&fs::read(&path).expect("readable")).into_owned();
        for marker in [
            "marker-cwd",
            "marker-branch",
            "marker-content",
            "marker-user-content",
            "marker-account",
            "marker-organisation",
            "marker-last-prompt",
        ] {
            assert!(!held.contains(marker), "{marker} is in {}", path.display());
        }
    }
}

#[test]
fn a_single_jsonl_file_is_a_source_and_a_path_that_is_neither_it_nor_a_directory_is_not() {
    let dir = fresh_dir("paths");
    let ledger = open(&dir).expect("opened");
    let file = fixture("dedupe").join("d1000000-0000-4000-8000-000000000000.jsonl");
    let report = ledger.import_transcripts(&file).expect("imported");
    assert_eq!(report.ingest().created(), 1);

    for path in [
        fixture("README.md"),
        fixture("no-such-case"),
        file.with_extension("txt"),
    ] {
        let result = ledger.import_transcripts(&path);
        assert!(
            matches!(
                result,
                Err(ImportError::Source(SourceError::NotATranscript { .. }))
            ),
            "{} is not a transcript",
            path.display()
        );
    }

    // A directory with no record in it is a source of nothing.
    let empty = fresh_dir("paths_empty");
    let none = ledger.import_transcripts(&empty).expect("imported");
    assert_eq!(none.ingest().created(), 0);
    assert_eq!(none.unreadable(), 0);
}

#[test]
fn a_directory_is_searched_below_for_records_and_other_files_and_links_are_left_alone() {
    let source = fresh_dir("tree_source");
    fs::create_dir_all(source.join("one").join("two")).expect("created");
    let record = fixture("dedupe").join("d1000000-0000-4000-8000-000000000000.jsonl");
    fs::copy(&record, source.join("one").join("two").join("deep.jsonl")).expect("copied");
    fs::write(source.join("one").join("notes.txt"), "not a record").expect("written");
    fs::write(source.join("one").join("agent-a1.meta.json"), "{}").expect("written");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&record, source.join("link.jsonl")).expect("linked");

    let dir = fresh_dir("tree_ledger");
    let ledger = open(&dir).expect("opened");
    let report = ledger.import_transcripts(&source).expect("imported");
    // The record below is read; the link is not followed, so it is not read twice,
    // and the other files are not counted as anything.
    assert_eq!(report.ingest().created(), 1);
    assert_eq!(report.ingest().same(), 0);
    assert_eq!(report.unreadable(), 0);
    assert_eq!(report.ignored().other_kinds(), 1);
}

const HALF_SESSION: &str = "f7000000-0000-4000-8000-000000000000";

/// The line of the response `n` of `HALF_SESSION`, without its line break.
fn response_line(n: u32) -> String {
    json!({
        "type": "assistant",
        "uuid": format!("{HALF_SESSION}-a{n}"),
        "parentUuid": null,
        "timestamp": "2026-12-02T06:00:01.000Z",
        "sessionId": HALF_SESSION,
        "requestId": format!("req_half{n}"),
        "message": {
            "id": format!("msg_half{n}"),
            "model": "model-a",
            "role": "assistant",
            "usage": {
                "input_tokens": 10,
                "output_tokens": 20,
                "cache_read_input_tokens": 30,
                "cache_creation_input_tokens": 40,
            },
        },
    })
    .to_string()
}

#[test]
fn a_last_line_the_provider_is_still_writing_is_skipped_counted_and_read_whole_by_the_next_import()
{
    let source = fresh_dir("half_source");
    let record = source.join(format!("{HALF_SESSION}.jsonl"));
    let whole = response_line(2);
    // The first line is complete; the second is cut in the middle of a member, as
    // a writer that is still at it leaves it.
    let cut = &whole[..whole.len() / 2];
    fs::write(&record, format!("{}\n{cut}", response_line(1))).expect("written");

    let dir = fresh_dir("half_ledger");
    let ledger = open(&dir).expect("opened");
    let first = ledger.import_transcripts(&source).expect("imported");
    assert_eq!(first.ingest().created(), 1);
    assert_eq!(first.incomplete_lines(), 1);
    assert_eq!(first.files_gone(), 0);
    // Not an unreadable input: nothing is recorded for it.
    assert_eq!(first.unreadable(), 0);
    assert_eq!(ledger.unreadable_count().expect("count"), 0);
    assert!(files_under(&dir.join("unreadable")).is_empty());

    // The provider finishes the line. The next import reads it whole, and the
    // first line is the same as before.
    fs::write(&record, format!("{}\n{whole}\n", response_line(1))).expect("written");
    let second = ledger.import_transcripts(&source).expect("imported again");
    assert_eq!(second.incomplete_lines(), 0);
    assert_eq!(second.unreadable(), 0);
    assert_eq!(second.ingest().created(), 1);
    assert_eq!(second.ingest().same(), 1);
    assert_eq!(calls_of(&ledger).len(), 2);
}

#[test]
fn a_last_line_with_no_line_break_is_skipped_even_when_it_would_have_read() {
    let source = fresh_dir("complete_no_break_source");
    fs::write(
        source.join(format!("{HALF_SESSION}.jsonl")),
        format!("{}\n{}", response_line(1), response_line(2)),
    )
    .expect("written");
    let dir = fresh_dir("complete_no_break_ledger");
    let ledger = open(&dir).expect("opened");
    let report = ledger.import_transcripts(&source).expect("imported");
    assert_eq!(report.ingest().created(), 1);
    assert_eq!(report.incomplete_lines(), 1);
    assert_eq!(report.unreadable(), 0);
}

#[test]
fn an_unreadable_line_is_recorded_for_the_session_of_its_file() {
    let source = fresh_dir("session_source");
    fs::write(
        source.join(format!("{HALF_SESSION}.jsonl")),
        format!("{}\nthis line is not json\n", response_line(1)),
    )
    .expect("written");
    let dir = fresh_dir("session_ledger");
    let ledger = open(&dir).expect("opened");
    let report = ledger.import_transcripts(&source).expect("imported");
    assert_eq!(report.unreadable(), 1);

    let counts = ledger.unreadable_counts().expect("counts");
    assert_eq!(counts.total(), 1);
    assert_eq!(counts.of_session(&session(HALF_SESSION)), 1);
    assert_eq!(counts.unknown(), 0);

    // A file none of whose lines names a session leaves its record of none.
    let other = fresh_dir("session_none_source");
    fs::write(other.join("nameless.jsonl"), "this line is not json\n").expect("written");
    let nameless = open(&fresh_dir("session_none_ledger")).expect("opened");
    nameless.import_transcripts(&other).expect("imported");
    let counts = nameless.unreadable_counts().expect("counts");
    assert_eq!((counts.total(), counts.unknown()), (1, 1));
}

#[test]
fn the_files_of_a_file_manager_in_a_directory_of_records_are_passed_over() {
    let source = fresh_dir("system_source");
    fs::write(
        source.join(format!("{HALF_SESSION}.jsonl")),
        format!("{}\n", response_line(1)),
    )
    .expect("written");
    // An AppleDouble file is named like the record it shadows and holds bytes that
    // are not JSON.
    fs::write(
        source.join(format!("._{HALF_SESSION}.jsonl")),
        [0x00, 0x05, 0x16, 0x07],
    )
    .expect("written");
    fs::write(source.join(".DS_Store"), [0x00, 0x00]).expect("written");
    let dir = fresh_dir("system_ledger");
    let ledger = open(&dir).expect("opened");
    let report = ledger.import_transcripts(&source).expect("imported");
    assert_eq!(report.ingest().created(), 1);
    assert_eq!(report.unreadable(), 0);
}

const OPENING_SESSION: &str = "session-opening";

/// A user line of the agent `a1` in the session `OPENING_SESSION`, with no
/// parent: of the shape of an opening instruction.
fn opening_line(uuid: &str) -> String {
    json!({
        "type": "user",
        "uuid": uuid,
        "parentUuid": null,
        "sessionId": OPENING_SESSION,
        "agentId": "a1",
        "message": { "role": "user", "content": "the instruction" },
    })
    .to_string()
}

#[test]
fn a_subagent_record_imported_while_written_and_again_with_a_second_opening_is_a_dispute() {
    let source = fresh_dir("opening_source");
    let subagents = source.join(OPENING_SESSION).join("subagents");
    fs::create_dir_all(&subagents).expect("created");
    fs::write(subagents.join("agent-a1.meta.json"), "{}").expect("written");
    let record = subagents.join("agent-a1.jsonl");
    let response = json!({
        "type": "assistant",
        "uuid": "a-1",
        "parentUuid": "u-1",
        "timestamp": "2026-12-02T06:00:01.000Z",
        "sessionId": OPENING_SESSION,
        "agentId": "a1",
        "requestId": "req_opening1",
        "message": {
            "id": "msg_opening1",
            "model": "model-a",
            "role": "assistant",
            "usage": {
                "input_tokens": 1,
                "output_tokens": 2,
                "cache_read_input_tokens": 3,
                "cache_creation_input_tokens": 4,
            },
        },
    })
    .to_string();
    // A second line of the shape of an opening is being written: it is not a
    // line yet, so the file holds one opening.
    let second = opening_line("u-2");
    let cut = &second[..second.len() / 2];
    fs::write(
        &record,
        format!("{}\n{response}\n{cut}", opening_line("u-1")),
    )
    .expect("written");

    let dir = fresh_dir("opening_ledger");
    let ledger = open(&dir).expect("opened");
    let first = ledger.import_transcripts(&source).expect("imported");
    assert_eq!(first.incomplete_lines(), 1);
    let key = (
        session(OPENING_SESSION),
        agent("a1"),
        RequestId::try_from("req_opening1").expect("valid"),
    );
    let instruction = || {
        let found = FileLedger::open(&dir)
            .expect("the ledger opens")
            .call_instructions()
            .expect("read");
        match found.value().of(&key.0, &key.1, &key.2) {
            Read::Kept(answers) => Ok(answers.clone()),
            Read::Disputed => Err("disputed"),
            Read::NotSeen => Err("not seen"),
        }
    };
    assert_eq!(instruction(), Ok(Answers::Opening));

    // The line is finished. The file now holds two lines of the shape of an
    // opening, so the instruction read again is another one, kept apart as a
    // dispute of the call: the reason of its line changes from the one the
    // first import gave to `instruction_disputed`, and not to
    // `instruction_opening_not_unique` (ADR-43: no record is chosen).
    fs::write(
        &record,
        format!("{}\n{response}\n{second}\n", opening_line("u-1")),
    )
    .expect("written");
    let again = ledger.import_transcripts(&source).expect("imported again");
    assert_eq!(again.incomplete_lines(), 0);
    assert_eq!(again.unreadable(), 0);
    assert_eq!(instruction(), Err("disputed"));

    let calls = calls_of(&ledger);
    let call = call_of(&calls, "req_opening1");
    let facts = ledger.place_facts().expect("read");
    assert_eq!(
        facts.place_of(call).work(),
        CallWork::RunStopped(RunStop::Instruction(InstructionStopWord::Disputed))
    );
}
