//! Calls: observations joined by request id, with what each call rests on.
//!
//! A call is the unit that is counted (TERM-1). It is not a fact: it is built
//! from the observations that share one request id, and it records which
//! observation each of its values came from and whether the paths agree.
//! [`Calls::from_evidence`] is the one place that decides which observations
//! are one call, where each field is taken from, which transcript observations
//! are one response written in the records of several sessions (ADR-56), and
//! which marks (findings) a figure needs; [`Call::standing`] is the one place
//! that says where the call stands between the paths.
//!
//! ```text
//! stored observations --group by request id--> one call per request id
//!   each is a Received: an event observation comes with the kind its event
//!   says (EventKind), a transcript observation with none
//! set-apart observations: those whose key is stored join the call of their
//!                         request id; the others are not part of any call
//!
//! for each call (stored observations sorted by canonical key; the event first):
//!   tokens, cache-write split   event observation if there is one
//!                               else the only transcript observation
//!                               else, with several transcripts:
//!                                    all equal -> that value
//!                                    any differ -> Absent(AmbiguousTranscript)
//!   session, run, model, time,  event observation if there is one,
//!   prompt                      else the first transcript observation (ADR-51 for the
//!                               model and the time, ADR-101 records the rest)
//!   kind                        the kind its event comes with, as
//!                               CallKind::Event; CallKind::NoEvent without an
//!                               event
//!
//!   copy sets: the transcript observations of the call, stored and set apart,
//!              split into classes of "differ in nothing but session and
//!              prompt" (Fact::compare decides); a class with a stored
//!              observation is compared as its representative (the origin,
//!              the member in the event's session, else the stored one)
//!
//!   findings:  TokensDiffer          event and a stored transcript differ in
//!                                    tokens
//!              SplitDiffers          event and a stored transcript differ in
//!                                    the split, both present
//!              SeveralTranscriptObservations(n)   n >= 2 stored transcripts
//!              FieldsDiffer          session, run or model differ between the
//!                                    call's source and the event and the
//!                                    representatives; the time is not
//!                                    compared (ADR-51)
//!              SplitMismatch         split sum is not the cache-write count
//!              DifferingReceived     a different observation was set apart
//!                                    that is not a copy (see below)
//!              Copied                a class holds several sessions
//!
//! Call::standing -> Standing   where the call stands between the paths, by
//!                              the bearing of its findings, `observed_by` and,
//!                              for a call only the events observed, its kind
//!
//! Call::run()     -> RunRef   the place in the call's session
//! Call::in_run()  -> Run      the session and the place: the run the call is in
//! Calls::of_run(&Run)         the calls of exactly that run
//! Calls::of_session(&SessionId)   the calls whose session that is
//! ```
//!
//! A set-apart observation gives [`Finding::DifferingReceived`] when it is an
//! event observation that is not the same as the stored one, when it is in a
//! class that has no stored observation (a different observation of the key),
//! or when it shares its session with another member of its class and is not
//! the same as it (the same session cannot write one response with two
//! prompts). Set-apart observations that are the same as each other are one
//! (a repeated import adds none), and a set-apart observation is never counted
//! among the several transcript observations of a call nor chosen from for its
//! tokens (ADR-43, ADR-56).
//!
//! Invariants:
//!
//! - One request id is one call, whatever the number of its observations
//!   (REQ-2, ADR-40). Two stored observations with one key are a caller's
//!   mistake and are refused.
//! - A call's tokens and cache-write split come from the same observation.
//!   The event's and a transcript's are never added (REQ-1, ADR-41).
//! - A call is in one [`Run`], taken from its session and its place.
//! - A value that could not be chosen is absent, not zero (REQ-4).
//! - A call has at most one finding of each kind.
//! - A call never discards an observation's values: a mark says what a figure
//!   rests on, and the figure keeps the chosen value (REQ-27).
//! - A provider-reported cost is taken from the event observation only
//!   (REQ-6, ADR-7); a transcript's cost is not used, and a call with no event
//!   observation has none (absent as not carried).
//! - The first observation, wherever "first" is needed, is the first in the
//!   order of the canonical key text. The order is decided once, when the
//!   observations of a request id are grouped.
//! - What a call with an event says about a response copied into several
//!   sessions does not depend on the order in which the records were received:
//!   the copy sets are read from all of them, and a representative is the origin
//!   or the stored observation, never the first received of several set apart.
//!   The order still decides which observation is the fact (ADR-43), so it
//!   decides the session and the prompt of a call with no event and the values
//!   of a different observation that is not a copy; and when a call with no
//!   event has several records of different message ids and only one of them is
//!   copied, whether the session differs from the first record's is marked by
//!   the order (the call is in disagreement either way, for its several records).
//! - A finding's bearing is declared once, by [`FindingKind::bearing`]; where a
//!   call stands follows from the bearings alone.
//! - A call is in the range of one session, the session the call has
//!   ([`Calls::of_session`]), whatever sessions its observations name.
//! - A kind comes only with an event observation ([`Received`]): a transcript
//!   observation has none, so the kind of a call with no event is
//!   [`CallKind::NoEvent`] and not a kind an event does not state. A call that
//!   only the events observed, with a kind the adapter lists as outside the
//!   record and no finding that points to a disagreement, stands as
//!   [`Standing::OutsideRecord`]: it is a call as any other and is not asked
//!   to agree with a record (ADR-55).
//!
//! # Errors
//!
//! [`CallsError`] says why calls cannot be built.
//!
//! - `DuplicateKey`: two stored observations in the input have the same key. A
//!   ledger keeps one observation per key (ADR-40), so the input was assembled
//!   wrongly; deduplicate by key before calling, and pass a differing second
//!   claim among the set-apart observations instead of among the stored ones.
//! - `TooManyObservations`: one request id has more transcript observations
//!   than a 32-bit count can state. No real session produces this; it means the
//!   input is not what it was believed to be.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use super::compare::Comparison;
use super::cost::ReportedCost;
use super::ids::{ModelId, PromptId, RequestId, SessionId};
use super::kind::{CallKind, EventKind};
use super::measured::{AbsentReason, Measured};
use super::nonempty::NonEmpty;
use super::observation::{Fact, FactField, Observation, ObservationKey, Run, RunRef, SourcePath};
use super::time::Timestamp;
use super::tokens::{CacheWriteSplit, TokenCounts, TokenDiff, TokenError};

/// Which paths observed a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObservedBy {
    /// Only the event path observed it.
    EventOnly,
    /// Only the transcript path observed it.
    TranscriptOnly,
    /// Both paths observed it.
    Both,
}

/// A field of a call that the paths can disagree about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallField {
    /// The session.
    Session,
    /// The run.
    Run,
    /// The model.
    Model,
}

/// Something found about a call that bears on what its figures rest on.
///
/// A finding marks a figure; it never removes one (REQ-27). A call has at most
/// one finding of each kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// The event and a transcript report different tokens. The call uses the
    /// event's, and the difference keeps both values (ADR-41).
    TokensDiffer(TokenDiff),
    /// The event and a transcript both report a cache-write split, and the two
    /// splits differ. The call uses the event's. It is independent of
    /// `TokensDiffer`: a call can have both, or either. An absent split on
    /// either side is the path not carrying it, not a difference (REQ-1,
    /// REQ-30).
    SplitDiffers {
        /// The event's split.
        event: CacheWriteSplit,
        /// The transcript's split.
        transcript: CacheWriteSplit,
    },
    /// The call has this many transcript observations, two or more.
    SeveralTranscriptObservations(u32),
    /// The observations disagree about these fields.
    FieldsDiffer(NonEmpty<CallField>),
    /// The cache-write split does not add up to the cache-write count.
    SplitMismatch,
    /// A different observation of one of the call's keys was received and not
    /// used; the call counts the one first received (ADR-40, ADR-43). It is not
    /// given for a copy (see [`Finding::Copied`]): a copy is not a difference.
    DifferingReceived,
    /// The same response is written in the records of several sessions: the
    /// call is counted once and the mark names the other sessions (ADR-56).
    Copied(SameResponse),
}

/// Where else a response is written, and whether it is known which session it
/// came from (ADR-56).
///
/// The sessions are those of the copies other than the call's own session, in
/// the order of their text, each once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SameResponse {
    /// The response came from the call's session, which the call's event names,
    /// and was copied into these.
    CopiedInto(NonEmpty<SessionId>),
    /// The same response is also in the records of these sessions. Where it
    /// came from is not known: the call has no event, or the event's session is
    /// not that of a record that holds it.
    AlsoIn(NonEmpty<SessionId>),
}

impl SameResponse {
    /// The other sessions the response is written in.
    pub fn sessions(&self) -> &NonEmpty<SessionId> {
        match self {
            Self::CopiedInto(sessions) | Self::AlsoIn(sessions) => sessions,
        }
    }
}

/// Which way a finding points: is something wrong with what the call says, or
/// is the call sure and only has something to tell?
///
/// It is declared once, for each kind of finding, by [`FindingKind::bearing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bearing {
    /// The observations of the call disagree, or a value of the call is not
    /// sure. A call with such a finding does not agree.
    Disagreement,
    /// The call's values are sure; the finding tells something about where the
    /// call was seen. It does not count against the agreement.
    Note,
}

impl Finding {
    /// The kind of this finding, without its values.
    pub fn kind(&self) -> FindingKind {
        match self {
            Self::TokensDiffer(_) => FindingKind::TokensDiffer,
            Self::SplitDiffers { .. } => FindingKind::SplitDiffers,
            Self::SeveralTranscriptObservations(_) => FindingKind::SeveralTranscriptObservations,
            Self::FieldsDiffer(_) => FindingKind::FieldsDiffer,
            Self::SplitMismatch => FindingKind::SplitMismatch,
            Self::DifferingReceived => FindingKind::DifferingReceived,
            Self::Copied(_) => FindingKind::Copied,
        }
    }

    /// The bearing of this finding, that of its kind.
    pub fn bearing(&self) -> Bearing {
        self.kind().bearing()
    }
}

