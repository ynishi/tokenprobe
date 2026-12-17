//! The rules of classification as a file: what a user writes, read into the
//! domain's [`ClassRules`], and the template tokenprobe ships (REQ-22, REQ-23,
//! REQ-25; ADR-27).
//!
//! Rules are the user's, as a price table and an outcome definition are. [`read`]
//! reads the file given to `--rules` in their way: one object, every member
//! checked, read whole or not at all, and the SHA-256 of its bytes carried with
//! everything classified under it.
//!
//! ```text
//! file bytes ──┬─ SHA-256 ─────────────────────────────────────────┐
//!              │                                                    v
//!              └─ serde_json ──> DTO ──(checked, in file order)──> ClassRules { RulesRef, .. }
//!                    │                  ├─ id, version, date ──> the reference
//!                    │                  ├─ kinds
//!                    │                  ├─ per kind row: when, kind
//!                    │                  └─ per share row: when, share
//!                    └─ not JSON, not an object, an unknown, a missing or a null
//!                       member, another `v`, a condition that names nothing, a kind
//!                       not listed, a share that is not one
//!                               \_____ ClassesFileError
//! ```
//!
//! # File format, version 1
//!
//! A file is one UTF-8 JSON object, for example the start of the template
//! ([`CONVENTIONAL`]):
//!
//! ```text
//! {
//!   "v": 1,
//!   "id": "conventional",
//!   "version": "1",
//!   "date": "2026-12-13",
//!   "kinds": ["feat", "fix", "refactor", "docs", "test", "chore", "research", "planning"],
//!   "kind_rules": [
//!     { "when": { "label": "feat" }, "kind": "feat" },
//!     { "when": { "agent": "Explore" }, "kind": "research" }
//!   ],
//!   "share_rules": [
//!     { "when": { "purpose": "compact" }, "share": "indirect" },
//!     { "when": { "run": "main" }, "share": "direct" }
//!   ]
//! }
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the format, 1; a file of another version is refused |
//! | `id` | the name of the rules across their writings; the rules of an id: not empty, at most 256 bytes, no control character |
//! | `version` | the name of this writing, with the rules of an id |
//! | `date` | the day it was written, `YYYY-MM-DD` |
//! | `kinds` | one kind or more, each named once, with the rules of an id; `unclassified`, `not_observed`, `mixed` and `no_calls` are refused by the rules (ADR-89, ADR-100), being what the output writes for a call no row covers, a call a row could not be read against, a run of several kinds and a commit whose run has no call in range |
//! | `kind_rules` | rows read in the order of the file; the first that holds gives the call its kind |
//! | `share_rules` | rows read in the order of the file; the first that holds gives the call `direct` or `indirect` |
//!
//! A row is `{ "when": <condition>, "kind": <a listed kind> }` or
//! `{ "when": <condition>, "share": "direct" | "indirect" }`. A condition names
//! one member or more, and holds when every member it names holds:
//!
//! | member | holds when |
//! |--------|------------|
//! | `run` | `main`: the call is of the main run; `agent`: of an agent's run |
//! | `agent` | the call's observations name exactly this agent (its type, such as `Explore`); a call whose observations name two is covered by no row with `agent`; `custom` is refused, being what Claude Code's events say of every agent the user defined, which is read as no name on an event |
//! | `model` | the call's model is exactly this |
//! | `model_prefix` | the call's model starts with this, not empty |
//! | `purpose` | the call's event says it was for exactly this (such as `compact`); a call whose event says nothing of its purpose does not hold it; a call no event observed is not told either way, and the row is not read for it (it is placed as not observed on that axis) |
//! | `label` | the session's label, given with `tokenprobe label`, is exactly this |
//!
//! Nothing a rule reads is content of the work: no prompt, message, command or
//! path (ADR-27). A call no row of an axis covers is unclassified on that axis,
//! and is counted as such, never folded into a kind or a share (REQ-25): there is
//! no row of last resort, and a condition that names nothing is refused.
//!
//! The format is published here, in this table, and the reader refuses what the
//! table does not list.
//!
//! # Template
//!
//! [`template`] gives one, [`CONVENTIONAL`]: the kinds of conventional commits
//! with `research` and `planning`. A session labelled with one of the kinds is
//! of that kind; otherwise the built-in agents `Explore` and `Plan` give
//! `research` and `planning`, and the rest is unclassified. The calls the
//! provider makes around the work (the title of a session, the summary of a
//! subagent, compaction) are indirect, and every other call of a run is direct.
//!
//! # Errors
//!
//! [`ClassesFileError`] says what is wrong with the file, and where; a row is
//! named as `kind_rules[2]`, counted from 0.
//!
//! - `Io`: the file cannot be read. Check the path given to `classes --rules` or
//!   `outcomes --rules`.
//! - `Format`: not JSON, not an object, a member missing, unknown, written as
//!   `null` or of another type, another `v`, a `run` or a `share` that is not
//!   one, a condition that names nothing, an empty `model_prefix` or the agent
//!   `custom`, no kind, a
//!   kind written twice or reserved, or a row that gives a kind not listed.
//! - `Id`: `id`, `version`, a kind, an agent, a model or a label is not an id.
//! - `Time`: `date` is not a day the calendar has.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use crate::domain::classify::{
    AgentName, Axis, ClassRules, ClassRulesError, Condition, ConditionParts, KindName, KindRule,
    NotAKind, RulesDigest, RulesId, RulesRef, RulesVersion, RunPlace, Share, ShareRule,
    reserved_kind_reason,
};
use crate::domain::ids::{IdError, ModelId};
use crate::domain::kind::KindLabel;
use crate::domain::label::LabelText;
use crate::infra::claude_code::GENERIC_AGENT;
use crate::infra::object::Obj;
use crate::infra::quoted_alternatives;
use crate::infra::rfc3339::{TimeTextError, parse_date};
use crate::infra::wire_names;

