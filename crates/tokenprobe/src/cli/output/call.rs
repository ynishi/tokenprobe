//! The values of a call as every line of a call writes them: the line of an
//! export (`ExportCall`) and the line of a sorted entry (`SortedEntryLine`).
//! `CallValues::of` is the one place they are made from a core `Call` and what
//! a table made of it. Each line holds the five parts, flattened where its
//! members stand, so the two documents write the same bytes for the same call,
//! member by member, and each line keeps its own order of the parts.
//!
//! ```text
//! Call + CallCost + CallPlace ──CallValues::of──> CallValues
//!                                       identity  request_id session run
//!                                       origin    model occurred_at
//!                                       prompt    prompt work placed
//!                                       presence  presence
//!                                       measures  tokens cache_write_split reported_cost computed_cost marks
//!   ExportCall       kind identity origin prompt presence measures
//!   SortedEntryLine  kind identity agent_types prompt origin presence class [outcome] measures
//! ```
//!
//! Invariants:
//!
//! - The fields of the parts are private to this module, and `CallValues::of`
//!   is their only maker outside tests: a line cannot build a value of a call
//!   in another way.
//! - A part is a struct with named fields, because a flattened value must be
//!   one: `presence` is a one-field part for that reason.
//! - `work` is the place the core's `PlaceFacts::place_of` says (the one place
//!   that decides it, and the one `report --by work` sums), written in the
//!   names of `report --by work`: so the lines of each part add up to that part.
//!   `placed` is read from the same `CallPlace` as `work` (ADR-109), so the
//!   route a line names is the one its part was decided by. The line's `prompt`
//!   stays the id the call carried; `placed.prompt` is the prompt the route
//!   reached.
//! - The order of the members inside a part is the order of both documents;
//!   the order of the parts in a line is that line's (its struct).

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::domain::call::Call;
use tokenprobe::domain::observation::Parent;
use tokenprobe::domain::place::{CallPlace, End, InstructionStop, RunStop, Step, Stop};
use tokenprobe::domain::price::CallCost;
use tokenprobe::domain::prompt::OutsidePrompt;
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::domain::work::{CallWork, OutsideWork, WorkId};
use tokenprobe::infra::wire_names;

use super::{
    CallCostOutput, CostValue, FindingOutput, Moment, Observed, ParentName, PresenceName, RunName,
    SplitValue, TokenValue, time_observed,
};

/// The values of one call that every line of a call writes, in the five runs
/// of members that stand together in both documents.
#[derive(Debug)]
pub(super) struct CallValues {
    pub(super) identity: CallIdentity,
    pub(super) origin: CallOrigin,
    pub(super) prompt: CallPrompt,
    pub(super) presence: CallPresence,
    pub(super) measures: CallMeasures,
}

impl CallValues {
    /// The values of `call`, with what the run's `Pricing` made of it
    /// (`cost`) and its place on the axis of work and the route to it (`place`,
    /// which the core's `PlaceFacts::place_of` says). The time is written by `time_observed`, the
    /// form the headers' `conventions.time` states. Fails as a sum of tokens
    /// that does not fit fails (`TokenValue::of`, `FindingOutput::of`).
    pub(super) fn of(
        call: &Call,
        cost: &CallCost<'_>,
        place: &CallPlace<'_>,
    ) -> Result<Self, TotalsError> {
        Ok(Self {
            identity: CallIdentity {
                request_id: call.request_id().as_str().to_owned(),
                session: call.session().as_str().to_owned(),
                run: RunName::of(call.run()),
            },
            origin: CallOrigin {
                model: call.model().as_str().to_owned(),
                occurred_at: time_observed(call.occurred_at()),
            },
            prompt: CallPrompt {
                prompt: Observed::of(call.prompt(), |prompt| Ok(prompt.as_str().to_owned()))?,
                work: WorkPlaceOutput::of(place.work()),
                placed: PlacedOutput::of(place),
            },
            presence: CallPresence {
                presence: PresenceName::of(call.observed_by()),
            },
            measures: CallMeasures {
                tokens: Observed::of(call.tokens(), TokenValue::of)?,
                cache_write_split: Observed::of(call.cache_write_split(), |split| {
                    Ok(SplitValue::of(split))
                })?,
                reported_cost: Observed::of(call.reported_cost(), |reported| {
                    Ok(CostValue::of(reported.currency(), reported.amount()))
                })?,
                computed_cost: CallCostOutput::of(cost),
                marks: call
                    .findings()
                    .iter()
                    .map(FindingOutput::of)
                    .collect::<Result<_, _>>()?,
            },
        })
    }
}

