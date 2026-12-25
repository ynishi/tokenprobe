//! The rules of classification as a file: what a user writes, read into the
//! domain's [`WrittenRules`], and the template tokenprobe makes for a chart
//! (REQ-41, REQ-50, REQ-51, REQ-25; ADR-27, ADR-147).
//!
//! Rules are the user's. [`read`] reads the file given to `--rules`: one object,
//! every member checked, read whole or not at all, and the SHA-256 of its bytes
//! carried with everything classified under it. The accounts are ids here;
//! [`ClassRules::of`](crate::domain::classify::ClassRules::of) reads them against
//! the chart the rules name.
//!
//! ```text
//! file bytes ──┬─ SHA-256 ─────────────────────────────────────────┐
//!              │                                                    v
//!              └─ serde_json ──> DTO ──(checked, in file order)──> WrittenRules { RulesRef, .. }
//!                    │                  ├─ id, version, date ──> the reference
//!                    │                  ├─ chart
//!                    │                  └─ per row: when, account
//!                    └─ not JSON, not an object, an unknown, a missing or a null
//!                       member, another `v`, a condition that names nothing, an
//!                       account that is no id
//!                               \_____ ClassesFileError
//!
//! template(name, provided, Lineage of the chart in use) ──> the text of such a file
//! ```
//!
//! # File format, version 2
//!
//! A file is one UTF-8 JSON object, for example the start of the template:
//!
//! ```text
//! {
//!   "v": 2,
//!   "id": "conventional",
//!   "version": "2",
//!   "date": "2026-12-24",
//!   "chart": "<the id of a chart>",
//!   "rules": [
//!     { "when": { "label": "feat" }, "account": "<the id of an account>", "note": "feat" },
//!     { "when": { "agent": "Explore" }, "account": "<the id of an account>", "note": "research" }
//!   ]
//! }
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the format; a file of another version is refused |
//! | `id` | the name of the rules across their writings; the rules of an id: not empty, at most 256 bytes, no control character |
//! | `version` | the name of this writing, with the rules of an id |
//! | `date` | the day it was written, `YYYY-MM-DD` |
//! | `chart` | the chart whose accounts the rows give, by its id |
//! | `rules` | rows read in the order of the file; the first that holds gives the call its account |
//!
//! A row is `{ "when": <condition>, "account": <the id of an account> }`, with a
//! `note` for whoever reads the file, which nothing reads (the name of the
//! account, say). A row that gives an account merged into another gives that
//! one. A row that gives a retired one is refused, unless its condition reads the
//! `label` of the session, which a person gave and which stays (REQ-51). A condition names one
//! member or more, and holds when every member it names holds:
//!
//! | member | holds when |
//! |--------|------------|
//! | `run` | `main`: the call is of the main run; `agent`: of an agent's run |
//! | `agent` | the call's observations name exactly this agent (its type, such as `Explore`); a call whose observations name two is covered by no row with `agent`; `custom` is refused, being what Claude Code's events say of every agent the user defined, which is read as no name on an event |
//! | `model` | the call's model is exactly this |
//! | `model_prefix` | the call's model starts with this, not empty |
//! | `purpose` | the call's event says it was for exactly this (such as `compact`); a call whose event says nothing of its purpose does not hold it; a call no event observed is not told either way, and is placed as not observed, unless a row before it holds |
//! | `label` | the session's label, given with `tokenprobe label`, is exactly this |
//!
//! Nothing a rule reads is content of the work: no prompt, message, command or
//! path (ADR-27). A call no row covers is unclassified, never folded into an
//! account (REQ-25): there is no row of last resort, and a condition that names
//! nothing is refused.
//!
//! The format is published here, in this table, and the reader refuses what the
//! table does not list. Version 1 listed kinds and shares by their names; it is
//! refused with what to change (ADR-147).
//!
//! # Template
//!
//! [`template`] makes one, `conventional`, for the chart that is used, whatever
//! it is. Its rows, in order:
//!
//! - The label of a session is the name of an account of the chart, or a name it
//!   had before: that account, a retired one included.
//! - The built-in agents `Explore` and `Plan`: `research` and `planning` of the
//!   chart tokenprobe provides.
//! - The calls the provider makes around the work (the title of a session, the
//!   summary of a subagent, compaction): `session-title`, `agent-summary` and
//!   `compaction` of the same chart. They come last, since a call no event
//!   observed cannot be told by its purpose; so in a labelled session they go
//!   to the account of the label.
//!
//! In a chart copied from the provided one, the accounts of the last two are the
//! copies of those; in one that has no such account, or has it retired, the row is
//! left out. They cannot be found where a chart on the way of the copies is not
//! held ([`Lineage::cut`]).
//!
//! # Errors
//!
//! [`ClassesFileError`] says what is wrong with the file, and where; a row is
//! named as `rules[2]`, the first being `rules[0]`.
//!
//! - `Io`: the file cannot be read. Check the path given to `classes --rules`.
//! - `Format`: not JSON, not an object, a member missing, unknown, written as
//!   `null` or of another type, another `v`, a `run` that is not one, a
//!   condition that names nothing, an empty `model_prefix`, the agent `custom`,
//!   or a chart or an account that is no id.
//! - `Id`: `id`, `version`, an agent, a model or a label is not an id.
//! - `Time`: `date` is not a day the calendar has.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};
use uuid::{Uuid, uuid};

