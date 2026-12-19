//! The outcome definition as a file: what a user writes, read into the domain's
//! [`Definition`], and the templates tokenprobe ships (REQ-15, REQ-16, REQ-19;
//! ADR-11, ADR-81, ADR-111).
//!
//! A definition is the user's, as a price table is (TERM-7, ADR-81). [`read`]
//! reads the file given to `--definition` in the price table's way: one object,
//! every member checked, read whole or not at all, and the SHA-256 of its bytes
//! carried with everything judged under it. Every word of the file is matched
//! against the domain's list of its values (`ALL`) by the name [`wire_names`]
//! gives it, and a kind of evidence is then matched exhaustively, so a value the
//! domain adds is read or does not compile; the words of a refusal that lists
//! values are built from the same list.
//!
//! ```text
//! file bytes ──┬─ SHA-256 ─────────────────────────────────────────┐
//!              │                                                    v
//!              └─ serde_json ──> DTO ──(checked, in file order)──> Definition { DefinitionRef, .. }
//!                    │                  ├─ v, unit ──> the unit (`run` for v 1; ADR-111)
//!                    │                  ├─ id, version, date ──> the reference
//!                    │                  ├─ estimates ──> the one switch (ADR-11)
//!                    │                  ├─ per row: evidence, condition, state
//!                    │                  └─ otherwise
//!                    └─ not JSON, not an object, an unknown, a missing or a repeated
//!                       member, another `v`, `unit` in v 1 or not a unit in v 2, an
//!                       unknown kind of evidence, a member of a
//!                       condition its kind does not list, a state that is not one
//!                               \_____ DefinitionFileError
//! ```
//!
//! # File format, versions 1 and 2
//!
//! A file is one UTF-8 JSON object. Version 1 has no member `unit`: its unit is
//! `run`, each commit linked to a run. Version 2 is version 1 with the member
//! `unit`, written always, which declares the unit the figures are counted over
//! (ADR-111): `run`, as version 1, or `work`, each piece of work with the
//! commits placed in it by the tool calls that made them. The rows, the switch
//! and every other member are the same in both, and so is the state each
//! commit is judged to be in. For example the template for work that ends in a
//! merged pull request ([`MERGED_PULL_REQUEST`]), of version 1:
//!
//! ```text
//! {
//!   "v": 1,
//!   "id": "merged-pull-request",
//!   "version": "1",
//!   "date": "2026-12-13",
//!   "estimates": "excluded",
//!   "rules": [
//!     { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
//!     { "evidence": "pull_request", "condition": { "state": "merged" }, "state": "yield" },
//!     { "evidence": "pull_request", "condition": { "state": "open" }, "state": "pending" }
//!   ],
//!   "otherwise": "pending"
//! }
//! ```
//!
//! The same rows counted by piece of work ([`WORK_MERGED_PULL_REQUEST`]) are
//! written with `"v": 2` and `"unit": "work"` first, then the id
//! `work-merged-pull-request` and the other members as above.
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the format, 1 or 2; a file of another version is refused |
//! | `unit` | version 2 only, and always written there: `run` or `work`. Left out, `null` or another word in version 2 is refused, as is the member in version 1: a unit left out would decide the figures without being seen (ADR-81) |
//! | `id` | the name of the definition across its writings; the rules of an id: not empty, at most 256 bytes, no control character |
//! | `version` | the name of this writing, with the rules of an id |
//! | `date` | the day it was written, `YYYY-MM-DD` |
//! | `estimates` | `excluded` (records only) or `counted`: the one switch of estimates for the links, the replacements followed and the evidence of outcomes, and, under the unit `work`, for the work placements of basis `estimate` that put a commit in a piece of work: under `excluded` such a placement decides no place, and the commit is placed only by what else holds (its makers, or the last placement of another basis in its chain), or is on no line when it has no counted link and nothing else holds. Under `excluded`, how many commits and calls it passed over is said by `outcomes` (`work.estimates_passed_over`) and `work export` (`estimates_passed_over` of its end line) (ADR-117). Always written |
//! | `rules` | one row or more, read in the order of the file; the first that holds gives the state |
//! | `otherwise` | the state when no row holds |
//!
//! A row has `evidence` (the kind), `condition` (an object whose members the
//! kind lists) and `state` (`yield`, `loss`, `pending` or `unknown`). The kinds:
//!
//! | evidence | adapter | condition | holds when |
//! |----------|---------|-----------|------------|
//! | `reachable` | Git | `ref` (a ref in full, `refs/heads/main`) or `ref_prefix` (a beginning, `refs/tags/`), exactly one | the commit is reachable from the ref, or from a ref whose name starts with the beginning; a record |
//! | `reverted` | Git | `ref` | a commit whose message says `This reverts commit <the commit>.` is reachable from the ref; an estimate, the words being a form nothing guarantees (REQ-21) |
//! | `pull_request` | GitHub, off unless turned on | `state`: `merged` or `open` | the commit's pull requests, read as ADR-28 decides, are in the state: `merged` when exactly one is merged into the default branch, `open` when only open ones are; a record. Any other answer, pull requests all closed without being merged included, is evidence that could not be read |
//!
//! What no definition changes comes before the rows (ADR-81): a commit whose
//! replacements cannot be followed, or that the repository does not have, is
//! `unknown`. A row whose evidence cannot be read, or whose adapter is off,
//! gives `unknown` and ends the reading. Under `excluded`, a row only an
//! estimate would make hold gives `unknown`. A row an earlier row covers (the
//! same condition, or a `ref` under an earlier `ref_prefix`) never gives its
//! own state, but it is still asked and can still end the reading as `unknown`:
//! a `ref` under an earlier `ref_prefix` that the repository does not have is
//! evidence that could not be read. The output tells such a row, and the file
//! is read all the same.
//!
//! The format is published here, in this table, and the reader refuses what the
//! table does not list: no JSON Schema is published in this first form (ADR-81).
//!
//! # Templates
//!
//! [`template`] gives six ([`TEMPLATE_NAMES`]), all `excluded` (ADR-11) and all
//! naming `refs/heads/main` as the default branch; a repository whose default
//! branch has another name changes the ref. Three are of version 1, unit
//! `run`:
//!
//! - [`MERGED_PULL_REQUEST`]: work that ends in a merged pull request. Its rows
//!   past the first ask GitHub, so without `--github` they give `unknown`.
//! - [`DEFAULT_BRANCH`]: work that ends on the default branch with no pull
//!   request (REQ-19).
//! - [`TAG`]: work that ends in a tag.
//!
//! and three of version 2, unit `work`, each with the rows of the one its name
//! ends with (ADR-111): [`WORK_MERGED_PULL_REQUEST`], [`WORK_DEFAULT_BRANCH`]
//! and [`WORK_TAG`].
//!
//! # Errors
//!
//! [`DefinitionFileError`] says what is wrong with the file, and where; a row is
//! named as `rules[2]`, counted from 0.
//!
//! - `Io`: the file cannot be read. Check the path given to `--definition`.
//! - `Format`: not JSON, not an object, a member missing, unknown or written
//!   twice, a member of another type, another `v`, `unit` written in version 1
//!   or left out, `null` or not a unit in version 2, an unknown kind of evidence,
//!   state or switch, or a condition that names a member its kind does not list
//!   or lacks one it needs. A member of a condition written as `null` is
//!   written: one the kind does not list is refused as such, and one it lists
//!   is refused as not a string.
//! - `Id`: `id` or `version` is not an id.
//! - `Time`: `date` is not a day the calendar has.
//! - `Ref`: a `ref` or `ref_prefix` is not a ref under `refs/`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use crate::domain::ids::IdError;
use crate::domain::link::links::EvidencePolicy;
use crate::domain::outcome::{
    Condition, ConditionKind, Definition, DefinitionDigest, DefinitionError, DefinitionId,
    DefinitionRef, DefinitionVersion, OutcomeState, PullRequestState, RefName, RefNameError,
    RefPrefix, RefTarget, Rule, Unit,
};
use crate::infra::object::Obj;
use crate::infra::quoted_alternatives;
use crate::infra::rfc3339::{TimeTextError, parse_date};
use crate::infra::wire_names;

