//! Labelling: each call given one account of a chart, by rules that have a
//! version, what no rule covers left unclassified, and what a rule reads that no
//! event observed put in a place of its own, not observed (REQ-41, REQ-50,
//! REQ-51, REQ-25, REQ-31; ADR-89, ADR-122, ADR-134, ADR-137, ADR-147).
//!
//! ```text
//! WrittenRules { reference, chart id, rows: condition -> account id }
//!   ClassRules::of(written, chart)   each row's account read in the chart
//!     an active account   -> given as it is
//!     a merged account    -> the one it was merged into, the first kept beside it
//!     a retired account, one the chart never had, another chart -> refused
//!
//! a call ─> Purpose::of(call kind)   NotObserved | NotStated | Stated(label)
//!        ─> CallTraits { run, agent names, model, purpose, label }
//!   Condition::holds(traits)  a member that reads the purpose is
//!     Stated(p)      holds when p is the label, fails when it is not
//!     NotStated      fails (the event said nothing, and that was observed)
//!     NotObserved    undecided
//!     the others hold or fail; a condition fails when one member fails,
//!     is undecided when none fails and one is undecided, and holds otherwise
//!   ClassRules::classify(traits)    the rows in order, to the first that does
//!                                   not fail
//!     that row holds        -> Classification::Account { given, row }
//!     that row is undecided -> Classification::NotObserved
//!     every row fails       -> Classification::Unclassified
//!
//! ClassAccount::of(calls, agents, labels, rules)
//!   each call: its Classification, with its agent names (kept: the one map)
//!   each session with a call: its label now             (kept: labels)
//! ```
//!
//! The calls as they were sorted are read from that map by
//! [`crate::domain::sorted::SortedEntries`]. Nothing is added up here: a label
//! is on its call, and a run is given no account of its own (ADR-134).
//!
//! A condition is the conjunction of its members, and holds when every member
//! it names holds of the call; it names one member or more, so no row holds of
//! every call and nothing is folded into an account by a row that says nothing
//! (REQ-25).
//!
//! Invariants:
//!
//! - Whether one condition holds of a call is [`Condition::holds`] alone, and
//!   which place a call has is [`ClassRules::classify`] alone. They read what
//!   [`CallTraits`] carries and nothing else: no content of the work (REQ-35).
//! - A call has one account or none (REQ-50). There is no other axis: direct or
//!   indirect is a tag or an account of the chart, which nothing here reads.
//! - A call no row covers is unclassified, never given an account by default
//!   (REQ-25).
//! - What no event observed is not a purpose that was not stated: a row that
//!   reads the purpose never fails of a call whose purpose was not observed
//!   because of it, so a later row never gives that call a place the purpose
//!   could have overruled. The call is put in the place `NotObserved`
//!   (REQ-25, REQ-31).
//! - The place of each call is worked out once, in [`ClassAccount::of`], into
//!   one map: every call is put in exactly one place.
//! - Nothing classified is kept beyond an account: the same calls under changed
//!   rules or a changed chart give a changed classification (REQ-51).
//! - A call whose observations name two agents is covered by no row that names
//!   an agent: which agent it was is not known.
//!
//! # Errors
//!
//! [`ClassRulesError`] says why rules cannot be made; each variant's message
//! says what to change.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::call::{Call, Calls};
use crate::domain::chart::{AccountId, AccountName, AccountReading, Chart, ChartId};
use crate::domain::ids::{ModelId, RequestId, SessionId, id_newtype};
use crate::domain::kind::{CallKind, KindLabel};
use crate::domain::label::{LabelText, Labels};
use crate::domain::observation::RunRef;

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

/// A day count that is not a date a set of rules can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RulesDateError {
    /// The count is before `RulesDate::MIN_DAYS` or after `RulesDate::MAX_DAYS`.
    #[error("the date of rules is a day from 0000-01-01 to 9999-12-31")]
    OutOfRange,
}

