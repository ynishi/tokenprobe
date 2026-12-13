//! What `links` prints: [`LinksOutput`], as JSON and as text (REQ-11, REQ-12,
//! REQ-13, REQ-27, REQ-31; ADR-11, ADR-43, ADR-64, ADR-65, ADR-72, ADR-73,
//! ADR-75, ADR-77).
//!
//! ```text
//! LinkAccount ──LinksOutput::new──> LinksOutput ──┬─ serde_json ──> one JSON document
//!   commits()  Linked ──> links[]     (links[].claims: each claim, with its evidence)
//!              Unlinked ──> unlinked[] (unlinked[].claims: each run's claims)
//!   share(), short_counts(), readings(), linked_without_calls()
//!   runs()     all() ──> totals   part(p) ──> parts   runs() ──> runs[]
//!   policy()   ──> evidence                                  └─ text()      ──> labelled lines
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing and counts nothing: a commit's judgement, the claims on
//!   it, where its replacements lead, the share, every count and the part of
//!   each run are values of the [`LinkAccount`], written as they are. A link and
//!   a commit that is not linked are two lists because a judgement is one or the
//!   other; the figures and the findings are those of `report`
//!   ([`super::Figures`], [`super::FindingsOutput`]).
//! - `evidence` is the policy the account was worked out under, written once; so
//!   is the name of the policy in the heading of each part of the text.
//! - A count by reason (`short_hashes`, `journals_unread`) has a member for
//!   every reason the core lists in `wire_names`, 0 included: a 0 here is a
//!   count that was made and was 0. What could not be counted at all is a
//!   `readings` member of its own.
//! - A ratio is its two numbers, `null` when the commits judged are none, and
//!   the text says `(no commit)`.
//! - A claim is written once, under `claims`, with the evidence it rests on
//!   whatever the judgement, the claim that only names the commit included. In a
//!   link, `claims` are the claims of the one run the commit is linked to; in a
//!   commit that is not linked they are the claims of every run, run by run.
//! - The two runs of `estimate_not_counted` are told apart by what they are:
//!   its `run` is the run the commit would be linked to, as a `run` of a link
//!   is written (with `in_ledger`, and the parent of an agent that is in the
//!   ledger), and the `run` of each entry of `claims` is the run the hook named,
//!   as a `kind` and, for an agent, its `id`.
//! - The `strength` of a claim is the strength of its evidence alone, before the
//!   spans are compared: that an entry is held by another call's span too is
//!   said by the reason `spans_overlap`, and not by the `strength` of a claim.
//! - A name of a kind is the one `wire_names` gives it, and what the text says
//!   of a kind is a label that is an exhaustive match, so a kind the core adds
//!   does not compile until it has one.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use tokenprobe::domain::commit::CommitHash;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::journal::{Lost, NoPositionAtMark, NotRead, NowState, Unread};
use tokenprobe::domain::link::evidence::Evidence;
use tokenprobe::domain::link::links::{
    Differing, Drawn, EvidencePolicy, Judgement, Link, LinkedRun, Readings, RunClaims, SharedEntry,
    ShortCounts, ShortReason, UnlinkedReason,
};
use tokenprobe::domain::link::replacement::{Followed, Replacement};
use tokenprobe::domain::link::share::{LinkShare, SharePart};
use tokenprobe::domain::link::sighting::SightingName;
use tokenprobe::domain::link_account::{LinkAccount, RunPart};
use tokenprobe::domain::nonempty::NonEmpty;
use tokenprobe::domain::observation::{Run, RunRef, SeenPlace, SeenRun};
use tokenprobe::domain::reconcile::Ratio;
use tokenprobe::domain::totals::{ScopeView, TotalsError};
use tokenprobe::infra::wire_names;

use super::{
    ComputedStatus, CostOutput, Figures, FindingsOutput, Location, NOTICE, ParentName, RatioOutput,
    RunName, VERSION, figure_lines, ledger_line,
};

/// The result of `links`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LinksOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    evidence: &'static str,
    share: ShareOutput,
    links: Vec<LinkOutput>,
    unlinked: Vec<UnlinkedOutput>,
    linked_without_calls: u64,
    short_hashes: ShortHashesOutput,
    readings: ReadingsOutput,
    totals: ScopeOutput,
    parts: PartsOutput,
    runs: Vec<LinkRunOutput>,
    unreadable_records: u64,
    cost: CostOutput,
    /// What the text calls the policy, from the account's policy like `evidence`.
    #[serde(skip)]
    policy: EvidencePolicy,
}