/// The first version of the format: the unit is `run` and is not written.
const VERSION_1: u64 = 1;

/// The second version of the format: the unit is written always (ADR-111).
const VERSION_2: u64 = 2;

/// The template for work that ends in a merged pull request.
pub const MERGED_PULL_REQUEST: &str = r#"{
  "v": 1,
  "id": "merged-pull-request",
  "version": "1",
  "date": "2026-12-13",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
    { "evidence": "pull_request", "condition": { "state": "merged" }, "state": "yield" },
    { "evidence": "pull_request", "condition": { "state": "open" }, "state": "pending" }
  ],
  "otherwise": "pending"
}
"#;

/// The template for work that ends on the default branch with no pull request.
pub const DEFAULT_BRANCH: &str = r#"{
  "v": 1,
  "id": "default-branch",
  "version": "1",
  "date": "2026-12-13",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
    { "evidence": "reachable", "condition": { "ref": "refs/heads/main" }, "state": "yield" }
  ],
  "otherwise": "pending"
}
"#;

/// The template for work that ends in a tag.
pub const TAG: &str = r#"{
  "v": 1,
  "id": "tag",
  "version": "1",
  "date": "2026-12-13",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
    { "evidence": "reachable", "condition": { "ref_prefix": "refs/tags/" }, "state": "yield" }
  ],
  "otherwise": "pending"
}
"#;

