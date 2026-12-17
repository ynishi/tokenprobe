//! What `classes` and `label` print, and what `outcomes --rules` adds: the
//! rules classified under, the calls split by kind and by share with what no
//! rule covers apart, the kind of each run, and the commits of each state by
//! the kind of their run (REQ-22, REQ-23, REQ-25, REQ-26, REQ-27).
//!
//! ```text
//! ReadClasses  ─ClassesOutput::new─> { rules, kind_sources[], totals, kinds[], shares{},
//!                                      runs[], labels{ <session>: <label> } }
//! KeepOutcome<KeptLabel> ─LabelOutput::new─> { kept: wire_names::kept, conventions, label }
//! KindStates   ─KindsOutput::of────> { rules, by_kind{ <kind>: { <state>: n } },
//!                                      calls_by_kind{ <kind>: { <part>: figures } } }
//! ```
//!
//! The time a label was made is a `Moment`, stated by `conventions.time`.
//!
//! It writes what the core holds and decides nothing; every kind of the core is
//! named by [`wire_names`], and every kind of work by the name the rules give it.
//! A place `not_observed` is written like any other place, with its figures,
//! 0 included: whether a call is in it is the core's
//! ([`tokenprobe::domain::classify::ClassAccount`]), and the text says why it is
//! there only when a call is.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::app::classes::ReadClasses;
use tokenprobe::app::kept::KeepOutcome;
use tokenprobe::domain::classed::{KindStates, UnitKind};
use tokenprobe::domain::classify::{ClassRules, KindSlot, RulesRef, RunKind, ShareSlot};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::label::KeptLabel;
use tokenprobe::domain::outcome::{OutcomePart, OutcomeState};
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::infra::rfc3339::date_text;
use tokenprobe::infra::wire_names;

use super::links::ScopeOutput;
use super::outcomes::part_label;
use super::{
    ComputedStatus, CostOutput, DamagedFilesOutput, KeptName, KindSourceOutput, Location, Moment,
    NOTICE, RunName, TimeConvention, Unreadable, VERSION, ledger_line,
};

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

/// The version of the document of `classes`: 2, since the places of a call and
/// of a run may be `not_observed`, and `direct` no longer holds a call whose
/// purpose no event observed (ADR-89).
const CLASSES_VERSION: u8 = 2;

/// The name of a place on the axis of kinds: the kind's, `unclassified` or
/// `not_observed`. The sorted entries write a place the same way.
pub(super) fn kind_name(rules: &ClassRules, slot: KindSlot) -> String {
    let name = match slot {
        KindSlot::NotObserved => wire_names::NOT_OBSERVED,
        KindSlot::Kind(_) | KindSlot::Unclassified => rules
            .kind_name(slot)
            .map_or(wire_names::UNCLASSIFIED, |kind| kind.as_str()),
    };
    name.to_owned()
}

/// The name of the kind of a run: its one kind (`not_observed` included), or
/// `mixed`. The sorted entries write the kind of a run the same way.
pub(super) fn run_kind_name(rules: &ClassRules, kind: RunKind) -> String {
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

/// The current label of each session, by the session's id, in the order the
/// account gives them.
#[derive(Debug, PartialEq, Eq)]
struct LabelsOutput(Vec<(String, String)>);

impl Serialize for LabelsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (session, label) in &self.0 {
            map.serialize_entry(session, label)?;
        }
        map.end()
    }
}

/// The result of `classes`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ClassesOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    rules: RulesOutput,
    /// What the kinds of the calls were read with, written as `reconcile`
    /// writes it.
    kind_sources: Vec<KindSourceOutput>,
    totals: ScopeOutput,
    kinds: Vec<KindOutput>,
    shares: SharesOutput,
    runs: Vec<RunKindOutput>,
    /// The label each session of the range has now, which the rules read.
    labels: LabelsOutput,
    unreadable_records: u64,
    damaged_files: DamagedFilesOutput,
    cost: CostOutput,
    /// Whether the account has a call in a place `not_observed`, on either axis,
    /// as the core counts it: what the text says a line for. Not a member.
    #[serde(skip)]
    has_not_observed: bool,
}

