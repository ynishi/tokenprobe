//! Where each commit of a range stands on the axis of work: the commits a link
//! account settles as linked, placed by the tool calls that made them, and the
//! commits a work placement names with no link (REQ-45, REQ-46, REQ-57;
//! ADR-111, ADR-114, ADR-143, ADR-145).
//!
//! ```text
//! CommitPlaces::of(&LinkAccount, &PlaceFacts)
//!   each commit of the account, settled Linked(made)
//!     Makers::of(made) ─> PlaceFacts::place_of_linked_commit(commit, makers)
//!                                            -> PlacedCommit::Linked
//!   each commit a placement names that is not one of those
//!     PlaceFacts::own_place(commit)  Some    -> PlacedCommit::Placed
//!                                    None    -> not listed
//! ```
//!
//! Nothing here judges a commit: it is made, by whom, and in which piece of
//! work, each with its evidence. What a commit is worth is for the reader.
//!
//! Invariants:
//!
//! - A commit is listed once: as linked when the account settles it so, and by
//!   its own placement only when it is not.
//! - Every placement that holds is read, an estimate's among them, and the tie
//!   of each place says which it is (REQ-46).
//! - A commit settled as not linked and placed by nothing is not listed.
//!
//! Nothing here fails.

use std::collections::BTreeSet;

use crate::domain::commit::CommitHash;
use crate::domain::link::correction::Settles;
use crate::domain::link::evidence::Strength;
use crate::domain::link::links::Makers;
use crate::domain::link_account::LinkAccount;
use crate::domain::place::{CommitWork, LinkedPlace, OwnPlace, PlaceFacts};

/// A commit and its place on the axis of work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacedCommit<'a> {
    /// A linked commit.
    Linked {
        /// The commit.
        commit: &'a CommitHash,
        /// The strength of its link.
        link: Strength,
        /// The tool calls that made it ([`Makers::of`]).
        makers: Makers<'a>,
        /// Its place ([`PlaceFacts::place_of_linked_commit`]).
        place: LinkedPlace<'a>,
    },
    /// A commit no link places, by its own placements (ADR-114).
    Placed {
        /// The commit.
        commit: &'a CommitHash,
        /// Its own place.
        place: OwnPlace<'a>,
    },
}

impl<'a> PlacedCommit<'a> {
    /// The commit.
    pub fn commit(&self) -> &'a CommitHash {
        match self {
            PlacedCommit::Linked { commit, .. } | PlacedCommit::Placed { commit, .. } => commit,
        }
    }

    /// Where it stands.
    pub fn work(&self) -> CommitWork<'a> {
        match self {
            PlacedCommit::Linked { place, .. } => place.work(),
            PlacedCommit::Placed { place, .. } => place.work(),
        }
    }
}

/// Each commit a link account settles as linked, in the order of the account's
/// commits, then each commit a placement names with no link, in the order of
/// the commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitPlaces<'a>(Vec<PlacedCommit<'a>>);

impl<'a> CommitPlaces<'a> {
    /// The commits of `account` and of the placements of `places`, each placed
    /// by `places`.
    pub fn of(account: &'a LinkAccount, places: &'a PlaceFacts) -> Self {
        let mut linked = BTreeSet::new();
        let mut placed = Vec::new();
        for judged in account.commits() {
            let commit = judged.commit();
            if let Settles::Linked(made) = judged.settled().settles() {
                linked.insert(commit);
                let makers = Makers::of(&made);
                let place = places.place_of_linked_commit(commit, &makers);
                placed.push(PlacedCommit::Linked {
                    commit,
                    link: made.strength(),
                    makers,
                    place,
                });
            }
        }
        placed.extend(
            places
                .placed_commits()
                .filter(|commit| !linked.contains(*commit))
                .filter_map(|commit| {
                    places
                        .own_place(commit)
                        .map(|place| PlacedCommit::Placed { commit, place })
                }),
        );
        Self(placed)
    }

