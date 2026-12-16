//! What `links` reports, worked out once from every call and every sighting of
//! a ledger: the links of the range, where each commit's replacements lead, the
//! share linked, the short hashes that name no commit, and the calls of the
//! range split by whether their run has a link (REQ-11, REQ-12, REQ-13, REQ-27;
//! ADR-11, ADR-57, ADR-61, ADR-62, ADR-65, ADR-73, ADR-77).
//!
//! ```text
//! LinkAccount::of(calls, sightings, corrections, policy, session, pricing)
//!
//!   calls (every call) + sightings (every sighting) + corrections (every one)
//!     |-- Links::of(&calls, sightings, corrections, policy)
//!     |                                              the whole ledger's links, after
//!     |                                              the corrections
//!     |-- Replacements::of(sightings)                the whole ledger's replacements
//!     |
//!     |   session: None      -> the whole
//!     |   session: Some(s)   -> Links::within(s)  and  Calls::of_session(s)
//!     |
//!     |-- LinkShare::of(range's links)               record | estimate | unlinked
//!     |-- ShortCounts::of(range's links)             short hashes that name no commit
//!     |-- Replacements::follow(commit, policy)       for each commit of the range
//!     `-- Totals::split(range's calls, pricing, part_of)
//!           part_of(run) = WithLink    when the run has a counted link
//!                          WithoutLink otherwise
//!
//! LinkAccount::split(pricing, part_of)   the same range's calls, split by the
//!                                        caller's parts (outcomes)
//! ```
//!
//! This module puts together what [`crate::domain::link`] decides about links
//! and what [`crate::domain::totals`] sums, and decides nothing of its own: the
//! rule of links, the replacements and the sums are theirs. It sits above both
//! so that the rule of links keeps no knowledge of what a call costs
//! (`arch-lint.toml` forbids it).
//!
//! Invariants:
//!
//! - The links and the replacements are worked out once, from the one calls,
//!   the one sightings and the one corrections given, and over the whole ledger;
//!   a range of one session
//!   is chosen from them after (ADR-77), by the one function
//!   (`Links::within`) that chooses it, and the calls of the range by
//!   [`Calls::of_session`] (ADR-57) with the same session. There is no way to
//!   make a [`LinkAccount`] from links worked out elsewhere, or from the calls
//!   of a range. The calls of the range are kept, and a caller that puts runs
//!   in parts of its own splits them with [`LinkAccount::split`], so the range
//!   is chosen here and nowhere else.
//! - One policy decides everything: the links, where the replacements are
//!   followed to and which runs have a link are all worked out under the
//!   `policy` given to [`LinkAccount::of`], and [`LinkAccount::policy`] is the
//!   one place it is read from (ADR-11, REQ-27).
//! - A run has a link when one commit counted under that policy is linked to it,
//!   whatever else the run claimed: all of the run's cost is the cost of a run
//!   with a link. The run that made no commit, and the run that only claimed
//!   what is not counted, have none.
//! - The parts of the calls add up to the whole range's calls, in everything
//!   [`Totals`] sums, because one loop puts each call in the whole and in its
//!   part ([`Totals::split`]).
//! - Each commit of the range has what the whole ledger decided of it, the
//!   rule's judgement and what the corrections decided after it (ADR-79), and
//!   where its replacements lead under the one policy.
//!
//! # Errors
//!
//! [`TotalsError`]: a sum of the calls does not fit its type; see
//! [`crate::domain::totals`] for what each kind means and how to fix it.

use std::collections::BTreeMap;

use crate::domain::call::Calls;
use crate::domain::commit::CommitHash;
use crate::domain::ids::SessionId;
use crate::domain::link::correction::{Corrections, Settled};
use crate::domain::link::links::{EvidencePolicy, KeptSightings, Links, Readings, ShortCounts};
use crate::domain::link::replacement::{Followed, Replacements};
use crate::domain::link::share::LinkShare;
use crate::domain::observation::Run;
use crate::domain::price::Pricing;
use crate::domain::totals::{Split, Totals, TotalsError};