/// Which call it is and which run it ran in.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CallIdentity {
    request_id: String,
    session: String,
    run: RunName,
}

#[cfg(test)]
impl CallIdentity {
    /// A part given member by member, for the tests that pin the bytes of a
    /// line. Production code has no way to it: `CallValues::of` is its maker.
    pub(super) fn new(request_id: &str, session: &str, run: RunName) -> Self {
        Self {
            request_id: request_id.to_owned(),
            session: session.to_owned(),
            run,
        }
    }
}

/// The model that answered the call and when (`time_observed`).
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CallOrigin {
    model: String,
    occurred_at: Observed<Moment>,
}

#[cfg(test)]
impl CallOrigin {
    /// A part given member by member, as `CallIdentity::new` gives one.
    pub(super) fn new(model: &str, occurred_at: Observed<Moment>) -> Self {
        Self {
            model: model.to_owned(),
            occurred_at,
        }
    }
}

/// The id of the prompt the call carried, never its text; the piece of work it
/// is placed in or why it is in none; and the route it was placed through.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CallPrompt {
    prompt: Observed<String>,
    work: WorkPlaceOutput,
    placed: PlacedOutput,
}

#[cfg(test)]
impl CallPrompt {
    /// A part given member by member, as `CallIdentity::new` gives one.
    pub(super) fn new(
        prompt: Observed<String>,
        work: WorkPlaceOutput,
        placed: PlacedOutput,
    ) -> Self {
        Self {
            prompt,
            work,
            placed,
        }
    }
}

/// The route a call was placed through (ADR-109), as every line of a call
/// writes it after `work`: the runs the route went up (`steps`), where it ended
/// (`end`), the prompt it reached, and what named that prompt or where the route
/// stopped. Every member is always written; one that does not apply to the end
/// is null.
///
/// ```text
/// {"steps":[{"step":"start","run":"<agent id>","started_by":"<tool call id>","started_in":<parent>}
///          |{"step":"copied","run":"<agent id>","starter":<parent>}, …],
///  "end":"own_prompt"|"no_prompt"|"tool_call"|"instruction"|"stopped",
///  "prompt":"<id>"|null,                the prompt the route reached
///  "reached_through":"<id>"|null,       end = tool_call: that tool call of the main run
///  "prompt_from":"hook"|"transcript"|"both"|null,   end = tool_call: its records that named it
///  "instructed_by":["<id>",…]|null,     end = instruction: the main run's tool calls that sent it
///  "stopped_at":{"at":"start"|"tool_call"|"instruction","id":"<id>"}|null}
/// ```
///
/// `<parent>` is written as the `parent` of a line's `run`. `stopped_at.id` is
/// the agent id of the run, or the tool call's id, the route stopped at; for
/// `instruction_from_run`, the agent id of the run that sent the message. The
/// reason the route stopped is the line's `work.reason`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct PlacedOutput {
    steps: Vec<StepOutput>,
    end: &'static str,
    prompt: Option<String>,
    reached_through: Option<String>,
    prompt_from: Option<&'static str>,
    instructed_by: Option<Vec<String>>,
    stopped_at: Option<StoppedAtOutput>,
}

