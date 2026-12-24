//! What `links` prints: [`LinksOutput`], as JSON and as text (REQ-11, REQ-12,
//! REQ-13, REQ-27, REQ-31; ADR-43, ADR-64, ADR-65, ADR-72, ADR-73,
//! ADR-75, ADR-77).
//!
//! ```text
//! LinkAccount ──LinksOutput::new──> LinksOutput ──┬─ serde_json ──> one JSON document
//!   commits()  Linked ──> links[]                 └─ text()     ──> labelled lines
//!                (links[].claims: each claim, with its evidence)
//!              Unlinked ──> unlinked[]
//!                (unlinked[].claims: each run's claims)
//!   short_counts(), readings(), linked_without_calls(), unclaimed_corrections()
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing and counts nothing: a commit's judgement, the claims on
//!   it, where its replacements lead and every count are values of the
//!   [`LinkAccount`], written as they are. A link and a commit that is not
//!   linked are two lists because a judgement is one or the other.
//! - Every link is written with its `strength`, a record or an estimate, and
//!   none is left out for it: which of them to go by is the reader's (REQ-46).
//!   No share of the commits and no figure of the calls is written (REQ-56).
//! - A count by reason (`short_hashes`, `journals_unread`) has a member for
//!   every reason the core lists in `wire_names`, 0 included: a 0 here is a
//!   count that was made and was 0. What could not be counted at all is a
//!   `readings` member of its own.
//! - A claim is written once, under `claims`, with the evidence it rests on
//!   whatever the judgement, the claim that only names the commit included. In a
//!   link, `claims` are the claims of the one run the commit is linked to; in a
//!   commit that is not linked they are the claims of every run, run by run. A
//!   link a correction made rests on no claim, a correction being none, so its
//!   `claims` are `[]`; the claims of the rule are in `replaced`.
//! - What decided a commit has one form for each kind of decision (`Decided`):
//!   the rule alone, a correction that checked the rule's link, or corrections
//!   that decided otherwise. `correction` and `replaced` are written in every
//!   item, `null` where the form has none, and the text of an item is written
//!   from the same form. Whether a commit is linked, and what made the link, is
//!   read from the core's `Settled::settles`; `made_by` is `wire_names::made_by`
//!   of what made the link.
//! - The `run` of `removed_by_correction` is the run of the link that was
//!   removed, and the text says so (`removed link to`).
//! - The `strength` of a claim is the strength of its evidence alone, before the
//!   spans are compared: that an entry is held by another call's span too is
//!   said by the reason `spans_overlap`, and not by the `strength` of a claim.
//! - Every time is a `Moment` (`seen_at`, `made_at`), the form
//!   `conventions.time` states.
//! - A name of a kind is the one `wire_names` gives it, and what the text says
//!   of a kind is a label that is an exhaustive match, so a kind the core adds
//!   does not compile until it has one.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use tokenprobe::domain::commit::CommitHash;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::journal::{Lost, NoPositionAtMark, NotRead, NowState, Unread};
use tokenprobe::domain::link::correction::{
    CorrectionKey, Decision, KeptCorrection, MadeLink, Says, Settled, Settles, Unlinks, Unmade,
    run_words,
};
use tokenprobe::domain::link::evidence::{Evidence, Strength};
use tokenprobe::domain::link::links::{
    Differing, Drawn, Judgement, LinkedRun, Readings, RunClaims, SharedEntry, ShortCounts,
    ShortReason, UnlinkedReason,
};
use tokenprobe::domain::link::replacement::{Followed, Replacement, Stop};
use tokenprobe::domain::link::sighting::SightingName;
use tokenprobe::domain::link_account::LinkAccount;
use tokenprobe::domain::nonempty::NonEmpty;
use tokenprobe::domain::observation::{Run, RunRef, SeenPlace, SeenRun};
use tokenprobe::infra::wire_names;

use super::{
    DamagedFilesOutput, Location, Moment, ParentName, RunName, TimeConvention, Unreadable,
    ledger_line,
};

/// The version of the document of `links`: 5, since `seen_at` and `made_at` are
/// RFC 3339 in UTC and no longer nanoseconds (ADR-92), and since every link is
/// listed whatever its strength, with no share, no figure of the calls and no
/// run.
const LINKS_VERSION: u8 = 5;