/// The version of the format this module reads.
const VERSION: u64 = 1;

/// The template: the kinds of conventional commits, with research and planning.
pub const CONVENTIONAL: &str = r#"{
  "v": 1,
  "id": "conventional",
  "version": "1",
  "date": "2026-12-13",
  "kinds": ["feat", "fix", "refactor", "docs", "test", "chore", "research", "planning"],
  "kind_rules": [
    { "when": { "label": "feat" }, "kind": "feat" },
    { "when": { "label": "fix" }, "kind": "fix" },
    { "when": { "label": "refactor" }, "kind": "refactor" },
    { "when": { "label": "docs" }, "kind": "docs" },
    { "when": { "label": "test" }, "kind": "test" },
    { "when": { "label": "chore" }, "kind": "chore" },
    { "when": { "label": "research" }, "kind": "research" },
    { "when": { "label": "planning" }, "kind": "planning" },
    { "when": { "agent": "Explore" }, "kind": "research" },
    { "when": { "agent": "Plan" }, "kind": "planning" }
  ],
  "share_rules": [
    { "when": { "purpose": "generate_session_title" }, "share": "indirect" },
    { "when": { "purpose": "agent_summary" }, "share": "indirect" },
    { "when": { "purpose": "compact" }, "share": "indirect" },
    { "when": { "run": "main" }, "share": "direct" },
    { "when": { "run": "agent" }, "share": "direct" }
  ]
}
"#;

/// The names of the templates, in the order the help lists them.
pub const TEMPLATE_NAMES: [&str; 1] = ["conventional"];

/// The template named `name`, or `None` when there is none of that name.
pub fn template(name: &str) -> Option<&'static str> {
    match name {
        "conventional" => Some(CONVENTIONAL),
        _ => None,
    }
}

/// What is wrong with a rules file, and where.
#[derive(Debug, thiserror::Error)]
pub enum ClassesFileError {
    /// The file cannot be read.
    #[error("the rules {} cannot be read", .path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The file is not rules of the form this reader reads.
    #[error("the rules {} have the wrong form: {reason}", .path.display())]
    Format {
        /// The file.
        path: PathBuf,
        /// What is wrong, with where.
        reason: String,
    },
    /// A member is not an id.
    #[error("`{field}` of the rules {} is not a name the ledger accepts", .path.display())]
    Id {
        /// The file.
        path: PathBuf,
        /// The member, with where.
        field: String,
        /// Why.
        #[source]
        source: IdError,
    },
    /// `date` is not a day.
    #[error("`date` of the rules {} {reason}", .path.display())]
    Time {
        /// The file.
        path: PathBuf,
        /// Why; the words continue the sentence.
        reason: TimeTextError,
    },
}

