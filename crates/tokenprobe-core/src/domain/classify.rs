//! Classification: each call put on two axes, the kind of work and direct or
//! indirect, by rules that have a version, what no rule covers left
//! unclassified, and what a rule reads that no event observed put in a place of
//! its own, not observed (REQ-22, REQ-23, REQ-25, REQ-26, REQ-31; ADR-27,
//! ADR-89).
//!
//! ```text
//! ClassRules { reference, kinds, kind rows, share rows }
//!
//! a call ─> Purpose::of(call kind)   NotObserved | NotStated | Stated(label)
//!        ─> CallTraits { run, agent names, model, purpose, label }
//!   Condition::holds(traits)  a member that reads the purpose is
//!     Stated(p)      holds when p is the label, fails when it is not
//!     NotStated      fails (the event said nothing, and that was observed)
//!     NotObserved    undecided
//!     the others hold or fail; a condition fails when one member fails,
//!     is undecided when none fails and one is undecided, and holds otherwise
//!   ClassRules::classify(traits)    each axis: the rows in order, to the first
//!                                   that does not fail
//!     that row holds        -> AxisPlace::Row { slot, row }
//!     that row is undecided -> AxisPlace::NotObserved
//!     every row fails       -> AxisPlace::Unclassified
//!
//! Classified::of(calls, agents, labels, rules, pricing)
//!   each call: its Classification, with its agent names (kept: the one map)
//!   each session with a call: its label now             (kept: labels)
//!   Totals::split_calls by kind, and by share           (each adds up to the
//!                                                        whole, not observed
//!                                                        included)
//!   each run: the places of its calls                   -> RunKind::One | Mixed
//! ClassAccount::of(calls, ..)   Classified::of, with the calls and the rules kept
//! ```
//!
//! Outcome yield per kind of work (REQ-26, TERM-10) is made from a
//! `Classified` (the one map, not public) and an outcome account by
//! [`crate::domain::classed::ClassedOutcomes`], and the calls as they were sorted
//! are read from the same map by [`crate::domain::sorted::SortedEntries`].
//!
//! A condition is the conjunction of its members, and holds when every member
//! it names holds of the call; it names one member or more, so no row holds of
//! every call and nothing is folded into a kind by a row that says nothing
//! (REQ-25).
//!
//! Invariants:
//!
//! - Whether one condition holds of a call is [`Condition::holds`] alone, and
//!   which place a call has on one axis is [`ClassRules::classify`] alone.
//!   They read what [`CallTraits`] carries and nothing else: no content of the
//!   work (REQ-35).
//! - A call no row of an axis covers is unclassified on that axis, never given
//!   a kind or a share by default (REQ-25).
//! - What no event observed is not a purpose that was not stated: a row that
//!   reads the purpose never fails of a call whose purpose was not observed
//!   because of it, so a later row never gives that call a place the purpose
//!   could have overruled. The call is put in the place `NotObserved`
//!   (REQ-25, REQ-31).
//! - The place of each call is worked out once, in `Classified::of`, into one
//!   map. The totals of each axis, the kind of each run and the lines of the
//!   calls as they were sorted are made from that map and from no other
//!   (REQ-13).
//! - The parts of each axis add up to the whole, the part `NotObserved`
//!   included: every call is put in exactly one part, in one loop
//!   ([`crate::domain::totals::Totals::split_calls`]).
//! - A run is mixed when its calls were given two kinds or more that were
//!   observed (unclassified counted as one). A run with at most one such kind
//!   and a call not observed is `NotObserved` on the axis of kinds: the call
//!   not observed could be of that kind or of another.
//! - Nothing classified is kept beyond an account: the same calls under changed
//!   rules give a changed classification (REQ-23).
//! - A call whose observations name two agents is covered by no row that names
//!   an agent: which agent it was is not known.
//!
//! # Errors
//!
//! [`ClassRulesError`] says why rules cannot be made; each variant's message
//! says what to change.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::{Call, Calls};
use crate::domain::ids::{ModelId, RequestId, SessionId, id_newtype};
use crate::domain::kind::{CallKind, KindLabel};
use crate::domain::label::{LabelText, Labels};
use crate::domain::observation::{Run, RunRef};
use crate::domain::price::{Pricing, TableDate};
use crate::domain::totals::{CallSplit, ScopeView, Totals, TotalsError};

id_newtype!(
    /// The name of a kind of work, as the rules list it.
    KindName
);
id_newtype!(
    /// The name an agent was started under (its type), as an adapter reads it.
    /// A name the provider gives every agent alike is not an agent's name.
    AgentName
);
id_newtype!(
    /// The name of a set of rules across its versions.
    RulesId
);
id_newtype!(
    /// The name of one writing of a set of rules.
    RulesVersion
);

/// The SHA-256 of the bytes of a rules file, which tells two writings of one id
/// and version apart (ADR-47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RulesDigest([u8; 32]);

impl RulesDigest {
    /// The digest whose bytes are `bytes`.
    pub fn from_sha256(bytes: &[u8; 32]) -> Self {
        Self(*bytes)
    }

    /// The digest in lower-case hexadecimal.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// What names a set of rules: its id, its version, the day it was written and
/// the digest of its bytes (REQ-23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesRef {
    id: RulesId,
    version: RulesVersion,
    date: TableDate,
    digest: RulesDigest,
}

impl RulesRef {
    /// The reference of a set of rules.
    pub fn new(id: RulesId, version: RulesVersion, date: TableDate, digest: RulesDigest) -> Self {
        Self {
            id,
            version,
            date,
            digest,
        }
    }

    /// Its id.
    pub fn id(&self) -> &RulesId {
        &self.id
    }

    /// Its version.
    pub fn version(&self) -> &RulesVersion {
        &self.version
    }

    /// The day it was written.
    pub fn date(&self) -> TableDate {
        self.date
    }

    /// The digest of its bytes.
    pub fn digest(&self) -> &RulesDigest {
        &self.digest
    }
}

/// Whether a call's cost is traced to the work it does (direct) or is made
/// around it (indirect).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Share {
    /// Traced to the work.
    Direct,
    /// Made around the work.
    Indirect,
}

impl Share {
    /// Both shares, in order.
    pub const ALL: [Share; 2] = [Share::Direct, Share::Indirect];
}

/// Where a call's run sits, for a rule: the main run or an agent's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunPlace {
    /// The main run of a session.
    Main,
    /// An agent's run.
    Agent,
}

impl RunPlace {
    /// Both places, in order.
    pub const ALL: [RunPlace; 2] = [RunPlace::Main, RunPlace::Agent];
}

/// What a call was for, as a rule reads it: the event's words, the event's
/// silence, or no event at all (REQ-25, REQ-31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose<'a> {
    /// No event observed the call: what it was for was not observed.
    NotObserved,
    /// An event observed the call and stated no purpose.
    NotStated,
    /// The event stated this.
    Stated(&'a KindLabel),
}

impl<'a> Purpose<'a> {
    /// The one reading of a call's kind as a purpose.
    pub fn of(kind: &'a CallKind) -> Purpose<'a> {
        match kind {
            CallKind::NoEvent => Purpose::NotObserved,
            CallKind::Event(event) => match event.label() {
                Some(label) => Purpose::Stated(label),
                None => Purpose::NotStated,
            },
        }
    }
}

/// What a rule can read of a call: no content of the work.
#[derive(Debug, Clone, Copy)]
pub struct CallTraits<'a> {
    /// Where its run sits.
    pub run: RunPlace,
    /// The names of the agent its observations carry: none, one, or more when
    /// they do not agree.
    pub agents: &'a BTreeSet<AgentName>,
    /// The model it used.
    pub model: &'a ModelId,
    /// What it was for: not observed, not stated by its event, or stated.
    pub purpose: Purpose<'a>,
    /// The label its session has now.
    pub label: Option<&'a LabelText>,
}

/// Whether a condition holds of a call: it holds, it fails, or what it rests
/// on was not observed (REQ-25, REQ-31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Truth {
    /// Every member the condition names holds.
    Holds,
    /// A member the condition names fails, whatever the others are.
    Fails,
    /// No member fails, and a member rests on what no event observed.
    Undecided,
}

impl Truth {
    /// The conjunction of members: a member that fails fails the whole, a member
    /// that is undecided leaves it undecided unless another fails, and it holds
    /// when every member holds.
    fn all(members: impl IntoIterator<Item = Truth>) -> Truth {
        members
            .into_iter()
            .fold(Truth::Holds, |whole, member| match (whole, member) {
                (Truth::Fails, _) | (_, Truth::Fails) => Truth::Fails,
                (Truth::Undecided, _) | (_, Truth::Undecided) => Truth::Undecided,
                (Truth::Holds, Truth::Holds) => Truth::Holds,
            })
    }

