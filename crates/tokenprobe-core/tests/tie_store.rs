//! The store of the records of tool calls, run starts and call instructions over
//! the files of the ledger: names, format, disputes and damaged files.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use tokenprobe_core::app::ports::tie::{InstructionStore, Lookup, RunStartStore, ToolCallStore};
use tokenprobe_core::app::ports::{AdapterId, PutOutcome};
use tokenprobe_core::domain::ids::{AgentId, PromptId, RequestId, SessionId, ToolCallId};
use tokenprobe_core::domain::instruction::{Answers, CallInstruction, WalkEnd};
use tokenprobe_core::domain::link::sighting::CallKey;
use tokenprobe_core::domain::observation::{Parent, SeenPlace};
use tokenprobe_core::domain::tie::{
    Addressee, CallWorktree, CarriedPrompt, MarkTool, Read, RunStart, StartedBy, TiedCall,
    ToolCallTie, ToolUseRun, TranscriptToolUse, WorkToolCall,
};
use tokenprobe_core::infra::fact_store::files::FileLedger;

const MARKER_V1: &str = r#"{"v":1}"#;
const MARKER_V2: &str = r#"{"v":2}"#;

const TIE: &str = include_str!("golden/tool-call-tie-v1.json");

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("tie_store")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn marker_text(dir: &Path) -> String {
    fs::read_to_string(dir.join("ledger.json")).expect("the marker")
}

fn hex_digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn hook() -> AdapterId {
    AdapterId::new("claude-code-hook", "1.0.0").expect("valid")
}

fn transcript() -> AdapterId {
    AdapterId::new("claude-code-transcript", "1.0.0").expect("valid")
}

fn session() -> SessionId {
    SessionId::try_from("sess_01").expect("valid")
}

fn agent(text: &str) -> AgentId {
    AgentId::try_from(text).expect("valid")
}

fn prompt(text: &str) -> PromptId {
    PromptId::try_from(text).expect("valid")
}

fn tool_call(text: &str) -> ToolCallId {
    ToolCallId::try_from(text).expect("valid")
}

fn key() -> CallKey {
    CallKey::new(session(), tool_call("toolu_01"))
}

/// The tie of the golden file, with `carried` as its prompt.
fn tie(carried: &str) -> ToolCallTie {
    ToolCallTie::new(
        key(),
        SeenPlace::Main,
        TiedCall::SubagentMessage {
            to: Addressee::Agent(agent("agent_01")),
        },
        CarriedPrompt::Carried(prompt(carried)),
    )
}

/// The documents below `dir`, by their path below it, in order.
fn files_under(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                found.push(path.strip_prefix(dir).expect("below").display().to_string());
            }
        }
    }
    found.sort();
    found
}

#[test]
fn a_ledger_with_no_record_reads_none_and_lays_nothing_out() {
    let dir = fresh_dir("none");
    let ledger = FileLedger::open(&dir).expect("opened");

    let records = ledger.tool_call_records().expect("read");
    assert_eq!(records.value().tie(&key()), Read::NotSeen);
    assert_eq!(
        records.value().transcript_use(&key(), &SeenPlace::Main),
        Read::NotSeen
    );
    assert!(records.damaged().is_empty());
    let starts = ledger.run_starts().expect("read");
    assert_eq!(
        starts.value().of(&session(), &agent("agent_01")),
        Read::NotSeen
    );
    let instructions = ledger.call_instructions().expect("read");
    assert_eq!(
        instructions.value().of(
            &session(),
            &agent("agent_01"),
            &RequestId::try_from("r").expect("valid")
        ),
        Read::NotSeen
    );

    assert_eq!(marker_text(&dir), MARKER_V1, "a read raises nothing");
    for kind in [
        "tool_call_ties",
        "tie_disputes",
        "transcript_tool_uses",
        "tool_use_disputes",
        "run_starts",
        "run_start_disputes",
        "call_instructions",
        "call_instruction_disputes",
        "work_tool_calls",
        "work_tool_call_disputes",
    ] {
        assert!(!dir.join(kind).exists(), "{kind}");
    }
}

