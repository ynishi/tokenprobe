//! The calls as they were sorted: one entry for each call of an account's range,
//! with the place it was given on each axis and the row that gave it, the kind
//! of its run and, from an account that judges outcomes, what became of its run:
//! its outcome part and the commits counted as linked to it (REQ-22, REQ-23,
//! REQ-26, REQ-31; ADR-88, ADR-91, TERM-26).
//!
//! ```text
//! SortedEntries::of(&ClassAccount, &PlaceFacts)
//!   the account's calls, in the order of Calls::iter (request id), each with
//!     Classified::placed(call)    its Classification (the places and the rows),
//!                                 the agent names it was read with, and the kind
//!                                 of its run
//!     work = PlaceFacts::place_of(call).work()    its place on the axis of work
//!     place() = PlaceFacts::place_of(call)        the path it was placed through
//!     outcome = ()
//! SortedEntries::of_outcomes(&ClassedOutcomes, &PlaceFacts)
//!   the calls of the range the outcomes chose, each with the same, and
//!     outcome = OutcomeAccount::outcome_of_call(call)     a RunOutcome: the
//!                                 commits of the run, and its part
//! ```
//!
//! Nothing is worked out here: every place, every kind of a run and every
//! outcome of a run is read from the value the account already holds, the one
//! that the totals of the same account are made from. A line therefore cannot
//! disagree with a total. The place on the axis of work is read from the one
//! place that says it ([`PlaceFacts::place_of`]), which `report --by work` sums.
//!
//! Invariants:
//!
//! - The entries of an account add up, place by place, to the totals of that
//!   account: the lines of each place on each axis (not observed included) are
//!   the calls of the figure of that place, and the lines of each part of the
//!   outcomes are the calls of that part. Each entry reads the same map the
//!   totals were split by (REQ-13), and the part of an entry is the part of the
//!   commits it names, or of no commits: it is read from one value.
//! - An entry is made from an account that holds the calls, so the entries of an
//!   account are of its calls and no other: [`SortedEntries`] cannot be made
//!   from calls and a classification put together by hand.
//! - An entry is not kept: it is worked out when asked for, over the account.

use std::collections::BTreeSet;

use crate::domain::call::{Call, Calls};
use crate::domain::classed::ClassedOutcomes;
use crate::domain::classify::{AgentName, ClassAccount, Classification, Classified, RunKind};
use crate::domain::outcome::RunOutcome;
use crate::domain::place::{CallPlace, PlaceFacts};
use crate::domain::work::CallWork;

/// One call as it was sorted (TERM-26). `O` is what the account it came from
/// adds: `()` from `classes`, what became of the run ([`RunOutcome`]) from
/// `outcomes --rules`.
#[derive(Debug, Clone, Copy)]
pub struct SortedEntry<'a, O> {
    call: &'a Call,
    agents: &'a BTreeSet<AgentName>,
    class: Classification,
    run_kind: RunKind,
    work: CallWork<'a>,
    facts: &'a PlaceFacts,
    outcome: O,
}

impl<'a, O: Copy> SortedEntry<'a, O> {
    /// The call, with what it carries.
    pub fn call(&self) -> &'a Call {
        self.call
    }

    /// The names of the agent the call's observations carry: none, one, or more
    /// when they do not agree.
    pub fn agents(&self) -> &'a BTreeSet<AgentName> {
        self.agents
    }

    /// The place it was given on each axis, with the row that gave it.
    pub fn class(&self) -> &Classification {
        &self.class
    }

    /// The kind of the call's run.
    pub fn run_kind(&self) -> RunKind {
        self.run_kind
    }

    /// Where the call stands on the axis of work.
    pub fn work(&self) -> CallWork<'a> {
        self.work
    }

    /// The path the call was placed through (ADR-109): the one
    /// [`PlaceFacts::place_of`] gives, whose [`CallPlace::work`] is
    /// [`Self::work`].
    pub fn place(&self) -> CallPlace<'a> {
        self.facts.place_of(self.call)
    }

    /// What the account adds: what became of the call's run, or nothing.
    pub fn outcome(&self) -> O {
        self.outcome
    }
}

/// The sorted entries of one account, in the order of [`Calls::iter`] (request
/// id).
#[derive(Debug, Clone)]
pub struct SortedEntries<'a, O> {
    entries: std::vec::IntoIter<SortedEntry<'a, O>>,
}

