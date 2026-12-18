//! The output of `outcomes`: the definition judged under and when, each commit
//! linked to a run with its state and what it rests on, the count of each state
//! and of each reason a commit is unknown, and the calls split by the state of
//! their run, the parts adding up to the whole (REQ-13, REQ-20, REQ-27,
//! REQ-32).
//!
//! It writes what [`OutcomeAccount`] holds and decides nothing; every kind is
//! named by [`wire_names`]; a basis and a row read are the core's values, each
//! written with the members of its kind and no other; the strength of a link,
//! where following ended, a state, a part and a reason a commit is unknown are
//! held as the core's values and named only when written. The part
//! `not_observed` is written like any other part, with its figures, 0
//! included; the line of the text that says why it is there is written when
//! the core has a run in it.
//!
//! `judged_at` is a `Moment`, stated by `conventions.time`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::domain::classed::KindStates;
use tokenprobe::domain::classify::ClassRules;
use tokenprobe::domain::commit::CommitHash;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::link::correction::run_words;
use tokenprobe::domain::link::evidence::Strength;
use tokenprobe::domain::link::links::LinkedRun;
use tokenprobe::domain::link::replacement::Followed;
use tokenprobe::domain::link_account::UnlinkedRun;
use tokenprobe::domain::outcome::{
    Answer, Basis, Condition, DefinitionRef, JudgedUnit, OutcomeAccount, OutcomePart, OutcomeState,
    RefTarget, RowRead, Shadowed, UnknownReason,
};
use tokenprobe::domain::place::{CallOutside, CommitOutside, CommitWork};
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::domain::work::{Tie, TieSlot, WorkGroup, WorkId, WorkPlaces};
use tokenprobe::domain::work_outcome::{
    ByWorkSlot, JudgedCommit, JudgedWork, WorkOutcomes, WorkPart,
};
use tokenprobe::infra::rfc3339::date_text;
use tokenprobe::infra::wire_names;

use super::classes::KindsOutput;
use super::links::{ScopeOutput, strength_phrase};
use super::{
    ComputedStatus, CostOutput, DamagedFilesOutput, EstimatesName, Location, Moment, NOTICE,
    RunName, TimeConvention, Unreadable, ledger_line,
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
    definition: UnitDefinitionOutput,
    estimates: EstimatesName,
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
    /// What came of each piece of work (ADR-111); `null` under a definition
    /// of unit `run`.
    work: Option<WorkOutcomesOutput>,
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

/// What names the definition of `outcomes`, with the unit it counts over
/// (ADR-111): `run` for a definition of format 1.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct UnitDefinitionOutput {
    #[serde(flatten)]
    pub(super) named: DefinitionOutput,
    pub(super) unit: &'static str,
}

impl UnitDefinitionOutput {
    pub(super) fn of(account: &OutcomeAccount) -> Self {
        Self {
            named: DefinitionOutput::of(account.definition()),
            unit: wire_names::unit(account.unit()),
        }
    }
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

/// How many commits are unknown for each reason, as the core counts them, the
/// reasons with none left out, each written as `wire_names::unknown_reason`
/// names it. The text says the name with its `_` read as a space.
#[derive(Debug, PartialEq, Eq)]
struct ReasonsOutput(Vec<(UnknownReason, u64)>);

impl Serialize for ReasonsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (reason, count) in &self.0 {
            map.serialize_entry(wire_names::unknown_reason(*reason), count)?;
        }
        map.end()
    }
}

impl ReasonsOutput {
    /// `unknown by reason: none`, or `unknown by reason:` and one line
    /// `  <name>: <count>` for each reason.
    fn lines(&self, lines: &mut Vec<String>) {
        match self.0.as_slice() {
            [] => lines.push("unknown by reason: none".to_owned()),
            counted => {
                lines.push("unknown by reason:".to_owned());
                for (reason, count) in counted {
                    lines.push(format!(
                        "  {}: {count}",
                        wire_names::unknown_reason(*reason).replace('_', " ")
                    ));
                }
            }
        }
    }
}

/// A row that never gives its own state, and the earlier row that holds first.
/// It can still end the reading as unknown.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ShadowedOutput {
    row: usize,
    by: usize,
}

/// A condition as the definition's file writes it: a view of the core's
/// condition, made where a row is written.
#[derive(Debug, PartialEq, Eq)]
struct ConditionOutput<'a>(&'a Condition);