/// Declares [`FindingKind`], [`FindingKind::ALL`] and [`FindingCounts`] from one
/// list of variants, each with the name of its count, so that the list of every
/// kind cannot differ from the enum or from what is counted, and a count is
/// found by a match that must name every kind.
macro_rules! finding_kinds {
    ($($(#[$meta:meta])* $name:ident => $field:ident),+ $(,)?) => {
        /// The kinds of finding, so figures can count calls by kind.
        ///
        /// [`FindingKind::ALL`] lists every kind, in the order declared here.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum FindingKind {
            $($(#[$meta])* $name),+
        }

        impl FindingKind {
            /// Every kind of finding, in the order of the declaration.
            pub const ALL: [FindingKind; [$(FindingKind::$name),+].len()] =
                [$(FindingKind::$name),+];
        }

        /// How many calls have a finding of each kind.
        ///
        /// A call with a finding counts once for that kind, however many values
        /// the finding holds.
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct FindingCounts {
            $($field: u64),+
        }

        impl FindingCounts {
            /// The number of calls that have a finding of `kind`.
            pub fn get(&self, kind: FindingKind) -> u64 {
                match kind {
                    $(FindingKind::$name => self.$field),+
                }
            }

            /// How many of `calls` have a finding of each kind.
            pub fn of(calls: &Calls) -> Self {
                let mut counts = Self::default();
                for call in calls.iter() {
                    counts.tally(call.findings());
                }
                counts
            }

            /// Counts one call's findings, each kind once.
            pub(crate) fn tally(&mut self, findings: &Findings) {
                for finding in findings.iter() {
                    let counter = match finding.kind() {
                        $(FindingKind::$name => &mut self.$field),+
                    };
                    increment(counter);
                }
            }
        }
    };
}

finding_kinds! {
    /// See [`Finding::TokensDiffer`].
    TokensDiffer => tokens_differ,
    /// See [`Finding::SplitDiffers`].
    SplitDiffers => split_differs,
    /// See [`Finding::SeveralTranscriptObservations`].
    SeveralTranscriptObservations => several_transcript_observations,
    /// See [`Finding::FieldsDiffer`].
    FieldsDiffer => fields_differ,
    /// See [`Finding::SplitMismatch`].
    SplitMismatch => split_mismatch,
    /// See [`Finding::DifferingReceived`].
    DifferingReceived => differing_received,
    /// See [`Finding::Copied`].
    Copied => copied,
}

impl FindingKind {
    /// The bearing of a finding of this kind: the one place it is declared.
    ///
    /// The match names every kind, so a kind added to the declaration does not
    /// compile until its bearing is decided.
    pub const fn bearing(self) -> Bearing {
        match self {
            // The paths disagree about the call's tokens.
            Self::TokensDiffer => Bearing::Disagreement,
            // The paths disagree about how the cache writes divide.
            Self::SplitDiffers => Bearing::Disagreement,
            // Which of several records is right cannot be told (ADR-41).
            Self::SeveralTranscriptObservations => Bearing::Disagreement,
            // The paths name different sessions, runs or models, once copies
            // are set aside.
            Self::FieldsDiffer => Bearing::Disagreement,
            // The split does not add up, so the value is not sure.
            Self::SplitMismatch => Bearing::Disagreement,
            // A different observation was received and which is right cannot be
            // told (ADR-43).
            Self::DifferingReceived => Bearing::Disagreement,
            // The same response is in another session's record; the call's
            // values are sure (ADR-56).
            Self::Copied => Bearing::Note,
        }
    }
}

/// The findings of one call, at most one of each kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings(Vec<Finding>);

impl Findings {
    /// Whether the call has no finding at all.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The findings, in the order of their kinds.
    pub fn iter(&self) -> impl Iterator<Item = &Finding> {
        self.0.iter()
    }

    /// Whether the call has a finding of this kind.
    pub fn has(&self, kind: FindingKind) -> bool {
        self.0.iter().any(|finding| finding.kind() == kind)
    }

    /// Whether the call has a finding that points to a disagreement.
    pub fn has_disagreement(&self) -> bool {
        self.0
            .iter()
            .any(|finding| finding.bearing() == Bearing::Disagreement)
    }
}

/// The answer a call or a range gives: do the paths agree about what was
/// asked?
///
/// A caller maps it to what it does (the exit code of a command); it decides
/// nothing more from the counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Every call agrees.
    Agree,
    /// Some call does not agree.
    Disagree,
}

/// Declares [`Standing`], [`Standing::ALL`] and [`StandingCounts`] from one list
/// of variants, each with the name of its count, so that the list of every
/// standing cannot differ from the enum or from what is counted, and a count is
/// found by a match that must name every standing.
macro_rules! standings {
    ($($(#[$meta:meta])* $name:ident => $field:ident),+ $(,)?) => {
        /// Where a call stands between the two paths (REQ-30).
        ///
        /// [`Standing::ALL`] lists every standing, in the order declared here.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Standing {
            $($(#[$meta])* $name),+
        }

        impl Standing {
            /// Every standing, in the order of the declaration.
            pub const ALL: [Standing; [$(Standing::$name),+].len()] =
                [$(Standing::$name),+];
        }

        /// How many calls stand in each [`Standing`].
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct StandingCounts {
            $($field: u64),+
        }

        impl StandingCounts {
            /// The number of calls in `standing`.
            pub fn get(&self, standing: Standing) -> u64 {
                match standing {
                    $(Standing::$name => self.$field),+
                }
            }

            /// The number of calls in all standings.
            pub fn total(&self) -> u64 {
                let mut sum = 0u64;
                $(sum = sum.saturating_add(self.$field);)+
                sum
            }

            /// Counts one call in `standing`.
            pub(crate) fn tally(&mut self, standing: Standing) {
                let counter = match standing {
                    $(Standing::$name => &mut self.$field),+
                };
                increment(counter);
            }
        }
    };
}

standings! {
    /// Both paths observed the call and nothing was found.
    Agrees => agrees,
    /// Both paths observed the call and what was found only tells something
    /// about it (every finding is a [`Bearing::Note`]).
    AgreesMarked => agrees_marked,
    /// Only the event path observed the call, its kind is one the adapter lists
    /// as not written in the record, and no finding points to a disagreement.
    /// The record cannot be missing a call it does not carry (ADR-55).
    OutsideRecord => outside_record,
    /// Only the event path observed the call, its kind is not one listed as
    /// outside the record (an unlisted kind and a kind not stated included), and
    /// no finding points to a disagreement.
    MissingFromRecord => missing_from_record,
    /// Only the transcript path observed the call, and no finding points to a
    /// disagreement.
    MissingFromEvents => missing_from_events,
    /// A finding points to a disagreement, whichever paths observed the call.
    Disagrees => disagrees,
}

impl Standing {
    /// What a call in this standing answers.
    pub fn verdict(self) -> Verdict {
        match self {
            Standing::Agrees | Standing::AgreesMarked | Standing::OutsideRecord => Verdict::Agree,
            Standing::MissingFromRecord | Standing::MissingFromEvents | Standing::Disagrees => {
                Verdict::Disagree
            }
        }
    }

    /// Whether a call in this standing is one the range lists apart as noted:
    /// its answer is yes, and there is something to tell about it.
    pub fn is_noted(self) -> bool {
        match self {
            Standing::AgreesMarked | Standing::OutsideRecord => true,
            Standing::Agrees
            | Standing::MissingFromRecord
            | Standing::MissingFromEvents
            | Standing::Disagrees => false,
        }
    }

    /// Whether both paths can be asked about a call in this standing, so that
    /// it is in the denominator of the share of calls that agree. A call
    /// outside the record is not: the record does not carry it.
    pub fn is_comparable(self) -> bool {
        match self {
            Standing::Agrees
            | Standing::AgreesMarked
            | Standing::MissingFromRecord
            | Standing::MissingFromEvents
            | Standing::Disagrees => true,
            Standing::OutsideRecord => false,
        }
    }
}

/// Adds one to a count of what the domain counts: calls, and what the rules
/// over commit sightings count.
///
/// The count is of things held in memory, so it cannot reach `u64::MAX`;
/// saturating keeps the function total without a panic path.
pub(crate) fn increment(counter: &mut u64) {
    *counter = counter.saturating_add(1);
}

/// One call: what the observations of one request id add up to.
///
/// It is the unit that is counted (TERM-1) and it is not a fact. Its
/// `findings` and `observed_by` say what its values rest on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    request_id: RequestId,
    observed_by: ObservedBy,
    kind: CallKind,
    tokens: Measured<TokenCounts>,
    cache_write_split: Measured<CacheWriteSplit>,
    session: SessionId,
    run: RunRef,
    model: ModelId,
    prompt: Measured<PromptId>,
    occurred_at: Measured<Timestamp>,
    reported_cost: Measured<ReportedCost>,
    findings: Findings,
}

impl Call {
    /// The request id that makes these observations one call.
    pub fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    /// Which paths observed the call.
    pub fn observed_by(&self) -> ObservedBy {
        self.observed_by
    }

    /// The kind of the call: its event's, or [`CallKind::NoEvent`] when no event
    /// observed it.
    pub fn kind(&self) -> &CallKind {
        &self.kind
    }

    /// The call's tokens, from one observation (ADR-41), or absent.
    pub fn tokens(&self) -> &Measured<TokenCounts> {
        &self.tokens
    }

    /// The cache-write split, from the same observation as the tokens.
    pub fn cache_write_split(&self) -> &Measured<CacheWriteSplit> {
        &self.cache_write_split
    }

    /// The session of the call.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// Where the call's run sits in its session (REQ-3, REQ-8).
    ///
    /// This is the place only: the main run of every session is the same
    /// [`RunRef::Main`]. [`Call::in_run`] says which run it is.
    pub fn run(&self) -> &RunRef {
        &self.run
    }

    /// The [`Run`] the call belongs to, built from its session and its place.
    ///
    /// [`Calls::of_run`] keeps calls apart by it.
    pub fn in_run(&self) -> Run {
        Run::new(self.session.clone(), self.run.clone())
    }

    /// The model the call used.
    pub fn model(&self) -> &ModelId {
        &self.model
    }

    /// The prompt the call answered, absent when no observation carries it
    /// (REQ-8).
    pub fn prompt(&self) -> &Measured<PromptId> {
        &self.prompt
    }

    /// When the call happened, absent when no observation carries it.
    pub fn occurred_at(&self) -> &Measured<Timestamp> {
        &self.occurred_at
    }

    /// The cost the provider reported (REQ-6).
    pub fn reported_cost(&self) -> &Measured<ReportedCost> {
        &self.reported_cost
    }

    /// What was found about the call.
    pub fn findings(&self) -> &Findings {
        &self.findings
    }

    /// Where the call stands between the two paths (REQ-30).
    ///
    /// This is the one place that says whether the paths agree about a call;
    /// [`Standing::verdict`] turns the answer into agree or disagree. The rules,
    /// the first that holds:
    ///
    /// 1. A finding whose bearing is [`Bearing::Disagreement`]: `Disagrees`,
    ///    whichever paths observed the call and whatever its kind.
    /// 2. Both paths, no finding: `Agrees`. A call both paths observed is
    ///    compared whatever its kind.
    /// 3. Both paths, only notes: `AgreesMarked`.
    /// 4. The event path only, of a kind listed as outside the record
    ///    ([`CallKind::is_outside_record`]), notes allowed: `OutsideRecord`.
    /// 5. The event path only, of any other kind: `MissingFromRecord`.
    /// 6. The transcript path only: `MissingFromEvents`.
    pub fn standing(&self) -> Standing {
        if self.findings.has_disagreement() {
            return Standing::Disagrees;
        }
        match (self.observed_by, self.findings.is_empty()) {
            (ObservedBy::Both, true) => Standing::Agrees,
            (ObservedBy::Both, false) => Standing::AgreesMarked,
            (ObservedBy::EventOnly, _) if self.kind.is_outside_record() => Standing::OutsideRecord,
            (ObservedBy::EventOnly, _) => Standing::MissingFromRecord,
            (ObservedBy::TranscriptOnly, _) => Standing::MissingFromEvents,
        }
    }
}

#[cfg(test)]
impl Call {
    /// The call with these findings in place of its own, so that a test can give
    /// a call a finding its values do not earn, or take one away.
    pub(crate) fn with_findings(mut self, findings: Vec<Finding>) -> Call {
        self.findings = Findings(findings);
        self
    }
}

/// Why calls cannot be built from the observations given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallsError {
    /// Two observations in the input have this key.
    #[error("two observations have the same key: {0:?}")]
    DuplicateKey(ObservationKey),
    /// A request id has more transcript observations than a 32-bit count holds.
    #[error("too many transcript observations for one request id: {0:?}")]
    TooManyObservations(RequestId),
}

/// The calls of a range, in request id order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calls(Vec<Call>);

/// An observation as the ledger holds it, with what is known of its kind.
///
/// An event observation comes with the kind its event says, which the caller
/// reads with the function given to [`Received::new`]. A transcript observation
/// comes with none, and the function is not called for it: there is no value
/// that puts a kind on a transcript observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received(Arrival);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Arrival {
    Event {
        observation: Observation,
        kind: EventKind,
    },
    Transcript(Observation),
}

impl Received {
    /// Pairs `observation` with its kind when it is an event observation, as
    /// `kind_of` reads it from the event's fact. `kind_of` is not called for a
    /// transcript observation.
    pub fn new(observation: Observation, kind_of: impl FnOnce(&Fact) -> EventKind) -> Self {
        match observation.key().path() {
            SourcePath::Event => {
                let kind = kind_of(observation.fact());
                Self(Arrival::Event { observation, kind })
            }
            SourcePath::Transcript => Self(Arrival::Transcript(observation)),
        }
    }

    /// The observation.
    pub fn observation(&self) -> &Observation {
        match &self.0 {
            Arrival::Event { observation, .. } | Arrival::Transcript(observation) => observation,
        }
    }

    fn into_parts(self) -> (Observation, Option<EventKind>) {
        match self.0 {
            Arrival::Event { observation, kind } => (observation, Some(kind)),
            Arrival::Transcript(observation) => (observation, None),
        }
    }
}

/// The observations of one request id, held in canonical key order.
///
/// The order is decided here and nowhere else: `first` is the observation
/// with the smallest canonical key, and `others` follow in canonical order. The
/// kind is the one an event observation came with, and [`CallKind::NoEvent`]
/// while there is none.
struct Group {
    first_canonical: String,
    first: Observation,
    others: BTreeMap<String, Observation>,
    kind: CallKind,
}

impl Group {
    fn new(observation: Observation, kind: Option<EventKind>) -> Self {
        Self {
            first_canonical: observation.key().canonical(),
            first: observation,
            others: BTreeMap::new(),
            kind: kind.map_or(CallKind::NoEvent, CallKind::Event),
        }
    }

    /// Adds an observation whose key is not yet in the group.
    fn insert(&mut self, observation: Observation, kind: Option<EventKind>) {
        let mut canonical = observation.key().canonical();
        let mut observation = observation;
        if canonical < self.first_canonical {
            std::mem::swap(&mut canonical, &mut self.first_canonical);
            std::mem::swap(&mut observation, &mut self.first);
        }
        self.others.insert(canonical, observation);
        if let Some(kind) = kind {
            self.kind = CallKind::Event(kind);
        }
    }
}

impl Calls {
    /// Builds the calls of `stored`, the observations a ledger keeps, one per
    /// key, each with its kind when it is an event observation, with
    /// `set_apart`, the observations it received for a key that was taken and
    /// kept apart, whole: one call per request id (REQ-2, ADR-40).
    ///
    /// This is the one place that decides which observations are one call,
    /// where each field comes from, which transcript observations are one
    /// response written in several sessions and which figure needs a mark. The
    /// kind of a call is that of its event observation. A set-apart observation
    /// whose key no stored observation has is not part of any call and is
    /// ignored, and it comes with no kind. The order of `set_apart` changes
    /// nothing.
    pub fn from_evidence(
        stored: impl IntoIterator<Item = Received>,
        set_apart: impl IntoIterator<Item = Observation>,
    ) -> Result<Calls, CallsError> {
        let mut seen = BTreeSet::new();
        let mut groups: BTreeMap<RequestId, Group> = BTreeMap::new();
        for received in stored {
            let (observation, kind) = received.into_parts();
            if !seen.insert(observation.key().clone()) {
                return Err(CallsError::DuplicateKey(observation.key().clone()));
            }
            match groups.entry(observation.key().request_id().clone()) {
                Entry::Vacant(slot) => {
                    slot.insert(Group::new(observation, kind));
                }
                Entry::Occupied(mut slot) => slot.get_mut().insert(observation, kind),
            }
        }
        let mut apart: BTreeMap<RequestId, Vec<Observation>> = BTreeMap::new();
        for observation in set_apart {
            if seen.contains(observation.key()) {
                apart
                    .entry(observation.key().request_id().clone())
                    .or_default()
                    .push(observation);
            }
        }
        let calls = groups
            .into_iter()
            .map(|(request_id, group)| {
                let set_apart = apart.remove(&request_id).unwrap_or_default();
                build_call(request_id, group, set_apart)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Calls(calls))
    }

    /// The calls whose session is `session` (ADR-57).
    ///
    /// The session of a call is the one the call takes when it is put together,
    /// the event's when there is an event: not the session of every observation
    /// the call rests on. A call is therefore in the range of one session only,
    /// and the same call, with the same marks, is in the whole and in its
    /// session's range.
    pub fn of_session(self, session: &SessionId) -> Calls {
        Calls(
            self.0
                .into_iter()
                .filter(|call| call.session() == session)
                .collect(),
        )
    }

    /// The calls, in request id order.
    pub fn iter(&self) -> impl Iterator<Item = &Call> {
        self.0.iter()
    }

    /// How many calls there are.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no calls.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many calls hold no prompt id.
    pub fn without_prompt(&self) -> u64 {
        let mut number = 0;
        for call in self.iter() {
            if matches!(call.prompt(), Measured::Absent(_)) {
                increment(&mut number);
            }
        }
        number
    }

    /// The calls that ran in exactly `run`: the same session and the same
    /// place in it.
    ///
    /// Calls of the runs that run started (children, grandchildren) are not
    /// included, and neither are calls of the same place in another session
    /// (REQ-3, REQ-8).
    pub fn of_run<'a>(&'a self, run: &'a Run) -> impl Iterator<Item = &'a Call> {
        self.0
            .iter()
            .filter(move |call| call.session() == run.session() && call.run() == run.place())
    }
}

/// Whether two facts are one response written in two records of a session: they
/// differ in nothing but the session and the prompt.
///
/// What differs is `Fact::compare`'s to say; this only reads its answer. The
/// relation is an equivalence (it is equality of the fields it leaves out), so
/// comparing with one member of a class is comparing with all.
fn is_copy(left: &Fact, right: &Fact) -> bool {
    match left.compare(right) {
        Comparison::Same => true,
        Comparison::Differs(fields) => fields
            .as_slice()
            .iter()
            .all(|field| matches!(field, FactField::Session | FactField::Prompt)),
    }
}

/// Whether two facts differ in `field`, as `Fact::compare` says: the one
/// judgement of which fields differ.
fn differs_in(left: &Fact, right: &Fact, field: FactField) -> bool {
    match left.compare(right) {
        Comparison::Same => false,
        Comparison::Differs(fields) => fields.as_slice().contains(&field),
    }
}

/// The fields of a call in which `source` differs from any of `others`, as
/// `Fact::compare` names them, in the order of [`CallField`]. The time and the
/// other fields are not the paths' to disagree about (ADR-51).
fn call_fields_that_differ(source: &Fact, others: &[&Observation]) -> Vec<CallField> {
    let mut found = BTreeSet::new();
    for other in others {
        if let Comparison::Differs(fields) = source.compare(other.fact()) {
            for field in fields.as_slice() {
                match field {
                    FactField::Session => found.insert(CallField::Session),
                    FactField::Run => found.insert(CallField::Run),
                    FactField::Model => found.insert(CallField::Model),
                    _ => false,
                };
            }
        }
    }
    found.into_iter().collect()
}

/// The observations set apart for one call, with those that are the same as
/// another of them taken once, in the order of their ids.
///
/// Importing one record again sets apart another observation that is the same
/// as the earlier one; it is no new difference.
fn distinct(mut set_apart: Vec<Observation>) -> Vec<Observation> {
    set_apart.sort_by_key(|observation| *observation.id());
    let mut kept: Vec<Observation> = Vec::new();
    for observation in set_apart {
        let repeated = kept
            .iter()
            .any(|other| other.fact().compare(observation.fact()) == Comparison::Same);
        if !repeated {
            kept.push(observation);
        }
    }
    kept
}

/// The transcript observations of one call, stored and set apart, split into
/// the classes of "one response".
///
/// It is the one place that decides which of them are copies of each other, who
/// the origin is, and which one stands for a class.
struct CopySet<'a> {
    classes: Vec<CopyClass<'a>>,
}

/// Transcript observations that differ in nothing but the session and the
/// prompt. When a stored observation is a member it is the first, and there is
/// at most one, since the key is part of what the members share.
struct CopyClass<'a> {
    members: Vec<&'a Observation>,
    holds_stored: bool,
}

impl<'a> CopyClass<'a> {
    fn accepts(&self, observation: &Observation) -> bool {
        self.members
            .first()
            .is_some_and(|leader| is_copy(leader.fact(), observation.fact()))
    }

    fn sessions(&self) -> BTreeSet<&'a SessionId> {
        self.members
            .iter()
            .map(|member| member.fact().session())
            .collect()
    }

    /// Whether two members name one session and are not the same: a session's
    /// record does not write one response with two prompts, and nothing says
    /// which is right.
    fn disagrees_within_a_session(&self) -> bool {
        self.members.iter().enumerate().any(|(position, left)| {
            self.members
                .iter()
                .skip(position.saturating_add(1))
                .any(|right| {
                    left.fact().session() == right.fact().session()
                        && left.fact().compare(right.fact()) != Comparison::Same
                })
        })
    }

    /// The member written in the event's session, where the response came from.
    fn origin(&self, event_session: &SessionId) -> Option<&'a Observation> {
        self.members
            .iter()
            .copied()
            .find(|member| member.fact().session() == event_session)
    }

    /// The member that stands for the class: the origin, and without one the
    /// stored observation. It never depends on the order of receipt.
    fn representative(&self, event_session: Option<&SessionId>) -> Option<&'a Observation> {
        event_session
            .and_then(|session| self.origin(session))
            .or_else(|| self.members.first().copied())
    }
}