    /// A member that holds or fails, as `holds` says.
    fn decided(holds: bool) -> Truth {
        if holds { Truth::Holds } else { Truth::Fails }
    }
}

/// The members of a condition, each a test of one trait. Every member named
/// must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    run: Option<RunPlace>,
    agent: Option<AgentName>,
    model: Option<ModelId>,
    model_prefix: Option<String>,
    purpose: Option<KindLabel>,
    label: Option<LabelText>,
}

/// The members a condition is made of; each `None` when it is not named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConditionParts {
    /// The run is in this place.
    pub run: Option<RunPlace>,
    /// The call's observations name exactly this agent.
    pub agent: Option<AgentName>,
    /// The model is exactly this one.
    pub model: Option<ModelId>,
    /// The model's name starts with this text.
    pub model_prefix: Option<String>,
    /// The call's event says it was for exactly this.
    pub purpose: Option<KindLabel>,
    /// The session's label is exactly this one.
    pub label: Option<LabelText>,
}

impl Condition {
    /// The condition made of `parts`.
    ///
    /// # Errors
    ///
    /// [`ClassRulesError::EmptyCondition`] when no member is named (`row` is
    /// the row, `axis` its list), and [`ClassRulesError::EmptyPrefix`] when
    /// `model_prefix` is empty.
    pub fn new(
        parts: ConditionParts,
        axis: Axis,
        row: usize,
    ) -> Result<Condition, ClassRulesError> {
        let ConditionParts {
            run,
            agent,
            model,
            model_prefix,
            purpose,
            label,
        } = parts;
        if run.is_none()
            && agent.is_none()
            && model.is_none()
            && model_prefix.is_none()
            && purpose.is_none()
            && label.is_none()
        {
            return Err(ClassRulesError::EmptyCondition { axis, row });
        }
        if model_prefix.as_deref() == Some("") {
            return Err(ClassRulesError::EmptyPrefix { axis, row });
        }
        Ok(Condition {
            run,
            agent,
            model,
            model_prefix,
            purpose,
            label,
        })
    }

    /// The members named.
    pub fn parts(&self) -> ConditionParts {
        ConditionParts {
            run: self.run,
            agent: self.agent.clone(),
            model: self.model.clone(),
            model_prefix: self.model_prefix.clone(),
            purpose: self.purpose.clone(),
            label: self.label.clone(),
        }
    }

    /// Whether the condition holds of `traits`: the one place that says it.
    ///
    /// A member not named holds. A member that reads the purpose holds of a
    /// purpose stated as it says and fails of another, fails of a call whose
    /// event stated none, and is undecided of a call no event observed. The
    /// condition fails when a member fails, is otherwise undecided when a
    /// member is, and holds when every member holds.
    pub fn holds(&self, traits: &CallTraits<'_>) -> Truth {
        let purpose = match &self.purpose {
            None => Truth::Holds,
            Some(wanted) => match traits.purpose {
                Purpose::Stated(stated) => Truth::decided(stated == wanted),
                Purpose::NotStated => Truth::Fails,
                Purpose::NotObserved => Truth::Undecided,
            },
        };
        // A member not named holds.
        Truth::all([
            Truth::decided(self.run.is_none_or(|run| run == traits.run)),
            Truth::decided(
                self.agent
                    .as_ref()
                    .is_none_or(|agent| traits.agents.len() == 1 && traits.agents.contains(agent)),
            ),
            Truth::decided(
                self.model
                    .as_ref()
                    .is_none_or(|model| model == traits.model),
            ),
            Truth::decided(
                self.model_prefix
                    .as_ref()
                    .is_none_or(|prefix| traits.model.as_str().starts_with(prefix.as_str())),
            ),
            purpose,
            Truth::decided(
                self.label
                    .as_ref()
                    .is_none_or(|label| traits.label == Some(label)),
            ),
        ])
    }
}

/// Which list of rows a row is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// The rows that give a kind of work.
    Kind,
    /// The rows that give direct or indirect.
    Share,
}

impl Axis {
    /// The name of the list in the file and in messages.
    pub fn list_name(self) -> &'static str {
        match self {
            Axis::Kind => "kind_rules",
            Axis::Share => "share_rules",
        }
    }
}

/// One row that gives a kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindRule {
    when: Condition,
    kind: KindName,
}

impl KindRule {
    /// The row: when `when` holds, the call is of `kind`.
    pub fn new(when: Condition, kind: KindName) -> Self {
        Self { when, kind }
    }

    /// Its condition.
    pub fn when(&self) -> &Condition {
        &self.when
    }

    /// The kind it gives.
    pub fn kind(&self) -> &KindName {
        &self.kind
    }
}

/// One row that gives a share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareRule {
    when: Condition,
    share: Share,
}

impl ShareRule {
    /// The row: when `when` holds, the call's share is `share`.
    pub fn new(when: Condition, share: Share) -> Self {
        Self { when, share }
    }

    /// Its condition.
    pub fn when(&self) -> &Condition {
        &self.when
    }

    /// The share it gives.
    pub fn share(&self) -> Share {
        self.share
    }
}

/// Why rules cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClassRulesError {
    /// The list of kinds is empty.
    #[error("`kinds` lists no kind; list the kinds the rows give")]
    NoKind,
    /// A kind is named as a place that is not a kind (ADR-100).
    #[error("{}", reserved_kind_reason(*.index, .kind.as_str()))]
    ReservedKind {
        /// The kind, counted from 0 in the list.
        index: usize,
        /// The kind.
        kind: KindName,
    },
    /// A kind is listed twice.
    #[error("`kinds` lists \"{}\" twice; list each kind once", .0.as_str())]
    DuplicateKind(KindName),
    /// A row gives a kind the list does not have.
    #[error(
        "`kind_rules[{row}]` gives \"{}\", which `kinds` does not list; list it, or give a listed kind",
        .kind.as_str()
    )]
    UnlistedKind {
        /// The row, counted from 0.
        row: usize,
        /// The kind.
        kind: KindName,
    },
    /// A row names no member, and would hold of every call.
    #[error("`{}[{row}].when` names no member; name one or more, since a row that holds of every call would fold what no other row covers into it", .axis.list_name())]
    EmptyCondition {
        /// The list.
        axis: Axis,
        /// The row, counted from 0.
        row: usize,
    },
    /// A prefix of a model's name is empty.
    #[error("`{}[{row}].when.model_prefix` is empty; write the start of a model's name", .axis.list_name())]
    EmptyPrefix {
        /// The list.
        axis: Axis,
        /// The row, counted from 0.
        row: usize,
    },
}

/// A place on the axis of kinds that is not a kind: a call no row covers, a
/// call a row could not be read against, a run of several kinds, a judged
/// commit whose run has no call in range. Each has a name, written in the
/// column where the names of the kinds are written, so no kind may have it
/// (ADR-100): the places of one axis have one name each, as two kinds do
/// ([`ClassRulesError::DuplicateKind`]). Every place of the axis is a kind or
/// one of these ([`KindPlace`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotAKind {
    /// No row covers the call ([`KindSlot::Unclassified`]).
    Unclassified,
    /// What a row read was not observed ([`KindSlot::NotObserved`], ADR-89).
    NotObserved,
    /// The calls of the run are in two places or more ([`RunKind::Mixed`]).
    Mixed,
    /// The judged commit's run has no call in range
    /// ([`crate::domain::classed::UnitKind::NoCalls`]).
    NoCalls,
}

impl NotAKind {
    /// Every place that is not a kind, in the order the output writes them
    /// after the kinds.
    pub const ALL: [NotAKind; 4] = [
        Self::Unclassified,
        Self::NotObserved,
        Self::Mixed,
        Self::NoCalls,
    ];

    /// The name of the place: the one place it is written (ADR-100).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unclassified => "unclassified",
            Self::NotObserved => "not_observed",
            Self::Mixed => "mixed",
            Self::NoCalls => "no_calls",
        }
    }

    /// The place named `text`, none when no place that is not a kind has that
    /// name.
    pub fn named(text: &str) -> Option<NotAKind> {
        Self::ALL.into_iter().find(|place| place.name() == text)
    }
}

