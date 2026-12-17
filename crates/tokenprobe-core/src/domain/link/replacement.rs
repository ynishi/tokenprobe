//! The commits that took the place of others, and where following them ends
//! (ADR-11, ADR-16, ADR-22, ADR-62, ADR-74; TERM-25).
//!
//! ```text
//! KeptSightings --Replacements::of--> Replacements: before -> after -> Strength
//!   each amend entry a claim holds gives (before = replaced, after = the commit);
//!   its strength is the claim's: Alone(s) -> s, Shared -> Estimate         (ADR-62)
//!   one pair from two entries is one replacement, the stronger             (ADR-74)
//!
//! Replacements::follow(from, policy), from `from` along the afters:
//!   no after                          -> Stands { now }
//!   two or more afters                -> Stopped { Forked { at, afters } }
//!   one after, policy does not count  -> Stopped { Uncounted { at, next } }
//!   one after, counted, already passed -> Stopped { Returns { at } }
//!   one after, counted, not passed    -> one step on
//! ```
//!
//! The three ways following stops are [`Stop`].
//!
//! Invariants:
//!
//! - A replacement is a record only when the claim of its after stands alone as
//!   a record (ADR-61, ADR-62); whether it does is `SpanIndex::standing`
//!   alone, as for a link.
//! - A before with two afters is a fork whatever their strength; the policy
//!   decides only whether a replacement is followed (ADR-62, ADR-11).
//! - Following stops: the commits passed are a set that starts with the commit
//!   followed from and grows by one at each step, and a step to a commit
//!   already in it ends the chain, so no commit is passed twice, and the
//!   commits in the replacements are finitely many.
//! - What a replacement is not: an entry that only moved HEAD makes none, and
//!   neither does an entry of a journal from which nothing was read as added
//!   (ADR-70, ADR-72).
//!
//! The functions here return no error.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::commit::{CommitHash, EntryKind};
use crate::domain::nonempty::NonEmpty;

use super::evidence::Strength;
use super::links::{Admission, EvidencePolicy, KeptSightings};
use super::span::{SpanIndex, Standing};

/// One commit that took the place of another, and how strongly the sightings
/// say so (ADR-62).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    before: CommitHash,
    after: CommitHash,
    strength: Strength,
}

impl Replacement {
    /// The commit that was replaced.
    pub fn before(&self) -> &CommitHash {
        &self.before
    }

    /// The commit that took its place.
    pub fn after(&self) -> &CommitHash {
        &self.after
    }

    /// Whether the replacement is a record or an estimate.
    pub fn strength(&self) -> Strength {
        self.strength
    }
}

/// Every replacement the sightings give, each pair once (TERM-25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacements(BTreeMap<CommitHash, BTreeMap<CommitHash, Strength>>);

impl Replacements {
    /// The replacements from the amend entries the sightings' claims hold
    /// (ADR-62, ADR-74), over every sighting of the ledger: made by
    /// [`LinkAccount::of`](crate::domain::link_account::LinkAccount::of) alone,
    /// from the same sightings the links are made from.
    ///
    /// The strength comes from the claim of the after: it is what
    /// `SpanIndex::standing` says of the claim, so an entry that another
    /// sighting holds makes an estimate.
    pub(in crate::domain) fn of(sightings: &KeptSightings) -> Replacements {
        let index = SpanIndex::of(sightings);
        let mut replacements: BTreeMap<CommitHash, BTreeMap<CommitHash, Strength>> =
            BTreeMap::new();
        for claimed in sightings.iter() {
            for (after, evidence) in claimed.claims().commits() {
                let strength = match index.standing(evidence) {
                    Standing::Alone(strength) => strength,
                    Standing::Shared(_) => Strength::Estimate,
                };
                for placed in evidence.held() {
                    match placed.entry().kind() {
                        EntryKind::Amend { replaced } => {
                            let slot = replacements
                                .entry(replaced.clone())
                                .or_default()
                                .entry(after.clone())
                                .or_insert(strength);
                            *slot = (*slot).max(strength);
                        }
                        EntryKind::Moved { .. } | EntryKind::Other { .. } => {}
                    }
                }
            }
        }
        Replacements(replacements)
    }