/// What the text says where a call is `not_observed`: why it is, and how to give
/// it what it lacks.
const NOT_OBSERVED_LINE: &str = "not observed: the purpose of a call, which only its event carries (tokenprobe setup --print shows how to send the events)";

impl ClassesOutput {
    /// The output of what `read` holds, with what could not be counted beside
    /// it.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        read: &ReadClasses,
        unreadable: Unreadable<'_>,
    ) -> Result<Self, TotalsError> {
        let account = read.account();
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
        let all = account.totals();
        Ok(Self {
            v: CLASSES_VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            rules: RulesOutput::of(rules.reference()),
            kind_sources: read
                .kind_sources()
                .iter()
                .map(KindSourceOutput::of)
                .collect(),
            totals: ScopeOutput::of(all)?,
            kinds,
            shares: SharesOutput(shares),
            runs,
            labels: LabelsOutput(
                account
                    .labels()
                    .map(|(session, label)| {
                        (session.as_str().to_owned(), label.as_str().to_owned())
                    })
                    .collect(),
            ),
            unreadable_records: unreadable.records,
            damaged_files: DamagedFilesOutput::of(unreadable.damaged),
            cost: CostOutput {
                computed: ComputedStatus::of(&all.cost()),
                notice: NOTICE,
            },
            has_not_observed: account.kind_count(KindSlot::NotObserved) > 0
                || account.share_count(ShareSlot::NotObserved) > 0,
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
        // What the kinds were read with comes before the figures that rest on it.
        lines.extend(self.kind_sources.iter().map(KindSourceOutput::line));
        self.totals.lines(&mut lines, "");
        for kind in &self.kinds {
            lines.push(format!("kind {}:", kind.kind));
            kind.scope.lines(&mut lines, "  ");
        }
        for (slot, scope) in &self.shares.0 {
            lines.push(format!("share {}:", wire_names::share_slot(*slot)));
            scope.lines(&mut lines, "  ");
        }
        if self.has_not_observed {
            lines.push(NOT_OBSERVED_LINE.to_owned());
        }
        match &self.totals.figures.computed_cost {
            Some(computed) => lines.push(format!("price table: {}", computed.table.words())),
            None => lines.push(self.cost.computed.line()),
        }
        lines.push(format!("notice: {}", self.cost.notice));
        lines.push(format!("unreadable records: {}", self.unreadable_records));
        self.damaged_files.lines(&mut lines);
        for run in &self.runs {
            lines.push(format!(
                "run: {} (session {}): {}",
                run.run.text(),
                run.session,
                run.kind
            ));
        }
        for (session, label) in &self.labels.0 {
            lines.push(format!("label: the session {session} is labelled {label}"));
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
    made_at: Moment,
}

impl LabelHeld {
    fn of(kept: &KeptLabel) -> Self {
        let label = kept.label();
        Self {
            key: kept.key().to_hex(),
            session: label.session().as_str().to_owned(),
            label: label.text().as_str().to_owned(),
            follows: label.after().map(|key| key.to_hex()),
            made_at: Moment::of(label.made_at()),
        }
    }
}

/// The result of `label`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LabelOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    label: LabelHeld,
}

impl LabelOutput {
    /// The output of a label that came to `outcome`.
    pub(crate) fn new(location: Location, outcome: &KeepOutcome<KeptLabel>) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            kept: KeptName(outcome.kept()),
            conventions: TimeConvention::new(),
            label: LabelHeld::of(outcome.record()),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let said = self.kept.said("label");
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
/// written, then `unclassified`, `not_observed`, `mixed` and `no_calls` (REQ-26).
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

/// The calls of one kind of work in each outcome part, every part written,
/// named as `wire_names::outcome_part` names them.
#[derive(Debug, PartialEq, Eq)]
struct PartFigures(Vec<(OutcomePart, ScopeOutput)>);

impl Serialize for PartFigures {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (part, scope) in &self.0 {
            map.serialize_entry(wire_names::outcome_part(*part), scope)?;
        }
        map.end()
    }
}

/// The calls of each kind of work by the outcome part of their run, every kind
/// of the rules written, then `unclassified` and `not_observed` (REQ-26).
#[derive(Debug, PartialEq, Eq)]
struct CallsByKind(Vec<(String, PartFigures)>);

impl Serialize for CallsByKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (kind, parts) in &self.0 {
            map.serialize_entry(kind, parts)?;
        }
        map.end()
    }
}