impl Serialize for ConditionOutput<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("evidence", wire_names::condition_kind(self.0))?;
        match self.0 {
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

impl ConditionOutput<'_> {
    /// `reachable from refs/heads/main`, `pull request merged`.
    fn words(&self) -> String {
        match self.0 {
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

/// One row read, as the core gives it (REQ-27, ADR-81). It is written as an
/// object: `row`, `condition`, `answer` (the name `wire_names::answer` gives),
/// then `strength` (`wire_names::strength`) when the row holds and `reason`
/// when its evidence could not be read, and no other member.
#[derive(Debug, PartialEq, Eq)]
struct RowOutput(RowRead);

impl Serialize for RowOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let RowRead {
            row,
            condition,
            answer,
        } = &self.0;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("row", row)?;
        map.serialize_entry("condition", &ConditionOutput(condition))?;
        map.serialize_entry("answer", wire_names::answer(answer))?;
        match answer {
            Answer::Holds(strength) => {
                map.serialize_entry("strength", wire_names::strength(*strength))?;
            }
            Answer::Unreadable(reason) => map.serialize_entry("reason", reason)?,
            Answer::DoesNotHold | Answer::Off => {}
        }
        map.end()
    }
}

impl RowOutput {
    /// `row 0: reachable from refs/heads/main: holds, on record`,
    /// `row 1: pull request merged: unreadable: <why>`.
    fn words(&self) -> String {
        let RowRead {
            row,
            condition,
            answer,
        } = &self.0;
        let name = wire_names::answer(answer).replace('_', " ");
        let said = match answer {
            Answer::Holds(strength) => {
                format!(
                    "{name}, on {}",
                    wire_names::strength(*strength).replace('_', " ")
                )
            }
            Answer::Unreadable(reason) => format!("{name}: {reason}"),
            Answer::DoesNotHold | Answer::Off => name,
        };
        format!("row {row}: {}: {said}", ConditionOutput(condition).words())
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

/// The run a commit is linked to, as the core holds it. It is written as an
/// object: `session`, `run` and `calls: true` for a run of the ledger, `seen`
/// and `calls: false` for a run the ledger holds no call of.
#[derive(Debug, PartialEq, Eq)]
struct UnitRun(LinkedRun);

impl Serialize for UnitRun {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match &self.0 {
            LinkedRun::Ledger(run) => {
                map.serialize_entry("session", run.session().as_str())?;
                map.serialize_entry("run", &RunName::of(run.place()))?;
                map.serialize_entry("calls", &true)?;
            }
            LinkedRun::NoCalls(seen) => {
                map.serialize_entry("seen", &run_words(seen))?;
                map.serialize_entry("calls", &false)?;
            }
        }
        map.end()
    }
}

impl UnitRun {
    fn words(&self) -> String {
        match &self.0 {
            LinkedRun::Ledger(run) => format!(
                "{} (session {})",
                RunName::of(run.place()).text(),
                run.session().as_str()
            ),
            LinkedRun::NoCalls(seen) => {
                format!("{}, which has no calls in the ledger", run_words(seen))
            }
        }
    }
}

/// The strength of the link of a commit to its run, as the core holds it,
/// written as `wire_names::strength` names it. The text says it with
/// `strength_phrase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StrengthName(Strength);

impl Serialize for StrengthName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::strength(self.0))
    }
}

/// Where following the replacements from a commit ended, as the core holds it,
/// written as `wire_names::followed` names it: `stands`, or the name of the
/// stop.
#[derive(Debug, PartialEq, Eq)]
struct FollowedName(Followed);

impl Serialize for FollowedName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::followed(&self.0))
    }
}

/// The state of a commit, as the core holds it, written and said as
/// `wire_names::outcome_state` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StateName(OutcomeState);

impl Serialize for StateName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl StateName {
    /// `yield`, `loss`, `pending`, `unknown`: the text says the state by its
    /// name, as the lines of the counts of the states do.
    fn name(self) -> &'static str {
        wire_names::outcome_state(self.0)
    }
}

/// One commit linked to a run, judged.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct CommitOutput {
    commit: String,
    run: UnitRun,
    link: StrengthName,
    followed: FollowedName,
    now: Option<String>,
    state: StateName,
    basis: BasisOutput,
    rows: Vec<RowOutput>,
    /// Its place on the axis of work (ADR-111); `null` under a definition of
    /// unit `run`.
    work: Option<CommitPlaceOutput>,
    /// Whether it counts in the part of its piece of work; `null` under a
    /// definition of unit `run`.
    counted: Option<bool>,
}