impl<'a> CopySet<'a> {
    /// Splits `stored` and `set_apart`, transcript observations all, into
    /// classes. A stored observation starts a class of its own, since stored
    /// observations have different keys.
    fn of(stored: &[&'a Observation], set_apart: &[&'a Observation]) -> Self {
        let mut classes: Vec<CopyClass<'a>> = Vec::new();
        let received = stored
            .iter()
            .map(|observation| (*observation, true))
            .chain(set_apart.iter().map(|observation| (*observation, false)));
        for (observation, is_stored) in received {
            let found = classes.iter().position(|class| class.accepts(observation));
            match found.and_then(|position| classes.get_mut(position)) {
                Some(class) => {
                    class.members.push(observation);
                    class.holds_stored |= is_stored;
                }
                None => classes.push(CopyClass {
                    members: vec![observation],
                    holds_stored: is_stored,
                }),
            }
        }
        Self { classes }
    }

    /// The classes that hold a stored observation: the ones the call rests on.
    fn stored_classes(&self) -> impl Iterator<Item = &CopyClass<'a>> {
        self.classes.iter().filter(|class| class.holds_stored)
    }

    /// The observations compared with the call's source for a difference of
    /// session, run or model: one for each class of stored observations.
    fn representatives(&self, event_session: Option<&SessionId>) -> Vec<&'a Observation> {
        self.stored_classes()
            .filter_map(|class| class.representative(event_session))
            .collect()
    }

    /// Whether a different observation was set apart that is not a copy: a
    /// class with no stored observation, or two different members in one
    /// session.
    fn holds_a_difference(&self) -> bool {
        self.classes
            .iter()
            .any(|class| !class.holds_stored || class.disagrees_within_a_session())
    }

    /// The mark for a response written in several sessions, or `None` when no
    /// class of stored observations spans more than one.
    ///
    /// The other sessions are those of the members besides `call_session`. The
    /// mark says which way the response was copied only when the call has an
    /// event and every such class has a member in the event's session.
    fn same_response(
        &self,
        event_session: Option<&SessionId>,
        call_session: &SessionId,
    ) -> Option<SameResponse> {
        let mut others: BTreeSet<SessionId> = BTreeSet::new();
        let mut spanning = false;
        let mut every_origin_known = event_session.is_some();
        for class in self.stored_classes() {
            let sessions = class.sessions();
            if sessions.len() < 2 {
                continue;
            }
            spanning = true;
            every_origin_known &=
                event_session.is_some_and(|session| class.origin(session).is_some());
            others.extend(
                sessions
                    .into_iter()
                    .filter(|session| *session != call_session)
                    .cloned(),
            );
        }
        if !spanning {
            return None;
        }
        let others = NonEmpty::new(others.into_iter().collect())?;
        Some(if every_origin_known {
            SameResponse::CopiedInto(others)
        } else {
            SameResponse::AlsoIn(others)
        })
    }
}