/// The day a set of rules was written, as a count of days since the Unix epoch
/// (1970-01-01, which is day 0).
///
/// The domain carries the day: it does not order it, compute with it, parse it
/// or write it, and it knows no calendar. The range is closed so that every day
/// in it is writable as four digits of year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RulesDate {
    days_since_epoch: i32,
}

impl RulesDate {
    /// The first day rules can be dated: 0000-01-01.
    pub const MIN_DAYS: i32 = -719_528;

    /// The last day rules can be dated: 9999-12-31.
    pub const MAX_DAYS: i32 = 2_932_896;

    /// The day `days` after the Unix epoch (before it, when negative).
    ///
    /// # Errors
    ///
    /// [`RulesDateError::OutOfRange`]: the count is outside the range.
    pub fn new(days: i32) -> Result<RulesDate, RulesDateError> {
        if (Self::MIN_DAYS..=Self::MAX_DAYS).contains(&days) {
            Ok(Self {
                days_since_epoch: days,
            })
        } else {
            Err(RulesDateError::OutOfRange)
        }
    }

    /// The count of days since the Unix epoch.
    pub fn days_since_epoch(&self) -> i32 {
        self.days_since_epoch
    }
}

/// What names a set of rules: its id, its version, the day it was written and
/// the digest of its bytes (REQ-23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesRef {
    id: RulesId,
    version: RulesVersion,
    date: RulesDate,
    digest: RulesDigest,
}

impl RulesRef {
    /// The reference of a set of rules.
    pub fn new(id: RulesId, version: RulesVersion, date: RulesDate, digest: RulesDigest) -> Self {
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
    pub fn date(&self) -> RulesDate {
        self.date
    }

    /// The digest of its bytes.
    pub fn digest(&self) -> &RulesDigest {
        &self.digest
    }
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
    /// [`ClassRulesError::EmptyCondition`] when no member is named, and
    /// [`ClassRulesError::EmptyPrefix`] when `model_prefix` is empty; each names
    /// `row`, the row the condition is of.
    pub fn new(parts: ConditionParts, row: usize) -> Result<Condition, ClassRulesError> {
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
            return Err(ClassRulesError::EmptyCondition { row });
        }
        if model_prefix.as_deref() == Some("") {
            return Err(ClassRulesError::EmptyPrefix { row });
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

    /// Whether it reads the label a person gave the session.
    pub fn reads_label(&self) -> bool {
        self.label.is_some()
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

/// One row of the rules as they are written: when the condition holds, the call
/// is given the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRule {
    /// Its condition.
    pub when: Condition,
    /// The account it names, by its id.
    pub account: AccountId,
}

/// Rules as they are written: they name a chart and its accounts by id, and are
/// not yet read against it. [`ClassRules::of`] does that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenRules {
    /// What names the rules.
    pub reference: RulesRef,
    /// The chart whose accounts the rows name.
    pub chart: ChartId,
    /// The rows, in order.
    pub rows: Vec<AccountRule>,
}

/// Why rules cannot be made. A row is counted from 0.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClassRulesError {
    /// A row names no member, and would hold of every call.
    #[error(
        "`rules[{row}].when` names no member; name one or more, since a row that holds of every call would fold what no other row covers into it"
    )]
    EmptyCondition {
        /// The row.
        row: usize,
    },
    /// A prefix of a model's name is empty.
    #[error("`rules[{row}].when.model_prefix` is empty; write the start of a model's name")]
    EmptyPrefix {
        /// The row.
        row: usize,
    },
    /// The chart given is not the one the rules name.
    #[error("the rules name the chart {named}, and were read against the chart {given}")]
    AnotherChart {
        /// The chart the rules name.
        named: ChartId,
        /// The chart they were read against.
        given: ChartId,
    },
    /// A row gives an account the chart never had.
    #[error(
        "`rules[{row}]` gives the account {account}, which the chart does not have; give one that `tokenprobe account list` shows"
    )]
    UnknownAccount {
        /// The row.
        row: usize,
        /// The account.
        account: AccountId,
    },
    /// A row that does not read a session's label gives an account that is
    /// retired, or that was merged into one that is.
    #[error(
        "`rules[{row}]` gives the account \"{}\", which is retired; give another account, or restore it",
        .account.as_str()
    )]
    RetiredAccount {
        /// The row.
        row: usize,
        /// The name of the retired account.
        account: AccountName,
    },
}

