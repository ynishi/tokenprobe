//! The sightings a store hands over, the links worked out from them and the
//! calls of the ledger, and what could not be read (ADR-43, ADR-60, ADR-61,
//! ADR-65, ADR-71, ADR-72, ADR-73, ADR-75, ADR-11; REQ-10, REQ-12, REQ-27,
//! REQ-31).
//!
//! ```text
//! KeptSighting::new(first, later)  --> KeptSighting { sighting, Differing }
//! KeptSightings::new(kept*)        --> KeptSightings   each identity once, by name,
//!                                                      the claims worked out once
//!
//! ClaimIndex::of(sightings)                which commits are claimed, and by which runs
//!
//! Links::of(calls, sightings, corrections, policy)
//!                                          worked out by the one rule, over the whole
//!                                          ledger, and made only by `LinkAccount::of`
//!   commits: CommitHash -> Settled         the rule's judgement, and what the corrections
//!              the rule: Linked(Link { run, drawn, evidence })
//!                        Unlinked(SpansOverlap | SeveralRuns | RunAmbiguous | EstimateNotCounted)
//!   shorts:  (SightingName, ShortClaim)*   printed short hashes that name no commit
//!   readings: Readings                     what was not read
//!   claims, readings by session            what a range of one session is chosen by
//!   unclaimed                              corrections of commits no sighting claims
//!
//! resolve(seen, ledger runs)   --> the run of the ledger a hook's run is
//! bind(seen, strength, ..)     --> that run, counted or not under the policy
//!
//! Links::within(session)                   the commits a sighting of the session claims,
//!                                          and those a correction naming a run of the
//!                                          session decides, as the whole ledger judged them
//! ShortCounts::of(links)           --> short hashes that name no commit, by reason
//!
//! Makers::of(made link)            --> the tool calls that made a linked commit,
//!                                      with the run of that link:
//!                                      claims of the link's strength that rest on
//!                                      an entry added in the span (ADR-111)
//!                                      none: NotInSpan ; a correction's: Correction
//! ```
//!
//! The rule is the one in [`crate::domain::link`]; this module holds its values
//! and its entry points. Which table a commit is judged by is [`Links`]'s doc;
//! what the corrections of a commit decide after it is
//! [`settle`](super::correction::Settled)'s.
//! The links are made through [`LinkAccount::of`](crate::domain::link_account::LinkAccount::of),
//! which also chooses the range of a session.
//!
//! Invariants:
//!
//! - A [`KeptSighting`] has its difference worked out from the sightings put
//!   apart, so a sighting without the id of its call cannot say that another
//!   one differed.
//! - [`KeptSightings`] holds no identity twice.
//! - The constructors of what [`Links`] holds are private: a link, a reason and
//!   a claim come from the rule alone, and each reason holds what it rests on.
//! - Every count of what was not read, and of short hashes that name no commit,
//!   is worked out by one function (`Readings::add`, used by [`Readings::of`]
//!   and by the rule, and [`ShortCounts::of`]), and is added to by
//!   `call::increment`.
//! - A range of one session is chosen from the links of the whole ledger, never
//!   worked out from the session's sightings and calls alone (ADR-77): a commit
//!   is in the range when a sighting of the session claims it, or when a
//!   correction naming a run of the session decides it (ADR-79), and its
//!   judgement is the whole ledger's.
//! - Which commits are claimed, by which runs, and whether a sighting names a
//!   run, is decided by [`ClaimIndex`] alone; the commits [`Links`] judges are
//!   the keys of the one [`ClaimIndex`] it holds. In a claim's judgement this is
//!   the one place a sighting's claims are read.
//! - Whether a hook's run is a run of the ledger, and whether what it rests on
//!   counts under the policy, is `resolve` and `bind` alone, for the rule and
//!   for a correction.
//!
//! # Errors
//!
//! - [`KeptSightingError::OtherIdentity`]: a sighting put apart for a first one
//!   has another identity. The store paired the wrong sightings; find where it
//!   decides which are of one identity.
//! - [`KeptSightingsError::SameIdentity`]: two sightings have one identity. The
//!   store keeps the first and puts the others apart, so it hands over one; find
//!   where it keeps them.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::{Calls, increment};
use crate::domain::commit::{CommitHash, ObjectHash, UnresolvedReason};
use crate::domain::compare::Comparison;
use crate::domain::ids::SessionId;
use crate::domain::journal::{JournalReading, PlacedEntry, Unread};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Run, RunMatch, SeenRun};

use super::correction::{Corrections, Decision, MadeLink, Settled, settle};
use super::evidence::{Evidence, ShortClaim, SightingClaims, Strength};
use super::sighting::{
    CallKey, CommitSighting, JournalsRead, SightingContent, SightingField, SightingIdentity,
    SightingName,
};
use super::span::{SpanIndex, Standing};

/// A sighting as the store kept it, the first of its identity, with what later
/// sightings of the same identity said that differed (ADR-43, ADR-60, ADR-71).
/// Made by [`KeptSighting::new`] alone, which works the difference out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSighting {
    sighting: CommitSighting,
    differing: Differing,
}

impl KeptSighting {
    /// The first sighting of an identity, and the later ones the store put
    /// apart. The difference is worked out here by [`SightingContent::compare`]:
    /// the fields of every later sighting that differs, each once, in the order
    /// of the fields.
    ///
    /// # Errors
    ///
    /// [`KeptSightingError::OtherIdentity`]: a later sighting has another
    /// identity ([`SightingContent::identity`]) than the first.
    pub fn new(
        first: CommitSighting,
        later: Vec<CommitSighting>,
    ) -> Result<KeptSighting, KeptSightingError> {
        let mut fields: BTreeSet<SightingField> = BTreeSet::new();
        for (index, other) in later.iter().enumerate() {
            if other.content().identity() != first.content().identity() {
                return Err(KeptSightingError::OtherIdentity(index));
            }
            match first.content().compare(other.content()) {
                Comparison::Same => {}
                Comparison::Differs(differing) => {
                    fields.extend(differing.as_slice().iter().copied());
                }
            }
        }
        let differing = match NonEmpty::new(fields.into_iter().collect()) {
            Some(fields) => Differing::Received(fields),
            None => Differing::NoneReceived,
        };
        Ok(Self {
            sighting: first,
            differing,
        })
    }

    /// The first sighting of the identity.
    pub fn sighting(&self) -> &CommitSighting {
        &self.sighting
    }

    /// What the later sightings said that differed.
    pub fn differing(&self) -> &Differing {
        &self.differing
    }
}

/// Whether a later sighting of the same identity and different content was
/// received. Only a sighting identified by its call can have received one: two
/// sightings identified by their content and of one identity have equal
/// contents.
///
/// It is not a [`Comparison`]. It folds the
/// comparisons of the first sighting with every later one of its identity into
/// whether any differed and in which fields, which is what a link is marked by
/// (ADR-43).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Differing {
    /// No later sighting differed.
    NoneReceived,
    /// Later sightings differed in these fields, in the order of the fields;
    /// they are kept apart (ADR-43).
    Received(NonEmpty<SightingField>),
}

/// Why a sighting and the ones put apart for it cannot be made one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeptSightingError {
    /// The later sighting at this index has another identity than the first.
    #[error("a later sighting has another identity than the first")]
    OtherIdentity(usize),
}

/// The sightings the links are worked out from: each identity once (ADR-60),
/// in the order of their names, each with its claims worked out once. The links
/// worked out from it do not depend on the order the sightings were given in,
/// but for one thing: two sightings without the id of their call that share a
/// run and a time seen keep, between them, the order they were given in, and
/// that order shows only in the order of their short hashes in
/// [`Links::shorts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSightings(Vec<Claimed>);

/// One sighting with its claims, worked out by [`KeptSightings::new`] alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimed {
    kept: KeptSighting,
    claims: SightingClaims,
}

impl KeptSightings {
    /// Checks that no two sightings have one identity, puts them in order and
    /// works out the claims of each once.
    ///
    /// # Errors
    ///
    /// [`KeptSightingsError::SameIdentity`]: two sightings have one identity
    /// ([`SightingContent::identity`] equal: one call, or equal contents). The
    /// name in the error is the smallest name among all the sightings that have
    /// another of their identity, so it does not depend on the order they were
    /// given in.
    pub fn new(mut sightings: Vec<KeptSighting>) -> Result<KeptSightings, KeptSightingsError> {
        {
            let mut calls: BTreeMap<CallKey, SightingName> = BTreeMap::new();
            let mut contents: Vec<(&SightingContent, SightingName)> = Vec::new();
            let mut twins: Vec<SightingName> = Vec::new();
            for kept in &sightings {
                let name = kept.sighting().name();
                let first = match kept.sighting().content().identity() {
                    SightingIdentity::ByCall(key) => match calls.entry(key) {
                        Entry::Vacant(slot) => {
                            slot.insert(name.clone());
                            None
                        }
                        Entry::Occupied(slot) => Some(slot.get().clone()),
                    },
                    SightingIdentity::ByContent(content) => {
                        let found = contents
                            .iter()
                            .find(|(held, _)| *held == content)
                            .map(|(_, first)| first.clone());
                        if found.is_none() {
                            contents.push((content, name.clone()));
                        }
                        found
                    }
                };
                if let Some(first) = first {
                    twins.push(first);
                    twins.push(name);
                }
            }
            if let Some(name) = twins.into_iter().min() {
                return Err(KeptSightingsError::SameIdentity(name));
            }
        }
        sightings.sort_by_cached_key(|kept| kept.sighting().name());
        let claimed = sightings
            .into_iter()
            .map(|kept| {
                let claims = kept.sighting().content().claims();
                Claimed { kept, claims }
            })
            .collect();
        Ok(Self(claimed))
    }

    /// The sightings in the order of their names, each with its claims.
    pub fn iter(&self) -> std::slice::Iter<'_, Claimed> {
        self.0.iter()
    }

    /// Whether a sighting of `session` is kept: the hook was seen at work in it.
    /// A session that has none was not seen by the hook, or made no commit and
    /// named no short hash there (ADR-75), and the sightings cannot tell which.
    pub fn has_session(&self, session: &SessionId) -> bool {
        self.0
            .iter()
            .any(|claimed| claimed.kept().sighting().content().run().session() == session)
    }
}

impl Claimed {
    /// The sighting as the store kept it.
    pub fn kept(&self) -> &KeptSighting {
        &self.kept
    }

    /// What the sighting claims, worked out once.
    pub fn claims(&self) -> &SightingClaims {
        &self.claims
    }
}

/// Why sightings cannot be taken together.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeptSightingsError {
    /// Two sightings of one identity: the store keeps the first and puts the
    /// others apart (ADR-43, ADR-71), so it hands over one. The name is the
    /// smallest of the sightings that have another of their identity; two
    /// sightings of one name are not told apart by it.
    #[error("two sightings have one identity")]
    SameIdentity(SightingName),
}

/// Whether estimates count (ADR-11). Records only is the default of a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidencePolicy {
    /// Only a record counts.
    RecordsOnly,
    /// A record and an estimate count.
    WithEstimates,
}

impl EvidencePolicy {
    /// Both policies, in the order the output lists them.
    pub const ALL: [EvidencePolicy; 2] =
        [EvidencePolicy::RecordsOnly, EvidencePolicy::WithEstimates];
}

/// Whether evidence of one strength counts under a policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// It counts.
    Admitted,
    /// It does not count.
    Excluded,
}

impl EvidencePolicy {
    /// Whether evidence of this strength counts: the one place (ADR-11).
    pub fn admit(self, strength: Strength) -> Admission {
        match (self, strength) {
            (Self::RecordsOnly, Strength::Record) => Admission::Admitted,
            (Self::RecordsOnly, Strength::Estimate) => Admission::Excluded,
            (Self::WithEstimates, Strength::Record | Strength::Estimate) => Admission::Admitted,
        }
    }
}