// ---- the share ---------------------------------------------------------------

/// The share of the commits judged, by record, by estimate and not linked.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ShareOutput {
    commits: u64,
    record: SharePartOutput,
    estimate: SharePartOutput,
    unlinked: SharePartOutput,
}

/// One part of the share: how many commits, and as a ratio of those judged,
/// `null` when none was judged.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SharePartOutput {
    count: u64,
    ratio: Option<RatioOutput>,
}

impl SharePartOutput {
    fn of(share: &LinkShare, part: SharePart) -> Self {
        Self {
            count: share.count(part),
            ratio: share.ratio(part).map(ratio_output),
        }
    }

    /// `linked by record: 1 of 5`, or `linked by record: 0 (no commit)`.
    fn line(&self, label: &str) -> String {
        match &self.ratio {
            Some(ratio) => format!("{label}: {} of {}", ratio.numerator, ratio.denominator),
            None => format!("{label}: {} (no commit)", self.count),
        }
    }
}

fn ratio_output(ratio: Ratio) -> RatioOutput {
    RatioOutput {
        numerator: ratio.numerator(),
        denominator: ratio.denominator(),
    }
}

impl ShareOutput {
    fn of(share: &LinkShare) -> Self {
        Self {
            commits: share.total(),
            record: SharePartOutput::of(share, SharePart::Record),
            estimate: SharePartOutput::of(share, SharePart::Estimate),
            unlinked: SharePartOutput::of(share, SharePart::Unlinked),
        }
    }
}

// ---- runs and claims ---------------------------------------------------------

/// A place as a claim writes the run it was made in: its `kind` and, for an
/// agent, its `id`. The place of a run the hook named, or of a run of the ledger
/// without its parent: `kind` is the one name for either.
#[derive(Debug, PartialEq, Eq)]
enum PlaceName {
    Seen(SeenPlace),
    Ledger(RunRef),
}

impl Serialize for PlaceName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Seen(place) => {
                map.serialize_entry("kind", wire_names::seen_place(place))?;
                if let SeenPlace::Agent(id) = place {
                    map.serialize_entry("id", id.as_str())?;
                }
            }
            Self::Ledger(place) => {
                map.serialize_entry("kind", wire_names::run_kind(place))?;
                if let RunRef::Agent { id, .. } = place {
                    map.serialize_entry("id", id.as_str())?;
                }
            }
        }
        map.end()
    }
}

impl PlaceName {
    /// `main`, `agent a1`.
    fn words(&self) -> String {
        match self {
            Self::Seen(SeenPlace::Main) | Self::Ledger(RunRef::Main) => "main".to_owned(),
            Self::Seen(SeenPlace::Agent(id)) | Self::Ledger(RunRef::Agent { id, .. }) => {
                format!("agent {}", id.as_str())
            }
        }
    }
}

/// The run a commit is linked to, or would be: whether the ledger has calls of
/// it, the session and the place. The one place `in_ledger` is written.
#[derive(Debug, PartialEq, Eq)]
struct LinkedRunOutput {
    session: String,
    place: LinkedPlace,
}

#[derive(Debug, PartialEq, Eq)]
enum LinkedPlace {
    /// The one run of the ledger the hook's run is, with its parent.
    Ledger(RunRef),
    /// No run of the ledger: the hook's place.
    NoCalls(SeenPlace),
}

impl LinkedRunOutput {
    fn of(run: &LinkedRun) -> Self {
        match run {
            LinkedRun::Ledger(run) => Self {
                session: run.session().as_str().to_owned(),
                place: LinkedPlace::Ledger(run.place().clone()),
            },
            LinkedRun::NoCalls(seen) => Self {
                session: seen.session().as_str().to_owned(),
                place: LinkedPlace::NoCalls(seen.place().clone()),
            },
        }
    }

    /// `main (session s1)`, `agent a1, started by main (session s1)`, and for a
    /// run the ledger has no calls of `agent a1 (session s1, no calls in the
    /// ledger)`.
    fn words(&self) -> String {
        match &self.place {
            LinkedPlace::Ledger(place) => {
                format!("{} (session {})", RunName::of(place).text(), self.session)
            }
            LinkedPlace::NoCalls(place) => format!(
                "{} (session {}, no calls in the ledger)",
                PlaceName::Seen(place.clone()).words(),
                self.session
            ),
        }
    }
}

