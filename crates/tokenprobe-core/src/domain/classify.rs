//! Classification: each call put on two axes, the kind of work and direct or
//! indirect, by rules that have a version, and what no rule covers left
//! unclassified (REQ-22, REQ-23, REQ-25, REQ-26; ADR-27).
//!
//! ```text
//! ClassRules { reference, kinds, kind rows, share rows }
//!
//! a call ─> CallTraits { run, agent names, model, purpose, label }
//!   ClassRules::classify(traits)
//!     kind rows in order, the first whose condition holds  -> KindSlot::Kind(k)
//!     none holds                                           -> KindSlot::Unclassified
//!     share rows in order, the first whose condition holds -> ShareSlot::Share(s)
//!     none holds                                           -> ShareSlot::Unclassified
//!
//! ClassAccount::of(calls, agents, labels, rules, pricing)
//!   each call: its Classification                 (kept: ClassAccount::kind_of)
//!   each session with a call: its label now       (kept: ClassAccount::labels)
//!   Totals::split_calls by kind, and by share     (each adds up to the whole)
//!   each run: the kinds of its calls              -> RunKind::One | Mixed
//! KindStates::of(class account, outcome account, the same calls, pricing)
//!   each judged commit counted under the kind of its run
//!   Totals::split_calls by (kind_of(call), OutcomeAccount::part_of(run))
//!                                                 (adds up to the whole)
//! ```
//!
//! Outcome yield per kind of work (REQ-26, TERM-10) is read from
//! [`KindStates::figure`]: the figures of a kind in the part of yield, over the
//! figures of that kind in every part. A run's part is the one
//! [`OutcomeAccount::runs`] puts it in, because both read
//! [`OutcomeAccount::part_of`].
//!
//! A condition is the conjunction of its members, and holds when every member
//! it names holds of the call; it names one member or more, so no row holds of
//! every call and nothing is folded into a kind by a row that says nothing
//! (REQ-25).
//!
//! Invariants:
//!
//! - Which kind and which share a call has is [`ClassRules::classify`] alone,
//!   and it reads what [`CallTraits`] carries and nothing else: no content of
//!   the work (REQ-35).
//! - A call no row of an axis covers is unclassified on that axis, never given
//!   a kind or a share by default (REQ-25).
//! - The parts of each axis add up to the whole: every call is put in exactly
//!   one part, in one loop ([`crate::domain::totals::Totals::split_calls`]).
//! - Nothing classified is kept: the same calls under changed rules give a
//!   changed classification (REQ-23).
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
use crate::domain::label::{LabelText, Labels};
use crate::domain::link::links::LinkedRun;
use crate::domain::observation::{Run, RunRef};
use crate::domain::outcome::{OutcomeAccount, OutcomePart, OutcomeState};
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
    /// What its event says it was for, when an event says it.
    pub purpose: Option<&'a str>,
    /// The label its session has now.
    pub label: Option<&'a LabelText>,
}

/// The members of a condition, each a test of one trait. Every member named
/// must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    run: Option<RunPlace>,
    agent: Option<AgentName>,
    model: Option<ModelId>,
    model_prefix: Option<String>,
    purpose: Option<String>,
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
    pub purpose: Option<String>,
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

    /// Whether every member named holds of `traits`.
    pub fn holds(&self, traits: &CallTraits<'_>) -> bool {
        self.run.is_none_or(|run| run == traits.run)
            && self
                .agent
                .as_ref()
                .is_none_or(|agent| traits.agents.len() == 1 && traits.agents.contains(agent))
            && self
                .model
                .as_ref()
                .is_none_or(|model| model == traits.model)
            && self
                .model_prefix
                .as_ref()
                .is_none_or(|prefix| traits.model.as_str().starts_with(prefix.as_str()))
            && self
                .purpose
                .as_ref()
                .is_none_or(|purpose| traits.purpose == Some(purpose.as_str()))
            && self
                .label
                .as_ref()
                .is_none_or(|label| traits.label == Some(label))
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
    /// A kind is listed twice.
    #[error("`kinds` lists \"{0}\" twice; list each kind once")]
    DuplicateKind(String),
    /// A row gives a kind the list does not have.
    #[error(
        "`kind_rules[{row}]` gives \"{kind}\", which `kinds` does not list; list it, or give a listed kind"
    )]
    UnlistedKind {
        /// The row, counted from 0.
        row: usize,
        /// The kind.
        kind: String,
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

/// Where a call is on the axis of kinds: a kind, by its place in the list of
/// kinds, or unclassified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KindSlot {
    /// The kind at this place of [`ClassRules::kinds`].
    Kind(usize),
    /// No row covers the call.
    Unclassified,
}