/// The result of `links`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LinksOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    conventions: TimeConvention,
    links: Vec<LinkOutput>,
    unlinked: Vec<UnlinkedOutput>,
    linked_without_calls: u64,
    corrections_of_unclaimed_commits: u64,
    short_hashes: ShortHashesOutput,
    readings: ReadingsOutput,
    unreadable_records: u64,
    damaged_files: DamagedFilesOutput,
}

// ---- runs and claims ---------------------------------------------------------

/// A place as a claim writes the run it was made in: its `kind` and, for an
/// agent, its `id`. The place of a run the hook named, or of a run of the ledger
/// without its parent: `kind` is the one name for either.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum PlaceName {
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
    pub(super) fn words(&self) -> String {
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
        seen_at: Moment,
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
                seen_at: Moment::of(*seen_at),
            },
        }
    }

    /// `call toolu_1 (session s1)`, `a call with no id, seen at
    /// 1970-01-01T00:00:00.000000007Z in main (session s1)`.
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

// ---- corrections ---------------------------------------------------------------

/// What the text says of what a correction says of a run. The match is
/// exhaustive, so a thing a correction can say that the core adds does not
/// compile until it has a phrase here.
const fn says_phrase(says: Says) -> &'static str {
    match says {
        Says::Made => "made",
        Says::NotMade => "did not make",
    }
}

/// One correction: the run it speaks of and what it says, the correction it
/// follows, and when it was made. Written the same in `correct` and in `links`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CorrectionOutput {
    key: String,
    after: Option<String>,
    commit: String,
    session: String,
    run: PlaceName,
    says: &'static str,
    made_at: Moment,
    /// `a correction at 2023-11-14T22:13:20Z`.
    #[serde(skip)]
    at: String,
    /// `a correction at ... says agent a1 (session s1) made it`.
    #[serde(skip)]
    words: String,
    /// `agent a1 of session s1 made 0123...`: what `correct` says it kept.
    #[serde(skip)]
    sentence: String,
}

impl CorrectionOutput {
    pub(super) fn of(kept: &KeptCorrection) -> Self {
        let correction = kept.correction();
        let run = correction.run();
        let place = PlaceName::Seen(run.place().clone());
        let made_at = Moment::of(correction.made_at());
        let at = format!("a correction at {made_at}");
        let said = says_phrase(correction.says());
        Self {
            key: kept.key().to_hex(),
            after: correction.after().map(CorrectionKey::to_hex),
            commit: correction.commit().as_str().to_owned(),
            session: run.session().as_str().to_owned(),
            words: format!(
                "{at} says {} (session {}) {said} it",
                place.words(),
                run.session().as_str()
            ),
            sentence: format!("{} {said} {}", run_words(run), correction.commit().as_str()),
            run: place,
            says: wire_names::says(correction.says()),
            made_at,
            at,
        }
    }

    /// `agent agent_01 of session sess_01 did not make 0123...`.
    pub(super) fn sentence(&self) -> &str {
        &self.sentence
    }

    /// When the correction was made.
    pub(super) fn made_at(&self) -> Moment {
        self.made_at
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
        let through = match &self.0 {
            Followed::Stands { now, through } => {
                map.serialize_entry("commit", now.as_str())?;
                through
            }
            Followed::Stopped { stop, through } => {
                map.serialize_entry("at", stop.at().as_str())?;
                match stop {
                    Stop::Forked { at: _, first, rest } => {
                        let afters: Vec<&str> = std::iter::once(first)
                            .chain(rest.as_slice())
                            .map(CommitHash::as_str)
                            .collect();
                        map.serialize_entry("afters", &afters)?;
                    }
                    Stop::Returns { at: _ } => {}
                }
                through
            }
        };
        map.serialize_entry("through", &replacements_of(through))?;
        map.end()
    }
}

impl FollowedOutput {
    /// `stands`, `replaced, now <hash> (2 replacements)`, `fork at <hash>`,
    /// `returns to <hash>`.
    fn words(&self) -> String {
        match &self.0 {
            Followed::Stands { now, through } => match through.len() {
                0 => "stands".to_owned(),
                1 => format!("replaced, now {} (1 replacement)", now.as_str()),
                number => format!("replaced, now {} ({number} replacements)", now.as_str()),
            },
            Followed::Stopped { stop, through: _ } => match stop {
                Stop::Forked { at, .. } => format!("fork at {}", at.as_str()),
                Stop::Returns { at } => format!("returns to {}", at.as_str()),
            },
        }
    }
}

// ---- links and commits that are not linked -------------------------------------