/// What `outcomes --rules` adds.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct KindsOutput {
    rules: RulesOutput,
    by_kind: ByKind,
    /// The tokens and cost of the calls of each kind in the runs of each
    /// outcome part: the yield of a kind is its `yield` part, under the
    /// definition the output names.
    calls_by_kind: CallsByKind,
}

impl KindsOutput {
    pub(super) fn of(states: &KindStates, rules: &ClassRules) -> Result<Self, TotalsError> {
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
        let mut calls_by_kind = Vec::new();
        for slot in rules.kind_slots() {
            let mut parts = Vec::new();
            for part in OutcomePart::ALL {
                parts.push((part, ScopeOutput::of(states.figure(slot, part))?));
            }
            calls_by_kind.push((kind_name(rules, slot), PartFigures(parts)));
        }
        Ok(Self {
            rules: RulesOutput::of(rules.reference()),
            by_kind: ByKind(by_kind),
            calls_by_kind: CallsByKind(calls_by_kind),
        })
    }

    /// The lines of the text: the rules, each kind with its counts, then each
    /// kind with the figures of its calls in each part.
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
        lines.push("calls by kind and by the state of their run:".to_owned());
        for (kind, parts) in &self.calls_by_kind.0 {
            lines.push(format!("  kind {kind}:"));
            for (part, scope) in &parts.0 {
                lines.push(format!("    {}:", part_label(*part)));
                scope.lines(lines, "      ");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tokenprobe::app::kept::Kept;
    use tokenprobe::domain::label::{LabelKey, LabelText, SessionLabel};
    use tokenprobe::domain::time::Timestamp;

    use crate::cli::location::Source;

    use super::*;

    /// What every document says of the form of a time.
    const TIME: &str = "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one";

    fn location() -> Location {
        Location {
            path: Path::new("/tmp/ledger").to_path_buf(),
            from: Source::Argument,
        }
    }

    fn kept_label() -> KeptLabel {
        KeptLabel::new(
            LabelKey::from_sha256(&[1; 32]),
            SessionLabel::new(
                SessionId::try_from("s1").expect("a session id"),
                None,
                LabelText::try_from("feature").expect("a label text"),
                Timestamp::from_unix_nanos(3),
            ),
        )
    }

    /// The outcome of a label kept new: the one place this module builds it.
    fn kept_new(kept: KeptLabel) -> KeepOutcome<KeptLabel> {
        KeepOutcome::of(Kept::New, kept)
    }

    /// The outcome of a label kept already by another command: the one place
    /// this module builds it.
    fn kept_already(kept: KeptLabel) -> KeepOutcome<KeptLabel> {
        KeepOutcome::of(Kept::Already, kept)
    }

    fn document(kept: &str) -> String {
        format!(
            concat!(
                r#"{{"v":1,"ledger":{{"path":"/tmp/ledger","from":"argument"}},"kept":"{kept}","#,
                r#""conventions":{{"time":"{time}"}},"#,
                r#""label":{{"key":"{key}","session":"s1","label":"feature","follows":null,"#,
                r#""made_at":"1970-01-01T00:00:00.000000003Z"}}}}"#,
            ),
            kept = kept,
            time = TIME,
            key = "01".repeat(32),
        )
    }

    #[test]
    fn a_label_new_or_already_kept_is_written_and_said_so() {
        let kept = LabelOutput::new(location(), &kept_new(kept_label()));
        assert_eq!(
            serde_json::to_string(&kept).expect("serializes"),
            document("new")
        );
        assert_eq!(
            kept.text(),
            [
                "ledger: /tmp/ledger (from argument)",
                "label kept: the session s1 is labelled feature",
                "made at: 1970-01-01T00:00:00.000000003Z",
            ]
            .join("\n")
        );

        let already = LabelOutput::new(location(), &kept_already(kept_label()));
        assert_eq!(
            serde_json::to_string(&already).expect("serializes"),
            document("already")
        );
        assert_eq!(
            already.text(),
            [
                "ledger: /tmp/ledger (from argument)",
                "label already kept: the session s1 is labelled feature",
                "made at: 1970-01-01T00:00:00.000000003Z",
            ]
            .join("\n")
        );
    }
}
