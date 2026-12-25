//! Charts of accounts, the choices of the one used, and the workspace, as files:
//! [`ChartStore`] over the ledger's directory. The layout and the members are in
//! the module doc of [`super`]; the shape of a version is that of a chart's file
//! ([`crate::infra::chart_file`]).
//!
//! ```text
//! put_revision ──> charts/v1/<chart>/<key>.json     key = SHA-256 of the chart and
//!                                                   the version it follows
//! put_use      ──> chart_uses/v1/<key>.json         key = SHA-256 of the choice it follows
//! keep_workspace > workspace/v1/workspace.json      one, for ever
//! ```
//!
//! Invariants:
//!
//! - Of two writers that follow one version, or one choice, the file system lets
//!   one succeed, and the other is returned the one kept.
//! - The first version of a chart holds what was said when it was opened, and no
//!   other does.
//! - A file that cannot be read fails the read of the chart, or of the choices,
//!   it is of: a chart read without one of its versions would give accounts
//!   another name (see [`crate::app::ports::chart`]).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::app::ports::chart::{ChartStore, KeptChart};
use crate::app::ports::{AdapterId, PutOutcome, StoreError};
use crate::domain::chart::{
    ChartId, ChartOpening, ChartUse, ChartUseId, Revision, RevisionId, WorkspaceId,
};
use crate::domain::ids::WriterName;
use crate::infra::chart_file::{OpeningDto, VersionDto, present_or_null, uuid_of};
use crate::infra::object::Obj;
use crate::infra::rfc3339::{parse_time, time_text};

use super::dto::{
    AdapterDto, Kind, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id,
    unreadable,
};
use super::hook::is_present;
use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, io_at, list, sha256_hex,
    write_once,
};

/// What the text says for the version, or the choice, that has none to follow.
const FIRST: &str = "first";

/// The name of the file of the workspace.
const WORKSPACE_NAME: &str = "workspace";

/// One version of a chart.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RevisionFileDto {
    v: u64,
    adapter: AdapterDto,
    chart: String,
    /// What was said when the chart was opened, with its first version, and
    /// null with every other.
    #[serde(deserialize_with = "present_or_null")]
    opening: Option<Obj<OpeningDto>>,
    version: Obj<VersionDto>,
}

/// One choice of the chart that is used.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UseFileDto {
    v: u64,
    adapter: AdapterDto,
    id: String,
    /// The choice it follows, null for the first.
    #[serde(deserialize_with = "present_or_null")]
    after: Option<String>,
    chart: String,
    writer: String,
    received_at: String,
}

/// The workspace the charts made here belong to.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceFileDto {
    v: u64,
    adapter: AdapterDto,
    id: String,
}

impl ChartStore for FileLedger {
    fn put_revision(
        &self,
        opening: &ChartOpening,
        revision: &Revision,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<Revision>, StoreError> {
        let (name, slot) = self.revision_slot(opening.id, revision.after);
        let bytes = serialize(
            &RevisionFileDto {
                v: VERSION,
                adapter: adapter_to_dto(adapter),
                chart: opening.id.to_string(),
                opening: revision
                    .after
                    .is_none()
                    .then(|| Obj(OpeningDto::of(opening))),
                version: Obj(VersionDto::of(revision)),
            },
            "serializing a version of a chart",
        )?;
        self.raise_format(Kind::Charts.format())?;
        match write_once(&slot, &name, &bytes, "chart version file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => {
                let (_, kept) = self.read_revision_file(opening.id, &slot.file)?;
                Ok(PutOutcome::Exists(kept))
            }
        }
    }

    fn chart(&self, id: ChartId) -> Result<Option<KeptChart>, StoreError> {
        let dir = self.chart_dir(id);
        let mut opened = None;
        let mut revisions = Vec::new();
        for entry in list(&dir, Level::Files)? {
            if entry.kind == EntryKind::Document {
                let (opening, revision) = self.read_revision_file(id, &entry.path)?;
                opened = opened.or(opening);
                revisions.push(revision);
            }
        }
        match (opened, revisions.is_empty()) {
            (Some(opening), _) => Ok(Some(KeptChart { opening, revisions })),
            (None, true) => Ok(None),
            (None, false) => Err(unreadable(
                &dir.display().to_string(),
                "the first version of the chart is not there".to_owned(),
            )),
        }
    }

    fn chart_ids(&self) -> Result<Vec<ChartId>, StoreError> {
        let mut ids = Vec::new();
        for entry in list(&self.charts_root(), Level::Directories)? {
            let name = entry.path.file_name().unwrap_or_default().to_string_lossy();
            let id = uuid_of(&name)
                .map_err(|reason| unreadable(&entry.path.display().to_string(), reason))?;
            ids.push(ChartId::from_uuid(id));
        }
        ids.sort_unstable();
        Ok(ids)
    }

