//! A hook's input taken in through the ledger's entry, `Ledger::hook`, with the
//! real `git` in a repository made for the test: the marks and the sightings it
//! leaves, the input it records as unreadable, and what the files of the ledger
//! hold of the input.
//!
//! Every path the inputs name is the repository the test made, found when the
//! test runs; the other paths and names are made up (`/srv/…`, `example.invalid`).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use tokenprobe_core::app::hook::{HookOutcome, MarkOutcome, Receipt, SightingOutcome, TieOutcome};
use tokenprobe_core::app::ports::hook::{SightingRecord, SightingStore};
use tokenprobe_core::domain::compare::Comparison;
use tokenprobe_core::domain::link::sighting::{CallEnd, CallSpan, SightedCall};
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::{Ledger, open};

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod common;
use common::{Sandbox, text};

const SESSION: &str = "session-intake";

// What the inputs and the repository hold that the ledger must not.
const COMMAND: &str = "marker-command-9d41";
const BRANCH: &str = "marker-branch-5c0e";
const SUBJECT: &str = "marker-subject-28b7";
const STDERR_SENTENCE: &str = "marker-stderr-71fa";
const ERROR_SENTENCE: &str = "marker-error-03de";
const TRANSCRIPT: &str = "/srv/tokenprobe-test/marker-transcript-4a96/session.jsonl";
const SCRATCHPAD: &str = "/srv/tokenprobe-test/marker-scratchpad-b13c";
const AUTHOR_NAME: &str = "marker-author-name-e6d2";
const AUTHOR_EMAIL: &str = "marker-author@example.invalid";
/// The name of the directory of the repository, which no file of the ledger may
/// hold.
const REPO_NAME: &str = "marker-repo-6b2f";

/// A repository with one commit, the directory of a ledger beside it, and the git
/// that is run.
struct Case {
    sandbox: Sandbox,
    repo: PathBuf,
    ledger_dir: PathBuf,
}

impl Case {
    /// None when the git that is run is older than the adapter's least version.
    fn new(name: &str) -> Option<Self> {
        let sandbox = Sandbox::new(name)?;
        let repo = sandbox.repo(REPO_NAME);
        sandbox.commit(&repo, "initial");
        let ledger_dir = sandbox.path("ledger");
        Some(Self {
            sandbox,
            repo,
            ledger_dir,
        })
    }

    /// The ledger, taking a repository through the git of the sandbox.
    fn ledger(&self) -> Ledger {
        open(&self.ledger_dir)
            .expect("the ledger opens")
            .with_git(self.sandbox.adapter())
    }

    /// Takes `input` in.
    fn take(&self, ledger: &Ledger, input: &Value) -> HookOutcome {
        let bytes = input.to_string().into_bytes();
        ledger
            .hook(&mut bytes.as_slice())
            .expect("the input is taken in")
    }

    /// The sightings the ledger keeps.
    fn sightings(&self) -> Vec<SightingRecord> {
        FileLedger::open(&self.ledger_dir)
            .expect("the ledger opens")
            .sightings()
            .expect("the sightings are read")
            .into_parts()
            .0
    }

    /// An input of `event` for the call `call`, with members that are not read
    /// and hold what the ledger must not keep.
    fn input(&self, event: &str, call: &str) -> Value {
        json!({
            "hook_event_name": event,
            "tool_name": "Bash",
            "session_id": SESSION,
            "cwd": text(&self.repo),
            "tool_use_id": call,
            "transcript_path": TRANSCRIPT,
            "scratchpad_dir": SCRATCHPAD,
            "tool_input": { "command": format!("git commit -m {SUBJECT} # {COMMAND}") },
            "permission_mode": "default"
        })
    }

    fn pre(&self, call: &str) -> Value {
        self.input("PreToolUse", call)
    }

    fn post(&self, call: &str, stdout: &str, stderr: &str) -> Value {
        let mut input = self.input("PostToolUse", call);
        input["tool_response"] = json!({
            "stdout": stdout,
            "stderr": stderr,
            "interrupted": false,
            "isImage": false
        });
        input
    }

    fn post_failure(&self, call: &str) -> Value {
        let mut input = self.input("PostToolUseFailure", call);
        input["error"] = json!(format!("Exit code 1\n{ERROR_SENTENCE}"));
        input["is_interrupt"] = json!(false);
        input
    }

    /// A PostToolUse whose result is the text of an error.
    fn post_text(&self, call: &str) -> Value {
        let mut input = self.input("PostToolUse", call);
        input["tool_response"] = json!(format!("Error: {ERROR_SENTENCE}"));
        input
    }