/// Where a call is on the axis of shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShareSlot {
    /// The share a row gave.
    Share(Share),
    /// No row covers the call.
    Unclassified,
}

impl ShareSlot {
    /// Every place, in order.
    pub const ALL: [ShareSlot; 3] = [
        ShareSlot::Share(Share::Direct),
        ShareSlot::Share(Share::Indirect),
        ShareSlot::Unclassified,
    ];
}

/// What one axis gave a call: a place and the row that gave it, or no row. A
/// place without a row, or a row with no place, cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Matched<S> {
    /// The row, counted from 0, gave this place.
    Row { slot: S, row: usize },
    /// No row of the axis holds.
    None,
}

impl<S: Copy> Matched<S> {
    fn row(self) -> Option<usize> {
        match self {
            Matched::Row { row, .. } => Some(row),
            Matched::None => None,
        }
    }
}

/// Where a call is on both axes, with the rows that put it there. Only
/// [`ClassRules::classify`] makes one, so a place has a row exactly when it is
/// not unclassified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    /// The kind, by its place in the list of kinds.
    kind: Matched<usize>,
    share: Matched<Share>,
}

impl Classification {
    /// Its kind.
    pub fn kind(&self) -> KindSlot {
        match self.kind {
            Matched::Row { slot, .. } => KindSlot::Kind(slot),
            Matched::None => KindSlot::Unclassified,
        }
    }

    /// The kind row that gave it, none when unclassified.
    pub fn kind_row(&self) -> Option<usize> {
        self.kind.row()
    }

    /// Its share.
    pub fn share(&self) -> ShareSlot {
        match self.share {
            Matched::Row { slot, .. } => ShareSlot::Share(slot),
            Matched::None => ShareSlot::Unclassified,
        }
    }