/// What a link is: what made it, the run, the evidence it rests on and the
/// claims it rests on. A link of the rule and the link that a correction replaced
/// are written as one form.
///
/// The claims are those of the evidence the link rests on: for a link a
/// correction made there are none, a correction being no claim; the claims of the
/// rule are in what it replaced.
#[derive(Debug, PartialEq, Eq)]
struct LinkBody {
    made_by: &'static str,
    run: LinkedRunOutput,
    evidence: &'static str,
    strength: &'static str,
    claims: Vec<ClaimOutput>,
    /// What the text says of what the link rests on, from the same values.
    words: String,
}

impl LinkBody {
    /// Writes the members in their order: what made the link, the run, the
    /// evidence, its strength and the claims.
    fn write<M: SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        map.serialize_entry("made_by", self.made_by)?;
        map.serialize_entry("run", &self.run)?;
        map.serialize_entry("evidence", self.evidence)?;
        map.serialize_entry("strength", self.strength)?;
        map.serialize_entry("claims", &self.claims)
    }

    /// The link of a settled commit, written as what made it says: the link the
    /// rule made rests on the claims of one run; the link a correction made rests
    /// on that correction, and on no claim.
    fn of(made: MadeLink<'_>) -> Self {
        let strength = made.strength();
        let (evidence, claims, words) = match made {
            MadeLink::Sightings(link) => {
                let evidence = link.evidence();
                (
                    wire_names::evidence(evidence),
                    claims_of(link.drawn()),
                    format!(
                        "{}, {}",
                        wire_names::strength(strength),
                        evidence_label(evidence)
                    ),
                )
            }
            MadeLink::Correction { by, .. } => (
                wire_names::EVIDENCE_CORRECTION,
                Vec::new(),
                format!(
                    "made by a correction at {}, {}",
                    Moment::of(by.correction().made_at()),
                    strength_phrase(strength)
                ),
            ),
        };
        Self {
            made_by: wire_names::made_by(made.made_by()),
            run: LinkedRunOutput::of(made.run()),
            evidence,
            strength: wire_names::strength(strength),
            claims,
            words,
        }
    }
}

impl Serialize for LinkBody {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        self.write(&mut map)?;
        map.end()
    }
}

/// What the text says of a strength. The match is exhaustive, so a strength the
/// core adds does not compile until it has a phrase here.
pub(super) const fn strength_phrase(strength: Strength) -> &'static str {
    match strength {
        Strength::Record => "a record",
        Strength::Estimate => "an estimate",
    }
}

/// What the rule judged of a commit and a correction replaced, written as the
/// item of `links` or of `unlinked` it would be, without the commit, the
/// corrections and what following the replacements came to. A
/// claim is written in it once.
#[derive(Debug, PartialEq, Eq)]
enum ReplacedOutput {
    Linked(LinkBody),
    Unlinked(UnlinkedBody),
}

impl Serialize for ReplacedOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Linked(body) => body.serialize(serializer),
            Self::Unlinked(body) => body.serialize(serializer),
        }
    }
}

impl ReplacedOutput {
    fn of(judgement: &Judgement) -> Self {
        match judgement {
            Judgement::Linked(link) => Self::Linked(LinkBody::of(MadeLink::Sightings(link))),
            Judgement::Unlinked(reason) => Self::Unlinked(UnlinkedBody::of_rule(reason)),
        }
    }

    /// `linked to main (session s1) by record, named in the output and added to
    /// a journal`, `not linked: two or more runs claim it`.
    fn words(&self) -> String {
        match self {
            Self::Linked(body) => format!("linked to {} by {}", body.run.words(), body.words),
            Self::Unlinked(body) => format!("not linked: {}", body.words),
        }
    }
}

/// What decided a commit, as the item writes it: one form for each kind of
/// decision, so that what a member means is told by the form and not by which
/// members are `null`.
///
/// `correction` and `replaced` are written in every item: `null` both when no
/// correction decided the commit, `replaced` alone `null` when a correction only
/// checked what the rule said, and neither `null` when the corrections decided
/// otherwise than the rule.
#[derive(Debug, PartialEq, Eq)]
enum Decided {
    /// No correction decides the commit: the rule's judgement stands.
    ByRule,
    /// A correction says what the rule says: the rule's link stands, checked by a
    /// person.
    Checked {
        /// The correction that says it.
        by: CorrectionOutput,
    },
    /// The corrections decide otherwise than the rule.
    Corrected {
        /// The correction that decides it.
        by: CorrectionOutput,
        /// What the rule judged, which it replaced.
        replaced: ReplacedOutput,
    },
}

