//! The calls as they were sorted: one entry for each call of an account's range,
//! with the place it was given on each axis and the row that gave it, the agent
//! names it was read with, and its place on the axis of work (REQ-22, REQ-23,
//! REQ-31, REQ-56; ADR-88, ADR-91, ADR-134, TERM-26).
//!
//! ```text
//! SortedEntries::of(&ClassAccount, &PlaceFacts)
//!   the account's calls, in the order of Calls::iter (request id), each with
//!     ClassAccount::placed(call)  its Classification (the places and the rows)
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

    /// The place it was given on each axis, with the row that gave it.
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
    use crate::domain::classify::{
        AgentNames, Axis, ClassRules, Condition, ConditionParts, KindName, KindRule, KindSlot,
        RulesDate, RulesDigest, RulesId, RulesRef, RulesVersion, RunPlace, Share, ShareRule,
        ShareSlot,
    };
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

    fn reference() -> RulesRef {
        RulesRef::new(
            RulesId::try_from("test-rules").expect("valid"),
            RulesVersion::try_from("1").expect("valid"),
            RulesDate::new(20_800).expect("in range"),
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
        ClassAccount::of(mixed_calls(), &agents, &labelled("s2", "fix"), rules())
    }

    #[test]
    fn every_call_has_one_entry_with_its_place_on_each_axis() {
        let account = account();
        let facts = no_stamps();
        let entries: Vec<SortedEntry<'_>> = SortedEntries::of(&account, &facts).collect();
        assert_eq!(entries.len(), account.calls().len());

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
    fn an_entry_carries_the_call_its_rows_and_its_agents() {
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
}
