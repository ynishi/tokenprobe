//! Calls: observations joined by request id, with what each call rests on.
//!
//! A call is the unit that is counted (TERM-1). It is not a fact: it is built
//! from the observations that share one request id, and it records which
//! observation each of its values came from and whether the paths agree.
//! [`Calls::from_observations`] is the one place that decides which
//! observations are one call, where each field is taken from, and which marks
//! (findings) a figure needs; [`Call::standing`] is the one place that says
//! where the call stands between the paths.
//!
//! ```text
//! observations --group by request id--> one call per request id
//!
//! for each call (observations sorted by canonical key; the event sorts first):
//!   tokens, cache-write split   event observation if there is one
//!                               else the only transcript observation
//!                               else, with several transcripts:
//!                                    all equal -> that value
//!                                    any differ -> Absent(AmbiguousTranscript)
//!   session, run, model, time,  event observation if there is one,
//!   prompt                      else the first transcript observation (ADR-51)
//!
//!   findings:  TokensDiffer          event and a transcript differ in tokens
//!              SplitDiffers          event and a transcript differ in the split,
//!                                    both present
//!              SeveralTranscriptObservations(n)   n >= 2 transcripts
//!              FieldsDiffer          session, run or model differ among them;
//!                                    the time is not compared (ADR-51)
//!              SplitMismatch         split sum is not the cache-write count
//!              DifferingReceived     a key of the call is in the differing set
//!
//! Call::standing -> Standing   where the call stands between the paths, by
//!                              its presence and whether it has findings
//!
//! Call::run()     -> RunRef   the place in the call's session
//! Call::in_run()  -> Run      the session and the place: the run the call is in
//! Calls::of_run(&Run)         the calls of exactly that run
//! ```
//!
//! Invariants:
//!
//! - One request id is one call, whatever the number of its observations
//!   (REQ-2, ADR-40). Two observations with one key are a caller's mistake and
//!   are refused.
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
//!
//! # Errors
//!
//! [`CallsError`] says why calls cannot be built.
//!
//! - `DuplicateKey`: two observations in the input have the same key. A ledger
//!   keeps one observation per key (ADR-40), so the input was assembled wrongly;
//!   deduplicate by key before calling, and record a differing second claim
//!   instead of passing both.
//! - `TooManyObservations`: one request id has more transcript observations
//!   than a 32-bit count can state. No real session produces this; it means the
//!   input is not what it was believed to be.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use super::cost::ReportedCost;
use super::ids::{ModelId, PromptId, RequestId, SessionId};
use super::measured::{AbsentReason, Measured};
use super::nonempty::NonEmpty;
use super::observation::{Observation, ObservationKey, Run, RunRef, SourcePath};
use super::time::Timestamp;
use super::tokens::{CacheWriteSplit, TokenCounts, TokenDiff, TokenError};

/// Which paths observed a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Presence {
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
    /// used; the call counts the one first received (ADR-40, ADR-43).
    DifferingReceived,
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
        }
    }
}

/// Declares [`FindingKind`] and [`FindingKind::ALL`] from one list of variants,
/// so that the list of every kind cannot differ from the enum.
macro_rules! finding_kinds {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {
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
    };
}

finding_kinds! {
    /// See [`Finding::TokensDiffer`].
    TokensDiffer,
    /// See [`Finding::SplitDiffers`].
    SplitDiffers,
    /// See [`Finding::SeveralTranscriptObservations`].
    SeveralTranscriptObservations,
    /// See [`Finding::FieldsDiffer`].
    FieldsDiffer,
    /// See [`Finding::SplitMismatch`].
    SplitMismatch,
    /// See [`Finding::DifferingReceived`].
    DifferingReceived,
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
}

/// How many calls have a finding of each kind.
///
/// A call with a finding counts once for that kind, however many values the
/// finding holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindingCounts {
    tokens_differ: u64,
    split_differs: u64,
    several_transcript_observations: u64,
    fields_differ: u64,
    split_mismatch: u64,
    differing_received: u64,
}