/// The account a row gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GivenAccount {
    /// The account the call is given, active in the chart the rules were read
    /// against; or, when the row reads a session's label, retired.
    pub account: AccountId,
    /// The account the row names, when that one was merged into
    /// [`Self::account`].
    pub merged_from: Option<AccountId>,
}

/// Where a call is: the account a row gave it with that row, or a place that is
/// not an account ([`crate::domain::chart::NotAnAccount`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classification {
    /// A row gave the call this account.
    Account {
        /// The account.
        given: GivenAccount,
        /// The row, counted from 0.
        row: usize,
    },
    /// Every row fails of the call.
    Unclassified,
    /// The first row that does not fail is undecided of the call: it rests on
    /// what no event observed (ADR-89). Not an account, and not unclassified.
    NotObserved,
}

/// A row whose account was read in the chart.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReadRow {
    when: Condition,
    given: GivenAccount,
}

/// A set of rules read against its chart: the rows, read in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassRules {
    reference: RulesRef,
    chart: Chart,
    rows: Vec<ReadRow>,
}

impl ClassRules {
    /// The rules `written`, their accounts read under the last version of
    /// `chart`.
    ///
    /// # Errors
    ///
    /// [`ClassRulesError`]: `chart` is not the one they name, or a row gives an
    /// account that is not there, or, without reading a session's label, one that
    /// is retired. The first such row is named.
    pub fn of(written: WrittenRules, chart: Chart) -> Result<ClassRules, ClassRulesError> {
        if written.chart != chart.id() {
            return Err(ClassRulesError::AnotherChart {
                named: written.chart,
                given: chart.id(),
            });
        }
        let mut rows = Vec::with_capacity(written.rows.len());
        for (row, rule) in written.rows.into_iter().enumerate() {
            let account = rule.account;
            let (now, merged_from) = match chart.read(account) {
                None => return Err(ClassRulesError::UnknownAccount { row, account }),
                Some(AccountReading::Itself(now)) => (now, None),
                Some(AccountReading::Merged { first, now }) => (now, Some(first.id())),
            };
            // A label is put by hand, and stays when its account is given no more
            // (REQ-51).
            if !now.is_active() && !rule.when.reads_label() {
                return Err(ClassRulesError::RetiredAccount {
                    row,
                    account: now.name().clone(),
                });
            }
            rows.push(ReadRow {
                when: rule.when,
                given: GivenAccount {
                    account: now.id(),
                    merged_from,
                },
            });
        }
        Ok(ClassRules {
            reference: written.reference,
            chart,
            rows,
        })
    }

    /// What names the rules.
    pub fn reference(&self) -> &RulesRef {
        &self.reference
    }

    /// The chart whose accounts the rows give, as its last version has it.
    pub fn chart(&self) -> &Chart {
        &self.chart
    }

    /// Where a call with `traits` is: the one place it is decided.
    ///
    /// The rows are read in order, to the first that does not fail of the call.
    /// A row that holds gives its account; a row that is undecided, because it
    /// reads what no event observed, gives [`Classification::NotObserved`],
    /// since whether it holds would change the place; and when every row fails
    /// the call is unclassified.
    pub fn classify(&self, traits: &CallTraits<'_>) -> Classification {
        for (row, rule) in self.rows.iter().enumerate() {
            match rule.when.holds(traits) {
                Truth::Fails => {}
                Truth::Holds => {
                    return Classification::Account {
                        given: rule.given,
                        row,
                    };
                }
                Truth::Undecided => return Classification::NotObserved,
            }
        }
        Classification::Unclassified
    }
}

/// The names of the agent each call's observations carry, by request id.
pub type AgentNames = BTreeMap<RequestId, BTreeSet<AgentName>>;