impl PlacedOutput {
    /// The route `place` says, in the names of `wire_names`.
    pub(super) fn of(place: &CallPlace<'_>) -> Self {
        let end = place.end();
        let mut placed = Self {
            steps: place.steps().iter().map(StepOutput::of).collect(),
            end: wire_names::place_end(end),
            prompt: place.prompt().map(|prompt| prompt.as_str().to_owned()),
            reached_through: None,
            prompt_from: None,
            instructed_by: None,
            stopped_at: None,
        };
        match end {
            End::OwnPrompt { .. } | End::NoPrompt(_) => {}
            End::ToolCall(found) => {
                placed.reached_through = Some(found.reached_through().as_str().to_owned());
                placed.prompt_from = Some(wire_names::prompt_from(found.prompt_from()));
            }
            End::Instruction { by, .. } => {
                placed.instructed_by =
                    Some(by.iter().map(|call| call.as_str().to_owned()).collect());
            }
            End::Stopped(stop) => placed.stopped_at = Some(StoppedAtOutput::of(stop)),
        }
        placed
    }
}

#[cfg(test)]
impl PlacedOutput {
    /// The route of a call of the main run placed by its own prompt id.
    pub(super) fn own_prompt(prompt: &str) -> Self {
        Self {
            steps: Vec::new(),
            end: "own_prompt",
            prompt: Some(prompt.to_owned()),
            reached_through: None,
            prompt_from: None,
            instructed_by: None,
            stopped_at: None,
        }
    }

    /// The route of a call of the main run that carries no prompt id.
    pub(super) fn no_prompt() -> Self {
        Self {
            steps: Vec::new(),
            end: "no_prompt",
            prompt: None,
            reached_through: None,
            prompt_from: None,
            instructed_by: None,
            stopped_at: None,
        }
    }
}

/// One run a route went up, as an item of `placed.steps`: `step` is
/// `wire_names::place_step` of the step, and the run it names follows.
#[derive(Debug, PartialEq, Eq)]
struct StepOutput {
    step: &'static str,
    run: String,
    went: StepWent,
}

/// What a step names beyond its run.
#[derive(Debug, PartialEq, Eq)]
enum StepWent {
    /// The tool call that started the run, and the run it was made in.
    Start {
        started_by: String,
        started_in: Parent,
    },
    /// The run that started the run whose file holds the copy.
    Copied { starter: Parent },
}

impl StepOutput {
    fn of(step: &Step<'_>) -> Self {
        let (run, went) = match step {
            Step::Start {
                run,
                started_by,
                started_in,
            } => (
                run,
                StepWent::Start {
                    started_by: started_by.as_str().to_owned(),
                    started_in: (*started_in).clone(),
                },
            ),
            Step::Copied { run, starter } => (
                run,
                StepWent::Copied {
                    starter: (*starter).clone(),
                },
            ),
        };
        Self {
            step: wire_names::place_step(step),
            run: run.as_str().to_owned(),
            went,
        }
    }
}

impl Serialize for StepOutput {
    /// `step` first, then the run, then what the step names; a parent run is
    /// written as a line's `run.parent` is.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("step", self.step)?;
        map.serialize_entry("run", &self.run)?;
        match &self.went {
            StepWent::Start {
                started_by,
                started_in,
            } => {
                map.serialize_entry("started_by", started_by)?;
                map.serialize_entry("started_in", &ParentName(started_in))?;
            }
            StepWent::Copied { starter } => {
                map.serialize_entry("starter", &ParentName(starter))?;
            }
        }
        map.end()
    }
}

/// Where a route stopped, as `placed.stopped_at`.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct StoppedAtOutput {
    at: &'static str,
    id: String,
}

impl StoppedAtOutput {
    fn of(stop: &Stop<'_>) -> Self {
        let id = match stop {
            Stop::Start { run, .. } => run.as_str(),
            Stop::ToolCall { tool_call, .. } => tool_call.as_str(),
            Stop::Instruction {
                why: InstructionStop::FromRun { sender },
                ..
            } => sender.as_str(),
            Stop::Instruction { run, .. } => run.as_str(),
        };
        Self {
            at: wire_names::stopped_at(stop),
            id: id.to_owned(),
        }
    }
}

