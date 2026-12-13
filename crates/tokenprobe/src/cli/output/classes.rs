//! What `classes` and `label` print, and what `outcomes --classes` adds: the
//! rules classified under, the calls split by kind and by share with what no
//! rule covers apart, the kind of each run, and the commits of each state by
//! the kind of their run (REQ-22, REQ-23, REQ-25, REQ-26, REQ-27).
//!
//! ```text
//! ClassAccount ─ClassesOutput::new─> { rules, totals, kinds[], shares{}, runs[] }
//! LabelOutcome ─LabelOutput::new───> { kept: new | already, label }
//! KindStates   ─KindsOutput::of────> { rules, by_kind{ <kind>: { <state>: n } } }
//! ```
//!
//! It writes what the core holds and decides nothing; every kind of the core is
//! named by [`wire_names`], and every kind of work by the name the rules give it.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::app::label::LabelOutcome;
use tokenprobe::domain::classify::{
    ClassAccount, ClassRules, KindSlot, KindStates, RulesRef, RunKind, ShareSlot, UnitKind,
};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::label::KeptLabel;
use tokenprobe::domain::outcome::OutcomeState;
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::infra::rfc3339::{date_text, time_text};
use tokenprobe::infra::wire_names;

use super::links::ScopeOutput;
use super::{ComputedStatus, CostOutput, Location, NOTICE, RunName, VERSION, ledger_line};

/// What names the rules (REQ-23).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct RulesOutput {
    id: String,
    version: String,
    date: String,
    sha256: String,
}

impl RulesOutput {
    pub(super) fn of(reference: &RulesRef) -> Self {
        Self {
            id: reference.id().as_str().to_owned(),
            version: reference.version().as_str().to_owned(),
            date: date_text(reference.date()),
            sha256: reference.digest().to_hex(),
        }
    }

    /// `rules: conventional version 1 (2026-12-13, sha256 …)`.
    pub(super) fn line(&self) -> String {
        format!(
            "rules: {} version {} ({}, sha256 {})",
            self.id, self.version, self.date, self.sha256
        )
    }
}

/// The name of a place on the axis of kinds: the kind's, or `unclassified`.
fn kind_name(rules: &ClassRules, slot: KindSlot) -> String {
    rules
        .kind_name(slot)
        .map_or(wire_names::UNCLASSIFIED, |kind| kind.as_str())
        .to_owned()
}

/// The name of the kind of a run: its one kind, or `mixed`.
fn run_kind_name(rules: &ClassRules, kind: RunKind) -> String {
    match kind {
        RunKind::One(slot) => kind_name(rules, slot),
        RunKind::Mixed => wire_names::MIXED.to_owned(),
    }
}

/// The calls of one kind.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct KindOutput {
    kind: String,
    #[serde(flatten)]
    scope: ScopeOutput,
}

/// The calls of each share, every place written.
#[derive(Debug, PartialEq, Eq)]
struct SharesOutput(Vec<(ShareSlot, ScopeOutput)>);

impl Serialize for SharesOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (slot, scope) in &self.0 {
            map.serialize_entry(wire_names::share_slot(*slot), scope)?;
        }
        map.end()
    }
}

/// One run, with its kind.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RunKindOutput {
    session: String,
    run: RunName,
    kind: String,
}

/// The result of `classes`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ClassesOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    rules: RulesOutput,
    totals: ScopeOutput,
    kinds: Vec<KindOutput>,
    shares: SharesOutput,
    runs: Vec<RunKindOutput>,
    unreadable_records: u64,
    cost: CostOutput,
}

impl ClassesOutput {
    /// The output of `account`.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        account: &ClassAccount,
        unreadable_records: u64,
    ) -> Result<Self, TotalsError> {
        let rules = account.rules();
        let mut kinds = Vec::new();
        for slot in rules.kind_slots() {
            kinds.push(KindOutput {
                kind: kind_name(rules, slot),
                scope: ScopeOutput::of(account.by_kind().part(slot))?,
            });
        }
        let mut shares = Vec::new();
        for slot in ShareSlot::ALL {
            shares.push((slot, ScopeOutput::of(account.by_share().part(slot))?));
        }
        let runs = account
            .runs()
            .map(|(run, kind)| RunKindOutput {
                session: run.session().as_str().to_owned(),
                run: RunName::of(run.place()),
                kind: run_kind_name(rules, kind),
            })
            .collect();
        let all = account.by_kind().all();
        Ok(Self {
            v: VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            rules: RulesOutput::of(rules.reference()),
            totals: ScopeOutput::of(all)?,
            kinds,
            shares: SharesOutput(shares),
            runs,
            unreadable_records,
            cost: CostOutput {
                computed: ComputedStatus::of(&all.cost()),
                notice: NOTICE,
            },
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
            self.rules.line(),
        ];
        self.totals.lines(&mut lines, "");
        for kind in &self.kinds {
            lines.push(format!("kind {}:", kind.kind));
            kind.scope.lines(&mut lines, "  ");
        }
        for (slot, scope) in &self.shares.0 {
            lines.push(format!("share {}:", wire_names::share_slot(*slot)));
            scope.lines(&mut lines, "  ");
        }
        match &self.totals.figures.computed_cost {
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
                run.kind
            ));
        }
        lines.join("\n")
    }
}

