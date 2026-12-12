//! Whether another call's span holds an entry that a claim rests on (ADR-61,
//! ADR-68, ADR-70, ADR-72).
//!
//! ```text
//! SpanIndex::of(sightings)        every entry any claim holds, by journal and place,
//!                                 with the sightings that hold it
//! SpanIndex::standing(evidence)   Alone(Evidence::strength)
//!                                 | Shared(entries held by two or more sightings)
//! ```
//!
//! Invariants:
//!
//! - The index decides nothing about spans: a call's span is what
//!   [`JournalSpans::added`](crate::domain::journal::JournalSpans::added) read
//!   (ADR-72), and the index only collects it.
//! - One entry is one equal [`PlacedEntry`] (ADR-68); the journal and the place
//!   only say where to look.
//! - Whether a claim stands alone is `SpanIndex::standing` alone, for the links
//!   and for the replacements, and the strength it says is
//!   [`Evidence::strength`].
//!
//! The functions here return no error.

use std::collections::BTreeMap;

use crate::domain::journal::{JournalId, JournalPlace, PlacedEntry};
use crate::domain::nonempty::NonEmpty;

use super::evidence::{Evidence, Strength};
use super::links::{KeptSightings, SharedEntry};
use super::sighting::SightingName;

/// The sightings that hold an entry, the entry being each one's own copy.
type Holders = Vec<(PlacedEntry, SightingName)>;

/// The entries every sighting holds, by the journal and the place they are at,
/// with the sightings that hold each. It decides nothing about spans: a call's
/// span is what `JournalSpans::added` read (ADR-72), and this only collects it.
pub(super) struct SpanIndex(BTreeMap<(JournalId, JournalPlace), Holders>);

impl SpanIndex {
    /// The entries held by the evidence of every claim of every sighting.
    pub(super) fn of(sightings: &KeptSightings) -> SpanIndex {
        let mut index: BTreeMap<(JournalId, JournalPlace), Holders> = BTreeMap::new();
        for claimed in sightings.iter() {
            let name = claimed.kept().sighting().name();
            for evidence in claimed.claims().commits().values() {
                for placed in evidence.held() {
                    index
                        .entry((*placed.journal(), placed.place()))
                        .or_default()
                        .push((placed.clone(), name.clone()));
                }
            }
        }
        SpanIndex(index)
    }

    /// Whether the evidence stands alone, as strong as `Evidence::strength` says,
    /// or rests on an entry that another sighting also holds (ADR-61: "no other
    /// tool call's span holds that entry"; ADR-68: one entry is one
    /// `PlacedEntry`). The one place this is decided.
    pub(super) fn standing(&self, evidence: &Evidence) -> Standing {
        let mut shared = Vec::new();
        for placed in evidence.held() {
            let holders: Vec<&SightingName> = self
                .0
                .get(&(*placed.journal(), placed.place()))
                .into_iter()
                .flatten()
                .filter(|(held, _)| held == placed)
                .map(|(_, name)| name)
                .collect();
            if let [first, others @ ..] = holders.as_slice()
                && let Some(rest) =
                    NonEmpty::new(others.iter().map(|name| (*name).clone()).collect())
            {
                shared.push(SharedEntry::new(placed.clone(), (*first).clone(), rest));
            }
        }
        match NonEmpty::new(shared) {
            Some(entries) => Standing::Shared(entries),
            None => Standing::Alone(evidence.strength()),
        }
    }
}

/// What the spans of all the sightings say of one piece of evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Standing {
    /// No entry it rests on is held by another sighting; the strength is
    /// `Evidence::strength`.
    Alone(Strength),
    /// These entries it rests on are held by two or more sightings.
    Shared(NonEmpty<SharedEntry>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::link::links::fixtures::{
        adding, gained, identified, journal, kept_sightings, place, seen, session, spans,
        succeeded, tool,
    };
    use crate::domain::link::sighting::{CallKey, CallSpan, SightingContent};

    /// The standing of the claim on commit `byte` of the sighting of `session`.
    fn standing_of(contents: Vec<SightingContent>, session: &str, byte: u8) -> Standing {
        let sightings = kept_sightings(contents);
        let index = SpanIndex::of(&sightings);
        let claimed = sightings
            .iter()
            .find(|claimed| {
                let run = claimed.kept().sighting().content().run();
                run.session().as_str() == session
            })
            .expect("a sighting of the session");
        let evidence = claimed
            .claims()
            .commits()
            .get(&commit(byte))
            .expect("a claim on the commit");
        index.standing(evidence)
    }

    fn name(session_text: &str, call: &str) -> SightingName {
        SightingName::Identified(CallKey::new(session(session_text), tool(call)))
    }

    #[test]
    fn evidence_stands_alone_as_strong_as_it_is_unless_another_sighting_holds_its_entry() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let entry = || vec![made(Some(2), 3)];
        let named_only = || identified(&s1, "t1", succeeded(&[3]), CallSpan::NoMark);
        let named_and_added = || identified(&s1, "t1", succeeded(&[3]), adding(entry()));
        let other_in = |journal_id: u8, entries: Vec<_>| {
            let span = CallSpan::Journals(spans(vec![(journal_id, gained(entries))]));
            identified(&s2, "t2", succeeded(&[]), span)
        };
        let rows = vec![
            (
                "named only: holds no entry",
                vec![named_only()],
                Some(Strength::Estimate),
            ),
            (
                "named and added, no other sighting holds the entry",
                vec![named_and_added()],
                Some(Strength::Record),
            ),
            (
                "another sighting holds an equal entry",
                vec![named_and_added(), other_in(1, entry())],
                None,
            ),
            (
                "the same journal and place, another entry",
                vec![named_and_added(), other_in(1, vec![made(Some(2), 4)])],
                Some(Strength::Record),
            ),
            (
                "the same entry, at another place",
                vec![
                    named_and_added(),
                    other_in(1, vec![made(Some(2), 9), made(Some(2), 3)]),
                ],
                Some(Strength::Record),
            ),
            (
                "the same entry and place, in another journal",
                vec![named_and_added(), other_in(2, entry())],
                Some(Strength::Record),
            ),
        ];
        assert_eq!(rows.len(), 6);
        for (what, contents, expected) in rows {
            match (standing_of(contents, "s1", 3), expected) {
                (Standing::Alone(strength), Some(expected)) => {
                    assert_eq!(strength, expected, "{what}");
                }
                (Standing::Shared(entries), None) => {
                    // The entry, and every sighting that holds it, in the order
                    // of the sightings.
                    let [shared] = entries.as_slice() else {
                        panic!("{what}: one entry is shared");
                    };
                    assert_eq!(shared.entry().journal(), &journal(1), "{what}");
                    assert_eq!(shared.entry().place(), place(4), "{what}");
                    assert_eq!(shared.first(), &name("s1", "t1"), "{what}");
                    assert_eq!(shared.rest().as_slice(), &[name("s2", "t2")], "{what}");
                }
                (got, expected) => panic!("{what}: {got:?}, expected {expected:?}"),
            }
        }
    }
}
