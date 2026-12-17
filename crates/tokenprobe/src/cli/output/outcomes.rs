//! The output of `outcomes`: the definition judged under and when, each commit
//! linked to a run with its state and what it rests on, the count of each state
//! and of each reason a commit is unknown, and the calls split by the state of
//! their run, the parts adding up to the whole (REQ-13, REQ-20, REQ-27,
//! REQ-32).
//!
//! It writes what [`OutcomeAccount`] holds and decides nothing; every kind is
//! named by [`wire_names`]. The part `not_observed` is written like any other
//! part, with its figures, 0 included; the line of the text that says why it is
//! there is written when the core has a run in it.
//!
//! `judged_at` is a `Moment`, stated by `conventions.time`.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::domain::classed::KindStates;
use tokenprobe::domain::classify::ClassRules;
use tokenprobe::domain::commit::CommitHash;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::link::evidence::Strength;
use tokenprobe::domain::link::links::LinkedRun;
use tokenprobe::domain::link_account::UnlinkedRun;
use tokenprobe::domain::outcome::{
    Answer, Basis, Condition, DefinitionRef, JudgedUnit, OutcomeAccount, OutcomePart, OutcomeState,
    RefTarget, Shadowed,
};
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::infra::rfc3339::date_text;
use tokenprobe::infra::wire_names;

use super::classes::KindsOutput;
use super::links::{ScopeOutput, run_in_session, strength_phrase};
use super::{
    ComputedStatus, CostOutput, DamagedFilesOutput, Location, Moment, NOTICE, RunName,
    TimeConvention, Unreadable, ledger_line,
};

/// The version of the document of `outcomes`: 2, since the part of a run may be
/// `not_observed`, and `no_link` no longer holds a run of a session the ledger
/// holds no commit sighting of (ADR-89).
const OUTCOMES_VERSION: u8 = 2;

/// What the text says where a run is `not_observed`: why it is, and how to give
/// it what it lacks.
const NOT_OBSERVED_LINE: &str =
    "not observed: no commit sighting of the session; tokenprobe setup --print shows the hook";

/// The result of `outcomes`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct OutcomesOutput {
    v: u8,
    ledger: Location,
    session: Option<String>,
    definition: DefinitionOutput,
    estimates: &'static str,
    judged_at: Moment,
    github: Option<String>,
    conventions: TimeConvention,
    states: StatesOutput,
    unknown_reasons: ReasonsOutput,
    shadowed_rows: Vec<ShadowedOutput>,
    commits: Vec<CommitOutput>,
    totals: ScopeOutput,
    parts: PartsOutput,
    runs: Vec<RunOutput>,
    /// The commits of each state by the kind of their run, and the tokens and
    /// cost of each kind's calls by the outcome part of their run, with the
    /// rules classified under; `null` without `--rules` or `--rules-template`.
    kinds: Option<KindsOutput>,
    unreadable_records: u64,
    damaged_files: DamagedFilesOutput,
    cost: CostOutput,
    /// Whether the account has a run in the part `not_observed`, as the core
    /// counts it: what the text says a line for. Not a member.
    #[serde(skip)]
    has_not_observed: bool,
}

/// What names the definition (REQ-32); `measure` names its definition the
/// same way.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct DefinitionOutput {
    id: String,
    version: String,
    date: String,
    sha256: String,
}

impl DefinitionOutput {
    pub(super) fn of(reference: &DefinitionRef) -> Self {
        Self {
            id: reference.id().as_str().to_owned(),
            version: reference.version().as_str().to_owned(),
            date: date_text(reference.date()),
            sha256: reference.digest().to_hex(),
        }
    }

    /// `definition: <id> version <version> (<date>, sha256 <digest>)`.
    pub(super) fn line(&self) -> String {
        format!(
            "definition: {} version {} ({}, sha256 {})",
            self.id, self.version, self.date, self.sha256
        )
    }
}

/// `estimates: excluded (records only)` or `estimates: counted`, from the
/// name `wire_names::estimates_switch` gives.
pub(super) fn estimates_line(estimates: &str) -> String {
    format!(
        "estimates: {}",
        match estimates {
            "excluded" => "excluded (records only)",
            _ => "counted",
        }
    )
}