    /// The share row that gave it, none when unclassified.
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
    /// [`ClassRulesError::NoKind`], [`ClassRulesError::DuplicateKind`] and
    /// [`ClassRulesError::UnlistedKind`]: the list of kinds and the kinds the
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
        for kind in &kinds {
            if !seen.insert(kind) {
                return Err(ClassRulesError::DuplicateKind(kind.as_str().to_owned()));
            }
        }
        for (row, rule) in kind_rows.iter().enumerate() {
            if !seen.contains(&rule.kind) {
                return Err(ClassRulesError::UnlistedKind {
                    row,
                    kind: rule.kind.as_str().to_owned(),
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

    /// The kind at `slot`, none for unclassified.
    pub fn kind_name(&self, slot: KindSlot) -> Option<&KindName> {
        match slot {
            KindSlot::Kind(index) => self.kinds.get(index),
            KindSlot::Unclassified => None,
        }
    }

    /// Every place on the axis of kinds: each kind in order, then unclassified.
    pub fn kind_slots(&self) -> impl Iterator<Item = KindSlot> + '_ {
        (0..self.kinds.len())
            .map(KindSlot::Kind)
            .chain(std::iter::once(KindSlot::Unclassified))
    }

    /// Where a call with `traits` is on both axes: the one place it is decided.
    pub fn classify(&self, traits: &CallTraits<'_>) -> Classification {
        // `new` checked that every row's kind is listed, so a row that holds
        // always has a place; the `None` arm is never taken.
        let kind = self
            .kind_rows
            .iter()
            .enumerate()
            .find(|(_, rule)| rule.when.holds(traits))
            .and_then(|(row, rule)| {
                self.kinds
                    .iter()
                    .position(|k| k == &rule.kind)
                    .map(|slot| Matched::Row { slot, row })
            })
            .unwrap_or(Matched::None);
        let share = self
            .share_rows
            .iter()
            .enumerate()
            .find(|(_, rule)| rule.when.holds(traits))
            .map_or(Matched::None, |(row, rule)| Matched::Row {
                slot: rule.share,
                row,
            });
        Classification { kind, share }
    }
}

/// The kind of a run: the one kind of all its calls, or several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RunKind {
    /// Every call of the run is in this place on the axis of kinds.
    One(KindSlot),
    /// The calls of the run are in more than one place.
    Mixed,
}

/// The names of the agent each call's observations carry, by request id.
pub type AgentNames = BTreeMap<RequestId, BTreeSet<AgentName>>;

/// The calls of a range classified under a set of rules: the classification of
/// each call, the totals of each place on each axis, the kind of each run, and
/// the label each session with a call in range has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassAccount {
    rules: ClassRules,
    classes: BTreeMap<RequestId, Classification>,
    by_kind: CallSplit<KindSlot>,
    by_share: CallSplit<ShareSlot>,
    runs: BTreeMap<Run, RunKind>,
    labels: BTreeMap<SessionId, LabelText>,
}

impl ClassAccount {
    /// Classifies each call of `calls` under `rules`, reading the agent names of
    /// `agents` and the labels of `labels`, and sums each place of each axis.
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: a sum does not fit, as for [`Totals::of`].
    pub fn of(
        calls: &Calls,
        agents: &AgentNames,
        labels: &Labels,
        rules: ClassRules,
        pricing: &Pricing<'_>,
    ) -> Result<ClassAccount, TotalsError> {
        let none = BTreeSet::new();
        let classify = |call: &Call| {
            let traits = CallTraits {
                run: match call.run() {
                    RunRef::Main => RunPlace::Main,
                    RunRef::Agent { .. } => RunPlace::Agent,
                },
                agents: agents.get(call.request_id()).unwrap_or(&none),
                model: call.model(),
                purpose: call.kind().label().map(|label| label.as_str()),
                label: labels.of(call.session()),
            };
            rules.classify(&traits)
        };
        let mut classified: BTreeMap<RequestId, Classification> = BTreeMap::new();
        let mut run_kinds: BTreeMap<Run, BTreeSet<KindSlot>> = BTreeMap::new();
        let mut current: BTreeMap<SessionId, LabelText> = BTreeMap::new();
        for call in calls.iter() {
            let class = classify(call);
            run_kinds
                .entry(call.in_run())
                .or_default()
                .insert(class.kind());
            classified.insert(call.request_id().clone(), class);
            if let Some(text) = labels.of(call.session()) {
                current
                    .entry(call.session().clone())
                    .or_insert_with(|| text.clone());
            }
        }
        let kind_of = |call: &Call| {
            classified
                .get(call.request_id())
                .map_or(KindSlot::Unclassified, Classification::kind)
        };
        let share_of = |call: &Call| {
            classified
                .get(call.request_id())
                .map_or(ShareSlot::Unclassified, Classification::share)
        };
        let by_kind = Totals::split_calls(calls, pricing, kind_of)?;
        let by_share = Totals::split_calls(calls, pricing, share_of)?;
        let runs = run_kinds
            .into_iter()
            .map(|(run, kinds)| {
                let kind = match kinds.iter().next() {
                    Some(only) if kinds.len() == 1 => RunKind::One(*only),
                    _ => RunKind::Mixed,
                };
                (run, kind)
            })
            .collect();
        Ok(ClassAccount {
            rules,
            classes: classified,
            by_kind,
            by_share,
            runs,
            labels: current,
        })
    }