impl Decided {
    fn of(settled: &Settled) -> Self {
        match settled.decision() {
            Decision::Rule(_) => Self::ByRule,
            Decision::Confirmed { by, .. } => Self::Checked {
                by: CorrectionOutput::of(by),
            },
            Decision::Corrected { by, outcome } => Self::Corrected {
                by: CorrectionOutput::of(by),
                replaced: ReplacedOutput::of(&outcome.replaced()),
            },
        }
    }

    /// Writes `correction` and then `replaced`, `null` where the form has none.
    fn write<M: SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        match self {
            Self::ByRule => {
                map.serialize_entry("correction", &None::<&CorrectionOutput>)?;
                map.serialize_entry("replaced", &None::<&ReplacedOutput>)
            }
            Self::Checked { by } => {
                map.serialize_entry("correction", by)?;
                map.serialize_entry("replaced", &None::<&ReplacedOutput>)
            }
            Self::Corrected { by, replaced } => {
                map.serialize_entry("correction", by)?;
                map.serialize_entry("replaced", replaced)
            }
        }
    }

    /// `; checked by a correction at ...` for a link a correction checked.
    fn checked_words(&self) -> String {
        match self {
            Self::Checked { by } => format!("; checked by {}", by.at),
            Self::ByRule | Self::Corrected { .. } => String::new(),
        }
    }

    /// `  correction: a correction at ... says ...` for each correction of the
    /// chain, and `  replaced: ...` when a correction replaced a judgement.
    fn lines(&self, chain: &[CorrectionOutput], lines: &mut Vec<String>) {
        lines.extend(
            chain
                .iter()
                .map(|correction| format!("  correction: {}", correction.words)),
        );
        match self {
            Self::Corrected { replaced, .. } => {
                lines.push(format!("  replaced: {}", replaced.words()));
            }
            Self::ByRule | Self::Checked { .. } => {}
        }
    }
}

/// The corrections of a commit, in the order of their chain.
fn chain_of(settled: &Settled) -> Vec<CorrectionOutput> {
    settled
        .corrections()
        .iter()
        .map(CorrectionOutput::of)
        .collect()
}

/// A commit linked to a run: the run, the evidence the link rests on and every
/// claim of the run on it, and the corrections of the commit.
#[derive(Debug, PartialEq, Eq)]
struct LinkOutput {
    commit: String,
    body: LinkBody,
    corrections: Vec<CorrectionOutput>,
    decided: Decided,
    now: FollowedOutput,
}

impl Serialize for LinkOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("commit", &self.commit)?;
        self.body.write(&mut map)?;
        map.serialize_entry("corrections", &self.corrections)?;
        self.decided.write(&mut map)?;
        map.serialize_entry("now", &self.now)?;
        map.end()
    }
}

impl LinkOutput {
    fn new(commit: &CommitHash, body: LinkBody, settled: &Settled, followed: &Followed) -> Self {
        Self {
            commit: commit.as_str().to_owned(),
            body,
            corrections: chain_of(settled),
            decided: Decided::of(settled),
            now: FollowedOutput(followed.clone()),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "link: {} to {}: {}{}",
            self.commit,
            self.body.run.words(),
            self.body.words,
            self.decided.checked_words()
        ));
        lines.extend(self.body.claims.iter().map(|claim| claim.line("  ")));
        self.decided.lines(&self.corrections, lines);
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
    /// The run of the link that was removed: the commit was linked to it, and no
    /// longer is. It is written as `run`.
    RemovedRun(LinkedRunOutput),
}

/// Why a commit is not linked, with what the reason rests on and the claims of
/// every run on the commit: what an item of `unlinked` says of the judgement, and
/// the form of the judgement that a correction replaced.
#[derive(Debug, PartialEq, Eq)]
struct UnlinkedBody {
    reason: &'static str,
    members: ReasonMembers,
    claims: Vec<RunClaimsOutput>,
    /// What the text says of the reason, from the same values.
    words: String,
}

impl UnlinkedBody {
    /// Writes the members in their order: the reason, what it rests on, the
    /// claims.
    fn write<M: SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        map.serialize_entry("reason", self.reason)?;
        match &self.members {
            ReasonMembers::None => {}
            ReasonMembers::Entries(entries) => map.serialize_entry("entries", entries)?,
            ReasonMembers::LedgerRuns(runs) => map.serialize_entry("ledger_runs", runs)?,
            ReasonMembers::RemovedRun(run) => map.serialize_entry("run", run)?,
        }
        map.serialize_entry("claims", &self.claims)
    }
}