    /// A commit on the branch `BRANCH`, made by the author the test names; what
    /// git printed.
    fn commit(&self) -> String {
        self.sandbox
            .commit_as(&self.repo, SUBJECT, AUTHOR_NAME, AUTHOR_EMAIL)
    }

    /// Moves to the branch whose name is a marker, and checks the author and the
    /// committer the next commit has, so that the files can be searched for them.
    fn on_the_marker_branch(&self) {
        self.sandbox.git(&self.repo, &["checkout", "-b", BRANCH]);
    }
}

/// The only sighting, whose call is read for what the tests ask of it.
fn the_call_of(mut records: Vec<SightingRecord>) -> SightedCall {
    assert_eq!(records.len(), 1, "one sighting");
    let (first, later) = records.remove(0).into_parts();
    assert!(later.is_empty(), "no later sighting");
    first.content().call().clone()
}

/// Every file under `dir`, whatever its depth.
fn files_under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("the directory is read") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            files_under(&path, found);
        } else {
            found.push(path);
        }
    }
}

// ---- a prompt submitted ----------------------------------------------------------
//
// No repository is read for a prompt submitted, so these tests make no repository
// and need no git.

const PROMPT_SESSION: &str = "session-prompt";
/// The text of a prompt, and a path, which no file of the ledger may hold.
const PROMPT_TEXT: &str = "marker-prompt-text-52c1";
const PROMPT_TRANSCRIPT: &str = "/srv/tokenprobe-test/marker-prompt-transcript-8e07/session.jsonl";
const PROMPT_DIRECTORY: &str = "/srv/tokenprobe-test/marker-prompt-directory-3b9a";

/// A fresh ledger directory for the test `name`, and the ledger in it.
fn prompt_ledger(name: &str) -> (PathBuf, Ledger) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("hook_intake_prompts")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    let ledger = open(&dir).expect("the ledger opens");
    (dir, ledger)
}

/// An input of `UserPromptSubmit` for the prompt `prompt`, with members that are
/// not read and hold what the ledger must not keep.
fn prompt_input(prompt: &str) -> Value {
    json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": PROMPT_SESSION,
        "prompt_id": prompt,
        "prompt": format!("write {PROMPT_TEXT}"),
        "cwd": PROMPT_DIRECTORY,
        "transcript_path": PROMPT_TRANSCRIPT,
        "permission_mode": "default"
    })
}

/// Takes `input` in, as the hook does.
fn take_in(ledger: &Ledger, input: &Value) -> HookOutcome {
    let bytes = input.to_string().into_bytes();
    ledger
        .hook(&mut bytes.as_slice())
        .expect("the input is taken in")
}

/// Every file of the prompt submissions of the ledger in `dir`, in path order.
fn submission_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let root = dir.join("prompts");
    if root.exists() {
        files_under(&root, &mut found);
    }
    found.sort();
    found
}

#[test]
fn a_prompt_submission_received_twice_keeps_one_file() {
    let (dir, ledger) = prompt_ledger("received_twice");

    let first = take_in(&ledger, &prompt_input("prompt-1"));
    assert!(
        matches!(
            first,
            HookOutcome::Submitted {
                submission: Receipt::Stored,
                stamp: Receipt::Stored,
            }
        ),
        "{first:?}"
    );
    let files = submission_files(&dir);
    assert_eq!(files.len(), 1, "{files:?}");
    let bytes = fs::read(&files[0]).expect("the file is read");

    let again = take_in(&ledger, &prompt_input("prompt-1"));
    assert!(
        matches!(
            again,
            HookOutcome::Submitted {
                submission: Receipt::Found(Comparison::Same),
                stamp: Receipt::Found(Comparison::Same),
            }
        ),
        "{again:?}"
    );
    assert_eq!(submission_files(&dir), files, "no other file was made");
    assert_eq!(fs::read(&files[0]).expect("read again"), bytes);
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);

    // Another prompt of the session is another file: the pair names the prompt.
    take_in(&ledger, &prompt_input("prompt-2"));
    assert_eq!(submission_files(&dir).len(), 2);
}