impl Serialize for LinkedRunOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        let in_ledger = matches!(self.place, LinkedPlace::Ledger(_));
        map.serialize_entry("in_ledger", &in_ledger)?;
        map.serialize_entry("session", &self.session)?;
        match &self.place {
            LinkedPlace::Ledger(place) => {
                map.serialize_entry("kind", wire_names::run_kind(place))?;
                if let RunRef::Agent { id, parent } = place {
                    map.serialize_entry("id", id.as_str())?;
                    map.serialize_entry("parent", &ParentName(parent))?;
                }
            }
            LinkedPlace::NoCalls(place) => {
                map.serialize_entry("kind", wire_names::seen_place(place))?;
                if let SeenPlace::Agent(id) = place {
                    map.serialize_entry("id", id.as_str())?;
                }
            }
        }
        map.end()
    }
}

/// How a sighting is named: by its call, or by its run and when it was seen.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum SightingNameOutput {
    Identified {
        session: String,
        call: String,
    },
    Unidentified {
        session: String,
        run: PlaceName,
        seen_at: String,
    },
}

impl SightingNameOutput {
    fn of(name: &SightingName) -> Self {
        match name {
            SightingName::Identified(key) => Self::Identified {
                session: key.session().as_str().to_owned(),
                call: key.call().as_str().to_owned(),
            },
            SightingName::Unidentified { run, seen_at } => Self::Unidentified {
                session: run.session().as_str().to_owned(),
                run: PlaceName::Seen(run.place().clone()),
                seen_at: seen_at.as_unix_nanos().to_string(),
            },
        }
    }

    /// `call toolu_1 (session s1)`, `a call with no id, seen at 7 in main
    /// (session s1)`.
    fn words(&self) -> String {
        match self {
            Self::Identified { session, call } => format!("call {call} (session {session})"),
            Self::Unidentified {
                session,
                run,
                seen_at,
            } => format!(
                "a call with no id, seen at {seen_at} in {} (session {session})",
                run.words()
            ),
        }
    }
}

/// One entry of a journal: the journal by its digest (never a path, ADR-64) and
/// the place of the entry in it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct EntryOutput {
    journal: String,
    place: u64,
}

/// One claim on a commit, with the evidence it rests on.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ClaimOutput {
    sighting: SightingNameOutput,
    evidence: &'static str,
    strength: &'static str,
    entries: Vec<EntryOutput>,
    differing: Vec<&'static str>,
    #[serde(skip)]
    evidence_words: &'static str,
}

impl ClaimOutput {
    fn of(drawn: &Drawn) -> Self {
        let evidence = drawn.evidence();
        Self {
            sighting: SightingNameOutput::of(drawn.from()),
            evidence: wire_names::evidence(evidence),
            strength: wire_names::strength(evidence.strength()),
            entries: evidence
                .held()
                .iter()
                .map(|placed| EntryOutput {
                    journal: placed.journal().to_hex(),
                    place: placed.place().get().get(),
                })
                .collect(),
            differing: match drawn.differing() {
                Differing::NoneReceived => Vec::new(),
                Differing::Received(fields) => fields
                    .as_slice()
                    .iter()
                    .map(|field| wire_names::sighting_field(*field))
                    .collect(),
            },
            evidence_words: evidence_label(evidence),
        }
    }

    /// `claim: call toolu_1 (session s1): record, named in the output and added
    /// to a journal`, starting with `indent`.
    fn line(&self, indent: &str) -> String {
        let mut line = format!(
            "{indent}claim: {}: {}, {}",
            self.sighting.words(),
            self.strength,
            self.evidence_words
        );
        if !self.differing.is_empty() {
            line.push_str(&format!(
                "; a later sighting of it differed in {}",
                self.differing.join(", ")
            ));
        }
        line
    }
}

fn claims_of(drawn: &NonEmpty<Drawn>) -> Vec<ClaimOutput> {
    drawn.as_slice().iter().map(ClaimOutput::of).collect()
}

/// What the text says of the evidence a claim rests on. The match is
/// exhaustive, so a kind of evidence the core adds does not compile until it
/// has a label here.
const fn evidence_label(evidence: &Evidence) -> &'static str {
    match evidence {
        Evidence::NamedAndAdded(_) => "named in the output and added to a journal",
        Evidence::NamedOnly => "named in the output, and added to no journal",
        Evidence::AddedOnly(_) => "added to a journal, and not named in the output",
        Evidence::AddedInFailedCall(_) => "added to a journal by a call that failed",
    }
}