/// A label as the ledger holds it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LabelHeld {
    key: String,
    session: String,
    label: String,
    follows: Option<String>,
    made_at: String,
}

impl LabelHeld {
    fn of(kept: &KeptLabel) -> Self {
        let label = kept.label();
        Self {
            key: kept.key().to_hex(),
            session: label.session().as_str().to_owned(),
            label: label.text().as_str().to_owned(),
            follows: label.after().map(|key| key.to_hex()),
            made_at: time_text(label.made_at()),
        }
    }
}

/// The result of `label`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LabelOutput {
    v: u8,
    ledger: Location,
    kept: &'static str,
    label: LabelHeld,
}

impl LabelOutput {
    /// The output of a label that came to `outcome`.
    pub(crate) fn new(location: Location, outcome: &LabelOutcome) -> Self {
        let (kept, label) = match outcome {
            LabelOutcome::Kept(kept) => ("new", kept),
            LabelOutcome::AlreadyKept(kept) => ("already", kept),
        };
        Self {
            v: VERSION,
            ledger: location,
            kept,
            label: LabelHeld::of(label),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let said = if self.kept == "already" {
            "label already kept"
        } else {
            "label kept"
        };
        [
            ledger_line(&self.ledger),
            format!(
                "{said}: the session {} is labelled {}",
                self.label.session, self.label.label
            ),
            format!("made at: {}", self.label.made_at),
        ]
        .join("\n")
    }
}

/// The commits of each state under one kind of run, every state written.
#[derive(Debug, PartialEq, Eq)]
struct StateCounts(Vec<(OutcomeState, u64)>);

impl Serialize for StateCounts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (state, count) in &self.0 {
            map.serialize_entry(wire_names::outcome_state(*state), count)?;
        }
        map.end()
    }
}

/// The commits of each state by the kind of their run, every kind of the rules
/// written, then `mixed` and `no_calls` (REQ-26).
#[derive(Debug, PartialEq, Eq)]
struct ByKind(Vec<(String, StateCounts)>);

impl Serialize for ByKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (kind, counts) in &self.0 {
            map.serialize_entry(kind, counts)?;
        }
        map.end()
    }
}

/// What `outcomes --classes` adds.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct KindsOutput {
    rules: RulesOutput,
    by_kind: ByKind,
}

impl KindsOutput {
    pub(super) fn of(states: &KindStates, rules: &ClassRules) -> Self {
        let counts = |kind: UnitKind| {
            StateCounts(
                OutcomeState::ALL
                    .into_iter()
                    .map(|state| (state, states.count(kind, state)))
                    .collect(),
            )
        };
        let mut by_kind: Vec<(String, StateCounts)> = rules
            .kind_slots()
            .map(|slot| {
                let kind = UnitKind::Run(RunKind::One(slot));
                (kind_name(rules, slot), counts(kind))
            })
            .collect();
        by_kind.push((
            wire_names::MIXED.to_owned(),
            counts(UnitKind::Run(RunKind::Mixed)),
        ));
        by_kind.push((wire_names::NO_CALLS.to_owned(), counts(UnitKind::NoCalls)));
        Self {
            rules: RulesOutput::of(rules.reference()),
            by_kind: ByKind(by_kind),
        }
    }

    /// The lines of the text: the rules, then each kind with its counts.
    pub(super) fn lines(&self, lines: &mut Vec<String>) {
        lines.push(self.rules.line());
        lines.push("commits by the kind of their run:".to_owned());
        for (kind, counts) in &self.by_kind.0 {
            let said: Vec<String> = counts
                .0
                .iter()
                .map(|(state, count)| format!("{} {count}", wire_names::outcome_state(*state)))
                .collect();
            lines.push(format!("  {kind}: {}", said.join(", ")));
        }
    }
}