impl FindingCounts {
    /// The number of calls that have a finding of `kind`.
    pub fn get(&self, kind: FindingKind) -> u64 {
        match kind {
            FindingKind::TokensDiffer => self.tokens_differ,
            FindingKind::SplitDiffers => self.split_differs,
            FindingKind::SeveralTranscriptObservations => self.several_transcript_observations,
            FindingKind::FieldsDiffer => self.fields_differ,
            FindingKind::SplitMismatch => self.split_mismatch,
            FindingKind::DifferingReceived => self.differing_received,
        }
    }

    /// Counts one call's findings, each kind once.
    pub(crate) fn tally(&mut self, findings: &Findings) {
        for finding in findings.iter() {
            let counter = match finding.kind() {
                FindingKind::TokensDiffer => &mut self.tokens_differ,
                FindingKind::SplitDiffers => &mut self.split_differs,
                FindingKind::SeveralTranscriptObservations => {
                    &mut self.several_transcript_observations
                }
                FindingKind::FieldsDiffer => &mut self.fields_differ,
                FindingKind::SplitMismatch => &mut self.split_mismatch,
                FindingKind::DifferingReceived => &mut self.differing_received,
            };
            increment(counter);
        }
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
    /// Only the event path observed the call, with or without a finding.
    EventOnly => event_only,
    /// Only the transcript path observed the call, with or without a finding.
    TranscriptOnly => transcript_only,
    /// Both paths observed the call and something was found.
    BothWithFindings => both_with_findings,
}

impl Standing {
    /// What a call in this standing answers.
    pub fn verdict(self) -> Verdict {
        match self {
            Standing::Agrees => Verdict::Agree,
            Standing::EventOnly | Standing::TranscriptOnly | Standing::BothWithFindings => {
                Verdict::Disagree
            }
        }
    }
}

/// Adds one to a count of calls.
///
/// The count is of things held in memory, so it cannot reach `u64::MAX`;
/// saturating keeps the function total without a panic path.
pub(crate) fn increment(counter: &mut u64) {
    *counter = counter.saturating_add(1);
}

/// One call: what the observations of one request id add up to.
///
/// It is the unit that is counted (TERM-1) and it is not a fact. Its
/// `findings` and `presence` say what its values rest on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    request_id: RequestId,
    presence: Presence,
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
    pub fn presence(&self) -> Presence {
        self.presence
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
    /// The totals and [`Calls::of_run`] keep calls apart by it.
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
    /// [`Standing::verdict`] turns the answer into agree or disagree.
    pub fn standing(&self) -> Standing {
        match (self.presence, self.findings.is_empty()) {
            (Presence::Both, true) => Standing::Agrees,
            (Presence::Both, false) => Standing::BothWithFindings,
            (Presence::EventOnly, _) => Standing::EventOnly,
            (Presence::TranscriptOnly, _) => Standing::TranscriptOnly,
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

/// The observations of one request id, held in canonical key order.
///
/// The order is decided here and nowhere else: `first` is the observation
/// with the smallest canonical key, and `others` follow in canonical order.
struct Group {
    first_canonical: String,
    first: Observation,
    others: BTreeMap<String, Observation>,
}

impl Group {
    fn new(observation: Observation) -> Self {
        Self {
            first_canonical: observation.key().canonical(),
            first: observation,
            others: BTreeMap::new(),
        }
    }

    /// Adds an observation whose key is not yet in the group.
    fn insert(&mut self, observation: Observation) {
        let mut canonical = observation.key().canonical();
        let mut observation = observation;
        if canonical < self.first_canonical {
            std::mem::swap(&mut canonical, &mut self.first_canonical);
            std::mem::swap(&mut observation, &mut self.first);
        }
        self.others.insert(canonical, observation);
    }
}

impl Calls {
    /// Builds the calls of `observations`: one call per request id (REQ-2, ADR-40).
    ///
    /// This is the one place that decides which observations are one call,
    /// where each field comes from and which figure needs a mark. `differing` holds the keys for which a different
    /// observation was received and set aside; a key in it with no observation
    /// in the input is ignored.
    pub fn from_observations(
        observations: impl IntoIterator<Item = Observation>,
        differing: &BTreeSet<ObservationKey>,
    ) -> Result<Calls, CallsError> {
        let mut seen = BTreeSet::new();
        let mut groups: BTreeMap<RequestId, Group> = BTreeMap::new();
        for observation in observations {
            if !seen.insert(observation.key().clone()) {
                return Err(CallsError::DuplicateKey(observation.key().clone()));
            }
            match groups.entry(observation.key().request_id().clone()) {
                Entry::Vacant(slot) => {
                    slot.insert(Group::new(observation));
                }
                Entry::Occupied(mut slot) => slot.get_mut().insert(observation),
            }
        }
        let calls = groups
            .into_iter()
            .map(|(request_id, group)| build_call(request_id, group, differing))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Calls(calls))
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

    /// The calls that ran in exactly `run`: the same session and the same
    /// place in it.
    ///
    /// Calls of the runs that run started (children, grandchildren) are not
    /// included, and neither are calls of the same place in another session,
    /// so this is the same split as the per-run totals (REQ-3, REQ-8).
    pub fn of_run<'a>(&'a self, run: &'a Run) -> impl Iterator<Item = &'a Call> {
        self.0
            .iter()
            .filter(move |call| call.session() == run.session() && call.run() == run.place())
    }
}

/// Builds one call from the observations of its request id.
fn build_call(
    request_id: RequestId,
    group: Group,
    differing: &BTreeSet<ObservationKey>,
) -> Result<Call, CallsError> {
    // The group is already in canonical order (see `Group::insert`). The
    // canonical form of an event key sorts before any transcript key, so
    // the first observation is the event's when there is one, and the first
    // transcript's otherwise.
    let source = &group.first;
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

    let presence = match (event.is_some(), transcripts.is_empty()) {
        (true, false) => Presence::Both,
        (true, true) => Presence::EventOnly,
        (false, _) => Presence::TranscriptOnly,
    };

    // The tokens and the split are taken together from one observation.
    let ambiguous = event.is_none()
        && all.iter().any(|other| {
            source.fact().tokens().diff(other.fact().tokens()).is_some()
                || source.fact().cache_write_split() != other.fact().cache_write_split()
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
                    Measured::Present(split) if split != event_split => Some(*split),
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
    let mut fields = Vec::new();
    if all
        .iter()
        .any(|other| other.fact().session() != source.fact().session())
    {
        fields.push(CallField::Session);
    }
    if all
        .iter()
        .any(|other| other.fact().run() != source.fact().run())
    {
        fields.push(CallField::Run);
    }
    if all
        .iter()
        .any(|other| other.fact().model() != source.fact().model())
    {
        fields.push(CallField::Model);
    }
    if let Some(fields) = NonEmpty::new(fields) {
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
    if all
        .iter()
        .any(|observation| differing.contains(observation.key()))
    {
        findings.push(Finding::DifferingReceived);
    }

    Ok(Call {
        request_id,
        presence,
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
    use crate::domain::observation::fixtures::{FactSpec, agent, message, request};

    const NONE: &BTreeSet<ObservationKey> = &BTreeSet::new();

    /// Builds calls from specs, numbering the observations from 1 in order.
    fn calls_of(specs: &[FactSpec]) -> Calls {
        calls_with(specs, NONE)
    }

    fn calls_with(specs: &[FactSpec], differing: &BTreeSet<ObservationKey>) -> Calls {
        let observations = specs
            .iter()
            .zip(1u128..)
            .map(|(spec, n)| spec.observation(n));
        Calls::from_observations(observations, differing).expect("no duplicate key")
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
        let result = Calls::from_observations([spec.observation(1), spec.observation(2)], NONE);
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
        assert_eq!(call.presence(), Presence::EventOnly);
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
        assert_eq!(call.presence(), Presence::TranscriptOnly);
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
        assert_eq!(call.presence(), Presence::Both);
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
        assert_eq!(call.standing(), Standing::BothWithFindings);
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

    #[test]
    fn a_key_in_the_differing_set_marks_its_call_and_keeps_the_observations_values() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let call = calls_with(
            &[
                FactSpec::event("r1").tokens(10, 5, 3, 2),
                FactSpec::transcript("m1", "r1").tokens(10, 5, 3, 2),
            ],
            &differing,
        )
        .iter()
        .next()
        .expect("one call")
        .clone();
        assert_eq!(findings_of(&call), vec![Finding::DifferingReceived]);
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
    }

    #[test]
    fn a_transcript_key_in_the_differing_set_marks_its_call() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Transcript(message("m1"), request("r1"))]
                .into_iter()
                .collect();
        let calls = calls_with(&[FactSpec::transcript("m1", "r1")], &differing);
        let call = calls.iter().next().expect("one call");
        assert!(call.findings().has(FindingKind::DifferingReceived));
    }

    #[test]
    fn a_key_with_no_observation_in_the_differing_set_changes_nothing() {
        let specs = [
            FactSpec::event("r1"),
            FactSpec::transcript("m1", "r1"),
            FactSpec::event("r2"),
        ];
        let stray: BTreeSet<ObservationKey> = [
            ObservationKey::Event(request("unknown")),
            ObservationKey::Transcript(message("m9"), request("r1")),
        ]
        .into_iter()
        .collect();
        assert_eq!(calls_with(&specs, &stray), calls_of(&specs));
    }

    #[test]
    fn calls_without_a_key_in_the_differing_set_are_not_marked() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let calls = calls_with(&[FactSpec::event("r1"), FactSpec::event("r2")], &differing);
        let marked: Vec<bool> = calls
            .iter()
            .map(|c| c.findings().has(FindingKind::DifferingReceived))
            .collect();
        assert_eq!(marked, [true, false]);
    }

    // ---- findings -------------------------------------------------------

    #[test]
    fn a_call_has_at_most_one_finding_of_each_kind_and_they_come_in_kind_order() {
        let differing: BTreeSet<ObservationKey> =
            [ObservationKey::Event(request("r1"))].into_iter().collect();
        let calls = calls_with(
            &[
                FactSpec::event("r1").tokens(10, 5, 3, 2).split(9, 9),
                FactSpec::transcript("m1", "r1")
                    .tokens(11, 5, 3, 2)
                    .model("x"),
                FactSpec::transcript("m2", "r1")
                    .tokens(12, 5, 3, 2)
                    .model("y"),
            ],
            &differing,
        );
        let call = calls.iter().next().expect("one call");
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
            ]
        );
    }

    // ---- standing -------------------------------------------------------

    #[test]
    fn a_call_in_both_paths_with_no_finding_agrees() {
        let call = only_call(&[FactSpec::event("r1"), FactSpec::transcript("m1", "r1")]);
        assert_eq!(call.presence(), Presence::Both);
        assert!(call.findings().is_empty());
        assert_eq!(call.standing(), Standing::Agrees);
    }

    #[test]
    fn a_call_in_one_path_stands_by_its_path_even_without_findings() {
        let event = only_call(&[FactSpec::event("r1")]);
        assert!(event.findings().is_empty());
        assert_eq!(event.standing(), Standing::EventOnly);
        let transcript = only_call(&[FactSpec::transcript("m1", "r1")]);
        assert!(transcript.findings().is_empty());
        assert_eq!(transcript.standing(), Standing::TranscriptOnly);
    }

    #[test]
    fn a_call_in_one_path_stands_by_its_path_with_a_finding_too() {
        let event = only_call(&[FactSpec::event("r1").tokens(1, 1, 1, 2).split(1, 2)]);
        assert!(!event.findings().is_empty());
        assert_eq!(event.standing(), Standing::EventOnly);
        let transcript = only_call(&[
            FactSpec::transcript("m1", "r1"),
            FactSpec::transcript("m2", "r1"),
        ]);
        assert!(!transcript.findings().is_empty());
        assert_eq!(transcript.standing(), Standing::TranscriptOnly);
    }

    #[test]
    fn a_call_in_both_paths_with_a_finding_has_findings() {
        let call = only_call(&[
            FactSpec::event("r1").tokens(1, 1, 1, 1),
            FactSpec::transcript("m1", "r1").tokens(2, 1, 1, 1),
        ]);
        assert_eq!(call.presence(), Presence::Both);
        assert_eq!(call.standing(), Standing::BothWithFindings);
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
