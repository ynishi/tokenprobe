//! `hook`: takes in one input of a hook of Claude Code from standard input, and
//! never stops the agent (ADR-64).
//!
//! The command is called by Claude Code's hooks and is not a command a person
//! runs. Its input is read from standard input only, an exception to the rule that
//! structured input is a file argument (`main.rs`), because that is how Claude
//! Code passes it and its only caller has no file to give. Whatever happens it writes nothing on standard output and exits with 0:
//! a hook that exits with 2 blocks the tool call it hooks, and one that fails
//! otherwise says so to the agent. What went wrong is one line on standard error.
//!
//! ```text
//! run ──> location::resolve ─ Err ──┐
//!         open_ledger ───────── Err ┼─> read standard input to its end ─> one notice
//!         Ledger::hook(input) ─ Err ┘
//!                       └─ Ok(outcome) ─> notices_of ─> no notice, or one
//!         a panic in any of these ────> read standard input to its end ─> one notice
//!    └─> Finished { no text, the notices, exit 0 }
//!
//! main: a usage error of hook ──> drain ──> usage_notice ──> exit 0
//! ```
//!
//! Invariants:
//!
//! - The way out is [`Finished`], not a `Result`: no [`CliError`] leaves a hook, so
//!   no exit code 2 can, and the type says so. An error of the steps above is its
//!   `line`, a notice.
//! - Nothing is written on standard output: the text of [`Finished`] is empty and
//!   `main` writes an empty text to nothing. The one exception is what the argument
//!   parser prints on its own for `hook --help` and `--version`, which a person
//!   asked for; the settings `setup --print` shows never pass either.
//! - The input is read to its end whichever way the command ends, so that the
//!   agent that writes it to a pipe is not left with a pipe that nobody reads. The
//!   one function that reads and drops it is [`drain`], which `main` calls for a
//!   usage error as well.
//! - The decisions are the core's: [`Ledger::hook`] reads the input and takes it
//!   in. This module only says, in a sentence, what the outcome leaves to say.
//!
//! # Panics
//!
//! A defect that panics in the steps above is caught and is a notice; the Rust
//! panic message is written on standard error as well, and the exit code is 0.
//! That rests on unwinding: a build with `panic = "abort"` aborts instead, and a
//! panic outside the steps above (the arguments, the write of a notice) is the
//! exit code of a panic, 101. The ledger is not used after a panic; a file it was
//! writing keeps a temporary name, which is never read and stops no later write.
//!
//! # Errors
//!
//! None leave the command; each is a line on standard error:
//!
//! - The location of the ledger cannot be worked out, or the ledger cannot be
//!   opened: nothing could be kept. Fix the location (`--ledger`, or
//!   `TOKENPROBE_LEDGER`), which must be absolute where the hook is configured.
//! - `the hook input could not be taken in`: a store or the clock failed, or the
//!   repository could not be asked before the call, so no mark was kept, or the
//!   ledger of an earlier format could not be raised for the submission of a
//!   prompt (the lock was refused), so nothing was written. What was written
//!   before the failure stays.
//! - A problem after a call (the repository could not be opened or listed, or a
//!   short hash could not be looked up): the sighting was kept as what could not
//!   be told, and the first problem and how many more there were is the line.
//!   What git said may hold a path, and is shown and never kept.
//! - `the hook input could not be read`: the input was recorded as unreadable, and
//!   `report` counts it.