    /// Every replacement, by before and then after.
    pub fn all(&self) -> Vec<Replacement> {
        self.0
            .iter()
            .flat_map(|(before, afters)| {
                afters.iter().map(move |(after, strength)| Replacement {
                    before: before.clone(),
                    after: after.clone(),
                    strength: *strength,
                })
            })
            .collect()
    }

    /// From `from`, along the chain of replacements, to the commit that stands
    /// now, or to where the chain is not followed (ADR-62, ADR-16, ADR-11).
    ///
    /// The commit followed from, `c`, is judged by the first of these that
    /// holds. The afters of `c` are counted over every replacement, and the
    /// policy decides only whether the one after is followed.
    ///
    /// | # | afters of `c` | the replacement is counted | `c` was passed already | result |
    /// |---|---|---|---|---|
    /// | 1 | none | | | `Stands` |
    /// | 2 | two or more | | | `Stopped(Forked)` |
    /// | 3 | one | no | | `Stopped(Uncounted)` |
    /// | 4 | one | yes | yes | `Stopped(Returns)` |
    /// | 5 | one | yes | no | the after becomes `c` |
    pub fn follow(&self, from: &CommitHash, policy: EvidencePolicy) -> Followed {
        let mut passed: BTreeSet<CommitHash> = BTreeSet::from([from.clone()]);
        let mut through: Vec<Replacement> = Vec::new();
        let mut at = from.clone();
        loop {
            let afters: Vec<(&CommitHash, &Strength)> =
                self.0.get(&at).into_iter().flatten().collect();
            match afters.as_slice() {
                [] => return Followed::Stands { now: at, through },
                [(first, _), (second, _), others @ ..] => {
                    let rest = NonEmpty::with_head(
                        (*second).clone(),
                        others.iter().map(|(after, _)| (*after).clone()).collect(),
                    );
                    return Followed::Stopped {
                        stop: Stop::Forked {
                            at,
                            first: (*first).clone(),
                            rest,
                        },
                        through,
                    };
                }
                [(after, strength)] => {
                    let next = Replacement {
                        before: at.clone(),
                        after: (*after).clone(),
                        strength: **strength,
                    };
                    match policy.admit(next.strength) {
                        Admission::Excluded => {
                            return Followed::Stopped {
                                stop: Stop::Uncounted { at, next },
                                through,
                            };
                        }
                        Admission::Admitted => {
                            let after = next.after.clone();
                            through.push(next);
                            if !passed.insert(after.clone()) {
                                return Followed::Stopped {
                                    stop: Stop::Returns { at: after },
                                    through,
                                };
                            }
                            at = after;
                        }
                    }
                }
            }
        }
    }
}

/// Where following the replacements from a commit stopped short of a commit
/// that stands, and what was there (TERM-25: following "stops at a fork";
/// ADR-62, ADR-16, ADR-11). Following makes it, in [`Replacements::follow`]; every stop
/// makes the commit unknown (ADR-81), which
/// [`UnknownReason`](crate::domain::outcome::UnknownReason) counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// `at` has two or more afters, whatever their strength: a fork, not
    /// followed past (ADR-62, ADR-16).
    Forked {
        /// The commit with two or more afters.
        at: CommitHash,
        /// The first after, in the order of the commits.
        first: CommitHash,
        /// The others, in that order; there is at least one.
        rest: NonEmpty<CommitHash>,
    },
    /// `at` has one after, by a replacement whose strength the policy does not
    /// count (ADR-11): not followed past.
    Uncounted {
        /// The commit whose one after is not counted.
        at: CommitHash,
        /// That replacement, not followed.
        next: Replacement,
    },
    /// The chain came back to `at`, a commit already passed. Amends do not make
    /// such a chain; the facts are not as amends leave them.
    Returns {
        /// The commit the chain came back to; the last replacement followed has
        /// it as its after.
        at: CommitHash,
    },
}