/// The links worked out from the calls of the ledger and the sightings, or the
/// part of them a range of one session chooses (ADR-77).
///
/// Each commit claimed is judged once, by the first of these that holds:
///
/// | # | an entry it rests on is in another span | runs that claim it | the ledger's runs for the claiming run | the strongest evidence counts | judgement |
/// |---|---|---|---|---|---|
/// | 1 | yes | | | | `Unlinked(SpansOverlap)` |
/// | 2 | no | two or more | | | `Unlinked(SeveralRuns)` |
/// | 3 | no | one | several | | `Unlinked(RunAmbiguous)` |
/// | 4 | no | one | one, or none | no | `Unlinked(EstimateNotCounted)` |
/// | 5 | no | one | one, or none | yes | `Linked` |
///
/// A run with no calls in the ledger is kept as a link and told apart
/// ([`LinkedRun::NoCalls`], ADR-65).
///
/// They are worked out by one rule (ADR-61, ADR-65, ADR-70, ADR-72, ADR-11)
/// over every call and every sighting of the ledger, and by
/// [`LinkAccount::of`](crate::domain::link_account::LinkAccount::of) alone.
/// [`KeptSightings`] is in an order that does not depend on how the sightings
/// were given, so neither does the result, but for the order of
/// [`Links::shorts`] noted there.
///
/// What each commit's [`Settled`] says is that judgement, and what the
/// corrections of the commit decide after it (ADR-79). Which commits are
/// judged is the keys of the one [`ClaimIndex`] the links hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Links {
    commits: BTreeMap<CommitHash, Settled>,
    shorts: Vec<(SightingName, ShortClaim)>,
    policy: EvidencePolicy,
    readings: Readings,
    /// Which commits are claimed and by whom, for the whole ledger: what a range
    /// is chosen by.
    claims: ClaimIndex,
    /// How many corrections of a commit no sighting claims there are, by the
    /// session of the run each names.
    unclaimed: BTreeMap<SessionId, u64>,
    /// What each session's sightings could not read.
    readings_by_session: BTreeMap<SessionId, Readings>,
}

impl Links {
    /// Works out the links of the whole ledger by the table of [`Links`], and
    /// what the corrections decide after it; the one function that does.
    ///
    /// `calls` is every call of the ledger, `sightings` is every sighting and
    /// `corrections` every correction.
    pub(in crate::domain) fn of(
        calls: &Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
        policy: EvidencePolicy,
    ) -> Links {
        let index = SpanIndex::of(sightings);
        let ledger = ledger_runs(calls);
        let claims = ClaimIndex::of(sightings);
        let mut readings = Readings::default();
        let mut readings_by_session: BTreeMap<SessionId, Readings> = BTreeMap::new();
        let mut shorts = Vec::new();
        for claimed in sightings.iter() {
            let sighting = claimed.kept().sighting();
            let from = sighting.name();
            readings.add(sighting.content());
            readings_by_session
                .entry(from.session().clone())
                .or_default()
                .add(sighting.content());
            for claim in claimed.claims().shorts() {
                shorts.push((from.clone(), claim.clone()));
            }
        }
        let mut commits = BTreeMap::new();
        for (commit, claimants) in claims.claimants() {
            let rule = judge_commit(claimants, &index, &ledger, policy);
            let chain = corrections.chain(commit).to_vec();
            commits.insert(commit.clone(), settle(rule, chain, &ledger, policy));
        }
        let mut unclaimed: BTreeMap<SessionId, u64> = BTreeMap::new();
        for (commit, chain) in corrections.iter() {
            for kept in chain {
                let run = kept.correction().run();
                if claims.claim(commit.as_object(), run) == Claim::NoCommit {
                    increment(unclaimed.entry(run.session().clone()).or_default());
                }
            }
        }
        Links {
            commits,
            shorts,
            policy,
            readings,
            claims,
            unclaimed,
            readings_by_session,
        }
    }

    /// The links of the whole ledger kept to one session (ADR-77, ADR-79): the
    /// commits a sighting of `session` claims, whatever the strength of the
    /// claim and whatever the judgement, and the commits a correction naming a
    /// run of `session` decides, each as the whole ledger judged it; the short
    /// hashes of that session's sightings; the corrections of commits no
    /// sighting claims that name a run of the session; and what that session's
    /// sightings could not read.
    ///
    /// It takes nothing but the links of the whole ledger, so a range cannot be
    /// worked out from other calls or sightings. Kept to the same session again
    /// it gives the same links.
    pub(in crate::domain) fn within(&self, session: &SessionId) -> Links {
        let claimed = self.claims.of_session(session);
        let commits = self
            .commits
            .iter()
            .filter(|(commit, settled)| {
                claimed.contains(*commit)
                    || matches!(
                        settled.decision(),
                        Decision::Corrected { by, .. }
                            if by.correction().run().session() == session
                    )
            })
            .map(|(commit, settled)| (commit.clone(), settled.clone()))
            .collect();
        let shorts = self
            .shorts
            .iter()
            .filter(|(name, _)| name.session() == session)
            .cloned()
            .collect();
        let readings = self.readings_by_session.get(session);
        Links {
            commits,
            shorts,
            policy: self.policy,
            readings: readings.cloned().unwrap_or_default(),
            claims: self.claims.clone(),
            unclaimed: self
                .unclaimed
                .get(session)
                .map(|held| BTreeMap::from([(session.clone(), *held)]))
                .unwrap_or_default(),
            readings_by_session: readings
                .map(|held| BTreeMap::from([(session.clone(), held.clone())]))
                .unwrap_or_default(),
        }
    }

    /// Every commit claimed, each once, with what the rule and the corrections
    /// decided of it.
    pub fn commits(&self) -> &BTreeMap<CommitHash, Settled> {
        &self.commits
    }

    /// How many corrections there are of commits no sighting claims: they are in
    /// no share (ADR-73), and are counted here so that they are not dropped
    /// unseen.
    pub fn unclaimed(&self) -> u64 {
        self.unclaimed
            .values()
            .fold(0_u64, |sum, held| sum.saturating_add(*held))
    }

    /// The short hashes that name no commit (ADR-73), one for each sighting and
    /// short hash: in the order of the sightings' names and, within one
    /// sighting, as printed. Two sightings without the id of their call that
    /// have one run and one time seen keep the order they were given in.
    pub fn shorts(&self) -> &[(SightingName, ShortClaim)] {
        &self.shorts
    }

    /// The policy the links were worked out under, to be stated with them.
    pub fn policy(&self) -> EvidencePolicy {
        self.policy
    }

    /// The ledger's runs that have a link, after the corrections.
    pub fn linked_runs(&self) -> BTreeSet<&Run> {
        self.commits
            .values()
            .filter_map(|settled| match settled.linked() {
                Some((LinkedRun::Ledger(run), _)) => Some(run),
                Some((LinkedRun::NoCalls(_), _)) | None => None,
            })
            .collect()
    }

    /// How many commits are linked to a run that has no calls in the ledger
    /// (ADR-65), after the corrections: links that [`Links::linked_runs`] does
    /// not hold.
    pub fn linked_without_calls(&self) -> u64 {
        let mut linked = 0;
        for settled in self.commits.values() {
            if let Some((LinkedRun::NoCalls(_), _)) = settled.linked() {
                increment(&mut linked);
            }
        }
        linked
    }

    /// How many sightings read no journal, and how many journals said what: over
    /// the sightings of these links, which are the sightings of one session for
    /// a range of one session.
    pub fn readings(&self) -> &Readings {
        &self.readings
    }
}

/// What the rule says of one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judgement {
    /// The commit is linked to one run.
    Linked(Link),
    /// The commit is not linked, for this reason.
    Unlinked(UnlinkedReason),
}

/// A commit linked to a run, with every claim it rests on (REQ-10, REQ-27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    run: LinkedRun,
    drawn: NonEmpty<Drawn>,
    evidence: Evidence,
}

impl Link {
    /// The run the commit is linked to.
    pub fn run(&self) -> &LinkedRun {
        &self.run
    }

    /// Every claim of the run on the commit, in the order of the sightings.
    pub fn drawn(&self) -> &NonEmpty<Drawn> {
        &self.drawn
    }

    /// The evidence the link rests on: the strongest of the claims (ADR-61: one
    /// link, the stronger evidence), as `strongest` chose it when the link was
    /// made.
    pub fn evidence(&self) -> &Evidence {
        &self.evidence
    }
}

/// The strongest of the claims, by `Evidence::strength`: the first of them, in
/// the order of the sightings, on a tie. The one statement of "the stronger
/// evidence" (ADR-61). It takes the first claim apart from the others, so that
/// there is always one to give.
fn strongest<'a>(first: &'a Drawn, rest: &'a [Drawn]) -> &'a Drawn {
    rest.iter().fold(first, |best, next| {
        if next.evidence.strength() > best.evidence.strength() {
            next
        } else {
            best
        }
    })
}

/// The run of a link (ADR-65).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkedRun {
    /// The one run of the ledger the hook's run is.
    Ledger(Run),
    /// No run of the ledger matched: the link is kept and counted as such.
    NoCalls(SeenRun),
}

impl LinkedRun {
    /// The run as a hook names it: its session and its place (ADR-65), what a
    /// tool call of the run is named with ([`Run::seen`] for a run of the
    /// ledger).
    pub fn seen(&self) -> SeenRun {
        match self {
            LinkedRun::Ledger(run) => run.seen(),
            LinkedRun::NoCalls(seen) => seen.clone(),
        }
    }
}

/// The tool calls that made a linked commit, as its link knows them (ADR-111).
///
/// Made by [`Makers::of`] alone, the one place that says which claims made a
/// commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Makers<'a> {
    /// The claims of the link's own strength (ADR-61: one link, the stronger
    /// evidence) that rest on an entry added in the call's span, with the run
    /// of the link as a hook names it. Never empty.
    Calls {
        /// The run of the link itself ([`MadeLink::run`]): never another
        /// run. A hook names it as [`LinkedRun::seen`] says.
        run: &'a LinkedRun,
        /// The claims read as made by a tool call, in the order of the
        /// sightings.
        makers: NonEmpty<Maker<'a>>,
    },
    /// Every claim of the link's strength rests on the output alone
    /// (`maker_not_in_span`): a call that prints a hash did not make the
    /// commit.
    NotInSpan,
    /// A correction made the link: it has no claim (ADR-79,
    /// `linked_by_correction`).
    Correction,
}

/// One claim read as made by a tool call: the claim, and the session and the
/// id of the call its sighting names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Maker<'a> {
    claim: &'a Drawn,
    key: &'a CallKey,
}

impl<'a> Makers<'a> {
    /// The tool calls that made the commit `made` links, with the run of that
    /// same link ([`MadeLink::run`]): no run is taken from anywhere else. The
    /// one place that says which claims made a commit (ADR-111).
    ///
    /// A claim is a maker when its evidence is as strong as the link's and
    /// rests on an entry added in the call's span
    /// ([`Evidence::held`] is not empty: `NamedAndAdded`, `AddedOnly`,
    /// `AddedInFailedCall`). A claim that rests on the output alone
    /// (`NamedOnly`) made nothing, and a claim weaker than the link is not
    /// read. A claim that rests on an entry always comes from a sighting with
    /// the id of its call, which reads the journals (ADR-61); one without it is
    /// never a maker.
    pub fn of(made: &MadeLink<'a>) -> Self {
        let run = made.run();
        let link = match *made {
            MadeLink::Sightings(link) => link,
            MadeLink::Correction { .. } => return Makers::Correction,
        };
        let strength = link.evidence().strength();
        let makers: Vec<Maker<'a>> = link
            .drawn()
            .as_slice()
            .iter()
            .filter(|claim| {
                claim.evidence().strength() == strength && !claim.evidence().held().is_empty()
            })
            .filter_map(|claim| match claim.from() {
                SightingName::Identified(key) => Some(Maker { claim, key }),
                SightingName::Unidentified { .. } => None,
            })
            .collect();
        match NonEmpty::new(makers) {
            Some(makers) => Makers::Calls { run, makers },
            None => Makers::NotInSpan,
        }
    }
}

impl<'a> Maker<'a> {
    /// The claim.
    pub fn claim(&self) -> &'a Drawn {
        self.claim
    }

    /// The session and the id of the tool call that made the commit.
    pub fn key(&self) -> &'a CallKey {
        self.key
    }
}

/// One claim on a commit, with the sighting it came from (REQ-27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    from: SightingName,
    evidence: Evidence,
    differing: Differing,
}

impl Drawn {
    /// The sighting the claim came from.
    pub fn from(&self) -> &SightingName {
        &self.from
    }

    /// The evidence the claim rests on.
    pub fn evidence(&self) -> &Evidence {
        &self.evidence
    }

    /// Whether a later sighting of the same identity differed (ADR-43).
    pub fn differing(&self) -> &Differing {
        &self.differing
    }
}