impl Serialize for UnlinkedBody {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        self.write(&mut map)?;
        map.end()
    }
}

/// A commit that is not linked, with the reason and what the reason rests on,
/// and the corrections of the commit.
#[derive(Debug, PartialEq, Eq)]
struct UnlinkedOutput {
    commit: String,
    body: UnlinkedBody,
    corrections: Vec<CorrectionOutput>,
    decided: Decided,
    now: FollowedOutput,
}

impl Serialize for UnlinkedOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("commit", &self.commit)?;
        self.body.write(&mut map)?;
        map.serialize_entry("corrections", &self.corrections)?;
        self.decided.write(&mut map)?;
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
    }
}

/// The members of a reason the rule gave, and the claims of every run on the
/// commit.
fn rule_parts(reason: &UnlinkedReason) -> (ReasonMembers, Vec<RunClaimsOutput>) {
    match reason {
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
            ReasonMembers::LedgerRuns(ledger_runs_of(first, rest)),
            vec![RunClaimsOutput::of_seen(seen, drawn)],
        ),
    }
}

/// The runs of the ledger a hook's run matches, by their place.
fn ledger_runs_of(first: &Run, rest: &NonEmpty<Run>) -> Vec<RunName> {
    std::iter::once(first)
        .chain(rest.as_slice())
        .map(|run| RunName::of(run.place()))
        .collect()
}

/// The claims of every run on a commit that the rule judged, as they are
/// written for a judgement a correction replaced.
fn claims_of_judgement(judgement: &Judgement) -> Vec<RunClaimsOutput> {
    match judgement {
        Judgement::Linked(link) => vec![RunClaimsOutput::of_linked(link.run(), link.drawn())],
        Judgement::Unlinked(reason) => rule_parts(reason).1,
    }
}

impl UnlinkedBody {
    /// The reason the rule gave.
    fn of_rule(reason: &UnlinkedReason) -> Self {
        let (members, claims) = rule_parts(reason);
        Self {
            reason: wire_names::unlinked_reason(reason),
            members,
            claims,
            words: reason_label(reason).to_owned(),
        }
    }

    /// The corrections leave the commit unlinked, for the reason `unlinks` says
    /// (named by `wire_names::corrected_reason`, the one place a reason of the
    /// corrections is named), the correction `by` being the one that decided it.
    fn of_correction(by: &KeptCorrection, unlinks: Unlinks<'_>) -> Self {
        let said = CorrectionOutput::of(by).words;
        let reason = wire_names::corrected_reason(unlinks.why());
        match unlinks {
            // The corrections say a run made the commit, and it is two or more
            // runs of the ledger.
            Unlinks::RunAmbiguous {
                first,
                rest,
                replaced,
            } => Self {
                reason,
                members: ReasonMembers::LedgerRuns(ledger_runs_of(first, rest)),
                claims: claims_of_judgement(replaced),
                words: format!("{said}, and that run matches two or more runs of the ledger"),
            },
            // The corrections say the run the rule linked the commit to did not
            // make it: that run is the one whose link was removed.
            Unlinks::Removed { removed } => Self {
                reason,
                members: ReasonMembers::RemovedRun(LinkedRunOutput::of(removed.run())),
                claims: vec![RunClaimsOutput::of_linked(removed.run(), removed.drawn())],
                words: format!("{said}; the link to it is removed"),
            },
        }
    }
}

impl UnlinkedOutput {
    fn new(
        commit: &CommitHash,
        body: UnlinkedBody,
        settled: &Settled,
        followed: &Followed,
    ) -> Self {
        Self {
            commit: commit.as_str().to_owned(),
            body,
            corrections: chain_of(settled),
            decided: Decided::of(settled),
            now: FollowedOutput(followed.clone()),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!("not linked: {}: {}", self.commit, self.body.words));
        match &self.body.members {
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
            ReasonMembers::RemovedRun(run) => {
                lines.push(format!("  removed link to: {}", run.words()));
            }
        }
        for claims in &self.body.claims {
            claims.lines(lines);
        }
        self.decided.lines(&self.corrections, lines);
        lines.push(format!("  now: {}", self.now.words()));
    }
}

/// One commit of the range, as the item of `links` or of `unlinked` that says
/// what was decided of it.
#[derive(Debug, PartialEq, Eq)]
enum Item {
    Link(LinkOutput),
    Unlinked(UnlinkedOutput),
}