/// The calls of a range sorted under a set of rules: the calls, the rules, the
/// one map of each call's place, and the label each session with a call in
/// range has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassAccount {
    rules: ClassRules,
    calls: Calls,
    /// The place of each call of the range, worked out once, with the agent
    /// names the call was read with.
    placed: BTreeMap<RequestId, (Classification, BTreeSet<AgentName>)>,
    labels: BTreeMap<SessionId, LabelText>,
}

impl ClassAccount {
    /// Classifies each call of `calls` under `rules`, reading the agent names of
    /// `agents` and the labels of `labels`. The account keeps the calls, so that
    /// the calls as they were sorted can be read from it.
    pub fn of(
        calls: Calls,
        agents: &AgentNames,
        labels: &Labels,
        rules: ClassRules,
    ) -> ClassAccount {
        let mut placed = BTreeMap::new();
        let mut current: BTreeMap<SessionId, LabelText> = BTreeMap::new();
        for call in calls.iter() {
            let names = agents.get(call.request_id()).cloned().unwrap_or_default();
            let label = labels.of(call.session());
            let class = rules.classify(&CallTraits {
                run: match call.run() {
                    RunRef::Main => RunPlace::Main,
                    RunRef::Agent { .. } => RunPlace::Agent,
                },
                agents: &names,
                model: call.model(),
                purpose: Purpose::of(call.kind()),
                label,
            });
            placed.insert(call.request_id().clone(), (class, names));
            if let Some(text) = label {
                current
                    .entry(call.session().clone())
                    .or_insert_with(|| text.clone());
            }
        }
        ClassAccount {
            rules,
            calls,
            placed,
            labels: current,
        }
    }

    /// The rules.
    pub fn rules(&self) -> &ClassRules {
        &self.rules
    }

    /// The calls of the range, the ones the account was made from.
    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// What was decided of `call` when the account was made: its place, with the
    /// row that gave it, and the agent names it was read with.
    /// None when the call was not among those calls.
    pub fn placed(&self, call: &Call) -> Option<(Classification, &BTreeSet<AgentName>)> {
        self.placed
            .get(call.request_id())
            .map(|(class, agents)| (*class, agents))
    }

    /// Each session with a call in range that has a label, with the label it
    /// has now (the one the rules read), in the order of the session ids.
    pub fn labels(&self) -> impl Iterator<Item = (&SessionId, &LabelText)> + '_ {
        self.labels.iter()
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! A chart and rules for the tests of the modules that read a
    //! classification.

    use uuid::Uuid;

    use super::*;
    use crate::domain::chart::{
        Change, ChartName, ChartOpening, NewAccount, Owner, Revision, RevisionId,
    };
    use crate::domain::ids::WriterName;
    use crate::domain::time::Timestamp;

    /// The account whose id is `n`.
    pub(crate) fn account(n: u128) -> AccountId {
        AccountId::from_uuid(Uuid::from_u128(n))
    }

    /// A chart of one version whose accounts are `names`, the first with the id
    /// 1, each at the top.
    pub(crate) fn chart_of(names: &[&str]) -> Chart {
        let changes = names
            .iter()
            .zip(1u128..)
            .map(|(name, n)| {
                Change::Add(NewAccount {
                    id: account(n),
                    name: AccountName::try_from(*name).expect("valid"),
                    description: None,
                    parent: None,
                    tags: BTreeSet::new(),
                    origin: None,
                })
            })
            .collect();
        Chart::new(
            ChartOpening {
                id: ChartId::from_uuid(Uuid::from_u128(100)),
                name: ChartName::try_from("test").expect("valid"),
                owner: Owner::System,
                origin: None,
            },
            vec![revision(1, None, changes)],
        )
        .expect("a chart")
    }

    /// The version `n` after `after`.
    pub(crate) fn revision(n: u128, after: Option<u128>, changes: Vec<Change>) -> Revision {
        Revision {
            id: RevisionId::from_uuid(Uuid::from_u128(n)),
            after: after.map(|n| RevisionId::from_uuid(Uuid::from_u128(n))),
            writer: WriterName::try_from("tester").expect("valid"),
            received_at: Timestamp::from_unix_nanos(1),
            changes,
        }
    }