#[test]
fn a_prompt_submission_without_a_prompt_id_is_unreadable_because_the_prompt_id_is_missing() {
    let (dir, ledger) = prompt_ledger("without_a_prompt_id");

    let mut input = prompt_input("prompt-1");
    input
        .as_object_mut()
        .expect("an object")
        .remove("prompt_id");
    let outcome = take_in(&ledger, &input);
    assert!(matches!(outcome, HookOutcome::Unreadable), "{outcome:?}");
    // Kept as the Bash hook keeps an input it cannot read: one record, counted.
    assert_eq!(ledger.unreadable_count().expect("counted"), 1);
    assert!(submission_files(&dir).is_empty(), "no submission was kept");
    // The ledger stays at the format it had: nothing of a later format was written.
    let marker = fs::read_to_string(dir.join("ledger.json")).expect("the marker");
    assert!(marker.contains("\"v\":1"), "{marker}");
}

#[test]
fn a_prompt_submission_with_a_prompt_id_that_is_not_an_id_is_unreadable() {
    let (dir, ledger) = prompt_ledger("not_an_id");

    let not_ids = [json!(""), json!(7), json!("line\nbreak")];
    for not_an_id in &not_ids {
        let mut input = prompt_input("prompt-1");
        input["prompt_id"] = not_an_id.clone();
        let outcome = take_in(&ledger, &input);
        assert!(matches!(outcome, HookOutcome::Unreadable), "{outcome:?}");
    }
    assert_eq!(
        ledger.unreadable_count().expect("counted"),
        not_ids.len() as u64
    );
    assert!(submission_files(&dir).is_empty(), "no submission was kept");
}

#[test]
fn a_prompt_submission_needs_neither_a_tool_nor_a_directory() {
    let (dir, ledger) = prompt_ledger("no_tool_no_directory");

    let mut input = prompt_input("prompt-1");
    let object = input.as_object_mut().expect("an object");
    object.remove("cwd");
    assert!(!object.contains_key("tool_name"));
    let outcome = take_in(&ledger, &input);
    assert!(
        matches!(
            outcome,
            HookOutcome::Submitted {
                submission: Receipt::Stored,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(submission_files(&dir).len(), 1);
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);
}

#[test]
fn the_text_of_a_prompt_is_never_kept() {
    let (dir, ledger) = prompt_ledger("text_never_kept");

    take_in(&ledger, &prompt_input("prompt-1"));
    // An input of the same event that cannot be read holds the text too.
    let mut unreadable = prompt_input("prompt-2");
    unreadable
        .as_object_mut()
        .expect("an object")
        .remove("prompt_id");
    take_in(&ledger, &unreadable);

    // The one file of the submission holds the two ids, the adapter and the file's
    // version, and no other member.
    let files = submission_files(&dir);
    assert_eq!(files.len(), 1);
    let kept: Value =
        serde_json::from_slice(&fs::read(&files[0]).expect("the file is read")).expect("JSON");
    let mut members: Vec<&str> = kept
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(members, ["adapter", "prompt_id", "session_id", "v"]);
    assert_eq!(kept["session_id"], PROMPT_SESSION);
    assert_eq!(kept["prompt_id"], "prompt-1");

    // No file of the ledger, in its content or its name, holds the text, the
    // transcript path or the directory.
    let mut all = Vec::new();
    files_under(&dir, &mut all);
    assert!(all.len() > 1, "there is more than the submission to search");
    for file in &all {
        let bytes = fs::read(file).expect("the file is read");
        let content = String::from_utf8_lossy(&bytes);
        let name = file.to_string_lossy();
        for what in [
            PROMPT_TEXT,
            PROMPT_TRANSCRIPT,
            PROMPT_DIRECTORY,
            "marker-prompt",
        ] {
            assert!(!content.contains(what), "{what} is in the bytes of {name}");
            assert!(!name.contains(what), "{what} is in the name {name}");
        }
    }
}

#[test]
fn a_call_that_made_a_commit_leaves_one_sighting() {
    let Some(case) = Case::new("made_a_commit") else {
        return;
    };
    let ledger = case.ledger();

    let before = case.take(&ledger, &case.pre("toolu_commit"));
    assert!(
        matches!(
            before,
            HookOutcome::Before {
                mark: Some(MarkOutcome::Receipt(Receipt::Stored)),
                ..
            }
        ),
        "{before:?}"
    );
    let printed = case.sandbox.commit(&case.repo, "second");
    let after = case.take(&ledger, &case.post("toolu_commit", &printed, ""));
    match after {
        HookOutcome::After { sighting, problems } => {
            assert_eq!(sighting, SightingOutcome::Receipt(Receipt::Stored));
            assert!(problems.is_empty(), "{problems:?}");
        }
        other => panic!("expected the hook after a call, got {other:?}"),
    }

    match the_call_of(case.sightings()) {
        SightedCall::Identified {
            id,
            end: CallEnd::Succeeded(printed),
            span: CallSpan::Journals(spans),
        } => {
            assert_eq!(id.as_str(), "toolu_commit");
            assert_eq!(printed.len(), 1, "one short hash was named");
            assert_eq!(spans.added().len(), 1, "one entry was added to the journal");
        }
        other => panic!("unexpected call {other:?}"),
    }
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);
}

#[test]
fn an_agent_id_that_is_not_an_id_before_a_bash_call_keeps_the_mark_and_no_tie() {
    let Some(case) = Case::new("agent_unreadable") else {
        return;
    };
    let ledger = case.ledger();

    let mut pre = case.pre("toolu_agent");
    pre["agent_id"] = json!(7);
    let before = case.take(&ledger, &pre);
    assert!(
        matches!(
            before,
            HookOutcome::Before {
                tie: TieOutcome::RunUnreadable,
                work_tool: None,
                mark: Some(MarkOutcome::Receipt(Receipt::Stored)),
            }
        ),
        "{before:?}"
    );
    // The input was read: it is no unreadable input.
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);
}