/// What a place on the axis of kinds is: a kind the rules list, by its index in
/// [`ClassRules::kinds`], or a place that is not a kind. Every place type of the
/// axis comes to one of these by an exhaustive match, so a place added later
/// does not compile until it is told to be one or the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindPlace {
    /// The kind at this index of the rules.
    Kind(usize),
    /// A place that is not a kind.
    NotAKind(NotAKind),
}

/// Why a kind may not be named as the output names a place that is not a kind:
/// the text of [`ClassRulesError::ReservedKind`], which the reader of a rules
/// file also gives, before it makes the name, for `kinds[index]` of `text`.
pub(crate) fn reserved_kind_reason(index: usize, text: &str) -> String {
    format!(
        "`kinds[{index}]` is \"{text}\", which the output writes for what no kind is; \
         give the kind another name"
    )
}

/// Where a call is on the axis of kinds: a kind, by its place in the list of
/// kinds, unclassified, or not observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KindSlot {
    /// The kind at this place of [`ClassRules::kinds`].
    Kind(usize),
    /// No row covers the call.
    Unclassified,
    /// A row that reads what no event observed comes before any row that holds
    /// of the call: which kind it is was not observed (ADR-89). Not a kind, and
    /// not unclassified.
    NotObserved,
}

impl KindSlot {
    /// What the place is (exhaustive): `Kind(i)` is the kind `i`, `Unclassified`
    /// and `NotObserved` are places that are not a kind.
    pub const fn place(self) -> KindPlace {
        match self {
            Self::Kind(index) => KindPlace::Kind(index),
            Self::Unclassified => KindPlace::NotAKind(NotAKind::Unclassified),
            Self::NotObserved => KindPlace::NotAKind(NotAKind::NotObserved),
        }
    }
}

/// Where a call is on the axis of shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShareSlot {
    /// The share a row gave.
    Share(Share),
    /// No row covers the call.
    Unclassified,
    /// A row that reads what no event observed comes before any row that holds
    /// of the call: its share was not observed (ADR-89).
    NotObserved,
}

impl ShareSlot {
    /// Every place, in order.
    pub const ALL: [ShareSlot; 4] = [
        ShareSlot::Share(Share::Direct),
        ShareSlot::Share(Share::Indirect),
        ShareSlot::Unclassified,
        ShareSlot::NotObserved,
    ];
}

/// Where a call is on one axis of classification (the kind or the share), with
/// the row that put it there: a row is there exactly when a row gave the place.
/// Not where a run sits, which is [`RunPlace`]; the name says the axis for that
/// reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisPlace<S> {
    /// The row, counted from 0, gave this place.
    Row {
        /// The place the row gave.
        slot: S,
        /// The row, counted from 0.
        row: usize,
    },
    /// Every row of the axis fails of the call.
    Unclassified,
    /// The first row that does not fail is undecided of the call: it rests on
    /// what no event observed.
    NotObserved,
}

impl<S: Copy> AxisPlace<S> {
    /// The row that gave the place, none when no row did.
    pub fn row(self) -> Option<usize> {
        match self {
            AxisPlace::Row { row, .. } => Some(row),
            AxisPlace::Unclassified | AxisPlace::NotObserved => None,
        }
    }
}

/// Where a call is on both axes, with the rows that put it there. Only
/// [`ClassRules::classify`] makes one, so a place has a row exactly when it is
/// neither unclassified nor not observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    /// The kind, by its place in the list of kinds.
    kind: AxisPlace<usize>,
    share: AxisPlace<Share>,
}

impl Classification {
    /// Its kind.
    pub fn kind(&self) -> KindSlot {
        match self.kind {
            AxisPlace::Row { slot, .. } => KindSlot::Kind(slot),
            AxisPlace::Unclassified => KindSlot::Unclassified,
            AxisPlace::NotObserved => KindSlot::NotObserved,
        }
    }

    /// The kind row that gave it, none when unclassified or not observed.
    pub fn kind_row(&self) -> Option<usize> {
        self.kind.row()
    }

    /// Its share.
    pub fn share(&self) -> ShareSlot {
        match self.share {
            AxisPlace::Row { slot, .. } => ShareSlot::Share(slot),
            AxisPlace::Unclassified => ShareSlot::Unclassified,
            AxisPlace::NotObserved => ShareSlot::NotObserved,
        }
    }

    /// The share row that gave it, none when unclassified or not observed.
    pub fn share_row(&self) -> Option<usize> {
        self.share.row()
    }
}

/// A set of rules: the kinds, and the rows of each axis, read in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassRules {
    reference: RulesRef,
    kinds: Vec<KindName>,
    kind_rows: Vec<KindRule>,
    share_rows: Vec<ShareRule>,
}

impl ClassRules {
    /// The rules named `reference`.
    ///
    /// # Errors
    ///
    /// [`ClassRulesError::NoKind`], [`ClassRulesError::ReservedKind`] (a kind
    /// named as a place that is not a kind, ADR-100, checked before the same
    /// kind is checked for being listed twice), [`ClassRulesError::DuplicateKind`]
    /// and [`ClassRulesError::UnlistedKind`]: the list of kinds and the kinds the
    /// rows give do not fit.
    pub fn new(
        reference: RulesRef,
        kinds: Vec<KindName>,
        kind_rows: Vec<KindRule>,
        share_rows: Vec<ShareRule>,
    ) -> Result<ClassRules, ClassRulesError> {
        if kinds.is_empty() {
            return Err(ClassRulesError::NoKind);
        }
        let mut seen = BTreeSet::new();
        for (index, kind) in kinds.iter().enumerate() {
            if NotAKind::named(kind.as_str()).is_some() {
                return Err(ClassRulesError::ReservedKind {
                    index,
                    kind: kind.clone(),
                });
            }
            if !seen.insert(kind) {
                return Err(ClassRulesError::DuplicateKind(kind.clone()));
            }
        }
        for (row, rule) in kind_rows.iter().enumerate() {
            if !seen.contains(&rule.kind) {
                return Err(ClassRulesError::UnlistedKind {
                    row,
                    kind: rule.kind.clone(),
                });
            }
        }
        Ok(ClassRules {
            reference,
            kinds,
            kind_rows,
            share_rows,
        })
    }

    /// What names the rules.
    pub fn reference(&self) -> &RulesRef {
        &self.reference
    }

    /// The kinds, in the order listed.
    pub fn kinds(&self) -> &[KindName] {
        &self.kinds
    }

    /// The rows that give a kind, in order.
    pub fn kind_rows(&self) -> &[KindRule] {
        &self.kind_rows
    }

    /// The rows that give a share, in order.
    pub fn share_rows(&self) -> &[ShareRule] {
        &self.share_rows
    }

    /// The kind at `slot`, none for unclassified and for not observed.
    pub fn kind_name(&self, slot: KindSlot) -> Option<&KindName> {
        match slot.place() {
            KindPlace::Kind(index) => self.kinds.get(index),
            KindPlace::NotAKind(_) => None,
        }
    }

    /// Every place on the axis of kinds: each kind in order, then unclassified,
    /// then not observed.
    pub fn kind_slots(&self) -> impl Iterator<Item = KindSlot> + '_ {
        (0..self.kinds.len())
            .map(KindSlot::Kind)
            .chain([KindSlot::Unclassified, KindSlot::NotObserved])
    }

    /// Where a call with `traits` is on both axes: the one place it is decided.
    ///
    /// On each axis the rows are read in order, to the first that does not
    /// fail of the call. A row that holds gives its place; a row that is
    /// undecided, because it reads what no event observed, gives
    /// [`AxisPlace::NotObserved`], since whether it holds would change the
    /// place; and when every row fails the call is unclassified.
    pub fn classify(&self, traits: &CallTraits<'_>) -> Classification {
        // `new` checked that every row's kind is listed, so a row that holds
        // always has a place; the `None` of a place is never taken.
        let kind = place(
            self.kind_rows.iter().map(|rule| {
                let slot = self.kinds.iter().position(|k| k == &rule.kind);
                (&rule.when, slot)
            }),
            traits,
        );
        let share = place(
            self.share_rows
                .iter()
                .map(|rule| (&rule.when, Some(rule.share))),
            traits,
        );
        Classification { kind, share }
    }
}

