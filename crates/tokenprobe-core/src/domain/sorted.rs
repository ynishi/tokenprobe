//! The calls as they were sorted: one entry for each call of an account's range,
//! with the account it was given and the row that gave it, the agent names it was
//! read with, and its place on the axis of work (REQ-50, REQ-51, REQ-31, REQ-56; ADR-88, ADR-91, ADR-134, TERM-26).
//!
//! ```text
//! SortedEntries::of(&ClassAccount, &PlaceFacts)
//!   the account's calls, in the order of Calls::iter (request id), each with
//!     ClassAccount::placed(call)  its Classification (the account and the row)
//!                                 and the agent names it was read with
//!     work = PlaceFacts::place_of(call).work()    its place on the axis of work
//!     place() = PlaceFacts::place_of(call)        the path it was placed through
//! ```
//!
//! Nothing is worked out here: every place is read from the value the account
//! already holds, and the place on the axis of work from the one place that
//! says it ([`PlaceFacts::place_of`]).
//!
//! Invariants:
//!
//! - An entry is made from an account that holds the calls, so the entries of an
//!   account are of its calls and no other: [`SortedEntries`] cannot be made
//!   from calls and a classification put together by hand.
//! - Every call of the account has one entry (REQ-56), and nothing is added up
//!   over them.
//! - An entry is not kept: it is worked out when asked for, over the account.

use std::collections::BTreeSet;

use crate::domain::call::Call;
use crate::domain::classify::{AgentName, ClassAccount, Classification};
use crate::domain::place::{CallPlace, PlaceFacts};
use crate::domain::work::CallWork;

/// One call as it was sorted (TERM-26).
#[derive(Debug, Clone, Copy)]
pub struct SortedEntry<'a> {
    call: &'a Call,
    agents: &'a BTreeSet<AgentName>,
    class: Classification,
    work: CallWork<'a>,
    facts: &'a PlaceFacts,
}

impl<'a> SortedEntry<'a> {
    /// The call, with what it carries.
    pub fn call(&self) -> &'a Call {
        self.call
    }

    /// The names of the agent the call's observations carry: none, one, or more
    /// when they do not agree.
    pub fn agents(&self) -> &'a BTreeSet<AgentName> {
        self.agents
    }

    /// The account it was given with the row that gave it, or why it has none.
    pub fn class(&self) -> &Classification {
        &self.class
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
}

/// The sorted entries of one account, in the order of
/// [`Calls::iter`](crate::domain::call::Calls::iter) (request id).
#[derive(Debug, Clone)]
pub struct SortedEntries<'a> {
    entries: std::vec::IntoIter<SortedEntry<'a>>,
}

impl<'a> SortedEntries<'a> {
    /// The entries of the calls `account` sorted, each placed on the axis of
    /// work by `facts`, the ledger's.
    pub fn of(account: &'a ClassAccount, facts: &'a PlaceFacts) -> Self {
        let entries: Vec<SortedEntry<'a>> = account
            .calls()
            .iter()
            .filter_map(|call| {
                let (class, agents) = account.placed(call)?;
                Some(SortedEntry {
                    call,
                    agents,
                    class,
                    work: facts.place_of(call).work(),
                    facts,
                })
            })
            .collect();
        SortedEntries {
            entries: entries.into_iter(),
        }
    }
}

impl<'a> Iterator for SortedEntries<'a> {
    type Item = SortedEntry<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        self.entries.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.entries.size_hint()
    }
}

impl ExactSizeIterator for SortedEntries<'_> {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::{Calls, Received};
    use crate::domain::classify::fixtures::{by_row, chart_of, written};
    use crate::domain::classify::{AgentNames, ClassRules, ConditionParts, RunPlace};
    use crate::domain::instruction::CallInstructions;
    use crate::domain::kind::{EventKind, KindLabel};
    use crate::domain::label::{KeptLabel, LabelKey, LabelText, Labels, SessionLabel};
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{Fact, Parent, RunRef};
    use crate::domain::placement::Placements;
    use crate::domain::prompt::Submissions;
    use crate::domain::tie::{RunStarts, ToolCallRecords};
    use crate::domain::time::Timestamp;
    use crate::domain::uncounted::Damaged;
    use crate::domain::work::Stamps;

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

    /// fix (1) by the label of the session, compaction (2) by the purpose, and
    /// conversation (3) by the run.
    fn rules() -> ClassRules {
        ClassRules::of(
            written(vec![
                (
                    ConditionParts {
                        label: Some(LabelText::try_from("fix").expect("valid")),
                        ..ConditionParts::default()
                    },
                    1,
                ),
                (
                    ConditionParts {
                        run: Some(RunPlace::Main),
                        purpose: Some(KindLabel::new("compact")),
                        ..ConditionParts::default()
                    },
                    2,
                ),
                (
                    ConditionParts {
                        run: Some(RunPlace::Main),
                        ..ConditionParts::default()
                    },
                    3,
                ),
            ]),
            chart_of(&["fix", "compaction", "conversation"]),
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
        ClassAccount::of(mixed_calls(), &agents, &labelled("s2", "fix"), rules())
    }

    #[test]
    fn every_call_has_one_entry_with_its_place() {
        let account = account();
        let facts = no_stamps();
        let entries: Vec<SortedEntry<'_>> = SortedEntries::of(&account, &facts).collect();
        assert_eq!(entries.len(), account.calls().len());

        // What no event observed (r3) is not shown as a conversation; r5 is a
        // fix by the label of its session.
        let places: Vec<(&str, Classification)> = entries
            .iter()
            .map(|entry| (entry.call().request_id().as_str(), *entry.class()))
            .collect();
        assert_eq!(
            places,
            vec![
                ("r1", by_row(3, 2)),
                ("r2", by_row(2, 1)),
                ("r3", Classification::NotObserved),
                ("r4", Classification::Unclassified),
                ("r5", by_row(1, 0)),
            ]
        );
    }

    #[test]
    fn an_entry_carries_the_call_its_place_and_its_agents() {
        let account = account();
        let facts = no_stamps();
        let entries = SortedEntries::of(&account, &facts);
        assert_eq!(entries.len(), account.calls().len());
        let mut seen_ids = Vec::new();
        for entry in entries {
            let call = entry.call();
            seen_ids.push(call.request_id().as_str().to_owned());
            let (class, _) = account.placed(call).expect("a call of the range");
            assert_eq!(entry.class(), &class);
            match call.request_id().as_str() {
                "r4" => {
                    let names: Vec<&str> =
                        entry.agents().iter().map(|name| name.as_str()).collect();
                    assert_eq!(names, vec!["Explore"]);
                }
                _ => assert!(entry.agents().is_empty()),
            }
        }
        // In the order of the request ids.
        assert_eq!(seen_ids, vec!["r1", "r2", "r3", "r4", "r5"]);
    }
}