/// How many commits are in each state, every state written.
#[derive(Debug, PartialEq, Eq)]
struct StatesOutput(Vec<(OutcomeState, u64)>);

impl Serialize for StatesOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (state, count) in &self.0 {
            map.serialize_entry(wire_names::outcome_state(*state), count)?;
        }
        map.end()
    }
}

/// How many commits are unknown for each reason, the reasons with none left
/// out.
#[derive(Debug, PartialEq, Eq)]
struct ReasonsOutput(Vec<(&'static str, u64)>);

impl Serialize for ReasonsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, count) in &self.0 {
            map.serialize_entry(name, count)?;
        }
        map.end()
    }
}

/// A row that never gives its own state, and the earlier row that holds first.
/// It can still end the reading as unknown.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ShadowedOutput {
    row: usize,
    by: usize,
}

/// A condition as the definition's file writes it.
#[derive(Debug, PartialEq, Eq)]
struct ConditionOutput(Condition);

impl Serialize for ConditionOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("evidence", wire_names::condition_kind(&self.0))?;
        match &self.0 {
            Condition::Reachable(RefTarget::Exact(name)) | Condition::Reverted(name) => {
                map.serialize_entry("ref", name.as_str())?;
            }
            Condition::Reachable(RefTarget::Prefix(prefix)) => {
                map.serialize_entry("ref_prefix", prefix.as_str())?;
            }
            Condition::PullRequest(state) => {
                map.serialize_entry("state", wire_names::pull_request_state(*state))?;
            }
        }
        map.end()
    }
}

impl ConditionOutput {
    /// `reachable from refs/heads/main`, `pull request merged`.
    fn words(&self) -> String {
        match &self.0 {
            Condition::Reachable(RefTarget::Exact(name)) => {
                format!("reachable from {}", name.as_str())
            }
            Condition::Reachable(RefTarget::Prefix(prefix)) => {
                format!("reachable from a ref under {}", prefix.as_str())
            }
            Condition::Reverted(name) => format!("reverted on {}", name.as_str()),
            Condition::PullRequest(state) => {
                format!("pull request {}", wire_names::pull_request_state(*state))
            }
        }
    }
}

/// One row read, and its answer.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RowOutput {
    row: usize,
    condition: ConditionOutput,
    answer: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    strength: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl RowOutput {
    fn words(&self) -> String {
        let answer = match (&self.strength, &self.reason) {
            (Some(strength), _) => format!("holds, on {}", strength.replace('_', " ")),
            (None, Some(reason)) => format!("{}: {reason}", self.answer.replace('_', " ")),
            (None, None) => self.answer.replace('_', " "),
        };
        format!("row {}: {}: {answer}", self.row, self.condition.words())
    }
}

/// What decided a commit, as the core gives it (REQ-27). It is written as an
/// object: `kind`, the name `wire_names::basis` gives, then the members of that
/// kind and no other, in the order `row`, `at`, `stopped`, `reason`. A member
/// that does not belong to the kind is left out, never written `null`. The
/// strength a row held on is not written: it is that row's `strength`. Where
/// following stopped, the JSON writes `at` before `stopped`, and the text says
/// the stop before the commit.
#[derive(Debug, PartialEq, Eq)]
struct BasisOutput(Basis);

impl Serialize for BasisOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", wire_names::basis(&self.0))?;
        match &self.0 {
            Basis::NotFollowed(stop) => {
                map.serialize_entry("at", stop.at().as_str())?;
                map.serialize_entry("stopped", wire_names::stop(stop))?;
            }
            Basis::Missing(now) => {
                map.serialize_entry("at", now.as_str())?;
            }
            Basis::PresenceUnreadable { now, reason } => {
                map.serialize_entry("at", now.as_str())?;
                map.serialize_entry("reason", reason)?;
            }
            Basis::Row { row, strength: _ }
            | Basis::Off { row }
            | Basis::EstimateExcluded { row } => {
                map.serialize_entry("row", row)?;
            }
            Basis::Unreadable { row, reason } => {
                map.serialize_entry("row", row)?;
                map.serialize_entry("reason", reason)?;
            }
            Basis::Otherwise => {}
        }
        map.end()
    }
}

