//! The form a chart has as text: its changes in the store, and the whole of it in a file that
//! carries it to another ledger.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::chart::{Carried, Change, CopiedFrom, Signed};
use tokenprobe_core::domain::words::{
    AccountId, AccountName, ChartId, ChartName, Description, Moment, VersionId, Writer,
};
use uuid::Uuid;

use crate::store::failed::Fault;
use crate::store::value::{maybe, tags, texts, word};

/// The version of the form of a file.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct CopiedFromDto {
    chart: Uuid,
    version: Uuid,
}

#[derive(Serialize, Deserialize)]
pub struct WholeDto {
    id: Uuid,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copied_from: Option<CopiedFromDto>,
    versions: Vec<VersionDto>,
}

#[derive(Serialize, Deserialize)]
pub struct VersionDto {
    id: Uuid,
    pub after: Option<Uuid>,
    by: String,
    at_unix_nanos: i64,
    changes: Vec<ChangeDto>,
}

/// The file of a chart.
#[derive(Serialize, Deserialize)]
struct FileDto {
    tokenprobe_chart: u32,
    chart: WholeDto,
}

/// Why a text is not the file of a chart.
#[derive(Debug, thiserror::Error)]
pub enum NotAChart {
    /// It is not JSON of the form.
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// It is of another version of the form.
    #[error("it is of version {0} of the form, which this tokenprobe does not know")]
    Version(u32),
    /// It has members this program does not know; where each stands.
    #[error("it has members this tokenprobe does not know: {0}")]
    Member(String),
    /// A version does not follow the one before it.
    #[error("its version {0} does not follow the one before it")]
    Chain(Uuid),
    /// A value is none of its kind.
    #[error("{0}")]
    Value(#[from] Fault),
}

/// The chart as the text of a file, for another ledger to take in.
pub fn file_of(chart: &Carried) -> Result<String, NotAChart> {
    let mut after = None;
    let versions = chart.versions.iter().map(|(signed, changes)| VersionDto {
        id: Uuid::from_u128(signed.id.number()),
        after: after.replace(Uuid::from_u128(signed.id.number())),
        by: signed.by.to_string(),
        at_unix_nanos: signed.at.nanos(),
        changes: changes.iter().map(ChangeDto::of).collect(),
    });
    let file = FileDto {
        tokenprobe_chart: VERSION,
        chart: WholeDto {
            versions: versions.collect(),
            id: Uuid::from_u128(chart.id.number()),
            name: chart.name.to_string(),
            copied_from: chart.copied_from.map(|from| CopiedFromDto {
                chart: Uuid::from_u128(from.chart.number()),
                version: Uuid::from_u128(from.version.number()),
            }),
        },
    };
    Ok(serde_json::to_string_pretty(&file)?)
}

/// The chart a file holds. A member not known refuses the file: it is written by hand or by
/// another user, and a slip would else go unnoticed. The chart is not judged here: taking it in
/// does that.
pub fn of_file(text: &str) -> Result<Carried, NotAChart> {
    let mut ignored = Vec::new();
    let mut json = serde_json::Deserializer::from_str(text);
    let file: FileDto =
        serde_ignored::deserialize(&mut json, |path| ignored.push(path.to_string()))?;
    json.end()?;
    if file.tokenprobe_chart != VERSION {
        return Err(NotAChart::Version(file.tokenprobe_chart));
    }
    if !ignored.is_empty() {
        return Err(NotAChart::Member(ignored.join(", ")));
    }
    file.chart.carried()
}

impl CopiedFromDto {
    pub fn value(&self) -> CopiedFrom {
        CopiedFrom {
            chart: ChartId::of(self.chart.as_u128()),
            version: VersionId::of(self.version.as_u128()),
        }
    }
}

impl WholeDto {
    pub fn carried(self) -> Result<Carried, NotAChart> {
        let mut versions = Vec::new();
        let mut last = None;
        for version in self.versions {
            if version.after != last {
                return Err(NotAChart::Chain(version.id));
            }
            last = Some(version.id);
            versions.push(version.value()?);
        }
        Ok(Carried {
            id: ChartId::of(self.id.as_u128()),
            name: word(&self.name, ChartName::kept)?,
            copied_from: self.copied_from.map(|from| from.value()),
            versions,
        })
    }
}

impl VersionDto {
    pub fn value(self) -> Result<(Signed, Vec<Change>), Fault> {
        let signed = Signed {
            id: VersionId::of(self.id.as_u128()),
            by: word(&self.by, Writer::kept)?,
            at: Moment::at(self.at_unix_nanos),
        };
        Ok((signed, values(self.changes)?))
    }
}

/// The changes of a version as they are kept.
pub(super) fn text_of(changes: &[Change]) -> Result<String, Fault> {
    let changes: Vec<ChangeDto> = changes.iter().map(ChangeDto::of).collect();
    Ok(serde_json::to_string(&changes)?)
}

/// The changes of a version that was kept.
pub(super) fn of_text(text: &str) -> Result<Vec<Change>, Fault> {
    values(serde_json::from_str(text)?)
}

fn values(changes: Vec<ChangeDto>) -> Result<Vec<Change>, Fault> {
    changes.into_iter().map(ChangeDto::value).collect()
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChangeDto {
    Add {
        account: Uuid,
        name: String,
        parent: Option<Uuid>,
        tags: BTreeSet<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<Uuid>,
    },
    Describe {
        account: Uuid,
        description: Option<String>,
    },
    Rename {
        account: Uuid,
        name: String,
    },
    Move {
        account: Uuid,
        parent: Option<Uuid>,
    },
    SetTags {
        account: Uuid,
        tags: BTreeSet<String>,
    },
    Retire {
        account: Uuid,
    },
    Restore {
        account: Uuid,
    },
    Merge {
        from: Uuid,
        into: Uuid,
    },
}

fn uuid(id: &AccountId) -> Uuid {
    Uuid::from_u128(id.number())
}

fn account(id: Uuid) -> AccountId {
    AccountId::of(id.as_u128())
}

impl ChangeDto {
    fn of(change: &Change) -> ChangeDto {
        match change {
            Change::Add {
                account,
                name,
                parent,
                tags,
                description,
                origin,
            } => ChangeDto::Add {
                account: uuid(account),
                name: name.to_string(),
                parent: parent.as_ref().map(uuid),
                tags: texts(tags),
                description: description.as_ref().map(ToString::to_string),
                origin: origin.as_ref().map(uuid),
            },
            Change::Describe {
                account,
                description,
            } => ChangeDto::Describe {
                account: uuid(account),
                description: description.as_ref().map(ToString::to_string),
            },
            Change::Rename { account, name } => ChangeDto::Rename {
                account: uuid(account),
                name: name.to_string(),
            },
            Change::Move { account, parent } => ChangeDto::Move {
                account: uuid(account),
                parent: parent.as_ref().map(uuid),
            },
            Change::SetTags { account, tags } => ChangeDto::SetTags {
                account: uuid(account),
                tags: texts(tags),
            },
            Change::Retire(account) => ChangeDto::Retire {
                account: uuid(account),
            },
            Change::Restore(account) => ChangeDto::Restore {
                account: uuid(account),
            },
            Change::Merge { from, into } => ChangeDto::Merge {
                from: uuid(from),
                into: uuid(into),
            },
        }
    }

    fn value(self) -> Result<Change, Fault> {
        Ok(match self {
            ChangeDto::Add {
                account: id,
                name,
                parent,
                tags: texts,
                description,
                origin,
            } => Change::Add {
                account: account(id),
                name: word(name, AccountName::kept)?,
                parent: parent.map(account),
                tags: tags(&texts)?,
                description: maybe(description, Description::kept)?,
                origin: origin.map(account),
            },
            ChangeDto::Describe {
                account: id,
                description,
            } => Change::Describe {
                account: account(id),
                description: maybe(description, Description::kept)?,
            },
            ChangeDto::Rename { account: id, name } => Change::Rename {
                account: account(id),
                name: word(name, AccountName::kept)?,
            },
            ChangeDto::Move {
                account: id,
                parent,
            } => Change::Move {
                account: account(id),
                parent: parent.map(account),
            },
            ChangeDto::SetTags {
                account: id,
                tags: texts,
            } => Change::SetTags {
                account: account(id),
                tags: tags(&texts)?,
            },
            ChangeDto::Retire { account: id } => Change::Retire(account(id)),
            ChangeDto::Restore { account: id } => Change::Restore(account(id)),
            ChangeDto::Merge { from, into } => Change::Merge {
                from: account(from),
                into: account(into),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ONE: &str = "00000000-0000-0000-0000-000000000001";
    const TWO: &str = "00000000-0000-0000-0000-000000000002";

    /// Every kind of change, each member with a value.
    fn file() -> Value {
        let version = |id: &str, after: Option<&str>, changes: Value| {
            json!({
                "id": id, "after": after, "by": "me", "at_unix_nanos": 5, "changes": changes,
            })
        };
        let changes = json!([
            { "add": {
                "account": ONE, "name": "x", "parent": ONE, "tags": ["a"],
                "description": "what", "origin": ONE,
            }},
            { "describe": { "account": ONE, "description": "what" } },
            { "rename": { "account": ONE, "name": "x" } },
            { "move": { "account": ONE, "parent": ONE } },
            { "set_tags": { "account": ONE, "tags": ["a"] } },
            { "retire": { "account": ONE } },
            { "restore": { "account": ONE } },
            { "merge": { "from": ONE, "into": TWO } },
        ]);
        json!({ "tokenprobe_chart": 1, "chart": {
            "id": ONE, "name": "own", "copied_from": { "chart": TWO, "version": ONE },
            "versions": [version(ONE, None, changes), version(TWO, Some(ONE), json!([]))],
        }})
    }

    #[test]
    fn a_file_of_0_3_0_is_read_and_written_as_it_was() {
        let read = of_file(&file().to_string()).unwrap();
        let written: Value = serde_json::from_str(&file_of(&read).unwrap()).unwrap();
        assert_eq!(written, file());
    }

    #[test]
    fn a_file_with_a_member_not_known_is_refused_and_says_where() {
        for place in [
            "",
            "/chart",
            "/chart/copied_from",
            "/chart/versions/0",
            "/chart/versions/0/changes/0/add",
        ] {
            let mut slipped = file();
            let at = slipped.pointer_mut(place).unwrap();
            at.as_object_mut().unwrap().insert("slip".into(), 1.into());
            let refused = of_file(&slipped.to_string()).err().unwrap().to_string();
            assert!(refused.contains("slip"), "{place}: {refused}");
        }
    }

    #[test]
    fn a_file_of_another_version_or_with_a_version_lost_is_refused() {
        let mut newer = file();
        newer["tokenprobe_chart"] = 2.into();
        let refused = of_file(&newer.to_string());
        assert!(matches!(refused, Err(NotAChart::Version(2))));

        let mut lost = file();
        lost["chart"]["versions"].as_array_mut().unwrap().remove(0);
        let refused = of_file(&lost.to_string());
        assert!(matches!(refused, Err(NotAChart::Chain(_))));
    }
}
