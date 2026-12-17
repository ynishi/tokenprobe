//! The corrections of links, and what they decide of a commit after the rule
//! (REQ-11, REQ-12, REQ-14, REQ-27; ADR-9, ADR-11, ADR-38, ADR-65, ADR-71,
//! ADR-73, ADR-78, ADR-79).
//!
//! ```text
//! Proposal { object, run, says }  --AdmittedCorrection::of(.., calls, sightings,
//!                                      corrections)-->  AdmittedCorrection  | CorrectionRefused
//!   ClaimIndex::claim   NoCommit                                   -> UnknownCommit
//!   resolve + ClaimIndex::run  no call, no sighting of the run     -> UnknownRun
//!   NotMade, no claim by the run, not the person now               -> NoSuchLink
//!   the key of the last correction of the commit                   -> `after`
//! AdmittedCorrection::against(kept)   same run and says -> Ok | RecordedAtOnce
//!
//! Corrections::new(kept*)   each commit's corrections in one chain, from the one
//!                           that follows none  | BrokenChain
//!
//! Folded::of(chain)    person: who made the commit now  removed: who did not, since
//!   Made(R)     person := R,  R leaves removed
//!   NotMade(R)  person := none when it was R,  R enters removed
//!
//! settle(rule, chain, ledger runs, policy) --> Settled { decision, corrections }
//!   person R, the rule links the commit to R        Confirmed { by, link }
//!   person R, otherwise                             Corrected { by, bind(R, estimate) }
//!   no person, the rule links it to a removed R     Corrected { by, Removed }
//!   otherwise                                       Rule(judgement)
//!
//! Settled::settles()   Linked(MadeLink: Sightings | Correction)
//!                      | Unlinked(Unmade: Rule | Corrections)
//! ```
//!
//! The corrections of a commit are one chain: a correction is named by its
//! commit and the correction it follows, so the store keeps one correction after
//! another and no more, and the order of the chain is their order (ADR-78). Time
//! is data only: it is neither their order, nor their name, nor what two of them
//! are compared by.
//!
//! Invariants:
//!
//! - Whether the corrections of a commit are one chain is [`Corrections::new`]
//!   alone. A correction that follows none kept for its commit is refused as a
//!   whole, never skipped.
//! - Whether a correction is accepted, and why not, is
//!   [`AdmittedCorrection::of`] alone; whether a correction found under the same
//!   name is the same is [`AdmittedCorrection::against`] alone.
//! - Where the corrections of a commit leave it is `Folded::of`, which the
//!   acceptance of a removal and `settle` both ask; what they decide of the rule's
//!   judgement is `settle` alone.
//! - Whether a link a correction makes is a record or an estimate is
//!   [`Correction::strength`] alone: a correction is made after the work, so an
//!   estimate (REQ-11, ADR-79).
//! - The rule is not changed: a correction decides after it, and a commit it
//!   decides keeps the judgement it replaced.
//!
//! # Errors
//!
//! - [`CorrectionRefused`] says why a correction is not accepted; each variant's
//!   message says what to do.
//! - [`BrokenChain`]: corrections follow one that is not kept. Move the files it
//!   names out of the ledger, or restore the correction they follow from a
//!   backup, and record the corrections again.
//! - [`CorrectionKeyError`]: a stored key is not 64 lowercase hexadecimal
//!   characters.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::domain::call::Calls;
use crate::domain::commit::{CommitHash, ObjectHash};
use crate::domain::hex::{from_lower_hex, lower_hex};
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Run, SeenPlace, SeenRun};
use crate::domain::time::Timestamp;

use super::evidence::Strength;
use super::links::{
    Bound, Claim, ClaimIndex, EvidencePolicy, Judgement, KeptSightings, Link, LinkedRun, Resolved,
    SightingRun, UnlinkedReason, bind, ledger_runs, resolve,
};

/// What a correction says of a commit and a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Says {
    /// The run made the commit.
    Made,
    /// The run did not make the commit.
    NotMade,
}

/// The name of a kept correction: a digest the store makes of its commit and of
/// the correction it follows. Only compared for equality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CorrectionKey([u8; 32]);

impl CorrectionKey {
    /// Wraps a SHA-256 digest made outside the domain.
    pub fn from_sha256(bytes: &[u8; 32]) -> CorrectionKey {
        Self(*bytes)
    }

    /// The digest as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        lower_hex(&self.0)
    }

    /// The key that `text` writes: exactly 64 lowercase hexadecimal characters,
    /// as [`CorrectionKey::to_hex`] makes them. The one way a stored key is read
    /// back.
    ///
    /// # Errors
    ///
    /// [`CorrectionKeyError::NotLowerHex`]: the text is not 64 characters of
    /// `0-9` and `a-f`.
    pub fn from_hex(text: &str) -> Result<CorrectionKey, CorrectionKeyError> {
        from_lower_hex::<32>(text)
            .map(Self)
            .ok_or(CorrectionKeyError::NotLowerHex)
    }
}

/// Why a text is not the key of a correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CorrectionKeyError {
    /// The text is not 64 characters of `0-9` and `a-f`.
    #[error("a correction key is 64 lowercase hexadecimal characters")]
    NotLowerHex,
}

/// What one correction says (REQ-14), with the correction of the same commit it
/// follows, and when it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    commit: CommitHash,
    after: Option<CorrectionKey>,
    run: SeenRun,
    says: Says,
    made_at: Timestamp,
}

impl Correction {
    /// A correction of `commit` that says `run` made it or did not, following
    /// `after` (none for the first of the commit), made at `made_at`. Made by the
    /// store's mapper, which reads one back, and by [`AdmittedCorrection::of`].
    pub fn new(
        commit: CommitHash,
        after: Option<CorrectionKey>,
        run: SeenRun,
        says: Says,
        made_at: Timestamp,
    ) -> Correction {
        Self {
            commit,
            after,
            run,
            says,
            made_at,
        }
    }

    /// The commit whose link it corrects.
    pub fn commit(&self) -> &CommitHash {
        &self.commit
    }

    /// The correction of the same commit it follows; none for the first.
    pub fn after(&self) -> Option<&CorrectionKey> {
        self.after.as_ref()
    }

    /// The run the correction speaks of, as a hook names a run (ADR-65).
    pub fn run(&self) -> &SeenRun {
        &self.run
    }

    /// Whether the run made the commit or did not.
    pub fn says(&self) -> Says {
        self.says
    }

    /// When it was made: data only, neither the order of corrections, nor their
    /// name, nor what two of them are compared by (ADR-71, ADR-78).
    pub fn made_at(&self) -> Timestamp {
        self.made_at
    }

    /// A link a correction makes is an estimate: it is made afterwards (REQ-11,
    /// ADR-79). The one place that is decided.
    pub fn strength(&self) -> Strength {
        Strength::Estimate
    }
}

/// A correction as the store keeps it, with its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptCorrection {
    key: CorrectionKey,
    correction: Correction,
}

impl KeptCorrection {
    /// The correction kept under `key`.
    pub fn new(key: CorrectionKey, correction: Correction) -> KeptCorrection {
        Self { key, correction }
    }

    /// The name it is kept under.
    pub fn key(&self) -> &CorrectionKey {
        &self.key
    }

    /// What it says.
    pub fn correction(&self) -> &Correction {
        &self.correction
    }
}

