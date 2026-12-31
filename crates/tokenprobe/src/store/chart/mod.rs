//! The charts, and which one is in use: `chart.db`.

pub(crate) mod form;

use rusqlite::{Connection, OptionalExtension};
use tokenprobe_core::domain::chart::{Carried, Chart, CopiedFrom, InUse, Owner, Signed};
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{ChartId, ChartName, Moment, VersionId, Writer};
use tokenprobe_core::ports::{ChartRepository, RepositoryFailed, Revision, Written};

use crate::store::db::File;
use crate::store::failed::Fault;
use crate::store::value::{Id, id, no, number, word};

/// The charts of a store.
pub struct ChartStore(pub(crate) File);

impl ChartRepository for ChartStore {
    fn revision(&self) -> Result<Revision<Chart>, RepositoryFailed> {
        let at = self.0.read(revision)?;
        Ok(Revision::read_at(at.unwrap_or_default()))
    }

    fn in_use(&self) -> Result<Option<InUse>, RepositoryFailed> {
        let chosen = self.0.read(|db| {
            let chosen = db.query_row("SELECT chosen FROM state", [], |row| {
                row.get::<_, Option<Id>>(0)
            })?;
            Ok(chosen.map(|chosen| InUse::kept(ChartId::of(number(chosen)))))
        })?;
        Ok(chosen.flatten())
    }

    fn chart(&self, id: ChartId) -> Result<Option<Chart>, RepositoryFailed> {
        Ok(self.0.read(|db| held(db, id))?.flatten())
    }

    fn all(&self) -> Result<Vec<Chart>, RepositoryFailed> {
        let all = self.0.read(|db| {
            let mut read = db.prepare("SELECT id FROM chart ORDER BY id")?;
            let ids = read.query_map([], |row| row.get::<_, Id>(0))?;
            let mut charts = Vec::new();
            for id in ids {
                charts.extend(held(db, ChartId::of(number(id?)))?);
            }
            Ok(charts)
        })?;
        Ok(all.unwrap_or_default())
    }

    fn keep(
        &mut self,
        after: Revision<Chart>,
        chart: Option<Unkept<Chart>>,
        chosen: Option<Unkept<InUse>>,
    ) -> Result<Written, RepositoryFailed> {
        if chart.is_none() && chosen.is_none() {
            return Ok(Written::Kept);
        }
        self.0.write(|db| {
            if revision(db)? != after.at() {
                return Ok(Written::Moved);
            }
            if let Some(chart) = chart {
                put(db, &chart.keep())?;
            }
            if let Some(chosen) = chosen {
                choose(db, chosen.keep())?;
            }
            Ok(Written::Kept)
        })
    }
}

fn revision(db: &Connection) -> Result<u64, Fault> {
    let at: i64 = db.query_row("SELECT revision FROM state", [], |row| row.get(0))?;
    Ok(at.cast_unsigned())
}

fn moves(db: &Connection) -> Result<(), Fault> {
    db.execute("UPDATE state SET revision = revision + 1", [])?;
    Ok(())
}

/// Chooses the chart, whether or not it is kept here: the shipped one is not.
pub(crate) fn choose(db: &Connection, chosen: InUse) -> Result<(), Fault> {
    let chart = id(chosen.chart().number());
    db.execute("UPDATE state SET chosen = ?1", [chart])?;
    moves(db)
}

/// Puts the chart in place of the one of its id. The versions are written again as the chart has
/// them: that they go on from the ones held is for the chart to say.
pub(crate) fn put(db: &Connection, chart: &Chart) -> Result<(), Fault> {
    let owner = match chart.owner() {
        Owner::Here => "here",
        Owner::Elsewhere => "elsewhere",
        Owner::Provided => return Err(Fault::Shipped),
    };
    let Carried {
        id: chart,
        name,
        copied_from,
        versions,
    } = chart.carried();
    let chart = id(chart.number());
    db.execute(
        "INSERT INTO chart (id, name, owner, copied_chart, copied_version)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, owner = excluded.owner,
             copied_chart = excluded.copied_chart, copied_version = excluded.copied_version",
        (
            chart,
            name.as_str(),
            owner,
            copied_from.map(|from| id(from.chart.number())),
            copied_from.map(|from| id(from.version.number())),
        ),
    )?;
    db.execute("DELETE FROM version WHERE chart = ?1", [chart])?;
    let mut add = db.prepare_cached(
        "INSERT INTO version (chart, number, id, writer, at_unix_nanos, changes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for ((signed, changes), place) in versions.iter().zip(0_i64..) {
        add.execute((
            chart,
            place,
            id(signed.id.number()),
            signed.by.as_str(),
            signed.at.nanos(),
            form::text_of(changes)?,
        ))?;
    }
    moves(db)
}

/// The chart of this id, read as any other: what always holds of a chart is checked again.
pub(crate) fn held(db: &Connection, chart: ChartId) -> Result<Option<Chart>, Fault> {
    let kept = db.query_row(
        "SELECT name, owner, copied_chart, copied_version FROM chart WHERE id = ?1",
        [id(chart.number())],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<Id>>(2)?,
                row.get::<_, Option<Id>>(3)?,
            ))
        },
    );
    let Some((name, owner, from, version)) = kept.optional()? else {
        return Ok(None);
    };
    let owner = match owner.as_str() {
        "here" => Owner::Here,
        "elsewhere" => Owner::Elsewhere,
        other => return Err(no("owner of a chart")(&other)),
    };
    let copied_from = from.zip(version).map(|(from, version)| CopiedFrom {
        chart: ChartId::of(number(from)),
        version: VersionId::of(number(version)),
    });
    let carried = Carried {
        id: chart,
        name: word(&name, ChartName::kept)?,
        copied_from,
        versions: versions(db, chart)?,
    };
    match Chart::read(carried, owner) {
        Ok(chart) => Ok(Some(chart)),
        Err(why) => Err(Fault::Chart { name, why }),
    }
}

type Version = (Signed, Vec<tokenprobe_core::domain::chart::Change>);

fn versions(db: &Connection, chart: ChartId) -> Result<Vec<Version>, Fault> {
    let mut read = db.prepare_cached(
        "SELECT id, writer, at_unix_nanos, changes FROM version WHERE chart = ?1 ORDER BY number",
    )?;
    let mut rows = read.query([id(chart.number())])?;
    let mut versions = Vec::new();
    while let Some(row) = rows.next()? {
        let signed = Signed {
            id: VersionId::of(number(row.get(0)?)),
            by: word(row.get::<_, String>(1)?, Writer::kept)?,
            at: Moment::at(row.get(2)?),
        };
        versions.push((signed, form::of_text(&row.get::<_, String>(3)?)?));
    }
    Ok(versions)
}