/// The template for work that ends in a merged pull request, counted by piece
/// of work: the rows of [`MERGED_PULL_REQUEST`] under the unit `work`.
pub const WORK_MERGED_PULL_REQUEST: &str = r#"{
  "v": 2,
  "unit": "work",
  "id": "work-merged-pull-request",
  "version": "1",
  "date": "2026-12-18",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
    { "evidence": "pull_request", "condition": { "state": "merged" }, "state": "yield" },
    { "evidence": "pull_request", "condition": { "state": "open" }, "state": "pending" }
  ],
  "otherwise": "pending"
}
"#;

/// The template for work that ends on the default branch with no pull request,
/// counted by piece of work: the rows of [`DEFAULT_BRANCH`] under the unit
/// `work`.
pub const WORK_DEFAULT_BRANCH: &str = r#"{
  "v": 2,
  "unit": "work",
  "id": "work-default-branch",
  "version": "1",
  "date": "2026-12-18",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
    { "evidence": "reachable", "condition": { "ref": "refs/heads/main" }, "state": "yield" }
  ],
  "otherwise": "pending"
}
"#;

/// The template for work that ends in a tag, counted by piece of work: the rows
/// of [`TAG`] under the unit `work`.
pub const WORK_TAG: &str = r#"{
  "v": 2,
  "unit": "work",
  "id": "work-tag",
  "version": "1",
  "date": "2026-12-18",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reverted", "condition": { "ref": "refs/heads/main" }, "state": "loss" },
    { "evidence": "reachable", "condition": { "ref_prefix": "refs/tags/" }, "state": "yield" }
  ],
  "otherwise": "pending"
}
"#;

/// The names of the templates, in the order the help lists them.
pub const TEMPLATE_NAMES: [&str; 6] = [
    "merged-pull-request",
    "default-branch",
    "tag",
    "work-merged-pull-request",
    "work-default-branch",
    "work-tag",
];

/// The template named `name`, or `None` when there is none of that name.
pub fn template(name: &str) -> Option<&'static str> {
    match name {
        "merged-pull-request" => Some(MERGED_PULL_REQUEST),
        "default-branch" => Some(DEFAULT_BRANCH),
        "tag" => Some(TAG),
        "work-merged-pull-request" => Some(WORK_MERGED_PULL_REQUEST),
        "work-default-branch" => Some(WORK_DEFAULT_BRANCH),
        "work-tag" => Some(WORK_TAG),
        _ => None,
    }
}

/// What is wrong with a definition file, and where.
#[derive(Debug, thiserror::Error)]
pub enum DefinitionFileError {
    /// The file cannot be read.
    #[error("the outcome definition {} cannot be read", .path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The file is not a definition of the form this reader reads.
    #[error("the outcome definition {} has the wrong form: {reason}", .path.display())]
    Format {
        /// The file.
        path: PathBuf,
        /// What is wrong, with where.
        reason: String,
    },
    /// `id` or `version` is not an id.
    #[error("`{field}` of the outcome definition {} is not a name the ledger accepts", .path.display())]
    Id {
        /// The file.
        path: PathBuf,
        /// The member.
        field: &'static str,
        /// Why.
        #[source]
        source: IdError,
    },
    /// `date` is not a day.
    #[error("`date` of the outcome definition {} {reason}", .path.display())]
    Time {
        /// The file.
        path: PathBuf,
        /// Why; the words continue the sentence.
        reason: TimeTextError,
    },
    /// A ref is not one.
    #[error("`rules[{index}].condition.{field}` of the outcome definition {} is not a ref", .path.display())]
    Ref {
        /// The file.
        path: PathBuf,
        /// The row, counted from 0.
        index: usize,
        /// The member.
        field: &'static str,
        /// Why.
        #[source]
        source: RefNameError,
    },
}