/// Every claim of one run on a commit that is not linked: the run the hook named
/// and its claims.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RunClaimsOutput {
    session: String,
    run: PlaceName,
    claims: Vec<ClaimOutput>,
}

impl RunClaimsOutput {
    fn of_claims(claims: &RunClaims) -> Self {
        Self::of_seen(claims.run(), claims.drawn())
    }

    fn of_seen(run: &SeenRun, drawn: &NonEmpty<Drawn>) -> Self {
        Self {
            session: run.session().as_str().to_owned(),
            run: PlaceName::Seen(run.place().clone()),
            claims: claims_of(drawn),
        }
    }

    /// The claims of a run of the ledger the commit would be linked to: the run
    /// the hook named is the run of the ledger by its session and its place, and
    /// is written as a place, without the parent the hook did not name.
    fn of_ledger(run: &Run, drawn: &NonEmpty<Drawn>) -> Self {
        Self {
            session: run.session().as_str().to_owned(),
            run: PlaceName::Ledger(run.place().clone()),
            claims: claims_of(drawn),
        }
    }

    fn of_linked(run: &LinkedRun, drawn: &NonEmpty<Drawn>) -> Self {
        match run {
            LinkedRun::Ledger(run) => Self::of_ledger(run, drawn),
            LinkedRun::NoCalls(seen) => Self::of_seen(seen, drawn),
        }
    }

    /// `run claiming: main (session s1)` and a line for each claim.
    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "  claims of {} (session {}):",
            self.run.words(),
            self.session
        ));
        lines.extend(self.claims.iter().map(|claim| claim.line("    ")));
    }
}

// ---- where replacements lead ---------------------------------------------------

/// One replacement followed: the commit replaced, the one that took its place and
/// how strongly the sightings say so.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ReplacementOutput {
    before: String,
    after: String,
    strength: &'static str,
}

impl ReplacementOutput {
    fn of(replacement: &Replacement) -> Self {
        Self {
            before: replacement.before().as_str().to_owned(),
            after: replacement.after().as_str().to_owned(),
            strength: wire_names::strength(replacement.strength()),
        }
    }
}

fn replacements_of(through: &[Replacement]) -> Vec<ReplacementOutput> {
    through.iter().map(ReplacementOutput::of).collect()
}

/// Where following the replacements from a commit ended, as the core says it.
#[derive(Debug, PartialEq, Eq)]
struct FollowedOutput(Followed);

impl Serialize for FollowedOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("state", wire_names::followed(&self.0))?;
        match &self.0 {
            Followed::Stands { now, through } => {
                map.serialize_entry("commit", now.as_str())?;
                map.serialize_entry("through", &replacements_of(through))?;
            }
            Followed::Forked {
                at,
                first,
                rest,
                through,
            } => {
                let afters: Vec<&str> = std::iter::once(first)
                    .chain(rest.as_slice())
                    .map(CommitHash::as_str)
                    .collect();
                map.serialize_entry("at", at.as_str())?;
                map.serialize_entry("afters", &afters)?;
                map.serialize_entry("through", &replacements_of(through))?;
            }
            Followed::Uncounted { at, next, through } => {
                map.serialize_entry("at", at.as_str())?;
                map.serialize_entry("next", &ReplacementOutput::of(next))?;
                map.serialize_entry("through", &replacements_of(through))?;
            }
            Followed::Returns { at, through } => {
                map.serialize_entry("at", at.as_str())?;
                map.serialize_entry("through", &replacements_of(through))?;
            }
        }
        map.end()
    }
}

impl FollowedOutput {
    /// `stands`, `replaced, now <hash> (2 replacements)`, `fork at <hash>`,
    /// `not followed past <hash> (estimate)`, `returns to <hash>`.
    fn words(&self) -> String {
        match &self.0 {
            Followed::Stands { now, through } => match through.len() {
                0 => "stands".to_owned(),
                1 => format!("replaced, now {} (1 replacement)", now.as_str()),
                number => format!("replaced, now {} ({number} replacements)", now.as_str()),
            },
            Followed::Forked { at, .. } => format!("fork at {}", at.as_str()),
            Followed::Uncounted { at, next, .. } => format!(
                "not followed past {} ({})",
                at.as_str(),
                wire_names::strength(next.strength())
            ),
            Followed::Returns { at, .. } => format!("returns to {}", at.as_str()),
        }
    }
}