#[test]
fn the_first_tie_raises_the_ledger_and_is_the_golden_file_under_its_name() {
    let dir = fresh_dir("first_tie");
    let ledger = FileLedger::open(&dir).expect("opened");
    assert_eq!(marker_text(&dir), MARKER_V1);

    let put = ledger.put_tie(&tie("prompt_01"), &hook()).expect("kept");

    assert_eq!(put, PutOutcome::Created);
    assert_eq!(marker_text(&dir), MARKER_V2);
    let name = hex_digest("tool call tie\nsess_01\ntoolu_01");
    let file = dir
        .join("tool_call_ties")
        .join("v1")
        .join(&name[..2])
        .join(format!("{name}.json"));
    assert_eq!(fs::read_to_string(file).expect("the file"), TIE);

    let reading = FileLedger::open_reading(&dir).expect("a ledger of format 2 is read");
    let records = reading.tool_call_records().expect("read");
    assert_eq!(records.value().tie(&key()), Read::Kept(&tie("prompt_01")));
    assert!(records.damaged().is_empty());
}

#[test]
fn an_equal_tie_is_the_one_kept_and_one_that_differs_is_a_dispute() {
    let dir = fresh_dir("dispute");
    let ledger = FileLedger::open(&dir).expect("opened");
    ledger.put_tie(&tie("prompt_01"), &hook()).expect("kept");

    // The adapter is not compared: the same tie from another reader is the same.
    let again = ledger
        .put_tie(&tie("prompt_01"), &transcript())
        .expect("kept");
    assert_eq!(again, PutOutcome::Exists(tie("prompt_01")));
    assert!(files_under(&dir.join("tie_disputes")).is_empty());

    let other = ledger.put_tie(&tie("prompt_02"), &hook()).expect("kept");
    assert_eq!(other, PutOutcome::Disputed(tie("prompt_01")));
    // The same dispute received again is one file.
    let other_again = ledger.put_tie(&tie("prompt_02"), &hook()).expect("kept");
    assert_eq!(other_again, PutOutcome::Disputed(tie("prompt_01")));
    assert_eq!(files_under(&dir.join("tie_disputes")).len(), 1);
    // The record kept is not changed.
    assert_eq!(files_under(&dir.join("tool_call_ties")).len(), 1);
    let name = hex_digest("tool call tie\nsess_01\ntoolu_01");
    let kept = dir
        .join("tool_call_ties")
        .join("v1")
        .join(&name[..2])
        .join(format!("{name}.json"));
    assert_eq!(fs::read_to_string(kept).expect("the file"), TIE);

    let records = ledger.tool_call_records().expect("read");
    assert_eq!(records.value().tie(&key()), Read::Disputed);
    assert!(records.damaged().is_empty());
    assert_eq!(records.value().bash_ties().count(), 0);
}

#[test]
fn a_tool_use_is_one_record_in_each_run_of_its_file() {
    let dir = fresh_dir("tool_use");
    let ledger = FileLedger::open(&dir).expect("opened");
    let in_main = TranscriptToolUse::new(
        key(),
        TiedCall::SubagentStart,
        ToolUseRun::Main {
            prompt: CarriedPrompt::Carried(prompt("prompt_01")),
        },
    );
    let copied = TranscriptToolUse::new(
        key(),
        TiedCall::SubagentStart,
        ToolUseRun::Agent {
            agent: agent("agent_01"),
            answers: Answers::Copied,
        },
    );
    assert_eq!(
        ledger.put_tool_use(&in_main, &transcript()).expect("kept"),
        PutOutcome::Created
    );
    assert_eq!(
        ledger.put_tool_use(&copied, &transcript()).expect("kept"),
        PutOutcome::Created
    );

    let records = ledger.tool_call_records().expect("read");
    assert_eq!(
        records.value().transcript_use(&key(), &SeenPlace::Main),
        Read::Kept(&in_main)
    );
    assert_eq!(
        records
            .value()
            .transcript_use(&key(), &SeenPlace::Agent(agent("agent_01"))),
        Read::Kept(&copied)
    );
    assert_eq!(records.value().tie(&key()), Read::NotSeen);
}

#[test]
fn a_start_with_another_tool_call_is_a_dispute_and_the_same_is_already_there() {
    let dir = fresh_dir("run_start");
    let ledger = FileLedger::open(&dir).expect("opened");
    let start = |tool: &str| {
        RunStart::new(
            session(),
            agent("agent_02"),
            StartedBy::ToolCall {
                tool_call: tool_call(tool),
                parent: Parent::Agent(agent("agent_01")),
            },
        )
    };
    assert_eq!(
        ledger
            .put_run_start(&start("toolu_01"), &transcript())
            .expect("kept"),
        PutOutcome::Created
    );
    assert_eq!(
        ledger
            .put_run_start(&start("toolu_01"), &transcript())
            .expect("kept"),
        PutOutcome::Exists(start("toolu_01"))
    );
    let starts = ledger.run_starts().expect("read");
    assert_eq!(
        starts.value().of(&session(), &agent("agent_02")),
        Read::Kept(start("toolu_01").by())
    );

    assert_eq!(
        ledger
            .put_run_start(&start("toolu_09"), &transcript())
            .expect("kept"),
        PutOutcome::Disputed(start("toolu_01"))
    );
    let starts = ledger.run_starts().expect("read");
    assert_eq!(
        starts.value().of(&session(), &agent("agent_02")),
        Read::Disputed
    );
}

