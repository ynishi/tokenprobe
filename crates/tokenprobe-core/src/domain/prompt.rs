//! Prompts: the place of every call on the axis of prompts, and the prompts
//! submitted that no call answered.
//!
//! A prompt is named by its session and its prompt id together (TERM-2): one id
//! alone is not a name, and two sessions may hold the same text. A call is in
//! the prompt its own session and the prompt id it holds name; a call that holds
//! none is outside every prompt, and the path that could have named it says why.
//! [`Prompts::of`] is the one place that decides all of it, so that the groups, the
//! calls outside and the prompts with no call are made from one reading of the
//! calls (REQ-40, ADR-101).
//!
//! ```text
//! Calls ----------------------> Prompts::of --> split(..)   PromptSlot::In(prompt)
//!   Call::prompt                     |                         | PromptSlot::Outside
//!   Call::observed_by                +--------> groups()      each prompt with a
//! Submissions (the ledger's)         |                         call, in order
//!   narrowed to the session          +--------> outside()     the calls outside, by
//!   of the range, here               |                         reason, every reason
//! damaged prompt files (a count)     +--------> seen_without_calls()
//!                                    |                         the prompts submitted
//!                                    |                         with no call, or not
//!                                    |                         observed
//!                                    `--------> submissions_in_range()
//!
//! PromptSubmission::compare   two submissions of one name: always the same
//! ```
//!
//! The parts add up to the range: [`Prompts`] holds the calls it was made from,
//! and [`Prompts::split`] is the one way to split them by prompt. It puts each of
//! those calls in its one [`PromptSlot`] with [`Totals::split_calls`], so the
//! figures of each prompt and of the calls outside add up to the whole in every
//! figure (REQ-3). A slot is asked of no other call, so a call that [`Prompts::of`]
//! was not given cannot be put in a part, or out of one, by mistake.
//!
//! Invariants:
//!
//! - A call is in `PromptRef(call.session(), p)` exactly when [`Call::prompt`] is
//!   present with `p`; otherwise it is outside, with the reason
//!   [`OutsidePrompt::of`] gives from [`Call::observed_by`]. No time, run,
//!   neighbour or other path is consulted: which path gives a call its prompt is
//!   the rule of calls, and this module does not change it.
//! - A prompt is a group only when it has a call in range. A submission with no
//!   call is named in [`SeenWithoutCalls`] and is never a group of nothing.
//! - Whether a submission was seen is told of each group ([`Submitted`]); a
//!   prompt with calls and no submission has its submission not seen, which is not
//!   saying it did not happen (TERM-28).
//! - The submissions are narrowed to the session of the range before anything
//!   else is read from them: the submissions of other sessions are neither
//!   counted, nor listed, nor taken for the submission of a group.
//! - When no readable submission is in range, which prompts had no call is not
//!   observed: that is a state of its own ([`SeenWithoutCalls::NotObserved`]) and
//!   not an empty list.
//! - The calls outside are counted per reason ([`Prompts::outside`]) from the same
//!   calls the slots are asked of, so the reasons add up to the calls of the part
//!   [`PromptSlot::Outside`].
//! - Time orders what is shown ([`Prompts::groups`]) and places nothing: a call
//!   is never put in a prompt, or out of one, by when it happened.
//! - A count of damaged prompt files is carried by both states of
//!   [`SeenWithoutCalls`], as it is given: a prompt in a file that could not be
//!   read is neither seen nor listed.
//!
//! This module has no errors: every input is a value of the domain.

use std::collections::{BTreeMap, BTreeSet};

use super::call::{Call, Calls, ObservedBy};
use super::compare::Comparison;
use super::ids::{PromptId, SessionId};
use super::measured::Measured;
use super::price::Pricing;
use super::time::Timestamp;
use super::totals::{CallSplit, Totals, TotalsError};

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
    /// This is the one place that says which prompt a call is in; the axis of
    /// prompts and the axis of work both read it, so they cannot place a call
    /// in two prompts.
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