/// What a person asks to be recorded: that `run` made the commit named `object`,
/// or did not. Whether the ledger knows the commit and the run is
/// [`AdmittedCorrection::of`]'s to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    object: ObjectHash,
    run: SeenRun,
    says: Says,
}

impl Proposal {
    /// A proposal that `run` made the commit named `object`, or did not.
    pub fn new(object: ObjectHash, run: SeenRun, says: Says) -> Proposal {
        Self { object, run, says }
    }

    /// The name of the commit.
    pub fn object(&self) -> &ObjectHash {
        &self.object
    }

    /// The run.
    pub fn run(&self) -> &SeenRun {
        &self.run
    }

    /// What is said.
    pub fn says(&self) -> Says {
        self.says
    }
}

/// A correction the ledger accepts: made by [`AdmittedCorrection::of`] alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedCorrection(Correction);

impl AdmittedCorrection {
    /// Accepts `proposal`, to be kept as a correction made at `made_at`, or says
    /// why not.
    ///
    /// `calls` is every call and `sightings` every sighting of the ledger, and
    /// `corrections` every correction kept: the index of the claims and the runs
    /// of the ledger are made here from them, so that none of another ledger can
    /// be passed. The correction follows the last of the commit's chain.
    ///
    /// # Errors
    ///
    /// [`CorrectionRefused`], by the first of its reasons that holds.
    pub fn of(
        proposal: Proposal,
        made_at: Timestamp,
        calls: &Calls,
        sightings: &KeptSightings,
        corrections: &Corrections,
    ) -> Result<AdmittedCorrection, CorrectionRefused> {
        let Proposal { object, run, says } = proposal;
        let claims = ClaimIndex::of(sightings);
        let (commit, claimed_by_run) = match claims.claim(&object, &run) {
            Claim::NoCommit => return Err(CorrectionRefused::UnknownCommit(object)),
            Claim::OtherRuns(commit) => (commit, false),
            Claim::ByRun(commit) => (commit, true),
        };
        if let Resolved::Run(LinkedRun::NoCalls(_)) = resolve(&run, &ledger_runs(calls))
            && claims.run(&run) == SightingRun::NotNamed
        {
            return Err(CorrectionRefused::UnknownRun(run));
        }
        let chain = corrections.chain(&commit);
        if says == Says::NotMade && !claimed_by_run && !Folded::of(chain).person_is(&run) {
            return Err(CorrectionRefused::NoSuchLink { run, commit });
        }
        let after = chain.last().map(|last| *last.key());
        Ok(AdmittedCorrection(Correction::new(
            commit, after, run, says, made_at,
        )))
    }

    /// Checks what the store found under the same name: the same correction, or
    /// one recorded at once by another command.
    ///
    /// The run and what is said are compared, and the time is not (ADR-71,
    /// ADR-78).
    ///
    /// # Errors
    ///
    /// [`CorrectionRefused::RecordedAtOnce`]: `kept` says otherwise.
    pub fn against(&self, kept: &KeptCorrection) -> Result<(), CorrectionRefused> {
        let found = kept.correction();
        if found.run == self.0.run && found.says == self.0.says {
            Ok(())
        } else {
            Err(CorrectionRefused::RecordedAtOnce {
                first: Box::new(kept.clone()),
            })
        }
    }

    /// The correction to keep.
    pub fn correction(&self) -> &Correction {
        &self.0
    }
}

/// Why a correction is not accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CorrectionRefused {
    /// No sighting of the ledger claims a commit of this name.
    UnknownCommit(ObjectHash),
    /// The ledger has no call and no sighting of this run.
    UnknownRun(SeenRun),
    /// The correction says the run did not make the commit, and nothing says it
    /// did: there is no link to remove.
    NoSuchLink {
        /// The run.
        run: SeenRun,
        /// The commit.
        commit: CommitHash,
    },
    /// Another correction was kept after the same one first.
    RecordedAtOnce {
        /// The correction kept. It is boxed so that the error stays small, as
        /// every function that can refuse a correction returns it.
        first: Box<KeptCorrection>,
    },
}

/// How a person is told a run a hook named: `the main run of session s1`,
/// `agent a1 of session s1`. The refusals of a correction say a run so, and so
/// do the texts of `links` and `outcomes`.
pub fn run_words(run: &SeenRun) -> String {
    match run.place() {
        SeenPlace::Main => format!("the main run of session {}", run.session().as_str()),
        SeenPlace::Agent(id) => {
            format!(
                "agent {} of session {}",
                id.as_str(),
                run.session().as_str()
            )
        }
    }
}

impl fmt::Display for CorrectionRefused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommit(object) => write!(
                formatter,
                "no sighting in the ledger claims the commit {}, so it has no link to correct",
                object.as_str()
            ),
            Self::UnknownRun(run) => write!(
                formatter,
                "the ledger has no call and no sighting of {}",
                run_words(run)
            ),
            Self::NoSuchLink { run, commit } => write!(
                formatter,
                "no sighting of {} claims the commit {}, and the corrections of it do not say \
                 that run made it now, so there is no link to remove",
                run_words(run),
                commit.as_str()
            ),
            Self::RecordedAtOnce { first } => {
                let said = first.correction();
                let what = match said.says() {
                    Says::Made => "made it",
                    Says::NotMade => "did not make it",
                };
                write!(
                    formatter,
                    "another correction of the commit {} was recorded at the same time: it says \
                     {} {what}; run the command again to follow it",
                    said.commit().as_str(),
                    run_words(said.run())
                )
            }
        }
    }
}

impl std::error::Error for CorrectionRefused {}

/// Every kept correction, grouped by commit, each commit's in the order of its
/// chain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Corrections(BTreeMap<CommitHash, Vec<KeptCorrection>>);

impl Corrections {
    /// Puts each commit's corrections in one chain from the one that follows
    /// none: the one place it is decided whether they make one.
    ///
    /// # Errors
    ///
    /// [`BrokenChain`]: some correction is not reached from the first of its
    /// commit, because the one it follows is not kept (or because another
    /// follows the same one). Every such commit is in the error, with every
    /// correction not reached.
    pub fn new(kept: Vec<KeptCorrection>) -> Result<Corrections, BrokenChain> {
        let mut by_commit: BTreeMap<CommitHash, Vec<KeptCorrection>> = BTreeMap::new();
        for item in kept {
            by_commit
                .entry(item.correction.commit.clone())
                .or_default()
                .push(item);
        }
        let mut chains = BTreeMap::new();
        let mut broken = Vec::new();
        for (commit, mut remaining) in by_commit {
            let mut chain: Vec<KeptCorrection> = Vec::with_capacity(remaining.len());
            loop {
                let cursor = chain.last().map(|last| &last.key);
                let Some(index) = remaining
                    .iter()
                    .position(|item| item.correction.after.as_ref() == cursor)
                else {
                    break;
                };
                chain.push(remaining.remove(index));
            }
            match NonEmpty::new(remaining.into_iter().map(|item| item.key).collect()) {
                Some(keys) => broken.push((commit, keys)),
                None => {
                    chains.insert(commit, chain);
                }
            }
        }
        match NonEmpty::new(broken) {
            Some(commits) => Err(BrokenChain(commits)),
            None => Ok(Corrections(chains)),
        }
    }