    /// Each commit with its place, in the order of [`CommitPlaces`].
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &PlacedCommit<'a>> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::call::{Calls, Received};
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::ids::{AgentId, MethodId, PromptId, SessionId, WriterName};
    use crate::domain::instruction::{Answers, CallInstructions};
    use crate::domain::kind::EventKind;
    use crate::domain::link::correction::{
        Correction, CorrectionKey, Corrections, KeptCorrection, Says,
    };
    use crate::domain::link::links::fixtures::{
        adding, gained, identified, kept_sightings, seen, seen_agent, session, spans, succeeded,
        tool, unidentified,
    };
    use crate::domain::link::sighting::{CallEnd, CallKey, CallSpan, SightingContent};
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{Parent, SeenPlace};
    use crate::domain::place::{Beside, CallOutside, CommitOutside, CommitReason, LinkedDecided};
    use crate::domain::placement::{
        Basis as PlacementBasis, Grounds, KeptPlacement, Placement, PlacementContent, PlacementKey,
        PlacementSays, PlacementSubject, Placements,
    };
    use crate::domain::prompt::{PromptRef, PromptSubmission, Submissions};
    use crate::domain::tie::{
        CarriedPrompt, Kept, RunStarts, StartedBy, TiedCall, ToolCallRecords, ToolCallTie,
        ToolUseRun, TranscriptToolUse,
    };
    use crate::domain::time::Timestamp;
    use crate::domain::uncounted::Damaged;
    use crate::domain::work::{
        OutsideWork, PromptStamp, StampSource, Stamped, Stamps, Tie, WorkId,
    };

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn prompt(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid")
    }

    fn key(id: &str) -> CallKey {
        CallKey::new(session("s1"), tool(id))
    }

    /// The facts a test places tool calls and calls with, all of session s1:
    /// prompts stamped with work, the hook's ties of the main run's tool
    /// calls, the tool uses of a subagent's file, the starts of subagents'
    /// runs and the work placements of prompts.
    #[derive(Clone, Default)]
    struct Facts {
        stamps: Vec<(&'static str, &'static str)>,
        ties: Vec<ToolCallTie>,
        uses: Vec<TranscriptToolUse>,
        starts: Vec<((SessionId, AgentId), StartedBy)>,
        placements: Vec<KeptPlacement>,
        /// Subjects under whose name a file could not be read.
        unread: BTreeSet<PlacementSubject>,
    }

    impl Facts {
        /// Prompt `prompt_text` is stamped with `work_text`.
        fn stamp(mut self, prompt_text: &'static str, work_text: &'static str) -> Self {
            self.stamps.push((prompt_text, work_text));
            self
        }

        /// The tool call `id` of the main run, made in `prompt_text`, by the
        /// hook's tie.
        fn tool_call(mut self, id: &str, tool_kind: TiedCall, prompt_text: &str) -> Self {
            self.ties.push(ToolCallTie::new(
                key(id),
                SeenPlace::Main,
                tool_kind,
                CarriedPrompt::Carried(prompt(prompt_text)),
            ));
            self
        }

        /// A Bash tool call `id` of the main run, made in `prompt_text`.
        fn bash(self, id: &str, prompt_text: &str) -> Self {
            self.tool_call(id, TiedCall::Bash, prompt_text)
        }

        /// The run of `run` was started by the main run's tool call `by`, made
        /// in `prompt_text`.
        fn started(mut self, run: &str, by: &str, prompt_text: &str) -> Self {
            self.starts.push((
                (session("s1"), agent(run)),
                StartedBy::ToolCall {
                    tool_call: tool(by),
                    parent: Parent::Main,
                },
            ));
            self.tool_call(by, TiedCall::SubagentStart, prompt_text)
        }

        /// A Bash tool call `id` in the file of `run`, on a line that answers
        /// the run's opening instruction.
        fn agent_bash(mut self, id: &str, run: &str) -> Self {
            self.uses.push(TranscriptToolUse::new(
                key(id),
                TiedCall::Bash,
                ToolUseRun::Agent {
                    agent: agent(run),
                    answers: Answers::Opening,
                },
            ));
            self
        }

        /// A placement of basis estimate puts prompt `prompt_text` in
        /// `work_text`.
        fn estimate(self, prompt_text: &str, work_text: &str) -> Self {
            self.placed(
                prompt_text,
                PlacementSays::Work(work(work_text)),
                PlacementBasis::Estimate,
            )
        }

        /// A placement of `basis` says `says` of prompt `prompt_text`, after
        /// the last one of that prompt; an estimate names a method, the
        /// others none.
        fn placed(self, prompt_text: &str, says: PlacementSays, basis: PlacementBasis) -> Self {
            let subject =
                PlacementSubject::Prompt(PromptRef::new(session("s1"), prompt(prompt_text)));
            self.placed_subject(subject, says, basis)
        }