/// Why a commit is not linked. The reasons are judged in the order declared, and
/// each means that the ones before it did not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlinkedReason {
    /// An entry that adds the commit lies in the spans of two or more calls
    /// (ADR-61, ADR-68).
    SpansOverlap {
        /// The entries held by two or more spans, each with the sightings that
        /// hold it. They name the holders of an entry, not everyone who claims
        /// the commit.
        entries: NonEmpty<SharedEntry>,
        /// Every claim on the commit, whether or not its sighting holds one of
        /// `entries`, kept by run: one or more runs, in the order of each run's
        /// first sighting, each with all its claims. A claim that only names the
        /// commit is among them.
        claims: NonEmpty<RunClaims>,
    },
    /// Two or more runs claim the commit, as a record or as an estimate (ADR-61,
    /// REQ-12).
    SeveralRuns {
        /// The first run that claims it, in the order of the sightings.
        first: RunClaims,
        /// The other runs, in that order; there is at least one.
        rest: NonEmpty<RunClaims>,
    },
    /// One run claims it, and it matches two or more runs of the ledger (ADR-65,
    /// REQ-12).
    RunAmbiguous {
        /// The run the hook named.
        seen: SeenRun,
        /// The first run of the ledger it matches, in the order of [`Run`].
        first: Run,
        /// The others, in that order; there is at least one.
        rest: NonEmpty<Run>,
        /// Every claim of the run on the commit.
        drawn: NonEmpty<Drawn>,
    },
    /// The evidence is an estimate and estimates do not count (ADR-11).
    EstimateNotCounted {
        /// The run the commit would be linked to.
        run: LinkedRun,
        /// Every claim of the run on the commit.
        drawn: NonEmpty<Drawn>,
    },
}

/// One entry held by two or more sightings' spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedEntry {
    entry: PlacedEntry,
    first: SightingName,
    rest: NonEmpty<SightingName>,
}

impl SharedEntry {
    /// Made by the one function that decides it, in the module that collects
    /// the spans.
    pub(super) fn new(
        entry: PlacedEntry,
        first: SightingName,
        rest: NonEmpty<SightingName>,
    ) -> SharedEntry {
        Self { entry, first, rest }
    }

    /// The entry.
    pub fn entry(&self) -> &PlacedEntry {
        &self.entry
    }

    /// The first sighting that holds it, in the order of the sightings.
    pub fn first(&self) -> &SightingName {
        &self.first
    }

    /// The others, in that order; there is at least one.
    pub fn rest(&self) -> &NonEmpty<SightingName> {
        &self.rest
    }
}

/// Every claim of one run on one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunClaims {
    run: SeenRun,
    drawn: NonEmpty<Drawn>,
}

impl RunClaims {
    /// The run the hook named.
    pub fn run(&self) -> &SeenRun {
        &self.run
    }

    /// Its claims, in the order of the sightings.
    pub fn drawn(&self) -> &NonEmpty<Drawn> {
        &self.drawn
    }
}

/// The claims of one run on one commit, the first apart from the others so that
/// there is always a first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RunDrawn {
    run: SeenRun,
    first: Drawn,
    rest: Vec<Drawn>,
}

impl RunDrawn {
    fn new(run: &SeenRun, drawn: Drawn) -> RunDrawn {
        Self {
            run: run.clone(),
            first: drawn,
            rest: Vec::new(),
        }
    }

    fn all(&self) -> impl Iterator<Item = &Drawn> {
        std::iter::once(&self.first).chain(&self.rest)
    }

    fn into_drawn(self) -> NonEmpty<Drawn> {
        NonEmpty::with_head(self.first, self.rest)
    }

    fn into_claims(self) -> RunClaims {
        RunClaims {
            run: self.run,
            drawn: NonEmpty::with_head(self.first, self.rest),
        }
    }
}

/// The runs that claim one commit, the first apart from the others so that
/// there is always a first, in the order of the sightings.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Claimants {
    first: RunDrawn,
    rest: Vec<RunDrawn>,
}

impl Claimants {
    fn new(run: &SeenRun, drawn: Drawn) -> Claimants {
        Self {
            first: RunDrawn::new(run, drawn),
            rest: Vec::new(),
        }
    }

    /// Puts the claim with the other claims of its run, or makes it the first of
    /// a run that has none yet.
    fn add(&mut self, run: &SeenRun, drawn: Drawn) {
        for claims in std::iter::once(&mut self.first).chain(self.rest.iter_mut()) {
            if &claims.run == run {
                claims.rest.push(drawn);
                return;
            }
        }
        self.rest.push(RunDrawn::new(run, drawn));
    }
}

impl Claimants {
    /// Every run that claims the commit, each with its claims, in the order of
    /// the sightings.
    fn runs(&self) -> impl Iterator<Item = &RunDrawn> {
        std::iter::once(&self.first).chain(&self.rest)
    }
}

/// Which commits the sightings of a ledger claim and which runs claim each, and
/// which runs a sighting names: the one place these are decided, so that the
/// links and the acceptance of a correction answer from one value. In the
/// judgement of a claim it is the one place a sighting's claims are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimIndex {
    commits: BTreeMap<CommitHash, Claimants>,
    runs: BTreeSet<SeenRun>,
}

/// What the claims of a ledger say of a commit named by a hash and a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Claim {
    /// No sighting claims a commit of this name.
    NoCommit,
    /// The commit is claimed, and the run is not among the runs that claim it.
    OtherRuns(CommitHash),
    /// The commit is claimed by the run, among others perhaps.
    ByRun(CommitHash),
}

/// Whether a sighting of the ledger names a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SightingRun {
    /// A sighting of the ledger names the run, whatever it claims.
    Named,
    /// No sighting names it.
    NotNamed,
}

impl ClaimIndex {
    /// The claims of every sighting: each commit with the runs that claim it and
    /// their claims, in the order of the sightings, and every run a sighting
    /// names.
    pub fn of(sightings: &KeptSightings) -> ClaimIndex {
        let mut commits: BTreeMap<CommitHash, Claimants> = BTreeMap::new();
        let mut runs = BTreeSet::new();
        for claimed in sightings.iter() {
            let sighting = claimed.kept().sighting();
            let from = sighting.name();
            let run = sighting.content().run();
            runs.insert(run.clone());
            for (commit, evidence) in claimed.claims().commits() {
                let drawn = Drawn {
                    from: from.clone(),
                    evidence: evidence.clone(),
                    differing: claimed.kept().differing().clone(),
                };
                match commits.entry(commit.clone()) {
                    Entry::Vacant(slot) => {
                        slot.insert(Claimants::new(run, drawn));
                    }
                    Entry::Occupied(mut slot) => slot.get_mut().add(run, drawn),
                }
            }
        }
        ClaimIndex { commits, runs }
    }

    /// What the claims say of the commit named `object` and of `run`.
    ///
    /// The commit is found by comparing names with the commits claimed, and
    /// is returned as it was claimed: `CommitHash::from_object` states that the
    /// repository said an object is a commit, which nothing here knows.
    pub fn claim(&self, object: &ObjectHash, run: &SeenRun) -> Claim {
        let Some((commit, claimants)) = self
            .commits
            .iter()
            .find(|(commit, _)| commit.as_object() == object)
        else {
            return Claim::NoCommit;
        };
        if claimants.runs().any(|claims| &claims.run == run) {
            Claim::ByRun(commit.clone())
        } else {
            Claim::OtherRuns(commit.clone())
        }
    }

    /// Whether a sighting of the ledger names `run`.
    pub fn run(&self, run: &SeenRun) -> SightingRun {
        if self.runs.contains(run) {
            SightingRun::Named
        } else {
            SightingRun::NotNamed
        }
    }

    /// Every commit claimed, each with the runs that claim it: what [`Links::of`]
    /// judges.
    fn claimants(&self) -> impl Iterator<Item = (&CommitHash, &Claimants)> {
        self.commits.iter()
    }

    /// The commits a claim of `session` is on: the one way the session of a
    /// claim is told, from the name of the sighting it came from.
    fn of_session(&self, session: &SessionId) -> BTreeSet<&CommitHash> {
        self.commits
            .iter()
            .filter(|(_, claimants)| {
                claimants
                    .runs()
                    .any(|claims| claims.all().any(|drawn| drawn.from.session() == session))
            })
            .map(|(commit, _)| commit)
            .collect()
    }
}

/// The runs of the ledger: every run a call of it is in.
pub(super) fn ledger_runs(calls: &Calls) -> BTreeSet<Run> {
    calls.iter().map(|call| call.in_run()).collect()
}

/// Which run of the ledger a hook's run is (ADR-65).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Resolved {
    /// One run of the ledger, or none: the run is kept as such.
    Run(LinkedRun),
    /// Two or more runs of the ledger.
    Ambiguous {
        /// The first, in the order of [`Run`].
        first: Run,
        /// The others, in that order.
        rest: NonEmpty<Run>,
    },
}

/// Which run of `ledger` the hook's run `seen` is: the one place a hook's run is
/// put to the runs of a ledger.
pub(super) fn resolve<'a>(seen: &SeenRun, ledger: impl IntoIterator<Item = &'a Run>) -> Resolved {
    match seen.match_in(ledger) {
        RunMatch::Several { first, rest } => Resolved::Ambiguous { first, rest },
        RunMatch::One(run) => Resolved::Run(LinkedRun::Ledger(run)),
        RunMatch::NoCalls => Resolved::Run(LinkedRun::NoCalls(seen.clone())),
    }
}

/// A hook's run put to the runs of the ledger and to the policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Bound {
    /// The run, and evidence of this strength counts.
    Counted(LinkedRun),
    /// The run, and evidence of this strength does not count.
    NotCounted(LinkedRun),
    /// The hook's run is two or more runs of the ledger.
    Ambiguous {
        /// The first, in the order of [`Run`].
        first: Run,
        /// The others, in that order.
        rest: NonEmpty<Run>,
    },
}

/// A hook's run `seen`, resolved against `ledger`, and whether evidence of
/// `strength` counts under `policy`: the one place both are decided, for the
/// rule and for a correction.
pub(super) fn bind(
    seen: &SeenRun,
    strength: Strength,
    ledger: &BTreeSet<Run>,
    policy: EvidencePolicy,
) -> Bound {
    match resolve(seen, ledger) {
        Resolved::Ambiguous { first, rest } => Bound::Ambiguous { first, rest },
        Resolved::Run(run) => match policy.admit(strength) {
            Admission::Admitted => Bound::Counted(run),
            Admission::Excluded => Bound::NotCounted(run),
        },
    }
}

/// What the rule says of one commit: the first of the rows of [`Links`] that
/// holds. It is called by [`Links::of`] alone.
fn judge_commit(
    claimants: &Claimants,
    index: &SpanIndex,
    ledger: &BTreeSet<Run>,
    policy: EvidencePolicy,
) -> Judgement {
    let first = &claimants.first;
    let rest = &claimants.rest;
    let mut shared: Vec<SharedEntry> = Vec::new();
    for claims in claimants.runs() {
        for drawn in claims.all() {
            match index.standing(&drawn.evidence) {
                Standing::Alone(_) => {}
                Standing::Shared(entries) => {
                    for entry in entries.as_slice() {
                        if !shared.contains(entry) {
                            shared.push(entry.clone());
                        }
                    }
                }
            }
        }
    }
    if let Some(entries) = NonEmpty::new(shared) {
        let claims = NonEmpty::with_head(
            first.clone().into_claims(),
            rest.iter().cloned().map(RunDrawn::into_claims).collect(),
        );
        return Judgement::Unlinked(UnlinkedReason::SpansOverlap { entries, claims });
    }
    let others: Vec<RunClaims> = rest.iter().cloned().map(RunDrawn::into_claims).collect();
    match NonEmpty::new(others) {
        Some(rest) => Judgement::Unlinked(UnlinkedReason::SeveralRuns {
            first: first.clone().into_claims(),
            rest,
        }),
        None => judge_run(first, ledger, policy),
    }
}

/// What the rule says of a commit that one run claims, with the run matched to
/// the ledger and the strongest evidence put to the policy, by `bind`.
fn judge_run(claims: &RunDrawn, ledger: &BTreeSet<Run>, policy: EvidencePolicy) -> Judgement {
    let evidence = strongest(&claims.first, &claims.rest).evidence.clone();
    let drawn = claims.clone().into_drawn();
    match bind(&claims.run, evidence.strength(), ledger, policy) {
        Bound::Ambiguous { first, rest } => Judgement::Unlinked(UnlinkedReason::RunAmbiguous {
            seen: claims.run.clone(),
            first,
            rest,
            drawn,
        }),
        Bound::Counted(run) => Judgement::Linked(Link {
            run,
            drawn,
            evidence,
        }),
        Bound::NotCounted(run) => {
            Judgement::Unlinked(UnlinkedReason::EstimateNotCounted { run, drawn })
        }
    }
}

/// How many sightings read no journal, by why, and what the journals of the
/// others said: those whose position held (entries added or none) and, apart,
/// those that gave no span, by why (ADR-61, ADR-72; REQ-31: what was not read is
/// told from what was read and held nothing).
///
/// The counts are over the sightings kept, which are not every call (ADR-75): a
/// journal in a state that [`SightingContent::keeping`] counts for nothing is in
/// them only through a sighting kept for another reason.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readings {
    no_call_id: u64,
    no_mark: u64,
    mark_elsewhere: u64,
    repository_unread: u64,
    read: u64,
    unread: BTreeMap<Unread, u64>,
}