impl Stop {
    /// The commit following stopped at.
    pub fn at(&self) -> &CommitHash {
        match self {
            Stop::Forked {
                at,
                first: _,
                rest: _,
            }
            | Stop::Uncounted { at, next: _ }
            | Stop::Returns { at } => at,
        }
    }
}

/// Where following the replacements from a commit ends; `through` holds the
/// replacements followed, in order, empty when the end is the commit followed
/// from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    /// No replacement takes the place of `now`.
    Stands {
        /// The commit that stands now.
        now: CommitHash,
        /// The replacements followed.
        through: Vec<Replacement>,
    },
    /// Following stopped short of a commit that stands.
    Stopped {
        /// Where and why.
        stop: Stop,
        /// The replacements followed to where it stopped; for
        /// [`Stop::Returns`], the one that came back included.
        through: Vec<Replacement>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{amended, checked_out, commit};
    use crate::domain::journal::Tail;
    use crate::domain::link::links::fixtures::{
        adding, gained, identified, kept_sightings, seen, spans, succeeded,
    };
    use crate::domain::link::sighting::CallSpan;

    fn replacement(before: u8, after: u8, strength: Strength) -> Replacement {
        Replacement {
            before: commit(before),
            after: commit(after),
            strength,
        }
    }

    /// The replacements `(before, after, strength)`, as if the sightings gave
    /// them.
    fn replacements(pairs: &[(u8, u8, Strength)]) -> Replacements {
        let mut map: BTreeMap<CommitHash, BTreeMap<CommitHash, Strength>> = BTreeMap::new();
        for (before, after, strength) in pairs {
            map.entry(commit(*before))
                .or_default()
                .insert(commit(*after), *strength);
        }
        Replacements(map)
    }

    #[test]
    fn a_replacement_is_as_strong_as_the_claim_of_its_after() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let entry = || vec![amended(1, 2)];
        let rows = vec![
            (
                "named and added, and no other span holds the entry",
                vec![identified(&s1, "t1", succeeded(&[2]), adding(entry()))],
                Strength::Record,
            ),
            (
                "added and not named",
                vec![identified(&s1, "t1", succeeded(&[]), adding(entry()))],
                Strength::Estimate,
            ),
            (
                "one entry in the spans of two calls",
                vec![
                    identified(&s1, "t1", succeeded(&[2]), adding(entry())),
                    identified(&s2, "t2", succeeded(&[]), adding(entry())),
                ],
                Strength::Estimate,
            ),
        ];
        assert_eq!(rows.len(), 3);
        for (what, contents, strength) in rows {
            let got = Replacements::of(&kept_sightings(contents)).all();
            assert_eq!(got, vec![replacement(1, 2, strength)], "{what}");
        }
    }

    #[test]
    fn one_pair_from_two_entries_is_one_replacement_with_the_stronger_strength() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let record = identified(&s1, "t1", succeeded(&[2]), adding(vec![amended(1, 2)]));
        let other_journal = CallSpan::Journals(spans(vec![(2, gained(vec![amended(1, 2)]))]));
        let quiet = identified(&s2, "t2", succeeded(&[]), other_journal);
        for contents in [vec![record.clone(), quiet.clone()], vec![quiet, record]] {
            let got = Replacements::of(&kept_sightings(contents)).all();
            assert_eq!(got, vec![replacement(1, 2, Strength::Record)]);
        }
    }

    #[test]
    fn an_entry_that_only_moved_head_makes_no_replacement() {
        let span = adding(vec![checked_out(Some(1), 2)]);
        let content = identified(&seen("s1"), "t1", succeeded(&[2]), span);
        let got = Replacements::of(&kept_sightings(vec![content]));
        assert!(got.all().is_empty());
    }

    #[test]
    fn an_amend_in_a_journal_whose_position_was_lost_makes_no_replacement() {
        // The journal is read, and its first entry is an amend, not the entry
        // kept at the position: the position is lost, so nothing is read as
        // added.
        let lost_read = Tail::Entries(vec![amended(1, 2)]);
        let lost = CallSpan::Journals(spans(vec![(1, lost_read)]));
        let content = identified(&seen("s1"), "t1", succeeded(&[2]), lost);
        let got = Replacements::of(&kept_sightings(vec![content]));
        assert!(got.all().is_empty());

        // The same amend read as added, after the entry kept, makes one.
        let held = CallSpan::Journals(spans(vec![(1, gained(vec![amended(1, 2)]))]));
        let content = identified(&seen("s1"), "t1", succeeded(&[2]), held);
        let got = Replacements::of(&kept_sightings(vec![content]));
        assert_eq!(got.all(), vec![replacement(1, 2, Strength::Record)]);
    }

    #[test]
    fn following_ends_where_the_rows_say() {
        use EvidencePolicy::{RecordsOnly, WithEstimates};
        use Strength::{Estimate, Record};
        let step = replacement;
        let rows = vec![
            (
                "no after",
                vec![],
                RecordsOnly,
                Followed::Stands {
                    now: commit(1),
                    through: vec![],
                },
            ),
            (
                "two afters",
                vec![(1, 2, Record), (1, 3, Record)],
                WithEstimates,
                Followed::Stopped {
                    stop: Stop::Forked {
                        at: commit(1),
                        first: commit(2),
                        rest: NonEmpty::with_head(commit(3), vec![]),
                    },
                    through: vec![],
                },
            ),
            (
                "one after, not counted",
                vec![(1, 2, Estimate)],
                RecordsOnly,
                Followed::Stopped {
                    stop: Stop::Uncounted {
                        at: commit(1),
                        next: step(1, 2, Estimate),
                    },
                    through: vec![],
                },
            ),
            (
                "one after, counted, a commit already passed",
                vec![(1, 2, Record), (2, 3, Record), (3, 2, Record)],
                RecordsOnly,
                Followed::Stopped {
                    stop: Stop::Returns { at: commit(2) },
                    through: vec![step(1, 2, Record), step(2, 3, Record), step(3, 2, Record)],
                },
            ),
            (
                "one after, counted, not passed: one step on, and on",
                vec![(1, 2, Estimate), (2, 3, Record)],
                WithEstimates,
                Followed::Stands {
                    now: commit(3),
                    through: vec![step(1, 2, Estimate), step(2, 3, Record)],
                },
            ),
            (
                "a loop back to the commit followed from",
                vec![(1, 2, Record), (2, 1, Record)],
                RecordsOnly,
                Followed::Stopped {
                    stop: Stop::Returns { at: commit(1) },
                    through: vec![step(1, 2, Record), step(2, 1, Record)],
                },
            ),
            (
                "a commit that replaces itself, counted",
                vec![(1, 1, Record)],
                RecordsOnly,
                Followed::Stopped {
                    stop: Stop::Returns { at: commit(1) },
                    through: vec![step(1, 1, Record)],
                },
            ),
            (
                "a commit that replaces itself, not counted",
                vec![(1, 1, Estimate)],
                RecordsOnly,
                Followed::Stopped {
                    stop: Stop::Uncounted {
                        at: commit(1),
                        next: step(1, 1, Estimate),
                    },
                    through: vec![],
                },
            ),
        ];
        assert_eq!(rows.len(), 8);
        for (what, pairs, policy, expected) in rows {
            let got = replacements(&pairs).follow(&commit(1), policy);
            assert_eq!(got, expected, "{what}");
        }
    }

    #[test]
    fn a_before_with_two_afters_is_a_fork_whatever_their_strength_and_the_policy() {
        let pairs = [(1, 2, Strength::Record), (1, 3, Strength::Estimate)];
        let got = replacements(&pairs).follow(&commit(1), EvidencePolicy::RecordsOnly);
        let expected = Followed::Stopped {
            stop: Stop::Forked {
                at: commit(1),
                first: commit(2),
                rest: NonEmpty::with_head(commit(3), vec![]),
            },
            through: vec![],
        };
        assert_eq!(got, expected);
    }
}