use crate::domain::chart::{AccountId, ChartId, Lineage};
use crate::domain::classify::{
    AccountRule, AgentName, Condition, ConditionParts, RulesDigest, RulesId, RulesRef,
    RulesVersion, RunPlace, WrittenRules,
};
use crate::domain::ids::{IdError, ModelId};
use crate::domain::kind::KindLabel;
use crate::domain::label::LabelText;
use crate::infra::chart_file::uuid_of;
use crate::infra::claude_code::GENERIC_AGENT;
use crate::infra::object::Obj;
use crate::infra::quoted_alternatives;
use crate::infra::rfc3339::{TimeTextError, parse_date};
use crate::infra::wire_names;

/// The version of the format this module reads.
const VERSION: u64 = 2;

/// The name of the template of the kinds of conventional commits.
const CONVENTIONAL: &str = "conventional";

/// The names of the templates, in the order the help lists them.
pub const TEMPLATE_NAMES: [&str; 1] = [CONVENTIONAL];

/// The rows of the template that do not read a label: the member of the
/// condition, its value, and the account of the provided chart, whose id never
/// changes.
const PROVIDED_ROWS: [(&str, &str, Uuid); 5] = [
    // research, planning
    (
        "agent",
        "Explore",
        uuid!("01a2a9b1-359d-79a8-a7bf-ff924cc186ba"),
    ),
    (
        "agent",
        "Plan",
        uuid!("01a2a9b1-359e-7d11-b23c-e1d2f0f034ff"),
    ),
    // session-title, agent-summary, compaction
    (
        "purpose",
        "generate_session_title",
        uuid!("01a2a9b1-359f-7fb9-bd36-4f9699e87434"),
    ),
    (
        "purpose",
        "agent_summary",
        uuid!("01a2a9b1-35a0-765b-bb28-edeaa74c15fe"),
    ),
    (
        "purpose",
        "compact",
        uuid!("01a2a9b1-35a1-77f6-b329-2d50cf96b687"),
    ),
];

/// The template named `name` for the chart of `lineage`; `None` when there is no
/// template of that name.
///
/// `provided` is the chart tokenprobe provides, whose accounts some rows give.
pub fn template(name: &str, provided: ChartId, lineage: &Lineage) -> Option<String> {
    if name != CONVENTIONAL {
        return None;
    }
    let used = lineage.chart();
    // The names in the order of their accounts, which is that of the file.
    let mut names: Vec<_> = used
        .names()
        .into_iter()
        .map(|(name, id)| (id, name))
        .collect();
    names.sort_unstable();
    let labels = names
        .into_iter()
        .filter_map(|(id, name)| Some(("label", name.as_str(), used.read(id)?.now())));
    let others = PROVIDED_ROWS.into_iter().filter_map(|(member, value, id)| {
        let account = lineage.account(provided, AccountId::from_uuid(id))?;
        let now = used.read(account.id())?.now();
        now.is_active().then_some((member, value, now))
    });
    let rows: Vec<String> = labels
        .chain(others)
        .map(|(member, value, account)| {
            format!(
                r#"    {{ "when": {{ "{member}": {} }}, "account": "{}", "note": {} }}"#,
                json_text(value),
                account.id(),
                json_text(account.name().as_str())
            )
        })
        .collect();
    Some(format!(
        r#"{{
  "v": {VERSION},
  "id": "{CONVENTIONAL}",
  "version": "2",
  "date": "2026-12-24",
  "chart": "{}",
  "rules": [
{}
  ]
}}
"#,
        used.id(),
        rows.join(",\n")
    ))
}