impl Readings {
    /// The counts over `sightings`: each one counted by `Readings::add`, the one
    /// place the counts are worked out.
    pub fn of(sightings: &KeptSightings) -> Readings {
        let mut readings = Readings::default();
        for claimed in sightings.iter() {
            readings.add(claimed.kept().sighting().content());
        }
        readings
    }

    /// Counts one sighting: by [`SightingContent::journals`], and each journal of
    /// those that read them by
    /// [`JournalSpans::readings`](crate::domain::journal::JournalSpans::readings);
    /// one is added by `call::increment`. A sighting that found a mark of another
    /// repository, or that could not read the repository, is one count of its own
    /// and adds none among the journals (ADR-75).
    fn add(&mut self, content: &SightingContent) {
        match content.journals() {
            JournalsRead::NoCallId => increment(&mut self.no_call_id),
            JournalsRead::NoMark => increment(&mut self.no_mark),
            JournalsRead::MarkElsewhere => increment(&mut self.mark_elsewhere),
            JournalsRead::RepositoryUnread => increment(&mut self.repository_unread),
            JournalsRead::Read(spans) => {
                for (_, reading) in spans.readings() {
                    match reading {
                        JournalReading::Read => increment(&mut self.read),
                        JournalReading::Unread(why) => {
                            increment(self.unread.entry(why).or_default());
                        }
                    }
                }
            }
        }
    }

    /// Sightings whose hook input had no id of the call (ADR-61).
    pub fn no_call_id(&self) -> u64 {
        self.no_call_id
    }

    /// Sightings whose call found no mark (ADR-61).
    pub fn no_mark(&self) -> u64 {
        self.no_mark
    }

    /// Sightings whose call found a mark taken in another repository (ADR-75).
    pub fn mark_elsewhere(&self) -> u64 {
        self.mark_elsewhere
    }

    /// Sightings whose call found a mark and could not read the repository at the
    /// hook after it (ADR-75).
    pub fn repository_unread(&self) -> u64 {
        self.repository_unread
    }

    /// Journals whose position held: the journal was read, with entries added or
    /// none.
    pub fn read(&self) -> u64 {
        self.read
    }

    /// Journals that gave no span, by why; a reason with none is absent.
    pub fn unread(&self) -> &BTreeMap<Unread, u64> {
        &self.unread
    }
}

/// Why a printed short hash names no commit, as it is counted (ADR-60, ADR-73).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShortReason {
    /// The repository found no object.
    NotFound,
    /// The repository listed two or more objects.
    Several,
    /// The repository found one object, and it is not a commit.
    NotACommit,
    /// The repository's answer could not be read, or the repository could not be
    /// asked.
    Unanswered,
}

impl ShortReason {
    /// Every reason, in the order declared: what an output that writes a count
    /// for each reason, 0 included, goes through.
    pub const ALL: [ShortReason; 4] = [
        ShortReason::NotFound,
        ShortReason::Several,
        ShortReason::NotACommit,
        ShortReason::Unanswered,
    ];
}

/// The number of printed short hashes that name no commit, by reason: each
/// sighting's short hash once, so one printed by two calls counts twice
/// (ADR-73).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShortCounts(BTreeMap<ShortReason, u64>);

impl ShortCounts {
    /// Counts [`Links::shorts`]: the one match on [`ShortClaim`] and
    /// [`UnresolvedReason`] for counting, with no catch-all arm, so a new reason
    /// fails to compile here. One is added by `call::increment`.
    pub fn of(links: &Links) -> ShortCounts {
        let mut counts: BTreeMap<ShortReason, u64> = BTreeMap::new();
        for (_, claim) in links.shorts() {
            let reason = match claim {
                ShortClaim::Unresolved { why, .. } => match why {
                    UnresolvedReason::NotFound => ShortReason::NotFound,
                    UnresolvedReason::Several { .. } => ShortReason::Several,
                    UnresolvedReason::NotACommit(_) => ShortReason::NotACommit,
                },
                ShortClaim::Unanswered(_) => ShortReason::Unanswered,
            };
            increment(counts.entry(reason).or_default());
        }
        Self(counts)
    }

    /// The counts by reason; a reason with none is absent.
    pub fn by_reason(&self) -> &BTreeMap<ShortReason, u64> {
        &self.0
    }
}