use std::io::{ErrorKind, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use tokenprobe::app::hook::{AfterProblem, HookOutcome};

use super::args::{HOOK, PROGRAM};
use super::error::{CliError, chain};
use super::location::{Environment, Platform, resolve};
use super::{EXIT_OK, Finished, open_ledger};

/// What is said when a defect stopped the command.
const PANIC_NOTICE: &str = "the hook stopped on a defect; nothing more was taken in";

/// Takes in the input of one hook.
///
/// The text of what it returns is empty, and its code is [`EXIT_OK`].
pub(super) fn run(
    ledger: Option<&Path>,
    environment: &Environment,
    platform: Platform,
    input: &mut dyn Read,
) -> Finished {
    let notices = guarded(input, |input| take_in(ledger, environment, platform, input));
    Finished {
        text: String::new(),
        notices,
        code: EXIT_OK,
    }
}

/// What `attempt` says to say, and when it fails or panics, one line about that,
/// after `input` was read to its end.
fn guarded(
    input: &mut dyn Read,
    attempt: impl FnOnce(&mut dyn Read) -> Result<Vec<String>, CliError>,
) -> Vec<String> {
    // The ledger and the reader are not used after a panic: the notice is made
    // from nothing of them and the process ends at once.
    match catch_unwind(AssertUnwindSafe(|| attempt(&mut *input))) {
        Ok(Ok(notices)) => notices,
        Ok(Err(error)) => {
            drain(input);
            vec![error.line()]
        }
        Err(_) => {
            drain(input);
            vec![PANIC_NOTICE.to_owned()]
        }
    }
}

/// Finds the ledger and takes the input in.
fn take_in(
    ledger: Option<&Path>,
    environment: &Environment,
    platform: Platform,
    input: &mut dyn Read,
) -> Result<Vec<String>, CliError> {
    let location = resolve(ledger, environment, platform)?;
    // The variable that names work is read by the hook of a prompt submitted. A
    // value that is not text is handed over as a text that is not an id, so that
    // the stamp says the variable could not be read.
    let work = environment
        .tokenprobe_work
        .as_deref()
        .map(|value| value.to_str().unwrap_or("\n"));
    let ledger = open_ledger(&location)?.with_work_variable(work);
    let outcome = ledger.hook(input).map_err(CliError::Hook)?;
    Ok(notices_of(&outcome))
}

/// Reads `input` to its end, or to a failure to read, and drops what it reads.
/// The one place an input is dropped unread.
pub(crate) fn drain(input: &mut dyn Read) {
    let mut buffer = [0_u8; 8192];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// What the outcome of a hook leaves to say: none, or one line.
fn notices_of(outcome: &HookOutcome) -> Vec<String> {
    match outcome {
        HookOutcome::Before { .. } | HookOutcome::Submitted { .. } | HookOutcome::NotTaken => {
            Vec::new()
        }
        HookOutcome::After { problems, .. } => match problems.split_first() {
            None => Vec::new(),
            Some((first, rest)) => vec![problem_notice(first, rest.len())],
        },
        HookOutcome::Unreadable => vec![format!(
            "the hook input could not be read and is recorded as unreadable; \
             `{PROGRAM} report` counts it"
        )],
    }
}

/// The line for the first problem after a call, with how many others there were.
fn problem_notice(first: &AfterProblem, more: usize) -> String {
    let (what, error) = match first {
        AfterProblem::RepositoryNotOpened(error) => {
            ("after the call, the repository was not opened", error)
        }
        AfterProblem::WorktreesUnread(error) => {
            ("after the call, the worktrees were not read", error)
        }
        AfterProblem::LookupFailed { error, .. } => {
            ("after the call, a short hash was not looked up", error)
        }
    };
    let line = format!("{what}: {}", chain(error));
    if more == 0 {
        line
    } else {
        format!("{line}; {more} more")
    }
}

/// The line for a usage error of `hook`, which is not an error of the command
/// but of how it was called: the first line of what the parser said.
pub(crate) fn usage_notice(error: &clap::Error) -> String {
    let said = error.to_string();
    let first = said.lines().next().unwrap_or_default();
    let first = first.strip_prefix("error: ").unwrap_or(first);
    let line =
        format!("the arguments of {HOOK} are not understood, and the hook input was not taken in");
    if first.is_empty() {
        line
    } else {
        format!("{line}: {first}")
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor};

    use clap::Parser;
    use tokenprobe::app::hook::{MarkOutcome, Receipt, SightingOutcome, TieOutcome};
    use tokenprobe::app::ports::hook::{RepositoryError, RepositoryStep};

    use super::super::args::Args;
    use super::*;

    fn refused(reason: &str) -> RepositoryError {
        RepositoryError::Refused {
            step: RepositoryStep::Open,
            reason: reason.to_owned(),
        }
    }

    fn after(problems: Vec<AfterProblem>) -> HookOutcome {
        HookOutcome::After {
            sighting: SightingOutcome::NothingSeen,
            problems,
        }
    }

    #[test]
    fn an_outcome_that_went_well_has_nothing_to_say() {
        for outcome in [
            HookOutcome::Before {
                tie: TieOutcome::Stored,
                work_tool: None,
                mark: Some(MarkOutcome::Receipt(Receipt::Stored)),
            },
            HookOutcome::Before {
                tie: TieOutcome::NoCallId,
                work_tool: None,
                mark: Some(MarkOutcome::NoCallId),
            },
            HookOutcome::Before {
                tie: TieOutcome::Disputed,
                work_tool: None,
                mark: None,
            },
            HookOutcome::Submitted {
                submission: Receipt::Stored,
                stamp: Receipt::Stored,
            },
            HookOutcome::NotTaken,
            after(Vec::new()),
        ] {
            assert_eq!(notices_of(&outcome), Vec::<String>::new(), "{outcome:?}");
        }
    }

    #[test]
    fn an_unreadable_input_is_said_to_be_recorded_and_counted() {
        assert_eq!(
            notices_of(&HookOutcome::Unreadable),
            [
                "the hook input could not be read and is recorded as unreadable; \
                 `tokenprobe report` counts it"
            ]
        );
    }

    #[test]
    fn the_first_problem_after_a_call_is_one_line_with_how_many_more() {
        let one = after(vec![AfterProblem::RepositoryNotOpened(refused("first"))]);
        assert_eq!(
            notices_of(&one),
            ["after the call, the repository was not opened: \
                 the repository refused (opening it): first"]
        );
        let three = after(vec![
            AfterProblem::WorktreesUnread(refused("a")),
            AfterProblem::RepositoryNotOpened(refused("b")),
            AfterProblem::RepositoryNotOpened(refused("c")),
        ]);
        let notices = notices_of(&three);
        assert_eq!(notices.len(), 1);
        assert_eq!(
            notices[0],
            "after the call, the worktrees were not read: \
             the repository refused (opening it): a; 2 more"
        );
        assert!(!notices[0].contains('\n'));
    }

    /// A reader that counts what is left of it, and fails to read once.
    struct Rest(Cursor<Vec<u8>>);

    impl Rest {
        fn of(bytes: &[u8]) -> Self {
            Self(Cursor::new(bytes.to_vec()))
        }

        fn left(&self) -> u64 {
            self.0.get_ref().len() as u64 - self.0.position()
        }
    }

    impl Read for Rest {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.0.read(buffer)
        }
    }

    #[test]
    fn a_step_that_fails_is_a_line_and_the_input_is_read_to_its_end() {
        let mut input = Rest::of(&[7; 20_000]);
        let notices = guarded(&mut input, |_| {
            Err(CliError::Location(
                super::super::location::LocationError::EmptyArgument,
            ))
        });
        assert_eq!(
            notices,
            ["--ledger needs a directory, and was given an empty text"]
        );
        assert_eq!(input.left(), 0);
    }

    #[test]
    fn a_step_that_panics_is_a_line_and_the_input_is_read_to_its_end() {
        let mut input = Rest::of(&[7; 20_000]);
        let notices = guarded(&mut input, |_| -> Result<Vec<String>, CliError> {
            panic!("a defect made for the test")
        });
        assert_eq!(notices, [PANIC_NOTICE]);
        assert_eq!(input.left(), 0);
    }

    #[test]
    fn a_step_that_goes_well_leaves_its_notices_as_they_are() {
        let mut input = Rest::of(b"abc");
        let notices = guarded(&mut input, |_| Ok(vec!["a notice".to_owned()]));
        assert_eq!(notices, ["a notice"]);
    }

    #[test]
    fn the_input_is_read_again_after_an_interruption_and_given_up_at_another_failure() {
        struct Failing {
            reads: usize,
        }
        impl Read for Failing {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                self.reads += 1;
                if self.reads == 1 {
                    Err(ErrorKind::Interrupted.into())
                } else {
                    Err(ErrorKind::BrokenPipe.into())
                }
            }
        }
        let mut input = Failing { reads: 0 };
        drain(&mut input);
        assert_eq!(input.reads, 2);
    }

    #[test]
    fn a_usage_error_is_one_line_that_says_the_input_was_not_taken_in() {
        let error = Args::try_parse_from(["tokenprobe", "hook", "--unknown"]).expect_err("refused");
        let line = usage_notice(&error);
        assert!(
            line.starts_with(
                "the arguments of hook are not understood, \
                 and the hook input was not taken in: "
            ),
            "{line}"
        );
        assert!(!line.contains('\n'), "{line}");
        assert!(line.contains("--unknown"), "{line}");
    }
}
