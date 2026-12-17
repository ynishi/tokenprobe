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
//!                          else Linkage::unlinked(run):
//!                          Unlinked(Sighted) when the ledger holds a commit
//!                                      sighting of its session
//!                          Unlinked(NotObserved) otherwise: no link, and no
//!                                      sighting of the session, so whether the
//!                                      run made a commit was not observed
//!
//! LinkAccount::run_part(run)             the same split, read for one run
//! LinkAccount::split(pricing, part_of)   the same range's calls, split by the
//!                                        caller's parts (outcomes); the caller
//!                                        is given each run, and asks
//!                                        Linkage::unlinked where it has no link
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
//! - A run with no link is told apart by `Linkage::unlinked` alone, from the
//!   sessions [`LinkAccount::of`] found a sighting for: it is without a link
//!   when the ledger holds a commit sighting of its session
//!   ([`KeptSightings::has_session`], over the whole ledger, so a session looked
//!   at alone is told the same), and not observed when it holds none. A run
//!   linked only by a correction has a link, so it is observed. A session the
//!   hook saw but in which no commit was made and no short hash named leaves no
//!   sighting (ADR-75), so it is not observed too: the safe side.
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

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::{Call, Calls};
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
/// REQ-13), and, when it has none, which place the run is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunPart {
    /// A commit counted under the policy is linked to the run.
    WithLink,
    /// No counted commit is linked to the run. Which of the two places it is
    /// in is decided once, where the links are worked out (ADR-89).
    Unlinked(UnlinkedRun),
}

/// The place of a run that no counted link names (ADR-89): the one value the
/// account of links and the account of outcomes both hold. It is made by
/// `Linkage::unlinked` alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnlinkedRun {
    /// The ledger holds a commit sighting of the run's session: the hook was at
    /// work there, and no counted link names the run. It made no commit, or
    /// only claimed what does not count.
    Sighted,
    /// The ledger holds no commit sighting of its session: whether the run made
    /// a commit was not observed (REQ-25, REQ-31).
    NotObserved,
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
    /// What gives a run of the range its part, kept so that a caller that
    /// splits the range itself can ask how a run with no link is told apart.
    linkage: Linkage,
    /// The part of each run with a call in the range: the one answer, read
    /// through [`LinkAccount::run_part`].
    runs: Split<RunPart>,
    /// The calls of the range, chosen once in [`LinkAccount::of`] and split
    /// from here alone, by [`LinkAccount::split`].
    range_calls: Calls,
}

/// What puts a run of the range in a part: the runs a counted link names and the
/// sessions of the range in which a commit sighting is kept. Made by
/// [`LinkAccount::of`] alone, from the range's own calls, and asked of the runs
/// of those calls alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Linkage {
    linked: BTreeSet<Run>,
    sighted: BTreeSet<SessionId>,
}

impl Linkage {
    /// The part of `run`, a run of the range: the one rule, for the split of the
    /// account and for the parts its callers build on it. It answers for any
    /// run, and a run of no call in the range is read as not observed, the
    /// place of what the account has not seen.
    pub(crate) fn part(&self, run: &Run) -> RunPart {
        if self.linked.contains(run) {
            RunPart::WithLink
        } else {
            RunPart::Unlinked(self.unlinked(run))
        }
    }

