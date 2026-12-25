//! A chart of accounts as a file: what `chart export` writes and `chart import`
//! reads, and the chart tokenprobe provides, which is such a file (REQ-41;
//! ADR-147). The ledger keeps the versions of a chart in the same shapes
//! ([`crate::infra::fact_store::files`]).
//!
//! ```text
//! Chart ──text_of──> the file          ids kept, nothing sent (REQ-35)
//! file ──chart_of──> Chart             every member checked, then Chart::new
//! provided()         the file in this build, read by the same reader
//! asked_of(lines)    ──> AskedChange   the changes `chart apply` is given
//! ```
//!
//! # The file
//!
//! One UTF-8 JSON object:
//!
//! ```text
//! {
//!   "v": 1,
//!   "format": "tokenprobe.chart",
//!   "chart": { "id": "…", "name": "mine", "owner": {"workspace": "…"},
//!              "origin": { "chart": "…", "version": "…" } },
//!   "versions": [
//!     { "id": "…", "after": null, "writer": "me", "received_at": "…",
//!       "changes": [ {"add": {"id": "…", "name": "work", "description": null,
//!                             "parent": null, "tags": [], "origin": null}} ] }
//!   ]
//! }
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `owner` | `"system"`, tokenprobe itself, or `{"workspace": <id>}` |
//! | `origin` | the chart and the version it was copied from; null when it is no copy |
//! | `after` | the version this one follows; null for the first |
//! | `received_at` | when it was received, RFC 3339 in UTC; nothing is ordered by it |
//! | `changes` | in order, each one of the changes below |
//!
//! | change | members |
//! |--------|---------|
//! | `add` | `id`, `name`, `description` or null, `parent` or null, `tags`, `origin` or null |
//! | `rename` | `account`, `name` |
//! | `describe` | `account`, `description` or null |
//! | `move` | `account`, `parent` or null for the top |
//! | `set_tags` | `account`, `tags`, all of them |
//! | `merge` | `from`, `into` |
//! | `retire`, `restore` | `account` |
//!
//! An id is a UUID, hyphenated and in lower case; a command reads such a text as an
//! id, so what has one for its name is named by its id. A member that may be absent is
//! written as `null`; one that is left out, or that is not listed, is refused.
//!
//! # The changes given to `chart apply`
//!
//! One JSON object a line, with the changes above, but that an account is named
//! by its name or its id, an added one has no `id` and no `origin`, a member
//! that may be null may be left out, and tags are changed with
//! `{"tag": {"account": …, "add": [..], "remove": [..]}}`. A later line can name
//! an account an earlier line adds.
//!
//! # Errors
//!
//! [`ChartFileError`] names the file, and [`ChartLineError`] the line, and what
//! is wrong with it. Nothing is read in part.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::app::charts::{AccountRef, AskedChange, ChartRef};
use crate::domain::chart::{
    AccountDescription, AccountId, AccountName, BrokenChart, Change, Chart, ChartId, ChartName,
    ChartOpening, ChartOrigin, NewAccount, Owner, Revision, RevisionId, TagName, WorkspaceId,
};
use crate::domain::ids::{IdError, WriterName};
use crate::infra::object::Obj;
use crate::infra::rfc3339::{parse_time, time_text};

/// The version of the form of the file.
const VERSION: u64 = 1;

/// The name of the form of the file.
const FORMAT: &str = "tokenprobe.chart";

/// The chart tokenprobe provides, as this build ships it. Its ids never change:
/// a change of it is one more version at its end.
const PROVIDED: &str = include_str!("provided_chart.json");

/// Why a file is not a chart.
#[derive(Debug, thiserror::Error)]
pub enum ChartFileError {
    /// The file cannot be read.
    #[error("the chart {} cannot be read", .path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The file does not have the form of a chart.
    #[error("the chart {} has the wrong form: {reason}", .path.display())]
    Format {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        reason: String,
    },
    /// Its versions do not make one chart.
    #[error("the chart {} cannot be used", .path.display())]
    Broken {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: BrokenChart,
    },
}

/// Why a line is not a change of a chart.
#[derive(Debug, thiserror::Error)]
#[error("line {line} is not a change of a chart: {reason}")]
pub struct ChartLineError {
    /// The place of the line, the first being one.
    pub line: usize,
    /// What is wrong.
    pub reason: String,
}