    fn put_use(
        &self,
        chosen: &ChartUse,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<ChartUse>, StoreError> {
        let (name, slot) = self.use_slot(chosen.after);
        let bytes = serialize(
            &UseFileDto {
                v: VERSION,
                adapter: adapter_to_dto(adapter),
                id: chosen.id.to_string(),
                after: chosen.after.map(|id| id.to_string()),
                chart: chosen.chart.to_string(),
                writer: chosen.writer.as_str().to_owned(),
                received_at: time_text(chosen.received_at),
            },
            "serializing the choice of a chart",
        )?;
        self.raise_format(Kind::ChartUses.format())?;
        match write_once(&slot, &name, &bytes, "chart choice file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_use_file(&slot.file)?)),
        }
    }

    fn uses(&self) -> Result<Vec<ChartUse>, StoreError> {
        list(&self.uses_root(), Level::Files)?
            .into_iter()
            .filter(|entry| entry.kind == EntryKind::Document)
            .map(|entry| self.read_use_file(&entry.path))
            .collect()
    }

    fn workspace(&self) -> Result<Option<WorkspaceId>, StoreError> {
        let path = self.workspace_slot().file;
        if !is_present(&path)? {
            return Ok(None);
        }
        let location = path.display().to_string();
        let bytes = fs::read(&path).map_err(io_at("reading the workspace file", &path))?;
        let file: WorkspaceFileDto = parse(&bytes, &location)?;
        let read = || {
            adapter_from_dto(file.adapter)?;
            uuid_of(&file.id)
        };
        read()
            .map(|id| Some(WorkspaceId::from_uuid(id)))
            .map_err(|reason| unreadable(&location, reason))
    }

    fn keep_workspace(
        &self,
        id: WorkspaceId,
        adapter: &AdapterId,
    ) -> Result<WorkspaceId, StoreError> {
        let bytes = serialize(
            &WorkspaceFileDto {
                v: VERSION,
                adapter: adapter_to_dto(adapter),
                id: id.to_string(),
            },
            "serializing the workspace",
        )?;
        self.raise_format(Kind::Workspace.format())?;
        let slot = self.workspace_slot();
        match write_once(&slot, WORKSPACE_NAME, &bytes, "workspace file")? {
            Linked::Created => Ok(id),
            Linked::AlreadyThere => self.workspace()?.ok_or_else(|| {
                unreadable(
                    &slot.file.display().to_string(),
                    "the file was there and is gone".to_owned(),
                )
            }),
        }
    }
}

impl FileLedger {
    fn charts_root(&self) -> PathBuf {
        self.root.join("charts").join("v1")
    }

    fn chart_dir(&self, chart: ChartId) -> PathBuf {
        self.charts_root().join(chart.to_string())
    }

    fn uses_root(&self) -> PathBuf {
        self.root.join("chart_uses").join("v1")
    }

    fn workspace_slot(&self) -> Slot {
        slot_in(self.root.join("workspace").join("v1"), WORKSPACE_NAME)
    }

    /// The name and the place of the version of `chart` that follows `after`.
    fn revision_slot(&self, chart: ChartId, after: Option<RevisionId>) -> (String, Slot) {
        let follows = after.map_or_else(|| FIRST.to_owned(), |id| id.to_string());
        let name = sha256_hex(format!("chart version\n{chart}\n{follows}"));
        let slot = slot_in(self.chart_dir(chart), &name);
        (name, slot)
    }

    /// The name and the place of the choice that follows `after`.
    fn use_slot(&self, after: Option<ChartUseId>) -> (String, Slot) {
        let follows = after.map_or_else(|| FIRST.to_owned(), |id| id.to_string());
        let name = sha256_hex(format!("chart use\n{follows}"));
        let slot = slot_in(self.uses_root(), &name);
        (name, slot)
    }

    /// Reads the version of `chart` at `path`, with what was said when the chart
    /// was opened when it is the first, and checks that it is under its name.
    fn read_revision_file(
        &self,
        chart: ChartId,
        path: &Path,
    ) -> Result<(Option<ChartOpening>, Revision), StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a chart version file", path))?;
        let file: RevisionFileDto = parse(&bytes, &location)?;
        let refused = |reason: String| unreadable(&location, reason);
        adapter_from_dto(file.adapter).map_err(refused)?;
        let refused = |reason: String| unreadable(&location, reason);
        let revision = file.version.0.revision().map_err(refused)?;
        let opening = file
            .opening
            .map(|opening| opening.0.opening())
            .transpose()
            .map_err(refused)?;
        if opening.is_some() != revision.after.is_none() {
            return Err(refused(
                "`opening` is said with the first version of a chart, and with no other".to_owned(),
            ));
        }
        let named = file.chart == chart.to_string()
            && opening.as_ref().is_none_or(|opening| opening.id == chart)
            && self.revision_slot(chart, revision.after).1.file == path;
        if !named {
            return Err(refused(
                "the file is not under the name of the chart and the version it follows that it \
                 holds"
                    .to_owned(),
            ));
        }
        Ok((opening, revision))
    }

    /// Reads the choice at `path` and checks that it is under its name.
    fn read_use_file(&self, path: &Path) -> Result<ChartUse, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a chart choice file", path))?;
        let file: UseFileDto = parse(&bytes, &location)?;
        let chosen = use_of(file).map_err(|reason| unreadable(&location, reason))?;
        if self.use_slot(chosen.after).1.file != path {
            return Err(unreadable(
                &location,
                "the file is not under the name of the choice it follows that it holds".to_owned(),
            ));
        }
        Ok(chosen)
    }
}

fn use_of(file: UseFileDto) -> Result<ChartUse, String> {
    adapter_from_dto(file.adapter)?;
    Ok(ChartUse {
        id: ChartUseId::from_uuid(uuid_of(&file.id)?),
        after: file
            .after
            .as_deref()
            .map(uuid_of)
            .transpose()?
            .map(ChartUseId::from_uuid),
        chart: ChartId::from_uuid(uuid_of(&file.chart)?),
        writer: text_id::<WriterName>(&file.writer, "the writer")?,
        received_at: parse_time(&file.received_at)
            .map_err(|reason| format!("`received_at` {reason}"))?,
    })
}

/// The slot of the file named `name` in `dir`.
fn slot_in(dir: PathBuf, name: &str) -> Slot {
    let file = dir.join(format!("{name}{DOCUMENT_SUFFIX}"));
    Slot { dir, file }
}