    /// The corrections of `commit`, in the order of their chain; none when it
    /// has none.
    pub fn chain(&self, commit: &CommitHash) -> &[KeptCorrection] {
        self.0.get(commit).map(Vec::as_slice).unwrap_or_default()
    }

    /// Every commit that has a correction, in the order of the commits, with its
    /// chain.
    pub fn iter(&self) -> impl Iterator<Item = (&CommitHash, &[KeptCorrection])> {
        self.0
            .iter()
            .map(|(commit, chain)| (commit, chain.as_slice()))
    }
}

/// The corrections that their commit's chain does not reach: every such commit,
/// each with every one of them, so that the person can move them all out at
/// once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenChain(NonEmpty<(CommitHash, NonEmpty<CorrectionKey>)>);

impl BrokenChain {
    /// Each commit whose corrections are not one chain, with the keys of the
    /// corrections not reached.
    pub fn commits(&self) -> &[(CommitHash, NonEmpty<CorrectionKey>)] {
        self.0.as_slice()
    }
}

impl fmt::Display for BrokenChain {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self
            .commits()
            .iter()
            .map(|(commit, keys)| {
                let named: Vec<String> =
                    keys.as_slice().iter().map(CorrectionKey::to_hex).collect();
                format!("{} of the commit {}", named.join(", "), commit.as_str())
            })
            .collect();
        write!(
            formatter,
            "corrections that follow no correction kept for their commit: {}; move these \
             files out of the ledger, or restore the correction they follow from a backup, \
             and record the corrections again",
            parts.join("; ")
        )
    }
}

impl std::error::Error for BrokenChain {}

/// Where the corrections of one commit leave it: who made it now, and who has
/// been said not to have made it since.
struct Folded<'a> {
    person: Option<(&'a SeenRun, &'a KeptCorrection)>,
    removed: BTreeMap<&'a SeenRun, &'a KeptCorrection>,
}

impl<'a> Folded<'a> {
    /// Folds the chain in its order. It depends on neither the policy nor the
    /// rule's judgement.
    fn of(chain: &'a [KeptCorrection]) -> Folded<'a> {
        let mut folded = Folded {
            person: None,
            removed: BTreeMap::new(),
        };
        for kept in chain {
            let run = kept.correction.run();
            match kept.correction.says {
                Says::Made => {
                    folded.person = Some((run, kept));
                    folded.removed.remove(run);
                }
                Says::NotMade => {
                    if folded.person.is_some_and(|(held, _)| held == run) {
                        folded.person = None;
                    }
                    folded.removed.insert(run, kept);
                }
            }
        }
        folded
    }

    /// Whether `run` is the one the corrections say made the commit now.
    fn person_is(&self, run: &SeenRun) -> bool {
        self.person.is_some_and(|(held, _)| held == run)
    }
}

/// What the rule and the corrections together decide of a commit, with its
/// corrections in the order of their chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    decision: Decision,
    corrections: Vec<KeptCorrection>,
}

impl Settled {
    /// What was decided.
    pub fn decision(&self) -> &Decision {
        &self.decision
    }

    /// Every correction of the commit, in the order of their chain.
    pub fn corrections(&self) -> &[KeptCorrection] {
        &self.corrections
    }

    /// What the commit comes to after the rule and the corrections: linked to a
    /// run, with what made the link, or not linked, with why. The one place the
    /// decision is told as a link or as no link, and a link as the rule's or as
    /// the corrections' (ADR-79).
    pub fn settles(&self) -> Settles<'_> {
        match &self.decision {
            Decision::Rule(Judgement::Linked(link)) | Decision::Confirmed { link, .. } => {
                Settles::Linked(MadeLink::Sightings(link))
            }
            Decision::Rule(Judgement::Unlinked(reason)) => Settles::Unlinked(Unmade::Rule(reason)),
            Decision::Corrected { by, outcome } => match outcome.split() {
                Corrected::Links(run) => Settles::Linked(MadeLink::Correction { run, by }),
                Corrected::Unlinks(unlinks) => {
                    Settles::Unlinked(Unmade::Corrections { by, unlinks })
                }
            },
        }
    }

    /// The run the commit is linked to by the decision, with the strength of
    /// what it rests on; none when it is not linked. Told from
    /// [`Settled::settles`]: the one place that says which run, and how
    /// strongly.
    pub fn linked(&self) -> Option<(&LinkedRun, Strength)> {
        match self.settles() {
            Settles::Linked(made) => Some((made.run(), made.strength())),
            Settles::Unlinked(_) => None,
        }
    }
}

/// What made a link (ADR-79): the rule, from the sightings, whether or not a
/// correction checked it; or the corrections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeBy {
    /// The rule made it, from the sightings.
    Sightings,
    /// The corrections made it.
    Correction,
}

/// A link of a settled commit, with what made it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeLink<'a> {
    /// The rule's link, from the sightings; a correction that agrees checked it.
    Sightings(&'a Link),
    /// The run the corrections say made the commit, as an estimate.
    Correction {
        /// The run.
        run: &'a LinkedRun,
        /// The correction that made the link.
        by: &'a KeptCorrection,
    },
}

impl<'a> MadeLink<'a> {
    /// What made the link.
    pub fn made_by(&self) -> MadeBy {
        match self {
            Self::Sightings(_) => MadeBy::Sightings,
            Self::Correction { .. } => MadeBy::Correction,
        }
    }

    /// The run the commit is linked to.
    pub fn run(&self) -> &'a LinkedRun {
        match *self {
            Self::Sightings(link) => link.run(),
            Self::Correction { run, .. } => run,
        }
    }

    /// The strength of what it rests on: the evidence of the sightings, or the
    /// correction's.
    pub fn strength(&self) -> Strength {
        match self {
            Self::Sightings(link) => link.evidence().strength(),
            Self::Correction { by, .. } => by.correction().strength(),
        }
    }
}

/// Why a settled commit has no link: the rule's reason, or the corrections'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unmade<'a> {
    /// The rule judged it unlinked.
    Rule(&'a UnlinkedReason),
    /// The corrections decided it is not linked.
    Corrections {
        /// The correction that decided it.
        by: &'a KeptCorrection,
        /// Why and how the corrections leave it unlinked.
        unlinks: Unlinks<'a>,
    },
}

/// What a commit comes to after the rule and the corrections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settles<'a> {
    /// The commit is linked to a run, by what [`MadeLink::made_by`] says.
    Linked(MadeLink<'a>),
    /// The commit is not linked.
    Unlinked(Unmade<'a>),
}

/// What decided a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// No correction decides it: the rule's judgement stands.
    Rule(Judgement),
    /// A correction says what the rule says: the rule's link stands, checked by a
    /// person. A correction checks only a link.
    Confirmed {
        /// The correction that says it.
        by: KeptCorrection,
        /// The rule's link, which stands.
        link: Link,
    },
    /// The corrections decide otherwise than the rule.
    Corrected {
        /// The correction that decides it.
        by: KeptCorrection,
        /// What it decided, with the judgement it replaced.
        outcome: CorrectedOutcome,
    },
}

impl Decision {
    /// The correction that decided or checked the commit, if one did.
    pub fn by(&self) -> Option<&KeptCorrection> {
        match self {
            Self::Rule(_) => None,
            Self::Confirmed { by, .. } | Self::Corrected { by, .. } => Some(by),
        }
    }
}