impl<'a, O: Copy> SortedEntries<'a, O> {
    /// The entries of `calls`, each read from `classified`, placed on the axis
    /// of work by `facts` and given what `outcome_of` says of it. A call
    /// `classified` was not made from has no entry; the accounts that call this
    /// pass the calls they made it from.
    fn read(
        calls: &'a Calls,
        classified: &'a Classified,
        facts: &'a PlaceFacts,
        outcome_of: impl Fn(&Call) -> O,
    ) -> Self {
        let entries: Vec<SortedEntry<'a, O>> = calls
            .iter()
            .filter_map(|call| {
                let (class, agents, run_kind) = classified.placed(call)?;
                Some(SortedEntry {
                    call,
                    agents,
                    class,
                    run_kind,
                    work: facts.place_of(call).work(),
                    facts,
                    outcome: outcome_of(call),
                })
            })
            .collect();
        SortedEntries {
            entries: entries.into_iter(),
        }
    }
}

impl<'a> SortedEntries<'a, ()> {
    /// The entries of the calls `classes` sorted, each placed on the axis of
    /// work by `facts`, the ledger's.
    pub fn of(account: &'a ClassAccount, facts: &'a PlaceFacts) -> Self {
        Self::read(account.calls(), account.classified(), facts, |_| ())
    }
}

impl<'a> SortedEntries<'a, RunOutcome<'a>> {
    /// The entries of the calls of the range the outcomes chose, each with what
    /// became of its run: the commits it is linked to and its outcome part; and
    /// each placed on the axis of work by `facts`, the ledger's.
    pub fn of_outcomes(account: &'a ClassedOutcomes, facts: &'a PlaceFacts) -> Self {
        let outcomes = account.outcomes();
        Self::read(
            outcomes.range_calls(),
            account.classified(),
            facts,
            |call| outcomes.outcome_of_call(call),
        )
    }
}

impl<'a, O: Copy> Iterator for SortedEntries<'a, O> {
    type Item = SortedEntry<'a, O>;

    fn next(&mut self) -> Option<Self::Item> {
        self.entries.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.entries.size_hint()
    }
}