/// Whether the submission of a prompt with calls was seen. Not seen is not
/// "did not happen" (TERM-28).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Submitted {
    /// The submission of the prompt is among the readable submissions in range.
    Seen,
    /// It is not: the hook did not run, did not take it, or the file that held
    /// it could not be read.
    NotSeen,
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
    /// Every reason, in the order they are declared.
    const ALL: [OutsidePrompt; 3] = [
        OutsidePrompt::EventCarriedNone,
        OutsidePrompt::TranscriptCarriedNone,
        OutsidePrompt::EventCarriedNoneTranscriptNotRead,
    ];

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

/// A prompt with at least one call in range. There is no group of no call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptGroup {
    prompt: PromptRef,
    submitted: Submitted,
    first_call_at: Option<Timestamp>,
}

impl PromptGroup {
    /// The prompt.
    pub fn prompt(&self) -> &PromptRef {
        &self.prompt
    }

    /// Whether the submission of the prompt was seen.
    pub fn submitted(&self) -> Submitted {
        self.submitted
    }

    /// The earliest time a call of the group carries, or none when no call of it
    /// carries one. It is for order and display only: it places no call.
    pub fn first_call_at(&self) -> Option<Timestamp> {
        self.first_call_at
    }

    /// What orders the groups: the session as text, then the time (a group with
    /// none last), then the prompt id as text.
    fn order(&self) -> (&SessionId, bool, Option<Timestamp>, &PromptId) {
        (
            self.prompt.session(),
            self.first_call_at.is_none(),
            self.first_call_at,
            self.prompt.prompt(),
        )
    }
}

/// A call's key in [`Totals::split_calls`], which [`Prompts::split`] asks for:
/// one part for each prompt and one part outside every prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PromptSlot<'a> {
    /// The call is in this prompt.
    In(&'a PromptRef),
    /// The call holds no prompt id, so it is in none.
    Outside,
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

/// Every call's place on the axis of prompts, decided once, and the calls it was
/// decided of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompts<'c> {
    calls: &'c Calls,
    groups: Vec<PromptGroup>,
    index: BTreeMap<PromptRef, usize>,
    outside: BTreeMap<OutsidePrompt, u64>,
    seen_without_calls: SeenWithoutCalls,
    submissions_in_range: u64,
}

impl<'c> Prompts<'c> {
    /// Puts each call of `calls` in its prompt or outside every prompt, and tells
    /// which prompts were submitted and had no call. The result holds `calls`,
    /// which [`Prompts::split`] sums.
    ///
    /// `session` is the range of `calls` (`None`: all). The submissions are
    /// narrowed to it here, before anything is read from them, because the domain
    /// cannot take the range the commands name. `damaged_files` is the count of
    /// prompt files that could not be read, of the whole ledger: a file's name is
    /// a digest, so the session of a damaged file cannot be told.
    pub fn of(
        session: Option<&SessionId>,
        calls: &'c Calls,
        submissions: &Submissions,
        damaged_files: u64,
    ) -> Prompts<'c> {
        let mut in_range: BTreeSet<&PromptRef> = BTreeSet::new();
        for submitted in &submissions.0 {
            if session.is_none_or(|session| submitted.session() == session) {
                in_range.insert(submitted);
            }
        }

        let mut first_calls: BTreeMap<PromptRef, Option<Timestamp>> = BTreeMap::new();
        let mut outside: BTreeMap<OutsidePrompt, u64> = BTreeMap::new();
        for reason in OutsidePrompt::ALL {
            outside.insert(reason, 0);
        }
        for call in calls.iter() {
            match PromptRef::of_call(call) {
                Some(name) => {
                    let at = match call.occurred_at() {
                        Measured::Present(time) => Some(*time),
                        Measured::Absent(_) => None,
                    };
                    let earliest = first_calls.entry(name).or_insert(None);
                    *earliest = [*earliest, at].into_iter().flatten().min();
                }
                None => {
                    let reason = OutsidePrompt::of(call.observed_by());
                    let counted = outside.entry(reason).or_insert(0);
                    *counted = counted.saturating_add(1);
                }
            }
        }

