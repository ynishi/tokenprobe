//! Prompts: the name of a prompt, what the hook keeps of its submission, and
//! the prompts submitted that no call answered.
//!
//! A prompt is named by its session and its prompt id together (TERM-2): one id
//! alone is not a name, and two sessions may hold the same text. A call is in
//! the prompt its own session and the prompt id it holds name
//! ([`PromptRef::of_call`]); a call that holds none is outside every prompt, and
//! the path that could have named it says why ([`OutsidePrompt::of`]).
//!
//! ```text
//! Calls ─ PromptRef::of_call ─┐
//! Submissions (the ledger's)  ├─> SeenWithoutCalls::of(session, ..)
//!   narrowed to the range     │     Observed { the prompts with no call }
//! damaged prompt files ───────┘     NotObserved
//!
//! PromptSubmission::compare   two submissions of one name: always the same
//! ```
//!
//! Invariants:
//!
//! - A call is in `PromptRef(call.session(), p)` exactly when [`Call::prompt`] is
//!   present with `p`; otherwise it is outside, with the reason
//!   [`OutsidePrompt::of`] gives from [`Call::observed_by`]. No time, run,
//!   neighbour or other path is consulted: which path gives a call its prompt is
//!   the rule of calls, and this module does not change it.
//! - The submissions are narrowed to the session of the range before anything
//!   else is read from them: the submissions of other sessions are not listed.
//! - When no readable submission is in range, which prompts had no call is not
//!   observed: that is a state of its own ([`SeenWithoutCalls::NotObserved`]) and
//!   not an empty list (ADR-138).
//! - A count of damaged prompt files is carried by both states of
//!   [`SeenWithoutCalls`], as it is given: a prompt in a file that could not be
//!   read is neither seen nor listed.
//!
//! This module has no errors: every input is a value of the domain.

use std::collections::BTreeSet;

use super::call::{Call, Calls, ObservedBy};
use super::compare::Comparison;
use super::ids::{PromptId, SessionId};
use super::measured::Measured;

/// A prompt, named by its session and its prompt id together (TERM-2).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PromptRef {
    session: SessionId,
    prompt: PromptId,
}

impl PromptRef {
    /// The prompt `prompt` of the session `session`.
    pub fn new(session: SessionId, prompt: PromptId) -> Self {
        Self { session, prompt }
    }

    /// The prompt `call` is in: the one its own session and the prompt id it
    /// holds name, or none when it holds no prompt id.
    ///
    /// This is the one place that says which prompt a call is in.
    pub fn of_call(call: &Call) -> Option<Self> {
        match call.prompt() {
            Measured::Present(prompt) => Some(Self::new(call.session().clone(), prompt.clone())),
            Measured::Absent(_) => None,
        }
    }

    /// The session the prompt was submitted in.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The id of the prompt.
    pub fn prompt(&self) -> &PromptId {
        &self.prompt
    }
}

/// What the hook keeps when a prompt is submitted (TERM-28): its name and
/// nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSubmission(PromptRef);

impl PromptSubmission {
    /// The submission of the prompt `prompt`.
    pub fn new(prompt: PromptRef) -> Self {
        Self(prompt)
    }

    /// The prompt that was submitted.
    pub fn prompt(&self) -> &PromptRef {
        &self.0
    }

    /// Whether this submission and `other`, received again under one name, are
    /// the same (ADR-97).
    ///
    /// A submission holds nothing but its name, and the name is what a ledger
    /// keeps it under, so two submissions of one name are the same and no field
    /// can differ: the result is [`Comparison::Same`], and [`Comparison::Differs`]
    /// cannot be made.
    pub fn compare(&self, _other: &Self) -> Comparison<SubmissionField> {
        Comparison::of(BTreeSet::new())
    }
}

/// The compared fields of a submission: none, so that [`Comparison::Differs`]
/// of two submissions cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SubmissionField {}

/// The readable submissions a ledger holds, each once, of every session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submissions(BTreeSet<PromptRef>);

impl Submissions {
    /// The submissions `kept`; those of one name are one.
    pub fn new(kept: impl IntoIterator<Item = PromptSubmission>) -> Self {
        Self(kept.into_iter().map(|submission| submission.0).collect())
    }

    /// Whether a readable submission of `prompt` is held.
    pub fn holds(&self, prompt: &PromptRef) -> bool {
        self.0.contains(prompt)
    }