/// Reads the definition in the file at `path`.
///
/// # Errors
///
/// [`DefinitionFileError`], the first thing wrong, as the module doc lists.
pub fn read(path: &Path) -> Result<Definition, DefinitionFileError> {
    let bytes = fs::read(path).map_err(|source| DefinitionFileError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    definition_of(path, &bytes)
}

/// Reads a definition from `bytes`, naming `path` in its errors: the reader of
/// the templates and of a file alike.
///
/// # Errors
///
/// As [`read`], but never `Io`.
pub fn definition_of(path: &Path, bytes: &[u8]) -> Result<Definition, DefinitionFileError> {
    let refused = |reason: String| DefinitionFileError::Format {
        path: path.to_path_buf(),
        reason,
    };
    let Obj(probe): Obj<VersionProbe> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    if probe.v != VERSION_1 && probe.v != VERSION_2 {
        return Err(refused(format!(
            "`v` is {}, and this reader reads only {VERSION_1} or {VERSION_2}",
            probe.v
        )));
    }
    let Obj(dto): Obj<DefinitionDto> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    let unit = unit_of(probe.v, dto.unit.as_ref()).map_err(refused)?;
    let id = DefinitionId::try_from(dto.id.as_str()).map_err(|source| DefinitionFileError::Id {
        path: path.to_path_buf(),
        field: "id",
        source,
    })?;
    let version = DefinitionVersion::try_from(dto.version.as_str()).map_err(|source| {
        DefinitionFileError::Id {
            path: path.to_path_buf(),
            field: "version",
            source,
        }
    })?;
    let date = parse_date(&dto.date).map_err(|reason| DefinitionFileError::Time {
        path: path.to_path_buf(),
        reason,
    })?;
    let Some(estimates) = EvidencePolicy::ALL
        .into_iter()
        .find(|policy| wire_names::estimates_switch(*policy) == dto.estimates)
    else {
        return Err(refused(format!(
            "`estimates` is {}",
            quoted_alternatives(&EvidencePolicy::ALL.map(wire_names::estimates_switch), "or")
        )));
    };
    let otherwise = state_named(&dto.otherwise)
        .ok_or_else(|| refused(format!("`otherwise` is not a state; {}", states())))?;
    let mut rules = Vec::with_capacity(dto.rules.len());
    for (index, Obj(row)) in dto.rules.iter().enumerate() {
        rules.push(rule_of(path, index, row)?);
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    let reference = DefinitionRef::new(id, version, date, DefinitionDigest::from_sha256(&digest));
    Definition::new(reference, unit, estimates, rules, otherwise).map_err(|error| match error {
        DefinitionError::NoRule => refused("`rules` has no row; write one or more".to_owned()),
    })
}

/// The unit of a definition of version `v`, whose member `unit` is `written`
/// (`None` when it is not written, `Some(None)` when it is `null`): the one
/// place that says it. Version 1 has the unit `run` and no member `unit`;
/// version 2 writes it always, and one left out decides nothing in its place
/// (ADR-81, ADR-111).
///
/// # Errors
///
/// The words of the refusal: `unit` written in version 1, or left out,
/// `null` or not a unit in version 2.
fn unit_of(v: u64, written: Option<&Option<String>>) -> Result<Unit, String> {
    let units = || quoted_alternatives(&Unit::ALL.map(wire_names::unit), "or");
    match (v, written) {
        (VERSION_1, None) => Ok(Unit::Run),
        (VERSION_1, Some(_)) => Err(format!(
            "`unit` is not a member of version {VERSION_1}, whose unit is \"{}\"; write `\"v\": \
             {VERSION_2}` to declare it",
            wire_names::unit(Unit::Run)
        )),
        (_, None) => Err(format!(
            "missing field `unit`: version {VERSION_2} declares its unit, {}",
            units()
        )),
        (_, Some(None)) => Err(format!("`unit` is null, and it is {}", units())),
        (_, Some(Some(text))) => Unit::ALL
            .into_iter()
            .find(|unit| wire_names::unit(*unit) == text)
            .ok_or_else(|| format!("`unit` is {}", units())),
    }
}

/// The states, as the file writes them, for the words of a refusal: the names
/// [`wire_names::outcome_state`] gives every state in [`OutcomeState::ALL`].
fn states() -> String {
    format!(
        "it is {}",
        quoted_alternatives(&OutcomeState::ALL.map(wire_names::outcome_state), "or")
    )
}

/// The state written as `text`. Every state is named by
/// [`wire_names::outcome_state`], so a state is not named a second time here.
fn state_named(text: &str) -> Option<OutcomeState> {
    OutcomeState::ALL
        .into_iter()
        .find(|state| wire_names::outcome_state(*state) == text)
}

fn rule_of(path: &Path, index: usize, row: &RuleDto) -> Result<Rule, DefinitionFileError> {
    let refused = |reason: String| DefinitionFileError::Format {
        path: path.to_path_buf(),
        reason: format!("`rules[{index}]`: {reason}"),
    };
    let state = state_named(&row.state)
        .ok_or_else(|| refused(format!("`state` is not a state; {}", states())))?;
    let Obj(condition) = &row.condition;
    let reference = |field: &'static str, text: &str| {
        RefName::try_from(text).map_err(|source| DefinitionFileError::Ref {
            path: path.to_path_buf(),
            index,
            field,
            source,
        })
    };
    // A member is present when it is written, `null` included: a member the
    // kind does not list is refused even as `null`, and a member it lists that
    // is written as `null` is refused as not a string.
    let only = |allowed: &[&str]| -> Result<(), DefinitionFileError> {
        let members = condition.members();
        if let Some((name, _)) = members
            .iter()
            .find(|(name, member)| member.is_some() && !allowed.contains(name))
        {
            return Err(refused(format!(
                "`condition.{name}` is not a member of the evidence `{}`",
                row.evidence
            )));
        }
        match members
            .iter()
            .find(|(_, member)| matches!(member, Some(None)))
        {
            Some((name, _)) => Err(refused(format!(
                "`condition.{name}` is null, and it is a string"
            ))),
            None => Ok(()),
        }
    };
    let reference_text = condition.reference.clone().flatten();
    let ref_prefix_text = condition.ref_prefix.clone().flatten();
    let state_text = condition.state.clone().flatten();
    let Some(kind) = ConditionKind::ALL
        .into_iter()
        .find(|kind| wire_names::row_evidence(*kind) == row.evidence)
    else {
        return Err(refused(format!(
            "`evidence` \"{}\" is not a kind this reader knows; it knows {}",
            row.evidence,
            quoted_alternatives(&ConditionKind::ALL.map(wire_names::row_evidence), "and")
        )));
    };
    let condition = match kind {
        ConditionKind::Reachable => {
            only(&["ref", "ref_prefix"])?;
            match (&reference_text, &ref_prefix_text) {
                (Some(text), None) => {
                    Condition::Reachable(RefTarget::Exact(reference("ref", text)?))
                }
                (None, Some(text)) => Condition::Reachable(RefTarget::Prefix(
                    RefPrefix::try_from(text.as_str()).map_err(|source| {
                        DefinitionFileError::Ref {
                            path: path.to_path_buf(),
                            index,
                            field: "ref_prefix",
                            source,
                        }
                    })?,
                )),
                _ => {
                    return Err(refused(format!(
                        "`{}` names exactly one of `ref` and `ref_prefix`",
                        wire_names::row_evidence(kind)
                    )));
                }
            }
        }
        ConditionKind::Reverted => {
            only(&["ref"])?;
            match &reference_text {
                Some(text) => Condition::Reverted(reference("ref", text)?),
                None => {
                    return Err(refused(format!(
                        "`{}` names `ref`",
                        wire_names::row_evidence(kind)
                    )));
                }
            }
        }
        ConditionKind::PullRequest => {
            only(&["state"])?;
            let Some(state) = PullRequestState::ALL.into_iter().find(|state| {
                state_text.as_deref() == Some(wire_names::pull_request_state(*state))
            }) else {
                return Err(refused(format!(
                    "`{}` names `state`: {}",
                    wire_names::row_evidence(kind),
                    quoted_alternatives(
                        &PullRequestState::ALL.map(wire_names::pull_request_state),
                        "or",
                    )
                )));
            };
            Condition::PullRequest(state)
        }
    };
    Ok(Rule::new(condition, state))
}

// ---- the shape of the file --------------------------------------------------

#[derive(Deserialize)]
struct VersionProbe {
    v: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DefinitionDto {
    #[serde(rename = "v")]
    _v: u64,
    /// The unit: `None` when it is not written, `Some(None)` when it is
    /// `null`; whether it may be or must be written is [`unit_of`]'s.
    #[serde(default, deserialize_with = "written")]
    unit: Option<Option<String>>,
    id: String,
    version: String,
    date: String,
    estimates: String,
    rules: Vec<Obj<RuleDto>>,
    otherwise: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleDto {
    evidence: String,
    condition: Obj<ConditionDto>,
    state: String,
}

/// A condition's members, each `None` when it is not written and `Some(None)`
/// when it is written as `null`, so that a member written is present whatever
/// its value.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionDto {
    #[serde(rename = "ref", default, deserialize_with = "written")]
    reference: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    ref_prefix: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    state: Option<Option<String>>,
}

impl ConditionDto {
    /// The members by their names in the file.
    fn members(&self) -> [(&'static str, &Option<Option<String>>); 3] {
        [
            ("ref", &self.reference),
            ("ref_prefix", &self.ref_prefix),
            ("state", &self.state),
        ]
    }
}

/// A member that is written: `Some`, holding `None` when its value is `null`.
/// A member not written never reaches this and is `None` by `default`.
fn written<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Result<Definition, DefinitionFileError> {
        definition_of(Path::new("d.json"), text.as_bytes())
    }

    fn reason(text: &str) -> String {
        match of(text) {
            Err(DefinitionFileError::Format { reason, .. }) => reason,
            other => panic!("not a format error: {other:?}"),
        }
    }

    #[test]
    fn every_template_is_read_and_has_no_row_that_never_decides() {
        for name in TEMPLATE_NAMES {
            let text = template(name).expect("named");
            let definition = of(text).expect("read");
            assert_eq!(definition.reference().id().as_str(), name);
            assert_eq!(definition.estimates(), EvidencePolicy::RecordsOnly);
            assert!(definition.shadowed().is_empty(), "{name}");
        }
        assert!(template("other").is_none());
    }

    #[test]
    fn a_definition_of_version_1_has_the_unit_run_and_one_of_version_2_declares_it() {
        for (name, unit) in [
            ("merged-pull-request", Unit::Run),
            ("default-branch", Unit::Run),
            ("tag", Unit::Run),
            ("work-merged-pull-request", Unit::Work),
            ("work-default-branch", Unit::Work),
            ("work-tag", Unit::Work),
        ] {
            let definition = of(template(name).expect("named")).expect("read");
            assert_eq!(definition.unit(), unit, "{name}");
        }
        // The same rows under either unit: only the unit and the names differ.
        let run = of(DEFAULT_BRANCH).expect("read");
        let work = of(WORK_DEFAULT_BRANCH).expect("read");
        assert_eq!(run.rules(), work.rules());
        assert_eq!(run.estimates(), work.estimates());
        assert_eq!(run.otherwise(), work.otherwise());
        let declared_run =
            of(&WORK_DEFAULT_BRANCH.replace("\"unit\": \"work\"", "\"unit\": \"run\""))
                .expect("read");
        assert_eq!(declared_run.unit(), Unit::Run);
    }

    #[test]
    fn a_unit_left_out_of_version_2_or_written_in_version_1_is_refused() {
        // Left out, null, or a word that is not a unit, in version 2.
        let left_out = WORK_TAG.replace("\"unit\": \"work\",", "");
        assert!(reason(&left_out).contains("missing field `unit`"));
        let null = WORK_TAG.replace("\"unit\": \"work\"", "\"unit\": null");
        assert!(reason(&null).contains("`unit` is null"));
        let task = WORK_TAG.replace("\"unit\": \"work\"", "\"unit\": \"task\"");
        assert!(reason(&task).contains("`unit` is \"run\" or \"work\""));
        // Written twice.
        let twice = WORK_TAG.replace(
            "\"unit\": \"work\"",
            "\"unit\": \"work\", \"unit\": \"work\"",
        );
        assert!(reason(&twice).contains("unit"));
        // Written in version 1, whatever its value.
        for written in ["\"work\"", "\"run\"", "null"] {
            let text = TAG.replace("\"v\": 1,", &format!("\"v\": 1, \"unit\": {written},"));
            assert!(
                reason(&text).contains("`unit` is not a member of version 1"),
                "{text}"
            );
        }
    }

    /// A definition whose one row is `row`, or none when `row` is empty.
    fn with_row(row: &str) -> String {
        format!(
            r#"{{"v": 1, "id": "t", "version": "1", "date": "2026-12-13", "estimates": "excluded", "rules": [{row}], "otherwise": "pending"}}"#
        )
    }

    /// The reason the definition whose one row is `row` is refused.
    fn row_reason(row: &str) -> String {
        reason(&with_row(row))
    }

    #[test]
    fn the_digest_is_the_sha256_of_the_bytes_of_the_file() {
        for name in TEMPLATE_NAMES {
            let text = template(name).expect("named");
            let definition = of(text).expect("read");
            let expected: [u8; 32] = Sha256::digest(text.as_bytes()).into();
            assert_eq!(
                definition.reference().digest(),
                &DefinitionDigest::from_sha256(&expected),
                "{name}"
            );
        }
    }

    #[test]
    fn the_digest_is_that_of_the_bytes_read() {
        let a = of(DEFAULT_BRANCH).expect("read");
        let b = of(&DEFAULT_BRANCH.replace("\n  ", "\n ")).expect("read");
        assert_eq!(a.reference().id(), b.reference().id());
        assert_ne!(a.reference().digest(), b.reference().digest());
    }

    #[test]
    fn the_rows_are_read_in_the_order_of_the_file() {
        let definition = of(MERGED_PULL_REQUEST).expect("read");
        let states: Vec<_> = definition.rules().iter().map(Rule::state).collect();
        assert_eq!(
            states,
            vec![
                OutcomeState::Loss,
                OutcomeState::Yield,
                OutcomeState::Pending
            ]
        );
        assert_eq!(definition.otherwise(), OutcomeState::Pending);
    }

    #[test]
    fn what_the_format_does_not_list_is_refused() {
        assert!(
            reason(&DEFAULT_BRANCH.replace("\"v\": 1", "\"v\": 3")).contains("reads only 1 or 2")
        );
        assert!(
            reason(&DEFAULT_BRANCH.replace("\"otherwise\"", "\"other\"")).contains("unknown field")
        );
        assert!(
            reason(&DEFAULT_BRANCH.replace("\"estimates\": \"excluded\",", ""))
                .contains("estimates")
        );
        assert!(reason(&DEFAULT_BRANCH.replace("excluded", "some")).contains("excluded"));
        assert!(reason(&DEFAULT_BRANCH.replace("\"reachable\"", "\"merged\"")).contains("kind"));
        assert!(
            reason(&DEFAULT_BRANCH.replace(
                "{ \"ref\": \"refs/heads/main\" }, \"state\": \"yield\"",
                "{ \"state\": \"merged\" }, \"state\": \"yield\""
            ))
            .contains("not a member")
        );
        assert!(
            reason(&DEFAULT_BRANCH.replace(
                "{ \"ref\": \"refs/heads/main\" }, \"state\": \"yield\"",
                "{ \"ref\": \"refs/heads/main\", \"ref_prefix\": \"refs/tags/\" }, \"state\": \"yield\""
            ))
            .contains("exactly one")
        );
        assert!(reason(&DEFAULT_BRANCH.replace("\"yield\"", "\"won\"")).contains("state"));
        assert!(
            reason(&DEFAULT_BRANCH.replace(
                "\"id\": \"default-branch\",",
                "\"id\": \"a\", \"id\": \"b\","
            ))
            .contains("duplicate")
        );
        assert!(reason("[1]").contains("JSON object"));
    }

    #[test]
    fn a_member_of_a_condition_written_as_null_is_written() {
        // One the kind does not list is refused as not its member, as when it
        // holds a text.
        for (row, member, kind) in [
            (
                r#"{"evidence": "pull_request", "condition": {"state": "merged", "ref": null}, "state": "yield"}"#,
                "ref",
                "pull_request",
            ),
            (
                r#"{"evidence": "reverted", "condition": {"ref": "refs/heads/main", "ref_prefix": null}, "state": "loss"}"#,
                "ref_prefix",
                "reverted",
            ),
            (
                r#"{"evidence": "reachable", "condition": {"ref": "refs/heads/main", "state": null}, "state": "yield"}"#,
                "state",
                "reachable",
            ),
        ] {
            let reason = row_reason(row);
            assert!(
                reason.contains(&format!(
                    "`condition.{member}` is not a member of the evidence `{kind}`"
                )),
                "{reason}"
            );
        }
        // One the kind lists is refused as not a string.
        for (row, member) in [
            (
                r#"{"evidence": "pull_request", "condition": {"state": null}, "state": "yield"}"#,
                "state",
            ),
            (
                r#"{"evidence": "reverted", "condition": {"ref": null}, "state": "loss"}"#,
                "ref",
            ),
            (
                r#"{"evidence": "reachable", "condition": {"ref": null}, "state": "yield"}"#,
                "ref",
            ),
            (
                r#"{"evidence": "reachable", "condition": {"ref": "refs/heads/main", "ref_prefix": null}, "state": "yield"}"#,
                "ref_prefix",
            ),
        ] {
            let reason = row_reason(row);
            assert!(
                reason.contains(&format!("`condition.{member}` is null, and it is a string")),
                "{reason}"
            );
        }
    }

    #[test]
    fn a_condition_its_kind_does_not_list_or_lacks_is_refused() {
        for (row, words) in [
            (
                r#"{"evidence": "reverted", "condition": {}, "state": "loss"}"#,
                "`reverted` names `ref`",
            ),
            (
                r#"{"evidence": "reverted", "condition": {"ref_prefix": "refs/tags/"}, "state": "loss"}"#,
                "`condition.ref_prefix` is not a member of the evidence `reverted`",
            ),
            (
                r#"{"evidence": "pull_request", "condition": {}, "state": "yield"}"#,
                "`pull_request` names `state`",
            ),
            (
                r#"{"evidence": "pull_request", "condition": {"state": "draft"}, "state": "yield"}"#,
                "`pull_request` names `state`",
            ),
            (
                r#"{"evidence": "pull_request", "condition": {"state": "closed"}, "state": "loss"}"#,
                "`pull_request` names `state`: \"merged\" or \"open\"",
            ),
            (
                r#"{"evidence": "pull_request", "condition": {"state": "merged", "ref": "refs/heads/main"}, "state": "yield"}"#,
                "`condition.ref` is not a member of the evidence `pull_request`",
            ),
            (
                r#"{"evidence": "reachable", "condition": {}, "state": "yield"}"#,
                "exactly one of `ref` and `ref_prefix`",
            ),
        ] {
            let reason = row_reason(row);
            assert!(reason.starts_with("`rules[0]`: "), "{reason}");
            assert!(reason.contains(words), "{reason}");
        }
    }

    #[test]
    fn an_unknown_or_repeated_member_of_a_row_or_a_condition_is_refused() {
        let unknown_in_row = row_reason(
            r#"{"evidence": "reachable", "condition": {"ref": "refs/heads/main"}, "state": "yield", "note": "x"}"#,
        );
        assert!(
            unknown_in_row.contains("unknown field `note`"),
            "{unknown_in_row}"
        );
        let unknown_in_condition = row_reason(
            r#"{"evidence": "reachable", "condition": {"ref": "refs/heads/main", "branch": "x"}, "state": "yield"}"#,
        );
        assert!(
            unknown_in_condition.contains("unknown field `branch`"),
            "{unknown_in_condition}"
        );
        let twice = row_reason(
            r#"{"evidence": "reachable", "condition": {"ref": "refs/heads/main", "ref": "refs/heads/dev"}, "state": "yield"}"#,
        );
        assert!(twice.contains("duplicate field `ref`"), "{twice}");
    }

    /// A row that reads, to build a definition around.
    const A_ROW: &str =
        r#"{"evidence": "reachable", "condition": {"ref": "refs/heads/main"}, "state": "yield"}"#;

    #[test]
    fn a_word_that_is_not_one_of_the_values_the_file_lists_is_refused_with_the_values_in_full() {
        // `estimates`, which the file writes as `excluded` or `counted`.
        assert_eq!(
            reason(&with_row(A_ROW).replace("\"excluded\"", "\"some\"")),
            "`estimates` is \"excluded\" or \"counted\""
        );
        // `otherwise`, a state.
        assert_eq!(
            reason(&with_row(A_ROW).replace("\"pending\"", "\"won\"")),
            "`otherwise` is not a state; it is \"yield\", \"loss\", \"pending\" or \"unknown\""
        );
        // The `state` of a row, the same words.
        assert_eq!(
            row_reason(&A_ROW.replace("\"yield\"", "\"won\"")),
            "`rules[0]`: `state` is not a state; it is \"yield\", \"loss\", \"pending\" or \
             \"unknown\""
        );
        // The kind of evidence of a row.
        assert_eq!(
            row_reason(&A_ROW.replace("\"reachable\"", "\"merged\"")),
            "`rules[0]`: `evidence` \"merged\" is not a kind this reader knows; it knows \
             \"reachable\", \"reverted\" and \"pull_request\""
        );
        // The state of a pull request, absent and unknown alike.
        for row in [
            r#"{"evidence": "pull_request", "condition": {}, "state": "yield"}"#,
            r#"{"evidence": "pull_request", "condition": {"state": "closed"}, "state": "yield"}"#,
        ] {
            assert_eq!(
                row_reason(row),
                "`rules[0]`: `pull_request` names `state`: \"merged\" or \"open\""
            );
        }
    }

    #[test]
    fn a_definition_with_no_row_is_refused() {
        let reason = row_reason("");
        assert!(reason.contains("`rules` has no row"), "{reason}");
    }

    #[test]
    fn a_ref_not_in_full_an_id_and_a_date_are_refused_with_their_member() {
        assert!(matches!(
            of(&DEFAULT_BRANCH.replace(
                "\"ref\": \"refs/heads/main\" }, \"state\": \"yield\"",
                "\"ref\": \"main\" }, \"state\": \"yield\""
            )),
            Err(DefinitionFileError::Ref {
                index: 1,
                field: "ref",
                ..
            })
        ));
        assert!(matches!(
            of(&DEFAULT_BRANCH.replace("\"version\": \"1\"", "\"version\": \"\"")),
            Err(DefinitionFileError::Id {
                field: "version",
                ..
            })
        ));
        assert!(matches!(
            of(&DEFAULT_BRANCH.replace("2026-12-13", "2026-02-30")),
            Err(DefinitionFileError::Time { .. })
        ));
        assert!(
            reason(&DEFAULT_BRANCH.replace("\"rules\": [", "\"rules\": [], \"x\": ["))
                .contains("unknown field")
        );
    }
}