impl<O: Copy> ExactSizeIterator for SortedEntries<'_, O> {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::classify::{
        AgentNames, Axis, ClassRules, Condition, ConditionParts, KindName, KindRule, KindSlot,
        RulesDigest, RulesId, RulesRef, RulesVersion, RunPlace, Share, ShareRule, ShareSlot,
    };
    use crate::domain::commit::CommitHash;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::instruction::CallInstructions;
    use crate::domain::kind::{EventKind, KindLabel};
    use crate::domain::label::{KeptLabel, LabelKey, LabelText, Labels, SessionLabel};
    use crate::domain::link::correction::Corrections;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{
        adding, agent_run as link_agent_run, identified, kept_sightings, ledger, seen, succeeded,
    };
    use crate::domain::link::sighting::{CallSpan, SightingContent};
    use crate::domain::link_account::UnlinkedRun;
    use crate::domain::measured::Measured;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{Fact, Parent, RunRef};
    use crate::domain::outcome::{
        self, Answer, Definition, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion,
        OutcomeAccount, OutcomePart, OutcomeState, Presence, RefName, RefTarget, Rule, Unit,
    };
    use crate::domain::placement::Placements;
    use crate::domain::price::{Pricing, TableDate};
    use crate::domain::prompt::Submissions;
    use crate::domain::tie::{RunStarts, ToolCallRecords};
    use crate::domain::time::Timestamp;
    use crate::domain::tokens::TokenCounts;
    use crate::domain::totals::ScopeView;
    use crate::domain::uncounted::Damaged;
    use crate::domain::work::Stamps;

    /// What a place adds up to: the calls, the tokens of those that have any,
    /// how many had tokens and how many had none.
    #[derive(Debug, PartialEq, Eq)]
    struct Sum {
        calls: u64,
        tokens: TokenCounts,
        counted: u64,
        absent: u64,
    }

    fn zero() -> Sum {
        Sum {
            calls: 0,
            tokens: TokenCounts::new(0, 0, 0, 0),
            counted: 0,
            absent: 0,
        }
    }

    /// The sum of the calls of `entries`, as the totals sum them.
    fn sum_of<'a, O: Copy + 'a>(entries: impl Iterator<Item = SortedEntry<'a, O>>) -> Sum {
        let mut sum = zero();
        for entry in entries {
            sum.calls += 1;
            match entry.call().tokens() {
                Measured::Present(tokens) => {
                    sum.tokens = sum.tokens.checked_add(tokens).expect("fits");
                    sum.counted += 1;
                }
                Measured::Absent(_) => sum.absent += 1,
            }
        }
        sum
    }

    /// The same sum, as an account's totals give it for one place.
    fn figure_of(view: ScopeView<'_>) -> Sum {
        let figure = view.totals().tokens();
        Sum {
            calls: view.totals().calls(),
            tokens: *figure.value(),
            counted: figure.counted(),
            absent: figure.absent(),
        }
    }

    /// The facts of a ledger with no submission, no stamp and no record of a
    /// run.
    fn no_stamps() -> PlaceFacts {
        PlaceFacts::new(
            Submissions::new([]),
            Stamps::default(),
            ToolCallRecords::default(),
            RunStarts::default(),
            CallInstructions::default(),
            Placements::default(),
            crate::domain::place::ToolMarks::default(),
            Damaged::default(),
        )
    }

    fn reference() -> RulesRef {
        RulesRef::new(
            RulesId::try_from("test-rules").expect("valid"),
            RulesVersion::try_from("1").expect("valid"),
            TableDate::new(20_800).expect("in range"),
            RulesDigest::from_sha256(&[7; 32]),
        )
    }

    fn kind(name: &str) -> KindName {
        KindName::try_from(name).expect("valid")
    }

    fn when(parts: ConditionParts) -> Condition {
        Condition::new(parts, Axis::Kind, 0).expect("a condition")
    }

    fn labelled(session: &str, word: &str) -> Labels {
        Labels::new(vec![KeptLabel::new(
            LabelKey::from_sha256(&[1; 32]),
            SessionLabel::new(
                crate::domain::ids::SessionId::try_from(session).expect("valid"),
                None,
                LabelText::try_from(word).expect("valid"),
                Timestamp::from_unix_nanos(1),
            ),
        )])
        .expect("a chain")
    }

    fn rules() -> ClassRules {
        ClassRules::new(
            reference(),
            vec![kind("fix"), kind("conversation")],
            vec![
                KindRule::new(
                    when(ConditionParts {
                        label: Some(LabelText::try_from("fix").expect("valid")),
                        ..ConditionParts::default()
                    }),
                    kind("fix"),
                ),
                KindRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Main),
                        model_prefix: Some("claude-fable".to_owned()),
                        ..ConditionParts::default()
                    }),
                    kind("conversation"),
                ),
            ],
            vec![
                ShareRule::new(
                    when(ConditionParts {
                        purpose: Some(KindLabel::new("compact")),
                        ..ConditionParts::default()
                    }),
                    Share::Indirect,
                ),
                ShareRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Main),
                        ..ConditionParts::default()
                    }),
                    Share::Direct,
                ),
            ],
        )
        .expect("rules")
    }

    fn agent_in(id: &str) -> RunRef {
        RunRef::Agent {
            id: agent(id),
            parent: Parent::Main,
        }
    }

    fn silent(_: &Fact) -> EventKind {
        EventKind::NotStated
    }

    fn compaction(_: &Fact) -> EventKind {
        EventKind::Unlisted(KindLabel::new("compact"))
    }

    /// A range of calls where an event observed some and only the transcript
    /// the others, and where one call has no tokens.
    fn mixed_calls() -> Calls {
        let fable = "claude-fable-5-2";
        let opus = "claude-opus-5-5";
        let observations = vec![
            Received::new(
                FactSpec::event("r1")
                    .session("s1")
                    .model(fable)
                    .tokens(10, 1, 0, 0)
                    .observation(1),
                silent,
            ),
            Received::new(
                FactSpec::event("r2")
                    .session("s1")
                    .model(fable)
                    .tokens(20, 2, 0, 0)
                    .observation(2),
                compaction,
            ),
            Received::new(
                FactSpec::transcript("m3", "r3")
                    .session("s1")
                    .model(fable)
                    .tokens(40, 4, 0, 0)
                    .observation(3),
                silent,
            ),
            // Two transcripts of one call that disagree, and no event: the
            // tokens of the call are not known.
            Received::new(
                FactSpec::transcript("m4a", "r4")
                    .session("s1")
                    .run(agent_in("a1"))
                    .model(opus)
                    .tokens(1, 0, 0, 0)
                    .observation(4),
                silent,
            ),
            Received::new(
                FactSpec::transcript("m4b", "r4")
                    .session("s1")
                    .run(agent_in("a1"))
                    .model(opus)
                    .tokens(2, 0, 0, 0)
                    .observation(5),
                silent,
            ),
            Received::new(
                FactSpec::event("r5")
                    .session("s2")
                    .model(opus)
                    .tokens(80, 8, 0, 0)
                    .observation(6),
                silent,
            ),
        ];
        Calls::from_evidence(observations, Vec::new()).expect("no duplicate key")
    }

    fn account() -> ClassAccount {
        let mut agents = AgentNames::new();
        agents.insert(
            crate::domain::ids::RequestId::try_from("r4").expect("valid"),
            [AgentName::try_from("Explore").expect("valid")].into(),
        );
        ClassAccount::of(
            mixed_calls(),
            &agents,
            &labelled("s2", "fix"),
            rules(),
            &Pricing::NoTable,
        )
        .expect("sums")
    }

    #[test]
    fn the_entries_of_each_place_add_up_to_the_figure_of_that_place() {
        let account = account();
        let facts = no_stamps();
        let entries: Vec<SortedEntry<'_, ()>> = SortedEntries::of(&account, &facts).collect();
        assert_eq!(entries.len(), 5);

        for slot in account.rules().kind_slots() {
            let of_place = sum_of(
                entries
                    .iter()
                    .copied()
                    .filter(|entry| entry.class().kind() == slot),
            );
            assert_eq!(
                of_place,
                figure_of(account.by_kind().part(slot)),
                "{slot:?}"
            );
        }
        for slot in ShareSlot::ALL {
            let of_place = sum_of(
                entries
                    .iter()
                    .copied()
                    .filter(|entry| entry.class().share() == slot),
            );
            assert_eq!(
                of_place,
                figure_of(account.by_share().part(slot)),
                "{slot:?}"
            );
        }
        let whole = sum_of(entries.iter().copied());
        assert_eq!(whole, figure_of(account.totals()));
        // The call without tokens is in a place, with its absence counted.
        assert_eq!(whole.absent, 1);

        // r1 and r2 and r3 are conversations; r4 is unclassified; r5 is a fix
        // by the label of its session. What no event observed (r3, r4) is not
        // shown as direct.
        let places: Vec<(&str, KindSlot, ShareSlot)> = entries
            .iter()
            .map(|entry| {
                (
                    entry.call().request_id().as_str(),
                    entry.class().kind(),
                    entry.class().share(),
                )
            })
            .collect();
        assert_eq!(
            places,
            vec![
                ("r1", KindSlot::Kind(1), ShareSlot::Share(Share::Direct)),
                ("r2", KindSlot::Kind(1), ShareSlot::Share(Share::Indirect)),
                ("r3", KindSlot::Kind(1), ShareSlot::NotObserved),
                ("r4", KindSlot::Unclassified, ShareSlot::NotObserved),
                ("r5", KindSlot::Kind(0), ShareSlot::Share(Share::Direct)),
            ]
        );
    }

    #[test]
    fn an_entry_carries_the_call_its_rows_its_agents_and_the_kind_of_its_run() {
        let account = account();
        let facts = no_stamps();
        let entries = SortedEntries::of(&account, &facts);
        assert_eq!(entries.len(), account.calls().len());
        let mut seen_ids = Vec::new();
        for entry in entries {
            let call = entry.call();
            seen_ids.push(call.request_id().as_str().to_owned());
            // The kind of a run is the one `classes` lists for it, and the kind
            // of a call the one the account gives it.
            assert_eq!(Some(entry.run_kind()), account.run_kind(&call.in_run()));
            assert_eq!(entry.class().kind(), account.kind_of(call));
            match call.request_id().as_str() {
                "r4" => {
                    let names: Vec<&str> =
                        entry.agents().iter().map(|name| name.as_str()).collect();
                    assert_eq!(names, vec!["Explore"]);
                }
                _ => assert!(entry.agents().is_empty()),
            }
            // A row is there exactly when a row gave the place.
            let class = entry.class();
            assert_eq!(
                class.kind_row().is_some(),
                matches!(class.kind(), KindSlot::Kind(_))
            );
            assert_eq!(
                class.share_row().is_some(),
                matches!(class.share(), ShareSlot::Share(_))
            );
        }
        // In the order of the request ids.
        assert_eq!(seen_ids, vec!["r1", "r2", "r3", "r4", "r5"]);
    }

    fn reachable_main() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            Unit::Run,
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                outcome::Condition::Reachable(RefTarget::Exact(
                    RefName::try_from("refs/heads/main").expect("valid"),
                )),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn record(byte: u8, run: &str, id: &str) -> SightingContent {
        identified(
            &seen(run),
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    #[test]
    fn the_entries_of_outcomes_add_up_by_part_and_by_kind_and_part() {
        // r1 s1 main, r2 s2 main, r3 s3 main, r4 s3 agent a1, r5 s4 main.
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s3", link_agent_run("a1", None)),
            ("s4", RunRef::Main),
        ]);
        // Run s1 made commit 3, which reaches main. Run s2 only names a commit,
        // an estimate that records only leaves out: the hook was seen there and
        // no commit is linked. The hook was not seen in s3 or in s4.
        let sightings = kept_sightings(vec![
            record(3, "s1", "t1"),
            identified(&seen("s2"), "t2", succeeded(&[5]), CallSpan::NoMark),
        ]);
        let outcomes = OutcomeAccount::of(
            calls,
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            |_| Presence::Present,
            |hash, _| {
                if *hash == commit(3) {
                    Answer::Holds(Strength::Record)
                } else {
                    Answer::DoesNotHold
                }
            },
        )
        .expect("fits");
        let by_run_place = ClassRules::new(
            reference(),
            vec![kind("delegated"), kind("main")],
            vec![
                KindRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Agent),
                        ..ConditionParts::default()
                    }),
                    kind("delegated"),
                ),
                KindRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Main),
                        ..ConditionParts::default()
                    }),
                    kind("main"),
                ),
            ],
            vec![],
        )
        .expect("rules");
        let classed = ClassedOutcomes::of(
            outcomes,
            &AgentNames::new(),
            &Labels::default(),
            by_run_place,
            &Pricing::NoTable,
        )
        .expect("sums");
        let facts = no_stamps();
        let entries: Vec<SortedEntry<'_, RunOutcome<'_>>> =
            SortedEntries::of_outcomes(&classed, &facts).collect();
        assert_eq!(entries.len(), 5);

        // Both the run that is not observed and the run with no link are here.
        let parts: BTreeSet<OutcomePart> =
            entries.iter().map(|entry| entry.outcome().part()).collect();
        assert!(parts.contains(&OutcomePart::Unlinked(UnlinkedRun::Sighted)));
        assert!(parts.contains(&OutcomePart::Unlinked(UnlinkedRun::NotObserved)));
        assert!(parts.contains(&OutcomePart::State(OutcomeState::Yield)));

        for part in OutcomePart::ALL {
            let of_part = sum_of(
                entries
                    .iter()
                    .copied()
                    .filter(|entry| entry.outcome().part() == part),
            );
            assert_eq!(
                of_part,
                figure_of(classed.outcomes().runs().part(part)),
                "{part:?}"
            );
        }
        for slot in classed.rules().kind_slots() {
            for part in OutcomePart::ALL {
                let of_pair = sum_of(entries.iter().copied().filter(|entry| {
                    entry.class().kind() == slot && entry.outcome().part() == part
                }));
                assert_eq!(
                    of_pair,
                    figure_of(classed.states().figure(slot, part)),
                    "{slot:?} {part:?}"
                );
            }
        }
        // Each line names the part of its run, as the outcomes do, and the
        // commits its part rests on: the run that reached main names commit 3,
        // and a run with no link names none.
        for entry in &entries {
            assert_eq!(
                Some(entry.outcome().part()),
                classed.outcomes().part_of(&entry.call().in_run())
            );
            let commits: Vec<CommitHash> = match entry.outcome() {
                RunOutcome::Linked(run) => run.commits().cloned().collect(),
                RunOutcome::Unlinked(_) => Vec::new(),
            };
            let wanted = if entry.call().session().as_str() == "s1" {
                vec![commit(3)]
            } else {
                vec![]
            };
            assert_eq!(commits, wanted, "{}", entry.call().request_id().as_str());
            assert_eq!(
                Some(entry.run_kind()),
                classed.classified().run_kind(&entry.call().in_run())
            );
        }
    }
}