// ---- links and commits that are not linked -------------------------------------

/// A commit linked to a run: the run, the evidence the link rests on and every
/// claim of the run on it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LinkOutput {
    commit: String,
    made_by: &'static str,
    run: LinkedRunOutput,
    evidence: &'static str,
    strength: &'static str,
    claims: Vec<ClaimOutput>,
    now: FollowedOutput,
    #[serde(skip)]
    evidence_words: &'static str,
}

impl LinkOutput {
    fn of(commit: &CommitHash, link: &Link, followed: &Followed) -> Self {
        let evidence = link.evidence();
        Self {
            commit: commit.as_str().to_owned(),
            made_by: wire_names::MADE_BY_SIGHTINGS,
            run: LinkedRunOutput::of(link.run()),
            evidence: wire_names::evidence(evidence),
            strength: wire_names::strength(evidence.strength()),
            claims: claims_of(link.drawn()),
            now: FollowedOutput(followed.clone()),
            evidence_words: evidence_label(evidence),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "link: {} to {}: {}, {}",
            self.commit,
            self.run.words(),
            self.strength,
            self.evidence_words
        ));
        lines.extend(self.claims.iter().map(|claim| claim.line("  ")));
        lines.push(format!("  now: {}", self.now.words()));
    }
}

/// An entry of a journal that two or more spans hold, with the sightings that
/// hold it. They are the holders of the entry, not the claims on the commit.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SharedEntryOutput {
    journal: String,
    place: u64,
    sightings: Vec<SightingNameOutput>,
}

impl SharedEntryOutput {
    fn of(shared: &SharedEntry) -> Self {
        Self {
            journal: shared.entry().journal().to_hex(),
            place: shared.entry().place().get().get(),
            sightings: std::iter::once(shared.first())
                .chain(shared.rest().as_slice())
                .map(SightingNameOutput::of)
                .collect(),
        }
    }
}

/// The members that belong to one reason a commit is not linked, besides the
/// claims.
#[derive(Debug, PartialEq, Eq)]
enum ReasonMembers {
    /// Two or more runs claim the commit: nothing more to say.
    None,
    /// The entries two or more spans hold.
    Entries(Vec<SharedEntryOutput>),
    /// The runs of the ledger the hook's run matches.
    LedgerRuns(Vec<RunName>),
    /// The run the commit would be linked to.
    Run(LinkedRunOutput),
}

/// A commit that is not linked, with the reason and what the reason rests on.
#[derive(Debug, PartialEq, Eq)]
struct UnlinkedOutput {
    commit: String,
    reason: &'static str,
    members: ReasonMembers,
    claims: Vec<RunClaimsOutput>,
    now: FollowedOutput,
    reason_words: &'static str,
}

impl Serialize for UnlinkedOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("commit", &self.commit)?;
        map.serialize_entry("reason", self.reason)?;
        match &self.members {
            ReasonMembers::None => {}
            ReasonMembers::Entries(entries) => map.serialize_entry("entries", entries)?,
            ReasonMembers::LedgerRuns(runs) => map.serialize_entry("ledger_runs", runs)?,
            ReasonMembers::Run(run) => map.serialize_entry("run", run)?,
        }
        map.serialize_entry("claims", &self.claims)?;
        map.serialize_entry("now", &self.now)?;
        map.end()
    }
}

/// What the text says of a reason a commit is not linked. The match is
/// exhaustive, so a reason the core adds does not compile until it has a label
/// here.
const fn reason_label(reason: &UnlinkedReason) -> &'static str {
    match reason {
        UnlinkedReason::SpansOverlap { .. } => {
            "an entry that makes it is in the spans of two or more calls"
        }
        UnlinkedReason::SeveralRuns { .. } => "two or more runs claim it",
        UnlinkedReason::RunAmbiguous { .. } => {
            "the run that claims it matches two or more runs of the ledger"
        }
        UnlinkedReason::EstimateNotCounted { .. } => {
            "it rests on an estimate, and estimates do not count"
        }
    }
}