/// Reads the chart in the file at `path`.
///
/// # Errors
///
/// [`ChartFileError`], the first thing wrong.
pub fn read(path: &Path) -> Result<Chart, ChartFileError> {
    let bytes = fs::read(path).map_err(|source| ChartFileError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    chart_of(path, &bytes)
}

/// Reads a chart from `bytes`, naming `path` in its errors.
///
/// # Errors
///
/// As [`read`], but never `Io`.
pub fn chart_of(path: &Path, bytes: &[u8]) -> Result<Chart, ChartFileError> {
    let refused = |reason: String| ChartFileError::Format {
        path: path.to_path_buf(),
        reason,
    };
    let Obj(probe): Obj<FormProbe> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    if probe.format != FORMAT || probe.v != VERSION {
        return Err(refused(format!(
            "it says \"{}\" version {}, and this reader reads \"{FORMAT}\" version {VERSION}",
            probe.format, probe.v
        )));
    }
    let Obj(file): Obj<ChartFileDto> =
        serde_json::from_slice(bytes).map_err(|error| refused(error.to_string()))?;
    let Obj(opening) = file.chart;
    let opening = opening.opening().map_err(refused)?;
    let mut versions = Vec::with_capacity(file.versions.len());
    for (index, Obj(version)) in file.versions.into_iter().enumerate() {
        versions.push(
            version
                .revision()
                .map_err(|reason| refused(format!("`versions[{index}]`: {reason}")))?,
        );
    }
    Chart::new(opening, versions).map_err(|source| ChartFileError::Broken {
        path: path.to_path_buf(),
        source,
    })
}

/// The file of `chart`, ending in a line break.
///
/// # Errors
///
/// Those of `serde_json`, which the shapes written here do not cause.
pub fn text_of(chart: &Chart) -> Result<String, serde_json::Error> {
    let mut text = serde_json::to_string_pretty(&ChartFileDto {
        v: VERSION,
        format: FORMAT.to_owned(),
        chart: Obj(OpeningDto::of(chart.opening())),
        versions: chart
            .revisions()
            .iter()
            .map(|revision| Obj(VersionDto::of(revision)))
            .collect(),
    })?;
    text.push('\n');
    Ok(text)
}

/// The chart tokenprobe provides.
///
/// # Errors
///
/// [`ChartFileError`] when the file in this build is not a chart: a defect of
/// the build, which a test checks for.
pub fn provided() -> Result<Chart, ChartFileError> {
    chart_of(
        Path::new("the chart tokenprobe provides"),
        PROVIDED.as_bytes(),
    )
}

/// One version of a chart in the form a file has it, for an output to write.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct WrittenVersion(VersionDto);

impl WrittenVersion {
    /// The written form of `revision`.
    pub fn of(revision: &Revision) -> Self {
        Self(VersionDto::of(revision))
    }
}

/// The changes `text` asks for, one JSON object a line. An empty line is passed
/// over.
///
/// # Errors
///
/// [`ChartLineError`], the first line that is not a change.
pub fn asked_of(text: &str) -> Result<Vec<AskedChange>, ChartLineError> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            let refused = |reason| ChartLineError {
                line: index + 1,
                reason,
            };
            serde_json::from_str::<AskedDto>(line)
                .map_err(|error| refused(error.to_string()))?
                .asked()
                .map_err(refused)
        })
        .collect()
}

/// The account `text` names: by its id when it is a UUID as one is written, and
/// by its name otherwise.
///
/// # Errors
///
/// [`IdError`]: it is neither an id nor a name an account can have.
pub fn account_ref(text: &str) -> Result<AccountRef, IdError> {
    match uuid_of(text) {
        Ok(id) => Ok(AccountRef::Id(AccountId::from_uuid(id))),
        Err(_) => AccountName::try_from(text).map(AccountRef::Name),
    }
}

/// The chart `text` names, read as [`account_ref`] reads an account.
///
/// # Errors
///
/// [`IdError`]: it is neither an id nor a name a chart can have.
pub fn chart_ref(text: &str) -> Result<ChartRef, IdError> {
    match uuid_of(text) {
        Ok(id) => Ok(ChartRef::Id(ChartId::from_uuid(id))),
        Err(_) => ChartName::try_from(text).map(ChartRef::Name),
    }
}

// ---- the shapes ---------------------------------------------------------------