/// What the corrections decided in place of the rule: the commit bound to the
/// run they say made it (`bind`), or no link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CorrectedOutcome {
    /// Linked to the run, as an estimate, and it counts under the policy.
    Linked {
        /// The run.
        run: LinkedRun,
        /// What the rule said.
        replaced: Judgement,
    },
    /// The run is the one the corrections say, and an estimate does not count
    /// under the policy.
    NotCounted {
        /// The run.
        run: LinkedRun,
        /// What the rule said.
        replaced: Judgement,
    },
    /// The run the corrections say matches two or more runs of the ledger.
    RunAmbiguous {
        /// The run the corrections name.
        seen: SeenRun,
        /// The first run of the ledger it matches, in the order of [`Run`].
        first: Run,
        /// The others, in that order.
        rest: NonEmpty<Run>,
        /// What the rule said.
        replaced: Judgement,
    },
    /// The rule's link is removed: the corrections say its run did not make the
    /// commit, and none says another did.
    Removed {
        /// The link the rule made.
        removed: Link,
    },
}

impl CorrectedOutcome {
    /// What the rule said, which this replaced.
    pub fn replaced(&self) -> Judgement {
        match self {
            Self::Linked { replaced, .. }
            | Self::NotCounted { replaced, .. }
            | Self::RunAmbiguous { replaced, .. } => replaced.clone(),
            Self::Removed { removed } => Judgement::Linked(removed.clone()),
        }
    }

    /// What the corrections leave of the commit, as a link to a run or as no
    /// link for a reason: the one place the outcome that links the commit is
    /// told from the ones that do not, so that what is written for a reason
    /// never meets the outcome that has none.
    pub fn split(&self) -> Corrected<'_> {
        match self {
            Self::Linked { run, .. } => Corrected::Links(run),
            Self::NotCounted { run, replaced } => {
                Corrected::Unlinks(Unlinks::NotCounted { run, replaced })
            }
            Self::RunAmbiguous {
                first,
                rest,
                replaced,
                ..
            } => Corrected::Unlinks(Unlinks::RunAmbiguous {
                first,
                rest,
                replaced,
            }),
            Self::Removed { removed } => Corrected::Unlinks(Unlinks::Removed { removed }),
        }
    }
}

/// What the corrections leave of a commit: a link to a run, or no link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corrected<'a> {
    /// The commit is linked to this run, as an estimate.
    Links(&'a LinkedRun),
    /// The commit is not linked, for a reason that [`Unlinks::why`] names.
    Unlinks(Unlinks<'a>),
}

/// Why and how the corrections leave a commit unlinked, with what each reason
/// rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlinks<'a> {
    /// A run is said to have made the commit, and an estimate does not count.
    NotCounted {
        /// The run the commit would be linked to.
        run: &'a LinkedRun,
        /// What the rule said.
        replaced: &'a Judgement,
    },
    /// The run said to have made the commit is two or more runs of the ledger.
    RunAmbiguous {
        /// The first run of the ledger it matches, in the order of [`Run`].
        first: &'a Run,
        /// The others, in that order.
        rest: &'a NonEmpty<Run>,
        /// What the rule said.
        replaced: &'a Judgement,
    },
    /// The rule's link is removed.
    Removed {
        /// The link the rule made.
        removed: &'a Link,
    },
}

impl Unlinks<'_> {
    /// Which reason it is.
    pub fn why(&self) -> Unlinking {
        match self {
            Self::NotCounted { .. } => Unlinking::NotCounted,
            Self::RunAmbiguous { .. } => Unlinking::RunAmbiguous,
            Self::Removed { .. } => Unlinking::Removed,
        }
    }
}

/// The reasons the corrections leave a commit unlinked, by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unlinking {
    /// A run is said to have made the commit, and an estimate does not count.
    NotCounted,
    /// The run said to have made the commit is two or more runs of the ledger.
    RunAmbiguous,
    /// The rule's link is removed.
    Removed,
}

impl Unlinking {
    /// Every reason, in the order they are tried: `RunAmbiguous` first, as
    /// `settle` binds the run before it asks whether the estimate counts, then
    /// `NotCounted`, and `Removed` where the corrections name no run.
    pub const ALL: [Unlinking; 3] = [
        Unlinking::RunAmbiguous,
        Unlinking::NotCounted,
        Unlinking::Removed,
    ];
}

/// Whether `link`'s run is the run `seen` names (ADR-65): the same session and,
/// for an agent, the same agent id, whatever its parent.
fn names(run: &LinkedRun, seen: &SeenRun) -> bool {
    match run {
        LinkedRun::Ledger(run) => {
            matches!(resolve(seen, [run]), Resolved::Run(LinkedRun::Ledger(_)))
        }
        LinkedRun::NoCalls(held) => held == seen,
    }
}

/// What `rule` and the corrections `chain` of the commit decide, by the table:
/// the one function that does. `ledger` is the runs of the ledger.
pub(super) fn settle(
    rule: Judgement,
    chain: Vec<KeptCorrection>,
    ledger: &BTreeSet<Run>,
    policy: EvidencePolicy,
) -> Settled {
    let decision = decide(rule, &chain, ledger, policy);
    Settled {
        decision,
        corrections: chain,
    }
}