    /// The prompts of the readable submissions, in the order of their names.
    pub fn prompts(&self) -> impl Iterator<Item = &PromptRef> {
        self.0.iter()
    }
}

/// Why a call is outside every prompt: the path that could have named its prompt
/// carried no id.
///
/// Derived from [`Call::observed_by`] when [`Call::prompt`] is absent; no new
/// fact is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutsidePrompt {
    /// Only the event observed the call, and it carried no prompt id.
    EventCarriedNone,
    /// Only transcripts observed the call, and the transcript observation the
    /// rule of calls reads, the first in canonical order, carried no prompt id:
    /// its turn reached none (ADR-44). Other stored copies of the transcript are
    /// not read.
    TranscriptCarriedNone,
    /// Both observed it; the event carried none, and by the rule of calls the
    /// transcript's prompt is not read for it.
    EventCarriedNoneTranscriptNotRead,
}

impl OutsidePrompt {
    /// The reason a call observed by `observed_by` and holding no prompt id is
    /// outside every prompt.
    ///
    /// This is the one place that says it. A call both paths observed takes its
    /// prompt from its event, so the event is the one that carried none.
    pub fn of(observed_by: ObservedBy) -> Self {
        match observed_by {
            ObservedBy::EventOnly => OutsidePrompt::EventCarriedNone,
            ObservedBy::TranscriptOnly => OutsidePrompt::TranscriptCarriedNone,
            ObservedBy::Both => OutsidePrompt::EventCarriedNoneTranscriptNotRead,
        }
    }
}

/// The prompts whose submission was seen and which have no call in range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeenWithoutCalls {
    /// The range holds no readable submission: which prompts had no call is not
    /// observed.
    NotObserved {
        /// How many prompt files the ledger could not read, of the whole ledger.
        damaged_files: u64,
    },
    /// Of the readable submissions in range, these have no call (possibly none).
    Observed {
        /// The prompts, ordered by session id as text, then prompt id as text.
        prompts: Vec<PromptRef>,
        /// How many prompt files the ledger could not read, of the whole ledger.
        damaged_files: u64,
    },
}