impl UnlinkedOutput {
    fn of(commit: &CommitHash, reason: &UnlinkedReason, followed: &Followed) -> Self {
        let (members, claims) = match reason {
            UnlinkedReason::SpansOverlap { entries, claims } => (
                ReasonMembers::Entries(
                    entries
                        .as_slice()
                        .iter()
                        .map(SharedEntryOutput::of)
                        .collect(),
                ),
                claims
                    .as_slice()
                    .iter()
                    .map(RunClaimsOutput::of_claims)
                    .collect(),
            ),
            UnlinkedReason::SeveralRuns { first, rest } => (
                ReasonMembers::None,
                std::iter::once(first)
                    .chain(rest.as_slice())
                    .map(RunClaimsOutput::of_claims)
                    .collect(),
            ),
            UnlinkedReason::RunAmbiguous {
                seen,
                first,
                rest,
                drawn,
            } => (
                ReasonMembers::LedgerRuns(
                    std::iter::once(first)
                        .chain(rest.as_slice())
                        .map(|run| RunName::of(run.place()))
                        .collect(),
                ),
                vec![RunClaimsOutput::of_seen(seen, drawn)],
            ),
            UnlinkedReason::EstimateNotCounted { run, drawn } => (
                ReasonMembers::Run(LinkedRunOutput::of(run)),
                vec![RunClaimsOutput::of_linked(run, drawn)],
            ),
        };
        Self {
            commit: commit.as_str().to_owned(),
            reason: wire_names::unlinked_reason(reason),
            members,
            claims,
            now: FollowedOutput(followed.clone()),
            reason_words: reason_label(reason),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "not linked: {}: {}",
            self.commit, self.reason_words
        ));
        match &self.members {
            ReasonMembers::None => {}
            ReasonMembers::Entries(entries) => {
                for entry in entries {
                    let holders: Vec<String> = entry
                        .sightings
                        .iter()
                        .map(SightingNameOutput::words)
                        .collect();
                    lines.push(format!(
                        "  entry: journal {}, place {}, in the spans of {}",
                        entry.journal,
                        entry.place,
                        holders.join("; ")
                    ));
                }
            }
            ReasonMembers::LedgerRuns(runs) => {
                let named: Vec<String> = runs.iter().map(RunName::text).collect();
                lines.push(format!(
                    "  runs of the ledger it matches: {}",
                    named.join("; ")
                ));
            }
            ReasonMembers::Run(run) => {
                lines.push(format!("  would be linked to: {}", run.words()));
            }
        }
        for claims in &self.claims {
            claims.lines(lines);
        }
        lines.push(format!("  now: {}", self.now.words()));
    }
}

// ---- what could not be read, and the short hashes --------------------------------

/// How many printed short hashes name no commit, for every reason the core lists.
#[derive(Debug, PartialEq, Eq)]
struct ShortHashesOutput(Vec<(ShortReason, u64)>);

impl Serialize for ShortHashesOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (reason, number) in &self.0 {
            map.serialize_entry(wire_names::short_reason(*reason), number)?;
        }
        map.end()
    }
}

/// What the text says of a reason a printed short hash names no commit. The
/// match is exhaustive, so a reason the core adds does not compile until it has
/// a label here.
const fn short_label(reason: ShortReason) -> &'static str {
    match reason {
        ShortReason::NotFound => "not found",
        ShortReason::Several => "several",
        ShortReason::NotACommit => "not a commit",
        ShortReason::Unanswered => "unanswered",
    }
}

impl ShortHashesOutput {
    fn of(counts: &ShortCounts) -> Self {
        Self(
            ShortReason::ALL
                .into_iter()
                .map(|reason| {
                    (
                        reason,
                        counts.by_reason().get(&reason).copied().unwrap_or(0),
                    )
                })
                .collect(),
        )
    }

    fn line(&self) -> String {
        let counts: Vec<String> = self
            .0
            .iter()
            .map(|(reason, number)| format!("{} {number}", short_label(*reason)))
            .collect();
        format!("short hashes that name no commit: {}", counts.join(", "))
    }
}

/// How many journals gave a call no span, for every reason the core lists.
#[derive(Debug, PartialEq, Eq)]
struct UnreadOutput(Vec<(Unread, u64)>);

impl Serialize for UnreadOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (why, number) in &self.0 {
            map.serialize_entry(wire_names::unread(*why), number)?;
        }
        map.end()
    }
}