/// The place of a call on one axis: the first row of `rows` that does not fail
/// decides it. Called by [`ClassRules::classify`] alone.
fn place<'r, S>(
    rows: impl Iterator<Item = (&'r Condition, Option<S>)>,
    traits: &CallTraits<'_>,
) -> AxisPlace<S> {
    for (row, (when, slot)) in rows.enumerate() {
        match when.holds(traits) {
            Truth::Fails => {}
            Truth::Holds => {
                return match slot {
                    Some(slot) => AxisPlace::Row { slot, row },
                    None => AxisPlace::Unclassified,
                };
            }
            Truth::Undecided => return AxisPlace::NotObserved,
        }
    }
    AxisPlace::Unclassified
}

/// The kind of a run: the one kind of all its calls, or several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunKind {
    /// Every call of the run is in this place on the axis of kinds; or, as
    /// [`KindSlot::NotObserved`], a call not observed leaves the kind of the
    /// run open and the other calls were given no two places.
    One(KindSlot),
    /// The calls of the run were given two places or more that were observed.
    Mixed,
}

impl RunKind {
    /// What the kind of the run is (exhaustive): its one place, or `Mixed`.
    pub const fn place(self) -> KindPlace {
        match self {
            Self::One(slot) => slot.place(),
            Self::Mixed => KindPlace::NotAKind(NotAKind::Mixed),
        }
    }
}

/// The places of the calls of one run on the axis of kinds, and the one rule
/// that gives the run its kind. Made by [`Classified::of`] alone.
#[derive(Debug, Default)]
struct RunPlaces {
    /// The places a row gave: a kind or unclassified.
    observed: BTreeSet<KindSlot>,
    /// Whether a call of the run is not observed on the axis of kinds.
    not_observed: bool,
}

impl RunPlaces {
    fn add(&mut self, slot: KindSlot) {
        match slot {
            KindSlot::NotObserved => self.not_observed = true,
            KindSlot::Kind(_) | KindSlot::Unclassified => {
                self.observed.insert(slot);
            }
        }
    }

    /// The kind of the run: mixed when two places that were observed are in it
    /// (a call not observed cannot make them one); the one place when only it
    /// was observed and no call is left open; and not observed when a call is
    /// left open and at most one place was observed, since that call could be
    /// of the same kind or of another.
    fn kind(&self) -> RunKind {
        let mut observed = self.observed.iter();
        match (observed.next(), observed.next(), self.not_observed) {
            (Some(_), Some(_), _) => RunKind::Mixed,
            (Some(only), None, false) => RunKind::One(*only),
            (Some(_), None, true) | (None, _, _) => RunKind::One(KindSlot::NotObserved),
        }
    }
}

/// The names of the agent each call's observations carry, by request id.
pub type AgentNames = BTreeMap<RequestId, BTreeSet<AgentName>>;

/// The calls of a range sorted under a set of rules, without the calls: the one
/// map of each call's places, and what is made from it: the totals of each place
/// on each axis, the kind of each run, and the label each session with a call
/// in range has now.
///
/// Not public: the read-outs of the one map are [`ClassAccount`]'s, which keeps
/// the calls beside it, and the outcomes by kind of work are read from
/// [`crate::domain::classed::KindStates`]. Giving `Classified` a way out of the
/// crate as well would be a second set of the same read-outs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Classified {
    /// The places of each call of the range, worked out once.
    classes: BTreeMap<RequestId, Classification>,
    /// The agent names each call of the range was read with.
    agents: BTreeMap<RequestId, BTreeSet<AgentName>>,
    by_kind: CallSplit<KindSlot>,
    by_share: CallSplit<ShareSlot>,
    runs: BTreeMap<Run, RunKind>,
    labels: BTreeMap<SessionId, LabelText>,
}

impl Classified {
    /// Classifies each call of `calls` under `rules`, reading the agent names of
    /// `agents` and the labels of `labels`, and sums each place of each axis,
    /// each from the one map of the places.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: a sum does not fit, as for [`Totals::of`].
    pub(crate) fn of(
        calls: &Calls,
        agents: &AgentNames,
        labels: &Labels,
        rules: &ClassRules,
        pricing: &Pricing<'_>,
    ) -> Result<Classified, TotalsError> {
        let none = BTreeSet::new();
        let mut classes: BTreeMap<RequestId, Classification> = BTreeMap::new();
        let mut of_range: BTreeMap<RequestId, BTreeSet<AgentName>> = BTreeMap::new();
        let mut places: BTreeMap<Run, RunPlaces> = BTreeMap::new();
        let mut current: BTreeMap<SessionId, LabelText> = BTreeMap::new();
        for call in calls.iter() {
            let names = agents.get(call.request_id()).unwrap_or(&none);
            let traits = CallTraits {
                run: match call.run() {
                    RunRef::Main => RunPlace::Main,
                    RunRef::Agent { .. } => RunPlace::Agent,
                },
                agents: names,
                model: call.model(),
                purpose: Purpose::of(call.kind()),
                label: labels.of(call.session()),
            };
            let class = rules.classify(&traits);
            places.entry(call.in_run()).or_default().add(class.kind());
            classes.insert(call.request_id().clone(), class);
            of_range.insert(call.request_id().clone(), names.clone());
            if let Some(text) = labels.of(call.session()) {
                current
                    .entry(call.session().clone())
                    .or_insert_with(|| text.clone());
            }
        }
        let kind_of = |call: &Call| {
            classes
                .get(call.request_id())
                .map_or(KindSlot::Unclassified, Classification::kind)
        };
        let share_of = |call: &Call| {
            classes
                .get(call.request_id())
                .map_or(ShareSlot::Unclassified, Classification::share)
        };
        let by_kind = Totals::split_calls(calls, pricing, kind_of)?;
        let by_share = Totals::split_calls(calls, pricing, share_of)?;
        let runs = places
            .into_iter()
            .map(|(run, places)| (run, places.kind()))
            .collect();
        Ok(Classified {
            classes,
            agents: of_range,
            by_kind,
            by_share,
            runs,
            labels: current,
        })
    }

    /// The kind of `call`: the one it was put in when this was made,
    /// unclassified when the call was not among those calls.
    pub fn kind_of(&self, call: &Call) -> KindSlot {
        self.classes
            .get(call.request_id())
            .map_or(KindSlot::Unclassified, Classification::kind)
    }

    /// What was decided of `call` when this was made: its places on both axes
    /// with the rows that gave them, the agent names it was read with, and the
    /// kind of its run. None when the call was not among those calls.
    pub(crate) fn placed(
        &self,
        call: &Call,
    ) -> Option<(Classification, &BTreeSet<AgentName>, RunKind)> {
        let class = *self.classes.get(call.request_id())?;
        let agents = self.agents.get(call.request_id())?;
        let run_kind = *self.runs.get(&call.in_run())?;
        Some((class, agents, run_kind))
    }

    /// Each session with a call in range that has a label, with the label it
    /// has now (the one the rules read), in the order of the session ids.
    pub fn labels(&self) -> impl Iterator<Item = (&SessionId, &LabelText)> + '_ {
        self.labels.iter()
    }

    /// Every call of the range: the whole of [`Classified::by_kind`], which
    /// [`Classified::by_share`] has too (one loop, the same calls, the same
    /// pricing).
    pub fn totals(&self) -> ScopeView<'_> {
        self.by_kind.all()
    }

    /// The totals of each place on the axis of kinds, not observed included;
    /// they add up to the whole.
    pub fn by_kind(&self) -> &CallSplit<KindSlot> {
        &self.by_kind
    }

    /// The totals of each place on the axis of shares, not observed included;
    /// they add up to the whole.
    pub fn by_share(&self) -> &CallSplit<ShareSlot> {
        &self.by_share
    }

    /// How many calls are in `slot` on the axis of kinds.
    pub fn kind_count(&self, slot: KindSlot) -> u64 {
        self.by_kind.part(slot).totals().calls()
    }

    /// How many calls are in `slot` on the axis of shares.
    pub fn share_count(&self, slot: ShareSlot) -> u64 {
        self.by_share.part(slot).totals().calls()
    }

    /// The kind of `run`, none when it has no call in range.
    pub fn run_kind(&self, run: &Run) -> Option<RunKind> {
        self.runs.get(run).copied()
    }

    /// Each run with a call in range, with its kind.
    pub fn runs(&self) -> impl Iterator<Item = (&Run, RunKind)> + '_ {
        self.runs.iter().map(|(run, kind)| (run, *kind))
    }
}

/// What `classes` gives: the rules, the calls of the range, and how they were
/// sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassAccount {
    rules: ClassRules,
    calls: Calls,
    classified: Classified,
}