/// Reads the rules in the file at `path`.
///
/// # Errors
///
/// [`ClassesFileError`], the first thing wrong, as the module doc lists.
pub fn read(path: &Path) -> Result<ClassRules, ClassesFileError> {
    let bytes = fs::read(path).map_err(|source| ClassesFileError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    rules_of(path, &bytes)
}

/// Reads rules from `bytes`, naming `path` in its errors: the reader of the
/// templates and of a file alike.
///
/// # Errors
///
/// As [`read`], but never `Io`.
pub fn rules_of(path: &Path, bytes: &[u8]) -> Result<ClassRules, ClassesFileError> {
    let refused = |reason: String| ClassesFileError::Format {
        path: path.to_path_buf(),
        reason,
    };
    let id_error = |field: String| {
        move |source| ClassesFileError::Id {
            path: path.to_path_buf(),
            field,
            source,
        }
    };
    let Obj(probe): Obj<VersionProbe> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    if probe.v != VERSION {
        return Err(refused(format!(
            "`v` is {}, and this reader reads only {VERSION}",
            probe.v
        )));
    }
    let Obj(dto): Obj<RulesDto> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    let id = RulesId::try_from(dto.id.as_str()).map_err(id_error("id".to_owned()))?;
    let version =
        RulesVersion::try_from(dto.version.as_str()).map_err(id_error("version".to_owned()))?;
    let date = parse_date(&dto.date).map_err(|reason| ClassesFileError::Time {
        path: path.to_path_buf(),
        reason,
    })?;
    let mut kinds = Vec::with_capacity(dto.kinds.len());
    for (index, text) in dto.kinds.iter().enumerate() {
        if NotAKind::named(text).is_some() {
            return Err(refused(reserved_kind_reason(index, text)));
        }
        kinds.push(KindName::try_from(text.as_str()).map_err(id_error(format!("kinds[{index}]")))?);
    }
    let mut kind_rows = Vec::with_capacity(dto.kind_rules.len());
    for (index, Obj(row)) in dto.kind_rules.iter().enumerate() {
        let when = condition_of(path, Axis::Kind, index, &row.when)?;
        let kind = KindName::try_from(row.kind.as_str())
            .map_err(id_error(format!("kind_rules[{index}].kind")))?;
        kind_rows.push(KindRule::new(when, kind));
    }
    let mut share_rows = Vec::with_capacity(dto.share_rules.len());
    for (index, Obj(row)) in dto.share_rules.iter().enumerate() {
        let when = condition_of(path, Axis::Share, index, &row.when)?;
        let Some(share) = Share::ALL
            .into_iter()
            .find(|share| wire_names::share(*share) == row.share)
        else {
            return Err(refused(format!(
                "`share_rules[{index}].share` is {}",
                quoted_alternatives(&Share::ALL.map(wire_names::share), "or")
            )));
        };
        share_rows.push(ShareRule::new(when, share));
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    let reference = RulesRef::new(id, version, date, RulesDigest::from_sha256(&digest));
    ClassRules::new(reference, kinds, kind_rows, share_rows)
        .map_err(|error| refused(error.to_string()))
}

fn condition_of(
    path: &Path,
    axis: Axis,
    index: usize,
    when: &Obj<ConditionDto>,
) -> Result<Condition, ClassesFileError> {
    let Obj(when) = when;
    let at = format!("{}[{index}].when", axis.list_name());
    let refused = |reason: String| ClassesFileError::Format {
        path: path.to_path_buf(),
        reason: format!("`{at}`: {reason}"),
    };
    if let Some((name, _)) = when
        .members()
        .iter()
        .find(|(_, member)| matches!(member, Some(None)))
    {
        return Err(refused(format!("`{name}` is null, and it is a string")));
    }
    let text = |member: &Option<Option<String>>| member.clone().flatten();
    let run = match text(&when.run) {
        None => None,
        Some(name) => Some(
            RunPlace::ALL
                .into_iter()
                .find(|place| wire_names::run_place(*place) == name)
                .ok_or_else(|| {
                    refused(format!(
                        "`run` is {}",
                        quoted_alternatives(&RunPlace::ALL.map(wire_names::run_place), "or")
                    ))
                })?,
        ),
    };
    let id_at = |field: &str| {
        let field = format!("{at}.{field}");
        move |source| ClassesFileError::Id {
            path: path.to_path_buf(),
            field,
            source,
        }
    };
    if text(&when.agent).as_deref() == Some(GENERIC_AGENT) {
        return Err(refused(format!(
            "`agent` is \"{GENERIC_AGENT}\", which Claude Code's events say of every agent the \
             user defined and which is read there as no name, so the row would not hold of a \
             call seen by its event; name the agent's own type"
        )));
    }
    let agent = text(&when.agent)
        .map(|name| AgentName::try_from(name.as_str()).map_err(id_at("agent")))
        .transpose()?;
    let model = text(&when.model)
        .map(|name| ModelId::try_from(name.as_str()).map_err(id_at("model")))
        .transpose()?;
    let label = text(&when.label)
        .map(|name| LabelText::try_from(name.as_str()).map_err(id_at("label")))
        .transpose()?;
    let parts = ConditionParts {
        run,
        agent,
        model,
        model_prefix: text(&when.model_prefix),
        purpose: text(&when.purpose).map(KindLabel::new),
        label,
    };
    Condition::new(parts, axis, index).map_err(|error| match error {
        ClassRulesError::EmptyCondition { .. } => {
            refused("names no member; name one or more, since a row that holds of every call would fold what no other row covers into it".to_owned())
        }
        ClassRulesError::EmptyPrefix { .. } => {
            refused("`model_prefix` is empty; write the start of a model's name".to_owned())
        }
        other => refused(other.to_string()),
    })
}

// ---- the shape of the file --------------------------------------------------

#[derive(Deserialize)]
struct VersionProbe {
    v: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesDto {
    #[serde(rename = "v")]
    _v: u64,
    id: String,
    version: String,
    date: String,
    kinds: Vec<String>,
    kind_rules: Vec<Obj<KindRowDto>>,
    share_rules: Vec<Obj<ShareRowDto>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KindRowDto {
    when: Obj<ConditionDto>,
    kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareRowDto {
    when: Obj<ConditionDto>,
    share: String,
}

/// A condition's members, each `None` when it is not written and `Some(None)`
/// when it is written as `null`, so that `null` is refused and not read as a
/// member not written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionDto {
    #[serde(default, deserialize_with = "written")]
    run: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    agent: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    model: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    model_prefix: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    purpose: Option<Option<String>>,
    #[serde(default, deserialize_with = "written")]
    label: Option<Option<String>>,
}

impl ConditionDto {
    /// The members by their names in the file.
    fn members(&self) -> [(&'static str, &Option<Option<String>>); 6] {
        [
            ("run", &self.run),
            ("agent", &self.agent),
            ("model", &self.model),
            ("model_prefix", &self.model_prefix),
            ("purpose", &self.purpose),
            ("label", &self.label),
        ]
    }
}

/// A member that is written: `Some`, holding `None` when its value is `null`.
fn written<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::classify::{CallTraits, KindSlot, Purpose, ShareSlot};
    use std::collections::BTreeSet;

    fn of(text: &str) -> Result<ClassRules, ClassesFileError> {
        rules_of(Path::new("r.json"), text.as_bytes())
    }

    fn reason(text: &str) -> String {
        match of(text) {
            Err(ClassesFileError::Format { reason, .. }) => reason,
            other => panic!("not a format error: {other:?}"),
        }
    }

    #[test]
    fn the_template_is_read_and_its_digest_is_that_of_its_bytes() {
        for name in TEMPLATE_NAMES {
            let text = template(name).expect("named");
            let rules = of(text).expect("read");
            assert_eq!(rules.reference().id().as_str(), name);
            let expected: [u8; 32] = Sha256::digest(text.as_bytes()).into();
            assert_eq!(
                rules.reference().digest(),
                &RulesDigest::from_sha256(&expected)
            );
        }
        assert!(template("other").is_none());
    }

    #[test]
    fn the_template_puts_a_label_before_an_agent_and_leaves_the_rest_unclassified() {
        let rules = of(CONVENTIONAL).expect("read");
        let explore: BTreeSet<AgentName> = [AgentName::try_from("Explore").expect("valid")].into();
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-sonnet-5-5").expect("valid");
        let fix = LabelText::try_from("fix").expect("valid");
        let in_fix = rules.classify(&CallTraits {
            run: RunPlace::Agent,
            agents: &explore,
            model: &model,
            purpose: Purpose::NotStated,
            label: Some(&fix),
        });
        assert_eq!(
            rules.kind_name(in_fix.kind()).map(KindName::as_str),
            Some("fix")
        );
        assert_eq!(in_fix.share(), ShareSlot::Share(Share::Direct));
        let unlabelled = rules.classify(&CallTraits {
            run: RunPlace::Agent,
            agents: &explore,
            model: &model,
            purpose: Purpose::NotStated,
            label: None,
        });
        assert_eq!(
            rules.kind_name(unlabelled.kind()).map(KindName::as_str),
            Some("research")
        );
        let compact = KindLabel::new("compact");
        let main = rules.classify(&CallTraits {
            run: RunPlace::Main,
            agents: &none,
            model: &model,
            purpose: Purpose::Stated(&compact),
            label: None,
        });
        assert_eq!(main.kind(), KindSlot::Unclassified);
        assert_eq!(main.share(), ShareSlot::Share(Share::Indirect));
    }

    #[test]
    fn the_template_places_a_call_no_event_observed_as_not_observed_on_the_axis_that_reads_the_purpose()
     {
        let rules = of(CONVENTIONAL).expect("read");
        let none = BTreeSet::new();
        let model = ModelId::try_from("claude-sonnet-5-5").expect("valid");
        let transcript_only = rules.classify(&CallTraits {
            run: RunPlace::Main,
            agents: &none,
            model: &model,
            purpose: Purpose::NotObserved,
            label: None,
        });
        // The kind rows read no purpose, so the axis of kinds is told as ever.
        assert_eq!(transcript_only.kind(), KindSlot::Unclassified);
        // The first share row reads the purpose, which nothing observed.
        assert_eq!(transcript_only.share(), ShareSlot::NotObserved);
    }

    fn with(kinds: &str, kind_rules: &str, share_rules: &str) -> String {
        format!(
            r#"{{"v": 1, "id": "t", "version": "1", "date": "2026-12-13", "kinds": [{kinds}], "kind_rules": [{kind_rules}], "share_rules": [{share_rules}]}}"#
        )
    }

    #[test]
    fn what_the_format_does_not_list_is_refused() {
        assert!(reason(&CONVENTIONAL.replace("\"v\": 1", "\"v\": 2")).contains("reads only 1"));
        assert!(reason(&with("", "", "")).contains("lists no kind"));
        assert!(reason(&with(r#""a", "a""#, "", "")).contains("twice"));
        assert!(reason(&with(r#""unclassified""#, "", "")).contains("kinds[0]"));
        assert!(reason(&with(r#""mixed""#, "", "")).contains("kinds[0]"));
        assert!(reason(&with(r#""not_observed""#, "", "")).contains("kinds[0]"));
        assert!(reason(&with(r#""no_calls""#, "", "")).contains("kinds[0]"));
        assert!(
            reason(&with(
                r#""a""#,
                r#"{"when": {"run": "main"}, "kind": "b"}"#,
                ""
            ))
            .contains("kind_rules[0]")
        );
        assert!(
            reason(&with(r#""a""#, r#"{"when": {}, "kind": "a"}"#, "")).contains("names no member")
        );
        assert!(
            reason(&with(
                r#""a""#,
                r#"{"when": {"model_prefix": ""}, "kind": "a"}"#,
                ""
            ))
            .contains("model_prefix")
        );
        assert!(
            reason(&with(
                r#""a""#,
                r#"{"when": {"run": "side"}, "kind": "a"}"#,
                ""
            ))
            .contains("\"main\" or \"agent\"")
        );
        assert!(
            reason(&with(
                r#""a""#,
                r#"{"when": {"label": null}, "kind": "a"}"#,
                ""
            ))
            .contains("null")
        );
        assert!(
            !reason(&with(
                r#""a""#,
                r#"{"when": {"text": "x"}, "kind": "a"}"#,
                ""
            ))
            .is_empty()
        );
        assert!(
            reason(&with(
                r#""a""#,
                "",
                r#"{"when": {"run": "main"}, "share": "half"}"#
            ))
            .contains("share_rules[0]")
        );
        assert!(!reason(&with(r#""a""#, "", "").replace(r#", "share_rules": []"#, "")).is_empty());
    }

    #[test]
    fn a_word_that_is_not_one_of_the_values_the_file_lists_is_refused_with_the_values_in_full() {
        // A place of a run.
        assert_eq!(
            reason(&with(
                r#""a""#,
                r#"{"when": {"run": "side"}, "kind": "a"}"#,
                ""
            )),
            "`kind_rules[0].when`: `run` is \"main\" or \"agent\""
        );
        // A share.
        assert_eq!(
            reason(&with(
                r#""a""#,
                "",
                r#"{"when": {"run": "main"}, "share": "half"}"#
            )),
            "`share_rules[0].share` is \"direct\" or \"indirect\""
        );
    }

    #[test]
    fn a_kind_named_as_a_place_that_is_no_kind_is_refused_with_these_exact_words() {
        for word in ["unclassified", "not_observed", "mixed", "no_calls"] {
            let refused = of(&with(&format!("\"{word}\""), "", ""))
                .expect_err("a place that is no kind is not a kind");
            assert!(
                matches!(refused, ClassesFileError::Format { .. }),
                "{refused:?}"
            );
            assert_eq!(
                refused.to_string(),
                format!(
                    "the rules r.json have the wrong form: `kinds[0]` is \"{word}\", which the \
                     output writes for what no kind is; give the kind another name"
                ),
                "{word}"
            );
        }
        // The place of the word in the list is named, and a word is refused
        // among kinds that are fine.
        assert_eq!(
            reason(&with(r#""fix", "no_calls""#, "", "")),
            "`kinds[1]` is \"no_calls\", which the output writes for what no kind is; give the \
             kind another name"
        );
    }

    #[test]
    fn a_reserved_kind_is_refused_before_a_later_kind_that_is_not_an_id() {
        // The second kind has a control character, which the ledger does not
        // accept as a name; the first kind is refused first.
        assert_eq!(
            reason(&with(r#""mixed", "bad\u0001""#, "", "")),
            "`kinds[0]` is \"mixed\", which the output writes for what no kind is; give the \
             kind another name"
        );
        // Listed twice, a reserved word is refused as reserved.
        assert_eq!(
            reason(&with(r#""mixed", "mixed""#, "", "")),
            "`kinds[0]` is \"mixed\", which the output writes for what no kind is; give the \
             kind another name"
        );
    }

    #[test]
    fn a_row_that_names_the_generic_agent_is_refused_and_named_where_it_is() {
        let refused = reason(&with(
            r#""a""#,
            r#"{"when": {"run": "agent"}, "kind": "a"}, {"when": {"agent": "custom"}, "kind": "a"}"#,
            "",
        ));
        assert!(refused.contains("`kind_rules[1].when`"), "{refused}");
        assert!(refused.contains("\"custom\""), "{refused}");
        let refused = reason(&with(
            r#""a""#,
            "",
            r#"{"when": {"agent": "custom", "run": "agent"}, "share": "direct"}"#,
        ));
        assert!(refused.contains("`share_rules[0].when`"), "{refused}");
        // Another name, "Custom" included, is a name.
        assert!(
            of(&with(
                r#""a""#,
                r#"{"when": {"agent": "Custom"}, "kind": "a"}"#,
                ""
            ))
            .is_ok()
        );
    }

    #[test]
    fn an_id_the_ledger_refuses_is_named_where_it_is() {
        match of(&with(
            r#""a""#,
            r#"{"when": {"agent": ""}, "kind": "a"}"#,
            "",
        )) {
            Err(ClassesFileError::Id { field, .. }) => {
                assert_eq!(field, "kind_rules[0].when.agent")
            }
            other => panic!("not an id error: {other:?}"),
        }
        match of(&with(r#""""#, "", "")) {
            Err(ClassesFileError::Id { field, .. }) => assert_eq!(field, "kinds[0]"),
            other => panic!("not an id error: {other:?}"),
        }
    }
}