fn hash(commit: &CommitHash) -> String {
    commit.as_str().to_owned()
}

impl CommitOutput {
    /// The commit `unit`, with its place and whether it counts when `placed`,
    /// the same commit as [`WorkOutcomes`] holds it, is given (unit `work`).
    fn of(unit: &JudgedUnit, placed: Option<&JudgedCommit<'_>>) -> Self {
        let verdict = unit.verdict();
        let rows = verdict.read().iter().cloned().map(RowOutput).collect();
        Self {
            commit: hash(unit.commit()),
            run: UnitRun(unit.run().clone()),
            link: StrengthName(unit.link()),
            followed: FollowedName(unit.followed().clone()),
            now: verdict.now().map(hash),
            state: StateName(verdict.state()),
            basis: BasisOutput(verdict.basis().clone()),
            rows,
            work: placed.map(|judged| CommitPlaceOutput::of(judged.place().work())),
            counted: placed.map(JudgedCommit::counted),
        }
    }

    fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "commit {}: {}, linked to {} by {}",
            self.commit,
            self.state.name(),
            self.run.words(),
            strength_phrase(self.link.0)
        ));
        match &self.now {
            Some(now) if *now != self.commit => lines.push(format!("  stands now as {now}")),
            _ => {}
        }
        lines.push(format!("  decided by: {}", self.basis.words()));
        for row in &self.rows {
            lines.push(format!("  {}", row.words()));
        }
        if let Some(work) = &self.work {
            let counted = match self.counted {
                Some(false) => ", not counted",
                Some(true) | None => "",
            };
            lines.push(format!("  {}{counted}", work.words()));
        }
    }
}

/// Where a linked commit stands on the axis of work, as the core's
/// [`CommitWork`] holds it (ADR-111): `{"part":"groups","work","tie"}` when
/// every tool call that made it is in that piece of work, or
/// `{"part":"outside","reason"}`, the reason named by
/// `wire_names::commit_outside`. `outcomes` and `tokenprobe.works` write it
/// alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CommitPlaceOutput {
    In { work: String, tie: Tie },
    Outside(CommitOutside),
}

impl Serialize for CommitPlaceOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::In { work, tie } => {
                map.serialize_entry("part", GROUPS)?;
                map.serialize_entry("work", work)?;
                map.serialize_entry("tie", wire_names::tie(*tie))?;
            }
            Self::Outside(reason) => {
                map.serialize_entry("part", OUTSIDE)?;
                map.serialize_entry("reason", wire_names::commit_outside(*reason))?;
            }
        }
        map.end()
    }
}

impl CommitPlaceOutput {
    pub(super) fn of(work: &CommitWork<'_>) -> Self {
        match *work {
            CommitWork::In { work, tie } => Self::In {
                work: work.as_str().to_owned(),
                tie,
            },
            CommitWork::Outside(reason) => Self::Outside(reason),
        }
    }

    /// `in work issue-12 by record`, `in no work: maker_not_in_span`.
    pub(super) fn words(&self) -> String {
        match self {
            Self::In { work, tie } => format!("in work {work} by {}", wire_names::tie(*tie)),
            Self::Outside(reason) => {
                format!("in no work: {}", wire_names::commit_outside(*reason))
            }
        }
    }
}

/// The part of the place of a commit in a piece of work, as `report --by work`
/// names the part of its groups.
const GROUPS: &str = "groups";

/// The part of the place of a commit, or of a call, in no piece of work.
const OUTSIDE: &str = "outside";

/// The part of a call of a main run that carries no prompt id, as
/// `report --by work` names it.
const NO_PROMPT: &str = "no_prompt";

/// The part a call's piece of work has, in the tie of its place, or why the
/// call is in none, as a line of `outcomes --sorted` writes it under the unit
/// `work` (ADR-111): `{"part":<the part of the piece of work>,"tie"}`, or
/// `{"part":"outside","reason"}` and `{"part":"no_prompt","reason"}` with the
/// reason a line's `work` writes for the same place. It is the slot the core
/// sums the call in ([`WorkOutcomes::slot_of_call`]), so its place is read
/// under the definition's switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ByWorkName(pub(super) ByWorkSlot);