impl ClassAccount {
    /// Classifies each call of `calls` under `rules`, reading the agent names of
    /// `agents` and the labels of `labels`, and sums each place of each axis. The
    /// account keeps the calls, so that the calls as they were sorted can be
    /// read from it.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: a sum does not fit, as for [`Totals::of`].
    pub fn of(
        calls: Calls,
        agents: &AgentNames,
        labels: &Labels,
        rules: ClassRules,
        pricing: &Pricing<'_>,
    ) -> Result<ClassAccount, TotalsError> {
        let classified = Classified::of(&calls, agents, labels, &rules, pricing)?;
        Ok(ClassAccount {
            rules,
            calls,
            classified,
        })
    }

    /// The rules.
    pub fn rules(&self) -> &ClassRules {
        &self.rules
    }

    /// The calls of the range, the ones the account was made from.
    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// How the calls were sorted: the one map every other answer of the account
    /// is read from.
    pub(crate) fn classified(&self) -> &Classified {
        &self.classified
    }

    /// The kind of `call`: the one it was put in when this account was made,
    /// unclassified when the call was not among those calls.
    pub fn kind_of(&self, call: &Call) -> KindSlot {
        self.classified.kind_of(call)
    }

    /// Each session with a call in range that has a label, with the label it
    /// has now (the one the rules read), in the order of the session ids.
    pub fn labels(&self) -> impl Iterator<Item = (&SessionId, &LabelText)> + '_ {
        self.classified.labels()
    }

    /// Every call of the range: the whole of [`ClassAccount::by_kind`], which
    /// [`ClassAccount::by_share`] has too (one loop, the same calls, the same
    /// pricing).
    pub fn totals(&self) -> ScopeView<'_> {
        self.classified.totals()
    }

    /// The totals of each place on the axis of kinds, not observed included;
    /// they add up to the whole.
    pub fn by_kind(&self) -> &CallSplit<KindSlot> {
        self.classified.by_kind()
    }

    /// The totals of each place on the axis of shares, not observed included;
    /// they add up to the whole.
    pub fn by_share(&self) -> &CallSplit<ShareSlot> {
        self.classified.by_share()
    }

    /// How many calls are in `slot` on the axis of kinds.
    pub fn kind_count(&self, slot: KindSlot) -> u64 {
        self.classified.kind_count(slot)
    }

    /// How many calls are in `slot` on the axis of shares.
    pub fn share_count(&self, slot: ShareSlot) -> u64 {
        self.classified.share_count(slot)
    }

    /// The kind of `run`, none when it has no call in range.
    pub fn run_kind(&self, run: &Run) -> Option<RunKind> {
        self.classified.run_kind(run)
    }

    /// Each run with a call in range, with its kind.
    pub fn runs(&self) -> impl Iterator<Item = (&Run, RunKind)> + '_ {
        self.classified.runs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::kind::EventKind;
    use crate::domain::label::{KeptLabel, LabelKey, SessionLabel};
    use crate::domain::observation::Parent;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::time::Timestamp;

    fn reference() -> RulesRef {
        RulesRef::new(
            RulesId::try_from("test-rules").expect("valid"),
            RulesVersion::try_from("1").expect("valid"),
            TableDate::new(20_800).expect("in range"),
            RulesDigest::from_sha256(&[7; 32]),
        )
    }

    fn kind(name: &str) -> KindName {
        KindName::try_from(name).expect("valid")
    }

    fn when(parts: ConditionParts) -> Condition {
        Condition::new(parts, Axis::Kind, 0).expect("a condition")
    }

    fn rules() -> ClassRules {
        ClassRules::new(
            reference(),
            vec![kind("fix"), kind("research"), kind("conversation")],
            vec![
                KindRule::new(
                    when(ConditionParts {
                        label: Some(LabelText::try_from("fix").expect("valid")),
                        ..ConditionParts::default()
                    }),
                    kind("fix"),
                ),
                KindRule::new(
                    when(ConditionParts {
                        agent: Some(AgentName::try_from("Explore").expect("valid")),
                        ..ConditionParts::default()
                    }),
                    kind("research"),
                ),
                KindRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Main),
                        model_prefix: Some("claude-fable".to_owned()),
                        ..ConditionParts::default()
                    }),
                    kind("conversation"),
                ),
            ],
            vec![
                ShareRule::new(
                    when(ConditionParts {
                        purpose: Some(KindLabel::new("compact")),
                        ..ConditionParts::default()
                    }),
                    Share::Indirect,
                ),
                ShareRule::new(
                    when(ConditionParts {
                        run: Some(RunPlace::Main),
                        ..ConditionParts::default()
                    }),
                    Share::Direct,
                ),
            ],
        )
        .expect("rules")
    }

    fn traits<'a>(
        run: RunPlace,
        agents: &'a BTreeSet<AgentName>,
        model: &'a ModelId,
        purpose: Purpose<'a>,
        label: Option<&'a LabelText>,
    ) -> CallTraits<'a> {
        CallTraits {
            run,
            agents,
            model,
            purpose,
            label,
        }
    }

    #[test]
    fn each_row_gives_its_kind_and_the_first_that_holds_decides() {
        let rules = rules();
        let none = BTreeSet::new();
        let explore: BTreeSet<AgentName> = [AgentName::try_from("Explore").expect("valid")].into();
        let fable = ModelId::try_from("claude-fable-5-2").expect("valid");
        let label = LabelText::try_from("fix").expect("valid");

        let said_nothing = Purpose::NotStated;

        let by_label = rules.classify(&traits(
            RunPlace::Main,
            &none,
            &fable,
            said_nothing,
            Some(&label),
        ));
        assert_eq!(by_label.kind(), KindSlot::Kind(0));
        assert_eq!(by_label.kind_row(), Some(0));

        let by_agent = rules.classify(&traits(
            RunPlace::Agent,
            &explore,
            &fable,
            said_nothing,
            None,
        ));
        assert_eq!(by_agent.kind(), KindSlot::Kind(1));
        assert_eq!(by_agent.kind_row(), Some(1));

        let by_model = rules.classify(&traits(RunPlace::Main, &none, &fable, said_nothing, None));
        assert_eq!(by_model.kind(), KindSlot::Kind(2));
        assert_eq!(by_model.share(), ShareSlot::Share(Share::Direct));
        assert_eq!(by_model.share_row(), Some(1));

        let compacting = KindLabel::new("compact");
        let compact = rules.classify(&traits(
            RunPlace::Main,
            &none,
            &fable,
            Purpose::Stated(&compacting),
            None,
        ));
        assert_eq!(compact.share(), ShareSlot::Share(Share::Indirect));
        assert_eq!(compact.share_row(), Some(0));
    }

    #[test]
    fn what_no_row_covers_is_unclassified_on_that_axis() {
        let rules = rules();
        let none = BTreeSet::new();
        let opus = ModelId::try_from("claude-opus-5-5").expect("valid");
        let class = rules.classify(&traits(
            RunPlace::Agent,
            &none,
            &opus,
            Purpose::NotStated,
            None,
        ));
        assert_eq!(class.kind(), KindSlot::Unclassified);
        assert_eq!(class.kind_row(), None);
        assert_eq!(class.share(), ShareSlot::Unclassified);
        assert_eq!(class.share_row(), None);
        assert_eq!(rules.kind_name(KindSlot::Unclassified), None);
    }

    #[test]
    fn a_call_whose_observations_name_two_agents_is_covered_by_no_agent_row() {
        let rules = rules();
        let two: BTreeSet<AgentName> = [
            AgentName::try_from("Explore").expect("valid"),
            AgentName::try_from("Plan").expect("valid"),
        ]
        .into();
        let opus = ModelId::try_from("claude-opus-5-5").expect("valid");
        assert_eq!(
            rules
                .classify(&traits(
                    RunPlace::Agent,
                    &two,
                    &opus,
                    Purpose::NotStated,
                    None
                ))
                .kind(),
            KindSlot::Unclassified
        );
    }

    /// The refusal of a kind listed twice.
    fn duplicate_kind(name: &str) -> ClassRulesError {
        ClassRulesError::DuplicateKind(kind(name))
    }

    /// The refusal of a row that gives a kind the list does not have.
    fn unlisted_kind(row: usize, name: &str) -> ClassRulesError {
        ClassRulesError::UnlistedKind {
            row,
            kind: kind(name),
        }
    }

    /// Whether `condition` holds of a call in the main run, of a model, with no
    /// agent and no label, whose event is of `kind`: the purpose is read from
    /// the kind, as `ClassRules::classify` reads it.
    fn holds_of_the_purpose_of(condition: &Condition, kind: &CallKind) -> Truth {
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-fable-5-2").expect("valid");
        condition.holds(&traits(
            RunPlace::Main,
            &none,
            &model,
            Purpose::of(kind),
            None,
        ))
    }

    fn event_stating(word: &str) -> CallKind {
        CallKind::Event(EventKind::Unlisted(KindLabel::new(word)))
    }

    #[test]
    fn a_purpose_holds_only_of_the_exact_words_the_event_stated() {
        let asks = |word: &str| {
            when(ConditionParts {
                purpose: Some(KindLabel::new(word)),
                ..ConditionParts::default()
            })
        };
        let compact = asks("compact");
        assert_eq!(
            holds_of_the_purpose_of(&compact, &event_stating("compact")),
            Truth::Holds
        );
        // A word that differs only in case is another word.
        assert_eq!(
            holds_of_the_purpose_of(&compact, &event_stating("Compact")),
            Truth::Fails
        );
        // The empty label is a label: an event that states it holds of a row
        // that asks for it, and not of a row that asks for another word.
        let empty = asks("");
        assert_eq!(
            holds_of_the_purpose_of(&empty, &event_stating("")),
            Truth::Holds
        );
        assert_eq!(
            holds_of_the_purpose_of(&empty, &event_stating("compact")),
            Truth::Fails
        );
        assert_eq!(
            holds_of_the_purpose_of(&compact, &event_stating("")),
            Truth::Fails
        );
    }

    #[test]
    fn what_a_refused_set_of_rules_says_is_pinned_word_for_word() {
        assert_eq!(
            duplicate_kind("a").to_string(),
            "`kinds` lists \"a\" twice; list each kind once"
        );
        assert_eq!(
            unlisted_kind(0, "b").to_string(),
            "`kind_rules[0]` gives \"b\", which `kinds` does not list; list it, or give a \
             listed kind"
        );
    }

    #[test]
    fn rules_that_do_not_fit_are_refused() {
        assert_eq!(
            ClassRules::new(reference(), vec![], vec![], vec![]),
            Err(ClassRulesError::NoKind)
        );
        assert_eq!(
            ClassRules::new(reference(), vec![kind("a"), kind("a")], vec![], vec![]),
            Err(duplicate_kind("a"))
        );
        let row = KindRule::new(
            when(ConditionParts {
                run: Some(RunPlace::Main),
                ..ConditionParts::default()
            }),
            kind("b"),
        );
        assert_eq!(
            ClassRules::new(reference(), vec![kind("a")], vec![row], vec![]),
            Err(unlisted_kind(0, "b"))
        );
        assert_eq!(
            Condition::new(ConditionParts::default(), Axis::Share, 3),
            Err(ClassRulesError::EmptyCondition {
                axis: Axis::Share,
                row: 3
            })
        );
        assert_eq!(
            Condition::new(
                ConditionParts {
                    model_prefix: Some(String::new()),
                    ..ConditionParts::default()
                },
                Axis::Kind,
                1
            ),
            Err(ClassRulesError::EmptyPrefix {
                axis: Axis::Kind,
                row: 1
            })
        );
    }

    #[test]
    fn the_places_that_are_not_a_kind_have_one_name_each_and_are_found_by_it() {
        let names: Vec<&str> = NotAKind::ALL.iter().map(|place| place.name()).collect();
        assert_eq!(names, ["unclassified", "not_observed", "mixed", "no_calls"]);
        let distinct: BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(distinct.len(), NotAKind::ALL.len());
        for place in NotAKind::ALL {
            assert_eq!(NotAKind::named(place.name()), Some(place));
        }
        assert_eq!(NotAKind::named("feat"), None);
        assert_eq!(NotAKind::named("Mixed"), None);
        assert_eq!(NotAKind::named(""), None);
    }

    #[test]
    fn a_kind_named_as_a_place_that_is_not_a_kind_is_refused_however_the_rules_are_made() {
        for place in NotAKind::ALL {
            assert_eq!(
                ClassRules::new(
                    reference(),
                    vec![kind("a"), kind(place.name()), kind("b")],
                    vec![],
                    vec![]
                ),
                Err(ClassRulesError::ReservedKind {
                    index: 1,
                    kind: kind(place.name())
                }),
                "{}",
                place.name()
            );
        }
        // The reserved name is refused before the same kind is found twice.
        assert_eq!(
            ClassRules::new(
                reference(),
                vec![kind("mixed"), kind("mixed")],
                vec![],
                vec![]
            ),
            Err(ClassRulesError::ReservedKind {
                index: 0,
                kind: kind("mixed")
            })
        );
        // A kind whose name only contains one of the names is a kind.
        assert!(ClassRules::new(reference(), vec![kind("mixed_up")], vec![], vec![]).is_ok());
    }

    #[test]
    fn each_place_type_of_the_axis_of_kinds_is_a_kind_or_a_place_that_is_not_a_kind() {
        assert_eq!(KindSlot::Kind(3).place(), KindPlace::Kind(3));
        assert_eq!(
            KindSlot::Unclassified.place(),
            KindPlace::NotAKind(NotAKind::Unclassified)
        );
        assert_eq!(
            KindSlot::NotObserved.place(),
            KindPlace::NotAKind(NotAKind::NotObserved)
        );
        assert_eq!(RunKind::One(KindSlot::Kind(1)).place(), KindPlace::Kind(1));
        assert_eq!(
            RunKind::One(KindSlot::Unclassified).place(),
            KindPlace::NotAKind(NotAKind::Unclassified)
        );
        assert_eq!(
            RunKind::One(KindSlot::NotObserved).place(),
            KindPlace::NotAKind(NotAKind::NotObserved)
        );
        assert_eq!(RunKind::Mixed.place(), KindPlace::NotAKind(NotAKind::Mixed));
    }

    fn calls_of(specs: &[(FactSpec, Option<&str>)]) -> Calls {
        let observations = specs.iter().zip(1u128..).map(|((spec, purpose), n)| {
            let purpose = purpose.map(str::to_owned);
            Received::new(spec.observation(n), move |_| match purpose {
                Some(label) => EventKind::Unlisted(KindLabel::new(label)),
                None => EventKind::NotStated,
            })
        });
        Calls::from_evidence(observations, Vec::new()).expect("no duplicate key")
    }

    fn agent_run(id: &str) -> RunRef {
        RunRef::Agent {
            id: agent(id),
            parent: Parent::Main,
        }
    }

    fn labelled(session: &str, word: &str) -> Labels {
        Labels::new(vec![KeptLabel::new(
            LabelKey::from_sha256(&[1; 32]),
            SessionLabel::new(
                crate::domain::ids::SessionId::try_from(session).expect("valid"),
                None,
                LabelText::try_from(word).expect("valid"),
                Timestamp::from_unix_nanos(1),
            ),
        )])
        .expect("a chain")
    }

    #[test]
    fn the_parts_of_each_axis_add_up_to_the_whole_and_a_run_of_two_kinds_is_mixed() {
        let calls = calls_of(&[
            (
                FactSpec::event("r1")
                    .session("s1")
                    .model("claude-fable-5-2")
                    .tokens(10, 1, 0, 0),
                None,
            ),
            (
                FactSpec::event("r2")
                    .session("s1")
                    .model("claude-opus-5-5")
                    .tokens(20, 2, 0, 0),
                Some("compact"),
            ),
            (
                FactSpec::event("r3")
                    .session("s1")
                    .run(agent_run("a1"))
                    .model("claude-opus-5-5")
                    .tokens(40, 4, 0, 0),
                None,
            ),
            (
                FactSpec::event("r4")
                    .session("s2")
                    .model("claude-opus-5-5")
                    .tokens(80, 8, 0, 0),
                None,
            ),
        ]);
        let mut agents = AgentNames::new();
        agents.insert(
            RequestId::try_from("r3").expect("valid"),
            [AgentName::try_from("Explore").expect("valid")].into(),
        );
        let labels = labelled("s2", "fix");
        let account = ClassAccount::of(calls.clone(), &agents, &labels, rules(), &Pricing::NoTable)
            .expect("sums");
        assert_eq!(account.calls(), &calls);

        let calls_in = |slot| account.by_kind().part(slot).totals().calls();
        let kinds: u64 = account.rules().kind_slots().map(calls_in).sum();
        assert_eq!(kinds, account.by_kind().all().totals().calls());
        assert_eq!(kinds, account.totals().totals().calls());
        assert_eq!(kinds, 4);
        // Every call here has an event, so none is not observed.
        assert_eq!(account.kind_count(KindSlot::NotObserved), 0);
        assert_eq!(account.share_count(ShareSlot::NotObserved), 0);
        // r1 conversation, r2 unclassified (opus in the main run), r3 research,
        // r4 fix by the label of s2.
        assert_eq!(account.kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(account.kind_count(KindSlot::Kind(1)), 1);
        assert_eq!(account.kind_count(KindSlot::Kind(2)), 1);
        assert_eq!(account.kind_count(KindSlot::Unclassified), 1);
        let shares: u64 = ShareSlot::ALL
            .into_iter()
            .map(|slot| account.by_share().part(slot).totals().calls())
            .sum();
        assert_eq!(shares, 4);
        assert_eq!(account.share_count(ShareSlot::Share(Share::Indirect)), 1);
        // r3 is an agent's: no share row covers it.
        assert_eq!(account.share_count(ShareSlot::Unclassified), 1);

        let main_s1 = Run::new(
            crate::domain::ids::SessionId::try_from("s1").expect("valid"),
            RunRef::Main,
        );
        assert_eq!(account.run_kind(&main_s1), Some(RunKind::Mixed));
        let main_s2 = Run::new(
            crate::domain::ids::SessionId::try_from("s2").expect("valid"),
            RunRef::Main,
        );
        assert_eq!(
            account.run_kind(&main_s2),
            Some(RunKind::One(KindSlot::Kind(0)))
        );

        let kinds_of: BTreeMap<String, KindSlot> = calls
            .iter()
            .map(|call| (call.request_id().as_str().to_owned(), account.kind_of(call)))
            .collect();
        let expected: BTreeMap<String, KindSlot> = [
            ("r1".to_owned(), KindSlot::Kind(2)),
            ("r2".to_owned(), KindSlot::Unclassified),
            ("r3".to_owned(), KindSlot::Kind(1)),
            ("r4".to_owned(), KindSlot::Kind(0)),
        ]
        .into();
        assert_eq!(kinds_of, expected);
        let current: Vec<(&str, &str)> = account
            .labels()
            .map(|(session, text)| (session.as_str(), text.as_str()))
            .collect();
        assert_eq!(current, vec![("s2", "fix")]);
    }

    #[test]
    fn changed_rules_give_a_changed_classification_of_the_same_calls() {
        let calls = calls_of(&[(
            FactSpec::event("r1").session("s1").model("claude-opus-5-5"),
            None,
        )]);
        let before = ClassAccount::of(
            calls.clone(),
            &AgentNames::new(),
            &Labels::default(),
            rules(),
            &Pricing::NoTable,
        )
        .expect("sums");
        assert_eq!(before.kind_count(KindSlot::Unclassified), 1);
        let changed = ClassRules::new(
            reference(),
            vec![kind("conversation")],
            vec![KindRule::new(
                when(ConditionParts {
                    run: Some(RunPlace::Main),
                    ..ConditionParts::default()
                }),
                kind("conversation"),
            )],
            vec![],
        )
        .expect("rules");
        let after = ClassAccount::of(
            calls,
            &AgentNames::new(),
            &Labels::default(),
            changed,
            &Pricing::NoTable,
        )
        .expect("sums");
        assert_eq!(after.kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(after.kind_count(KindSlot::Unclassified), 0);
    }

    #[test]
    fn a_purpose_is_read_from_the_kind_of_a_call_and_no_event_is_not_a_purpose_not_stated() {
        let no_event = CallKind::NoEvent;
        let silent = CallKind::Event(EventKind::NotStated);
        let listed = CallKind::Event(EventKind::Unrecorded(KindLabel::new("compact")));
        let unlisted = CallKind::Event(EventKind::Unlisted(KindLabel::new("other")));
        assert_eq!(Purpose::of(&no_event), Purpose::NotObserved);
        assert_eq!(Purpose::of(&silent), Purpose::NotStated);
        let compact = KindLabel::new("compact");
        let other = KindLabel::new("other");
        assert_eq!(Purpose::of(&listed), Purpose::Stated(&compact));
        assert_eq!(Purpose::of(&unlisted), Purpose::Stated(&other));
    }

    fn holds_of(parts: ConditionParts, run: RunPlace, purpose: Purpose<'_>) -> Truth {
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-fable-5-2").expect("valid");
        when(parts).holds(&traits(run, &none, &model, purpose, None))
    }

    #[test]
    fn a_condition_fails_when_a_member_fails_and_is_undecided_only_when_none_fails() {
        let compact = || ConditionParts {
            purpose: Some(KindLabel::new("compact")),
            ..ConditionParts::default()
        };
        let said_compact = KindLabel::new("compact");
        let said_other = KindLabel::new("other");
        let main = RunPlace::Main;
        assert_eq!(
            holds_of(compact(), main, Purpose::Stated(&said_compact)),
            Truth::Holds
        );
        assert_eq!(
            holds_of(compact(), main, Purpose::Stated(&said_other)),
            Truth::Fails
        );
        // The event stated nothing, and that was observed.
        assert_eq!(holds_of(compact(), main, Purpose::NotStated), Truth::Fails);
        assert_eq!(
            holds_of(compact(), main, Purpose::NotObserved),
            Truth::Undecided
        );

        // Another member that fails decides, whatever the purpose is.
        let in_agent = || ConditionParts {
            run: Some(RunPlace::Agent),
            ..compact()
        };
        assert_eq!(
            holds_of(in_agent(), main, Purpose::NotObserved),
            Truth::Fails
        );
        assert_eq!(
            holds_of(in_agent(), RunPlace::Agent, Purpose::NotObserved),
            Truth::Undecided
        );
        assert_eq!(
            holds_of(in_agent(), main, Purpose::Stated(&said_compact)),
            Truth::Fails
        );
        assert_eq!(
            holds_of(in_agent(), RunPlace::Agent, Purpose::Stated(&said_compact)),
            Truth::Holds
        );

        // A condition that does not read the purpose holds of every purpose.
        let in_main = || ConditionParts {
            run: Some(RunPlace::Main),
            ..ConditionParts::default()
        };
        for purpose in [
            Purpose::NotObserved,
            Purpose::NotStated,
            Purpose::Stated(&said_compact),
        ] {
            assert_eq!(holds_of(in_main(), main, purpose), Truth::Holds);
        }
    }

    /// Rows that read the purpose beside rows that do not, on both axes.
    fn purpose_rules() -> ClassRules {
        let parts = |run: Option<RunPlace>, purpose: Option<&str>| ConditionParts {
            run,
            purpose: purpose.map(KindLabel::new),
            ..ConditionParts::default()
        };
        ClassRules::new(
            reference(),
            vec![kind("fix"), kind("compaction"), kind("other")],
            vec![
                KindRule::new(
                    when(ConditionParts {
                        label: Some(LabelText::try_from("fix").expect("valid")),
                        ..ConditionParts::default()
                    }),
                    kind("fix"),
                ),
                KindRule::new(
                    when(parts(Some(RunPlace::Agent), Some("compact"))),
                    kind("compaction"),
                ),
                KindRule::new(when(parts(Some(RunPlace::Main), None)), kind("other")),
            ],
            vec![
                ShareRule::new(when(parts(None, Some("compact"))), Share::Indirect),
                ShareRule::new(when(parts(Some(RunPlace::Main), None)), Share::Direct),
                ShareRule::new(when(parts(Some(RunPlace::Agent), None)), Share::Direct),
            ],
        )
        .expect("rules")
    }

    #[test]
    fn a_row_undecided_of_a_call_gives_not_observed_and_a_row_that_fails_is_passed_over() {
        let rules = purpose_rules();
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-fable-5-2").expect("valid");
        let fix = LabelText::try_from("fix").expect("valid");
        let classify =
            |run, purpose, label| rules.classify(&traits(run, &none, &model, purpose, label));
        let places = |class: Classification| {
            (
                class.kind(),
                class.kind_row(),
                class.share(),
                class.share_row(),
            )
        };

        // A call no event observed, in the main run: the row of kinds that reads
        // the purpose fails on the run, so the next row holds; the first row of
        // shares reads the purpose alone, so the share is not observed.
        assert_eq!(
            places(classify(RunPlace::Main, Purpose::NotObserved, None)),
            (KindSlot::Kind(2), Some(2), ShareSlot::NotObserved, None)
        );
        // In an agent's run the row that reads the purpose is the first that
        // does not fail: it decides nothing, and says so.
        assert_eq!(
            places(classify(RunPlace::Agent, Purpose::NotObserved, None)),
            (KindSlot::NotObserved, None, ShareSlot::NotObserved, None)
        );
        // A row before it that holds decides, whatever follows it: the label.
        assert_eq!(
            places(classify(RunPlace::Agent, Purpose::NotObserved, Some(&fix))),
            (KindSlot::Kind(0), Some(0), ShareSlot::NotObserved, None)
        );
        // An event that stated nothing fails the rows that read the purpose, and
        // a later row gives the place.
        assert_eq!(
            places(classify(RunPlace::Agent, Purpose::NotStated, None)),
            (
                KindSlot::Unclassified,
                None,
                ShareSlot::Share(Share::Direct),
                Some(2)
            )
        );
        // An event that stated the purpose gives the places it always gave.
        let said_compact = KindLabel::new("compact");
        let said_other = KindLabel::new("other");
        assert_eq!(
            places(classify(
                RunPlace::Agent,
                Purpose::Stated(&said_compact),
                None
            )),
            (
                KindSlot::Kind(1),
                Some(1),
                ShareSlot::Share(Share::Indirect),
                Some(0)
            )
        );
        assert_eq!(
            places(classify(RunPlace::Main, Purpose::Stated(&said_other), None)),
            (
                KindSlot::Kind(2),
                Some(2),
                ShareSlot::Share(Share::Direct),
                Some(1)
            )
        );
        assert_eq!(rules.kind_name(KindSlot::NotObserved), None);
        assert_eq!(
            rules.kind_slots().collect::<Vec<_>>(),
            vec![
                KindSlot::Kind(0),
                KindSlot::Kind(1),
                KindSlot::Kind(2),
                KindSlot::Unclassified,
                KindSlot::NotObserved
            ]
        );
    }

    #[test]
    fn calls_with_an_event_and_calls_without_one_are_told_apart_in_one_range() {
        let calls = calls_of(&[
            (
                FactSpec::event("r1")
                    .session("s1")
                    .model("claude-fable-5-2")
                    .tokens(10, 1, 0, 0),
                None,
            ),
            (
                FactSpec::event("r2")
                    .session("s1")
                    .model("claude-fable-5-2")
                    .tokens(20, 2, 0, 0),
                Some("compact"),
            ),
            // The two paths below were seen in the transcript only.
            (
                FactSpec::transcript("m3", "r3")
                    .session("s1")
                    .model("claude-fable-5-2")
                    .tokens(40, 4, 0, 0),
                None,
            ),
            (
                FactSpec::transcript("m4", "r4")
                    .session("s1")
                    .run(agent_run("a1"))
                    .model("claude-fable-5-2")
                    .tokens(80, 8, 0, 0),
                None,
            ),
        ]);
        for call in calls.iter() {
            let seen_by_event = matches!(call.request_id().as_str(), "r1" | "r2");
            assert_eq!(*call.kind() != CallKind::NoEvent, seen_by_event);
        }
        let account = ClassAccount::of(
            calls.clone(),
            &AgentNames::new(),
            &Labels::default(),
            rules(),
            &Pricing::NoTable,
        )
        .expect("sums");

        // The calls the event observed are where they were; the others are not
        // shown as direct, or as anything the row that reads the purpose could
        // have overruled.
        assert_eq!(account.share_count(ShareSlot::Share(Share::Direct)), 1);
        assert_eq!(account.share_count(ShareSlot::Share(Share::Indirect)), 1);
        assert_eq!(account.share_count(ShareSlot::NotObserved), 2);
        assert_eq!(account.share_count(ShareSlot::Unclassified), 0);
        let shares: u64 = ShareSlot::ALL
            .into_iter()
            .map(|slot| account.share_count(slot))
            .sum();
        assert_eq!(shares, account.totals().totals().calls());
        assert_eq!(shares, 4);
        // No row of kinds reads the purpose, so the kinds are what they were.
        assert_eq!(account.kind_count(KindSlot::NotObserved), 0);
        assert_eq!(account.kind_count(KindSlot::Kind(2)), 3);
        assert_eq!(account.kind_count(KindSlot::Unclassified), 1);
        // The tokens of the parts add up to the whole, as the counts do.
        let by_share = account.by_share();
        let tokens = |view: ScopeView<'_>| *view.totals().tokens().value();
        let mut parts = ShareSlot::ALL
            .into_iter()
            .map(|slot| tokens(by_share.part(slot)));
        let first = parts.next().expect("four places");
        let sum = parts.try_fold(first, |sum, part| sum.checked_add(&part));
        assert_eq!(sum, Ok(tokens(account.totals())));
    }

    #[test]
    fn a_run_is_mixed_on_observed_kinds_and_not_observed_when_a_call_leaves_its_kind_open() {
        let model_a = || ModelId::try_from("model-a").expect("valid");
        let rules = ClassRules::new(
            reference(),
            vec![kind("fix"), kind("compaction")],
            vec![
                KindRule::new(
                    when(ConditionParts {
                        model: Some(model_a()),
                        ..ConditionParts::default()
                    }),
                    kind("fix"),
                ),
                KindRule::new(
                    when(ConditionParts {
                        purpose: Some(KindLabel::new("compact")),
                        ..ConditionParts::default()
                    }),
                    kind("compaction"),
                ),
            ],
            vec![],
        )
        .expect("rules");
        let event = |request: &str, session: &str, model: &str| {
            FactSpec::event(request).session(session).model(model)
        };
        let transcript = |message: &str, request: &str, session: &str, model: &str| {
            FactSpec::transcript(message, request)
                .session(session)
                .model(model)
        };
        let calls = calls_of(&[
            // s1: a fix, and a call no event observed that could be of any kind.
            (event("r01", "s1", "model-a"), None),
            (transcript("m02", "r02", "s1", "model-b"), None),
            // s2: only a call no event observed.
            (transcript("m03", "r03", "s2", "model-b"), None),
            // s3: only a fix.
            (event("r04", "s3", "model-a"), None),
            // s4: a fix, a compaction and a call no event observed.
            (event("r05", "s4", "model-a"), None),
            (event("r06", "s4", "model-b"), Some("compact")),
            (transcript("m07", "r07", "s4", "model-b"), None),
            // s5: a fix, an unclassified call and a call no event observed.
            (event("r08", "s5", "model-a"), None),
            (event("r09", "s5", "model-b"), None),
            (transcript("m10", "r10", "s5", "model-b"), None),
            // s6: unclassified calls only.
            (event("r11", "s6", "model-b"), None),
            (event("r12", "s6", "model-b"), Some("other")),
        ]);
        let account = ClassAccount::of(
            calls.clone(),
            &AgentNames::new(),
            &Labels::default(),
            rules,
            &Pricing::NoTable,
        )
        .expect("sums");

        let run_of = |session: &str| {
            let run = Run::new(SessionId::try_from(session).expect("valid"), RunRef::Main);
            account.run_kind(&run)
        };
        let not_observed = Some(RunKind::One(KindSlot::NotObserved));
        assert_eq!(run_of("s1"), not_observed);
        assert_eq!(run_of("s2"), not_observed);
        assert_eq!(run_of("s3"), Some(RunKind::One(KindSlot::Kind(0))));
        assert_eq!(run_of("s4"), Some(RunKind::Mixed));
        assert_eq!(run_of("s5"), Some(RunKind::Mixed));
        assert_eq!(run_of("s6"), Some(RunKind::One(KindSlot::Unclassified)));

        // The places of the calls: r02, r03, r07 and r10 are not observed.
        assert_eq!(account.kind_count(KindSlot::NotObserved), 4);
        assert_eq!(account.kind_count(KindSlot::Kind(0)), 4);
        assert_eq!(account.kind_count(KindSlot::Kind(1)), 1);
        assert_eq!(account.kind_count(KindSlot::Unclassified), 3);
        let kinds: u64 = account
            .rules()
            .kind_slots()
            .map(|slot| account.kind_count(slot))
            .sum();
        assert_eq!(kinds, account.totals().totals().calls());
        assert_eq!(kinds, 12);

        // The kind of the run of each call, as the account holds it, is the kind
        // `runs` lists for that run.
        for call in calls.iter() {
            let (_, _, of_run) = account
                .classified()
                .placed(call)
                .expect("a call of the range");
            assert_eq!(Some(of_run), account.run_kind(&call.in_run()));
        }
        assert_eq!(account.runs().count(), 6);
    }
}