#[test]
fn an_instruction_is_kept_by_its_call_and_one_that_differs_is_a_dispute() {
    let dir = fresh_dir("instruction");
    let ledger = FileLedger::open(&dir).expect("opened");
    let request = RequestId::try_from("req_01").expect("valid");
    let given = |answers: Answers| {
        CallInstruction::new(session(), agent("agent_01"), request.clone(), answers)
    };
    assert_eq!(
        ledger
            .put_instruction(&given(Answers::Opening), &transcript())
            .expect("kept"),
        PutOutcome::Created
    );
    let other_agent = CallInstruction::new(
        session(),
        agent("agent_02"),
        request.clone(),
        Answers::NotReached(WalkEnd::CompactSummary),
    );
    assert_eq!(
        ledger
            .put_instruction(&other_agent, &transcript())
            .expect("kept"),
        PutOutcome::Created,
        "the same request id in another agent's run is another key"
    );
    let instructions = ledger.call_instructions().expect("read");
    assert_eq!(
        instructions
            .value()
            .of(&session(), &agent("agent_01"), &request),
        Read::Kept(&Answers::Opening)
    );

    assert_eq!(
        ledger
            .put_instruction(&given(Answers::MainRun(None)), &transcript())
            .expect("kept"),
        PutOutcome::Disputed(given(Answers::Opening))
    );
    let instructions = ledger.call_instructions().expect("read");
    assert_eq!(
        instructions
            .value()
            .of(&session(), &agent("agent_01"), &request),
        Read::Disputed
    );
    assert_eq!(
        instructions
            .value()
            .of(&session(), &agent("agent_02"), &request),
        Read::Kept(&Answers::NotReached(WalkEnd::CompactSummary))
    );
}

#[test]
fn a_file_that_cannot_be_read_or_is_under_another_name_costs_its_record_only() {
    let dir = fresh_dir("damaged");
    let ledger = FileLedger::open(&dir).expect("opened");
    ledger.put_tie(&tie("prompt_01"), &hook()).expect("kept");
    let other = ToolCallTie::new(
        CallKey::new(session(), tool_call("toolu_02")),
        SeenPlace::Main,
        TiedCall::Bash,
        CarriedPrompt::NotCarried,
    );
    ledger.put_tie(&other, &hook()).expect("kept");

    // A tie copied under a name that is not its key's, and a file cut short.
    let stray_name = "ab".repeat(32);
    let stray_dir = dir.join("tool_call_ties").join("v1").join("ab");
    fs::create_dir_all(&stray_dir).expect("made");
    fs::write(stray_dir.join(format!("{stray_name}.json")), TIE).expect("written");
    let cut_name = "cd".repeat(32);
    let cut_dir = dir.join("tie_disputes").join("v1").join("cd");
    fs::create_dir_all(&cut_dir).expect("made");
    fs::write(cut_dir.join(format!("{cut_name}.json")), &TIE[..10]).expect("written");

    let records = ledger.tool_call_records().expect("read");
    assert_eq!(records.damaged().count(), 2);
    assert_eq!(records.value().tie(&key()), Read::Kept(&tie("prompt_01")));
    let bash: Vec<&str> = records
        .value()
        .bash_ties()
        .map(|tie| tie.key().call().as_str())
        .collect();
    assert_eq!(bash, ["toolu_02"]);
}