impl Serialize for ByWorkName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self.0 {
            ByWorkSlot::Work { part, tie } => {
                map.serialize_entry("part", wire_names::work_outcome(part))?;
                map.serialize_entry("tie", wire_names::tie(tie))?;
            }
            ByWorkSlot::Outside(reason) => {
                map.serialize_entry("part", outside_part(reason))?;
                map.serialize_entry("reason", wire_names::call_outside(reason))?;
            }
        }
        map.end()
    }
}

/// `no_prompt` for a call of a main run that carries no prompt id, `outside`
/// for every other reason, as the `part` of a line's `work`.
const fn outside_part(reason: CallOutside) -> &'static str {
    match reason {
        CallOutside::NoPrompt(_) => NO_PROMPT,
        CallOutside::Outside(_)
        | CallOutside::RunStopped(_)
        | CallOutside::PlacedNone(_)
        | CallOutside::PlacementBroken(_) => OUTSIDE,
    }
}

/// The two ties of a part of work: `record` and `estimate`, never added into
/// one figure (ADR-110).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct TiesOutput {
    record: ScopeOutput,
    estimate: ScopeOutput,
}

/// The calls of the range by what came of the piece of work their place is in
/// (ADR-111): each part of work in its two ties, then the calls in no work by
/// reason, under `outside` and `no_prompt`. Together they add up to `totals`.
#[derive(Debug, PartialEq, Eq)]
struct WorkPartsOutput {
    parts: Vec<(WorkPart, TiesOutput)>,
    outside: Vec<(CallOutside, ScopeOutput)>,
}

impl Serialize for WorkPartsOutput {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        for (part, ties) in &self.parts {
            map.serialize_entry(wire_names::work_outcome(*part), ties)?;
        }
        map.serialize_entry(OUTSIDE, &ReasonScopes(&self.outside, OUTSIDE))?;
        map.serialize_entry(NO_PROMPT, &ReasonScopes(&self.outside, NO_PROMPT))?;
        map.end()
    }
}

/// The calls outside any work whose reason is of the part named, each reason
/// a member.
struct ReasonScopes<'a>(&'a [(CallOutside, ScopeOutput)], &'static str);

impl Serialize for ReasonScopes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        for (reason, scope) in self.0 {
            if outside_part(*reason) == self.1 {
                map.serialize_entry(wire_names::call_outside(*reason), scope)?;
            }
        }
        map.end()
    }
}

/// A piece of work with a call or a commit of the range: its part, and the
/// calls in each tie, read as the parts are, so the rows of a part add up to
/// it; under a definition that counts estimates, the same sums as the group
/// of `report --by work`.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkRowOutput {
    work: String,
    part: &'static str,
    record: ScopeOutput,
    estimate: ScopeOutput,
}

/// How many commits are placed in a piece of work, and how many are outside
/// for each reason.
#[derive(Debug, PartialEq, Eq)]
struct CommitsByPlace {
    groups: u64,
    outside: BTreeMap<CommitOutside, u64>,
}

impl Serialize for CommitsByPlace {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(GROUPS, &self.groups)?;
        let outside: BTreeMap<&str, u64> = self
            .outside
            .iter()
            .map(|(reason, number)| (wire_names::commit_outside(*reason), *number))
            .collect();
        map.serialize_entry(OUTSIDE, &outside)?;
        map.end()
    }
}

/// The section `work` of `outcomes` under a definition of unit `work`
/// (ADR-111): what [`WorkOutcomes`] says, with the ties of each piece of work
/// that [`WorkOutcomes::split_ties`] sums over the same range, read as the
/// parts are.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkOutcomesOutput {
    parts: WorkPartsOutput,
    works: Vec<WorkRowOutput>,
    commits_by_place: CommitsByPlace,
}

/// What `outcomes` under the unit `work` writes beside the account: what came
/// of each piece of work, with the ties of each piece of work and the place of
/// each call, all of one reading, and the groups of `report --by work` over
/// the same range, which only add rows.
pub(crate) struct ByWork<'w, 'a> {
    /// What came of each piece of work.
    pub(crate) outcomes: &'w WorkOutcomes<'a>,
    /// The calls of the account's range, each placed as `report --by work`
    /// places them: only which pieces of work have a row, never a figure.
    pub(crate) places: &'w WorkPlaces<'a>,
}

