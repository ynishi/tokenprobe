//! The rules in place, and those that were before them: `rules.db`.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::rules::{Placing, Rules, Wanted, When};
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{
    AccountId, AgentName, ChartId, Model, Moment, Purpose, RuleName, RulesId, Writer,
};
use tokenprobe_core::ports::{RepositoryFailed, Revision, RulesRepository, Written};
use uuid::Uuid;

use crate::store::db::File;
use crate::store::failed::Fault;
use crate::store::value::{id, maybe, no, number, word};

/// The rules of a store.
pub struct RulesStore(pub(crate) File);

/// A rule, as it is kept.
#[derive(Serialize, Deserialize)]
pub struct RuleDto {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    purpose: Option<String>,
    account: Uuid,
}

impl RuleDto {
    pub fn value(self) -> Result<Wanted, Fault> {
        let when = When::new(
            maybe(self.model, Model::kept)?,
            maybe(self.agent, AgentName::kept)?,
            maybe(self.purpose, Purpose::kept)?,
        );
        Ok(Wanted {
            name: word(&self.name, RuleName::kept)?,
            when: when.map_err(|why| no("rule")(&why))?,
            account: AccountId::of(self.account.as_u128()),
        })
    }
}

impl RulesRepository for RulesStore {
    fn revision(&self) -> Result<Revision<Rules>, RepositoryFailed> {
        let at = self.0.read(revision)?;
        Ok(Revision::read_at(at.unwrap_or_default()))
    }

    fn in_place(&self) -> Result<Option<Rules>, RepositoryFailed> {
        Ok(self.0.read(last)?.flatten())
    }

    fn put(
        &mut self,
        after: Revision<Rules>,
        rules: Unkept<Rules>,
    ) -> Result<Written, RepositoryFailed> {
        self.0.write(|db| {
            if revision(db)? != after.at() {
                return Ok(Written::Moved);
            }
            put(db, &rules.keep())?;
            Ok(Written::Kept)
        })
    }
}

/// A version is only ever added, so the last one tells how the rules stand.
fn revision(db: &Connection) -> Result<u64, Fault> {
    let last = db.query_row("SELECT COALESCE(MAX(seq), 0) FROM rules", [], |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(last.cast_unsigned())
}

pub(crate) fn put(db: &Connection, rules: &Rules) -> Result<(), Fault> {
    let each = rules.rules().iter().map(|rule| RuleDto {
        name: rule.name().to_string(),
        model: rule.when().model().map(ToString::to_string),
        agent: rule.when().agent().map(ToString::to_string),
        purpose: rule.when().purpose().map(ToString::to_string),
        account: Uuid::from_u128(rule.account().number()),
    });
    db.execute(
        "INSERT INTO rules (id, writer, at_unix_nanos, chart, rules) VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            id(rules.id().number()),
            rules.by().as_str(),
            rules.at().nanos(),
            id(rules.chart().number()),
            serde_json::to_string(&each.collect::<Vec<_>>())?,
        ),
    )?;
    Ok(())
}

fn last(db: &Connection) -> Result<Option<Rules>, Fault> {
    let last = db.query_row(
        "SELECT id, writer, at_unix_nanos, chart, rules FROM rules ORDER BY seq DESC LIMIT 1",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    );
    let Some((id, by, at, chart, rules)) = last.optional()? else {
        return Ok(None);
    };
    let placing = Placing {
        id: RulesId::of(number(id)),
        by: word(by, Writer::kept)?,
        at: Moment::at(at),
    };
    let rules: Vec<RuleDto> = serde_json::from_str(&rules)?;
    let rules = rules.into_iter().map(RuleDto::value);
    let rules = rules.collect::<Result<_, _>>()?;
    Ok(Some(Rules::kept(
        placing,
        ChartId::of(number(chart)),
        rules,
    )))
}