#[test]
fn a_call_that_did_nothing_leaves_no_sighting() {
    let Some(case) = Case::new("did_nothing") else {
        return;
    };
    let ledger = case.ledger();

    let before = case.take(&ledger, &case.pre("toolu_status"));
    assert!(
        matches!(
            before,
            HookOutcome::Before {
                mark: Some(MarkOutcome::Receipt(Receipt::Stored)),
                ..
            }
        ),
        "{before:?}"
    );
    let status = case.sandbox.git(&case.repo, &["status"]);
    let after = case.take(&ledger, &case.post("toolu_status", &status, ""));
    match after {
        HookOutcome::After { sighting, problems } => {
            assert_eq!(sighting, SightingOutcome::NothingSeen);
            assert!(problems.is_empty(), "{problems:?}");
        }
        other => panic!("expected the hook after a call, got {other:?}"),
    }
    assert!(case.sightings().is_empty());
}

#[test]
fn an_input_that_cannot_be_read_leaves_only_its_record() {
    let Some(case) = Case::new("unreadable") else {
        return;
    };
    let ledger = case.ledger();

    let outcome = ledger
        .hook(&mut b"{".as_slice())
        .expect("the input is taken in");
    assert!(matches!(outcome, HookOutcome::Unreadable), "{outcome:?}");
    assert_eq!(ledger.unreadable_count().expect("counted"), 1);
    assert!(case.sightings().is_empty());
    assert!(!case.ledger_dir.join("marks").exists(), "no mark was kept");
    assert!(
        !case.ledger_dir.join("sightings").exists(),
        "no sighting was kept"
    );
}

#[test]
fn an_input_that_lacks_a_member_it_needs_is_unreadable_and_not_a_call_that_printed_nothing() {
    let Some(case) = Case::new("lacks_a_member") else {
        return;
    };
    let ledger = case.ledger();

    case.take(&ledger, &case.pre("toolu_lacking"));
    let mut input = case.post("toolu_lacking", "", "");
    input["tool_response"] = json!({ "stdout": "" });
    let outcome = case.take(&ledger, &input);
    assert!(matches!(outcome, HookOutcome::Unreadable), "{outcome:?}");
    assert_eq!(ledger.unreadable_count().expect("counted"), 1);
    assert!(case.sightings().is_empty());
}

#[test]
fn a_call_that_made_a_commit_and_failed_leaves_a_sighting_that_ends_as_failed() {
    let Some(case) = Case::new("failed_after_a_commit") else {
        return;
    };
    let ledger = case.ledger();

    case.take(&ledger, &case.pre("toolu_failed"));
    // `git commit … && false`: the commit is made, and the call fails.
    case.sandbox.commit(&case.repo, "made before the failure");
    let after = case.take(&ledger, &case.post_failure("toolu_failed"));
    assert!(
        matches!(
            after,
            HookOutcome::After {
                sighting: SightingOutcome::Receipt(Receipt::Stored),
                ..
            }
        ),
        "{after:?}"
    );

    match the_call_of(case.sightings()) {
        SightedCall::Identified {
            end: CallEnd::Failed,
            span: CallSpan::Journals(spans),
            ..
        } => assert_eq!(spans.added().len(), 1, "the entry added is in the span"),
        other => panic!("unexpected call {other:?}"),
    }
}