    /// The rules.
    pub fn rules(&self) -> &ClassRules {
        &self.rules
    }

    /// The kind of `call`: the one it was put in when this account was made,
    /// unclassified when the call was not among those calls.
    pub fn kind_of(&self, call: &Call) -> KindSlot {
        self.classes
            .get(call.request_id())
            .map_or(KindSlot::Unclassified, Classification::kind)
    }

    /// Each session with a call in range that has a label, with the label it
    /// has now (the one the rules read), in the order of the session ids.
    pub fn labels(&self) -> impl Iterator<Item = (&SessionId, &LabelText)> + '_ {
        self.labels.iter()
    }

    /// The totals of each place on the axis of kinds; they add up to the whole.
    pub fn by_kind(&self) -> &CallSplit<KindSlot> {
        &self.by_kind
    }

    /// The totals of each place on the axis of shares; they add up to the whole.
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

/// Where a judged commit is counted on the axis of kinds: the kind of its run,
/// a run of several kinds, or a run with no call in range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitKind {
    /// The run's kind.
    Run(RunKind),
    /// The run has no call in range (a link to a run the ledger has no call of,
    /// or a run outside the range).
    NoCalls,
}

/// Outcomes by kind of work (REQ-26): the states of judged commits, counted
/// under the kind of their run, and the figures of the calls (tokens and cost)
/// split by the kind of each call and the outcome part of its run, so that the
/// outcome yield of a kind (TERM-10) is its figures in the part of yield over
/// its figures in all parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindStates {
    counts: BTreeMap<UnitKind, BTreeMap<OutcomeState, u64>>,
    figures: CallSplit<(KindSlot, OutcomePart)>,
}

impl KindStates {
    /// Counts each commit `outcomes` judged under the kind `classes` gives its
    /// run, and splits `calls` by the kind `classes` gives each call and the
    /// part `outcomes` gives its run. The counts of all kinds add up to the
    /// counts of `outcomes`, and the figures of all pairs add up to those of
    /// `calls`.
    ///
    /// `calls` are the calls `classes` was made from: a call `classes` did not
    /// classify is put in [`KindSlot::Unclassified`].
    ///
    /// # Errors
    ///
    /// [`TotalsError`]: a sum does not fit, as for [`Totals::of`].
    pub fn of(
        classes: &ClassAccount,
        outcomes: &OutcomeAccount,
        calls: &Calls,
        pricing: &Pricing<'_>,
    ) -> Result<KindStates, TotalsError> {
        let figures = Totals::split_calls(calls, pricing, |call| {
            (classes.kind_of(call), outcomes.part_of(&call.in_run()))
        })?;
        let mut counts: BTreeMap<UnitKind, BTreeMap<OutcomeState, u64>> = BTreeMap::new();
        for unit in outcomes.units() {
            let kind = match unit.run() {
                LinkedRun::Ledger(run) => classes
                    .run_kind(run)
                    .map_or(UnitKind::NoCalls, UnitKind::Run),
                LinkedRun::NoCalls(_) => UnitKind::NoCalls,
            };
            *counts
                .entry(kind)
                .or_default()
                .entry(unit.verdict().state())
                .or_insert(0) += 1;
        }
        Ok(KindStates { counts, figures })
    }

    /// How many commits of `kind` are in `state`.
    pub fn count(&self, kind: UnitKind, state: OutcomeState) -> u64 {
        self.counts
            .get(&kind)
            .and_then(|states| states.get(&state))
            .copied()
            .unwrap_or(0)
    }