        /// A placement of `basis` says `says` of commit `byte` (ADR-114),
        /// after the last one of that commit.
        fn commit_placed(self, byte: u8, says: PlacementSays, basis: PlacementBasis) -> Self {
            self.placed_subject(PlacementSubject::Commit(commit(byte)), says, basis)
        }

        /// A file under the name of commit `byte` could not be read.
        fn commit_unread(mut self, byte: u8) -> Self {
            self.unread.insert(PlacementSubject::Commit(commit(byte)));
            self
        }

        fn placed_subject(
            mut self,
            subject: PlacementSubject,
            says: PlacementSays,
            basis: PlacementBasis,
        ) -> Self {
            let number = u8::try_from(self.placements.len() + 1).expect("few placements");
            let method = match basis {
                PlacementBasis::Estimate => Some(MethodId::try_from("window/1").expect("valid")),
                PlacementBasis::Stated | PlacementBasis::Test => None,
            };
            let after = self
                .placements
                .iter()
                .rev()
                .find(|kept| kept.placement().subject() == &subject)
                .map(|kept| *kept.key());
            let content = PlacementContent::new(
                subject,
                says,
                Grounds::of(basis, method).expect("an estimate names its method"),
                WriterName::try_from("reader").expect("valid"),
            );
            self.placements.push(KeptPlacement::new(
                PlacementKey::from_sha256(&[number; 32]),
                Placement::new(
                    content,
                    after,
                    None,
                    None,
                    Timestamp::from_unix_nanos(1_000),
                    None,
                ),
            ));
            self
        }

        fn build(self) -> PlaceFacts {
            let prompts = || {
                self.stamps
                    .iter()
                    .map(|(p, _)| PromptRef::new(session("s1"), prompt(p)))
            };
            let stamps = Stamps::new(self.stamps.iter().map(|(p, w)| {
                PromptStamp::new(
                    PromptRef::new(session("s1"), prompt(p)),
                    Stamped::work(work(w), BTreeSet::from([StampSource::Variable]))
                        .expect("a source"),
                )
            }));
            let submissions = Submissions::new(prompts().map(PromptSubmission::new));
            PlaceFacts::new(
                submissions,
                stamps,
                ToolCallRecords::new(
                    self.ties,
                    Vec::<ToolCallTie>::new(),
                    self.uses,
                    Vec::<TranscriptToolUse>::new(),
                ),
                RunStarts::new(Kept::new(self.starts, Vec::<(SessionId, AgentId)>::new())),
                CallInstructions::default(),
                Placements::new(self.placements, self.unread),
                crate::domain::place::ToolMarks::default(),
                Damaged::default(),
            )
        }
    }