/// Whether a run has a link, as the calls of the range are split (REQ-12,
/// REQ-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunPart {
    /// A commit counted under the policy is linked to the run.
    WithLink,
    /// No counted commit is linked to the run.
    WithoutLink,
}

/// What `links` reports, worked out once from every call and every sighting of
/// one ledger: the links of the range, each commit's judgement with where its
/// replacements lead, and the calls of the range split by whether their run has
/// a link, all under one policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkAccount {
    policy: EvidencePolicy,
    /// Each commit of the range, with what was decided of it and where its
    /// replacements lead in one entry, so the two cannot come apart.
    judged: BTreeMap<CommitHash, Judged>,
    readings: Readings,
    linked_without_calls: u64,
    unclaimed: u64,
    share: LinkShare,
    short_counts: ShortCounts,
    runs: Split<RunPart>,
    /// The calls of the range, chosen once in [`LinkAccount::of`] and split
    /// from here alone, by [`LinkAccount::split`].
    range_calls: Calls,
}

/// What is held of one commit of the range.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Judged {
    settled: Settled,
    followed: Followed,
}

impl LinkAccount {
    /// Works out the links of the whole ledger after the corrections, where the
    /// replacements lead and the calls split by whether their run has a link,
    /// and keeps the range of `session` when one is given (ADR-77, ADR-79).
    ///
    /// `calls` is every call of the ledger, `sightings` every sighting of it and
    /// `corrections` every correction: the links are judged by what other runs
    /// claim and by what other calls' spans hold (ADR-61), so a range is chosen
    /// after, here, and never before. `Calls` does not say which range it is of,
    /// so this cannot be checked: calls of a range give links to runs that read
    /// as having no calls.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    pub fn of(
        calls: Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
        policy: EvidencePolicy,
        session: Option<&SessionId>,
        pricing: &Pricing<'_>,
    ) -> Result<LinkAccount, TotalsError> {
        let whole = Links::of(&calls, sightings, corrections, policy);
        let replacements = Replacements::of(sightings);
        let (links, calls) = match session {
            None => (whole, calls),
            Some(session) => (whole.within(session), calls.of_session(session)),
        };
        let share = LinkShare::of(&links);
        let short_counts = ShortCounts::of(&links);
        let judged = links
            .commits()
            .iter()
            .map(|(commit, settled)| {
                let entry = Judged {
                    settled: settled.clone(),
                    followed: replacements.follow(commit, policy),
                };
                (commit.clone(), entry)
            })
            .collect();
        let runs = {
            let linked = links.linked_runs();
            Totals::split(&calls, pricing, |run| {
                if linked.contains(run) {
                    RunPart::WithLink
                } else {
                    RunPart::WithoutLink
                }
            })?
        };
        Ok(LinkAccount {
            policy: links.policy(),
            judged,
            readings: links.readings().clone(),
            linked_without_calls: links.linked_without_calls(),
            unclaimed: links.unclaimed(),
            share,
            short_counts,
            runs,
            range_calls: calls,
        })
    }

    /// The calls of the range split by `part_of`, as [`Totals::split`] splits
    /// them: the same calls [`LinkAccount::runs`] is split from, so that a use
    /// case that puts runs in parts of its own never chooses the range again
    /// (ADR-77).
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: the calls of the range cannot be summed.
    pub fn split<P: Ord + Copy>(
        &self,
        pricing: &Pricing<'_>,
        part_of: impl Fn(&Run) -> P,
    ) -> Result<Split<P>, TotalsError> {
        Totals::split(&self.range_calls, pricing, part_of)
    }

    /// The calls of the range, the ones [`LinkAccount::runs`] and
    /// [`LinkAccount::split`] are split from: what a use case that reads the
    /// calls again (the reconciliation of a measure, the classes of a kind of
    /// work) takes, so that the range is chosen once (ADR-77).
    pub fn range_calls(&self) -> &Calls {
        &self.range_calls
    }

    /// The calls of the range, given up by the account.
    pub fn into_range_calls(self) -> Calls {
        self.range_calls
    }

    /// The policy the links, the following of replacements and the parts of the
    /// calls were all worked out under: what an output says its evidence is
    /// (ADR-11, REQ-27).
    pub fn policy(&self) -> EvidencePolicy {
        self.policy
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

    /// How many corrections of the range are of a commit no sighting claims.
    /// They are in no share (ADR-73) and are counted here, so that they are not
    /// dropped unseen.
    pub fn unclaimed_corrections(&self) -> u64 {
        self.unclaimed
    }

    /// The share of the commits of the range linked by record, by estimate and
    /// not linked, worked out once (ADR-73).
    pub fn share(&self) -> &LinkShare {
        &self.share
    }

    /// The printed short hashes that name no commit, by reason, over the
    /// sightings of the range; worked out once (ADR-73).
    pub fn short_counts(&self) -> &ShortCounts {
        &self.short_counts
    }

    /// What the sightings of the range could not read (ADR-72, ADR-75): all the
    /// sightings of the ledger, or those of the one session.
    pub fn readings(&self) -> &Readings {
        &self.readings
    }

    /// How many commits of the range are linked to a run with no calls in the
    /// ledger (ADR-65). Their runs are in no part: there is no call to put in
    /// one.
    pub fn linked_without_calls(&self) -> u64 {
        self.linked_without_calls
    }

    /// The calls of the range, split by whether their run has a link: the whole,
    /// each run with its part, and each part, which add up to the whole.
    pub fn runs(&self) -> &Split<RunPart> {
        &self.runs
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

    /// Where its replacements lead, under the policy of the account.
    pub fn followed(&self) -> &'a Followed {
        self.followed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::HashLookup;
    use crate::domain::commit::fixtures::{amended, commit, made, object, short_of};
    use crate::domain::link::correction::Decision;
    use crate::domain::link::links::fixtures::{
        adding, identified, kept_sightings, ledger, seen, succeeded, unidentified,
    };
    use crate::domain::link::links::{Judgement, LinkedRun};
    use crate::domain::link::sighting::{CallEnd, CallSpan, Printed, SightingContent};
    use crate::domain::observation::{RunRef, SeenRun};
    use crate::domain::totals::{RunTotals, ScopeView};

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

    fn account(
        calls: Calls,
        contents: Vec<SightingContent>,
        policy: EvidencePolicy,
        session: Option<&str>,
    ) -> LinkAccount {
        let session = session.map(|text| SessionId::try_from(text).expect("a valid session id"));
        LinkAccount::of(
            calls,
            &kept_sightings(contents),
            &Corrections::default(),
            policy,
            session.as_ref(),
            &Pricing::NoTable,
        )
        .expect("fits")
    }

    fn parts(account: &LinkAccount) -> Vec<(String, RunPart)> {
        account
            .runs()
            .runs()
            .map(|(run, part, _)| (run.session().as_str().to_owned(), part))
            .collect()
    }

    #[test]
    fn a_run_is_with_a_link_when_a_counted_commit_is_linked_to_it_whatever_else_it_claimed() {
        let (s1, s2, s4) = (seen("s1"), seen("s2"), seen("s4"));
        let contents = vec![
            record(3, &s1, "t1"),
            // Run s1 also claims a commit that two runs claim, and loses it.
            estimate(5, &s1, "t2"),
            estimate(5, &s2, "t3"),
            // Run s4 has no call in the ledger.
            record(4, &s4, "t4"),
        ];
        let account = account(three_runs(), contents, EvidencePolicy::RecordsOnly, None);
        assert_eq!(
            parts(&account),
            vec![
                ("s1".to_owned(), RunPart::WithLink),
                ("s2".to_owned(), RunPart::WithoutLink),
                ("s3".to_owned(), RunPart::WithoutLink),
            ]
        );
        assert_eq!(account.linked_without_calls(), 1);
    }

    #[test]
    fn an_estimate_gives_a_run_a_link_only_when_estimates_count() {
        let s1 = seen("s1");
        for (policy, expected) in [
            (EvidencePolicy::RecordsOnly, RunPart::WithoutLink),
            (EvidencePolicy::WithEstimates, RunPart::WithLink),
        ] {
            let account = account(three_runs(), vec![estimate(3, &s1, "t1")], policy, None);
            let first = parts(&account).remove(0);
            assert_eq!(first, ("s1".to_owned(), expected), "{policy:?}");
            assert_eq!(account.policy(), policy);
        }
    }

    #[test]
    fn the_parts_are_the_calls_of_the_runs_with_and_without_a_link_and_add_up_to_the_whole() {
        let (s1, s3) = (seen("s1"), seen("s3"));
        let contents = vec![record(3, &s1, "t1"), record(4, &s3, "t2")];
        let account = account(three_runs(), contents, EvidencePolicy::RecordsOnly, None);
        let split = account.runs();
        let calls_of = |view: ScopeView<'_>| view.totals().calls();
        assert_eq!(calls_of(split.part(RunPart::WithLink)), 2);
        assert_eq!(calls_of(split.part(RunPart::WithoutLink)), 1);
        assert_eq!(calls_of(split.all()), 3);
        let tokens = |totals: &RunTotals| *totals.tokens().value();
        let with = tokens(split.part(RunPart::WithLink).totals());
        let without = tokens(split.part(RunPart::WithoutLink).totals());
        let whole = tokens(split.all().totals());
        assert_eq!(with.checked_add(&without), Ok(whole));
        for wanted in [RunPart::WithLink, RunPart::WithoutLink] {
            let of_runs: u64 = split
                .runs()
                .filter(|(_, part, _)| *part == wanted)
                .map(|(_, _, view)| view.totals().calls())
                .sum();
            assert_eq!(split.part(wanted).totals().calls(), of_runs, "{wanted:?}");
        }
    }

    #[test]
    fn the_range_of_a_session_has_the_judgements_of_the_whole_and_the_calls_of_the_session() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        // Run s2 only names a commit that run s1 made: two runs claim it.
        let contents = vec![
            record(3, &s1, "t1"),
            estimate(3, &s2, "t2"),
            record(4, &s2, "t3"),
        ];
        let whole = account(
            three_runs(),
            contents.clone(),
            EvidencePolicy::RecordsOnly,
            None,
        );
        let in_s1 = account(
            three_runs(),
            contents.clone(),
            EvidencePolicy::RecordsOnly,
            Some("s1"),
        );
        let in_s2 = account(
            three_runs(),
            contents,
            EvidencePolicy::RecordsOnly,
            Some("s2"),
        );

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
        assert_eq!(parts(&in_s1), vec![("s1".to_owned(), RunPart::WithoutLink)]);
        assert_eq!(in_s1.runs().all().totals().calls(), 1);
        assert_eq!(in_s2.runs().all().totals().calls(), 1);
        assert_eq!(whole.runs().all().totals().calls(), 3);
    }

    #[test]
    fn the_share_and_the_short_counts_are_those_of_the_links_of_the_range() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let contents = vec![
            record(3, &s1, "t1"),
            estimate(4, &s2, "t2"),
            unidentified(&s2, CallEnd::Succeeded(vec![unresolved()])),
        ];
        let sightings = kept_sightings(contents);
        let calls = three_runs();
        let policy = EvidencePolicy::WithEstimates;
        let none = Corrections::default();
        let whole = Links::of(&calls, &sightings, &none, policy);
        let in_s2 = whole.within(&SessionId::try_from("s2").expect("valid"));
        let pricing = Pricing::NoTable;

        let all = LinkAccount::of(calls.clone(), &sightings, &none, policy, None, &pricing)
            .expect("fits");
        assert_eq!(all.share(), &LinkShare::of(&whole));
        assert_eq!(all.short_counts(), &ShortCounts::of(&whole));
        assert_eq!(all.readings(), whole.readings());

        let session = SessionId::try_from("s2").expect("valid");
        let ranged = LinkAccount::of(calls, &sightings, &none, policy, Some(&session), &pricing)
            .expect("fits");
        assert_eq!(ranged.share(), &LinkShare::of(&in_s2));
        assert_eq!(ranged.short_counts(), &ShortCounts::of(&in_s2));
        assert_eq!(ranged.readings(), in_s2.readings());
        assert_ne!(ranged.share(), all.share());
    }

    #[test]
    fn where_replacements_lead_is_followed_under_the_policy_of_the_account() {
        let s1 = seen("s1");
        // Commit 1 is a record. Commit 2 amends it and is only added, not
        // named: an estimate, and so is the replacement.
        let first = record(1, &s1, "t1");
        let amend = identified(&s1, "t2", succeeded(&[]), adding(vec![amended(1, 2)]));
        for policy in [EvidencePolicy::RecordsOnly, EvidencePolicy::WithEstimates] {
            let account = account(
                three_runs(),
                vec![first.clone(), amend.clone()],
                policy,
                None,
            );
            let sightings = kept_sightings(vec![first.clone(), amend.clone()]);
            let replacements = Replacements::of(&sightings);
            let mut seen_commits = 0;
            for judged in account.commits() {
                assert_eq!(
                    judged.followed(),
                    &replacements.follow(judged.commit(), policy),
                    "{policy:?}"
                );
                seen_commits += 1;
            }
            assert_eq!(seen_commits, 2);
            let of_first = account
                .commits()
                .find(|judged| judged.commit() == &commit(1))
                .map(|judged| judged.followed().clone());
            match (policy, of_first) {
                (EvidencePolicy::RecordsOnly, Some(Followed::Uncounted { at, .. })) => {
                    assert_eq!(at, commit(1));
                }
                (EvidencePolicy::WithEstimates, Some(Followed::Stands { now, .. })) => {
                    assert_eq!(now, commit(2));
                }
                (_, other) => panic!("{policy:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_commit_is_judged_linked_or_not_as_the_rule_says_and_a_link_to_no_calls_is_told_apart() {
        let (s1, s9) = (seen("s1"), seen("s9"));
        let account = account(
            three_runs(),
            vec![record(3, &s1, "t1"), record(4, &s9, "t2")],
            EvidencePolicy::RecordsOnly,
            None,
        );
        let runs: Vec<LinkedRunKind> = account
            .commits()
            .filter_map(|judged| match judged.settled().decision() {
                Decision::Rule(Judgement::Linked(link)) => Some(match link.run() {
                    LinkedRun::Ledger(_) => LinkedRunKind::Ledger,
                    LinkedRun::NoCalls(_) => LinkedRunKind::NoCalls,
                }),
                _ => None,
            })
            .collect();
        assert_eq!(runs, vec![LinkedRunKind::Ledger, LinkedRunKind::NoCalls]);
        assert_eq!(account.linked_without_calls(), 1);
        // The run with no calls is in no part, so the parts hold the three runs
        // of the ledger and no other.
        assert_eq!(account.runs().runs().count(), 3);
    }

    #[derive(Debug, PartialEq, Eq)]
    enum LinkedRunKind {
        Ledger,
        NoCalls,
    }

    #[test]
    fn a_ledger_with_no_sighting_has_every_run_without_a_link_and_no_commit() {
        let account = account(three_runs(), vec![], EvidencePolicy::RecordsOnly, None);
        assert_eq!(account.commits().count(), 0);
        assert_eq!(account.share().total(), 0);
        assert_eq!(account.linked_without_calls(), 0);
        assert_eq!(account.runs().part(RunPart::WithLink).totals().calls(), 0);
        assert_eq!(
            account.runs().part(RunPart::WithoutLink).totals().calls(),
            3
        );
    }
}