impl BasisOutput {
    /// `not followed (forked) at <h>`, `not in repository at <h>`,
    /// `row (row 0)`, `evidence unreadable (row 1): <why>`, `otherwise`.
    fn words(&self) -> String {
        let kind = wire_names::basis(&self.0).replace('_', " ");
        match &self.0 {
            Basis::NotFollowed(stop) => {
                format!(
                    "{kind} ({}) at {}",
                    wire_names::stop(stop),
                    stop.at().as_str()
                )
            }
            Basis::Missing(now) => format!("{kind} at {}", now.as_str()),
            Basis::PresenceUnreadable { now, reason } => {
                format!("{kind} at {}: {reason}", now.as_str())
            }
            Basis::Row { row, strength: _ }
            | Basis::Off { row }
            | Basis::EstimateExcluded { row } => {
                format!("{kind} (row {row})")
            }
            Basis::Unreadable { row, reason } => format!("{kind} (row {row}): {reason}"),
            Basis::Otherwise => kind,
        }
    }
}

/// The run a commit is linked to.
#[derive(Debug, PartialEq, Eq)]
enum UnitRun {
    Ledger { session: String, run: RunName },
    NoCalls(String),
}

impl Serialize for UnitRun {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            UnitRun::Ledger { session, run } => {
                map.serialize_entry("session", session)?;
                map.serialize_entry("run", run)?;
                map.serialize_entry("calls", &true)?;
            }
            UnitRun::NoCalls(words) => {
                map.serialize_entry("seen", words)?;
                map.serialize_entry("calls", &false)?;
            }
        }
        map.end()
    }
}

impl UnitRun {
    fn of(run: &LinkedRun) -> Self {
        match run {
            LinkedRun::Ledger(run) => UnitRun::Ledger {
                session: run.session().as_str().to_owned(),
                run: RunName::of(run.place()),
            },
            LinkedRun::NoCalls(seen) => UnitRun::NoCalls(run_in_session(seen)),
        }
    }

    fn words(&self) -> String {
        match self {
            UnitRun::Ledger { session, run } => format!("{} (session {session})", run.text()),
            UnitRun::NoCalls(words) => format!("{words}, which has no calls in the ledger"),
        }
    }
}

/// One commit linked to a run, judged.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CommitOutput {
    commit: String,
    run: UnitRun,
    link: &'static str,
    /// What the text says the link rests on, from the same strength as `link`.
    #[serde(skip)]
    link_strength: Strength,
    followed: &'static str,
    now: Option<String>,
    state: &'static str,
    basis: BasisOutput,
    rows: Vec<RowOutput>,
}

fn hash(commit: &CommitHash) -> String {
    commit.as_str().to_owned()
}

impl CommitOutput {
    fn of(unit: &JudgedUnit) -> Self {
        let verdict = unit.verdict();
        let rows = verdict
            .read()
            .iter()
            .map(|read| {
                let (strength, reason) = match &read.answer {
                    Answer::Holds(strength) => (Some(wire_names::strength(*strength)), None),
                    Answer::Unreadable(reason) => (None, Some(reason.clone())),
                    Answer::DoesNotHold | Answer::Off => (None, None),
                };
                RowOutput {
                    row: read.row,
                    condition: ConditionOutput(read.condition.clone()),
                    answer: wire_names::answer(&read.answer),
                    strength,
                    reason,
                }
            })
            .collect();
        Self {
            commit: hash(unit.commit()),
            run: UnitRun::of(unit.run()),
            link: wire_names::strength(unit.link()),
            link_strength: unit.link(),
            followed: wire_names::followed(unit.followed()),
            now: verdict.now().map(hash),
            state: wire_names::outcome_state(verdict.state()),
            basis: BasisOutput(verdict.basis().clone()),
            rows,
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "commit {}: {}, linked to {} by {}",
            self.commit,
            self.state,
            self.run.words(),
            strength_phrase(self.link_strength)
        ));
        match &self.now {
            Some(now) if *now != self.commit => lines.push(format!("  stands now as {now}")),
            _ => {}
        }
        lines.push(format!("  decided by: {}", self.basis.words()));
        for row in &self.rows {
            lines.push(format!("  {}", row.words()));
        }
    }
}