        let mut groups: Vec<PromptGroup> = Vec::new();
        for (prompt, first_call_at) in first_calls {
            let submitted = if in_range.contains(&prompt) {
                Submitted::Seen
            } else {
                Submitted::NotSeen
            };
            groups.push(PromptGroup {
                prompt,
                submitted,
                first_call_at,
            });
        }
        groups.sort_by(|a, b| a.order().cmp(&b.order()));
        let mut index: BTreeMap<PromptRef, usize> = BTreeMap::new();
        for (place, group) in groups.iter().enumerate() {
            index.insert(group.prompt.clone(), place);
        }

        let seen_without_calls = if in_range.is_empty() {
            SeenWithoutCalls::NotObserved { damaged_files }
        } else {
            let mut prompts = Vec::new();
            for submitted in &in_range {
                if !index.contains_key(*submitted) {
                    prompts.push((*submitted).clone());
                }
            }
            SeenWithoutCalls::Observed {
                prompts,
                damaged_files,
            }
        };
        let submissions_in_range = u64::try_from(in_range.len()).unwrap_or(u64::MAX);

        Prompts {
            calls,
            groups,
            index,
            outside,
            seen_without_calls,
            submissions_in_range,
        }
    }

    /// The sums of the calls this was made of, each put in its prompt or outside
    /// every prompt (REQ-3).
    ///
    /// This is the one way to split by prompt: the calls are the ones
    /// [`Prompts::of`] placed, so every call is in one part and the parts add up
    /// to the whole in every figure, whatever `pricing` is, and the calls of the
    /// part [`PromptSlot::Outside`] are those [`Prompts::outside`] counts.
    ///
    /// # Errors
    ///
    /// The errors of [`Totals::split_calls`], for the same calls and the same
    /// pricing.
    pub fn split(&self, pricing: &Pricing<'_>) -> Result<CallSplit<PromptSlot<'_>>, TotalsError> {
        Totals::split_calls(self.calls, pricing, |call| self.slot(call))
    }

    /// The place of `call`, a call of the calls this holds: its prompt, or outside
    /// every prompt. It is asked of no other call, so a prompt a call names is
    /// always a group here.
    fn slot(&self, call: &Call) -> PromptSlot<'_> {
        match PromptRef::of_call(call) {
            Some(name) => match self.index.get_key_value(&name) {
                Some((placed, _)) => PromptSlot::In(placed),
                None => PromptSlot::Outside,
            },
            None => PromptSlot::Outside,
        }
    }

    /// The prompts with a call in range, ordered by session id as text, then
    /// first call time (groups with no time last), then prompt id as text. Time
    /// orders; it places nothing.
    pub fn groups(&self) -> impl ExactSizeIterator<Item = &PromptGroup> {
        self.groups.iter()
    }

    /// The calls outside every prompt, counted per reason; every reason is
    /// present, 0 included.
    pub fn outside(&self) -> &BTreeMap<OutsidePrompt, u64> {
        &self.outside
    }

    /// The prompts whose submission was seen and which have no call in range, or
    /// that this is not observed.
    pub fn seen_without_calls(&self) -> &SeenWithoutCalls {
        &self.seen_without_calls
    }

    /// How many readable submissions are in range.
    pub fn submissions_in_range(&self) -> u64 {
        self.submissions_in_range
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::kind::EventKind;
    use crate::domain::measured::AbsentReason;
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

    fn prompts_of<'c>(calls: &'c Calls, submissions: &Submissions) -> Prompts<'c> {
        Prompts::of(None, calls, submissions, 0)
    }

    fn call_of<'a>(calls: &'a Calls, request_id: &str) -> &'a Call {
        calls
            .iter()
            .find(|call| call.request_id().as_str() == request_id)
            .expect("a call of that request id")
    }

    /// The slot of the call of `request_id`, asked inside the module: the call is
    /// one `prompts` holds, which is the only kind of call a slot is asked of.
    fn slot_of<'a>(prompts: &'a Prompts<'_>, calls: &Calls, request_id: &str) -> PromptSlot<'a> {
        prompts.slot(call_of(calls, request_id))
    }

    /// The spec with no time.
    fn untimed(mut spec: FactSpec) -> FactSpec {
        spec.occurred_at = Measured::Absent(AbsentReason::NotCarried);
        spec
    }

    /// The groups' prompts, as (session, prompt id) text, in the order given.
    fn order_of(prompts: &Prompts<'_>) -> Vec<(String, String)> {
        let mut order = Vec::new();
        for group in prompts.groups() {
            order.push((
                group.prompt().session().as_str().to_owned(),
                group.prompt().prompt().as_str().to_owned(),
            ));
        }
        order
    }

    fn pair(session_text: &str, prompt_text: &str) -> (String, String) {
        (session_text.to_owned(), prompt_text.to_owned())
    }

    /// The first call time of the group of that prompt, in nanoseconds.
    fn first_call_of(prompts: &Prompts<'_>, session_text: &str, prompt_text: &str) -> Option<i64> {
        let wanted = named(session_text, prompt_text);
        let group = prompts
            .groups()
            .find(|group| group.prompt() == &wanted)
            .expect("a group of that prompt");
        group.first_call_at().map(|time| time.as_unix_nanos())
    }

    fn submitted_of(prompts: &Prompts<'_>) -> Vec<Submitted> {
        prompts.groups().map(PromptGroup::submitted).collect()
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
        let prompts = prompts_of(&calls, &submissions_of(&[]));
        let event = OutsidePrompt::EventCarriedNone;
        let transcript = OutsidePrompt::TranscriptCarriedNone;
        let both = OutsidePrompt::EventCarriedNoneTranscriptNotRead;

        let outside = PromptSlot::Outside;
        assert_eq!(slot_of(&prompts, &calls, "r-e"), outside);
        assert_eq!(slot_of(&prompts, &calls, "r-t"), outside);
        assert_eq!(slot_of(&prompts, &calls, "r-b"), outside);
        assert_eq!(prompts.groups().len(), 0);
        let counted = prompts.outside();
        assert_eq!(counted.len(), 3);
        assert_eq!(counted[&event], 1);
        assert_eq!(counted[&transcript], 1);
        assert_eq!(counted[&both], 1);

        // A reason no call has is present, counted 0.
        let only_event = calls_of(&[FactSpec::event("r1").no_prompt()]);
        let only = prompts_of(&only_event, &submissions_of(&[]));
        let counted = only.outside();
        assert_eq!(counted.len(), 3);
        assert_eq!(counted[&event], 1);
        assert_eq!(counted[&transcript], 0);
        assert_eq!(counted[&both], 0);
    }

    #[test]
    fn a_transcript_only_call_is_outside_when_the_first_transcript_in_canonical_order_carried_no_prompt_id()
     {
        // "m1" sorts first though it is given second: the rule of calls reads it,
        // and the prompt the other copy carries is not read.
        let calls = calls_of(&[
            FactSpec::transcript("m2", "r1").prompt("p-second"),
            FactSpec::transcript("m1", "r1").no_prompt(),
        ]);
        let prompts = prompts_of(&calls, &submissions_of(&[("s1", "p-second")]));

        assert_eq!(slot_of(&prompts, &calls, "r1"), PromptSlot::Outside);
        assert_eq!(prompts.groups().len(), 0);
        let counted = prompts.outside();
        assert_eq!(counted[&OutsidePrompt::TranscriptCarriedNone], 1);
        let seen = prompts.seen_without_calls();
        assert_eq!(seen, &observed(&[("s1", "p-second")], 0));
    }

    #[test]
    fn a_call_whose_event_has_no_prompt_id_is_outside_even_when_its_transcript_has_one() {
        let calls = calls_of(&[
            FactSpec::event("r1").no_prompt(),
            FactSpec::transcript("m1", "r1").prompt("p-transcript"),
        ]);
        let prompts = prompts_of(&calls, &submissions_of(&[]));

        assert_eq!(slot_of(&prompts, &calls, "r1"), PromptSlot::Outside);
        assert_eq!(prompts.groups().len(), 0);
        let counted = prompts.outside();
        let both = OutsidePrompt::EventCarriedNoneTranscriptNotRead;
        assert_eq!(counted[&both], 1);
        assert_eq!(counted[&OutsidePrompt::EventCarriedNone], 0);
    }

    #[test]
    fn a_prompt_with_calls_and_no_submission_is_a_group_whose_submission_was_not_seen() {
        let calls = calls_of(&[
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p1"),
            FactSpec::event("r3").prompt("p2"),
        ]);
        let prompts = prompts_of(&calls, &submissions_of(&[("s1", "p2")]));

        let expected = [pair("s1", "p1"), pair("s1", "p2")];
        assert_eq!(order_of(&prompts), expected);
        let told = [Submitted::NotSeen, Submitted::Seen];
        assert_eq!(submitted_of(&prompts), told);
        let of_p1 = named("s1", "p1");
        assert_eq!(slot_of(&prompts, &calls, "r1"), PromptSlot::In(&of_p1));
        assert_eq!(slot_of(&prompts, &calls, "r2"), PromptSlot::In(&of_p1));
    }

    #[test]
    fn two_submissions_of_one_name_are_the_same() {
        let first = PromptSubmission::new(named("s1", "p1"));
        let again = PromptSubmission::new(named("s1", "p1"));

        assert_eq!(first.compare(&again), Comparison::Same);
        assert_eq!(again.compare(&first), Comparison::Same);
        // Kept together they are one.
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);
        let kept = Submissions::new([first, again]);
        assert_eq!(prompts_of(&calls, &kept).submissions_in_range(), 1);
    }

    #[test]
    fn a_resumed_session_gives_a_group_for_each_prompt() {
        let calls = calls_of(&[
            FactSpec::event("r1").prompt("p1").at(100),
            FactSpec::event("r2").prompt("p2").at(900),
        ]);
        let prompts = prompts_of(&calls, &submissions_of(&[("s1", "p1"), ("s1", "p2")]));

        let expected = [pair("s1", "p1"), pair("s1", "p2")];
        assert_eq!(order_of(&prompts), expected);
        let told = [Submitted::Seen, Submitted::Seen];
        assert_eq!(submitted_of(&prompts), told);
        let (first, second) = (named("s1", "p1"), named("s1", "p2"));
        assert_eq!(slot_of(&prompts, &calls, "r1"), PromptSlot::In(&first));
        assert_eq!(slot_of(&prompts, &calls, "r2"), PromptSlot::In(&second));
    }

    #[test]
    fn a_submission_with_no_call_is_listed_and_is_no_group() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);
        let prompts = prompts_of(&calls, &submissions_of(&[("s1", "p1"), ("s1", "p2")]));

        let expected = [pair("s1", "p1")];
        assert_eq!(order_of(&prompts), expected);
        assert_eq!(prompts.submissions_in_range(), 2);
        let seen = prompts.seen_without_calls();
        assert_eq!(seen, &observed(&[("s1", "p2")], 0));

        // Observed with none listed is not the same as not observed.
        let answered = prompts_of(&calls, &submissions_of(&[("s1", "p1")]));
        let seen = answered.seen_without_calls();
        assert_eq!(seen, &observed(&[], 0));
    }

    #[test]
    fn with_no_submission_in_range_prompts_without_calls_are_not_observed() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);
        let prompts = Prompts::of(None, &calls, &submissions_of(&[]), 3);

        let seen = prompts.seen_without_calls();
        assert_eq!(seen, &not_observed(3));
        assert_eq!(prompts.submissions_in_range(), 0);
        let told = [Submitted::NotSeen];
        assert_eq!(submitted_of(&prompts), told);
    }

    #[test]
    fn a_prompt_is_named_by_its_session_and_its_prompt_id_together() {
        let calls = calls_of(&[
            FactSpec::event("r1").session("s1").prompt("p1"),
            FactSpec::event("r2").session("s2").prompt("p1"),
        ]);
        let prompts = prompts_of(&calls, &submissions_of(&[("s1", "p1")]));

        assert_ne!(named("s1", "p1"), named("s2", "p1"));
        let expected = [pair("s1", "p1"), pair("s2", "p1")];
        assert_eq!(order_of(&prompts), expected);
        let told = [Submitted::Seen, Submitted::NotSeen];
        assert_eq!(submitted_of(&prompts), told);
        let (of_s1, of_s2) = (named("s1", "p1"), named("s2", "p1"));
        assert_eq!(slot_of(&prompts, &calls, "r1"), PromptSlot::In(&of_s1));
        assert_eq!(slot_of(&prompts, &calls, "r2"), PromptSlot::In(&of_s2));

        // The submission of that prompt id in a third session is neither's.
        let other = prompts_of(&calls, &submissions_of(&[("s3", "p1")]));
        let told = [Submitted::NotSeen, Submitted::NotSeen];
        assert_eq!(submitted_of(&other), told);
    }

    #[test]
    fn submissions_of_other_sessions_are_not_listed_under_one_session() {
        let submissions = submissions_of(&[("s1", "p1"), ("s2", "p2"), ("s2", "p3")]);
        let of_s1 = calls_of(&[FactSpec::event("r1").session("s1").prompt("p1")]);

        let narrowed = Prompts::of(Some(&session("s1")), &of_s1, &submissions, 2);
        assert_eq!(narrowed.submissions_in_range(), 1);
        let seen = narrowed.seen_without_calls();
        assert_eq!(seen, &observed(&[], 2));

        let whole = Prompts::of(None, &of_s1, &submissions, 2);
        assert_eq!(whole.submissions_in_range(), 3);
        let seen = whole.seen_without_calls();
        assert_eq!(seen, &observed(&[("s2", "p2"), ("s2", "p3")], 2));

        // A session none of whose submissions is kept has nothing observed,
        // though the ledger holds the submissions of others.
        let none = Prompts::of(Some(&session("s9")), &of_s1, &submissions, 2);
        assert_eq!(none.submissions_in_range(), 0);
        let seen = none.seen_without_calls();
        assert_eq!(seen, &not_observed(2));
    }

    #[test]
    fn groups_are_ordered_by_session_then_first_call_then_prompt_id() {
        let calls = calls_of(&[
            FactSpec::event("r1").session("s2").prompt("p-a").at(100),
            FactSpec::event("r2").session("s1").prompt("p-z").at(500),
            FactSpec::event("r3").session("s1").prompt("p-b").at(500),
            FactSpec::event("r4").session("s1").prompt("p-m").at(200),
            untimed(FactSpec::event("r5").session("s1").prompt("p-none")),
            FactSpec::event("r6").session("s10").prompt("p-x").at(1),
            // A group takes the earliest time its calls carry, whichever call
            // comes first by request id, and ignores a call with none.
            FactSpec::event("r7").session("s1").prompt("p-l").at(900),
            FactSpec::event("r8").session("s1").prompt("p-l").at(300),
            untimed(FactSpec::event("r9").session("s1").prompt("p-l")),
        ]);
        let prompts = prompts_of(&calls, &submissions_of(&[]));

        // Session ids order as text, "s1" before "s10" before "s2"; in a session
        // by the first call, a group with no time last; at one time by prompt id.
        let expected = [
            pair("s1", "p-m"),
            pair("s1", "p-l"),
            pair("s1", "p-b"),
            pair("s1", "p-z"),
            pair("s1", "p-none"),
            pair("s10", "p-x"),
            pair("s2", "p-a"),
        ];
        assert_eq!(order_of(&prompts), expected);
        assert_eq!(first_call_of(&prompts, "s1", "p-l"), Some(300));
        assert_eq!(first_call_of(&prompts, "s1", "p-none"), None);
        assert_eq!(first_call_of(&prompts, "s1", "p-m"), Some(200));
    }

    #[test]
    fn a_damaged_count_is_carried_by_both_states_of_seen_without_calls() {
        let calls = calls_of(&[FactSpec::event("r1").prompt("p1")]);

        let none_readable = Prompts::of(None, &calls, &submissions_of(&[]), 4);
        let seen = none_readable.seen_without_calls();
        assert_eq!(seen, &not_observed(4));

        let one = submissions_of(&[("s1", "p2")]);
        let some_readable = Prompts::of(None, &calls, &one, 4);
        let seen = some_readable.seen_without_calls();
        assert_eq!(seen, &observed(&[("s1", "p2")], 4));

        let none_damaged = Prompts::of(None, &calls, &one, 0);
        let seen = none_damaged.seen_without_calls();
        assert_eq!(seen, &observed(&[("s1", "p2")], 0));
    }
}
