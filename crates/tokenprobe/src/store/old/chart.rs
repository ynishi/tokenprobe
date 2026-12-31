//! The charts of the ledger of JSON lines. It holds what was done to them, one entry after the other;
//! each is done again to the chart that is held.

use rusqlite::Connection;
use serde_json::value::RawValue;
use tokenprobe_core::domain::chart::{Carried, Chart, InUse, Owner};
use tokenprobe_core::domain::provided;
use tokenprobe_core::domain::words::{ChartId, ChartName};
use uuid::Uuid;

use super::dto::ChartDto;
use super::{Follow, Old, PassedBy};
use crate::store::chart::{choose, held, put};
use crate::store::value::word;

pub(crate) const CHART: Old = Old {
    follow: Follow::BeforeUse,
    kinds: &["chart"],
    take,
};

/// A version that follows one that was lost is passed over, as it was before.
fn take(db: &Connection, _: &str, holds: &RawValue) -> Result<(), PassedBy> {
    let refused = |why| PassedBy::Entry(format!("a chart: {why}"));
    let own = |id: Uuid| match held(db, ChartId::of(id.as_u128()))? {
        Some(chart) => Ok(chart),
        None => Err(PassedBy::Entry(format!("there is no chart {id}"))),
    };
    match serde_json::from_str(holds.get())? {
        ChartDto::Opened {
            id,
            name,
            copied_from,
        } => {
            let id = ChartId::of(id.as_u128());
            if held(db, id)?.is_some() {
                return Err(PassedBy::Entry(format!("the chart {name} is held already")));
            }
            let opened = Carried {
                id,
                name: word(&name, ChartName::kept)?,
                copied_from: copied_from.map(|from| from.value()),
                versions: Vec::new(),
            };
            put(db, &Chart::read(opened, Owner::Here).map_err(refused)?)?;
        }
        ChartDto::Renamed { chart, name } => {
            let named = own(chart)?.rename(word(&name, ChartName::kept)?);
            if let Some(named) = named.map_err(refused)? {
                put(db, &named.keep())?;
            }
        }
        ChartDto::Versioned { chart, version } => {
            let chart = own(chart)?;
            let last = chart.last().map(|last| Uuid::from_u128(last.number()));
            if version.after != last {
                let name = chart.name();
                let why = format!("a version of the chart {name} does not follow its last one");
                return Err(PassedBy::Entry(why));
            }
            let owner = chart.owner();
            let mut next = chart.carried();
            next.versions.push(version.value()?);
            put(db, &Chart::read(next, owner).map_err(refused)?)?;
        }
        ChartDto::Taken(whole) => {
            let whole = whole.carried();
            let whole = whole.map_err(|why| PassedBy::Entry(format!("a chart: {why}")))?;
            let taken = Chart::take_in(held(db, whole.id)?, whole);
            if let Some(taken) = taken.map_err(refused)? {
                put(db, &taken.keep())?;
            }
        }
        ChartDto::Used(chart) => {
            let id = ChartId::of(chart.as_u128());
            if id != provided::CHART {
                own(chart)?;
            }
            choose(db, InUse::kept(id))?;
        }
    }
    Ok(())
}