/// The calls of each part, named as `wire_names::outcome_part` names them.
#[derive(Debug, PartialEq, Eq)]
struct PartsOutput(Vec<(OutcomePart, ScopeOutput)>);

impl Serialize for PartsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (part, scope) in &self.0 {
            map.serialize_entry(wire_names::outcome_part(*part), scope)?;
        }
        map.end()
    }
}

/// One run's calls, with its part.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RunOutput {
    session: String,
    run: RunName,
    part: &'static str,
    #[serde(flatten)]
    scope: ScopeOutput,
}

/// How the text says a part; also how `outcomes --rules` says the part of
/// a kind's calls.
pub(super) const fn part_label(part: OutcomePart) -> &'static str {
    match part {
        OutcomePart::State(OutcomeState::Yield) => "runs whose commits are a yield",
        OutcomePart::State(OutcomeState::Loss) => "runs whose commits are a loss",
        OutcomePart::State(OutcomeState::Pending) => "runs whose commits are pending",
        OutcomePart::State(OutcomeState::Unknown) => "runs whose commits are unknown",
        OutcomePart::Mixed => "runs whose commits differ in state (not split)",
        OutcomePart::Unlinked(UnlinkedRun::Sighted) => {
            "runs with no linked commit (not attributed)"
        }
        OutcomePart::Unlinked(UnlinkedRun::NotObserved) => {
            "runs not observed (no commit sighting of their session)"
        }
    }
}