/// What the text says of why a journal gave a call no span. The match is
/// exhaustive, so a reason the core adds does not compile until it has a label
/// here.
const fn unread_label(why: Unread) -> &'static str {
    match why {
        Unread::Kept(NotRead::Lost(Lost::TooShort)) => "lost (too short)",
        Unread::Kept(NotRead::Lost(Lost::EntryDiffers)) => "lost (entry differs)",
        Unread::Kept(NotRead::WorktreeGone) => "worktree gone",
        Unread::Kept(NotRead::OffNow) => "turned off now",
        Unread::Kept(NotRead::Unreadable) => "unreadable now",
        Unread::NoPosition(NoPositionAtMark::Off) => "no position (turned off)",
        Unread::NoPosition(NoPositionAtMark::NoEntries) => "no position (no entries)",
        Unread::NoPosition(NoPositionAtMark::Unreadable) => "no position (unreadable)",
        Unread::Unmarked(NowState::On) => "no mark (on)",
        Unread::Unmarked(NowState::Unreadable) => "no mark (unreadable)",
    }
}

/// What the sightings could not read: sightings that read no journal, by why, the
/// journals that were read, and those that gave no span, by why (ADR-72, ADR-75;
/// REQ-31).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ReadingsOutput {
    no_call_id: u64,
    no_mark: u64,
    mark_elsewhere: u64,
    repository_unread: u64,
    journals_read: u64,
    journals_unread: UnreadOutput,
}

impl ReadingsOutput {
    fn of(readings: &Readings) -> Self {
        Self {
            no_call_id: readings.no_call_id(),
            no_mark: readings.no_mark(),
            mark_elsewhere: readings.mark_elsewhere(),
            repository_unread: readings.repository_unread(),
            journals_read: readings.read(),
            journals_unread: UnreadOutput(
                Unread::ALL
                    .into_iter()
                    .map(|why| (why, readings.unread().get(&why).copied().unwrap_or(0)))
                    .collect(),
            ),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "sightings that read no journal: no id of the call {}, no mark {}, a mark of another repository {}, repository not read {}",
            self.no_call_id, self.no_mark, self.mark_elsewhere, self.repository_unread
        ));
        lines.push(format!("journals read: {}", self.journals_read));
        let counts: Vec<String> = self
            .journals_unread
            .0
            .iter()
            .map(|(why, number)| format!("{} {number}", unread_label(*why)))
            .collect();
        lines.push(format!("journals that gave no span: {}", counts.join(", ")));
    }
}

// ---- the calls, split by whether their run has a link ------------------------------

/// The figures of a scope of calls: the whole range, or the runs with a link, or
/// the runs without: what `report` writes of its whole range, in one object.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ScopeOutput {
    calls: u64,
    without_prompt: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

impl ScopeOutput {
    fn of(view: ScopeView<'_>) -> Result<Self, TotalsError> {
        let totals = view.totals();
        Ok(Self {
            calls: totals.calls(),
            without_prompt: totals.without_prompt(),
            figures: Figures::of(view)?,
            findings: FindingsOutput::of(totals.tokens().findings()),
        })
    }

    /// `calls: 2`, the figures, the findings and the calls without a prompt id,
    /// each line starting with `indent`.
    fn lines(&self, lines: &mut Vec<String>, indent: &str) {
        lines.push(format!("{indent}calls: {}", self.calls));
        figure_lines(lines, &self.figures, indent);
        let findings = self.findings.nonzero();
        if findings.is_empty() {
            lines.push(format!("{indent}findings: no findings"));
        } else {
            lines.push(format!("{indent}findings:"));
            for (label, number) in findings {
                lines.push(format!("{indent}  {label}: {number}"));
            }
        }
        lines.push(format!(
            "{indent}calls without a prompt id: {}",
            self.without_prompt
        ));
    }
}

/// The calls of the runs with a link and of the runs without, named as
/// `wire_names::run_part` names the two.
#[derive(Debug, PartialEq, Eq)]
struct PartsOutput {
    with_link: ScopeOutput,
    without_link: ScopeOutput,
}

impl Serialize for PartsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(wire_names::run_part(RunPart::WithLink), &self.with_link)?;
        map.serialize_entry(
            wire_names::run_part(RunPart::WithoutLink),
            &self.without_link,
        )?;
        map.end()
    }
}

/// One run, the part the core put it in and its figures.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LinkRunOutput {
    session: String,
    run: RunName,
    part: &'static str,
    calls: u64,
    without_prompt: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
    /// What the text says of the part, from the same value as `part`.
    #[serde(skip)]
    kind: RunPart,
}

/// What the text says of whether a run has a link. The match is exhaustive, so a
/// part the core adds does not compile until it has a label here.
const fn part_label(part: RunPart) -> &'static str {
    match part {
        RunPart::WithLink => "with a link",
        RunPart::WithoutLink => "without a link",
    }
}