#[derive(Deserialize)]
struct FormProbe {
    v: u64,
    format: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChartFileDto {
    v: u64,
    format: String,
    chart: Obj<OpeningDto>,
    versions: Vec<Obj<VersionDto>>,
}

/// What is said of a chart when it is opened.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpeningDto {
    id: String,
    name: String,
    owner: OwnerDto,
    #[serde(deserialize_with = "present_or_null")]
    origin: Option<Obj<OriginDto>>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OwnerDto {
    System,
    Workspace(String),
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginDto {
    chart: String,
    version: String,
}

/// One version of a chart.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionDto {
    id: String,
    #[serde(deserialize_with = "present_or_null")]
    after: Option<String>,
    writer: String,
    received_at: String,
    changes: Vec<ChangeDto>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChangeDto {
    Add(Obj<AddDto>),
    Rename(Obj<RenameDto>),
    Describe(Obj<DescribeDto>),
    Move(Obj<MoveDto>),
    SetTags(Obj<SetTagsDto>),
    Merge(Obj<MergeDto>),
    Retire(Obj<OneDto>),
    Restore(Obj<OneDto>),
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddDto {
    id: String,
    name: String,
    #[serde(deserialize_with = "present_or_null")]
    description: Option<String>,
    #[serde(deserialize_with = "present_or_null")]
    parent: Option<String>,
    tags: Vec<String>,
    #[serde(deserialize_with = "present_or_null")]
    origin: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameDto {
    account: String,
    name: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DescribeDto {
    account: String,
    #[serde(deserialize_with = "present_or_null")]
    description: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveDto {
    account: String,
    #[serde(deserialize_with = "present_or_null")]
    parent: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetTagsDto {
    account: String,
    tags: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeDto {
    from: String,
    into: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OneDto {
    account: String,
}

/// A change as `chart apply` is given it.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum AskedDto {
    Add(Obj<AskedAddDto>),
    Rename(Obj<RenameDto>),
    Describe(Obj<AskedDescribeDto>),
    Move(Obj<AskedMoveDto>),
    Tag(Obj<AskedTagDto>),
    Merge(Obj<MergeDto>),
    Retire(Obj<OneDto>),
    Restore(Obj<OneDto>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedAddDto {
    name: String,
    description: Option<String>,
    parent: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedDescribeDto {
    account: String,
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedMoveDto {
    account: String,
    parent: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedTagDto {
    account: String,
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    remove: Vec<String>,
}

/// Reads a member that may be `null`, and refuses an object that leaves it out:
/// with a reader of its own, a missing member is an error and not `None`.
pub(crate) fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

// ---- between the shapes and the domain ----------------------------------------

/// The UUID `text` is, in its one written form.
pub(crate) fn uuid_of(text: &str) -> Result<Uuid, String> {
    let uuid = Uuid::parse_str(text).map_err(|error| format!("\"{text}\" is no id: {error}"))?;
    // One written form only, so that a file is found under the id it holds.
    if uuid.hyphenated().to_string() == text {
        Ok(uuid)
    } else {
        Err(format!(
            "\"{text}\" is no id: a UUID is written hyphenated and in lower case"
        ))
    }
}

fn account(text: &str) -> Result<AccountId, String> {
    uuid_of(text).map(AccountId::from_uuid)
}

fn account_or_none(text: Option<&String>) -> Result<Option<AccountId>, String> {
    text.map(|text| account(text)).transpose()
}

/// A text of the domain, with `what` it is in the refusal.
fn text<T>(what: &str, text: &str) -> Result<T, String>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    T::try_from(text).map_err(|error| format!("{what} is not valid: {error}"))
}

fn description(given: Option<&String>) -> Result<Option<AccountDescription>, String> {
    given.map(|given| text("a description", given)).transpose()
}

fn tags(given: &[String]) -> Result<BTreeSet<TagName>, String> {
    let mut tags = BTreeSet::new();
    for word in given {
        if !tags.insert(text("a tag", word)?) {
            return Err(format!("the tag \"{word}\" is written twice"));
        }
    }
    Ok(tags)
}

fn words(tags: &BTreeSet<TagName>) -> Vec<String> {
    tags.iter().map(|tag| tag.as_str().to_owned()).collect()
}

impl OpeningDto {
    pub(crate) fn of(opening: &ChartOpening) -> Self {
        Self {
            id: opening.id.to_string(),
            name: opening.name.as_str().to_owned(),
            owner: match opening.owner {
                Owner::System => OwnerDto::System,
                Owner::Workspace(id) => OwnerDto::Workspace(id.to_string()),
            },
            origin: opening.origin.map(|origin| {
                Obj(OriginDto {
                    chart: origin.chart.to_string(),
                    version: origin.revision.to_string(),
                })
            }),
        }
    }

    pub(crate) fn opening(&self) -> Result<ChartOpening, String> {
        Ok(ChartOpening {
            id: ChartId::from_uuid(uuid_of(&self.id)?),
            name: text::<ChartName>("the name of the chart", &self.name)?,
            owner: match &self.owner {
                OwnerDto::System => Owner::System,
                OwnerDto::Workspace(id) => Owner::Workspace(WorkspaceId::from_uuid(uuid_of(id)?)),
            },
            origin: self
                .origin
                .as_ref()
                .map(|Obj(origin)| {
                    Ok::<_, String>(ChartOrigin {
                        chart: ChartId::from_uuid(uuid_of(&origin.chart)?),
                        revision: RevisionId::from_uuid(uuid_of(&origin.version)?),
                    })
                })
                .transpose()?,
        })
    }
}

impl VersionDto {
    pub(crate) fn of(revision: &Revision) -> Self {
        Self {
            id: revision.id.to_string(),
            after: revision.after.map(|id| id.to_string()),
            writer: revision.writer.as_str().to_owned(),
            received_at: time_text(revision.received_at),
            changes: revision.changes.iter().map(ChangeDto::of).collect(),
        }
    }

    pub(crate) fn revision(&self) -> Result<Revision, String> {
        let mut changes = Vec::with_capacity(self.changes.len());
        for (index, change) in self.changes.iter().enumerate() {
            changes.push(
                change
                    .change()
                    .map_err(|reason| format!("`changes[{index}]`: {reason}"))?,
            );
        }
        Ok(Revision {
            id: RevisionId::from_uuid(uuid_of(&self.id)?),
            after: self
                .after
                .as_deref()
                .map(uuid_of)
                .transpose()?
                .map(RevisionId::from_uuid),
            writer: text::<WriterName>("the writer", &self.writer)?,
            received_at: parse_time(&self.received_at)
                .map_err(|reason| format!("`received_at` {reason}"))?,
            changes,
        })
    }
}

impl ChangeDto {
    fn of(change: &Change) -> Self {
        let one = |account: &AccountId| {
            Obj(OneDto {
                account: account.to_string(),
            })
        };
        match change {
            Change::Add(new) => Self::Add(Obj(AddDto {
                id: new.id.to_string(),
                name: new.name.as_str().to_owned(),
                description: new.description.as_ref().map(|d| d.as_str().to_owned()),
                parent: new.parent.map(|id| id.to_string()),
                tags: words(&new.tags),
                origin: new.origin.map(|id| id.to_string()),
            })),
            Change::Rename { account, name } => Self::Rename(Obj(RenameDto {
                account: account.to_string(),
                name: name.as_str().to_owned(),
            })),
            Change::Describe {
                account,
                description,
            } => Self::Describe(Obj(DescribeDto {
                account: account.to_string(),
                description: description.as_ref().map(|d| d.as_str().to_owned()),
            })),
            Change::Move { account, parent } => Self::Move(Obj(MoveDto {
                account: account.to_string(),
                parent: parent.map(|id| id.to_string()),
            })),
            Change::SetTags { account, tags } => Self::SetTags(Obj(SetTagsDto {
                account: account.to_string(),
                tags: words(tags),
            })),
            Change::Merge { from, into } => Self::Merge(Obj(MergeDto {
                from: from.to_string(),
                into: into.to_string(),
            })),
            Change::Retire { account } => Self::Retire(one(account)),
            Change::Restore { account } => Self::Restore(one(account)),
        }
    }

    fn change(&self) -> Result<Change, String> {
        Ok(match self {
            Self::Add(Obj(new)) => Change::Add(NewAccount {
                id: account(&new.id)?,
                name: text("the name of an account", &new.name)?,
                description: description(new.description.as_ref())?,
                parent: account_or_none(new.parent.as_ref())?,
                tags: tags(&new.tags)?,
                origin: account_or_none(new.origin.as_ref())?,
            }),
            Self::Rename(Obj(change)) => Change::Rename {
                account: account(&change.account)?,
                name: text("the name of an account", &change.name)?,
            },
            Self::Describe(Obj(change)) => Change::Describe {
                account: account(&change.account)?,
                description: description(change.description.as_ref())?,
            },
            Self::Move(Obj(change)) => Change::Move {
                account: account(&change.account)?,
                parent: account_or_none(change.parent.as_ref())?,
            },
            Self::SetTags(Obj(change)) => Change::SetTags {
                account: account(&change.account)?,
                tags: tags(&change.tags)?,
            },
            Self::Merge(Obj(change)) => Change::Merge {
                from: account(&change.from)?,
                into: account(&change.into)?,
            },
            Self::Retire(Obj(one)) => Change::Retire {
                account: account(&one.account)?,
            },
            Self::Restore(Obj(one)) => Change::Restore {
                account: account(&one.account)?,
            },
        })
    }
}

impl AskedDto {
    fn asked(self) -> Result<AskedChange, String> {
        let named = |text: &String| {
            account_ref(text).map_err(|error| format!("an account is not named: {error}"))
        };
        let parent_of = |parent: Option<&String>| parent.map(named).transpose();
        Ok(match self {
            Self::Add(Obj(new)) => AskedChange::Add {
                name: text("the name of an account", &new.name)?,
                description: description(new.description.as_ref())?,
                parent: parent_of(new.parent.as_ref())?,
                tags: tags(&new.tags)?,
            },
            Self::Rename(Obj(change)) => AskedChange::Rename {
                account: named(&change.account)?,
                name: text("the name of an account", &change.name)?,
            },
            Self::Describe(Obj(change)) => AskedChange::Describe {
                account: named(&change.account)?,
                description: description(change.description.as_ref())?,
            },
            Self::Move(Obj(change)) => AskedChange::Move {
                account: named(&change.account)?,
                parent: parent_of(change.parent.as_ref())?,
            },
            Self::Tag(Obj(change)) => AskedChange::Tag {
                account: named(&change.account)?,
                add: tags(&change.add)?,
                remove: tags(&change.remove)?,
            },
            Self::Merge(Obj(change)) => AskedChange::Merge {
                from: named(&change.from)?,
                into: named(&change.into)?,
            },
            Self::Retire(Obj(one)) => AskedChange::Retire {
                account: named(&one.account)?,
            },
            Self::Restore(Obj(one)) => AskedChange::Restore {
                account: named(&one.account)?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::classify::fixtures::{account as numbered, chart_of as numbered_chart};
    use crate::domain::time::Timestamp;

    fn of(text: &str) -> Result<Chart, ChartFileError> {
        chart_of(Path::new("c.json"), text.as_bytes())
    }

    /// A chart whose second version makes every change there is.
    fn every_change() -> Chart {
        let source = numbered_chart(&["feat", "fix", "docs"]);
        let mut opening = source.opening().clone();
        opening.origin = Some(ChartOrigin {
            chart: ChartId::from_uuid(Uuid::from_u128(200)),
            revision: RevisionId::from_uuid(Uuid::from_u128(201)),
        });
        let chart = Chart::new(opening, source.revisions().to_vec()).expect("a chart");
        let name = |text: &str| AccountName::try_from(text).expect("valid");
        let revision = Revision {
            id: RevisionId::from_uuid(Uuid::from_u128(2)),
            after: Some(chart.last()),
            writer: WriterName::try_from("me").expect("valid"),
            received_at: Timestamp::from_unix_nanos(1_500_000_000),
            changes: vec![
                Change::Add(NewAccount {
                    id: numbered(9),
                    name: name("work"),
                    description: Some(AccountDescription::try_from("all of it").expect("valid")),
                    parent: None,
                    tags: [TagName::try_from("direct").expect("valid")].into(),
                    origin: Some(numbered(1)),
                }),
                Change::Rename {
                    account: numbered(1),
                    name: name("feature"),
                },
                Change::Describe {
                    account: numbered(1),
                    description: None,
                },
                Change::Move {
                    account: numbered(1),
                    parent: Some(numbered(9)),
                },
                Change::SetTags {
                    account: numbered(1),
                    tags: BTreeSet::new(),
                },
                Change::Merge {
                    from: numbered(2),
                    into: numbered(1),
                },
                Change::Retire {
                    account: numbered(3),
                },
                Change::Restore {
                    account: numbered(3),
                },
            ],
        };
        let owner = chart.opening().owner;
        chart.revised(owner, revision).expect("a chart")
    }

    #[test]
    fn a_chart_written_is_read_back_the_same_whatever_its_changes() {
        for chart in [provided().expect("a chart"), every_change()] {
            let text = text_of(&chart).expect("written");
            assert_eq!(of(&text).expect("read"), chart);
        }
    }

    #[test]
    fn the_provided_chart_has_the_accounts_the_decision_lists() {
        let chart = provided().expect("a chart");
        assert_eq!(chart.opening().owner, Owner::System);
        let under = |parent: &str| -> Vec<(String, Vec<String>)> {
            let parent = chart
                .named(&AccountName::try_from(parent).expect("valid"))
                .expect("there");
            assert_eq!(parent.parent(), None);
            chart
                .accounts()
                .filter(|account| account.parent() == Some(parent.id()))
                .map(|account| {
                    assert!(account.description().is_some(), "{account:?}");
                    (account.name().as_str().to_owned(), words(account.tags()))
                })
                .collect()
        };
        let tagged = |names: &[&str], tag: &str| -> Vec<(String, Vec<String>)> {
            names
                .iter()
                .map(|name| ((*name).to_owned(), vec![tag.to_owned()]))
                .collect()
        };
        assert_eq!(
            under("work"),
            tagged(
                &[
                    "feat", "fix", "refactor", "docs", "test", "chore", "research", "planning"
                ],
                "direct"
            )
        );
        assert_eq!(
            under("overhead"),
            tagged(
                &["session-title", "agent-summary", "compaction"],
                "indirect"
            )
        );
        for account in chart.accounts() {
            assert_eq!(account.id().as_uuid().get_version_num(), 7);
        }
        // An id that ships is never another one: ledgers name it.
        assert_eq!(
            chart.id().to_string(),
            "01a2a9b1-3593-7182-b5dd-99abdc4c3442"
        );
    }

    #[test]
    fn what_the_form_does_not_list_is_refused_and_the_place_is_named() {
        let text = text_of(&every_change()).expect("written");
        let reason = |text: &str| match of(text) {
            Err(ChartFileError::Format { reason, .. }) => reason,
            other => panic!("not a format error: {other:?}"),
        };
        assert!(reason(&text.replace("\"v\": 1", "\"v\": 2")).contains("version 2"));
        assert!(reason(&text.replace("tokenprobe.chart", "other")).contains("\"other\""));
        assert!(reason("[]").contains("a JSON object"));
        assert!(reason(&text.replace("\"writer\": \"me\"", "\"by\": \"me\"")).contains("by"));
        // A member that may be null is not left out.
        assert!(reason(&text.replacen("\"after\": null,", "", 1)).contains("after"));
        let account = numbered(9).to_string();
        let wrong = reason(&text.replacen(&account, "work", 1));
        assert!(
            wrong.contains("`versions[1]`: `changes[0]`") && wrong.contains("no id"),
            "{wrong}"
        );
        // Versions that do not make a chart are told from a wrong form.
        let cut = text.replacen("\"after\": null", &format!("\"after\": \"{account}\""), 1);
        assert!(matches!(of(&cut), Err(ChartFileError::Broken { .. })));
    }

    #[test]
    fn a_line_asks_for_a_change_by_name_or_by_id_and_a_wrong_one_is_named() {
        let id = numbered(3);
        let asked = asked_of(&format!(
            "{{\"add\":{{\"name\":\"design\",\"parent\":\"work\",\"tags\":[\"direct\"]}}}}\n\n\
             {{\"tag\":{{\"account\":\"{id}\",\"remove\":[\"direct\"]}}}}\n"
        ))
        .expect("read");
        let work = AccountRef::Name(AccountName::try_from("work").expect("valid"));
        assert!(matches!(
            &asked[0],
            AskedChange::Add { parent: Some(parent), .. } if parent == &work
        ));
        assert!(matches!(
            &asked[1],
            AskedChange::Tag { account: AccountRef::Id(named), .. } if *named == id
        ));
        let refused = asked_of("{\"retire\":{\"account\":\"a\"}}\n{\"delete\":{}}")
            .expect_err("refused")
            .to_string();
        assert!(refused.starts_with("line 2 is not a change"), "{refused}");
    }
}