/// Builders of sightings, journals and a ledger for the tests of the modules of
/// links.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::num::NonZeroU64;

    use crate::domain::call::{Calls, Received};
    use crate::domain::commit::fixtures::{commit, made, object, short_of};
    use crate::domain::commit::{
        Candidate, CommitHash, HashLookup, JournalEntry, ObjectHash, ShortHash,
    };
    use crate::domain::ids::{SessionId, ToolCallId};
    use crate::domain::journal::{
        HeadMarks, JournalId, JournalMark, JournalPlace, JournalSpans, JournalsNow, NowState,
        Position, Tail,
    };
    use crate::domain::kind::EventKind;
    use crate::domain::link::sighting::{
        CallEnd, CallSpan, CommitSighting, Printed, SightedCall, SightingContent,
    };
    use crate::domain::nonempty::NonEmpty;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::observation::{RunRef, SeenPlace, SeenRun};
    use crate::domain::time::Timestamp;

    use super::{KeptSighting, KeptSightings};

    pub(crate) fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("a valid session id")
    }

    pub(crate) fn tool(text: &str) -> ToolCallId {
        ToolCallId::try_from(text).expect("a valid tool call id")
    }

    pub(crate) fn journal(byte: u8) -> JournalId {
        JournalId::from_sha256(&[byte; 32])
    }

    pub(crate) fn place(n: u64) -> JournalPlace {
        JournalPlace::new(NonZeroU64::new(n).expect("a place is 1 or more"))
    }

    /// The main run of the session `text`, as a hook names it.
    pub(crate) fn seen(text: &str) -> SeenRun {
        SeenRun::new(session(text), SeenPlace::Main)
    }

    /// The run of the agent `id` in the session `text`, as a hook names it.
    pub(crate) fn seen_agent(text: &str, id: &str) -> SeenRun {
        SeenRun::new(session(text), SeenPlace::Agent(agent(id)))
    }

    /// The run of the agent `id`, started by `parent` or by the main run.
    pub(crate) fn agent_run(id: &str, parent: Option<&str>) -> RunRef {
        RunRef::from_ids(Some(agent(id)), parent.map(agent)).expect("a valid run")
    }

    /// The entry every journal of a test has at its position, at place 3.
    pub(crate) fn newest() -> JournalEntry {
        made(Some(1), 2)
    }

    pub(crate) fn kept_at_three() -> JournalMark {
        JournalMark::Kept(Position::new(place(3), newest()))
    }

    /// What the reader answers when the position held and `entries` were added.
    pub(crate) fn gained(entries: Vec<JournalEntry>) -> Tail {
        let mut read = vec![newest()];
        read.extend(entries);
        Tail::Entries(read)
    }

    /// What the journals said: the marks of the journals, the journals listed
    /// now, and what the reader answered for each journal asked (a journal with
    /// no answer is unreadable).
    pub(crate) fn spans_from(
        marks: Vec<(u8, JournalMark)>,
        now: Vec<(u8, NowState)>,
        answers: Vec<(u8, Tail)>,
    ) -> JournalSpans {
        let marks: Vec<(JournalId, JournalMark)> = marks
            .into_iter()
            .map(|(id, mark)| (journal(id), mark))
            .collect();
        let marks = HeadMarks::new(NonEmpty::new(marks).expect("a journal")).expect("each once");
        let now: Vec<(JournalId, NowState)> = now
            .into_iter()
            .map(|(id, state)| (journal(id), state))
            .collect();
        let now = JournalsNow::new(now).expect("each once");
        marks.since(&now, |question| {
            answers
                .iter()
                .find(|(id, _)| &journal(*id) == question.journal())
                .map(|(_, tail)| tail.clone())
                .unwrap_or(Tail::Unreadable)
        })
    }

    /// What the journals said when each journal had its position at place 3 and
    /// the reader answered as given.
    pub(crate) fn spans(journals: Vec<(u8, Tail)>) -> JournalSpans {
        let marks = journals
            .iter()
            .map(|(id, _)| (*id, kept_at_three()))
            .collect();
        spans_from(marks, vec![], journals)
    }

    /// The span of a call that found journal 1 with `entries` added.
    pub(crate) fn adding(entries: Vec<JournalEntry>) -> CallSpan {
        CallSpan::Journals(spans(vec![(1, gained(entries))]))
    }

    /// What the repository answered for the first 7 characters of commit
    /// `byte`: that commit.
    pub(crate) fn printed(byte: u8) -> Printed {
        let asked = short_of(&object(byte), 7);
        let candidates = vec![Candidate::Commit(commit(byte))];
        Printed::Answered(HashLookup::new(asked, candidates).expect("a prefix"))
    }

    /// A call that succeeded and printed the summary lines of these commits.
    pub(crate) fn succeeded(named: &[u8]) -> CallEnd {
        CallEnd::Succeeded(named.iter().map(|byte| printed(*byte)).collect())
    }

    /// A commit whose name begins with `asked` and goes on with `fill`: two of
    /// them are different commits that one short hash names.
    pub(crate) fn sharing(asked: &ShortHash, fill: char) -> CommitHash {
        let rest = fill.to_string().repeat(40 - asked.as_str().len());
        let text = format!("{}{rest}", asked.as_str());
        let object = ObjectHash::try_from(text.as_str()).expect("a valid object hash");
        CommitHash::from_object(object)
    }

    pub(crate) fn identified(
        run: &SeenRun,
        id: &str,
        end: CallEnd,
        span: CallSpan,
    ) -> SightingContent {
        let call = SightedCall::Identified {
            id: tool(id),
            end,
            span,
        };
        SightingContent::new(run.clone(), call)
    }

    pub(crate) fn unidentified(run: &SeenRun, end: CallEnd) -> SightingContent {
        SightingContent::new(run.clone(), SightedCall::Unidentified { end })
    }

    pub(crate) fn sighting_at(nanos: i64, content: SightingContent) -> CommitSighting {
        CommitSighting::new(Timestamp::from_unix_nanos(nanos), content)
    }

    /// The only sighting of an identity, seen at `nanos`.
    pub(crate) fn kept(nanos: i64, content: SightingContent) -> KeptSighting {
        KeptSighting::new(sighting_at(nanos, content), vec![]).expect("none put apart")
    }

    /// The sightings of `contents`, the first seen at 1 and each next one
    /// later.
    pub(crate) fn kept_sightings(contents: Vec<SightingContent>) -> KeptSightings {
        let all: Vec<KeptSighting> = (1_i64..)
            .zip(contents)
            .map(|(nanos, content)| kept(nanos, content))
            .collect();
        KeptSightings::new(all).expect("each identity once")
    }

    /// A ledger with one call in each of these runs, `(session, place)`.
    pub(crate) fn ledger(runs: &[(&str, RunRef)]) -> Calls {
        let stored = runs.iter().zip(1u128..).map(|((session, run), n)| {
            let spec = FactSpec::event(&format!("r{n}"))
                .session(session)
                .run(run.clone());
            Received::new(spec.observation(n), |_| EventKind::NotStated)
        });
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::domain::commit::fixtures::{checked_out, commit, made, object, short_of};
    use crate::domain::commit::{Candidate, HashLookup};
    use crate::domain::journal::{JournalMark, NoPositionAtMark, NotRead, NowState, Tail};
    use crate::domain::link::sighting::{CallEnd, CallSpan, Printed};
    use crate::domain::observation::RunRef;
    use crate::domain::time::Timestamp;

    fn unrecorded() -> Printed {
        Printed::Answered(HashLookup::new(short_of(&object(8), 7), vec![]).expect("a prefix"))
    }

    /// A commit sighting that records commit 3 for `run`: named in the output
    /// and added to journal 1.
    fn record(run: &SeenRun, id: &str) -> SightingContent {
        identified(run, id, succeeded(&[3]), adding(vec![made(Some(2), 3)]))
    }

    /// A claim on commit 3 that only the output names: an estimate.
    fn estimate(run: &SeenRun, id: &str) -> SightingContent {
        identified(run, id, succeeded(&[3]), CallSpan::NoMark)
    }

    fn links_of(contents: Vec<SightingContent>, calls: &Calls, policy: EvidencePolicy) -> Links {
        Links::of(
            calls,
            &kept_sightings(contents),
            &Corrections::default(),
            policy,
        )
    }

    // ---- KeptSighting -----------------------------------------------------

    #[test]
    fn a_kept_sighting_works_out_what_the_later_sightings_differed_in() {
        let run = seen("s1");
        let with_id = |nanos: i64, named: &[u8], span: CallSpan| {
            sighting_at(nanos, identified(&run, "t1", succeeded(named), span))
        };
        let without_id =
            |nanos: i64, named: &[u8]| sighting_at(nanos, unidentified(&run, succeeded(named)));
        let other_call = sighting_at(3, identified(&run, "t2", succeeded(&[3]), CallSpan::NoMark));
        let received = |fields: Vec<SightingField>| {
            Ok(Differing::Received(NonEmpty::new(fields).expect("a field")))
        };
        use SightingField::{End, Span};
        let cases = vec![
            (
                "none put apart",
                with_id(1, &[3], CallSpan::NoMark),
                vec![],
                Ok(Differing::NoneReceived),
            ),
            (
                "equal contents, seen at another time",
                with_id(1, &[3], CallSpan::NoMark),
                vec![with_id(2, &[3], CallSpan::NoMark)],
                Ok(Differing::NoneReceived),
            ),
            (
                "one field differs",
                with_id(1, &[3], CallSpan::NoMark),
                vec![with_id(2, &[4], CallSpan::NoMark)],
                received(vec![End]),
            ),
            (
                "the fields of every later one, once each, in the order of the fields",
                with_id(1, &[3], CallSpan::NoMark),
                vec![
                    with_id(2, &[4], CallSpan::NoMark),
                    with_id(3, &[3], adding(vec![])),
                    with_id(4, &[4], adding(vec![])),
                ],
                received(vec![End, Span]),
            ),
            (
                "a later one of another identity",
                with_id(1, &[3], CallSpan::NoMark),
                vec![with_id(2, &[3], CallSpan::NoMark), other_call],
                Err(KeptSightingError::OtherIdentity(1)),
            ),
            (
                "no id of the call, equal contents",
                without_id(1, &[3]),
                vec![without_id(2, &[3])],
                Ok(Differing::NoneReceived),
            ),
        ];
        assert_eq!(cases.len(), 6);
        for (name, first, later, expected) in cases {
            let got = KeptSighting::new(first.clone(), later).map(|kept| {
                assert_eq!(kept.sighting(), &first, "{name}");
                kept.differing().clone()
            });
            assert_eq!(got, expected, "{name}");
        }
    }

    // ---- KeptSightings ----------------------------------------------------

    #[test]
    fn kept_sightings_do_not_depend_on_the_order_they_were_given_in() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let list = || {
            vec![
                kept(1, identified(&s2, "t2", succeeded(&[3]), CallSpan::NoMark)),
                kept(2, identified(&s1, "t1", succeeded(&[4]), CallSpan::NoMark)),
                kept(3, unidentified(&s1, succeeded(&[5]))),
            ]
        };
        let forward = KeptSightings::new(list()).expect("each identity once");
        let mut reversed = list();
        reversed.reverse();
        let backward = KeptSightings::new(reversed).expect("each identity once");
        assert_eq!(forward, backward);
        let names: Vec<SightingName> = forward
            .iter()
            .map(|claimed| claimed.kept().sighting().name())
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert_eq!(names.len(), 3);
    }

    #[test]
    fn two_sightings_of_one_call_are_refused() {
        let s1 = seen("s1");
        let first = kept(1, identified(&s1, "t1", succeeded(&[3]), CallSpan::NoMark));
        let other = kept(2, identified(&s1, "t1", succeeded(&[4]), CallSpan::NoMark));
        let name = SightingName::Identified(CallKey::new(session("s1"), tool("t1")));
        let got = KeptSightings::new(vec![first, other]);
        assert_eq!(got, Err(KeptSightingsError::SameIdentity(name)));
    }

    #[test]
    fn two_sightings_without_an_id_and_with_equal_contents_are_refused() {
        let s1 = seen("s1");
        let first = || kept(1, unidentified(&s1, succeeded(&[3])));
        let later = || kept(2, unidentified(&s1, succeeded(&[3])));
        // The error names the smaller name, whatever the order given.
        let name = SightingName::Unidentified {
            run: s1.clone(),
            seen_at: Timestamp::from_unix_nanos(1),
        };
        let expected = Err(KeptSightingsError::SameIdentity(name));
        assert_eq!(KeptSightings::new(vec![first(), later()]), expected);
        assert_eq!(KeptSightings::new(vec![later(), first()]), expected);
    }

    #[test]
    fn two_sightings_without_an_id_that_differ_are_both_kept_in_the_order_given() {
        let s1 = seen("s1");
        let a = || kept(5, unidentified(&s1, succeeded(&[3])));
        let b = || kept(5, unidentified(&s1, succeeded(&[4])));
        let commits_of = |sightings: &KeptSightings| -> Vec<Vec<CommitHash>> {
            sightings
                .iter()
                .map(|claimed| claimed.claims().commits().keys().cloned().collect())
                .collect()
        };
        let ab = KeptSightings::new(vec![a(), b()]).expect("different contents");
        assert_eq!(commits_of(&ab), vec![vec![commit(3)], vec![commit(4)]]);
        let ba = KeptSightings::new(vec![b(), a()]).expect("different contents");
        assert_eq!(commits_of(&ba), vec![vec![commit(4)], vec![commit(3)]]);
    }

    #[test]
    fn each_sighting_has_its_claims_worked_out_from_its_content() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let sightings = kept_sightings(vec![
            record(&s1, "t1"),
            estimate(&s2, "t2"),
            unidentified(&s1, CallEnd::Succeeded(vec![printed(4), unrecorded()])),
            identified(&s1, "t3", CallEnd::Failed, adding(vec![made(Some(2), 9)])),
        ]);
        assert_eq!(sightings.iter().count(), 4);
        for claimed in sightings.iter() {
            let content = claimed.kept().sighting().content();
            assert_eq!(claimed.claims(), &content.claims());
        }
    }

    #[test]
    fn the_order_given_shows_only_in_the_shorts_of_sightings_that_share_a_run_and_a_time() {
        let s1 = seen("s1");
        let short = |byte: u8| {
            let asked = short_of(&object(byte), 7);
            Printed::Answered(HashLookup::new(asked, vec![]).expect("a prefix"))
        };
        let a = unidentified(&s1, CallEnd::Succeeded(vec![printed(3), short(8)]));
        let b = unidentified(&s1, CallEnd::Succeeded(vec![printed(3), short(9)]));
        let given = |contents: Vec<SightingContent>| {
            let all = contents
                .into_iter()
                .map(|content| kept(5, content))
                .collect();
            KeptSightings::new(all).expect("different contents")
        };
        let calls = ledger(&[("s1", RunRef::Main)]);
        let policy = EvidencePolicy::WithEstimates;
        let none = Corrections::default();
        let forward = Links::of(&calls, &given(vec![a.clone(), b.clone()]), &none, policy);
        let backward = Links::of(&calls, &given(vec![b, a]), &none, policy);

        assert_eq!(forward.commits(), backward.commits());
        assert_ne!(forward.shorts(), backward.shorts());
        let texts = |links: &Links| -> BTreeSet<String> {
            links
                .shorts()
                .iter()
                .map(|(_, claim)| claim.short().as_str().to_owned())
                .collect()
        };
        assert_eq!(texts(&forward), texts(&backward));
        assert_eq!(forward.shorts().len(), 2);
    }

    // ---- EvidencePolicy ---------------------------------------------------

    #[test]
    fn a_policy_counts_a_record_always_and_an_estimate_only_when_estimates_count() {
        use Admission::{Admitted, Excluded};
        let cases = [
            (EvidencePolicy::RecordsOnly, Strength::Record, Admitted),
            (EvidencePolicy::RecordsOnly, Strength::Estimate, Excluded),
            (EvidencePolicy::WithEstimates, Strength::Record, Admitted),
            (EvidencePolicy::WithEstimates, Strength::Estimate, Admitted),
        ];
        assert_eq!(cases.len(), 4);
        for (policy, strength, expected) in cases {
            assert_eq!(policy.admit(strength), expected, "{policy:?}, {strength:?}");
        }
    }

    // ---- Links::of --------------------------------------------------------

    /// What the rule said of one commit, without what it rests on.
    #[derive(Debug, PartialEq)]
    enum Verdict {
        Overlap,
        SeveralRuns,
        Ambiguous,
        LinkedLedger,
        LinkedNoCalls,
        NotCountedLedger,
        NotCountedNoCalls,
    }

    fn verdict(judgement: &Judgement) -> Verdict {
        match judgement {
            Judgement::Linked(link) => match link.run() {
                LinkedRun::Ledger(_) => Verdict::LinkedLedger,
                LinkedRun::NoCalls(_) => Verdict::LinkedNoCalls,
            },
            Judgement::Unlinked(UnlinkedReason::SpansOverlap { .. }) => Verdict::Overlap,
            Judgement::Unlinked(UnlinkedReason::SeveralRuns { .. }) => Verdict::SeveralRuns,
            Judgement::Unlinked(UnlinkedReason::RunAmbiguous { .. }) => Verdict::Ambiguous,
            Judgement::Unlinked(UnlinkedReason::EstimateNotCounted { run, .. }) => match run {
                LinkedRun::Ledger(_) => Verdict::NotCountedLedger,
                LinkedRun::NoCalls(_) => Verdict::NotCountedNoCalls,
            },
        }
    }

    /// What the rule said of the commit: with no correction, the decision is the
    /// rule's.
    fn judged(links: &Links, byte: u8) -> &Judgement {
        let settled = links
            .commits()
            .get(&commit(byte))
            .expect("the commit is claimed");
        match settled.decision() {
            Decision::Rule(judgement) => judgement,
            other => panic!("the rule was not the decision: {other:?}"),
        }
    }

    #[test]
    fn a_commit_is_judged_by_the_first_row_that_holds() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let agent1 = seen_agent("s1", "a1");
        let one = ledger(&[("s1", RunRef::Main)]);
        let none = ledger(&[("s9", RunRef::Main)]);
        let several = ledger(&[
            ("s1", agent_run("a1", None)),
            ("s1", agent_run("a1", Some("p"))),
        ]);
        let held_by_another = || {
            let entry = vec![made(Some(2), 3)];
            identified(&s2, "t2", succeeded(&[]), adding(entry))
        };
        use EvidencePolicy::{RecordsOnly, WithEstimates};
        use Verdict::*;
        let rows = vec![
            (
                vec![record(&s1, "t1"), held_by_another()],
                &one,
                RecordsOnly,
                Overlap,
            ),
            (
                vec![estimate(&s1, "t1"), estimate(&s2, "t2")],
                &one,
                RecordsOnly,
                SeveralRuns,
            ),
            (
                vec![record(&agent1, "t1")],
                &several,
                RecordsOnly,
                Ambiguous,
            ),
            (vec![record(&s1, "t1")], &one, RecordsOnly, LinkedLedger),
            (vec![record(&s1, "t1")], &one, WithEstimates, LinkedLedger),
            (
                vec![estimate(&s1, "t1")],
                &one,
                RecordsOnly,
                NotCountedLedger,
            ),
            (vec![estimate(&s1, "t1")], &one, WithEstimates, LinkedLedger),
            (vec![record(&s1, "t1")], &none, RecordsOnly, LinkedNoCalls),
            (vec![record(&s1, "t1")], &none, WithEstimates, LinkedNoCalls),
            (
                vec![estimate(&s1, "t1")],
                &none,
                RecordsOnly,
                NotCountedNoCalls,
            ),
            (
                vec![estimate(&s1, "t1")],
                &none,
                WithEstimates,
                LinkedNoCalls,
            ),
        ];
        assert_eq!(rows.len(), 11);
        for (index, (contents, calls, policy, expected)) in rows.into_iter().enumerate() {
            let links = links_of(contents, calls, policy);
            assert_eq!(links.commits().len(), 1, "row {}", index + 1);
            let got = verdict(judged(&links, 3));
            assert_eq!(got, expected, "row {}", index + 1);
        }
    }

    #[test]
    fn two_calls_of_one_run_that_share_no_entry_are_one_link_with_the_stronger_evidence() {
        let s1 = seen("s1");
        let calls = ledger(&[("s1", RunRef::Main)]);
        let sightings = vec![estimate(&s1, "t2"), record(&s1, "t1")];
        let links = links_of(sightings, &calls, EvidencePolicy::RecordsOnly);
        let Judgement::Linked(link) = judged(&links, 3) else {
            panic!("not linked: {:?}", judged(&links, 3));
        };
        assert_eq!(link.drawn().as_slice().len(), 2);
        assert!(matches!(link.evidence(), Evidence::NamedAndAdded(_)));
        assert_eq!(link.evidence().strength(), Strength::Record);
    }

    #[test]
    fn the_evidence_of_a_link_is_the_one_its_strength_was_judged_by() {
        let s1 = seen("s1");
        let calls = ledger(&[("s1", RunRef::Main)]);
        // The estimate comes first in the order of the sightings.
        let sightings = vec![estimate(&s1, "t1"), record(&s1, "t2")];
        let links = links_of(sightings, &calls, EvidencePolicy::RecordsOnly);
        let Judgement::Linked(link) = judged(&links, 3) else {
            panic!("not linked: {:?}", judged(&links, 3));
        };
        let strongest_claim = link
            .drawn()
            .as_slice()
            .iter()
            .find(|drawn| drawn.evidence().strength() == Strength::Record)
            .expect("a claim that is a record");
        assert_eq!(link.evidence(), strongest_claim.evidence());
        assert_eq!(link.evidence().strength(), Strength::Record);
    }

    #[test]
    fn evidence_as_strong_as_another_is_chosen_by_the_order_of_the_sightings() {
        let s1 = seen("s1");
        let calls = ledger(&[("s1", RunRef::Main)]);
        let added = || identified(&s1, "t1", succeeded(&[]), adding(vec![made(Some(2), 3)]));
        let named = |id: &str| identified(&s1, id, succeeded(&[3]), CallSpan::NoMark);
        let policy = EvidencePolicy::WithEstimates;

        // "t1" comes first: its evidence, held and not named, is chosen.
        let links = links_of(vec![named("t2"), added()], &calls, policy);
        let Judgement::Linked(link) = judged(&links, 3) else {
            panic!("not linked");
        };
        assert!(matches!(link.evidence(), Evidence::AddedOnly(_)));

        // "t0" comes first: the evidence that only names the commit is chosen.
        let links = links_of(vec![named("t0"), added()], &calls, policy);
        let Judgement::Linked(link) = judged(&links, 3) else {
            panic!("not linked");
        };
        assert_eq!(link.evidence(), &Evidence::NamedOnly);
    }

    #[test]
    fn two_calls_of_one_run_that_hold_one_entry_leave_the_commit_unlinked() {
        let s1 = seen("s1");
        let calls = ledger(&[("s1", RunRef::Main)]);
        let first = record(&s1, "t1");
        let second = identified(&s1, "t2", succeeded(&[]), adding(vec![made(Some(2), 3)]));
        let links = links_of(vec![first, second], &calls, EvidencePolicy::WithEstimates);
        let Judgement::Unlinked(UnlinkedReason::SpansOverlap {
            entries: shared, ..
        }) = judged(&links, 3)
        else {
            panic!("not an overlap: {:?}", judged(&links, 3));
        };
        let [entry] = shared.as_slice() else {
            panic!("one entry shared");
        };
        assert_eq!(entry.entry().place(), place(4));
        assert_eq!(entry.rest().as_slice().len(), 1);
    }

    #[test]
    fn a_run_that_only_names_a_commit_stops_the_record_of_another_run_under_records_only() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let calls = ledger(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        let sightings = vec![record(&s1, "t1"), estimate(&s2, "t2")];
        let links = links_of(sightings, &calls, EvidencePolicy::RecordsOnly);
        assert_eq!(verdict(judged(&links, 3)), Verdict::SeveralRuns);
        let Judgement::Unlinked(UnlinkedReason::SeveralRuns { first, rest }) = judged(&links, 3)
        else {
            panic!("not several runs");
        };
        assert_eq!(first.run(), &s1);
        assert_eq!(rest.as_slice().len(), 1);
        assert_eq!(rest.as_slice()[0].run(), &s2);
    }

    #[test]
    fn what_a_later_sighting_said_that_differed_is_carried_to_the_claim() {
        let s1 = seen("s1");
        let calls = ledger(&[("s1", RunRef::Main)]);
        let first = sighting_at(1, identified(&s1, "t1", succeeded(&[3]), CallSpan::NoMark));
        let later = sighting_at(
            2,
            identified(&s1, "t1", succeeded(&[3, 4]), CallSpan::NoMark),
        );
        let kept_one = KeptSighting::new(first, vec![later]).expect("one identity");
        let sightings = KeptSightings::new(vec![kept_one]).expect("each identity once");
        let links = Links::of(
            &calls,
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
        );
        let Judgement::Linked(link) = judged(&links, 3) else {
            panic!("not linked");
        };
        let received = Differing::Received(NonEmpty::new(vec![SightingField::End]).expect("one"));
        let name = SightingName::Identified(CallKey::new(session("s1"), tool("t1")));
        assert_eq!(link.drawn().as_slice()[0].differing(), &received);
        assert_eq!(link.drawn().as_slice()[0].from(), &name);
    }

    #[test]
    fn only_a_run_of_the_ledger_that_has_a_link_is_a_linked_run() {
        let (s1, s2, s3) = (seen("s1"), seen("s2"), seen("s3"));
        let calls = ledger(&[("s1", RunRef::Main), ("s3", RunRef::Main)]);
        let made_by = |byte: u8, run: &SeenRun, id: &str| {
            let entry = vec![made(Some(2), byte)];
            identified(run, id, succeeded(&[byte]), adding(entry))
        };
        // Commit 3 is linked to a run of the ledger; commit 4 to a run the
        // ledger has no calls of; commit 5 is claimed by two runs.
        let sightings = vec![
            made_by(3, &s1, "t1"),
            made_by(4, &s2, "t2"),
            made_by(5, &s1, "t3"),
            identified(&s3, "t4", succeeded(&[5]), CallSpan::NoMark),
        ];
        let links = links_of(sightings, &calls, EvidencePolicy::WithEstimates);
        let expected = Run::new(session("s1"), RunRef::Main);
        assert_eq!(links.linked_runs(), BTreeSet::from([&expected]));
        assert_eq!(verdict(judged(&links, 3)), Verdict::LinkedLedger);
        assert_eq!(verdict(judged(&links, 4)), Verdict::LinkedNoCalls);
        assert_eq!(verdict(judged(&links, 5)), Verdict::SeveralRuns);
    }

    #[test]
    fn a_commit_linked_to_a_run_with_no_calls_is_counted_apart() {
        let (s1, s2, s3) = (seen("s1"), seen("s2"), seen("s3"));
        let calls = ledger(&[("s1", RunRef::Main)]);
        let made_by = |byte: u8, run: &SeenRun, id: &str| {
            let entry = vec![made(Some(2), byte)];
            identified(run, id, succeeded(&[byte]), adding(entry))
        };
        // Commits 3 and 5 are linked to runs the ledger has no calls of, commit
        // 4 to a run it has, and commit 6 is not linked.
        let sightings = vec![
            made_by(3, &s2, "t1"),
            made_by(4, &s1, "t2"),
            made_by(5, &s3, "t3"),
            estimate_of(6, &s1, "t4"),
        ];
        let links = links_of(sightings, &calls, EvidencePolicy::RecordsOnly);
        assert_eq!(links.linked_without_calls(), 2);
        assert_eq!(links.linked_runs().len(), 1);
        assert_eq!(links.within(&session("s2")).linked_without_calls(), 1);
        assert_eq!(links.within(&session("s1")).linked_without_calls(), 0);
    }

    /// A claim on commit `byte` that only the output names: an estimate.
    fn estimate_of(byte: u8, run: &SeenRun, id: &str) -> SightingContent {
        identified(run, id, succeeded(&[byte]), CallSpan::NoMark)
    }

    #[test]
    fn an_overlap_keeps_every_run_that_claims_the_commit_with_its_claims_in_the_order_of_the_runs()
    {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let calls = two_runs();
        let held = |run: &SeenRun, id: &str| {
            identified(run, id, succeeded(&[]), adding(vec![made(Some(2), 3)]))
        };

        // One run: two of its calls hold the one entry.
        let links = links_of(
            vec![record(&s1, "t1"), held(&s1, "t2")],
            &calls,
            EvidencePolicy::RecordsOnly,
        );
        let Judgement::Unlinked(UnlinkedReason::SpansOverlap { claims, .. }) = judged(&links, 3)
        else {
            panic!("not an overlap: {:?}", judged(&links, 3));
        };
        let [one] = claims.as_slice() else {
            panic!("one run claims it");
        };
        assert_eq!(one.run(), &s1);
        assert_eq!(one.drawn().as_slice().len(), 2);

        // Two runs, in the order of their first sightings; each has its drawn.
        let links = links_of(
            vec![held(&s2, "t3"), record(&s1, "t1"), held(&s2, "t4")],
            &calls,
            EvidencePolicy::RecordsOnly,
        );
        let Judgement::Unlinked(UnlinkedReason::SpansOverlap { entries, claims }) =
            judged(&links, 3)
        else {
            panic!("not an overlap: {:?}", judged(&links, 3));
        };
        let runs: Vec<(&SeenRun, usize)> = claims
            .as_slice()
            .iter()
            .map(|run| (run.run(), run.drawn().as_slice().len()))
            .collect();
        assert_eq!(runs, vec![(&s1, 1), (&s2, 2)]);
        assert_eq!(entries.as_slice().len(), 1);
        let names: Vec<&SightingName> = claims
            .as_slice()
            .iter()
            .flat_map(|run| run.drawn().as_slice().iter().map(|drawn| drawn.from()))
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
    }

    #[test]
    fn a_claim_that_only_names_the_commit_is_in_the_claims_of_an_overlap_it_does_not_hold() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let held = |id: &str| identified(&s2, id, succeeded(&[]), adding(vec![made(Some(2), 3)]));
        let calls = ledger(&[("s1", RunRef::Main), ("s2", RunRef::Main)]);
        let links = links_of(
            vec![estimate(&s1, "t1"), held("t2"), held("t3")],
            &calls,
            EvidencePolicy::WithEstimates,
        );
        let Judgement::Unlinked(UnlinkedReason::SpansOverlap { entries, claims }) =
            judged(&links, 3)
        else {
            panic!("not an overlap: {:?}", judged(&links, 3));
        };
        let holders: Vec<&SessionId> = entries
            .as_slice()
            .iter()
            .flat_map(|entry| std::iter::once(entry.first()).chain(entry.rest().as_slice()))
            .map(SightingName::session)
            .collect();
        assert_eq!(holders, vec![&session("s2"), &session("s2")]);
        let first = &claims.as_slice()[0];
        assert_eq!(first.run(), &s1);
        assert_eq!(first.drawn().as_slice()[0].evidence(), &Evidence::NamedOnly);
        assert_eq!(claims.as_slice().len(), 2);
    }

    // ---- Links::within ------------------------------------------------------

    /// A commit that session `s1` only names, whose entry two calls of session
    /// `s2` hold, and a commit only `s2` claims, with the short hashes and the
    /// readings of each.
    fn two_sessions_of_sightings() -> (Calls, Vec<SightingContent>) {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let held = |id: &str| identified(&s2, id, succeeded(&[]), adding(vec![made(Some(2), 3)]));
        let by_two = |id: &str| {
            identified(
                &s2,
                id,
                CallEnd::Succeeded(vec![printed(4), unrecorded()]),
                CallSpan::NoMark,
            )
        };
        let contents = vec![
            identified(
                &s1,
                "t1",
                CallEnd::Succeeded(vec![printed(3), unrecorded()]),
                CallSpan::NoMark,
            ),
            unidentified(&s1, CallEnd::Succeeded(vec![unrecorded()])),
            held("t2"),
            held("t3"),
            by_two("t4"),
        ];
        (two_runs(), contents)
    }

    #[test]
    fn the_range_of_a_session_keeps_the_commits_a_sighting_of_it_claims_with_the_judgement_of_the_whole()
     {
        let (calls, contents) = two_sessions_of_sightings();
        let whole = links_of(contents, &calls, EvidencePolicy::RecordsOnly);
        assert_eq!(whole.commits().len(), 2);
        assert_eq!(verdict(judged(&whole, 3)), Verdict::Overlap);

        let in_s1 = whole.within(&session("s1"));
        let in_s2 = whole.within(&session("s2"));
        let in_none = whole.within(&session("s9"));
        let keys = |links: &Links| links.commits().keys().cloned().collect::<Vec<_>>();
        // Session s1 only names commit 3, and still has it, with the judgement
        // the whole ledger gave it.
        assert_eq!(keys(&in_s1), vec![commit(3)]);
        assert_eq!(keys(&in_s2), vec![commit(3), commit(4)]);
        assert!(in_none.commits().is_empty());
        for links in [&in_s1, &in_s2] {
            for (commit, judgement) in links.commits() {
                assert_eq!(judgement, &whole.commits()[commit]);
            }
        }
        assert_eq!(in_s1.policy(), whole.policy());
    }

    #[test]
    fn the_range_of_a_session_keeps_the_short_hashes_and_the_readings_of_its_sightings() {
        let (calls, contents) = two_sessions_of_sightings();
        let whole = links_of(contents.clone(), &calls, EvidencePolicy::RecordsOnly);
        assert_eq!(whole.shorts().len(), 3);
        let counts =
            |readings: &Readings| (readings.no_call_id(), readings.no_mark(), readings.read());
        assert_eq!(counts(whole.readings()), (1, 2, 2));

        for (id, expected_shorts) in [("s1", 2), ("s2", 1), ("s9", 0)] {
            let links = whole.within(&session(id));
            assert_eq!(links.shorts().len(), expected_shorts, "{id}");
            assert!(
                links
                    .shorts()
                    .iter()
                    .all(|(name, _)| name.session() == &session(id)),
                "{id}"
            );
            let of_session: Vec<SightingContent> = contents
                .iter()
                .filter(|content| content.run().session() == &session(id))
                .cloned()
                .collect();
            assert_eq!(links.readings(), &readings_of(of_session), "{id}");
        }
    }

    #[test]
    fn the_readings_of_the_sessions_add_up_to_the_readings_of_the_whole() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let first = spans_from(
            vec![
                (1, kept_at_three()),
                (2, JournalMark::NoPosition(NoPositionAtMark::Off)),
            ],
            vec![(3, NowState::On)],
            vec![(1, Tail::WorktreeGone)],
        );
        let second = spans_from(
            vec![(1, kept_at_three()), (4, kept_at_three())],
            vec![],
            vec![(1, Tail::WorktreeGone), (4, gained(vec![]))],
        );
        let contents = vec![
            identified(&s1, "t1", succeeded(&[]), CallSpan::Journals(first)),
            identified(&s2, "t2", succeeded(&[]), CallSpan::Journals(second)),
            unidentified(&s2, succeeded(&[3])),
            identified(&s1, "t3", succeeded(&[]), CallSpan::MarkElsewhere),
        ];
        let links = links_of(contents, &two_runs(), EvidencePolicy::RecordsOnly);
        let parts = [links.within(&session("s1")), links.within(&session("s2"))];
        let sum = |count: fn(&Readings) -> u64| -> u64 {
            parts.iter().map(|part| count(part.readings())).sum()
        };
        assert_eq!(sum(Readings::no_call_id), links.readings().no_call_id());
        assert_eq!(sum(Readings::no_mark), links.readings().no_mark());
        assert_eq!(
            sum(Readings::mark_elsewhere),
            links.readings().mark_elsewhere()
        );
        assert_eq!(
            sum(Readings::repository_unread),
            links.readings().repository_unread()
        );
        assert_eq!(sum(Readings::read), links.readings().read());
        let mut unread: BTreeMap<Unread, u64> = BTreeMap::new();
        for part in &parts {
            for (why, number) in part.readings().unread() {
                *unread.entry(*why).or_default() += number;
            }
        }
        assert_eq!(&unread, links.readings().unread());
        assert_eq!(links.readings().mark_elsewhere(), 1);
    }

    #[test]
    fn a_range_kept_to_the_same_session_again_is_the_same_range() {
        let (calls, contents) = two_sessions_of_sightings();
        let whole = links_of(contents, &calls, EvidencePolicy::WithEstimates);
        for id in ["s1", "s2", "s9"] {
            let once = whole.within(&session(id));
            assert_eq!(once.within(&session(id)), once, "{id}");
        }
    }

    // ---- the decisions, as examples ----------------------------------------

    fn linked_to(links: &Links, byte: u8, session_text: &str) -> Strength {
        let Judgement::Linked(link) = judged(links, byte) else {
            panic!("commit {byte} is not linked: {:?}", judged(links, byte));
        };
        let expected = Run::new(session(session_text), RunRef::Main);
        assert_eq!(link.run(), &LinkedRun::Ledger(expected), "commit {byte}");
        link.evidence().strength()
    }

    fn two_runs() -> Calls {
        ledger(&[("s1", RunRef::Main), ("s2", RunRef::Main)])
    }

    /// A call whose journal 2 gained `entries` and that named `named`.
    fn in_other_worktree(
        run: &SeenRun,
        id: &str,
        named: &[u8],
        entries: Vec<crate::domain::commit::JournalEntry>,
    ) -> SightingContent {
        let span = CallSpan::Journals(spans(vec![(2, gained(entries))]));
        identified(run, id, succeeded(named), span)
    }

    #[test]
    fn a_fast_forward_into_another_worktree_leaves_the_commit_with_the_run_that_made_it() {
        let (x, m) = (seen("s1"), seen("s2"));
        let fast_forward = in_other_worktree(&m, "t2", &[], vec![checked_out(Some(2), 3)]);
        let links = links_of(
            vec![record(&x, "t1"), fast_forward],
            &two_runs(),
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(linked_to(&links, 3, "s1"), Strength::Record);

        // Were the entry read as a commit made, two runs would claim it.
        let as_made = in_other_worktree(&m, "t2", &[], vec![made(Some(2), 3)]);
        let links = links_of(
            vec![record(&x, "t1"), as_made],
            &two_runs(),
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(verdict(judged(&links, 3)), Verdict::SeveralRuns);
    }

    #[test]
    fn a_checkout_in_the_worktree_that_made_the_commit_leaves_it_with_the_run_that_made_it() {
        let (x, m) = (seen("s1"), seen("s2"));
        // The second call's position is the entry the first call added.
        let at_four = JournalMark::Kept(crate::domain::journal::Position::new(
            place(4),
            made(Some(2), 3),
        ));
        let read = Tail::Entries(vec![made(Some(2), 3), checked_out(Some(3), 3)]);
        let spans = spans_from(vec![(1, at_four)], vec![], vec![(1, read)]);
        let checkout = identified(&m, "t2", succeeded(&[]), CallSpan::Journals(spans));
        let links = links_of(
            vec![record(&x, "t1"), checkout],
            &two_runs(),
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(linked_to(&links, 3, "s1"), Strength::Record);
    }

    #[test]
    fn a_reset_by_another_run_to_a_commit_made_before_does_not_claim_it() {
        use crate::domain::journal::Position;
        let (x, m) = (seen("s1"), seen("s2"));
        // Run X made commit 3 and then, quietly, commit 4 (journal 1, places 4
        // and 5). Run M then reset HEAD from commit 4 to commit 3 (place 6).
        let at_four = JournalMark::Kept(Position::new(place(4), made(Some(2), 3)));
        let quiet_read = Tail::Entries(vec![made(Some(2), 3), made(Some(3), 4)]);
        let quiet = spans_from(vec![(1, at_four)], vec![], vec![(1, quiet_read)]);
        let at_five = JournalMark::Kept(Position::new(place(5), made(Some(3), 4)));
        let reset_read = Tail::Entries(vec![made(Some(3), 4), checked_out(Some(4), 3)]);
        let reset = spans_from(vec![(1, at_five)], vec![], vec![(1, reset_read)]);
        let quiet_commit = identified(&x, "t2", succeeded(&[]), CallSpan::Journals(quiet));
        let reset_call = identified(&m, "t3", succeeded(&[]), CallSpan::Journals(reset));
        let links = links_of(
            vec![record(&x, "t1"), quiet_commit, reset_call],
            &two_runs(),
            EvidencePolicy::WithEstimates,
        );
        // The reset moved HEAD to commit 3 and made none, so run M claims
        // nothing and commit 3 stays with run X, on the one claim of "t1".
        assert_eq!(linked_to(&links, 3, "s1"), Strength::Record);
        let Judgement::Linked(link) = judged(&links, 3) else {
            panic!("commit 3 is not linked");
        };
        assert_eq!(link.drawn().as_slice().len(), 1);
        assert_eq!(linked_to(&links, 4, "s1"), Strength::Estimate);
    }

    #[test]
    fn a_journal_that_cannot_be_read_later_leaves_a_commit_with_the_run_that_made_it() {
        let (x, m) = (seen("s1"), seen("s2"));
        let calls = two_runs();
        let overlapping = |tail: Tail| {
            let span = CallSpan::Journals(spans(vec![(1, tail)]));
            identified(&m, "t2", succeeded(&[]), span)
        };

        // Read, the journal holds the entry in the span of the other call too.
        let read = overlapping(gained(vec![made(Some(2), 3)]));
        let links = links_of(
            vec![record(&x, "t1"), read],
            &calls,
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(verdict(judged(&links, 3)), Verdict::Overlap);

        // Found unreadable after the call, the journal gives that call no span.
        let unread = overlapping(Tail::Unreadable);
        let links = links_of(
            vec![record(&x, "t1"), unread],
            &calls,
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(linked_to(&links, 3, "s1"), Strength::Record);
    }

    #[test]
    fn a_worktree_removed_by_one_call_does_not_stop_the_record_of_an_earlier_call() {
        let (x, p) = (seen("s1"), seen("s2"));
        let removed = identified(
            &p,
            "t2",
            succeeded(&[]),
            CallSpan::Journals(spans(vec![(1, Tail::WorktreeGone)])),
        );
        let links = links_of(
            vec![record(&x, "t1"), removed],
            &two_runs(),
            EvidencePolicy::RecordsOnly,
        );
        assert_eq!(linked_to(&links, 3, "s1"), Strength::Record);
        let gone = Unread::Kept(NotRead::WorktreeGone);
        assert_eq!(links.readings().unread().get(&gone), Some(&1));
    }

    #[test]
    fn a_commit_named_by_a_call_that_turned_its_journal_off_is_an_estimate() {
        let x = seen("s1");
        let calls = ledger(&[("s1", RunRef::Main)]);
        let span = CallSpan::Journals(spans(vec![(1, Tail::Off)]));
        let named = identified(&x, "t1", succeeded(&[3]), span);
        let links = links_of(vec![named.clone()], &calls, EvidencePolicy::WithEstimates);
        assert_eq!(linked_to(&links, 3, "s1"), Strength::Estimate);
        let off = Unread::Kept(NotRead::OffNow);
        assert_eq!(links.readings().unread().get(&off), Some(&1));

        let links = links_of(vec![named], &calls, EvidencePolicy::RecordsOnly);
        assert_eq!(verdict(judged(&links, 3)), Verdict::NotCountedLedger);
    }

    // ---- Links::shorts ------------------------------------------------------

    #[test]
    fn a_short_hash_that_names_no_commit_keeps_its_reason() {
        let asked = short_of(&object(5), 7);
        let unreadable = short_of(&object(6), 7);
        let lookup = |candidates: Vec<Candidate>| {
            Printed::Answered(HashLookup::new(asked.clone(), candidates).expect("a prefix"))
        };
        let unresolved = |why: UnresolvedReason| ShortClaim::Unresolved {
            short: asked.clone(),
            why,
        };
        let several = vec![
            Candidate::Commit(sharing(&asked, '1')),
            Candidate::Commit(sharing(&asked, '2')),
        ];
        let cases = [
            (lookup(vec![]), unresolved(UnresolvedReason::NotFound)),
            (
                lookup(several),
                unresolved(UnresolvedReason::Several {
                    first: sharing(&asked, '1').as_object().clone(),
                    rest: NonEmpty::with_head(sharing(&asked, '2').as_object().clone(), vec![]),
                }),
            ),
            (
                lookup(vec![Candidate::Other(object(5))]),
                unresolved(UnresolvedReason::NotACommit(object(5))),
            ),
            (
                Printed::Unanswered(unreadable.clone()),
                ShortClaim::Unanswered(unreadable.clone()),
            ),
        ];
        assert_eq!(cases.len(), 4);
        let calls = ledger(&[]);
        for (printed, expected) in cases {
            let content = unidentified(&seen("s1"), CallEnd::Succeeded(vec![printed]));
            let links = links_of(vec![content], &calls, EvidencePolicy::RecordsOnly);
            assert!(links.commits().is_empty());
            let claims: Vec<&ShortClaim> = links.shorts().iter().map(|(_, claim)| claim).collect();
            assert_eq!(claims, vec![&expected]);
        }
    }

    #[test]
    fn the_short_hashes_are_in_the_order_of_the_sightings_and_as_printed() {
        let s1 = seen("s1");
        let unanswered = |byte: u8| Printed::Unanswered(short_of(&object(byte), 7));
        let end = |bytes: [u8; 2]| CallEnd::Succeeded(bytes.map(unanswered).to_vec());
        let sightings = vec![
            identified(&s1, "t2", end([21, 22]), CallSpan::NoMark),
            unidentified(&s1, end([31, 32])),
            identified(&s1, "t1", end([11, 12]), CallSpan::NoMark),
        ];
        let links = links_of(sightings, &ledger(&[]), EvidencePolicy::RecordsOnly);
        let order: Vec<String> = links
            .shorts()
            .iter()
            .map(|(_, claim)| claim.short().as_str().to_owned())
            .collect();
        let expected: Vec<String> = [11, 12, 21, 22, 31, 32]
            .iter()
            .map(|byte| short_of(&object(*byte), 7).as_str().to_owned())
            .collect();
        assert_eq!(order, expected);
        let names: Vec<&SightingName> = links.shorts().iter().map(|(name, _)| name).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
    }

    #[test]
    fn a_short_hash_printed_by_two_calls_is_a_claim_of_each() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let end = || CallEnd::Succeeded(vec![Printed::Unanswered(short_of(&object(7), 7))]);
        let sightings = vec![
            identified(&s1, "t1", end(), CallSpan::NoMark),
            identified(&s2, "t2", end(), CallSpan::NoMark),
        ];
        let links = links_of(sightings, &ledger(&[]), EvidencePolicy::RecordsOnly);
        assert_eq!(links.shorts().len(), 2);
        assert_ne!(links.shorts()[0].0, links.shorts()[1].0);
        assert_eq!(links.shorts()[0].1, links.shorts()[1].1);
    }

    // ---- Readings -----------------------------------------------------------

    fn readings_of(contents: Vec<SightingContent>) -> Readings {
        Readings::of(&kept_sightings(contents))
    }

    #[test]
    fn a_sighting_without_the_id_of_its_call_is_counted_as_having_read_no_journal() {
        let readings = readings_of(vec![unidentified(&seen("s1"), succeeded(&[3]))]);
        assert_eq!(readings.no_call_id(), 1);
        assert_eq!(readings.no_mark(), 0);
        assert_eq!(readings.read(), 0);
        assert!(readings.unread().is_empty());
    }

    #[test]
    fn a_sighting_whose_call_found_no_mark_is_counted_as_having_read_no_journal() {
        let s1 = seen("s1");
        let readings = readings_of(vec![identified(
            &s1,
            "t1",
            succeeded(&[3]),
            CallSpan::NoMark,
        )]);
        assert_eq!(readings.no_call_id(), 0);
        assert_eq!(readings.no_mark(), 1);
        assert_eq!(readings.read(), 0);
        assert!(readings.unread().is_empty());
    }

    #[test]
    fn a_mark_elsewhere_and_an_unread_repository_are_counted_apart_from_the_journals() {
        let s1 = seen("s1");
        let cases = [
            (
                "a mark of another repository",
                CallSpan::MarkElsewhere,
                (1, 0),
            ),
            (
                "a repository that was not read",
                CallSpan::RepositoryUnread,
                (0, 1),
            ),
        ];
        assert_eq!(cases.len(), 2);
        for (name, span, expected) in cases {
            let readings = readings_of(vec![identified(&s1, "t1", succeeded(&[3]), span)]);
            let counted = (readings.mark_elsewhere(), readings.repository_unread());
            assert_eq!(counted, expected, "{name}");
            assert_eq!(readings.no_call_id() + readings.no_mark(), 0, "{name}");
            assert_eq!(readings.read(), 0, "{name}");
            assert!(readings.unread().is_empty(), "{name}");
        }
    }

    #[test]
    fn each_sighting_that_read_no_journal_is_counted_once_under_its_own_reason() {
        let s1 = seen("s1");
        let readings = readings_of(vec![
            unidentified(&s1, succeeded(&[3])),
            identified(&s1, "t1", succeeded(&[]), CallSpan::NoMark),
            identified(&s1, "t2", succeeded(&[]), CallSpan::MarkElsewhere),
            identified(&s1, "t3", succeeded(&[]), CallSpan::RepositoryUnread),
            identified(&s1, "t4", succeeded(&[]), CallSpan::RepositoryUnread),
        ]);
        let counted = (
            readings.no_call_id(),
            readings.no_mark(),
            readings.mark_elsewhere(),
            readings.repository_unread(),
        );
        assert_eq!(counted, (1, 1, 1, 2));
        assert_eq!(readings.read(), 0);
        assert!(readings.unread().is_empty());
    }

    #[test]
    fn a_journal_read_with_no_entry_added_is_read_and_not_unread() {
        let s1 = seen("s1");
        let span = CallSpan::Journals(spans(vec![(1, gained(vec![]))]));
        let readings = readings_of(vec![identified(&s1, "t1", succeeded(&[]), span)]);
        assert_eq!(readings.read(), 1);
        assert!(readings.unread().is_empty());
        assert_eq!(readings.no_call_id() + readings.no_mark(), 0);
    }

    #[test]
    fn journals_that_gave_no_span_are_added_up_by_reason_over_the_sightings() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let first = spans_from(
            vec![
                (1, kept_at_three()),
                (2, JournalMark::NoPosition(NoPositionAtMark::Off)),
            ],
            vec![(3, NowState::On)],
            vec![(1, Tail::WorktreeGone)],
        );
        let second = spans_from(
            vec![(1, kept_at_three()), (4, kept_at_three())],
            vec![],
            vec![(1, Tail::WorktreeGone), (4, gained(vec![]))],
        );
        let readings = readings_of(vec![
            identified(&s1, "t1", succeeded(&[]), CallSpan::Journals(first)),
            identified(&s2, "t2", succeeded(&[]), CallSpan::Journals(second)),
        ]);
        let expected = BTreeMap::from([
            (Unread::Kept(NotRead::WorktreeGone), 2),
            (Unread::NoPosition(NoPositionAtMark::Off), 1),
            (Unread::Unmarked(NowState::On), 1),
        ]);
        assert_eq!(readings.unread(), &expected);
        assert_eq!(readings.read(), 1);
    }

    // ---- ShortCounts --------------------------------------------------------

    /// The place of a reason in `ShortReason::ALL`: an exhaustive match, so a
    /// reason that is added does not compile until it is placed here, and the
    /// test below then fails until `ALL` lists it.
    fn place_in_all(reason: ShortReason) -> usize {
        match reason {
            ShortReason::NotFound => 0,
            ShortReason::Several => 1,
            ShortReason::NotACommit => 2,
            ShortReason::Unanswered => 3,
        }
    }

    #[test]
    fn all_lists_every_reason_a_short_hash_names_no_commit_once_in_order() {
        let places: Vec<usize> = ShortReason::ALL.into_iter().map(place_in_all).collect();
        assert_eq!(places, vec![0, 1, 2, 3]);
    }

    #[test]
    fn each_reason_a_short_hash_names_no_commit_is_counted_apart() {
        let asked = short_of(&object(5), 7);
        let lookup = |candidates: Vec<Candidate>| {
            Printed::Answered(HashLookup::new(asked.clone(), candidates).expect("a prefix"))
        };
        let several = vec![
            Candidate::Commit(sharing(&asked, '1')),
            Candidate::Commit(sharing(&asked, '2')),
        ];
        let cases = [
            (lookup(vec![]), ShortReason::NotFound),
            (lookup(several), ShortReason::Several),
            (
                lookup(vec![Candidate::Other(object(5))]),
                ShortReason::NotACommit,
            ),
            (
                Printed::Unanswered(short_of(&object(6), 7)),
                ShortReason::Unanswered,
            ),
        ];
        assert_eq!(cases.len(), 4);
        let calls = ledger(&[]);
        for (printed, reason) in cases {
            let content = unidentified(&seen("s1"), CallEnd::Succeeded(vec![printed]));
            let links = links_of(vec![content], &calls, EvidencePolicy::RecordsOnly);
            let counts = ShortCounts::of(&links);
            assert_eq!(
                counts.by_reason(),
                &BTreeMap::from([(reason, 1)]),
                "{reason:?}"
            );
        }
    }

    #[test]
    fn a_short_hash_that_two_sightings_print_is_counted_twice() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let end = || CallEnd::Succeeded(vec![unrecorded()]);
        let sightings = vec![
            identified(&s1, "t1", end(), CallSpan::NoMark),
            identified(&s2, "t2", end(), CallSpan::NoMark),
        ];
        let links = links_of(sightings, &ledger(&[]), EvidencePolicy::RecordsOnly);
        let counts = ShortCounts::of(&links);
        assert_eq!(
            counts.by_reason(),
            &BTreeMap::from([(ShortReason::NotFound, 2)])
        );
    }

    #[test]
    fn no_short_hash_gives_no_count() {
        let s1 = seen("s1");
        let sightings = vec![record(&s1, "t1")];
        let links = links_of(
            sightings,
            &ledger(&[("s1", RunRef::Main)]),
            EvidencePolicy::RecordsOnly,
        );
        assert!(ShortCounts::of(&links).by_reason().is_empty());
    }

    // ---- ClaimIndex -----------------------------------------------------------

    #[test]
    fn the_claim_index_says_which_commits_are_claimed_and_by_whom() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let sightings = kept_sightings(vec![record(&s1, "t1"), unidentified(&s2, succeeded(&[]))]);
        let index = ClaimIndex::of(&sightings);
        let three = object(3);
        assert_eq!(index.claim(&three, &s1), Claim::ByRun(commit(3)));
        assert_eq!(index.claim(&three, &s2), Claim::OtherRuns(commit(3)));
        assert_eq!(index.claim(&object(9), &s1), Claim::NoCommit);
        // A sighting that claims nothing still names its run.
        assert_eq!(index.run(&s2), SightingRun::Named);
        assert_eq!(index.run(&seen("s9")), SightingRun::NotNamed);
    }

    #[test]
    fn the_claim_index_tells_the_session_of_a_claim_from_the_sighting_it_came_from() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let sightings = kept_sightings(vec![record(&s1, "t1"), estimate(&s2, "t2")]);
        let index = ClaimIndex::of(&sightings);
        let of = |text: &str| -> Vec<CommitHash> {
            index
                .of_session(&session(text))
                .into_iter()
                .cloned()
                .collect()
        };
        assert_eq!(of("s1"), vec![commit(3)]);
        assert_eq!(of("s2"), vec![commit(3)]);
        assert!(of("s9").is_empty());
    }

    #[test]
    fn the_commits_judged_are_the_commits_claimed() {
        let (s1, s2) = (seen("s1"), seen("s2"));
        let sightings = kept_sightings(vec![
            record(&s1, "t1"),
            estimate_of(4, &s2, "t2"),
            estimate_of(5, &s2, "t3"),
        ]);
        let index = ClaimIndex::of(&sightings);
        let links = Links::of(
            &two_runs(),
            &sightings,
            &Corrections::default(),
            EvidencePolicy::WithEstimates,
        );
        let claimed: Vec<&CommitHash> = index.claimants().map(|(commit, _)| commit).collect();
        let judged: Vec<&CommitHash> = links.commits().keys().collect();
        assert_eq!(claimed, judged);
    }

    // ---- bind ---------------------------------------------------------------------

    #[test]
    fn a_hook_run_is_resolved_and_then_counted_by_the_policy() {
        let one = ledger_runs(&ledger(&[("s1", RunRef::Main)]));
        let several = ledger_runs(&ledger(&[
            ("s1", agent_run("a1", None)),
            ("s1", agent_run("a1", Some("p"))),
        ]));
        let main = seen("s1");
        let main_run = Run::new(session("s1"), RunRef::Main);
        let agent = seen_agent("s1", "a1");
        use EvidencePolicy::{RecordsOnly, WithEstimates};
        use Strength::{Estimate, Record};
        assert_eq!(
            bind(&main, Record, &one, RecordsOnly),
            Bound::Counted(LinkedRun::Ledger(main_run.clone()))
        );
        assert_eq!(
            bind(&main, Estimate, &one, RecordsOnly),
            Bound::NotCounted(LinkedRun::Ledger(main_run.clone()))
        );
        assert_eq!(
            bind(&main, Estimate, &one, WithEstimates),
            Bound::Counted(LinkedRun::Ledger(main_run))
        );
        assert_eq!(
            bind(&seen("s9"), Record, &one, RecordsOnly),
            Bound::Counted(LinkedRun::NoCalls(seen("s9")))
        );
        assert!(matches!(
            bind(&agent, Record, &several, RecordsOnly),
            Bound::Ambiguous { .. }
        ));
        assert!(matches!(
            resolve(&agent, &several),
            Resolved::Ambiguous { .. }
        ));
    }

    #[test]
    fn the_run_of_a_link_is_seen_as_a_hook_names_it() {
        use crate::domain::ids::{AgentId, SessionId};
        use crate::domain::observation::{Parent, SeenPlace};

        let session = SessionId::try_from("s1").expect("valid");
        let id = AgentId::try_from("a1").expect("valid");
        let ledger = LinkedRun::Ledger(Run::new(
            session.clone(),
            RunRef::Agent {
                id: id.clone(),
                parent: Parent::Main,
            },
        ));
        assert_eq!(
            ledger.seen(),
            SeenRun::new(session.clone(), SeenPlace::Agent(id))
        );
        let seen = SeenRun::new(session, SeenPlace::Main);
        assert_eq!(LinkedRun::NoCalls(seen.clone()).seen(), seen);
    }
}
