//! The form a chart is kept in, in the ledger and in a file that carries it to another.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::chart::{ChartEntry, CopiedFrom, Version, Whole};
use tokenprobe_core::domain::tree::Change;
use tokenprobe_core::domain::words::{
    AccountName, ChartId, ChartName, Description, Moment, VersionId, Writer,
};
use uuid::Uuid;

use super::dto::{NotAnEntry, account, tags, texts, uuid, word};

/// The version of the form of a file.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartDto {
    Opened {
        id: Uuid,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copied_from: Option<CopiedFromDto>,
    },
    Renamed {
        chart: Uuid,
        name: String,
    },
    Versioned {
        chart: Uuid,
        version: VersionDto,
    },
    Taken(WholeDto),
    Used(Uuid),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopiedFromDto {
    chart: Uuid,
    version: Uuid,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeDto {
    id: Uuid,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copied_from: Option<CopiedFromDto>,
    versions: Vec<VersionDto>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionDto {
    id: Uuid,
    after: Option<Uuid>,
    by: String,
    at_unix_nanos: i64,
    changes: Vec<ChangeDto>,
}

/// The file of a chart.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileDto {
    tokenprobe_chart: u32,
    chart: WholeDto,
}

/// The chart as the text of a file.
pub fn file_of(whole: Whole) -> Result<String, NotAnEntry> {
    let file = FileDto {
        tokenprobe_chart: VERSION,
        chart: whole.into(),
    };
    Ok(serde_json::to_string_pretty(&file)?)
}

/// The chart a file holds.
pub fn of_file(text: &str) -> Result<Whole, NotAnEntry> {
    let file: FileDto = serde_json::from_str(text)?;
    if file.tokenprobe_chart != VERSION {
        return Err(NotAnEntry::Version(file.tokenprobe_chart));
    }
    file.chart.try_into()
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

impl From<CopiedFrom> for CopiedFromDto {
    fn from(from: CopiedFrom) -> CopiedFromDto {
        CopiedFromDto {
            chart: Uuid::from_u128(from.chart.0),
            version: Uuid::from_u128(from.version.0),
        }
    }
}

impl From<CopiedFromDto> for CopiedFrom {
    fn from(dto: CopiedFromDto) -> CopiedFrom {
        CopiedFrom {
            chart: ChartId(dto.chart.as_u128()),
            version: VersionId(dto.version.as_u128()),
        }
    }
}

impl From<Version> for VersionDto {
    fn from(version: Version) -> VersionDto {
        VersionDto {
            id: Uuid::from_u128(version.id.0),
            after: version.after.map(|id| Uuid::from_u128(id.0)),
            by: version.by.to_string(),
            at_unix_nanos: version.at.0,
            changes: version.changes.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<VersionDto> for Version {
    type Error = NotAnEntry;

    fn try_from(dto: VersionDto) -> Result<Version, NotAnEntry> {
        let changes = dto.changes.into_iter().map(Change::try_from);
        Ok(Version {
            id: VersionId(dto.id.as_u128()),
            after: dto.after.map(|id| VersionId(id.as_u128())),
            by: Writer::new(&dto.by)?,
            at: Moment(dto.at_unix_nanos),
            changes: changes.collect::<Result<_, _>>()?,
        })
    }
}

impl From<Whole> for WholeDto {
    fn from(whole: Whole) -> WholeDto {
        WholeDto {
            id: Uuid::from_u128(whole.id.0),
            name: whole.name.to_string(),
            copied_from: whole.copied_from.map(Into::into),
            versions: whole.versions.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<WholeDto> for Whole {
    type Error = NotAnEntry;

    fn try_from(dto: WholeDto) -> Result<Whole, NotAnEntry> {
        let versions = dto.versions.into_iter().map(Version::try_from);
        Ok(Whole {
            id: ChartId(dto.id.as_u128()),
            name: ChartName::kept(&dto.name)?,
            copied_from: dto.copied_from.map(Into::into),
            versions: versions.collect::<Result<_, _>>()?,
        })
    }
}

impl From<ChartEntry> for ChartDto {
    fn from(entry: ChartEntry) -> ChartDto {
        match entry {
            ChartEntry::Opened {
                id,
                name,
                copied_from,
            } => ChartDto::Opened {
                id: Uuid::from_u128(id.0),
                name: name.to_string(),
                copied_from: copied_from.map(Into::into),
            },
            ChartEntry::Renamed { chart, name } => ChartDto::Renamed {
                chart: Uuid::from_u128(chart.0),
                name: name.to_string(),
            },
            ChartEntry::Versioned { chart, version } => ChartDto::Versioned {
                chart: Uuid::from_u128(chart.0),
                version: version.into(),
            },
            ChartEntry::Taken(whole) => ChartDto::Taken(whole.into()),
            ChartEntry::Used(id) => ChartDto::Used(Uuid::from_u128(id.0)),
        }
    }
}

impl TryFrom<ChartDto> for ChartEntry {
    type Error = NotAnEntry;

    fn try_from(dto: ChartDto) -> Result<ChartEntry, NotAnEntry> {
        Ok(match dto {
            ChartDto::Opened {
                id,
                name,
                copied_from,
            } => ChartEntry::Opened {
                id: ChartId(id.as_u128()),
                name: ChartName::kept(&name)?,
                copied_from: copied_from.map(Into::into),
            },
            ChartDto::Renamed { chart, name } => ChartEntry::Renamed {
                chart: ChartId(chart.as_u128()),
                name: ChartName::kept(&name)?,
            },
            ChartDto::Versioned { chart, version } => ChartEntry::Versioned {
                chart: ChartId(chart.as_u128()),
                version: version.try_into()?,
            },
            ChartDto::Taken(whole) => ChartEntry::Taken(whole.try_into()?),
            ChartDto::Used(id) => ChartEntry::Used(ChartId(id.as_u128())),
        })
    }
}

impl From<Change> for ChangeDto {
    fn from(change: Change) -> ChangeDto {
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
                parent: parent.map(uuid),
                tags: texts(&tags),
                description: description.map(|text| text.to_string()),
                origin: origin.map(uuid),
            },
            Change::Describe {
                account,
                description,
            } => ChangeDto::Describe {
                account: uuid(account),
                description: description.map(|text| text.to_string()),
            },
            Change::Rename { account, name } => ChangeDto::Rename {
                account: uuid(account),
                name: name.to_string(),
            },
            Change::Move { account, parent } => ChangeDto::Move {
                account: uuid(account),
                parent: parent.map(uuid),
            },
            Change::SetTags { account, tags } => ChangeDto::SetTags {
                account: uuid(account),
                tags: texts(&tags),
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
}

impl TryFrom<ChangeDto> for Change {
    type Error = NotAnEntry;

    fn try_from(dto: ChangeDto) -> Result<Change, NotAnEntry> {
        Ok(match dto {
            ChangeDto::Add {
                account: id,
                name,
                parent,
                tags: texts,
                description,
                origin,
            } => Change::Add {
                account: account(id),
                name: AccountName::kept(&name)?,
                parent: parent.map(account),
                tags: tags(&texts)?,
                description: word(description.as_ref(), Description::new)?,
                origin: origin.map(account),
            },
            ChangeDto::Describe {
                account: id,
                description,
            } => Change::Describe {
                account: account(id),
                description: word(description.as_ref(), Description::new)?,
            },
            ChangeDto::Rename { account: id, name } => Change::Rename {
                account: account(id),
                name: AccountName::kept(&name)?,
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
