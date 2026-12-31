//! The rules, the prices and the groups of the ledger of JSON lines: each entry is a whole one, in
//! place of the one before.

use rusqlite::Connection;
use serde_json::value::RawValue;
use tokenprobe_core::domain::rules::{Placing, Rules};
use tokenprobe_core::domain::words::{ChartId, Moment, RulesId, Writer};

use super::dto::{GroupDto, PricesDto, RulesDto};
use super::{Follow, Old, PassedBy};
use crate::store::rules::RuleDto;
use crate::store::value::word;
use crate::store::{group, price, rules};

pub(crate) const RULES: Old = Old {
    follow: Follow::BeforeUse,
    kinds: &["rules"],
    take: |db: &Connection, _, holds: &RawValue| -> Result<(), PassedBy> {
        let dto: RulesDto = serde_json::from_str(holds.get())?;
        let placing = Placing {
            id: RulesId::of(dto.id.as_u128()),
            by: word(&dto.by, Writer::kept)?,
            at: Moment::at(dto.at_unix_nanos),
        };
        let each = dto.rules.into_iter().map(RuleDto::value);
        let each = each.collect::<Result<_, _>>()?;
        let placed = Rules::kept(placing, ChartId::of(dto.chart.as_u128()), each);
        Ok(rules::put(db, &placed)?)
    },
};

pub(crate) const PRICE: Old = Old {
    follow: Follow::BeforeUse,
    kinds: &["prices"],
    take: |db: &Connection, _, holds: &RawValue| -> Result<(), PassedBy> {
        let dto: PricesDto = serde_json::from_str(holds.get())?;
        let said = (dto.line, dto.basis, dto.by, dto.at_unix_nanos);
        Ok(price::put(db, &price::table(said, dto.prices)?)?)
    },
};

pub(crate) const GROUP: Old = Old {
    follow: Follow::BeforeUse,
    kinds: &["group"],
    take: |db: &Connection, _, holds: &RawValue| -> Result<(), PassedBy> {
        let dto: GroupDto = serde_json::from_str(holds.get())?;
        Ok(group::put(db, &group::group(&dto.name, &dto.tags)?)?)
    },
};
