//! What `links` lists, worked out once from every call and every sighting of a
//! ledger: the links of the range, where each commit's replacements lead, the
//! short hashes that name no commit, and what could not be read (REQ-45,
//! REQ-46, REQ-47; ADR-61, ADR-62, ADR-65, ADR-73, ADR-77, ADR-79).
//!
//! ```text
//! LinkAccount::of(calls, sightings, corrections, session)
//!
//!   calls (every call) + sightings (every sighting) + corrections (every one)
//!     |-- Links::of(&calls, sightings, corrections)  the whole ledger's links, after
//!     |                                              the corrections
//!     |-- Replacements::of(sightings)                the whole ledger's replacements
//!     |
//!     |   session: None      -> the whole
//!     |   session: Some(s)   -> Links::within(s)  and  Calls::of_session(s)
//!     |
//!     |-- ShortCounts::of(range's links)             short hashes that name no commit
//!     `-- Replacements::follow(commit)               for each commit of the range
//! ```
//!
//! It adds nothing up over the calls: a commit made is a fact with its evidence,
//! and what it cost is for the reader of the rows (REQ-45, REQ-56).
//!
//! Invariants:
//!
//! - The links and the replacements are worked out once, from the one calls,
//!   the one sightings and the one corrections given, and over the whole ledger;
//!   a range of one session is chosen from them after (ADR-77), by the one
//!   function (`Links::within`) that chooses it, and the calls of the range by
//!   [`Calls::of_session`] (ADR-57) with the same session. There is no way to
//!   make a [`LinkAccount`] from links worked out elsewhere, or from the calls
//!   of a range.
//! - Each commit of the range has what the whole ledger decided of it, the
//!   rule's judgement and what the corrections decided after it (ADR-79), and
//!   where its replacements lead.
//!
//! Nothing here fails.

use std::collections::BTreeMap;

use crate::domain::call::Calls;
use crate::domain::commit::CommitHash;
use crate::domain::ids::SessionId;
use crate::domain::link::correction::{Corrections, Settled};
use crate::domain::link::links::{KeptSightings, Links, Readings, ShortCounts};
use crate::domain::link::replacement::{Followed, Replacements};

/// What `links` lists, worked out once from every call and every sighting of
/// one ledger: each commit of the range with its judgement and where its
/// replacements lead, and the calls of the range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkAccount {
    /// Each commit of the range, with what was decided of it and where its
    /// replacements lead in one entry, so the two cannot come apart.
    judged: BTreeMap<CommitHash, Judged>,
    readings: Readings,
    linked_without_calls: u64,
    unclaimed: u64,
    short_counts: ShortCounts,
    /// The calls of the range, chosen once in [`LinkAccount::of`].
    range_calls: Calls,
}

/// What is held of one commit of the range.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Judged {
    settled: Settled,
    followed: Followed,
}

impl LinkAccount {
    /// Works out the links of the whole ledger after the corrections and where
    /// the replacements lead, and keeps the range of `session` when one is
    /// given (ADR-77, ADR-79).
    ///
    /// `calls` is every call of the ledger, `sightings` every sighting of it and
    /// `corrections` every correction: the links are judged by what other runs
    /// claim and by what other calls' spans hold (ADR-61), so a range is chosen
    /// after, here, and never before. `Calls` does not say which range it is of,
    /// so this cannot be checked: calls of a range give links to runs that read
    /// as having no calls.
    pub fn of(
        calls: Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
        session: Option<&SessionId>,
    ) -> LinkAccount {
        let whole = Links::of(&calls, sightings, corrections);
        let replacements = Replacements::of(sightings);
        let (links, range_calls) = match session {
            None => (whole, calls),
            Some(session) => (whole.within(session), calls.of_session(session)),
        };
        let judged = links
            .commits()
            .iter()
            .map(|(commit, settled)| {
                let entry = Judged {
                    settled: settled.clone(),
                    followed: replacements.follow(commit),
                };
                (commit.clone(), entry)
            })
            .collect();
        LinkAccount {
            judged,
            readings: links.readings().clone(),
            linked_without_calls: links.linked_without_calls(),
            unclaimed: links.unclaimed(),
            short_counts: ShortCounts::of(&links),
            range_calls,
        }
    }

    /// The calls of the range, so that a use case that reads them with the
    /// links does not choose the range again (ADR-77).
    pub fn range_calls(&self) -> &Calls {
        &self.range_calls
    }

    /// Every commit of the range, in the order of the commits, with what was
    /// decided of it and where its replacements lead.
    pub fn commits(&self) -> impl Iterator<Item = JudgedCommit<'_>> {
        self.judged.iter().map(|(commit, entry)| JudgedCommit {
            commit,
            settled: &entry.settled,
            followed: &entry.followed,
        })
    }

    /// How many corrections of the range are of a commit no sighting claims:
    /// counted here, so that they are not dropped unseen.
    pub fn unclaimed_corrections(&self) -> u64 {
        self.unclaimed
    }

    /// The printed short hashes that name no commit, by reason, over the
    /// sightings of the range (ADR-73, ADR-128).
    pub fn short_counts(&self) -> &ShortCounts {
        &self.short_counts
    }

    /// What the sightings of the range could not read (ADR-72, ADR-75): all the
    /// sightings of the ledger, or those of the one session.
    pub fn readings(&self) -> &Readings {
        &self.readings
    }

    /// How many commits of the range are linked to a run with no calls in the
    /// ledger (ADR-65).
    pub fn linked_without_calls(&self) -> u64 {
        self.linked_without_calls
    }
}