impl WorkOutcomesOutput {
    fn of(account: &OutcomeAccount, by: &ByWork<'_, '_>) -> Result<Self, TotalsError> {
        let parts_split = by.outcomes.parts();
        let mut parts = Vec::with_capacity(WorkPart::ALL.len());
        for part in WorkPart::ALL {
            parts.push((
                part,
                TiesOutput {
                    record: ScopeOutput::of(parts_split.part(ByWorkSlot::Work {
                        part,
                        tie: Tie::Record,
                    }))?,
                    estimate: ScopeOutput::of(parts_split.part(ByWorkSlot::Work {
                        part,
                        tie: Tie::Estimate,
                    }))?,
                },
            ));
        }
        let reasons: BTreeSet<CallOutside> = account
            .range_calls()
            .iter()
            .filter_map(|call| match by.outcomes.slot_of_call(call) {
                ByWorkSlot::Outside(reason) => Some(reason),
                ByWorkSlot::Work { .. } => None,
            })
            .collect();
        let mut outside = Vec::with_capacity(reasons.len());
        for reason in reasons {
            outside.push((
                reason,
                ScopeOutput::of(parts_split.part(ByWorkSlot::Outside(reason)))?,
            ));
        }
        // The figures of the rows are read as the parts are: the core's ties
        // of each piece of work, from the same reading of each call's place.
        // A group of `report --by work` has a row too, with what that reading
        // puts in it (under `excluded`, maybe nothing).
        let ties = by.outcomes.split_ties();
        let mut ids: BTreeSet<&WorkId> = by.outcomes.called_works().collect();
        ids.extend(by.outcomes.works().map(JudgedWork::work));
        ids.extend(by.places.groups().map(WorkGroup::work));
        let mut works = Vec::with_capacity(ids.len());
        for work in ids {
            works.push(WorkRowOutput {
                work: work.as_str().to_owned(),
                part: wire_names::work_outcome(by.outcomes.part_of(work)),
                record: ScopeOutput::of(ties.part(TieSlot::In {
                    work,
                    tie: Tie::Record,
                }))?,
                estimate: ScopeOutput::of(ties.part(TieSlot::In {
                    work,
                    tie: Tie::Estimate,
                }))?,
            });
        }
        let mut commits_by_place = CommitsByPlace {
            groups: 0,
            outside: BTreeMap::new(),
        };
        for judged in by.outcomes.commits() {
            match *judged.place().work() {
                CommitWork::In { .. } => {
                    commits_by_place.groups = commits_by_place.groups.saturating_add(1);
                }
                CommitWork::Outside(reason) => {
                    let number = commits_by_place.outside.entry(reason).or_insert(0);
                    *number = number.saturating_add(1);
                }
            }
        }
        Ok(Self {
            parts: WorkPartsOutput { parts, outside },
            works,
            commits_by_place,
        })
    }

    /// The lines of the text: the parts of work, then the pieces of work.
    fn lines(&self, lines: &mut Vec<String>) {
        lines.push("work parts (each tie apart, never added into one figure):".to_owned());
        for (part, ties) in &self.parts.parts {
            lines.push(format!(
                "  {}: by record",
                wire_names::work_outcome(*part).replace('_', " ")
            ));
            ties.record.lines(lines, "    ");
            lines.push(format!(
                "  {}: by estimate",
                wire_names::work_outcome(*part).replace('_', " ")
            ));
            ties.estimate.lines(lines, "    ");
        }
        for (reason, scope) in &self.parts.outside {
            lines.push(format!(
                "  {}: {}",
                outside_part(*reason).replace('_', " "),
                wire_names::call_outside(*reason)
            ));
            scope.lines(lines, "    ");
        }
        for row in &self.works {
            lines.push(format!("work {}: {}", row.work, row.part.replace('_', " ")));
            lines.push("  by record".to_owned());
            row.record.lines(lines, "    ");
            lines.push("  by estimate".to_owned());
            row.estimate.lines(lines, "    ");
        }
        let outside: Vec<String> = self
            .commits_by_place
            .outside
            .iter()
            .map(|(reason, number)| format!("{} {number}", wire_names::commit_outside(*reason)))
            .collect();
        lines.push(format!(
            "commits placed in a piece of work: {}; in none: {}",
            self.commits_by_place.groups,
            if outside.is_empty() {
                "none".to_owned()
            } else {
                outside.join(", ")
            }
        ));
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

/// The part a run's calls go to, as the core's split gives it, written as
/// `wire_names::outcome_part` names it. The text says the name with its `_`
/// read as a space, and `measure` names a part the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PartName(pub(super) OutcomePart);

impl Serialize for PartName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(wire_names::outcome_part(self.0))
    }
}