    /// The part of `run` when it has no counted link: the one owner of the rule
    /// that tells a run the hook saw at work from one nothing was observed of
    /// (ADR-89). It is asked only of a run the caller has no counted link for;
    /// it does not say whether the run has one.
    pub(crate) fn unlinked(&self, run: &Run) -> UnlinkedRun {
        if self.sighted.contains(run.session()) {
            UnlinkedRun::Sighted
        } else {
            UnlinkedRun::NotObserved
        }
    }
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
        // The one place a run is given its part: a counted link says it made a
        // commit; no link and a sighting of its session says the hook was at
        // work and the run made none; neither says nothing was observed.
        let linkage = Linkage {
            linked: links.linked_runs().into_iter().cloned().collect(),
            sighted: calls
                .iter()
                .map(Call::session)
                .filter(|session| sightings.has_session(session))
                .cloned()
                .collect(),
        };
        let runs = Totals::split(&calls, pricing, |run| linkage.part(run))?;
        Ok(LinkAccount {
            policy: links.policy(),
            judged,
            readings: links.readings().clone(),
            linked_without_calls: links.linked_without_calls(),
            unclaimed: links.unclaimed(),
            share,
            short_counts,
            linkage,
            runs,
            range_calls: calls,
        })
    }

    /// The part [`LinkAccount::runs`] put `run` in, none when the run has no
    /// call in the range. Read from the split itself, so there is no second
    /// answer to keep in step with it.
    pub fn run_part(&self, run: &Run) -> Option<RunPart> {
        self.runs.run_part(run)
    }

    /// The calls of the range split by `part_of`, as [`Totals::split`] splits
    /// them: the same calls [`LinkAccount::runs`] is split from, so that a use
    /// case that puts runs in parts of its own never chooses the range again
    /// (ADR-77). `part_of` is given each run alone, with no reading of whether
    /// it has a link: a caller that judges the links itself asks the account's
    /// linkage how a run with none is told apart, and only for a run it has no
    /// link for, so that it has no second answer to "has a link" to fold into
    /// its own.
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

    /// What gives each run of the range its part: kept by a use case that puts
    /// the calls of the range in parts of its own, call by call.
    pub(crate) fn linkage(&self) -> &Linkage {
        &self.linkage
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
    use crate::domain::link::correction::{
        Correction, CorrectionKey, Decision, KeptCorrection, Says,
    };
    use crate::domain::link::links::fixtures::{
        adding, identified, kept_sightings, ledger, seen, succeeded, unidentified,
    };
    use crate::domain::link::links::{Judgement, LinkedRun};
    use crate::domain::link::replacement::Stop;
    use crate::domain::link::sighting::{CallEnd, CallSpan, Printed, SightingContent};
    use crate::domain::observation::{RunRef, SeenRun};
    use crate::domain::time::Timestamp;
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
                // Run s2 claimed a commit and lost it: the hook was seen in its
                // session.
                ("s2".to_owned(), RunPart::Unlinked(UnlinkedRun::Sighted)),
                // No sighting of s3: it made no commit that was observed.
                ("s3".to_owned(), RunPart::Unlinked(UnlinkedRun::NotObserved)),
            ]
        );
        assert_eq!(account.linked_without_calls(), 1);
    }

    #[test]
    fn an_estimate_gives_a_run_a_link_only_when_estimates_count() {
        let s1 = seen("s1");
        for (policy, expected) in [
            (
                EvidencePolicy::RecordsOnly,
                RunPart::Unlinked(UnlinkedRun::Sighted),
            ),
            (EvidencePolicy::WithEstimates, RunPart::WithLink),
        ] {
            let account = account(three_runs(), vec![estimate(3, &s1, "t1")], policy, None);
            let first = parts(&account).remove(0);
            assert_eq!(first, ("s1".to_owned(), expected), "{policy:?}");
            assert_eq!(account.policy(), policy);
        }
    }

    #[test]
    fn the_parts_are_the_calls_of_the_runs_with_without_and_not_observed_and_add_up_to_the_whole() {
        let (s1, s2, s3) = (seen("s1"), seen("s2"), seen("s3"));
        // Run s2 only names a commit that run s3 also names, so neither has a
        // link; the hook was seen in both sessions.
        let contents = vec![
            record(3, &s1, "t1"),
            estimate(5, &s2, "t2"),
            estimate(5, &s3, "t3"),
        ];
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s3", RunRef::Main),
            ("s4", RunRef::Main),
        ]);
        let account = account(calls, contents, EvidencePolicy::RecordsOnly, None);
        let split = account.runs();
        let calls_of = |view: ScopeView<'_>| view.totals().calls();
        assert_eq!(calls_of(split.part(RunPart::WithLink)), 1);
        assert_eq!(
            calls_of(split.part(RunPart::Unlinked(UnlinkedRun::Sighted))),
            2
        );
        assert_eq!(
            calls_of(split.part(RunPart::Unlinked(UnlinkedRun::NotObserved))),
            1
        );
        assert_eq!(calls_of(split.all()), 4);
        let tokens = |totals: &RunTotals| *totals.tokens().value();
        let with = tokens(split.part(RunPart::WithLink).totals());
        let without = tokens(split.part(RunPart::Unlinked(UnlinkedRun::Sighted)).totals());
        let unseen = tokens(
            split
                .part(RunPart::Unlinked(UnlinkedRun::NotObserved))
                .totals(),
        );
        let whole = tokens(split.all().totals());
        let sum = with
            .checked_add(&without)
            .and_then(|sum| sum.checked_add(&unseen));
        assert_eq!(sum, Ok(whole));
        for wanted in [
            RunPart::WithLink,
            RunPart::Unlinked(UnlinkedRun::Sighted),
            RunPart::Unlinked(UnlinkedRun::NotObserved),
        ] {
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
        assert_eq!(
            parts(&in_s1),
            vec![("s1".to_owned(), RunPart::Unlinked(UnlinkedRun::Sighted))]
        );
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
                (
                    EvidencePolicy::RecordsOnly,
                    Some(Followed::Stopped {
                        stop: Stop::Uncounted { at, .. },
                        ..
                    }),
                ) => {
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
    fn a_ledger_with_no_sighting_has_every_run_not_observed_and_no_commit() {
        let account = account(three_runs(), vec![], EvidencePolicy::RecordsOnly, None);
        assert_eq!(account.commits().count(), 0);
        assert_eq!(account.share().total(), 0);
        assert_eq!(account.linked_without_calls(), 0);
        assert_eq!(account.runs().part(RunPart::WithLink).totals().calls(), 0);
        assert_eq!(
            account
                .runs()
                .part(RunPart::Unlinked(UnlinkedRun::Sighted))
                .totals()
                .calls(),
            0
        );
        assert_eq!(
            account
                .runs()
                .part(RunPart::Unlinked(UnlinkedRun::NotObserved))
                .totals()
                .calls(),
            3
        );
    }

    #[test]
    fn a_session_looked_at_alone_is_told_by_the_sightings_of_the_whole_ledger() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        // Run s1 made a commit, so the hook was seen in s1 and not in s2.
        let contents = vec![record(3, &s1, "t1"), estimate(4, &s1, "t2")];
        for (session, expected) in [
            ("s1", RunPart::WithLink),
            ("s2", RunPart::Unlinked(UnlinkedRun::NotObserved)),
            ("s3", RunPart::Unlinked(UnlinkedRun::NotObserved)),
        ] {
            let account = account(
                three_runs(),
                contents.clone(),
                EvidencePolicy::RecordsOnly,
                Some(session),
            );
            assert_eq!(
                parts(&account),
                vec![(session.to_owned(), expected)],
                "{session}"
            );
        }
        // A sighting that links nothing still shows the hook at work in its
        // session: s2 is seen only by an estimate that records only leaves out.
        let account = account(
            three_runs(),
            vec![estimate(5, &s2, "t3")],
            EvidencePolicy::RecordsOnly,
            Some("s2"),
        );
        assert_eq!(
            parts(&account),
            vec![("s2".to_owned(), RunPart::Unlinked(UnlinkedRun::Sighted))]
        );
    }

    #[test]
    fn a_run_linked_only_by_a_correction_is_observed_and_run_part_reads_the_same_map() {
        // Run s1 only names commit 4, and a person says run s2 made it. The
        // hook was never seen in s2, but the link is the observation.
        let s1 = seen("s1");
        let sightings = kept_sightings(vec![estimate(4, &s1, "t1")]);
        let correction = Correction::new(
            commit(4),
            None,
            seen("s2"),
            Says::Made,
            Timestamp::from_unix_nanos(1),
        );
        let corrections = Corrections::new(vec![KeptCorrection::new(
            CorrectionKey::from_sha256(&[1; 32]),
            correction,
        )])
        .expect("one chain");
        let account = LinkAccount::of(
            three_runs(),
            &sightings,
            &corrections,
            EvidencePolicy::WithEstimates,
            None,
            &Pricing::NoTable,
        )
        .expect("fits");
        assert_eq!(
            parts(&account),
            vec![
                ("s1".to_owned(), RunPart::Unlinked(UnlinkedRun::Sighted)),
                ("s2".to_owned(), RunPart::WithLink),
                ("s3".to_owned(), RunPart::Unlinked(UnlinkedRun::NotObserved)),
            ]
        );
        let main = |session: &str| {
            Run::new(
                SessionId::try_from(session).expect("a valid session id"),
                RunRef::Main,
            )
        };
        for (session, part) in parts(&account) {
            assert_eq!(account.run_part(&main(&session)), Some(part), "{session}");
        }
        assert_eq!(account.run_part(&main("s9")), None);
    }

    #[test]
    fn a_run_with_no_link_is_told_apart_by_unlinked_and_part_and_split_agree_with_it() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        // Run s1 made commit 3; run s2 only claimed what records leave out, and
        // the hook was seen in its session; run s3 was never seen.
        let account = account(
            three_runs(),
            vec![record(3, &s1, "t1"), estimate(5, &s2, "t2")],
            EvidencePolicy::RecordsOnly,
            None,
        );
        let main = |session: &str| {
            Run::new(
                SessionId::try_from(session).expect("a valid session id"),
                RunRef::Main,
            )
        };
        let linkage = account.linkage();
        assert_eq!(linkage.unlinked(&main("s2")), UnlinkedRun::Sighted);
        assert_eq!(linkage.unlinked(&main("s3")), UnlinkedRun::NotObserved);
        assert_eq!(linkage.part(&main("s1")), RunPart::WithLink);
        for session in ["s2", "s3"] {
            let run = main(session);
            assert_eq!(
                linkage.part(&run),
                RunPart::Unlinked(linkage.unlinked(&run))
            );
        }
        let by_split = account
            .split(&Pricing::NoTable, |run| linkage.part(run))
            .expect("fits");
        let runs_of = |split: &Split<RunPart>| -> Vec<(Run, RunPart)> {
            split
                .runs()
                .map(|(run, part, _)| (run.clone(), part))
                .collect()
        };
        assert_eq!(runs_of(&by_split), runs_of(account.runs()));
    }

    /// The part of a run with a link, as the output lists it first.
    fn part_with_link() -> RunPart {
        RunPart::WithLink
    }

    /// The part of a run with no counted link in a session with a commit
    /// sighting.
    fn part_sighted() -> RunPart {
        RunPart::Unlinked(UnlinkedRun::Sighted)
    }

    /// The part of a run with no counted link in a session with no commit
    /// sighting.
    fn part_not_observed() -> RunPart {
        RunPart::Unlinked(UnlinkedRun::NotObserved)
    }

    #[test]
    fn the_parts_of_a_run_are_ordered_as_the_output_lists_them() {
        // The derived order of the type is the order the parts are listed in, so
        // a change of the type cannot reorder what a caller walks by it. The
        // array is written here and not read from the type: no `ALL` exists for
        // it.
        let listed = [part_with_link(), part_sighted(), part_not_observed()];
        assert!(
            listed.windows(2).all(|pair| pair[0] < pair[1]),
            "{listed:?}"
        );
    }
}
