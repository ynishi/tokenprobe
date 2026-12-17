//! The values of a call as every line of a call writes them: the line of an
//! export (`ExportCall`) and the line of a sorted entry (`SortedEntryLine`).
//! `CallValues::of` is the one place they are made from a core `Call` and what
//! a table made of it. Each line holds the five parts, flattened where its
//! members stand, so the two documents write the same bytes for the same call,
//! member by member, and each line keeps its own order of the parts.
//!
//! ```text
//! Call + CallCost ──CallValues::of──> CallValues
//!                                       identity  request_id session run
//!                                       origin    model occurred_at
//!                                       prompt    prompt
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
//!   one: `prompt` and `presence` are one-field parts for that reason.
//! - The order of the members inside a part is the order of both documents;
//!   the order of the parts in a line is that line's (its struct).

use serde::Serialize;
use tokenprobe::domain::call::Call;
use tokenprobe::domain::price::CallCost;
use tokenprobe::domain::totals::TotalsError;

use super::{
    CallCostOutput, CostValue, FindingOutput, Moment, Observed, PresenceName, RunName, SplitValue,
    TokenValue, time_observed,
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
    /// (`cost`). The time is written by `time_observed`, the form the headers'
    /// `conventions.time` states. Fails as a sum of tokens that does not fit
    /// fails (`TokenValue::of`, `FindingOutput::of`).
    pub(super) fn of(call: &Call, cost: &CallCost<'_>) -> Result<Self, TotalsError> {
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

/// The id of the prompt the call answered, never its text.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CallPrompt {
    prompt: Observed<String>,
}

#[cfg(test)]
impl CallPrompt {
    /// A part given member by member, as `CallIdentity::new` gives one.
    pub(super) fn new(prompt: Observed<String>) -> Self {
        Self { prompt }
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