/// Builds one call from the stored observations of its request id and those set
/// apart for it.
fn build_call(
    request_id: RequestId,
    group: Group,
    set_apart: Vec<Observation>,
) -> Result<Call, CallsError> {
    // The group is already in canonical order (see `Group::insert`). The
    // canonical form of an event key sorts before any transcript key, so
    // the first observation is the event's when there is one, and the first
    // transcript's otherwise.
    let source = &group.first;
    let kind = group.kind.clone();
    let all: Vec<&Observation> = std::iter::once(&group.first)
        .chain(group.others.values())
        .collect();
    let event = all
        .iter()
        .copied()
        .find(|observation| observation.key().path() == SourcePath::Event);
    let transcripts: Vec<&Observation> = all
        .iter()
        .copied()
        .filter(|observation| observation.key().path() == SourcePath::Transcript)
        .collect();
    // What was set apart takes no part in the values of the call, in the
    // number of its transcript observations or in whether they are ambiguous:
    // it is read for copies and for differences only.
    let set_apart = distinct(set_apart);
    let (apart_events, apart_transcripts): (Vec<&Observation>, Vec<&Observation>) = set_apart
        .iter()
        .partition(|observation| observation.key().path() == SourcePath::Event);
    let copies = CopySet::of(&transcripts, &apart_transcripts);
    let event_session = event.map(|observation| observation.fact().session());

    let observed_by = match (event.is_some(), transcripts.is_empty()) {
        (true, false) => ObservedBy::Both,
        (true, true) => ObservedBy::EventOnly,
        (false, _) => ObservedBy::TranscriptOnly,
    };

    // The tokens and the split are taken together from one observation.
    let ambiguous = event.is_none()
        && all.iter().any(|other| {
            source.fact().tokens().diff(other.fact().tokens()).is_some()
                || differs_in(source.fact(), other.fact(), FactField::CacheWriteSplit)
        });
    let (tokens, cache_write_split) = if ambiguous {
        (
            Measured::Absent(AbsentReason::AmbiguousTranscript),
            Measured::Absent(AbsentReason::AmbiguousTranscript),
        )
    } else {
        (
            Measured::Present(*source.fact().tokens()),
            source.fact().cache_write_split().clone(),
        )
    };

    let reported_cost = match event {
        Some(observation) => observation.fact().reported_cost().clone(),
        None => Measured::Absent(AbsentReason::NotCarried),
    };

    let mut findings = Vec::new();
    if let Some(event) = event {
        // The first transcript, in canonical order, whose tokens differ.
        let token_diff = transcripts
            .iter()
            .find_map(|transcript| event.fact().tokens().diff(transcript.fact().tokens()));
        if let Some(diff) = token_diff {
            findings.push(Finding::TokensDiffer(diff));
        }
        // The first transcript, in canonical order, whose split differs. An
        // absent split on either side is the path not carrying it, not a
        // difference.
        if let Measured::Present(event_split) = event.fact().cache_write_split() {
            let split_diff = transcripts.iter().find_map(|transcript| {
                match transcript.fact().cache_write_split() {
                    Measured::Present(split)
                        if differs_in(
                            event.fact(),
                            transcript.fact(),
                            FactField::CacheWriteSplit,
                        ) =>
                    {
                        Some(*split)
                    }
                    _ => None,
                }
            });
            if let Some(transcript) = split_diff {
                findings.push(Finding::SplitDiffers {
                    event: *event_split,
                    transcript,
                });
            }
        }
    }
    if transcripts.len() >= 2 {
        let count = u32::try_from(transcripts.len())
            .map_err(|_| CallsError::TooManyObservations(request_id.clone()))?;
        findings.push(Finding::SeveralTranscriptObservations(count));
    }
    // What the call's source is compared with: the event, and the one
    // observation that stands for each class of transcript observations.
    // A copy that is not the representative is not compared: that it names
    // another session is the mark `Copied`, not a difference between paths.
    let compared: Vec<&Observation> = event
        .into_iter()
        .chain(copies.representatives(event_session))
        .collect();
    if let Some(fields) = NonEmpty::new(call_fields_that_differ(source.fact(), &compared)) {
        findings.push(Finding::FieldsDiffer(fields));
    }
    // A split that does not add up to the cache-write count. A sum too
    // large for a `u64` cannot equal a `u64` count, so it is a mismatch too.
    if let (Measured::Present(counts), Measured::Present(split)) = (&tokens, &cache_write_split) {
        let mismatch = match split.sum() {
            Ok(sum) => sum != counts.cache_write(),
            Err(TokenError::Overflow) => true,
        };
        if mismatch {
            findings.push(Finding::SplitMismatch);
        }
    }
    // A different event observation, or a different transcript observation that
    // is not a copy of what the call rests on. What the observations
    // of a copy differ in is not a difference (ADR-56).
    let event_differs = event.is_some_and(|stored| {
        apart_events
            .iter()
            .any(|other| stored.fact().compare(other.fact()) != Comparison::Same)
    });
    if event_differs || copies.holds_a_difference() {
        findings.push(Finding::DifferingReceived);
    }
    if let Some(same) = copies.same_response(event_session, source.fact().session()) {
        findings.push(Finding::Copied(same));
    }

    Ok(Call {
        request_id,
        observed_by,
        kind,
        tokens,
        cache_write_split,
        session: source.fact().session().clone(),
        run: source.fact().run().clone(),
        model: source.fact().model().clone(),
        prompt: source.fact().prompt().clone(),
        occurred_at: source.fact().occurred_at().clone(),
        reported_cost,
        findings: Findings(findings),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::kind::KindLabel;
    use crate::domain::observation::fixtures::{FactSpec, agent, request};

    /// Builds calls from specs, numbering the observations from 1 in order.
    fn calls_of(specs: &[FactSpec]) -> Calls {
        calls_with(specs, &[])
    }

    /// Builds calls from the stored `specs`, numbered from 1, and the
    /// `set_apart` specs, numbered from 1000 in the order given.
    fn calls_with(specs: &[FactSpec], set_apart: &[FactSpec]) -> Calls {
        calls_with_ids(specs, set_apart, 1000)
    }

    /// An observation as received, its event not stating a kind.
    fn received(observation: Observation) -> Received {
        Received::new(observation, |_| EventKind::NotStated)
    }

    /// As [`calls_with`], numbering the set-apart observations from `first`.
    fn calls_with_ids(specs: &[FactSpec], set_apart: &[FactSpec], first: u128) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| received(spec.observation(n)));
        let apart = set_apart
            .iter()
            .zip(first..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_evidence(stored, apart).expect("no duplicate key")
    }

    /// The calls of `specs`, numbered from 1, where the event observations say
    /// the kind `kind`.
    fn calls_of_kind(specs: &[FactSpec], kind: &EventKind) -> Calls {
        let stored = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| Received::new(spec.observation(n), |_| kind.clone()));
        Calls::from_evidence(stored, Vec::new()).expect("no duplicate key")
    }

    fn only_call_of_kind(specs: &[FactSpec], kind: &EventKind) -> Call {
        let calls = calls_of_kind(specs, kind);
        assert_eq!(calls.len(), 1);
        calls.iter().next().expect("one call").clone()
    }

    fn unrecorded() -> EventKind {
        EventKind::Unrecorded(KindLabel::new("upkeep"))
    }

    fn unlisted() -> EventKind {
        EventKind::Unlisted(KindLabel::new("other"))
    }

    fn only_call(specs: &[FactSpec]) -> Call {
        let calls = calls_of(specs);
        assert_eq!(calls.len(), 1);
        calls.iter().next().expect("one call").clone()
    }

    fn prompt_id(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid prompt id")
    }

    fn findings_of(call: &Call) -> Vec<Finding> {
        call.findings().iter().cloned().collect()
    }

    // ---- one call per request id ----------------------------------------

    #[test]
    fn call_count_is_the_number_of_request_ids_whatever_the_number_of_observations() {
        let calls = calls_of(&[
            FactSpec::event("r1"),
            FactSpec::transcript("m1", "r1"),
            FactSpec::transcript("m2", "r1"),
            FactSpec::transcript("m3", "r2"),
            FactSpec::event("r3"),
        ]);
        assert_eq!(calls.len(), 3);
        let ids: Vec<&str> = calls.iter().map(|c| c.request_id().as_str()).collect();
        assert_eq!(ids, ["r1", "r2", "r3"]);
    }

    #[test]
    fn calls_come_in_request_id_order_whatever_the_input_order() {
        let calls = calls_of(&[
            FactSpec::event("r3"),
            FactSpec::event("r1"),
            FactSpec::event("r2"),
        ]);
        let ids: Vec<&str> = calls.iter().map(|c| c.request_id().as_str()).collect();
        assert_eq!(ids, ["r1", "r2", "r3"]);
    }

    #[test]
    fn no_observations_give_no_calls() {
        let calls = calls_of(&[]);
        assert_eq!(calls.len(), 0);
        assert!(calls.is_empty());
    }

    #[test]
    fn two_observations_with_one_key_are_a_duplicate_key_error() {
        let spec = FactSpec::event("r1");
        let result = Calls::from_evidence(
            [received(spec.observation(1)), received(spec.observation(2))],
            Vec::new(),
        );
        assert_eq!(
            result,
            Err(CallsError::DuplicateKey(ObservationKey::Event(request(
                "r1"
            ))))
        );
    }

    #[test]
    fn the_same_message_under_two_request_ids_is_not_a_duplicate() {
        let calls = calls_of(&[
            FactSpec::transcript("m1", "r1"),
            FactSpec::transcript("m1", "r2"),
        ]);
        assert_eq!(calls.len(), 2);
    }

    // ---- where tokens and split come from -------------------------------

    #[test]
    fn event_only_call_takes_tokens_and_split_from_the_event() {
        let call = only_call(&[FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 1)]);
        assert_eq!(call.observed_by(), ObservedBy::EventOnly);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(1, 1))
        );
    }

    #[test]
    fn one_transcript_alone_gives_its_tokens_and_split() {
        let call = only_call(&[FactSpec::transcript("m1", "r1")
            .tokens(7, 6, 5, 4)
            .split(3, 1)]);
        assert_eq!(call.observed_by(), ObservedBy::TranscriptOnly);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(7, 6, 5, 4))
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(3, 1))
        );
    }

    #[test]
    fn both_paths_use_the_events_values_and_never_their_sum() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1")
                .tokens(100, 50, 30, 20)
                .split(10, 10),
            FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 1),
        ]);
        assert_eq!(call.observed_by(), ObservedBy::Both);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(1, 1))
        );
    }

    #[test]
    fn split_comes_with_the_events_tokens_even_when_the_event_has_none() {
        let call = only_call(&[
            FactSpec::event("r1").no_split(),
            FactSpec::transcript("m1", "r1").split(1, 1),
        ]);
        assert_eq!(
            call.cache_write_split(),
            &Measured::Absent(AbsentReason::NotCarried)
        );
    }

    // ---- the paths differ in tokens or split ----------------------------

    #[test]
    fn differing_tokens_use_the_event_and_the_finding_holds_both_values() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(11, 5, 3, 2),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        let found = findings_of(&call);
        assert_eq!(found.len(), 1);
        match &found[0] {
            Finding::TokensDiffer(diff) => {
                assert_eq!(diff.event(), &TokenCounts::new(10, 5, 3, 2));
                assert_eq!(diff.transcript(), &TokenCounts::new(11, 5, 3, 2));
            }
            other => panic!("expected TokensDiffer, got {other:?}"),
        }
    }

    #[test]
    fn equal_tokens_on_both_paths_have_no_tokens_differ_finding() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(10, 5, 3, 2),
        ]);
        assert!(!call.findings().has(FindingKind::TokensDiffer));
    }

    #[test]
    fn with_several_differing_transcripts_the_first_in_canonical_order_is_the_difference() {
        // "m1" sorts before "m2" in canonical order, though it is given last.
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m2", "r1").tokens(22, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(11, 5, 3, 2),
        ]);
        let diff = call
            .findings()
            .iter()
            .find_map(|f| match f {
                Finding::TokensDiffer(diff) => Some(*diff),
                _ => None,
            })
            .expect("tokens differ");
        assert_eq!(diff.transcript(), &TokenCounts::new(11, 5, 3, 2));
    }

    #[test]
    fn prefix_message_ids_are_ordered_by_the_canonical_text() {
        // "m" sorts before "m1" in canonical order, whatever the input order.
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(22, 5, 3, 2),
            FactSpec::transcript("m", "r1").tokens(11, 5, 3, 2),
        ]);
        let diff = call
            .findings()
            .iter()
            .find_map(|f| match f {
                Finding::TokensDiffer(diff) => Some(*diff),
                _ => None,
            })
            .expect("tokens differ");
        assert_eq!(diff.transcript(), &TokenCounts::new(11, 5, 3, 2));
    }

    #[test]
    fn equal_tokens_with_different_splits_give_split_differs_with_both_values() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 1),
            FactSpec::transcript("m1", "r1")
                .tokens(10, 5, 3, 2)
                .split(2, 0),
        ]);
        assert_eq!(
            findings_of(&call),
            vec![Finding::SplitDiffers {
                event: CacheWriteSplit::new(1, 1),
                transcript: CacheWriteSplit::new(2, 0),
            }]
        );
        assert_eq!(call.standing(), Standing::Disagrees);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(1, 1))
        );
    }

    #[test]
    fn differing_tokens_and_differing_splits_are_both_found() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 1),
            FactSpec::transcript("m1", "r1")
                .tokens(11, 5, 3, 2)
                .split(2, 0),
        ]);
        assert!(call.findings().has(FindingKind::TokensDiffer));
        assert!(call.findings().has(FindingKind::SplitDiffers));
    }

    #[test]
    fn a_split_absent_on_either_side_is_not_a_split_difference() {
        let event_without = only_call(&[
            FactSpec::event("r1").no_split(),
            FactSpec::transcript("m1", "r1").split(1, 1),
        ]);
        assert!(!event_without.findings().has(FindingKind::SplitDiffers));
        let transcript_without = only_call(&[
            FactSpec::event("r1").split(1, 1),
            FactSpec::transcript("m1", "r1").no_split(),
        ]);
        assert!(!transcript_without.findings().has(FindingKind::SplitDiffers));
        assert_eq!(transcript_without.standing(), Standing::Agrees);
    }

    #[test]
    fn with_several_transcripts_the_first_differing_split_in_canonical_order_is_named() {
        let call = only_call(&[
            FactSpec::event("r1").split(1, 1),
            FactSpec::transcript("m2", "r1").split(0, 2),
            FactSpec::transcript("m1", "r1").split(2, 0),
        ]);
        assert_eq!(
            call.findings().iter().find_map(|f| match f {
                Finding::SplitDiffers { transcript, .. } => Some(*transcript),
                _ => None,
            }),
            Some(CacheWriteSplit::new(2, 0))
        );
    }

    #[test]
    fn a_transcript_equal_to_the_event_is_skipped_when_finding_the_difference() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m2", "r1").tokens(99, 5, 3, 2),
        ]);
        let diff = call
            .findings()
            .iter()
            .find_map(|f| match f {
                Finding::TokensDiffer(diff) => Some(*diff),
                _ => None,
            })
            .expect("tokens differ");
        assert_eq!(diff.transcript(), &TokenCounts::new(99, 5, 3, 2));
    }

    // ---- several transcript observations --------------------------------

    #[test]
    fn several_equal_transcripts_without_an_event_use_their_value_and_are_reported() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1")
                .tokens(7, 6, 5, 4)
                .split(2, 2),
            FactSpec::transcript("m2", "r1")
                .tokens(7, 6, 5, 4)
                .split(2, 2),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(7, 6, 5, 4))
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(2, 2))
        );
        assert_eq!(
            findings_of(&call),
            vec![Finding::SeveralTranscriptObservations(2)]
        );
    }

    #[test]
    fn several_transcripts_with_different_tokens_and_no_event_are_ambiguous() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1").tokens(7, 6, 5, 4),
            FactSpec::transcript("m2", "r1").tokens(8, 6, 5, 4),
            FactSpec::transcript("m3", "r1").tokens(7, 6, 5, 4),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Absent(AbsentReason::AmbiguousTranscript)
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Absent(AbsentReason::AmbiguousTranscript)
        );
        assert_eq!(
            findings_of(&call),
            vec![Finding::SeveralTranscriptObservations(3)]
        );
    }

    #[test]
    fn several_transcripts_with_equal_tokens_but_different_splits_make_both_absent() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1")
                .tokens(7, 6, 5, 4)
                .split(2, 2),
            FactSpec::transcript("m2", "r1")
                .tokens(7, 6, 5, 4)
                .split(3, 1),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Absent(AbsentReason::AmbiguousTranscript)
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Absent(AbsentReason::AmbiguousTranscript)
        );
    }

    #[test]
    fn a_split_present_in_one_transcript_and_absent_in_another_is_ambiguous() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1").split(2, 2),
            FactSpec::transcript("m2", "r1").no_split(),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Absent(AbsentReason::AmbiguousTranscript)
        );
    }

    #[test]
    fn several_transcripts_with_an_event_use_the_events_values_and_are_reported() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m2", "r1").tokens(10, 5, 3, 2),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        assert_eq!(
            findings_of(&call),
            vec![Finding::SeveralTranscriptObservations(2)]
        );
    }

    #[test]
    fn an_event_with_several_differing_transcripts_is_not_ambiguous() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2),
            FactSpec::transcript("m1", "r1").tokens(11, 5, 3, 2),
            FactSpec::transcript("m2", "r1").tokens(12, 5, 3, 2),
        ]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        assert!(call.findings().has(FindingKind::TokensDiffer));
        assert!(
            call.findings()
                .has(FindingKind::SeveralTranscriptObservations)
        );
    }

    #[test]
    fn a_single_transcript_has_no_several_transcripts_finding() {
        let call = only_call(&[FactSpec::transcript("m1", "r1")]);
        assert!(
            !call
                .findings()
                .has(FindingKind::SeveralTranscriptObservations)
        );
    }

    // ---- session, run, model, time, prompt, cost ------------------------

    #[test]
    fn with_an_event_every_field_comes_from_the_event() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1")
                .session("s-t")
                .model("m-t")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: crate::domain::observation::Parent::Main,
                })
                .at(5_000)
                .prompt("p-t"),
            FactSpec::event("r1")
                .session("s-e")
                .model("m-e")
                .at(9_000)
                .prompt("p-e"),
        ]);
        assert_eq!(call.session().as_str(), "s-e");
        assert_eq!(call.model().as_str(), "m-e");
        assert_eq!(call.run(), &RunRef::Main);
        assert_eq!(
            call.occurred_at(),
            &Measured::Present(Timestamp::from_unix_nanos(9_000))
        );
        assert_eq!(call.prompt(), &Measured::Present(prompt_id("p-e")));
    }

    #[test]
    fn without_an_event_every_field_comes_from_the_first_transcript_in_canonical_order() {
        // "m1" sorts first though it is given second.
        let call = only_call(&[
            FactSpec::transcript("m2", "r1")
                .session("s2")
                .model("model-2")
                .at(2_000)
                .prompt("p2"),
            FactSpec::transcript("m1", "r1")
                .session("s1")
                .model("model-1")
                .at(1_000)
                .prompt("p1"),
        ]);
        assert_eq!(call.session().as_str(), "s1");
        assert_eq!(call.model().as_str(), "model-1");
        assert_eq!(
            call.occurred_at(),
            &Measured::Present(Timestamp::from_unix_nanos(1_000))
        );
        assert_eq!(call.prompt(), &Measured::Present(prompt_id("p1")));
    }

    #[test]
    fn fields_differ_names_only_the_fields_that_differ() {
        let call = only_call(&[
            FactSpec::event("r1").session("s1").model("m1"),
            FactSpec::transcript("t1", "r1")
                .session("s1")
                .model("other"),
        ]);
        assert_eq!(
            findings_of(&call),
            vec![Finding::FieldsDiffer(
                NonEmpty::new(vec![CallField::Model]).expect("one field")
            )]
        );
    }

    #[test]
    fn fields_differ_names_session_run_and_model_in_that_order() {
        let call = only_call(&[
            FactSpec::event("r1"),
            FactSpec::transcript("t1", "r1")
                .session("other")
                .model("other")
                .run(RunRef::Agent {
                    id: agent("a"),
                    parent: crate::domain::observation::Parent::Main,
                }),
        ]);
        assert_eq!(
            findings_of(&call),
            vec![Finding::FieldsDiffer(
                NonEmpty::new(vec![CallField::Session, CallField::Run, CallField::Model])
                    .expect("three fields")
            )]
        );
    }

    #[test]
    fn transcripts_that_disagree_with_each_other_about_a_field_are_reported() {
        let call = only_call(&[
            FactSpec::transcript("m1", "r1").model("a"),
            FactSpec::transcript("m2", "r1").model("b"),
        ]);
        assert!(call.findings().has(FindingKind::FieldsDiffer));
    }

    #[test]
    fn prompt_and_time_that_differ_between_paths_are_not_a_finding() {
        let call = only_call(&[
            FactSpec::event("r1").at(1_000).prompt("p-e"),
            FactSpec::transcript("m1", "r1").at(2_000).prompt("p-t"),
        ]);
        assert!(call.findings().is_empty());
        assert_eq!(call.standing(), Standing::Agrees);
    }

    #[test]
    fn an_absent_prompt_stays_absent_and_does_not_fall_back_to_the_other_path() {
        let call = only_call(&[
            FactSpec::event("r1").no_prompt(),
            FactSpec::transcript("m1", "r1").prompt("p-t"),
        ]);
        assert_eq!(call.prompt(), &Measured::Absent(AbsentReason::NotCarried));
    }

    #[test]
    fn reported_cost_comes_from_the_event() {
        let call = only_call(&[
            FactSpec::event("r1").cost("0.25"),
            FactSpec::transcript("m1", "r1").cost("9.99"),
        ]);
        match call.reported_cost() {
            Measured::Present(cost) => assert_eq!(cost.amount().to_string(), "0.25"),
            Measured::Absent(reason) => panic!("expected a cost, got {reason:?}"),
        }
    }

    #[test]
    fn a_call_with_no_event_has_no_reported_cost_even_if_a_transcript_has_one() {
        let call = only_call(&[FactSpec::transcript("m1", "r1").cost("9.99")]);
        assert_eq!(
            call.reported_cost(),
            &Measured::Absent(AbsentReason::NotCarried)
        );
    }

    #[test]
    fn an_event_that_carries_no_cost_leaves_the_call_without_one() {
        let call = only_call(&[
            FactSpec::event("r1"),
            FactSpec::transcript("m1", "r1").cost("9.99"),
        ]);
        assert_eq!(
            call.reported_cost(),
            &Measured::Absent(AbsentReason::NotCarried)
        );
    }

    // ---- split mismatch -------------------------------------------------

    #[test]
    fn a_split_that_does_not_add_up_is_a_split_mismatch_and_the_values_are_kept() {
        let call = only_call(&[FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 2)]);
        assert_eq!(findings_of(&call), vec![Finding::SplitMismatch]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
        assert_eq!(
            call.cache_write_split(),
            &Measured::Present(CacheWriteSplit::new(1, 2))
        );
    }

    #[test]
    fn a_split_that_adds_up_has_no_finding() {
        let call = only_call(&[FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 1)]);
        assert!(!call.findings().has(FindingKind::SplitMismatch));
    }

    #[test]
    fn an_absent_split_is_not_a_mismatch() {
        let call = only_call(&[FactSpec::event("r1").tokens(10, 5, 3, 2).no_split()]);
        assert!(call.findings().is_empty());
    }

    #[test]
    fn a_split_whose_sum_overflows_is_a_mismatch() {
        let call = only_call(&[FactSpec::event("r1")
            .tokens(1, 1, 1, u64::MAX)
            .split(u64::MAX, 1)]);
        assert!(call.findings().has(FindingKind::SplitMismatch));
    }

    #[test]
    fn the_split_is_checked_against_the_events_count_not_the_transcripts() {
        // The event's split (1+1) matches the event's count (2). Checked
        // against the transcript's count (4) it would be a mismatch.
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2).split(1, 1),
            FactSpec::transcript("m1", "r1")
                .tokens(10, 5, 3, 4)
                .split(2, 2),
        ]);
        assert!(!call.findings().has(FindingKind::SplitMismatch));
        // Reversed: the event's split (2+2) does not match its count (2), though
        // it would match the transcript's count (4).
        let call = only_call(&[
            FactSpec::event("r1").tokens(10, 5, 3, 2).split(2, 2),
            FactSpec::transcript("m1", "r1")
                .tokens(10, 5, 3, 4)
                .split(2, 2),
        ]);
        assert!(call.findings().has(FindingKind::SplitMismatch));
    }

    // ---- a differing observation was received ---------------------------

    /// Calls of `stored` and `set_apart` that make one call, which is returned.
    fn only_call_with(stored: &[FactSpec], set_apart: &[FactSpec]) -> Call {
        let calls = calls_with(stored, set_apart);
        assert_eq!(calls.len(), 1);
        calls.iter().next().expect("one call").clone()
    }

    #[test]
    fn a_set_apart_event_that_is_not_the_same_marks_its_call_and_keeps_the_stored_values() {
        let call = only_call_with(
            &[
                FactSpec::event("r1").tokens(10, 5, 3, 2),
                FactSpec::transcript("m1", "r1").tokens(10, 5, 3, 2),
            ],
            &[FactSpec::event("r1").tokens(99, 5, 3, 2)],
        );
        assert_eq!(findings_of(&call), vec![Finding::DifferingReceived]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
    }

    #[test]
    fn a_set_apart_transcript_that_differs_in_more_than_session_and_prompt_marks_its_call() {
        let call = only_call_with(
            &[FactSpec::transcript("m1", "r1").tokens(10, 5, 3, 2)],
            &[FactSpec::transcript("m1", "r1").tokens(99, 5, 3, 2)],
        );
        assert_eq!(findings_of(&call), vec![Finding::DifferingReceived]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
    }

    #[test]
    fn a_set_apart_observation_whose_key_is_not_stored_is_not_part_of_any_call() {
        let specs = [
            FactSpec::event("r1"),
            FactSpec::transcript("m1", "r1"),
            FactSpec::event("r2"),
        ];
        let stray = [FactSpec::event("unknown"), FactSpec::transcript("m9", "r1")];
        assert_eq!(calls_with(&specs, &stray), calls_of(&specs));
    }

    #[test]
    fn calls_with_nothing_set_apart_are_not_marked() {
        let calls = calls_with(
            &[FactSpec::event("r1"), FactSpec::event("r2")],
            &[FactSpec::event("r1").tokens(99, 5, 3, 2)],
        );
        let marked: Vec<bool> = calls
            .iter()
            .map(|c| c.findings().has(FindingKind::DifferingReceived))
            .collect();
        assert_eq!(marked, [true, false]);
    }

    #[test]
    fn a_set_apart_observation_that_is_the_same_as_the_stored_one_is_no_difference() {
        let call = only_call_with(
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
            &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
        );
        assert!(call.findings().is_empty());
        assert_eq!(call.standing(), Standing::Agrees);
    }

    #[test]
    fn set_apart_observations_that_are_the_same_as_each_other_count_as_one() {
        // Importing a record again sets apart one more observation that is
        // the same as the one set apart before, which is no new difference.
        let stored = [FactSpec::event("r1"), FactSpec::transcript("m1", "r1")];
        let different = FactSpec::event("r1").tokens(99, 5, 3, 2);
        let once = calls_with(&stored, std::slice::from_ref(&different));
        let thrice = calls_with(&stored, &[different.clone(), different.clone(), different]);
        assert_eq!(once, thrice);
        let copy = FactSpec::transcript("m1", "r1").session("sb");
        let once = calls_with(&stored, std::slice::from_ref(&copy));
        let thrice = calls_with(&stored, &[copy.clone(), copy.clone(), copy]);
        assert_eq!(once, thrice);
    }

    // ---- a response written in the records of several sessions ----------

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid session id")
    }

    fn sessions(texts: &[&str]) -> NonEmpty<SessionId> {
        NonEmpty::new(texts.iter().map(|text| session(text)).collect()).expect("one session")
    }

    fn copied_into(texts: &[&str]) -> Finding {
        Finding::Copied(SameResponse::CopiedInto(sessions(texts)))
    }

    fn also_in(texts: &[&str]) -> Finding {
        Finding::Copied(SameResponse::AlsoIn(sessions(texts)))
    }

    /// The event of `r1` in session `sa` and a transcript observation of it in
    /// the same session: the original a fork copies.
    fn original() -> [FactSpec; 2] {
        [
            FactSpec::event("r1").session("sa").prompt("pa"),
            FactSpec::transcript("m1", "r1").session("sa").prompt("pa"),
        ]
    }

    #[test]
    fn a_response_that_differs_only_in_the_session_is_a_copy_and_the_call_stays_one() {
        let call = only_call_with(
            &original(),
            &[FactSpec::transcript("m1", "r1").session("sb").prompt("pa")],
        );
        assert_eq!(findings_of(&call), vec![copied_into(&["sb"])]);
        assert_eq!(call.session().as_str(), "sa");
        assert_eq!(call.observed_by(), ObservedBy::Both);
        assert_eq!(call.standing(), Standing::AgreesMarked);
    }

    #[test]
    fn a_response_that_differs_in_the_session_and_the_prompt_is_a_copy() {
        let call = only_call_with(
            &original(),
            &[FactSpec::transcript("m1", "r1").session("sb").prompt("pb")],
        );
        assert_eq!(findings_of(&call), vec![copied_into(&["sb"])]);
        assert_eq!(call.standing(), Standing::AgreesMarked);
    }

    #[test]
    fn a_response_that_differs_only_in_the_prompt_of_one_session_is_a_difference_received() {
        // One session's record does not write one response with two
        // prompts, and nothing says which is right (ADR-43).
        let call = only_call_with(
            &original(),
            &[FactSpec::transcript("m1", "r1").session("sa").prompt("pb")],
        );
        assert_eq!(findings_of(&call), vec![Finding::DifferingReceived]);
        assert_eq!(call.standing(), Standing::Disagrees);
    }

    #[test]
    fn a_set_apart_response_with_another_session_and_other_values_is_a_difference_only() {
        for different in [
            FactSpec::transcript("m1", "r1")
                .session("sb")
                .tokens(99, 5, 3, 2),
            FactSpec::transcript("m1", "r1")
                .session("sb")
                .model("other"),
            FactSpec::transcript("m1", "r1").session("sb").at(7),
            FactSpec::transcript("m1", "r1").session("sb").split(2, 0),
            FactSpec::transcript("m1", "r1").session("sb").cost("1"),
            FactSpec::transcript("m1", "r1")
                .session("sb")
                .run(run(Some("a"), None)),
        ] {
            let call = only_call_with(&original(), &[different]);
            // The values of the set-apart observation, a model say, are not
            // compared with the call's source, and it is not a copy: it
            // is a difference received and nothing else.
            assert_eq!(findings_of(&call), vec![Finding::DifferingReceived]);
            assert_eq!(call.standing(), Standing::Disagrees);
        }
    }

    #[test]
    fn a_copy_and_a_different_observation_of_one_key_give_both_marks() {
        let call = only_call_with(
            &original(),
            &[
                FactSpec::transcript("m1", "r1").session("sb").prompt("pa"),
                FactSpec::transcript("m1", "r1")
                    .session("sc")
                    .tokens(99, 5, 3, 2),
            ],
        );
        assert_eq!(
            findings_of(&call),
            vec![Finding::DifferingReceived, copied_into(&["sb"])]
        );
        assert_eq!(call.standing(), Standing::Disagrees);
    }

    #[test]
    fn copies_form_one_class_by_equality_so_a_chain_of_differences_is_one_response() {
        // A and B differ in the session, B and C in the session and the prompt:
        // A and C differ in the session and the prompt, so all three are one.
        let a = FactSpec::transcript("m1", "r1").session("sa").prompt("pa");
        let b = FactSpec::transcript("m1", "r1").session("sb").prompt("pa");
        let c = FactSpec::transcript("m1", "r1").session("sc").prompt("pc");
        let event = FactSpec::event("r1").session("sa");
        for order in [[b.clone(), c.clone()], [c.clone(), b.clone()]] {
            let call = only_call_with(&[event.clone(), a.clone()], &order);
            assert_eq!(findings_of(&call), vec![copied_into(&["sb", "sc"])]);
        }
        // Whichever is stored, the class is the same.
        for stored in [&a, &b, &c] {
            let others: Vec<FactSpec> = [&a, &b, &c]
                .into_iter()
                .filter(|spec| spec.session != stored.session)
                .cloned()
                .collect();
            let call = only_call_with(&[event.clone(), stored.clone()], &others);
            assert_eq!(
                findings_of(&call),
                vec![copied_into(&["sb", "sc"])],
                "stored in {}",
                stored.session.as_str()
            );
        }
    }

    #[test]
    fn what_the_call_says_does_not_depend_on_which_copy_was_stored_first() {
        // The event names the session the response came from, so the call is
        // the same whether the original or the copy was stored first.
        let copy = FactSpec::transcript("m1", "r1").session("sb").prompt("pb");
        let original_first = only_call_with(&original(), std::slice::from_ref(&copy));
        let copy_first = only_call_with(&[original()[0].clone(), copy], &[original()[1].clone()]);
        assert_eq!(original_first, copy_first);
        assert_eq!(copy_first.standing(), Standing::AgreesMarked);
        assert_eq!(findings_of(&copy_first), vec![copied_into(&["sb"])]);
        assert!(!copy_first.findings().has(FindingKind::FieldsDiffer));
    }

    #[test]
    fn a_response_in_the_records_of_other_sessions_than_the_events_says_no_direction() {
        // The event is in session sx and no record that holds the response is:
        // the response is also in the records of the others, and the event's
        // session differs from the record's as any difference between paths.
        let call = only_call_with(
            &[
                FactSpec::event("r1").session("sx"),
                FactSpec::transcript("m1", "r1").session("sa"),
            ],
            &[FactSpec::transcript("m1", "r1").session("sb")],
        );
        assert_eq!(
            findings_of(&call),
            vec![
                Finding::FieldsDiffer(NonEmpty::new(vec![CallField::Session]).expect("one")),
                also_in(&["sa", "sb"]),
            ]
        );
        assert_eq!(call.session().as_str(), "sx");
        assert_eq!(call.standing(), Standing::Disagrees);
    }

    #[test]
    fn a_response_with_no_event_says_no_direction_and_the_call_is_missing_from_the_events() {
        let call = only_call_with(
            &[FactSpec::transcript("m1", "r1").session("sa")],
            &[FactSpec::transcript("m1", "r1").session("sb")],
        );
        assert_eq!(findings_of(&call), vec![also_in(&["sb"])]);
        assert_eq!(call.observed_by(), ObservedBy::TranscriptOnly);
        assert_eq!(call.standing(), Standing::MissingFromEvents);
        // Which session the call belongs to is the one stored first, so it
        // follows the order of the imports: a limit of a ledger of the record
        // alone (ADR-56).
        let swapped = only_call_with(
            &[FactSpec::transcript("m1", "r1").session("sb")],
            &[FactSpec::transcript("m1", "r1").session("sa")],
        );
        assert_eq!(swapped.session().as_str(), "sb");
        assert_eq!(findings_of(&swapped), vec![also_in(&["sa"])]);
    }

    #[test]
    fn a_response_set_apart_without_a_stored_copy_is_a_difference_and_does_not_depend_on_order() {
        // Two set-apart observations that are copies of each other but not of
        // the stored one: one class with no stored observation, a difference
        // received, whatever order they were received in.
        let stored = [
            FactSpec::event("r1").session("sa"),
            FactSpec::transcript("m1", "r1").session("sa"),
        ];
        let b = FactSpec::transcript("m1", "r1")
            .session("sb")
            .tokens(99, 5, 3, 2);
        let c = FactSpec::transcript("m1", "r1")
            .session("sc")
            .tokens(99, 5, 3, 2);
        let forward = calls_with_ids(&stored, &[b.clone(), c.clone()], 1000);
        let backward = calls_with_ids(&stored, &[c, b], 1000);
        assert_eq!(forward, backward);
        let call = forward.iter().next().expect("one call");
        assert_eq!(findings_of(call), vec![Finding::DifferingReceived]);
    }

    #[test]
    fn with_no_event_and_two_message_ids_a_copy_of_one_changes_the_marks_with_the_order_not_the_answer()
     {
        // The call rests on the record of `m1` (the first in canonical order) in
        // `sa`, and `m2` is written in `sa` and `sb`. Which of the two copies of
        // `m2` was stored decides whether its representative names another
        // session than the call's, so the list of marks follows the order, and
        // the standing (in disagreement, for the two records) does not.
        let m1 = FactSpec::transcript("m1", "r1").session("sa");
        let m2_in_a = FactSpec::transcript("m2", "r1").session("sa");
        let m2_in_b = FactSpec::transcript("m2", "r1").session("sb");
        let a_stored = only_call_with(
            &[m1.clone(), m2_in_a.clone()],
            std::slice::from_ref(&m2_in_b),
        );
        let b_stored = only_call_with(&[m1, m2_in_b], std::slice::from_ref(&m2_in_a));
        assert_eq!(a_stored.standing(), Standing::Disagrees);
        assert_eq!(b_stored.standing(), Standing::Disagrees);
        assert_eq!(a_stored.standing().verdict(), b_stored.standing().verdict());
        assert!(!a_stored.findings().has(FindingKind::FieldsDiffer));
        assert!(b_stored.findings().has(FindingKind::FieldsDiffer));
        for call in [&a_stored, &b_stored] {
            assert!(
                call.findings()
                    .has(FindingKind::SeveralTranscriptObservations)
            );
            assert!(call.findings().has(FindingKind::Copied));
        }
    }

    #[test]
    fn a_set_apart_observation_is_not_counted_among_the_several_or_chosen_for_the_tokens() {
        // With no event, a copy and a different observation set apart do
        // not make the tokens ambiguous, nor add to the transcript count.
        let call = only_call_with(
            &[FactSpec::transcript("m1", "r1")
                .tokens(7, 6, 5, 4)
                .split(2, 2)],
            &[
                FactSpec::transcript("m1", "r1")
                    .session("sb")
                    .tokens(7, 6, 5, 4)
                    .split(2, 2),
                FactSpec::transcript("m1", "r1")
                    .tokens(8, 6, 5, 4)
                    .split(2, 2),
            ],
        );
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(7, 6, 5, 4))
        );
        assert!(
            !call
                .findings()
                .has(FindingKind::SeveralTranscriptObservations)
        );
        assert!(!call.findings().has(FindingKind::TokensDiffer));
    }

    #[test]
    fn a_set_apart_observation_is_not_compared_with_the_event() {
        // The tokens of a set-apart observation are not a difference between
        // the paths: the event is compared with what is stored (ADR-43).
        let call = only_call_with(
            &original(),
            &[FactSpec::transcript("m1", "r1")
                .session("sb")
                .tokens(99, 5, 3, 2)],
        );
        assert!(!call.findings().has(FindingKind::TokensDiffer));
    }

    #[test]
    fn records_of_other_message_ids_still_differ_in_model_as_before() {
        let call = only_call(&[
            FactSpec::event("r1"),
            FactSpec::transcript("m1", "r1"),
            FactSpec::transcript("m2", "r1").model("other"),
        ]);
        assert!(call.findings().has(FindingKind::FieldsDiffer));
    }

    // ---- the range of a session ----------------------------------------

    #[test]
    fn a_call_is_in_the_range_of_its_session_only_and_whole() {
        // The event and the record name different sessions and it is not a
        // copy: the call is the event's session's, with its mark, in the range
        // of that session and in no other (ADR-57).
        let all = calls_of(&[
            FactSpec::event("r1").session("sa"),
            FactSpec::transcript("m1", "r1").session("sb"),
            FactSpec::event("r2").session("sb"),
        ]);
        let in_a = all.clone().of_session(&session("sa"));
        let in_b = all.clone().of_session(&session("sb"));
        let ids = |calls: &Calls| -> Vec<String> {
            calls
                .iter()
                .map(|call| call.request_id().as_str().to_owned())
                .collect()
        };
        assert_eq!(ids(&in_a), ["r1"]);
        assert_eq!(ids(&in_b), ["r2"]);
        assert_eq!(all.of_session(&session("none")).len(), 0);
        let call = in_a.iter().next().expect("one call");
        assert_eq!(call.observed_by(), ObservedBy::Both);
        assert!(call.findings().has(FindingKind::FieldsDiffer));
    }

    #[test]
    fn the_range_of_a_session_holds_the_same_calls_with_the_same_marks_as_the_whole() {
        let stored = original();
        let apart = [FactSpec::transcript("m1", "r1").session("sb").prompt("pb")];
        let whole = calls_with(&stored, &apart);
        let in_a = calls_with(&stored, &apart).of_session(&session("sa"));
        let in_b = calls_with(&stored, &apart).of_session(&session("sb"));
        assert_eq!(whole, in_a);
        assert_eq!(in_b.len(), 0);
    }

    // ---- findings -------------------------------------------------------

    #[test]
    fn a_call_has_at_most_one_finding_of_each_kind_and_they_come_in_kind_order() {
        let call = only_call_with(
            &[
                FactSpec::event("r1").tokens(10, 5, 3, 2).split(9, 9),
                FactSpec::transcript("m1", "r1")
                    .tokens(11, 5, 3, 2)
                    .model("x"),
                FactSpec::transcript("m2", "r1")
                    .tokens(12, 5, 3, 2)
                    .model("y"),
            ],
            &[
                FactSpec::event("r1").tokens(77, 5, 3, 2).split(9, 9),
                FactSpec::transcript("m1", "r1")
                    .tokens(11, 5, 3, 2)
                    .model("x")
                    .session("sb"),
            ],
        );
        let kinds: Vec<FindingKind> = call.findings().iter().map(Finding::kind).collect();
        assert_eq!(
            kinds,
            [
                FindingKind::TokensDiffer,
                FindingKind::SplitDiffers,
                FindingKind::SeveralTranscriptObservations,
                FindingKind::FieldsDiffer,
                FindingKind::SplitMismatch,
                FindingKind::DifferingReceived,
                FindingKind::Copied,
            ]
        );
    }

    #[test]
    fn all_lists_every_kind_of_finding_in_the_order_of_the_declaration() {
        assert_eq!(
            FindingKind::ALL,
            [
                FindingKind::TokensDiffer,
                FindingKind::SplitDiffers,
                FindingKind::SeveralTranscriptObservations,
                FindingKind::FieldsDiffer,
                FindingKind::SplitMismatch,
                FindingKind::DifferingReceived,
                FindingKind::Copied,
            ]
        );
    }

    #[test]
    fn a_kind_of_finding_points_to_a_disagreement_or_is_a_note() {
        for kind in FindingKind::ALL {
            let expected = match kind {
                FindingKind::Copied => Bearing::Note,
                FindingKind::TokensDiffer
                | FindingKind::SplitDiffers
                | FindingKind::SeveralTranscriptObservations
                | FindingKind::FieldsDiffer
                | FindingKind::SplitMismatch
                | FindingKind::DifferingReceived => Bearing::Disagreement,
            };
            assert_eq!(kind.bearing(), expected, "{kind:?}");
        }
    }

    #[test]
    fn the_counts_of_findings_name_every_kind_and_count_a_call_once_per_kind() {
        let calls = calls_with(
            &original(),
            &[FactSpec::transcript("m1", "r1").session("sb").prompt("pb")],
        );
        let mut counts = FindingCounts::default();
        for call in calls.iter() {
            counts.tally(call.findings());
        }
        for kind in FindingKind::ALL {
            let expected = u64::from(kind == FindingKind::Copied);
            assert_eq!(counts.get(kind), expected, "{kind:?}");
        }
    }

    // ---- standing -------------------------------------------------------

    #[test]
    fn a_call_in_both_paths_with_no_finding_agrees() {
        let call = only_call(&[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")]);
        assert_eq!(call.observed_by(), ObservedBy::Both);
        assert!(call.findings().is_empty());
        assert_eq!(call.standing(), Standing::Agrees);
    }

    #[test]
    fn a_call_in_one_path_stands_by_its_path_when_nothing_points_to_a_disagreement() {
        let event = only_call(&[FactSpec::event("r1")]);
        assert!(event.findings().is_empty());
        assert_eq!(event.standing(), Standing::MissingFromRecord);
        let transcript = only_call(&[FactSpec::transcript("m1", "r1")]);
        assert!(transcript.findings().is_empty());
        assert_eq!(transcript.standing(), Standing::MissingFromEvents);
    }

    #[test]
    fn a_finding_that_points_to_a_disagreement_decides_before_the_path_does() {
        // Before a finding was read ahead of the path, a call seen by one
        // path stood by its path even with a finding; now the finding decides
        // first, so these calls
        // stand in disagreement and not as missing from a path.
        let event = only_call(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)]);
        assert!(event.findings().has(FindingKind::SplitMismatch));
        assert_eq!(event.observed_by(), ObservedBy::EventOnly);
        assert_eq!(event.standing(), Standing::Disagrees);
        let transcript = only_call(&[
            FactSpec::transcript("m1", "r1"),
            FactSpec::transcript("m2", "r1"),
        ]);
        assert!(
            transcript
                .findings()
                .has(FindingKind::SeveralTranscriptObservations)
        );
        assert_eq!(transcript.observed_by(), ObservedBy::TranscriptOnly);
        assert_eq!(transcript.standing(), Standing::Disagrees);
    }

    #[test]
    fn a_call_in_both_paths_with_a_finding_that_points_to_a_disagreement_disagrees() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(1, 1, 1, 1),
            FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 1),
        ]);
        assert_eq!(call.observed_by(), ObservedBy::Both);
        assert_eq!(call.standing(), Standing::Disagrees);
    }

    #[test]
    fn every_case_of_the_order_of_standings_is_decided_by_the_first_rule_that_holds() {
        let note = || Finding::Copied(SameResponse::AlsoIn(sessions(&["sb"])));
        let disagreement = || Finding::SplitMismatch;
        let both = || only_call(&[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")]);
        let event_only = || only_call(&[FactSpec::event("r1")]);
        let transcript_only = || only_call(&[FactSpec::transcript("m1", "r1")]);
        // (call, its findings, the standing)
        let cases = [
            (both(), vec![], Standing::Agrees),
            (both(), vec![note()], Standing::AgreesMarked),
            (both(), vec![disagreement()], Standing::Disagrees),
            (both(), vec![note(), disagreement()], Standing::Disagrees),
            (event_only(), vec![], Standing::MissingFromRecord),
            (event_only(), vec![note()], Standing::MissingFromRecord),
            (event_only(), vec![disagreement()], Standing::Disagrees),
            (
                event_only(),
                vec![note(), disagreement()],
                Standing::Disagrees,
            ),
            (transcript_only(), vec![], Standing::MissingFromEvents),
            (transcript_only(), vec![note()], Standing::MissingFromEvents),
            (transcript_only(), vec![disagreement()], Standing::Disagrees),
            (
                transcript_only(),
                vec![note(), disagreement()],
                Standing::Disagrees,
            ),
        ];
        for (number, (call, findings, expected)) in cases.into_iter().enumerate() {
            let call = call.with_findings(findings);
            assert_eq!(call.standing(), expected, "case {number}");
        }
    }

    #[test]
    fn what_a_standing_answers_whether_it_is_noted_and_whether_it_is_compared() {
        for standing in Standing::ALL {
            let (verdict, noted, compared) = match standing {
                Standing::Agrees => (Verdict::Agree, false, true),
                Standing::AgreesMarked => (Verdict::Agree, true, true),
                Standing::OutsideRecord => (Verdict::Agree, true, false),
                Standing::MissingFromRecord | Standing::MissingFromEvents | Standing::Disagrees => {
                    (Verdict::Disagree, false, true)
                }
            };
            assert_eq!(standing.verdict(), verdict, "{standing:?}");
            assert_eq!(standing.is_noted(), noted, "{standing:?}");
            assert_eq!(standing.is_comparable(), compared, "{standing:?}");
        }
    }

    // ---- kinds ----------------------------------------------------------

    #[test]
    fn a_call_with_no_event_has_no_event_as_its_kind_whatever_its_transcripts() {
        let call = only_call_of_kind(&[FactSpec::transcript("m1", "r1")], &unrecorded());
        assert_eq!(call.kind(), &CallKind::NoEvent);
        let two = only_call_of_kind(
            &[
                FactSpec::transcript("m1", "r1"),
                FactSpec::transcript("m2", "r1"),
            ],
            &unrecorded(),
        );
        assert_eq!(two.kind(), &CallKind::NoEvent);
    }

    #[test]
    fn a_call_with_an_event_has_the_kind_its_event_came_with_whichever_paths_saw_it() {
        let event_only = only_call_of_kind(&[FactSpec::event("r1")], &unrecorded());
        assert_eq!(event_only.kind(), &CallKind::Event(unrecorded()));
        let both = only_call_of_kind(
            &[FactSpec::transcript("m1", "r1"), FactSpec::event("r1")],
            &unlisted(),
        );
        assert_eq!(both.kind(), &CallKind::Event(unlisted()));
    }

    #[test]
    fn an_event_that_states_no_kind_is_not_the_same_kind_as_no_event() {
        let not_stated = only_call_of_kind(&[FactSpec::event("r1")], &EventKind::NotStated);
        assert_eq!(not_stated.kind(), &CallKind::Event(EventKind::NotStated));
        let no_event =
            only_call_of_kind(&[FactSpec::transcript("m1", "r1")], &EventKind::NotStated);
        assert_eq!(no_event.kind(), &CallKind::NoEvent);
        assert_ne!(not_stated.kind(), no_event.kind());
    }

    #[test]
    fn received_does_not_ask_for_a_kind_of_a_transcript_observation() {
        let asked = std::cell::Cell::new(0u32);
        let ask = |_: &Fact| {
            asked.set(asked.get() + 1);
            EventKind::NotStated
        };
        let transcript = FactSpec::transcript("m1", "r1").observation(1);
        let kept = Received::new(transcript.clone(), ask);
        assert_eq!(asked.get(), 0);
        assert_eq!(kept.observation(), &transcript);

        let event = FactSpec::event("r1").observation(2);
        let kept = Received::new(event.clone(), ask);
        assert_eq!(asked.get(), 1);
        assert_eq!(kept.observation(), &event);
    }

    #[test]
    fn the_kind_is_asked_of_the_fact_of_the_event() {
        let mut spec = FactSpec::event("r1");
        spec.model = ModelId::try_from("asked-model").expect("valid");
        let seen = std::cell::RefCell::new(None);
        let _ = Received::new(spec.observation(1), |fact| {
            *seen.borrow_mut() = Some(fact.model().clone());
            EventKind::NotStated
        });
        assert_eq!(
            seen.into_inner(),
            Some(ModelId::try_from("asked-model").expect("valid"))
        );
    }

    #[test]
    fn a_call_only_the_events_saw_stands_by_its_kind() {
        let cases = [
            (unrecorded(), Standing::OutsideRecord),
            (unlisted(), Standing::MissingFromRecord),
            (EventKind::NotStated, Standing::MissingFromRecord),
        ];
        for (kind, expected) in cases {
            let call = only_call_of_kind(&[FactSpec::event("r1")], &kind);
            assert_eq!(call.observed_by(), ObservedBy::EventOnly);
            assert!(call.findings().is_empty());
            assert_eq!(call.standing(), expected, "{kind:?}");
        }
    }

    #[test]
    fn a_call_only_the_records_saw_is_missing_from_the_events_whatever_the_kind_given() {
        for kind in [unrecorded(), unlisted(), EventKind::NotStated] {
            let call = only_call_of_kind(&[FactSpec::transcript("m1", "r1")], &kind);
            assert_eq!(call.standing(), Standing::MissingFromEvents, "{kind:?}");
        }
    }

    #[test]
    fn a_call_both_paths_saw_is_compared_whatever_its_kind() {
        for kind in [unrecorded(), unlisted(), EventKind::NotStated] {
            let agreeing = only_call_of_kind(
                &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
                &kind,
            );
            assert!(agreeing.findings().is_empty());
            assert_eq!(agreeing.standing(), Standing::Agrees, "{kind:?}");
            let differing = only_call_of_kind(
                &[
                    FactSpec::event("r1").tokens(1, 1, 1, 1),
                    FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 1),
                ],
                &kind,
            );
            assert_eq!(differing.standing(), Standing::Disagrees, "{kind:?}");
        }
    }

    #[test]
    fn a_kind_outside_the_record_with_a_split_that_does_not_add_up_disagrees() {
        let call = only_call_of_kind(
            &[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)],
            &unrecorded(),
        );
        assert!(call.findings().has(FindingKind::SplitMismatch));
        assert_eq!(call.standing(), Standing::Disagrees);
        assert_eq!(call.standing().verdict(), Verdict::Disagree);
    }

    #[test]
    fn a_kind_outside_the_record_with_a_differing_observation_set_apart_disagrees() {
        let stored = [Received::new(FactSpec::event("r1").observation(1), |_| {
            unrecorded()
        })];
        let apart = [FactSpec::event("r1").tokens(99, 1, 1, 1).observation(1000)];
        let calls = Calls::from_evidence(stored, apart).expect("no duplicate key");
        let call = calls.iter().next().expect("one call");
        assert!(call.findings().has(FindingKind::DifferingReceived));
        assert_eq!(call.standing(), Standing::Disagrees);
    }

    #[test]
    fn a_note_does_not_take_a_call_outside_the_record_out_of_it() {
        let call = only_call_of_kind(&[FactSpec::event("r1")], &unrecorded()).with_findings(vec![
            Finding::Copied(SameResponse::AlsoIn(sessions(&["sb"]))),
        ]);
        assert_eq!(call.standing(), Standing::OutsideRecord);
    }

    #[test]
    fn the_standing_of_every_presence_kind_and_bearing_is_the_first_rule_that_holds() {
        let note = || Finding::Copied(SameResponse::AlsoIn(sessions(&["sb"])));
        let disagreement = || Finding::SplitMismatch;
        let kinds = [
            (unrecorded(), true),
            (unlisted(), false),
            (EventKind::NotStated, false),
        ];
        for (kind, outside) in kinds {
            for findings in [
                vec![],
                vec![note()],
                vec![disagreement()],
                vec![note(), disagreement()],
            ] {
                let disagrees = findings
                    .iter()
                    .any(|f| f.bearing() == Bearing::Disagreement);
                let event_only = only_call_of_kind(&[FactSpec::event("r1")], &kind)
                    .with_findings(findings.clone());
                let expected = if disagrees {
                    Standing::Disagrees
                } else if outside {
                    Standing::OutsideRecord
                } else {
                    Standing::MissingFromRecord
                };
                assert_eq!(event_only.standing(), expected, "{kind:?} {findings:?}");
                let both = only_call_of_kind(
                    &[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")],
                    &kind,
                )
                .with_findings(findings.clone());
                let expected = if disagrees {
                    Standing::Disagrees
                } else if findings.is_empty() {
                    Standing::Agrees
                } else {
                    Standing::AgreesMarked
                };
                assert_eq!(both.standing(), expected, "{kind:?} {findings:?}");
                let transcript_only = only_call_of_kind(&[FactSpec::transcript("m1", "r1")], &kind)
                    .with_findings(findings.clone());
                let expected = if disagrees {
                    Standing::Disagrees
                } else {
                    Standing::MissingFromEvents
                };
                assert_eq!(
                    transcript_only.standing(),
                    expected,
                    "{kind:?} {findings:?}"
                );
            }
        }
    }

    // ---- of_run ---------------------------------------------------------

    fn run(agent_id: Option<&str>, parent: Option<&str>) -> RunRef {
        RunRef::from_ids(agent_id.map(agent), parent.map(agent)).expect("valid run")
    }

    /// The run at `place` in the session `s1`, the session the fixtures use.
    fn in_s1(place: &RunRef) -> Run {
        in_session("s1", place)
    }

    fn in_session(session: &str, place: &RunRef) -> Run {
        Run::new(
            SessionId::try_from(session).expect("valid session id"),
            place.clone(),
        )
    }

    fn request_ids(calls: &Calls, run: &Run) -> Vec<String> {
        calls
            .of_run(run)
            .map(|c| c.request_id().as_str().to_owned())
            .collect()
    }

    #[test]
    fn of_run_returns_exactly_the_calls_of_that_run_and_not_those_of_runs_it_started() {
        let main = RunRef::Main;
        let child = run(Some("child"), None);
        let grandchild = run(Some("grand"), Some("child"));
        let calls = calls_of(&[
            FactSpec::event("r1").run(main.clone()),
            FactSpec::event("r2").run(child.clone()),
            FactSpec::event("r3").run(child.clone()),
            FactSpec::event("r4").run(grandchild.clone()),
        ]);
        assert_eq!(request_ids(&calls, &in_s1(&main)), ["r1"]);
        assert_eq!(request_ids(&calls, &in_s1(&child)), ["r2", "r3"]);
        assert_eq!(request_ids(&calls, &in_s1(&grandchild)), ["r4"]);
    }

    #[test]
    fn of_run_for_a_run_with_no_calls_is_empty() {
        let calls = calls_of(&[FactSpec::event("r1")]);
        assert_eq!(calls.of_run(&in_s1(&run(Some("nobody"), None))).count(), 0);
    }

    #[test]
    fn the_same_agent_under_different_parents_is_a_different_run_for_of_run() {
        let under_main = run(Some("a"), None);
        let under_agent = run(Some("a"), Some("p"));
        let calls = calls_of(&[
            FactSpec::event("r1").run(under_main.clone()),
            FactSpec::event("r2").run(under_agent.clone()),
        ]);
        assert_eq!(calls.of_run(&in_s1(&under_main)).count(), 1);
        assert_eq!(calls.of_run(&in_s1(&under_agent)).count(), 1);
    }

    #[test]
    fn of_run_returns_only_the_main_calls_of_that_session() {
        let calls = calls_of(&[
            FactSpec::event("r1").session("sa"),
            FactSpec::event("r2").session("sa"),
            FactSpec::event("r3").session("sb"),
            FactSpec::event("r4")
                .session("sb")
                .run(run(Some("child"), None)),
        ]);
        assert_eq!(
            request_ids(&calls, &in_session("sa", &RunRef::Main)),
            ["r1", "r2"]
        );
        assert_eq!(
            request_ids(&calls, &in_session("sb", &RunRef::Main)),
            ["r3"]
        );
        assert_eq!(calls.of_run(&in_session("sc", &RunRef::Main)).count(), 0);
    }

    #[test]
    fn a_call_is_in_the_run_of_its_session_and_place_and_run_stays_the_place() {
        let child = run(Some("child"), None);
        let calls = calls_of(&[FactSpec::event("r1").session("sa").run(child.clone())]);
        let call = calls.iter().next().expect("a call");
        assert_eq!(call.run(), &child);
        assert_eq!(call.in_run(), in_session("sa", &child));
        assert_eq!(call.in_run().session(), call.session());
        assert_eq!(call.in_run().place(), call.run());
    }
}