fn decide(
    rule: Judgement,
    chain: &[KeptCorrection],
    ledger: &BTreeSet<Run>,
    policy: EvidencePolicy,
) -> Decision {
    let folded = Folded::of(chain);
    if let Some((run, by)) = folded.person {
        let rule = match rule {
            Judgement::Linked(link) if names(link.run(), run) => {
                return Decision::Confirmed {
                    by: by.clone(),
                    link,
                };
            }
            rule => rule,
        };
        let outcome = match bind(run, by.correction().strength(), ledger, policy) {
            Bound::Counted(linked) => CorrectedOutcome::Linked {
                run: linked,
                replaced: rule,
            },
            Bound::NotCounted(linked) => CorrectedOutcome::NotCounted {
                run: linked,
                replaced: rule,
            },
            Bound::Ambiguous { first, rest } => CorrectedOutcome::RunAmbiguous {
                seen: run.clone(),
                first,
                rest,
                replaced: rule,
            },
        };
        return Decision::Corrected {
            by: by.clone(),
            outcome,
        };
    }
    if let Judgement::Linked(link) = &rule
        && let Some(by) = folded
            .removed
            .iter()
            .find(|(run, _)| names(link.run(), run))
            .map(|(_, by)| *by)
    {
        return Decision::Corrected {
            by: by.clone(),
            outcome: CorrectedOutcome::Removed {
                removed: link.clone(),
            },
        };
    }
    Decision::Rule(rule)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commit::fixtures::{commit, made, object};
    use crate::domain::link::links::Links;
    use crate::domain::link::links::fixtures::{
        adding, agent_run, identified, kept_sightings, ledger, seen, seen_agent, succeeded,
    };
    use crate::domain::link::sighting::{CallSpan, SightingContent};
    use crate::domain::observation::RunRef;

    fn key(n: u8) -> CorrectionKey {
        CorrectionKey::from_sha256(&[n; 32])
    }

    /// The correction `n` of commit `byte`, following the one numbered `after`,
    /// that says `run` made it or did not.
    fn kept(n: u8, byte: u8, after: Option<u8>, run: &SeenRun, says: Says) -> KeptCorrection {
        let correction = Correction::new(
            commit(byte),
            after.map(key),
            run.clone(),
            says,
            Timestamp::from_unix_nanos(i64::from(n)),
        );
        KeptCorrection::new(key(n), correction)
    }

    fn chain_of(items: Vec<KeptCorrection>) -> Corrections {
        Corrections::new(items).expect("one chain")
    }

    /// Run `s1` made commit 3: named and added.
    fn record() -> SightingContent {
        identified(
            &seen("s1"),
            "t1",
            succeeded(&[3]),
            adding(vec![made(Some(2), 3)]),
        )
    }

    /// Run `s2` only names commit 4.
    fn names_four() -> SightingContent {
        identified(&seen("s2"), "t2", succeeded(&[4]), CallSpan::NoMark)
    }

    fn runs() -> Calls {
        ledger(&[
            ("s1", RunRef::Main),
            ("s1", agent_run("a1", None)),
            ("s2", RunRef::Main),
        ])
    }

    fn links_with(corrections: &Corrections, policy: EvidencePolicy) -> Links {
        let sightings = kept_sightings(vec![record(), names_four()]);
        Links::of(&runs(), &sightings, corrections, policy)
    }

    fn decision_of(links: &Links, byte: u8) -> &Decision {
        links
            .commits()
            .get(&commit(byte))
            .expect("the commit is claimed")
            .decision()
    }

    // ---- Corrections::new ------------------------------------------------------

    #[test]
    fn the_corrections_of_a_commit_are_put_in_the_order_of_their_chain() {
        let main = seen("s1");
        let items = vec![
            kept(3, 3, Some(2), &main, Says::Made),
            kept(1, 3, None, &main, Says::NotMade),
            kept(2, 3, Some(1), &main, Says::Made),
            kept(4, 4, None, &main, Says::Made),
        ];
        let corrections = chain_of(items);
        let keys = |byte: u8| -> Vec<CorrectionKey> {
            corrections
                .chain(&commit(byte))
                .iter()
                .map(|item| *item.key())
                .collect()
        };
        assert_eq!(keys(3), vec![key(1), key(2), key(3)]);
        assert_eq!(keys(4), vec![key(4)]);
        assert!(corrections.chain(&commit(9)).is_empty());
        assert_eq!(corrections.iter().count(), 2);
    }

    #[test]
    fn corrections_that_follow_none_kept_are_a_broken_chain_naming_all_of_them() {
        let main = seen("s1");
        let items = vec![
            // Commit 3 has no first correction; 1 follows a correction not kept.
            kept(1, 3, Some(9), &main, Says::Made),
            kept(2, 3, Some(1), &main, Says::NotMade),
            // Commit 4 is cut in the middle: 5 is kept, 7 follows 6 that is not.
            kept(4, 4, None, &main, Says::Made),
            kept(5, 4, Some(4), &main, Says::NotMade),
            kept(7, 4, Some(6), &main, Says::Made),
            // Commit 5 is whole.
            kept(8, 5, None, &main, Says::Made),
        ];
        let Err(broken) = Corrections::new(items) else {
            panic!("a chain is broken");
        };
        let named: Vec<(CommitHash, Vec<CorrectionKey>)> = broken
            .commits()
            .iter()
            .map(|(commit, keys)| (commit.clone(), keys.as_slice().to_vec()))
            .collect();
        assert_eq!(
            named,
            vec![(commit(3), vec![key(1), key(2)]), (commit(4), vec![key(7)])]
        );
        let text = broken.to_string();
        assert!(text.contains(&key(1).to_hex()), "{text}");
        assert!(text.contains(&key(7).to_hex()), "{text}");
        assert!(
            text.contains("move these files out of the ledger"),
            "{text}"
        );
    }

    #[test]
    fn a_correction_key_is_read_back_from_the_text_it_is_written_as() {
        assert_eq!(CorrectionKey::from_hex(&key(7).to_hex()), Ok(key(7)));
        assert_eq!(
            CorrectionKey::from_hex(&"a".repeat(63)),
            Err(CorrectionKeyError::NotLowerHex)
        );
        assert_eq!(
            CorrectionKey::from_hex(&"A".repeat(64)),
            Err(CorrectionKeyError::NotLowerHex)
        );
    }

    // ---- AdmittedCorrection::of ------------------------------------------------

    fn admit(
        byte: u8,
        run: &SeenRun,
        says: Says,
        corrections: &Corrections,
    ) -> Result<AdmittedCorrection, CorrectionRefused> {
        AdmittedCorrection::of(
            Proposal::new(object(byte), run.clone(), says),
            Timestamp::from_unix_nanos(77),
            &runs(),
            &kept_sightings(vec![record(), names_four()]),
            corrections,
        )
    }

    #[test]
    fn a_commit_no_sighting_claims_is_refused_first() {
        let none = Corrections::default();
        // Neither the commit nor the run is known: the commit is the first reason.
        let refused = admit(9, &seen("s9"), Says::Made, &none);
        assert_eq!(refused, Err(CorrectionRefused::UnknownCommit(object(9))));
        let text = refused.expect_err("refused").to_string();
        assert!(text.contains("so it has no link to correct"), "{text}");
    }

    #[test]
    fn a_run_no_call_and_no_sighting_names_is_refused() {
        let none = Corrections::default();
        let refused = admit(3, &seen("s9"), Says::Made, &none);
        assert_eq!(refused, Err(CorrectionRefused::UnknownRun(seen("s9"))));
        // A run only a sighting names is known, and a run only the ledger's calls
        // have is too.
        assert!(admit(3, &seen("s2"), Says::Made, &none).is_ok());
        assert!(admit(3, &seen_agent("s1", "a1"), Says::Made, &none).is_ok());
        // An agent that only a sighting names is known.
        let sightings = kept_sightings(vec![
            record(),
            identified(
                &seen_agent("s1", "a5"),
                "t5",
                succeeded(&[]),
                CallSpan::NoMark,
            ),
        ]);
        let accepted = AdmittedCorrection::of(
            Proposal::new(object(3), seen_agent("s1", "a5"), Says::Made),
            Timestamp::from_unix_nanos(1),
            &runs(),
            &sightings,
            &none,
        );
        assert!(accepted.is_ok());
    }

    #[test]
    fn a_removal_needs_a_claim_of_the_run_or_a_correction_that_says_it_made_the_commit() {
        let none = Corrections::default();
        let main = seen("s1");
        // Run s2 does not claim commit 3, and no correction says it made it.
        let refused = admit(3, &seen("s2"), Says::NotMade, &none);
        assert_eq!(
            refused,
            Err(CorrectionRefused::NoSuchLink {
                run: seen("s2"),
                commit: commit(3)
            })
        );
        let text = refused.expect_err("refused").to_string();
        assert!(text.contains("so there is no link to remove"), "{text}");
        // Run s1 claims it.
        assert!(admit(3, &main, Says::NotMade, &none).is_ok());
        // A correction says s2 made it now: it can be removed, and once removed
        // it cannot be again.
        let made_by = chain_of(vec![kept(1, 3, None, &seen("s2"), Says::Made)]);
        assert!(admit(3, &seen("s2"), Says::NotMade, &made_by).is_ok());
        let removed = chain_of(vec![
            kept(1, 3, None, &seen("s2"), Says::Made),
            kept(2, 3, Some(1), &seen("s2"), Says::NotMade),
        ]);
        assert!(matches!(
            admit(3, &seen("s2"), Says::NotMade, &removed),
            Err(CorrectionRefused::NoSuchLink { .. })
        ));
    }

    #[test]
    fn an_accepted_correction_follows_the_last_of_its_commit() {
        let main = seen("s1");
        let first = admit(3, &main, Says::Made, &Corrections::default()).expect("accepted");
        assert_eq!(first.correction().after(), None);
        assert_eq!(first.correction().commit(), &commit(3));
        assert_eq!(first.correction().made_at(), Timestamp::from_unix_nanos(77));
        let chain = chain_of(vec![
            kept(1, 3, None, &main, Says::Made),
            kept(2, 3, Some(1), &main, Says::NotMade),
        ]);
        let next = admit(3, &main, Says::Made, &chain).expect("accepted");
        assert_eq!(next.correction().after(), Some(&key(2)));
        // The corrections of another commit are not followed.
        let other = admit(4, &seen("s2"), Says::Made, &chain).expect("accepted");
        assert_eq!(other.correction().after(), None);
    }

    #[test]
    fn what_the_store_found_under_the_name_is_the_same_when_the_run_and_the_words_are() {
        let main = seen("s1");
        let admitted = admit(3, &main, Says::Made, &Corrections::default()).expect("accepted");
        // The time is not compared.
        let same = kept(1, 3, None, &main, Says::Made);
        assert_eq!(admitted.against(&same), Ok(()));
        let other_words = kept(1, 3, None, &main, Says::NotMade);
        let other_run = kept(1, 3, None, &seen_agent("s1", "a2"), Says::Made);
        for first in [other_words, other_run] {
            assert_eq!(
                admitted.against(&first),
                Err(CorrectionRefused::RecordedAtOnce {
                    first: Box::new(first.clone())
                })
            );
        }
        let text = admitted
            .against(&kept(1, 3, None, &seen_agent("s1", "a2"), Says::Made))
            .expect_err("refused")
            .to_string();
        assert!(
            text.contains("it says agent a2 of session s1 made it"),
            "{text}"
        );
        assert!(
            text.contains("run the command again to follow it"),
            "{text}"
        );
    }

    #[test]
    fn a_run_a_hook_named_is_said_as_the_main_run_of_its_session_or_as_an_agent_of_it() {
        let (main, agent) = (seen("s1"), seen_agent("s1", "a1"));
        assert_eq!(run_words(&main), "the main run of session s1");
        assert_eq!(run_words(&agent), "agent a1 of session s1");
    }

    // ---- settle ----------------------------------------------------------------

    use EvidencePolicy::{RecordsOnly, WithEstimates};

    #[test]
    fn without_a_correction_the_rule_decides() {
        let links = links_with(&Corrections::default(), RecordsOnly);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Rule(Judgement::Linked(_))
        ));
        assert!(links.commits()[&commit(3)].corrections().is_empty());
    }

    #[test]
    fn a_person_who_made_the_commit_and_whom_the_rule_links_it_to_checks_the_rule() {
        let main = seen("s1");
        let corrections = chain_of(vec![kept(1, 3, None, &main, Says::Made)]);
        for policy in [RecordsOnly, WithEstimates] {
            let links = links_with(&corrections, policy);
            let Decision::Confirmed { by, .. } = decision_of(&links, 3) else {
                panic!("not confirmed: {:?}", decision_of(&links, 3));
            };
            assert_eq!(by.key(), &key(1));
            // The rule's link, a record, still counts under records only.
            let (_, strength) = links.commits()[&commit(3)].linked().expect("linked");
            assert_eq!(strength, Strength::Record);
        }
    }

    #[test]
    fn a_person_who_made_the_commit_is_an_estimate_counted_only_where_estimates_count() {
        let agent = seen_agent("s1", "a1");
        let corrections = chain_of(vec![kept(1, 3, None, &agent, Says::Made)]);

        let links = links_with(&corrections, RecordsOnly);
        let Decision::Corrected { by, outcome } = decision_of(&links, 3) else {
            panic!("not corrected");
        };
        assert_eq!(by.key(), &key(1));
        assert!(matches!(outcome, CorrectedOutcome::NotCounted { .. }));
        assert!(matches!(outcome.replaced(), Judgement::Linked(_)));
        assert_eq!(links.commits()[&commit(3)].linked(), None);

        let links = links_with(&corrections, WithEstimates);
        let Decision::Corrected { outcome, .. } = decision_of(&links, 3) else {
            panic!("not corrected");
        };
        let CorrectedOutcome::Linked { run, replaced } = outcome else {
            panic!("not linked: {outcome:?}");
        };
        let expected = Run::new(
            crate::domain::link::links::fixtures::session("s1"),
            agent_run("a1", None),
        );
        assert_eq!(run, &LinkedRun::Ledger(expected));
        assert!(matches!(replaced, Judgement::Linked(_)));
        let (_, strength) = links.commits()[&commit(3)].linked().expect("linked");
        assert_eq!(strength, Strength::Estimate);
        let linked = links.linked_runs();
        assert!(linked.contains(&Run::new(
            crate::domain::link::links::fixtures::session("s1"),
            agent_run("a1", None)
        )));
        assert!(!linked.contains(&Run::new(
            crate::domain::link::links::fixtures::session("s1"),
            RunRef::Main
        )));
    }

    #[test]
    fn what_the_corrections_leave_is_a_link_or_one_of_the_reasons_for_none() {
        let agent = seen_agent("s1", "a1");
        let main = seen("s1");
        let say = |run: &SeenRun, says: Says| chain_of(vec![kept(1, 3, None, run, says)]);
        let outcome_of = |corrections: &Corrections, policy: EvidencePolicy| {
            let links = links_with(corrections, policy);
            let Decision::Corrected { outcome, .. } = decision_of(&links, 3) else {
                panic!("not corrected");
            };
            outcome.clone()
        };
        let not_counted = outcome_of(&say(&agent, Says::Made), RecordsOnly);
        assert!(matches!(
            not_counted.split(),
            Corrected::Unlinks(Unlinks::NotCounted { .. })
        ));
        let linked = outcome_of(&say(&agent, Says::Made), WithEstimates);
        assert!(matches!(linked.split(), Corrected::Links(_)));
        let removed = outcome_of(&say(&main, Says::NotMade), RecordsOnly);
        let Corrected::Unlinks(unlinks) = removed.split() else {
            panic!("not unlinked");
        };
        assert_eq!(unlinks.why(), Unlinking::Removed);
        assert_eq!(
            Unlinking::ALL,
            [
                Unlinking::RunAmbiguous,
                Unlinking::NotCounted,
                Unlinking::Removed
            ]
        );
    }

    #[test]
    fn a_removal_unlinks_the_rules_link_under_every_policy() {
        let main = seen("s1");
        let corrections = chain_of(vec![kept(1, 3, None, &main, Says::NotMade)]);
        for policy in [RecordsOnly, WithEstimates] {
            let links = links_with(&corrections, policy);
            let Decision::Corrected { by, outcome } = decision_of(&links, 3) else {
                panic!("not corrected");
            };
            assert_eq!(by.key(), &key(1));
            assert!(matches!(outcome, CorrectedOutcome::Removed { .. }));
            assert_eq!(links.commits()[&commit(3)].linked(), None);
            let first_run = Run::new(
                crate::domain::link::links::fixtures::session("s1"),
                RunRef::Main,
            );
            assert!(!links.linked_runs().contains(&first_run));
        }
    }

    #[test]
    fn a_run_the_corrections_name_that_is_two_runs_of_the_ledger_is_ambiguous() {
        let two = ledger(&[
            ("s1", RunRef::Main),
            ("s1", agent_run("a1", None)),
            ("s1", agent_run("a1", Some("p"))),
        ]);
        let agent = seen_agent("s1", "a1");
        let corrections = chain_of(vec![kept(1, 3, None, &agent, Says::Made)]);
        let sightings = kept_sightings(vec![record()]);
        let links = Links::of(&two, &sightings, &corrections, WithEstimates);
        let Decision::Corrected { outcome, .. } = decision_of(&links, 3) else {
            panic!("not corrected");
        };
        let CorrectedOutcome::RunAmbiguous { seen, replaced, .. } = outcome else {
            panic!("not ambiguous: {outcome:?}");
        };
        assert_eq!(seen, &agent);
        assert!(matches!(replaced, Judgement::Linked(_)));
    }

    #[test]
    fn a_person_links_a_commit_the_rule_left_unlinked_for_two_runs() {
        // Runs s1 and s2 both claim commit 5, so the rule leaves it unlinked.
        let both = kept_sightings(vec![
            identified(&seen("s1"), "t1", succeeded(&[5]), CallSpan::NoMark),
            identified(&seen("s2"), "t2", succeeded(&[5]), CallSpan::NoMark),
        ]);
        let corrections = chain_of(vec![kept(1, 5, None, &seen("s2"), Says::Made)]);
        let links = Links::of(&runs(), &both, &corrections, WithEstimates);
        let Decision::Corrected { outcome, .. } = decision_of(&links, 5) else {
            panic!("not corrected");
        };
        let CorrectedOutcome::Linked { replaced, .. } = outcome else {
            panic!("not linked");
        };
        assert!(matches!(
            replaced,
            Judgement::Unlinked(UnlinkedReason::SeveralRuns { .. })
        ));
    }

    #[test]
    fn a_later_correction_of_the_same_run_wins_and_a_run_that_is_not_the_person_is_not_undone() {
        let (agent, main) = (seen_agent("s1", "a1"), seen("s1"));
        // made a1, made main: the person is main, and the rule agrees.
        let corrections = chain_of(vec![
            kept(1, 3, None, &agent, Says::Made),
            kept(2, 3, Some(1), &main, Says::Made),
        ]);
        let links = links_with(&corrections, WithEstimates);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Confirmed { by, .. } if by.key() == &key(2)
        ));
        // made a1, then a removal of main: the person is still a1.
        let corrections = chain_of(vec![
            kept(1, 3, None, &agent, Says::Made),
            kept(2, 3, Some(1), &main, Says::NotMade),
        ]);
        let links = links_with(&corrections, WithEstimates);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Corrected { by, outcome: CorrectedOutcome::Linked { .. } }
                if by.key() == &key(1)
        ));
    }

    #[test]
    fn a_correction_taken_back_leaves_the_rule_or_checks_it() {
        let (agent, main) = (seen_agent("s1", "a1"), seen("s1"));
        // made a1, not-made a1: back to the rule.
        let corrections = chain_of(vec![
            kept(1, 3, None, &agent, Says::Made),
            kept(2, 3, Some(1), &agent, Says::NotMade),
        ]);
        let links = links_with(&corrections, RecordsOnly);
        let settled = &links.commits()[&commit(3)];
        assert!(matches!(
            settled.decision(),
            Decision::Rule(Judgement::Linked(_))
        ));
        assert_eq!(settled.corrections().len(), 2);
        assert_eq!(settled.decision().by(), None);
        // not-made main, made main: the rule's link, checked.
        let corrections = chain_of(vec![
            kept(1, 3, None, &main, Says::NotMade),
            kept(2, 3, Some(1), &main, Says::Made),
        ]);
        let links = links_with(&corrections, RecordsOnly);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Confirmed { by, .. } if by.key() == &key(2)
        ));
    }

    #[test]
    fn a_run_with_no_calls_that_a_correction_names_is_linked_and_told_apart() {
        // Agent a5 has no call in the ledger.
        let nowhere = seen_agent("s1", "a5");
        let corrections = chain_of(vec![kept(1, 4, None, &nowhere, Says::Made)]);
        let links = links_with(&corrections, WithEstimates);
        let Decision::Corrected { outcome, .. } = decision_of(&links, 4) else {
            panic!("not corrected");
        };
        assert!(matches!(
            outcome,
            CorrectedOutcome::Linked {
                run: LinkedRun::NoCalls(_),
                ..
            }
        ));
        assert_eq!(links.linked_without_calls(), 1);
        // And a removal of it is a removal.
        let corrections = chain_of(vec![
            kept(1, 4, None, &nowhere, Says::Made),
            kept(2, 4, Some(1), &nowhere, Says::NotMade),
        ]);
        let links = links_with(&corrections, WithEstimates);
        assert!(matches!(decision_of(&links, 4), Decision::Rule(_)));
    }

    #[test]
    fn the_run_and_strength_a_commit_is_linked_with_are_told_from_each_decision() {
        let session = crate::domain::link::links::fixtures::session;
        let main_run = LinkedRun::Ledger(Run::new(session("s1"), RunRef::Main));
        let agent_run_a1 = LinkedRun::Ledger(Run::new(session("s1"), agent_run("a1", None)));
        let (agent, main) = (seen_agent("s1", "a1"), seen("s1"));
        let linked_of = |links: &Links, byte: u8| {
            links.commits()[&commit(byte)]
                .linked()
                .map(|(run, strength)| (run.clone(), strength))
        };

        // The rule links it and no correction decides: the run of the rule's
        // link, a record.
        let links = links_with(&Corrections::default(), RecordsOnly);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Rule(Judgement::Linked(_))
        ));
        assert_eq!(
            linked_of(&links, 3),
            Some((main_run.clone(), Strength::Record))
        );

        // The rule leaves it unlinked, for two runs claiming it: no link.
        let both = kept_sightings(vec![
            identified(&seen("s1"), "t1", succeeded(&[5]), CallSpan::NoMark),
            identified(&seen("s2"), "t2", succeeded(&[5]), CallSpan::NoMark),
        ]);
        let unclaimed = Links::of(&runs(), &both, &Corrections::default(), RecordsOnly);
        assert!(matches!(
            decision_of(&unclaimed, 5),
            Decision::Rule(Judgement::Unlinked(_))
        ));
        assert_eq!(linked_of(&unclaimed, 5), None);

        // A correction checks the rule's link: the same run and strength.
        let checked = chain_of(vec![kept(1, 3, None, &main, Says::Made)]);
        let links = links_with(&checked, RecordsOnly);
        assert!(matches!(decision_of(&links, 3), Decision::Confirmed { .. }));
        assert_eq!(
            linked_of(&links, 3),
            Some((main_run.clone(), Strength::Record))
        );

        // The corrections link it to another run, as an estimate that counts.
        let made_by_agent = chain_of(vec![kept(1, 3, None, &agent, Says::Made)]);
        let links = links_with(&made_by_agent, WithEstimates);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Corrected {
                outcome: CorrectedOutcome::Linked { .. },
                ..
            }
        ));
        assert_eq!(
            linked_of(&links, 3),
            Some((agent_run_a1.clone(), Strength::Estimate))
        );

        // The same correction under records only: an estimate that does not count.
        let links = links_with(&made_by_agent, RecordsOnly);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Corrected {
                outcome: CorrectedOutcome::NotCounted { .. },
                ..
            }
        ));
        assert_eq!(linked_of(&links, 3), None);

        // The run the corrections name is two runs of the ledger.
        let two = ledger(&[
            ("s1", RunRef::Main),
            ("s1", agent_run("a1", None)),
            ("s1", agent_run("a1", Some("p"))),
        ]);
        let links = Links::of(
            &two,
            &kept_sightings(vec![record()]),
            &made_by_agent,
            WithEstimates,
        );
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Corrected {
                outcome: CorrectedOutcome::RunAmbiguous { .. },
                ..
            }
        ));
        assert_eq!(linked_of(&links, 3), None);

        // The corrections remove the rule's link.
        let removed = chain_of(vec![kept(1, 3, None, &main, Says::NotMade)]);
        let links = links_with(&removed, WithEstimates);
        assert!(matches!(
            decision_of(&links, 3),
            Decision::Corrected {
                outcome: CorrectedOutcome::Removed { .. },
                ..
            }
        ));
        assert_eq!(linked_of(&links, 3), None);
    }

    #[test]
    fn settles_tells_a_link_and_what_made_it_or_why_there_is_none_from_each_decision() {
        fn settles_of(links: &Links, byte: u8) -> Settles<'_> {
            links.commits()[&commit(byte)].settles()
        }
        let (agent, main) = (seen_agent("s1", "a1"), seen("s1"));

        // The rule links it and no correction decides: the sightings made it.
        let links = links_with(&Corrections::default(), RecordsOnly);
        let Settles::Linked(made) = settles_of(&links, 3) else {
            panic!("the rule links it");
        };
        assert!(matches!(made, MadeLink::Sightings(_)));
        assert_eq!(made.made_by(), MadeBy::Sightings);
        assert_eq!(made.strength(), Strength::Record);

        // The rule leaves it unlinked, for two runs claiming it: the rule's reason.
        let both = kept_sightings(vec![
            identified(&seen("s1"), "t1", succeeded(&[5]), CallSpan::NoMark),
            identified(&seen("s2"), "t2", succeeded(&[5]), CallSpan::NoMark),
        ]);
        let unclaimed = Links::of(&runs(), &both, &Corrections::default(), RecordsOnly);
        assert!(matches!(
            settles_of(&unclaimed, 5),
            Settles::Unlinked(Unmade::Rule(_))
        ));

        // A correction checks the rule's link: the sightings still made it.
        let checked = chain_of(vec![kept(1, 3, None, &main, Says::Made)]);
        let links = links_with(&checked, RecordsOnly);
        let Settles::Linked(made) = settles_of(&links, 3) else {
            panic!("the rule's link stands");
        };
        assert!(matches!(made, MadeLink::Sightings(_)));
        assert_eq!(made.made_by(), MadeBy::Sightings);
        assert_eq!(made.strength(), Strength::Record);

        // The corrections link it to another run, as an estimate that counts:
        // the correction made it.
        let made_by_agent = chain_of(vec![kept(1, 3, None, &agent, Says::Made)]);
        let links = links_with(&made_by_agent, WithEstimates);
        let Settles::Linked(made) = settles_of(&links, 3) else {
            panic!("the corrections link it");
        };
        assert!(matches!(
            made,
            MadeLink::Correction { by, .. } if by.key() == &key(1)
        ));
        assert_eq!(made.made_by(), MadeBy::Correction);
        assert_eq!(made.strength(), Strength::Estimate);

        // The same correction under records only: an estimate that does not count.
        let links = links_with(&made_by_agent, RecordsOnly);
        assert!(matches!(
            settles_of(&links, 3),
            Settles::Unlinked(Unmade::Corrections {
                by,
                unlinks: Unlinks::NotCounted { .. },
            }) if by.key() == &key(1)
        ));

        // The run the corrections name is two runs of the ledger.
        let two = ledger(&[
            ("s1", RunRef::Main),
            ("s1", agent_run("a1", None)),
            ("s1", agent_run("a1", Some("p"))),
        ]);
        let links = Links::of(
            &two,
            &kept_sightings(vec![record()]),
            &made_by_agent,
            WithEstimates,
        );
        assert!(matches!(
            settles_of(&links, 3),
            Settles::Unlinked(Unmade::Corrections {
                unlinks: Unlinks::RunAmbiguous { .. },
                ..
            })
        ));

        // The corrections remove the rule's link.
        let removed = chain_of(vec![kept(1, 3, None, &main, Says::NotMade)]);
        let links = links_with(&removed, WithEstimates);
        assert!(matches!(
            settles_of(&links, 3),
            Settles::Unlinked(Unmade::Corrections {
                unlinks: Unlinks::Removed { .. },
                ..
            })
        ));
    }

    // ---- the range of a session ------------------------------------------------

    #[test]
    fn a_commit_a_correction_decides_is_in_the_range_of_the_session_of_the_run_it_names() {
        // Only a sighting of session s1 claims commit 3. A correction names a run
        // of session s2.
        let corrections = chain_of(vec![kept(1, 3, None, &seen("s2"), Says::Made)]);
        let whole = links_with(&corrections, WithEstimates);
        let session = crate::domain::link::links::fixtures::session;
        let keys = |links: &Links| links.commits().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&whole.within(&session("s1"))), vec![commit(3)]);
        assert_eq!(
            keys(&whole.within(&session("s2"))),
            vec![commit(3), commit(4)]
        );
        // The correction decides nothing here: a rule's link it agrees with is
        // no move into a range.
        let agreeing = chain_of(vec![kept(1, 3, None, &seen("s1"), Says::Made)]);
        let whole = links_with(&agreeing, WithEstimates);
        assert!(
            whole
                .within(&session("s2"))
                .commits()
                .contains_key(&commit(4))
        );
        assert!(
            !whole
                .within(&session("s2"))
                .commits()
                .contains_key(&commit(3))
        );
        // Kept to a session again it is the same.
        let once = whole.within(&session("s2"));
        assert_eq!(once.within(&session("s2")), once);
    }

    #[test]
    fn corrections_of_commits_no_sighting_claims_are_counted_by_the_session_of_their_run() {
        let corrections = chain_of(vec![
            kept(1, 9, None, &seen("s1"), Says::Made),
            kept(2, 9, Some(1), &seen("s2"), Says::NotMade),
            kept(3, 8, None, &seen("s2"), Says::Made),
        ]);
        let whole = links_with(&corrections, WithEstimates);
        let session = crate::domain::link::links::fixtures::session;
        assert_eq!(whole.unclaimed(), 3);
        assert_eq!(whole.within(&session("s1")).unclaimed(), 1);
        assert_eq!(whole.within(&session("s2")).unclaimed(), 2);
        assert_eq!(whole.within(&session("s9")).unclaimed(), 0);
        // They decide no commit that is claimed.
        assert!(matches!(decision_of(&whole, 3), Decision::Rule(_)));
        assert_eq!(whole.commits().len(), 2);
    }
}