impl PartName {
    /// `yield`, `no link`, `not observed`, …
    pub(super) fn words(self) -> String {
        wire_names::outcome_part(self.0).replace('_', " ")
    }
}

/// One run's calls, with its part.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RunOutput {
    session: String,
    run: RunName,
    part: PartName,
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
    /// The output of `account`, with what could not be counted beside it, and,
    /// under a definition of unit `work`, what came of each piece of work
    /// (`by_work`, made from the same account).
    pub(crate) fn new(
        location: Location,
        session: Option<&SessionId>,
        account: &OutcomeAccount,
        kinds: Option<(&KindStates, &ClassRules)>,
        by_work: Option<&ByWork<'_, '_>>,
        github: Option<&str>,
        unreadable: Unreadable<'_>,
    ) -> Result<Self, TotalsError> {
        // Under the unit `work` each judged commit is read from
        // `WorkOutcomes::commits`, which holds its unit with its place: no
        // commit is paired with another's place, and none is left out.
        let commits: Vec<CommitOutput> = match by_work {
            Some(by) => by
                .outcomes
                .commits()
                .map(|judged| CommitOutput::of(judged.unit(), Some(judged)))
                .collect(),
            None => account
                .units()
                .iter()
                .map(|unit| CommitOutput::of(unit, None))
                .collect(),
        };
        let work = by_work
            .map(|by| WorkOutcomesOutput::of(account, by))
            .transpose()?;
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
                part: PartName(part),
                scope: ScopeOutput::of(view)?,
            });
        }
        let all = split.all();
        Ok(Self {
            v: OUTCOMES_VERSION,
            ledger: location,
            session: session.map(|id| id.as_str().to_owned()),
            definition: UnitDefinitionOutput::of(account),
            estimates: EstimatesName(account.estimates()),
            judged_at: Moment::of(account.judged_at()),
            github: github.map(str::to_owned),
            conventions: TimeConvention::new(),
            states: StatesOutput(
                OutcomeState::ALL
                    .into_iter()
                    .map(|state| (state, account.count(state)))
                    .collect(),
            ),
            unknown_reasons: ReasonsOutput(account.unknown_reasons().collect()),
            shadowed_rows: account
                .shadowed()
                .iter()
                .map(|Shadowed { row, by }| ShadowedOutput { row: *row, by: *by })
                .collect(),
            commits,
            totals: ScopeOutput::of(all)?,
            parts: PartsOutput(parts),
            runs,
            work,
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
            self.definition.named.line(),
            format!("unit: {}", self.definition.unit),
            self.estimates.line(),
            format!("judged at: {}", self.judged_at),
            match &self.github {
                None => "github: off (nothing sent)".to_owned(),
                Some(name) => format!("github: {name}"),
            },
        ];
        for (state, count) in &self.states.0 {
            lines.push(format!("{}: {count}", wire_names::outcome_state(*state)));
        }
        self.unknown_reasons.lines(&mut lines);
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
        if let Some(work) = &self.work {
            work.lines(&mut lines);
        }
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
                run.part.words()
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
    use tokenprobe::domain::observation::{SeenPlace, SeenRun};
    use tokenprobe::domain::outcome::{PullRequestState, RefName, RefPrefix};

    use super::*;

    fn at() -> CommitHash {
        CommitHash::from_object(
            ObjectHash::try_from("1".repeat(40).as_str()).expect("an object hash"),
        )
    }

    fn name(text: &str) -> RefName {
        RefName::try_from(text).expect("a ref name")
    }

    fn prefix(text: &str) -> RefPrefix {
        RefPrefix::try_from(text).expect("a ref prefix")
    }

    /// A row as `CommitOutput::of` builds it from a row read.
    fn row(row: usize, condition: Condition, answer: Answer) -> RowOutput {
        RowOutput(RowRead {
            row,
            condition,
            answer,
        })
    }

    #[test]
    fn every_condition_is_written_with_its_evidence_and_only_its_members_and_said_so() {
        let cases: Vec<(Condition, &str, &str)> = vec![
            (
                Condition::Reachable(RefTarget::Exact(name("refs/heads/main"))),
                r#"{"evidence":"reachable","ref":"refs/heads/main"}"#,
                "reachable from refs/heads/main",
            ),
            (
                Condition::Reachable(RefTarget::Prefix(prefix("refs/tags/"))),
                r#"{"evidence":"reachable","ref_prefix":"refs/tags/"}"#,
                "reachable from a ref under refs/tags/",
            ),
            (
                Condition::Reverted(name("refs/heads/main")),
                r#"{"evidence":"reverted","ref":"refs/heads/main"}"#,
                "reverted on refs/heads/main",
            ),
            (
                Condition::PullRequest(PullRequestState::Merged),
                r#"{"evidence":"pull_request","state":"merged"}"#,
                "pull request merged",
            ),
            (
                Condition::PullRequest(PullRequestState::Open),
                r#"{"evidence":"pull_request","state":"open"}"#,
                "pull request open",
            ),
        ];
        for (condition, written, said) in cases {
            assert_eq!(
                serde_json::to_string(&ConditionOutput(&condition)).expect("serializes"),
                written,
                "{condition:?}"
            );
            assert_eq!(ConditionOutput(&condition).words(), said, "{condition:?}");
        }
    }

    #[test]
    fn every_answer_of_a_row_is_written_with_its_members_and_said_so() {
        let cases: Vec<(RowOutput, &str, &str)> = vec![
            (
                row(
                    0,
                    Condition::Reachable(RefTarget::Exact(name("refs/heads/main"))),
                    Answer::Holds(Strength::Record),
                ),
                r#"{"row":0,"condition":{"evidence":"reachable","ref":"refs/heads/main"},"answer":"holds","strength":"record"}"#,
                "row 0: reachable from refs/heads/main: holds, on record",
            ),
            (
                row(
                    1,
                    Condition::Reachable(RefTarget::Prefix(prefix("refs/tags/"))),
                    Answer::Holds(Strength::Estimate),
                ),
                r#"{"row":1,"condition":{"evidence":"reachable","ref_prefix":"refs/tags/"},"answer":"holds","strength":"estimate"}"#,
                "row 1: reachable from a ref under refs/tags/: holds, on estimate",
            ),
            (
                row(
                    2,
                    Condition::Reverted(name("refs/heads/main")),
                    Answer::DoesNotHold,
                ),
                r#"{"row":2,"condition":{"evidence":"reverted","ref":"refs/heads/main"},"answer":"does_not_hold"}"#,
                "row 2: reverted on refs/heads/main: does not hold",
            ),
            (
                row(
                    3,
                    Condition::PullRequest(PullRequestState::Merged),
                    Answer::Unreadable("gh: no answer".to_owned()),
                ),
                r#"{"row":3,"condition":{"evidence":"pull_request","state":"merged"},"answer":"unreadable","reason":"gh: no answer"}"#,
                "row 3: pull request merged: unreadable: gh: no answer",
            ),
            (
                row(
                    4,
                    Condition::PullRequest(PullRequestState::Open),
                    Answer::Off,
                ),
                r#"{"row":4,"condition":{"evidence":"pull_request","state":"open"},"answer":"off"}"#,
                "row 4: pull request open: off",
            ),
        ];
        for (output, written, said) in cases {
            assert_eq!(
                serde_json::to_string(&output).expect("serializes"),
                written,
                "{output:?}"
            );
            assert_eq!(output.words(), said, "{output:?}");
        }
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

    #[test]
    fn every_strength_of_a_link_is_written_by_its_name_and_said_with_its_phrase() {
        let cases = [
            (Strength::Record, r#""record""#, "a record"),
            (Strength::Estimate, r#""estimate""#, "an estimate"),
        ];
        for (strength, written, said) in cases {
            assert_eq!(
                serde_json::to_string(&StrengthName(strength)).expect("serializes"),
                written,
                "{strength:?}"
            );
            assert_eq!(strength_phrase(strength), said, "{strength:?}");
        }
    }

    #[test]
    fn every_end_of_following_is_written_by_its_name() {
        // `Stop::Uncounted` holds a `Replacement`, which has no public
        // constructor, so this crate's unit tests cannot build it. The program
        // test `a_commit_whose_following_stopped_is_unknown_with_where_and_why`
        // in `tests/outcomes.rs` pins `uncounted` end to end.
        let cases = vec![
            (
                Followed::Stands {
                    now: at(),
                    through: vec![],
                },
                r#""stands""#,
            ),
            (
                Followed::Stopped {
                    stop: Stop::Forked {
                        at: at(),
                        first: at(),
                        rest: NonEmpty::with_head(at(), vec![]),
                    },
                    through: vec![],
                },
                r#""forked""#,
            ),
            (
                Followed::Stopped {
                    stop: Stop::Returns { at: at() },
                    through: vec![],
                },
                r#""returns""#,
            ),
        ];
        for (followed, written) in cases {
            let held = FollowedName(followed);
            assert_eq!(
                serde_json::to_string(&held).expect("serializes"),
                written,
                "{held:?}"
            );
        }
    }

    #[test]
    fn every_state_of_a_commit_is_written_and_said_by_its_name() {
        let names = [
            ("\"yield\"", "yield"),
            ("\"loss\"", "loss"),
            ("\"pending\"", "pending"),
            ("\"unknown\"", "unknown"),
        ];
        assert_eq!(OutcomeState::ALL.len(), names.len());
        for (state, (written, said)) in OutcomeState::ALL.into_iter().zip(names) {
            assert_eq!(
                serde_json::to_string(&StateName(state)).expect("serializes"),
                written,
                "{state:?}"
            );
            assert_eq!(StateName(state).name(), said, "{state:?}");
        }
    }

    #[test]
    fn every_part_of_a_run_is_written_by_its_name_and_said_with_its_spaces() {
        let names = [
            ("\"yield\"", "yield"),
            ("\"loss\"", "loss"),
            ("\"pending\"", "pending"),
            ("\"unknown\"", "unknown"),
            ("\"mixed\"", "mixed"),
            ("\"no_link\"", "no link"),
            ("\"not_observed\"", "not observed"),
        ];
        assert_eq!(OutcomePart::ALL.len(), 7);
        assert_eq!(OutcomePart::ALL.len(), names.len());
        for (part, (written, said)) in OutcomePart::ALL.into_iter().zip(names) {
            assert_eq!(
                serde_json::to_string(&PartName(part)).expect("serializes"),
                written,
                "{part:?}"
            );
            assert_eq!(PartName(part).words(), said, "{part:?}");
        }
    }

    #[test]
    fn every_reason_a_commit_is_unknown_is_written_by_its_name_and_said_with_its_spaces() {
        let counted = [
            (UnknownReason::Forked, 1),
            (UnknownReason::Uncounted, 2),
            (UnknownReason::Returns, 3),
            (UnknownReason::Missing, 4),
            (UnknownReason::Unreadable, 5),
            (UnknownReason::Off, 6),
            (UnknownReason::EstimateExcluded, 7),
            (UnknownReason::Defined, 8),
        ];
        let output = ReasonsOutput(counted.to_vec());
        assert_eq!(
            serde_json::to_string(&output).expect("serializes"),
            r#"{"forked":1,"uncounted":2,"returns":3,"not_in_repository":4,"evidence_unreadable":5,"adapter_off":6,"estimate_excluded":7,"defined":8}"#
        );
        let mut said = Vec::new();
        output.lines(&mut said);
        assert_eq!(
            said,
            [
                "unknown by reason:",
                "  forked: 1",
                "  uncounted: 2",
                "  returns: 3",
                "  not in repository: 4",
                "  evidence unreadable: 5",
                "  adapter off: 6",
                "  estimate excluded: 7",
                "  defined: 8",
            ]
        );
        assert_eq!(
            serde_json::to_string(&ReasonsOutput(vec![])).expect("serializes"),
            "{}"
        );
        let mut none = Vec::new();
        ReasonsOutput(vec![]).lines(&mut none);
        assert_eq!(none, ["unknown by reason: none"]);
    }

    #[test]
    fn a_run_the_ledger_has_no_calls_of_is_written_as_seen_with_calls_false_and_said_so() {
        let seen = SeenRun::new(
            SessionId::try_from("s1").expect("a session id"),
            SeenPlace::Main,
        );
        let run = UnitRun(LinkedRun::NoCalls(seen));
        assert_eq!(
            serde_json::to_string(&run).expect("serializes"),
            r#"{"seen":"the main run of session s1","calls":false}"#
        );
        assert_eq!(
            run.words(),
            "the main run of session s1, which has no calls in the ledger"
        );
    }
}