/// One commit of the range with what was decided of it and where its
/// replacements lead. Made by [`LinkAccount`] alone.
#[derive(Debug, Clone, Copy)]
pub struct JudgedCommit<'a> {
    commit: &'a CommitHash,
    settled: &'a Settled,
    followed: &'a Followed,
}

impl<'a> JudgedCommit<'a> {
    /// The commit.
    pub fn commit(&self) -> &'a CommitHash {
        self.commit
    }

    /// What the rule and the corrections decided of it, over the whole ledger.
    pub fn settled(&self) -> &'a Settled {
        self.settled
    }

    /// Where its replacements lead.
    pub fn followed(&self) -> &'a Followed {
        self.followed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::HashLookup;
    use crate::domain::commit::fixtures::{amended, commit, made, object, short_of};
    use crate::domain::link::links::fixtures::{
        adding, identified, kept_sightings, ledger, seen, succeeded, unidentified,
    };
    use crate::domain::link::sighting::{CallEnd, CallSpan, Printed, SightingContent};
    use crate::domain::observation::{RunRef, SeenRun};

    /// A claim that is a record: commit `byte` named and added by `run`'s call
    /// `id`.
    fn record(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(
            run,
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    /// A claim that is an estimate: commit `byte` only named.
    fn estimate(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(run, id, succeeded(&[byte]), CallSpan::NoMark)
    }

    /// A short hash the repository found no object for.
    fn unresolved() -> Printed {
        Printed::Answered(HashLookup::new(short_of(&object(8), 7), vec![]).expect("a prefix"))
    }

    fn three_runs() -> Calls {
        ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
        ])
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("a valid session id")
    }

    fn account(contents: Vec<SightingContent>, range: Option<&str>) -> LinkAccount {
        LinkAccount::of(
            three_runs(),
            &kept_sightings(contents),
            &Corrections::default(),
            range.map(session).as_ref(),
        )
    }

    #[test]
    fn the_range_of_a_session_has_the_judgements_of_the_whole_and_the_calls_of_the_session() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        // Run s2 only names a commit that run s1 made: both runs claim it.
        let contents = vec![
            record(3, &s1, "t1"),
            estimate(3, &s2, "t2"),
            record(4, &s2, "t3"),
        ];
        let whole = account(contents.clone(), None);
        let in_s1 = account(contents.clone(), Some("s1"));
        let in_s2 = account(contents, Some("s2"));

        let judged = |account: &LinkAccount| -> Vec<(CommitHash, Settled)> {
            account
                .commits()
                .map(|entry| (entry.commit().clone(), entry.settled().clone()))
                .collect()
        };
        let all = judged(&whole);
        assert_eq!(all.len(), 2);
        for range in [&in_s1, &in_s2] {
            for (commit, judgement) in judged(range) {
                let held = all.iter().find(|(held, _)| held == &commit);
                assert_eq!(held.map(|(_, judgement)| judgement), Some(&judgement));
            }
        }
        assert_eq!(judged(&in_s1).len(), 1);
        assert_eq!(judged(&in_s2).len(), 2);
        assert_eq!(in_s1.range_calls().iter().count(), 1);
        assert_eq!(in_s2.range_calls().iter().count(), 1);
        assert_eq!(whole.range_calls().iter().count(), 3);
    }

    #[test]
    fn the_short_counts_and_the_readings_are_those_of_the_links_of_the_range() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let contents = vec![
            record(3, &s1, "t1"),
            estimate(4, &s2, "t2"),
            unidentified(&s2, CallEnd::Succeeded(vec![unresolved()])),
        ];
        let sightings = kept_sightings(contents.clone());
        let whole = Links::of(&three_runs(), &sightings, &Corrections::default());
        let in_s2 = whole.within(&session("s2"));

        let all = account(contents.clone(), None);
        assert_eq!(all.short_counts(), &ShortCounts::of(&whole));
        assert_eq!(all.readings(), whole.readings());

        let ranged = account(contents, Some("s2"));
        assert_eq!(ranged.short_counts(), &ShortCounts::of(&in_s2));
        assert_eq!(ranged.readings(), in_s2.readings());
        assert_ne!(ranged.readings(), all.readings());
    }

    #[test]
    fn a_replacement_is_followed_whatever_its_strength() {
        let s1 = seen("s1");
        // The first commit is a record. The other amends it and is only added,
        // not named: an estimate, and so is the replacement.
        let first = record(1, &s1, "t1");
        let amend = identified(&s1, "t2", succeeded(&[]), adding(vec![amended(1, 2)]));
        let account = account(vec![first, amend], None);
        let ends: Vec<_> = account
            .commits()
            .map(|judged| match judged.followed() {
                Followed::Stands { now, .. } => now.clone(),
                other => panic!("stopped: {other:?}"),
            })
            .collect();
        assert_eq!(ends, vec![commit(2), commit(2)]);
    }

    #[test]
    fn a_link_to_a_run_with_no_calls_is_counted_apart() {
        let account = account(
            vec![record(3, &seen("s1"), "t1"), record(4, &seen("s9"), "t2")],
            None,
        );
        assert_eq!(account.commits().count(), 2);
        assert_eq!(account.linked_without_calls(), 1);
    }

    #[test]
    fn a_ledger_with_no_sighting_has_no_commit() {
        let account = account(vec![], None);
        assert_eq!(account.commits().count(), 0);
        assert_eq!(account.linked_without_calls(), 0);
        assert_eq!(account.unclaimed_corrections(), 0);
    }
}