impl OutcomesOutput {
    /// The output of `account`, with what could not be counted beside it.
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        account: &OutcomeAccount,
        kinds: Option<(&KindStates, &ClassRules)>,
        github: Option<&str>,
        unreadable: Unreadable<'_>,
    ) -> Result<Self, TotalsError> {
        let commits = account.units().iter().map(CommitOutput::of).collect();
        let split = account.runs();
        let mut parts = Vec::new();
        for part in OutcomePart::ALL {
            parts.push((part, ScopeOutput::of(split.part(part))?));
        }
        let mut runs = Vec::new();
        for (run, part, view) in split.runs() {
            runs.push(RunOutput {
                session: run.session().as_str().to_owned(),
                run: RunName::of(run.place()),
                part: wire_names::outcome_part(part),
                scope: ScopeOutput::of(view)?,
            });
        }
        let all = split.all();
        Ok(Self {
            v: OUTCOMES_VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            definition: DefinitionOutput::of(account.definition()),
            estimates: wire_names::estimates_switch(account.estimates()),
            judged_at: Moment::of(account.judged_at()),
            github: github.map(str::to_owned),
            conventions: TimeConvention::new(),
            states: StatesOutput(
                OutcomeState::ALL
                    .into_iter()
                    .map(|state| (state, account.count(state)))
                    .collect(),
            ),
            unknown_reasons: ReasonsOutput(
                account
                    .unknown_reasons()
                    .map(|(reason, count)| (wire_names::unknown_reason(reason), count))
                    .collect(),
            ),
            shadowed_rows: account
                .shadowed()
                .iter()
                .map(|Shadowed { row, by }| ShadowedOutput { row: *row, by: *by })
                .collect(),
            commits,
            totals: ScopeOutput::of(all)?,
            parts: PartsOutput(parts),
            runs,
            kinds: kinds
                .map(|(states, rules)| KindsOutput::of(states, rules))
                .transpose()?,
            unreadable_records: unreadable.records,
            damaged_files: DamagedFilesOutput::of(unreadable.damaged),
            cost: CostOutput {
                computed: ComputedStatus::of(&all.cost()),
                notice: NOTICE,
            },
            has_not_observed: split
                .part(OutcomePart::Unlinked(UnlinkedRun::NotObserved))
                .totals()
                .calls()
                > 0,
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
            self.definition.line(),
            estimates_line(self.estimates),
            format!("judged at: {}", self.judged_at),
            match &self.github {
                None => "github: off (nothing sent)".to_owned(),
                Some(name) => format!("github: {name}"),
            },
        ];
        for (state, count) in &self.states.0 {
            lines.push(format!("{}: {count}", wire_names::outcome_state(*state)));
        }
        if self.unknown_reasons.0.is_empty() {
            lines.push("unknown by reason: none".to_owned());
        } else {
            lines.push("unknown by reason:".to_owned());
            for (name, count) in &self.unknown_reasons.0 {
                lines.push(format!("  {}: {count}", name.replace('_', " ")));
            }
        }
        for shadowed in &self.shadowed_rows {
            lines.push(format!(
                "row {} never gives its own state: row {} holds wherever it does",
                shadowed.row, shadowed.by
            ));
        }
        for commit in &self.commits {
            commit.lines(&mut lines);
        }
        self.totals.lines(&mut lines, "");
        for (part, scope) in &self.parts.0 {
            lines.push(format!("{}:", part_label(*part)));
            scope.lines(&mut lines, "  ");
        }
        if self.has_not_observed {
            lines.push(NOT_OBSERVED_LINE.to_owned());
        }
        if let Some(kinds) = &self.kinds {
            kinds.lines(&mut lines);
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
                run.part.replace('_', " ")
            ));
            run.scope.lines(&mut lines, "  ");
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use tokenprobe::domain::commit::ObjectHash;
    use tokenprobe::domain::link::replacement::Stop;
    use tokenprobe::domain::nonempty::NonEmpty;

    use super::*;

    fn at() -> CommitHash {
        CommitHash::from_object(
            ObjectHash::try_from("1".repeat(40).as_str()).expect("an object hash"),
        )
    }

    #[test]
    fn every_basis_is_written_with_its_kind_and_only_its_members_and_said_so() {
        let hash = "1".repeat(40);
        let cases: Vec<(Basis, String, String)> = vec![
            (
                Basis::NotFollowed(Stop::Forked {
                    at: at(),
                    first: at(),
                    rest: NonEmpty::with_head(at(), vec![]),
                }),
                format!(r#"{{"kind":"not_followed","at":"{hash}","stopped":"forked"}}"#),
                format!("not followed (forked) at {hash}"),
            ),
            // `Stop::Uncounted` holds a `Replacement`, which has no public
            // constructor, so this crate's unit tests cannot build it. The
            // program test `a_commit_whose_following_stopped_is_unknown_with_where_and_why`
            // in `tests/outcomes.rs` pins its bytes and its text end to end.
            (
                Basis::NotFollowed(Stop::Returns { at: at() }),
                format!(r#"{{"kind":"not_followed","at":"{hash}","stopped":"returns"}}"#),
                format!("not followed (returns) at {hash}"),
            ),
            (
                Basis::Missing(at()),
                format!(r#"{{"kind":"not_in_repository","at":"{hash}"}}"#),
                format!("not in repository at {hash}"),
            ),
            (
                Basis::PresenceUnreadable {
                    now: at(),
                    reason: "no answer".to_owned(),
                },
                format!(r#"{{"kind":"presence_unreadable","at":"{hash}","reason":"no answer"}}"#),
                format!("presence unreadable at {hash}: no answer"),
            ),
            (
                Basis::Row {
                    row: 0,
                    strength: Strength::Estimate,
                },
                r#"{"kind":"row","row":0}"#.to_owned(),
                "row (row 0)".to_owned(),
            ),
            (
                Basis::Unreadable {
                    row: 1,
                    reason: "no answer".to_owned(),
                },
                r#"{"kind":"evidence_unreadable","row":1,"reason":"no answer"}"#.to_owned(),
                "evidence unreadable (row 1): no answer".to_owned(),
            ),
            (
                Basis::Off { row: 2 },
                r#"{"kind":"adapter_off","row":2}"#.to_owned(),
                "adapter off (row 2)".to_owned(),
            ),
            (
                Basis::EstimateExcluded { row: 3 },
                r#"{"kind":"estimate_excluded","row":3}"#.to_owned(),
                "estimate excluded (row 3)".to_owned(),
            ),
            (
                Basis::Otherwise,
                r#"{"kind":"otherwise"}"#.to_owned(),
                "otherwise".to_owned(),
            ),
        ];
        for (basis, written, said) in cases {
            assert_eq!(
                serde_json::to_string(&BasisOutput(basis.clone())).expect("serializes"),
                written,
                "{basis:?}"
            );
            assert_eq!(BasisOutput(basis.clone()).words(), said, "{basis:?}");
        }
    }
}