impl Item {
    /// What the core decided of `commit`, written as it is: the link the rule or
    /// the corrections made, or the reason it has none, as `Settled::settles`
    /// tells them.
    fn of(commit: &CommitHash, settled: &Settled, followed: &Followed) -> Item {
        match settled.settles() {
            Settles::Linked(made) => Item::Link(LinkOutput::new(
                commit,
                LinkBody::of(made),
                settled,
                followed,
            )),
            Settles::Unlinked(Unmade::Rule(reason)) => Item::Unlinked(UnlinkedOutput::new(
                commit,
                UnlinkedBody::of_rule(reason),
                settled,
                followed,
            )),
            Settles::Unlinked(Unmade::Corrections { by, unlinks }) => {
                Item::Unlinked(UnlinkedOutput::new(
                    commit,
                    UnlinkedBody::of_correction(by, unlinks),
                    settled,
                    followed,
                ))
            }
        }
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

impl LinksOutput {
    /// The output for the range of one session (or of all) that `account` holds,
    /// with what could not be counted beside it.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        account: &LinkAccount,
        unreadable: Unreadable<'_>,
    ) -> Self {
        let mut links = Vec::new();
        let mut unlinked = Vec::new();
        for judged in account.commits() {
            match Item::of(judged.commit(), judged.settled(), judged.followed()) {
                Item::Link(item) => links.push(item),
                Item::Unlinked(item) => unlinked.push(item),
            }
        }
        Self {
            v: LINKS_VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            conventions: TimeConvention::new(),
            links,
            unlinked,
            linked_without_calls: account.linked_without_calls(),
            corrections_of_unclaimed_commits: account.unclaimed_corrections(),
            short_hashes: ShortHashesOutput::of(account.short_counts()),
            readings: ReadingsOutput::of(account.readings()),
            unreadable_records: unreadable.records,
            damaged_files: DamagedFilesOutput::of(unreadable.damaged),
        }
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
        lines.push(format!(
            "corrections of commits no sighting claims: {}",
            self.corrections_of_unclaimed_commits
        ));
        lines.push(self.short_hashes.line());
        self.readings.lines(&mut lines);
        lines.push(format!("unreadable records: {}", self.unreadable_records));
        self.damaged_files.lines(&mut lines);
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use tokenprobe::domain::commit::ObjectHash;

    use super::*;

    fn commit(digit: char) -> CommitHash {
        let text = digit.to_string().repeat(40);
        CommitHash::from_object(ObjectHash::try_from(text.as_str()).expect("40 hex digits"))
    }

    fn hash(digit: char) -> String {
        digit.to_string().repeat(40)
    }

    /// Only the ends of following that need no `Replacement` are written here: a
    /// `Replacement` has no public constructor, so a test outside the core cannot
    /// make a `through` that is not empty. Those are pinned, as the bytes the
    /// program writes and as its text, by `tests/links.rs`:
    /// `an_amend_chain_is_followed_to_the_commit_that_stands_now` and
    /// `where_following_stopped_is_written_as_bytes_and_as_text_for_every_end`.
    #[test]
    fn every_end_of_following_is_written_with_its_members_and_said_so() {
        let cases: Vec<(Followed, String, String)> = vec![
            (
                Followed::Stands {
                    now: commit('1'),
                    through: vec![],
                },
                format!(
                    r#"{{"state":"stands","commit":"{}","through":[]}}"#,
                    hash('1')
                ),
                "stands".to_owned(),
            ),
            (
                Followed::Stopped {
                    stop: Stop::Forked {
                        at: commit('2'),
                        first: commit('3'),
                        rest: NonEmpty::with_head(commit('4'), vec![]),
                    },
                    through: vec![],
                },
                format!(
                    r#"{{"state":"forked","at":"{}","afters":["{}","{}"],"through":[]}}"#,
                    hash('2'),
                    hash('3'),
                    hash('4')
                ),
                format!("fork at {}", hash('2')),
            ),
            (
                Followed::Stopped {
                    stop: Stop::Returns { at: commit('5') },
                    through: vec![],
                },
                format!(r#"{{"state":"returns","at":"{}","through":[]}}"#, hash('5')),
                format!("returns to {}", hash('5')),
            ),
        ];
        for (followed, written, said) in cases {
            let output = FollowedOutput(followed.clone());
            assert_eq!(
                serde_json::to_string(&output).expect("serializes"),
                written,
                "{followed:?}"
            );
            assert_eq!(output.words(), said, "{followed:?}");
        }
    }
}
