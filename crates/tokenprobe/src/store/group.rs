//! The groups, one for each name: `group.db`.

use std::collections::BTreeSet;

use rusqlite::Connection;
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::GroupName;
use tokenprobe_core::ports::{GroupRepository, RepositoryFailed};

use crate::store::db::File;
use crate::store::failed::Fault;
use crate::store::value::{tags, texts, word};

/// The groups of a store.
pub struct GroupStore(pub(crate) File);

impl GroupRepository for GroupStore {
    fn all(&self) -> Result<Vec<Group>, RepositoryFailed> {
        let all = self.0.read(|db| {
            let mut read = db.prepare("SELECT name, tags FROM tag_group ORDER BY name")?;
            let mut rows = read.query([])?;
            let mut groups = Vec::new();
            while let Some(row) = rows.next()? {
                let gathers: BTreeSet<String> = serde_json::from_str(&row.get::<_, String>(1)?)?;
                groups.push(group(&row.get::<_, String>(0)?, &gathers)?);
            }
            Ok(groups)
        })?;
        Ok(all.unwrap_or_default())
    }

    fn put(&mut self, group: Unkept<Group>) -> Result<(), RepositoryFailed> {
        self.0.write(|db| put(db, &group.keep()))
    }
}

/// A group that was kept.
pub(crate) fn group(name: &str, gathers: &BTreeSet<String>) -> Result<Group, Fault> {
    Ok(Group::kept(word(name, GroupName::kept)?, tags(gathers)?))
}

pub(crate) fn put(db: &Connection, group: &Group) -> Result<(), Fault> {
    db.execute(
        "INSERT OR REPLACE INTO tag_group (name, tags) VALUES (?1, ?2)",
        (
            group.name().as_str(),
            serde_json::to_string(&texts(group.tags()))?,
        ),
    )?;
    Ok(())
}