/// `text` as a JSON string.
fn json_text(text: &str) -> String {
    serde_json::Value::from(text).to_string()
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
pub fn read(path: &Path) -> Result<WrittenRules, ClassesFileError> {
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
pub fn rules_of(path: &Path, bytes: &[u8]) -> Result<WrittenRules, ClassesFileError> {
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
        return Err(refused(match probe.v {
            1 => format!(
                "`v` is 1, a form that listed kinds and shares by name; this reader reads \
                 {VERSION}: name a chart with `chart`, and give each row of `rules` an `account` \
                 by its id, in place of `kinds`, `kind_rules` and `share_rules`. `tokenprobe \
                 classes --template conventional --print` prints rules of that form, and \
                 `tokenprobe account list` the ids"
            ),
            other => format!("`v` is {other}, and this reader reads only {VERSION}"),
        }));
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
    let id_in = |at: String, text: &str| {
        uuid_of(text).map_err(|reason| refused(format!("`{at}`: {reason}")))
    };
    let chart = ChartId::from_uuid(id_in("chart".to_owned(), &dto.chart)?);
    let mut rows = Vec::with_capacity(dto.rules.len());
    for (index, Obj(row)) in dto.rules.iter().enumerate() {
        rows.push(AccountRule {
            when: condition_of(path, index, &row.when)?,
            account: AccountId::from_uuid(id_in(format!("rules[{index}].account"), &row.account)?),
        });
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    Ok(WrittenRules {
        reference: RulesRef::new(id, version, date, RulesDigest::from_sha256(&digest)),
        chart,
        rows,
    })
}

fn condition_of(
    path: &Path,
    index: usize,
    when: &Obj<ConditionDto>,
) -> Result<Condition, ClassesFileError> {
    let Obj(when) = when;
    let at = format!("rules[{index}].when");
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
    Condition::new(parts, index).map_err(|error| ClassesFileError::Format {
        path: path.to_path_buf(),
        reason: error.to_string(),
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
    chart: String,
    rules: Vec<Obj<RowDto>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowDto {
    when: Obj<ConditionDto>,
    account: String,
    /// For whoever reads the file.
    #[serde(default, rename = "note")]
    _note: String,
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
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::domain::chart::{
        AccountName, Change, Chart, ChartName, ChartOpening, ChartOrigin, Owner, WorkspaceId,
    };
    use crate::domain::classify::fixtures::{chart_of as numbered_chart, revision};
    use crate::domain::classify::{CallTraits, ClassRules, Classification, Purpose};
    use crate::infra::chart_file::provided;

    fn of(text: &str) -> Result<WrittenRules, ClassesFileError> {
        rules_of(Path::new("r.json"), text.as_bytes())
    }

    fn reason(text: &str) -> String {
        match of(text) {
            Err(ClassesFileError::Format { reason, .. }) => reason,
            other => panic!("not a format error: {other:?}"),
        }
    }

    fn name(text: &str) -> AccountName {
        AccountName::try_from(text).expect("valid")
    }

    /// The lineage of the last of `charts`, which are the ones held.
    fn line(charts: &[Chart]) -> Lineage {
        let chart = charts.last().expect("a chart").clone();
        let held = |id| charts.iter().find(|chart| chart.id() == id).cloned();
        Lineage::of(chart, |id| Ok::<_, std::convert::Infallible>(held(id))).expect("a lineage")
    }

    /// The template for the last chart of `lineage`, and it read against it.
    fn conventional(lineage: &[Chart]) -> (String, ClassRules) {
        let lineage = line(lineage);
        let provided = provided().expect("a chart").id();
        let text = template("conventional", provided, &lineage).expect("a template");
        let chart = lineage.chart().clone();
        let rules = ClassRules::of(of(&text).expect("read"), chart).expect("rules");
        (text, rules)
    }

    /// The name of the account `rules` give a call of an agent `agent`, of the
    /// purpose `purpose`, in a session labelled `label`.
    fn given(
        rules: &ClassRules,
        agent: Option<&str>,
        purpose: Purpose<'_>,
        label: Option<&str>,
    ) -> String {
        let agents: BTreeSet<AgentName> = agent
            .map(|agent| AgentName::try_from(agent).expect("valid"))
            .into_iter()
            .collect();
        let label = label.map(|label| LabelText::try_from(label).expect("valid"));
        let class = rules.classify(&CallTraits {
            run: RunPlace::Main,
            agents: &agents,
            model: &ModelId::try_from("claude-sonnet-5-5").expect("valid"),
            purpose,
            label: label.as_ref(),
        });
        match class {
            Classification::Account { given, .. } => rules
                .chart()
                .account(given.account)
                .expect("there")
                .name()
                .as_str()
                .to_owned(),
            other => wire_names::class_place(&other).to_owned(),
        }
    }

    /// A copy of `source`, whose account of the number `n` is the copy of its
    /// `n`th.
    fn copy(source: &Chart, id: u128) -> Chart {
        let mut next = id * 1_000;
        let changes = source.copied(|| {
            next += 1;
            AccountId::from_uuid(Uuid::from_u128(next))
        });
        Chart::new(
            ChartOpening {
                id: ChartId::from_uuid(Uuid::from_u128(id)),
                name: ChartName::try_from("mine").expect("valid"),
                owner: Owner::Workspace(WorkspaceId::from_uuid(Uuid::from_u128(5))),
                origin: Some(ChartOrigin {
                    chart: source.id(),
                    revision: source.last(),
                }),
            },
            vec![revision(id, None, changes)],
        )
        .expect("a chart")
    }

    fn changed(chart: &Chart, n: u128, changes: Vec<Change>) -> Chart {
        let mut version = revision(n, None, changes);
        version.after = Some(chart.last());
        chart
            .revised(chart.opening().owner, version)
            .expect("a version")
    }

    #[test]
    fn the_template_reads_the_label_then_the_agent_then_the_purpose() {
        let (text, rules) = conventional(&[provided().expect("a chart")]);
        assert_eq!(rules.reference().id().as_str(), "conventional");
        let expected: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        assert_eq!(
            rules.reference().digest(),
            &RulesDigest::from_sha256(&expected)
        );
        let compact = KindLabel::new("compact");
        let compact = Purpose::Stated(&compact);
        let silent = Purpose::NotStated;
        assert_eq!(given(&rules, Some("Explore"), silent, Some("fix")), "fix");
        assert_eq!(given(&rules, Some("Explore"), silent, None), "research");
        assert_eq!(given(&rules, Some("Plan"), silent, None), "planning");
        assert_eq!(given(&rules, None, compact, None), "compaction");
        assert_eq!(given(&rules, None, silent, None), "unclassified");
        // A call no event observed has the account of its session's label, and
        // without one is not told.
        let unseen = Purpose::NotObserved;
        assert_eq!(given(&rules, None, unseen, Some("docs")), "docs");
        assert_eq!(given(&rules, None, unseen, None), "not_observed");
        let provided = [rules.chart().clone()];
        assert!(template("other", rules.chart().id(), &line(&provided)).is_none());
    }

    #[test]
    fn the_provided_accounts_the_template_gives_are_those_meant() {
        let provided = provided().expect("a chart");
        let names = PROVIDED_ROWS.map(|(_, _, id)| {
            provided
                .account(AccountId::from_uuid(id))
                .expect("there")
                .name()
                .as_str()
                .to_owned()
        });
        assert_eq!(
            names,
            [
                "research",
                "planning",
                "session-title",
                "agent-summary",
                "compaction"
            ]
        );
    }

    #[test]
    fn the_template_of_a_copy_gives_its_own_accounts_under_every_name_they_had() {
        let source = provided().expect("a chart");
        let first = copy(&source, 1);
        let id = |chart: &Chart, text: &str| chart.named(&name(text)).expect("there").id();
        let renamed = changed(
            &first,
            11,
            vec![
                Change::Rename {
                    account: id(&first, "research"),
                    name: name("reading"),
                },
                Change::Merge {
                    from: id(&first, "test"),
                    into: id(&first, "chore"),
                },
                Change::Retire {
                    account: id(&first, "planning"),
                },
            ],
        );
        // A copy of the copy made after the changes is reached through both.
        let second = copy(&renamed, 2);
        let silent = Purpose::NotStated;
        for lineage in [
            vec![source.clone(), renamed.clone()],
            vec![source.clone(), renamed.clone(), second.clone()],
        ] {
            let (_, rules) = conventional(&lineage);
            assert_eq!(rules.chart().id(), lineage.last().expect("one").id());
            assert_eq!(given(&rules, Some("Explore"), silent, None), "reading");
            assert_eq!(given(&rules, None, silent, Some("reading")), "reading");
            // The account of the row is retired: no agent is given it.
            assert_eq!(given(&rules, Some("Plan"), silent, None), "unclassified");
        }
        let (_, rules) = conventional(&[source, renamed]);
        assert_eq!(given(&rules, None, silent, Some("research")), "reading");
        assert_eq!(given(&rules, None, silent, Some("test")), "chore");
        // A session labelled with it keeps it.
        assert_eq!(given(&rules, None, silent, Some("planning")), "planning");
    }

    #[test]
    fn the_template_of_a_chart_of_no_provided_account_reads_the_labels_alone() {
        let own = numbered_chart(&["sales", "a \"quoted\" name"]);
        let (_, rules) = conventional(&[own]);
        let silent = Purpose::NotStated;
        assert_eq!(given(&rules, None, silent, Some("sales")), "sales");
        assert_eq!(
            given(&rules, None, silent, Some("a \"quoted\" name")),
            "a \"quoted\" name"
        );
        assert_eq!(given(&rules, Some("Explore"), silent, None), "unclassified");
    }

    /// The id of the one account the rows below give.
    const ONE: &str = "00000000-0000-0000-0000-000000000001";

    fn with(rows: &str) -> String {
        format!(
            r#"{{"v": 2, "id": "t", "version": "1", "date": "2026-12-13", "chart": "{ONE}", "rules": [{rows}]}}"#
        )
    }

    fn when(condition: &str) -> String {
        with(&format!(r#"{{"when": {condition}, "account": "{ONE}"}}"#))
    }

    #[test]
    fn a_file_of_the_form_before_is_refused_with_what_to_change() {
        let before = r#"{"v": 1, "id": "t", "version": "1", "date": "2026-12-13", "kinds": ["a"], "kind_rules": [], "share_rules": []}"#;
        let refused = reason(before);
        for word in ["`chart`", "`account`", "`kind_rules`", "account list"] {
            assert!(refused.contains(word), "{refused}");
        }
        assert!(reason(&with("").replace("\"v\": 2", "\"v\": 3")).contains("reads only 2"));
    }

    #[test]
    fn what_the_format_does_not_list_is_refused_where_it_is() {
        assert!(of(&with("")).is_ok());
        assert!(of(&when(r#"{"run": "main"}"#)).is_ok());
        let refusals: BTreeMap<&str, &str> = [
            (r#"{}"#, "`rules[0].when` names no member"),
            (r#"{"model_prefix": ""}"#, "`rules[0].when.model_prefix`"),
            (
                r#"{"run": "side"}"#,
                "`rules[0].when`: `run` is \"main\" or \"agent\"",
            ),
            (r#"{"label": null}"#, "`label` is null"),
            (r#"{"text": "x"}"#, "text"),
            (r#"["main"]"#, "a JSON object"),
        ]
        .into();
        for (condition, wanted) in refusals {
            let refused = reason(&when(condition));
            assert!(refused.contains(wanted), "{condition}: {refused}");
        }
        let named = when(r#"{"run": "main"}"#)
            .replace(&format!("\"account\": \"{ONE}\""), "\"account\": \"fix\"");
        let refused = reason(&named);
        assert!(refused.contains("`rules[0].account`"), "{refused}");
        assert!(reason(&with("").replace(ONE, "mine")).contains("`chart`"));
        assert!(!reason(&with("").replace(r#", "rules": []"#, "")).is_empty());
    }

    #[test]
    fn a_row_that_names_the_generic_agent_is_refused_and_named_where_it_is() {
        let refused = reason(&when(r#"{"agent": "custom", "run": "agent"}"#));
        assert!(refused.contains("`rules[0].when`"), "{refused}");
        assert!(refused.contains("\"custom\""), "{refused}");
        // Another name, "Custom" included, is a name.
        assert!(of(&when(r#"{"agent": "Custom"}"#)).is_ok());
    }

    #[test]
    fn an_id_the_ledger_refuses_is_named_where_it_is() {
        match of(&when(r#"{"agent": ""}"#)) {
            Err(ClassesFileError::Id { field, .. }) => assert_eq!(field, "rules[0].when.agent"),
            other => panic!("not an id error: {other:?}"),
        }
    }
}