/// A call's place on the axis of work, as every line of a call writes it:
/// `part` is the name of the part of `report --by work` the call is summed in
/// (`wire_names::work_part`), followed by the id of the work for `groups`, or
/// by the reason for `outside` and `no_prompt`, in the words of the `reasons`
/// of `report --by work`, or of the reasons a subagent's route reached no
/// prompt.
///
/// ```text
/// {"part":"groups","work":"<work id>"}
/// {"part":"outside","reason":"<wire_names::outside_work>"}
/// {"part":"outside","reason":"<wire_names::run_stop>"}
/// {"part":"no_prompt","reason":"<wire_names::outside_prompt>"}
/// ```
///
/// It holds the place itself, one variant for each part, so a part cannot be
/// written with what follows another; the names are read from it when it is
/// written, as `OutcomePlace` of the sorted entries is.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum WorkPlaceOutput {
    /// The prompt the call's place reached is stamped with this piece of work.
    Groups(WorkId),
    /// The prompt the call's place reached is in no piece of work, for this
    /// reason.
    Outside(OutsideWork),
    /// The route of a call of a subagent's run reached no prompt, for this
    /// reason.
    RunStopped(RunStop),
    /// A call placed as a call of the main run that carries no prompt id, by
    /// this path of observation.
    NoPrompt(OutsidePrompt),
}

impl WorkPlaceOutput {
    /// The place `work` says.
    pub(super) fn of(work: CallWork<'_>) -> Self {
        match work {
            CallWork::In(id) => Self::Groups(id.clone()),
            CallWork::Outside(reason) => Self::Outside(reason),
            CallWork::RunStopped(reason) => Self::RunStopped(reason),
            CallWork::NoPrompt(path) => Self::NoPrompt(path),
        }
    }

    /// The place held, as the core says it.
    fn place(&self) -> CallWork<'_> {
        match self {
            Self::Groups(id) => CallWork::In(id),
            Self::Outside(reason) => CallWork::Outside(*reason),
            Self::RunStopped(reason) => CallWork::RunStopped(*reason),
            Self::NoPrompt(path) => CallWork::NoPrompt(*path),
        }
    }
}

impl Serialize for WorkPlaceOutput {
    /// `part` is `wire_names::work_part` of the slot the place is summed in, so
    /// a line and `report --by work` name a part alike; it and the member after
    /// it are both read from the one place held.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let place = self.place();
        let (key, value) = match place {
            CallWork::In(id) => ("work", id.as_str()),
            CallWork::Outside(reason) => ("reason", wire_names::outside_work(reason)),
            CallWork::RunStopped(reason) => ("reason", wire_names::run_stop(reason)),
            CallWork::NoPrompt(path) => ("reason", wire_names::outside_prompt(path)),
        };
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("part", wire_names::work_part(&place.slot()))?;
        map.serialize_entry(key, value)?;
        map.end()
    }
}

/// Which paths observed the call.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CallPresence {
    presence: PresenceName,
}

#[cfg(test)]
impl CallPresence {
    /// A part given member by member, as `CallIdentity::new` gives one.
    pub(super) fn new(presence: PresenceName) -> Self {
        Self { presence }
    }
}

/// What was measured of the call, what a table made of it, and its marks.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CallMeasures {
    tokens: Observed<TokenValue>,
    cache_write_split: Observed<SplitValue>,
    reported_cost: Observed<CostValue>,
    computed_cost: CallCostOutput,
    marks: Vec<FindingOutput>,
}

#[cfg(test)]
impl CallMeasures {
    /// A part given member by member, as `CallIdentity::new` gives one.
    pub(super) fn new(
        tokens: Observed<TokenValue>,
        cache_write_split: Observed<SplitValue>,
        reported_cost: Observed<CostValue>,
        computed_cost: CallCostOutput,
        marks: Vec<FindingOutput>,
    ) -> Self {
        Self {
            tokens,
            cache_write_split,
            reported_cost,
            computed_cost,
            marks,
        }
    }
}