    /// The calls of session s1, each made of a spec.
    fn calls_of(specs: Vec<FactSpec>) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| EventKind::NotStated));
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    /// Calls of the main run of s1: r1 in prompt p1, r2 in p2, and r3 in p9,
    /// a prompt no hook saw.
    fn main_calls() -> Calls {
        calls_of(vec![
            FactSpec::event("r1").prompt("p1"),
            FactSpec::event("r2").prompt("p2"),
            FactSpec::event("r3").prompt("p9"),
        ])
    }

    /// Prompt p1 is in work A and p2 in work B.
    fn two_works() -> Facts {
        Facts::default().stamp("p1", "A").stamp("p2", "B")
    }

    /// A call of `id`, made in the main run of s1, whose output printed commit
    /// `byte` and whose span added it to journal 1: a record.
    fn recorded(id: &str, byte: u8) -> SightingContent {
        identified(
            &seen("s1"),
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    /// As [`recorded`], the entry added to journal `journal`: two calls that
    /// both made a commit add it in different journals, so their spans hold
    /// no entry in common (ADR-61).
    fn recorded_in(id: &str, byte: u8, journal: u8) -> SightingContent {
        identified(
            &seen("s1"),
            id,
            succeeded(&[byte]),
            CallSpan::Journals(spans(vec![(journal, gained(vec![made(Some(2), byte)]))])),
        )
    }

    /// A call of `id` that printed commit `byte` and added nothing: `git log`.
    fn printed_only(id: &str, byte: u8) -> SightingContent {
        identified(&seen("s1"), id, succeeded(&[byte]), adding(vec![]))
    }

    /// A call of `id` that printed nothing and whose span added commit `byte`
    /// to journal `journal`: an estimate.
    fn added_only(id: &str, byte: u8, journal: u8) -> SightingContent {
        identified(
            &seen("s1"),
            id,
            succeeded(&[]),
            CallSpan::Journals(spans(vec![(journal, gained(vec![made(Some(2), byte)]))])),
        )
    }

    /// The link account and the place facts the places of commits are read from.
    struct World {
        account: LinkAccount,
        places: PlaceFacts,
    }

    impl World {
        fn new(contents: Vec<SightingContent>, facts: Facts) -> Self {
            Self::corrected(contents, &Corrections::default(), facts)
        }

        fn corrected(
            contents: Vec<SightingContent>,
            corrections: &Corrections,
            facts: Facts,
        ) -> Self {
            Self {
                account: LinkAccount::of(
                    main_calls(),
                    &kept_sightings(contents),
                    corrections,
                    None,
                ),
                places: facts.build(),
            }
        }

        fn commits(&self) -> CommitPlaces<'_> {
            CommitPlaces::of(&self.account, &self.places)
        }
    }

    /// Commit `byte`, when it is listed.
    fn find<'o, 'a>(commits: &'o CommitPlaces<'a>, byte: u8) -> Option<&'o PlacedCommit<'a>> {
        commits
            .iter()
            .find(|placed| placed.commit() == &commit(byte))
    }

    /// Where commit `byte` stands.
    fn work_of<'a>(commits: &CommitPlaces<'a>, byte: u8) -> CommitWork<'a> {
        find(commits, byte).expect("listed").work()
    }

    /// The strength of the link of commit `byte`, its makers and its place.
    fn linked<'o, 'a>(
        commits: &'o CommitPlaces<'a>,
        byte: u8,
    ) -> (Strength, &'o Makers<'a>, &'o LinkedPlace<'a>) {
        match find(commits, byte) {
            Some(PlacedCommit::Linked {
                link,
                makers,
                place,
                ..
            }) => (*link, makers, place),
            other => panic!("a linked commit: {other:?}"),
        }
    }

    /// The ids of the tool calls that made commit `byte`, in the order of the
    /// sightings.
    fn made_by(commits: &CommitPlaces<'_>, byte: u8) -> Vec<String> {
        let (_, _, place) = linked(commits, byte);
        place
            .makers()
            .iter()
            .map(|maker| maker.maker().key().call().as_str().to_owned())
            .collect()
    }

    /// In the work, by a record.
    fn by_record(work: &WorkId) -> CommitWork<'_> {
        CommitWork::In {
            work,
            tie: Tie::Record,
        }
    }

    /// In the work, by an estimate.
    fn by_estimate(work: &WorkId) -> CommitWork<'_> {
        CommitWork::In {
            work,
            tie: Tie::Estimate,
        }
    }

    /// A commit its makers put outside for `reason`, with no placement of its
    /// own that holds.
    fn outside_by_makers(reason: CommitOutside) -> CommitWork<'static> {
        CommitWork::Outside(CommitReason::Makers(reason))
    }

    /// The correction that says a run of session s2 made commit `byte`.
    fn made_in_s2(byte: u8) -> Corrections {
        Corrections::new(vec![KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            Correction::new(
                commit(byte),
                None,
                seen("s2"),
                Says::Made,
                Timestamp::from_unix_nanos(1),
            ),
        )])
        .expect("one chain")
    }

    #[test]
    fn a_commit_is_placed_by_the_call_that_made_it_and_not_by_a_later_call_that_printed_it() {
        let world = World::new(
            vec![recorded("t1", 3), printed_only("t2", 3)],
            two_works().bash("t1", "p1").bash("t2", "p2"),
        );
        let commits = world.commits();
        assert_eq!(work_of(&commits, 3), by_record(&work("A")));
        assert_eq!(made_by(&commits, 3), ["t1"]);
        assert_eq!(linked(&commits, 3).0, Strength::Record);
    }

    #[test]
    fn a_commit_a_failed_call_added_is_placed_by_it_and_not_split_by_a_call_that_printed_it() {
        let failed = identified(
            &seen("s1"),
            "t1",
            CallEnd::Failed,
            adding(vec![made(Some(2), 3)]),
        );
        let world = World::new(
            vec![failed, printed_only("t2", 3)],
            two_works().bash("t1", "p1").bash("t2", "p2"),
        );
        let commits = world.commits();
        assert_eq!(linked(&commits, 3).0, Strength::Estimate);
        assert_eq!(work_of(&commits, 3), by_record(&work("A")));
        assert_eq!(made_by(&commits, 3), ["t1"]);
    }

    #[test]
    fn a_commit_only_printed_has_no_maker_and_is_in_no_work() {
        let printed = [
            printed_only("t2", 3),
            unidentified(&seen("s1"), succeeded(&[3])),
        ];
        for content in printed {
            let world = World::new(vec![content], two_works().bash("t2", "p2"));
            let commits = world.commits();
            let (_, makers, place) = linked(&commits, 3);
            assert_eq!(makers, &Makers::NotInSpan);
            assert!(place.makers().is_empty());
            assert_eq!(
                work_of(&commits, 3),
                outside_by_makers(CommitOutside::MakerNotInSpan)
            );
        }
    }

    #[test]
    fn a_commit_a_correction_linked_is_outside_with_its_reason() {
        let world = World::corrected(
            vec![added_only("t1", 4, 1)],
            &made_in_s2(4),
            two_works().bash("t1", "p1"),
        );
        let commits = world.commits();
        assert_eq!(linked(&commits, 4).1, &Makers::Correction);
        assert_eq!(
            work_of(&commits, 4),
            outside_by_makers(CommitOutside::LinkedByCorrection)
        );
    }

    #[test]
    fn makers_placed_in_two_pieces_of_work_put_the_commit_outside() {
        let world = World::new(
            vec![added_only("t1", 3, 1), added_only("t2", 3, 2)],
            two_works().bash("t1", "p1").bash("t2", "p2"),
        );
        let commits = world.commits();
        assert_eq!(
            work_of(&commits, 3),
            outside_by_makers(CommitOutside::MakersDisagree)
        );
        assert_eq!(made_by(&commits, 3), ["t1", "t2"]);
    }

    /// Commit 5, made by the tool call t9 of agent a1.
    fn by_the_agent() -> SightingContent {
        identified(
            &seen_agent("s1", "a1"),
            "t9",
            succeeded(&[5]),
            adding(vec![made(Some(2), 5)]),
        )
    }

    #[test]
    fn a_maker_whose_tool_use_is_not_seen_puts_the_commit_outside_with_the_call_reason() {
        // The run of a1 was started from p1, and its file holds no tool use of
        // t9.
        let world = World::new(vec![by_the_agent()], two_works().started("a1", "t0", "p1"));
        assert_eq!(
            work_of(&world.commits(), 5),
            outside_by_makers(CommitOutside::Maker(CallOutside::RunStopped(
                crate::domain::place::RunStop::ToolCall(
                    crate::domain::place::ToolCallStop::NotSeen
                )
            )))
        );
    }

    #[test]
    fn a_subagent_commit_is_placed_in_the_work_of_the_instruction_its_run_answers() {
        let world = World::new(
            vec![by_the_agent()],
            two_works().started("a1", "t0", "p2").agent_bash("t9", "a1"),
        );
        assert_eq!(work_of(&world.commits(), 5), by_record(&work("B")));
    }

    #[test]
    fn a_placement_of_the_prompt_places_the_commit_and_its_basis_is_the_tie() {
        // p1 is stamped A, and a placement puts it in B.
        let to_b = || PlacementSays::Work(work("B"));
        let b = work("B");
        for (basis, expected) in [
            (PlacementBasis::Stated, by_record(&b)),
            (PlacementBasis::Estimate, by_estimate(&b)),
        ] {
            let world = World::new(
                vec![recorded("t1", 3)],
                two_works().bash("t1", "p1").placed("p1", to_b(), basis),
            );
            let commits = world.commits();
            assert_eq!(linked(&commits, 3).0, Strength::Record);
            assert_eq!(work_of(&commits, 3), expected);
        }
    }

    #[test]
    fn makers_by_record_and_by_estimate_in_one_work_tie_the_commit_by_estimate() {
        // t1 and t2 both added the commit in their span and printed it. p1 is
        // stamped A; an estimate puts p2 in A too.
        let world = World::new(
            vec![recorded("t1", 3), recorded_in("t2", 3, 2)],
            two_works()
                .bash("t1", "p1")
                .bash("t2", "p2")
                .estimate("p2", "A"),
        );
        let commits = world.commits();
        assert_eq!(made_by(&commits, 3), ["t1", "t2"]);
        assert_eq!(work_of(&commits, 3), by_estimate(&work("A")));
    }

    #[test]
    fn makers_outside_for_two_reasons_put_the_commit_outside_as_makers_disagree() {
        // t1 has no record of the prompt it was made in: its path stops. t2's
        // prompt is placed in no work by a stated placement.
        let world = World::new(
            vec![recorded("t1", 3), recorded_in("t2", 3, 2)],
            two_works().bash("t2", "p2").placed(
                "p2",
                PlacementSays::NoWork,
                PlacementBasis::Stated,
            ),
        );
        assert_eq!(
            work_of(&world.commits(), 3),
            outside_by_makers(CommitOutside::MakersDisagree)
        );
    }

    #[test]
    fn makers_placed_in_no_work_on_two_bases_disagree() {
        use PlacementBasis::{Estimate, Stated};
        // Both prompts are placed in no work: p1 by a stated placement, p2 by
        // the basis given. The same basis twice is one reason.
        for (basis, expected) in [
            (Estimate, CommitOutside::MakersDisagree),
            (
                Stated,
                CommitOutside::Maker(CallOutside::PlacedNone(Stated)),
            ),
        ] {
            let world = World::new(
                vec![recorded("t1", 3), recorded_in("t2", 3, 2)],
                two_works()
                    .bash("t1", "p1")
                    .bash("t2", "p2")
                    .placed("p1", PlacementSays::NoWork, Stated)
                    .placed("p2", PlacementSays::NoWork, basis),
            );
            assert_eq!(work_of(&world.commits(), 3), outside_by_makers(expected));
        }
    }

    #[test]
    fn a_commit_no_link_places_is_placed_by_its_own_last_placement() {
        use PlacementBasis::{Estimate, Stated};
        use PlacementSays::{NoWork, Withdraw};
        let (a, b) = (work("A"), work("B"));
        let to = |text: &str| PlacementSays::Work(work(text));
        let base = || two_works().bash("t1", "p1");
        // Commit 7 has no sighting and no link: only its placements say where
        // it stands (ADR-114).
        for (facts, expected) in [
            (
                base().commit_placed(7, to("B"), Stated),
                Some(by_record(&b)),
            ),
            (
                base().commit_placed(7, to("B"), Estimate),
                Some(by_estimate(&b)),
            ),
            // Two placements move it: the last holds, whatever its basis.
            (
                base()
                    .commit_placed(7, to("A"), Stated)
                    .commit_placed(7, to("B"), Estimate),
                Some(by_estimate(&b)),
            ),
            (
                base().commit_placed(7, NoWork, Stated),
                Some(CommitWork::Outside(CommitReason::PlacedNone(Stated))),
            ),
            (
                base().commit_unread(7),
                Some(CommitWork::Outside(CommitReason::PlacementBroken)),
            ),
            // A withdraw last: not listed.
            (
                base()
                    .commit_placed(7, to("B"), Stated)
                    .commit_placed(7, Withdraw, Stated),
                None,
            ),
        ] {
            let world = World::new(vec![recorded("t1", 3)], facts);
            let commits = world.commits();
            let seven = find(&commits, 7);
            assert_eq!(seven.map(PlacedCommit::work), expected);
            assert!(seven.is_none_or(|placed| matches!(placed, PlacedCommit::Placed { .. })));
            // The linked commit stays where its maker put it.
            assert_eq!(work_of(&commits, 3), by_record(&a));
        }
    }

    #[test]
    fn a_commit_its_makers_put_in_a_piece_of_work_stays_there_and_its_placement_is_told_beside() {
        use PlacementBasis::Stated;
        use PlacementSays::{NoWork, Withdraw};
        let a = work("A");
        let to = |text: &str| PlacementSays::Work(work(text));
        let base = || two_works().bash("t1", "p1");
        type Kind = fn(&Beside<'_>) -> bool;
        let nothing: Kind = |beside| matches!(beside, Beside::Nothing);
        let agrees: Kind = |beside| matches!(beside, Beside::Agrees(_));
        let differs: Kind = |beside| matches!(beside, Beside::Differs(_));
        let broken: Kind = |beside| matches!(beside, Beside::Broken(_));
        for (facts, beside_is) in [
            (base(), nothing),
            (
                base()
                    .commit_placed(3, to("B"), Stated)
                    .commit_placed(3, Withdraw, Stated),
                nothing,
            ),
            (base().commit_placed(3, to("A"), Stated), agrees),
            (base().commit_placed(3, to("B"), Stated), differs),
            (base().commit_placed(3, NoWork, Stated), differs),
            (base().commit_unread(3), broken),
        ] {
            let world = World::new(vec![recorded("t1", 3)], facts);
            let commits = world.commits();
            assert_eq!(work_of(&commits, 3), by_record(&a));
            match linked(&commits, 3).2.decided() {
                LinkedDecided::Makers { work, beside, .. } => {
                    assert_eq!(*work, &a);
                    assert!(beside_is(beside), "{beside:?}");
                }
                other => panic!("decided by its makers: {other:?}"),
            }
            // A linked commit is not listed again as one placed with no link.
            assert_eq!(commits.iter().len(), 1);
        }
    }

    #[test]
    fn a_commit_its_makers_put_outside_is_placed_by_its_own_placement_over_their_reason() {
        use PlacementBasis::{Estimate, Stated};
        use PlacementSays::{NoWork, Withdraw};
        let b = work("B");
        let to = |text: &str| PlacementSays::Work(work(text));
        // Each reason its makers put commit 3 outside for: the sightings, the
        // corrections, the tool calls of the place facts, and the reason.
        type Base = fn() -> Facts;
        let reasons: [(Vec<SightingContent>, Corrections, Base, CommitOutside); 4] = [
            (
                vec![added_only("t1", 3, 1)],
                made_in_s2(3),
                || two_works().bash("t1", "p1"),
                CommitOutside::LinkedByCorrection,
            ),
            (
                // t2 only printed it: its maker is not in a span.
                vec![printed_only("t2", 3)],
                Corrections::default(),
                || two_works().bash("t2", "p2"),
                CommitOutside::MakerNotInSpan,
            ),
            (
                // t1 in A and t2 in B both added it.
                vec![added_only("t1", 3, 1), added_only("t2", 3, 2)],
                Corrections::default(),
                || two_works().bash("t1", "p1").bash("t2", "p2"),
                CommitOutside::MakersDisagree,
            ),
            (
                // t1 made it in p9, which no hook saw.
                vec![recorded("t1", 3)],
                Corrections::default(),
                || two_works().bash("t1", "p9"),
                CommitOutside::Maker(CallOutside::Outside(OutsideWork::SubmissionNotSeen)),
            ),
        ];
        for (contents, corrections, base, over) in reasons {
            for (facts, expected, by_placement) in [
                (base(), outside_by_makers(over), false),
                (
                    base()
                        .commit_placed(3, to("B"), Stated)
                        .commit_placed(3, Withdraw, Stated),
                    outside_by_makers(over),
                    false,
                ),
                (
                    base().commit_placed(3, to("B"), Stated),
                    by_record(&b),
                    true,
                ),
                (
                    base().commit_placed(3, to("B"), Estimate),
                    by_estimate(&b),
                    true,
                ),
                (
                    base().commit_placed(3, NoWork, Stated),
                    CommitWork::Outside(CommitReason::PlacedNone(Stated)),
                    true,
                ),
                (
                    base().commit_unread(3),
                    CommitWork::Outside(CommitReason::PlacementBroken),
                    true,
                ),
            ] {
                let world = World::corrected(contents.clone(), &corrections, facts);
                let commits = world.commits();
                assert_eq!(work_of(&commits, 3), expected, "{over:?}");
                match linked(&commits, 3).2.decided() {
                    LinkedDecided::Placement { over: reason, .. } => {
                        assert!(by_placement, "{over:?}");
                        assert_eq!(*reason, over);
                    }
                    LinkedDecided::MakersOutside(reason) => {
                        assert!(!by_placement, "{over:?}");
                        assert_eq!(*reason, over);
                    }
                    LinkedDecided::Makers { .. } => panic!("its makers put it outside: {over:?}"),
                }
            }
        }
    }
}