    /// The name of the rules of these tests.
    pub(crate) fn reference() -> RulesRef {
        RulesRef::new(
            RulesId::try_from("test-rules").expect("valid"),
            RulesVersion::try_from("1").expect("valid"),
            RulesDate::new(20_800).expect("in range"),
            RulesDigest::from_sha256(&[7; 32]),
        )
    }

    /// Rows that give the accounts numbered, as rules of the chart of
    /// [`chart_of`].
    pub(crate) fn written(rows: Vec<(ConditionParts, u128)>) -> WrittenRules {
        WrittenRules {
            reference: reference(),
            chart: ChartId::from_uuid(Uuid::from_u128(100)),
            rows: rows
                .into_iter()
                .enumerate()
                .map(|(row, (parts, n))| AccountRule {
                    when: Condition::new(parts, row).expect("a condition"),
                    account: account(n),
                })
                .collect(),
        }
    }

    /// The place the row `row` gives with the account `n`, which was not merged.
    pub(crate) fn by_row(n: u128, row: usize) -> Classification {
        Classification::Account {
            given: GivenAccount {
                account: account(n),
                merged_from: None,
            },
            row,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{account, by_row, chart_of, reference, revision, written};
    use super::*;
    use crate::domain::call::Received;
    use crate::domain::chart::{Change, Owner};
    use crate::domain::kind::EventKind;
    use crate::domain::label::{KeptLabel, LabelKey, SessionLabel};
    use crate::domain::observation::Parent;
    use crate::domain::observation::fixtures::{FactSpec, agent};
    use crate::domain::time::Timestamp;

    fn label(word: &str) -> LabelText {
        LabelText::try_from(word).expect("valid")
    }

    fn agent_name(name: &str) -> AgentName {
        AgentName::try_from(name).expect("valid")
    }

    fn labelled_parts(word: &str) -> ConditionParts {
        ConditionParts {
            label: Some(label(word)),
            ..ConditionParts::default()
        }
    }

    fn purpose_parts(run: Option<RunPlace>, word: &str) -> ConditionParts {
        ConditionParts {
            run,
            purpose: Some(KindLabel::new(word)),
            ..ConditionParts::default()
        }
    }

    fn run_parts(run: RunPlace) -> ConditionParts {
        ConditionParts {
            run: Some(run),
            ..ConditionParts::default()
        }
    }

    /// fix (1) by the label, research (2) by the agent, conversation (3) by the
    /// run and the model.
    fn rules() -> ClassRules {
        ClassRules::of(
            written(vec![
                (labelled_parts("fix"), 1),
                (
                    ConditionParts {
                        agent: Some(agent_name("Explore")),
                        ..ConditionParts::default()
                    },
                    2,
                ),
                (
                    ConditionParts {
                        run: Some(RunPlace::Main),
                        model_prefix: Some("claude-fable".to_owned()),
                        ..ConditionParts::default()
                    },
                    3,
                ),
            ]),
            chart_of(&["fix", "research", "conversation"]),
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
    fn each_row_gives_its_account_and_the_first_that_holds_decides() {
        let rules = rules();
        let none = BTreeSet::new();
        let explore: BTreeSet<AgentName> = [agent_name("Explore")].into();
        let two: BTreeSet<AgentName> = [agent_name("Explore"), agent_name("Plan")].into();
        let fable = ModelId::try_from("claude-fable-5-2").expect("valid");
        let opus = ModelId::try_from("claude-opus-5-5").expect("valid");
        let fix = label("fix");
        let silent = Purpose::NotStated;
        let place =
            |run, agents, model, label| rules.classify(&traits(run, agents, model, silent, label));
        assert_eq!(
            place(RunPlace::Main, &explore, &fable, Some(&fix)),
            by_row(1, 0)
        );
        assert_eq!(place(RunPlace::Agent, &explore, &fable, None), by_row(2, 1));
        assert_eq!(place(RunPlace::Main, &none, &fable, None), by_row(3, 2));
        // What no row covers is unclassified, and so is a call whose
        // observations name two agents.
        for agents in [&none, &two] {
            assert_eq!(
                place(RunPlace::Agent, agents, &opus, None),
                Classification::Unclassified
            );
        }
    }

    fn holds_of(parts: ConditionParts, run: RunPlace, purpose: Purpose<'_>) -> Truth {
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-fable-5-2").expect("valid");
        Condition::new(parts, 0)
            .expect("a condition")
            .holds(&traits(run, &none, &model, purpose, None))
    }

    #[test]
    fn a_purpose_holds_only_of_the_exact_words_the_event_stated() {
        // A word that differs only in case is another word, and the empty label
        // is a label.
        for (asked, said, expected) in [
            ("compact", "compact", Truth::Holds),
            ("compact", "Compact", Truth::Fails),
            ("compact", "", Truth::Fails),
            ("", "", Truth::Holds),
            ("", "compact", Truth::Fails),
        ] {
            let kind = CallKind::Event(EventKind::Unlisted(KindLabel::new(said)));
            assert_eq!(
                holds_of(
                    purpose_parts(None, asked),
                    RunPlace::Main,
                    Purpose::of(&kind)
                ),
                expected,
                "{asked:?} asked, {said:?} said"
            );
        }
    }

    #[test]
    fn a_purpose_is_read_from_the_kind_of_a_call_and_no_event_is_not_a_purpose_not_stated() {
        let compact = KindLabel::new("compact");
        assert_eq!(Purpose::of(&CallKind::NoEvent), Purpose::NotObserved);
        assert_eq!(
            Purpose::of(&CallKind::Event(EventKind::NotStated)),
            Purpose::NotStated
        );
        assert_eq!(
            Purpose::of(&CallKind::Event(EventKind::Unrecorded(compact.clone()))),
            Purpose::Stated(&compact)
        );
    }

    #[test]
    fn a_condition_fails_when_a_member_fails_and_is_undecided_only_when_none_fails() {
        let compact = KindLabel::new("compact");
        let main = RunPlace::Main;
        let alone = || purpose_parts(None, "compact");
        assert_eq!(holds_of(alone(), main, Purpose::NotStated), Truth::Fails);
        assert_eq!(
            holds_of(alone(), main, Purpose::NotObserved),
            Truth::Undecided
        );
        // Another member that fails decides, whatever the purpose is.
        let in_agent = || purpose_parts(Some(RunPlace::Agent), "compact");
        assert_eq!(
            holds_of(in_agent(), main, Purpose::NotObserved),
            Truth::Fails
        );
        assert_eq!(
            holds_of(in_agent(), RunPlace::Agent, Purpose::NotObserved),
            Truth::Undecided
        );
        assert_eq!(
            holds_of(in_agent(), main, Purpose::Stated(&compact)),
            Truth::Fails
        );
        assert_eq!(
            holds_of(in_agent(), RunPlace::Agent, Purpose::Stated(&compact)),
            Truth::Holds
        );
        // A condition that does not read the purpose holds of every purpose.
        for purpose in [
            Purpose::NotObserved,
            Purpose::NotStated,
            Purpose::Stated(&compact),
        ] {
            assert_eq!(holds_of(run_parts(main), main, purpose), Truth::Holds);
        }
    }

    #[test]
    fn a_row_undecided_of_a_call_gives_not_observed_and_a_row_that_fails_is_passed_over() {
        let rules = ClassRules::of(
            written(vec![
                (labelled_parts("fix"), 1),
                (purpose_parts(Some(RunPlace::Agent), "compact"), 2),
                (run_parts(RunPlace::Main), 3),
            ]),
            chart_of(&["fix", "compaction", "other"]),
        )
        .expect("rules");
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-fable-5-2").expect("valid");
        let fix = label("fix");
        let compact = KindLabel::new("compact");
        let place =
            |run, purpose, label| rules.classify(&traits(run, &none, &model, purpose, label));
        // The row that reads the purpose fails on the run, so the next holds.
        assert_eq!(
            place(RunPlace::Main, Purpose::NotObserved, None),
            by_row(3, 2)
        );
        // It is the first that does not fail: it decides nothing, and says so.
        assert_eq!(
            place(RunPlace::Agent, Purpose::NotObserved, None),
            Classification::NotObserved
        );
        // A row before it that holds decides, whatever follows it.
        assert_eq!(
            place(RunPlace::Agent, Purpose::NotObserved, Some(&fix)),
            by_row(1, 0)
        );
        assert_eq!(
            place(RunPlace::Agent, Purpose::NotStated, None),
            Classification::Unclassified
        );
        assert_eq!(
            place(RunPlace::Agent, Purpose::Stated(&compact), None),
            by_row(2, 1)
        );
    }

    #[test]
    fn a_condition_that_names_nothing_is_refused_with_its_row() {
        assert_eq!(
            Condition::new(ConditionParts::default(), 3),
            Err(ClassRulesError::EmptyCondition { row: 3 })
        );
        assert_eq!(
            Condition::new(
                ConditionParts {
                    model_prefix: Some(String::new()),
                    ..ConditionParts::default()
                },
                1
            ),
            Err(ClassRulesError::EmptyPrefix { row: 1 })
        );
    }

    /// `chart` with `changes` after its last version, which is its first.
    fn changed(chart: &Chart, changes: Vec<Change>) -> Chart {
        chart
            .revised(Owner::System, revision(2, Some(1), changes))
            .expect("changed")
    }

    #[test]
    fn a_row_that_gives_a_merged_account_gives_the_one_it_was_merged_into_and_names_the_first() {
        let chart = changed(
            &chart_of(&["fix", "research", "conversation"]),
            vec![
                Change::Merge {
                    from: account(1),
                    into: account(2),
                },
                Change::Merge {
                    from: account(2),
                    into: account(3),
                },
            ],
        );
        let rules =
            ClassRules::of(written(vec![(run_parts(RunPlace::Main), 1)]), chart).expect("rules");
        let model = ModelId::try_from("m").expect("valid");
        assert_eq!(
            rules.classify(&traits(
                RunPlace::Main,
                &BTreeSet::new(),
                &model,
                Purpose::NotStated,
                None
            )),
            Classification::Account {
                given: GivenAccount {
                    account: account(3),
                    merged_from: Some(account(1)),
                },
                row: 0,
            }
        );
    }

    #[test]
    fn rules_that_do_not_fit_the_chart_are_refused_with_the_row() {
        let chart = chart_of(&["a", "b"]);
        let rows = |n| {
            written(vec![
                (run_parts(RunPlace::Main), 1),
                (run_parts(RunPlace::Agent), n),
            ])
        };
        assert_eq!(
            ClassRules::of(rows(9), chart.clone()),
            Err(ClassRulesError::UnknownAccount {
                row: 1,
                account: account(9)
            })
        );
        let retired = changed(
            &chart,
            vec![Change::Retire {
                account: account(2),
            }],
        );
        assert_eq!(
            ClassRules::of(rows(2), retired.clone()),
            Err(ClassRulesError::RetiredAccount {
                row: 1,
                account: AccountName::try_from("b").expect("valid")
            })
        );
        // A session labelled with it by hand keeps it.
        let label = ConditionParts {
            label: Some(LabelText::try_from("b").expect("valid")),
            ..ConditionParts::default()
        };
        assert!(ClassRules::of(written(vec![(label, 2)]), retired).is_ok());
        let another = ChartId::from_uuid(uuid::Uuid::from_u128(5));
        assert_eq!(
            ClassRules::of(
                WrittenRules {
                    reference: reference(),
                    chart: another,
                    rows: Vec::new()
                },
                chart.clone()
            ),
            Err(ClassRulesError::AnotherChart {
                named: another,
                given: chart.id()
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

    /// The place of each call of the account, by its request id.
    fn places(account: &ClassAccount) -> BTreeMap<&str, Classification> {
        account
            .calls()
            .iter()
            .map(|call| {
                let (class, _) = account.placed(call).expect("a call of the range");
                (call.request_id().as_str(), class)
            })
            .collect()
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
                SessionId::try_from(session).expect("valid"),
                None,
                label(word),
                Timestamp::from_unix_nanos(1),
            ),
        )])
        .expect("a chain")
    }

    #[test]
    fn each_call_is_put_in_one_place_with_what_it_was_read_by() {
        let fable = "claude-fable-5-2";
        let opus = "claude-opus-5-5";
        let calls = calls_of(&[
            (FactSpec::event("r1").session("s1").model(fable), None),
            (FactSpec::event("r2").session("s1").model(opus), None),
            (
                FactSpec::event("r3")
                    .session("s1")
                    .run(agent_run("a1"))
                    .model(opus),
                None,
            ),
            (FactSpec::event("r4").session("s2").model(opus), None),
        ]);
        let mut agents = AgentNames::new();
        agents.insert(
            RequestId::try_from("r3").expect("valid"),
            [agent_name("Explore")].into(),
        );
        let sorted = ClassAccount::of(calls.clone(), &agents, &labelled("s2", "fix"), rules());
        assert_eq!(sorted.calls(), &calls);
        assert_eq!(
            places(&sorted),
            BTreeMap::from([
                ("r1", by_row(3, 2)),
                ("r2", Classification::Unclassified),
                ("r3", by_row(2, 1)),
                ("r4", by_row(1, 0)),
            ])
        );
        for call in calls.iter() {
            let (_, names) = sorted.placed(call).expect("a call of the range");
            assert_eq!(names.len(), usize::from(call.request_id().as_str() == "r3"));
        }
        let current: Vec<(&str, &str)> = sorted
            .labels()
            .map(|(session, text)| (session.as_str(), text.as_str()))
            .collect();
        assert_eq!(current, vec![("s2", "fix")]);

        // Changed rules give a changed classification of the same calls.
        let other = ClassRules::of(
            written(vec![(run_parts(RunPlace::Main), 1)]),
            chart_of(&["all"]),
        )
        .expect("rules");
        let after = ClassAccount::of(calls, &agents, &Labels::default(), other);
        assert_eq!(places(&after)["r2"], by_row(1, 0));
    }

    #[test]
    fn calls_with_an_event_and_calls_without_one_are_told_apart_in_one_range() {
        let calls = calls_of(&[
            (FactSpec::event("r1"), None),
            (FactSpec::event("r2"), Some("compact")),
            // Seen in the transcript only.
            (FactSpec::transcript("m3", "r3"), None),
        ]);
        let rules = ClassRules::of(
            written(vec![
                (purpose_parts(None, "compact"), 1),
                (run_parts(RunPlace::Main), 2),
            ]),
            chart_of(&["compaction", "other"]),
        )
        .expect("rules");
        let sorted = ClassAccount::of(calls, &AgentNames::new(), &Labels::default(), rules);
        assert_eq!(
            places(&sorted),
            BTreeMap::from([
                ("r1", by_row(2, 1)),
                ("r2", by_row(1, 0)),
                ("r3", Classification::NotObserved),
            ])
        );
    }

    #[test]
    fn the_date_of_rules_may_be_the_first_and_the_last_day_and_nothing_beyond() {
        for days in [RulesDate::MIN_DAYS, -1, 0, 1, RulesDate::MAX_DAYS] {
            let date = RulesDate::new(days).expect("in range");
            assert_eq!(date.days_since_epoch(), days);
        }
        for days in [
            RulesDate::MIN_DAYS - 1,
            RulesDate::MAX_DAYS + 1,
            i32::MIN,
            i32::MAX,
        ] {
            assert_eq!(RulesDate::new(days), Err(RulesDateError::OutOfRange));
        }
    }
}
