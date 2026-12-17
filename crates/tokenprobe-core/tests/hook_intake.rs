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

use tokenprobe_core::app::hook::{HookOutcome, MarkOutcome, Receipt, SightingOutcome};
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
            HookOutcome::Before(MarkOutcome::Receipt(Receipt::Stored))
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
fn a_call_that_did_nothing_leaves_no_sighting() {
    let Some(case) = Case::new("did_nothing") else {
        return;
    };
    let ledger = case.ledger();

    let before = case.take(&ledger, &case.pre("toolu_status"));
    assert!(
        matches!(
            before,
            HookOutcome::Before(MarkOutcome::Receipt(Receipt::Stored))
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
            HookOutcome::Before(MarkOutcome::Receipt(Receipt::Found(Comparison::Differs(_))))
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