#[test]
fn the_tie_of_one_call_is_looked_up_kept_not_seen_disputed_or_damaged() {
    let dir = fresh_dir("tie_of");
    let ledger = FileLedger::open(&dir).expect("opened");
    assert_eq!(ledger.tie_of(&key()).expect("read"), Lookup::NotSeen);
    assert_eq!(marker_text(&dir), MARKER_V1, "a lookup raises nothing");

    let marking = ToolCallTie::new(
        key(),
        SeenPlace::Agent(agent("agent_01")),
        TiedCall::WorkMark {
            tool: MarkTool::Continue,
            worktree: CallWorktree::NotInWorktree,
        },
        CarriedPrompt::NotCarried,
    );
    ledger.put_tie(&marking, &hook()).expect("kept");
    assert_eq!(
        ledger.tie_of(&key()).expect("read"),
        Lookup::Kept(marking.clone())
    );
    let other = CallKey::new(session(), tool_call("toolu_02"));
    assert_eq!(ledger.tie_of(&other).expect("read"), Lookup::NotSeen);

    // A tie that differs is a dispute, and the lookup says so.
    let differing = ToolCallTie::new(
        key(),
        SeenPlace::Main,
        TiedCall::WorkSay,
        CarriedPrompt::NotCarried,
    );
    ledger.put_tie(&differing, &hook()).expect("kept");
    assert_eq!(ledger.tie_of(&key()).expect("read"), Lookup::Disputed);

    // A file cut short under the name of a call is damaged, not missing.
    let cut = tie_file(&dir, "tool call tie\nsess_01\ntoolu_02");
    fs::create_dir_all(cut.parent().expect("a parent")).expect("made");
    fs::write(&cut, &TIE[..10]).expect("written");
    assert!(
        matches!(ledger.tie_of(&other).expect("read"), Lookup::Damaged(_)),
        "a file that cannot be read is told apart from none"
    );
}

/// A dispute file that cannot be read may be of any call: whose it is cannot be
/// told, so the lookup of every tie of the kind is damaged and names that file,
/// whatever name the file is under (ADR-112; no call is guessed).
#[test]
fn an_unreadable_dispute_of_another_name_makes_every_lookup_damaged_and_names_it() {
    let dir = fresh_dir("tie_of_unread_dispute");
    let ledger = FileLedger::open(&dir).expect("opened");
    ledger.put_tie(&tie("prompt_01"), &hook()).expect("kept");
    assert_eq!(
        ledger.tie_of(&key()).expect("read"),
        Lookup::Kept(tie("prompt_01"))
    );

    // A dispute file cut short, under a name that is not of this call's tie.
    let cut_name = "cd".repeat(32);
    let cut_dir = dir.join("tie_disputes").join("v1").join("cd");
    fs::create_dir_all(&cut_dir).expect("made");
    fs::write(cut_dir.join(format!("{cut_name}.json")), &TIE[..10]).expect("written");

    let location = format!("tie_disputes/v1/cd/{cut_name}.json");
    for call in ["toolu_01", "toolu_02"] {
        let found = ledger
            .tie_of(&CallKey::new(session(), tool_call(call)))
            .expect("read");
        assert!(
            matches!(&found, Lookup::Damaged(file) if file.location() == location),
            "{call}: {found:?}"
        );
    }
}

/// The path of the tie file named by the digest of `text`.
fn tie_file(dir: &Path, text: &str) -> PathBuf {
    let name = hex_digest(text);
    dir.join("tool_call_ties")
        .join("v1")
        .join(&name[..2])
        .join(format!("{name}.json"))
}

#[test]
fn a_work_tool_call_is_named_by_its_id_alone_and_another_session_is_a_dispute() {
    let dir = fresh_dir("work_tool_call");
    let ledger = FileLedger::open(&dir).expect("opened");
    let id = tool_call("toolu_01");
    assert_eq!(ledger.work_tool_call(&id).expect("read"), Lookup::NotSeen);

    let call = WorkToolCall::new(id.clone(), session());
    assert_eq!(
        ledger.put_work_tool_call(&call, &hook()).expect("kept"),
        PutOutcome::Created
    );
    assert_eq!(marker_text(&dir), MARKER_V2);
    let name = hex_digest("work_tool_call\ntoolu_01");
    let file = dir
        .join("work_tool_calls")
        .join("v1")
        .join(&name[..2])
        .join(format!("{name}.json"));
    assert_eq!(
        fs::read_to_string(file).expect("the file"),
        r#"{"v":1,"adapter":{"name":"claude-code-hook","version":"1.0.0"},"call":"toolu_01","session":"sess_01"}"#
    );
    assert_eq!(
        ledger.work_tool_call(&id).expect("read"),
        Lookup::Kept(call.clone())
    );
    assert_eq!(
        ledger.put_work_tool_call(&call, &hook()).expect("kept"),
        PutOutcome::Exists(call.clone())
    );

    // The same call id in another session: the id is in two sessions.
    let elsewhere = WorkToolCall::new(id.clone(), SessionId::try_from("sess_02").expect("valid"));
    assert_eq!(
        ledger
            .put_work_tool_call(&elsewhere, &hook())
            .expect("kept"),
        PutOutcome::Disputed(call)
    );
    assert_eq!(ledger.work_tool_call(&id).expect("read"), Lookup::Disputed);
    assert_eq!(
        ledger.work_tool_call(&tool_call("toolu_09")).expect("read"),
        Lookup::NotSeen
    );
}