/// What the text calls a policy, as it names it in a heading. The match is
/// exhaustive.
const fn policy_label(policy: EvidencePolicy) -> &'static str {
    match policy {
        EvidencePolicy::RecordsOnly => "records only",
        EvidencePolicy::WithEstimates => "records and estimates",
    }
}

impl LinksOutput {
    /// The output for the range of one session (or of all) that `account` holds,
    /// with the number of unreadable-input records the ledger holds.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        account: &LinkAccount,
        unreadable_records: u64,
    ) -> Result<Self, TotalsError> {
        let mut links = Vec::new();
        let mut unlinked = Vec::new();
        for judged in account.commits() {
            match judged.judgement() {
                Judgement::Linked(link) => {
                    links.push(LinkOutput::of(judged.commit(), link, judged.followed()));
                }
                Judgement::Unlinked(reason) => {
                    unlinked.push(UnlinkedOutput::of(
                        judged.commit(),
                        reason,
                        judged.followed(),
                    ));
                }
            }
        }
        let split = account.runs();
        let mut runs = Vec::new();
        for (run, part, view) in split.runs() {
            let totals = view.totals();
            runs.push(LinkRunOutput {
                session: run.session().as_str().to_owned(),
                run: RunName::of(run.place()),
                part: wire_names::run_part(part),
                calls: totals.calls(),
                without_prompt: totals.without_prompt(),
                figures: Figures::of(view)?,
                findings: FindingsOutput::of(totals.tokens().findings()),
                kind: part,
            });
        }
        let all = split.all();
        let policy = account.policy();
        Ok(Self {
            v: VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            evidence: wire_names::evidence_policy(policy),
            share: ShareOutput::of(account.share()),
            links,
            unlinked,
            linked_without_calls: account.linked_without_calls(),
            short_hashes: ShortHashesOutput::of(account.short_counts()),
            readings: ReadingsOutput::of(account.readings()),
            totals: ScopeOutput::of(all)?,
            parts: PartsOutput {
                with_link: ScopeOutput::of(split.part(RunPart::WithLink))?,
                without_link: ScopeOutput::of(split.part(RunPart::WithoutLink))?,
            },
            runs,
            unreadable_records,
            cost: CostOutput {
                computed: ComputedStatus::of(&all.cost()),
                notice: NOTICE,
            },
            policy,
        })
    }

    /// The output as plain text, one labelled line each, without a final line
    /// break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            match &self.session {
                None => "session: all".to_owned(),
                Some(id) => format!("session: {id}"),
            },
            format!(
                "evidence: {}{}",
                policy_label(self.policy),
                if self.policy == EvidencePolicy::WithEstimates {
                    " (--estimates)"
                } else {
                    ""
                }
            ),
            format!("commits: {}", self.share.commits),
            self.share.record.line("linked by record"),
            self.share.estimate.line("linked by estimate"),
            self.share.unlinked.line("not linked"),
        ];
        for link in &self.links {
            link.lines(&mut lines);
        }
        for unlinked in &self.unlinked {
            unlinked.lines(&mut lines);
        }
        lines.push(format!(
            "links to runs with no calls: {}",
            self.linked_without_calls
        ));
        lines.push(self.short_hashes.line());
        self.readings.lines(&mut lines);
        self.totals.lines(&mut lines, "");
        for (part, scope) in [
            (RunPart::WithLink, &self.parts.with_link),
            (RunPart::WithoutLink, &self.parts.without_link),
        ] {
            lines.push(format!(
                "runs {} ({}):",
                part_label(part),
                policy_label(self.policy)
            ));
            scope.lines(&mut lines, "  ");
        }
        match &self.totals.figures.computed_cost {
            // The computed cost is a line of the figures, above; the table it
            // came from is named once, here (ADR-47).
            Some(computed) => lines.push(format!("price table: {}", computed.table.words())),
            None => lines.push(self.cost.computed.line()),
        }
        lines.push(format!("notice: {}", self.cost.notice));
        lines.push(format!("unreadable records: {}", self.unreadable_records));
        for run in &self.runs {
            lines.push(format!(
                "run: {} (session {}): {}",
                run.run.text(),
                run.session,
                part_label(run.kind)
            ));
            lines.push(format!("  calls: {}", run.calls));
            figure_lines(&mut lines, &run.figures, "  ");
        }
        lines.join("\n")
    }
}