impl SeenWithoutCalls {
    /// Tells which prompts were submitted and had none of `calls`.
    ///
    /// `session` is the range of `calls` (`None`: all). The submissions are
    /// narrowed to it here, before anything is read from them, because the domain
    /// cannot take the range the commands name. `damaged_files` is the count of
    /// prompt files that could not be read, of the whole ledger: a file's name is
    /// a digest, so the session of a damaged file cannot be told.
    pub fn of(
        session: Option<&SessionId>,
        calls: &Calls,
        submissions: &Submissions,
        damaged_files: u64,
    ) -> Self {
        let mut in_range = submissions
            .prompts()
            .filter(|submitted| session.is_none_or(|session| submitted.session() == session))
            .peekable();
        if in_range.peek().is_none() {
            return SeenWithoutCalls::NotObserved { damaged_files };
        }
        let answered: BTreeSet<PromptRef> = calls.iter().filter_map(PromptRef::of_call).collect();
        SeenWithoutCalls::Observed {
            prompts: in_range
                .filter(|submitted| !answered.contains(submitted))
                .cloned()
                .collect(),
            damaged_files,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::kind::EventKind;
    use crate::domain::observation::fixtures::FactSpec;

    /// The calls of `specs`, numbering the observations from 1 in order.
    fn calls_of(specs: &[FactSpec]) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated));
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid session id")
    }

    fn prompt(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid prompt id")
    }

    fn named(session_text: &str, prompt_text: &str) -> PromptRef {
        PromptRef::new(session(session_text), prompt(prompt_text))
    }

    fn submissions_of(names: &[(&str, &str)]) -> Submissions {
        let mut kept = Vec::new();
        for (session_text, prompt_text) in names {
            kept.push(PromptSubmission::new(named(session_text, prompt_text)));
        }
        Submissions::new(kept)
    }

    fn not_observed(damaged_files: u64) -> SeenWithoutCalls {
        SeenWithoutCalls::NotObserved { damaged_files }
    }

    fn observed(names: &[(&str, &str)], damaged_files: u64) -> SeenWithoutCalls {
        let mut prompts = Vec::new();
        for (session_text, prompt_text) in names {
            prompts.push(named(session_text, prompt_text));
        }
        SeenWithoutCalls::Observed {
            prompts,
            damaged_files,
        }
    }

    #[test]
    fn a_call_without_a_prompt_id_is_outside_with_the_path_that_carried_none() {
        let calls = calls_of(&[
            FactSpec::event("r-e").no_prompt(),
            FactSpec::transcript("m-t", "r-t").no_prompt(),
            FactSpec::event("r-b").no_prompt(),
            FactSpec::transcript("m-b", "r-b").prompt("p-t"),
        ]);
        let reason = |request: &str| {
            let call = calls
                .iter()
                .find(|call| call.request_id().as_str() == request)
                .expect("a call of that request id");
            assert_eq!(PromptRef::of_call(call), None);
            OutsidePrompt::of(call.observed_by())
        };
        assert_eq!(reason("r-e"), OutsidePrompt::EventCarriedNone);
        assert_eq!(reason("r-t"), OutsidePrompt::TranscriptCarriedNone);
        assert_eq!(
            reason("r-b"),
            OutsidePrompt::EventCarriedNoneTranscriptNotRead
        );
    }

    #[test]
    fn two_submissions_of_one_name_are_the_same() {
        let first = PromptSubmission::new(named("s1", "p1"));
        let again = PromptSubmission::new(named("s1", "p1"));

        assert_eq!(first.compare(&again), Comparison::Same);
        assert_eq!(again.compare(&first), Comparison::Same);
        // Kept together they are one.
        assert_eq!(Submissions::new([first, again]).prompts().count(), 1);
    }

    #[test]
    fn a_submission_with_no_call_is_listed() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);
        let two = submissions_of(&[("s1", "p1"), ("s1", "p2")]);
        assert_eq!(
            SeenWithoutCalls::of(None, &calls, &two, 0),
            observed(&[("s1", "p2")], 0)
        );

        // Observed with none listed is not the same as not observed.
        let answered = submissions_of(&[("s1", "p1")]);
        assert_eq!(
            SeenWithoutCalls::of(None, &calls, &answered, 0),
            observed(&[], 0)
        );
    }

    #[test]
    fn with_no_submission_in_range_prompts_without_calls_are_not_observed() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);
        assert_eq!(
            SeenWithoutCalls::of(None, &calls, &submissions_of(&[]), 3),
            not_observed(3)
        );
    }

    #[test]
    fn a_prompt_is_named_by_its_session_and_its_prompt_id_together() {
        let calls = calls_of(&[
            FactSpec::event("r1").session("s1").prompt("p1"),
            FactSpec::event("r2").session("s2").prompt("p1"),
        ]);

        assert_ne!(named("s1", "p1"), named("s2", "p1"));
        // The submission of that prompt id in a third session is neither's.
        let kept = submissions_of(&[("s1", "p1"), ("s3", "p1")]);
        assert_eq!(
            SeenWithoutCalls::of(None, &calls, &kept, 0),
            observed(&[("s3", "p1")], 0)
        );
    }

    #[test]
    fn submissions_of_other_sessions_are_not_listed_under_one_session() {
        let submissions = submissions_of(&[("s1", "p1"), ("s2", "p2"), ("s2", "p3")]);
        let of_s1 = calls_of(&[FactSpec::event("r1").session("s1").prompt("p1")]);

        assert_eq!(
            SeenWithoutCalls::of(Some(&session("s1")), &of_s1, &submissions, 2),
            observed(&[], 2)
        );
        assert_eq!(
            SeenWithoutCalls::of(None, &of_s1, &submissions, 2),
            observed(&[("s2", "p2"), ("s2", "p3")], 2)
        );

        // A session none of whose submissions is kept has nothing observed,
        // though the ledger holds the submissions of others.
        assert_eq!(
            SeenWithoutCalls::of(Some(&session("s9")), &of_s1, &submissions, 2),
            not_observed(2)
        );
    }

    #[test]
    fn a_damaged_count_is_carried_by_both_states_of_seen_without_calls() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);

        assert_eq!(
            SeenWithoutCalls::of(None, &calls, &submissions_of(&[]), 4),
            not_observed(4)
        );
        let one = submissions_of(&[("s1", "p2")]);
        assert_eq!(
            SeenWithoutCalls::of(None, &calls, &one, 4),
            observed(&[("s1", "p2")], 4)
        );
    }
}