#[test]
fn a_response_that_is_a_text_ends_the_call_as_failed_with_its_span() {
    let Some(case) = Case::new("response_is_a_text") else {
        return;
    };
    let ledger = case.ledger();

    case.take(&ledger, &case.pre("toolu_text"));
    case.sandbox.commit(&case.repo, "made before the failure");
    let after = case.take(&ledger, &case.post_text("toolu_text"));
    assert!(
        matches!(
            after,
            HookOutcome::After {
                sighting: SightingOutcome::Receipt(Receipt::Stored),
                ..
            }
        ),
        "{after:?}"
    );

    match the_call_of(case.sightings()) {
        SightedCall::Identified {
            end: CallEnd::Failed,
            span: CallSpan::Journals(spans),
            ..
        } => assert_eq!(spans.added().len(), 1, "the entry added is in the span"),
        other => panic!("unexpected call {other:?}"),
    }
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);
}

#[test]
fn the_files_of_the_ledger_hold_nothing_of_the_command_the_output_the_author_or_the_paths() {
    let Some(case) = Case::new("stored_bytes") else {
        return;
    };
    case.on_the_marker_branch();
    let ledger = case.ledger();

    // The same pair twice. The mark of the second time differs from the first,
    // as HEAD has moved, and is set apart whole; the sighting is the same.
    let pre = case.pre("toolu_pair");
    case.take(&ledger, &pre);
    let printed = case.commit();
    // The premise: the author and the committer of the commit are the markers,
    // and what git printed names the branch and the subject.
    let names = case
        .sandbox
        .git(&case.repo, &["log", "-1", "--format=%an%n%cn"]);
    assert_eq!(names, format!("{AUTHOR_NAME}\n{AUTHOR_NAME}\n"));
    assert!(
        printed.contains(BRANCH) && printed.contains(SUBJECT),
        "{printed}"
    );
    let post = case.post("toolu_pair", &printed, &format!("{STDERR_SENTENCE}\n"));
    let first = case.take(&ledger, &post);
    assert!(
        matches!(
            first,
            HookOutcome::After {
                sighting: SightingOutcome::Receipt(Receipt::Stored),
                ..
            }
        ),
        "{first:?}"
    );
    let again = case.take(&ledger, &pre);
    assert!(
        matches!(
            again,
            HookOutcome::Before {
                mark: Some(MarkOutcome::Receipt(Receipt::Found(Comparison::Differs(_)))),
                ..
            }
        ),
        "{again:?}"
    );
    let again = case.take(&ledger, &post);
    assert!(
        matches!(
            again,
            HookOutcome::After {
                sighting: SightingOutcome::Receipt(Receipt::Found(Comparison::Same)),
                ..
            }
        ),
        "{again:?}"
    );
    // A failed call and a call whose response is a text, with their sentences.
    case.take(&ledger, &case.pre("toolu_failure"));
    case.commit();
    case.take(&ledger, &case.post_failure("toolu_failure"));
    case.take(&ledger, &case.pre("toolu_error_text"));
    case.commit();
    case.take(&ledger, &case.post_text("toolu_error_text"));
    // An input that cannot be read, which holds the markers in what is read so far.
    let unreadable =
        format!("{{\"transcript_path\":\"{TRANSCRIPT}\",\"tool_input\":{{\"command\":\"{COMMAND}");
    ledger
        .hook(&mut unreadable.as_bytes())
        .expect("the input is taken in");

    let mut files = Vec::new();
    files_under(&case.ledger_dir, &mut files);
    let in_dir = |name: &str| {
        files
            .iter()
            .filter(|file| file.starts_with(case.ledger_dir.join(name)))
            .count()
    };
    assert!(in_dir("marks") > 0, "there is a mark to search");
    assert!(in_dir("sightings") > 0, "there is a sighting to search");
    assert!(
        in_dir("unreadable") > 0,
        "there is a record of an unreadable input to search"
    );

    // The directory of the repository, as given and as the file system names it.
    let canonical = fs::canonicalize(&case.repo).expect("the repository has a path");
    let forbidden = [
        REPO_NAME,
        text(&canonical),
        COMMAND,
        BRANCH,
        SUBJECT,
        STDERR_SENTENCE,
        ERROR_SENTENCE,
        TRANSCRIPT,
        SCRATCHPAD,
        "marker-transcript",
        "marker-scratchpad",
        AUTHOR_NAME,
        AUTHOR_EMAIL,
        text(&case.repo),
    ];
    for file in &files {
        let bytes = fs::read(file).expect("the file is read");
        let content = String::from_utf8_lossy(&bytes);
        let name = file.to_string_lossy();
        for what in forbidden {
            assert!(!content.contains(what), "{what} is in the bytes of {name}");
            assert!(!name.contains(what), "{what} is in the name {name}");
        }
    }
}