    /// The kinds that have a judged commit, in order.
    pub fn kinds(&self) -> impl Iterator<Item = UnitKind> + '_ {
        self.counts.keys().copied()
    }

    /// The figures of the calls split by kind of call and outcome part of its
    /// run; the pairs add up to the whole.
    pub fn figures(&self) -> &CallSplit<(KindSlot, OutcomePart)> {
        &self.figures
    }

    /// The figures of the calls of `kind` whose run is in `part`; a pair no
    /// call fell in is the scope of no call.
    pub fn figure(&self, kind: KindSlot, part: OutcomePart) -> ScopeView<'_> {
        self.figures.part((kind, part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::commit::fixtures::{commit, made};
    use crate::domain::kind::{EventKind, KindLabel};
    use crate::domain::label::{KeptLabel, LabelKey, SessionLabel};
    use crate::domain::link::correction::Corrections;
    use crate::domain::link::evidence::Strength;
    use crate::domain::link::links::EvidencePolicy;
    use crate::domain::link::links::fixtures::{
        adding, agent_run as link_agent_run, identified, kept_sightings, ledger, seen, succeeded,
    };
    use crate::domain::link::sighting::SightingContent;
    use crate::domain::observation::Parent;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::outcome::{
        self, Answer, Definition, DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion,
        Presence, RefName, RefTarget, Rule,
    };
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
                        purpose: Some("compact".to_owned()),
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
        purpose: Option<&'a str>,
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

        let by_label = rules.classify(&traits(RunPlace::Main, &none, &fable, None, Some(&label)));
        assert_eq!(by_label.kind(), KindSlot::Kind(0));
        assert_eq!(by_label.kind_row(), Some(0));

        let by_agent = rules.classify(&traits(RunPlace::Agent, &explore, &fable, None, None));
        assert_eq!(by_agent.kind(), KindSlot::Kind(1));
        assert_eq!(by_agent.kind_row(), Some(1));

        let by_model = rules.classify(&traits(RunPlace::Main, &none, &fable, None, None));
        assert_eq!(by_model.kind(), KindSlot::Kind(2));
        assert_eq!(by_model.share(), ShareSlot::Share(Share::Direct));
        assert_eq!(by_model.share_row(), Some(1));

        let compact = rules.classify(&traits(
            RunPlace::Main,
            &none,
            &fable,
            Some("compact"),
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
        let class = rules.classify(&traits(RunPlace::Agent, &none, &opus, None, None));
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
                .classify(&traits(RunPlace::Agent, &two, &opus, None, None))
                .kind(),
            KindSlot::Unclassified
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
            Err(ClassRulesError::DuplicateKind("a".to_owned()))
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
            Err(ClassRulesError::UnlistedKind {
                row: 0,
                kind: "b".to_owned()
            })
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
        let account =
            ClassAccount::of(&calls, &agents, &labels, rules(), &Pricing::NoTable).expect("sums");

        let calls_in = |slot| account.by_kind().part(slot).totals().calls();
        let kinds: u64 = account.rules().kind_slots().map(calls_in).sum();
        assert_eq!(kinds, account.by_kind().all().totals().calls());
        assert_eq!(kinds, 4);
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

    fn reachable_main() -> Definition {
        Definition::new(
            DefinitionRef::new(
                DefinitionId::try_from("test").expect("valid"),
                DefinitionVersion::try_from("1").expect("valid"),
                TableDate::new(20_800).expect("in range"),
                DefinitionDigest::from_sha256(&[7; 32]),
            ),
            EvidencePolicy::RecordsOnly,
            vec![Rule::new(
                outcome::Condition::Reachable(RefTarget::Exact(
                    RefName::try_from("refs/heads/main").expect("valid"),
                )),
                OutcomeState::Yield,
            )],
            OutcomeState::Pending,
        )
        .expect("rows")
    }

    fn record(byte: u8, run: &str, id: &str) -> SightingContent {
        identified(
            &seen(run),
            id,
            succeeded(&[byte]),
            adding(vec![made(Some(2), byte)]),
        )
    }

    #[test]
    fn the_figures_of_each_kind_and_part_add_up_to_the_whole_and_follow_the_outcome_of_the_run() {
        // r1 s1 main, r2 s2 main, r3 s2 agent a1, r4 s3 main.
        let calls = ledger(&[
            ("s1", RunRef::Main),
            ("s2", RunRef::Main),
            ("s2", link_agent_run("a1", None)),
            ("s3", RunRef::Main),
        ]);
        let rules = ClassRules::new(
            reference(),
            vec![kind("fix"), kind("delegated")],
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
                        run: Some(RunPlace::Agent),
                        ..ConditionParts::default()
                    }),
                    kind("delegated"),
                ),
            ],
            vec![],
        )
        .expect("rules");
        let classes = ClassAccount::of(
            &calls,
            &AgentNames::new(),
            &labelled("s1", "fix"),
            rules,
            &Pricing::NoTable,
        )
        .expect("sums");
        // Commit 3 of s1 reaches main (yield); commit 4 of s2 does not (pending).
        let sightings = kept_sightings(vec![record(3, "s1", "t1"), record(4, "s2", "t2")]);
        let outcomes = OutcomeAccount::of(
            calls.clone(),
            &sightings,
            &Corrections::default(),
            &reachable_main(),
            None,
            &Pricing::NoTable,
            Timestamp::from_unix_nanos(9),
            |_| Presence::Present,
            |hash, _| {
                if *hash == commit(3) {
                    Answer::Holds(Strength::Record)
                } else {
                    Answer::DoesNotHold
                }
            },
        )
        .expect("fits");
        let states = KindStates::of(&classes, &outcomes, &calls, &Pricing::NoTable).expect("sums");

        let calls_in = |kind, part| states.figure(kind, part).totals().calls();
        let sum: u64 = classes
            .rules()
            .kind_slots()
            .flat_map(|kind| OutcomePart::ALL.into_iter().map(move |part| (kind, part)))
            .map(|(kind, part)| calls_in(kind, part))
            .sum();
        assert_eq!(sum, states.figures().all().totals().calls());
        assert_eq!(sum, 4);
        let yielded = OutcomePart::State(OutcomeState::Yield);
        let pending = OutcomePart::State(OutcomeState::Pending);
        assert_eq!(calls_in(KindSlot::Kind(0), yielded), 1);
        assert_eq!(calls_in(KindSlot::Unclassified, pending), 1);
        assert_eq!(calls_in(KindSlot::Kind(1), OutcomePart::NoLink), 1);
        assert_eq!(calls_in(KindSlot::Unclassified, OutcomePart::NoLink), 1);
        assert_eq!(calls_in(KindSlot::Kind(1), yielded), 0);
        // Each call lands where its kind and the part of its run say.
        for call in calls.iter() {
            let part = outcomes.part_of(&call.in_run());
            assert!(calls_in(classes.kind_of(call), part) >= 1);
        }
        // The commit counts are kept beside the figures.
        let s1_main = UnitKind::Run(RunKind::One(KindSlot::Kind(0)));
        assert_eq!(states.count(s1_main, OutcomeState::Yield), 1);
        let s2_main = UnitKind::Run(RunKind::One(KindSlot::Unclassified));
        assert_eq!(states.count(s2_main, OutcomeState::Pending), 1);
    }

    #[test]
    fn changed_rules_give_a_changed_classification_of_the_same_calls() {
        let calls = calls_of(&[(
            FactSpec::event("r1").session("s1").model("claude-opus-5-5"),
            None,
        )]);
        let before = ClassAccount::of(
            &calls,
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
            &calls,
            &AgentNames::new(),
            &Labels::default(),
            changed,
            &Pricing::NoTable,
        )
        .expect("sums");
        assert_eq!(after.kind_count(KindSlot::Kind(0)), 1);
        assert_eq!(after.kind_count(KindSlot::Unclassified), 0);
    }
}
